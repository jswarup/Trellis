// simulation.rs ----------------------------------------------------------------------------------

use std::{ convert::Infallible, time::{ Duration, Instant } };

use crate::heist::CancellationToken;
use crate::rube::controller::{ CommandController, ControllerDrive, ControllerStop, K_NO_TAG };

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
/// Discard releases a completed or failed candidate. Dropping a slot abandons unpublished state
/// and drains outstanding work before releasing its storage.
pub trait IStagedWork
{
    type Error;

    fn  CanSubmit( &self) -> bool;
    fn  Submit( &mut self) -> Result< (), Self::Error>;
    fn  Poll( &mut self) -> PollStatus< Self::Error>;
    /// Request early retirement. Poll still reports when the storage is safe to discard.
    fn  CancelPending( &mut self) {}
    fn  Publish( &mut self) -> Result< (), Self::Error>;
    fn  Discard( &mut self);
}

pub trait ICycleModel
{
    type Error;

    fn  AdvanceCycle( &mut self) -> Result< (), Self::Error>;
}

impl< F: FnMut()> ICycleModel for F
{
    type Error = Infallible;

    fn  AdvanceCycle( &mut self) -> Result< (), Infallible>
    {
        self();
        return Ok(());
    }
}

//-------------------------------------------------------------------------------------------------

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
    Pending,
    Ready,
    Draining,
    Faulted,
}

/// Runs one Rube handshake and one companion model on the same logical edge.
/// A reset retires the current candidate and holds admission closed until the slot drains.
pub struct CycleRunner< W: IStagedWork, M>
{
    _Controller:     CommandController,
    _Work:           W,
    _Model:          M,
    _State:          SlotState,
    _Tick:           u64,
    _NextTag:        u32,
    _ActiveTag:      u32,
    _LastError:      Option< W::Error>,
    _AcceptedCount:  u32,
    _CompletedCount: u32,
    _PublishedCount: u32,
    _RejectedCount:  u32,
}

impl< W: IStagedWork, M: ICycleModel> CycleRunner< W, M>
{
    pub fn  New( work: W, model: M) -> Self
    {
        return Self::Build( work, model, CommandController::Untraced());
    }

    pub fn  WithTrace( work: W, model: M) -> Self
    {
        return Self::Build( work, model, CommandController::Traced());
    }

    pub fn  WithBudget( work: W, model: M, maxTicks: u32, trace: bool) -> Self
    {
        return Self::Build( work, model, CommandController::WithBudget( maxTicks, trace));
    }

    fn  Build( work: W, model: M, controller: CommandController) -> Self
    {
        return Self {
            _Controller:     controller,
            _Work:           work,
            _Model:          model,
            _State:          SlotState::Idle,
            _Tick:           0,
            _NextTag:        1,
            _ActiveTag:      K_NO_TAG,
            _LastError:      None,
            _AcceptedCount:  0,
            _CompletedCount: 0,
            _PublishedCount: 0,
            _RejectedCount:  0,
        };
    }

    #[inline]
    pub fn  Tick( &self) -> u64 { return self._Tick; }

    #[inline]
    pub fn  ActiveTag( &self) -> u32 { return self._ActiveTag; }

    #[inline]
    pub fn  NextTag( &self) -> u32 { return self._NextTag; }

    pub fn  SetNextTag( &mut self, tag: u32) -> bool
    {
        if self._Tick != 0 || tag == K_NO_TAG
        {
            return false;
        }
        self._NextTag = tag;
        return true;
    }

    #[inline]
    pub fn  AcceptedCount( &self) -> u32 { return self._AcceptedCount; }

    #[inline]
    pub fn  CompletedCount( &self) -> u32 { return self._CompletedCount; }

    #[inline]
    pub fn  PublishedCount( &self) -> u32 { return self._PublishedCount; }

    #[inline]
    pub fn  RejectedCount( &self) -> u32 { return self._RejectedCount; }

    #[inline]
    pub fn  ControllerTicks( &self) -> u32 { return self._Controller.ElapsedTicks(); }

    #[inline]
    pub fn  Waveform( &self) -> &str { return self._Controller.Waveform(); }

    #[inline]
    pub fn  LastError( &self) -> Option< &W::Error> { return self._LastError.as_ref(); }

    #[inline]
    pub fn  TakeLastError( &mut self) -> Option< W::Error> { return self._LastError.take(); }

    #[inline]
    pub fn  Work( &self) -> &W { return &self._Work; }

    #[inline]
    pub fn  WorkMut( &mut self) -> &mut W { return &mut self._Work; }

    #[inline]
    pub fn  Model( &self) -> &M { return &self._Model; }

    #[inline]
    pub fn  ModelMut( &mut self) -> &mut M { return &mut self._Model; }

    /// Finish the run and return the companion model at its last edge.
    /// Dropping the work slot here may wait for a device submission to drain.
    pub fn  IntoModel( self) -> M { return self._Model; }

    pub fn  IntoParts( self) -> ( W, M, String)
    {
        return ( self._Work, self._Model, self._Controller.IntoWaveform());
    }

    pub fn  Step( &mut self, input: CycleInput) -> Result< CycleEvent, CycleError< W::Error, M::Error>>
    {
        let     state = self._State;
        if state == SlotState::Faulted { return Err( CycleError::Faulted); }
        if !self._Controller.HasBudget() { return Err( CycleError::BudgetReached); }
        let     tick = self._Tick.checked_add( 1).ok_or( CycleError::Controller)?;
        // An error after a component starts advancing retires the runner.
        self._State = SlotState::Faulted;

        let     poll = state == SlotState::Draining
            || ( state == SlotState::Pending && input.completion_visible && !input.reset);
        let     status = if poll { self._Work.Poll() } else { PollStatus::Pending };
        let     ( done, pollOk) = match status
        {
            PollStatus::Pending => ( false, false),
            PollStatus::CompletedOk => ( true, true),
            PollStatus::CompletedErr( err) => {
                if state == SlotState::Pending && !input.reset
                {
                    self._LastError = Some( err);
                }
                ( true, false)
            }
        };

        let     drive = ControllerDrive {
            command:        if input.offer { self._NextTag } else { K_NO_TAG },
            slot_available: state == SlotState::Idle && self._Work.CanSubmit(),
            completion:     if done && state == SlotState::Pending { self._ActiveTag } else { K_NO_TAG },
            completion_ok:  pollOk,
            result_ready:   input.result_ready,
            reset:          input.reset,
        };
        let     edge = self._Controller.Tick( drive).map_err( |stop| match stop {
            ControllerStop::BudgetReached => {
                self._State = state;
                CycleError::BudgetReached
            }
            ControllerStop::InvalidSignals => CycleError::Controller,
        })?;
        self._Tick = tick;
        if let Err( err) = self._Model.AdvanceCycle()
        {
            if done || state == SlotState::Ready { self._Work.Discard(); }
            return Err( CycleError::Model( err));
        }

        let     ( next, event) = if state == SlotState::Draining && done
        {
            self._Work.Discard();
            self._ActiveTag = K_NO_TAG;
            self._LastError = None;
            ( SlotState::Idle, CycleEvent::Drained)
        }
        else if input.reset
        {
            self._LastError = None;
            let     next = match state
            {
                SlotState::Pending => {
                    self._Work.CancelPending();
                    SlotState::Draining
                }
                SlotState::Draining => SlotState::Draining,
                SlotState::Ready => {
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
            if !edge.command_ready || edge.accepted != self._NextTag || state != SlotState::Idle
            {
                return Err( CycleError::Controller);
            }
            self._LastError = None;
            self._ActiveTag = edge.accepted;
            self._NextTag = AdvanceTag( edge.accepted);
            self._AcceptedCount += 1;
            if let Err( err) = self._Work.Submit()
            {
                self._Work.Discard();
                return Err( CycleError::Work( err));
            }
            ( SlotState::Pending, CycleEvent::Accepted)
        }
        else if edge.transferred
        {
            if state != SlotState::Ready || edge.result != self._ActiveTag
            {
                return Err( CycleError::Controller);
            }
            self._ActiveTag = K_NO_TAG;
            if edge.result_ok
            {
                if let Err( err) = self._Work.Publish()
                {
                    self._Work.Discard();
                    return Err( CycleError::Work( err));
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
            ( SlotState::Ready, ev)
        }
        else
        {
            let     ev = if state == SlotState::Idle { CycleEvent::Idle } else { CycleEvent::Waiting };
            ( state, ev)
        };
        self._State = next;
        return Ok( event);
    }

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

fn  AdvanceTag( tag: u32) -> u32
{
    let     next = tag.wrapping_add( 1);
    return if next == K_NO_TAG { 0 } else { next };
}

//-------------------------------------------------------------------------------------------------
