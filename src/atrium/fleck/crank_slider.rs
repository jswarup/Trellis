// crank_slider.rs --------------------------------------------------------------------------------
//! Kinematic reference for an inline crank, connecting rod, and sliding piston (Phase 6).

// Lengths are in millimetres and crank angles are in radians. Combustion and loads are excluded.

//-------------------------------------------------------------------------------------------------

/// Instantaneous planar coordinates of the crankpin and inline piston.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct CrankSliderSample
{
    pub angle_rad:    f64,
    pub crank_pin_x:  f64,
    pub crank_pin_y:  f64,
    pub piston_x:     f64,
    pub rod_length:   f64,
}

/// Inline slider-crank geometry with a rigid connecting rod longer than the crank radius.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct CrankSlider
{
    _CrankRadius:  f64,
    _RodLength:    f64,
}

impl CrankSlider
{
    /// Validate positive lengths with `rod_length > crank_radius` so the mechanism clears every angle.
    pub fn  New( crankRadius: f64, rodLength: f64) -> Result< Self, String>
    {
        if !crankRadius.is_finite() || !rodLength.is_finite() || crankRadius <= 0.0 || rodLength <= crankRadius
        {
            return Err( "Crank-slider requires finite positive lengths with rod longer than crank".into());
        }
        Ok( Self { _CrankRadius: crankRadius, _RodLength: rodLength })
    }

    pub fn  Stroke( &self) -> f64 { 2.0 * self._CrankRadius }

    /// Evaluate the exact crankpin and piston position at crank angle `angle_rad`.
    pub fn  Eval( &self, angleRad: f64) -> Result< CrankSliderSample, String>
    {
        if !angleRad.is_finite()
        {
            return Err( "Crank angle must be finite".into());
        }
        let     ( sin, cos) = angleRad.sin_cos();
        let     crank_pin_x = self._CrankRadius * cos;
        let     crank_pin_y = self._CrankRadius * sin;
        let     dx = ( self._RodLength * self._RodLength - crank_pin_y * crank_pin_y).sqrt();
        let     piston_x = crank_pin_x + dx;
        let     measured_rod = ( piston_x - crank_pin_x).hypot( crank_pin_y);
        Ok( CrankSliderSample { angle_rad: angleRad, crank_pin_x, crank_pin_y, piston_x, rod_length: measured_rod })
    }
}

//-------------------------------------------------------------------------------------------------
