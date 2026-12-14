// powexpr.rs -------------------------------------------------------------------------------------
use crate::fresco::{ BaseExpr, PolyExpr };
use crate::silo::Buff;
use core::any::Any;

// Power expression nodes over repository-owned operand IDs.

//-------------------------------------------------------------------------------------------------

/// Power expression backed by repository operand IDs.
#[derive( Clone)]
pub struct PowExpr
{
    _Poly: PolyExpr,
}

//-------------------------------------------------------------------------------------------------

impl PowExpr
{
    // Construct PowExpr
    pub fn  New( children: Buff< u32>, baseCount: u32) -> Self
    {
        Self { _Poly: PolyExpr::FromParts( baseCount, children) }
    }

    pub fn  Poly( &self) -> &PolyExpr
    { &self._Poly }
}

//-------------------------------------------------------------------------------------------------

impl BaseExpr for PowExpr
{
    // Clone the value behind its boxed interface
    fn  CloneBox( &self) -> Box< dyn BaseExpr>
    { Box::new( self.clone()) }

    fn View( &self) -> Option< crate::fresco::ExprView< '_>>
    { return Some( crate::fresco::ExprView::Pow( self.Poly().into())); }

    fn  Any( &self) -> &dyn Any
    { self }
}

//-------------------------------------------------------------------------------------------------

crate::ImplFluxSourceTyped!( PowExpr, "PowExpr", _Poly);

//-------------------------------------------------------------------------------------------------
