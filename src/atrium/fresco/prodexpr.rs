// prodexpr.rs ------------------------------------------------------------------------------------
use crate::fresco::{ BaseExpr, PolyExpr };
use crate::silo::Buff;
use core::any::Any;

// Product/quotient expression nodes over repository-owned operand IDs.

//-------------------------------------------------------------------------------------------------

/// Product/quotient expression backed by common and flipped operand IDs.
#[derive( Clone)]
pub struct ProdExpr
{
    _Poly: PolyExpr,
}

//-------------------------------------------------------------------------------------------------

impl ProdExpr
{
    // Construct ProdExpr
    pub fn  New( children: Buff< u32>, numerCount: u32) -> Self
    {
        Self { _Poly: PolyExpr::FromParts( numerCount, children) }
    }

    pub fn  Poly( &self) -> &PolyExpr
    { &self._Poly }
}

//-------------------------------------------------------------------------------------------------

impl BaseExpr for ProdExpr
{
    // Clone the value behind its boxed interface
    fn  CloneBox( &self) -> Box< dyn BaseExpr>
    { Box::new( self.clone()) }

    fn View( &self) -> Option< crate::fresco::ExprView< '_>>
    { return Some( crate::fresco::ExprView::Prod( self.Poly().into())); }

    fn  Any( &self) -> &dyn Any
    { self }
}

//-------------------------------------------------------------------------------------------------

crate::ImplFluxSourceTyped!( ProdExpr, "ProdExpr", _Poly);

//-------------------------------------------------------------------------------------------------
