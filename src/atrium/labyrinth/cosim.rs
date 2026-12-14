// cosim.rs ---------------------------------------------------------------------------------------
use crate::flock::CpuOutputPartition;
use crate::heist::CancellationToken;
use crate::karst::{ HostResponse, KarstFabric };
use crate::labyrinth::affine::{ ForwardIntoPartition, PreparedAffineModel };
use crate::labyrinth::error::{ LabyrinthError, LabyrinthErrorKind };
use crate::labyrinth::gpu::CudaAffineSession;
use crate::rube::{
    CommandBudget, CommandDispatch, CommandOutcome as RubeCommandOutcome, CommandReply,
    CommandReport as RubeCommandReport, ICommandProtocolError, IStagedWork, IsValidCommandTag,
    PollStatus, RunDispatchedCommand,
};
use crate::silo::{ Arr, Buff };
use crate::swarm::CudaOxideEngine;
use std::time::{ Duration, Instant };

// Tagged affine commands and Karst memory-read work slots for cycle co-simulation.

//-------------------------------------------------------------------------------------------------

/// Offer the word from a host read for one decoder position. The caller owns the outstanding
/// request and routes replies from that host. Drain retired reads before reusing the same address
/// on that host. A mismatched address or busy slot leaves a data reply unconsumed.
pub fn  TrySupplyKarstToken(
    slot: &mut crate::labyrinth::DecoderTokenSlot< '_>, position: u32,
    expectedAddress: u32, response: &HostResponse,
) -> Result< bool, LabyrinthError>
{
    if response._Addr != expectedAddress || position != slot.Session().Position() { return Ok( false); }
    let     token = response.Data().map_err( |fault| ProtocolError( fault.Message()))?;
    return slot.TrySupplyToken( position, token);
}

#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum AffineExecution
{
    Cpu,
    HeistCuda,
    RubeCpu,
    RubeCuda,
}

/// Identity record used to match an affine command with its completion.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub struct AffineCommandId
{
    pub run:      u64,
    pub revision: u64,
    pub step:     u64,
    pub attempt:  u32,
}

pub type CommandOutcome< T> = RubeCommandOutcome< T, LabyrinthError>;
pub type CommandReport< T> = RubeCommandReport< CommandId, T, LabyrinthError>;

pub use AffineExecution as CommandExecution;
pub use AffineCommandId as CommandId;

impl ICommandProtocolError for LabyrinthError
{
    // Construct from protocol
    fn  FromProtocol( message: &str) -> Self
    {
        return ProtocolError( message);
    }
}

pub enum AffineOutcome
{
    Completed( Buff< f32>),
    Cancelled,
    BudgetReached,
    Failed( LabyrinthError),
}

/// Outcome and execution-metric record for one affine command.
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
    // Convert the source value into the destination representation
    fn  from( report: CommandReport< Buff< f32>>) -> Self
    {
        return Self {
            command:             report.command,
            outcome:             match report.outcome {
                RubeCommandOutcome::Completed( output) => AffineOutcome::Completed( output),
                RubeCommandOutcome::Cancelled => AffineOutcome::Cancelled,
                RubeCommandOutcome::BudgetReached => AffineOutcome::BudgetReached,
                RubeCommandOutcome::Failed( error) => AffineOutcome::Failed( error),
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
    // Prepare resources for the next rendering pass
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

    // Run using the supplied execution resources
    pub(super) fn  RunWith(
        self, execution: AffineExecution, maxTicks: u32, wallBudget: Duration, cancel: &CancellationToken,
        execute: impl FnOnce( Self, Instant, &CancellationToken) -> DeviceReply< Buff< f32>> + Send + 'static,
    ) -> AffineExecutionReport
    {
        let     id = self._Id;
        return RunCommand( self, id, execution, maxTicks, wallBudget, cancel, execute).into();
    }

    // Run CPU
    fn  RunCpu( &self) -> DeviceReply< Buff< f32>>
    {
        let     mut output = Buff::FromDispenser( self._Model.OutputDesc().ElementCount(), |_| 0.0);
        let     result = ForwardIntoPartition(
            &self._Model, self._Inputs.Arr(), self._Weights.Arr(), self._Bias.Arr(),
            CpuOutputPartition::New( 0, output.MutArr()), 1,
        );
        return DeviceReply::New( self._Id, false, result.map( |()| output));
    }

    // Run CUDA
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
        return DeviceReply::New( self._Id, submitted, result);
    }

}

//-------------------------------------------------------------------------------------------------

// Validate command id
pub(super) fn ValidateCommandId( id: CommandId) -> Result< (), LabyrinthError>
{
    if !IsValidCommandTag( id.attempt)
    {
        return Err( ProtocolError( "Command attempt collides with the idle controller tag"));
    }
    return Ok(());
}

// Run command
pub(super) fn RunCommand< C: Send + 'static, T: Send + 'static>(
    command: C, id: CommandId, execution: CommandExecution, maxTicks: u32,
    wallBudget: Duration, cancel: &CancellationToken,
    execute: impl FnOnce( C, Instant, &CancellationToken) -> DeviceReply< T> + Send + 'static,
) -> CommandReport< T>
{
    let     dispatch = match execution
    {
        CommandExecution::Cpu => CommandDispatch::Direct,
        CommandExecution::HeistCuda => CommandDispatch::HeistWorker,
        CommandExecution::RubeCpu | CommandExecution::RubeCuda => CommandDispatch::RubeCycle,
    };
    return RunDispatchedCommand(
        command,
        id,
        id.attempt,
        dispatch,
        CommandBudget { max_ticks: maxTicks, wall_budget: wallBudget },
        cancel,
        move |cmd, deadline, tok| execute( cmd, deadline, tok)._Inner,
    );
}

//-------------------------------------------------------------------------------------------------

/// Staged device completion retained until its matching command can consume it.
pub(super) struct DeviceReply< T>
{
    _Inner: CommandReply< T, LabyrinthError>,
}

impl< T> DeviceReply< T>
{
    // Construct DeviceReply
    pub(super) fn New( id: CommandId, submitted: bool, result: Result< T, LabyrinthError>) -> Self
    {
        return Self { _Inner: CommandReply::New( id.attempt, submitted, result) };
    }
}

#[cfg( feature = "tests")]
impl DeviceReply< Buff< f32>>
{
    // Inject the prepared transaction into the fabric
    pub(super) fn  Inject( command: AffineCommand, result: Result< Buff< f32>, LabyrinthError>) -> Self
    {
        return Self::New( command._Id, true, result);
    }
}

// Protocol error
fn  ProtocolError( message: &str) -> LabyrinthError
{
    return LabyrinthError::New( LabyrinthErrorKind::BackendExecution, message);
}

//-------------------------------------------------------------------------------------------------

#[derive( Clone, Copy, PartialEq, Eq)]
enum KarstReadState
{
    Idle( u32),
    Pending( u32, u32, bool),
    Drained( u32),
    Ready( u32, u32),
}

/// Issues ordered host reads against a `KarstFabric` and advances one fabric cycle per poll.
/// Only `Publish` advances the read cursor and exposes `(position, token)` to a downstream slot.
pub struct KarstReadSlot< 'a>
{
    _Fabric:    &'a mut KarstFabric,
    _HostId:    u32,
    _BasePos:   u32,
    _Addresses: Buff< u32>,
    _State:     KarstReadState,
    _Published: Option< ( u32, u32)>,
}

impl< 'a> KarstReadSlot< 'a>
{
    // Construct KarstReadSlot
    pub fn  New( fabric: &'a mut KarstFabric, hostId: u32, basePos: u32, addresses: Arr< '_, u32>) -> Self
    {
        return Self {
            _Fabric:    fabric,
            _HostId:    hostId,
            _BasePos:   basePos,
            _Addresses: Buff::FromArr( addresses),
            _State:     KarstReadState::Idle( 0),
            _Published: None,
        };
    }

    pub fn  Fabric( &self) -> &KarstFabric { return self._Fabric; }

    pub fn  FabricMut( &mut self) -> &mut KarstFabric { return self._Fabric; }

    pub fn  Cursor( &self) -> u32
    {
        return match self._State
        {
            KarstReadState::Idle( c)
            | KarstReadState::Pending( c, _, _)
            | KarstReadState::Drained( c)
            | KarstReadState::Ready( c, _) => c,
        };
    }

    // Take published
    pub fn  TakePublished( &mut self) -> Option< ( u32, u32)> { return self._Published.take(); }

    /// Realigns an idle read slot cursor to match the downstream session's accepted position.
    pub fn  SeekCursor( &mut self, cursor: u32) -> bool
    {
        if !matches!( self._State, KarstReadState::Idle(_) | KarstReadState::Drained(_))
        {
            return false;
        }
        self._Published = None;
        self._State = KarstReadState::Idle( cursor);
        return true;
    }
}

impl IStagedWork for KarstReadSlot< '_>
{
    type Error = LabyrinthError;

    fn  CanSubmit( &self) -> bool
    {
        return self._Published.is_none()
            && matches!( self._State, KarstReadState::Idle( c) if c < self._Addresses.Len());
    }

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), LabyrinthError>
    {
        let     KarstReadState::Idle( cursor) = self._State else
        {
            return Err( ProtocolError( "Karst read slot is not idle"));
        };
        if cursor >= self._Addresses.Len() || self._Published.is_some()
        {
            return Err( ProtocolError( "Karst read slot has no address available"));
        }
        let     addr = self._Addresses[cursor];
        self._Fabric.try_post_host_read( self._HostId, addr).map_err( ProtocolError)?;
        self._State = KarstReadState::Pending( cursor, addr, false);
        return Ok(());
    }

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< LabyrinthError>
    {
        let     ( cursor, addr, retired) = match self._State
        {
            KarstReadState::Ready(_, _) => return PollStatus::CompletedOk,
            KarstReadState::Pending( c, a, r) => ( c, a, r),
            KarstReadState::Drained(_) | KarstReadState::Idle(_) => {
                return PollStatus::CompletedErr( ProtocolError( "No Karst read is pending"));
            }
        };

        self._Fabric.Advance( 1);
        let     mut response = HostResponse::default();
        while self._Fabric.PopHostResponse( self._HostId, &mut response)
        {
            if response._Addr != addr
            {
                continue;
            }
            if retired
            {
                self._State = KarstReadState::Drained( cursor);
                return PollStatus::CompletedErr( ProtocolError( "Karst read retired by reset"));
            }
            return match response.Data()
            {
                Ok( token) => {
                    self._State = KarstReadState::Ready( cursor, token);
                    PollStatus::CompletedOk
                }
                Err( fault) => {
                    self._State = KarstReadState::Drained( cursor);
                    PollStatus::CompletedErr( ProtocolError( fault.Message()))
                }
            };
        }
        return PollStatus::Pending;
    }

    // Request cancellation of pending work
    fn  CancelPending( &mut self)
    {
        match self._State
        {
            KarstReadState::Pending( c, a, _) => self._State = KarstReadState::Pending( c, a, true),
            KarstReadState::Ready( c, _) => self._State = KarstReadState::Drained( c),
            _ => {}
        }
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), LabyrinthError>
    {
        let     KarstReadState::Ready( cursor, token) = self._State else
        {
            return Err( ProtocolError( "No completed Karst read staged for publication"));
        };
        let     pos = self._BasePos.checked_add( cursor).ok_or_else( || {
            LabyrinthError::New( LabyrinthErrorKind::ShapeOverflow, "Karst read position overflow")
        })?;
        self._Published = Some( ( pos, token));
        self._State = KarstReadState::Idle( cursor + 1);
        return Ok(());
    }

    // Discard the staged result
    fn  Discard( &mut self)
    {
        self._Published = None;
        let     cursor = self.Cursor();
        self._State = KarstReadState::Idle( cursor);
    }
}

//-------------------------------------------------------------------------------------------------
