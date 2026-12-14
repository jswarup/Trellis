// quasi.rs ---------------------------------------------------------------------------------------
use super::DerivedAggregate;
use crate::fresco::{ ExprRepos, ExprView, LogicOp, PublishLimits };
use crate::silo::{ Arr, Buff, MutArr, Stash, USeg };

// Quasi model assembly from named inputs, intermediate terms, and canonical expressions.

//-------------------------------------------------------------------------------------------------

#[derive( Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind
{
    Unseen,
    Visiting,
    Number,
    Parameter,
    Dynamic,
}

/// Quasi graph-node record linking a source expression, node kind, and canonical output.
#[derive( Clone, Copy)]
struct Node
{
    _Source:    u32,
    _Kind:      Kind,
    _Output:    u32,
}

/// Owns the indexed graph inputs and aggregate counts used to construct a Quasi model.
struct Inputs
{
    _Params:    u32,
    _Species:   u32,
    _Rates:     u32,
    _Nodes:     Buff< Node>,
}

impl Inputs
{
    // Follow definitions before deciding whether a named parameter really
    // stays fixed. Some Elmer P.* definitions include changing species.
    fn  Resolve( &mut self, repos: &ExprRepos, id: u32, depth: u32) -> Result< Kind, String>
    {
        if depth >= ExprRepos::K_MAX_TREE_DEPTH
        {
            return Err( format!( "Species rate dependency depth exceeded at expression {id}"));
        }
        match self._Nodes[id]._Kind
        {
            Kind::Visiting => return Err( format!( "Cyclic species rate dependency at expression {id}")),
            Kind::Unseen => {}
            kind => return Ok( kind),
        }
        self._Nodes[id]._Kind = Kind::Visiting;
        let     mut source = id;
        let     kind = match repos.Inspect( id).map_err( |e| e.to_string())?
        {
            ExprView::Real( _) => Kind::Number,
            ExprView::Var( var) =>
            {
                let     attr = repos.VarAttrAt( var);
                let     group = attr.AggrIndex();
                let     param = ( group != u32::MAX && group == self._Params)
                    || attr.Name().starts_with( "PM.") || attr.Name().starts_with( "FM.");
                if group != u32::MAX && ( group == self._Species || group == self._Rates)
                {
                    Kind::Dynamic
                }
                else if attr.HasDepExpr()
                {
                    let     body = attr.DepExpr();
                    let     dependency = self.Resolve( repos, body, depth + 1)?;
                    if param && dependency != Kind::Dynamic
                    {
                        Kind::Parameter
                    }
                    else
                    {
                        source = self._Nodes[body]._Source;
                        dependency
                    }
                }
                else if param
                {
                    Kind::Parameter
                }
                else
                {
                    Kind::Dynamic
                }
            }
            ExprView::Sum( poly) | ExprView::Prod( poly) | ExprView::Pow( poly) =>
            {
                let     mut kind = Kind::Number;
                let     mut i = 0;
                while i < poly.SizeChild()
                {
                    kind = kind.max( self.Resolve( repos, poly.Child( i), depth + 1)?);
                    i += 1;
                }
                kind
            }
            ExprView::Func { arg, .. } => self.Resolve( repos, arg, depth + 1)?,
            ExprView::Logic { op, left, right } =>
            {
                let     left = self.Resolve( repos, left, depth + 1)?;
                if op == LogicOp::Not { left } else { left.max( self.Resolve( repos, right, depth + 1)?) }
            }
            ExprView::Cond { condition, ifTrue, ifFalse } => self.Resolve( repos, condition, depth + 1)?
                .max( self.Resolve( repos, ifTrue, depth + 1)?)
                .max( self.Resolve( repos, ifFalse, depth + 1)?),
        };
        self._Nodes[id]._Source = source;
        self._Nodes[id]._Kind = kind;
        return Ok( kind);
    }
}

//-------------------------------------------------------------------------------------------------

/// Accumulates positive and negative expression IDs during canonicalization.
#[derive( Default)]
struct Terms
{
    _Positive:  Stash< u32>,
    _Negative:  Stash< u32>,
}

impl Terms
{
    fn  IsEmpty( &self) -> bool
    {
        return self._Positive.IsEmpty() && self._Negative.IsEmpty();
    }

    // Append an item to the container
    fn  Push( &mut self, id: u32, flip: bool)
    {
        if flip
        {
            self._Negative.Push( id);
        }
        else
        {
            self._Positive.Push( id);
        }
    }

    // Consuming and producing the same flux should share its coefficient.
    fn  ExtractProductSign( &mut self, repos: &mut ExprRepos) -> bool
    {
        let     mut negative = false;
        let     mut extract = |factors: &mut Stash< u32>| {
            factors.USeg().Traverse( |i| {
                if let Ok( ExprView::Real( value)) = repos.Inspect( factors[i]) && value < 0.0
                {
                    negative = !negative;
                    factors[i] = repos.InternRealCreate( -value);
                }
            });
        };
        extract( &mut self._Positive);
        extract( &mut self._Negative);
        return negative;
    }

    // Build the completed value
    fn  Build( &mut self, repos: &mut ExprRepos, product: bool, sort: bool) -> Result< u32, String>
    {
        if self._Positive.Size() == 1 && self._Negative.IsEmpty()
        {
            return Ok( self._Positive[0]);
        }
        if sort
        {
            self._Positive.MutArr().QSort( |a, b| a < b);
            self._Negative.MutArr().QSort( |a, b| a < b);
        }
        let     positive = self._Positive.Arr();
        let     negative = self._Negative.Arr();
        if product
        {
            return Ok( repos.InternProdCreate( positive, negative)?);
        }
        return Ok( repos.InternSumCreate( positive, negative)?);
    }
}

//-------------------------------------------------------------------------------------------------

/// Borrows the repository and owns temporary graph/reference storage during canonicalization.
struct Canon< 'a>
{
    _Repos:         &'a mut ExprRepos,
    _Nodes:         Buff< Node>,
    _Definitions:   Stash< u32>,
    _Assertions:    Stash< u32>,
    _References:    Buff< u32>,
}

// Insert unique
fn  InsertUnique( ids: &mut Stash< u32>, id: u32)
{
    if let Err( pos) = ids.USeg().BinarySearch( |i| ids[i].cmp( &id))
    {
        ids.Push( id);
        USeg::WithLen( pos, ids.Size() - pos - 1).TraverseRev( |i| ids[i + 1] = ids[i]);
        ids[pos] = id;
    }
}

impl Canon< '_>
{
    // Interned IDs identify structurally equal formulas across all rates.
    // Discover the full set before allocating the contiguous aggregate.
    fn  Quasi( &mut self, definition: u32) -> u32
    {
        if self._References.IsEmpty()
        {
            InsertUnique( &mut self._Definitions, definition);
            return definition;
        }
        let     defs = &self._Definitions;
        let     index = defs.USeg().BinarySearch( |i| defs[i].cmp( &definition)).unwrap();
        return self._References[index];
    }

    // Non zero
    fn  NonZero( &mut self, term: u32) -> Result< u32, String>
    {
        let     zero = self._Repos.InternRealCreate( 0.0);
        let     test = self._Repos.InternLogicCreate( LogicOp::Ne, term, zero)?;
        if self._References.IsEmpty()
        {
            InsertUnique( &mut self._Assertions, test);
        }
        return Ok( test);
    }

    // Canonicalize the expression term
    fn  Term( &mut self, id: u32, extract: bool) -> Result< u32, String>
    {
        let     id = self._Nodes[id]._Source;
        let     node = self._Nodes[id];
        let     mut result = node._Output;
        if result == u32::MAX
        {
            result = self.Rewrite( id, node._Kind == Kind::Dynamic)?;
            self._Nodes[id]._Output = result;
        }
        if extract && node._Kind == Kind::Parameter
        {
            return Ok( self.Quasi( result));
        }
        return Ok( result);
    }

    // Rewrite the expression into canonical form
    fn  Rewrite( &mut self, id: u32, dynamic: bool) -> Result< u32, String>
    {
        let     view = self._Repos.Inspect( id).map_err( |e| e.to_string())?;
        let     result = match view
        {
            ExprView::Real( value) => self._Repos.InternRealCreate( value),
            ExprView::Var( var) => self._Repos.InternVarRefCreate( var)?,
            ExprView::Sum( _) | ExprView::Prod( _) =>
            {
                let     product = matches!( view, ExprView::Prod( _));
                let     mut terms = Stash::New();
                self.Flatten( id, product, false, &mut terms)?;
                if product && dynamic
                {
                    let     distributed = self.Distribute( terms.Arr())?;
                    if distributed != u32::MAX
                    {
                        return Ok( distributed);
                    }
                }
                return self.Group( product, terms.Arr(), dynamic);
            }
            ExprView::Pow( poly) =>
            {
                let     (base, exp) = ( poly.Child( 0), poly.Child( 1));
                let     base = self.Term( base, dynamic)?;
                let     exp = self.Term( exp, dynamic)?;
                self._Repos.InternPowerCreate( base, exp)?
            }
            ExprView::Func { name, arg } =>
            {
                let     name = name.to_owned();
                let     arg = self.Term( arg, dynamic)?;
                self._Repos.InternFuncCreate( name, arg)?
            }
            ExprView::Logic { op, left, right } =>
            {
                let     left = self.Term( left, dynamic)?;
                if op == LogicOp::Not
                {
                    self._Repos.InternLogicUnaryCreate( op, left)?
                }
                else
                {
                    let     right = self.Term( right, dynamic)?;
                    self._Repos.InternLogicCreate( op, left, right)?
                }
            }
            ExprView::Cond { condition, ifTrue, ifFalse } =>
            {
                let     condition = self.Term( condition, dynamic)?;
                let     ifTrue = self.Term( ifTrue, dynamic)?;
                let     ifFalse = self.Term( ifFalse, dynamic)?;
                self._Repos.InternCondCreate( condition, ifTrue, ifFalse)?
            }
        };
        return Ok( result);
    }

    // Flatten the nested representation
    fn  Flatten( &self, id: u32, product: bool, flip: bool, terms: &mut Stash< ( u32, bool)>)
        -> Result< (), String>
    {
        let     id = self._Nodes[id]._Source;
        let     poly = match self._Repos.Inspect( id).map_err( |e| e.to_string())?
        {
            ExprView::Sum( poly) if !product => poly,
            // Keep a denominator containing division intact to preserve its domain.
            ExprView::Prod( poly) if product && ( !flip || poly.CommonSize() == poly.SizeChild()) => poly,
            _ =>
            {
                if terms.Size() >= PublishLimits::default()._MaxNodes
                {
                    return Err( "Species rate expansion exceeds the expression node limit".into());
                }
                terms.Push( ( id, flip));
                return Ok( ());
            }
        };
        let     mut i = 0;
        while i < poly.SizeChild()
        {
            self.Flatten( poly.Child( i), product, flip ^ poly.IsFlip( i), terms)?;
            i += 1;
        }
        return Ok( ());
    }

    // Distribute one numerator sum to collect w*a and w*b in w*(a*x + b*y).
    // Leave mixed sums for normalization and avoid expanding a cross product.
    fn  Distribute( &mut self, factors: Arr< '_, ( u32, bool)>) -> Result< u32, String>
    {
        let     mut sum = u32::MAX;
        let     mut hasParam = false;
        factors.USeg().Traverse( |i| {
            let     (id, flip) = factors[i];
            let     kind = self._Nodes[id]._Kind;
            hasParam |= kind == Kind::Parameter;
            if !flip && kind == Kind::Dynamic && matches!( self._Repos.Inspect( id), Ok( ExprView::Sum( _)))
            {
                sum = i;
            }
        });
        if sum == u32::MAX || !hasParam
        {
            return Ok( u32::MAX);
        }
        let     mut addends = Stash::New();
        self.Flatten( factors[sum].0, false, false, &mut addends)?;
        if !addends.USeg().Span( |i| self._Nodes[addends[i].0]._Kind == Kind::Dynamic)
            || addends.Size().saturating_mul( factors.Size()) > PublishLimits::default()._MaxNodes
        {
            return Ok( u32::MAX);
        }
        let     mut product = Stash::WithCapacity( factors.Size());
        factors.USeg().Traverse( |i| {
            if i != sum
            {
                product.Push( factors[i]);
            }
        });
        let     common = product.Size();
        let     mut result = Terms::default();
        let     mut i = 0;
        while i < addends.Size()
        {
            let     (id, flip) = addends[i];
            self.Flatten( id, true, false, &mut product)?;
            result.Push( self.Group( true, product.Arr(), true)?, flip);
            product.Resize( common, |_| unreachable!());
            i += 1;
        }
        return result.Build( self._Repos, false, false);
    }

    // For a product or quotient containing k + x, move the scale into
    // the outer coefficient. A zero k uses unit scale and leaves x intact.
    fn  NormalizeSum( &mut self, id: u32, divisor: bool) -> Result< ( u32, u32), String>
    {
        let     mut terms = Stash::New();
        self.Flatten( id, false, false, &mut terms)?;
        let     (mut fixed, mut varying, hasParam) = self.Split( false, terms.Arr())?;
        let     x = varying.Build( self._Repos, false, false)?;
        if fixed.IsEmpty()
        {
            return Ok( ( u32::MAX, x));
        }
        let     k = fixed.Build( self._Repos, false, true)?;
        if !hasParam
        {
            return Ok( ( u32::MAX, self._Repos.InternAddCreate( k, x)?));
        }
        if divisor && self._References.IsEmpty()
        {
            let     sum = self._Repos.InternAddCreate( k, x)?;
            self.NonZero( sum)?;
        }
        let     nonzero = self.NonZero( k)?;
        let     one = self._Repos.InternRealCreate( 1.0);
        let     scale = self._Repos.InternCondCreate( nonzero, k, one)?;
        let     q = self.Quasi( k);
        let     guard = self.NonZero( q)?;
        let     ratio = self._Repos.InternDivCreate( x, q)?;
        let     normalized = self._Repos.InternAddCreate( one, ratio)?;
        return Ok( ( scale, self._Repos.InternCondCreate( guard, normalized, x)?));
    }

    // Split the expression into operand groups
    fn  Split( &mut self, product: bool, terms: Arr< '_, ( u32, bool)>)
        -> Result< ( Terms, Terms, bool), String>
    {
        let     mut fixed = Terms::default();
        let     mut varying = Terms::default();
        let     mut hasParam = false;
        let     mut i = 0;
        while i < terms.Size()
        {
            let     (id, flip) = terms[i];
            let     kind = self._Nodes[id]._Kind;
            let     (scale, term) = if product && kind == Kind::Dynamic
                && matches!( self._Repos.Inspect( id), Ok( ExprView::Sum( _)))
            {
                self.NormalizeSum( id, flip)?
            }
            else
            {
                ( u32::MAX, self.Term( id, false)?)
            };
            if scale != u32::MAX
            {
                fixed.Push( scale, flip);
                hasParam = true;
            }
            else if product && flip && self._References.IsEmpty()
            {
                self.NonZero( term)?;
            }
            if kind == Kind::Dynamic
            {
                varying.Push( term, flip);
            }
            else
            {
                hasParam |= kind == Kind::Parameter;
                fixed.Push( term, flip);
            }
            i += 1;
        }
        return Ok( ( fixed, varying, hasParam));
    }

    // Group compatible algebraic terms
    fn  Group( &mut self, product: bool, terms: Arr< '_, ( u32, bool)>, dynamic: bool)
        -> Result< u32, String>
    {
        let     (mut fixed, mut varying, hasParam) = self.Split( product, terms)?;
        if !dynamic
        {
            return fixed.Build( self._Repos, product, true);
        }
        if !fixed.IsEmpty()
        {
            if product && hasParam && fixed.ExtractProductSign( self._Repos)
            {
                varying.Push( self._Repos.InternRealCreate( -1.0), false);
            }
            let     factor = fixed.Build( self._Repos, product, true)?;
            varying.Push( if hasParam { self.Quasi( factor) } else { factor }, false);
        }
        return varying.Build( self._Repos, product, false);
    }
}

//-------------------------------------------------------------------------------------------------

// Register the prepared entries
fn  Register( repos: &mut ExprRepos, name: &str, prefix: &str, definitions: Arr< '_, u32>)
    -> Result< u32, String>
{
    if definitions.IsEmpty()
    {
        return Ok( u32::MAX);
    }
    let     names = Buff::FromDispenser( definitions.Size(), |i| format!( "{prefix}{i}"));
    let     aggr = repos.AggregateVarCreate( name, names.Arr()).map_err( |e| e.to_string())?;
    definitions.USeg().Traverse( |i| {
        let     var = repos.SubVarLinear( aggr, i).unwrap();
        repos.SetVarDepExpr( var, definitions[i]).unwrap();
    });
    return Ok( aggr);
}

// Canonicalize the Quasi model definitions and rates
pub(super) fn  Canonize(
    repos:      &mut ExprRepos,
    params:     u32,
    species:    u32,
    rates:      u32,
    mut bodies: MutArr< '_, u32>,
) -> Result< ( DerivedAggregate, DerivedAggregate), String>
{
    let     mut inputs = Inputs {
        _Params:    params,
        _Species:   species,
        _Rates:     rates,
        _Nodes:     Buff::FromDispenser( repos.Size(), |id| Node {
            _Source:    id,
            _Kind:      Kind::Unseen,
            _Output:    u32::MAX,
        }),
    };
    let     mut i = 0;
    while i < bodies.Size()
    {
        if bodies[i] != u32::MAX
        {
            inputs.Resolve( repos, bodies[i], 0)?;
        }
        i += 1;
    }
    let     mut canon = Canon {
        _Repos:         repos,
        _Nodes:         inputs._Nodes,
        _Definitions:   Stash::New(),
        _Assertions:    Stash::New(),
        _References:    Buff::default(),
    };
    i = 0;
    while i < bodies.Size()
    {
        if bodies[i] != u32::MAX
        {
            canon.Term( bodies[i], true)?;
        }
        i += 1;
    }
    let     count = canon._Definitions.Size();
    let     aggr = Register( canon._Repos, "m_QuasiParam", "Q.Q", canon._Definitions.Arr())?;
    let     assertions = Register( canon._Repos, "m_Assertion", "A.A", canon._Assertions.Arr())?;
    canon._References = Buff::FromDispenser( count, |i| {
        let     var = canon._Repos.SubVarLinear( aggr, i).unwrap();
        return canon._Repos.InternVarRefCreate( var).unwrap();
    });
    canon._Nodes.TraverseMut( |node| {
        if node._Kind == Kind::Dynamic
        {
            node._Output = u32::MAX;
        }
    });
    i = 0;
    while i < bodies.Size()
    {
        if bodies[i] != u32::MAX
        {
            bodies[i] = canon.Term( bodies[i], true)?;
        }
        i += 1;
    }
    let     quasi = DerivedAggregate { _VarId: aggr, _Exprs: canon._Definitions.IntoBuff() };
    let     checks = DerivedAggregate { _VarId: assertions, _Exprs: canon._Assertions.IntoBuff() };
    return Ok( ( quasi, checks));
}

//-------------------------------------------------------------------------------------------------
