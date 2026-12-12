# Metron — SAT & Arithmetic Constraint Framework

**Path:** `src/nexome/metron/` · **Export:** `trellis::metron`

Metron provides Trellis's shared Boolean satisfiability (**SAT**) solver, exact integer difference-logic (**IDL**) solver, and **DPLL(T)** satisfiability modulo theories (**SMT**) feedback loop. It powers both Rube's combinational circuit equivalence checking (`AigSatAdapter`) and Fresco's Boolean and integer difference constraints (`fresco/constraints.rs`).

## Architecture & Ownership

| Component | File | Responsibility & Ownership |
| --- | --- | --- |
| **SAT Core** | [`sat.rs`](../../src/nexome/metron/sat.rs) | `SatProblem` owns contiguous `Stash<Lit>` and `Stash<ClauseRange>` storage with transactional `AddClause` (deduplication, tautology omission, empty-clause tracking). `SatWorkspace` owns exclusive per-search assignments, trail, and decision frames for iterative trail-based DPLL under `SatLimits`. |
| **Integer Difference Logic** | [`arith.rs`](../../src/nexome/metron/arith.rs) | `DiffConstraint` (`x - y <= c` guarded by a signed `Lit`, with `K_ZERO_INT_VAR` for single-variable bounds) and `ArithWorkspace` running Bellman–Ford to return exact `i128` models or negative-cycle conflict literals. |
| **SMT Feedback Loop** | [`smt.rs`](../../src/nexome/metron/smt.rs) | `SmtProblem` and `SmtWorkspace::Solve` combine `SatWorkspace` and `ArithWorkspace`, learning blocking clauses from arithmetic conflicts while charging cumulative decisions/propagations to the enclosing `SatLimits`. |
| **Rube Circuit Adapter** | [`aiger.rs`](../../src/nexome/rube/aiger.rs) | `AigSatAdapter::PrepareOutput` lowers combinational AIGs into `SatProblem` (rejecting latches, mapping sparse input literals, and handling AIG constants `0`/`1`) for `CheckEquivalence` and `CheckEquivalenceWithLimits`. |
| **Fresco Constraint Adapter** | [`constraints.rs`](../../src/nexome/fresco/constraints.rs) | `PrepareFrescoConstraints` and `SolveFrescoConstraints` inspect `IExprRead` graphs (`ExprRepos` or `CompactExprStore`), Tseitin-encode Boolean connectives, normalize `x <= c` / `x - y <= c` comparisons, and emit `ConstraintDiagnostic` with offending expression IDs for unsupported constructs. |

## Verification

Run the Metron unit tests and adapter suites from the repository root:

```powershell
cargo test --offline metron::_tests
cargo test --offline MetronBooleanAndIntegerConstraints
cargo test --offline Aig
```

The [original implementation plan](../plans/metron-implementation-plan.md) defines the phase requirements. The [integration review and enhancement plan](../plans/metron-integrated-enhancement-plan.md) documents open checks for phases 0–4 and follow-on work for phases 5–6.

**Known issue at `88cebaf` (2026-12-12).** Rube's equivalence check can return an incorrect verdict for sparse input IDs. It can also accept latches and undefined references that the direct SAT adapter rejects. See the [reproduction cases](../plans/metron-integrated-enhancement-plan.md#start-with-a-wrong-equivalence-verdict).
