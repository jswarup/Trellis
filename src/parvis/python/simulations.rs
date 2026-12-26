// simulations.rs ---------------------------------------------------------------------------------
//! PyO3 bindings for `shelf`, `traffic::network`, `fleck::CrankSlider`, `fleck::Trajectory`, and `series`.

use crate::fleck::{ AtomCoord, CrankSlider, Trajectory, TrajectoryFrame };
use crate::series::{ AggregateSeries, SeriesBand };
use crate::shelf::{ ShelfInput, ShelfRun, ShelfSpan };
use crate::silo::{ Buff, Stash };
use crate::traffic::{ RoadNetworkInput, RoadNetworkRun, RoadNode, SignalPhase, TurnLink };
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PySequence;

// Convert Python rows directly into the owned model buffer without an intermediate vector.
fn  ReadRows< 'py, T: FromPyObject< 'py>, U>( rows: &Bound< 'py, PySequence>,
                                              mut convert: impl FnMut( T) -> PyResult< U>) -> PyResult< Buff< U>>
{
    let     count = u32::try_from( rows.len()?).map_err( |_| PyValueError::new_err( "Too many simulation rows"))?;
    let mut result = Stash::WithCapacity( count);
    while result.Size() < count
    {
        let     value = rows.get_item( result.Size() as usize)?.extract()?;
        result.Push( convert( value)?);
    }
    Ok( result.IntoBuff())
}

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
        reserved: &Bound< '_, PySequence>,
        demand_events: &Bound< '_, PySequence>,
        delivery_events: &Bound< '_, PySequence>,
        shelf_id: u32,
        revision: u64,
    ) -> PyResult< Self>
    {
        let     input = ShelfInput {
            shelf_id,
            revision,
            shelf_width_mm,
            product_width_mm,
            reserved:        ReadRows( reserved, |( start_mm, width_mm)| Ok( ShelfSpan { start_mm, width_mm }))?,
            demand_events:   ReadRows( demand_events, Ok)?,
            delivery_events: ReadRows( delivery_events, Ok)?,
        };
        Ok( Self { _Inner: ShelfRun::Run( input).map_err( PyValueError::new_err)? })
    }

    pub fn  capacity( &self) -> u32
    {
        self._Inner.Capacity()
    }

    /// Report the start, uninterrupted width and whole-product capacity of each free interval.
    pub fn  bays( &self) -> Vec< ( u32, u32, u32)>
    {
        let     bays = self._Inner.Bays();
        let mut result = Vec::with_capacity( bays.Size() as usize);
        bays.USeg().Traverse( |i| {
            let     bay = bays[i];
            result.push( ( bay.start_mm, bay.width_mm, bay.capacity));
        });
        result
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
    nodes: &Bound< '_, PySequence>,
    links: &Bound< '_, PySequence>,
    signals: &Bound< '_, PySequence>,
    steps: u32,
) -> PyResult< Vec< ( u32, u64, Vec< ( u32, u32, u32, u32)>)>>
{
    let     input = RoadNetworkInput {
        nodes: ReadRows( nodes, |( id, capacity, travel_seconds, external_arrival_per_step,
                                    exit_capacity, initial_on_road, initial_outside)| {
            Ok( RoadNode {
                id, capacity, travel_seconds, external_arrival_per_step,
                exit_capacity, initial_on_road, initial_outside,
            })
        })?,
        links: ReadRows( links, |( from_road, to_road, capacity_per_step, priority)| {
            Ok( TurnLink { from_road, to_road, capacity_per_step, priority })
        })?,
        signals: ReadRows( signals, |( road_id, period, green_steps, offset)| {
            Ok( SignalPhase { road_id, period, green_steps, offset })
        })?,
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
pub fn  trajectory_pair_distances(
    units: String,
    frames: &Bound< '_, PySequence>,
    atom_a: u32,
    atom_b: u32,
) -> PyResult< Vec< ( f64, f64)>>
{
    let     buf = ReadRows( frames, |( frame_index, time_ps, atoms): ( u32, f64, Bound< '_, PySequence>)| {
        Ok( TrajectoryFrame {
            frame_index,
            time_ps,
            atoms: ReadRows( &atoms, |( atom_id, x, y, z)| Ok( AtomCoord { atom_id, position: [x, y, z] }))?,
        })
    })?;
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
    points: &Bound< '_, PySequence>,
    observed: &Bound< '_, PySequence>,
) -> PyResult< f64>
{
    let     buf = ReadRows( points, |( time, mean, low, high)| Ok( SeriesBand { time, mean, low, high }))?;
    let     observed = ReadRows( observed, Ok)?;
    let     series = AggregateSeries::New( id, question, source, units, buf).map_err( PyValueError::new_err)?;
    series.Coverage( observed.Arr()).map_err( PyValueError::new_err)
}

//-------------------------------------------------------------------------------------------------
