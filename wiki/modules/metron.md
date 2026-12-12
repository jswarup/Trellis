# Metron — SAT & Arithmetic Constraint Framework

**Path:** [`src/atrium/metron/`](../../src/atrium/metron/) · **Export:** `trellis::metron`

Metron provides Trellis's shared Boolean satisfiability (**SAT**) solver, exact integer difference-logic (**IDL**) solver, and **DPLL(T)** satisfiability modulo theories (**SMT**) feedback loop. It powers both Rube's combinational circuit equivalence checking (`AigSatAdapter`) and Fresco's Boolean and integer difference constraints (`fresco/constraints.rs`).

## Architecture & Dataflow

```mermaid
flowchart LR
    Rube["Rube AigSatAdapter"] --> SatProb["SatProblem (contiguous clauses)"]
    Fresco["Fresco constraints.rs"] --> SmtProb["SmtProblem (SatProblem + DiffConstraints)"]
    SmtProb --> SatWs["SatWorkspace (iterative DPLL)"]
    SatProb --> SatWs
    SatWs -->|Boolean candidate| ArithWs["ArithWorkspace (Bellman-Ford)"]
    ArithWs -->|Negative-cycle conflict clause| SmtProb
    ArithWs -->|Exact i128 + bool model| Sol["SmtResult::Sat"]
```

## Ownership & Components

| Component | File | Responsibility & Ownership |
| --- | --- | --- |
| **SAT Core** | [`sat.rs`](../../src/atrium/metron/sat.rs) | `SatProblem` owns contiguous `Stash<Lit>` and `Stash<ClauseRange>` storage with transactional `AddClause` (deduplication, tautology omission, empty-clause tracking) and `EncodeAnd` / `EncodeOr` / `Assert`. `SatWorkspace` owns exclusive per-search assignments, trail, and decision frames for iterative DPLL under `SatLimits`. |
| **Integer Difference Logic** | [`arith.rs`](../../src/atrium/metron/arith.rs) | `DiffConstraint` (`x - y <= c` guarded by a signed `Lit`, with `K_ZERO_INT_VAR` for single-variable bounds, `ComplementBound`, `StrictBound`, and `Validate`) and `ArithWorkspace` running Bellman–Ford to return exact `i128` models or negative-cycle conflict literals. |
| **SMT Feedback Loop** | [`smt.rs`](../../src/atrium/metron/smt.rs) | `SmtProblem` and `SmtWorkspace::Solve` combine `SatWorkspace` and `ArithWorkspace`, learning blocking clauses from arithmetic conflicts while charging cumulative decisions and propagations to the enclosing `SatLimits`. |
| **Rube Circuit Adapter** | [`aiger.rs`](../../src/atrium/rube/aiger.rs) | `CombinationalAig` and `AigSatAdapter::PrepareOutput` validate and lower combinational AIGs into `SatProblem` (rejecting latches, mapping sparse input literals, and handling AIG constants `0`/`1`) for `CheckEquivalence` and `CheckEquivalenceWithLimits`. |
| **Fresco Constraint Adapter** | [`constraints.rs`](../../src/atrium/fresco/constraints.rs) | `PrepareFrescoConstraints`, `SolveFrescoConstraints`, and reusable `FrescoConstraintSession` validate reachable DAGs via `CompactExprStore::ReachableOrder`, normalize sorted declarations, Tseitin-encode Boolean connectives, lower `x <= c` / `x - y <= c` comparisons, and emit `ConstraintDiagnostic` with offending expression IDs for unsupported constructs. |

## Verification

Run the Metron unit tests and adapter suites from the repository root:

```powershell
cargo test --offline metron::_tests
cargo test --offline Metron
cargo test --offline Aig
cargo test --offline Adder4
```

See [Metron implementation plan](../plans/metron-implementation-plan.md) and [Metron enhancement plan](../plans/metron-integrated-enhancement-plan.md) for the completed Phases 0–6 specification and acceptance cases.
