// sat.rs -----------------------------------------------------------------------------------------
use crate::silo::{ Arr, Buff, Stash, USeg };
use core::fmt;
use std::sync::atomic::{ AtomicBool, Ordering };
use std::time::Instant;

// Boolean clauses, watched-literal propagation, bounded search, and SAT diagnostics.

//-------------------------------------------------------------------------------------------------

/// Boolean variable identifier in a `SatProblem`.
#[derive( Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SatVar( pub u32);

impl SatVar
{
    pub const K_INVALID: u32 = u32::MAX;

    // Construct the invalid identifier sentinel
    pub fn  Invalid() -> Self { return Self( Self::K_INVALID); }
    pub fn  IsValid( self) -> bool { return self.0 < SatProblem::K_DEFAULT_MAX_VARS; }

    // Resolve a shared indexed element
    pub fn  Index( self) -> u32 { return self.0; }
}

//-------------------------------------------------------------------------------------------------

/// Signed Boolean literal (`(var << 1) | sign_bit`, where bit 0 = 1 means negated).
#[derive( Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Lit( pub u32);

impl Lit
{
    // Construct a positive SAT literal
    pub fn  Pos( var: SatVar) -> Self
    {
        return Self::FromVar( var, false);
    }

    // Negate the operand
    pub fn  Neg( var: SatVar) -> Self
    {
        return Self::FromVar( var, true);
    }

    // Construct from variable
    pub fn  FromVar( var: SatVar, negated: bool) -> Self
    {
        // Never let the sign-bit shift turn an invalid ID into an existing variable.
        let     index = var.0.min( u32::MAX >> 1);
        return Self( ( index << 1) | u32::from( negated));
    }

    // Read the encoded literal bits
    pub fn  Raw( self) -> u32 { return self.0; }

    // Resolve the literal variable
    pub fn  Var( self) -> SatVar { return SatVar( self.0 >> 1); }
    pub fn  IsNeg( self) -> bool { return ( self.0 & 1) != 0; }

    // Invert the literal polarity
    pub fn  Negated( self) -> Self { return Self( self.0 ^ 1); }
}

//-------------------------------------------------------------------------------------------------

/// Start/count record locating one clause within contiguous literal storage.
#[derive( Copy, Clone, Debug, PartialEq, Eq)]
pub struct ClauseRange
{
    pub _Start: u32,
    pub _Len:   u32,
}

//-------------------------------------------------------------------------------------------------

#[derive( Copy, Clone, Debug, PartialEq, Eq)]
pub enum SatPrepError
{
    VarLimitExceeded,
    ClauseLimitExceeded,
    LiteralLimitExceeded,
    InvalidVar { var: u32, num_vars: u32 },
    ArithmeticOverflow,
}

impl fmt::Display for SatPrepError
{
    // Format Boolean problem preparation errors
    fn  fmt( &self, f: &mut fmt::Formatter< '_>) -> fmt::Result
    {
        return match self
        {
            Self::VarLimitExceeded => write!( f, "SAT variable limit exceeded"),
            Self::ClauseLimitExceeded => write!( f, "SAT clause limit exceeded"),
            Self::LiteralLimitExceeded => write!( f, "SAT literal limit exceeded"),
            Self::InvalidVar { var, num_vars } =>
                write!( f, "Invalid SAT variable {} (problem has {} variables)", var, num_vars),
            Self::ArithmeticOverflow => write!( f, "SAT problem size arithmetic overflow"),
        };
    }
}

//-------------------------------------------------------------------------------------------------

#[derive( Copy, Clone, Debug, PartialEq, Eq)]
pub enum UnknownReason
{
    DecisionBudgetExceeded,
    PropagationBudgetExceeded,
    Cancelled,
    DeadlineExceeded,
    ArithmeticOverflow,
    ClauseInsertion( SatPrepError),
    InvalidTheoryInput,
}

/// Search-counter record reporting Boolean propagation, decisions, and conflicts.
#[derive( Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SatStats
{
    pub _Decisions:    u64,
    pub _Propagations: u64,
    pub _Conflicts:    u64,
}

/// Resource-limit record bounding SAT search work.
#[derive( Clone, Debug)]
pub struct SatLimits< 'a>
{
    pub _MaxDecisions:    u64,
    pub _MaxPropagations: u64,
    pub _Deadline:        Option< Instant>,
    pub _Cancel:          Option< &'a AtomicBool>,
}

impl Default for SatLimits< '_>
{
    // Construct the default SatLimits
    fn  default() -> Self
    {
        return Self {
            _MaxDecisions:    1_000_000,
            _MaxPropagations: 10_000_000,
            _Deadline:        None,
            _Cancel:          None,
        };
    }
}

impl SatLimits< '_>
{
    // Check interrupt
    pub(crate) fn  CheckInterrupt( &self) -> Option< UnknownReason>
    {
        if let Some( cancel) = self._Cancel
            && cancel.load( Ordering::Relaxed)
        {
            return Some( UnknownReason::Cancelled);
        }
        if let Some( deadline) = self._Deadline
            && Instant::now() >= deadline
        {
            return Some( UnknownReason::DeadlineExceeded);
        }
        return None;
    }
}

#[derive( Clone, Debug, PartialEq, Eq)]
pub enum SatResult
{
    Sat( Buff< bool>),
    Unsat,
    Unknown
    {
        _Reason: UnknownReason,
        _Stats:  SatStats,
    },
}

//-------------------------------------------------------------------------------------------------

/// Contiguous CNF problem store. Supports transactional clause appends between solves.
pub struct SatProblem
{
    _NumVars:        u32,
    _Literals:       Stash< Lit>,
    _Clauses:        Stash< ClauseRange>,
    _HasEmptyClause: bool,
    _MaxVars:        u32,
    _MaxClauses:     u32,
    _MaxLiterals:    u32,
}

impl Default for SatProblem
{
    // Construct the default SatProblem
    fn  default() -> Self { return Self::New(); }
}

impl SatProblem
{
    pub const K_DEFAULT_MAX_VARS:     u32 = 1 << 24;
    pub const K_DEFAULT_MAX_CLAUSES:  u32 = 1 << 26;
    pub const K_DEFAULT_MAX_LITERALS: u32 = 1 << 28;

    // Construct SatProblem
    pub fn  New() -> Self
    {
        return Self {
            _NumVars:        0,
            _Literals:       Stash::New(),
            _Clauses:        Stash::New(),
            _HasEmptyClause: false,
            _MaxVars:        Self::K_DEFAULT_MAX_VARS,
            _MaxClauses:     Self::K_DEFAULT_MAX_CLAUSES,
            _MaxLiterals:    Self::K_DEFAULT_MAX_LITERALS,
        };
    }

    // Construct with variables
    pub fn  WithVars( numVars: u32) -> Result< Self, SatPrepError>
    {
        if numVars > Self::K_DEFAULT_MAX_VARS
        {
            return Err( SatPrepError::VarLimitExceeded);
        }
        let     mut prob = Self::New();
        prob._NumVars = numVars;
        return Ok( prob);
    }

    // Set limits
    pub fn  SetLimits( &mut self, maxVars: u32, maxClauses: u32, maxLiterals: u32)
    {
        self._MaxVars = maxVars.min( Self::K_DEFAULT_MAX_VARS);
        self._MaxClauses = maxClauses;
        self._MaxLiterals = maxLiterals;
    }

    pub fn  VarCount( &self) -> u32 { return self._NumVars; }
    pub fn  ClauseCount( &self) -> u32 { return self._Clauses.Size(); }

    // Literal count
    pub fn  LiteralCount( &self) -> u32 { return self._Literals.Size(); }
    pub fn  HasEmptyClause( &self) -> bool { return self._HasEmptyClause; }

    pub fn  ClauseLits( &self, clauseIdx: u32) -> Arr< '_, Lit>
    {
        let     r = self._Clauses[clauseIdx];
        return self._Literals.Arr().Slice( r._Start, r._Len);
    }

    // Construct variable
    pub fn  NewVar( &mut self) -> Result< SatVar, SatPrepError>
    {
        if self._NumVars >= self._MaxVars
        {
            return Err( SatPrepError::VarLimitExceeded);
        }
        let     v = SatVar( self._NumVars);
        self._NumVars += 1;
        return Ok( v);
    }

    // Resolve the literal variable
    pub fn  Var( &self, index: u32) -> Result< SatVar, SatPrepError>
    {
        if index >= self._NumVars
        {
            return Err( SatPrepError::InvalidVar { var: index, num_vars: self._NumVars });
        }
        return Ok( SatVar( index));
    }

    // Add the Boolean assertion to the problem
    pub fn  Assert( &mut self, lit: Lit) -> Result< (), SatPrepError>
    {
        return self.AddClause( Arr::from( &[lit]));
    }

    /// Encode the complete gate or roll back all its clauses. The caller owns z.
    pub fn  EncodeAnd( &mut self, z: Lit, a: Lit, b: Lit) -> Result< (), SatPrepError>
    {
        let     clauses = self.ClauseCount();
        let     literals = self.LiteralCount();
        let     result = self.AddClause( Arr::from( &[z.Negated(), a]))
            .and_then( |()| self.AddClause( Arr::from( &[z.Negated(), b])))
            .and_then( |()| self.AddClause( Arr::from( &[a.Negated(), b.Negated(), z])));
        if result.is_err()
        {
            self._Clauses.Resize( clauses, |_| unreachable!());
            self._Literals.Resize( literals, |_| unreachable!());
        }
        return result;
    }

    // Encode or
    pub fn  EncodeOr( &mut self, z: Lit, a: Lit, b: Lit) -> Result< (), SatPrepError>
    {
        return self.EncodeAnd( z.Negated(), a.Negated(), b.Negated());
    }

    /// Appends a clause (`or` of `lits`). Validates all variables and limits before mutating.
    /// Duplicate literals are removed deterministically; tautological clauses (`x` and `!x`)
    /// are omitted; an empty normalized clause marks the formula unsatisfiable.
    pub fn  AddClause( &mut self, lits: Arr< '_, Lit>) -> Result< (), SatPrepError>
    {
        let     inLen = lits.Size();
        let     mut normalized = Stash::< Lit>::WithCapacity( inLen);
        let     mut isTautology = false;

        let     mut i = 0u32;
        while i < inLen
        {
            let     lit = lits[i];
            let     varIdx = lit.Var().Index();
            if varIdx >= self._NumVars
            {
                return Err( SatPrepError::InvalidVar {
                    var:      varIdx,
                    num_vars: self._NumVars,
                });
            }
            if !isTautology
            {
                let     neg = lit.Negated();
                let     mut dup = false;
                let     mut j = 0u32;
                let     normLen = normalized.Size();
                while j < normLen
                {
                    let     existing = normalized[j];
                    if existing == neg
                    {
                        isTautology = true;
                        break;
                    }
                    if existing == lit
                    {
                        dup = true;
                        break;
                    }
                    j += 1;
                }
                if !isTautology && !dup
                {
                    normalized.Push( lit);
                }
            }
            i += 1;
        }

        if isTautology
        {
            return Ok( ());
        }

        let     normLen = normalized.Size();
        if normLen == 0
        {
            if self._Clauses.Size() >= self._MaxClauses
            {
                return Err( SatPrepError::ClauseLimitExceeded);
            }
            self._HasEmptyClause = true;
            return Ok( ());
        }

        let     nextClauses = self._Clauses.Size().checked_add( 1)
            .ok_or( SatPrepError::ArithmeticOverflow)?;
        if nextClauses > self._MaxClauses
        {
            return Err( SatPrepError::ClauseLimitExceeded);
        }
        let     start = self._Literals.Size();
        let     nextLits = start.checked_add( normLen)
            .ok_or( SatPrepError::ArithmeticOverflow)?;
        if nextLits > self._MaxLiterals
        {
            return Err( SatPrepError::LiteralLimitExceeded);
        }

        USeg::FromLen( normLen).Traverse( |k| {
            self._Literals.Push( normalized[k]);
        });
        self._Clauses.Push( ClauseRange {
            _Start: start,
            _Len:   normLen,
        });
        return Ok( ());
    }

    // Verify model
    pub fn  VerifyModel( &self, model: Arr< '_, bool>) -> bool
    {
        if self._HasEmptyClause || model.Size() != self._NumVars
        {
            return false;
        }
        let     clauseCount = self._Clauses.Size();
        let     mut c = 0u32;
        while c < clauseCount
        {
            let     lits = self.ClauseLits( c);
            let     mut satisfied = false;
            let     mut k = 0u32;
            let     len = lits.Size();
            while k < len
            {
                let     lit = lits[k];
                let     val = model[lit.Var().Index()];
                if ( lit.IsNeg() && !val) || ( !lit.IsNeg() && val)
                {
                    satisfied = true;
                    break;
                }
                k += 1;
            }
            if !satisfied
            {
                return false;
            }
            c += 1;
        }
        return true;
    }
}

//-------------------------------------------------------------------------------------------------

/// Backtracking state retained for one Boolean search decision.
#[derive( Copy, Clone)]
struct DecisionFrame
{
    _Var:         SatVar,
    _TrailMark:   u32,
    _TriedSecond: bool,
}

/// Exclusive mutable workspace for running DPLL search over a borrowed `SatProblem`.
pub struct SatWorkspace
{
    _Assignments:   Buff< i8>,
    _Trail:         Stash< Lit>,
    _DecisionStack: Stash< DecisionFrame>,
    _Stats:         SatStats,
}

impl Default for SatWorkspace
{
    // Construct the default SatWorkspace
    fn  default() -> Self { return Self::New(); }
}

impl SatWorkspace
{
    // Construct SatWorkspace
    pub fn  New() -> Self
    {
        return Self {
            _Assignments:   Buff::New(),
            _Trail:         Stash::New(),
            _DecisionStack: Stash::New(),
            _Stats:         SatStats::default(),
        };
    }

    pub fn  LastStats( &self) -> SatStats { return self._Stats; }

    // Literal value
    fn  LitVal( &self, lit: Lit) -> i8
    {
        let     a = self._Assignments[lit.Var().Index()];
        return if lit.IsNeg() { -a } else { a };
    }

    // Assign literal
    fn  AssignLit( &mut self, lit: Lit)
    {
        let     val = if lit.IsNeg() { -1 } else { 1 };
        self._Assignments[lit.Var().Index()] = val;
        self._Trail.Push( lit);
    }

    // Undo assignments back to the recorded trail position
    fn  UndoTrailTo( &mut self, mark: u32)
    {
        while self._Trail.Size() > mark
        {
            if let Some( lit) = self._Trail.Pop()
            {
                self._Assignments[lit.Var().Index()] = 0;
            }
        }
    }

    // Solve the prepared constraint problem
    pub fn  Solve( &mut self, problem: &SatProblem, limits: &SatLimits< '_>) -> SatResult
    {
        let     numVars = problem.VarCount();
        self._Stats = SatStats::default();
        self._Trail.Clear();
        self._DecisionStack.Clear();
        if let Some( reason) = limits.CheckInterrupt()
        {
            return SatResult::Unknown { _Reason: reason, _Stats: self._Stats };
        }
        if self._Assignments.Size() < numVars
        {
            self._Assignments = Buff::FromDispenser( numVars, |_| 0i8);
        }
        else
        {
            USeg::FromLen( numVars).Traverse( |i| self._Assignments[i] = 0);
        }

        if problem.HasEmptyClause()
        {
            return SatResult::Unsat;
        }
        if problem.ClauseCount() == 0
        {
            let     model = Buff::FromDispenser( numVars, |_| false);
            return SatResult::Sat( model);
        }

        let     clauseCount = problem.ClauseCount();
        let     mut iterTicks = 0u32;
        let     mut scanned = 0u32;

        loop
        {
            // 1. Unit propagation loop
            let     mut conflict = false;
            loop
            {
                if ( iterTicks & 63) == 0
                    && let Some( reason) = limits.CheckInterrupt()
                {
                    return SatResult::Unknown {
                        _Reason: reason,
                        _Stats:  self._Stats,
                    };
                }
                iterTicks = iterTicks.wrapping_add( 1);

                let     mut propagated = false;
                let     mut c = 0u32;
                while c < clauseCount
                {
                    let     lits = problem.ClauseLits( c);
                    let     len = lits.Size();
                    let     mut satisfied = false;
                    let     mut unassignedCount = 0u32;
                    let     mut lastUnassigned = Lit( 0);

                    let     mut k = 0u32;
                    while k < len
                    {
                        scanned = scanned.wrapping_add( 1);
                        if scanned & 1023 == 0 && let Some( reason) = limits.CheckInterrupt()
                        {
                            return SatResult::Unknown { _Reason: reason, _Stats: self._Stats };
                        }
                        let     lit = lits[k];
                        let     val = self.LitVal( lit);
                        if val == 1
                        {
                            satisfied = true;
                            break;
                        }
                        if val == 0
                        {
                            unassignedCount += 1;
                            lastUnassigned = lit;
                            if unassignedCount > 1
                            {
                                break;
                            }
                        }
                        k += 1;
                    }

                    if !satisfied
                    {
                        if unassignedCount == 0
                        {
                            conflict = true;
                            break;
                        }
                        if unassignedCount == 1
                        {
                            if self._Stats._Propagations >= limits._MaxPropagations
                            {
                                return SatResult::Unknown {
                                    _Reason: UnknownReason::PropagationBudgetExceeded,
                                    _Stats:  self._Stats,
                                };
                            }
                            self._Stats._Propagations += 1;
                            self.AssignLit( lastUnassigned);
                            propagated = true;
                        }
                    }
                    c += 1;
                }

                if conflict || !propagated
                {
                    break;
                }
            }

            if conflict
            {
                self._Stats._Conflicts += 1;
                let     mut backtracked = false;
                while let Some( mut frame) = self._DecisionStack.Pop()
                {
                    self.UndoTrailTo( frame._TrailMark);
                    if !frame._TriedSecond
                    {
                        frame._TriedSecond = true;
                        self._DecisionStack.Push( frame);
                        self.AssignLit( Lit::Neg( frame._Var));
                        backtracked = true;
                        break;
                    }
                }
                if !backtracked
                {
                    return SatResult::Unsat;
                }
                continue;
            }

            // 2. Pick next unassigned variable
            let     mut nextVar = u32::MAX;
            let     mut v = 0u32;
            while v < numVars
            {
                if v & 1023 == 0 && let Some( reason) = limits.CheckInterrupt()
                {
                    return SatResult::Unknown { _Reason: reason, _Stats: self._Stats };
                }
                if self._Assignments[v] == 0
                {
                    nextVar = v;
                    break;
                }
                v += 1;
            }

            if nextVar == u32::MAX
            {
                let     model = Buff::FromDispenser( numVars, |i| self._Assignments[i] > 0);
                return SatResult::Sat( model);
            }

            if self._Stats._Decisions >= limits._MaxDecisions
            {
                return SatResult::Unknown {
                    _Reason: UnknownReason::DecisionBudgetExceeded,
                    _Stats:  self._Stats,
                };
            }
            self._Stats._Decisions += 1;
            let     var = SatVar( nextVar);
            let     mark = self._Trail.Size();
            self._DecisionStack.Push( DecisionFrame {
                _Var:         var,
                _TrailMark:   mark,
                _TriedSecond: false,
            });
            self.AssignLit( Lit::Pos( var));
        }
    }
}

//-------------------------------------------------------------------------------------------------
