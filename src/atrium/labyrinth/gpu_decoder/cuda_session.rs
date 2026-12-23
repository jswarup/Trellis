// cuda_session.rs --------------------------------------------------------------------------------
//! CUDA-resident decoder training and KV-cached inference sessions.

use std::time::Instant;

use super::common::*;
use crate::labyrinth::decoder::{
    DecoderRun, DecoderStepReport, DecoderStopReason, PreparedDecoderModel, ValidateTokens,
};
use crate::labyrinth::error::{ LabyrinthError, LabyrinthErrorKind };
use crate::labyrinth::tensor::ValidateFiniteF32;
use crate::rube::PollStatus;
use crate::silo::{ Arr, Buff, Stash, USeg };
use crate::swarm::{
    BufferUsage, CudaArg, CudaBuffer, CudaOxideEngine, CudaProgram, CudaStream, IComputeBackend,
};

pub struct CudaDecoderTrainingSession< 'a>
{
    // Stream drops first so pending GPU work finishes before freeing device buffers/program.
    pub(super) _Stream:               CudaStream< 'a>,
    pub(super) _Engine:               &'a CudaOxideEngine,
    pub(super) _Program:              CudaProgram,
    pub(super) _Model:                PreparedDecoderModel,
    pub(super) _LiveParams:           CudaBuffer,
    pub(super) _CandidateParams:      CudaBuffer,
    pub(super) _Grad:                 CudaBuffer,
    pub(super) _Tokens:               CudaBuffer,
    pub(super) _Targets:              CudaBuffer,
    pub(super) _LayerInput:           CudaBuffer,
    pub(super) _Ln1Out:               CudaBuffer,
    pub(super) _Ln1Xhat:              CudaBuffer,
    pub(super) _Ln1Rstd:              CudaBuffer,
    pub(super) _Q:                    CudaBuffer,
    pub(super) _K:                    CudaBuffer,
    pub(super) _V:                    CudaBuffer,
    pub(super) _Probs:                CudaBuffer,
    pub(super) _DProbs:               CudaBuffer,
    pub(super) _AttnOut:              CudaBuffer,
    pub(super) _HMid:                 CudaBuffer,
    pub(super) _Ln2Out:               CudaBuffer,
    pub(super) _Ln2Xhat:              CudaBuffer,
    pub(super) _Ln2Rstd:              CudaBuffer,
    pub(super) _FfnPre:               CudaBuffer,
    pub(super) _FfnAct:               CudaBuffer,
    pub(super) _LnfOut:               CudaBuffer,
    pub(super) _LnfXhat:              CudaBuffer,
    pub(super) _LnfRstd:              CudaBuffer,
    pub(super) _Logits:               CudaBuffer,
    pub(super) _ProjTmp:              CudaBuffer,
    pub(super) _GradH:                CudaBuffer,
    pub(super) _GradNextH:            CudaBuffer,
    pub(super) _GradSub:              CudaBuffer,
    pub(super) _GradQ:                CudaBuffer,
    pub(super) _GradK:                CudaBuffer,
    pub(super) _GradV:                CudaBuffer,
    pub(super) _GradFfn:              CudaBuffer,
    pub(super) _GradLogits:           CudaBuffer,
    pub(super) _LnStats:              CudaBuffer,
    pub(super) _RowLoss:              CudaBuffer,
    pub(super) _Status:               CudaBuffer,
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

    pub(super) fn BufferRef( &self, slot: BufSlot) -> &CudaBuffer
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
    pub(super) fn LaunchPlanAsync( &self, plan: Arr< '_, DispatchSpec>) -> Result< (), LabyrinthError>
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
    pub(super) fn LaunchSingle( &self, spec: &DispatchSpec) -> Result< (), LabyrinthError>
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
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::FillZero | KernelKind::FillZeroU32 => unsafe {
                let     args = [CudaArg::Buffer( b0), CudaArg::U32( u[0])];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::EmbedFwd => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::EmbedTokBwd => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]), CudaArg::U32( u[3]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::EmbedPosBwd => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]), CudaArg::U32( u[3]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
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
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::LayerNormBwdStats => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::Buffer( b3),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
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
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::LayerNormBwdParams => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]), CudaArg::U32( u[5]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::LinearFwd => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]), CudaArg::U32( u[5]), CudaArg::U32( u[6]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::LinearBwdX => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]), CudaArg::U32( u[5]), CudaArg::U32( u[6]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::LinearBwdW => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]), CudaArg::U32( u[5]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::LinearBwdB => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]), CudaArg::U32( u[3]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::ReluFwd | KernelKind::ReluBwdInplace => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::VecAdd => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]), CudaArg::U32( u[3]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::AttnFwd => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::Buffer( b3), CudaArg::Buffer( b4),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]), CudaArg::U32( u[5]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::AttnBwdDScores => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::Buffer( b3),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]), CudaArg::U32( u[5]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::AttnBwdQ => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::AttnBwdKV => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::Buffer( b3), CudaArg::Buffer( b4), CudaArg::Buffer( b5),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]), CudaArg::U32( u[5]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::CrossEntropyRows => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::Buffer( b3), CudaArg::Buffer( b4),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::CrossEntropyReduce => unsafe {
                let     args = [CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::U32( u[0])];
                self._Stream.Launch( &func, ( 1, 1, 1), ( 1, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::CrossEntropyScale => unsafe {
                let     args = [CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::U32( u[0])];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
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
    pub(super) fn PollDecoded( &mut self, cancelled: bool) -> PollStatus< Result< ( f32, u32), LabyrinthError>>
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

pub struct CudaDecoderInferenceSession< 'a>
{
    pub(super) _Stream:               CudaStream< 'a>,
    pub(super) _Engine:               &'a CudaOxideEngine,
    pub(super) _Program:              CudaProgram,
    pub(super) _Model:                PreparedDecoderModel,
    pub(super) _Params:               CudaBuffer,
    pub(super) _LayerInput:           CudaBuffer,
    pub(super) _LnOut:                CudaBuffer,
    pub(super) _LnXhat:               CudaBuffer,
    pub(super) _LnRstd:               CudaBuffer,
    pub(super) _Q:                    CudaBuffer,
    pub(super) _KCache:               CudaBuffer,
    pub(super) _VCache:               CudaBuffer,
    pub(super) _InferScores:          CudaBuffer,
    pub(super) _AttnOut:              CudaBuffer,
    pub(super) _ProjTmp:              CudaBuffer,
    pub(super) _HMid:                 CudaBuffer,
    pub(super) _FfnPre:               CudaBuffer,
    pub(super) _FfnAct:               CudaBuffer,
    pub(super) _Logits:               CudaBuffer,
    pub(super) _InferArgmax:          CudaBuffer,
    pub(super) _CommittedLen:         u32,
    pub(super) _Tokens:               Stash< u32>,
    pub(super) _LastLogits:           Buff< f32>,
    pub(super) _HostToDeviceBytes:    u64,
    pub(super) _DeviceToHostBytes:    u64,
    pub(super) _ResidentDeviceBytes:  u64,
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

    pub(super) fn InferBufferRef( &self, slot: BufSlot) -> &CudaBuffer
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
    pub(super) fn LaunchInferSingle( &self, spec: &DispatchSpec) -> Result< (), LabyrinthError>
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
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::KvEmbedTok => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::KvAttnScores | KernelKind::KvAttnOut => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::KvArgmaxLogits => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::U32( u[0]),
                ];
                self._Stream.Launch( &func, ( 1, 1, 1), ( 1, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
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
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::LinearFwd => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1), CudaArg::Buffer( b2),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                    CudaArg::U32( u[3]), CudaArg::U32( u[4]), CudaArg::U32( u[5]), CudaArg::U32( u[6]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
            KernelKind::ReluFwd => unsafe {
                let     args = [
                    CudaArg::Buffer( b0), CudaArg::Buffer( b1),
                    CudaArg::U32( u[0]), CudaArg::U32( u[1]), CudaArg::U32( u[2]),
                ];
                self._Stream.Launch( &func, ( spec.grid_x, 1, 1), ( spec.block_x, 1, 1), Arr::from( &args))
            },
            // SAFETY: CUDA kernel launches pass device pointers and scalar arguments matching the compiled `decoder_kernels.cu` ABI.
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

