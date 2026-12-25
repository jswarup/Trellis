// network.rs -------------------------------------------------------------------------------------
//! Order-independent discrete-step multi-route road network simulation with conservation checks.

use crate::silo::{ Arr, Buff, Stash };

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
        let     phase = ( step.saturating_sub( 1).wrapping_add( self.offset)) % self.period;
        phase < self.green_steps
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

/// Working travel-time state for one road segment during simulation.
struct NodeState
{
    _Node:      RoadNode,
    _Outside:   u32,
    _Ready:     u32,
    _Delayed:   Buff< u32>,
    _Departed:  u32,
}

impl NodeState
{
    fn  OnRoad( &self) -> u32
    {
        let mut total = self._Ready;
        self._Delayed.Traverse( |&count| total = total.saturating_add( count));
        total
    }

    fn  Snapshot( &self) -> NodeSample
    {
        NodeSample {
            road_id:  self._Node.id,
            outside:  self._Outside,
            on_road:  self.OnRoad(),
            departed: self._Departed,
        }
    }

    // Add newly admitted vehicles into the travel pipeline.
    fn  Enqueue( &mut self, count: u32)
    {
        if count == 0
        {
            return;
        }
        let     delay = self._Node.travel_seconds;
        if delay == 0
        {
            self._Ready = self._Ready.saturating_add( count);
        }
        else
        {
            let     slot = delay - 1;
            self._Delayed[slot] = self._Delayed[slot].saturating_add( count);
        }
    }

    // Advance delayed buckets by one second so matured vehicles become eligible next step.
    fn  AdvanceDelay( &mut self)
    {
        let     len = self._Delayed.Size();
        if len == 0
        {
            return;
        }
        self._Ready = self._Ready.saturating_add( self._Delayed[0]);
        let mut i = 1u32;
        while i < len
        {
            self._Delayed[i - 1] = self._Delayed[i];
            i += 1;
        }
        self._Delayed[len - 1] = 0;
    }
}

// Find a sorted node slot by `road_id`.
fn  FindNode( states: Arr< '_, NodeState>, roadId: u32) -> Option< u32>
{
    states.USeg().BinarySearch( |i| states[i]._Node.id.cmp( &roadId)).ok()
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

        // Canonicalize links by (priority, from_road, to_road).
        let mut links = input.links.clone();
        links.MutArr().QSort( |a, b| {
            ( a.priority, a.from_road, a.to_road) < ( b.priority, b.from_road, b.to_road)
        });
        let mut states_stash = Stash::WithCapacity( nodes.Size());
        let mut initial = 0u64;
        nodes.Traverse( |node| {
            initial += u64::from( node.initial_outside) + u64::from( node.initial_on_road);
            states_stash.Push( NodeState {
                _Node:     *node,
                _Outside:  node.initial_outside,
                _Ready:    node.initial_on_road,
                _Delayed:  Buff::FromDispenser( node.travel_seconds, |_| 0),
                _Departed: 0,
            });
        });
        let mut states = states_stash.IntoBuff();

        // Validate links and signals against canonical road IDs.
        let mut l = 0u32;
        while l < links.Size()
        {
            let     link = links[l];
            if FindNode( states.Arr(), link.from_road).is_none() || FindNode( states.Arr(), link.to_road).is_none()
            {
                return Err( format!( "Link {} -> {} references unknown road", link.from_road, link.to_road));
            }
            l += 1;
        }
        let mut s = 0u32;
        while s < input.signals.Size()
        {
            let     sig = input.signals[s];
            if FindNode( states.Arr(), sig.road_id).is_none() || sig.period == 0 || sig.green_steps > sig.period
            {
                return Err( format!( "Invalid signal on road {}", sig.road_id));
            }
            s += 1;
        }

        let mut samples = Stash::WithCapacity( input.steps + 1);
        samples.Push( NetworkSample {
            step:    0,
            arrived: 0,
            nodes:   Buff::FromDispenser( states.Size(), |k| states[k].Snapshot()),
        });
        let mut arrived = 0u64;
        let mut step = 1u32;
        while step <= input.steps
        {
            // 1. Add external arrivals and admit into available capacity.
            let mut k = 0u32;
            while k < states.Size()
            {
                let     arr = states[k]._Node.external_arrival_per_step;
                arrived += u64::from( arr);
                states[k]._Outside = states[k]._Outside.saturating_add( arr);
                let     free = states[k]._Node.capacity.saturating_sub( states[k].OnRoad());
                let     admitted = states[k]._Outside.min( free);
                states[k]._Outside -= admitted;
                states[k].Enqueue( admitted);
                k += 1;
            }

            // 2. Snapshot eligible vehicles and downstream free capacity so each vehicle moves at most once.
            let mut avail_ready = Buff::FromDispenser( states.Size(), |idx| states[idx]._Ready);
            let mut avail_free = Buff::FromDispenser( states.Size(), |idx| {
                states[idx]._Node.capacity.saturating_sub( states[idx].OnRoad())
            });
            let     green = |roadId: u32| -> bool {
                let mut ok = true;
                input.signals.Traverse( |sig| {
                    if sig.road_id == roadId && !sig.IsGreen( step)
                    {
                        ok = false;
                    }
                });
                ok
            };

            // 3. Process external exits first (gated by signal and exit_capacity).
            let mut e = 0u32;
            while e < states.Size()
            {
                let     roadId = states[e]._Node.id;
                let     exitCap = states[e]._Node.exit_capacity;
                if exitCap > 0 && green( roadId)
                {
                    let     served = avail_ready[e].min( exitCap);
                    avail_ready[e] -= served;
                    states[e]._Ready -= served;
                    states[e]._Departed = states[e]._Departed.saturating_add( served);
                }
                e += 1;
            }

            // 4. Resolve competing links in canonical (priority, from_road, to_road) order.
            let mut incoming = Buff::FromDispenser( states.Size(), |_| 0u32);
            let mut li = 0u32;
            while li < links.Size()
            {
                let     link = links[li];
                let     from = FindNode( states.Arr(), link.from_road).unwrap();
                let     to = FindNode( states.Arr(), link.to_road).unwrap();
                if green( link.from_road) && link.capacity_per_step > 0
                {
                    let     moved = avail_ready[from].min( avail_free[to]).min( link.capacity_per_step);
                    avail_ready[from] -= moved;
                    avail_free[to] -= moved;
                    states[from]._Ready -= moved;
                    incoming[to] = incoming[to].saturating_add( moved);
                }
                li += 1;
            }

            // 5. Advance travel delay pipelines and deposit transferred vehicles (eligible next step).
            let mut d = 0u32;
            while d < states.Size()
            {
                states[d].AdvanceDelay();
                states[d].Enqueue( incoming[d]);
                d += 1;
            }

            // 6. Verify strict global vehicle conservation and road capacity invariants.
            let     snapshot = Buff::FromDispenser( states.Size(), |idx| states[idx].Snapshot());
            let mut total = 0u64;
            let     ok = snapshot.Span( |s| {
                let     idx = FindNode( states.Arr(), s.road_id).unwrap();
                total += u64::from( s.outside) + u64::from( s.on_road) + u64::from( s.departed);
                s.on_road <= states[idx]._Node.capacity
            });
            if !ok || total != initial + arrived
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
