// decoder/mod.rs --------------------------------------------------------------------------------
//! Prepared transformer layouts, batch staging, training workspaces, and owned decoder runs.

#[path = "../generation.rs"]
mod generation;
pub mod kernels;
pub mod model;
pub mod slots;

pub use generation::{
    DecoderCommand, DecoderCommandOutput, DecoderInference, DecoderProjectionMetrics,
    DecoderTokenSlot, GenerationReport, GenerationRequest, GenerationStopReason,
};
pub(crate) use kernels::*;
pub use model::*;
pub use slots::*;

use crate::flock::CpuOutputPartition;
use crate::heist::ScopedExecutor;
use crate::heist::token::CancellationToken;
use crate::labyrinth::corpus::{
    ByteCorpus, SplitMix64,
};
use crate::labyrinth::error::{ LabyrinthError, LabyrinthErrorKind };
use crate::labyrinth::tensor::ValidateFiniteF32;
use crate::silo::{ Arr, Buff, MutArr, USeg };

//-------------------------------------------------------------------------------------------------

/// Owns reusable forward-pass activation buffers for one transformer layer.
struct LayerWorkspace
{
    input:    Buff< f32>,
    ln1_out:  Buff< f32>,
    ln1_xhat: Buff< f32>,
    ln1_rstd: Buff< f32>,
    q:        Buff< f32>,
    k:        Buff< f32>,
    v:        Buff< f32>,
    probs:    Buff< f32>,
    attn_out: Buff< f32>,
    h_mid:    Buff< f32>,
    ln2_out:  Buff< f32>,
    ln2_xhat: Buff< f32>,
    ln2_rstd: Buff< f32>,
    ffn_pre:  Buff< f32>,
    ffn_act:  Buff< f32>,
}

impl LayerWorkspace
{
    // Construct LayerWorkspace
    pub(super) fn New( actLen: u32, seqTokens: u32, probLen: u32, ffnLen: u32) -> Self
    {
        return Self {
            input:    Buff::FromDispenser( actLen, |_| 0.0f32),
            ln1_out:  Buff::FromDispenser( actLen, |_| 0.0f32),
            ln1_xhat: Buff::FromDispenser( actLen, |_| 0.0f32),
            ln1_rstd: Buff::FromDispenser( seqTokens, |_| 0.0f32),
            q:        Buff::FromDispenser( actLen, |_| 0.0f32),
            k:        Buff::FromDispenser( actLen, |_| 0.0f32),
            v:        Buff::FromDispenser( actLen, |_| 0.0f32),
            probs:    Buff::FromDispenser( probLen, |_| 0.0f32),
            attn_out: Buff::FromDispenser( actLen, |_| 0.0f32),
            h_mid:    Buff::FromDispenser( actLen, |_| 0.0f32),
            ln2_out:  Buff::FromDispenser( actLen, |_| 0.0f32),
            ln2_xhat: Buff::FromDispenser( actLen, |_| 0.0f32),
            ln2_rstd: Buff::FromDispenser( seqTokens, |_| 0.0f32),
            ffn_pre:  Buff::FromDispenser( ffnLen, |_| 0.0f32),
            ffn_act:  Buff::FromDispenser( ffnLen, |_| 0.0f32),
        };
    }
}

/// Owns reusable buffers for a decoder training step across all layers.
struct DecoderWorkspace
{
    layers:      Buff< LayerWorkspace>,
    final_in:    Buff< f32>,
    lnf_out:     Buff< f32>,
    lnf_xhat:    Buff< f32>,
    lnf_rstd:    Buff< f32>,
    logits:      Buff< f32>,
    grad_h:      Buff< f32>,
    grad_next_h: Buff< f32>,
    grad_sub:    Buff< f32>,
    grad_q:      Buff< f32>,
    grad_k:      Buff< f32>,
    grad_v:      Buff< f32>,
    grad_ffn:    Buff< f32>,
    grad_logits: Buff< f32>,
}

impl DecoderWorkspace
{
    // Construct DecoderWorkspace
    pub(super) fn New( model: &PreparedDecoderModel) -> Self
    {
        let     cfg = model.Config();
        let     seqTokens = model._BatchTokenDesc.ElementCount();
        let     actLen = model._ActivationDesc.ElementCount();
        let     probLen = model._AttnProbDesc.ElementCount();
        let     ffnLen = model._FfnHiddenDesc.ElementCount();
        let     logitsLen = model._LogitsDesc.ElementCount();

        let     layers = Buff::FromDispenser( cfg.num_layers, |_| {
            LayerWorkspace::New( actLen, seqTokens, probLen, ffnLen)
        });
        return Self {
            layers,
            final_in:    Buff::FromDispenser( actLen, |_| 0.0f32),
            lnf_out:     Buff::FromDispenser( actLen, |_| 0.0f32),
            lnf_xhat:    Buff::FromDispenser( actLen, |_| 0.0f32),
            lnf_rstd:    Buff::FromDispenser( seqTokens, |_| 0.0f32),
            logits:      Buff::FromDispenser( logitsLen, |_| 0.0f32),
            grad_h:      Buff::FromDispenser( actLen, |_| 0.0f32),
            grad_next_h: Buff::FromDispenser( actLen, |_| 0.0f32),
            grad_sub:    Buff::FromDispenser( actLen, |_| 0.0f32),
            grad_q:      Buff::FromDispenser( actLen, |_| 0.0f32),
            grad_k:      Buff::FromDispenser( actLen, |_| 0.0f32),
            grad_v:      Buff::FromDispenser( actLen, |_| 0.0f32),
            grad_ffn:    Buff::FromDispenser( ffnLen, |_| 0.0f32),
            grad_logits: Buff::FromDispenser( logitsLen, |_| 0.0f32),
        };
    }
}

//-------------------------------------------------------------------------------------------------

/// Exclusive owner of live decoder parameters, staged updates, workspace, cursor, and PRNG state.
pub struct DecoderRun
{
    pub(super) _Model:             PreparedDecoderModel,
    pub(super) _Params:            Buff< f32>,
    pub(super) _Candidate:         Buff< f32>,
    pub(super) _Grad:              Buff< f32>,
    _Workspace:                    DecoderWorkspace,
    pub(super) _Step:              u64,
    pub(super) _Revision:          u64,
    pub(super) _Cursor:            u32,
    pub(super) _Rng:               SplitMix64,
    pub(super) _CorpusFingerprint: Option< u64>,
    pub(super) _Optimizer:         OptimizerKind,
    pub(super) _Moment1:           Buff< f32>,
    pub(super) _Moment2:           Buff< f32>,
    pub(super) _CandidateM1:       Buff< f32>,
    pub(super) _CandidateM2:       Buff< f32>,
    pub(super) _LastLoss:          f32,
    pub(super) _StagedLoss:        f32,
    pub(super) _StagedValid:       u32,
    pub(super) _StagedCursor:      u32,
    pub(super) _HasStaged:         bool,
}

impl DecoderRun
{
    #[inline]
    pub fn  Model( &self) -> &PreparedDecoderModel
    {
        return &self._Model;
    }

    #[inline]
    pub fn  Params( &self) -> Arr< '_, f32>
    {
        return self._Params.Arr();
    }

    #[inline]
    pub fn  Grad( &self) -> Arr< '_, f32>
    {
        return self._Grad.Arr();
    }

    #[inline]
    pub fn  ParamSlice( &self, region: &ParamRegionInfo) -> Arr< '_, f32>
    {
        return self._Params.Arr().Slice( region.offset, region.len);
    }

    #[inline]
    pub fn  GradSlice( &self, region: &ParamRegionInfo) -> Arr< '_, f32>
    {
        return self._Grad.Arr().Slice( region.offset, region.len);
    }

    #[inline]
    pub fn  StepCount( &self) -> u64
    {
        return self._Step;
    }

    #[inline]
    pub fn  Revision( &self) -> u64
    {
        return self._Revision;
    }

    #[inline]
    pub fn  Cursor( &self) -> u32
    {
        return self._Cursor;
    }

    #[inline]
    pub fn  HasStaged( &self) -> bool
    {
        return self._HasStaged;
    }

    // Discard staged
    #[inline]
    pub fn  DiscardStaged( &mut self)
    {
        self._HasStaged = false;
    }

    #[inline]
    pub fn  RngState( &self) -> u64
    {
        return self._Rng.State();
    }

    #[inline]
    pub fn  LastLoss( &self) -> f32
    {
        return self._LastLoss;
    }

    #[inline]
    pub fn  Optimizer( &self) -> OptimizerKind
    {
        return self._Optimizer;
    }

    #[inline]
    pub fn  Moment1( &self) -> Arr< '_, f32>
    {
        return self._Moment1.Arr();
    }

    #[inline]
    pub fn  Moment2( &self) -> Arr< '_, f32>
    {
        return self._Moment2.Arr();
    }

    // Construct with optimizer
    pub fn  WithOptimizer( mut self, optimizer: OptimizerKind) -> Result< Self, LabyrinthError>
    {
        optimizer.Validate()?;
        self._Optimizer = optimizer;
        if matches!( optimizer, OptimizerKind::Adam { .. }) && self._Moment1.IsEmpty()
        {
            let     total = self._Model.TotalParams();
            self._Moment1 = Buff::FromDispenser( total, |_| 0.0f32);
            self._Moment2 = Buff::FromDispenser( total, |_| 0.0f32);
            self._CandidateM1 = Buff::FromDispenser( total, |_| 0.0f32);
            self._CandidateM2 = Buff::FromDispenser( total, |_| 0.0f32);
        }
        return Ok( self);
    }

    // Restore Adam state
    pub(super) fn   RestoreAdamState(
        &mut self, optimizer: OptimizerKind, m1: Arr< '_, f32>, m2: Arr< '_, f32>,
    ) -> Result< (), LabyrinthError>
    {
        optimizer.Validate()?;
        let     total = self._Model.TotalParams();
        if m1.Len() != total || m2.Len() != total
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::ElementCountMismatch,
                "Restored Adam moment count mismatch",
            ));
        }
        ValidateFiniteF32( m1, "decoder_adam_m1")?;
        ValidateFiniteF32( m2, "decoder_adam_m2")?;
        self._Optimizer = optimizer;
        self._Moment1 = Buff::FromArr( m1);
        self._Moment2 = Buff::FromArr( m2);
        self._CandidateM1 = Buff::FromArr( m1);
        self._CandidateM2 = Buff::FromArr( m2);
        return Ok( ());
    }

    // Set cursor and rng
    pub fn  SetCursorAndRng( &mut self, cursor: u32, rngState: u64)
    {
        self._Cursor = cursor;
        self._Rng = SplitMix64::New( rngState);
    }

    pub(crate) fn   SetLastLoss( &mut self, loss: f32)
    {
        self._LastLoss = loss;
    }

    pub(super) fn  CorpusFingerprint( &self) -> Option< u64>
    {
        return self._CorpusFingerprint;
    }

    // Bind corpus
    pub(super) fn  BindCorpus( &mut self, fingerprint: u64)
    {
        self._CorpusFingerprint = Some( fingerprint);
    }

    /// Run forward pass on `[batchSize, seqLen]` token IDs and return `[batchSize * seqLen * vocab_size]` logits.
    pub fn  ForwardLogits(
        &mut self, tokens: Arr< '_, u32>, batchSize: u32, seqLen: u32,
    ) -> Result< Arr< '_, f32>, LabyrinthError>
    {
        return self.ForwardLogitsCore( tokens, None, None, batchSize, seqLen, 1);
    }

    /// Run forward pass with `workers` parallel CPU threads via `CpuOutputPartition`.
    pub fn  ForwardLogitsWithWorkers(
        &mut self, tokens: Arr< '_, u32>, batchSize: u32, seqLen: u32, workers: u32,
    ) -> Result< Arr< '_, f32>, LabyrinthError>
    {
        return self.ForwardLogitsCore( tokens, None, None, batchSize, seqLen, workers.max( 1));
    }

    /// Run forward pass over packed documents with per-token positions and document-boundary masks.
    pub fn  ForwardLogitsPacked(
        &mut self,
        tokens: Arr< '_, u32>,
        positions: Arr< '_, u32>,
        docIds: Arr< '_, u32>,
        batchSize: u32,
        seqLen: u32,
    ) -> Result< Arr< '_, f32>, LabyrinthError>
    {
        return self.ForwardLogitsCore( tokens, Some( positions), Some( docIds), batchSize, seqLen, 1);
    }

    // Forward logits core
    pub(super) fn ForwardLogitsCore(
        &mut self,
        tokens: Arr< '_, u32>,
        positions: Option< Arr< '_, u32>>,
        docIds: Option< Arr< '_, u32>>,
        batchSize: u32,
        seqLen: u32,
        workers: u32,
    ) -> Result< Arr< '_, f32>, LabyrinthError>
    {
        let     cfg = *self._Model.Config();
        if batchSize == 0
            || batchSize > cfg.batch_size
            || seqLen == 0
            || seqLen > cfg.context_len
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Forward batchSize/seqLen must be non-zero and within prepared model bounds",
            ));
        }
        let     totalToks = batchSize * seqLen;
        if tokens.Len() != totalToks
            || positions.is_some_and( |p| p.Len() != totalToks)
            || docIds.is_some_and( |d| d.Len() != totalToks)
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::ElementCountMismatch,
                format!( "Expected {} input tokens/metadata, got {}", totalToks, tokens.Len()),
            ));
        }
        if let Some( pos) = positions
        {
            let     mut badPos = false;
            pos.USeg().Span( |idx| {
                if pos[idx] >= cfg.context_len
                {
                    badPos = true;
                    return false;
                }
                return true;
            });
            if badPos
            {
                return Err( LabyrinthError::New(
                    LabyrinthErrorKind::InvalidDimension,
                    "Packed position index exceeds context_len",
                ));
            }
        }
        ValidateTokens( tokens, cfg.vocab_size, false)?;

        let     params = self._Params.Arr();
        let     tokEmb = params.Slice( self._Model._TokEmbOffset, cfg.vocab_size * cfg.model_width);
        let     posEmb = params.Slice( self._Model._PosEmbOffset, cfg.context_len * cfg.model_width);

        // Embedding lookup -> layer 0 input
        {
            let     mut firstIn = self._Workspace.layers[0].input.MutArr();
            EmbeddingForward(
                tokens,
                positions,
                tokEmb,
                posEmb,
                firstIn.Slice( 0, totalToks * cfg.model_width),
                batchSize,
                seqLen,
                cfg.model_width,
            );
        }

        let     d = cfg.model_width;
        let     f = cfg.ffn_width;
        let     eps = cfg.layer_norm_eps;
        let     heads = cfg.num_heads;
        let     numLayers = cfg.num_layers;

        let     mut l = 0u32;
        while l < numLayers
        {
            let     blk = self._Model._Blocks[l];
            let     ( mut lwSlice, mut rest) = self._Workspace.layers.MutArr().SplitAt( l + 1);
            let     lw = lwSlice.GetMut( l).unwrap();

            let     actLen = totalToks * d;
            LayerNormForward(
                lw.input.Arr().Slice( 0, actLen),
                params.Slice( blk.ln1_gamma, d),
                params.Slice( blk.ln1_beta, d),
                lw.ln1_out.MutArr().Slice( 0, actLen),
                lw.ln1_xhat.MutArr().Slice( 0, actLen),
                lw.ln1_rstd.MutArr().Slice( 0, totalToks),
                totalToks,
                d,
                eps,
            );
            let     ln1Out = lw.ln1_out.Arr().Slice( 0, actLen);
            LinearForward( ln1Out, params.Slice( blk.wq, d * d), params.Slice( blk.bq, d), lw.q.MutArr().Slice( 0, actLen), totalToks, d, d, workers);
            LinearForward( ln1Out, params.Slice( blk.wk, d * d), params.Slice( blk.bk, d), lw.k.MutArr().Slice( 0, actLen), totalToks, d, d, workers);
            LinearForward( ln1Out, params.Slice( blk.wv, d * d), params.Slice( blk.bv, d), lw.v.MutArr().Slice( 0, actLen), totalToks, d, d, workers);

            CausalAttentionForward(
                lw.q.Arr().Slice( 0, actLen),
                lw.k.Arr().Slice( 0, actLen),
                lw.v.Arr().Slice( 0, actLen),
                docIds,
                lw.probs.MutArr().Slice( 0, batchSize * heads * seqLen * seqLen),
                lw.attn_out.MutArr().Slice( 0, actLen),
                batchSize,
                seqLen,
                d,
                heads,
            );
            LinearForward(
                lw.attn_out.Arr().Slice( 0, actLen),
                params.Slice( blk.wo, d * d),
                params.Slice( blk.bo, d),
                lw.h_mid.MutArr().Slice( 0, actLen),
                totalToks,
                d,
                d,
                workers,
            );
            AddIntoMut( lw.input.Arr().Slice( 0, actLen), lw.h_mid.MutArr().Slice( 0, actLen));

            LayerNormForward(
                lw.h_mid.Arr().Slice( 0, actLen),
                params.Slice( blk.ln2_gamma, d),
                params.Slice( blk.ln2_beta, d),
                lw.ln2_out.MutArr().Slice( 0, actLen),
                lw.ln2_xhat.MutArr().Slice( 0, actLen),
                lw.ln2_rstd.MutArr().Slice( 0, totalToks),
                totalToks,
                d,
                eps,
            );
            LinearForward(
                lw.ln2_out.Arr().Slice( 0, actLen),
                params.Slice( blk.w1, f * d),
                params.Slice( blk.b1, f),
                lw.ffn_pre.MutArr().Slice( 0, totalToks * f),
                totalToks,
                d,
                f,
                workers,
            );
            ReluForward(
                lw.ffn_pre.Arr().Slice( 0, totalToks * f),
                lw.ffn_act.MutArr().Slice( 0, totalToks * f),
            );

            let     mut nextBuf = if l + 1 < numLayers
            {
                rest.GetMut( 0).unwrap().input.MutArr()
            }
            else
            {
                self._Workspace.final_in.MutArr()
            };
            LinearForward(
                lw.ffn_act.Arr().Slice( 0, totalToks * f),
                params.Slice( blk.w2, d * f),
                params.Slice( blk.b2, d),
                nextBuf.Slice( 0, actLen),
                totalToks,
                f,
                d,
                workers,
            );
            AddIntoMut( lw.h_mid.Arr().Slice( 0, actLen), nextBuf.Slice( 0, actLen));

            l += 1;
        }

        let     actLen = totalToks * d;
        LayerNormForward(
            self._Workspace.final_in.Arr().Slice( 0, actLen),
            params.Slice( self._Model._LnFGammaOffset, d),
            params.Slice( self._Model._LnFBetaOffset, d),
            self._Workspace.lnf_out.MutArr().Slice( 0, actLen),
            self._Workspace.lnf_xhat.MutArr().Slice( 0, actLen),
            self._Workspace.lnf_rstd.MutArr().Slice( 0, totalToks),
            totalToks,
            d,
            eps,
        );
        let     logitsLen = totalToks * cfg.vocab_size;
        LinearForward(
            self._Workspace.lnf_out.Arr().Slice( 0, actLen),
            params.Slice( self._Model._WVocabOffset, cfg.vocab_size * d),
            params.Slice( self._Model._BVocabOffset, cfg.vocab_size),
            self._Workspace.logits.MutArr().Slice( 0, logitsLen),
            totalToks,
            d,
            cfg.vocab_size,
            workers,
        );

        let     outLogits = self._Workspace.logits.Arr().Slice( 0, logitsLen);
        ValidateFiniteF32( outLogits, "decoder_logits")?;
        return Ok( outLogits);
    }

    /// Evaluate cross-entropy loss on `[batchSize, seqLen]` without modifying live weights, step, or cursor.
    pub fn  EvaluateLoss(
        &mut self, inputs: Arr< '_, u32>, targets: Arr< '_, u32>, batchSize: u32, seqLen: u32,
    ) -> Result< ( f32, u32), LabyrinthError>
    {
        let     cfg = *self._Model.Config();
        if targets.Len() != batchSize * seqLen
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::ElementCountMismatch,
                "Target length mismatch for evaluation",
            ));
        }
        ValidateTokens( targets, cfg.vocab_size, true)?;
        let     _ = self.ForwardLogits( inputs, batchSize, seqLen)?;
        let     totalToks = batchSize * seqLen;
        let     logitsLen = totalToks * cfg.vocab_size;
        return CrossEntropyLossAndGrad(
            self._Workspace.logits.Arr().Slice( 0, logitsLen),
            targets,
            self._Workspace.grad_logits.MutArr().Slice( 0, logitsLen),
            totalToks,
            cfg.vocab_size,
        );
    }

    /// Evaluate average cross-entropy loss across all windows of the validation split of `corpus`.
    pub fn  EvaluateCorpus(
        &mut self, corpus: &ByteCorpus, isValidation: bool,
    ) -> Result< f32, LabyrinthError>
    {
        let     cfg = *self._Model.Config();
        if corpus.ContextLen() != cfg.context_len
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Corpus context length does not match model context_len",
            ));
        }
        let     totalWins = if isValidation { corpus.ValWindowCount() } else { corpus.TrainWindowCount() };
        let     mut winIn = Buff::FromDispenser( cfg.context_len, |_| 0u32);
        let     mut winTgt = Buff::FromDispenser( cfg.context_len, |_| 0u32);
        let     mut sumLoss = 0.0f64;
        let     mut w = 0u32;
        while w < totalWins
        {
            corpus.ReadWindow( isValidation, w, winIn.MutArr(), winTgt.MutArr())?;
            let     ( loss, _) = self.EvaluateLoss( winIn.Arr(), winTgt.Arr(), 1, cfg.context_len)?;
            sumLoss += f64::from( loss);
            w += 1;
        }
        return Ok( ( sumLoss / f64::from( totalWins)) as f32);
    }

    // Stage step
    pub fn  StageStep(
        &mut self,
        inputs: Arr< '_, u32>,
        targets: Arr< '_, u32>,
        nextCursor: u32,
        cancel: Option< &CancellationToken>,
    ) -> Result< DecoderStopReason, LabyrinthError>
    {
        return self.StageStepCore( inputs, targets, None, None, nextCursor, 1, cancel);
    }

    // Stage step with workers
    pub fn  StageStepWithWorkers(
        &mut self,
        inputs: Arr< '_, u32>,
        targets: Arr< '_, u32>,
        nextCursor: u32,
        workers: u32,
        cancel: Option< &CancellationToken>,
    ) -> Result< DecoderStopReason, LabyrinthError>
    {
        return self.StageStepCore( inputs, targets, None, None, nextCursor, workers.max( 1), cancel);
    }

    // Stage step packed
    pub fn  StageStepPacked(
        &mut self,
        inputs: Arr< '_, u32>,
        targets: Arr< '_, u32>,
        positions: Arr< '_, u32>,
        docIds: Arr< '_, u32>,
        nextCursor: u32,
        cancel: Option< &CancellationToken>,
    ) -> Result< DecoderStopReason, LabyrinthError>
    {
        return self.StageStepCore(
            inputs, targets, Some( positions), Some( docIds), nextCursor, 1, cancel,
        );
    }

    // Stage step core
    #[allow( clippy::too_many_arguments)]
    pub(super) fn StageStepCore(
        &mut self,
        inputs: Arr< '_, u32>,
        targets: Arr< '_, u32>,
        positions: Option< Arr< '_, u32>>,
        docIds: Option< Arr< '_, u32>>,
        nextCursor: u32,
        workers: u32,
        cancel: Option< &CancellationToken>,
    ) -> Result< DecoderStopReason, LabyrinthError>
    {
        self._HasStaged = false;
        let     cfg = *self._Model.Config();
        let     expectedToks = self._Model._BatchTokenDesc.ElementCount();
        if inputs.Len() != expectedToks || targets.Len() != expectedToks
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::ElementCountMismatch,
                "Training batch must match batch_size * context_len",
            ));
        }
        ValidateTokens( targets, cfg.vocab_size, true)?;
        if cancel.is_some_and( |token| token.IsCancelled())
        {
            return Ok( DecoderStopReason::Cancelled);
        }

        let     _ = self.ForwardLogitsCore(
            inputs, positions, docIds, cfg.batch_size, cfg.context_len, workers,
        )?;
        let     logitsLen = expectedToks * cfg.vocab_size;
        let     ( loss, validCount) = CrossEntropyLossAndGrad(
            self._Workspace.logits.Arr().Slice( 0, logitsLen),
            targets,
            self._Workspace.grad_logits.MutArr().Slice( 0, logitsLen),
            expectedToks,
            cfg.vocab_size,
        )?;
        if !loss.is_finite()
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::NonFiniteValue,
                "Computed decoder loss is non-finite",
            ));
        }

        if cancel.is_some_and( |token| token.IsCancelled())
        {
            return Ok( DecoderStopReason::Cancelled);
        }

        // Zero parameter gradients before reverse traversal.
        ZeroMut( self._Grad.MutArr());

        let     d = cfg.model_width;
        let     f = cfg.ffn_width;
        let     v = cfg.vocab_size;
        let     actLen = expectedToks * d;
        let     ffnLen = expectedToks * f;
        let     eps = cfg.layer_norm_eps;
        let     params = self._Params.Arr();

        // Vocabulary projection + final LayerNorm backward.
        ZeroMut( self._Workspace.grad_sub.MutArr().Slice( 0, actLen));
        let     ( gWVocab, gBVocab) = SplitDisjointGradMut(
            &mut self._Grad,
            self._Model._WVocabOffset,
            v * d,
            self._Model._BVocabOffset,
            v,
        );
        LinearBackward(
            self._Workspace.lnf_out.Arr().Slice( 0, actLen),
            params.Slice( self._Model._WVocabOffset, v * d),
            self._Workspace.grad_logits.Arr().Slice( 0, logitsLen),
            self._Workspace.grad_sub.MutArr().Slice( 0, actLen),
            gWVocab,
            gBVocab,
            expectedToks,
            d,
            v,
            workers,
        );
        let     ( gLnfGamma, gLnfBeta) = SplitDisjointGradMut(
            &mut self._Grad,
            self._Model._LnFGammaOffset,
            d,
            self._Model._LnFBetaOffset,
            d,
        );
        LayerNormBackward(
            self._Workspace.grad_sub.Arr().Slice( 0, actLen),
            self._Workspace.lnf_xhat.Arr().Slice( 0, actLen),
            self._Workspace.lnf_rstd.Arr().Slice( 0, expectedToks),
            params.Slice( self._Model._LnFGammaOffset, d),
            self._Workspace.grad_next_h.MutArr().Slice( 0, actLen),
            gLnfGamma,
            gLnfBeta,
            expectedToks,
            d,
        );

        let     mut l = cfg.num_layers;
        while l > 0
        {
            l -= 1;
            let     blk = self._Model._Blocks[l];
            let     lw = &self._Workspace.layers[l];

            // grad_next_h holds dL/d(block_out). Split into FFN residual branch and h_mid.
            CopySlice(
                self._Workspace.grad_next_h.Arr().Slice( 0, actLen),
                self._Workspace.grad_h.MutArr().Slice( 0, actLen),
            );

            ZeroMut( self._Workspace.grad_ffn.MutArr().Slice( 0, ffnLen));
            let     ( gW2, gB2) = SplitDisjointGradMut( &mut self._Grad, blk.w2, d * f, blk.b2, d);
            LinearBackward(
                lw.ffn_act.Arr().Slice( 0, ffnLen),
                params.Slice( blk.w2, d * f),
                self._Workspace.grad_next_h.Arr().Slice( 0, actLen),
                self._Workspace.grad_ffn.MutArr().Slice( 0, ffnLen),
                gW2,
                gB2,
                expectedToks,
                f,
                d,
                workers,
            );
            ReluBackward(
                lw.ffn_pre.Arr().Slice( 0, ffnLen),
                self._Workspace.grad_ffn.MutArr().Slice( 0, ffnLen),
            );
            ZeroMut( self._Workspace.grad_sub.MutArr().Slice( 0, actLen));
            let     ( gW1, gB1) = SplitDisjointGradMut( &mut self._Grad, blk.w1, f * d, blk.b1, f);
            LinearBackward(
                lw.ln2_out.Arr().Slice( 0, actLen),
                params.Slice( blk.w1, f * d),
                self._Workspace.grad_ffn.Arr().Slice( 0, ffnLen),
                self._Workspace.grad_sub.MutArr().Slice( 0, actLen),
                gW1,
                gB1,
                expectedToks,
                d,
                f,
                workers,
            );
            let     ( gLn2Gamma, gLn2Beta) = SplitDisjointGradMut(
                &mut self._Grad,
                blk.ln2_gamma,
                d,
                blk.ln2_beta,
                d,
            );
            LayerNormBackward(
                self._Workspace.grad_sub.Arr().Slice( 0, actLen),
                lw.ln2_xhat.Arr().Slice( 0, actLen),
                lw.ln2_rstd.Arr().Slice( 0, expectedToks),
                params.Slice( blk.ln2_gamma, d),
                self._Workspace.grad_next_h.MutArr().Slice( 0, actLen),
                gLn2Gamma,
                gLn2Beta,
                expectedToks,
                d,
            );
            // Accumulate residual gradient dL/d(h_mid).
            AddIntoMut(
                self._Workspace.grad_next_h.Arr().Slice( 0, actLen),
                self._Workspace.grad_h.MutArr().Slice( 0, actLen),
            );

            // grad_h now holds dL/d(h_mid). Split into attention residual branch and block_in.
            CopySlice(
                self._Workspace.grad_h.Arr().Slice( 0, actLen),
                self._Workspace.grad_next_h.MutArr().Slice( 0, actLen),
            );
            ZeroMut( self._Workspace.grad_sub.MutArr().Slice( 0, actLen));
            let     ( gWo, gBo) = SplitDisjointGradMut( &mut self._Grad, blk.wo, d * d, blk.bo, d);
            LinearBackward(
                lw.attn_out.Arr().Slice( 0, actLen),
                params.Slice( blk.wo, d * d),
                self._Workspace.grad_h.Arr().Slice( 0, actLen),
                self._Workspace.grad_sub.MutArr().Slice( 0, actLen),
                gWo,
                gBo,
                expectedToks,
                d,
                d,
                workers,
            );
            ZeroMut( self._Workspace.grad_q.MutArr().Slice( 0, actLen));
            ZeroMut( self._Workspace.grad_k.MutArr().Slice( 0, actLen));
            ZeroMut( self._Workspace.grad_v.MutArr().Slice( 0, actLen));
            CausalAttentionBackward(
                self._Workspace.grad_sub.Arr().Slice( 0, actLen),
                lw.q.Arr().Slice( 0, actLen),
                lw.k.Arr().Slice( 0, actLen),
                lw.v.Arr().Slice( 0, actLen),
                lw.probs.Arr().Slice( 0, cfg.batch_size * cfg.num_heads * cfg.context_len * cfg.context_len),
                docIds,
                self._Workspace.grad_q.MutArr().Slice( 0, actLen),
                self._Workspace.grad_k.MutArr().Slice( 0, actLen),
                self._Workspace.grad_v.MutArr().Slice( 0, actLen),
                cfg.batch_size,
                cfg.context_len,
                d,
                cfg.num_heads,
            );
            ZeroMut( self._Workspace.grad_sub.MutArr().Slice( 0, actLen));
            let     ( gWq, gBq) = SplitDisjointGradMut( &mut self._Grad, blk.wq, d * d, blk.bq, d);
            LinearBackward(
                lw.ln1_out.Arr().Slice( 0, actLen),
                params.Slice( blk.wq, d * d),
                self._Workspace.grad_q.Arr().Slice( 0, actLen),
                self._Workspace.grad_sub.MutArr().Slice( 0, actLen),
                gWq,
                gBq,
                expectedToks,
                d,
                d,
                workers,
            );
            let     ( gWk, gBk) = SplitDisjointGradMut( &mut self._Grad, blk.wk, d * d, blk.bk, d);
            LinearBackward(
                lw.ln1_out.Arr().Slice( 0, actLen),
                params.Slice( blk.wk, d * d),
                self._Workspace.grad_k.Arr().Slice( 0, actLen),
                self._Workspace.grad_sub.MutArr().Slice( 0, actLen),
                gWk,
                gBk,
                expectedToks,
                d,
                d,
                workers,
            );
            let     ( gWv, gBv) = SplitDisjointGradMut( &mut self._Grad, blk.wv, d * d, blk.bv, d);
            LinearBackward(
                lw.ln1_out.Arr().Slice( 0, actLen),
                params.Slice( blk.wv, d * d),
                self._Workspace.grad_v.Arr().Slice( 0, actLen),
                self._Workspace.grad_sub.MutArr().Slice( 0, actLen),
                gWv,
                gBv,
                expectedToks,
                d,
                d,
                workers,
            );
            let     ( gLn1Gamma, gLn1Beta) = SplitDisjointGradMut(
                &mut self._Grad,
                blk.ln1_gamma,
                d,
                blk.ln1_beta,
                d,
            );
            LayerNormBackward(
                self._Workspace.grad_sub.Arr().Slice( 0, actLen),
                lw.ln1_xhat.Arr().Slice( 0, actLen),
                lw.ln1_rstd.Arr().Slice( 0, expectedToks),
                params.Slice( blk.ln1_gamma, d),
                self._Workspace.grad_h.MutArr().Slice( 0, actLen),
                gLn1Gamma,
                gLn1Beta,
                expectedToks,
                d,
            );
            // grad_next_h receives dL/d(block_in) = residual + LN1 backward.
            AddIntoMut(
                self._Workspace.grad_h.Arr().Slice( 0, actLen),
                self._Workspace.grad_next_h.MutArr().Slice( 0, actLen),
            );
            let _ = eps;
        }

        // Token & position embedding scatter-add backward.
        let     ( gTokEmb, gPosEmb) = SplitDisjointGradMut(
            &mut self._Grad,
            self._Model._TokEmbOffset,
            v * d,
            self._Model._PosEmbOffset,
            cfg.context_len * d,
        );
        EmbeddingBackward(
            inputs,
            positions,
            self._Workspace.grad_next_h.Arr().Slice( 0, actLen),
            gTokEmb,
            gPosEmb,
            cfg.batch_size,
            cfg.context_len,
            d,
        );

        ValidateFiniteF32( self._Grad.Arr(), "decoder_grad")?;

        let     lr = cfg.learning_rate;
        let     paramArr = self._Params.Arr();
        let     gradArr = self._Grad.Arr();
        let     mut candMut = self._Candidate.MutArr();
        match self._Optimizer
        {
            OptimizerKind::Sgd => {
                if workers > 1
                {
                    let     exec = ScopedExecutor::New( workers);
                    CpuOutputPartition::New( 0, candMut).ForEachScoped( &exec, |i, out| {
                        *out = paramArr[i] - lr * gradArr[i];
                    });
                }
                else
                {
                    USeg::FromLen( self._Model._TotalParams).Traverse( |i| {
                        candMut[i] = paramArr[i] - lr * gradArr[i];
                    });
                }
            }
            OptimizerKind::Adam { beta1, beta2, eps } => {
                let     stepNum = ( self._Step + 1) as f64;
                let     biasCorr1 = ( 1.0 - f64::from( beta1).powf( stepNum)) as f32;
                let     biasCorr2 = ( 1.0 - f64::from( beta2).powf( stepNum)) as f32;
                let     m1Prev = self._Moment1.Arr();
                let     m2Prev = self._Moment2.Arr();
                let     mut m1Cand = self._CandidateM1.MutArr();
                let     mut m2Cand = self._CandidateM2.MutArr();
                USeg::FromLen( self._Model._TotalParams).Traverse( |i| {
                    let     g = gradArr[i];
                    let     m = beta1 * m1Prev[i] + ( 1.0 - beta1) * g;
                    let     v = beta2 * m2Prev[i] + ( 1.0 - beta2) * ( g * g);
                    m1Cand[i] = m;
                    m2Cand[i] = v;
                    let     mHat = m / biasCorr1;
                    let     vHat = v / biasCorr2;
                    candMut[i] = paramArr[i] - lr * mHat / ( vHat.sqrt() + eps);
                });
                ValidateFiniteF32( self._CandidateM1.Arr(), "decoder_candidate_m1")?;
                ValidateFiniteF32( self._CandidateM2.Arr(), "decoder_candidate_m2")?;
            }
        }
        ValidateFiniteF32( self._Candidate.Arr(), "decoder_candidate_params")?;

        self._StagedLoss = loss;
        self._StagedValid = validCount;
        self._StagedCursor = nextCursor;
        self._HasStaged = true;
        return Ok( DecoderStopReason::Completed);
    }

    // Commit staged
    pub fn  CommitStaged(
        &mut self, cancel: Option< &CancellationToken>,
    ) -> Result< DecoderStepReport, LabyrinthError>
    {
        if !self._HasStaged
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::BackendExecution,
                "No staged decoder state available to publish",
            ));
        }
        if cancel.is_some_and( |token| token.IsCancelled())
        {
            self._HasStaged = false;
            return Ok( self.BuildReport( self._LastLoss, 0, DecoderStopReason::Cancelled));
        }

        let     next = self._Step.checked_add( 1).zip( self._Revision.checked_add( 1));
        let     Some( (step, revision)) = next else
        {
            self._HasStaged = false;
            return Err( LabyrinthError::New( LabyrinthErrorKind::ShapeOverflow, "Decoder step or weight revision exhausted"));
        };
        core::mem::swap( &mut self._Candidate, &mut self._Params);
        if matches!( self._Optimizer, OptimizerKind::Adam { .. })
        {
            core::mem::swap( &mut self._CandidateM1, &mut self._Moment1);
            core::mem::swap( &mut self._CandidateM2, &mut self._Moment2);
        }
        self._Step = step;
        self._Revision = revision;
        self._CorpusFingerprint = None;
        self._LastLoss = self._StagedLoss;
        self._Cursor = self._StagedCursor;
        let     _ = self._Rng.NextU64();
        self._HasStaged = false;
        return Ok( self.BuildReport(
            self._LastLoss,
            self._StagedValid,
            DecoderStopReason::Completed,
        ));
    }

    // Step batch
    pub fn  StepBatch(
        &mut self,
        inputs: Arr< '_, u32>,
        targets: Arr< '_, u32>,
        nextCursor: u32,
        cancel: Option< &CancellationToken>,
    ) -> Result< DecoderStepReport, LabyrinthError>
    {
        let     status = self.StageStep( inputs, targets, nextCursor, cancel)?;
        if status == DecoderStopReason::Cancelled
        {
            return Ok( self.BuildReport( self._LastLoss, 0, DecoderStopReason::Cancelled));
        }
        return self.CommitStaged( cancel);
    }

    // Step batch with workers
    pub fn  StepBatchWithWorkers(
        &mut self,
        inputs: Arr< '_, u32>,
        targets: Arr< '_, u32>,
        nextCursor: u32,
        workers: u32,
        cancel: Option< &CancellationToken>,
    ) -> Result< DecoderStepReport, LabyrinthError>
    {
        let     status = self.StageStepWithWorkers( inputs, targets, nextCursor, workers, cancel)?;
        if status == DecoderStopReason::Cancelled
        {
            return Ok( self.BuildReport( self._LastLoss, 0, DecoderStopReason::Cancelled));
        }
        return self.CommitStaged( cancel);
    }

    // Step batch packed
    pub fn  StepBatchPacked(
        &mut self,
        inputs: Arr< '_, u32>,
        targets: Arr< '_, u32>,
        positions: Arr< '_, u32>,
        docIds: Arr< '_, u32>,
        nextCursor: u32,
        cancel: Option< &CancellationToken>,
    ) -> Result< DecoderStepReport, LabyrinthError>
    {
        let     status = self.StageStepPacked( inputs, targets, positions, docIds, nextCursor, cancel)?;
        if status == DecoderStopReason::Cancelled
        {
            return Ok( self.BuildReport( self._LastLoss, 0, DecoderStopReason::Cancelled));
        }
        return self.CommitStaged( cancel);
    }

    // Train corpus
    pub fn  TrainCorpus(
        &mut self,
        corpus: &ByteCorpus,
        maxUpdates: u32,
        cancel: Option< &CancellationToken>,
    ) -> Result< DecoderStepReport, LabyrinthError>
    {
        let     cfg = *self._Model.Config();
        if corpus.ContextLen() != cfg.context_len
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Corpus context length does not match model context_len",
            ));
        }
        let     fingerprint = corpus.Fingerprint();
        if self._CorpusFingerprint.is_some_and( |expected| expected != fingerprint)
            || self._Cursor >= corpus.TrainWindowCount()
        {
            return Err( LabyrinthError::New( LabyrinthErrorKind::InvalidDimension,
                "Training corpus identity or checkpoint cursor does not match the corpus"));
        }
        if maxUpdates == 0
        {
            return Ok( self.BuildReport( self._LastLoss, 0, DecoderStopReason::BudgetReached));
        }

        let     mut batchIn = Buff::FromDispenser( self._Model._BatchTokenDesc.ElementCount(), |_| 0u32);
        let     mut batchTgt = Buff::FromDispenser( self._Model._BatchTokenDesc.ElementCount(), |_| 0u32);
        let     mut lastReport = self.BuildReport( self._LastLoss, 0, DecoderStopReason::BudgetReached);
        let     mut updates = 0u32;
        while updates < maxUpdates
        {
            if cancel.is_some_and( |token| token.IsCancelled())
            {
                return Ok( self.BuildReport( self._LastLoss, 0, DecoderStopReason::Cancelled));
            }
            let     nextCursor = corpus.FillOrderedBatch(
                false,
                self._Cursor,
                cfg.batch_size,
                batchIn.MutArr(),
                batchTgt.MutArr(),
            )?;
            let     report = self.StepBatch(
                batchIn.Arr(),
                batchTgt.Arr(),
                nextCursor,
                cancel,
            )?;
            lastReport = report;
            if lastReport.stop_reason != DecoderStopReason::Completed
            {
                return Ok( lastReport);
            }
            self.BindCorpus( fingerprint);
            updates += 1;
        }
        lastReport.stop_reason = DecoderStopReason::BudgetReached;
        return Ok( lastReport);
    }

    // Build report
    pub(super) fn BuildReport(
        &self, loss: f32, validTokens: u32, stopReason: DecoderStopReason,
    ) -> DecoderStepReport
    {
        return DecoderStepReport {
            revision:      self._Revision,
            step:          self._Step,
            loss,
            valid_tokens:  validTokens,
            cursor:        self._Cursor,
            rng_state:     self._Rng.State(),
            stop_reason:   stopReason,
            backend_label: "CPU",
        };
    }
}

