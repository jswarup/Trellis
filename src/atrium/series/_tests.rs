// _tests.rs --------------------------------------------------------------------------------------
//! Phase 6 synthetic aggregate time-series provenance, band, and calibration tests.

use super::*;
use crate::{ jeeves_assert, jeeves_assert_eq, jeeves_test };

//-------------------------------------------------------------------------------------------------

jeeves_test!( Series, AggregateSeriesUncertaintyAndCalibration, |ctx| {
    let     pts = crate::Buff![
        SeriesBand { time: 0.0, mean: 10.0, low: 8.0, high: 12.0 },
        SeriesBand { time: 1.0, mean: 14.0, low: 11.0, high: 17.0 },
        SeriesBand { time: 2.0, mean: 18.0, low: 15.0, high: 21.0 },
    ];
    let     series = AggregateSeries::New(
        "syn-cohort-1",
        "Does synthetic intervention reduce peak aggregate count?",
        "synthetic-fixture-v1",
        "cases/100k",
        pts.clone(),
    ).unwrap();
    jeeves_assert_eq!( ctx, series.Id(), "syn-cohort-1");
    jeeves_assert_eq!( ctx, series.Points().Size(), 3);

    // 2 of 3 observed points lie within [low, high].
    let     obs = [( 0.0, 9.0), ( 1.0, 14.0), ( 2.0, 25.0)];
    let     cov = series.Coverage( Arr::from( &obs)).unwrap();
    jeeves_assert!( ctx, ( cov - 2.0 / 3.0).abs() < 1e-12);

    // Reject missing provenance and invalid uncertainty bands.
    jeeves_assert!( ctx, AggregateSeries::New( "", "q", "s", "u", pts).is_err());
    let     bad = crate::Buff![SeriesBand { time: 0.0, mean: 15.0, low: 10.0, high: 12.0 }];
    jeeves_assert!( ctx, AggregateSeries::New( "id", "q", "s", "u", bad).is_err());
    jeeves_assert_eq!( ctx, series.Coverage( Arr::from( &[( -0.0, 8.0)])).unwrap(), 1.0);
    jeeves_assert!( ctx, series.Coverage( Arr::from( &[( f64::NAN, 9.0)])).is_err());
    let     missing_t = [( 9.0, 10.0)];
    jeeves_assert!( ctx, series.Coverage( Arr::from( &missing_t)).is_err());

    let     file = series.File().unwrap();
    let     bytes = file.Encode( crate::flux::FluxFileFormat::Binary).unwrap();
    let     decoded = crate::flux::FluxFile::Decode( bytes.Arr()).unwrap();
    jeeves_assert_eq!( ctx, AggregateSeries::FromFile( &decoded).unwrap(), series);
});

//-------------------------------------------------------------------------------------------------
