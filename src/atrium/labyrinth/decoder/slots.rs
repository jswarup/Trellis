// decoder/slots.rs ------------------------------------------------------------------------------
//! Staged batch-preparation and training cycle slots for `DecoderRun`.

use super::*;
use crate::heist::{ Atelier, ChorePlacement };
use crate::heist::token::CancellationToken;
use std::sync::mpsc::{ Receiver, SyncSender, TryRecvError, sync_channel };
use std::thread::JoinHandle;
use crate::labyrinth::corpus::ByteCorpus;
use crate::labyrinth::error::{ LabyrinthError, LabyrinthErrorKind };
use crate::rube::{ IStagedWork, OrderedHandoffError, OrderedHandoffQueue, PollStatus };
use crate::silo::{ Arr, Buff };

pub struct DecoderBatchSlot< 'a>
{
    pub(super) _Run:        &'a mut DecoderRun,
    pub(super) _Inputs:     Arr< 'a, u32>,
    pub(super) _Targets:    Arr< 'a, u32>,
    pub(super) _NextCursor: u32,
    pub(super) _Cancel:     Option< &'a CancellationToken>,
    pub(super) _Staged:     bool,
    pub(super) _Report:     Option< DecoderStepReport>,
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
    pub(super) _SeqId:      u32,
    pub(super) _NextCursor: u32,
    pub(super) _Inputs:     Buff< u32>,
    pub(super) _Targets:    Buff< u32>,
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
    pub(crate) fn NextCursor( &self) -> u32 { return self._NextCursor; }

    #[inline]
    pub(crate) fn Inputs( &self) -> Arr< '_, u32> { return self._Inputs.Arr(); }

    #[inline]
    pub(crate) fn Targets( &self) -> Arr< '_, u32> { return self._Targets.Arr(); }

    // Construct with seq for test
    #[cfg( feature = "tests")]
    pub(crate) fn  WithSeqForTest( mut self, seqId: u32) -> Self
    {
        self._SeqId = seqId;
        return self;
    }
}

/// Owned batch-preparation request passed to a background worker.
struct PrepJobRequest
{
    pub(super) _SeqId:      u32,
    pub(super) _Cursor:     u32,
    pub(super) _BatchSize:  u32,
    pub(super) _Batch:      PreparedBatch,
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
    pub(super) _BatchSize:   u32,
    pub(super) _MaxBatches:  u32,
    pub(super) _NextSeq:     u32,
    pub(super) _Cursor:      u32,
    _State:                  PrepSlotState,
    pub(super) _Spare:       Option< PreparedBatch>,
    pub(super) _Candidate:   Option< PreparedBatch>,
    pub(super) _Published:   Option< PreparedBatch>,
    _Request:                Option< SyncSender< PrepJobRequest>>,
    pub(super) _Reply:       Receiver< Result< PreparedBatch, LabyrinthError>>,
    pub(super) _Thread:      Option< JoinHandle< ()>>,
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
pub(crate) fn MapHandoffError( err: OrderedHandoffError) -> LabyrinthError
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
    pub(super) _Run:        &'a mut DecoderRun,
    pub(super) _Queue:      OrderedHandoffQueue< PreparedBatch>,
    pub(super) _Staged:     bool,
    pub(super) _LastReport: Option< DecoderStepReport>,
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

