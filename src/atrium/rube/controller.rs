// controller.rs ----------------------------------------------------------------------------------
use crate::rube::coro_kernel::CoroPorts;
use crate::rube::engine::SimEngine;
use crate::rube::layout::Layout;
use crate::rube::port::{ ModuleId, PortDesc, PortId };
use crate::rube::vcd::VcdWriter;
use crate::stalks::Coro;
use crate::silo::Arr;

// Valid/ready command admission, completion matching, and controller edge state.

pub(crate) const K_NO_TAG: u32 = u32::MAX;
const K_IN_CMD_VALID: u32 = 0;
const K_IN_CMD_TAG: u32 = 1;
const K_IN_SLOT_AVAIL: u32 = 2;
const K_IN_DONE_VALID: u32 = 3;
const K_IN_DONE_TAG: u32 = 4;
const K_IN_DONE_OK: u32 = 5;
const K_IN_RESULT_READY: u32 = 6;
const K_IN_RESET: u32 = 7;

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

/// Input record containing command/completion tags, slot/result readiness, and reset.
pub(crate) struct ControllerDrive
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
    // Construct the default ControllerDrive
    fn  default() -> Self
    {
        return Self {
            command: K_NO_TAG, slot_available: false, completion: K_NO_TAG,
            completion_ok: false, result_ready: false, reset: false,
        };
    }
}

/// Output record describing the command-controller transitions observed on one edge.
pub(crate) struct ControllerEdge
{
    pub command_ready: bool,
    pub accepted:      u32,
    pub result:        u32,
    pub result_ok:     bool,
    pub transferred:   bool,
}

#[derive( Debug)]
pub(crate) enum ControllerStop
{
    BudgetReached,
    InvalidSignals,
}

/// Tracks valid/ready command admission and matches completions to the active tag.
pub(crate) struct CommandController
{
    _Engine:       SimEngine,
    _Inputs:       [PortId; 8],
    _Outputs:      [PortId; 6],
    _Writer:       Option< VcdWriter>,
    _Waveform:     String,
    _Remaining:    u32,
    _Bounded:      bool,
    _ElapsedTicks: u32,
}

impl CommandController
{
    // Construct a controller without waveform recording
    pub(crate) fn  Untraced() -> Self
    {
        return Self::Build( 0, false, false);
    }

    // Construct a controller with waveform recording
    pub(crate) fn  Traced() -> Self
    {
        return Self::Build( 0, false, true);
    }

    // Construct with budget
    pub(crate) fn  WithBudget( maxTicks: u32, trace: bool) -> Self
    {
        return Self::Build( maxTicks, true, trace);
    }

    pub(crate) fn  ElapsedTicks( &self) -> u32 { return self._ElapsedTicks; }

    pub(crate) fn  HasBudget( &self) -> bool { return !self._Bounded || self._Remaining != 0; }

    pub(crate) fn  Waveform( &self) -> &str { return &self._Waveform; }

    // Transfer into waveform
    pub(crate) fn  IntoWaveform( self) -> String { return self._Waveform; }

    // Build the completed value
    fn  Build( maxTicks: u32, bounded: bool, trace: bool) -> Self
    {
        let     (layout, inputs, outputs) = ControllerLayout();
        let     engine = SimEngine::Create( &layout);
        let     writer = trace.then( || VcdWriter::New( &layout, &engine));
        let     mut waveform = String::new();
        if let Some( writer) = &writer
        {
            writer.WriteHeader( &layout, &engine, &mut waveform);
        }
        return Self {
            _Engine:       engine,
            _Inputs:       inputs,
            _Outputs:      outputs,
            _Writer:       writer,
            _Waveform:     waveform,
            _Remaining:    maxTicks,
            _Bounded:      bounded,
            _ElapsedTicks: 0,
        };
    }

    /// Advances one modeled sampling edge of the controller.
    pub(crate) fn  Tick( &mut self, drive: ControllerDrive) -> Result< ControllerEdge, ControllerStop>
    {
        if !self.HasBudget()
        {
            return Err( ControllerStop::BudgetReached);
        }
        if self._Bounded
        {
            self._Remaining -= 1;
        }
        self._ElapsedTicks = self._ElapsedTicks.saturating_add( 1);
        let     values = [
            u32::from( drive.command != K_NO_TAG), drive.command, u32::from( drive.slot_available),
            u32::from( drive.completion != K_NO_TAG), drive.completion, u32::from( drive.completion_ok),
            u32::from( drive.result_ready), u32::from( drive.reset),
        ];
        Arr::from( &self._Inputs).USeg().Traverse( |idx| {
            self._Engine.SetU32( self._Inputs[idx as usize], values[idx as usize]);
        });
        self._Engine.StepCycle();
        if let Some( writer) = &mut self._Writer
        {
            writer.DumpCycle( &self._Engine, &mut self._Waveform);
        }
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

//-------------------------------------------------------------------------------------------------
