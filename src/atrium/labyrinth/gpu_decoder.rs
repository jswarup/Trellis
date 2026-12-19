// gpu_decoder.rs ---------------------------------------------------------------------------------
//! Device-resident transformer decoder sessions (`CudaOxide` and `Wgpu`) for training and KV-cached
//! token inference with transactional candidate publish/discard and `IStagedWork` cycle slots.

use core::num::NonZeroU64;
use std::time::Instant;

use crate::heist::CancellationToken;
use crate::labyrinth::corpus::K_IGNORE_TARGET;
use crate::labyrinth::decoder::{
    DecoderRun, DecoderStepReport, DecoderStopReason, MapHandoffError, PreparedBatch,
    PreparedDecoderModel, ValidateTokens,
};
use crate::labyrinth::error::{ LabyrinthError, LabyrinthErrorKind };
use crate::labyrinth::tensor::ValidateFiniteF32;
use crate::rube::{ IStagedWork, OrderedHandoffQueue, PollStatus };
use crate::silo::{ Arr, Buff, Stash, USeg };
use crate::swarm::{
    BufferUsage, CudaArg, CudaBuffer, CudaOxideEngine, CudaProgram, CudaStream,
    IComputeBackend, WgpuComputeEngine, WgpuReadback,
};

// GPU decoder sessions own resident parameters and scratch buffers, and staged work slots
// coordinate submission, completion, publication, and discard.

//-------------------------------------------------------------------------------------------------

pub const K_DECODER_CUDA_SOURCE: &str = include_str!( "decoder_kernels.cu");
pub const K_DECODER_WGSL_SOURCE: &str = include_str!( "decoder_kernels.wgsl");
const K_WORKGROUP_WIDTH: u32 = 64;
const K_META_STRIDE_BYTES: usize = 256;
const K_MAX_WGPU_WORKGROUPS: u32 = 65535;
const K_MAX_TRAIN_PASSES: u32 = 1024;
const K_MAX_TOKEN_PASSES: u32 = 256;

//-------------------------------------------------------------------------------------------------

/// Metric record tracking GPU decoder work and host/device transfers.
#[derive( Clone, Copy, Debug, Default, PartialEq)]
pub struct GpuStepTelemetry
{
    pub step_count:            u64,
    pub revision:              u64,
    pub cursor:                u32,
    pub last_loss:             f32,
    pub host_to_device_bytes:  u64,
    pub device_to_host_bytes:  u64,
    pub resident_device_bytes: u64,
    pub submitted_batches:     u64,
    pub last_step_nanos:       u64,
}

#[derive( Clone, Copy, Debug, PartialEq, Eq)]
enum SlotState
{
    Idle,
    Pending,
    Ready,
    Failed,
    /// Completion could not be confirmed. Keep this slot closed to further submissions.
    DrainFailed,
}

impl SlotState
{
    // Discard CUDA
    fn  DiscardCuda( &mut self, stream: &CudaStream< '_>)
    {
        if *self == Self::DrainFailed { return; }
        if *self == Self::Pending && stream.Synchronize().is_err()
        {
            *self = Self::DrainFailed;
            return;
        }
        *self = Self::Idle;
    }

    // Discard WGPU
    fn  DiscardWgpu( &mut self, readback: &mut Option< WgpuReadback>, engine: &WgpuComputeEngine)
    {
        if *self == Self::DrainFailed { return; }
        if let Some( pending) = readback.take()
            && pending.WaitAndUnmap( engine).is_err()
        {
            *self = Self::DrainFailed;
            return;
        }
        *self = Self::Idle;
    }
}

#[derive( Clone, Copy, Debug, PartialEq, Eq)]
enum KernelKind
{
    FillZero,
    FillZeroU32,
    EmbedFwd,
    EmbedTokBwd,
    EmbedPosBwd,
    LayerNormFwd,
    LayerNormBwdStats,
    LayerNormBwdX,
    LayerNormBwdParams,
    LinearFwd,
    LinearBwdX,
    LinearBwdW,
    LinearBwdB,
    ReluFwd,
    ReluBwdInplace,
    VecAdd,
    AttnFwd,
    AttnBwdDScores,
    AttnBwdQ,
    AttnBwdKV,
    CrossEntropyRows,
    CrossEntropyReduce,
    CrossEntropyScale,
    SgdCandidate,
    KvEmbedTok,
    KvAttnScores,
    KvAttnOut,
    KvArgmaxLogits,
}

#[derive( Clone, Copy, Debug, PartialEq, Eq)]
enum BufSlot
{
    Params,
    Candidate,
    Grad,
    Tokens,
    Targets,
    LayerInput,
    Ln1Out,
    Ln1Xhat,
    Ln1Rstd,
    Q,
    K,
    V,
    Probs,
    DProbs,
    AttnOut,
    HMid,
    Ln2Out,
    Ln2Xhat,
    Ln2Rstd,
    FfnPre,
    FfnAct,
    LnfOut,
    LnfXhat,
    LnfRstd,
    Logits,
    ProjTmp,
    GradH,
    GradNextH,
    GradSub,
    GradQ,
    GradK,
    GradV,
    GradFfn,
    GradLogits,
    LnStats,
    RowLoss,
    Status,
    KCache,
    VCache,
    InferScores,
    InferArgmax,
}

/// Prepared compute-dispatch description with its bindings and workgroup dimensions.
#[derive( Clone, Copy, Debug)]
struct DispatchSpec
{
    kind:   KernelKind,
    grid_x: u32,
    block_x: u32,
    meta_u: [u32; 12],
    meta_f: f32,
    bufs:   [BufSlot; 7],
}

impl DispatchSpec
{
    // Construct DispatchSpec
    fn  New(
        kind: KernelKind, totalThreads: u32, blockSize: u32, metaU: [u32; 12], metaF: f32,
        bufs: &[BufSlot],
    ) -> Self
    {
        let     gridX = if totalThreads == 0 { 1 } else { totalThreads.div_ceil( blockSize) };
        let     mut arr = [BufSlot::Params; 7];
        let     count = bufs.len().min( 7);
        let     mut i = 0usize;
        while i < count
        {
            arr[i] = bufs[i];
            i += 1;
        }
        return Self {
            kind,
            grid_x: gridX,
            block_x: blockSize,
            meta_u: metaU,
            meta_f: metaF,
            bufs: arr,
        };
    }

    // Pack dispatch metadata into the fixed-width GPU uniform representation
    fn  MetaBytes( &self) -> [u8; 64]
    {
        let     mut out = [0u8; 64];
        let     mut idx = 0usize;
        while idx < 12
        {
            let     bytes = self.meta_u[idx].to_ne_bytes();
            let     base = idx * 4;
            out[base] = bytes[0];
            out[base + 1] = bytes[1];
            out[base + 2] = bytes[2];
            out[base + 3] = bytes[3];
            idx += 1;
        }
        let     fBytes = self.meta_f.to_ne_bytes();
        out[48] = fBytes[0];
        out[49] = fBytes[1];
        out[50] = fBytes[2];
        out[51] = fBytes[3];
        return out;
    }
}

//-------------------------------------------------------------------------------------------------

// Map swarm err
fn  MapSwarmErr( err: crate::swarm::SwarmError) -> LabyrinthError
{
    return LabyrinthError::from( err);
}

// F32 slice to bytes
fn  F32SliceToBytes( src: Arr< '_, f32>) -> Buff< u8>
{
    let     n = src.Len();
    let     mut out = Buff::FromDispenser( n * 4, |_| 0u8);
    let     mut dst = out.MutArr();
    USeg::FromLen( n).Traverse( |i| {
        let     b = src[i].to_ne_bytes();
        let     off = i * 4;
        dst[off] = b[0];
        dst[off + 1] = b[1];
        dst[off + 2] = b[2];
        dst[off + 3] = b[3];
    });
    return out;
}

// U32 slice to bytes
fn  U32SliceToBytes( src: Arr< '_, u32>) -> Buff< u8>
{
    let     n = src.Len();
    let     mut out = Buff::FromDispenser( n * 4, |_| 0u8);
    let     mut dst = out.MutArr();
    USeg::FromLen( n).Traverse( |i| {
        let     b = src[i].to_ne_bytes();
        let     off = i * 4;
        dst[off] = b[0];
        dst[off + 1] = b[1];
        dst[off + 2] = b[2];
        dst[off + 3] = b[3];
    });
    return out;
}

// Decode status u32
fn  DecodeStatusU32( status: Arr< '_, u32>) -> ( f32, u32, u32)
{
    let     meanLoss = f32::from_bits( status[0]);
    let     validCount = status[2];
    let     flags = status[3];
    return ( meanLoss, validCount, flags);
}

// Check status result
fn  CheckStatusResult(
    meanLoss: f32, validCount: u32, flags: u32, cancelled: bool,
) -> Result< ( f32, u32), LabyrinthError>
{
    if cancelled
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::Cancelled,
            "GPU decoder step was cancelled before completion",
        ));
    }
    if ( flags & 2) != 0
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::InvalidDimension,
            "Decoder target token exceeds model vocabulary bounds",
        ));
    }
    if ( flags & 4) != 0 || validCount == 0
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::InvalidDimension,
            "Decoder batch contains zero non-ignored target tokens",
        ));
    }
    if ( flags & 1) != 0 || !meanLoss.is_finite()
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::NonFiniteValue,
            "GPU decoder step produced non-finite gradient, loss, or parameter value",
        ));
    }
    return Ok( ( meanLoss, validCount));
}

//-------------------------------------------------------------------------------------------------
// Shared forward / backward / SGD dispatch plan builder

// Append the ordered forward compute passes for one decoder layer
fn  PushForwardLayerPasses(
    out: &mut Stash< DispatchSpec>,
    model: &PreparedDecoderModel,
    layer: u32,
    batchSize: u32,
    seqLen: u32,
)
{
    let     cfg = model.Config();
    let     blk = &model.Blocks()[layer];
    let     totalToks = batchSize * seqLen;
    let     d = cfg.model_width;
    let     h = cfg.num_heads;
    let     f = cfg.ffn_width;
    let     eps = cfg.layer_norm_eps;
    let     actStride = totalToks * d;
    let     rstdStride = totalToks;
    let     probStride = batchSize * h * seqLen * seqLen;
    let     ffnStride = totalToks * f;
    let     actOff = layer * actStride;
    let     nextOff = ( layer + 1) * actStride;
    let     rstdOff = layer * rstdStride;
    let     probOff = layer * probStride;
    let     ffnOff = layer * ffnStride;
    let     w = K_WORKGROUP_WIDTH;

    // LN1
    out.Push( DispatchSpec::New(
        KernelKind::LayerNormFwd,
        totalToks,
        w,
        [totalToks, d, blk.ln1_gamma, blk.ln1_beta, actOff, actOff, rstdOff, 0, 0, 0, 0, 0],
        eps,
        &[BufSlot::LayerInput, BufSlot::Params, BufSlot::Ln1Out, BufSlot::Ln1Xhat, BufSlot::Ln1Rstd],
    ));
    // Q, K, V
    out.Push( DispatchSpec::New(
        KernelKind::LinearFwd,
        actStride,
        w,
        [totalToks, d, d, actOff, blk.wq, blk.bq, actOff, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::Ln1Out, BufSlot::Params, BufSlot::Q],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LinearFwd,
        actStride,
        w,
        [totalToks, d, d, actOff, blk.wk, blk.bk, actOff, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::Ln1Out, BufSlot::Params, BufSlot::K],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LinearFwd,
        actStride,
        w,
        [totalToks, d, d, actOff, blk.wv, blk.bv, actOff, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::Ln1Out, BufSlot::Params, BufSlot::V],
    ));
    // Causal Attention
    out.Push( DispatchSpec::New(
        KernelKind::AttnFwd,
        batchSize * h * seqLen,
        w,
        [batchSize, seqLen, d, h, actOff, probOff, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::Q, BufSlot::K, BufSlot::V, BufSlot::Probs, BufSlot::AttnOut],
    ));
    // Wo + residual -> HMid
    out.Push( DispatchSpec::New(
        KernelKind::LinearFwd,
        actStride,
        w,
        [totalToks, d, d, actOff, blk.wo, blk.bo, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::AttnOut, BufSlot::Params, BufSlot::ProjTmp],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::VecAdd,
        actStride,
        w,
        [actOff, 0, actOff, actStride, 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::LayerInput, BufSlot::ProjTmp, BufSlot::HMid],
    ));
    // LN2
    out.Push( DispatchSpec::New(
        KernelKind::LayerNormFwd,
        totalToks,
        w,
        [totalToks, d, blk.ln2_gamma, blk.ln2_beta, actOff, actOff, rstdOff, 0, 0, 0, 0, 0],
        eps,
        &[BufSlot::HMid, BufSlot::Params, BufSlot::Ln2Out, BufSlot::Ln2Xhat, BufSlot::Ln2Rstd],
    ));
    // FFN W1 -> ReLU -> W2 -> residual -> LayerInput[l+1]
    out.Push( DispatchSpec::New(
        KernelKind::LinearFwd,
        ffnStride,
        w,
        [totalToks, f, d, actOff, blk.w1, blk.b1, ffnOff, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::Ln2Out, BufSlot::Params, BufSlot::FfnPre],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::ReluFwd,
        ffnStride,
        w,
        [ffnOff, ffnOff, ffnStride, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::FfnPre, BufSlot::FfnAct],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LinearFwd,
        actStride,
        w,
        [totalToks, d, f, ffnOff, blk.w2, blk.b2, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::FfnAct, BufSlot::Params, BufSlot::ProjTmp],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::VecAdd,
        actStride,
        w,
        [actOff, 0, nextOff, actStride, 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::HMid, BufSlot::ProjTmp, BufSlot::LayerInput],
    ));
}

// Push backward layer passes
fn  PushBackwardLayerPasses(
    out: &mut Stash< DispatchSpec>,
    model: &PreparedDecoderModel,
    layer: u32,
    batchSize: u32,
    seqLen: u32,
)
{
    let     cfg = model.Config();
    let     blk = &model.Blocks()[layer];
    let     totalToks = batchSize * seqLen;
    let     d = cfg.model_width;
    let     h = cfg.num_heads;
    let     f = cfg.ffn_width;
    let     actStride = totalToks * d;
    let     rstdStride = totalToks;
    let     probStride = batchSize * h * seqLen * seqLen;
    let     ffnStride = totalToks * f;
    let     actOff = layer * actStride;
    let     rstdOff = layer * rstdStride;
    let     probOff = layer * probStride;
    let     ffnOff = layer * ffnStride;
    let     w = K_WORKGROUP_WIDTH;

    // FFN backward: gradNextH holds d(layerOut).
    out.Push( DispatchSpec::New(
        KernelKind::LinearBwdX,
        ffnStride,
        w,
        [totalToks, d, f, 0, blk.w2, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradNextH, BufSlot::Params, BufSlot::GradFfn],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LinearBwdW,
        d * f,
        w,
        [totalToks, d, f, 0, ffnOff, blk.w2, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradNextH, BufSlot::FfnAct, BufSlot::Grad],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LinearBwdB,
        d,
        w,
        [totalToks, d, 0, blk.b2, 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradNextH, BufSlot::Grad],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::ReluBwdInplace,
        ffnStride,
        w,
        [ffnOff, 0, ffnStride, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::FfnPre, BufSlot::GradFfn],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LinearBwdX,
        actStride,
        w,
        [totalToks, f, d, 0, blk.w1, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradFfn, BufSlot::Params, BufSlot::GradSub],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LinearBwdW,
        f * d,
        w,
        [totalToks, f, d, 0, actOff, blk.w1, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradFfn, BufSlot::Ln2Out, BufSlot::Grad],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LinearBwdB,
        f,
        w,
        [totalToks, f, 0, blk.b1, 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradFfn, BufSlot::Grad],
    ));
    // LN2 backward accumulates into gradNextH (yielding d(h_mid)).
    out.Push( DispatchSpec::New(
        KernelKind::LayerNormBwdStats,
        totalToks,
        w,
        [totalToks, d, blk.ln2_gamma, 0, actOff, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradSub, BufSlot::Ln2Xhat, BufSlot::Params, BufSlot::LnStats],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LayerNormBwdX,
        actStride,
        w,
        [totalToks, d, blk.ln2_gamma, 0, actOff, rstdOff, 0, 1, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradSub, BufSlot::Ln2Xhat, BufSlot::Params, BufSlot::Ln2Rstd, BufSlot::LnStats, BufSlot::GradNextH],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LayerNormBwdParams,
        d,
        w,
        [totalToks, d, 0, actOff, blk.ln2_gamma, blk.ln2_beta, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradSub, BufSlot::Ln2Xhat, BufSlot::Grad],
    ));

    // Attention backward: gradNextH holds d(h_mid).
    out.Push( DispatchSpec::New(
        KernelKind::LinearBwdX,
        actStride,
        w,
        [totalToks, d, d, 0, blk.wo, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradNextH, BufSlot::Params, BufSlot::GradSub],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LinearBwdW,
        d * d,
        w,
        [totalToks, d, d, 0, actOff, blk.wo, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradNextH, BufSlot::AttnOut, BufSlot::Grad],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LinearBwdB,
        d,
        w,
        [totalToks, d, 0, blk.bo, 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradNextH, BufSlot::Grad],
    ));

    out.Push( DispatchSpec::New(
        KernelKind::AttnBwdDScores,
        batchSize * h * seqLen,
        w,
        [batchSize, seqLen, d, h, actOff, probOff, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradSub, BufSlot::V, BufSlot::Probs, BufSlot::DProbs],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::AttnBwdQ,
        actStride,
        w,
        [batchSize, seqLen, d, h, actOff, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::DProbs, BufSlot::K, BufSlot::GradQ],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::AttnBwdKV,
        actStride,
        w,
        [batchSize, seqLen, d, h, actOff, probOff, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::Probs, BufSlot::DProbs, BufSlot::Q, BufSlot::GradSub, BufSlot::GradK, BufSlot::GradV],
    ));

    // Q/K/V linear backward into gradSub (overwrite on Q, accumulate on K and V)
    out.Push( DispatchSpec::New(
        KernelKind::LinearBwdX,
        actStride,
        w,
        [totalToks, d, d, 0, blk.wq, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradQ, BufSlot::Params, BufSlot::GradSub],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LinearBwdX,
        actStride,
        w,
        [totalToks, d, d, 0, blk.wk, 0, 1, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradK, BufSlot::Params, BufSlot::GradSub],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LinearBwdX,
        actStride,
        w,
        [totalToks, d, d, 0, blk.wv, 0, 1, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradV, BufSlot::Params, BufSlot::GradSub],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LinearBwdW,
        d * d,
        w,
        [totalToks, d, d, 0, actOff, blk.wq, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradQ, BufSlot::Ln1Out, BufSlot::Grad],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LinearBwdB,
        d,
        w,
        [totalToks, d, 0, blk.bq, 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradQ, BufSlot::Grad],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LinearBwdW,
        d * d,
        w,
        [totalToks, d, d, 0, actOff, blk.wk, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradK, BufSlot::Ln1Out, BufSlot::Grad],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LinearBwdB,
        d,
        w,
        [totalToks, d, 0, blk.bk, 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradK, BufSlot::Grad],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LinearBwdW,
        d * d,
        w,
        [totalToks, d, d, 0, actOff, blk.wv, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradV, BufSlot::Ln1Out, BufSlot::Grad],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LinearBwdB,
        d,
        w,
        [totalToks, d, 0, blk.bv, 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradV, BufSlot::Grad],
    ));

    // LN1 backward accumulates into gradNextH (yielding d(layerInput[l])).
    out.Push( DispatchSpec::New(
        KernelKind::LayerNormBwdStats,
        totalToks,
        w,
        [totalToks, d, blk.ln1_gamma, 0, actOff, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradSub, BufSlot::Ln1Xhat, BufSlot::Params, BufSlot::LnStats],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LayerNormBwdX,
        actStride,
        w,
        [totalToks, d, blk.ln1_gamma, 0, actOff, rstdOff, 0, 1, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradSub, BufSlot::Ln1Xhat, BufSlot::Params, BufSlot::Ln1Rstd, BufSlot::LnStats, BufSlot::GradNextH],
    ));
    out.Push( DispatchSpec::New(
        KernelKind::LayerNormBwdParams,
        d,
        w,
        [totalToks, d, 0, actOff, blk.ln1_gamma, blk.ln1_beta, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradSub, BufSlot::Ln1Xhat, BufSlot::Grad],
    ));
}

// Build decoder plan
fn  BuildDecoderPlan(
    model: &PreparedDecoderModel, batchSize: u32, seqLen: u32, lr: f32, includeTrain: bool,
) -> Buff< DispatchSpec>
{
    let     cfg = model.Config();
    let     totalToks = batchSize * seqLen;
    let     d = cfg.model_width;
    let     v = cfg.vocab_size;
    let     numLayers = cfg.num_layers;
    let     eps = cfg.layer_norm_eps;
    let     actStride = totalToks * d;
    let     logitsCount = totalToks * v;
    let     w = K_WORKGROUP_WIDTH;

    let     mut plan = Stash::WithCapacity( K_MAX_TRAIN_PASSES);

    // 1. Token + Position embedding -> LayerInput[0]
    plan.Push( DispatchSpec::New(
        KernelKind::EmbedFwd,
        actStride,
        w,
        [totalToks, seqLen, d, model.TokEmbOffset(), model.PosEmbOffset(), 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::Tokens, BufSlot::Params, BufSlot::LayerInput],
    ));

    // 2. Layers 0..L-1
    let     mut l = 0u32;
    while l < numLayers
    {
        PushForwardLayerPasses( &mut plan, model, l, batchSize, seqLen);
        l += 1;
    }

    // 3. Final LayerNorm + Vocab Projection
    let     finalOff = numLayers * actStride;
    plan.Push( DispatchSpec::New(
        KernelKind::LayerNormFwd,
        totalToks,
        w,
        [totalToks, d, model.LnFGammaOffset(), model.LnFBetaOffset(), finalOff, 0, 0, 0, 0, 0, 0, 0],
        eps,
        &[BufSlot::LayerInput, BufSlot::Params, BufSlot::LnfOut, BufSlot::LnfXhat, BufSlot::LnfRstd],
    ));
    plan.Push( DispatchSpec::New(
        KernelKind::LinearFwd,
        logitsCount,
        w,
        [totalToks, v, d, 0, model.WVocabOffset(), model.BVocabOffset(), 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::LnfOut, BufSlot::Params, BufSlot::Logits],
    ));

    if !includeTrain
    {
        return plan.IntoBuff();
    }

    // 4. Zero status + grad buffer
    plan.Push( DispatchSpec::New(
        KernelKind::FillZeroU32,
        4,
        w,
        [4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::Status],
    ));
    plan.Push( DispatchSpec::New(
        KernelKind::FillZero,
        model.TotalParams(),
        w,
        [model.TotalParams(), 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::Grad],
    ));

    // 5. Cross-entropy loss & logits gradient
    plan.Push( DispatchSpec::New(
        KernelKind::CrossEntropyRows,
        totalToks,
        w,
        [totalToks, v, K_IGNORE_TARGET, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::Logits, BufSlot::Targets, BufSlot::GradLogits, BufSlot::RowLoss, BufSlot::Status],
    ));
    plan.Push( DispatchSpec::New(
        KernelKind::CrossEntropyReduce,
        1,
        1,
        [totalToks, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::RowLoss, BufSlot::Status],
    ));
    plan.Push( DispatchSpec::New(
        KernelKind::CrossEntropyScale,
        logitsCount,
        w,
        [logitsCount, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradLogits, BufSlot::Status],
    ));

    // 6. Unembed + Final LN backward
    plan.Push( DispatchSpec::New(
        KernelKind::LinearBwdX,
        actStride,
        w,
        [totalToks, v, d, 0, model.WVocabOffset(), 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradLogits, BufSlot::Params, BufSlot::GradH],
    ));
    plan.Push( DispatchSpec::New(
        KernelKind::LinearBwdW,
        v * d,
        w,
        [totalToks, v, d, 0, 0, model.WVocabOffset(), 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradLogits, BufSlot::LnfOut, BufSlot::Grad],
    ));
    plan.Push( DispatchSpec::New(
        KernelKind::LinearBwdB,
        v,
        w,
        [totalToks, v, 0, model.BVocabOffset(), 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradLogits, BufSlot::Grad],
    ));
    plan.Push( DispatchSpec::New(
        KernelKind::LayerNormBwdStats,
        totalToks,
        w,
        [totalToks, d, model.LnFGammaOffset(), 0, 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradH, BufSlot::LnfXhat, BufSlot::Params, BufSlot::LnStats],
    ));
    plan.Push( DispatchSpec::New(
        KernelKind::LayerNormBwdX,
        actStride,
        w,
        [totalToks, d, model.LnFGammaOffset(), 0, 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradH, BufSlot::LnfXhat, BufSlot::Params, BufSlot::LnfRstd, BufSlot::LnStats, BufSlot::GradNextH],
    ));
    plan.Push( DispatchSpec::New(
        KernelKind::LayerNormBwdParams,
        d,
        w,
        [totalToks, d, 0, 0, model.LnFGammaOffset(), model.LnFBetaOffset(), 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradH, BufSlot::LnfXhat, BufSlot::Grad],
    ));

    // 7. Reverse layers L-1..0
    let     mut layer = numLayers;
    while layer > 0
    {
        layer -= 1;
        PushBackwardLayerPasses( &mut plan, model, layer, batchSize, seqLen);
    }

    // 8. Embedding backward
    plan.Push( DispatchSpec::New(
        KernelKind::EmbedTokBwd,
        v * d,
        w,
        [totalToks, v, d, model.TokEmbOffset(), 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::Tokens, BufSlot::GradNextH, BufSlot::Grad],
    ));
    plan.Push( DispatchSpec::New(
        KernelKind::EmbedPosBwd,
        seqLen * d,
        w,
        [batchSize, seqLen, d, model.PosEmbOffset(), 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::GradNextH, BufSlot::Grad],
    ));

    // 9. Candidate SGD update + finiteness check
    plan.Push( DispatchSpec::New(
        KernelKind::SgdCandidate,
        model.TotalParams(),
        w,
        [model.TotalParams(), 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        lr,
        &[BufSlot::Params, BufSlot::Grad, BufSlot::Candidate, BufSlot::Status],
    ));

    return plan.IntoBuff();
}

// Build infer token plan
fn  BuildInferTokenPlan(
    model: &PreparedDecoderModel, token: u32, pos: u32,
) -> Buff< DispatchSpec>
{
    let     cfg = model.Config();
    let     d = cfg.model_width;
    let     h = cfg.num_heads;
    let     f = cfg.ffn_width;
    let     v = cfg.vocab_size;
    let     cap = cfg.context_len;
    let     eps = cfg.layer_norm_eps;
    let     blocks = model.Blocks();
    let     w = K_WORKGROUP_WIDTH;

    let     mut plan = Stash::WithCapacity( K_MAX_TOKEN_PASSES);

    plan.Push( DispatchSpec::New(
        KernelKind::KvEmbedTok,
        d,
        w,
        [token, pos, d, model.TokEmbOffset(), model.PosEmbOffset(), 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::Params, BufSlot::LayerInput],
    ));

    let     mut l = 0u32;
    while l < cfg.num_layers
    {
        let     blk = blocks[l];
        let     kvLayerOff = l * cap * d + pos * d;
        let     kvLayerBase = l * cap * d;

        plan.Push( DispatchSpec::New(
            KernelKind::LayerNormFwd,
            1,
            w,
            [1, d, blk.ln1_gamma, blk.ln1_beta, 0, 0, 0, 0, 0, 0, 0, 0],
            eps,
            &[BufSlot::LayerInput, BufSlot::Params, BufSlot::Ln1Out, BufSlot::Ln1Xhat, BufSlot::Ln1Rstd],
        ));
        plan.Push( DispatchSpec::New(
            KernelKind::LinearFwd,
            d,
            w,
            [1, d, d, 0, blk.wq, blk.bq, 0, 0, 0, 0, 0, 0],
            0.0,
            &[BufSlot::Ln1Out, BufSlot::Params, BufSlot::Q],
        ));
        plan.Push( DispatchSpec::New(
            KernelKind::LinearFwd,
            d,
            w,
            [1, d, d, 0, blk.wk, blk.bk, kvLayerOff, 0, 0, 0, 0, 0],
            0.0,
            &[BufSlot::Ln1Out, BufSlot::Params, BufSlot::KCache],
        ));
        plan.Push( DispatchSpec::New(
            KernelKind::LinearFwd,
            d,
            w,
            [1, d, d, 0, blk.wv, blk.bv, kvLayerOff, 0, 0, 0, 0, 0],
            0.0,
            &[BufSlot::Ln1Out, BufSlot::Params, BufSlot::VCache],
        ));
        plan.Push( DispatchSpec::New(
            KernelKind::KvAttnScores,
            h,
            w,
            [kvLayerBase, pos, cap, d, h, 0, 0, 0, 0, 0, 0, 0],
            0.0,
            &[BufSlot::Q, BufSlot::KCache, BufSlot::InferScores],
        ));
        plan.Push( DispatchSpec::New(
            KernelKind::KvAttnOut,
            d,
            w,
            [kvLayerBase, pos, cap, d, h, 0, 0, 0, 0, 0, 0, 0],
            0.0,
            &[BufSlot::InferScores, BufSlot::VCache, BufSlot::AttnOut],
        ));
        plan.Push( DispatchSpec::New(
            KernelKind::LinearFwd,
            d,
            w,
            [1, d, d, 0, blk.wo, blk.bo, 0, 0, 0, 0, 0, 0],
            0.0,
            &[BufSlot::AttnOut, BufSlot::Params, BufSlot::ProjTmp],
        ));
        plan.Push( DispatchSpec::New(
            KernelKind::VecAdd,
            d,
            w,
            [0, 0, 0, d, 0, 0, 0, 0, 0, 0, 0, 0],
            0.0,
            &[BufSlot::LayerInput, BufSlot::ProjTmp, BufSlot::HMid],
        ));
        plan.Push( DispatchSpec::New(
            KernelKind::LayerNormFwd,
            1,
            w,
            [1, d, blk.ln2_gamma, blk.ln2_beta, 0, 0, 0, 0, 0, 0, 0, 0],
            eps,
            &[BufSlot::HMid, BufSlot::Params, BufSlot::Ln2Out, BufSlot::Ln2Xhat, BufSlot::Ln2Rstd],
        ));
        plan.Push( DispatchSpec::New(
            KernelKind::LinearFwd,
            f,
            w,
            [1, f, d, 0, blk.w1, blk.b1, 0, 0, 0, 0, 0, 0],
            0.0,
            &[BufSlot::Ln2Out, BufSlot::Params, BufSlot::FfnPre],
        ));
        plan.Push( DispatchSpec::New(
            KernelKind::ReluFwd,
            f,
            w,
            [0, 0, f, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            0.0,
            &[BufSlot::FfnPre, BufSlot::FfnAct],
        ));
        plan.Push( DispatchSpec::New(
            KernelKind::LinearFwd,
            d,
            w,
            [1, d, f, 0, blk.w2, blk.b2, 0, 0, 0, 0, 0, 0],
            0.0,
            &[BufSlot::FfnAct, BufSlot::Params, BufSlot::ProjTmp],
        ));
        plan.Push( DispatchSpec::New(
            KernelKind::VecAdd,
            d,
            w,
            [0, 0, 0, d, 0, 0, 0, 0, 0, 0, 0, 0],
            0.0,
            &[BufSlot::HMid, BufSlot::ProjTmp, BufSlot::LayerInput],
        ));
        l += 1;
    }

    plan.Push( DispatchSpec::New(
        KernelKind::LayerNormFwd,
        1,
        w,
        [1, d, model.LnFGammaOffset(), model.LnFBetaOffset(), 0, 0, 0, 0, 0, 0, 0, 0],
        eps,
        &[BufSlot::LayerInput, BufSlot::Params, BufSlot::LnfOut, BufSlot::LnfXhat, BufSlot::LnfRstd],
    ));
    plan.Push( DispatchSpec::New(
        KernelKind::LinearFwd,
        v,
        w,
        [1, v, d, 0, model.WVocabOffset(), model.BVocabOffset(), 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::LnfOut, BufSlot::Params, BufSlot::Logits],
    ));
    plan.Push( DispatchSpec::New(
        KernelKind::KvArgmaxLogits,
        1,
        1,
        [v, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        0.0,
        &[BufSlot::Logits, BufSlot::InferArgmax],
    ));

    return plan.IntoBuff();
}

//-------------------------------------------------------------------------------------------------
// CUDA Training Session

/// Borrows the CUDA engine and owns the stream, model, device parameters, and training scratch buffers.
pub struct CudaDecoderTrainingSession< 'a>
{
    // Stream drops first so pending GPU work finishes before freeing device buffers/program.
    _Stream:               CudaStream< 'a>,
    _Engine:               &'a CudaOxideEngine,
    _Program:              CudaProgram,
    _Model:                PreparedDecoderModel,
    _LiveParams:           CudaBuffer,
    _CandidateParams:      CudaBuffer,
    _Grad:                 CudaBuffer,
    _Tokens:               CudaBuffer,
    _Targets:              CudaBuffer,
    _LayerInput:           CudaBuffer,
    _Ln1Out:               CudaBuffer,
    _Ln1Xhat:              CudaBuffer,
    _Ln1Rstd:              CudaBuffer,
    _Q:                    CudaBuffer,
    _K:                    CudaBuffer,
    _V:                    CudaBuffer,
    _Probs:                CudaBuffer,
    _DProbs:               CudaBuffer,
    _AttnOut:              CudaBuffer,
    _HMid:                 CudaBuffer,
    _Ln2Out:               CudaBuffer,
    _Ln2Xhat:              CudaBuffer,
    _Ln2Rstd:              CudaBuffer,
    _FfnPre:               CudaBuffer,
    _FfnAct:               CudaBuffer,
    _LnfOut:               CudaBuffer,
    _LnfXhat:              CudaBuffer,
    _LnfRstd:              CudaBuffer,
    _Logits:               CudaBuffer,
    _ProjTmp:              CudaBuffer,
    _GradH:                CudaBuffer,
    _GradNextH:            CudaBuffer,
    _GradSub:              CudaBuffer,
    _GradQ:                CudaBuffer,
    _GradK:                CudaBuffer,
    _GradV:                CudaBuffer,
    _GradFfn:              CudaBuffer,
    _GradLogits:           CudaBuffer,
    _LnStats:              CudaBuffer,
    _RowLoss:              CudaBuffer,
    _Status:               CudaBuffer,
    _Step:                 u64,
    _Revision:             u64,
    _Cursor:               u32,
    _RngState:             u64,
    _LastLoss:             f32,
    _HostToDeviceBytes:    u64,
    _DeviceToHostBytes:    u64,
    _ResidentDeviceBytes:  u64,
    _SubmittedBatches:     u64,
    _LastStepNanos:        u64,
}

impl< 'a> CudaDecoderTrainingSession< 'a>
{
    // Construct from run
    pub fn  NewFromRun( engine: &'a CudaOxideEngine, run: &DecoderRun) -> Result< Self, LabyrinthError>
    {
        let     model = run.Model().clone();
        let     cfg = model.Config();
        let     stream = CudaStream::New( engine).map_err( MapSwarmErr)?;
        let     program = engine
            .CompileCudaModule( "labyrinth_decoder_cuda", K_DECODER_CUDA_SOURCE)
            .map_err( MapSwarmErr)?;

        let     maxToks = cfg.batch_size * cfg.context_len;
        let     actLen = maxToks * cfg.model_width;
        let     probLen = cfg.batch_size * cfg.num_heads * cfg.context_len * cfg.context_len;
        let     ffnLen = maxToks * cfg.ffn_width;
        let     logitsLen = maxToks * cfg.vocab_size;
        let     layers = cfg.num_layers;
        let     rw = BufferUsage::ReadWrite();

        let     mut resident = 0u64;
        let     mut allocF32 = |label: &str, count: u32| -> Result< CudaBuffer, LabyrinthError> {
            let     bytes = ( count as usize).max( 1) * 4;
            resident += bytes as u64;
            return <CudaOxideEngine as IComputeBackend>::CreateBuffer( engine, label, bytes, rw)
                .map_err( MapSwarmErr);
        };

        let     paramBytes = F32SliceToBytes( run.Params());
        let     liveParams = allocF32( "dec.live_params", model.TotalParams())?;
        engine.WriteBuffer( &liveParams, paramBytes.Arr()).map_err( MapSwarmErr)?;
        let     candParams = allocF32( "dec.cand_params", model.TotalParams())?;
        engine.WriteBuffer( &candParams, paramBytes.Arr()).map_err( MapSwarmErr)?;

        let     session = Self {
            _Stream:               stream,
            _Engine:               engine,
            _Program:              program,
            _LiveParams:           liveParams,
            _CandidateParams:      candParams,
            _Grad:                 allocF32( "dec.grad", model.TotalParams())?,
            _Tokens:               allocF32( "dec.tokens", maxToks)?,
            _Targets:              allocF32( "dec.targets", maxToks)?,
            _LayerInput:           allocF32( "dec.layer_input", ( layers + 1) * actLen)?,
            _Ln1Out:               allocF32( "dec.ln1_out", layers * actLen)?,
            _Ln1Xhat:              allocF32( "dec.ln1_xhat", layers * actLen)?,
            _Ln1Rstd:              allocF32( "dec.ln1_rstd", layers * maxToks)?,
            _Q:                    allocF32( "dec.q", layers * actLen)?,
            _K:                    allocF32( "dec.k", layers * actLen)?,
            _V:                    allocF32( "dec.v", layers * actLen)?,
            _Probs:                allocF32( "dec.probs", layers * probLen)?,
            _DProbs:               allocF32( "dec.dprobs", probLen)?,
            _AttnOut:              allocF32( "dec.attn_out", layers * actLen)?,
            _HMid:                 allocF32( "dec.h_mid", layers * actLen)?,
            _Ln2Out:               allocF32( "dec.ln2_out", layers * actLen)?,
            _Ln2Xhat:              allocF32( "dec.ln2_xhat", layers * actLen)?,
            _Ln2Rstd:              allocF32( "dec.ln2_rstd", layers * maxToks)?,
            _FfnPre:               allocF32( "dec.ffn_pre", layers * ffnLen)?,
            _FfnAct:               allocF32( "dec.ffn_act", layers * ffnLen)?,
            _LnfOut:               allocF32( "dec.lnf_out", actLen)?,
            _LnfXhat:              allocF32( "dec.lnf_xhat", actLen)?,
            _LnfRstd:              allocF32( "dec.lnf_rstd", maxToks)?,
            _Logits:               allocF32( "dec.logits", logitsLen)?,
            _ProjTmp:              allocF32( "dec.proj_tmp", actLen)?,
            _GradH:                allocF32( "dec.grad_h", actLen)?,
            _GradNextH:            allocF32( "dec.grad_next_h", actLen)?,
            _GradSub:              allocF32( "dec.grad_sub", actLen)?,
            _GradQ:                allocF32( "dec.grad_q", actLen)?,
            _GradK:                allocF32( "dec.grad_k", actLen)?,
            _GradV:                allocF32( "dec.grad_v", actLen)?,
            _GradFfn:              allocF32( "dec.grad_ffn", ffnLen)?,
            _GradLogits:           allocF32( "dec.grad_logits", logitsLen)?,
            _LnStats:              allocF32( "dec.ln_stats", maxToks * 2)?,
            _RowLoss:              allocF32( "dec.row_loss", maxToks)?,
            _Status:               allocF32( "dec.status", 4)?,
            _Model:                model,
            _Step:                 run.StepCount(),
            _Revision:             run.Revision(),
            _Cursor:               run.Cursor(),
            _RngState:             run.RngState(),
            _LastLoss:             run.LastLoss(),
            _HostToDeviceBytes:    ( paramBytes.Len() as u64) * 2,
            _DeviceToHostBytes:    0,
            _ResidentDeviceBytes:  resident,
            _SubmittedBatches:     0,
            _LastStepNanos:        0,
        };
        return Ok( session);
    }

    #[inline]
    pub fn  Model( &self) -> &PreparedDecoderModel
    {
        return &self._Model;
    }

    #[inline]
    pub fn  Telemetry( &self) -> GpuStepTelemetry
    {
        return GpuStepTelemetry {
            step_count:            self._Step,
            revision:              self._Revision,
            cursor:                self._Cursor,
            last_loss:             self._LastLoss,
            host_to_device_bytes:  self._HostToDeviceBytes,
            device_to_host_bytes:  self._DeviceToHostBytes,
            resident_device_bytes: self._ResidentDeviceBytes,
            submitted_batches:     self._SubmittedBatches,
            last_step_nanos:       self._LastStepNanos,
        };
    }

    // Export parameters
    pub fn  ExportParams( &mut self) -> Result< Buff< f32>, LabyrinthError>
    {
        self._Stream.Synchronize().map_err( MapSwarmErr)?;
        let     count = self._Model.TotalParams() as usize;
        let     out = self._Engine.ReadbackF32( &self._LiveParams, count).map_err( MapSwarmErr)?;
        self._DeviceToHostBytes += ( count * 4) as u64;
        return Ok( out);
    }

    // Export gradient
    pub fn  ExportGrad( &mut self) -> Result< Buff< f32>, LabyrinthError>
    {
        self._Stream.Synchronize().map_err( MapSwarmErr)?;
        let     count = self._Model.TotalParams() as usize;
        let     out = self._Engine.ReadbackF32( &self._Grad, count).map_err( MapSwarmErr)?;
        self._DeviceToHostBytes += ( count * 4) as u64;
        return Ok( out);
    }

    fn  BufferRef( &self, slot: BufSlot) -> &CudaBuffer
    {
        return match slot
        {
            BufSlot::Params => &self._LiveParams,
            BufSlot::Candidate => &self._CandidateParams,
            BufSlot::Grad => &self._Grad,
            BufSlot::Tokens => &self._Tokens,
            BufSlot::Targets => &self._Targets,
            BufSlot::LayerInput => &self._LayerInput,
            BufSlot::Ln1Out => &self._Ln1Out,
            BufSlot::Ln1Xhat => &self._Ln1Xhat,
            BufSlot::Ln1Rstd => &self._Ln1Rstd,
            BufSlot::Q => &self._Q,
            BufSlot::K => &self._K,
            BufSlot::V => &self._V,
            BufSlot::Probs => &self._Probs,
            BufSlot::DProbs => &self._DProbs,
            BufSlot::AttnOut => &self._AttnOut,
            BufSlot::HMid => &self._HMid,
            BufSlot::Ln2Out => &self._Ln2Out,
            BufSlot::Ln2Xhat => &self._Ln2Xhat,
            BufSlot::Ln2Rstd => &self._Ln2Rstd,
            BufSlot::FfnPre => &self._FfnPre,
            BufSlot::FfnAct => &self._FfnAct,
            BufSlot::LnfOut => &self._LnfOut,
            BufSlot::LnfXhat => &self._LnfXhat,
            BufSlot::LnfRstd => &self._LnfRstd,
            BufSlot::Logits => &self._Logits,
            BufSlot::ProjTmp => &self._ProjTmp,
            BufSlot::GradH => &self._GradH,
            BufSlot::GradNextH => &self._GradNextH,
            BufSlot::GradSub => &self._GradSub,
            BufSlot::GradQ => &self._GradQ,
            BufSlot::GradK => &self._GradK,
            BufSlot::GradV => &self._GradV,
            BufSlot::GradFfn => &self._GradFfn,
            BufSlot::GradLogits => &self._GradLogits,
            BufSlot::LnStats => &self._LnStats,
            BufSlot::RowLoss => &self._RowLoss,
            BufSlot::Status => &self._Status,
            BufSlot::KCache | BufSlot::VCache | BufSlot::InferScores | BufSlot::InferArgmax => &self._Status,
        };
    }

    // Launch plan async
    fn  LaunchPlanAsync( &self, plan: Arr< '_, DispatchSpec>) -> Result< (), LabyrinthError>
    {
        let     mut launchErr = Ok( ());
        USeg::FromLen( plan.Len()).Span( |idx| {
            let     spec = &plan[idx];
            if let Err( err) = self.LaunchSingle( spec)
            {
                launchErr = Err( err);
                return false;
            }
            return true;
        });
        launchErr?;
        self._Stream.RecordEvent().map_err( MapSwarmErr)?;
        return Ok( ());
    }

    // Launch single
    fn  LaunchSingle( &self, spec: &DispatchSpec) -> Result< (), LabyrinthError>
    {
        let     entry = KernelEntryName( spec.kind);
        let     func = self._Program.Function( entry).map_err( MapSwarmErr)?;
        let     u = spec.meta_u;
        let     b0 = self.BufferRef( spec.bufs[0]);
        let     b1 = self.BufferRef( spec.bufs[1]);
        let     b2 = self.BufferRef( spec.bufs[2]);
        let     b3 = self.BufferRef( spec.bufs[3]);
        let     b4 = self.BufferRef( spec.bufs[4]);
        let     b5 = self.BufferRef( spec.bufs[5]);

        let     res = match spec.kind
        {
            KernelKind::FillZero | KernelKind::FillZeroU32 => unsafe {
                let     args = [CudaArg::Buffer( b0), CudaArg::U32( u[0])];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::EmbedFwd => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::EmbedTokBwd => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]), CudaArg::U32( u[3]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::EmbedPosBwd => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]), CudaArg::U32( u[3]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::LayerNormFwd => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::Buffer( b3), CudaArg::Buffer( b4),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]), CudaArg::U32( u[5]),
                    CudaArg::U32( u[6]), CudaArg::F32( spec.meta_f),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::LayerNormBwdStats => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::Buffer( b3),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::LayerNormBwdX => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::Buffer( b3), CudaArg::Buffer( b4), CudaArg::Buffer( b5),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]), CudaArg::U32( u[5]),
                    CudaArg::U32( u[6]), CudaArg::U32( u[7]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::LayerNormBwdParams => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]), CudaArg::U32( u[5]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::LinearFwd => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]), CudaArg::U32( u[5]), CudaArg::U32( u[6]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::LinearBwdX => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]), CudaArg::U32( u[5]), CudaArg::U32( u[6]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::LinearBwdW => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]), CudaArg::U32( u[5]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::LinearBwdB => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]), CudaArg::U32( u[3]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::ReluFwd | KernelKind::ReluBwdInplace => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::VecAdd => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]), CudaArg::U32( u[3]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::AttnFwd => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::Buffer( b3), CudaArg::Buffer( b4),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]), CudaArg::U32( u[5]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::AttnBwdDScores => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::Buffer( b3),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]), CudaArg::U32( u[5]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::AttnBwdQ => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::AttnBwdKV => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::Buffer( b3), CudaArg::Buffer( b4), CudaArg::Buffer( b5),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]), CudaArg::U32( u[5]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::CrossEntropyRows => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::Buffer( b3), CudaArg::Buffer( b4),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::CrossEntropyReduce => unsafe {
                let     args = [CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::U32( u[0])];
                self._Stream.Launch( &func, ( 1, 1, 1), ( 1, 1, 1), Arr::from( &args))
            },
            KernelKind::CrossEntropyScale => unsafe {
                let     args = [CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::U32( u[0])];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::SgdCandidate => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::Buffer( b3), CudaArg::U32( u[0]), CudaArg::F32( spec.meta_f),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::KvEmbedTok | KernelKind::KvAttnScores | KernelKind::KvAttnOut | KernelKind::KvArgmaxLogits => Ok( ()),
        };
        return res.map_err( MapSwarmErr);
    }

    // Forward logits
    pub fn  ForwardLogits(
        &mut self, tokens: Arr< '_, u32>, batchSize: u32, seqLen: u32,
    ) -> Result< Buff< f32>, LabyrinthError>
    {
        let     cfg = self._Model.Config();
        if batchSize == 0 || batchSize > cfg.batch_size || seqLen == 0 || seqLen > cfg.context_len
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Forward batchSize/seqLen out of prepared decoder bounds",
            ));
        }
        let     totalToks = batchSize * seqLen;
        if tokens.Len() != totalToks
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::ElementCountMismatch,
                "Forward token count does not match batchSize * seqLen",
            ));
        }
        ValidateTokens( tokens, cfg.vocab_size, false)?;

        let     tokBytes = U32SliceToBytes( tokens);
        self._Engine.WriteBuffer( &self._Tokens, tokBytes.Arr()).map_err( MapSwarmErr)?;
        self._HostToDeviceBytes += tokBytes.Len() as u64;

        let     plan = BuildDecoderPlan( &self._Model, batchSize, seqLen, cfg.learning_rate, false);
        self.LaunchPlanAsync( plan.Arr())?;
        self._Stream.Synchronize().map_err( MapSwarmErr)?;

        let     logitsCount = ( totalToks * cfg.vocab_size) as usize;
        let     logits = self._Engine.ReadbackF32( &self._Logits, logitsCount).map_err( MapSwarmErr)?;
        self._DeviceToHostBytes += ( logitsCount * 4) as u64;
        return Ok( logits);
    }

    // Submit step
    pub fn  SubmitStep(
        &mut self,
        tokens: Arr< '_, u32>,
        targets: Arr< '_, u32>,
        batchSize: u32,
        seqLen: u32,
        learningRate: Option< f32>,
    ) -> Result< (), LabyrinthError>
    {
        let     cfg = self._Model.Config();
        if batchSize == 0 || batchSize > cfg.batch_size || seqLen == 0 || seqLen > cfg.context_len
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Training step batchSize/seqLen out of prepared decoder bounds",
            ));
        }
        let     totalToks = batchSize * seqLen;
        if tokens.Len() != totalToks || targets.Len() != totalToks
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::ElementCountMismatch,
                "Training token/target count does not match batchSize * seqLen",
            ));
        }
        ValidateTokens( tokens, cfg.vocab_size, false)?;
        ValidateTokens( targets, cfg.vocab_size, true)?;

        let     lr = learningRate.unwrap_or( cfg.learning_rate);
        if !lr.is_finite() || lr <= 0.0
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::NonFiniteValue,
                "Learning rate must be finite and strictly positive",
            ));
        }

        let     tokBytes = U32SliceToBytes( tokens);
        let     tgtBytes = U32SliceToBytes( targets);
        self._Engine.WriteBuffer( &self._Tokens, tokBytes.Arr()).map_err( MapSwarmErr)?;
        self._Engine.WriteBuffer( &self._Targets, tgtBytes.Arr()).map_err( MapSwarmErr)?;
        self._HostToDeviceBytes += ( tokBytes.Len() + tgtBytes.Len()) as u64;

        let     plan = BuildDecoderPlan( &self._Model, batchSize, seqLen, lr, true);
        self._SubmittedBatches += 1;
        return self.LaunchPlanAsync( plan.Arr());
    }

    // Poll decoded
    fn  PollDecoded( &mut self, cancelled: bool) -> PollStatus< Result< ( f32, u32), LabyrinthError>>
    {
        return match self._Stream.QueryEvent()
        {
            Ok( false) => PollStatus::Pending,
            Ok( true) => {
                let     status = match self._Engine.ReadbackU32( &self._Status, 4)
                {
                    Ok( s) => s,
                    Err( err) => return PollStatus::CompletedErr( Err( MapSwarmErr( err))),
                };
                self._DeviceToHostBytes += 16;
                let     ( loss, valid, flags) = DecodeStatusU32( status.Arr());
                match CheckStatusResult( loss, valid, flags, cancelled)
                {
                    Ok( ok) => PollStatus::CompletedErr( Ok( ok)),
                    Err( err) => PollStatus::CompletedErr( Err( err)),
                }
            }
            Err( err) => PollStatus::CompletedErr( Err( MapSwarmErr( err))),
        };
    }

    // Commit candidate
    pub fn  CommitCandidate(
        &mut self, loss: f32, nextCursor: u32, nextRngState: u64,
    )
    {
        core::mem::swap( &mut self._LiveParams, &mut self._CandidateParams);
        self._Step += 1;
        self._Revision += 1;
        self._Cursor = nextCursor;
        self._RngState = nextRngState;
        self._LastLoss = loss;
    }

    // Train step
    pub fn  TrainStep(
        &mut self,
        tokens: Arr< '_, u32>,
        targets: Arr< '_, u32>,
        batchSize: u32,
        seqLen: u32,
        nextCursor: u32,
        learningRate: Option< f32>,
    ) -> Result< DecoderStepReport, LabyrinthError>
    {
        let     start = Instant::now();
        self.SubmitStep( tokens, targets, batchSize, seqLen, learningRate)?;
        self._Stream.Synchronize().map_err( MapSwarmErr)?;
        let     status = self._Engine.ReadbackU32( &self._Status, 4).map_err( MapSwarmErr)?;
        self._DeviceToHostBytes += 16;
        let     ( loss, validCount, flags) = DecodeStatusU32( status.Arr());
        let     ( meanLoss, validTokens) = CheckStatusResult( loss, validCount, flags, false)?;
        self.CommitCandidate( meanLoss, nextCursor, self._RngState);
        self._LastStepNanos = start.elapsed().as_nanos() as u64;

        return Ok( DecoderStepReport {
            revision:      self._Revision,
            step:          self._Step,
            loss:          meanLoss,
            valid_tokens:  validTokens,
            cursor:        self._Cursor,
            rng_state:     self._RngState,
            stop_reason:   DecoderStopReason::Completed,
            backend_label: "CudaOxide",
        });
    }

    // Wait for submitted device work to complete
    pub fn  Synchronize( &self) -> Result< (), LabyrinthError>
    {
        return self._Stream.Synchronize().map_err( MapSwarmErr);
    }

    // Probe device non finite SGD rejects candidate
    #[cfg( feature = "tests")]
    pub fn  ProbeDeviceNonFiniteSgdRejectsCandidate( &mut self) -> Result< (), LabyrinthError>
    {
        let     nanBytes = f32::NAN.to_ne_bytes();
        self._Engine.WriteBuffer( &self._Grad, Arr::from( &nanBytes)).map_err( MapSwarmErr)?;
        let     totalParams = self._Model.TotalParams();
        let     plan = [
            DispatchSpec::New(
                KernelKind::FillZeroU32,
                4,
                K_WORKGROUP_WIDTH,
                [4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
                0.0,
                &[BufSlot::Status],
            ),
            DispatchSpec::New(
                KernelKind::SgdCandidate,
                totalParams,
                K_WORKGROUP_WIDTH,
                [totalParams, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
                0.1,
                &[BufSlot::Params, BufSlot::Grad, BufSlot::Candidate, BufSlot::Status],
            ),
        ];
        self.LaunchPlanAsync( Arr::from( &plan))?;
        self._Stream.Synchronize().map_err( MapSwarmErr)?;
        let     status = self._Engine.ReadbackU32( &self._Status, 4).map_err( MapSwarmErr)?;
        let     flags = status[3];
        let     _ = CheckStatusResult( 1.0, 1, flags, false)?;
        return Ok( ());
    }
}

//-------------------------------------------------------------------------------------------------
// CUDA IStagedWork Batch Slot

/// Exclusively borrows a CUDA training session and owns the staged token and target batches.
pub struct CudaDecoderBatchSlot< 'a, 'b>
{
    _Session:         &'b mut CudaDecoderTrainingSession< 'a>,
    _Tokens:          Buff< u32>,
    _Targets:         Buff< u32>,
    _BatchSize:       u32,
    _SeqLen:          u32,
    _NextCursor:      u32,
    _LearningRate:    Option< f32>,
    _Cancel:          Option< &'b CancellationToken>,
    _State:           SlotState,
    _CancelRequested: bool,
    _StagedLoss:      f32,
    _StagedValid:     u32,
    _Start:           Instant,
}

impl< 'a, 'b> CudaDecoderBatchSlot< 'a, 'b>
{
    // Construct CudaDecoderBatchSlot
    pub fn  New(
        session: &'b mut CudaDecoderTrainingSession< 'a>,
        tokens: Arr< '_, u32>,
        targets: Arr< '_, u32>,
        nextCursor: u32,
    ) -> Self
    {
        let     cfg = *session.Model().Config();
        return Self {
            _Session:         session,
            _Tokens:          Buff::FromArr( tokens),
            _Targets:         Buff::FromArr( targets),
            _BatchSize:       cfg.batch_size,
            _SeqLen:          cfg.context_len,
            _NextCursor:      nextCursor,
            _LearningRate:    None,
            _Cancel:          None,
            _State:           SlotState::Idle,
            _CancelRequested: false,
            _StagedLoss:      0.0,
            _StagedValid:     0,
            _Start:           Instant::now(),
        };
    }

    // Construct with cancel
    pub fn  WithCancel( mut self, token: &'b CancellationToken) -> Self
    {
        self._Cancel = Some( token);
        return self;
    }

    // Construct with learning rate
    pub fn  WithLearningRate( mut self, lr: f32) -> Self
    {
        self._LearningRate = Some( lr);
        return self;
    }

    pub fn  Session( &self) -> &CudaDecoderTrainingSession< 'a>
    {
        return self._Session;
    }

    pub fn  LastReport( &self) -> Option< DecoderStepReport>
    {
        if self._State != SlotState::Idle
        {
            return None;
        }
        return Some( DecoderStepReport {
            revision:      self._Session._Revision,
            step:          self._Session._Step,
            loss:          self._Session._LastLoss,
            valid_tokens:  self._StagedValid,
            cursor:        self._Session._Cursor,
            rng_state:     self._Session._RngState,
            stop_reason:   DecoderStopReason::Completed,
            backend_label: "CudaOxide",
        });
    }
}

impl IStagedWork for CudaDecoderBatchSlot< '_, '_>
{
    type Error = LabyrinthError;

    fn  CanSubmit( &self) -> bool
    {
        return self._State == SlotState::Idle;
    }

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), LabyrinthError>
    {
        if self._State != SlotState::Idle
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "CudaDecoderBatchSlot can only submit when Idle",
            ));
        }
        if self._Cancel.is_some_and( |token| token.IsCancelled())
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::Cancelled,
                "CUDA batch cancelled before submit",
            ));
        }
        self._CancelRequested = false;
        self._Start = Instant::now();
        self._Session.SubmitStep(
            self._Tokens.Arr(),
            self._Targets.Arr(),
            self._BatchSize,
            self._SeqLen,
            self._LearningRate,
        )?;
        self._State = SlotState::Pending;
        return Ok( ());
    }

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< LabyrinthError>
    {
        if self._State != SlotState::Pending
        {
            return PollStatus::CompletedErr( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "CudaDecoderBatchSlot polled when not Pending",
            ));
        }
        let     cancelled = self._CancelRequested
            || self._Cancel.is_some_and( |c| c.IsCancelled());
        return match self._Session.PollDecoded( cancelled)
        {
            PollStatus::Pending => PollStatus::Pending,
            PollStatus::CompletedErr( Ok( ( loss, valid))) => {
                self._StagedLoss = loss;
                self._StagedValid = valid;
                self._State = SlotState::Ready;
                PollStatus::CompletedOk
            }
            PollStatus::CompletedErr( Err( err)) => {
                self._State = SlotState::Failed;
                PollStatus::CompletedErr( err)
            }
            PollStatus::CompletedOk => unreachable!(),
        };
    }

    // Request cancellation of pending work
    fn  CancelPending( &mut self)
    {
        if self._State == SlotState::Pending
        {
            self._CancelRequested = true;
        }
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), LabyrinthError>
    {
        if self._State != SlotState::Ready
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "CudaDecoderBatchSlot cannot publish before Ready",
            ));
        }
        if self._CancelRequested || self._Cancel.is_some_and( |c| c.IsCancelled())
        {
            self.Discard();
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::Cancelled,
                "CUDA batch cancelled before publish",
            ));
        }
        let     rng = self._Session._RngState;
        self._Session.CommitCandidate( self._StagedLoss, self._NextCursor, rng);
        self._Session._LastStepNanos = self._Start.elapsed().as_nanos() as u64;
        self._State = SlotState::Idle;
        return Ok( ());
    }

    // Discard the staged result
    fn  Discard( &mut self)
    {
        self._State.DiscardCuda( &self._Session._Stream);
        self._CancelRequested = false;
    }
}

impl Drop for CudaDecoderBatchSlot< '_, '_>
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self) { self.Discard(); }
}

//-------------------------------------------------------------------------------------------------
// Shared GPU Pipeline PreparedBatch Adapters

/// Downstream CUDA decoder training slot consuming `PreparedBatch` buffers in strict sequence order.
pub struct CudaDecoderPreparedBatchSlot< 'a, 'b>
{
    _Session:         &'b mut CudaDecoderTrainingSession< 'a>,
    _Queue:           OrderedHandoffQueue< PreparedBatch>,
    _LastReport:      Option< DecoderStepReport>,
    _LearningRate:    Option< f32>,
    _State:           SlotState,
    _CancelRequested: bool,
    _StagedLoss:      f32,
    _StagedValid:     u32,
    _Start:           Instant,
}

impl< 'a, 'b> CudaDecoderPreparedBatchSlot< 'a, 'b>
{
    // Construct CudaDecoderPreparedBatchSlot
    pub fn  New( session: &'b mut CudaDecoderTrainingSession< 'a>, recycleInit: PreparedBatch) -> Self
    {
        return Self {
            _Session:         session,
            _Queue:           OrderedHandoffQueue::New( recycleInit),
            _LastReport:      None,
            _LearningRate:    None,
            _State:           SlotState::Idle,
            _CancelRequested: false,
            _StagedLoss:      0.0,
            _StagedValid:     0,
            _Start:           Instant::now(),
        };
    }

    // Construct with learning rate
    pub fn  WithLearningRate( mut self, lr: f32) -> Self
    {
        self._LearningRate = Some( lr);
        return self;
    }

    // Accept batch
    pub fn  AcceptBatch( &mut self, batch: PreparedBatch) -> Result< (), LabyrinthError>
    {
        return self._Queue
            .Accept( self._State != SlotState::Idle, batch.SeqId(), batch)
            .map_err( MapHandoffError);
    }

    // Take recycled
    pub fn  TakeRecycled( &mut self) -> Option< PreparedBatch>
    {
        return self._Queue.TakeRecycled();
    }

    pub fn  LastReport( &self) -> Option< &DecoderStepReport>
    {
        return self._LastReport.as_ref();
    }

    #[inline]
    pub fn  ExpectedSeq( &self) -> u32 { return self._Queue.ExpectedSeq(); }

    #[inline]
    pub fn  CommittedCursor( &self) -> u32 { return self._Session._Cursor; }
}

impl IStagedWork for CudaDecoderPreparedBatchSlot< '_, '_>
{
    type Error = LabyrinthError;

    fn  CanSubmit( &self) -> bool
    {
        return self._State == SlotState::Idle && self._Queue.HasActive();
    }

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), LabyrinthError>
    {
        if self._State != SlotState::Idle
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "CudaDecoderPreparedBatchSlot can only submit when Idle",
            ));
        }
        let     cfg = *self._Session.Model().Config();
        let     batch = self._Queue.Active().ok_or_else( || {
            LabyrinthError::New(
                LabyrinthErrorKind::BackendExecution,
                "No prepared batch handed off to CudaDecoderPreparedBatchSlot",
            )
        })?;
        self._CancelRequested = false;
        self._Start = Instant::now();
        self._Session.SubmitStep(
            batch.Inputs(),
            batch.Targets(),
            cfg.batch_size,
            cfg.context_len,
            self._LearningRate,
        )?;
        self._State = SlotState::Pending;
        return Ok( ());
    }

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< LabyrinthError>
    {
        if self._State != SlotState::Pending
        {
            return PollStatus::CompletedErr( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "CudaDecoderPreparedBatchSlot polled when not Pending",
            ));
        }
        return match self._Session.PollDecoded( self._CancelRequested)
        {
            PollStatus::Pending => PollStatus::Pending,
            PollStatus::CompletedErr( Ok( ( loss, valid))) => {
                self._StagedLoss = loss;
                self._StagedValid = valid;
                self._State = SlotState::Ready;
                PollStatus::CompletedOk
            }
            PollStatus::CompletedErr( Err( err)) => {
                self._State = SlotState::Failed;
                PollStatus::CompletedErr( err)
            }
            PollStatus::CompletedOk => unreachable!(),
        };
    }

    // Request cancellation of pending work
    fn  CancelPending( &mut self)
    {
        if self._State == SlotState::Pending
        {
            self._CancelRequested = true;
        }
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), LabyrinthError>
    {
        if self._State != SlotState::Ready
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "CudaDecoderPreparedBatchSlot cannot publish before Ready",
            ));
        }
        let     nextCursor = self._Queue.Active().ok_or_else( || {
            LabyrinthError::New(
                LabyrinthErrorKind::BackendExecution,
                "Missing active PreparedBatch at publish",
            )
        })?.NextCursor();
        let     rng = self._Session._RngState;
        self._Session.CommitCandidate( self._StagedLoss, nextCursor, rng);
        self._Session._LastStepNanos = self._Start.elapsed().as_nanos() as u64;
        self._LastReport = Some( DecoderStepReport {
            revision:      self._Session._Revision,
            step:          self._Session._Step,
            loss:          self._StagedLoss,
            valid_tokens:  self._StagedValid,
            cursor:        self._Session._Cursor,
            rng_state:     self._Session._RngState,
            stop_reason:   DecoderStopReason::Completed,
            backend_label: "CudaOxide",
        });
        self._Queue.CompletePublish();
        self._State = SlotState::Idle;
        return Ok( ());
    }

    // Discard the staged result
    fn  Discard( &mut self)
    {
        self._State.DiscardCuda( &self._Session._Stream);
        self._CancelRequested = false;
        self._Queue.RecycleActive();
    }
}

impl Drop for CudaDecoderPreparedBatchSlot< '_, '_>
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self) { self.Discard(); }
}

/// Downstream WGPU decoder training slot consuming `PreparedBatch` buffers in strict sequence order.
pub struct WgpuDecoderPreparedBatchSlot< 'a, 'b>
{
    _Session:         &'b mut WgpuDecoderTrainingSession< 'a>,
    _Queue:           OrderedHandoffQueue< PreparedBatch>,
    _LastReport:      Option< DecoderStepReport>,
    _LearningRate:    Option< f32>,
    _State:           SlotState,
    _CancelRequested: bool,
    _Readback:        Option< WgpuReadback>,
    _StagedLoss:      f32,
    _StagedValid:     u32,
    _Start:           Instant,
}

impl< 'a, 'b> WgpuDecoderPreparedBatchSlot< 'a, 'b>
{
    // Construct WgpuDecoderPreparedBatchSlot
    pub fn  New( session: &'b mut WgpuDecoderTrainingSession< 'a>, recycleInit: PreparedBatch) -> Self
    {
        return Self {
            _Session:         session,
            _Queue:           OrderedHandoffQueue::New( recycleInit),
            _LastReport:      None,
            _LearningRate:    None,
            _State:           SlotState::Idle,
            _CancelRequested: false,
            _Readback:        None,
            _StagedLoss:      0.0,
            _StagedValid:     0,
            _Start:           Instant::now(),
        };
    }

    // Construct with learning rate
    pub fn  WithLearningRate( mut self, lr: f32) -> Self
    {
        self._LearningRate = Some( lr);
        return self;
    }

    // Accept batch
    pub fn  AcceptBatch( &mut self, batch: PreparedBatch) -> Result< (), LabyrinthError>
    {
        return self._Queue
            .Accept( self._State != SlotState::Idle, batch.SeqId(), batch)
            .map_err( MapHandoffError);
    }

    // Take recycled
    pub fn  TakeRecycled( &mut self) -> Option< PreparedBatch>
    {
        return self._Queue.TakeRecycled();
    }

    pub fn  LastReport( &self) -> Option< &DecoderStepReport>
    {
        return self._LastReport.as_ref();
    }

    #[inline]
    pub fn  ExpectedSeq( &self) -> u32 { return self._Queue.ExpectedSeq(); }

    #[inline]
    pub fn  CommittedCursor( &self) -> u32 { return self._Session._Cursor; }
}

impl IStagedWork for WgpuDecoderPreparedBatchSlot< '_, '_>
{
    type Error = LabyrinthError;

    fn  CanSubmit( &self) -> bool
    {
        return self._State == SlotState::Idle && self._Queue.HasActive();
    }

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), LabyrinthError>
    {
        if self._State != SlotState::Idle
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "WgpuDecoderPreparedBatchSlot can only submit when Idle",
            ));
        }
        let     cfg = *self._Session.Model().Config();
        let     batch = self._Queue.Active().ok_or_else( || {
            LabyrinthError::New(
                LabyrinthErrorKind::BackendExecution,
                "No prepared batch handed off to WgpuDecoderPreparedBatchSlot",
            )
        })?;
        self._CancelRequested = false;
        self._Start = Instant::now();
        let     rb = self._Session.SubmitStep(
            batch.Inputs(),
            batch.Targets(),
            cfg.batch_size,
            cfg.context_len,
            self._LearningRate,
        )?;
        self._Readback = Some( rb);
        self._State = SlotState::Pending;
        return Ok( ());
    }

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< LabyrinthError>
    {
        if self._State != SlotState::Pending
        {
            return PollStatus::CompletedErr( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "WgpuDecoderPreparedBatchSlot polled when not Pending",
            ));
        }
        let     engine = self._Session._Engine;
        let     Some( rb) = self._Readback.as_mut() else
        {
            self._State = SlotState::Failed;
            return PollStatus::CompletedErr( LabyrinthError::New(
                LabyrinthErrorKind::BackendExecution,
                "Missing WGPU readback handle",
            ));
        };
        return match rb.TryReadBytes( engine)
        {
            Ok( None) => PollStatus::Pending,
            Ok( Some( bytes)) => {
                self._Readback = None;
                self._Session._DeviceToHostBytes += 16;
                let     status = BytesToU32( bytes.Arr());
                let     ( loss, valid, flags) = DecodeStatusU32( status.Arr());
                match CheckStatusResult( loss, valid, flags, self._CancelRequested)
                {
                    Ok( ( l, v)) => {
                        self._StagedLoss = l;
                        self._StagedValid = v;
                        self._State = SlotState::Ready;
                        PollStatus::CompletedOk
                    }
                    Err( err) => {
                        self._State = SlotState::Failed;
                        PollStatus::CompletedErr( err)
                    }
                }
            }
            Err( err) => {
                self._Readback = None;
                self._State = SlotState::Failed;
                PollStatus::CompletedErr( MapSwarmErr( err))
            }
        };
    }

    // Request cancellation of pending work
    fn  CancelPending( &mut self)
    {
        if self._State == SlotState::Pending
        {
            self._CancelRequested = true;
        }
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), LabyrinthError>
    {
        if self._State != SlotState::Ready
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "WgpuDecoderPreparedBatchSlot cannot publish before Ready",
            ));
        }
        let     nextCursor = self._Queue.Active().ok_or_else( || {
            LabyrinthError::New(
                LabyrinthErrorKind::BackendExecution,
                "Missing active PreparedBatch at publish",
            )
        })?.NextCursor();
        let     rng = self._Session._RngState;
        self._Session.CommitCandidate( self._StagedLoss, nextCursor, rng);
        self._Session._LastStepNanos = self._Start.elapsed().as_nanos() as u64;
        self._LastReport = Some( DecoderStepReport {
            revision:      self._Session._Revision,
            step:          self._Session._Step,
            loss:          self._StagedLoss,
            valid_tokens:  self._StagedValid,
            cursor:        self._Session._Cursor,
            rng_state:     self._Session._RngState,
            stop_reason:   DecoderStopReason::Completed,
            backend_label: "Wgpu",
        });
        self._Queue.CompletePublish();
        self._State = SlotState::Idle;
        return Ok( ());
    }

    // Discard the staged result
    fn  Discard( &mut self)
    {
        self._State.DiscardWgpu( &mut self._Readback, self._Session._Engine);
        self._CancelRequested = false;
        self._Queue.RecycleActive();
    }
}

impl Drop for WgpuDecoderPreparedBatchSlot< '_, '_>
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self) { self.Discard(); }
}

//-------------------------------------------------------------------------------------------------
// CUDA KV-Cache Inference Session & Token Slot

/// Borrows the CUDA engine and owns the model, inference stream, resident parameters, and attention caches.
pub struct CudaDecoderInferenceSession< 'a>
{
    _Stream:               CudaStream< 'a>,
    _Engine:               &'a CudaOxideEngine,
    _Program:              CudaProgram,
    _Model:                PreparedDecoderModel,
    _Params:               CudaBuffer,
    _LayerInput:           CudaBuffer,
    _LnOut:                CudaBuffer,
    _LnXhat:               CudaBuffer,
    _LnRstd:               CudaBuffer,
    _Q:                    CudaBuffer,
    _KCache:               CudaBuffer,
    _VCache:               CudaBuffer,
    _InferScores:          CudaBuffer,
    _AttnOut:              CudaBuffer,
    _ProjTmp:              CudaBuffer,
    _HMid:                 CudaBuffer,
    _FfnPre:               CudaBuffer,
    _FfnAct:               CudaBuffer,
    _Logits:               CudaBuffer,
    _InferArgmax:          CudaBuffer,
    _CommittedLen:         u32,
    _Tokens:               Stash< u32>,
    _LastLogits:           Buff< f32>,
    _HostToDeviceBytes:    u64,
    _DeviceToHostBytes:    u64,
    _ResidentDeviceBytes:  u64,
}

impl< 'a> CudaDecoderInferenceSession< 'a>
{
    // Construct from parameters
    pub fn  NewFromParams(
        engine: &'a CudaOxideEngine, model: &PreparedDecoderModel, params: Arr< '_, f32>,
    ) -> Result< Self, LabyrinthError>
    {
        if params.Len() != model.TotalParams()
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::ElementCountMismatch,
                "Decoder inference parameter count mismatch",
            ));
        }
        ValidateFiniteF32( params, "gpu_infer_params")?;
        let     cfg = model.Config();
        let     stream = CudaStream::New( engine).map_err( MapSwarmErr)?;
        let     program = engine
            .CompileCudaModule( "labyrinth_decoder_infer_cuda", K_DECODER_CUDA_SOURCE)
            .map_err( MapSwarmErr)?;
        let     rw = BufferUsage::ReadWrite();

        let     mut resident = 0u64;
        let     mut allocF32 = |label: &str, count: u32| -> Result< CudaBuffer, LabyrinthError> {
            let     bytes = ( count as usize).max( 1) * 4;
            resident += bytes as u64;
            return <CudaOxideEngine as IComputeBackend>::CreateBuffer( engine, label, bytes, rw)
                .map_err( MapSwarmErr);
        };

        let     paramBytes = F32SliceToBytes( params);
        let     paramBuf = allocF32( "infer.params", model.TotalParams())?;
        engine.WriteBuffer( &paramBuf, paramBytes.Arr()).map_err( MapSwarmErr)?;

        let     d = cfg.model_width;
        let     f = cfg.ffn_width;
        let     kvTotal = cfg.num_layers * cfg.context_len * d;
        return Ok( Self {
            _Stream:              stream,
            _Engine:              engine,
            _Program:             program,
            _Model:               model.clone(),
            _Params:              paramBuf,
            _LayerInput:          allocF32( "infer.layer_input", d)?,
            _LnOut:               allocF32( "infer.ln_out", d)?,
            _LnXhat:              allocF32( "infer.ln_xhat", d)?,
            _LnRstd:              allocF32( "infer.ln_rstd", 1)?,
            _Q:                   allocF32( "infer.q", d)?,
            _KCache:              allocF32( "infer.k_cache", kvTotal)?,
            _VCache:              allocF32( "infer.v_cache", kvTotal)?,
            _InferScores:         allocF32( "infer.scores", cfg.num_heads * cfg.context_len)?,
            _AttnOut:             allocF32( "infer.attn_out", d)?,
            _ProjTmp:             allocF32( "infer.proj_tmp", d)?,
            _HMid:                allocF32( "infer.h_mid", d)?,
            _FfnPre:              allocF32( "infer.ffn_pre", f)?,
            _FfnAct:              allocF32( "infer.ffn_act", f)?,
            _Logits:              allocF32( "infer.logits", cfg.vocab_size)?,
            _InferArgmax:         allocF32( "infer.argmax", 1)?,
            _CommittedLen:        0,
            _Tokens:              Stash::WithCapacity( cfg.context_len),
            _LastLogits:          Buff::FromDispenser( cfg.vocab_size, |_| 0.0f32),
            _HostToDeviceBytes:   paramBytes.Len() as u64,
            _DeviceToHostBytes:   0,
            _ResidentDeviceBytes: resident,
        });
    }

    // Construct from run
    pub fn  NewFromRun( engine: &'a CudaOxideEngine, run: &DecoderRun) -> Result< Self, LabyrinthError>
    {
        return Self::NewFromParams( engine, run.Model(), run.Params());
    }

    #[inline]
    pub fn  CommittedLen( &self) -> u32
    {
        return self._CommittedLen;
    }

    #[inline]
    pub fn  Tokens( &self) -> Arr< '_, u32>
    {
        return self._Tokens.Arr();
    }

    #[inline]
    pub fn  LastLogits( &self) -> Arr< '_, f32>
    {
        return self._LastLogits.Arr();
    }

    #[inline]
    pub fn  ResidentDeviceBytes( &self) -> u64
    {
        return self._ResidentDeviceBytes;
    }

    #[inline]
    pub fn  DeviceToHostBytes( &self) -> u64
    {
        return self._DeviceToHostBytes;
    }

    fn  InferBufferRef( &self, slot: BufSlot) -> &CudaBuffer
    {
        return match slot
        {
            BufSlot::Params => &self._Params,
            BufSlot::LayerInput => &self._LayerInput,
            BufSlot::Ln1Out | BufSlot::Ln2Out | BufSlot::LnfOut => &self._LnOut,
            BufSlot::Ln1Xhat | BufSlot::Ln2Xhat | BufSlot::LnfXhat => &self._LnXhat,
            BufSlot::Ln1Rstd | BufSlot::Ln2Rstd | BufSlot::LnfRstd => &self._LnRstd,
            BufSlot::Q => &self._Q,
            BufSlot::KCache => &self._KCache,
            BufSlot::VCache => &self._VCache,
            BufSlot::InferScores => &self._InferScores,
            BufSlot::AttnOut => &self._AttnOut,
            BufSlot::ProjTmp => &self._ProjTmp,
            BufSlot::HMid => &self._HMid,
            BufSlot::FfnPre => &self._FfnPre,
            BufSlot::FfnAct => &self._FfnAct,
            BufSlot::Logits => &self._Logits,
            BufSlot::InferArgmax => &self._InferArgmax,
            _ => &self._Logits,
        };
    }

    // Launch infer single
    fn  LaunchInferSingle( &self, spec: &DispatchSpec) -> Result< (), LabyrinthError>
    {
        let     entry = KernelEntryName( spec.kind);
        let     func = self._Program.Function( entry).map_err( MapSwarmErr)?;
        let     u = spec.meta_u;
        let     b0 = self.InferBufferRef( spec.bufs[0]);
        let     b1 = self.InferBufferRef( spec.bufs[1]);
        let     b2 = self.InferBufferRef( spec.bufs[2]);
        let     b3 = self.InferBufferRef( spec.bufs[3]);
        let     b4 = self.InferBufferRef( spec.bufs[4]);

        let     res = match spec.kind
        {
            KernelKind::KvEmbedTok => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::KvAttnScores | KernelKind::KvAttnOut => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::KvArgmaxLogits => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::U32( u[0]),
                ];
                self._Stream.Launch( &func, ( 1, 1, 1), ( 1, 1, 1), Arr::from( &args))
            },
            KernelKind::LayerNormFwd => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::Buffer( b3), CudaArg::Buffer( b4),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]), CudaArg::U32( u[5]),
                    CudaArg::U32( u[6]), CudaArg::F32( spec.meta_f),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::LinearFwd => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]), CudaArg::U32( u[5]), CudaArg::U32( u[6]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::ReluFwd => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            KernelKind::VecAdd => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]), CudaArg::U32( u[3]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            _ => Ok( ()),
        };
        return res.map_err( MapSwarmErr);
    }

    // Submit token
    pub fn  SubmitToken( &mut self, token: u32) -> Result< (), LabyrinthError>
    {
        let     cfg = self._Model.Config();
        if token >= cfg.vocab_size
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Inference token exceeds decoder vocabulary bounds",
            ));
        }
        if self._CommittedLen >= cfg.context_len
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "KV-cache context capacity reached",
            ));
        }
        let     plan = BuildInferTokenPlan( &self._Model, token, self._CommittedLen);
        let     mut launchErr = Ok( ());
        USeg::FromLen( plan.Len()).Span( |idx| {
            if let Err( err) = self.LaunchInferSingle( &plan[idx])
            {
                launchErr = Err( err);
                return false;
            }
            return true;
        });
        launchErr?;
        self._Stream.RecordEvent().map_err( MapSwarmErr)?;
        return Ok( ());
    }

    // Step token sync
    pub fn  StepTokenSync( &mut self, token: u32) -> Result< u32, LabyrinthError>
    {
        self.SubmitToken( token)?;
        self._Stream.Synchronize().map_err( MapSwarmErr)?;
        let     v = self._Model.Config().vocab_size as usize;
        let     logits = self._Engine.ReadbackF32( &self._Logits, v).map_err( MapSwarmErr)?;
        self._DeviceToHostBytes += ( v * 4) as u64;
        ValidateFiniteF32( logits.Arr(), "cuda_infer_logits")?;
        let     next = ArgmaxToken( logits.Arr());
        self._LastLogits = logits;
        self._Tokens.Push( token);
        self._CommittedLen += 1;
        return Ok( next);
    }

    // Prefill sync
    pub fn  PrefillSync( &mut self, prompt: Arr< '_, u32>) -> Result< u32, LabyrinthError>
    {
        if prompt.Len() == 0
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Prefill prompt must be non-empty",
            ));
        }
        let     mut next = 0u32;
        let     mut idx = 0u32;
        while idx < prompt.Len()
        {
            next = self.StepTokenSync( prompt[idx])?;
            idx += 1;
        }
        return Ok( next);
    }

    /// Greedy single-token step reading back only the 4-byte device-side argmax token ID.
    pub fn  StepTokenFastSync( &mut self, token: u32) -> Result< u32, LabyrinthError>
    {
        self.SubmitToken( token)?;
        self._Stream.Synchronize().map_err( MapSwarmErr)?;
        let     tok = self._Engine.ReadbackU32( &self._InferArgmax, 1).map_err( MapSwarmErr)?;
        self._DeviceToHostBytes += 4;
        let     next = tok[0];
        if next >= self._Model.Config().vocab_size
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::NonFiniteValue,
                "CUDA device argmax detected non-finite logits",
            ));
        }
        self._Tokens.Push( token);
        self._CommittedLen += 1;
        return Ok( next);
    }

    // Prefill fast sync
    pub fn  PrefillFastSync( &mut self, prompt: Arr< '_, u32>) -> Result< u32, LabyrinthError>
    {
        if prompt.Len() == 0
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Prefill prompt must be non-empty",
            ));
        }
        let     mut next = 0u32;
        let     mut idx = 0u32;
        while idx < prompt.Len()
        {
            next = self.StepTokenFastSync( prompt[idx])?;
            idx += 1;
        }
        return Ok( next);
    }
}

/// Owns one CUDA token candidate until completion is published or discarded.
pub struct CudaDecoderTokenSlot< 'a, 'b>
{
    _Session:         &'b mut CudaDecoderInferenceSession< 'a>,
    _PendingToken:    u32,
    _HasToken:        bool,
    _ExternalInput:   bool,
    _CancelRequested: bool,
    _State:           SlotState,
    _StagedLogits:    Buff< f32>,
    _NextToken:       u32,
}

impl< 'a, 'b> CudaDecoderTokenSlot< 'a, 'b>
{
    // Construct CudaDecoderTokenSlot
    pub fn  New( session: &'b mut CudaDecoderInferenceSession< 'a>, token: u32) -> Self
    {
        return Self {
            _Session:         session,
            _PendingToken:    token,
            _HasToken:        true,
            _ExternalInput:   false,
            _CancelRequested: false,
            _State:           SlotState::Idle,
            _StagedLogits:    Buff::FromDispenser( 0, |_| 0.0f32),
            _NextToken:       0,
        };
    }

    // Construct with external input
    pub fn  WithExternalInput( mut self) -> Self
    {
        self._ExternalInput = true;
        self._HasToken = false;
        return self;
    }

    // Try to supply token
    pub fn  TrySupplyToken( &mut self, position: u32, token: u32) -> Result< bool, LabyrinthError>
    {
        if self._State != SlotState::Idle || self._HasToken || position != self._Session.CommittedLen()
        {
            return Ok( false);
        }
        if token >= self._Session._Model.Config().vocab_size
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                format!( "Supplied token ID {} out of vocab range", token),
            ));
        }
        self._PendingToken = token;
        self._HasToken = true;
        return Ok( true);
    }

    pub fn  NextToken( &self) -> u32
    {
        return self._NextToken;
    }

    pub fn  Session( &self) -> &CudaDecoderInferenceSession< 'a>
    {
        return self._Session;
    }
}

impl IStagedWork for CudaDecoderTokenSlot< '_, '_>
{
    type Error = LabyrinthError;

    fn  CanSubmit( &self) -> bool
    {
        return self._State == SlotState::Idle && self._HasToken;
    }

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), LabyrinthError>
    {
        if !self.CanSubmit()
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "CudaDecoderTokenSlot is not ready to submit",
            ));
        }
        self._CancelRequested = false;
        self._Session.SubmitToken( self._PendingToken)?;
        self._State = SlotState::Pending;
        return Ok( ());
    }

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< LabyrinthError>
    {
        if self._State != SlotState::Pending
        {
            return PollStatus::CompletedErr( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "CudaDecoderTokenSlot polled when not Pending",
            ));
        }
        return match self._Session._Stream.QueryEvent()
        {
            Ok( false) => PollStatus::Pending,
            Ok( true) => {
                if self._CancelRequested
                {
                    self._State = SlotState::Failed;
                    return PollStatus::CompletedErr( LabyrinthError::New(
                        LabyrinthErrorKind::Cancelled,
                        "CUDA token step cancelled",
                    ));
                }
                let     v = self._Session._Model.Config().vocab_size as usize;
                match self._Session._Engine.ReadbackF32( &self._Session._Logits, v)
                {
                    Ok( logits) => {
                        self._Session._DeviceToHostBytes += ( v * 4) as u64;
                        if let Err( err) = ValidateFiniteF32( logits.Arr(), "cuda_slot_logits")
                        {
                            self._State = SlotState::Failed;
                            return PollStatus::CompletedErr( err);
                        }
                        self._NextToken = ArgmaxToken( logits.Arr());
                        self._StagedLogits = logits;
                        self._State = SlotState::Ready;
                        PollStatus::CompletedOk
                    }
                    Err( err) => {
                        self._State = SlotState::Failed;
                        PollStatus::CompletedErr( MapSwarmErr( err))
                    }
                }
            }
            Err( err) => {
                self._State = SlotState::Failed;
                PollStatus::CompletedErr( MapSwarmErr( err))
            }
        };
    }

    // Request cancellation of pending work
    fn  CancelPending( &mut self)
    {
        if self._State == SlotState::Pending
        {
            self._CancelRequested = true;
        }
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), LabyrinthError>
    {
        if self._State != SlotState::Ready
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "CudaDecoderTokenSlot cannot publish before Ready",
            ));
        }
        self._Session._Tokens.Push( self._PendingToken);
        self._Session._CommittedLen += 1;
        self._Session._LastLogits = self._StagedLogits.clone();
        self._PendingToken = self._NextToken;
        self._HasToken = !self._ExternalInput;
        self._State = SlotState::Idle;
        return Ok( ());
    }

    // Discard the staged result
    fn  Discard( &mut self)
    {
        self._State.DiscardCuda( &self._Session._Stream);
        self._CancelRequested = false;
        self._HasToken = !self._ExternalInput;
    }
}

impl Drop for CudaDecoderTokenSlot< '_, '_>
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self) { self.Discard(); }
}

//-------------------------------------------------------------------------------------------------
// WGPU Pipeline Cache & Training Session

/// Owns the compiled WGPU compute pipelines used by decoder training and inference passes.
struct WgpuDecoderPipelines
{
    fill_zero:            wgpu::ComputePipeline,
    fill_zero_u32:        wgpu::ComputePipeline,
    embed_fwd:            wgpu::ComputePipeline,
    embed_tok_bwd:        wgpu::ComputePipeline,
    embed_pos_bwd:        wgpu::ComputePipeline,
    layernorm_fwd:        wgpu::ComputePipeline,
    layernorm_bwd_stats:  wgpu::ComputePipeline,
    layernorm_bwd_x:      wgpu::ComputePipeline,
    layernorm_bwd_params: wgpu::ComputePipeline,
    linear_fwd:           wgpu::ComputePipeline,
    linear_bwd_x:         wgpu::ComputePipeline,
    linear_bwd_w:         wgpu::ComputePipeline,
    linear_bwd_b:         wgpu::ComputePipeline,
    relu_fwd:             wgpu::ComputePipeline,
    relu_bwd_inplace:     wgpu::ComputePipeline,
    vec_add:              wgpu::ComputePipeline,
    attn_fwd:             wgpu::ComputePipeline,
    attn_bwd_dscores:     wgpu::ComputePipeline,
    attn_bwd_q:           wgpu::ComputePipeline,
    attn_bwd_kv:          wgpu::ComputePipeline,
    cross_entropy_rows:   wgpu::ComputePipeline,
    cross_entropy_reduce: wgpu::ComputePipeline,
    cross_entropy_scale:  wgpu::ComputePipeline,
    sgd_candidate:        wgpu::ComputePipeline,
    kv_embed_tok:         wgpu::ComputePipeline,
    kv_attn_scores:       wgpu::ComputePipeline,
    kv_attn_out:          wgpu::ComputePipeline,
    kv_argmax_logits:     wgpu::ComputePipeline,
}

impl WgpuDecoderPipelines
{
    // Compile the decoder compute pipelines
    fn  Compile( engine: &WgpuComputeEngine) -> Self
    {
        let     module = engine.CreateShaderModule( "labyrinth_decoder_wgsl", K_DECODER_WGSL_SOURCE);
        let     mk = |name: &str| engine.CreatePipelineFromModule( &module, name, name);
        return Self {
            fill_zero:            mk( "fill_zero"),
            fill_zero_u32:        mk( "fill_zero_u32"),
            embed_fwd:            mk( "embed_fwd"),
            embed_tok_bwd:        mk( "embed_tok_bwd"),
            embed_pos_bwd:        mk( "embed_pos_bwd"),
            layernorm_fwd:        mk( "layernorm_fwd"),
            layernorm_bwd_stats:  mk( "layernorm_bwd_stats"),
            layernorm_bwd_x:      mk( "layernorm_bwd_x"),
            layernorm_bwd_params: mk( "layernorm_bwd_params"),
            linear_fwd:           mk( "linear_fwd"),
            linear_bwd_x:         mk( "linear_bwd_x"),
            linear_bwd_w:         mk( "linear_bwd_w"),
            linear_bwd_b:         mk( "linear_bwd_b"),
            relu_fwd:             mk( "relu_fwd"),
            relu_bwd_inplace:     mk( "relu_bwd_inplace"),
            vec_add:              mk( "vec_add"),
            attn_fwd:             mk( "attn_fwd"),
            attn_bwd_dscores:     mk( "attn_bwd_dscores"),
            attn_bwd_q:           mk( "attn_bwd_q"),
            attn_bwd_kv:          mk( "attn_bwd_kv"),
            cross_entropy_rows:   mk( "cross_entropy_rows"),
            cross_entropy_reduce: mk( "cross_entropy_reduce"),
            cross_entropy_scale:  mk( "cross_entropy_scale"),
            sgd_candidate:        mk( "sgd_candidate"),
            kv_embed_tok:         mk( "kv_embed_tok"),
            kv_attn_scores:       mk( "kv_attn_scores"),
            kv_attn_out:          mk( "kv_attn_out"),
            kv_argmax_logits:     mk( "kv_argmax_logits"),
        };
    }

    fn  PipelineFor( &self, kind: KernelKind) -> &wgpu::ComputePipeline
    {
        return match kind
        {
            KernelKind::FillZero => &self.fill_zero,
            KernelKind::FillZeroU32 => &self.fill_zero_u32,
            KernelKind::EmbedFwd => &self.embed_fwd,
            KernelKind::EmbedTokBwd => &self.embed_tok_bwd,
            KernelKind::EmbedPosBwd => &self.embed_pos_bwd,
            KernelKind::LayerNormFwd => &self.layernorm_fwd,
            KernelKind::LayerNormBwdStats => &self.layernorm_bwd_stats,
            KernelKind::LayerNormBwdX => &self.layernorm_bwd_x,
            KernelKind::LayerNormBwdParams => &self.layernorm_bwd_params,
            KernelKind::LinearFwd => &self.linear_fwd,
            KernelKind::LinearBwdX => &self.linear_bwd_x,
            KernelKind::LinearBwdW => &self.linear_bwd_w,
            KernelKind::LinearBwdB => &self.linear_bwd_b,
            KernelKind::ReluFwd => &self.relu_fwd,
            KernelKind::ReluBwdInplace => &self.relu_bwd_inplace,
            KernelKind::VecAdd => &self.vec_add,
            KernelKind::AttnFwd => &self.attn_fwd,
            KernelKind::AttnBwdDScores => &self.attn_bwd_dscores,
            KernelKind::AttnBwdQ => &self.attn_bwd_q,
            KernelKind::AttnBwdKV => &self.attn_bwd_kv,
            KernelKind::CrossEntropyRows => &self.cross_entropy_rows,
            KernelKind::CrossEntropyReduce => &self.cross_entropy_reduce,
            KernelKind::CrossEntropyScale => &self.cross_entropy_scale,
            KernelKind::SgdCandidate => &self.sgd_candidate,
            KernelKind::KvEmbedTok => &self.kv_embed_tok,
            KernelKind::KvAttnScores => &self.kv_attn_scores,
            KernelKind::KvAttnOut => &self.kv_attn_out,
            KernelKind::KvArgmaxLogits => &self.kv_argmax_logits,
        };
    }
}

// WGPU binding slots
fn  WgpuBindingSlots( kind: KernelKind) -> &'static [u32]
{
    return match kind
    {
        KernelKind::FillZero => &[4],
        KernelKind::FillZeroU32 => &[8],
        KernelKind::EmbedFwd => &[7, 1, 4],
        KernelKind::EmbedTokBwd => &[7, 1, 4],
        KernelKind::EmbedPosBwd => &[1, 4],
        KernelKind::LayerNormFwd => &[1, 2, 4, 5, 6],
        KernelKind::LayerNormBwdStats => &[1, 2, 3, 4],
        KernelKind::LayerNormBwdX => &[1, 2, 3, 9, 10, 4],
        KernelKind::LayerNormBwdParams => &[1, 2, 4],
        KernelKind::LinearFwd => &[1, 2, 4],
        KernelKind::LinearBwdX => &[1, 2, 4],
        KernelKind::LinearBwdW => &[1, 2, 4],
        KernelKind::LinearBwdB => &[1, 4],
        KernelKind::ReluFwd => &[1, 4],
        KernelKind::ReluBwdInplace => &[1, 4],
        KernelKind::VecAdd => &[1, 2, 4],
        KernelKind::AttnFwd => &[1, 2, 3, 4, 5],
        KernelKind::AttnBwdDScores => &[1, 2, 3, 4],
        KernelKind::AttnBwdQ => &[1, 2, 4],
        KernelKind::AttnBwdKV => &[1, 2, 3, 9, 4, 5],
        KernelKind::CrossEntropyRows => &[1, 7, 4, 5, 8],
        KernelKind::CrossEntropyReduce => &[1, 8],
        KernelKind::CrossEntropyScale => &[4, 8],
        KernelKind::SgdCandidate => &[1, 2, 4, 8],
        KernelKind::KvEmbedTok => &[1, 4],
        KernelKind::KvAttnScores => &[1, 2, 4],
        KernelKind::KvAttnOut => &[1, 2, 4],
        KernelKind::KvArgmaxLogits => &[1, 8],
    };
}

/// Retains a compute-pass kind, dispatch count, and prepared WGPU bindings.
struct WgpuBoundPass
{
    kind:       KernelKind,
    grid_x:     u32,
    bind_group: wgpu::BindGroup,
}

// Upload plan meta
fn  UploadPlanMeta(
    engine: &WgpuComputeEngine, metaBuf: &wgpu::Buffer, plan: Arr< '_, DispatchSpec>,
) -> u64
{
    let     totalBytes = ( plan.Len() as usize) * K_META_STRIDE_BYTES;
    let     mut packed = Buff::FromDispenser( totalBytes as u32, |_| 0u8);
    let     mut dst = packed.MutArr();
    USeg::FromLen( plan.Len()).Traverse( |passIdx| {
        let     meta = plan[passIdx].MetaBytes();
        let     base = passIdx * ( K_META_STRIDE_BYTES as u32);
        let     mut j = 0u32;
        while j < 64
        {
            dst[base + j] = meta[j as usize];
            j += 1;
        }
    });
    engine.Queue().write_buffer( metaBuf, 0, packed.Arr().into());
    return totalBytes as u64;
}

/// Owns WGPU model, optimizer, and scratch storage for transactional training steps.
pub struct WgpuDecoderTrainingSession< 'a>
{
    _Engine:               &'a WgpuComputeEngine,
    _Pipelines:            WgpuDecoderPipelines,
    _Model:                PreparedDecoderModel,
    _LiveParams:           wgpu::Buffer,
    _CandidateParams:      wgpu::Buffer,
    _Grad:                 wgpu::Buffer,
    _Tokens:               wgpu::Buffer,
    _Targets:              wgpu::Buffer,
    _Meta:                 wgpu::Buffer,
    _LayerInput:           wgpu::Buffer,
    _Ln1Out:               wgpu::Buffer,
    _Ln1Xhat:              wgpu::Buffer,
    _Ln1Rstd:              wgpu::Buffer,
    _Q:                    wgpu::Buffer,
    _K:                    wgpu::Buffer,
    _V:                    wgpu::Buffer,
    _Probs:                wgpu::Buffer,
    _DProbs:               wgpu::Buffer,
    _AttnOut:              wgpu::Buffer,
    _HMid:                 wgpu::Buffer,
    _Ln2Out:               wgpu::Buffer,
    _Ln2Xhat:              wgpu::Buffer,
    _Ln2Rstd:              wgpu::Buffer,
    _FfnPre:               wgpu::Buffer,
    _FfnAct:               wgpu::Buffer,
    _LnfOut:               wgpu::Buffer,
    _LnfXhat:              wgpu::Buffer,
    _LnfRstd:              wgpu::Buffer,
    _Logits:               wgpu::Buffer,
    _ProjTmp:              wgpu::Buffer,
    _GradH:                wgpu::Buffer,
    _GradNextH:            wgpu::Buffer,
    _GradSub:              wgpu::Buffer,
    _GradQ:                wgpu::Buffer,
    _GradK:                wgpu::Buffer,
    _GradV:                wgpu::Buffer,
    _GradFfn:              wgpu::Buffer,
    _GradLogits:           wgpu::Buffer,
    _LnStats:              wgpu::Buffer,
    _RowLoss:              wgpu::Buffer,
    _Status:               wgpu::Buffer,
    _Parity:               bool,
    _CachedTrainShape:     ( u32, u32),
    _CachedTrainPasses:    [Buff< WgpuBoundPass>; 2],
    _Step:                 u64,
    _Revision:             u64,
    _Cursor:               u32,
    _RngState:             u64,
    _LastLoss:             f32,
    _HostToDeviceBytes:    u64,
    _DeviceToHostBytes:    u64,
    _ResidentDeviceBytes:  u64,
    _SubmittedBatches:     u64,
    _LastStepNanos:        u64,
}

impl< 'a> WgpuDecoderTrainingSession< 'a>
{
    // Construct from run
    pub fn  NewFromRun( engine: &'a WgpuComputeEngine, run: &DecoderRun) -> Result< Self, LabyrinthError>
    {
        let     model = run.Model().clone();
        let     cfg = model.Config();
        let     pipelines = WgpuDecoderPipelines::Compile( engine);

        let     maxToks = cfg.batch_size * cfg.context_len;
        let     actLen = maxToks * cfg.model_width;
        let     probLen = cfg.batch_size * cfg.num_heads * cfg.context_len * cfg.context_len;
        let     ffnLen = maxToks * cfg.ffn_width;
        let     logitsLen = maxToks * cfg.vocab_size;
        let     layers = cfg.num_layers;
        let     rw = wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_DST
            | wgpu::BufferUsages::COPY_SRC;

        let     paramBytes = F32SliceToBytes( run.Params());
        let     liveParams = engine.CreateBufferInit( "dec.wgpu.live_params", paramBytes.Arr().into(), rw);
        let     candParams = engine.CreateBufferInit( "dec.wgpu.cand_params", paramBytes.Arr().into(), rw);
        let     metaSize = ( K_MAX_TRAIN_PASSES as u64) * ( K_META_STRIDE_BYTES as u64);
        let     metaBuf = engine.CreateBuffer(
            "dec.wgpu.meta",
            metaSize,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );

        let     mut resident = ( paramBytes.Len() as u64) * 2 + metaSize;
        let     mut allocF32 = |label: &str, count: u32| -> wgpu::Buffer {
            let     bytes = ( ( count as u64).max( 1) * 4 + 3) & !3u64;
            resident += bytes;
            return engine.CreateBuffer( label, bytes, rw);
        };

        return Ok( Self {
            _Engine:              engine,
            _Pipelines:           pipelines,
            _LiveParams:          liveParams,
            _CandidateParams:     candParams,
            _Grad:                allocF32( "dec.wgpu.grad", model.TotalParams()),
            _Tokens:              allocF32( "dec.wgpu.tokens", maxToks),
            _Targets:             allocF32( "dec.wgpu.targets", maxToks),
            _Meta:                metaBuf,
            _LayerInput:          allocF32( "dec.wgpu.layer_input", ( layers + 1) * actLen),
            _Ln1Out:              allocF32( "dec.wgpu.ln1_out", layers * actLen),
            _Ln1Xhat:             allocF32( "dec.wgpu.ln1_xhat", layers * actLen),
            _Ln1Rstd:             allocF32( "dec.wgpu.ln1_rstd", layers * maxToks),
            _Q:                   allocF32( "dec.wgpu.q", layers * actLen),
            _K:                   allocF32( "dec.wgpu.k", layers * actLen),
            _V:                   allocF32( "dec.wgpu.v", layers * actLen),
            _Probs:               allocF32( "dec.wgpu.probs", layers * probLen),
            _DProbs:              allocF32( "dec.wgpu.dprobs", probLen),
            _AttnOut:             allocF32( "dec.wgpu.attn_out", layers * actLen),
            _HMid:                allocF32( "dec.wgpu.h_mid", layers * actLen),
            _Ln2Out:              allocF32( "dec.wgpu.ln2_out", layers * actLen),
            _Ln2Xhat:             allocF32( "dec.wgpu.ln2_xhat", layers * actLen),
            _Ln2Rstd:             allocF32( "dec.wgpu.ln2_rstd", layers * maxToks),
            _FfnPre:              allocF32( "dec.wgpu.ffn_pre", layers * ffnLen),
            _FfnAct:              allocF32( "dec.wgpu.ffn_act", layers * ffnLen),
            _LnfOut:              allocF32( "dec.wgpu.lnf_out", actLen),
            _LnfXhat:             allocF32( "dec.wgpu.lnf_xhat", actLen),
            _LnfRstd:             allocF32( "dec.wgpu.lnf_rstd", maxToks),
            _Logits:              allocF32( "dec.wgpu.logits", logitsLen),
            _ProjTmp:             allocF32( "dec.wgpu.proj_tmp", actLen),
            _GradH:               allocF32( "dec.wgpu.grad_h", actLen),
            _GradNextH:           allocF32( "dec.wgpu.grad_next_h", actLen),
            _GradSub:             allocF32( "dec.wgpu.grad_sub", actLen),
            _GradQ:               allocF32( "dec.wgpu.grad_q", actLen),
            _GradK:               allocF32( "dec.wgpu.grad_k", actLen),
            _GradV:               allocF32( "dec.wgpu.grad_v", actLen),
            _GradFfn:             allocF32( "dec.wgpu.grad_ffn", ffnLen),
            _GradLogits:          allocF32( "dec.wgpu.grad_logits", logitsLen),
            _LnStats:             allocF32( "dec.wgpu.ln_stats", maxToks * 2),
            _RowLoss:             allocF32( "dec.wgpu.row_loss", maxToks),
            _Status:              allocF32( "dec.wgpu.status", 4),
            _Model:               model,
            _Parity:              false,
            _CachedTrainShape:    ( 0, 0),
            _CachedTrainPasses:   [
                Buff::FromDispenser( 0, |_| unreachable!()),
                Buff::FromDispenser( 0, |_| unreachable!()),
            ],
            _Step:                run.StepCount(),
            _Revision:            run.Revision(),
            _Cursor:              run.Cursor(),
            _RngState:            run.RngState(),
            _LastLoss:            run.LastLoss(),
            _HostToDeviceBytes:   ( paramBytes.Len() as u64) * 2,
            _DeviceToHostBytes:   0,
            _ResidentDeviceBytes: resident,
            _SubmittedBatches:    0,
            _LastStepNanos:       0,
        });
    }

    #[inline]
    pub fn  Model( &self) -> &PreparedDecoderModel
    {
        return &self._Model;
    }

    #[inline]
    pub fn  Telemetry( &self) -> GpuStepTelemetry
    {
        return GpuStepTelemetry {
            step_count:            self._Step,
            revision:              self._Revision,
            cursor:                self._Cursor,
            last_loss:             self._LastLoss,
            host_to_device_bytes:  self._HostToDeviceBytes,
            device_to_host_bytes:  self._DeviceToHostBytes,
            resident_device_bytes: self._ResidentDeviceBytes,
            submitted_batches:     self._SubmittedBatches,
            last_step_nanos:       self._LastStepNanos,
        };
    }

    // Export parameters
    pub fn  ExportParams( &mut self) -> Result< Buff< f32>, LabyrinthError>
    {
        let     count = self._Model.TotalParams() as usize;
        let     out = self._Engine.ReadbackF32( &self._LiveParams, count).map_err( MapSwarmErr)?;
        self._DeviceToHostBytes += ( count * 4) as u64;
        return Ok( out);
    }

    // Export gradient
    pub fn  ExportGrad( &mut self) -> Result< Buff< f32>, LabyrinthError>
    {
        let     count = self._Model.TotalParams() as usize;
        let     out = self._Engine.ReadbackF32( &self._Grad, count).map_err( MapSwarmErr)?;
        self._DeviceToHostBytes += ( count * 4) as u64;
        return Ok( out);
    }

    fn  BufferRef( &self, slot: BufSlot) -> &wgpu::Buffer
    {
        return match slot
        {
            BufSlot::Params => &self._LiveParams,
            BufSlot::Candidate => &self._CandidateParams,
            BufSlot::Grad => &self._Grad,
            BufSlot::Tokens => &self._Tokens,
            BufSlot::Targets => &self._Targets,
            BufSlot::LayerInput => &self._LayerInput,
            BufSlot::Ln1Out => &self._Ln1Out,
            BufSlot::Ln1Xhat => &self._Ln1Xhat,
            BufSlot::Ln1Rstd => &self._Ln1Rstd,
            BufSlot::Q => &self._Q,
            BufSlot::K => &self._K,
            BufSlot::V => &self._V,
            BufSlot::Probs => &self._Probs,
            BufSlot::DProbs => &self._DProbs,
            BufSlot::AttnOut => &self._AttnOut,
            BufSlot::HMid => &self._HMid,
            BufSlot::Ln2Out => &self._Ln2Out,
            BufSlot::Ln2Xhat => &self._Ln2Xhat,
            BufSlot::Ln2Rstd => &self._Ln2Rstd,
            BufSlot::FfnPre => &self._FfnPre,
            BufSlot::FfnAct => &self._FfnAct,
            BufSlot::LnfOut => &self._LnfOut,
            BufSlot::LnfXhat => &self._LnfXhat,
            BufSlot::LnfRstd => &self._LnfRstd,
            BufSlot::Logits => &self._Logits,
            BufSlot::ProjTmp => &self._ProjTmp,
            BufSlot::GradH => &self._GradH,
            BufSlot::GradNextH => &self._GradNextH,
            BufSlot::GradSub => &self._GradSub,
            BufSlot::GradQ => &self._GradQ,
            BufSlot::GradK => &self._GradK,
            BufSlot::GradV => &self._GradV,
            BufSlot::GradFfn => &self._GradFfn,
            BufSlot::GradLogits => &self._GradLogits,
            BufSlot::LnStats => &self._LnStats,
            BufSlot::RowLoss => &self._RowLoss,
            BufSlot::Status => &self._Status,
            BufSlot::KCache | BufSlot::VCache | BufSlot::InferScores | BufSlot::InferArgmax => &self._Status,
        };
    }

    // Build bound passes
    fn  BuildBoundPasses(
        &self, plan: Arr< '_, DispatchSpec>,
    ) -> Result< Buff< WgpuBoundPass>, LabyrinthError>
    {
        if plan.Len() > K_MAX_TRAIN_PASSES
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Decoder plan dispatch count exceeds WGPU meta table capacity",
            ));
        }
        let     mut passes = Stash::WithCapacity( plan.Len());
        USeg::FromLen( plan.Len()).Traverse( |passIdx| {
            let     spec = &plan[passIdx];
            let     pipeline = self._Pipelines.PipelineFor( spec.kind);
            let     bindings = WgpuBindingSlots( spec.kind);
            let     mut entries = Stash::WithCapacity( ( bindings.len() + 1) as u32);
            entries.Push( wgpu::BindGroupEntry {
                binding:  0,
                resource: wgpu::BindingResource::Buffer( wgpu::BufferBinding {
                    buffer: &self._Meta,
                    offset: ( passIdx as u64) * ( K_META_STRIDE_BYTES as u64),
                    size:   NonZeroU64::new( 64),
                }),
            });
            let     mut bi = 0usize;
            while bi < bindings.len()
            {
                let     buf = self.BufferRef( spec.bufs[bi]);
                entries.Push( wgpu::BindGroupEntry {
                    binding:  bindings[bi],
                    resource: buf.as_entire_binding(),
                });
                bi += 1;
            }
            let     entriesBuff = entries.IntoBuff();
            let     entriesSlice: &[wgpu::BindGroupEntry< '_>] = entriesBuff.Arr().into();
            let     bindGroup = self._Engine.Device().create_bind_group( &wgpu::BindGroupDescriptor {
                label:   Some( KernelEntryName( spec.kind)),
                layout:  &pipeline.get_bind_group_layout( 0),
                entries: entriesSlice,
            });
            passes.Push( WgpuBoundPass {
                kind:       spec.kind,
                grid_x:     spec.grid_x.min( K_MAX_WGPU_WORKGROUPS),
                bind_group: bindGroup,
            });
        });
        return Ok( passes.IntoBuff());
    }

    // Forward logits
    pub fn  ForwardLogits(
        &mut self, tokens: Arr< '_, u32>, batchSize: u32, seqLen: u32,
    ) -> Result< Buff< f32>, LabyrinthError>
    {
        let     cfg = self._Model.Config();
        if batchSize == 0 || batchSize > cfg.batch_size || seqLen == 0 || seqLen > cfg.context_len
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Forward batchSize/seqLen out of prepared decoder bounds",
            ));
        }
        let     totalToks = batchSize * seqLen;
        if tokens.Len() != totalToks
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::ElementCountMismatch,
                "Forward token count does not match batchSize * seqLen",
            ));
        }
        ValidateTokens( tokens, cfg.vocab_size, false)?;

        let     tokBytes = U32SliceToBytes( tokens);
        self._Engine.Queue().write_buffer( &self._Tokens, 0, tokBytes.Arr().into());
        let     plan = BuildDecoderPlan( &self._Model, batchSize, seqLen, cfg.learning_rate, false);
        let     metaBytes = UploadPlanMeta( self._Engine, &self._Meta, plan.Arr());
        self._HostToDeviceBytes += ( tokBytes.Len() as u64) + metaBytes;

        let     passes = self.BuildBoundPasses( plan.Arr())?;
        let     logitsBytes = ( ( totalToks * cfg.vocab_size) as u64) * 4;
        let     staging = self._Engine.CreateBuffer(
            "dec.wgpu.logits_staging",
            logitsBytes,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        );
        let     mut encoder = self._Engine.Device().create_command_encoder( &Default::default());
        USeg::FromLen( passes.Len()).Traverse( |i| {
            let     bp = &passes[i];
            let     mut pass = encoder.begin_compute_pass( &wgpu::ComputePassDescriptor::default());
            pass.set_pipeline( self._Pipelines.PipelineFor( bp.kind));
            pass.set_bind_group( 0, &bp.bind_group, &[]);
            pass.dispatch_workgroups( bp.grid_x, 1, 1);
        });
        encoder.copy_buffer_to_buffer( &self._Logits, 0, &staging, 0, logitsBytes);
        self._Engine.Queue().submit( [encoder.finish()]);

        let     readback = self._Engine.BeginMappedReadback( staging, logitsBytes);
        let     raw = readback.WaitBytes( self._Engine).map_err( MapSwarmErr)?;
        self._DeviceToHostBytes += logitsBytes;
        return Ok( BytesToF32( raw.Arr()));
    }

    // Submit step
    pub fn  SubmitStep(
        &mut self,
        tokens: Arr< '_, u32>,
        targets: Arr< '_, u32>,
        batchSize: u32,
        seqLen: u32,
        learningRate: Option< f32>,
    ) -> Result< WgpuReadback, LabyrinthError>
    {
        let     cfg = self._Model.Config();
        if batchSize == 0 || batchSize > cfg.batch_size || seqLen == 0 || seqLen > cfg.context_len
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Training step batchSize/seqLen out of prepared decoder bounds",
            ));
        }
        let     totalToks = batchSize * seqLen;
        if tokens.Len() != totalToks || targets.Len() != totalToks
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::ElementCountMismatch,
                "Training token/target count does not match batchSize * seqLen",
            ));
        }
        ValidateTokens( tokens, cfg.vocab_size, false)?;
        ValidateTokens( targets, cfg.vocab_size, true)?;

        let     lr = learningRate.unwrap_or( cfg.learning_rate);
        if !lr.is_finite() || lr <= 0.0
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::NonFiniteValue,
                "Learning rate must be finite and strictly positive",
            ));
        }

        let     tokBytes = U32SliceToBytes( tokens);
        let     tgtBytes = U32SliceToBytes( targets);
        self._Engine.Queue().write_buffer( &self._Tokens, 0, tokBytes.Arr().into());
        self._Engine.Queue().write_buffer( &self._Targets, 0, tgtBytes.Arr().into());

        let     plan = BuildDecoderPlan( &self._Model, batchSize, seqLen, lr, true);
        let     metaBytes = UploadPlanMeta( self._Engine, &self._Meta, plan.Arr());
        self._HostToDeviceBytes += ( tokBytes.Len() + tgtBytes.Len()) as u64 + metaBytes;

        let     shapeKey = ( batchSize, seqLen);
        let     parityIdx = usize::from( self._Parity);
        if self._CachedTrainShape != shapeKey
        {
            self._CachedTrainPasses = [
                Buff::FromDispenser( 0, |_| unreachable!()),
                Buff::FromDispenser( 0, |_| unreachable!()),
            ];
            self._CachedTrainShape = shapeKey;
        }
        if self._CachedTrainPasses[parityIdx].Len() != plan.Len()
        {
            self._CachedTrainPasses[parityIdx] = self.BuildBoundPasses( plan.Arr())?;
        }

        let     staging = self._Engine.CreateBuffer(
            "dec.wgpu.status_staging",
            16,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        );
        let     mut encoder = self._Engine.Device().create_command_encoder( &Default::default());
        USeg::FromLen( self._CachedTrainPasses[parityIdx].Len()).Traverse( |i| {
            let     bp = &self._CachedTrainPasses[parityIdx][i];
            let     mut pass = encoder.begin_compute_pass( &wgpu::ComputePassDescriptor::default());
            pass.set_pipeline( self._Pipelines.PipelineFor( bp.kind));
            pass.set_bind_group( 0, &bp.bind_group, &[]);
            pass.dispatch_workgroups( bp.grid_x, 1, 1);
        });
        encoder.copy_buffer_to_buffer( &self._Status, 0, &staging, 0, 16);
        self._Engine.Queue().submit( [encoder.finish()]);
        self._SubmittedBatches += 1;

        return Ok( self._Engine.BeginMappedReadback( staging, 16));
    }

    // Commit candidate
    pub fn  CommitCandidate(
        &mut self, loss: f32, nextCursor: u32, nextRngState: u64,
    )
    {
        core::mem::swap( &mut self._LiveParams, &mut self._CandidateParams);
        self._Parity = !self._Parity;
        self._Step += 1;
        self._Revision += 1;
        self._Cursor = nextCursor;
        self._RngState = nextRngState;
        self._LastLoss = loss;
    }

    // Train step
    pub fn  TrainStep(
        &mut self,
        tokens: Arr< '_, u32>,
        targets: Arr< '_, u32>,
        batchSize: u32,
        seqLen: u32,
        nextCursor: u32,
        learningRate: Option< f32>,
    ) -> Result< DecoderStepReport, LabyrinthError>
    {
        let     start = Instant::now();
        let     readback = self.SubmitStep( tokens, targets, batchSize, seqLen, learningRate)?;
        let     bytes = readback.WaitBytes( self._Engine).map_err( MapSwarmErr)?;
        self._DeviceToHostBytes += 16;
        let     status = BytesToU32( bytes.Arr());
        let     ( loss, validCount, flags) = DecodeStatusU32( status.Arr());
        let     ( meanLoss, validTokens) = CheckStatusResult( loss, validCount, flags, false)?;
        self.CommitCandidate( meanLoss, nextCursor, self._RngState);
        self._LastStepNanos = start.elapsed().as_nanos() as u64;

        return Ok( DecoderStepReport {
            revision:      self._Revision,
            step:          self._Step,
            loss:          meanLoss,
            valid_tokens:  validTokens,
            cursor:        self._Cursor,
            rng_state:     self._RngState,
            stop_reason:   DecoderStopReason::Completed,
            backend_label: "Wgpu",
        });
    }

    // Probe device non finite SGD rejects candidate
    #[cfg( feature = "tests")]
    pub fn  ProbeDeviceNonFiniteSgdRejectsCandidate( &mut self) -> Result< (), LabyrinthError>
    {
        let     nanBytes = f32::NAN.to_ne_bytes();
        self._Engine.Queue().write_buffer( &self._Grad, 0, &nanBytes);
        let     totalParams = self._Model.TotalParams();
        let     plan = [
            DispatchSpec::New(
                KernelKind::FillZeroU32,
                4,
                K_WORKGROUP_WIDTH,
                [4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
                0.0,
                &[BufSlot::Status],
            ),
            DispatchSpec::New(
                KernelKind::SgdCandidate,
                totalParams,
                K_WORKGROUP_WIDTH,
                [totalParams, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
                0.1,
                &[BufSlot::Params, BufSlot::Grad, BufSlot::Candidate, BufSlot::Status],
            ),
        ];
        let     _ = UploadPlanMeta( self._Engine, &self._Meta, Arr::from( &plan));
        let     passes = self.BuildBoundPasses( Arr::from( &plan))?;
        let     staging = self._Engine.CreateBuffer(
            "dec.wgpu.probe_staging",
            16,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        );
        let     mut encoder = self._Engine.Device().create_command_encoder( &Default::default());
        USeg::FromLen( passes.Len()).Traverse( |i| {
            let     bp = &passes[i];
            let     mut pass = encoder.begin_compute_pass( &wgpu::ComputePassDescriptor::default());
            pass.set_pipeline( self._Pipelines.PipelineFor( bp.kind));
            pass.set_bind_group( 0, &bp.bind_group, &[]);
            pass.dispatch_workgroups( bp.grid_x, 1, 1);
        });
        encoder.copy_buffer_to_buffer( &self._Status, 0, &staging, 0, 16);
        self._Engine.Queue().submit( [encoder.finish()]);
        let     bytes = self._Engine.BeginMappedReadback( staging, 16).WaitBytes( self._Engine).map_err( MapSwarmErr)?;
        let     status = BytesToU32( bytes.Arr());
        let     _ = CheckStatusResult( 1.0, 1, status[3], false)?;
        return Ok( ());
    }
}

//-------------------------------------------------------------------------------------------------
// WGPU IStagedWork Batch Slot

/// Exclusively borrows a WGPU training session and owns the staged token and target batches.
pub struct WgpuDecoderBatchSlot< 'a, 'b>
{
    _Session:         &'b mut WgpuDecoderTrainingSession< 'a>,
    _Tokens:          Buff< u32>,
    _Targets:         Buff< u32>,
    _BatchSize:       u32,
    _SeqLen:          u32,
    _NextCursor:      u32,
    _LearningRate:    Option< f32>,
    _Cancel:          Option< &'b CancellationToken>,
    _State:           SlotState,
    _CancelRequested: bool,
    _Readback:        Option< WgpuReadback>,
    _StagedLoss:      f32,
    _StagedValid:     u32,
    _Start:           Instant,
}

impl< 'a, 'b> WgpuDecoderBatchSlot< 'a, 'b>
{
    // Construct WgpuDecoderBatchSlot
    pub fn  New(
        session: &'b mut WgpuDecoderTrainingSession< 'a>,
        tokens: Arr< '_, u32>,
        targets: Arr< '_, u32>,
        nextCursor: u32,
    ) -> Self
    {
        let     cfg = *session.Model().Config();
        return Self {
            _Session:         session,
            _Tokens:          Buff::FromArr( tokens),
            _Targets:         Buff::FromArr( targets),
            _BatchSize:       cfg.batch_size,
            _SeqLen:          cfg.context_len,
            _NextCursor:      nextCursor,
            _LearningRate:    None,
            _Cancel:          None,
            _State:           SlotState::Idle,
            _CancelRequested: false,
            _Readback:        None,
            _StagedLoss:      0.0,
            _StagedValid:     0,
            _Start:           Instant::now(),
        };
    }

    // Construct with cancel
    pub fn  WithCancel( mut self, token: &'b CancellationToken) -> Self
    {
        self._Cancel = Some( token);
        return self;
    }

    // Construct with learning rate
    pub fn  WithLearningRate( mut self, lr: f32) -> Self
    {
        self._LearningRate = Some( lr);
        return self;
    }

    pub fn  Session( &self) -> &WgpuDecoderTrainingSession< 'a>
    {
        return self._Session;
    }
}

impl IStagedWork for WgpuDecoderBatchSlot< '_, '_>
{
    type Error = LabyrinthError;

    fn  CanSubmit( &self) -> bool
    {
        return self._State == SlotState::Idle;
    }

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), LabyrinthError>
    {
        if self._State != SlotState::Idle
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "WgpuDecoderBatchSlot can only submit when Idle",
            ));
        }
        if self._Cancel.is_some_and( |token| token.IsCancelled())
        {
            self._State = SlotState::Idle;
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::Cancelled,
                "WGPU batch cancelled before submit",
            ));
        }
        self._CancelRequested = false;
        self._Start = Instant::now();
        let     rb = self._Session.SubmitStep(
            self._Tokens.Arr(),
            self._Targets.Arr(),
            self._BatchSize,
            self._SeqLen,
            self._LearningRate,
        )?;
        self._Readback = Some( rb);
        self._State = SlotState::Pending;
        return Ok( ());
    }

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< LabyrinthError>
    {
        if self._State != SlotState::Pending
        {
            return PollStatus::CompletedErr( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "WgpuDecoderBatchSlot polled when not Pending",
            ));
        }
        let     engine = self._Session._Engine;
        let     Some( rb) = self._Readback.as_mut() else
        {
            self._State = SlotState::Failed;
            return PollStatus::CompletedErr( LabyrinthError::New(
                LabyrinthErrorKind::BackendExecution,
                "Missing WGPU readback handle",
            ));
        };
        return match rb.TryReadBytes( engine)
        {
            Ok( None) => PollStatus::Pending,
            Ok( Some( bytes)) => {
                self._Readback = None;
                self._Session._DeviceToHostBytes += 16;
                let     status = BytesToU32( bytes.Arr());
                let     ( loss, valid, flags) = DecodeStatusU32( status.Arr());
                let     cancelled = self._CancelRequested
                    || self._Cancel.is_some_and( |c| c.IsCancelled());
                match CheckStatusResult( loss, valid, flags, cancelled)
                {
                    Ok( ( l, v)) => {
                        self._StagedLoss = l;
                        self._StagedValid = v;
                        self._State = SlotState::Ready;
                        PollStatus::CompletedOk
                    }
                    Err( err) => {
                        self._State = SlotState::Failed;
                        PollStatus::CompletedErr( err)
                    }
                }
            }
            Err( err) => {
                self._Readback = None;
                self._State = SlotState::Failed;
                PollStatus::CompletedErr( MapSwarmErr( err))
            }
        };
    }

    // Request cancellation of pending work
    fn  CancelPending( &mut self)
    {
        if self._State == SlotState::Pending
        {
            self._CancelRequested = true;
        }
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), LabyrinthError>
    {
        if self._State != SlotState::Ready
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "WgpuDecoderBatchSlot cannot publish before Ready",
            ));
        }
        if self._CancelRequested || self._Cancel.is_some_and( |c| c.IsCancelled())
        {
            self.Discard();
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::Cancelled,
                "WGPU batch cancelled before publish",
            ));
        }
        let     rng = self._Session._RngState;
        self._Session.CommitCandidate( self._StagedLoss, self._NextCursor, rng);
        self._Session._LastStepNanos = self._Start.elapsed().as_nanos() as u64;
        self._State = SlotState::Idle;
        return Ok( ());
    }

    // Discard the staged result
    fn  Discard( &mut self)
    {
        self._State.DiscardWgpu( &mut self._Readback, self._Session._Engine);
        self._CancelRequested = false;
    }
}

impl Drop for WgpuDecoderBatchSlot< '_, '_>
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self) { self.Discard(); }
}

//-------------------------------------------------------------------------------------------------
// WGPU KV-Cache Inference Session & Token Slot

/// Borrows the WGPU engine and owns the model, compute pipelines, device parameters, and attention caches.
pub struct WgpuDecoderInferenceSession< 'a>
{
    _Engine:               &'a WgpuComputeEngine,
    _Pipelines:            WgpuDecoderPipelines,
    _Model:                PreparedDecoderModel,
    _Params:               wgpu::Buffer,
    _Meta:                 wgpu::Buffer,
    _LayerInput:           wgpu::Buffer,
    _LnOut:                wgpu::Buffer,
    _LnXhat:               wgpu::Buffer,
    _LnRstd:               wgpu::Buffer,
    _Q:                    wgpu::Buffer,
    _KCache:               wgpu::Buffer,
    _VCache:               wgpu::Buffer,
    _InferScores:          wgpu::Buffer,
    _AttnOut:              wgpu::Buffer,
    _ProjTmp:              wgpu::Buffer,
    _HMid:                 wgpu::Buffer,
    _FfnPre:               wgpu::Buffer,
    _FfnAct:               wgpu::Buffer,
    _Logits:               wgpu::Buffer,
    _InferArgmax:          wgpu::Buffer,
    _CommittedLen:         u32,
    _Tokens:               Stash< u32>,
    _LastLogits:           Buff< f32>,
    _HostToDeviceBytes:    u64,
    _DeviceToHostBytes:    u64,
    _ResidentDeviceBytes:  u64,
}

impl< 'a> WgpuDecoderInferenceSession< 'a>
{
    // Construct from parameters
    pub fn  NewFromParams(
        engine: &'a WgpuComputeEngine, model: &PreparedDecoderModel, params: Arr< '_, f32>,
    ) -> Result< Self, LabyrinthError>
    {
        if params.Len() != model.TotalParams()
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::ElementCountMismatch,
                "WGPU inference parameter count mismatch",
            ));
        }
        ValidateFiniteF32( params, "wgpu_infer_params")?;
        let     cfg = model.Config();
        let     pipelines = WgpuDecoderPipelines::Compile( engine);
        let     rw = wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_DST
            | wgpu::BufferUsages::COPY_SRC;

        let     paramBytes = F32SliceToBytes( params);
        let     paramBuf = engine.CreateBufferInit( "infer.wgpu.params", paramBytes.Arr().into(), rw);
        let     metaSize = ( K_MAX_TOKEN_PASSES as u64) * ( K_META_STRIDE_BYTES as u64);
        let     metaBuf = engine.CreateBuffer(
            "infer.wgpu.meta",
            metaSize,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );

        let     mut resident = ( paramBytes.Len() as u64) + metaSize;
        let     mut allocF32 = |label: &str, count: u32| -> wgpu::Buffer {
            let     bytes = ( ( count as u64).max( 1) * 4 + 3) & !3u64;
            resident += bytes;
            return engine.CreateBuffer( label, bytes, rw);
        };

        let     d = cfg.model_width;
        let     f = cfg.ffn_width;
        let     kvTotal = cfg.num_layers * cfg.context_len * d;
        return Ok( Self {
            _Engine:              engine,
            _Pipelines:           pipelines,
            _Model:               model.clone(),
            _Params:              paramBuf,
            _Meta:                metaBuf,
            _LayerInput:          allocF32( "infer.wgpu.layer_input", d),
            _LnOut:               allocF32( "infer.wgpu.ln_out", d),
            _LnXhat:              allocF32( "infer.wgpu.ln_xhat", d),
            _LnRstd:              allocF32( "infer.wgpu.ln_rstd", 1),
            _Q:                   allocF32( "infer.wgpu.q", d),
            _KCache:              allocF32( "infer.wgpu.k_cache", kvTotal),
            _VCache:              allocF32( "infer.wgpu.v_cache", kvTotal),
            _InferScores:         allocF32( "infer.wgpu.scores", cfg.num_heads * cfg.context_len),
            _AttnOut:             allocF32( "infer.wgpu.attn_out", d),
            _ProjTmp:             allocF32( "infer.wgpu.proj_tmp", d),
            _HMid:                allocF32( "infer.wgpu.h_mid", d),
            _FfnPre:              allocF32( "infer.wgpu.ffn_pre", f),
            _FfnAct:              allocF32( "infer.wgpu.ffn_act", f),
            _Logits:              allocF32( "infer.wgpu.logits", cfg.vocab_size),
            _InferArgmax:         allocF32( "infer.wgpu.argmax", 1),
            _CommittedLen:        0,
            _Tokens:              Stash::WithCapacity( cfg.context_len),
            _LastLogits:          Buff::FromDispenser( cfg.vocab_size, |_| 0.0f32),
            _HostToDeviceBytes:   paramBytes.Len() as u64,
            _DeviceToHostBytes:   0,
            _ResidentDeviceBytes: resident,
        });
    }

    // Construct from run
    pub fn  NewFromRun( engine: &'a WgpuComputeEngine, run: &DecoderRun) -> Result< Self, LabyrinthError>
    {
        return Self::NewFromParams( engine, run.Model(), run.Params());
    }

    #[inline]
    pub fn  CommittedLen( &self) -> u32
    {
        return self._CommittedLen;
    }

    #[inline]
    pub fn  Tokens( &self) -> Arr< '_, u32>
    {
        return self._Tokens.Arr();
    }

    #[inline]
    pub fn  LastLogits( &self) -> Arr< '_, f32>
    {
        return self._LastLogits.Arr();
    }

    #[inline]
    pub fn  DeviceToHostBytes( &self) -> u64
    {
        return self._DeviceToHostBytes;
    }

    fn  InferBufferRef( &self, slot: BufSlot) -> &wgpu::Buffer
    {
        return match slot
        {
            BufSlot::Params => &self._Params,
            BufSlot::LayerInput => &self._LayerInput,
            BufSlot::Ln1Out | BufSlot::Ln2Out | BufSlot::LnfOut => &self._LnOut,
            BufSlot::Ln1Xhat | BufSlot::Ln2Xhat | BufSlot::LnfXhat => &self._LnXhat,
            BufSlot::Ln1Rstd | BufSlot::Ln2Rstd | BufSlot::LnfRstd => &self._LnRstd,
            BufSlot::Q => &self._Q,
            BufSlot::KCache => &self._KCache,
            BufSlot::VCache => &self._VCache,
            BufSlot::InferScores => &self._InferScores,
            BufSlot::AttnOut => &self._AttnOut,
            BufSlot::ProjTmp => &self._ProjTmp,
            BufSlot::HMid => &self._HMid,
            BufSlot::FfnPre => &self._FfnPre,
            BufSlot::FfnAct => &self._FfnAct,
            BufSlot::Logits => &self._Logits,
            BufSlot::InferArgmax => &self._InferArgmax,
            _ => &self._Logits,
        };
    }

    // Submit token
    pub fn  SubmitToken( &mut self, token: u32) -> Result< WgpuReadback, LabyrinthError>
    {
        return self.SubmitTokenWithReadback( token, false);
    }

    // Submit token with readback
    fn  SubmitTokenWithReadback( &mut self, token: u32, fastArgmax: bool) -> Result< WgpuReadback, LabyrinthError>
    {
        let     cfg = self._Model.Config();
        if token >= cfg.vocab_size
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Inference token exceeds decoder vocabulary bounds",
            ));
        }
        if self._CommittedLen >= cfg.context_len
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "KV-cache context capacity reached",
            ));
        }
        let     plan = BuildInferTokenPlan( &self._Model, token, self._CommittedLen);
        let     metaBytes = UploadPlanMeta( self._Engine, &self._Meta, plan.Arr());
        self._HostToDeviceBytes += metaBytes;

        let     readBytes = if fastArgmax { 4u64 } else { ( cfg.vocab_size as u64) * 4 };
        let     staging = self._Engine.CreateBuffer(
            "infer.wgpu.readback_staging",
            readBytes,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        );
        let     mut encoder = self._Engine.Device().create_command_encoder( &Default::default());
        USeg::FromLen( plan.Len()).Traverse( |passIdx| {
            let     spec = &plan[passIdx];
            let     pipeline = self._Pipelines.PipelineFor( spec.kind);
            let     bindings = WgpuBindingSlots( spec.kind);
            let     mut entries = Stash::WithCapacity( ( bindings.len() + 1) as u32);
            entries.Push( wgpu::BindGroupEntry {
                binding:  0,
                resource: wgpu::BindingResource::Buffer( wgpu::BufferBinding {
                    buffer: &self._Meta,
                    offset: ( passIdx as u64) * ( K_META_STRIDE_BYTES as u64),
                    size:   NonZeroU64::new( 64),
                }),
            });
            let     mut bi = 0usize;
            while bi < bindings.len()
            {
                let     buf = self.InferBufferRef( spec.bufs[bi]);
                entries.Push( wgpu::BindGroupEntry {
                    binding:  bindings[bi],
                    resource: buf.as_entire_binding(),
                });
                bi += 1;
            }
            let     entriesBuff = entries.IntoBuff();
            let     entriesSlice: &[wgpu::BindGroupEntry< '_>] = entriesBuff.Arr().into();
            let     bindGroup = self._Engine.Device().create_bind_group( &wgpu::BindGroupDescriptor {
                label:   Some( KernelEntryName( spec.kind)),
                layout:  &pipeline.get_bind_group_layout( 0),
                entries: entriesSlice,
            });
            let     mut pass = encoder.begin_compute_pass( &wgpu::ComputePassDescriptor::default());
            pass.set_pipeline( pipeline);
            pass.set_bind_group( 0, &bindGroup, &[]);
            pass.dispatch_workgroups( spec.grid_x.min( K_MAX_WGPU_WORKGROUPS), 1, 1);
        });
        let     srcBuf = if fastArgmax { &self._InferArgmax } else { &self._Logits };
        encoder.copy_buffer_to_buffer( srcBuf, 0, &staging, 0, readBytes);
        self._Engine.Queue().submit( [encoder.finish()]);
        return Ok( self._Engine.BeginMappedReadback( staging, readBytes));
    }

    // Step token sync
    pub fn  StepTokenSync( &mut self, token: u32) -> Result< u32, LabyrinthError>
    {
        let     rb = self.SubmitToken( token)?;
        let     bytes = rb.WaitBytes( self._Engine).map_err( MapSwarmErr)?;
        let     logits = BytesToF32( bytes.Arr());
        self._DeviceToHostBytes += bytes.Len() as u64;
        ValidateFiniteF32( logits.Arr(), "wgpu_infer_logits")?;
        let     next = ArgmaxToken( logits.Arr());
        self._LastLogits = logits;
        self._Tokens.Push( token);
        self._CommittedLen += 1;
        return Ok( next);
    }

    // Prefill sync
    pub fn  PrefillSync( &mut self, prompt: Arr< '_, u32>) -> Result< u32, LabyrinthError>
    {
        if prompt.Len() == 0
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Prefill prompt must be non-empty",
            ));
        }
        let     mut next = 0u32;
        let     mut idx = 0u32;
        while idx < prompt.Len()
        {
            next = self.StepTokenSync( prompt[idx])?;
            idx += 1;
        }
        return Ok( next);
    }

    /// Greedy single-token step reading back only the 4-byte device-side argmax token ID.
    pub fn  StepTokenFastSync( &mut self, token: u32) -> Result< u32, LabyrinthError>
    {
        let     rb = self.SubmitTokenWithReadback( token, true)?;
        let     bytes = rb.WaitBytes( self._Engine).map_err( MapSwarmErr)?;
        let     tok = BytesToU32( bytes.Arr());
        self._DeviceToHostBytes += 4;
        let     next = tok[0];
        if next >= self._Model.Config().vocab_size
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::NonFiniteValue,
                "WGPU device argmax detected non-finite logits",
            ));
        }
        self._Tokens.Push( token);
        self._CommittedLen += 1;
        return Ok( next);
    }

    // Prefill fast sync
    pub fn  PrefillFastSync( &mut self, prompt: Arr< '_, u32>) -> Result< u32, LabyrinthError>
    {
        if prompt.Len() == 0
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Prefill prompt must be non-empty",
            ));
        }
        let     mut next = 0u32;
        let     mut idx = 0u32;
        while idx < prompt.Len()
        {
            next = self.StepTokenFastSync( prompt[idx])?;
            idx += 1;
        }
        return Ok( next);
    }
}

/// Owns one WGPU token candidate until completion is published or discarded.
pub struct WgpuDecoderTokenSlot< 'a, 'b>
{
    _Session:         &'b mut WgpuDecoderInferenceSession< 'a>,
    _PendingToken:    u32,
    _HasToken:        bool,
    _ExternalInput:   bool,
    _CancelRequested: bool,
    _State:           SlotState,
    _Readback:        Option< WgpuReadback>,
    _StagedLogits:    Buff< f32>,
    _NextToken:       u32,
}

impl< 'a, 'b> WgpuDecoderTokenSlot< 'a, 'b>
{
    // Construct WgpuDecoderTokenSlot
    pub fn  New( session: &'b mut WgpuDecoderInferenceSession< 'a>, token: u32) -> Self
    {
        return Self {
            _Session:         session,
            _PendingToken:    token,
            _HasToken:        true,
            _ExternalInput:   false,
            _CancelRequested: false,
            _State:           SlotState::Idle,
            _Readback:        None,
            _StagedLogits:    Buff::FromDispenser( 0, |_| 0.0f32),
            _NextToken:       0,
        };
    }

    // Construct with external input
    pub fn  WithExternalInput( mut self) -> Self
    {
        self._ExternalInput = true;
        self._HasToken = false;
        return self;
    }

    // Try to supply token
    pub fn  TrySupplyToken( &mut self, position: u32, token: u32) -> Result< bool, LabyrinthError>
    {
        if self._State != SlotState::Idle || self._HasToken || position != self._Session.CommittedLen()
        {
            return Ok( false);
        }
        if token >= self._Session._Model.Config().vocab_size
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                format!( "Supplied token ID {} out of vocab range", token),
            ));
        }
        self._PendingToken = token;
        self._HasToken = true;
        return Ok( true);
    }

    pub fn  NextToken( &self) -> u32
    {
        return self._NextToken;
    }

    pub fn  Session( &self) -> &WgpuDecoderInferenceSession< 'a>
    {
        return self._Session;
    }
}

impl IStagedWork for WgpuDecoderTokenSlot< '_, '_>
{
    type Error = LabyrinthError;

    fn  CanSubmit( &self) -> bool
    {
        return self._State == SlotState::Idle && self._HasToken;
    }

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), LabyrinthError>
    {
        if !self.CanSubmit()
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "WgpuDecoderTokenSlot is not ready to submit",
            ));
        }
        self._CancelRequested = false;
        self._Readback = Some( self._Session.SubmitToken( self._PendingToken)?);
        self._State = SlotState::Pending;
        return Ok( ());
    }

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< LabyrinthError>
    {
        if self._State != SlotState::Pending
        {
            return PollStatus::CompletedErr( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "WgpuDecoderTokenSlot polled when not Pending",
            ));
        }
        let     engine = self._Session._Engine;
        let     Some( rb) = self._Readback.as_mut() else
        {
            self._State = SlotState::Failed;
            return PollStatus::CompletedErr( LabyrinthError::New(
                LabyrinthErrorKind::BackendExecution,
                "Missing WGPU readback handle",
            ));
        };
        return match rb.TryReadBytes( engine)
        {
            Ok( None) => PollStatus::Pending,
            Ok( Some( bytes)) => {
                self._Readback = None;
                self._Session._DeviceToHostBytes += bytes.Len() as u64;
                if self._CancelRequested
                {
                    self._State = SlotState::Failed;
                    return PollStatus::CompletedErr( LabyrinthError::New(
                        LabyrinthErrorKind::Cancelled,
                        "WGPU token step cancelled",
                    ));
                }
                let     logits = BytesToF32( bytes.Arr());
                if let Err( err) = ValidateFiniteF32( logits.Arr(), "wgpu_slot_logits")
                {
                    self._State = SlotState::Failed;
                    return PollStatus::CompletedErr( err);
                }
                self._NextToken = ArgmaxToken( logits.Arr());
                self._StagedLogits = logits;
                self._State = SlotState::Ready;
                PollStatus::CompletedOk
            }
            Err( err) => {
                self._Readback = None;
                self._State = SlotState::Failed;
                PollStatus::CompletedErr( MapSwarmErr( err))
            }
        };
    }

    // Request cancellation of pending work
    fn  CancelPending( &mut self)
    {
        if self._State == SlotState::Pending
        {
            self._CancelRequested = true;
        }
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), LabyrinthError>
    {
        if self._State != SlotState::Ready
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "WgpuDecoderTokenSlot cannot publish before Ready",
            ));
        }
        self._Session._Tokens.Push( self._PendingToken);
        self._Session._CommittedLen += 1;
        self._Session._LastLogits = self._StagedLogits.clone();
        self._PendingToken = self._NextToken;
        self._HasToken = !self._ExternalInput;
        self._State = SlotState::Idle;
        return Ok( ());
    }

    // Discard the staged result
    fn  Discard( &mut self)
    {
        self._State.DiscardWgpu( &mut self._Readback, self._Session._Engine);
        self._CancelRequested = false;
        self._HasToken = !self._ExternalInput;
    }
}

impl Drop for WgpuDecoderTokenSlot< '_, '_>
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self) { self.Discard(); }
}

//-------------------------------------------------------------------------------------------------
// Utility helpers

fn  KernelEntryName( kind: KernelKind) -> &'static str
{
    return match kind
    {
        KernelKind::FillZero => "fill_zero",
        KernelKind::FillZeroU32 => "fill_zero_u32",
        KernelKind::EmbedFwd => "embed_fwd",
        KernelKind::EmbedTokBwd => "embed_tok_bwd",
        KernelKind::EmbedPosBwd => "embed_pos_bwd",
        KernelKind::LayerNormFwd => "layernorm_fwd",
        KernelKind::LayerNormBwdStats => "layernorm_bwd_stats",
        KernelKind::LayerNormBwdX => "layernorm_bwd_x",
        KernelKind::LayerNormBwdParams => "layernorm_bwd_params",
        KernelKind::LinearFwd => "linear_fwd",
        KernelKind::LinearBwdX => "linear_bwd_x",
        KernelKind::LinearBwdW => "linear_bwd_w",
        KernelKind::LinearBwdB => "linear_bwd_b",
        KernelKind::ReluFwd => "relu_fwd",
        KernelKind::ReluBwdInplace => "relu_bwd_inplace",
        KernelKind::VecAdd => "vec_add",
        KernelKind::AttnFwd => "attn_fwd",
        KernelKind::AttnBwdDScores => "attn_bwd_dscores",
        KernelKind::AttnBwdQ => "attn_bwd_q",
        KernelKind::AttnBwdKV => "attn_bwd_kv",
        KernelKind::CrossEntropyRows => "cross_entropy_rows",
        KernelKind::CrossEntropyReduce => "cross_entropy_reduce",
        KernelKind::CrossEntropyScale => "cross_entropy_scale",
        KernelKind::SgdCandidate => "sgd_candidate",
        KernelKind::KvEmbedTok => "kv_embed_tok",
        KernelKind::KvAttnScores => "kv_attn_scores",
        KernelKind::KvAttnOut => "kv_attn_out",
        KernelKind::KvArgmaxLogits => "kv_argmax_logits",
    };
}

// Bytes to u32
fn  BytesToU32( bytes: Arr< '_, u8>) -> Buff< u32>
{
    let     count = bytes.Len() / 4;
    return Buff::FromDispenser( count, |i| {
        let     off = i * 4;
        u32::from_ne_bytes( [bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
    });
}

// Bytes to f32
fn  BytesToF32( bytes: Arr< '_, u8>) -> Buff< f32>
{
    let     count = bytes.Len() / 4;
    return Buff::FromDispenser( count, |i| {
        let     off = i * 4;
        f32::from_ne_bytes( [bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
    });
}

// Argmax token
fn  ArgmaxToken( logits: Arr< '_, f32>) -> u32
{
    let     mut bestIdx = 0u32;
    let     mut bestVal = f32::NEG_INFINITY;
    USeg::FromLen( logits.Len()).Traverse( |i| {
        let     v = logits[i];
        if v > bestVal
        {
            bestVal = v;
            bestIdx = i;
        }
    });
    return bestIdx;
}

//-------------------------------------------------------------------------------------------------
