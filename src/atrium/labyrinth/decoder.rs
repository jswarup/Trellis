// decoder.rs -------------------------------------------------------------------------------------
use crate::flock::CpuOutputPartition;
use crate::heist::{ Atelier, ChorePlacement, ScopedExecutor };
use crate::heist::token::CancellationToken;
use std::sync::mpsc::{ Receiver, SyncSender, TryRecvError, sync_channel };
use std::thread::JoinHandle;
use crate::labyrinth::corpus::{
    ByteCorpus, K_IGNORE_TARGET, SplitMix64,
};
use crate::labyrinth::error::{ LabyrinthError, LabyrinthErrorKind };
use crate::labyrinth::tensor::{ CheckedF32Bytes, TensorDesc, ValidateFiniteF32 };
use crate::rube::{ IStagedWork, OrderedHandoffError, OrderedHandoffQueue, PollStatus };
use crate::silo::{ Arr, Buff, MutArr, Stash, USeg };

//-------------------------------------------------------------------------------------------------

#[path = "generation.rs"]
mod generation;
pub use generation::{
    DecoderCommand, DecoderCommandOutput, DecoderInference, DecoderProjectionMetrics, DecoderTokenSlot,
    GenerationReport, GenerationRequest, GenerationStopReason,
};

// Prepared transformer layouts, batch staging, training workspaces, and owned decoder runs.

//-------------------------------------------------------------------------------------------------

pub const K_DEFAULT_LAYER_NORM_EPS: f32 = 1e-5;

/// Optimizer algorithm and hyperparameters bound to a `DecoderRun` and serialized checkpoints.
#[derive( Clone, Copy, Debug, Default, PartialEq)]
pub enum OptimizerKind
{
    #[default]
    Sgd,
    Adam
    {
        beta1: f32,
        beta2: f32,
        eps:   f32,
    },
}

impl OptimizerKind
{
    // Default Adam
    pub const fn    DefaultAdam() -> Self
    {
        return Self::Adam { beta1: 0.9, beta2: 0.999, eps: 1e-8 };
    }

    // Validate the supplied data and limits
    pub fn  Validate( self) -> Result< (), LabyrinthError>
    {
        if let Self::Adam { beta1, beta2, eps } = self
            && (!beta1.is_finite() || !beta2.is_finite() || !eps.is_finite()
                || !( 0.0 < beta1 && beta1 < 1.0) || !( 0.0 < beta2 && beta2 < 1.0) || eps <= 0.0)
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Adam optimizer requires 0 < beta1,beta2 < 1 and finite eps > 0",
            ));
        }
        return Ok( ());
    }
}

/// One training batch borrowed until its optimizer update transfers or its slot is dropped.
pub struct DecoderBatchSlot< 'a>
{
    _Run:        &'a mut DecoderRun,
    _Inputs:     Arr< 'a, u32>,
    _Targets:    Arr< 'a, u32>,
    _NextCursor: u32,
    _Cancel:     Option< &'a CancellationToken>,
    _Staged:     bool,
    _Report:     Option< DecoderStepReport>,
}

impl< 'a> DecoderBatchSlot< 'a>
{
    // Construct DecoderBatchSlot
    pub fn  New( run: &'a mut DecoderRun, inputs: Arr< 'a, u32>, targets: Arr< 'a, u32>, nextCursor: u32) -> Self
    {
        return Self {
            _Run: run, _Inputs: inputs, _Targets: targets, _NextCursor: nextCursor,
            _Cancel: None, _Staged: false, _Report: None,
        };
    }

    // Construct with cancel
    pub fn  WithCancel(
        run: &'a mut DecoderRun, inputs: Arr< 'a, u32>, targets: Arr< 'a, u32>,
        nextCursor: u32, cancel: &'a CancellationToken,
    ) -> Self
    {
        return Self {
            _Run: run, _Inputs: inputs, _Targets: targets, _NextCursor: nextCursor,
            _Cancel: Some( cancel), _Staged: false, _Report: None,
        };
    }

    pub fn  Report( &self) -> Option< &DecoderStepReport> { return self._Report.as_ref(); }
}

impl IStagedWork for DecoderBatchSlot< '_>
{
    type Error = LabyrinthError;

    fn  CanSubmit( &self) -> bool { return !self._Staged && self._Report.is_none() && !self._Run.HasStaged(); }

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), LabyrinthError>
    {
        if !self.CanSubmit()
        {
            return Err( LabyrinthError::New( LabyrinthErrorKind::BackendExecution, "Training batch slot is busy"));
        }
        let     status = self._Run.StageStep( self._Inputs, self._Targets, self._NextCursor, self._Cancel)?;
        if status == DecoderStopReason::Cancelled
        {
            return Err( LabyrinthError::New( LabyrinthErrorKind::Cancelled, "Training batch cancelled during staging"));
        }
        self._Staged = true;
        return Ok(());
    }

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< LabyrinthError>
    {
        if self._Staged
        {
            return PollStatus::CompletedOk;
        }
        return PollStatus::Pending;
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), LabyrinthError>
    {
        if !self._Staged
        {
            return Err( LabyrinthError::New( LabyrinthErrorKind::BackendExecution, "No batch staged by this slot"));
        }
        let     report = self._Run.CommitStaged( self._Cancel)?;
        if report.stop_reason == DecoderStopReason::Cancelled
        {
            self._Staged = false;
            return Err( LabyrinthError::New( LabyrinthErrorKind::Cancelled, "Training batch cancelled before publication"));
        }
        self._Report = Some( report);
        self._Staged = false;
        return Ok(());
    }

    // Discard the staged result
    fn  Discard( &mut self)
    {
        if self._Staged
        {
            self._Run.DiscardStaged();
            self._Staged = false;
        }
    }
}

impl Drop for DecoderBatchSlot< '_>
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self) { IStagedWork::Discard( self); }
}

//-------------------------------------------------------------------------------------------------

/// Exclusively owned double-buffer batch carrier moving between prep and execution slots.
pub struct PreparedBatch
{
    _SeqId:      u32,
    _NextCursor: u32,
    _Inputs:     Buff< u32>,
    _Targets:    Buff< u32>,
}

impl PreparedBatch
{
    // Construct PreparedBatch
    fn  New( tokens: u32) -> Self
    {
        return Self {
            _SeqId:      0,
            _NextCursor: 0,
            _Inputs:     Buff::FromDispenser( tokens, |_| 0),
            _Targets:    Buff::FromDispenser( tokens, |_| 0),
        };
    }

    #[inline]
    pub fn  SeqId( &self) -> u32 { return self._SeqId; }

    #[inline]
    pub(super) fn  NextCursor( &self) -> u32 { return self._NextCursor; }

    #[inline]
    pub(super) fn  Inputs( &self) -> Arr< '_, u32> { return self._Inputs.Arr(); }

    #[inline]
    pub(super) fn  Targets( &self) -> Arr< '_, u32> { return self._Targets.Arr(); }

    // Construct with seq for test
    #[cfg( feature = "tests")]
    pub(super) fn  WithSeqForTest( mut self, seqId: u32) -> Self
    {
        self._SeqId = seqId;
        return self;
    }
}

/// Owned batch-preparation request passed to a background worker.
struct PrepJobRequest
{
    _SeqId:      u32,
    _Cursor:     u32,
    _BatchSize:  u32,
    _Batch:      PreparedBatch,
}

#[derive( Clone, Copy, PartialEq, Eq)]
enum PrepSlotState
{
    Idle,
    Pending( u32, bool),
    Drained,
    Ready,
}

/// Asynchronous Heist batch preparation slot owning one ping-pong buffer while execution owns the other.
pub struct CorpusBatchPrepSlot
{
    _BatchSize:   u32,
    _MaxBatches:  u32,
    _NextSeq:     u32,
    _Cursor:      u32,
    _State:       PrepSlotState,
    _Spare:       Option< PreparedBatch>,
    _Candidate:   Option< PreparedBatch>,
    _Published:   Option< PreparedBatch>,
    _Request:     Option< SyncSender< PrepJobRequest>>,
    _Reply:       Receiver< Result< PreparedBatch, LabyrinthError>>,
    _Thread:      Option< JoinHandle< ()>>,
}

impl CorpusBatchPrepSlot
{
    // Construct CorpusBatchPrepSlot
    pub fn  New( corpus: ByteCorpus, batchSize: u32, startCursor: u32, maxBatches: u32) -> Result< Self, LabyrinthError>
    {
        let     tokens = batchSize.checked_mul( corpus.ContextLen()).ok_or_else( || {
            LabyrinthError::New( LabyrinthErrorKind::ShapeOverflow, "Batch token count overflows u32")
        })?;
        let     (reqTx, reqRx) = sync_channel::< PrepJobRequest>( 1);
        let     (repTx, repRx) = sync_channel( 1);
        let     (startTx, startRx) = sync_channel( 1);
        let     thread = std::thread::Builder::new().name( "labyrinth-batch-prep".into()).spawn( move || {
            let     atelier = Atelier::New( 1);
            atelier.MainMaestro().PostWithPlacement( ChorePlacement::Any, move |_| {
                let _ = startTx.send( ());
                while let Ok( mut req) = reqRx.recv()
                {
                    let     res = corpus.FillOrderedBatch(
                        false,
                        req._Cursor,
                        req._BatchSize,
                        req._Batch._Inputs.MutArr(),
                        req._Batch._Targets.MutArr(),
                    ).map( |nextCursor| {
                        req._Batch._SeqId = req._SeqId;
                        req._Batch._NextCursor = nextCursor;
                        return req._Batch;
                    });
                    if repTx.send( res).is_err()
                    {
                        break;
                    }
                }
            });
            atelier.DoLaunch();
        }).map_err( |e| LabyrinthError::New( LabyrinthErrorKind::BackendExecution, e.to_string()))?;
        startRx.recv().map_err( |_| {
            LabyrinthError::New( LabyrinthErrorKind::BackendExecution, "Batch prep worker failed to start")
        })?;

        return Ok( Self {
            _BatchSize:  batchSize,
            _MaxBatches: maxBatches,
            _NextSeq:    0,
            _Cursor:     startCursor,
            _State:      PrepSlotState::Idle,
            _Spare:      Some( PreparedBatch::New( tokens)),
            _Candidate:  None,
            _Published:  None,
            _Request:    Some( reqTx),
            _Reply:      repRx,
            _Thread:     Some( thread),
        });
    }

    // Make execute buffer
    pub fn  MakeExecuteBuffer( corpus: &ByteCorpus, batchSize: u32) -> Result< PreparedBatch, LabyrinthError>
    {
        let     tokens = batchSize.checked_mul( corpus.ContextLen()).ok_or_else( || {
            LabyrinthError::New( LabyrinthErrorKind::ShapeOverflow, "Batch token count overflows u32")
        })?;
        return Ok( PreparedBatch::New( tokens));
    }

    // Take published
    pub fn  TakePublished( &mut self) -> Option< PreparedBatch> { return self._Published.take(); }

    // Recycle spare
    pub fn  RecycleSpare( &mut self, spare: PreparedBatch)
    {
        if self._Spare.is_none()
        {
            self._Spare = Some( spare);
        }
    }

    #[inline]
    pub fn  PreparedCursor( &self) -> u32 { return self._Cursor; }

    /// Realigns an idle/drained prep slot to the last downstream-committed sequence and cursor.
    pub fn  RewindTo( &mut self, seqId: u32, cursor: u32) -> bool
    {
        if !matches!( self._State, PrepSlotState::Idle | PrepSlotState::Drained)
        {
            return false;
        }
        if let Some( batch) = self._Published.take().or_else( || self._Candidate.take())
        {
            self._Spare = Some( batch);
        }
        self._NextSeq = seqId;
        self._Cursor = cursor;
        self._State = PrepSlotState::Idle;
        return true;
    }
}

impl IStagedWork for CorpusBatchPrepSlot
{
    type Error = LabyrinthError;

    fn  CanSubmit( &self) -> bool
    {
        return matches!( self._State, PrepSlotState::Idle)
            && self._NextSeq < self._MaxBatches
            && self._Spare.is_some()
            && self._Published.is_none();
    }

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), LabyrinthError>
    {
        if !self.CanSubmit()
        {
            return Err( LabyrinthError::New( LabyrinthErrorKind::BackendExecution, "Batch prep slot is busy"));
        }
        let     batch = self._Spare.take().expect( "CanSubmit verified spare buffer");
        let     tx = self._Request.as_ref().ok_or_else( || {
            LabyrinthError::New( LabyrinthErrorKind::BackendExecution, "Batch prep worker stopped")
        })?;
        tx.try_send( PrepJobRequest {
            _SeqId:     self._NextSeq,
            _Cursor:    self._Cursor,
            _BatchSize: self._BatchSize,
            _Batch:     batch,
        }).map_err( |e| LabyrinthError::New( LabyrinthErrorKind::BackendExecution, format!( "Prep send failed: {e}")))?;
        self._State = PrepSlotState::Pending( self._NextSeq, false);
        return Ok(());
    }

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< LabyrinthError>
    {
        match self._State
        {
            PrepSlotState::Ready => return PollStatus::CompletedOk,
            PrepSlotState::Pending( seq, retired) => {
                match self._Reply.try_recv()
                {
                    Ok( Ok( batch)) => {
                        if retired || batch._SeqId != seq
                        {
                            self._Spare = Some( batch);
                            self._State = PrepSlotState::Drained;
                            return PollStatus::CompletedErr( LabyrinthError::New(
                                LabyrinthErrorKind::Cancelled,
                                "Prepared batch retired before transfer",
                            ));
                        }
                        self._Candidate = Some( batch);
                        self._State = PrepSlotState::Ready;
                        return PollStatus::CompletedOk;
                    }
                    Ok( Err( err)) => {
                        self._State = PrepSlotState::Drained;
                        return PollStatus::CompletedErr( err);
                    }
                    Err( TryRecvError::Empty) => return PollStatus::Pending,
                    Err( TryRecvError::Disconnected) => {
                        self._State = PrepSlotState::Drained;
                        return PollStatus::CompletedErr( LabyrinthError::New(
                            LabyrinthErrorKind::BackendExecution,
                            "Batch prep worker disconnected",
                        ));
                    }
                }
            }
            PrepSlotState::Idle | PrepSlotState::Drained => {
                return PollStatus::CompletedErr( LabyrinthError::New(
                    LabyrinthErrorKind::BackendExecution,
                    "No prepared batch is pending",
                ));
            }
        }
    }

    // Request cancellation of pending work
    fn  CancelPending( &mut self)
    {
        match self._State
        {
            PrepSlotState::Pending( seq, _) => self._State = PrepSlotState::Pending( seq, true),
            PrepSlotState::Ready => self._State = PrepSlotState::Drained,
            _ => {}
        }
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), LabyrinthError>
    {
        let     batch = self._Candidate.take().ok_or_else( || {
            LabyrinthError::New( LabyrinthErrorKind::BackendExecution, "No completed prep batch to publish")
        })?;
        self._Cursor = batch._NextCursor;
        self._NextSeq += 1;
        self._Published = Some( batch);
        self._State = PrepSlotState::Idle;
        return Ok(());
    }

    // Discard the staged result
    fn  Discard( &mut self)
    {
        if let Some( batch) = self._Candidate.take()
        {
            self._Spare = Some( batch);
        }
        self._Published = None;
        self._State = PrepSlotState::Idle;
    }
}

impl Drop for CorpusBatchPrepSlot
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self)
    {
        drop( self._Request.take());
        while self._Reply.try_recv().is_ok() {}
        if let Some( thread) = self._Thread.take() { let _ = thread.join(); }
        while self._Reply.try_recv().is_ok() {}
    }
}

// Map handoff error
pub(super) fn  MapHandoffError( err: OrderedHandoffError) -> LabyrinthError
{
    return match err
    {
        OrderedHandoffError::SlotBusy => LabyrinthError::New(
            LabyrinthErrorKind::BackendExecution,
            "Downstream decoder slot already holds an active batch",
        ),
        OrderedHandoffError::OutOfOrder { expected, got } => LabyrinthError::New(
            LabyrinthErrorKind::InvalidDimension,
            format!( "Out-of-order batch sequence: expected {}, got {}", expected, got),
        ),
    };
}

/// Downstream decoder training slot accepting exclusively owned `PreparedBatch` buffers in strict order.
pub struct DecoderPreparedBatchSlot< 'a>
{
    _Run:        &'a mut DecoderRun,
    _Queue:      OrderedHandoffQueue< PreparedBatch>,
    _Staged:     bool,
    _LastReport: Option< DecoderStepReport>,
}

impl< 'a> DecoderPreparedBatchSlot< 'a>
{
    // Construct DecoderPreparedBatchSlot
    pub fn  New( run: &'a mut DecoderRun, recycleInit: PreparedBatch) -> Self
    {
        return Self {
            _Run:        run,
            _Queue:      OrderedHandoffQueue::New( recycleInit),
            _Staged:     false,
            _LastReport: None,
        };
    }

    // Accept batch
    pub fn  AcceptBatch( &mut self, batch: PreparedBatch) -> Result< (), LabyrinthError>
    {
        return self._Queue
            .Accept( self._Staged, batch.SeqId(), batch)
            .map_err( MapHandoffError);
    }

    // Take recycled
    pub fn  TakeRecycled( &mut self) -> Option< PreparedBatch> { return self._Queue.TakeRecycled(); }

    pub fn  LastReport( &self) -> Option< &DecoderStepReport> { return self._LastReport.as_ref(); }

    #[inline]
    pub fn  ExpectedSeq( &self) -> u32 { return self._Queue.ExpectedSeq(); }

    #[inline]
    pub fn  CommittedCursor( &self) -> u32 { return self._Run.Cursor(); }
}

impl IStagedWork for DecoderPreparedBatchSlot< '_>
{
    type Error = LabyrinthError;

    fn  CanSubmit( &self) -> bool
    {
        return !self._Staged && self._Queue.HasActive() && !self._Run.HasStaged();
    }

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), LabyrinthError>
    {
        let     batch = self._Queue.Active().ok_or_else( || {
            LabyrinthError::New( LabyrinthErrorKind::BackendExecution, "No prepared batch handed off")
        })?;
        self._Run.StageStep( batch._Inputs.Arr(), batch._Targets.Arr(), batch._NextCursor, None)?;
        self._Staged = true;
        return Ok(());
    }

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< LabyrinthError>
    {
        if self._Staged
        {
            return PollStatus::CompletedOk;
        }
        return PollStatus::Pending;
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), LabyrinthError>
    {
        if !self._Staged
        {
            return Err( LabyrinthError::New( LabyrinthErrorKind::BackendExecution, "No staged decoder batch to commit"));
        }
        let     report = self._Run.CommitStaged( None)?;
        self._Staged = false;
        self._LastReport = Some( report);
        self._Queue.CompletePublish();
        return Ok(());
    }

    // Discard the staged result
    fn  Discard( &mut self)
    {
        if self._Staged
        {
            self._Run.DiscardStaged();
            self._Staged = false;
        }
        self._Queue.RecycleActive();
    }
}

impl Drop for DecoderPreparedBatchSlot< '_>
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self) { IStagedWork::Discard( self); }
}

//-------------------------------------------------------------------------------------------------

/// Passive configuration record for the small CPU transformer decoder.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct DecoderConfig
{
    pub vocab_size:     u32,
    pub context_len:    u32,
    pub model_width:    u32,
    pub num_heads:      u32,
    pub num_layers:     u32,
    pub ffn_width:      u32,
    pub batch_size:     u32,
    pub learning_rate:  f32,
    pub layer_norm_eps: f32,
}

impl DecoderConfig
{
    // Fixture default
    pub fn  FixtureDefault( batchSize: u32, learningRate: f32) -> Self
    {
        return Self {
            vocab_size:     crate::labyrinth::corpus::K_BYTE_VOCAB_SIZE,
            context_len:    32,
            model_width:    32,
            num_heads:      2,
            num_layers:     1,
            ffn_width:      128,
            batch_size:     batchSize,
            learning_rate:  learningRate,
            layer_norm_eps: K_DEFAULT_LAYER_NORM_EPS,
        };
    }
}

/// Terminal reason for a bounded decoder training or evaluation step.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecoderStopReason
{
    Completed,
    BudgetReached,
    Cancelled,
}

/// Bounded summary returned by a decoder training step or bounded run.
#[derive( Clone, Debug, PartialEq)]
pub struct DecoderStepReport
{
    pub revision:      u64,
    pub step:          u64,
    pub loss:          f32,
    pub valid_tokens:  u32,
    pub cursor:        u32,
    pub rng_state:     u64,
    pub stop_reason:   DecoderStopReason,
    pub backend_label: &'static str,
}

/// Metadata describing one contiguous parameter tensor inside a `DecoderRun`.
#[derive( Clone, Debug, PartialEq, Eq)]
pub struct ParamRegionInfo
{
    pub id:     u32,
    pub name:   String,
    pub shape:  TensorDesc,
    pub offset: u32,
    pub len:    u32,
}

//-------------------------------------------------------------------------------------------------

/// Parameter-region offsets for one transformer block within flat model storage.
#[derive( Clone, Copy, Debug)]
pub(super) struct BlockOffsets
{
    pub(super) ln1_gamma: u32,
    pub(super) ln1_beta:  u32,
    pub(super) wq:        u32,
    pub(super) bq:        u32,
    pub(super) wk:        u32,
    pub(super) bk:        u32,
    pub(super) wv:        u32,
    pub(super) bv:        u32,
    pub(super) wo:        u32,
    pub(super) bo:        u32,
    pub(super) ln2_gamma: u32,
    pub(super) ln2_beta:  u32,
    pub(super) w1:        u32,
    pub(super) b1:        u32,
    pub(super) w2:        u32,
    pub(super) b2:        u32,
}

/// Read-only validated decoder topology, parameter inventory, and checked workspace sizes.
#[derive( Clone, Debug)]
pub struct PreparedDecoderModel
{
    _Config:           DecoderConfig,
    _HeadDim:          u32,
    _TotalParams:      u32,
    _ParamRegions:     Buff< ParamRegionInfo>,
    _TokEmbOffset:     u32,
    _PosEmbOffset:     u32,
    _Blocks:           Buff< BlockOffsets>,
    _LnFGammaOffset:   u32,
    _LnFBetaOffset:    u32,
    _WVocabOffset:     u32,
    _BVocabOffset:     u32,
    _BatchTokenDesc:   TensorDesc,
    _ActivationDesc:   TensorDesc,
    _AttnProbDesc:     TensorDesc,
    _FfnHiddenDesc:    TensorDesc,
    _LogitsDesc:       TensorDesc,
}

impl PreparedDecoderModel
{
    // Prepare resources for the next rendering pass
    pub fn  Prepare( config: DecoderConfig) -> Result< Self, LabyrinthError>
    {
        return Self::PrepareWithAllocationLimit( config, 512 * 1024 * 1024);
    }

    // Prepare with allocation limit
    pub(super) fn  PrepareWithAllocationLimit( config: DecoderConfig, maxBytes: usize) -> Result< Self, LabyrinthError>
    {
        if config.num_heads == 0
            || config.num_layers == 0
            || config.model_width == 0
            || !config.model_width.is_multiple_of( config.num_heads)
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::InvalidDimension,
                "Model width must be non-zero and evenly divisible by attention head count",
            ));
        }
        if !config.learning_rate.is_finite() || config.learning_rate < 0.0
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::NonFiniteValue,
                "Learning rate must be finite and non-negative",
            ));
        }
        if !config.layer_norm_eps.is_finite() || config.layer_norm_eps <= 0.0
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::NonFiniteValue,
                "LayerNorm epsilon must be finite and strictly positive",
            ));
        }

        let     headDim = config.model_width / config.num_heads;
        let     batchTokenDesc = TensorDesc::Matrix( config.batch_size, config.context_len)?;
        let     seqTokens = batchTokenDesc.ElementCount();
        let     activationDesc = TensorDesc::Matrix( seqTokens, config.model_width)?;
        let     attnHeadsBatch = config.batch_size.checked_mul( config.num_heads).ok_or_else( || {
            LabyrinthError::New(
                LabyrinthErrorKind::ShapeOverflow,
                "Attention batch * heads overflows u32",
            )
        })?;
        let     attnPairs = attnHeadsBatch.checked_mul( config.context_len).ok_or_else( || {
            LabyrinthError::New(
                LabyrinthErrorKind::ShapeOverflow,
                "Attention batch * heads * context overflows u32",
            )
        })?;
        let     attnProbDesc = TensorDesc::Matrix( attnPairs, config.context_len)?;
        let     ffnHiddenDesc = TensorDesc::Matrix( seqTokens, config.ffn_width)?;
        let     logitsDesc = TensorDesc::Matrix( seqTokens, config.vocab_size)?;

        let     regionCount = config.num_layers.checked_mul( 16).and_then( |count| count.checked_add( 6))
            .ok_or_else( || LabyrinthError::New( LabyrinthErrorKind::ShapeOverflow, "Decoder tensor count overflows u32"))?;
        let     d = u128::from( config.model_width);
        let     f = u128::from( config.ffn_width);
        let     v = u128::from( config.vocab_size);
        let     c = u128::from( config.context_len);
        let     layers = u128::from( config.num_layers);
        let     params = 2 * v * d + c * d + 2 * d + v
            + layers * (4 * d * d + 9 * d + 2 * d * f + f);
        let     activation = u128::from( activationDesc.ElementCount());
        let     tokens = u128::from( seqTokens);
        let     hidden = u128::from( ffnHiddenDesc.ElementCount());
        let     attention = u128::from( attnProbDesc.ElementCount());
        let     logits = u128::from( logitsDesc.ElementCount());
        // Charge live/candidate/gradient/staged parameters, layer and shared workspaces,
        // batch tokens, and both copies of the prepared model's metadata.
        let     floats = 4 * params + layers * (10 * activation + 2 * tokens + attention + 2 * hidden)
            + 9 * activation + 3 * tokens + hidden + 2 * logits;
        let     metadata = 3 * u128::from( regionCount) * (size_of::< ParamRegionInfo>() as u128 + 64)
            + layers * (size_of::< LayerWorkspace>() + 3 * size_of::< BlockOffsets>()) as u128;
        let     bytes = floats * size_of::< f32>() as u128 + metadata;
        if bytes > maxBytes as u128
        {
            return Err( LabyrinthError::New( LabyrinthErrorKind::ShapeOverflow,
                format!( "Decoder needs {bytes} bytes of model and working storage, limit is {maxBytes}")));
        }
        let     mut regions = Stash::WithCapacity( regionCount);
        let     mut cursor = 0u32;

        let     mut pushRegion = |name: String, desc: TensorDesc| -> Result< u32, LabyrinthError> {
            let     offset = cursor;
            let     len = desc.ElementCount();
            let     next = cursor.checked_add( len).ok_or_else( || {
                LabyrinthError::New(
                    LabyrinthErrorKind::ShapeOverflow,
                    "Total parameter count overflows u32",
                )
            })?;
            let _ = CheckedF32Bytes( next)?;
            let     id = regions.Size();
            regions.Push( ParamRegionInfo {
                id,
                name,
                shape: desc,
                offset,
                len,
            });
            cursor = next;
            return Ok( offset);
        };

        let     d = config.model_width;
        let     f = config.ffn_width;
        let     v = config.vocab_size;
        let     c = config.context_len;

        let     tokEmbOffset = pushRegion(
            String::from( "tok_emb"),
            TensorDesc::Matrix( v, d)?,
        )?;
        let     posEmbOffset = pushRegion(
            String::from( "pos_emb"),
            TensorDesc::Matrix( c, d)?,
        )?;

        let     mut blocks = Stash::WithCapacity( config.num_layers);
        let     mut layer = 0u32;
        while layer < config.num_layers
        {
            let     prefix = format!( "b{}.", layer);
            let     vecD = TensorDesc::Vector( d)?;
            let     matDD = TensorDesc::Matrix( d, d)?;
            let     matFD = TensorDesc::Matrix( f, d)?;
            let     vecF = TensorDesc::Vector( f)?;
            let     matDF = TensorDesc::Matrix( d, f)?;

            let     offsets = BlockOffsets {
                ln1_gamma: pushRegion( format!( "{}ln1.gamma", prefix), vecD)?,
                ln1_beta:  pushRegion( format!( "{}ln1.beta", prefix), vecD)?,
                wq:        pushRegion( format!( "{}attn.wq", prefix), matDD)?,
                bq:        pushRegion( format!( "{}attn.bq", prefix), vecD)?,
                wk:        pushRegion( format!( "{}attn.wk", prefix), matDD)?,
                bk:        pushRegion( format!( "{}attn.bk", prefix), vecD)?,
                wv:        pushRegion( format!( "{}attn.wv", prefix), matDD)?,
                bv:        pushRegion( format!( "{}attn.bv", prefix), vecD)?,
                wo:        pushRegion( format!( "{}attn.wo", prefix), matDD)?,
                bo:        pushRegion( format!( "{}attn.bo", prefix), vecD)?,
                ln2_gamma: pushRegion( format!( "{}ln2.gamma", prefix), vecD)?,
                ln2_beta:  pushRegion( format!( "{}ln2.beta", prefix), vecD)?,
                w1:        pushRegion( format!( "{}ffn.w1", prefix), matFD)?,
                b1:        pushRegion( format!( "{}ffn.b1", prefix), vecF)?,
                w2:        pushRegion( format!( "{}ffn.w2", prefix), matDF)?,
                b2:        pushRegion( format!( "{}ffn.b2", prefix), vecD)?,
            };
            blocks.Push( offsets);
            layer += 1;
        }

        let     lnFGammaOffset = pushRegion( String::from( "ln_f.gamma"), TensorDesc::Vector( d)?)?;
        let     lnFBetaOffset = pushRegion( String::from( "ln_f.beta"), TensorDesc::Vector( d)?)?;
        let     wVocabOffset = pushRegion( String::from( "vocab.w"), TensorDesc::Matrix( v, d)?)?;
        let     bVocabOffset = pushRegion( String::from( "vocab.b"), TensorDesc::Vector( v)?)?;

        return Ok( Self {
            _Config:         config,
            _HeadDim:        headDim,
            _TotalParams:    cursor,
            _ParamRegions:   regions.IntoBuff(),
            _TokEmbOffset:   tokEmbOffset,
            _PosEmbOffset:   posEmbOffset,
            _Blocks:         blocks.IntoBuff(),
            _LnFGammaOffset: lnFGammaOffset,
            _LnFBetaOffset:  lnFBetaOffset,
            _WVocabOffset:   wVocabOffset,
            _BVocabOffset:   bVocabOffset,
            _BatchTokenDesc: batchTokenDesc,
            _ActivationDesc: activationDesc,
            _AttnProbDesc:   attnProbDesc,
            _FfnHiddenDesc:  ffnHiddenDesc,
            _LogitsDesc:     logitsDesc,
        });
    }

    #[inline]
    pub fn  Config( &self) -> &DecoderConfig
    {
        return &self._Config;
    }

    #[inline]
    pub fn  HeadDim( &self) -> u32
    {
        return self._HeadDim;
    }

    #[inline]
    pub fn  TotalParams( &self) -> u32
    {
        return self._TotalParams;
    }

    #[inline]
    pub fn  ParamRegions( &self) -> Arr< '_, ParamRegionInfo>
    {
        return self._ParamRegions.Arr();
    }

    #[inline]
    pub fn  BatchTokenDesc( &self) -> &TensorDesc
    {
        return &self._BatchTokenDesc;
    }

    #[inline]
    pub fn  LogitsDesc( &self) -> &TensorDesc
    {
        return &self._LogitsDesc;
    }

    #[inline]
    pub(super) fn  TokEmbOffset( &self) -> u32
    {
        return self._TokEmbOffset;
    }

    #[inline]
    pub(super) fn  PosEmbOffset( &self) -> u32
    {
        return self._PosEmbOffset;
    }

    #[inline]
    pub(super) fn  Blocks( &self) -> Arr< '_, BlockOffsets>
    {
        return self._Blocks.Arr();
    }

    #[inline]
    pub(super) fn  LnFGammaOffset( &self) -> u32
    {
        return self._LnFGammaOffset;
    }

    #[inline]
    pub(super) fn  LnFBetaOffset( &self) -> u32
    {
        return self._LnFBetaOffset;
    }

    #[inline]
    pub(super) fn  WVocabOffset( &self) -> u32
    {
        return self._WVocabOffset;
    }

    #[inline]
    pub(super) fn  BVocabOffset( &self) -> u32
    {
        return self._BVocabOffset;
    }

    /// Allocate a training run initialized deterministically from `seed`.
    pub fn  AllocInit( &self, seed: u64) -> Result< DecoderRun, LabyrinthError>
    {
        let     mut rng = SplitMix64::New( seed);
        let     mut params = Buff::FromDispenser( self._TotalParams, |_| 0.0f32);

        self._ParamRegions.Traverse( |region| {
            let     name = region.name.as_str();
            let     mut paramsMut = params.MutArr();
            let     mut slice = paramsMut.Slice( region.offset, region.len);
            if name.ends_with( ".gamma")
            {
                USeg::FromLen( region.len).Traverse( |i| slice[i] = 1.0f32);
            }
            else if name.ends_with( ".beta")
                || name.ends_with( ".bq")
                || name.ends_with( ".bk")
                || name.ends_with( ".bv")
                || name.ends_with( ".bo")
                || name.ends_with( ".b1")
                || name.ends_with( ".b2")
                || name == "vocab.b"
            {
                USeg::FromLen( region.len).Traverse( |i| slice[i] = 0.0f32);
            }
            else
            {
                let     fanIn = if region.shape.Shape().Rank() == 2
                {
                    region.shape.Shape().Dim( 1)
                }
                else
                {
                    self._Config.model_width
                };
                let     scale = ( 1.0f32 / ( fanIn as f32).sqrt()).min( 0.25f32);
                USeg::FromLen( region.len).Traverse( |i| {
                    slice[i] = rng.NextSignedF32( scale);
                });
            }
        });

        return self.AllocWithParams( params.Arr(), 0, 0, 0, rng.State());
    }

    // Allocate with parameters
    pub fn  AllocWithParams(
        &self,
        params: Arr< '_, f32>,
        step: u64,
        revision: u64,
        cursor: u32,
        rngState: u64,
    ) -> Result< DecoderRun, LabyrinthError>
    {
        if params.Len() != self._TotalParams
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::ElementCountMismatch,
                format!(
                    "Decoder parameter count mismatch: expected {}, got {}",
                    self._TotalParams,
                    params.Len()
                ),
            ));
        }
        ValidateFiniteF32( params, "decoder_params")?;

        let     live = Buff::FromArr( params);
        let     candidate = Buff::FromArr( params);
        let     grad = Buff::FromDispenser( self._TotalParams, |_| 0.0f32);
        let     workspace = DecoderWorkspace::New( self);

        return Ok( DecoderRun {
            _Model:             self.clone(),
            _Params:            live,
            _Candidate:         candidate,
            _Grad:              grad,
            _Workspace:         workspace,
            _Step:              step,
            _Revision:          revision,
            _Cursor:            cursor,
            _Rng:               SplitMix64::New( rngState),
            _CorpusFingerprint: None,
            _Optimizer:         OptimizerKind::Sgd,
            _Moment1:           Buff::New(),
            _Moment2:           Buff::New(),
            _CandidateM1:       Buff::New(),
            _CandidateM2:       Buff::New(),
            _LastLoss:          0.0f32,
            _StagedLoss:        0.0f32,
            _StagedValid:       0,
            _StagedCursor:      cursor,
            _HasStaged:         false,
        });
    }

    // Allocate init with optimizer
    pub fn  AllocInitWithOptimizer(
        &self, seed: u64, optimizer: OptimizerKind,
    ) -> Result< DecoderRun, LabyrinthError>
    {
        return self.AllocInit( seed)?.WithOptimizer( optimizer);
    }
}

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
    fn  New( actLen: u32, seqTokens: u32, probLen: u32, ffnLen: u32) -> Self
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
    fn  New( model: &PreparedDecoderModel) -> Self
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
    _Model:             PreparedDecoderModel,
    _Params:            Buff< f32>,
    _Candidate:         Buff< f32>,
    _Grad:              Buff< f32>,
    _Workspace:         DecoderWorkspace,
    _Step:              u64,
    _Revision:          u64,
    _Cursor:            u32,
    _Rng:               SplitMix64,
    _CorpusFingerprint: Option< u64>,
    _Optimizer:         OptimizerKind,
    _Moment1:           Buff< f32>,
    _Moment2:           Buff< f32>,
    _CandidateM1:       Buff< f32>,
    _CandidateM2:       Buff< f32>,
    _LastLoss:          f32,
    _StagedLoss:        f32,
    _StagedValid:       u32,
    _StagedCursor:      u32,
    _HasStaged:         bool,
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
    fn  ForwardLogitsCore(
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
    fn  StageStepCore(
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
    fn  BuildReport(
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

//-------------------------------------------------------------------------------------------------

// Split disjoint gradient mutable
fn  SplitDisjointGradMut< 'a>(
    grad: &'a mut Buff< f32>, offA: u32, lenA: u32, offB: u32, lenB: u32,
) -> ( MutArr< 'a, f32>, MutArr< 'a, f32>)
{
    let     arr = grad.MutArr();
    if offA + lenA <= offB
    {
        let     ( left, right) = arr.SplitAt( offB);
        let     ( _, mid) = left.SplitAt( offA);
        let     ( sliceA, _) = mid.SplitAt( lenA);
        let     ( sliceB, _) = right.SplitAt( lenB);
        return ( sliceA, sliceB);
    }
    assert!( offB + lenB <= offA, "Gradient regions overlap");
    let     ( left, right) = arr.SplitAt( offA);
    let     ( _, mid) = left.SplitAt( offB);
    let     ( sliceB, _) = mid.SplitAt( lenB);
    let     ( sliceA, _) = right.SplitAt( lenA);
    return ( sliceA, sliceB);
}

//-------------------------------------------------------------------------------------------------

// Validate tokens
pub(super) fn  ValidateTokens(
    tokens: Arr< '_, u32>, vocabSize: u32, allowIgnore: bool,
) -> Result< (), LabyrinthError>
{
    let     mut bad = u32::MAX;
    let     mut hasInvalid = false;
    tokens.USeg().Span( |idx| {
        let     tok = tokens[idx];
        if tok == K_IGNORE_TARGET && allowIgnore
        {
            return true;
        }
        if tok >= vocabSize
        {
            bad = tok;
            hasInvalid = true;
            return false;
        }
        return true;
    });
    if hasInvalid
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::InvalidDimension,
            format!( "Token ID {} out of vocabulary bounds {}", bad, vocabSize),
        ));
    }
    return Ok( ());
}

// Zero mutable
fn  ZeroMut( mut dst: MutArr< '_, f32>)
{
    USeg::FromLen( dst.Len()).Traverse( |i| dst[i] = 0.0f32);
}

// Copy slice
fn  CopySlice( src: Arr< '_, f32>, mut dst: MutArr< '_, f32>)
{
    USeg::FromLen( src.Len()).Traverse( |i| dst[i] = src[i]);
}

// Add into mutable
fn  AddIntoMut( src: Arr< '_, f32>, mut dst: MutArr< '_, f32>)
{
    USeg::FromLen( src.Len()).Traverse( |i| dst[i] += src[i]);
}

// Embedding forward
#[allow( clippy::too_many_arguments)]
fn  EmbeddingForward(
    tokens: Arr< '_, u32>,
    positions: Option< Arr< '_, u32>>,
    tokEmb: Arr< '_, f32>,
    posEmb: Arr< '_, f32>,
    mut out: MutArr< '_, f32>,
    batchSize: u32,
    seqLen: u32,
    width: u32,
)
{
    let     mut b = 0u32;
    while b < batchSize
    {
        let     mut s = 0u32;
        while s < seqLen
        {
            let     row = b * seqLen + s;
            let     pos = positions.map_or( s, |p| p[row]);
            EmbedToken(
                tokEmb.Slice( tokens[row] * width, width),
                posEmb.Slice( pos * width, width),
                out.Slice( row * width, width),
            );
            s += 1;
        }
        b += 1;
    }
}

// Embed token
fn  EmbedToken( tokenEmbedding: Arr< '_, f32>, positionEmbedding: Arr< '_, f32>, mut out: MutArr< '_, f32>)
{
    out.USeg().Traverse( |index| out[index] = tokenEmbedding[index] + positionEmbedding[index]);
}

// Embedding backward
#[allow( clippy::too_many_arguments)]
fn  EmbeddingBackward(
    tokens: Arr< '_, u32>,
    positions: Option< Arr< '_, u32>>,
    gradOut: Arr< '_, f32>,
    mut gradTokEmb: MutArr< '_, f32>,
    mut gradPosEmb: MutArr< '_, f32>,
    batchSize: u32,
    seqLen: u32,
    width: u32,
)
{
    let     mut b = 0u32;
    while b < batchSize
    {
        let     mut s = 0u32;
        while s < seqLen
        {
            let     row = b * seqLen + s;
            let     tokIdx = tokens[row];
            let     posIdx = positions.map_or( s, |p| p[row]);
            let     tBase = tokIdx * width;
            let     pBase = posIdx * width;
            let     gBase = row * width;
            USeg::FromLen( width).Traverse( |d| {
                let     g = gradOut[gBase + d];
                gradTokEmb[tBase + d] += g;
                gradPosEmb[pBase + d] += g;
            });
            s += 1;
        }
        b += 1;
    }
}

// Layer norm forward
#[allow( clippy::too_many_arguments)]
fn  LayerNormForward(
    x: Arr< '_, f32>,
    gamma: Arr< '_, f32>,
    beta: Arr< '_, f32>,
    mut y: MutArr< '_, f32>,
    mut xHat: MutArr< '_, f32>,
    mut rstd: MutArr< '_, f32>,
    rows: u32,
    width: u32,
    eps: f32,
)
{
    USeg::FromLen( rows).Traverse( |row| {
        let     base = row * width;
        rstd[row] = LayerNormRow(
            x.Slice( base, width), gamma, beta, y.Slice( base, width), xHat.Slice( base, width), eps,
        );
    });
}

// Layer norm row
fn  LayerNormRow(
    x: Arr< '_, f32>, gamma: Arr< '_, f32>, beta: Arr< '_, f32>,
    mut y: MutArr< '_, f32>, mut xHat: MutArr< '_, f32>, eps: f32,
) -> f32
{
    let     invWidth = 1.0f64 / f64::from( x.Len());
    let     mut sum = 0.0f64;
    x.USeg().Traverse( |index| sum += f64::from( x[index]));
    let     mean = sum * invWidth;
    let     mut varSum = 0.0f64;
    x.USeg().Traverse( |index| {
        let     diff = f64::from( x[index]) - mean;
        varSum += diff * diff;
    });
    let     invStd = (1.0f64 / (varSum * invWidth + f64::from( eps)).sqrt()) as f32;
    let     meanF32 = mean as f32;
    x.USeg().Traverse( |index| {
        let     normalized = (x[index] - meanF32) * invStd;
        xHat[index] = normalized;
        y[index] = gamma[index] * normalized + beta[index];
    });
    return invStd;
}

// Layer norm backward
#[allow( clippy::too_many_arguments)]
fn  LayerNormBackward(
    gradY: Arr< '_, f32>,
    xHat: Arr< '_, f32>,
    rstd: Arr< '_, f32>,
    gamma: Arr< '_, f32>,
    mut gradX: MutArr< '_, f32>,
    mut gradGamma: MutArr< '_, f32>,
    mut gradBeta: MutArr< '_, f32>,
    rows: u32,
    width: u32,
)
{
    let     invWidth = 1.0f64 / f64::from( width);
    let     mut r = 0u32;
    while r < rows
    {
        let     base = r * width;
        let     invStd = rstd[r];
        let     mut sumDxHat = 0.0f64;
        let     mut sumDxHatX = 0.0f64;
        USeg::FromLen( width).Traverse( |d| {
            let     gy = gradY[base + d];
            let     xh = xHat[base + d];
            gradGamma[d] += gy * xh;
            gradBeta[d] += gy;
            let     dxh = f64::from( gy) * f64::from( gamma[d]);
            sumDxHat += dxh;
            sumDxHatX += dxh * f64::from( xh);
        });
        let     meanDxHat = sumDxHat * invWidth;
        let     meanDxHatX = sumDxHatX * invWidth;
        USeg::FromLen( width).Traverse( |d| {
            let     dxh = f64::from( gradY[base + d]) * f64::from( gamma[d]);
            let     xh = f64::from( xHat[base + d]);
            gradX[base + d] = ( f64::from( invStd) * ( dxh - meanDxHat - xh * meanDxHatX)) as f32;
        });
        r += 1;
    }
}

// Linear forward
#[allow( clippy::too_many_arguments)]
fn  LinearForward(
    x: Arr< '_, f32>,
    w: Arr< '_, f32>,
    b: Arr< '_, f32>,
    mut y: MutArr< '_, f32>,
    rows: u32,
    inDim: u32,
    outDim: u32,
    workers: u32,
)
{
    if workers > 1 && rows * outDim >= workers
    {
        let     exec = ScopedExecutor::New( workers);
        CpuOutputPartition::New( 0, y).ForEachScoped( &exec, |flatIdx, dst| {
            let     r = flatIdx / outDim;
            let     o = flatIdx % outDim;
            let     xBase = r * inDim;
            let     wBase = o * inDim;
            let     mut acc = b[o];
            USeg::FromLen( inDim).Traverse( |i| {
                acc += x[xBase + i] * w[wBase + i];
            });
            *dst = acc;
        });
        return;
    }
    let     mut r = 0u32;
    while r < rows
    {
        let     xBase = r * inDim;
        let     yBase = r * outDim;
        let     mut o = 0u32;
        while o < outDim
        {
            let     wBase = o * inDim;
            let     mut acc = b[o];
            USeg::FromLen( inDim).Traverse( |i| {
                acc += x[xBase + i] * w[wBase + i];
            });
            y[yBase + o] = acc;
            o += 1;
        }
        r += 1;
    }
}

// Linear backward
#[allow( clippy::too_many_arguments)]
fn  LinearBackward(
    x: Arr< '_, f32>,
    w: Arr< '_, f32>,
    gradY: Arr< '_, f32>,
    mut gradX: MutArr< '_, f32>,
    mut gradW: MutArr< '_, f32>,
    mut gradB: MutArr< '_, f32>,
    rows: u32,
    inDim: u32,
    outDim: u32,
    workers: u32,
)
{
    if workers > 1
    {
        let     exec = ScopedExecutor::New( workers);
        CpuOutputPartition::New( 0, gradB).ForEachScoped( &exec, |o, dst| {
            let     mut acc = 0.0f32;
            USeg::FromLen( rows).Traverse( |r| {
                acc += gradY[r * outDim + o];
            });
            *dst += acc;
        });
        CpuOutputPartition::New( 0, gradW).ForEachScoped( &exec, |idx, dst| {
            let     o = idx / inDim;
            let     i = idx % inDim;
            let     mut acc = 0.0f32;
            USeg::FromLen( rows).Traverse( |r| {
                acc += gradY[r * outDim + o] * x[r * inDim + i];
            });
            *dst += acc;
        });
        CpuOutputPartition::New( 0, gradX).ForEachScoped( &exec, |idx, dst| {
            let     r = idx / inDim;
            let     i = idx % inDim;
            let     gyBase = r * outDim;
            let     mut acc = 0.0f32;
            USeg::FromLen( outDim).Traverse( |o| {
                acc += gradY[gyBase + o] * w[o * inDim + i];
            });
            *dst += acc;
        });
        return;
    }
    let     mut r = 0u32;
    while r < rows
    {
        let     xBase = r * inDim;
        let     gyBase = r * outDim;
        let     mut o = 0u32;
        while o < outDim
        {
            let     gy = gradY[gyBase + o];
            gradB[o] += gy;
            let     wBase = o * inDim;
            USeg::FromLen( inDim).Traverse( |i| {
                gradW[wBase + i] += gy * x[xBase + i];
                gradX[xBase + i] += gy * w[wBase + i];
            });
            o += 1;
        }
        r += 1;
    }
}

// ReLU forward
fn  ReluForward( pre: Arr< '_, f32>, mut act: MutArr< '_, f32>)
{
    pre.USeg().Traverse( |index| act[index] = Relu( pre[index]));
}

// Clamp negative inputs to zero
fn  Relu( value: f32) -> f32
{
    return if value > 0.0f32 { value } else { 0.0f32 };
}

// ReLU backward
fn  ReluBackward( pre: Arr< '_, f32>, mut gradAct: MutArr< '_, f32>)
{
    USeg::FromLen( pre.Len()).Traverse( |i| {
        if pre[i] <= 0.0f32
        {
            gradAct[i] = 0.0f32;
        }
    });
}

// Doc segment start
fn  DocSegmentStart( docIds: Option< Arr< '_, u32>>, batch: u32, seqLen: u32, pos: u32) -> u32
{
    let     Some( ids) = docIds else { return 0; };
    let     rowBase = batch * seqLen;
    let     doc = ids[rowBase + pos];
    let     mut start = pos;
    while start > 0 && ids[rowBase + start - 1] == doc
    {
        start -= 1;
    }
    return start;
}

// Causal attention forward
#[allow( clippy::too_many_arguments)]
fn  CausalAttentionForward(
    q: Arr< '_, f32>,
    k: Arr< '_, f32>,
    v: Arr< '_, f32>,
    docIds: Option< Arr< '_, u32>>,
    mut probs: MutArr< '_, f32>,
    mut out: MutArr< '_, f32>,
    batchSize: u32,
    seqLen: u32,
    width: u32,
    numHeads: u32,
)
{
    let     headDim = width / numHeads;
    USeg::FromLen( batchSize).Traverse( |batch| {
        let     batchBase = batch * seqLen * width;
        USeg::FromLen( numHeads).Traverse( |head| {
            let     headOffset = head * headDim;
            USeg::FromLen( seqLen).Traverse( |position| {
                let     row = ((batch * numHeads + head) * seqLen + position) * seqLen;
                let     queryBase = batchBase + position * width + headOffset;
                if docIds.is_some_and( |ids| ids[batch * seqLen + position] == u32::MAX)
                {
                    ZeroMut( probs.Slice( row, seqLen));
                    ZeroMut( out.Slice( queryBase, headDim));
                    return;
                }
                let     docStart = DocSegmentStart( docIds, batch, seqLen, position);
                let     eligible = position + 1 - docStart;
                let     kvBase = batchBase + docStart * width;
                ZeroMut( probs.Slice( row, docStart));
                AttentionHeadForward(
                    q.Slice( queryBase, headDim),
                    k.Slice( kvBase, eligible * width),
                    v.Slice( kvBase, eligible * width),
                    width, headOffset, probs.Slice( row + docStart, eligible), out.Slice( queryBase, headDim),
                );
                ZeroMut( probs.Slice( row + position + 1, seqLen - ( position + 1)));
            });
        });
    });
}

// Attention head forward
fn  AttentionHeadForward(
    query: Arr< '_, f32>, keys: Arr< '_, f32>, values: Arr< '_, f32>, width: u32, headOffset: u32,
    mut probs: MutArr< '_, f32>, mut output: MutArr< '_, f32>,
)
{
    let     scale = 1.0f32 / (query.Len() as f32).sqrt();
    let     mut maxScore = f32::NEG_INFINITY;
    probs.USeg().Traverse( |position| {
        let     base = position * width + headOffset;
        let     mut dot = 0.0f32;
        query.USeg().Traverse( |index| dot += query[index] * keys[base + index]);
        let     score = dot * scale;
        probs[position] = score;
        if score > maxScore
        {
            maxScore = score;
        }
    });
    let     mut sumExp = 0.0f32;
    probs.USeg().Traverse( |position| {
        let     exp = (probs[position] - maxScore).exp();
        probs[position] = exp;
        sumExp += exp;
    });
    let     invSum = 1.0f32 / sumExp;
    output.USeg().Traverse( |index| output[index] = 0.0f32);
    probs.USeg().Traverse( |position| {
        let     weight = probs[position] * invSum;
        probs[position] = weight;
        let     base = position * width + headOffset;
        output.USeg().Traverse( |index| output[index] += weight * values[base + index]);
    });
}

// Causal attention backward
#[allow( clippy::too_many_arguments)]
fn  CausalAttentionBackward(
    gradOut: Arr< '_, f32>,
    q: Arr< '_, f32>,
    k: Arr< '_, f32>,
    v: Arr< '_, f32>,
    probs: Arr< '_, f32>,
    docIds: Option< Arr< '_, u32>>,
    mut gradQ: MutArr< '_, f32>,
    mut gradK: MutArr< '_, f32>,
    mut gradV: MutArr< '_, f32>,
    batchSize: u32,
    seqLen: u32,
    width: u32,
    numHeads: u32,
)
{
    let     headDim = width / numHeads;
    let     scale = 1.0f32 / ( headDim as f32).sqrt();
    let     mut dp = Buff::FromDispenser( seqLen, |_| 0.0f32);

    let     mut b = 0u32;
    while b < batchSize
    {
        let     mut h = 0u32;
        while h < numHeads
        {
            let     hOff = h * headDim;
            let     mut t = 0u32;
            while t < seqLen
            {
                if docIds.is_some_and( |ids| ids[b * seqLen + t] == u32::MAX)
                {
                    t += 1;
                    continue;
                }
                let     docStart = DocSegmentStart( docIds, b, seqLen, t);
                let     qBase = ( b * seqLen + t) * width + hOff;
                let     pBase = ( ( b * numHeads + h) * seqLen + t) * seqLen;

                let     mut dotPDp = 0.0f32;
                let     mut kv = docStart;
                while kv <= t
                {
                    let     p = probs[pBase + kv];
                    let     vBase = ( b * seqLen + kv) * width + hOff;
                    let     mut d = 0.0f32;
                    USeg::FromLen( headDim).Traverse( |j| {
                        let     go = gradOut[qBase + j];
                        gradV[vBase + j] += p * go;
                        d += go * v[vBase + j];
                    });
                    dp[kv] = d;
                    dotPDp += p * d;
                    kv += 1;
                }

                let     mut kp = docStart;
                while kp <= t
                {
                    let     ds = probs[pBase + kp] * ( dp[kp] - dotPDp) * scale;
                    let     kBase = ( b * seqLen + kp) * width + hOff;
                    USeg::FromLen( headDim).Traverse( |j| {
                        gradQ[qBase + j] += ds * k[kBase + j];
                        gradK[kBase + j] += ds * q[qBase + j];
                    });
                    kp += 1;
                }
                t += 1;
            }
            h += 1;
        }
        b += 1;
    }
}

// Cross entropy loss and gradient
pub(super) fn  CrossEntropyLossAndGrad(
    logits: Arr< '_, f32>,
    targets: Arr< '_, u32>,
    mut gradLogits: MutArr< '_, f32>,
    rows: u32,
    vocabSize: u32,
) -> Result< ( f32, u32), LabyrinthError>
{
    let     mut validCount = 0u32;
    USeg::FromLen( rows).Traverse( |r| {
        if targets[r] != K_IGNORE_TARGET
        {
            validCount += 1;
        }
    });
    if validCount == 0
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::InvalidDimension,
            "Batch has zero valid (non-ignored) target positions",
        ));
    }

    let     invValid = 1.0f32 / ( validCount as f32);
    let     mut lossSum = 0.0f64;
    let     mut r = 0u32;
    while r < rows
    {
        let     base = r * vocabSize;
        let     tgt = targets[r];
        if tgt == K_IGNORE_TARGET
        {
            USeg::FromLen( vocabSize).Traverse( |v| gradLogits[base + v] = 0.0f32);
            r += 1;
            continue;
        }
        let     mut maxL = f32::NEG_INFINITY;
        USeg::FromLen( vocabSize).Traverse( |v| {
            let     val = logits[base + v];
            if val > maxL
            {
                maxL = val;
            }
        });
        let     mut sumExp = 0.0f64;
        USeg::FromLen( vocabSize).Traverse( |v| {
            let     e = ( f64::from( logits[base + v]) - f64::from( maxL)).exp();
            gradLogits[base + v] = e as f32;
            sumExp += e;
        });
        lossSum += (f64::from( maxL) - f64::from( logits[base + tgt])) + sumExp.ln();
        let     invSumExp = ( 1.0f64 / sumExp) as f32;
        USeg::FromLen( vocabSize).Traverse( |v| {
            let     prob = gradLogits[base + v] * invSumExp;
            let     indicator = if v == tgt { 1.0f32 } else { 0.0f32 };
            gradLogits[base + v] = ( prob - indicator) * invValid;
        });
        r += 1;
    }

    let     meanLoss = ( lossSum / f64::from( validCount)) as f32;
    if !meanLoss.is_finite()
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::NonFiniteValue,
            "Cross-entropy loss is non-finite",
        ));
    }
    return Ok( ( meanLoss, validCount));
}

//-------------------------------------------------------------------------------------------------
