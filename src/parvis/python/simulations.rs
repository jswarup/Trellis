// simulations.rs ---------------------------------------------------------------------------------
//! PyO3 bindings for `shelf`, `traffic::network`, `fleck::CrankSlider`, `fleck::Trajectory`, and `series`.

use crate::fleck::{ AtomCoord, CrankSlider, Trajectory, TrajectoryFrame };
use crate::series::{ AggregateSeries, SeriesBand };
use crate::shelf::{ ShelfInput, ShelfRun, ShelfSpan };
use crate::silo::{ Arr, Buff };
use crate::traffic::{ RoadNetworkInput, RoadNetworkRun, RoadNode, SignalPhase, TurnLink };
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

//-------------------------------------------------------------------------------------------------

/// Python wrapper for the inline crank-rod-piston kinematic reference.
#[pyclass( name = "CrankSlider")]
pub struct PyCrankSlider
{
    _Inner:  CrankSlider,
}

#[pymethods]
impl PyCrankSlider
{
    #[new]
    pub fn  new( crank_radius: f64, rod_length: f64) -> PyResult< Self>
    {
        Ok( Self { _Inner: CrankSlider::New( crank_radius, rod_length).map_err( PyValueError::new_err)? })
    }

    pub fn  stroke( &self) -> f64
    {
        self._Inner.Stroke()
    }

    /// Evaluate `(crank_pin_x, crank_pin_y, piston_x, rod_length)` at `angle_rad`.
    pub fn  eval( &self, angle_rad: f64) -> PyResult< ( f64, f64, f64, f64)>
    {
        let     s = self._Inner.Eval( angle_rad).map_err( PyValueError::new_err)?;
        Ok( ( s.crank_pin_x, s.crank_pin_y, s.piston_x, s.rod_length))
    }
}

//-------------------------------------------------------------------------------------------------

/// Python wrapper for a validated retail shelf-space layout and replenishment simulation.
#[pyclass( name = "ShelfRun")]
pub struct PyShelfRun
{
    _Inner:  ShelfRun,
}

#[pymethods]
impl PyShelfRun
{
    #[staticmethod]
    #[pyo3( signature = ( shelf_width_mm, product_width_mm, reserved, demand_events, delivery_events, shelf_id = 1, revision = 1))]
    pub fn  run(
        shelf_width_mm: u32,
        product_width_mm: u32,
        reserved: Vec< ( u32, u32)>,
        demand_events: Vec< u32>,
        delivery_events: Vec< u32>,
        shelf_id: u32,
        revision: u64,
    ) -> PyResult< Self>
    {
        let     input = ShelfInput {
            shelf_id,
            revision,
            shelf_width_mm,
            product_width_mm,
            reserved:        Buff::FromDispenser( reserved.len() as u32, |i| {
                let     ( start_mm, width_mm) = reserved[i as usize];
                ShelfSpan { start_mm, width_mm }
            }),
            demand_events:   Buff::FromDispenser( demand_events.len() as u32, |i| demand_events[i as usize]),
            delivery_events: Buff::FromDispenser( delivery_events.len() as u32, |i| delivery_events[i as usize]),
        };
        Ok( Self { _Inner: ShelfRun::Run( input).map_err( PyValueError::new_err)? })
    }

    pub fn  capacity( &self) -> u32
    {
        self._Inner.Capacity()
    }

    /// Return rows as `(step, sold, missed, accepted_deliveries, rejected_deliveries, remaining)`.
    pub fn  rows( &self) -> Vec< ( u32, u32, u32, u32, u32, u32)>
    {
        let     samples = self._Inner.Samples();
        let mut out = Vec::with_capacity( samples.Size() as usize);
        samples.USeg().Traverse( |i| {
            let     s = samples[i];
            out.push( ( s.step, s.sold, s.missed, s.accepted_deliveries, s.rejected_deliveries, s.remaining));
        });
        out
    }

    pub fn  replay( &self) -> PyResult< ()>
    {
        self._Inner.Replay().map_err( PyValueError::new_err)
    }
}

//-------------------------------------------------------------------------------------------------

/// Run an order-independent multi-route road network simulation.
/// `nodes`: `(id, capacity, travel_seconds, arrival, exit, initial_on_road, initial_outside)`.
/// `links`: `(from_road, to_road, capacity_per_step, priority)`.
/// `signals`: `(road_id, period, green_steps, offset)`.
#[pyfunction]
#[allow( clippy::type_complexity)]
pub fn  run_road_network(
    nodes: Vec< ( u32, u32, u32, u32, u32, u32, u32)>,
    links: Vec< ( u32, u32, u32, u32)>,
    signals: Vec< ( u32, u32, u32, u32)>,
    steps: u32,
) -> PyResult< Vec< ( u32, u64, Vec< ( u32, u32, u32, u32)>)>>
{
    let     input = RoadNetworkInput {
        nodes:   Buff::FromDispenser( nodes.len() as u32, |i| {
            let     ( id, capacity, travel_seconds, external_arrival_per_step,
                      exit_capacity, initial_on_road, initial_outside) = nodes[i as usize];
            RoadNode {
                id, capacity, travel_seconds, external_arrival_per_step,
                exit_capacity, initial_on_road, initial_outside,
            }
        }),
        links:   Buff::FromDispenser( links.len() as u32, |i| {
            let     ( from_road, to_road, capacity_per_step, priority) = links[i as usize];
            TurnLink { from_road, to_road, capacity_per_step, priority }
        }),
        signals: Buff::FromDispenser( signals.len() as u32, |i| {
            let     ( road_id, period, green_steps, offset) = signals[i as usize];
            SignalPhase { road_id, period, green_steps, offset }
        }),
        steps,
    };
    let     run = RoadNetworkRun::Run( input).map_err( PyValueError::new_err)?;
    let     samples = run.Samples();
    let mut out = Vec::with_capacity( samples.Size() as usize);
    samples.USeg().Traverse( |i| {
        let     s = &samples[i];
        let mut node_rows = Vec::with_capacity( s.nodes.Size() as usize);
        s.nodes.Traverse( |n| node_rows.push( ( n.road_id, n.outside, n.on_road, n.departed)));
        out.push( ( s.step, s.arrived, node_rows));
    });
    Ok( out)
}

/// Compute `(time_ps, distance)` between two stable atom IDs across validated trajectory frames.
#[pyfunction]
#[allow( clippy::type_complexity)]
pub fn  trajectory_pair_distances(
    units: String,
    frames: Vec< ( u32, f64, Vec< ( u32, f64, f64, f64)>)>,
    atom_a: u32,
    atom_b: u32,
) -> PyResult< Vec< ( f64, f64)>>
{
    let     buf = Buff::FromDispenser( frames.len() as u32, |i| {
        let     ( frame_index, time_ps, ref atoms) = frames[i as usize];
        TrajectoryFrame {
            frame_index,
            time_ps,
            atoms: Buff::FromDispenser( atoms.len() as u32, |j| {
                let     ( atom_id, x, y, z) = atoms[j as usize];
                AtomCoord { atom_id, position: [x, y, z] }
            }),
        }
    });
    let     traj = Trajectory::New( units, buf).map_err( PyValueError::new_err)?;
    let     pairs = traj.PairDistanceSeries( atom_a, atom_b).map_err( PyValueError::new_err)?;
    let mut out = Vec::with_capacity( pairs.Size() as usize);
    pairs.Traverse( |&p| out.push( p));
    Ok( out)
}

/// Validate a synthetic aggregate time series and return empirical coverage of `observed` within `[low, high]`.
#[pyfunction]
pub fn  series_coverage(
    id: String,
    question: String,
    source: String,
    units: String,
    points: Vec< ( f64, f64, f64, f64)>,
    observed: Vec< ( f64, f64)>,
) -> PyResult< f64>
{
    let     buf = Buff::FromDispenser( points.len() as u32, |i| {
        let     ( time, mean, low, high) = points[i as usize];
        SeriesBand { time, mean, low, high }
    });
    let     series = AggregateSeries::New( id, question, source, units, buf).map_err( PyValueError::new_err)?;
    series.Coverage( Arr::from( observed.as_slice())).map_err( PyValueError::new_err)
}

//-------------------------------------------------------------------------------------------------
