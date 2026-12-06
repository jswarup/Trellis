// simulation.rs ----------------------------------------------------------------------------------

use std::time::{ Duration, Instant };

use crate::rube::controller::{ CommandController, ControllerDrive, K_NO_TAG };

/// One exclusively owned work slot. Poll observes completion without waiting.
/// Discard releases a completed candidate. Dropping a slot must drain any outstanding work.
pub trait IStagedWork
{
    type Error;

    fn  CanSubmit( &self) -> bool;
    fn  Submit( &mut self) -> Result< (), Self::Error>;
    fn  Poll( &mut self) -> Result< bool, Self::Error>;
    fn  Publish( &mut self) -> Result< (), Self::Error>;
    fn  Discard( &mut self);
}

pub trait ICycleModel
{
    fn  AdvanceCycle( &mut self);
}

impl< F: FnMut()> ICycleModel for F
{
    fn  AdvanceCycle( &mut self) { self(); }
}

#[derive( Clone, Copy, Debug, Default)]
pub struct CycleInput
{
    pub offer:              bool,
    pub completion_visible: bool,
    pub result_ready:       bool,
    pub reset:              bool,
}

#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum CycleEvent { Idle, Accepted, Waiting, Completed, Published, Reset, Drained }

#[derive( Debug, PartialEq, Eq)]
pub enum CycleError< E> { Controller, Work( E), Faulted }

#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunStop { Condition, TickBudget, WallDeadline }

#[derive( Clone, Copy, Debug)]
pub struct CycleReport
{
    pub edges:   u32,
    pub elapsed: Duration,
    pub stop:    RunStop,
}

#[derive( Clone, Copy, PartialEq, Eq)]
enum SlotState { Idle, Pending, Ready, Draining, Faulted }

/// Runs one Rube handshake and one companion model on the same logical edge.
/// A reset retires the current candidate and holds admission closed until the slot drains.
pub struct CycleRunner< W, M>
{
    _Controller: CommandController,
    _Work:       W,
    _Model:      M,
    _State:      SlotState,
    _Tick:       u64,
}

impl< W: IStagedWork, M: ICycleModel> CycleRunner< W, M>
{
    pub fn  New( work: W, model: M) -> Self
    {
        return Self { _Controller: CommandController::Untraced(), _Work: work, _Model: model,
                      _State: SlotState::Idle, _Tick: 0 };
    }

    pub fn  Tick( &self) -> u64 { return self._Tick; }

    pub fn  Work( &self) -> &W { return &self._Work; }

    pub fn  Model( &self) -> &M { return &self._Model; }

    pub fn  ModelMut( &mut self) -> &mut M { return &mut self._Model; }

    pub fn  Step( &mut self, input: CycleInput) -> Result< CycleEvent, CycleError< W::Error>>
    {
        let     state = self._State;
        if state == SlotState::Faulted { return Err( CycleError::Faulted); }
        // A failed poll, controller evaluation or domain operation permanently retires this runner.
        self._State = SlotState::Faulted;
        let     poll = state == SlotState::Draining ||
            (state == SlotState::Pending && input.completion_visible && !input.reset);
        let     done = poll && self._Work.Poll().map_err( CycleError::Work)?;
        let     drive = ControllerDrive {
            command:        if input.offer { 0 } else { K_NO_TAG },
            slot_available: state == SlotState::Idle && self._Work.CanSubmit(),
            completion:     if done && state == SlotState::Pending { 0 } else { K_NO_TAG },
            completion_ok:  true,
            result_ready:   input.result_ready,
            reset:          input.reset,
        };
        let     tick = self._Tick.checked_add( 1).ok_or( CycleError::Controller)?;
        let     edge = self._Controller.Tick( drive).map_err( |_| CycleError::Controller)?;
        self._Tick = tick;
        self._Model.AdvanceCycle();
        let     (next, event) = if state == SlotState::Draining && done
        {
            self._Work.Discard();
            (SlotState::Idle, CycleEvent::Drained)
        }
        else if input.reset
        {
            let next = match state
            {
                SlotState::Pending | SlotState::Draining => SlotState::Draining,
                SlotState::Ready => { self._Work.Discard(); SlotState::Idle }
                _ => SlotState::Idle,
            };
            (next, CycleEvent::Reset)
        }
        else if edge.accepted != K_NO_TAG
        {
            self._Work.Submit().map_err( CycleError::Work)?;
            (SlotState::Pending, CycleEvent::Accepted)
        }
        else if edge.transferred
        {
            self._Work.Publish().map_err( CycleError::Work)?;
            (SlotState::Idle, CycleEvent::Published)
        }
        else if done
        {
            (SlotState::Ready, CycleEvent::Completed)
        }
        else
        {
            (state, if state == SlotState::Idle { CycleEvent::Idle } else { CycleEvent::Waiting })
        };
        self._State = next;
        return Ok( event);
    }

    /// Drive receives the next (one-based) logical edge. The condition sees every completed edge.
    /// Wall time is checked between edges. A budget stop leaves the runner resumable.
    pub fn  RunUntil(
        &mut self, maxEdges: u32, wallBudget: Duration, mut drive: impl FnMut( u64) -> CycleInput,
        mut stop: impl FnMut( &Self, CycleEvent) -> bool,
    ) -> Result< CycleReport, CycleError< W::Error>>
    {
        let     start = Instant::now();
        let     mut edges = 0;
        let     reason = loop
        {
            if edges == maxEdges { break RunStop::TickBudget; }
            if start.elapsed() >= wallBudget { break RunStop::WallDeadline; }
            let     next = self._Tick.checked_add( 1).ok_or( CycleError::Controller)?;
            let     event = self.Step( drive( next))?;
            edges += 1;
            if stop( self, event) { break RunStop::Condition; }
        };
        return Ok( CycleReport { edges, elapsed: start.elapsed(), stop: reason });
    }
}

//-------------------------------------------------------------------------------------------------
