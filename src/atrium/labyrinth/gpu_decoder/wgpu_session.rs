// wgpu_session.rs --------------------------------------------------------------------------------
//! WGPU-resident decoder training and KV-cached inference sessions.

use core::num::NonZeroU64;
use std::time::Instant;

use super::common::*;
use crate::labyrinth::decoder::{
    DecoderRun, DecoderStepReport, DecoderStopReason, PreparedDecoderModel, ValidateTokens,
};
use crate::labyrinth::error::{ LabyrinthError, LabyrinthErrorKind };
use crate::labyrinth::tensor::ValidateFiniteF32;
use crate::silo::{ Arr, Buff, Stash, USeg };
use crate::swarm::{ WgpuComputeEngine, WgpuReadback };

pub(super) struct WgpuDecoderPipelines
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
    pub(super) fn Compile( engine: &WgpuComputeEngine) -> Self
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

    pub(super) fn PipelineFor( &self, kind: KernelKind) -> &wgpu::ComputePipeline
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
pub(super) fn  WgpuBindingSlots( kind: KernelKind) -> &'static [u32]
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
pub(super) struct WgpuBoundPass
{
    kind:       KernelKind,
    grid_x:     u32,
    bind_group: wgpu::BindGroup,
}

// Upload plan meta
pub(super) fn  UploadPlanMeta(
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
    pub(super) _Engine:               &'a WgpuComputeEngine,
    pub(super) _Pipelines:            WgpuDecoderPipelines,
    pub(super) _Model:                PreparedDecoderModel,
    pub(super) _LiveParams:           wgpu::Buffer,
    pub(super) _CandidateParams:      wgpu::Buffer,
    pub(super) _Grad:                 wgpu::Buffer,
    pub(super) _Tokens:               wgpu::Buffer,
    pub(super) _Targets:              wgpu::Buffer,
    pub(super) _Meta:                 wgpu::Buffer,
    pub(super) _LayerInput:           wgpu::Buffer,
    pub(super) _Ln1Out:               wgpu::Buffer,
    pub(super) _Ln1Xhat:              wgpu::Buffer,
    pub(super) _Ln1Rstd:              wgpu::Buffer,
    pub(super) _Q:                    wgpu::Buffer,
    pub(super) _K:                    wgpu::Buffer,
    pub(super) _V:                    wgpu::Buffer,
    pub(super) _Probs:                wgpu::Buffer,
    pub(super) _DProbs:               wgpu::Buffer,
    pub(super) _AttnOut:              wgpu::Buffer,
    pub(super) _HMid:                 wgpu::Buffer,
    pub(super) _Ln2Out:               wgpu::Buffer,
    pub(super) _Ln2Xhat:              wgpu::Buffer,
    pub(super) _Ln2Rstd:              wgpu::Buffer,
    pub(super) _FfnPre:               wgpu::Buffer,
    pub(super) _FfnAct:               wgpu::Buffer,
    pub(super) _LnfOut:               wgpu::Buffer,
    pub(super) _LnfXhat:              wgpu::Buffer,
    pub(super) _LnfRstd:              wgpu::Buffer,
    pub(super) _Logits:               wgpu::Buffer,
    pub(super) _ProjTmp:              wgpu::Buffer,
    pub(super) _GradH:                wgpu::Buffer,
    pub(super) _GradNextH:            wgpu::Buffer,
    pub(super) _GradSub:              wgpu::Buffer,
    pub(super) _GradQ:                wgpu::Buffer,
    pub(super) _GradK:                wgpu::Buffer,
    pub(super) _GradV:                wgpu::Buffer,
    pub(super) _GradFfn:              wgpu::Buffer,
    pub(super) _GradLogits:           wgpu::Buffer,
    pub(super) _LnStats:              wgpu::Buffer,
    pub(super) _RowLoss:              wgpu::Buffer,
    pub(super) _Status:               wgpu::Buffer,
    pub(super) _Parity:               bool,
    pub(super) _CachedTrainShape:     ( u32, u32),
    pub(super) _CachedTrainPasses:    [Buff< WgpuBoundPass>; 2],
    pub(super) _Step:                 u64,
    pub(super) _Revision:             u64,
    pub(super) _Cursor:               u32,
    pub(super) _RngState:             u64,
    pub(super) _LastLoss:             f32,
    pub(super) _HostToDeviceBytes:    u64,
    pub(super) _DeviceToHostBytes:    u64,
    pub(super) _ResidentDeviceBytes:  u64,
    pub(super) _SubmittedBatches:     u64,
    pub(super) _LastStepNanos:        u64,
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

    pub(super) fn BufferRef( &self, slot: BufSlot) -> &wgpu::Buffer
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
    pub(super) fn BuildBoundPasses(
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

pub struct WgpuDecoderInferenceSession< 'a>
{
    pub(super) _Engine:               &'a WgpuComputeEngine,
    pub(super) _Pipelines:            WgpuDecoderPipelines,
    pub(super) _Model:                PreparedDecoderModel,
    pub(super) _Params:               wgpu::Buffer,
    pub(super) _Meta:                 wgpu::Buffer,
    pub(super) _LayerInput:           wgpu::Buffer,
    pub(super) _LnOut:                wgpu::Buffer,
    pub(super) _LnXhat:               wgpu::Buffer,
    pub(super) _LnRstd:               wgpu::Buffer,
    pub(super) _Q:                    wgpu::Buffer,
    pub(super) _KCache:               wgpu::Buffer,
    pub(super) _VCache:               wgpu::Buffer,
    pub(super) _InferScores:          wgpu::Buffer,
    pub(super) _AttnOut:              wgpu::Buffer,
    pub(super) _ProjTmp:              wgpu::Buffer,
    pub(super) _HMid:                 wgpu::Buffer,
    pub(super) _FfnPre:               wgpu::Buffer,
    pub(super) _FfnAct:               wgpu::Buffer,
    pub(super) _Logits:               wgpu::Buffer,
    pub(super) _InferArgmax:          wgpu::Buffer,
    pub(super) _CommittedLen:         u32,
    pub(super) _Tokens:               Stash< u32>,
    pub(super) _LastLogits:           Buff< f32>,
    pub(super) _HostToDeviceBytes:    u64,
    pub(super) _DeviceToHostBytes:    u64,
    pub(super) _ResidentDeviceBytes:  u64,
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

    pub(super) fn InferBufferRef( &self, slot: BufSlot) -> &wgpu::Buffer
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
    pub(super) fn SubmitTokenWithReadback( &mut self, token: u32, fastArgmax: bool) -> Result< WgpuReadback, LabyrinthError>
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

pub(super) fn  BytesToU32( bytes: Arr< '_, u8>) -> Buff< u32>
{
    let     count = bytes.Len() / 4;
    return Buff::FromDispenser( count, |i| {
        let     off = i * 4;
        u32::from_ne_bytes( [bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
    });
}

// Bytes to f32
pub(super) fn  BytesToF32( bytes: Arr< '_, u8>) -> Buff< f32>
{
    let     count = bytes.Len() / 4;
    return Buff::FromDispenser( count, |i| {
        let     off = i * 4;
        f32::from_ne_bytes( [bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
    });
}

// Argmax token
