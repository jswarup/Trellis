// funcexpr.rs ------------------------------------------------------------------------------------
use crate::fresco::BaseExpr;
use core::any::Any;

// Named single-argument function expression nodes and their Flux adapters.

//-------------------------------------------------------------------------------------------------

/// Expression node holding a function name and its argument's repository ID.
#[derive( Clone)]
pub struct FuncExpr
{
    _Name: String,
    _Arg:  u32,
}

//-------------------------------------------------------------------------------------------------

impl FuncExpr
{
    // Construct FuncExpr
    pub fn  New( name: String, arg: impl Into< u32>) -> Self
    {
        Self {
            _Name: name,
            _Arg:  arg.into(),
        }
    }

    pub fn  Name( &self) -> &str
    { &self._Name }

    pub fn  Arg( &self) -> u32
    { self._Arg }
}

//-------------------------------------------------------------------------------------------------

impl BaseExpr for FuncExpr
{
    // Clone the value behind its boxed interface
    fn  CloneBox( &self) -> Box< dyn BaseExpr>
    { Box::new( self.clone()) }

    fn View( &self) -> Option< crate::fresco::ExprView< '_>>
    { return Some( crate::fresco::ExprView::Func { name: self.Name(), arg: self.Arg() }); }

    fn  Any( &self) -> &dyn Any
    { self }
}

//-------------------------------------------------------------------------------------------------

crate::ImplFluxSourceTyped!( FuncExpr, "FuncExpr", _Name, _Arg);

//-------------------------------------------------------------------------------------------------
