// rube_resource.rs -------------------------------------------------------------------------------
//! Typed schematic and recorded simulation for the built-in Dadda example.

use crate::rube::{DaddaMult4x4, Layout, SimEngine, VcdWriter};
use crate::rube::circuit_xplr::RubeCircuit;
use crate::silo::{Arr, Buff, Stash, USeg};

//-------------------------------------------------------------------------------------------------

pub const DADDA_EXAMPLE_URI: &str = "example://Rube/DaddaMultiplier4x4";
pub const DADDA_STIMULUS: [(u8, u8); 4] = [(0, 0), (3, 5), (7, 9), (15, 15)];
pub(crate) const DADDA_SETTLE_CYCLES: u32 = 20;

#[derive(Clone, Debug)]
pub enum DaddaRunError
{
    Cancelled,
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DaddaSample
{
    pub a:       u8,
    pub b:       u8,
    pub product: u8,
    pub cycle:   u64,
}

pub(crate) struct DaddaTrace
{
    pub vcd:     String,
    pub samples: Buff<DaddaSample>,
}

pub(crate) fn BuildDadda() -> (Layout, DaddaMult4x4)
{
    let mut layout = Layout::New();
    let circuit = DaddaMult4x4::New(&mut layout, "Dadda4x4");
    layout.Freeze();
    return (layout, circuit);
}

pub fn OpenDaddaSchematic() -> RubeCircuit
{
    let (layout, circuit) = BuildDadda();
    let id = layout.Port(circuit.InA(0)).Owner();
    return layout.IntoCircuitWithPath(id, DADDA_EXAMPLE_URI);
}

pub fn RunDadda(stimulus: Arr<'_, (u8, u8)>, cancelled: impl Fn() -> bool)
                -> Result<String, DaddaRunError>
{
    return RecordDadda(stimulus, DADDA_SETTLE_CYCLES, cancelled).map(|trace| trace.vcd);
}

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

//-------------------------------------------------------------------------------------------------
