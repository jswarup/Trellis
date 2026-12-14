// arith.rs ---------------------------------------------------------------------------------------
use crate::metron::{ Lit, SatLimits, UnknownReason };
use crate::silo::{ Arr, Buff, Stash, USeg };

// Exact integer difference constraints, active graph edges, and reusable theory-solver storage.

//-------------------------------------------------------------------------------------------------

/// Sentinel variable index representing the distinguished zero node in difference constraints.
pub const K_ZERO_INT_VAR: u32 = u32::MAX;

/// Exact integer difference constraint `x - y <= bound` guarded by a signed SAT literal.
///
/// When `lit` is true in a Boolean assignment, `x - y <= bound` is enforced.
/// When `lit` is false, its integer negation `y - x <= -bound - 1` is enforced.
#[derive( Copy, Clone, Debug, PartialEq, Eq)]
pub struct DiffConstraint
{
    pub _X:     u32,
    pub _Y:     u32,
    pub _Bound: i128,
    pub _Lit:   Lit,
}

impl DiffConstraint
{
    // Complement bound
    pub fn  ComplementBound( bound: i128) -> i128
    {
        // -1 - bound is representable even when bound is i128::MIN.
        return -1i128 - bound;
    }

    // Strict bound
    pub fn  StrictBound( bound: i128) -> Option< i128>
    {
        return bound.checked_sub( 1);
    }

    // Validate the supplied data and limits
    pub(crate) fn  Validate( &self, ints: u32, bools: u32) -> Result< (), crate::metron::SmtPrepError>
    {
        use crate::metron::{ SatPrepError, SmtPrepError };

        let     check = |var| {
            if var != K_ZERO_INT_VAR && var >= ints
            {
                return Err( SmtPrepError::InvalidIntVar { var, num_vars: ints });
            }
            return Ok( ());
        };
        check( self._X)?;
        check( self._Y)?;
        let     var = self._Lit.Var().Index();
        if var >= bools || !self._Lit.Var().IsValid()
        {
            return Err( SatPrepError::InvalidVar { var, num_vars: bools }.into());
        }
        return Ok( ());
    }
}

/// Directed difference-constraint edge activated by the current Boolean assignment.
#[derive( Copy, Clone)]
struct ActiveEdge
{
    _From: u32,
    _To:   u32,
    _W:    i128,
    _Lit:  Lit,
}

#[derive( Clone, Debug, PartialEq, Eq)]
pub enum ArithResult
{
    Sat( Buff< i128>),
    Conflict( Buff< Lit>),
    Unknown( UnknownReason),
    Overflow,
    InvalidInput( crate::metron::SmtPrepError),
}

//-------------------------------------------------------------------------------------------------

/// Exclusive workspace for checking conjunctions of integer difference bounds via Bellman-Ford.
pub struct ArithWorkspace
{
    _Edges: Stash< ActiveEdge>,
}

impl Default for ArithWorkspace
{
    // Construct the default ArithWorkspace
    fn  default() -> Self { return Self::New(); }
}

impl ArithWorkspace
{
    // Construct ArithWorkspace
    pub fn  New() -> Self
    {
        return Self {
            _Edges: Stash::New(),
        };
    }

    // Node index
    fn  NodeIndex( var: u32) -> u32
    {
        return if var == K_ZERO_INT_VAR { 0 } else { var + 1 };
    }

    // Check the current input and operation state
    pub fn  Check(
        &mut self,
        numIntVars:  u32,
        constraints: Arr< '_, DiffConstraint>,
        boolModel:   Arr< '_, bool>,
    ) -> ArithResult
    {
        return self.CheckWithLimits( numIntVars, constraints, boolModel, &SatLimits::default());
    }

    // Check with limits
    pub fn  CheckWithLimits(
        &mut self,
        numIntVars:  u32,
        constraints: Arr< '_, DiffConstraint>,
        boolModel:   Arr< '_, bool>,
        limits:      &SatLimits< '_>,
    ) -> ArithResult
    {
        self._Edges.Clear();
        if let Some( reason) = limits.CheckInterrupt()
        {
            return ArithResult::Unknown( reason);
        }
        if numIntVars > crate::metron::SmtProblem::K_MAX_INT_VARS
        {
            return ArithResult::InvalidInput( crate::metron::SmtPrepError::IntVarLimitExceeded);
        }
        let     cCount = constraints.Size();
        let     mut i = 0u32;
        while i < cCount
        {
            if i & 255 == 0 && let Some( reason) = limits.CheckInterrupt()
            {
                return ArithResult::Unknown( reason);
            }
            let     c = constraints[i];
            if let Err( error) = c.Validate( numIntVars, boolModel.Size())
            {
                return ArithResult::InvalidInput( error);
            }
            let     varVal = boolModel[c._Lit.Var().Index()];
            let     litTrue = if c._Lit.IsNeg() { !varVal } else { varVal };
            let     nx = Self::NodeIndex( c._X);
            let     ny = Self::NodeIndex( c._Y);
            if litTrue
            {
                // x - y <= bound  =>  edge y -> x with weight bound
                self._Edges.Push( ActiveEdge {
                    _From: ny,
                    _To:   nx,
                    _W:    c._Bound,
                    _Lit:  c._Lit,
                });
            }
            else
            {
                // !(x - y <= bound)  <=>  y - x <= -bound - 1  =>  edge x -> y
                let     negBound = DiffConstraint::ComplementBound( c._Bound);
                self._Edges.Push( ActiveEdge {
                    _From: nx,
                    _To:   ny,
                    _W:    negBound,
                    _Lit:  c._Lit.Negated(),
                });
            }
            i += 1;
        }

        let     nodeCount = numIntVars + 1;
        let     mut dist = Buff::FromDispenser( nodeCount, |_| 0i128);
        let     mut predEdge = Buff::FromDispenser( nodeCount, |_| u32::MAX);
        let     edgeCount = self._Edges.Size();

        let     mut updatedNode = u32::MAX;
        let     mut pass = 0u32;
        while pass < nodeCount
        {
            let     mut changed = false;
            updatedNode = u32::MAX;
            let     mut eIdx = 0u32;
            while eIdx < edgeCount
            {
                if eIdx & 255 == 0 && let Some( reason) = limits.CheckInterrupt()
                {
                    return ArithResult::Unknown( reason);
                }
                let     e = self._Edges[eIdx];
                let     Some( cand) = dist[e._From].checked_add( e._W) else {
                    return ArithResult::Overflow;
                };
                if cand < dist[e._To]
                {
                    dist[e._To] = cand;
                    predEdge[e._To] = eIdx;
                    updatedNode = e._To;
                    changed = true;
                }
                eIdx += 1;
            }
            if !changed
            {
                break;
            }
            pass += 1;
        }

        if pass == nodeCount && updatedNode != u32::MAX
        {
            // Walk nodeCount steps backwards to guarantee we are inside the negative cycle.
            let     mut cur = updatedNode;
            let     mut interrupt = None;
            USeg::FromLen( nodeCount).Span( |step| {
                if step & 255 == 0
                {
                    interrupt = limits.CheckInterrupt();
                    if interrupt.is_some()
                    {
                        return false;
                    }
                }
                let     eIdx = predEdge[cur];
                if eIdx != u32::MAX
                {
                    cur = self._Edges[eIdx]._From;
                }
                return true;
            });
            if let Some( reason) = interrupt
            {
                return ArithResult::Unknown( reason);
            }

            let     start = cur;
            let     mut conflict = Stash::< Lit>::New();
            loop
            {
                if conflict.Size() & 255 == 0 && let Some( reason) = limits.CheckInterrupt()
                {
                    return ArithResult::Unknown( reason);
                }
                let     eIdx = predEdge[cur];
                if eIdx == u32::MAX
                {
                    break;
                }
                let     e = self._Edges[eIdx];
                conflict.Push( e._Lit);
                cur = e._From;
                if cur == start || conflict.Size() > edgeCount
                {
                    break;
                }
            }
            if let Some( reason) = limits.CheckInterrupt()
            {
                return ArithResult::Unknown( reason);
            }
            return ArithResult::Conflict( conflict.IntoBuff());
        }

        let     zeroPotential = dist[0];
        let     mut values = Stash::< i128>::WithCapacity( numIntVars);
        let     mut v = 0u32;
        while v < numIntVars
        {
            if v & 255 == 0 && let Some( reason) = limits.CheckInterrupt()
            {
                return ArithResult::Unknown( reason);
            }
            let     Some( val) = dist[v + 1].checked_sub( zeroPotential) else {
                return ArithResult::Overflow;
            };
            values.Push( val);
            v += 1;
        }
        if let Some( reason) = limits.CheckInterrupt()
        {
            return ArithResult::Unknown( reason);
        }
        return ArithResult::Sat( values.IntoBuff());
    }
}

//-------------------------------------------------------------------------------------------------
