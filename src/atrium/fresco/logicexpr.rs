// logicexpr.rs -----------------------------------------------------------------------------------
use crate::flux::{ FieldExp, FieldImp, IFluxExportSource, IFluxImportSink, IFluxImportSource };
use crate::fresco::BaseExpr;
use core::any::Any;

// Logical expression nodes with indexed operands and Boolean operation descriptors.

//-------------------------------------------------------------------------------------------------

#[derive( Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum LogicOp
{
    #[default]
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    Not,
}

//-------------------------------------------------------------------------------------------------

impl LogicOp
{
    pub fn  AsStr( &self) -> &'static str
    {
        match self
        {
            Self::Eq => "==",
            Self::Ne => "!=",
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
            Self::And => "and",
            Self::Or => "or",
            Self::Not => "!",
        }
    }

    // Construct from string
    pub fn  FromStr( s: &str) -> Option< Self>
    {
        match s
        {
            "==" | "=" => Some( Self::Eq),
            "!=" => Some( Self::Ne),
            "<" => Some( Self::Lt),
            "<=" => Some( Self::Le),
            ">" => Some( Self::Gt),
            ">=" => Some( Self::Ge),
            "and" | "AND" => Some( Self::And),
            "or" | "OR" => Some( Self::Or),
            "!" | "not" | "NOT" => Some( Self::Not),
            _ => None,
        }
    }

    // Set from string
    fn SetFromStr( &mut self, s: &str) -> bool
    {
        if let Some( op) = Self::FromStr( s)
        {
            *self = op;
            return true;
        }
        false
    }
}

//-------------------------------------------------------------------------------------------------

impl IFluxExportSource for LogicOp
{
    // Expose fields to the Flux export sink
    fn  FetchFieldExp< 'a>( &self, field: &mut FieldExp< 'a>)
    {
        *field = FieldExp::Str( self.AsStr());
    }
}

//-------------------------------------------------------------------------------------------------

impl IFluxImportSource for LogicOp
{
    // Expose writable fields to the Flux importer
    fn  FetchFieldImp< 'a>( &'a mut self, field: &mut FieldImp< 'a>)
    {
        *field = FieldImp::FluxSink( self);
    }
}

//-------------------------------------------------------------------------------------------------

impl IFluxImportSink for LogicOp
{
    // Import the supplied Flux field descriptor
    fn  FromFieldImp( &mut self, field: FieldImp) -> bool
    {
        match field
        {
            FieldImp::Str( s) => self.SetFromStr( s),
            FieldImp::String( s) => self.SetFromStr( s),
            _ => false,
        }
    }
}

//-------------------------------------------------------------------------------------------------

/// Expression node holding a Boolean operation and operand repository IDs.
#[derive( Clone)]
pub struct LogicExpr
{
    _Op:    LogicOp,
    _Left:  u32,
    _Right: u32,
}

//-------------------------------------------------------------------------------------------------

impl LogicExpr
{
    // Construct LogicExpr
    pub fn  New( op: LogicOp, left: impl Into< u32>, right: impl Into< u32>) -> Self
    {
        Self {
            _Op:    op,
            _Left:  left.into(),
            _Right: right.into(),
        }
    }

    // Construct a unary logical expression
    pub fn  Unary( op: LogicOp, operand: impl Into< u32>) -> Self
    {
        Self {
            _Op:    op,
            _Left:  operand.into(),
            _Right: u32::MAX,
        }
    }

    pub fn  IsUnary( &self) -> bool
    { self._Right == u32::MAX }

    pub fn  Op( &self) -> LogicOp
    { self._Op }

    pub fn  Left( &self) -> u32
    { self._Left }

    pub fn  Right( &self) -> u32
    { self._Right }
}

//-------------------------------------------------------------------------------------------------

impl BaseExpr for LogicExpr
{
    // Clone the value behind its boxed interface
    fn  CloneBox( &self) -> Box< dyn BaseExpr>
    { Box::new( self.clone()) }

    fn View( &self) -> Option< crate::fresco::ExprView< '_>>
    {
        return Some( crate::fresco::ExprView::Logic { op: self.Op(), left: self.Left(), right: self.Right() });
    }

    fn  Any( &self) -> &dyn Any
    { self }
}

//-------------------------------------------------------------------------------------------------

crate::ImplFluxSourceTyped!( LogicExpr, "LogicExpr", _Op, _Left, _Right);

//-------------------------------------------------------------------------------------------------
