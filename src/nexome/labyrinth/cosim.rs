// cosim.rs ---------------------------------------------------------------------------------------
use crate::flock::CpuOutputPartition;
use crate::heist::{ Atelier, CancellationToken, ChorePlacement };
use crate::labyrinth::affine::{ ForwardIntoPartition, PreparedAffineModel };
use crate::labyrinth::error::{ LabyrinthError, LabyrinthErrorKind };
use crate::labyrinth::gpu::CudaAffineSession;
use crate::rube::coro_kernel::CoroPorts;
use crate::rube::engine::SimEngine;
use crate::rube::layout::Layout;
use crate::rube::port::{ ModuleId, PortDesc, PortId };
use crate::rube::vcd::VcdWriter;
use crate::silo::{ Arr, Buff };
use crate::stalks::Coro;
use crate::swarm::CudaOxideEngine;
use std::sync::mpsc::{ Receiver, RecvTimeoutError, SyncSender, sync_channel };
use std::time::{ Duration, Instant };

//-------------------------------------------------------------------------------------------------

const K_NO_TAG: u32 = u32::MAX;
const K_IN_CMD_VALID: u32 = 0;
const K_IN_CMD_TAG: u32 = 1;
const K_IN_SLOT_AVAIL: u32 = 2;
const K_IN_DONE_VALID: u32 = 3;
const K_IN_DONE_TAG: u32 = 4;
const K_IN_DONE_OK: u32 = 5;
const K_IN_RESULT_READY: u32 = 6;
const K_IN_RESET: u32 = 7;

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

#[derive( Clone, Copy)]
enum ControllerState
{
    Idle,
    Busy( u32),
    Result( u32, bool),
}

// Build one coroutine cell whose inputs are sampled once per modeled clock edge.
fn  ControllerLayout() -> ( Layout, [PortId; 8], [PortId; 6])
{
    let     mut layout = Layout::New();
    let     controller = layout.AddCoroModule(
        "affine_controller", ModuleId::None(),
        &[PortDesc::Bool( "command_valid"), PortDesc::U32( "command_tag"), PortDesc::Bool( "slot_available"),
          PortDesc::Bool( "done_valid"), PortDesc::U32( "done_tag"), PortDesc::Bool( "done_ok"),
          PortDesc::Bool( "result_ready"), PortDesc::Bool( "reset")],
        &[PortDesc::Bool( "command_ready"), PortDesc::U32( "accepted_tag"), PortDesc::Bool( "result_valid"),
          PortDesc::U32( "result_tag"), PortDesc::Bool( "result_ok"), PortDesc::Bool( "result_transfer")],
        || Coro::New( |yielder, mut input: CoroPorts| {
            let     mut state = ControllerState::Idle;
            loop
            {
                let     reset = input.GetBool( K_IN_RESET);
                let     ready = matches!( state, ControllerState::Idle) && input.GetBool( K_IN_SLOT_AVAIL) && !reset;
                let     command = if ready && input.GetBool( K_IN_CMD_VALID) { input.GetU32( K_IN_CMD_TAG) } else { K_NO_TAG };
                let     (tag, ok) = match state
                {
                    ControllerState::Result( tag, ok) if !reset => (tag, ok),
                    _ => (K_NO_TAG, false),
                };
                let     resultValid = tag != K_NO_TAG;
                let     transfer = resultValid && input.GetBool( K_IN_RESULT_READY);
                state = match state
                {
                    _ if reset || transfer => ControllerState::Idle,
                    ControllerState::Idle if command != K_NO_TAG => ControllerState::Busy( command),
                    ControllerState::Busy( active) if input.GetBool( K_IN_DONE_VALID) && active == input.GetU32( K_IN_DONE_TAG) => {
                        ControllerState::Result( active, input.GetBool( K_IN_DONE_OK))
                    }
                    _ => state,
                };
                input = yielder.Suspend( CoroPorts::FromArr( Arr::from( &[
                    u64::from( ready), u64::from( command), u64::from( resultValid),
                    u64::from( tag), u64::from( ok), u64::from( transfer),
                ])));
            }
        }),
    );
    layout.Freeze();
    let     inputs = core::array::from_fn( |i| layout.InPort( controller, i as u32));
    let     outputs = core::array::from_fn( |i| layout.OutPort( controller, i as u32));
    return (layout, inputs, outputs);
}

pub(super) struct ControllerDrive
{
    pub command:        u32,
    pub slot_available: bool,
    pub completion:     u32,
    pub completion_ok:  bool,
    pub result_ready:   bool,
    pub reset:          bool,
}

impl Default for ControllerDrive
{
    fn  default() -> Self
    {
        return Self {
            command: K_NO_TAG, slot_available: false, completion: K_NO_TAG,
            completion_ok: false, result_ready: false, reset: false,
        };
    }
}

pub(super) struct ControllerEdge
{
    pub command_ready: bool,
    pub accepted:      u32,
    pub result:        u32,
    pub result_ok:     bool,
    pub transferred:   bool,
}

#[derive( Debug)]
pub(super) enum ControllerStop
{
    BudgetReached,
    InvalidSignals,
}

pub(super) struct AffineController
{
    _Engine:    SimEngine,
    _Inputs:    [PortId; 8],
    _Outputs:   [PortId; 6],
    _Writer:    VcdWriter,
    _Waveform:  String,
    _Remaining: u32,
}

impl AffineController
{
    pub(super) fn  New( maxTicks: u32) -> Self
    {
        let     (layout, inputs, outputs) = ControllerLayout();
        let     engine = SimEngine::Create( &layout);
        let     writer = VcdWriter::New( &layout, &engine);
        let     mut waveform = String::new();
        writer.WriteHeader( &layout, &engine, &mut waveform);
        return Self {
            _Engine:    engine, _Inputs: inputs, _Outputs: outputs, _Writer: writer,
            _Waveform:  waveform, _Remaining: maxTicks,
        };
    }

    /// Advances one modeled sampling edge of the controller.
    pub(super) fn  Tick( &mut self, drive: ControllerDrive) -> Result< ControllerEdge, ControllerStop>
    {
        if self._Remaining == 0
        {
            return Err( ControllerStop::BudgetReached);
        }
        self._Remaining -= 1;
        let     values = [
            u32::from( drive.command != K_NO_TAG), drive.command, u32::from( drive.slot_available),
            u32::from( drive.completion != K_NO_TAG), drive.completion, u32::from( drive.completion_ok),
            u32::from( drive.result_ready), u32::from( drive.reset),
        ];
        Arr::from( &self._Inputs).USeg().Traverse( |idx| {
            self._Engine.SetU32( self._Inputs[idx as usize], values[idx as usize]);
        });
        self._Engine.StepCycle();
        self._Writer.DumpCycle( &self._Engine, &mut self._Waveform);
        if !Arr::from( &self._Outputs).USeg().Span( |idx| self._Engine.IsValid( self._Outputs[idx as usize]))
        {
            return Err( ControllerStop::InvalidSignals);
        }
        let     [ready, accepted, valid, result, ok, transfer] = self._Outputs.map( |port| self._Engine.GetU32( port));
        return Ok( ControllerEdge {
            command_ready: ready == 1, accepted, result: if valid == 1 { result } else { K_NO_TAG },
            result_ok: ok == 1, transferred: transfer == 1,
        });
    }
}

fn  RunController< C, T>(
    command: C, admit: SyncSender< C>, reply: &Receiver< DeviceReply< T>>,
    maxTicks: u32, deadline: Instant, cancel: &CancellationToken, report: &mut CommandReport< T>,
)
{
    let     mut controller = AffineController::New( maxTicks);
    if let Err( ControllerStop::InvalidSignals) = DriveController( &mut controller, command, admit, reply, deadline, cancel, report)
    {
        report.outcome = CommandOutcome::Failed( ProtocolError( "Rube reported an invalid controller signal"));
    }
    report.simulated_ticks = maxTicks - controller._Remaining;
    report.waveform = controller._Waveform;
}

fn  DriveController< C, T>(
    controller: &mut AffineController, command: C, admit: SyncSender< C>,
    reply: &Receiver< DeviceReply< T>>, deadline: Instant, cancel: &CancellationToken, report: &mut CommandReport< T>,
) -> Result< (), ControllerStop>
{
    let     tag = report.command.attempt;
    let     blocked = ControllerDrive { command: tag, ..ControllerDrive::default() };
    if Stopped( report, deadline, cancel)
    {
        return Ok(());
    }
    controller.Tick( blocked)?;
    let     offer = ControllerDrive { command: tag, slot_available: true, ..ControllerDrive::default() };
    let     accepted = controller.Tick( offer)?;
    if !accepted.command_ready || accepted.accepted != tag
    {
        report.outcome = CommandOutcome::Failed( ProtocolError( "Rube did not accept the command"));
        return Ok(());
    }
    report.accepted_commands = 1;
    if Stopped( report, deadline, cancel) || !Admit( admit, command, report)
    {
        return Ok(());
    }
    let     Some( completed) = Receive( reply, report, deadline, cancel) else
    {
        let _ = controller.Tick( ControllerDrive { reset: true, ..ControllerDrive::default() });
        return Ok(());
    };
    if Stopped( report, deadline, cancel)
    {
        let _ = controller.Tick( ControllerDrive { reset: true, ..ControllerDrive::default() });
        return Ok(());
    }
    let     ok = completed._Result.is_ok();
    let     done = ControllerDrive { completion: tag, completion_ok: ok, ..ControllerDrive::default() };
    controller.Tick( done)?;
    controller.Tick( ControllerDrive::default())?;
    if Stopped( report, deadline, cancel)
    {
        let _ = controller.Tick( ControllerDrive { reset: true, ..ControllerDrive::default() });
        return Ok(());
    }
    let     result = controller.Tick( ControllerDrive { result_ready: true, ..ControllerDrive::default() })?;
    if result.result == tag && result.result_ok == ok && result.transferred
    {
        AcceptReply( report, completed, deadline, cancel);
    }
    else
    {
        report.outcome = CommandOutcome::Failed( ProtocolError( "Rube result identity or status mismatch"));
    }
    return Ok(());
}

//-------------------------------------------------------------------------------------------------
