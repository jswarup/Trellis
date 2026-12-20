// common.rs --------------------------------------------------------------------------------------
//! Shared GPU decoder constants, slot state, dispatch plan builders, and host conversion helpers.

use crate::labyrinth::corpus::K_IGNORE_TARGET;
use crate::labyrinth::decoder::PreparedDecoderModel;
use crate::labyrinth::error::{ LabyrinthError, LabyrinthErrorKind };
use crate::silo::{ Arr, Buff, Stash, USeg };
use crate::swarm::CudaStream;
#[cfg( feature = "gpu-wgpu")]
use crate::swarm::{ WgpuComputeEngine, WgpuReadback };


pub const K_DECODER_CUDA_SOURCE: &str = include_str!( "../decoder_kernels.cu");
#[cfg( feature = "gpu-wgpu")]
pub const K_DECODER_WGSL_SOURCE: &str = include_str!( "../decoder_kernels.wgsl");
pub(super) const K_WORKGROUP_WIDTH: u32 = 64;
#[cfg( feature = "gpu-wgpu")]
pub(super) const K_META_STRIDE_BYTES: usize = 256;
#[cfg( feature = "gpu-wgpu")]
pub(super) const K_MAX_WGPU_WORKGROUPS: u32 = 65535;
pub(super) const K_MAX_TRAIN_PASSES: u32 = 1024;
pub(super) const K_MAX_TOKEN_PASSES: u32 = 256;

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
pub(super) enum SlotState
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
    pub(super) fn DiscardCuda( &mut self, stream: &CudaStream< '_>)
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
    #[cfg( feature = "gpu-wgpu")]
    pub(super) fn DiscardWgpu( &mut self, readback: &mut Option< WgpuReadback>, engine: &WgpuComputeEngine)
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
pub(super) enum KernelKind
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
pub(super) enum BufSlot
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
pub(super) struct DispatchSpec
{
    pub(super) kind:   KernelKind,
    pub(super) grid_x: u32,
    pub(super) block_x: u32,
    pub(super) meta_u: [u32; 12],
    pub(super) meta_f: f32,
    pub(super) bufs:   [BufSlot; 7],
}

impl DispatchSpec
{
    // Construct DispatchSpec
    pub(super) fn New(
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
    #[cfg( feature = "gpu-wgpu")]
    pub(super) fn  MetaBytes( &self) -> [u8; 64]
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
pub(super) fn MapSwarmErr( err: crate::swarm::SwarmError) -> LabyrinthError
{
    return LabyrinthError::from( err);
}

// F32 slice to bytes
pub(super) fn F32SliceToBytes( src: Arr< '_, f32>) -> Buff< u8>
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
pub(super) fn U32SliceToBytes( src: Arr< '_, u32>) -> Buff< u8>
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
pub(super) fn DecodeStatusU32( status: Arr< '_, u32>) -> ( f32, u32, u32)
{
    let     meanLoss = f32::from_bits( status[0]);
    let     validCount = status[2];
    let     flags = status[3];
    return ( meanLoss, validCount, flags);
}

// Check status result
pub(super) fn CheckStatusResult(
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
pub(super) fn PushForwardLayerPasses(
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
pub(super) fn PushBackwardLayerPasses(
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
pub(super) fn BuildDecoderPlan(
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
pub(super) fn BuildInferTokenPlan(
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


pub(super) fn KernelEntryName( kind: KernelKind) -> &'static str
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

// Argmax token
pub(super) fn ArgmaxToken( logits: Arr< '_, f32>) -> u32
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
