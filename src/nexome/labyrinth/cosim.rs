// cosim.rs ---------------------------------------------------------------------------------------
use crate::rube::controller::K_NO_TAG;
use crate::simulation::{ CycleError, CycleEvent, CycleInput, CycleRunner, IStagedWork, PollStatus };
use crate::flock::CpuOutputPartition;
use crate::heist::{ Atelier, CancellationToken, ChorePlacement };
use crate::labyrinth::affine::{ ForwardIntoPartition, PreparedAffineModel };
use crate::labyrinth::error::{ LabyrinthError, LabyrinthErrorKind };
use crate::labyrinth::gpu::CudaAffineSession;
use crate::silo::{ Arr, Buff };
use crate::swarm::CudaOxideEngine;
use std::sync::mpsc::{ Receiver, RecvTimeoutError, SyncSender, sync_channel };
use std::time::{ Duration, Instant };

//-------------------------------------------------------------------------------------------------

#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum AffineExecution
{
    Cpu,
    HeistCuda,
    RubeCpu,
    RubeCuda,
}

#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub struct AffineCommandId
{
    pub run:      u64,
    pub revision: u64,
    pub step:     u64,
    pub attempt:  u32,
}

pub enum CommandOutcome< T>
{
    Completed( T),
    Cancelled,
    BudgetReached,
    Failed( LabyrinthError),
}

pub struct CommandReport< T>
{
    pub command:            CommandId,
    pub outcome:            CommandOutcome< T>,
    pub accepted_commands:  u32,
    pub device_submissions: u32,
    pub matched_completions: u32,
    pub published_results:  u32,
    pub simulated_ticks:    u32,
    pub elapsed:            Duration,
    pub waveform:           String,
}

pub use AffineExecution as CommandExecution;
pub use AffineCommandId as CommandId;

pub enum AffineOutcome
{
    Completed( Buff< f32>),
    Cancelled,
    BudgetReached,
    Failed( LabyrinthError),
}

pub struct AffineExecutionReport
{
    pub command:             AffineCommandId,
    pub outcome:             AffineOutcome,
    pub accepted_commands:   u32,
    pub device_submissions:  u32,
    pub matched_completions: u32,
    pub published_results:   u32,
    pub simulated_ticks:     u32,
    pub elapsed:             Duration,
    pub waveform:            String,
}

impl From< CommandReport< Buff< f32>>> for AffineExecutionReport
{
    fn  from( report: CommandReport< Buff< f32>>) -> Self
    {
        return Self {
            command:             report.command,
            outcome:             match report.outcome {
                CommandOutcome::Completed( output) => AffineOutcome::Completed( output),
                CommandOutcome::Cancelled => AffineOutcome::Cancelled,
                CommandOutcome::BudgetReached => AffineOutcome::BudgetReached,
                CommandOutcome::Failed( error) => AffineOutcome::Failed( error),
            },
            accepted_commands:   report.accepted_commands,
            device_submissions:  report.device_submissions,
            matched_completions: report.matched_completions,
            published_results:   report.published_results,
            simulated_ticks:     report.simulated_ticks,
            elapsed:             report.elapsed,
            waveform:            report.waveform,
        };
    }
}

//-------------------------------------------------------------------------------------------------

/// Owns the CPU inputs until the bounded command has been handed off to Heist.
pub struct AffineCommand
{
    _Id:      AffineCommandId,
    _Model:   PreparedAffineModel,
    _Inputs:  Buff< f32>,
    _Weights: Buff< f32>,
    _Bias:    Buff< f32>,
}

impl AffineCommand
{
    pub fn  Prepare(
        id: AffineCommandId, model: &PreparedAffineModel,
        inputs: Arr< '_, f32>, weights: Arr< '_, f32>, bias: Arr< '_, f32>,
    ) -> Result< Self, LabyrinthError>
    {
        ValidateCommandId( id)?;
        model.ValidateInputs( inputs)?;
        model.ValidateParameters( weights, bias)?;
        return Ok( Self {
            _Id:      id,
            _Model:   *model,
            _Inputs:  Buff::FromArr( inputs),
            _Weights: Buff::FromArr( weights),
            _Bias:    Buff::FromArr( bias),
        });
    }

    /// Runs a single affine command. The owning Heist job joins before its device workspace returns.
    pub fn  Run(
        self, execution: AffineExecution, maxTicks: u32, wallBudget: Duration, cancel: &CancellationToken,
    ) -> AffineExecutionReport
    {
        return self.RunWith( execution, maxTicks, wallBudget, cancel, move |command, deadline, token| {
            if matches!( execution, AffineExecution::Cpu | AffineExecution::RubeCpu)
            {
                return command.RunCpu();
            }
            return command.RunCuda( deadline, token);
        });
    }

    pub(super) fn  RunWith(
        self, execution: AffineExecution, maxTicks: u32, wallBudget: Duration, cancel: &CancellationToken,
        execute: impl FnOnce( Self, Instant, &CancellationToken) -> DeviceReply< Buff< f32>> + Send + 'static,
    ) -> AffineExecutionReport
    {
        let     id = self._Id;
        return RunCommand( self, id, execution, maxTicks, wallBudget, cancel, execute).into();
    }

    fn  RunCpu( &self) -> DeviceReply< Buff< f32>>
    {
        let     mut output = Buff::FromDispenser( self._Model.OutputDesc().ElementCount(), |_| 0.0);
        let     result = ForwardIntoPartition(
            &self._Model, self._Inputs.Arr(), self._Weights.Arr(), self._Bias.Arr(),
            CpuOutputPartition::New( 0, output.MutArr()), 1,
        );
        return DeviceReply { _Id: self._Id, _Submitted: false, _Result: result.map( |()| output) };
    }

    fn  RunCuda( &self, deadline: Instant, cancel: &CancellationToken) -> DeviceReply< Buff< f32>>
    {
        let     mut submitted = false;
        let     mut work = || -> Result< Buff< f32>, LabyrinthError> {
            let     engine = CudaOxideEngine::New()?;
            let     mut session = CudaAffineSession::Prepare(
                &engine, &self._Model, self._Weights.Arr(), self._Bias.Arr(),
            )?;
            if cancel.IsCancelled() || Instant::now() >= deadline
            {
                return Err( ProtocolError( "Affine request stopped during CUDA preparation"));
            }
            session.Submit( self._Inputs.Arr())?;
            submitted = true;
            while !session.Poll()?
            {
                if cancel.IsCancelled() || Instant::now() >= deadline
                {
                    return Err( ProtocolError( "Affine request stopped with CUDA work pending"));
                }
                std::thread::sleep( Duration::from_millis( 1));
            }
            return Ok( Buff::FromArr( session.TakeOutput()?));
        };
        let     result = work();
        return DeviceReply { _Id: self._Id, _Submitted: submitted, _Result: result };
    }

}

//-------------------------------------------------------------------------------------------------

pub(super) fn ValidateCommandId( id: CommandId) -> Result< (), LabyrinthError>
{
    if id.attempt == K_NO_TAG
    {
        return Err( ProtocolError( "Command attempt collides with the idle controller tag"));
    }
    return Ok(());
}

pub(super) fn RunCommand< C: Send + 'static, T: Send + 'static>(
    command: C, id: CommandId, execution: CommandExecution, maxTicks: u32,
    wallBudget: Duration, cancel: &CancellationToken,
    execute: impl FnOnce( C, Instant, &CancellationToken) -> DeviceReply< T> + Send + 'static,
) -> CommandReport< T>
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
    if cancel.IsCancelled()
    {
        report.outcome = CommandOutcome::Cancelled;
        return report;
    }
    let     Some( deadline) = start.checked_add( wallBudget) else
    {
        report.outcome = CommandOutcome::Failed( ProtocolError( "Command wall budget is out of range"));
        return report;
    };
    if Instant::now() >= deadline
    {
        report.elapsed = start.elapsed();
        return report;
    }
    if execution == CommandExecution::Cpu
    {
        report.accepted_commands = 1;
        AcceptReply( &mut report, execute( command, deadline, cancel), deadline, cancel);
    }
    else
    {
        RunHeist( command, execution, maxTicks, deadline, cancel, &mut report, execute);
    }
    report.elapsed = start.elapsed();
    return report;
}

fn  RunHeist< C: Send + 'static, T: Send + 'static>(
    command: C, execution: CommandExecution, maxTicks: u32, deadline: Instant,
    cancel: &CancellationToken, report: &mut CommandReport< T>,
    execute: impl FnOnce( C, Instant, &CancellationToken) -> DeviceReply< T> + Send + 'static,
)
{
    let     atelier = Atelier::New( 2);
    let     (admit, work) = sync_channel::< C>( 1);
    let     (complete, reply) = sync_channel( 1);
    let     jobCancel = cancel.clone();
    let     id = report.command;
    atelier.MainMaestro().PostWithPlacement( ChorePlacement::Require( 1), move |_| {
        if let Ok( command) = work.recv()
        {
            let     result = if jobCancel.IsCancelled() || Instant::now() >= deadline
            {
                DeviceReply::New( id, false, Err( ProtocolError( "Command stopped before execution")))
            }
            else
            {
                execute( command, deadline, &jobCancel)
            };
            let _ = complete.send( result);
        }
    });

    std::thread::scope( |scope| {
        scope.spawn( || atelier.DoLaunch());
        if execution == CommandExecution::HeistCuda
        {
            if !Stopped( report, deadline, cancel) && Admit( admit, command, report)
            {
                report.accepted_commands = 1;
                if let Some( result) = Receive( &reply, report, deadline, cancel)
                {
                    AcceptReply( report, result, deadline, cancel);
                }
            }
        }
        else
        {
            RunController( command, admit, &reply, maxTicks, deadline, cancel, report);
        }
    });
    if let Ok( completed) = reply.try_recv() && completed._Id == report.command
    {
        report.device_submissions = u32::from( completed._Submitted);
    }
}

//-------------------------------------------------------------------------------------------------

pub(super) struct DeviceReply< T>
{
    _Id:        CommandId,
    _Submitted: bool,
    _Result:    Result< T, LabyrinthError>,
}

impl< T> DeviceReply< T>
{
    pub(super) fn New( id: CommandId, submitted: bool, result: Result< T, LabyrinthError>) -> Self
    {
        return Self { _Id: id, _Submitted: submitted, _Result: result };
    }
}

#[cfg( feature = "tests")]
impl DeviceReply< Buff< f32>>
{
    pub(super) fn  Inject( command: AffineCommand, result: Result< Buff< f32>, LabyrinthError>) -> Self
    {
        return Self { _Id: command._Id, _Submitted: true, _Result: result };
    }
}

fn  ProtocolError( message: &str) -> LabyrinthError
{
    return LabyrinthError::New( LabyrinthErrorKind::BackendExecution, message);
}

fn  Admit< C, T>( admit: SyncSender< C>, command: C, report: &mut CommandReport< T>) -> bool
{
    if admit.send( command).is_err()
    {
        report.outcome = CommandOutcome::Failed( ProtocolError( "Heist command worker disconnected"));
        return false;
    }
    return true;
}

fn  Stopped< T>( report: &mut CommandReport< T>, deadline: Instant, cancel: &CancellationToken) -> bool
{
    if cancel.IsCancelled()
    {
        report.outcome = CommandOutcome::Cancelled;
        return true;
    }
    return Instant::now() >= deadline;
}

fn  Receive< T>(
    reply: &Receiver< DeviceReply< T>>, report: &mut CommandReport< T>, deadline: Instant, cancel: &CancellationToken,
) -> Option< DeviceReply< T>>
{
    while !Stopped( report, deadline, cancel)
    {
        let     remaining = deadline.saturating_duration_since( Instant::now());
        match reply.recv_timeout( remaining.min( Duration::from_millis( 5)))
        {
            Ok( result) => {
                if result._Id == report.command
                {
                    report.device_submissions = u32::from( result._Submitted);
                    report.matched_completions = 1;
                    return Some( result);
                }
            }
            Err( RecvTimeoutError::Timeout) => {}
            Err( RecvTimeoutError::Disconnected) => {
                report.outcome = CommandOutcome::Failed( ProtocolError( "Heist command completion disconnected"));
                return None;
            }
        }
    }
    return None;
}

fn  AcceptReply< T>(
    report: &mut CommandReport< T>, result: DeviceReply< T>, deadline: Instant, cancel: &CancellationToken,
)
{
    if result._Id != report.command || report.published_results != 0 || Stopped( report, deadline, cancel)
    {
        return;
    }
    report.matched_completions = 1;
    report.outcome = match result._Result
    {
        Ok( output) => {
            report.published_results = 1;
            CommandOutcome::Completed( output)
        }
        Err( err) => CommandOutcome::Failed( err),
    };
}

//-------------------------------------------------------------------------------------------------

struct HeistCommandSlot< 'a, C, T>
{
    _Id:          CommandId,
    _Command:     Option< C>,
    _Admit:       Option< SyncSender< C>>,
    _Reply:       &'a Receiver< DeviceReply< T>>,
    _GateStalled: bool,
    _Received:    Option< DeviceReply< T>>,
    _Published:   Option< T>,
    _Submitted:   bool,
}

impl< 'a, C, T> HeistCommandSlot< 'a, C, T>
{
    fn  New( id: CommandId, command: C, admit: SyncSender< C>, reply: &'a Receiver< DeviceReply< T>>) -> Self
    {
        return Self {
            _Id:          id,
            _Command:     Some( command),
            _Admit:       Some( admit),
            _Reply:       reply,
            _GateStalled: true,
            _Received:    None,
            _Published:   None,
            _Submitted:   false,
        };
    }

    fn  WaitForReply(
        &mut self, report: &mut CommandReport< T>, deadline: Instant, cancel: &CancellationToken,
    ) -> bool
    {
        if self._Received.is_some()
        {
            return true;
        }
        if let Some( reply) = Receive( self._Reply, report, deadline, cancel)
        {
            self._Submitted = reply._Submitted;
            self._Received = Some( reply);
            return true;
        }
        return false;
    }
}

impl< C, T> IStagedWork for HeistCommandSlot< '_, C, T>
{
    type Error = LabyrinthError;

    fn  CanSubmit( &self) -> bool
    {
        return !self._GateStalled && self._Command.is_some() && self._Admit.is_some();
    }

    fn  Submit( &mut self) -> Result< (), LabyrinthError>
    {
        let     command = self._Command.take().ok_or_else( || ProtocolError( "Command was already submitted"))?;
        let     admit = self._Admit.take().ok_or_else( || ProtocolError( "Heist command channel already used"))?;
        if admit.send( command).is_err()
        {
            return Err( ProtocolError( "Heist command worker disconnected"));
        }
        return Ok(());
    }

    fn  Poll( &mut self) -> PollStatus< LabyrinthError>
    {
        if self._Received.is_none()
            && let Ok( reply) = self._Reply.try_recv()
            && reply._Id == self._Id
        {
            self._Submitted = reply._Submitted;
            self._Received = Some( reply);
        }
        let     Some( mut reply) = self._Received.take() else
        {
            return PollStatus::Pending;
        };
        if reply._Id != self._Id
        {
            return PollStatus::Pending;
        }
        let     outcome = std::mem::replace(
            &mut reply._Result,
            Err( ProtocolError( "Command reply consumed")),
        );
        return match outcome
        {
            Ok( output) => {
                self._Published = Some( output);
                PollStatus::CompletedOk
            }
            Err( err) => PollStatus::CompletedErr( err),
        };
    }

    fn  Publish( &mut self) -> Result< (), LabyrinthError>
    {
        if self._Published.is_none()
        {
            return Err( ProtocolError( "No completed command output staged for publication"));
        }
        return Ok(());
    }

    fn  Discard( &mut self)
    {
        self._Command = None;
        self._Received = None;
        self._Published = None;
    }
}

fn  RunController< C, T>(
    command: C, admit: SyncSender< C>, reply: &Receiver< DeviceReply< T>>,
    maxTicks: u32, deadline: Instant, cancel: &CancellationToken, report: &mut CommandReport< T>,
)
{
    let     slot = HeistCommandSlot::New( report.command, command, admit, reply);
    let     mut runner = CycleRunner::WithBudget( slot, || {}, maxTicks, true);
    let     _ = runner.SetNextTag( report.command.attempt);

    if let Err( err) = DriveRunner( &mut runner, deadline, cancel, report)
    {
        match err
        {
            CycleError::BudgetReached => {}
            CycleError::Controller | CycleError::Faulted => {
                report.outcome = CommandOutcome::Failed( ProtocolError( "Rube reported an invalid controller signal"));
            }
            CycleError::Work( workErr) => {
                report.outcome = CommandOutcome::Failed( workErr);
            }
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

fn  DriveRunner< C, T>(
    runner: &mut CycleRunner< HeistCommandSlot< '_, C, T>, impl crate::simulation::ICycleModel>,
    deadline: Instant, cancel: &CancellationToken, report: &mut CommandReport< T>,
) -> Result< (), CycleError< LabyrinthError>>
{
    let     tag = report.command.attempt;
    if Stopped( report, deadline, cancel)
    {
        return Ok(());
    }
    // Tick 1: offer command while slot_available stays false (backpressure check).
    runner.Step( CycleInput { offer: true, ..CycleInput::default() })?;
    runner.WorkMut()._GateStalled = false;
    // Tick 2: slot opens and controller accepts the command tag, submitting it to Heist.
    let     acceptEv = runner.Step( CycleInput { offer: true, ..CycleInput::default() })?;
    if acceptEv != CycleEvent::Accepted || runner.ActiveTag() != tag
    {
        report.outcome = CommandOutcome::Failed( ProtocolError( "Rube did not accept the command"));
        return Ok(());
    }
    if Stopped( report, deadline, cancel)
    {
        let _ = runner.Reset();
        return Ok(());
    }
    if !runner.WorkMut().WaitForReply( report, deadline, cancel)
    {
        let _ = runner.Reset();
        return Ok(());
    }
    if Stopped( report, deadline, cancel)
    {
        let _ = runner.Reset();
        return Ok(());
    }
    // Tick 3: present completion (with ok/err status) to Rube controller.
    let     compEv = runner.Step( CycleInput { completion_visible: true, ..CycleInput::default() })?;
    report.matched_completions = runner.CompletedCount();
    // Tick 4: stall result acceptance for 1 edge before asserting result_ready.
    runner.Step( CycleInput::default())?;
    if Stopped( report, deadline, cancel)
    {
        let _ = runner.Reset();
        return Ok(());
    }
    // Tick 5: assert result_ready to transfer result from controller.
    let     xferEv = runner.Step( CycleInput { result_ready: true, ..CycleInput::default() })?;
    match ( compEv, xferEv)
    {
        ( CycleEvent::Completed, CycleEvent::Published) => {
            if !Stopped( report, deadline, cancel)
            {
                report.published_results = 1;
            }
        }
        ( CycleEvent::Failed, CycleEvent::Rejected) => {
            if !Stopped( report, deadline, cancel)
            {
                let     err = runner
                    .TakeLastError()
                    .unwrap_or_else( || ProtocolError( "Command worker reported failure"));
                report.outcome = CommandOutcome::Failed( err);
            }
        }
        _ => {
            report.outcome = CommandOutcome::Failed( ProtocolError( "Rube result identity or status mismatch"));
        }
    }
    return Ok(());
}

//-------------------------------------------------------------------------------------------------
