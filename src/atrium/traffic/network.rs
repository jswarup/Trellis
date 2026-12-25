// network.rs -------------------------------------------------------------------------------------
//! Order-independent discrete-step multi-route road network simulation with conservation checks.

use crate::silo::{ Arr, Buff, IArr, Stash };

// Each vehicle traverses at most one directed link per step. Tie resolution uses explicit
// priority followed by canonical road IDs, never the storage order of input records.

//-------------------------------------------------------------------------------------------------

/// Configuration record for one directed road segment in a multi-route network.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadNode
{
    pub id:                         u32,
    pub capacity:                   u32,
    pub travel_seconds:             u32,
    pub external_arrival_per_step:  u32,
    pub exit_capacity:              u32,
    pub initial_on_road:            u32,
    pub initial_outside:            u32,
}

/// Directed connection allowing vehicles to move from `from_road` to `to_road`.
/// Lower `priority` values are served first; ties break by `(from_road, to_road)`.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnLink
{
    pub from_road:          u32,
    pub to_road:            u32,
    pub capacity_per_step:  u32,
    pub priority:           u32,
}

/// Periodic green/red signal restricting departures from `road_id`.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignalPhase
{
    pub road_id:      u32,
    pub period:       u32,
    pub green_steps:  u32,
    pub offset:       u32,
}

impl SignalPhase
{
    // Evaluate whether the signal is green during 1-based step `step`.
    pub fn  IsGreen( &self, step: u32) -> bool
    {
        if self.period == 0 || self.green_steps == 0
        {
            return false;
        }
        let     elapsed = u64::from( step.saturating_sub( 1)) + u64::from( self.offset);
        elapsed % u64::from( self.period) < u64::from( self.green_steps)
    }
}

/// Self-contained snapshot of a road network simulation request.
#[derive( Clone, Debug, PartialEq, Eq)]
pub struct RoadNetworkInput
{
    pub nodes:    Buff< RoadNode>,
    pub links:    Buff< TurnLink>,
    pub signals:  Buff< SignalPhase>,
    pub steps:    u32,
}

/// Per-road counts recorded after one completed network step.
#[derive( Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NodeSample
{
    pub road_id:   u32,
    pub outside:   u32,
    pub on_road:   u32,
    pub departed:  u32,
}

/// Complete network state at the end of a step, stored sorted by `road_id`.
#[derive( Clone, Debug, PartialEq, Eq)]
pub struct NetworkSample
{
    pub step:      u32,
    pub arrived:   u64,
    pub nodes:     Buff< NodeSample>,
}

/// Owns the immutable input snapshot and validated step trace for a multi-route network run.
#[derive( Clone, Debug, PartialEq, Eq)]
pub struct RoadNetworkRun
{
    _Input:     RoadNetworkInput,
    _Initial:   u64,
    _Samples:   Buff< NetworkSample>,
}

//-------------------------------------------------------------------------------------------------

/// State owned by one road. Deposits in _Due become eligible at the start of the indexed step.
struct NodeState
{
    _Node:      RoadNode,
    _Outside:   u32,
    _OnRoad:    u32,
    _Ready:     u32,
    _Due:       Buff< u32>,
    _Departed:  u32,
    _Green:     bool,
    _Free:      u32,
    _Incoming:  u32,
}

impl NodeState
{
    // A delay longer than the run cannot mature. Storage depends only on the simulated horizon.
    fn  New( node: RoadNode, steps: u32) -> Self
    {
        let     slots = if node.travel_seconds > 0 && node.travel_seconds < steps { steps + 1 } else { 0 };
        Self {
            _Node:      node,
            _Outside:   node.initial_outside,
            _OnRoad:    node.initial_on_road,
            _Ready:     node.initial_on_road,
            _Due:       Buff::FromDispenser( slots, |_| 0),
            _Departed:  0,
            _Green:     true,
            _Free:      0,
            _Incoming:  0,
        }
    }

    fn  Snapshot( &self) -> NodeSample
    {
        NodeSample {
            road_id:  self._Node.id,
            outside:  self._Outside,
            on_road:  self._OnRoad,
            departed: self._Departed,
        }
    }

    // Count admitted vehicles immediately. Schedule eligibility only if it falls inside the run.
    fn  Enqueue( &mut self, count: u32, firstStep: u32)
    {
        self._OnRoad += count;
        let     delay = self._Node.travel_seconds;
        if delay == 0
        {
            self._Ready += count;
        }
        else if let Some( due) = firstStep.checked_add( delay)
            && due < self._Due.Size()
        {
            self._Due[due] += count;
        }
    }

    // Admit outside arrivals before taking the downstream capacity snapshot.
    fn  Admit( &mut self, step: u32) -> Result< (), String>
    {
        if step < self._Due.Size()
        {
            self._Ready += self._Due[step];
        }
        let     waiting = u64::from( self._Outside) + u64::from( self._Node.external_arrival_per_step);
        let     available = self._Node.capacity - self._OnRoad;
        let     admitted = waiting.min( u64::from( available)) as u32;
        self._Outside = u32::try_from( waiting - u64::from( admitted))
            .map_err( |_| format!( "Road {} outside count exceeds u32 at step {step}", self._Node.id))?;
        self.Enqueue( admitted, step);
        self._Free = available - admitted;
        self._Incoming = 0;
        self._Green = true;
        Ok(())
    }

    // Serving a vehicle cannot free an admission slot until the next step.
    fn  Serve( &mut self, capacity: u32) -> u32
    {
        let     count = if self._Green { self._Ready.min( capacity) } else { 0 };
        self._Ready -= count;
        self._OnRoad -= count;
        count
    }
}

/// Resolved road slots in the canonical state buffer, ordered by priority then road IDs.
struct Turn
{
    _From:      u32,
    _To:        u32,
    _Capacity:  u32,
    _Priority:  u32,
}

// Resolve references once. The saved input retains its original IDs and order.
fn  Resolve( nodes: Arr< '_, RoadNode>, id: u32) -> Result< u32, String>
{
    nodes.USeg().BinarySearch( |i| nodes[i].id.cmp( &id))
        .map_err( |_| format!( "Unknown road ID {id}"))
}

//-------------------------------------------------------------------------------------------------

impl RoadNetworkRun
{
    pub const MAX_STEPS: u32 = 600;
    pub const MAX_NODES: u32 = 64;

    pub fn  Input( &self) -> &RoadNetworkInput { &self._Input }

    pub fn  InitialVehicles( &self) -> u64 { self._Initial }

    pub fn  Samples( &self) -> Arr< '_, NetworkSample> { self._Samples.Arr() }

    /// Run the network deterministically regardless of input node or link ordering.
    pub fn  Run( input: RoadNetworkInput) -> Result< Self, String>
    {
        if input.steps == 0 || input.steps > Self::MAX_STEPS
        {
            return Err( format!( "Network duration must be 1 to {} steps", Self::MAX_STEPS));
        }
        if input.nodes.IsEmpty() || input.nodes.Size() > Self::MAX_NODES
        {
            return Err( format!( "Network must have 1 to {} roads", Self::MAX_NODES));
        }

        // Canonicalize nodes by ascending road ID.
        let mut nodes = input.nodes.clone();
        nodes.MutArr().QSort( |a, b| a.id < b.id);
        let mut i = 0u32;
        while i < nodes.Size()
        {
            let     node = nodes[i];
            if i > 0 && nodes[i - 1].id == node.id
            {
                return Err( format!( "Duplicate road ID {}", node.id));
            }
            if node.initial_on_road > node.capacity
            {
                return Err( format!( "Road {} initial occupancy exceeds capacity", node.id));
            }
            i += 1;
        }

        // Resolve all links and signals once, before allocating the trace.
        let mut turns = Stash::WithCapacity( input.links.Size());
        let mut i = 0;
        while i < input.links.Size()
        {
            let     link = input.links[i];
            turns.Push( Turn {
                _From:      Resolve( nodes.Arr(), link.from_road)?,
                _To:        Resolve( nodes.Arr(), link.to_road)?,
                _Capacity:  link.capacity_per_step,
                _Priority:  link.priority,
            });
            i += 1;
        }
        turns.MutArr().QSort( |a, b| {
            ( a._Priority, a._From, a._To) < ( b._Priority, b._From, b._To)
        });
        let mut signals = Stash::WithCapacity( input.signals.Size());
        let mut i = 0;
        while i < input.signals.Size()
        {
            let     phase = input.signals[i];
            if phase.period == 0 || phase.green_steps > phase.period
            {
                return Err( format!( "Invalid signal on road {}", phase.road_id));
            }
            signals.Push( ( Resolve( nodes.Arr(), phase.road_id)?, phase));
            i += 1;
        }

        let mut initial = 0u64;
        let mut perStep = 0u64;
        let mut states = Buff::FromDispenser( nodes.Size(), |i| {
            let     node = nodes[i];
            initial += u64::from( node.initial_outside) + u64::from( node.initial_on_road);
            perStep += u64::from( node.external_arrival_per_step);
            NodeState::New( node, input.steps)
        });
        let mut samples = Stash::WithCapacity( input.steps + 1);
        samples.Push( NetworkSample {
            step:    0,
            arrived: 0,
            nodes:   Buff::FromDispenser( states.Size(), |k| states[k].Snapshot()),
        });
        let mut step = 1;
        while step <= input.steps
        {
            let mut i = 0;
            while i < states.Size()
            {
                states[i].Admit( step)?;
                i += 1;
            }
            signals.Arr().Traverse( |&( slot, phase)| states[slot]._Green &= phase.IsGreen( step));

            // Exits have priority. Each turn reserves space without making its arrivals eligible.
            let mut i = 0;
            while i < states.Size()
            {
                let     state = &mut states[i];
                let     exited = state.Serve( state._Node.exit_capacity);
                state._Departed = state._Departed.checked_add( exited)
                    .ok_or_else( || format!( "Road {} departures exceed u32 at step {step}", state._Node.id))?;
                i += 1;
            }
            turns.Arr().Traverse( |turn| {
                let     allowed = states[turn._To]._Free.min( turn._Capacity);
                let     moved = states[turn._From].Serve( allowed);
                states[turn._To]._Free -= moved;
                states[turn._To]._Incoming += moved;
            });

            // Transfers start their travel clock next second. Publish one checked row per step.
            let     arrived = perStep * u64::from( step);
            let mut total = 0u64;
            let     snapshot = Buff::FromDispenser( states.Size(), |slot| {
                let     state = &mut states[slot];
                state.Enqueue( state._Incoming, step + 1);
                let     row = state.Snapshot();
                total += u64::from( row.outside) + u64::from( row.on_road) + u64::from( row.departed);
                row
            });
            if total != initial + arrived || !states.Span( |s| s._Ready <= s._OnRoad && s._OnRoad <= s._Node.capacity)
            {
                return Err( format!( "Conservation or capacity check failed at step {step}"));
            }
            samples.Push( NetworkSample { step, arrived, nodes: snapshot });
            step += 1;
        }

        Ok( Self { _Input: input, _Initial: initial, _Samples: samples.IntoBuff() })
    }

    /// Recompute from the immutable snapshot and verify every count matches exactly.
    pub fn  Replay( &self) -> Result< (), String>
    {
        let     replayed = Self::Run( self._Input.clone())?;
        if replayed != *self
        {
            return Err( "Road network replay differs from recorded trace".into());
        }
        Ok(())
    }
}

//-------------------------------------------------------------------------------------------------
