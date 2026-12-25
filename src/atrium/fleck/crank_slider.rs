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
        if !( rodLength + crankRadius).is_finite() || rodLength + crankRadius == rodLength
        {
            return Err( "Crank travel cannot be resolved in model coordinates".into());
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
        let     x = self._CrankRadius * cos;
        let     y = self._CrankRadius * sin;
        // Factor the difference of squares and scale by the rod length before multiplying.
        let     gap = ( self._RodLength - y.abs()) / self._RodLength;
        let     dx = self._RodLength * ( gap * ( 1.0 + y.abs() / self._RodLength)).sqrt();
        let     piston = if x < 0.0
        {
            // Rationalize the subtraction near the inner dead centre.
            let     ratio = ( self._RodLength + self._CrankRadius) / ( dx - x);
            ( self._RodLength - self._CrankRadius) * ratio
        }
        else
        {
            x + dx
        };
        let     measured = ( piston - x).hypot( y);
        if !piston.is_finite() || !measured.is_finite()
        {
            return Err( "Crank position exceeds model coordinates".into());
        }
        Ok( CrankSliderSample { angle_rad: angleRad, crank_pin_x: x, crank_pin_y: y, piston_x: piston, rod_length: measured })
    }
}

//-------------------------------------------------------------------------------------------------
