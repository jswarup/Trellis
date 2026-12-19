// eval.rs -----------------------------------------------------------------------------------------
use crate::fresco::{
    CompactExprStore, ExprReadError, ExprRepos, ExprView, LogicOp, TensorExpr, VarAttrib, VarKind,
};
use crate::silo::{Arr, Buff, Stash};
use core::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

// Read-only expression evaluation, resource limits, reusable workspaces, and memoization.

//-------------------------------------------------------------------------------------------------

/// Read-only expression repository contract shared by live and compact expression stores.
pub trait IExprRead
{
    fn Size(&self) -> u32;
    fn IsValidExprId(&self, id: u32) -> bool;
    fn IsValidVarId(&self, id: u32) -> bool;

    // Resolve the variable name at the requested index
    fn VarNameAt(&self, index: u32) -> &str;

    // Resolve variable attributes at the requested index
    fn VarAttrAt(&self, index: u32) -> &VarAttrib;

    // Build a read-only inspection result
    fn Inspect(&self, id: u32) -> Result<ExprView<'_>, ExprReadError>;
}

impl IExprRead for ExprRepos
{
    fn Size(&self) -> u32 { return ExprRepos::Size(self); }
    fn IsValidExprId(&self, id: u32) -> bool { return ExprRepos::IsValidExprId(self, id); }
    fn IsValidVarId(&self, id: u32) -> bool { return ExprRepos::IsValidVarId(self, id); }

    // Resolve the variable name at the requested index
    fn VarNameAt(&self, index: u32) -> &str { return ExprRepos::VarNameAt(self, index); }

    // Resolve variable attributes at the requested index
    fn VarAttrAt(&self, index: u32) -> &VarAttrib { return ExprRepos::VarAttrAt(self, index); }

    // Build a read-only inspection result
    fn Inspect(&self, id: u32) -> Result<ExprView<'_>, ExprReadError> { return ExprRepos::Inspect(self, id); }
}

impl IExprRead for CompactExprStore
{
    fn Size(&self) -> u32 { return CompactExprStore::Size(self); }
    fn IsValidExprId(&self, id: u32) -> bool { return id < self.Size(); }
    fn IsValidVarId(&self, id: u32) -> bool { return id < self.SzVar(); }

    // Resolve the variable name at the requested index
    fn VarNameAt(&self, index: u32) -> &str { return CompactExprStore::VarNameAt(self, index); }

    // Resolve variable attributes at the requested index
    fn VarAttrAt(&self, index: u32) -> &VarAttrib { return CompactExprStore::VarAttrAt(self, index); }

    // Build a read-only inspection result
    fn Inspect(&self, id: u32) -> Result<ExprView<'_>, ExprReadError> { return CompactExprStore::Inspect(self, id); }
}

//-------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum EvalError
{
    DivisionByZero,
    DomainError(String),
    UndefinedVariable(u32),
    UndefinedVariableName(String),
    InvalidNode(u32),
    RecursionLimitExceeded,
    AssumptionViolated
    {
        var_id: u32,
        reason: &'static str,
    },
    UnknownFunction(String),
    UnsupportedNode(u32),
    NodeBudgetExceeded
    {
        limit:   u32,
        visited: u32,
    },
    EdgeBudgetExceeded
    {
        limit:     u32,
        traversed: u32,
    },
    SharedVisitBudgetExceeded
    {
        limit:         u32,
        shared_visits: u32,
    },
    ResultBudgetExceeded
    {
        limit:    u32,
        computed: u32,
    },
    DeadlineExceeded,
    Cancelled,
}

//-------------------------------------------------------------------------------------------------

impl fmt::Display for EvalError
{
    // Format numerical evaluation errors
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result
    {
        match self
        {
            Self::DivisionByZero => write!(f, "Division by zero"),
            Self::DomainError(msg) => write!(f, "Domain error: {}", msg),
            Self::UndefinedVariable(id) => write!(f, "Undefined variable ID {}", id),
            Self::UndefinedVariableName(name) => write!(f, "Undefined variable '{}'", name),
            Self::InvalidNode(id) => write!(f, "Invalid expression node ID {}", id),
            Self::RecursionLimitExceeded => write!(f, "Evaluator recursion limit exceeded"),
            Self::AssumptionViolated { var_id, reason } =>
            {
                write!(f, "Assumption violated for variable ID {}: {}", var_id, reason)
            }
            Self::UnknownFunction(name) => write!(f, "Unknown function '{}'", name),
            Self::UnsupportedNode(id) => write!(f, "Unsupported expression node ID {}", id),
            Self::NodeBudgetExceeded { limit, visited } =>
            {
                write!(f, "Node budget exceeded: visited {} > limit {}", visited, limit)
            }
            Self::EdgeBudgetExceeded { limit, traversed } =>
            {
                write!(f, "Edge budget exceeded: traversed {} > limit {}", traversed, limit)
            }
            Self::SharedVisitBudgetExceeded { limit, shared_visits } =>
            {
                write!(f, "Shared-node visit budget exceeded: visited {} > limit {}", shared_visits, limit)
            }
            Self::ResultBudgetExceeded { limit, computed } =>
            {
                write!(f, "Result budget exceeded: computed {} > limit {}", computed, limit)
            }
            Self::DeadlineExceeded => write!(f, "Evaluation deadline exceeded"),
            Self::Cancelled => write!(f, "Evaluation cancelled"),
        }
    }
}

//-------------------------------------------------------------------------------------------------

/// Configurable resource limits and cooperative cancellation boundaries for evaluation.
#[derive(Clone, Debug)]
pub struct EvalLimits<'a>
{
    pub _MaxDepth:        u32,
    pub _MaxNodes:        u32,
    pub _MaxEdges:        u32,
    pub _MaxResults:      u32,
    pub _MaxSharedVisits: u32,
    pub _Deadline:        Option<Instant>,
    pub _CancelFlag:      Option<&'a AtomicBool>,
}

impl<'a> Default for EvalLimits<'a>
{
    // Construct the default EvalLimits
    fn default() -> Self
    {
        Self {
            _MaxDepth:        ExprRepos::K_MAX_TREE_DEPTH,
            _MaxNodes:        100_000,
            _MaxEdges:        200_000,
            _MaxResults:      10_000,
            _MaxSharedVisits: 50_000,
            _Deadline:        None,
            _CancelFlag:      None,
        }
    }
}

//-------------------------------------------------------------------------------------------------

/// Operational work counters recorded during expression evaluation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EvalCounters
{
    pub _NodesVisited:    u32,
    pub _EdgesTraversed:  u32,
    pub _SharedVisits:    u32,
    pub _ResultsComputed: u32,
    pub _PeakDepth:       u32,
}

//-------------------------------------------------------------------------------------------------

/// Evaluated outcome including computed value and execution telemetry.
#[derive(Clone, Debug, PartialEq)]
pub struct EvalOutcome<T>
{
    pub _Value:    T,
    pub _Counters: EvalCounters,
}

//-------------------------------------------------------------------------------------------------

/// Request, memo-hit, and actual-computation counts for a memoized evaluation pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EvalMemoStats
{
    pub _Requests:     u32,
    pub _MemoHits:     u32,
    pub _Computations: u32,
}

//-------------------------------------------------------------------------------------------------

/// Evaluated outcome including value, execution counters, and memoization telemetry.
#[derive(Clone, Debug, PartialEq)]
pub struct EvalMemoOutcome<T>
{
    pub _Value:    T,
    pub _Counters: EvalCounters,
    pub _Memo:     EvalMemoStats,
}

//-------------------------------------------------------------------------------------------------

const K_MEMO_ACTIVE: u8 = 1;
const K_MEMO_DONE:   u8 = 2;

/// Cached expression value with generation, visit state, and subtree-depth metadata.
#[derive(Clone, Copy, Default)]
struct EvalMemoSlot
{
    _Gen:          u32,
    _State:        u8,
    _Value:        f64,
    _SubtreeDepth: u32,
}

/// Reusable per-pass memoization workspace for DAG expression evaluation.
///
/// Generation stamps invalidate all cached values between passes without reallocating slots.
pub struct EvalWorkspace
{
    _Slots: Buff<EvalMemoSlot>,
    _Gen:   u32,
}

impl Default for EvalWorkspace
{
    // Construct the default EvalWorkspace
    fn default() -> Self { return Self::New(); }
}

impl EvalWorkspace
{
    // Construct EvalWorkspace
    pub fn New() -> Self
    {
        return Self {
            _Slots: Buff::New(),
            _Gen:   0,
        };
    }

    // Begin pass
    fn BeginPass(&mut self, nodeCount: u32) -> u32
    {
        self._Gen = self._Gen.wrapping_add(1);
        if self._Gen == 0 || self._Slots.Size() < nodeCount
        {
            self._Slots = Buff::FromDispenser(nodeCount, |_| EvalMemoSlot::default());
            self._Gen = 1;
        }
        return self._Gen;
    }

    // Evaluate the current expression or geometry
    pub fn Evaluate(
        &mut self,
        repos: &ExprRepos,
        root: u32,
        bindings: Arr<'_, f64>,
    ) -> Result<f64, EvalError>
    {
        return self.EvaluateValueWithLimits(repos, root, bindings, &EvalLimits::default());
    }

    /// Evaluates an expression root with per-pass DAG memoization and limit enforcement,
    /// skipping optional diagnostic statistics such as peak depth and memo hit counts.
    pub fn EvaluateValueWithLimits(
        &mut self,
        repos: &ExprRepos,
        root: u32,
        bindings: Arr<'_, f64>,
        limits: &EvalLimits<'_>,
    ) -> Result<f64, EvalError>
    {
        let passGen = self.BeginPass(repos.Size());
        let mut state = MemoEvalState {
            limits,
            counters: EvalCounters::default(),
            memo: EvalMemoStats::default(),
            slots: &mut self._Slots,
            passGen,
        };
        let (val, _) = EvaluateNodeMemoizedOn::<ExprRepos, false>(repos, root, bindings, 0, &mut state)?;
        state.counters._ResultsComputed = state.counters._ResultsComputed.saturating_add(1);
        if state.counters._ResultsComputed > state.limits._MaxResults
        {
            return Err(EvalError::ResultBudgetExceeded {
                limit:    state.limits._MaxResults,
                computed: state.counters._ResultsComputed,
            });
        }
        return Ok(val);
    }

    // Evaluate with limits
    pub fn EvaluateWithLimits(
        &mut self,
        repos: &ExprRepos,
        root: u32,
        bindings: Arr<'_, f64>,
        limits: &EvalLimits<'_>,
    ) -> Result<EvalMemoOutcome<f64>, EvalError>
    {
        let outcome = self.EvaluateOutcomeWithLimits(repos, root, bindings, limits);
        return match outcome._Value
        {
            Ok(val) => Ok(EvalMemoOutcome {
                _Value:    val,
                _Counters: outcome._Counters,
                _Memo:     outcome._Memo,
            }),
            Err(err) => Err(err),
        };
    }

    // Evaluate outcome with limits
    pub fn EvaluateOutcomeWithLimits(
        &mut self,
        repos: &ExprRepos,
        root: u32,
        bindings: Arr<'_, f64>,
        limits: &EvalLimits<'_>,
    ) -> EvalMemoOutcome<Result<f64, EvalError>>
    {
        return self.EvaluateReadOutcomeWithLimits(repos, root, bindings, limits);
    }

    // Evaluate read outcome with limits
    pub fn EvaluateReadOutcomeWithLimits<R: IExprRead>(
        &mut self,
        repos: &R,
        root: u32,
        bindings: Arr<'_, f64>,
        limits: &EvalLimits<'_>,
    ) -> EvalMemoOutcome<Result<f64, EvalError>>
    {
        let passGen = self.BeginPass(repos.Size());
        let mut state = MemoEvalState {
            limits,
            counters: EvalCounters::default(),
            memo: EvalMemoStats::default(),
            slots: &mut self._Slots,
            passGen,
        };
        let res = match EvaluateNodeMemoizedOn::<R, true>(repos, root, bindings, 0, &mut state)
        {
            Ok((val, _)) =>
            {
                state.counters._ResultsComputed = state.counters._ResultsComputed.saturating_add(1);
                if state.counters._ResultsComputed > state.limits._MaxResults
                {
                    Err(EvalError::ResultBudgetExceeded {
                        limit:    state.limits._MaxResults,
                        computed: state.counters._ResultsComputed,
                    })
                }
                else
                {
                    Ok(val)
                }
            }
            Err(err) => Err(err),
        };
        return EvalMemoOutcome {
            _Value:    res,
            _Counters: state.counters,
            _Memo:     state.memo,
        };
    }

    // Evaluate many outcome with limits
    pub fn EvaluateManyOutcomeWithLimits(
        &mut self,
        repos: &ExprRepos,
        roots: Arr<'_, u32>,
        bindings: Arr<'_, f64>,
        limits: &EvalLimits<'_>,
    ) -> EvalMemoOutcome<Result<Buff<f64>, EvalError>>
    {
        let passGen = self.BeginPass(repos.Size());
        let mut state = MemoEvalState {
            limits,
            counters: EvalCounters::default(),
            memo: EvalMemoStats::default(),
            slots: &mut self._Slots,
            passGen,
        };
        let rootCount = roots.Size();
        let mut out = Stash::WithCapacity(rootCount);
        let mut r = 0u32;
        while r < rootCount
        {
            let val = match EvaluateNodeMemoizedOn::<ExprRepos, true>(repos, roots[r], bindings, 0, &mut state)
            {
                Ok((v, _)) => v,
                Err(err) =>
                {
                    return EvalMemoOutcome {
                        _Value:    Err(err),
                        _Counters: state.counters,
                        _Memo:     state.memo,
                    };
                }
            };
            state.counters._ResultsComputed = state.counters._ResultsComputed.saturating_add(1);
            if state.counters._ResultsComputed > state.limits._MaxResults
            {
                return EvalMemoOutcome {
                    _Value:    Err(EvalError::ResultBudgetExceeded {
                        limit:    state.limits._MaxResults,
                        computed: state.counters._ResultsComputed,
                    }),
                    _Counters: state.counters,
                    _Memo:     state.memo,
                };
            }
            out.Push(val);
            r += 1;
        }
        return EvalMemoOutcome {
            _Value:    Ok(out.IntoBuff()),
            _Counters: state.counters,
            _Memo:     state.memo,
        };
    }
}

//-------------------------------------------------------------------------------------------------

/// Per-evaluation limits, counters, and expression-visit counts.
struct EvalState<'s, 'a>
{
    limits:      &'s EvalLimits<'a>,
    counters:    EvalCounters,
    visitCounts: Buff<u32>,
}

/// Per-evaluation state that additionally consults and updates the memo workspace.
struct MemoEvalState<'s, 'a, 'w>
{
    limits:   &'s EvalLimits<'a>,
    counters: EvalCounters,
    memo:     EvalMemoStats,
    slots:    &'w mut Buff<EvalMemoSlot>,
    passGen:  u32,
}

//-------------------------------------------------------------------------------------------------

impl ExprRepos
{
    /// Evaluates an expression root subject to explicit budgets and cancellation checkpoints,
    /// retaining work counters on both success and failure.
    pub fn EvaluateOutcomeWithLimits(
        &self,
        root: u32,
        bindings: Arr<'_, f64>,
        limits: &EvalLimits<'_>,
    ) -> EvalOutcome<Result<f64, EvalError>>
    {
        let mut state = EvalState {
            limits,
            counters: EvalCounters::default(),
            visitCounts: Buff::FromDispenser(self.Size(), |_| 0),
        };
        let res = match self.EvaluateNode::<true>(root, bindings, 0, &mut state)
        {
            Ok(val) =>
            {
                state.counters._ResultsComputed = state.counters._ResultsComputed.saturating_add(1);
                if state.counters._ResultsComputed > state.limits._MaxResults
                {
                    Err(EvalError::ResultBudgetExceeded {
                        limit:    state.limits._MaxResults,
                        computed: state.counters._ResultsComputed,
                    })
                }
                else
                {
                    Ok(val)
                }
            }
            Err(err) => Err(err),
        };
        return EvalOutcome {
            _Value:    res,
            _Counters: state.counters,
        };
    }

    /// Evaluates an expression root subject to explicit budgets and cancellation checkpoints.
    pub fn EvaluateWithLimits(
        &self,
        root: u32,
        bindings: Arr<'_, f64>,
        limits: &EvalLimits<'_>,
    ) -> Result<EvalOutcome<f64>, EvalError>
    {
        let outcome = self.EvaluateOutcomeWithLimits(root, bindings, limits);
        return match outcome._Value
        {
            Ok(val) => Ok(EvalOutcome {
                _Value:    val,
                _Counters: outcome._Counters,
            }),
            Err(err) => Err(err),
        };
    }

    /// Evaluates an expression root using default resource limits without collecting optional diagnostics.
    pub fn Evaluate(&self, root: u32, bindings: Arr<'_, f64>) -> Result<f64, EvalError>
    {
        return self.EvaluateValueWithLimits(root, bindings, &EvalLimits::default());
    }

    /// Evaluates an expression root with limit enforcement, skipping optional diagnostics such as peak depth.
    pub fn EvaluateValueWithLimits(
        &self,
        root: u32,
        bindings: Arr<'_, f64>,
        limits: &EvalLimits<'_>,
    ) -> Result<f64, EvalError>
    {
        let mut state = EvalState {
            limits,
            counters: EvalCounters::default(),
            visitCounts: Buff::FromDispenser(self.Size(), |_| 0),
        };
        let val = self.EvaluateNode::<false>(root, bindings, 0, &mut state)?;
        state.counters._ResultsComputed = state.counters._ResultsComputed.saturating_add(1);
        if state.counters._ResultsComputed > state.limits._MaxResults
        {
            return Err(EvalError::ResultBudgetExceeded {
                limit:    state.limits._MaxResults,
                computed: state.counters._ResultsComputed,
            });
        }
        return Ok(val);
    }

    /// Evaluates an expression root with named variable bindings and explicit limits,
    /// retaining work counters on both success and failure.
    pub fn EvaluateNamedOutcomeWithLimits(
        &self,
        root: u32,
        namedBindings: Arr<'_, (&str, f64)>,
        limits: &EvalLimits<'_>,
    ) -> EvalOutcome<Result<f64, EvalError>>
    {
        let varCount = self.SzVar();
        let mut values = Buff::<f64>::FromDispenser(varCount, |_| f64::NAN);
        let bindCount = namedBindings.Size();
        let mut b = 0u32;
        while b < bindCount
        {
            let (name, val) = namedBindings[b];
            let varId = self.FindVar(name);
            if varId == u32::MAX
            {
                return EvalOutcome {
                    _Value:    Err(EvalError::UndefinedVariableName(name.to_string())),
                    _Counters: EvalCounters::default(),
                };
            }
            values[varId] = val;
            b += 1;
        }

        return self.EvaluateOutcomeWithLimits(root, values.Arr(), limits);
    }

    /// Evaluates an expression root with named variable bindings and explicit limits.
    pub fn EvaluateNamedWithLimits(
        &self,
        root: u32,
        namedBindings: Arr<'_, (&str, f64)>,
        limits: &EvalLimits<'_>,
    ) -> Result<EvalOutcome<f64>, EvalError>
    {
        let outcome = self.EvaluateNamedOutcomeWithLimits(root, namedBindings, limits);
        return match outcome._Value
        {
            Ok(val) => Ok(EvalOutcome {
                _Value:    val,
                _Counters: outcome._Counters,
            }),
            Err(err) => Err(err),
        };
    }

    /// Evaluates an expression root with named variable bindings using default resource limits.
    pub fn EvaluateNamed(
        &self,
        root: u32,
        namedBindings: Arr<'_, (&str, f64)>,
    ) -> Result<f64, EvalError>
    {
        let outcome = self.EvaluateNamedWithLimits(root, namedBindings, &EvalLimits::default())?;
        return Ok(outcome._Value);
    }

    /// Evaluates every element of a tensor expression with explicit resource limits,
    /// retaining work counters on both success and failure.
    pub fn EvaluateTensorOutcomeWithLimits(
        &self,
        tensor: &TensorExpr,
        bindings: Arr<'_, f64>,
        limits: &EvalLimits<'_>,
    ) -> EvalOutcome<Result<Buff<f64>, EvalError>>
    {
        let mut state = EvalState {
            limits,
            counters: EvalCounters::default(),
            visitCounts: Buff::FromDispenser(self.Size(), |_| 0),
        };
        let total = tensor.TotalElements();
        let mut stash = Stash::WithCapacity(total);
        let mut k = 0u32;
        while k < total
        {
            let exprId = tensor._Elems[k];
            let val = match self.EvaluateNode::<true>(exprId, bindings, 0, &mut state)
            {
                Ok(v) => v,
                Err(err) =>
                {
                    return EvalOutcome {
                        _Value:    Err(err),
                        _Counters: state.counters,
                    };
                }
            };
            state.counters._ResultsComputed = state.counters._ResultsComputed.saturating_add(1);
            if state.counters._ResultsComputed > state.limits._MaxResults
            {
                return EvalOutcome {
                    _Value:    Err(EvalError::ResultBudgetExceeded {
                        limit:    state.limits._MaxResults,
                        computed: state.counters._ResultsComputed,
                    }),
                    _Counters: state.counters,
                };
            }
            stash.Push(val);
            k += 1;
        }
        return EvalOutcome {
            _Value:    Ok(stash.IntoBuff()),
            _Counters: state.counters,
        };
    }

    /// Evaluates every element of a tensor expression with explicit resource limits.
    pub fn EvaluateTensorWithLimits(
        &self,
        tensor: &TensorExpr,
        bindings: Arr<'_, f64>,
        limits: &EvalLimits<'_>,
    ) -> Result<EvalOutcome<Buff<f64>>, EvalError>
    {
        let outcome = self.EvaluateTensorOutcomeWithLimits(tensor, bindings, limits);
        return match outcome._Value
        {
            Ok(val) => Ok(EvalOutcome {
                _Value:    val,
                _Counters: outcome._Counters,
            }),
            Err(err) => Err(err),
        };
    }

    /// Evaluates every element of a tensor expression using default resource limits.
    pub fn EvaluateTensor(
        &self,
        tensor: &TensorExpr,
        bindings: Arr<'_, f64>,
    ) -> Result<Buff<f64>, EvalError>
    {
        let outcome = self.EvaluateTensorWithLimits(tensor, bindings, &EvalLimits::default())?;
        return Ok(outcome._Value);
    }

    /// Evaluates every element of a tensor with named bindings and explicit limits.
    pub fn EvaluateTensorNamedWithLimits(
        &self,
        tensor: &TensorExpr,
        namedBindings: Arr<'_, (&str, f64)>,
        limits: &EvalLimits<'_>,
    ) -> Result<EvalOutcome<Buff<f64>>, EvalError>
    {
        let varCount = self.SzVar();
        let mut values = Buff::<f64>::FromDispenser(varCount, |_| f64::NAN);
        let bindCount = namedBindings.Size();
        let mut b = 0u32;
        while b < bindCount
        {
            let (name, val) = namedBindings[b];
            let varId = self.FindVar(name);
            if varId == u32::MAX
            {
                return Err(EvalError::UndefinedVariableName(name.to_string()));
            }
            values[varId] = val;
            b += 1;
        }
        return self.EvaluateTensorWithLimits(tensor, values.Arr(), limits);
    }

    /// Evaluates every element of a tensor with named variable bindings using default resource limits.
    pub fn EvaluateTensorNamed(
        &self,
        tensor: &TensorExpr,
        namedBindings: Arr<'_, (&str, f64)>,
    ) -> Result<Buff<f64>, EvalError>
    {
        let outcome = self.EvaluateTensorNamedWithLimits(tensor, namedBindings, &EvalLimits::default())?;
        return Ok(outcome._Value);
    }

    /// Evaluates an expression root with per-pass DAG memoization using default resource limits.
    pub fn EvaluateMemoized(&self, root: u32, bindings: Arr<'_, f64>) -> Result<f64, EvalError>
    {
        let mut ws = EvalWorkspace::New();
        return ws.Evaluate(self, root, bindings);
    }

    /// Evaluates an expression root with per-pass DAG memoization and explicit limits.
    pub fn EvaluateMemoizedWithLimits(
        &self,
        root: u32,
        bindings: Arr<'_, f64>,
        limits: &EvalLimits<'_>,
    ) -> Result<EvalMemoOutcome<f64>, EvalError>
    {
        let mut ws = EvalWorkspace::New();
        return ws.EvaluateWithLimits(self, root, bindings, limits);
    }

    /// Evaluates an expression root with per-pass DAG memoization and explicit limits,
    /// retaining counters and memoization telemetry on both success and failure.
    pub fn EvaluateMemoizedOutcomeWithLimits(
        &self,
        root: u32,
        bindings: Arr<'_, f64>,
        limits: &EvalLimits<'_>,
    ) -> EvalMemoOutcome<Result<f64, EvalError>>
    {
        let mut ws = EvalWorkspace::New();
        return ws.EvaluateOutcomeWithLimits(self, root, bindings, limits);
    }

    /// Evaluates multiple roots in a single memoized pass for one set of variable bindings.
    pub fn EvaluateManyMemoizedOutcomeWithLimits(
        &self,
        roots: Arr<'_, u32>,
        bindings: Arr<'_, f64>,
        limits: &EvalLimits<'_>,
    ) -> EvalMemoOutcome<Result<Buff<f64>, EvalError>>
    {
        let mut ws = EvalWorkspace::New();
        return ws.EvaluateManyOutcomeWithLimits(self, roots, bindings, limits);
    }

    // Step child
    fn StepChild<const COLLECT_DIAGNOSTICS: bool>(
        &self,
        childId: u32,
        bindings: Arr<'_, f64>,
        depth: u32,
        state: &mut EvalState<'_, '_>,
    ) -> Result<f64, EvalError>
    {
        state.counters._EdgesTraversed = state.counters._EdgesTraversed.saturating_add(1);
        if state.counters._EdgesTraversed > state.limits._MaxEdges
        {
            return Err(EvalError::EdgeBudgetExceeded {
                limit:     state.limits._MaxEdges,
                traversed: state.counters._EdgesTraversed,
            });
        }
        return self.EvaluateNode::<COLLECT_DIAGNOSTICS>(childId, bindings, depth + 1, state);
    }

    // Evaluate node
    fn EvaluateNode<const COLLECT_DIAGNOSTICS: bool>(
        &self,
        id: u32,
        bindings: Arr<'_, f64>,
        depth: u32,
        state: &mut EvalState<'_, '_>,
    ) -> Result<f64, EvalError>
    {
        if let Some(flag) = state.limits._CancelFlag
            && flag.load(Ordering::Relaxed)
        {
            return Err(EvalError::Cancelled);
        }
        if let Some(deadline) = state.limits._Deadline
            && Instant::now() >= deadline
        {
            return Err(EvalError::DeadlineExceeded);
        }
        if depth >= state.limits._MaxDepth
        {
            return Err(EvalError::RecursionLimitExceeded);
        }
        if COLLECT_DIAGNOSTICS
        {
            state.counters._PeakDepth = state.counters._PeakDepth.max(depth);
        }

        if !self.IsValidExprId(id)
        {
            return Err(EvalError::InvalidNode(id));
        }

        state.counters._NodesVisited = state.counters._NodesVisited.saturating_add(1);
        if state.counters._NodesVisited > state.limits._MaxNodes
        {
            return Err(EvalError::NodeBudgetExceeded {
                limit:   state.limits._MaxNodes,
                visited: state.counters._NodesVisited,
            });
        }

        if id < state.visitCounts.Size()
        {
            let count = state.visitCounts[id];
            if count > 0
            {
                state.counters._SharedVisits = state.counters._SharedVisits.saturating_add(1);
                if state.counters._SharedVisits > state.limits._MaxSharedVisits
                {
                    return Err(EvalError::SharedVisitBudgetExceeded {
                        limit:         state.limits._MaxSharedVisits,
                        shared_visits: state.counters._SharedVisits,
                    });
                }
            }
            state.visitCounts[id] = count.saturating_add(1);
        }

        match self.Inspect(id)
        {
            Err(ExprReadError::InvalidId(_) | ExprReadError::EmptyNode(_)) =>
            {
                return Err(EvalError::InvalidNode(id));
            }
            Err(ExprReadError::UnsupportedNode(_)) =>
            {
                return Err(EvalError::UnsupportedNode(id));
            }
            Ok(node) =>
            {
                match node
                {
                    ExprView::Real(value) =>
                    {
                        return Ok(value);
                    }
                    ExprView::Var(varIndex) =>
                    {
                        return EvalVarValueOn(self, varIndex, bindings);
                    }
                    ExprView::Sum(poly) =>
                    {
                        let coSize = poly.CommonSize();
                        let size = poly.SizeChild();
                        let mut total = 0.0;
                        let mut i = 0u32;
                        while i < coSize
                        {
                            let t = self.StepChild::<COLLECT_DIAGNOSTICS>(poly.Child(i), bindings, depth, state)?;
                            total += t;
                            i += 1;
                        }
                        while i < size
                        {
                            let t = self.StepChild::<COLLECT_DIAGNOSTICS>(poly.Child(i), bindings, depth, state)?;
                            total -= t;
                            i += 1;
                        }
                        return Ok(total);
                    }
                    ExprView::Prod(poly) =>
                    {
                        let coSize = poly.CommonSize();
                        let size = poly.SizeChild();
                        let mut numer = 1.0;
                        let mut denom = 1.0;
                        let mut i = 0u32;
                        while i < coSize
                        {
                            let factor = self.StepChild::<COLLECT_DIAGNOSTICS>(poly.Child(i), bindings, depth, state)?;
                            numer *= factor;
                            i += 1;
                        }
                        while i < size
                        {
                            let factor = self.StepChild::<COLLECT_DIAGNOSTICS>(poly.Child(i), bindings, depth, state)?;
                            if factor == 0.0 || factor == -0.0
                            {
                                return Err(EvalError::DivisionByZero);
                            }
                            denom *= factor;
                            i += 1;
                        }
                        if denom == 0.0 || denom == -0.0
                        {
                            return Err(EvalError::DivisionByZero);
                        }
                        return Ok(numer / denom);
                    }
                    ExprView::Pow(poly) =>
                    {
                        if poly.SizeChild() < 2
                        {
                            return Err(EvalError::DomainError("Power expression missing operands".to_string()));
                        }
                        let base = self.StepChild::<COLLECT_DIAGNOSTICS>(poly.Child(0), bindings, depth, state)?;
                        let exponent = self.StepChild::<COLLECT_DIAGNOSTICS>(poly.Child(1), bindings, depth, state)?;
                        return EvalPowOp(base, exponent);
                    }
                    ExprView::Cond { condition, ifTrue, ifFalse } =>
                    {
                        let c = self.StepChild::<COLLECT_DIAGNOSTICS>(condition, bindings, depth, state)?;
                        let isTrue = c != 0.0 && !c.is_nan();
                        return if isTrue
                        {
                            self.StepChild::<COLLECT_DIAGNOSTICS>(ifTrue, bindings, depth, state)
                        }
                        else
                        {
                            self.StepChild::<COLLECT_DIAGNOSTICS>(ifFalse, bindings, depth, state)
                        };
                    }
                    ExprView::Logic { op, left, right } =>
                    {
                        if right == u32::MAX
                        {
                            if op != LogicOp::Not
                            {
                                return Err(EvalError::DomainError("Unary logic operator must be Not".to_string()));
                            }
                            let val = self.StepChild::<COLLECT_DIAGNOSTICS>(left, bindings, depth, state)?;
                            let isTrue = val != 0.0 && !val.is_nan();
                            return Ok(if isTrue { 0.0 } else { 1.0 });
                        }
                        match op
                        {
                            LogicOp::And =>
                            {
                                let l = self.StepChild::<COLLECT_DIAGNOSTICS>(left, bindings, depth, state)?;
                                if l == 0.0 || l.is_nan()
                                {
                                    return Ok(0.0);
                                }
                                let r = self.StepChild::<COLLECT_DIAGNOSTICS>(right, bindings, depth, state)?;
                                return Ok(if r != 0.0 && !r.is_nan() { 1.0 } else { 0.0 });
                            }
                            LogicOp::Or =>
                            {
                                let l = self.StepChild::<COLLECT_DIAGNOSTICS>(left, bindings, depth, state)?;
                                if l != 0.0 && !l.is_nan()
                                {
                                    return Ok(1.0);
                                }
                                let r = self.StepChild::<COLLECT_DIAGNOSTICS>(right, bindings, depth, state)?;
                                return Ok(if r != 0.0 && !r.is_nan() { 1.0 } else { 0.0 });
                            }
                            LogicOp::Eq =>
                            {
                                let l = self.StepChild::<COLLECT_DIAGNOSTICS>(left, bindings, depth, state)?;
                                let r = self.StepChild::<COLLECT_DIAGNOSTICS>(right, bindings, depth, state)?;
                                return Ok(if l == r { 1.0 } else { 0.0 });
                            }
                            LogicOp::Ne =>
                            {
                                let l = self.StepChild::<COLLECT_DIAGNOSTICS>(left, bindings, depth, state)?;
                                let r = self.StepChild::<COLLECT_DIAGNOSTICS>(right, bindings, depth, state)?;
                                return Ok(if l != r { 1.0 } else { 0.0 });
                            }
                            LogicOp::Lt =>
                            {
                                let l = self.StepChild::<COLLECT_DIAGNOSTICS>(left, bindings, depth, state)?;
                                let r = self.StepChild::<COLLECT_DIAGNOSTICS>(right, bindings, depth, state)?;
                                return Ok(if l < r { 1.0 } else { 0.0 });
                            }
                            LogicOp::Le =>
                            {
                                let l = self.StepChild::<COLLECT_DIAGNOSTICS>(left, bindings, depth, state)?;
                                let r = self.StepChild::<COLLECT_DIAGNOSTICS>(right, bindings, depth, state)?;
                                return Ok(if l <= r { 1.0 } else { 0.0 });
                            }
                            LogicOp::Gt =>
                            {
                                let l = self.StepChild::<COLLECT_DIAGNOSTICS>(left, bindings, depth, state)?;
                                let r = self.StepChild::<COLLECT_DIAGNOSTICS>(right, bindings, depth, state)?;
                                return Ok(if l > r { 1.0 } else { 0.0 });
                            }
                            LogicOp::Ge =>
                            {
                                let l = self.StepChild::<COLLECT_DIAGNOSTICS>(left, bindings, depth, state)?;
                                let r = self.StepChild::<COLLECT_DIAGNOSTICS>(right, bindings, depth, state)?;
                                return Ok(if l >= r { 1.0 } else { 0.0 });
                            }
                            LogicOp::Not => unreachable!(),
                        }
                    }
                    ExprView::Func { name, arg: argId } =>
                    {
                        let arg = self.StepChild::<COLLECT_DIAGNOSTICS>(argId, bindings, depth, state)?;
                        return EvalFuncOp(name, arg);
                    }
                }
            }
        }
    }
}

//-------------------------------------------------------------------------------------------------

// Evaluate compact memoized
pub(crate) fn EvaluateCompactMemoized(
    compact: &CompactExprStore,
    root: u32,
    bindings: Arr<'_, f64>,
) -> Result<f64, EvalError>
{
    let mut ws = EvalWorkspace::New();
    let outcome = ws.EvaluateReadOutcomeWithLimits(compact, root, bindings, &EvalLimits::default());
    return outcome._Value;
}

//-------------------------------------------------------------------------------------------------

// Evaluate a variable against the supplied expression reader
fn EvalVarValueOn<R: IExprRead>(
    repos: &R,
    varIndex: u32,
    bindings: Arr<'_, f64>,
) -> Result<f64, EvalError>
{
    if !repos.IsValidVarId(varIndex) || varIndex >= bindings.Size()
    {
        return Err(EvalError::UndefinedVariable(varIndex));
    }
    let val = bindings[varIndex];
    if val.is_nan()
    {
        return Err(EvalError::DomainError(format!(
            "Variable '{}' (ID {}) is uninitialized or bound to NaN",
            repos.VarNameAt(varIndex),
            varIndex,
        )));
    }
    let attrib = repos.VarAttrAt(varIndex);
    if attrib.HasBits(VarKind::NonZero) && (val == 0.0 || val == -0.0)
    {
        return Err(EvalError::AssumptionViolated {
            var_id: varIndex,
            reason: "NonZero variable cannot be bound to zero",
        });
    }
    return Ok(val);
}

// Evaluate a child through the supplied reader and memo workspace
fn StepChildMemoizedOn<R: IExprRead, const COLLECT_DIAGNOSTICS: bool>(
    repos: &R,
    childId: u32,
    bindings: Arr<'_, f64>,
    depth: u32,
    state: &mut MemoEvalState<'_, '_, '_>,
) -> Result<(f64, u32), EvalError>
{
    state.counters._EdgesTraversed = state.counters._EdgesTraversed.saturating_add(1);
    if state.counters._EdgesTraversed > state.limits._MaxEdges
    {
        return Err(EvalError::EdgeBudgetExceeded {
            limit:     state.limits._MaxEdges,
            traversed: state.counters._EdgesTraversed,
        });
    }
    let (val, childSubDepth) = EvaluateNodeMemoizedOn::<R, COLLECT_DIAGNOSTICS>(
        repos,
        childId,
        bindings,
        depth + 1,
        state,
    )?;
    return Ok((val, childSubDepth.saturating_add(1)));
}

// Evaluate a node through the supplied reader and memo workspace
fn EvaluateNodeMemoizedOn<R: IExprRead, const COLLECT_DIAGNOSTICS: bool>(
    repos: &R,
    id: u32,
    bindings: Arr<'_, f64>,
    depth: u32,
    state: &mut MemoEvalState<'_, '_, '_>,
) -> Result<(f64, u32), EvalError>
    {
        if let Some(flag) = state.limits._CancelFlag
            && flag.load(Ordering::Relaxed)
        {
            return Err(EvalError::Cancelled);
        }
        if let Some(deadline) = state.limits._Deadline
            && Instant::now() >= deadline
        {
            return Err(EvalError::DeadlineExceeded);
        }
        if depth >= state.limits._MaxDepth
        {
            return Err(EvalError::RecursionLimitExceeded);
        }
        if !repos.IsValidExprId(id)
        {
            return Err(EvalError::InvalidNode(id));
        }

        if COLLECT_DIAGNOSTICS
        {
            state.memo._Requests = state.memo._Requests.saturating_add(1);
        }
        if id < state.slots.Size()
        {
            let slot = state.slots[id];
            if slot._Gen == state.passGen
            {
                if slot._State == K_MEMO_ACTIVE
                {
                    return Err(EvalError::RecursionLimitExceeded);
                }
                if slot._State == K_MEMO_DONE
                {
                    if depth.saturating_add(slot._SubtreeDepth) >= state.limits._MaxDepth
                    {
                        return Err(EvalError::RecursionLimitExceeded);
                    }
                    if COLLECT_DIAGNOSTICS
                    {
                        state.counters._PeakDepth = state
                            .counters
                            ._PeakDepth
                            .max(depth.saturating_add(slot._SubtreeDepth));
                    }
                    state.counters._NodesVisited = state.counters._NodesVisited.saturating_add(1);
                    if state.counters._NodesVisited > state.limits._MaxNodes
                    {
                        return Err(EvalError::NodeBudgetExceeded {
                            limit:   state.limits._MaxNodes,
                            visited: state.counters._NodesVisited,
                        });
                    }
                    state.counters._SharedVisits = state.counters._SharedVisits.saturating_add(1);
                    if state.counters._SharedVisits > state.limits._MaxSharedVisits
                    {
                        return Err(EvalError::SharedVisitBudgetExceeded {
                            limit:         state.limits._MaxSharedVisits,
                            shared_visits: state.counters._SharedVisits,
                        });
                    }
                    if COLLECT_DIAGNOSTICS
                    {
                        state.memo._MemoHits = state.memo._MemoHits.saturating_add(1);
                    }
                    return Ok((slot._Value, slot._SubtreeDepth));
                }
            }
        }

        if COLLECT_DIAGNOSTICS
        {
            state.counters._PeakDepth = state.counters._PeakDepth.max(depth);
        }
        state.counters._NodesVisited = state.counters._NodesVisited.saturating_add(1);
        if state.counters._NodesVisited > state.limits._MaxNodes
        {
            return Err(EvalError::NodeBudgetExceeded {
                limit:   state.limits._MaxNodes,
                visited: state.counters._NodesVisited,
            });
        }
        if COLLECT_DIAGNOSTICS
        {
            state.memo._Computations = state.memo._Computations.saturating_add(1);
        }

        if id < state.slots.Size()
        {
            state.slots[id] = EvalMemoSlot {
                _Gen:          state.passGen,
                _State:        K_MEMO_ACTIVE,
                _Value:        0.0,
                _SubtreeDepth: 0,
            };
        }

        let node = match repos.Inspect(id)
        {
            Err(ExprReadError::InvalidId(_) | ExprReadError::EmptyNode(_)) =>
            {
                return Err(EvalError::InvalidNode(id));
            }
            Err(ExprReadError::UnsupportedNode(_)) =>
            {
                return Err(EvalError::UnsupportedNode(id));
            }
            Ok(node) => node,
        };

        let mut maxRelDepth = 0u32;
        let val = match node
        {
            ExprView::Real(value) => value,
            ExprView::Var(varIndex) => EvalVarValueOn(repos, varIndex, bindings)?,
            ExprView::Sum(poly) =>
            {
                let coSize = poly.CommonSize();
                let size = poly.SizeChild();
                let mut total = 0.0;
                let mut i = 0u32;
                while i < coSize
                {
                    let (t, rel) = StepChildMemoizedOn::<R, COLLECT_DIAGNOSTICS>(repos, poly.Child(i), bindings, depth, state)?;
                    maxRelDepth = maxRelDepth.max(rel);
                    total += t;
                    i += 1;
                }
                while i < size
                {
                    let (t, rel) = StepChildMemoizedOn::<R, COLLECT_DIAGNOSTICS>(repos, poly.Child(i), bindings, depth, state)?;
                    maxRelDepth = maxRelDepth.max(rel);
                    total -= t;
                    i += 1;
                }
                total
            }
            ExprView::Prod(poly) =>
            {
                let coSize = poly.CommonSize();
                let size = poly.SizeChild();
                let mut numer = 1.0;
                let mut denom = 1.0;
                let mut i = 0u32;
                while i < coSize
                {
                    let (factor, rel) =
                        StepChildMemoizedOn::<R, COLLECT_DIAGNOSTICS>(repos, poly.Child(i), bindings, depth, state)?;
                    maxRelDepth = maxRelDepth.max(rel);
                    numer *= factor;
                    i += 1;
                }
                while i < size
                {
                    let (factor, rel) =
                        StepChildMemoizedOn::<R, COLLECT_DIAGNOSTICS>(repos, poly.Child(i), bindings, depth, state)?;
                    maxRelDepth = maxRelDepth.max(rel);
                    if factor == 0.0 || factor == -0.0
                    {
                        return Err(EvalError::DivisionByZero);
                    }
                    denom *= factor;
                    i += 1;
                }
                if denom == 0.0 || denom == -0.0
                {
                    return Err(EvalError::DivisionByZero);
                }
                numer / denom
            }
            ExprView::Pow(poly) =>
            {
                if poly.SizeChild() < 2
                {
                    return Err(EvalError::DomainError(
                        "Power expression missing operands".to_string(),
                    ));
                }
                let (base, rel0) =
                    StepChildMemoizedOn::<R, COLLECT_DIAGNOSTICS>(repos, poly.Child(0), bindings, depth, state)?;
                let (exponent, rel1) =
                    StepChildMemoizedOn::<R, COLLECT_DIAGNOSTICS>(repos, poly.Child(1), bindings, depth, state)?;
                maxRelDepth = maxRelDepth.max(rel0).max(rel1);
                EvalPowOp(base, exponent)?
            }
            ExprView::Cond { condition, ifTrue, ifFalse } =>
            {
                let (c, relC) = StepChildMemoizedOn::<R, COLLECT_DIAGNOSTICS>(repos, condition, bindings, depth, state)?;
                maxRelDepth = maxRelDepth.max(relC);
                let isTrue = c != 0.0 && !c.is_nan();
                let (branchVal, relB) = if isTrue
                {
                    StepChildMemoizedOn::<R, COLLECT_DIAGNOSTICS>(repos, ifTrue, bindings, depth, state)?
                }
                else
                {
                    StepChildMemoizedOn::<R, COLLECT_DIAGNOSTICS>(repos, ifFalse, bindings, depth, state)?
                };
                maxRelDepth = maxRelDepth.max(relB);
                branchVal
            }
            ExprView::Logic { op, left, right } =>
            {
                if right == u32::MAX
                {
                    if op != LogicOp::Not
                    {
                        return Err(EvalError::DomainError(
                            "Unary logic operator must be Not".to_string(),
                        ));
                    }
                    let (v, rel) = StepChildMemoizedOn::<R, COLLECT_DIAGNOSTICS>(repos, left, bindings, depth, state)?;
                    maxRelDepth = maxRelDepth.max(rel);
                    let isTrue = v != 0.0 && !v.is_nan();
                    if isTrue { 0.0 } else { 1.0 }
                }
                else
                {
                    match op
                    {
                        LogicOp::And =>
                        {
                            let (l, relL) = StepChildMemoizedOn::<R, COLLECT_DIAGNOSTICS>(repos, left, bindings, depth, state)?;
                            maxRelDepth = maxRelDepth.max(relL);
                            if l == 0.0 || l.is_nan()
                            {
                                0.0
                            }
                            else
                            {
                                let (r, relR) =
                                    StepChildMemoizedOn::<R, COLLECT_DIAGNOSTICS>(repos, right, bindings, depth, state)?;
                                maxRelDepth = maxRelDepth.max(relR);
                                if r != 0.0 && !r.is_nan() { 1.0 } else { 0.0 }
                            }
                        }
                        LogicOp::Or =>
                        {
                            let (l, relL) = StepChildMemoizedOn::<R, COLLECT_DIAGNOSTICS>(repos, left, bindings, depth, state)?;
                            maxRelDepth = maxRelDepth.max(relL);
                            if l != 0.0 && !l.is_nan()
                            {
                                1.0
                            }
                            else
                            {
                                let (r, relR) =
                                    StepChildMemoizedOn::<R, COLLECT_DIAGNOSTICS>(repos, right, bindings, depth, state)?;
                                maxRelDepth = maxRelDepth.max(relR);
                                if r != 0.0 && !r.is_nan() { 1.0 } else { 0.0 }
                            }
                        }
                        LogicOp::Eq
                        | LogicOp::Ne
                        | LogicOp::Lt
                        | LogicOp::Le
                        | LogicOp::Gt
                        | LogicOp::Ge =>
                        {
                            let (l, relL) = StepChildMemoizedOn::<R, COLLECT_DIAGNOSTICS>(repos, left, bindings, depth, state)?;
                            let (r, relR) = StepChildMemoizedOn::<R, COLLECT_DIAGNOSTICS>(repos, right, bindings, depth, state)?;
                            maxRelDepth = maxRelDepth.max(relL).max(relR);
                            let cond = match op
                            {
                                LogicOp::Eq => l == r,
                                LogicOp::Ne => l != r,
                                LogicOp::Lt => l < r,
                                LogicOp::Le => l <= r,
                                LogicOp::Gt => l > r,
                                LogicOp::Ge => l >= r,
                                _ => unreachable!(),
                            };
                            if cond { 1.0 } else { 0.0 }
                        }
                        LogicOp::Not => unreachable!(),
                    }
                }
            }
            ExprView::Func { name, arg: argId } =>
            {
                let (arg, rel) = StepChildMemoizedOn::<R, COLLECT_DIAGNOSTICS>(repos, argId, bindings, depth, state)?;
                maxRelDepth = maxRelDepth.max(rel);
                EvalFuncOp(name, arg)?
            }
        };

        if id < state.slots.Size()
        {
            state.slots[id] = EvalMemoSlot {
                _Gen:          state.passGen,
                _State:        K_MEMO_DONE,
                _Value:        val,
                _SubtreeDepth: maxRelDepth,
            };
        }
        return Ok((val, maxRelDepth));
}

//-------------------------------------------------------------------------------------------------

// Eval power op
fn EvalPowOp(base: f64, exponent: f64) -> Result<f64, EvalError>
{
    if base == 0.0 && exponent < 0.0
    {
        return Err(EvalError::DivisionByZero);
    }
    if base < 0.0 && exponent.fract() != 0.0
    {
        return Err(EvalError::DomainError(format!(
            "Negative base {} cannot be raised to non-integer power {}",
            base, exponent,
        )));
    }
    return Ok(base.powf(exponent));
}

//-------------------------------------------------------------------------------------------------

// Eval func op
fn EvalFuncOp(name: &str, arg: f64) -> Result<f64, EvalError>
{
    return match name
    {
        "abs" => Ok(arg.abs()),
        "sqrt" =>
        {
            if arg < 0.0
            {
                Err(EvalError::DomainError(format!(
                    "sqrt of negative value {}",
                    arg
                )))
            }
            else
            {
                Ok(arg.sqrt())
            }
        }
        "exp" => Ok(arg.exp()),
        "ln" | "log" =>
        {
            if arg <= 0.0
            {
                Err(EvalError::DomainError(format!(
                    "log of non-positive value {}",
                    arg
                )))
            }
            else
            {
                Ok(arg.ln())
            }
        }
        "log10" =>
        {
            if arg <= 0.0
            {
                Err(EvalError::DomainError(format!(
                    "log10 of non-positive value {}",
                    arg
                )))
            }
            else
            {
                Ok(arg.log10())
            }
        }
        "sin" => Ok(arg.sin()),
        "cos" => Ok(arg.cos()),
        "tan" => Ok(arg.tan()),
        "sinh" => Ok(arg.sinh()),
        "cosh" => Ok(arg.cosh()),
        "tanh" => Ok(arg.tanh()),
        "floor" => Ok(arg.floor()),
        "ceil" => Ok(arg.ceil()),
        "round" => Ok(arg.round()),
        other => Err(EvalError::UnknownFunction(other.to_string())),
    };
}

//-------------------------------------------------------------------------------------------------
