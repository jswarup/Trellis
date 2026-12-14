// command.rs -------------------------------------------------------------------------------------
//! Bounded Heist-worker + Rube `CycleRunner` one-shot command harness shared across domains.

use crate::heist::{ Atelier, CancellationToken, ChorePlacement };
use super::controller::K_NO_TAG;
use super::cycle::{ CycleError, CycleEvent, CycleInput, CycleRunner, IStagedWork, PollStatus };
use std::sync::mpsc::{ Receiver, RecvTimeoutError, SyncSender, TryRecvError, sync_channel };
use std::time::{ Duration, Instant };

// Bounded tagged command execution through direct, Heist-worker, or cycle-driven dispatch.

//-------------------------------------------------------------------------------------------------

#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandDispatch
{
    Direct,
    HeistWorker,
    RubeCycle,
}

/// Limit record bounding command execution by simulated ticks and elapsed wall time.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandBudget
{
    pub max_ticks:   u32,
    pub wall_budget: Duration,
}

#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandOutcome< T, E>
{
    Completed( T),
    Cancelled,
    BudgetReached,
    Failed( E),
}

/// Command outcome record with admission, submission, completion, publication, and timing metrics.
pub struct CommandReport< Id, T, E>
{
    pub command:             Id,
    pub outcome:             CommandOutcome< T, E>,
    pub accepted_commands:   u32,
    pub device_submissions:  u32,
    pub matched_completions: u32,
    pub published_results:   u32,
    pub simulated_ticks:     u32,
    pub elapsed:             Duration,
    pub waveform:            String,
}

/// Tagged completion record identifying whether device submission occurred and its result.
pub struct CommandReply< T, E>
{
    pub tag:       u32,
    pub submitted: bool,
    pub result:    Result< T, E>,
}

impl< T, E> CommandReply< T, E>
{
    // Construct CommandReply
    pub fn  New( tag: u32, submitted: bool, result: Result< T, E>) -> Self
    {
        return Self { tag, submitted, result };
    }
}

/// Constructs a domain error when command dispatch detects a protocol violation.
pub trait ICommandProtocolError
{
    // Construct from protocol
    fn  FromProtocol( message: &str) -> Self;
}

/// Returns true when a command tag is valid for `rube` controller dispatch (not reserved idle).
#[inline]
pub const fn IsValidCommandTag( tag: u32) -> bool
{
    return tag != K_NO_TAG;
}

//-------------------------------------------------------------------------------------------------

/// Borrowed cancellation token and deadline shared by one bounded command run.
#[derive( Clone, Copy)]
struct RunWindow< 'a>
{
    deadline: Instant,
    cancel:   &'a CancellationToken,
}

// Run dispatched command
pub fn  RunDispatchedCommand< Id, C, T, E>(
    command: C,
    id: Id,
    tag: u32,
    dispatch: CommandDispatch,
    budget: CommandBudget,
    cancel: &CancellationToken,
    execute: impl FnOnce( C, Instant, &CancellationToken) -> CommandReply< T, E> + Send + 'static,
) -> CommandReport< Id, T, E>
where
    Id: Copy,
    C: Send + 'static,
    T: Send + 'static,
    E: ICommandProtocolError + Send + 'static,
{
    let     start = Instant::now();
    let     mut report = CommandReport {
        command:             id,
        outcome:             CommandOutcome::BudgetReached,
        accepted_commands:   0,
        device_submissions:  0,
        matched_completions: 0,
        published_results:   0,
        simulated_ticks:     0,
        elapsed:             Duration::ZERO,
        waveform:            String::new(),
    };
    if !IsValidCommandTag( tag)
    {
        report.outcome = CommandOutcome::Failed( E::FromProtocol(
            "Command attempt collides with the idle controller tag",
        ));
        return report;
    }
    if cancel.IsCancelled()
    {
        report.outcome = CommandOutcome::Cancelled;
        return report;
    }
    let     Some( deadline) = start.checked_add( budget.wall_budget) else
    {
        report.outcome = CommandOutcome::Failed( E::FromProtocol(
            "Command wall budget is out of range",
        ));
        return report;
    };
    if Instant::now() >= deadline
    {
        report.elapsed = start.elapsed();
        return report;
    }
    if dispatch == CommandDispatch::Direct
    {
        report.accepted_commands = 1;
        AcceptReply( &mut report, tag, execute( command, deadline, cancel), deadline, cancel);
    }
    else
    {
        RunHeist( command, tag, dispatch, budget.max_ticks, RunWindow { deadline, cancel }, &mut report, execute);
    }
    report.elapsed = start.elapsed();
    return report;
}

// Run heist
fn  RunHeist< Id, C, T, E>(
    command: C,
    tag: u32,
    dispatch: CommandDispatch,
    maxTicks: u32,
    window: RunWindow< '_>,
    report: &mut CommandReport< Id, T, E>,
    execute: impl FnOnce( C, Instant, &CancellationToken) -> CommandReply< T, E> + Send + 'static,
)
where
    C: Send + 'static,
    T: Send + 'static,
    E: ICommandProtocolError + Send + 'static,
{
    let     atelier = Atelier::New( 2);
    let     ( admit, work) = sync_channel::< C>( 1);
    let     ( complete, reply) = sync_channel( 1);
    let     jobCancel = window.cancel.clone();
    let     deadline = window.deadline;
    atelier.MainMaestro().PostWithPlacement( ChorePlacement::Require( 1), move |_| {
        if let Ok( cmd) = work.recv()
        {
            let     result = if jobCancel.IsCancelled() || Instant::now() >= deadline
            {
                CommandReply::New( tag, false, Err( E::FromProtocol( "Command stopped before execution")))
            }
            else
            {
                execute( cmd, deadline, &jobCancel)
            };
            let _ = complete.send( result);
        }
    });

    std::thread::scope( |scope| {
        scope.spawn( || atelier.DoLaunch());
        if dispatch == CommandDispatch::HeistWorker
        {
            if !Stopped( report, deadline, window.cancel) && Admit( admit, command, report)
            {
                report.accepted_commands = 1;
                if let Some( result) = Receive( &reply, tag, report, deadline, window.cancel)
                {
                    AcceptReply( report, tag, result, deadline, window.cancel);
                }
            }
        }
        else
        {
            let     slot = HeistCommandSlot::New( tag, command, admit, &reply);
            RunController( slot, tag, maxTicks, window, report);
        }
    });
    if let Ok( completed) = reply.try_recv() && completed.tag == tag
    {
        report.device_submissions = u32::from( completed.submitted);
    }
}

// Admit the command to the worker
fn  Admit< Id, C, T, E: ICommandProtocolError>(
    admit: SyncSender< C>, command: C, report: &mut CommandReport< Id, T, E>,
) -> bool
{
    if admit.send( command).is_err()
    {
        report.outcome = CommandOutcome::Failed( E::FromProtocol( "Heist command worker disconnected"));
        return false;
    }
    return true;
}

// Check cancellation and deadline status
fn  Stopped< Id, T, E>(
    report: &mut CommandReport< Id, T, E>, deadline: Instant, cancel: &CancellationToken,
) -> bool
{
    if cancel.IsCancelled()
    {
        report.outcome = CommandOutcome::Cancelled;
        return true;
    }
    return Instant::now() >= deadline;
}

// Receive the matching worker completion
fn  Receive< Id, T, E: ICommandProtocolError>(
    reply: &Receiver< CommandReply< T, E>>, tag: u32, report: &mut CommandReport< Id, T, E>,
    deadline: Instant, cancel: &CancellationToken,
) -> Option< CommandReply< T, E>>
{
    while !Stopped( report, deadline, cancel)
    {
        let     remaining = deadline.saturating_duration_since( Instant::now());
        match reply.recv_timeout( remaining.min( Duration::from_millis( 5)))
        {
            Ok( result) => {
                if result.tag == tag
                {
                    report.device_submissions = u32::from( result.submitted);
                    report.matched_completions = 1;
                    return Some( result);
                }
            }
            Err( RecvTimeoutError::Timeout) => {}
            Err( RecvTimeoutError::Disconnected) => {
                report.outcome = CommandOutcome::Failed( E::FromProtocol(
                    "Heist command completion disconnected",
                ));
                return None;
            }
        }
    }
    return None;
}

// Accept reply
fn  AcceptReply< Id, T, E>(
    report: &mut CommandReport< Id, T, E>, tag: u32, result: CommandReply< T, E>,
    deadline: Instant, cancel: &CancellationToken,
)
{
    if result.tag != tag || report.published_results != 0 || Stopped( report, deadline, cancel)
    {
        return;
    }
    report.matched_completions = 1;
    report.outcome = match result.result
    {
        Ok( output) => {
            report.published_results = 1;
            CommandOutcome::Completed( output)
        }
        Err( err) => CommandOutcome::Failed( err),
    };
}

//-------------------------------------------------------------------------------------------------

/// Owns command admission and candidate results while borrowing the worker's reply receiver.
struct HeistCommandSlot< 'a, C, T, E>
{
    _Tag:         u32,
    _Command:     Option< C>,
    _Admit:       Option< SyncSender< C>>,
    _Reply:       &'a Receiver< CommandReply< T, E>>,
    _GateStalled: bool,
    _Received:    Option< CommandReply< T, E>>,
    _Candidate:   Option< T>,
    _Published:   Option< T>,
    _Submitted:   bool,
}

impl< 'a, C, T, E: ICommandProtocolError> HeistCommandSlot< 'a, C, T, E>
{
    // Construct HeistCommandSlot
    fn  New(
        tag: u32, command: C, admit: SyncSender< C>, reply: &'a Receiver< CommandReply< T, E>>,
    ) -> Self
    {
        return Self {
            _Tag:         tag,
            _Command:     Some( command),
            _Admit:       Some( admit),
            _Reply:       reply,
            _GateStalled: true,
            _Received:    None,
            _Candidate:   None,
            _Published:   None,
            _Submitted:   false,
        };
    }

    // Wait for reply
    fn  WaitForReply< Id>(
        &mut self, report: &mut CommandReport< Id, T, E>, deadline: Instant, cancel: &CancellationToken,
    ) -> bool
    {
        if self._Received.is_some()
        {
            return true;
        }
        if let Some( reply) = Receive( self._Reply, self._Tag, report, deadline, cancel)
        {
            self._Submitted = reply.submitted;
            self._Received = Some( reply);
            return true;
        }
        return false;
    }
}

impl< C, T, E: ICommandProtocolError> IStagedWork for HeistCommandSlot< '_, C, T, E>
{
    type Error = E;

    fn  CanSubmit( &self) -> bool
    {
        return !self._GateStalled && self._Command.is_some() && self._Admit.is_some();
    }

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), E>
    {
        let     command = self._Command.take().ok_or_else( || E::FromProtocol( "Command was already submitted"))?;
        let     admit = self._Admit.take().ok_or_else( || E::FromProtocol( "Heist command channel already used"))?;
        if admit.send( command).is_err()
        {
            return Err( E::FromProtocol( "Heist command worker disconnected"));
        }
        return Ok( ());
    }

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< E>
    {
        let     reply = if let Some( reply) = self._Received.take()
        {
            reply
        }
        else
        {
            match self._Reply.try_recv()
            {
                Ok( reply) if reply.tag == self._Tag => reply,
                Ok( _) | Err( TryRecvError::Empty) => return PollStatus::Pending,
                Err( TryRecvError::Disconnected) => {
                    return PollStatus::CompletedErr( E::FromProtocol(
                        "Heist command completion disconnected",
                    ));
                }
            }
        };
        self._Submitted = reply.submitted;
        return match reply.result
        {
            Ok( output) => {
                self._Candidate = Some( output);
                PollStatus::CompletedOk
            }
            Err( err) => PollStatus::CompletedErr( err),
        };
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), E>
    {
        self._Published = Some( self._Candidate.take()
            .ok_or_else( || E::FromProtocol( "No completed command output staged for publication"))?);
        return Ok( ());
    }

    // Discard the staged result
    fn  Discard( &mut self)
    {
        self._Command = None;
        self._Received = None;
        self._Candidate = None;
    }
}

// Run controller
fn  RunController< Id, C, T, E: ICommandProtocolError>(
    slot: HeistCommandSlot< '_, C, T, E>,
    tag: u32,
    maxTicks: u32,
    window: RunWindow< '_>,
    report: &mut CommandReport< Id, T, E>,
)
{
    let     mut runner = CycleRunner::WithBudget( slot, || {}, maxTicks, true);
    let     _ = runner.SetNextTag( tag);

    if let Err( err) = DriveRunner( &mut runner, tag, window.deadline, window.cancel, report)
    {
        match err
        {
            CycleError::BudgetReached => {}
            CycleError::Controller | CycleError::Faulted => {
                report.outcome = CommandOutcome::Failed( E::FromProtocol(
                    "Rube reported an invalid controller signal",
                ));
            }
            CycleError::Work( workErr) => {
                report.outcome = CommandOutcome::Failed( workErr);
            }
            CycleError::Model( never) => match never {},
        }
    }

    report.accepted_commands = runner.AcceptedCount();
    report.simulated_ticks = runner.ControllerTicks();
    let     ( mut work, _, waveform) = runner.IntoParts();
    report.device_submissions = u32::from( work._Submitted);
    if report.published_results != 0 && let Some( output) = work._Published.take()
    {
        report.outcome = CommandOutcome::Completed( output);
    }
    report.waveform = waveform;
}

// Drive runner
fn  DriveRunner< Id, C, T, E: ICommandProtocolError>(
    runner: &mut CycleRunner< HeistCommandSlot< '_, C, T, E>, impl FnMut()>,
    tag: u32,
    deadline: Instant,
    cancel: &CancellationToken,
    report: &mut CommandReport< Id, T, E>,
) -> Result< (), CycleError< E>>
{
    if Stopped( report, deadline, cancel)
    {
        return Ok( ());
    }
    // Tick 1: offer command while slot_available stays false (backpressure check).
    runner.Step( CycleInput { offer: true, ..CycleInput::default() })?;
    runner.WorkMut()._GateStalled = false;
    // Tick 2: slot opens and controller accepts the command tag, submitting it to Heist.
    let     acceptEv = runner.Step( CycleInput { offer: true, ..CycleInput::default() })?;
    if acceptEv != CycleEvent::Accepted || runner.ActiveTag() != tag
    {
        report.outcome = CommandOutcome::Failed( E::FromProtocol( "Rube did not accept the command"));
        return Ok( ());
    }
    if Stopped( report, deadline, cancel)
    {
        let _ = runner.Reset();
        return Ok( ());
    }
    if !runner.WorkMut().WaitForReply( report, deadline, cancel)
    {
        let _ = runner.Reset();
        return Ok( ());
    }
    if Stopped( report, deadline, cancel)
    {
        let _ = runner.Reset();
        return Ok( ());
    }
    // Tick 3: present completion (with ok/err status) to Rube controller.
    let     compEv = runner.Step( CycleInput { completion_visible: true, ..CycleInput::default() })?;
    report.matched_completions = runner.CompletedCount();
    // Tick 4: stall result acceptance for 1 edge before asserting result_ready.
    runner.Step( CycleInput::default())?;
    if Stopped( report, deadline, cancel)
    {
        let _ = runner.Reset();
        return Ok( ());
    }
    // Tick 5: assert result_ready to transfer result from controller.
    let     xferEv = runner.Step( CycleInput { result_ready: true, ..CycleInput::default() })?;
    match ( compEv, xferEv)
    {
        ( CycleEvent::Completed, CycleEvent::Published) => {
            report.published_results = 1;
        }
        ( CycleEvent::Failed, CycleEvent::Rejected) => {
            let     err = runner
                .TakeLastError()
                .unwrap_or_else( || E::FromProtocol( "Command worker reported failure"));
            report.outcome = CommandOutcome::Failed( err);
        }
        _ => {
            report.outcome = CommandOutcome::Failed( E::FromProtocol(
                "Rube result identity or status mismatch",
            ));
        }
    }
    return Ok( ());
}

//-------------------------------------------------------------------------------------------------
