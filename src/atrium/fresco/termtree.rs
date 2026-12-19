// termtree.rs ------------------------------------------------------------------------------------
use crate::stalks::{ BinNode, BinOp };
use std::fmt;

// Term-node traversal contracts and expression-ID adapters for algebraic trees.

//-------------------------------------------------------------------------------------------------

#[derive( Clone, Debug, Default)]
pub enum Term
{
    #[default]
    Null,
    String( String),
    Real( f64),
}

//-------------------------------------------------------------------------------------------------

impl fmt::Display for Term
{
    // Format the term according to its leaf value
    fn  fmt( &self, formatter: &mut fmt::Formatter< '_>) -> fmt::Result
    {
        match self
        {
            Self::Null => write!( formatter, "Term(Null)"),
            Self::String( value) => write!( formatter, "Term({value})"),
            Self::Real( value) => write!( formatter, "Term({value})"),
        }
    }
}

//-------------------------------------------------------------------------------------------------

impl From< char> for Term
{
    // Convert the source value into the destination representation
    fn  from( value: char) -> Self
    { Self::String( value.to_string()) }
}

//-------------------------------------------------------------------------------------------------

impl From< String> for Term
{
    // Convert the source value into the destination representation
    fn  from( value: String) -> Self
    { Self::String( value) }
}

//-------------------------------------------------------------------------------------------------

impl From< &str> for Term
{
    // Convert the source value into the destination representation
    fn  from( value: &str) -> Self
    { Self::String( value.to_string()) }
}

//-------------------------------------------------------------------------------------------------

impl From< f64> for Term
{
    // Convert the source value into the destination representation
    fn  from( value: f64) -> Self
    { Self::Real( value) }
}

//-------------------------------------------------------------------------------------------------

/// Algebraic term-tree contract for identifying operations and visiting operand nodes.
pub trait ITermNode
{
    fn  ChildrenCount( &self) -> u32;

    fn  Child( &self, index: u32) -> &dyn ITermNode;

    fn  Op( &self) -> BinOp;

    fn  Leaf( &self) -> &Term;
}

//-------------------------------------------------------------------------------------------------

impl ITermNode for Term
{
    fn  ChildrenCount( &self) -> u32
    { 0 }

    fn  Child( &self, _index: u32) -> &dyn ITermNode
    { panic!( "Leaf has no children") }

    fn  Op( &self) -> BinOp
    { BinOp::None }

    fn  Leaf( &self) -> &Term
    { self }
}

//-------------------------------------------------------------------------------------------------

impl< T: ITermNode + ?Sized> ITermNode for &T
{
    fn  ChildrenCount( &self) -> u32
    { ( **self).ChildrenCount() }

    fn  Child( &self, index: u32) -> &dyn ITermNode
    { ( **self).Child( index) }

    fn  Op( &self) -> BinOp
    { ( **self).Op() }

    fn  Leaf( &self) -> &Term
    { ( **self).Leaf() }
}

//-------------------------------------------------------------------------------------------------

pub type TermBinNode< L, R> = BinNode< L, R>;

//-------------------------------------------------------------------------------------------------

impl< L: ITermNode, R: ITermNode> ITermNode for BinNode< L, R>
{
    fn  ChildrenCount( &self) -> u32
    { 2 }

    fn  Child( &self, index: u32) -> &dyn ITermNode
    {
        match index
        {
            0 => &self._Left,
            1 => &self._Right,
            _ => panic!( "Term child index out of bounds"),
        }
    }

    fn  Op( &self) -> BinOp
    { self._Op }

    fn  Leaf( &self) -> &Term
    {
        static NULL_TERM: Term = Term::Null;
        &NULL_TERM
    }
}

//-------------------------------------------------------------------------------------------------

/// Adapter contract for exposing a value through the term-node interface.
pub trait AsTermNode
{
    type Node: ITermNode;

    // Term node
    fn  TermNode( self) -> Self::Node;
}

//-------------------------------------------------------------------------------------------------

impl< T: ITermNode> AsTermNode for T
{
    type Node = T;

    // Term node
    fn  TermNode( self) -> Self::Node
    { self }
}

//-------------------------------------------------------------------------------------------------

impl AsTermNode for char
{
    type Node = Term;

    // Term node
    fn  TermNode( self) -> Self::Node
    { Term::from( self) }
}

//-------------------------------------------------------------------------------------------------

impl AsTermNode for &str
{
    type Node = Term;

    // Term node
    fn  TermNode( self) -> Self::Node
    { Term::from( self) }
}

//-------------------------------------------------------------------------------------------------

impl AsTermNode for String
{
    type Node = Term;

    // Term node
    fn  TermNode( self) -> Self::Node
    { Term::from( self) }
}

//-------------------------------------------------------------------------------------------------

impl AsTermNode for f64
{
    type Node = Term;

    // Term node
    fn  TermNode( self) -> Self::Node
    { Term::from( self) }
}

//-------------------------------------------------------------------------------------------------

#[macro_export]
macro_rules! TermTree {
    ( @leaf $( $leaf:tt )+) => {{
        use $crate::fresco::AsTermNode;
        ($( $leaf )+).TermNode()
    }};
    ($( $tree:tt )+) => {
        $crate::NodeTree!( @parse TermTree, $( $tree )+)
    };
}

//-------------------------------------------------------------------------------------------------
