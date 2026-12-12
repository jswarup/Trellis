// smt.rs -----------------------------------------------------------------------------------------
use	crate::metron::{
    ArithResult, ArithWorkspace, DiffConstraint, Lit, SatLimits, SatPrepError, SatProblem,
    SatResult, SatStats, SatVar, SatWorkspace, UnknownReason,
};
use	crate::silo::{ Arr, Buff, Stash, USeg };
use	core::fmt;

//-------------------------------------------------------------------------------------------------

#[derive( Clone, Debug, PartialEq, Eq)]
pub enum SmtPrepError
{
    Sat( SatPrepError),
    InvalidIntVar { var: u32, num_vars: u32 },
    Unsupported,
}

impl From< SatPrepError> for SmtPrepError
{
    fn  from( e: SatPrepError) -> Self { return Self::Sat( e); }
}

impl fmt::Display for SmtPrepError
{
    fn  fmt( &self, f: &mut fmt::Formatter< '_>) -> fmt::Result
    {
        return match self
        {
            Self::Sat( e) => write!( f, "{}", e),
            Self::InvalidIntVar { var, num_vars } =>
                write!( f, "Invalid integer variable {} (problem has {} int vars)", var, num_vars),
            Self::Unsupported => write!( f, "Unsupported SMT constraint"),
        };
    }
}

//-------------------------------------------------------------------------------------------------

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
    fn  default() -> Self { return Self::New(); }
}

impl SmtProblem
{
    pub fn  New() -> Self
    {
        return Self {
            _Sat:               SatProblem::New(),
            _NumIntVars:        0,
            _TheoryConstraints: Stash::New(),
        };
    }

    pub fn  NewBoolVar( &mut self) -> Result< SatVar, SmtPrepError>
    {
        return Ok( self._Sat.NewVar()?);
    }

    pub fn  NewIntVar( &mut self) -> u32
    {
        let     id = self._NumIntVars;
        self._NumIntVars += 1;
        return id;
    }

    pub fn  AddClause( &mut self, lits: Arr< '_, Lit>) -> Result< (), SmtPrepError>
    {
        self._Sat.AddClause( lits)?;
        return Ok( ());
    }

    pub fn  AddDiffConstraint(
        &mut self,
        x:      u32,
        y:      u32,
        bound:  i128,
        satLit: Lit,
    ) -> Result< (), SmtPrepError>
    {
        if x != crate::metron::K_ZERO_INT_VAR && x >= self._NumIntVars
        {
            return Err( SmtPrepError::InvalidIntVar {
                var:      x,
                num_vars: self._NumIntVars,
            });
        }
        if y != crate::metron::K_ZERO_INT_VAR && y >= self._NumIntVars
        {
            return Err( SmtPrepError::InvalidIntVar {
                var:      y,
                num_vars: self._NumIntVars,
            });
        }
        if satLit.Var().Index() >= self._Sat.VarCount()
        {
            return Err( SmtPrepError::Sat( SatPrepError::InvalidVar {
                var:      satLit.Var().Index(),
                num_vars: self._Sat.VarCount(),
            }));
        }
        self._TheoryConstraints.Push( DiffConstraint {
            _X:     x,
            _Y:     y,
            _Bound: bound,
            _Lit:   satLit,
        });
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
}

impl Default for SmtWorkspace
{
    fn  default() -> Self { return Self::New(); }
}

impl SmtWorkspace
{
    pub fn  New() -> Self
    {
        return Self {
            _SatWs:        SatWorkspace::New(),
            _ArithWs:      ArithWorkspace::New(),
            _TheoryChecks: 0,
        };
    }

    pub fn  LastTheoryChecks( &self) -> u64 { return self._TheoryChecks; }

    pub fn  Solve( &mut self, problem: &mut SmtProblem, limits: &SatLimits< '_>) -> SmtResult
    {
        self._TheoryChecks = 0;
        let     mut totalStats = SatStats::default();

        loop
        {
            let     remaining = SatLimits {
                _MaxDecisions:    limits._MaxDecisions.saturating_sub( totalStats._Decisions),
                _MaxPropagations: limits._MaxPropagations.saturating_sub( totalStats._Propagations),
                _Deadline:        limits._Deadline,
                _Cancel:          limits._Cancel,
            };
            match self._SatWs.Solve( &problem._Sat, &remaining)
            {
                SatResult::Unsat =>
                {
                    return SmtResult::Unsat;
                }
                SatResult::Unknown { _Reason, _Stats } =>
                {
                    totalStats._Decisions += _Stats._Decisions;
                    totalStats._Propagations += _Stats._Propagations;
                    totalStats._Conflicts += _Stats._Conflicts;
                    return SmtResult::Unknown {
                        _Reason,
                        _Stats:        totalStats,
                        _TheoryChecks: self._TheoryChecks,
                    };
                }
                SatResult::Sat( boolModel) =>
                {
                    let     stats = self._SatWs.LastStats();
                    totalStats._Decisions += stats._Decisions;
                    totalStats._Propagations += stats._Propagations;
                    totalStats._Conflicts += stats._Conflicts;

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
                            if problem._Sat.AddClause( blockBuff.Arr()).is_err()
                            {
                                return SmtResult::Unknown {
                                    _Reason:       UnknownReason::PropagationBudgetExceeded,
                                    _Stats:        totalStats,
                                    _TheoryChecks: self._TheoryChecks,
                                };
                            }
                        }
                        ArithResult::Overflow =>
                        {
                            return SmtResult::Unknown {
                                _Reason:       UnknownReason::PropagationBudgetExceeded,
                                _Stats:        totalStats,
                                _TheoryChecks: self._TheoryChecks,
                            };
                        }
                        ArithResult::Unknown( reason) =>
                        {
                            return SmtResult::Unknown {
                                _Reason:       reason,
                                _Stats:        totalStats,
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
