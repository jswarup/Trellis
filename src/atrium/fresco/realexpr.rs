// realexpr.rs ------------------------------------------------------------------------------------
use crate::fresco::BaseExpr;
use core::any::Any;

// Scalar real-constant expression nodes and their serialization adapters.

//-------------------------------------------------------------------------------------------------

/// Scalar constant expression storing one real value.
#[derive( Clone)]
pub struct RealExpr
{
    _Value: f64,
}

//-------------------------------------------------------------------------------------------------

impl RealExpr
{
    // Construct RealExpr
    pub fn  New( value: f64) -> Self
    { Self { _Value: value } }

    pub fn  Value( &self) -> f64
    { self._Value }

    pub fn  SetValue( &mut self, value: f64)
    { self._Value = value; }
}

//-------------------------------------------------------------------------------------------------

impl BaseExpr for RealExpr
{
    // Clone the value behind its boxed interface
    fn  CloneBox( &self) -> Box< dyn BaseExpr>
    { Box::new( self.clone()) }

    fn View( &self) -> Option< crate::fresco::ExprView< '_>>
    { return Some( crate::fresco::ExprView::Real( self.Value())); }

    fn  Any( &self) -> &dyn Any
    { self }
}

//-------------------------------------------------------------------------------------------------

crate::ImplFluxSourceTyped!( RealExpr, "RealExpr", _Value);

//-------------------------------------------------------------------------------------------------
