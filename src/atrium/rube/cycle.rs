// cycle.rs ---------------------------------------------------------------------------------------
//! Synchronous cycle-driven co-simulation kernels (`CycleRunner`, `PipelineRunner`), work/model
//! contracts (`IStagedWork`, `ICycleModel`), and ordered ping-pong handoff storage owned by `rube`.

use std::{ convert::Infallible, time::{ Duration, Instant } };

use crate::heist::CancellationToken;
use super::controller::{ CommandController, ControllerDrive, ControllerEdge, ControllerStop, K_NO_TAG };

// Synchronous cycle runners drive model edges and staged work, preserving ordered
// handoffs until results can be published or discarded.

//-------------------------------------------------------------------------------------------------

/// Non-blocking completion result from an exclusively owned work slot.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum PollStatus< E>
{
    Pending,
    CompletedOk,
    CompletedErr( E),
}

/// One exclusively owned work slot. Poll never waits on a worker or device. A cooperative CPU
/// slot may do one bounded unit of work per poll.
/// Reset polls to completion before Discard. A terminal fault may call Discard while work is
/// still pending. A device slot must retire that submission before reusing its staging storage.
/// Dropping a slot abandons unpublished state and drains outstanding work before freeing it.
pub trait IStagedWork
{
    type Error;

    fn  CanSubmit( &self) -> bool;

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), Self::Error>;

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< Self::Error>;
    /// Request early retirement. Poll still reports when the storage is safe to discard.
    fn  CancelPending( &mut self) {}

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), Self::Error>;

    // Discard the staged result
    fn  Discard( &mut self);
}

/// Synchronous cycle-advance contract with an explicit domain-specific error type.
pub trait ICycleModel
{
    type Error;

    // Advance the model by one simulation cycle
    fn  AdvanceCycle( &mut self) -> Result< (), Self::Error>;
}

impl< F: FnMut()> ICycleModel for F
{
    type Error = Infallible;

    // Advance the model by one simulation cycle
    fn  AdvanceCycle( &mut self) -> Result< (), Infallible>
    {
        self();
        return Ok(());
    }
}

//-------------------------------------------------------------------------------------------------

#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderedHandoffError
{
    SlotBusy,
    OutOfOrder { expected: u32, got: u32 },
}

/// Strictly ordered double-buffered ping-pong carrier shared by downstream pipeline consumers.
pub struct OrderedHandoffQueue< B>
{
    _ExpectedSeq: u32,
    _Active:      Option< B>,
    _Recycle:     Option< B>,
}

impl< B> OrderedHandoffQueue< B>
{
    // Construct OrderedHandoffQueue
    pub fn  New( recycleInit: B) -> Self
    {
        return Self {
            _ExpectedSeq: 0,
            _Active:      None,
            _Recycle:     Some( recycleInit),
        };
    }

    #[inline]
    pub fn  ExpectedSeq( &self) -> u32 { return self._ExpectedSeq; }

    #[inline]
    pub fn  HasActive( &self) -> bool { return self._Active.is_some(); }

    #[inline]
    pub fn  Active( &self) -> Option< &B> { return self._Active.as_ref(); }

    // Accept the next handoff value
    pub fn  Accept( &mut self, busy: bool, seqId: u32, item: B) -> Result< (), OrderedHandoffError>
    {
        if self._Active.is_some() || busy
        {
            return Err( OrderedHandoffError::SlotBusy);
        }
        if seqId != self._ExpectedSeq
        {
            return Err( OrderedHandoffError::OutOfOrder {
                expected: self._ExpectedSeq,
                got:      seqId,
            });
        }
        self._Active = Some( item);
        return Ok(());
    }

    // Take recycled
    pub fn  TakeRecycled( &mut self) -> Option< B> { return self._Recycle.take(); }

    // Complete publish
    pub fn  CompletePublish( &mut self)
    {
        self._ExpectedSeq += 1;
        self.RecycleActive();
    }

    // Recycle active
    pub fn  RecycleActive( &mut self)
    {
        if self._Recycle.is_none()
        {
            self._Recycle = self._Active.take();
        }
        else
        {
            self._Active = None;
        }
    }
}

//-------------------------------------------------------------------------------------------------

/// Input record presented to a cycle model for one runner tick.
#[derive( Clone, Copy, Debug, Default)]
pub struct CycleInput
{
    pub offer:              bool,
    pub completion_visible: bool,
    pub result_ready:       bool,
    pub reset:              bool,
}

#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum CycleEvent
{
    Idle,
    Accepted,
    Waiting,
    Completed,
    Failed,
    Published,
    Rejected,
    Reset,
    Drained,
}

#[derive( Debug, PartialEq, Eq)]
pub enum CycleError< E, M = Infallible>
{
    Controller,
    BudgetReached,
    Work( E),
    Model( M),
    Faulted,
}

#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunStop
{
    Condition,
    TickBudget,
    WallDeadline,
    Cancelled,
}

/// Outcome and counter record describing a bounded cycle-runner execution.
#[derive( Clone, Copy, Debug)]
pub struct CycleReport
{
    pub edges:   u32,
    pub elapsed: Duration,
    pub stop:    RunStop,
}

#[derive( Clone, Copy, PartialEq, Eq)]
enum SlotState
{
    Idle,
    HandedOff,
    Pending,
    Ready( bool),
    Draining,
    Faulted,
}

//-------------------------------------------------------------------------------------------------

/// Owns one staged work slot and its handoff state within a cycle runner.
struct SlotChannel< W: IStagedWork>
{
    _Controller:     CommandController,
    _Work:           W,
    _State:          SlotState,
    _NextTag:        u32,
    _ActiveTag:      u32,
    _LastError:      Option< W::Error>,
    _AcceptedCount:  u32,
    _CompletedCount: u32,
    _PublishedCount: u32,
    _RejectedCount:  u32,
}

/// Prepared transition retained between work polling and the model's next cycle edge.
struct PreparedSlotTick
{
    _PrevState: SlotState,
    _Drive:     ControllerDrive,
    _Done:      bool,
    _PollOk:    bool,
}

impl< W: IStagedWork> SlotChannel< W>
{
    // Construct SlotChannel
    fn  New( work: W, controller: CommandController) -> Self
    {
        return Self {
            _Controller:     controller,
            _Work:           work,
            _State:          SlotState::Idle,
            _NextTag:        1,
            _ActiveTag:      K_NO_TAG,
            _LastError:      None,
            _AcceptedCount:  0,
            _CompletedCount: 0,
            _PublishedCount: 0,
            _RejectedCount:  0,
        };
    }

    // Set next tag
    fn  SetNextTag( &mut self, tick: u64, tag: u32) -> bool
    {
        if tick != 0 || tag == K_NO_TAG
        {
            return false;
        }
        self._NextTag = tag;
        return true;
    }

    // Ensure ready
    fn  EnsureReady( &self) -> Result< SlotState, ControllerStop>
    {
        if self._State == SlotState::Faulted
        {
            return Err( ControllerStop::InvalidSignals);
        }
        if !self._Controller.HasBudget()
        {
            return Err( ControllerStop::BudgetReached);
        }
        return Ok( self._State);
    }

    // Prepare drive
    fn  PrepareDrive( &mut self, input: CycleInput) -> PreparedSlotTick
    {
        let     prev = self._State;
        self._State = SlotState::Faulted;

        let     poll = prev == SlotState::Draining
            || ( prev == SlotState::Pending && input.completion_visible && !input.reset);
        let     status = if poll { self._Work.Poll() } else { PollStatus::Pending };
        let     ( done, pollOk) = match status
        {
            PollStatus::Pending => ( false, false),
            PollStatus::CompletedOk => ( true, true),
            PollStatus::CompletedErr( err) => {
                if prev == SlotState::Pending && !input.reset
                {
                    self._LastError = Some( err);
                }
                ( true, false)
            }
        };

        let     drive = ControllerDrive {
            command:        if input.offer { self._NextTag } else { K_NO_TAG },
            slot_available: matches!( prev, SlotState::Idle | SlotState::HandedOff) && self._Work.CanSubmit(),
            completion:     if done && prev == SlotState::Pending { self._ActiveTag } else { K_NO_TAG },
            completion_ok:  pollOk,
            result_ready:   input.result_ready,
            reset:          input.reset,
        };
        return PreparedSlotTick { _PrevState: prev, _Drive: drive, _Done: done, _PollOk: pollOk };
    }

    // Abort active
    fn  AbortActive( &mut self, prev: SlotState, done: bool)
    {
        if prev == SlotState::Pending && !done
        {
            self._Work.CancelPending();
        }
        if prev != SlotState::Idle
        {
            self._Work.Discard();
        }
        self._ActiveTag = K_NO_TAG;
    }

    // Commit edge
    fn  CommitEdge(
        &mut self, prev: SlotState, input: CycleInput, done: bool, pollOk: bool, edge: ControllerEdge,
    ) -> Result< CycleEvent, ( bool, Option< W::Error>)>
    {
        let     ( next, event) = if prev == SlotState::Draining && done
        {
            self._Work.Discard();
            self._ActiveTag = K_NO_TAG;
            self._LastError = None;
            ( SlotState::Idle, CycleEvent::Drained)
        }
        else if input.reset
        {
            self._LastError = None;
            let     next = match prev
            {
                SlotState::Pending => {
                    self._Work.CancelPending();
                    SlotState::Draining
                }
                SlotState::Draining => SlotState::Draining,
                SlotState::HandedOff | SlotState::Ready(_) => {
                    self._Work.Discard();
                    self._ActiveTag = K_NO_TAG;
                    SlotState::Idle
                }
                _ => {
                    self._ActiveTag = K_NO_TAG;
                    SlotState::Idle
                }
            };
            ( next, CycleEvent::Reset)
        }
        else if edge.accepted != K_NO_TAG
        {
            if !edge.command_ready || edge.accepted != self._NextTag || !matches!( prev, SlotState::Idle | SlotState::HandedOff)
            {
                return Err( ( true, None));
            }
            self._LastError = None;
            self._ActiveTag = edge.accepted;
            self._NextTag = AdvanceTag( edge.accepted);
            self._AcceptedCount += 1;
            if let Err( err) = self._Work.Submit()
            {
                self._Work.Discard();
                return Err( ( false, Some( err)));
            }
            ( SlotState::Pending, CycleEvent::Accepted)
        }
        else if edge.transferred
        {
            if prev != SlotState::Ready( edge.result_ok) || edge.result != self._ActiveTag
            {
                return Err( ( true, None));
            }
            self._ActiveTag = K_NO_TAG;
            if edge.result_ok
            {
                if let Err( err) = self._Work.Publish()
                {
                    self._Work.Discard();
                    return Err( ( false, Some( err)));
                }
                self._PublishedCount += 1;
                ( SlotState::Idle, CycleEvent::Published)
            }
            else
            {
                self._Work.Discard();
                self._RejectedCount += 1;
                ( SlotState::Idle, CycleEvent::Rejected)
            }
        }
        else if done
        {
            self._CompletedCount += 1;
            let     ev = if pollOk { CycleEvent::Completed } else { CycleEvent::Failed };
            ( SlotState::Ready( pollOk), ev)
        }
        else
        {
            let     ev = if prev == SlotState::Idle { CycleEvent::Idle } else { CycleEvent::Waiting };
            ( prev, ev)
        };
        self._State = next;
        return Ok( event);
    }
}

//-------------------------------------------------------------------------------------------------

/// Runs one Rube handshake and one companion model on the same logical edge.
/// A reset retires the current candidate and holds admission closed until the slot drains.
pub struct CycleRunner< W: IStagedWork, M>
{
    _Channel: SlotChannel< W>,
    _Model:   M,
    _Tick:    u64,
}

impl< W: IStagedWork, M: ICycleModel> CycleRunner< W, M>
{
    // Construct CycleRunner
    pub fn  New( work: W, model: M) -> Self
    {
        return Self::Build( work, model, CommandController::Untraced());
    }

    // Construct with trace
    pub fn  WithTrace( work: W, model: M) -> Self
    {
        return Self::Build( work, model, CommandController::Traced());
    }

    // Construct with budget
    pub fn  WithBudget( work: W, model: M, maxTicks: u32, trace: bool) -> Self
    {
        return Self::Build( work, model, CommandController::WithBudget( maxTicks, trace));
    }

    // Build the completed value
    fn  Build( work: W, model: M, controller: CommandController) -> Self
    {
        return Self {
            _Channel: SlotChannel::New( work, controller),
            _Model:   model,
            _Tick:    0,
        };
    }

    #[inline]
    pub fn  Tick( &self) -> u64 { return self._Tick; }

    #[inline]
    pub fn  ActiveTag( &self) -> u32 { return self._Channel._ActiveTag; }

    // Next tag
    #[inline]
    pub fn  NextTag( &self) -> u32 { return self._Channel._NextTag; }

    // Set next tag
    pub fn  SetNextTag( &mut self, tag: u32) -> bool
    {
        return self._Channel.SetNextTag( self._Tick, tag);
    }

    #[inline]
    pub fn  AcceptedCount( &self) -> u32 { return self._Channel._AcceptedCount; }

    #[inline]
    pub fn  CompletedCount( &self) -> u32 { return self._Channel._CompletedCount; }

    #[inline]
    pub fn  PublishedCount( &self) -> u32 { return self._Channel._PublishedCount; }

    #[inline]
    pub fn  RejectedCount( &self) -> u32 { return self._Channel._RejectedCount; }

    #[inline]
    pub fn  ControllerTicks( &self) -> u32 { return self._Channel._Controller.ElapsedTicks(); }

    #[inline]
    pub fn  Waveform( &self) -> &str { return self._Channel._Controller.Waveform(); }

    #[inline]
    pub fn  LastError( &self) -> Option< &W::Error> { return self._Channel._LastError.as_ref(); }

    // Take last error
    #[inline]
    pub fn  TakeLastError( &mut self) -> Option< W::Error> { return self._Channel._LastError.take(); }

    #[inline]
    pub fn  Work( &self) -> &W { return &self._Channel._Work; }

    // Work mutable
    #[inline]
    pub fn  WorkMut( &mut self) -> &mut W { return &mut self._Channel._Work; }

    #[inline]
    pub fn  Model( &self) -> &M { return &self._Model; }

    #[inline]
    pub fn  ModelMut( &mut self) -> &mut M { return &mut self._Model; }

    /// Finish the run and return the companion model at its last edge.
    /// Dropping the work slot here may wait for a device submission to drain.
    pub fn  IntoModel( self) -> M { return self._Model; }

    // Transfer into parts
    pub fn  IntoParts( self) -> ( W, M, String)
    {
        return ( self._Channel._Work, self._Model, self._Channel._Controller.IntoWaveform());
    }

    // Execute one bounded step
    pub fn  Step( &mut self, input: CycleInput) -> Result< CycleEvent, CycleError< W::Error, M::Error>>
    {
        match self._Channel.EnsureReady()
        {
            Ok(_) => {}
            Err( ControllerStop::BudgetReached) => return Err( CycleError::BudgetReached),
            Err( ControllerStop::InvalidSignals) => return Err( CycleError::Faulted),
        }
        let     tick = self._Tick.checked_add( 1).ok_or( CycleError::Controller)?;
        let     prep = self._Channel.PrepareDrive( input);
        let     edge = self._Channel._Controller.Tick( prep._Drive).map_err( |stop| match stop {
            ControllerStop::BudgetReached => {
                self._Channel._State = prep._PrevState;
                CycleError::BudgetReached
            }
            ControllerStop::InvalidSignals => CycleError::Controller,
        })?;
        self._Tick = tick;
        if let Err( err) = self._Model.AdvanceCycle()
        {
            self._Channel.AbortActive( prep._PrevState, prep._Done);
            return Err( CycleError::Model( err));
        }

        return self._Channel
            .CommitEdge( prep._PrevState, input, prep._Done, prep._PollOk, edge)
            .map_err( |( isCtrl, workErr)| {
                if isCtrl { CycleError::Controller } else { CycleError::Work( workErr.expect( "work error")) }
            });
    }

    // Reset the working state
    pub fn  Reset( &mut self) -> Result< CycleEvent, CycleError< W::Error, M::Error>>
    {
        return self.Step( CycleInput { reset: true, ..CycleInput::default() });
    }

    /// Drive receives the next (one-based) logical edge. The condition sees every completed edge.
    /// Wall time is checked between edges. A budget stop leaves the runner resumable.
    pub fn  RunUntil(
        &mut self, maxEdges: u32, wallBudget: Duration, drive: impl FnMut( u64) -> CycleInput,
        stop: impl FnMut( &Self, CycleEvent) -> bool,
    ) -> Result< CycleReport, CycleError< W::Error, M::Error>>
    {
        return self.RunUntilWithCancel( maxEdges, wallBudget, None, drive, stop);
    }

    /// Cancellation pauses the drive loop. Reset the command or drop the slot to abandon it.
    pub fn  RunUntilWithCancel(
        &mut self, maxEdges: u32, wallBudget: Duration, cancel: Option< &CancellationToken>,
        mut drive: impl FnMut( u64) -> CycleInput, mut stop: impl FnMut( &Self, CycleEvent) -> bool,
    ) -> Result< CycleReport, CycleError< W::Error, M::Error>>
    {
        let     start = Instant::now();
        let     mut edges = 0;
        let     reason = loop
        {
            if cancel.is_some_and( CancellationToken::IsCancelled) { break RunStop::Cancelled; }
            if edges == maxEdges { break RunStop::TickBudget; }
            if start.elapsed() >= wallBudget { break RunStop::WallDeadline; }
            let     next = self._Tick.checked_add( 1).ok_or( CycleError::Controller)?;
            let     input = drive( next);
            if cancel.is_some_and( CancellationToken::IsCancelled) { break RunStop::Cancelled; }
            if start.elapsed() >= wallBudget { break RunStop::WallDeadline; }
            let     event = self.Step( input)?;
            edges += 1;
            if stop( self, event) { break RunStop::Condition; }
        };
        return Ok( CycleReport { edges, elapsed: start.elapsed(), stop: reason });
    }
}

//-------------------------------------------------------------------------------------------------

/// Per-edge inputs for an overlapped two-slot Rube pipeline (`Upstream` -> `Downstream`).
#[derive( Clone, Copy, Debug, Default)]
pub struct PipelineInput
{
    pub offer_upstream:          bool,
    pub upstream_visible:        bool,
    pub downstream_visible:      bool,
    pub downstream_result_ready: bool,
    pub reset:                   bool,
}

/// Outcome record describing progress made by one pipeline step.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub struct PipelineStep
{
    pub upstream:   CycleEvent,
    pub downstream: CycleEvent,
}

#[derive( Debug, PartialEq, Eq)]
pub enum PipelineError< A, B, M = Infallible>
{
    Controller,
    BudgetReached,
    Upstream( A),
    Downstream( B),
    Model( M),
    Faulted,
}

pub type PipelineResult< T, A, B, M> = Result<
    T,
    PipelineError< <A as IStagedWork>::Error, <B as IStagedWork>::Error, <M as ICycleModel>::Error>,
>;

/// Runs two Rube-controlled work slots and one companion model per logical edge.
/// `Upstream` prepares into its own candidate and stalls in `Ready` until `Downstream` is `Idle`.
/// A successful handoff leaves one input in the downstream slot until admission or reset.
pub struct PipelineRunner< A: IStagedWork, B: IStagedWork, M>
{
    _Upstream:   SlotChannel< A>,
    _Downstream: SlotChannel< B>,
    _Model:      M,
    _Tick:       u64,
}

impl< A: IStagedWork, B: IStagedWork, M: ICycleModel> PipelineRunner< A, B, M>
{
    // Construct PipelineRunner
    pub fn  New( upstream: A, downstream: B, model: M) -> Self
    {
        return Self::Build(
            upstream,
            downstream,
            model,
            CommandController::Untraced(),
            CommandController::Untraced(),
        );
    }

    // Construct with budget
    pub fn  WithBudget( upstream: A, downstream: B, model: M, maxTicks: u32, trace: bool) -> Self
    {
        return Self::Build(
            upstream,
            downstream,
            model,
            CommandController::WithBudget( maxTicks, trace),
            CommandController::WithBudget( maxTicks, trace),
        );
    }

    // Build the completed value
    fn  Build(
        upstream: A, downstream: B, model: M, upCtrl: CommandController, downCtrl: CommandController,
    ) -> Self
    {
        return Self {
            _Upstream:   SlotChannel::New( upstream, upCtrl),
            _Downstream: SlotChannel::New( downstream, downCtrl),
            _Model:      model,
            _Tick:       0,
        };
    }

    #[inline]
    pub fn  Tick( &self) -> u64 { return self._Tick; }

    #[inline]
    pub fn  Upstream( &self) -> &A { return &self._Upstream._Work; }

    // Upstream mutable
    #[inline]
    pub fn  UpstreamMut( &mut self) -> &mut A { return &mut self._Upstream._Work; }

    #[inline]
    pub fn  Downstream( &self) -> &B { return &self._Downstream._Work; }

    // Downstream mutable
    #[inline]
    pub fn  DownstreamMut( &mut self) -> &mut B { return &mut self._Downstream._Work; }

    #[inline]
    pub fn  Model( &self) -> &M { return &self._Model; }

    #[inline]
    pub fn  ModelMut( &mut self) -> &mut M { return &mut self._Model; }

    #[inline]
    pub fn  UpstreamAccepted( &self) -> u32 { return self._Upstream._AcceptedCount; }

    #[inline]
    pub fn  UpstreamPublished( &self) -> u32 { return self._Upstream._PublishedCount; }

    #[inline]
    pub fn  UpstreamRejected( &self) -> u32 { return self._Upstream._RejectedCount; }

    #[inline]
    pub fn  UpstreamIsStalledReady( &self) -> bool { return matches!( self._Upstream._State, SlotState::Ready(_)); }

    #[inline]
    pub fn  DownstreamAccepted( &self) -> u32 { return self._Downstream._AcceptedCount; }

    #[inline]
    pub fn  DownstreamPublished( &self) -> u32 { return self._Downstream._PublishedCount; }

    #[inline]
    pub fn  DownstreamRejected( &self) -> u32 { return self._Downstream._RejectedCount; }

    // Take upstream error
    #[inline]
    pub fn  TakeUpstreamError( &mut self) -> Option< A::Error> { return self._Upstream._LastError.take(); }

    // Take downstream error
    #[inline]
    pub fn  TakeDownstreamError( &mut self) -> Option< B::Error> { return self._Downstream._LastError.take(); }

    #[inline]
    pub fn  UpstreamWaveform( &self) -> &str { return self._Upstream._Controller.Waveform(); }

    #[inline]
    pub fn  DownstreamWaveform( &self) -> &str { return self._Downstream._Controller.Waveform(); }

    // Transfer into model
    pub fn  IntoModel( self) -> M { return self._Model; }

    // Execute one bounded step
    pub fn  Step(
        &mut self,
        input: PipelineInput,
        mut handoff: impl FnMut( &mut A, &mut B) -> Result< (), B::Error>,
    ) -> PipelineResult< PipelineStep, A, B, M>
    {
        MapReadyCheck( self._Upstream.EnsureReady())?;
        MapReadyCheck( self._Downstream.EnsureReady())?;
        let     tick = self._Tick.checked_add( 1).ok_or( PipelineError::Controller)?;

        // A rejection needs no downstream capacity. A successful transfer needs an empty slot.
        let     downOffer = !input.reset && self._Downstream._Work.CanSubmit();
        let     canHandoff = !input.reset
            && ( self._Upstream._State == SlotState::Ready( false)
                || ( self._Downstream._State == SlotState::Idle && !downOffer));
        let     upIn = CycleInput {
            offer:              input.offer_upstream,
            completion_visible: input.upstream_visible,
            result_ready:       canHandoff,
            reset:              input.reset,
        };
        let     downIn = CycleInput {
            offer:              downOffer,
            completion_visible: input.downstream_visible,
            result_ready:       input.downstream_result_ready,
            reset:              input.reset,
        };

        let     upPrep = self._Upstream.PrepareDrive( upIn);
        let     downPrep = self._Downstream.PrepareDrive( downIn);
        let     upEdge = self._Upstream._Controller.Tick( upPrep._Drive).map_err( |stop| match stop {
            ControllerStop::BudgetReached => {
                self._Upstream._State = upPrep._PrevState;
                self._Downstream._State = downPrep._PrevState;
                PipelineError::BudgetReached
            }
            ControllerStop::InvalidSignals => PipelineError::Controller,
        })?;
        let     downEdge = self._Downstream._Controller.Tick( downPrep._Drive).map_err( |stop| match stop {
            ControllerStop::BudgetReached => PipelineError::Controller,
            ControllerStop::InvalidSignals => PipelineError::Controller,
        })?;

        self._Tick = tick;
        if let Err( err) = self._Model.AdvanceCycle()
        {
            self._Upstream.AbortActive( upPrep._PrevState, upPrep._Done);
            self._Downstream.AbortActive( downPrep._PrevState, downPrep._Done);
            return Err( PipelineError::Model( err));
        }

        let     upEv = self._Upstream
            .CommitEdge( upPrep._PrevState, upIn, upPrep._Done, upPrep._PollOk, upEdge)
            .map_err( |( isCtrl, err)| {
                self._Downstream.AbortActive( downPrep._PrevState, downPrep._Done);
                if isCtrl { PipelineError::Controller } else { PipelineError::Upstream( err.expect( "up error")) }
            })?;
        let     downEv = self._Downstream
            .CommitEdge( downPrep._PrevState, downIn, downPrep._Done, downPrep._PollOk, downEdge)
            .map_err( |( isCtrl, err)| {
                self._Upstream.AbortActive( self._Upstream._State, false);
                if isCtrl { PipelineError::Controller } else { PipelineError::Downstream( err.expect( "down error")) }
            })?;

        if upEv == CycleEvent::Published
        {
            if let Err( err) = handoff( &mut self._Upstream._Work, &mut self._Downstream._Work)
            {
                self._Upstream._State = SlotState::Faulted;
                self._Downstream._Work.Discard();
                self._Downstream._State = SlotState::Faulted;
                return Err( PipelineError::Downstream( err));
            }
            self._Downstream._State = SlotState::HandedOff;
        }

        return Ok( PipelineStep { upstream: upEv, downstream: downEv });
    }

    // Reset the working state
    pub fn  Reset( &mut self) -> PipelineResult< PipelineStep, A, B, M>
    {
        return self.Step( PipelineInput { reset: true, ..PipelineInput::default() }, |_, _| Ok(()));
    }

    // Run until
    pub fn  RunUntil(
        &mut self, maxEdges: u32, wallBudget: Duration, cancel: Option< &CancellationToken>,
        mut drive: impl FnMut( u64) -> PipelineInput,
        mut handoff: impl FnMut( &mut A, &mut B) -> Result< (), B::Error>,
        mut stop: impl FnMut( &Self, PipelineStep) -> bool,
    ) -> PipelineResult< CycleReport, A, B, M>
    {
        let     start = Instant::now();
        let     mut edges = 0;
        let     reason = loop
        {
            if cancel.is_some_and( CancellationToken::IsCancelled) { break RunStop::Cancelled; }
            if edges == maxEdges { break RunStop::TickBudget; }
            if start.elapsed() >= wallBudget { break RunStop::WallDeadline; }
            let     next = self._Tick.checked_add( 1).ok_or( PipelineError::Controller)?;
            let     input = drive( next);
            if cancel.is_some_and( CancellationToken::IsCancelled) { break RunStop::Cancelled; }
            if start.elapsed() >= wallBudget { break RunStop::WallDeadline; }
            let     step = self.Step( input, &mut handoff)?;
            edges += 1;
            if stop( self, step) { break RunStop::Condition; }
        };
        return Ok( CycleReport { edges, elapsed: start.elapsed(), stop: reason });
    }
}

// Map ready check
fn  MapReadyCheck< A, B, M>(
    res: Result< SlotState, ControllerStop>,
) -> Result< (), PipelineError< A, B, M>>
{
    return match res
    {
        Ok(_) => Ok(()),
        Err( ControllerStop::BudgetReached) => Err( PipelineError::BudgetReached),
        Err( ControllerStop::InvalidSignals) => Err( PipelineError::Faulted),
    };
}

// Advance tag
fn  AdvanceTag( tag: u32) -> u32
{
    let     next = tag.wrapping_add( 1);
    return if next == K_NO_TAG { 0 } else { next };
}

//-------------------------------------------------------------------------------------------------
