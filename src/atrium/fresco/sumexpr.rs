// sumexpr.rs -------------------------------------------------------------------------------------
use crate::fresco::{ BaseExpr, PolyExpr };
use crate::silo::Buff;
use core::any::Any;

// Sum/difference expression nodes over repository-owned operand IDs.

//-------------------------------------------------------------------------------------------------

/// Sum/difference expression backed by common and flipped operand IDs.
#[derive( Clone)]
pub struct SumExpr
{
    _Poly: PolyExpr,
}

//-------------------------------------------------------------------------------------------------

impl SumExpr
{
    // Construct SumExpr
    pub fn  New( children: Buff< u32>, addCount: u32) -> Self
    {
        Self { _Poly: PolyExpr::FromParts( addCount, children) }
    }

    pub fn  Poly( &self) -> &PolyExpr
    { &self._Poly }
}

//-------------------------------------------------------------------------------------------------

impl BaseExpr for SumExpr
{
    // Clone the value behind its boxed interface
    fn  CloneBox( &self) -> Box< dyn BaseExpr>
    { Box::new( self.clone()) }

    fn View( &self) -> Option< crate::fresco::ExprView< '_>>
    { return Some( crate::fresco::ExprView::Sum( self.Poly().into())); }

    fn  Any( &self) -> &dyn Any
    { self }
}

//-------------------------------------------------------------------------------------------------

crate::ImplFluxSourceTyped!( SumExpr, "SumExpr", _Poly);

//-------------------------------------------------------------------------------------------------
