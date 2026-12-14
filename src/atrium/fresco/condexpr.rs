// condexpr.rs ------------------------------------------------------------------------------------
use crate::fresco::BaseExpr;
use core::any::Any;

// Conditional expression nodes referencing predicate, true, and false branches by ID.

//-------------------------------------------------------------------------------------------------

/// Expression node holding predicate, true-branch, and false-branch repository IDs.
#[derive( Clone)]
pub struct CondExpr
{
    _Cond:    u32,
    _IfTrue:  u32,
    _IfFalse: u32,
}

//-------------------------------------------------------------------------------------------------

impl CondExpr
{
    // Construct CondExpr
    pub fn  New( cond: impl Into< u32>, ifTrue: impl Into< u32>, ifFalse: impl Into< u32>) -> Self
    {
        Self {
            _Cond:    cond.into(),
            _IfTrue:  ifTrue.into(),
            _IfFalse: ifFalse.into(),
        }
    }

    pub fn  Cond( &self) -> u32
    { self._Cond }

    pub fn  IfTrue( &self) -> u32
    { self._IfTrue }

    pub fn  IfFalse( &self) -> u32
    { self._IfFalse }
}

//-------------------------------------------------------------------------------------------------

impl BaseExpr for CondExpr
{
    // Clone the value behind its boxed interface
    fn  CloneBox( &self) -> Box< dyn BaseExpr>
    { Box::new( self.clone()) }

    fn View( &self) -> Option< crate::fresco::ExprView< '_>>
    { return Some( crate::fresco::ExprView::Cond { condition: self.Cond(), ifTrue: self.IfTrue(), ifFalse: self.IfFalse() }); }

    fn  Any( &self) -> &dyn Any
    { self }
}

//-------------------------------------------------------------------------------------------------

crate::ImplFluxSourceTyped!( CondExpr, "CondExpr", _Cond, _IfTrue, _IfFalse);

//-------------------------------------------------------------------------------------------------
