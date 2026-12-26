// mod.rs -----------------------------------------------------------------------------------------
//! Synthetic aggregate time-series records with uncertainty bands, provenance, and calibration checks.

use crate::silo::{ Arr, Buff };

mod recording;

#[cfg( feature = "tests")]
mod _tests;

// Intended for aggregate synthetic research curves only.
// Does not perform individual prognosis or treatment recommendations.

//-------------------------------------------------------------------------------------------------

/// One timestamped aggregate summary point with lower and upper uncertainty bounds.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct SeriesBand
{
    pub time:  f64,
    pub mean:  f64,
    pub low:   f64,
    pub high:  f64,
}

/// Owns a validated aggregate curve linked to its research question, source label, and units.
#[derive( Clone, Debug, PartialEq)]
pub struct AggregateSeries
{
    _Id:      String,
    _Question: String,
    _Source:  String,
    _Units:   String,
    _Points:  Buff< SeriesBand>,
}

impl AggregateSeries
{
    pub fn  Id( &self) -> &str { &self._Id }

    pub fn  Question( &self) -> &str { &self._Question }

    pub fn  Source( &self) -> &str { &self._Source }

    pub fn  Units( &self) -> &str { &self._Units }

    pub fn  Points( &self) -> Arr< '_, SeriesBand> { self._Points.Arr() }

    /// Validate provenance strings, strictly increasing finite times, and `low <= mean <= high`.
    pub fn  New(
        id: impl Into< String>,
        question: impl Into< String>,
        source: impl Into< String>,
        units: impl Into< String>,
        points: Buff< SeriesBand>,
    ) -> Result< Self, String>
    {
        let     id = id.into();
        let     question = question.into();
        let     source = source.into();
        let     units = units.into();
        if id.trim().is_empty() || question.trim().is_empty()
            || source.trim().is_empty() || units.trim().is_empty()
        {
            return Err( "Aggregate series requires non-empty id, question, source, and units".into());
        }
        if points.IsEmpty()
        {
            return Err( "Aggregate series must contain at least one point".into());
        }
        let mut prev = f64::NEG_INFINITY;
        let mut i = 0u32;
        while i < points.Size()
        {
            let     p = points[i];
            if !p.time.is_finite() || p.time <= prev
            {
                return Err( format!( "Series '{id}' has non-finite or non-increasing time at index {i}"));
            }
            if !p.low.is_finite() || !p.mean.is_finite() || !p.high.is_finite()
                || !( p.low <= p.mean && p.mean <= p.high)
            {
                return Err( format!( "Series '{id}' has invalid uncertainty band at index {i}"));
            }
            prev = p.time;
            i += 1;
        }
        Ok( Self { _Id: id, _Question: question, _Source: source, _Units: units, _Points: points })
    }

    /// Compute empirical interval coverage over matching `(time, observed)` samples.
    pub fn  Coverage( &self, observed: Arr< '_, ( f64, f64)>) -> Result< f64, String>
    {
        if observed.IsEmpty()
        {
            return Err( "Coverage check requires at least one observed point".into());
        }
        let mut inside = 0u32;
        let mut i = 0u32;
        while i < observed.Size()
        {
            let     ( t, y) = observed[i];
            if !t.is_finite() || !y.is_finite()
            {
                return Err( format!( "Non-finite observed sample at index {i}"));
            }
            // Match the finite numeric ordering used at construction, including -0.0 == 0.0.
            let     idx = self._Points.USeg().BinarySearch( |j| self._Points[j].time.partial_cmp( &t).expect( "finite times"))
                .map_err( |_| format!( "Observed timestamp {t} not present in series '{}'", self._Id))?;
            let     band = self._Points[idx];
            if y >= band.low && y <= band.high
            {
                inside += 1;
            }
            i += 1;
        }
        Ok( f64::from( inside) / f64::from( observed.Size()))
    }
}

//-------------------------------------------------------------------------------------------------
