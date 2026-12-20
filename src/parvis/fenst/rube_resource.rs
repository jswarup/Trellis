// rube_resource.rs -------------------------------------------------------------------------------
//! Typed schematic and recorded simulation for the built-in Dadda example.

#[cfg(feature = "desktop")]
use crate::karst::KarstFabric;
#[cfg(feature = "desktop")]
use crate::rube::{Adder, FullAdder};
use crate::rube::{DaddaMult4x4, Layout, ModuleId, PortDesc, SimEngine, VcdWriter};
use crate::rube::circuit_xplr::RubeCircuit;
#[cfg(feature = "desktop")]
use crate::silo::IArr;
use crate::silo::{Arr, Buff, Stash, USeg};

// Typed Dadda example schematics and recorded signal timelines.

//-------------------------------------------------------------------------------------------------

pub const DADDA_EXAMPLE_URI: &str = "example://Rube/DaddaMultiplier4x4";
pub const FULL_ADDER_EXAMPLE_URI: &str = "example://Rube/FullAdderExample";
pub const ADDER8_EXAMPLE_URI: &str = "example://Rube/Adder8Example";
pub const KARST_SYSTEM_EXAMPLE_URI: &str = "example://Karst/System";
pub const LABYRINTH_AFFINE_EXAMPLE_URI: &str = "example://Labyrinth/AffineRubeReplayAndPublicationBudget";
pub const DADDA_STIMULUS: [(u8, u8); 4] = [(0, 0), (3, 5), (7, 9), (15, 15)];
pub(crate) const DADDA_SETTLE_CYCLES: u32 = 20;

#[cfg(feature = "desktop")]
pub(crate) fn IsRubeExampleUri(uri: &str) -> bool
{
    return matches!(uri, DADDA_EXAMPLE_URI | FULL_ADDER_EXAMPLE_URI | ADDER8_EXAMPLE_URI | KARST_SYSTEM_EXAMPLE_URI);
}

// Open labyrinth affine schematic
pub fn OpenLabyrinthAffineSchematic() -> RubeCircuit
{
    let mut layout = Layout::New();
    let id = layout.AddModuleWithType(
        "affine_controller",
        "AffineController",
        ModuleId::None(),
        &[
            PortDesc::Bool("command_valid"),
            PortDesc::U32("command_tag"),
            PortDesc::Bool("slot_available"),
            PortDesc::Bool("done_valid"),
            PortDesc::U32("done_tag"),
            PortDesc::Bool("done_ok"),
            PortDesc::Bool("result_ready"),
            PortDesc::Bool("reset"),
        ],
        &[
            PortDesc::Bool("command_ready"),
            PortDesc::U32("accepted_tag"),
            PortDesc::Bool("result_valid"),
            PortDesc::U32("result_tag"),
            PortDesc::Bool("result_ok"),
            PortDesc::Bool("result_transfer"),
            PortDesc::Bool("state_idle"),
            PortDesc::Bool("state_busy"),
            PortDesc::Bool("state_result"),
        ],
        crate::rube::module::KernelKind::None,
    );
    let acceptGate = crate::rube::AndGate::WithParent(&mut layout, "affine_controller.AcceptGate", id);
    let doneGate = crate::rube::AndGate::WithParent(&mut layout, "affine_controller.DoneGate", id);
    let xferGate = crate::rube::AndGate::WithParent(&mut layout, "affine_controller.TransferGate", id);
    let idleInv = crate::rube::NotGate::WithParent(&mut layout, "affine_controller.IdleNotBusy", id);
    let busyGate = crate::rube::AndGate::WithParent(&mut layout, "affine_controller.BusyStage", id);
    let doneInv = crate::rube::NotGate::WithParent(&mut layout, "affine_controller.NotDone", id);
    layout.Connect(layout.InPort(id, 0), acceptGate.In1());
    layout.Connect(layout.InPort(id, 2), acceptGate.In2());
    layout.Connect(acceptGate.Out(), layout.OutPort(id, 0));
    layout.Connect(layout.InPort(id, 3), doneGate.In1());
    layout.Connect(layout.InPort(id, 5), doneGate.In2());
    layout.Connect(doneGate.Out(), layout.OutPort(id, 2));
    layout.Connect(doneGate.Out(), xferGate.In1());
    layout.Connect(layout.InPort(id, 6), xferGate.In2());
    layout.Connect(xferGate.Out(), layout.OutPort(id, 5));
    layout.Connect(layout.InPort(id, 3), doneInv.In());
    layout.Connect(acceptGate.Out(), busyGate.In1());
    layout.Connect(doneInv.Out(), busyGate.In2());
    layout.Connect(busyGate.Out(), layout.OutPort(id, 7));
    layout.Connect(busyGate.Out(), idleInv.In());
    layout.Connect(idleInv.Out(), layout.OutPort(id, 6));
    layout.Connect(doneGate.Out(), layout.OutPort(id, 8));
    layout.SealModule(id);
    layout.Freeze();
    return layout.IntoCircuitWithPath(id, LABYRINTH_AFFINE_EXAMPLE_URI);
}

#[derive(Clone, Debug)]
pub enum DaddaRunError
{
    Cancelled,
    Failed(String),
}

/// Signal-value snapshot for one recorded Dadda multiplier step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DaddaSample
{
    pub a:       u8,
    pub b:       u8,
    pub product: u8,
    pub cycle:   u64,
}

/// Owned recorded signal timeline for the built-in Dadda example.
pub(crate) struct DaddaTrace
{
    pub vcd:     String,
    #[allow(dead_code)]
    pub samples: Buff<DaddaSample>,
}

/// Recorded circuit result containing VCD text, input vectors, and Dadda samples.
#[cfg(feature = "desktop")]
pub(crate) struct RubeTrace
{
    pub vcd:     String,
    pub vectors: Buff<(String, u64)>,
    pub samples: Buff<DaddaSample>,
}

// Build dadda
pub(crate) fn BuildDadda() -> (Layout, DaddaMult4x4)
{
    let mut layout = Layout::New();
    let circuit = DaddaMult4x4::New(&mut layout, "Dadda4x4");
    layout.Freeze();
    return (layout, circuit);
}

// Open dadda schematic
pub fn OpenDaddaSchematic() -> RubeCircuit
{
    let (layout, circuit) = BuildDadda();
    let id = layout.Port(circuit.InA(0)).Owner();
    return layout.IntoCircuitWithPath(id, DADDA_EXAMPLE_URI);
}

// Run dadda
pub fn RunDadda(stimulus: Arr<'_, (u8, u8)>, cancelled: impl Fn() -> bool)
                -> Result<String, DaddaRunError>
{
    return RecordDadda(stimulus, DADDA_SETTLE_CYCLES, cancelled).map(|trace| trace.vcd);
}

// Record dadda
pub(crate) fn RecordDadda(stimulus: Arr<'_, (u8, u8)>, settleCycles: u32, mut cancelled: impl FnMut() -> bool)
                          -> Result<DaddaTrace, DaddaRunError>
{
    if stimulus.IsEmpty() || stimulus.Size() > 256 {
        return Err(DaddaRunError::Failed("Provide 1 to 256 Dadda input pairs".into()));
    }
    if cancelled() {
        return Err(DaddaRunError::Cancelled);
    }
    let (layout, circuit) = BuildDadda();
    let mut engine = SimEngine::Create(&layout);
    let writer = VcdWriter::New(&layout, &engine);
    let mut vcd = String::new();
    let mut samples = Stash::WithCapacity(stimulus.Size());
    writer.WriteHeader(&layout, &engine, &mut vcd);
    let mut result = Ok(());
    stimulus.USeg().Span(|index| {
        let (a, b) = stimulus[index];
        if a > 15 || b > 15 {
            result = Err(DaddaRunError::Failed(format!("Input pair {index} exceeds four bits")));
            return false;
        }
        circuit.SetA(&mut engine, a);
        circuit.SetB(&mut engine, b);
        let exhausted = USeg::FromLen(settleCycles).Span(|cycle| {
            if cancelled() {
                result = Err(DaddaRunError::Cancelled);
                return false;
            }
            VcdWriter::DumpTimestamp(engine.CycleCount() + 1, &mut vcd);
            if cycle == 0 {
                // Advancing the engine replaces the input edges with the edges produced by this step.
                writer.DumpEdges(&engine, &mut vcd);
            }
            engine.StepCycle();
            writer.DumpEdges(&engine, &mut vcd);
            if !engine.Triggers().HasAnyEdge() {
                samples.Push(DaddaSample {
                    a,
                    b,
                    product: circuit.GetProduct(&engine),
                    cycle:   engine.CycleCount() as u64,
                });
                return false;
            }
            return true;
        });
        if exhausted {
            result = Err(DaddaRunError::Failed(format!("Input pair {index} did not settle")));
        }
        return result.is_ok();
    });
    result?;
    return Ok(DaddaTrace { vcd, samples: samples.IntoBuff() });
}

// Settle and dump
#[cfg(feature = "desktop")]
fn SettleAndDump(
    engine: &mut SimEngine,
    writer: &VcdWriter,
    vcd: &mut String,
    settleCycles: u32,
    mut cancelled: impl FnMut() -> bool,
) -> Result<u64, DaddaRunError>
{
    let mut settled = None;
    let mut result = Ok(());
    USeg::FromLen(settleCycles).Span(|cycle| {
        if cancelled() {
            result = Err(DaddaRunError::Cancelled);
            return false;
        }
        VcdWriter::DumpTimestamp(engine.CycleCount() + 1, vcd);
        if cycle == 0 {
            writer.DumpEdges(engine, vcd);
        }
        engine.StepCycle();
        writer.DumpEdges(engine, vcd);
        if !engine.Triggers().HasAnyEdge() {
            settled = Some(engine.CycleCount() as u64);
            return false;
        }
        return true;
    });
    result?;
    return settled.ok_or_else(|| DaddaRunError::Failed("Circuit did not settle".into()));
}

// Record rube example
#[cfg(feature = "desktop")]
pub(crate) fn RecordRubeExample(uri: &str, rounds: u32, mut cancelled: impl FnMut() -> bool)
    -> Result<RubeTrace, DaddaRunError>
{
    let rounds = rounds.clamp(1, 32);
    if uri == DADDA_EXAMPLE_URI {
        let mut pairs = Stash::WithCapacity(rounds * 4);
        let extra = [(1u8, 1u8), (5, 11), (12, 13), (14, 15), (2, 7), (6, 10), (9, 14), (11, 13)];
        USeg::FromLen(rounds).Traverse(|round| {
            if round == 0 {
                Arr::from(DADDA_STIMULUS.as_slice()).Traverse(|p| { pairs.Push(*p); });
            } else {
                let base = ((round - 1) * 4) as usize;
                USeg::FromLen(4).Traverse(|i| {
                    pairs.Push(extra[(base + i as usize) % extra.len()]);
                });
            }
        });
        let trace = RecordDadda(pairs.Arr(), DADDA_SETTLE_CYCLES, cancelled)?;
        let mut vectors = Stash::WithCapacity(trace.samples.Size());
        trace.samples.Arr().Traverse(|s| {
            vectors.Push((format!("{}×{}={}", s.a, s.b, s.product), s.cycle));
        });
        return Ok(RubeTrace { vcd: trace.vcd, vectors: vectors.IntoBuff(), samples: trace.samples });
    }
    if uri == FULL_ADDER_EXAMPLE_URI {
        let mut layout = Layout::New();
        let adder = FullAdder::New(&mut layout, "FullAdder");
        layout.Freeze();
        let mut engine = SimEngine::Create(&layout);
        let writer = VcdWriter::New(&layout, &engine);
        let mut vcd = String::new();
        writer.WriteHeader(&layout, &engine, &mut vcd);
        let inputs = [
            (false, false, false), (true, false, false), (true, true, false), (true, true, true),
            (false, true, false), (false, false, true), (true, false, true), (false, true, true),
        ];
        let mut vectors = Stash::WithCapacity(rounds * 4);
        let mut result = Ok(());
        USeg::FromLen(rounds * 4).Span(|idx| {
            let (a, b, cin) = inputs[idx as usize % inputs.len()];
            engine.SetBool(adder.In1(), a);
            engine.SetBool(adder.In2(), b);
            engine.SetBool(adder.CIn(), cin);
            match SettleAndDump(&mut engine, &writer, &mut vcd, 16, &mut cancelled) {
                Ok(cycle) => {
                    let s = u8::from(engine.GetBool(adder.Sum()));
                    let c = u8::from(engine.GetBool(adder.Carry()));
                    vectors.Push((format!("{}+{}+c{}→s{}c{}", u8::from(a), u8::from(b), u8::from(cin), s, c), cycle));
                    true
                }
                Err(err) => { result = Err(err); false }
            }
        });
        result?;
        return Ok(RubeTrace { vcd, vectors: vectors.IntoBuff(), samples: Buff::New() });
    }
    if uri == ADDER8_EXAMPLE_URI {
        let mut layout = Layout::New();
        let adder = Adder::<8>::New(&mut layout, "Adder8");
        layout.Freeze();
        let mut engine = SimEngine::Create(&layout);
        let writer = VcdWriter::New(&layout, &engine);
        let mut vcd = String::new();
        writer.WriteHeader(&layout, &engine, &mut vcd);
        let inputs = [
            (0u8, 0u8, false), (15, 27, false), (200, 55, false), (255, 1, false),
            (128, 128, true), (85, 170, false), (255, 255, true), (42, 99, true),
        ];
        let mut vectors = Stash::WithCapacity(rounds * 4);
        let mut result = Ok(());
        USeg::FromLen(rounds * 4).Span(|idx| {
            let (a, b, cin) = inputs[idx as usize % inputs.len()];
            adder.SetA(&mut engine, a.into());
            adder.SetB(&mut engine, b.into());
            adder.SetCarryIn(&mut engine, cin);
            match SettleAndDump(&mut engine, &writer, &mut vcd, 32, &mut cancelled) {
                Ok(cycle) => {
                    let sum = adder.GetSum(&engine);
                    let carry = if engine.GetBool(adder.Carry()) { " c1" } else { "" };
                    vectors.Push((format!("{a}+{b}={sum}{carry}"), cycle));
                    true
                }
                Err(err) => { result = Err(err); false }
            }
        });
        result?;
        return Ok(RubeTrace { vcd, vectors: vectors.IntoBuff(), samples: Buff::New() });
    }
    if uri == KARST_SYSTEM_EXAMPLE_URI {
        let mut fabric = KarstFabric::new();
        let mut vcd = String::from(
            "$timescale 1ns $end\n$scope module Karst $end\n\
             $var wire 1 k0 SysClk $end\n\
             $var wire 1 k1 Reset_n $end\n\
             $var wire 32 k2 Host_IO $end\n\
             $var wire 8 k3 Status $end\n\
             $var wire 1 k4 Interrupt $end\n\
             $upscope $end\n$enddefinitions $end\n#0\n0k0\n1k1\nb0 k2\nb0 k3\n0k4\n",
        );
        let mut vectors = Stash::WithCapacity(rounds * 4);
        let writes: [(u32, u32, u32); 4] = [(0, 0x100, 42), (4, 0x1000, 84), (0, 0x200, 126), (4, 0x1100, 255)];
        let mut cycle = 0u64;
        let mut cancelledErr = Ok(());
        USeg::FromLen(rounds * 4).Span(|idx| {
            if cancelled() {
                cancelledErr = Err(DaddaRunError::Cancelled);
                return false;
            }
            let (ch, addr, val) = writes[idx as usize % writes.len()];
            fabric.post_host_write(ch, addr, val);
            fabric.step_cycle();
            cycle += 1;
            vcd.push_str(&format!("#{cycle}\n1k0\n1k1\nb{val:b} k2\nb1 k3\n0k4\n"));
            cycle += 1;
            fabric.step_cycle();
            vcd.push_str(&format!("#{cycle}\n0k0\n1k1\nb{val:b} k2\nb10 k3\n1k4\n"));
            vectors.Push((format!("ch{ch}[0x{addr:x}]={val}"), cycle));
            return true;
        });
        cancelledErr?;
        return Ok(RubeTrace { vcd, vectors: vectors.IntoBuff(), samples: Buff::New() });
    }
    return Err(DaddaRunError::Failed(format!("Unsupported Rube simulation URI: {uri}")));
}

//-------------------------------------------------------------------------------------------------
