// smt.rs -----------------------------------------------------------------------------------------
use crate::metron::{
    ArithResult, ArithWorkspace, DiffConstraint, Lit, SatLimits, SatPrepError, SatProblem,
    SatResult, SatStats, SatVar, SatWorkspace, UnknownReason,
};
use crate::silo::{ Arr, Buff, Stash, USeg };
use core::fmt;

// Boolean/theory integration for solving guarded integer difference constraints.

//-------------------------------------------------------------------------------------------------

#[derive( Clone, Debug, PartialEq, Eq)]
pub enum SmtPrepError
{
    Sat( SatPrepError),
    InvalidIntVar { var: u32, num_vars: u32 },
    IntVarLimitExceeded,
    Unsupported,
}

impl From< SatPrepError> for SmtPrepError
{
    // Convert the source value into the destination representation
    fn  from( e: SatPrepError) -> Self { return Self::Sat( e); }
}

impl fmt::Display for SmtPrepError
{
    // Format solver preparation and invalid integer-variable diagnostics
    fn  fmt( &self, f: &mut fmt::Formatter< '_>) -> fmt::Result
    {
        return match self
        {
            Self::Sat( e) => write!( f, "{}", e),
            Self::InvalidIntVar { var, num_vars } =>
                write!( f, "Invalid integer variable {} (problem has {} int vars)", var, num_vars),
            Self::IntVarLimitExceeded => write!( f, "Integer variable limit exceeded"),
            Self::Unsupported => write!( f, "Unsupported SMT constraint"),
        };
    }
}

//-------------------------------------------------------------------------------------------------

/// Solution record containing Boolean and integer assignments from a satisfiable SMT problem.
#[derive( Clone, Debug, PartialEq, Eq)]
pub struct SmtModel
{
    pub _Bools: Buff< bool>,
    pub _Ints:  Buff< i128>,
}

#[derive( Clone, Debug, PartialEq, Eq)]
pub enum SmtResult
{
    Sat( SmtModel),
    Unsat,
    Unknown
    {
        _Reason:       UnknownReason,
        _Stats:        SatStats,
        _TheoryChecks: u64,
    },
}

//-------------------------------------------------------------------------------------------------

/// Combined Boolean + integer difference logic problem.
pub struct SmtProblem
{
    _Sat:               SatProblem,
    _NumIntVars:        u32,
    _TheoryConstraints: Stash< DiffConstraint>,
}

impl Default for SmtProblem
{
    // Construct the default SmtProblem
    fn  default() -> Self { return Self::New(); }
}

impl SmtProblem
{
    // Construct SmtProblem
    pub fn  New() -> Self
    {
        return Self {
            _Sat:               SatProblem::New(),
            _NumIntVars:        0,
            _TheoryConstraints: Stash::New(),
        };
    }

    // Construct bool variable
    pub fn  NewBoolVar( &mut self) -> Result< SatVar, SmtPrepError>
    {
        return Ok( self._Sat.NewVar()?);
    }

    pub const K_MAX_INT_VARS: u32 = SatProblem::K_DEFAULT_MAX_VARS;

    // Construct int variable
    pub fn  NewIntVar( &mut self) -> u32
    {
        return self.TryNewIntVar().expect( "Integer variable limit exceeded");
    }

    // Try to new int variable
    pub fn  TryNewIntVar( &mut self) -> Result< u32, SmtPrepError>
    {
        if self._NumIntVars >= Self::K_MAX_INT_VARS
        {
            return Err( SmtPrepError::IntVarLimitExceeded);
        }
        let     id = self._NumIntVars;
        self._NumIntVars += 1;
        return Ok( id);
    }

    // Set SAT limits
    pub fn  SetSatLimits( &mut self, vars: u32, clauses: u32, literals: u32)
    {
        self._Sat.SetLimits( vars, clauses, literals);
    }

    // Add the Boolean assertion to the problem
    pub fn  Assert( &mut self, lit: Lit) -> Result< (), SmtPrepError>
    {
        return Ok( self._Sat.Assert( lit)?);
    }

    // Encode and
    pub fn  EncodeAnd( &mut self, z: Lit, a: Lit, b: Lit) -> Result< (), SmtPrepError>
    {
        return Ok( self._Sat.EncodeAnd( z, a, b)?);
    }

    // Encode or
    pub fn  EncodeOr( &mut self, z: Lit, a: Lit, b: Lit) -> Result< (), SmtPrepError>
    {
        return Ok( self._Sat.EncodeOr( z, a, b)?);
    }

    // Add clause
    pub fn  AddClause( &mut self, lits: Arr< '_, Lit>) -> Result< (), SmtPrepError>
    {
        self._Sat.AddClause( lits)?;
        return Ok( ());
    }

    // Add diff constraint
    pub fn  AddDiffConstraint(
        &mut self,
        x:      u32,
        y:      u32,
        bound:  i128,
        satLit: Lit,
    ) -> Result< (), SmtPrepError>
    {
        let     constraint = DiffConstraint { _X: x, _Y: y, _Bound: bound, _Lit: satLit };
        constraint.Validate( self._NumIntVars, self._Sat.VarCount())?;
        self._TheoryConstraints.Push( constraint);
        return Ok( ());
    }

    pub fn  SatProblem( &self) -> &SatProblem { return &self._Sat; }
    pub fn  IntVarCount( &self) -> u32 { return self._NumIntVars; }
    pub fn  TheoryConstraintCount( &self) -> u32 { return self._TheoryConstraints.Size(); }
}

//-------------------------------------------------------------------------------------------------

/// Exclusive workspace running DPLL(T) with lazy conflict-clause learning.
pub struct SmtWorkspace
{
    _SatWs:        SatWorkspace,
    _ArithWs:      ArithWorkspace,
    _TheoryChecks: u64,
    _Learned:      u64,
    _Stats:        SatStats,
}

impl Default for SmtWorkspace
{
    // Construct the default SmtWorkspace
    fn  default() -> Self { return Self::New(); }
}

impl SmtWorkspace
{
    // Construct SmtWorkspace
    pub fn  New() -> Self
    {
        return Self {
            _SatWs:        SatWorkspace::New(),
            _ArithWs:      ArithWorkspace::New(),
            _TheoryChecks: 0,
            _Learned:      0,
            _Stats:        SatStats::default(),
        };
    }

    pub fn  LastStats( &self) -> SatStats { return self._Stats; }

    pub fn  LastLearnedClauses( &self) -> u64 { return self._Learned; }

    pub fn  LastTheoryChecks( &self) -> u64 { return self._TheoryChecks; }

    // Solve the prepared constraint problem
    pub fn  Solve( &mut self, problem: &mut SmtProblem, limits: &SatLimits< '_>) -> SmtResult
    {
        self._TheoryChecks = 0;
        self._Learned = 0;
        self._Stats = SatStats::default();

        loop
        {
            let     remaining = SatLimits {
                _MaxDecisions:    limits._MaxDecisions.saturating_sub( self._Stats._Decisions),
                _MaxPropagations: limits._MaxPropagations.saturating_sub( self._Stats._Propagations),
                _Deadline:        limits._Deadline,
                _Cancel:          limits._Cancel,
            };
            let     result = self._SatWs.Solve( &problem._Sat, &remaining);
            let     stats = self._SatWs.LastStats();
            self._Stats._Decisions += stats._Decisions;
            self._Stats._Propagations += stats._Propagations;
            self._Stats._Conflicts += stats._Conflicts;
            match result
            {
                SatResult::Unsat => return SmtResult::Unsat,
                SatResult::Unknown { _Reason, .. } =>
                {
                    return SmtResult::Unknown {
                        _Reason,
                        _Stats:        self._Stats,
                        _TheoryChecks: self._TheoryChecks,
                    };
                }
                SatResult::Sat( boolModel) =>
                {
                    if problem._TheoryConstraints.Size() == 0
                    {
                        let     ints = Buff::FromDispenser( problem._NumIntVars, |_| 0i128);
                        return SmtResult::Sat( SmtModel {
                            _Bools: boolModel,
                            _Ints:  ints,
                        });
                    }

                    self._TheoryChecks += 1;
                    match self._ArithWs.CheckWithLimits(
                        problem._NumIntVars,
                        problem._TheoryConstraints.Arr(),
                        boolModel.Arr(),
                        limits,
                    )
                    {
                        ArithResult::Sat( intModel) =>
                        {
                            return SmtResult::Sat( SmtModel {
                                _Bools: boolModel,
                                _Ints:  intModel,
                            });
                        }
                        ArithResult::Conflict( conflictLits) =>
                        {
                            let     mut blocking = Stash::< Lit>::WithCapacity( conflictLits.Size());
                            USeg::FromLen( conflictLits.Size()).Traverse( |i| {
                                blocking.Push( conflictLits[i].Negated());
                            });
                            let     blockBuff = blocking.IntoBuff();
                            if let Err( error) = problem._Sat.AddClause( blockBuff.Arr())
                            {
                                return SmtResult::Unknown {
                                    _Reason:       UnknownReason::ClauseInsertion( error),
                                    _Stats:        self._Stats,
                                    _TheoryChecks: self._TheoryChecks,
                                };
                            }
                            self._Learned += 1;
                        }
                        ArithResult::InvalidInput( _) =>
                        {
                            return SmtResult::Unknown {
                                _Reason:       UnknownReason::InvalidTheoryInput,
                                _Stats:        self._Stats,
                                _TheoryChecks: self._TheoryChecks,
                            };
                        }
                        ArithResult::Overflow =>
                        {
                            return SmtResult::Unknown {
                                _Reason:       UnknownReason::ArithmeticOverflow,
                                _Stats:        self._Stats,
                                _TheoryChecks: self._TheoryChecks,
                            };
                        }
                        ArithResult::Unknown( reason) =>
                        {
                            return SmtResult::Unknown {
                                _Reason:       reason,
                                _Stats:        self._Stats,
                                _TheoryChecks: self._TheoryChecks,
                            };
                        }
                    }
                }
            }
        }
    }
}

//-------------------------------------------------------------------------------------------------
