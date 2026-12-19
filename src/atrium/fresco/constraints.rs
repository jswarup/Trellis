// constraints.rs ---------------------------------------------------------------------------------
use crate::fresco::{ CompactExprStore, ExprView, LogicOp, ReachableCompactError, VarKind, eval::IExprRead };
use crate::metron::{
    K_ZERO_INT_VAR, Lit, SatLimits, SatStats, SatVar, SmtModel, SmtProblem, SmtResult,
    SmtWorkspace,
};
use crate::silo::{ Arr, Buff, IArr, Stash, USeg };
use core::fmt;

// Fresco constraint preparation, diagnostics, bounded solving, and session state.

//-------------------------------------------------------------------------------------------------

#[derive( Copy, Clone, Debug, PartialEq, Eq)]
pub enum FrescoDomain
{
    Bool,
    Int,
}

/// Variable declaration record used when preparing a Fresco constraint problem.
#[derive( Copy, Clone, Debug, PartialEq, Eq)]
pub struct VarDecl
{
    pub _VarId:  u32,
    pub _Domain: FrescoDomain,
}

/// Diagnostic record identifying a constraint and the reason preparation or solving failed.
#[derive( Clone, Debug, PartialEq, Eq)]
pub struct ConstraintDiagnostic
{
    pub _ExprId:  u32,
    pub _Message: String,
}

impl fmt::Display for ConstraintDiagnostic
{
    // Format the constraint diagnostic with its expression ID when available
    fn  fmt( &self, f: &mut fmt::Formatter< '_>) -> fmt::Result
    {
        return if self._ExprId != u32::MAX
        {
            write!( f, "Expression {}: {}", self._ExprId, self._Message)
        }
        else
        {
            write!( f, "{}", self._Message)
        };
    }
}

//-------------------------------------------------------------------------------------------------

/// Result record containing the outcome and variable values from constraint solving.
#[derive( Clone, Debug)]
pub struct FrescoConstraintSolution
{
    pub _Result:       SmtResult,
    pub _BoolMap:      Buff< ( u32, SatVar)>,
    pub _IntMap:       Buff< ( u32, u32)>,
    pub _Stats:        SatStats,
    pub _TheoryChecks: u64,
    pub _Learned:      u64,
}

impl FrescoConstraintSolution
{
    // Look up the Boolean assignment of a Fresco variable in a satisfying model
    pub fn  BoolValue( &self, frescoVarId: u32) -> Option< bool>
    {
        let     SmtResult::Sat( model) = &self._Result else {
            return None;
        };
        let     mut found = None;
        self._BoolMap.Arr().Traverse( |&( fid, satVar)| {
            if fid == frescoVarId
            {
                found = Some( model._Bools[satVar.Index()]);
            }
        });
        return found;
    }

    // Look up the integer assignment of a Fresco variable in a satisfying model
    pub fn  IntValue( &self, frescoVarId: u32) -> Option< i128>
    {
        let     SmtResult::Sat( model) = &self._Result else {
            return None;
        };
        let     mut found = None;
        self._IntMap.Arr().Traverse( |&( fid, intIdx)| {
            if fid == frescoVarId
            {
                found = Some( model._Ints[intIdx]);
            }
        });
        return found;
    }

    pub fn  SmtModel( &self) -> Option< &SmtModel>
    {
        return match &self._Result
        {
            SmtResult::Sat( m) => Some( m),
            _ => None,
        };
    }
}

//-------------------------------------------------------------------------------------------------

/// Owns the validated solver problem and mappings back to Fresco variables.
pub struct PreparedFrescoProblem
{
    _Problem: SmtProblem,
    _BoolMap: Buff< ( u32, SatVar)>,
    _IntMap:  Buff< ( u32, u32)>,
}

impl PreparedFrescoProblem
{
    // Transfer into session
    pub fn  IntoSession( self) -> FrescoConstraintSession
    {
        return FrescoConstraintSession::New( self);
    }

    // Solve the prepared constraint problem
    pub fn  Solve( self, limits: &SatLimits< '_>) -> FrescoConstraintSolution
    {
        let     mut session = FrescoConstraintSession::New( self);
        return session.Solve( limits);
    }

    // Solve with statistics
    pub fn  SolveWithStats(
        self,
        limits: &SatLimits< '_>,
    ) -> ( FrescoConstraintSolution, u64)
    {
        let     mut session = FrescoConstraintSession::New( self);
        let     sol = session.Solve( limits);
        let     checks = sol._TheoryChecks;
        return ( sol, checks);
    }

    pub fn  SmtProblem( &self) -> &SmtProblem { return &self._Problem; }
}

//-------------------------------------------------------------------------------------------------

/// Reusable solve session owning a prepared `SmtProblem` and exclusive `SmtWorkspace`.
/// Supports retrying after an interrupted solve without re-reading the Fresco graph.
pub struct FrescoConstraintSession
{
    _Prepared:  PreparedFrescoProblem,
    _Workspace: SmtWorkspace,
}

impl FrescoConstraintSession
{
    // Construct FrescoConstraintSession
    pub fn  New( prepared: PreparedFrescoProblem) -> Self
    {
        return Self {
            _Prepared:  prepared,
            _Workspace: SmtWorkspace::New(),
        };
    }

    // Solve the prepared constraint problem
    pub fn  Solve( &mut self, limits: &SatLimits< '_>) -> FrescoConstraintSolution
    {
        let     res = self._Workspace.Solve( &mut self._Prepared._Problem, limits);
        return FrescoConstraintSolution {
            _Result:       res,
            _BoolMap:      self._Prepared._BoolMap.clone(),
            _IntMap:       self._Prepared._IntMap.clone(),
            _Stats:        self._Workspace.LastStats(),
            _TheoryChecks: self._Workspace.LastTheoryChecks(),
            _Learned:      self._Workspace.LastLearnedClauses(),
        };
    }

    pub fn  Prepared( &self) -> &PreparedFrescoProblem { return &self._Prepared; }
}

//-------------------------------------------------------------------------------------------------

/// Accumulates variable mappings and constraints while preparing a solver problem.
struct PrepState< 'a>
{
    _Reader:        &'a dyn IExprRead,
    _Problem:       SmtProblem,
    _Decls:         Buff< VarDecl>,
    _Remap:         Buff< u32>,
    _BoolMap:       Stash< ( u32, SatVar)>,
    _IntMap:        Stash< ( u32, u32)>,
    _BoolEncoded:   Buff< bool>,
    _ExprLit:       Buff< Lit>,
    _LinearEncoded: Buff< bool>,
    _LinearAtoms:   Buff< ( u32, u32, i128)>,
    _ConstTrue:     Option< Lit>,
}

impl< 'a> PrepState< 'a>
{
    const K_MAX_SAFE_INT_F64: f64 = 9_007_199_254_740_991.0; // 2^53 - 1
    const K_MAX_GRAPH_DEPTH:  u32 = 128;
    const K_MAX_GRAPH_NODES:  u32 = 200_000;

    // Normalize declarations
    fn  NormalizeDecls( decls: Arr< '_, VarDecl>) -> Result< Buff< VarDecl>, ConstraintDiagnostic>
    {
        if decls.IsEmpty()
        {
            return Ok( Buff::New());
        }
        let     mut sorted = Buff::FromArr( decls);
        sorted.MutArr().QSort( |a, b| a._VarId < b._VarId);
        let     mut unique = Stash::< VarDecl>::WithCapacity( sorted.Size());
        let     mut i = 0u32;
        while i < sorted.Size()
        {
            let     cur = sorted[i];
            if unique.Size() > 0
            {
                let     prev = unique[unique.Size() - 1];
                if prev._VarId == cur._VarId
                {
                    if prev._Domain != cur._Domain
                    {
                        return Err( ConstraintDiagnostic {
                            _ExprId:  u32::MAX,
                            _Message: format!( "Conflicting domain declarations for variable ID {}", cur._VarId),
                        });
                    }
                    i += 1;
                    continue;
                }
            }
            unique.Push( cur);
            i += 1;
        }
        return Ok( unique.IntoBuff());
    }

    // Find decl
    fn  FindDecl( &self, varId: u32) -> Option< FrescoDomain>
    {
        let     len = self._Decls.Size();
        if let Ok( idx) = USeg::FromLen( len).BinarySearch( |i| self._Decls[i]._VarId.cmp( &varId))
        {
            return Some( self._Decls[idx]._Domain);
        }
        return None;
    }

    // Check variable assumptions
    fn  CheckVarAssumptions( &self, exprId: u32, varId: u32) -> Result< (), ConstraintDiagnostic>
    {
        if !self._Reader.IsValidVarId( varId)
        {
            return Err( ConstraintDiagnostic {
                _ExprId:  exprId,
                _Message: format!( "Invalid variable ID {}", varId),
            });
        }
        let     attr = self._Reader.VarAttrAt( varId);
        if attr.HasBits( VarKind::NonZero)
        {
            return Err( ConstraintDiagnostic {
                _ExprId:  exprId,
                _Message: format!( "Unsupported NonZero assumption on variable '{}'", attr.Name()),
            });
        }
        if attr.IsAggregate() || attr.DepExpr() != u32::MAX
        {
            return Err( ConstraintDiagnostic {
                _ExprId:  exprId,
                _Message: format!( "Unsupported aggregate or dependent variable '{}'", attr.Name()),
            });
        }
        return Ok( ());
    }

    // Get or create bool variable
    fn  GetOrCreateBoolVar( &mut self, exprId: u32, varId: u32) -> Result< SatVar, ConstraintDiagnostic>
    {
        self.CheckVarAssumptions( exprId, varId)?;
        match self.FindDecl( varId)
        {
            Some( FrescoDomain::Bool) => {}
            Some( FrescoDomain::Int) =>
            {
                return Err( ConstraintDiagnostic {
                    _ExprId:  exprId,
                    _Message: format!( "Integer variable {} used in Boolean position", varId),
                });
            }
            None =>
            {
                return Err( ConstraintDiagnostic {
                    _ExprId:  exprId,
                    _Message: format!( "Undeclared variable ID {}", varId),
                });
            }
        }
        let     mut i = 0u32;
        while i < self._BoolMap.Size()
        {
            if self._BoolMap[i].0 == varId
            {
                return Ok( self._BoolMap[i].1);
            }
            i += 1;
        }
        let     sv = self._Problem.NewBoolVar().map_err( |e| ConstraintDiagnostic {
            _ExprId:  exprId,
            _Message: format!( "{}", e),
        })?;
        self._BoolMap.Push( ( varId, sv));
        return Ok( sv);
    }

    // Get or create int variable
    fn  GetOrCreateIntVar( &mut self, exprId: u32, varId: u32) -> Result< u32, ConstraintDiagnostic>
    {
        self.CheckVarAssumptions( exprId, varId)?;
        match self.FindDecl( varId)
        {
            Some( FrescoDomain::Int) => {}
            Some( FrescoDomain::Bool) =>
            {
                return Err( ConstraintDiagnostic {
                    _ExprId:  exprId,
                    _Message: format!( "Boolean variable {} used in integer arithmetic position", varId),
                });
            }
            None =>
            {
                return Err( ConstraintDiagnostic {
                    _ExprId:  exprId,
                    _Message: format!( "Undeclared variable ID {}", varId),
                });
            }
        }
        let     mut i = 0u32;
        while i < self._IntMap.Size()
        {
            if self._IntMap[i].0 == varId
            {
                return Ok( self._IntMap[i].1);
            }
            i += 1;
        }
        let     iv = self._Problem.TryNewIntVar().map_err( |e| ConstraintDiagnostic {
            _ExprId:  exprId,
            _Message: format!( "{}", e),
        })?;
        self._IntMap.Push( ( varId, iv));
        return Ok( iv);
    }

    // Const bool literal
    fn  ConstBoolLit( &mut self, val: bool) -> Result< Lit, ConstraintDiagnostic>
    {
        let     trueLit = if let Some( l) = self._ConstTrue
        {
            l
        }
        else
        {
            let     v = self._Problem.NewBoolVar().map_err( |e| ConstraintDiagnostic {
                _ExprId:  u32::MAX,
                _Message: format!( "{}", e),
            })?;
            let     l = Lit::Pos( v);
            self._Problem.Assert( l).map_err( |e| ConstraintDiagnostic {
                _ExprId:  u32::MAX,
                _Message: format!( "{}", e),
            })?;
            self._ConstTrue = Some( l);
            l
        };
        return Ok( if val { trueLit } else { trueLit.Negated() });
    }

    // Construct aux literal
    fn  NewAuxLit( &mut self, exprId: u32) -> Result< Lit, ConstraintDiagnostic>
    {
        let     v = self._Problem.NewBoolVar().map_err( |e| ConstraintDiagnostic {
            _ExprId:  exprId,
            _Message: format!( "{}", e),
        })?;
        return Ok( Lit::Pos( v));
    }

    // Extract int const
    fn  ExtractIntConst( exprId: u32, val: f64) -> Result< i128, ConstraintDiagnostic>
    {
        if !val.is_finite() || val.fract() != 0.0 || val.abs() > Self::K_MAX_SAFE_INT_F64
        {
            return Err( ConstraintDiagnostic {
                _ExprId:  exprId,
                _Message: format!( "Numeric constant {} is not an exact supported integer", val),
            });
        }
        return Ok( val as i64 as i128);
    }

    // Extract linear atom
    fn  ExtractLinearAtom( &mut self, exprId: u32) -> Result< ( u32, u32, i128), ConstraintDiagnostic>
    {
        let     slot = self._Remap[exprId];
        if self._LinearEncoded[slot]
        {
            return Ok( self._LinearAtoms[slot]);
        }

        let     view = self._Reader.Inspect( exprId).map_err( |e| ConstraintDiagnostic {
            _ExprId:  exprId,
            _Message: format!( "{}", e),
        })?;
        let     atom = match view
        {
            ExprView::Real( val) =>
            {
                let     c = Self::ExtractIntConst( exprId, val)?;
                ( K_ZERO_INT_VAR, K_ZERO_INT_VAR, c)
            }
            ExprView::Var( varId) =>
            {
                let     iv = self.GetOrCreateIntVar( exprId, varId)?;
                ( iv, K_ZERO_INT_VAR, 0)
            }
            ExprView::Sum( poly) =>
            {
                let     size = poly.SizeChild();
                let     co = poly.CommonSize();
                if size == 1 && co == 0
                {
                    let     cId = poly.Child( 0);
                    let     ( x, y, off) = self.ExtractLinearAtom( cId)?;
                    let     negOff = off.checked_neg().ok_or_else( || ConstraintDiagnostic {
                        _ExprId:  exprId,
                        _Message: "Integer negation overflow".to_string(),
                    })?;
                    ( y, x, negOff)
                }
                else if size == 2
                {
                    let     aId = poly.Child( 0);
                    let     bId = poly.Child( 1);
                    let     ( ax, ay, aOff) = self.ExtractLinearAtom( aId)?;
                    let     ( bx, by, bOff) = self.ExtractLinearAtom( bId)?;
                    let     ( bx2, by2, bOff2) = if co == 2
                    {
                        ( bx, by, bOff)
                    }
                    else if co == 1
                    {
                        ( by, bx, bOff.checked_neg().ok_or_else( || ConstraintDiagnostic {
                            _ExprId:  exprId,
                            _Message: "Integer negation overflow".to_string(),
                        })?)
                    }
                    else
                    {
                        return Err( ConstraintDiagnostic {
                            _ExprId:  exprId,
                            _Message: "Unsupported negative sum in difference constraint".to_string(),
                        });
                    };

                    let     pos = if ax != K_ZERO_INT_VAR && bx2 == K_ZERO_INT_VAR
                    {
                        ax
                    }
                    else if bx2 != K_ZERO_INT_VAR && ax == K_ZERO_INT_VAR
                    {
                        bx2
                    }
                    else if ax == K_ZERO_INT_VAR && bx2 == K_ZERO_INT_VAR
                    {
                        K_ZERO_INT_VAR
                    }
                    else
                    {
                        return Err( ConstraintDiagnostic {
                            _ExprId:  exprId,
                            _Message: "Expression outside integer difference fragment (x - y <= c)".to_string(),
                        });
                    };

                    let     neg = if ay != K_ZERO_INT_VAR && by2 == K_ZERO_INT_VAR
                    {
                        ay
                    }
                    else if by2 != K_ZERO_INT_VAR && ay == K_ZERO_INT_VAR
                    {
                        by2
                    }
                    else if ay == K_ZERO_INT_VAR && by2 == K_ZERO_INT_VAR
                    {
                        K_ZERO_INT_VAR
                    }
                    else
                    {
                        return Err( ConstraintDiagnostic {
                            _ExprId:  exprId,
                            _Message: "Expression outside integer difference fragment (x - y <= c)".to_string(),
                        });
                    };

                    let     off = aOff.checked_add( bOff2).ok_or_else( || ConstraintDiagnostic {
                        _ExprId:  exprId,
                        _Message: "Integer constant overflow".to_string(),
                    })?;
                    ( pos, neg, off)
                }
                else
                {
                    return Err( ConstraintDiagnostic {
                        _ExprId:  exprId,
                        _Message: "Sum arity outside integer difference fragment".to_string(),
                    });
                }
            }
            _ =>
            {
                return Err( ConstraintDiagnostic {
                    _ExprId:  exprId,
                    _Message: "Operation outside integer difference fragment".to_string(),
                });
            }
        };

        self._LinearEncoded[slot] = true;
        self._LinearAtoms[slot] = atom;
        return Ok( atom);
    }

    // Make diff literal
    fn  MakeDiffLit( &mut self, exprId: u32, x: u32, y: u32, bound: i128) -> Result< Lit, ConstraintDiagnostic>
    {
        if x == y
        {
            return self.ConstBoolLit( 0 <= bound);
        }
        let     lit = self.NewAuxLit( exprId)?;
        self._Problem.AddDiffConstraint( x, y, bound, lit).map_err( |e| ConstraintDiagnostic {
            _ExprId:  exprId,
            _Message: format!( "{}", e),
        })?;
        return Ok( lit);
    }

    // Encode comparison
    fn  EncodeComparison(
        &mut self,
        exprId: u32,
        op:     LogicOp,
        left:   u32,
        right:  u32,
    ) -> Result< Lit, ConstraintDiagnostic>
    {
        let     ( lx, ly, lOff) = self.ExtractLinearAtom( left)?;
        let     ( rx, ry, rOff) = self.ExtractLinearAtom( right)?;

        let     off = lOff.checked_sub( rOff).ok_or_else( || ConstraintDiagnostic {
            _ExprId:  exprId,
            _Message: "Integer constant overflow".to_string(),
        })?;
        let     ( x, y) = match ( lx, ly, rx, ry)
        {
            ( a, b, K_ZERO_INT_VAR, K_ZERO_INT_VAR) => ( a, b),
            ( K_ZERO_INT_VAR, K_ZERO_INT_VAR, c, d) => ( d, c),
            ( a, K_ZERO_INT_VAR, c, K_ZERO_INT_VAR) => ( a, c),
            ( K_ZERO_INT_VAR, b, K_ZERO_INT_VAR, d) => ( d, b),
            _ =>
            {
                return Err( ConstraintDiagnostic {
                    _ExprId:  exprId,
                    _Message: "Comparison outside integer difference fragment (x - y <= c)".to_string(),
                });
            }
        };

        let     rhs = off.checked_neg().ok_or_else( || ConstraintDiagnostic {
            _ExprId:  exprId,
            _Message: "Integer bound overflow".to_string(),
        })?;

        return match op
        {
            LogicOp::Le => self.MakeDiffLit( exprId, x, y, rhs),
            LogicOp::Lt =>
            {
                let     b = crate::metron::DiffConstraint::StrictBound( rhs)
                    .ok_or_else( || ConstraintDiagnostic {
                        _ExprId:  exprId,
                        _Message: "Integer bound overflow".to_string(),
                    })?;
                self.MakeDiffLit( exprId, x, y, b)
            }
            LogicOp::Ge =>
            {
                let     b = rhs.checked_neg().ok_or_else( || ConstraintDiagnostic {
                    _ExprId:  exprId,
                    _Message: "Integer bound overflow".to_string(),
                })?;
                self.MakeDiffLit( exprId, y, x, b)
            }
            LogicOp::Gt =>
            {
                let     b = rhs.checked_neg()
                    .and_then( crate::metron::DiffConstraint::StrictBound)
                    .ok_or_else( || ConstraintDiagnostic {
                        _ExprId:  exprId,
                        _Message: "Integer bound overflow".to_string(),
                    })?;
                self.MakeDiffLit( exprId, y, x, b)
            }
            LogicOp::Eq | LogicOp::Ne =>
            {
                let     negRhs = rhs.checked_neg().ok_or_else( || ConstraintDiagnostic {
                    _ExprId:  exprId,
                    _Message: "Integer bound overflow".to_string(),
                })?;
                let     l1 = self.MakeDiffLit( exprId, x, y, rhs)?;
                let     l2 = self.MakeDiffLit( exprId, y, x, negRhs)?;
                let     eqLit = self.NewAuxLit( exprId)?;
                self._Problem.EncodeAnd( eqLit, l1, l2).map_err( |e| ConstraintDiagnostic {
                    _ExprId:  exprId,
                    _Message: format!( "{}", e),
                })?;
                Ok( if op == LogicOp::Ne { eqLit.Negated() } else { eqLit })
            }
            _ => unreachable!(),
        };
    }

    // Encode bool expression
    fn  EncodeBoolExpr( &mut self, exprId: u32) -> Result< Lit, ConstraintDiagnostic>
    {
        let     slot = self._Remap[exprId];
        if self._BoolEncoded[slot]
        {
            return Ok( self._ExprLit[slot]);
        }

        let     view = self._Reader.Inspect( exprId).map_err( |e| ConstraintDiagnostic {
            _ExprId:  exprId,
            _Message: format!( "{}", e),
        })?;

        let     lit = match view
        {
            ExprView::Real( val) =>
            {
                if val == 0.0
                {
                    self.ConstBoolLit( false)?
                }
                else if val == 1.0
                {
                    self.ConstBoolLit( true)?
                }
                else
                {
                    return Err( ConstraintDiagnostic {
                        _ExprId:  exprId,
                        _Message: format!( "Non-Boolean real constant {} in Boolean position", val),
                    });
                }
            }
            ExprView::Var( varId) =>
            {
                let     sv = self.GetOrCreateBoolVar( exprId, varId)?;
                Lit::Pos( sv)
            }
            ExprView::Logic { op, left, right } =>
            {
                match op
                {
                    LogicOp::Not =>
                    {
                        let     a = self.EncodeBoolExpr( left)?;
                        a.Negated()
                    }
                    LogicOp::And =>
                    {
                        let     a = self.EncodeBoolExpr( left)?;
                        let     b = self.EncodeBoolExpr( right)?;
                        let     z = self.NewAuxLit( exprId)?;
                        self._Problem.EncodeAnd( z, a, b).map_err( |e| ConstraintDiagnostic {
                            _ExprId:  exprId,
                            _Message: format!( "{}", e),
                        })?;
                        z
                    }
                    LogicOp::Or =>
                    {
                        let     a = self.EncodeBoolExpr( left)?;
                        let     b = self.EncodeBoolExpr( right)?;
                        let     z = self.NewAuxLit( exprId)?;
                        self._Problem.EncodeOr( z, a, b).map_err( |e| ConstraintDiagnostic {
                            _ExprId:  exprId,
                            _Message: format!( "{}", e),
                        })?;
                        z
                    }
                    LogicOp::Eq | LogicOp::Ne | LogicOp::Lt | LogicOp::Le | LogicOp::Gt | LogicOp::Ge =>
                    {
                        self.EncodeComparison( exprId, op, left, right)?
                    }
                }
            }
            _ =>
            {
                return Err( ConstraintDiagnostic {
                    _ExprId:  exprId,
                    _Message: "Unsupported expression node in constraint solver".to_string(),
                });
            }
        };

        self._BoolEncoded[slot] = true;
        self._ExprLit[slot] = lit;
        return Ok( lit);
    }
}

//-------------------------------------------------------------------------------------------------

/// Prepares a Fresco expression DAG (`ExprRepos` or `CompactExprStore` via `IExprRead`)
/// into a `PreparedFrescoProblem` requiring all `roots` to hold simultaneously.
pub fn  PrepareFrescoConstraints(
    reader: &dyn IExprRead,
    roots:  Arr< '_, u32>,
    decls:  Arr< '_, VarDecl>,
) -> Result< PreparedFrescoProblem, ConstraintDiagnostic>
{
    let     normDecls = PrepState::NormalizeDecls( decls)?;
    let     ( order, remap) = CompactExprStore::ReachableOrder(
        reader,
        roots,
        PrepState::K_MAX_GRAPH_DEPTH,
        PrepState::K_MAX_GRAPH_NODES,
    ).map_err( |err|
    {
        let     exprId = match err
        {
            ReachableCompactError::InvalidId( id)
            | ReachableCompactError::InvalidVarId( id)
            | ReachableCompactError::EmptyNode( id)
            | ReachableCompactError::UnsupportedNode( id)
            | ReachableCompactError::CycleDetected( id)
            | ReachableCompactError::InvalidArity( id) => Some( id),
            ReachableCompactError::DepthExceeded( _)
            | ReachableCompactError::NodeBudgetExceeded( _) => None,
        };
        let     message = match err
        {
            ReachableCompactError::InvalidId( id) => format!( "Invalid expression ID {}", id),
            ReachableCompactError::InvalidVarId( id) => format!( "Invalid variable ID {}", id),
            ReachableCompactError::EmptyNode( id) => format!( "Empty expression ID {}", id),
            ReachableCompactError::UnsupportedNode( id) => format!( "Unsupported expression node ID {}", id),
            ReachableCompactError::CycleDetected( id) => format!( "Cycle detected in expression graph at {}", id),
            ReachableCompactError::InvalidArity( id) => format!( "Invalid arity at expression {}", id),
            ReachableCompactError::DepthExceeded( max) => format!( "Expression depth limit ({}) exceeded", max),
            ReachableCompactError::NodeBudgetExceeded( max) => format!( "Expression node limit ({}) exceeded", max),
        };
        ConstraintDiagnostic {
            _ExprId:  exprId.unwrap_or( u32::MAX),
            _Message: message,
        }
    })?;

    let     reachCount = order.Size();
    let     mut state = PrepState {
        _Reader:        reader,
        _Problem:       SmtProblem::New(),
        _Decls:         normDecls,
        _Remap:         remap,
        _BoolMap:       Stash::New(),
        _IntMap:        Stash::New(),
        _BoolEncoded:   Buff::FromDispenser( reachCount, |_| false),
        _ExprLit:       Buff::FromDispenser( reachCount, |_| Lit( 0)),
        _LinearEncoded: Buff::FromDispenser( reachCount, |_| false),
        _LinearAtoms:   Buff::FromDispenser( reachCount, |_| ( K_ZERO_INT_VAR, K_ZERO_INT_VAR, 0)),
        _ConstTrue:     None,
    };

    let     mut i = 0u32;
    while i < roots.Size()
    {
        let     rootId = roots[i];
        let     rootLit = state.EncodeBoolExpr( rootId)?;
        state._Problem.Assert( rootLit).map_err( |e| ConstraintDiagnostic {
            _ExprId:  rootId,
            _Message: format!( "{}", e),
        })?;
        i += 1;
    }

    return Ok( PreparedFrescoProblem {
        _Problem: state._Problem,
        _BoolMap: state._BoolMap.IntoBuff(),
        _IntMap:  state._IntMap.IntoBuff(),
    });
}

/// Convenience entry point that prepares and solves a Fresco constraint system.
pub fn  SolveFrescoConstraints(
    reader: &dyn IExprRead,
    roots:  Arr< '_, u32>,
    decls:  Arr< '_, VarDecl>,
    limits: &SatLimits< '_>,
) -> Result< FrescoConstraintSolution, ConstraintDiagnostic>
{
    let     prepared = PrepareFrescoConstraints( reader, roots, decls)?;
    return Ok( prepared.Solve( limits));
}

//-------------------------------------------------------------------------------------------------
