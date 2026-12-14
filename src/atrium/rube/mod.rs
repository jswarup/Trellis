//-- mod.rs --------------------------------------------------------------------------------------------------------
#[cfg( feature = "tests")]
pub mod _tests;
pub mod adder;
pub mod aiger;
pub mod circuit_xplr;
pub mod command;
mod controller;
pub mod coro_kernel;
pub mod cycle;
pub mod dadda;
pub mod engine;
mod eval;
pub mod gates;
pub mod latches;
pub mod layout;
pub mod mac;
pub mod module;
pub mod netlist;
pub mod port;
pub mod scene;
pub mod sdc;
pub mod sdc_shard;
pub mod sdf;
pub mod sta;
pub mod trigger;
pub mod vcd;
pub mod vcd_model;
pub mod vcd_stream;
pub mod vcdio;
pub mod verilog;
pub mod verilog_shard;
// Re-exports matching Trellis rube.h
pub use adder::{ Adder, FullAdder, HalfAdder };
pub use aiger::{ Aig, AigBuilder, AigGate, AigLatch, AigSymbol, CecResult, CheckEquivalence, CreateMiter, EvaluateAig, ParseAiger, ParseAigerBinary };
pub use command::{ CommandBudget, CommandDispatch, CommandOutcome, CommandReply, CommandReport, ICommandProtocolError, IsValidCommandTag, RunDispatchedCommand };
pub use circuit_xplr::{ RubeCircuit, RubeModuleXplr };
pub use coro_kernel::{ CORO_MAX_PORTS, CoroCell, CoroInstance, CoroKernelFactory, CoroPorts, CoroWarp };
pub use cycle::{ CycleError, CycleEvent, CycleInput, CycleReport, CycleRunner, ICycleModel, IStagedWork, OrderedHandoffError, OrderedHandoffQueue, PipelineError, PipelineInput, PipelineResult, PipelineRunner, PipelineStep, PollStatus, RunStop };
pub use dadda::DaddaMult4x4;
pub use engine::{ SimEngine, SimEngineMode };
pub use gates::{ AndGate, CreateGate2, NandGate, NorGate, NotGate, OrGate, XnorGate, XorGate };
pub use latches::{ CRSLatch, DLatch, RSLatch };
pub use layout::Layout;
pub use mac::{ FixedPointMacTile, FloatToQ16, K_Q16_SCALE, Q16ToFloat };
pub use module::{ Eval4Result, Eval4State, EvalRaw, FastWarp, KernelKind, KernelOp, Module };
pub use netlist::Netlist;
pub use port::{ IPort, ModuleId, PortDesc, PortDir, PortId, PortType, PortTypeKind };
pub use sdc::{ ClockConstraint, DelayKind, DelayType, PathConstraint, PathKind, PortDelayConstraint, SdcConstraints };
pub use sdc_shard::{ ParseSdc, SdcGrammar, SdcParseCtx, SdcShard };
pub use sdf::{ DelayCorner, DelayTriple, ParseSdf, SdfCell, SdfCheckKind, SdfFile, SdfInterconnect, SdfIoPath, SdfTimingCheck };
pub use sta::{ GateDelayModel, RunSta, RunStaWithSdf, StaEngine, StaPathNode, StaReport, StaTimingPath };
pub use trigger::{ AdvanceFlagsSwar, CURR_I, CURR_MASK, CURR_X, FUTR_I, FUTR_MASK, FUTR_X, PAST_I, PAST_MASK, PAST_X, TriggerId, TriggerWad };
pub use vcd::VcdWriter;
pub use vcd_model::{ VcdDisplayModel, VcdSignal };
pub use vcd_stream::VcdStreamingWriter;
pub use vcdio::{ ParseVcd, SerializeVcd, VcdGrammar, VcdModel, VcdParserCtx, VcdScope, VcdShard, VcdTimeStep, VcdValue, VcdVar };
pub use verilog::{ SanitizeIdentifier, ToVerilog, VerilogExporter };
pub use verilog_shard::{ ParseVerilogNetlist, VerilogBinding, VerilogGrammar, VerilogInstance, VerilogModule, VerilogNetlist, VerilogParseCtx, VerilogPort, VerilogPortDir, VerilogWire };

// Digital circuit construction, simulation, timing, waveform, and cycle-runner exports.

//-------------------------------------------------------------------------------------------------
