// mod.rs -----------------------------------------------------------------------------------------
//! Integer vehicle counts for one approach road and two alternative gate settings.

use crate::fleck::{ LineSegment, SketchDocument, SketchPrimitive };
use crate::flock::CpuOutputPartition;
use crate::rube::{ CycleEvent, CycleInput, CycleRunner, IStagedWork, PollStatus };
use crate::silo::{ Arr, Buff, MutArr, Stash };

// One published row is one second. Internal controller ticks have no physical duration.

mod network;
mod network_recording;
pub use network::{
    NetworkSample, NodeSample, RoadNetworkInput, RoadNetworkRun, RoadNode, SignalPhase, TurnLink,
};
mod recording;

#[cfg( feature = "tests")]
mod _tests;

//-------------------------------------------------------------------------------------------------

/// Gate rates are independent alternatives for the same arrivals and road.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct GatePlan
{
    pub arrivals_per_second:    u32,
    pub gates_per_second:       [u32; 2],
    pub metres_per_vehicle:     f64,
    pub seconds:                u32,
}

impl Default for GatePlan
{
    // Four seconds of the hand-worked example in the simulation roadmap.
    fn  default() -> Self
    {
        Self { arrivals_per_second: 2, gates_per_second: [1, 2], metres_per_vehicle: 5.0, seconds: 4 }
    }
}

/// A self-contained snapshot. The line ends at the gate and uses the sketch's length unit.
#[derive( Clone, Debug, PartialEq)]
pub struct RoadInput
{
    pub road_id:    u32,
    pub revision:   u64,
    pub units:      String,
    pub line:       LineSegment,
    pub plan:       GatePlan,
}

impl RoadInput
{
    // Resolve an entity once at the document boundary. Camera coordinates never enter the run.
    pub fn  FromSketch( doc: &SketchDocument, roadId: u32, plan: GatePlan) -> Result< Self, String>
    {
        let     entity = doc.FindEntity( roadId).filter( |e| doc.IsExportable( e))
            .ok_or_else( || format!( "Road #{roadId} requires a visible, non-construction line"))?;
        let     SketchPrimitive::Line( line) = entity.Primitive() else {
            return Err( format!( "Road #{roadId} requires a straight line"));
        };
        Ok( Self { road_id: roadId, revision: doc.Revision(), units: doc.Units().into(), line: *line, plan })
    }

    // Reject invalid lengths and count overflow before allocating the fixed trace.
    fn  Dimensions( &self) -> Result< ( f64, u32), String>
    {
        let     id = self.road_id;
        if id == u32::MAX
        {
            return Err( "A road needs a valid sketch line ID".into());
        }
        let     scale = match self.units.as_str() {
            "m" => 1.0,
            "cm" => 0.01,
            "mm" => 0.001,
            "in" => 0.0254,
            "ft" => 0.3048,
            _ => return Err( format!( "Road #{id} needs length units of mm, cm, m, in or ft")),
        };
        let     dx = self.line._End._X - self.line._Start._X;
        let     dy = self.line._End._Y - self.line._Start._Y;
        let     length = dx.hypot( dy) * scale;
        if !length.is_finite() || length <= 0.0 {
            return Err( format!( "Road #{id} needs a finite positive length"));
        }
        let     space = self.plan.metres_per_vehicle;
        if !space.is_finite() || space <= 0.0 {
            return Err( format!( "Road #{id} needs a finite positive space per vehicle in metres"));
        }
        // Unit conversion and division can place an exact multiple just below the integer.
        let     slots = length / space;
        let     nearest = slots.round();
        let     capacity = if ( slots - nearest).abs() <= 4.0 * f64::EPSILON * slots
        {
            nearest
        }
        else
        {
            slots.floor()
        };
        if capacity > f64::from( u32::MAX) {
            return Err( format!( "Road #{id} capacity exceeds the supported vehicle count"));
        }
        if self.plan.seconds == 0 || self.plan.seconds > RoadRun::MAX_SECONDS {
            return Err( format!( "Road #{id} needs a duration of 1 to {} seconds", RoadRun::MAX_SECONDS));
        }
        if self.plan.arrivals_per_second.checked_mul( self.plan.seconds).is_none() {
            return Err( format!( "Road #{id} arrivals exceed the supported vehicle count"));
        }
        Ok( ( length, capacity as u32))
    }
}

//-------------------------------------------------------------------------------------------------

/// Waiting and cumulative departure counts after service at one gate.
#[derive( Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GateCounts
{
    pub outside:    u32,
    pub on_road:    u32,
    pub departed:   u32,
}

/// Both alternatives share the same elapsed time and cumulative arrivals.
#[derive( Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoadSample
{
    pub second:     u32,
    pub arrived:    u32,
    pub gates:      [GateCounts; 2],
}

/// Owns the exact inputs and a complete ordered trace, including the initial empty state.
#[derive( Clone, Debug, PartialEq)]
pub struct RoadRun
{
    _Input:     RoadInput,
    _Length:    f64,
    _Capacity:  u32,
    _Samples:   Buff< RoadSample>,
}

impl RoadRun
{
    pub const MAX_SECONDS: u32 = 600;
    pub const STEP_SECONDS: u32 = 1;

    pub fn  Input( &self) -> &RoadInput { &self._Input }

    pub fn  Metres( &self) -> f64 { self._Length }

    pub fn  Capacity( &self) -> u32 { self._Capacity }

    pub fn  Samples( &self) -> Arr< '_, RoadSample> { self._Samples.Arr() }

    // Advance both gates in lockstep and publish only validated seconds.
    pub fn  Run( input: RoadInput) -> Result< Self, String>
    {
        let     ( length, capacity) = input.Dimensions()?;
        let     plan = input.plan;
        let mut samples = Stash::WithCapacity( plan.seconds + 1);
        samples.Push( RoadSample::default());
        let     slot = RoadStep { _Plan: plan, _Capacity: capacity, _Rows: samples, _Stage: Stage::Idle };
        let mut runner = CycleRunner::WithBudget( slot, || {}, 4 * plan.seconds + 4, false);
        while runner.PublishedCount() < plan.seconds {
            let     signals = CycleInput {
                offer: runner.Work().CanSubmit(), completion_visible: true, result_ready: true, reset: false,
            };
            let     event = runner.Step( signals).map_err( |e| format!( "Road #{} step failed ({e:?})", input.road_id))?;
            if matches!( event, CycleEvent::Rejected | CycleEvent::Failed) {
                return Err( format!( "Road #{} failed checks after {} seconds", input.road_id, runner.PublishedCount()));
            }
        }
        let     ( work, _, _) = runner.IntoParts();
        Ok( Self { _Input: input, _Length: length, _Capacity: capacity, _Samples: work._Rows.IntoBuff() })
    }

    // Recompute from the immutable snapshot and compare every count.
    pub fn  Replay( &self) -> Result< (), String>
    {
        let     replay = Self::Run( self._Input.clone())?;
        if replay != *self {
            return Err( format!( "Road #{} replay differs from the recorded trace", self._Input.road_id));
        }
        Ok(())
    }
}

//-------------------------------------------------------------------------------------------------

/// One in-flight second. The candidate is invisible to consumers until publication.
enum Stage
{
    Idle,
    Pending,
    Ready( RoadSample),
}

/// Serial time dependency with disjoint output slots for the independent gate alternatives.
struct RoadStep
{
    _Plan:      GatePlan,
    _Capacity:  u32,
    _Rows:      Stash< RoadSample>,
    _Stage:     Stage,
}

impl IStagedWork for RoadStep
{
    type Error = &'static str;

    // One offer per remaining second.
    fn  CanSubmit( &self) -> bool
    {
        matches!( self._Stage, Stage::Idle) && self._Rows.Size() <= self._Plan.seconds
    }

    // Reserve the next second without modifying the trace.
    fn  Submit( &mut self) -> Result< (), Self::Error>
    {
        if !self.CanSubmit() {
            return Err( "Road step unavailable");
        }
        self._Stage = Stage::Pending;
        Ok(())
    }

    // Add arrivals, admit into free spaces, then serve the gate. Departures free space next second.
    fn  Poll( &mut self) -> PollStatus< Self::Error>
    {
        if !matches!( self._Stage, Stage::Pending) {
            return PollStatus::CompletedErr( "No road step pending");
        }
        let     prev = self._Rows.Top().unwrap();
        let     arrivals = self._Plan.arrivals_per_second;
        let mut next = RoadSample {
            second: prev.second + RoadRun::STEP_SECONDS, arrived: prev.arrived + arrivals,
            gates: [GateCounts::default(); 2],
        };
        let mut output = CpuOutputPartition::New( 0, MutArr::from( &mut next.gates));
        output.ForEach( |i, counts| {
            let     prior = prev.gates[i as usize];
            let     waiting = prior.outside + arrivals;
            let     admitted = waiting.min( self._Capacity - prior.on_road);
            let     present = prior.on_road + admitted;
            let     served = present.min( self._Plan.gates_per_second[i as usize]);
            *counts = GateCounts {
                outside: waiting - admitted, on_road: present - served, departed: prior.departed + served,
            };
        });
        if !Arr::from( &next.gates).USeg().Span( |i| {
            let     c = next.gates[i as usize];
            c.on_road <= self._Capacity && u64::from( c.outside) + u64::from( c.on_road)
                + u64::from( c.departed) == u64::from( next.arrived)
        }) {
            return PollStatus::CompletedErr( "Capacity or vehicle conservation failure");
        }
        self._Stage = Stage::Ready( next);
        PollStatus::CompletedOk
    }

    // The complete pair moves into the trace together.
    fn  Publish( &mut self) -> Result< (), Self::Error>
    {
        let Stage::Ready( sample) = self._Stage else { return Err( "No validated road step"); };
        self._Rows.Push( sample);
        self._Stage = Stage::Idle;
        Ok(())
    }

    // Release the scratch result without changing the last published row.
    fn  Discard( &mut self)
    {
        self._Stage = Stage::Idle;
    }
}

//-------------------------------------------------------------------------------------------------
