# Metron SAT and arithmetic constraint framework

**Original proposal, 2026-12-12.** **Status:** Phases 0–6 (including `FrescoConstraintSession`, shared `ReachableOrder` validation, `Adder4FixedWidthEquivalenceAndFaultDetection`, and `SmtPerformanceBaseline`) are implemented and verified. See [module guide](../modules/metron.md) and [integration review and enhancement plan](metron-integrated-enhancement-plan.md).

## Start with a formula that needs both engines

Suppose a Fresco formula says that an integer `x` must be at least 8 or at most 2. A second condition says `x` must be at most 5.

```text
((x >= 8) or (x <= 2)) and (x <= 5)
```

In this hand-worked example, a Boolean satisfiability solver, or **SAT solver**, can choose `x >= 8` and `x <= 5` to make the formula true at the level of its connective structure. The arithmetic solver sees that these two comparisons cannot hold for the same `x`. It sends back a clause saying at least one of them must be false. The SAT solver tries the other branch, and the arithmetic solver can now return `x = 2`. If both branches were impossible, the answer would be `Unsat`. This exchange between a Boolean solver and a solver for a specific domain is called **satisfiability modulo theories**, or SMT. [SAT and theory solver walkthrough](https://z3prover.github.io/papers/programmingz3.html#sec-cdclt)

Metron's first release should solve Boolean formulas and exact integer bounds and differences through Fresco. Rube's existing circuit equivalence check will call the same SAT core. The Rust library and Cove tests provide the initial entry points.

## Original starting point and intended ownership

This section describes the code before Metron. Rube now uses Metron for formal search.

Rube's `AigBuilder` constructs an AND-inverter graph (AIG), a circuit graph built from AND gates and negation. `CheckEquivalence` builds a miter whose output is true when the circuits differ, tries simulation, and encodes the miter as clauses for a private recursive `Dpll` solver when it needs formal search. The existing equivalence test uses three inputs, within the exhaustive simulation path's 16-input threshold. Fresco already parses logical connectives and comparisons. Its `IExprRead` interface lets a caller inspect both live and compact expression stores. [Rube equivalence pipeline](../../src/nexome/rube/aiger.rs) · [Rube tests](../../src/nexome/rube/_tests.rs) · [Fresco expression reads](../../src/nexome/fresco/eval.rs) · [Fresco syntax and values](../modules/fresco.md)

| Component | Data it owns | Handoff |
| --- | --- | --- |
| Rube circuit adapter | Circuit-to-SAT variable mapping, including the input bits needed for a counterexample | Adds clauses to a SAT problem and decodes a satisfying assignment into input order. |
| Metron SAT core | Validated clauses and variable IDs in the problem, with assignments, decisions, and propagation state in an exclusive solve workspace | Borrows the problem for one search and returns an owned assignment or a terminal status. |
| Fresco adapter | Source expression identities and the mapping from declared variables and comparisons to solver IDs | Borrows the expression graph during preparation and hands off an owned problem and source mapping. |
| Metron arithmetic solver | Exact normalized bounds, their signed Boolean literals, and scratch state for checking one assignment | Returns exact integer values or the signed comparisons that form a contradiction. |
| Metron SMT loop | The prepared problem, SAT and arithmetic workspaces, and the remaining budget | Checks a Boolean candidate, appends a justified conflict clause between searches, or publishes a complete result. |

Implement the framework under `src/nexome/metron/`. Start with `sat.rs` for the SAT core and add `smt.rs` for the feedback loop and first arithmetic check. Register `metron` with the other Nexome modules and export it as `trellis::metron`. Keep AIG lowering beside the circuit model in `rube/aiger.rs`. Put graph validation, variable declarations, and source diagnostics in `fresco/constraints.rs`. Both adapters depend on Metron's problem and result types. [Nexome module declarations](../../src/nexome/mod.rs) · [Trellis exports](../../src/lib.rs)

Use Trellis `Arr` and `MutArr` for read and write views, `Stash` for growing stores, `Buff` for owned results, and `USeg` for explicit ranges. Follow `CpuOutputPartition` for visible ownership and handoff. A single search owns its mutable workspace until it returns. Independent solves can later use separate workspaces against a shared read-only problem wherever the problem is immutable. [Engineering directives](../../agents/AGENTS.md) · [Ownership reference](../../src/salvus/flock/kernel.rs)

## Phase 0. Establish the baseline and settle the result contract

1. Run the existing Rube AIG equivalence case and a Fresco evaluator case. Record which paths they cover. Capture the public `CheckEquivalence` signature, the ordering and length of counterexample inputs, and the distinction between the input circuit and its generated miter.
2. Agree on result semantics for the new entry points. `Sat` carries an owned model. `Unsat` means the search established that no model exists for the prepared problem. `Unknown` carries a reason such as budget exhaustion, cancellation, or deadline. Invalid input and expressions outside the supported fragment produce diagnostics during preparation.
3. Choose the first arithmetic domain. Use exact mathematical integers with bounds of the form `x <= c` and `x - y <= c`, with explicit variable declarations. Defer general linear expressions and numerical fitting. Freeze a small collection of expected SAT, UNSAT, and interrupted cases to carry through later phases.

**Exit check.** A reviewer can tell what each result promises, which input domain it applies to, and which existing test reaches simulation or formal search. The [acceptance cases](#acceptance-cases) give the initial fixtures.

## Phase 1. Extract Rube's SAT search into Metron

1. Move the clause search out of `rube/aiger.rs` into `metron/sat.rs`. Give variables and signed literals explicit representations. A clause is a list of alternatives joined by `or`. The solver requires every clause to hold. Store literals contiguously with clause ranges so the problem can be borrowed and traversed without per-clause heap allocation. Wire the existing formal check to the moved search in the same change so the build has a single solver implementation. Phase 2 completes the circuit adapter and its coverage.
2. Validate variable references and size arithmetic before adding a clause. Define empty formulas as satisfiable and empty clauses as contradictory. Give duplicate literals and tautologies deterministic behavior. A failed append leaves the prior problem usable. Allow clause appends between solve calls so the SMT loop can retain learned exclusions.
3. Start with DPLL using unit propagation, decisions, and backtracking. A unit clause has one remaining way to become true. Use a trail of assignments and decision checkpoints in an exclusive workspace, so backtracking undoes a suffix of the trail. Bound preparation, clause and literal counts, and search work. Check cancellation or deadlines at bounded intervals. Count propagation work even when a run stops early.
4. Return a model only after a complete satisfying assignment has been established. Clear per-search assignments and decisions before the next solve. Verify every supplied or generated model against the clauses in tests. Compare small generated clause sets with exhaustive enumeration using fixed seeds.

**Exit check.** Direct Metron tests cover empty and unit clauses, contradictions, duplicate and opposite literals, a branch that must backtrack, spare variables, invalid IDs, failed append, append then re-solve, and a budget stop followed by a successful retry. At least one exhaustive check covers each terminal truth result. Tests exercise the SAT entry point directly.

## Phase 2. Complete the Rube circuit adapter

1. Extract the combinational AIG-to-clause adapter. Validate gate references and report latches as outside the combinational contract. Map actual input literals by declared input position, including sparse IDs accepted by the ASCII parser. Encode both directions of each gate equation, so asserting an output has the same meaning in the circuit and in the clauses. Handle AIG constant literals explicitly. Use the miter's single output as the asserted condition.
2. Use the adapter in the formal phase of `CheckEquivalence`. Preserve the simulation fast paths and the meanings of `Equivalent` and `Counterexample`. For a constant-true miter, return one bit per declared input and replay the witness. Use the existing `Result` to report interruption if a bounded formal solve stops. [Equivalence implementation](../../src/nexome/rube/aiger.rs) · [Stash allocation and extraction](../../src/pedestel/silo/stash.rs)
3. Add direct adapter cases for constant outputs, both literal polarities, sparse input IDs, and invalid references. Add a case with more than 16 inputs and a nonconstant miter that always evaluates to false, forcing the normal equivalence entry point into formal search. One fixture can compare `a` with `(a and b) or (a and not b)`, leave the other shared inputs unused, and assert that the builder keeps the miter output nonconstant. Re-simulate any returned counterexample on the original circuits.

**Exit check.** The Metron SAT tests and existing Rube AIG tests pass. The large equivalent fixture reaches formal search and yields `Equivalent`. A direct formal satisfiable case yields a witness that makes the asserted output true. Constant and interrupted cases preserve the contract.

## Phase 3. Solve Boolean expressions from Fresco

1. Add a Rust preparation entry point taking a read-only `IExprRead` source, one or more Boolean roots required to be true, and declarations keyed by Fresco variable ID. Support Boolean variables, `0` and `1`, and `and`, `or`, and `not`. Report the offending expression ID when the source uses an undeclared variable, an unsupported operation, or a repository assumption outside the supported semantics.
2. Validate reachable nodes, arity, IDs, cycles, and work limits. Encode each shared subexpression once by expression ID. Give repeated references to the same Fresco variable ID the same SAT variable. Carry a source map so names are display labels and distinct IDs remain distinct even when their names match.
3. Emit clauses directly for Fresco's Boolean connectives, with auxiliary variables for shared expressions as needed. This keeps the SAT core usable from both Fresco expressions and Rube circuit graphs. Publish the prepared problem only after validation and lowering succeed. Return model values in a stable order keyed by the declared IDs used by the roots.

**Exit check.** `(a or b) and not a` returns `a = false, b = true`. `a and not a` returns `Unsat`. Two individually satisfiable roots can be contradictory when required together. Shared subgraphs, same-name variables with distinct IDs, invalid graphs, and both `IExprRead` implementations give the expected result. Compare generated small Boolean graphs with exhaustive Fresco evaluation under `0` and `1` bindings.

## Phase 4. Add exact integer arithmetic and the SAT feedback loop

1. Extend Fresco preparation to accept declared integer variables in scalar comparisons of `x` or `x - y` with an integer constant. Recognize the sum view with one positive and one negative operand that Fresco uses for `x - y`. Normalize bound directions and strict comparisons into non-strict integer bounds. Lower equality to two bounds and disequality to the Boolean negation of equality. Reject other numeric operations and unsupported assumptions during preparation. For this graph API, accept finite integral Fresco `f64` values with magnitude at most `2^53 - 1` and define the constant by its stored value. A source-text API that promises exact decimal or larger integer literals will need to retain or parse those literals exactly before this conversion boundary. [Fresco expression views](../../src/nexome/fresco/exprview.rs) · [Subtraction construction](../../src/nexome/fresco/exprrepos.rs)
2. Give each normalized comparison a SAT literal and retain its arithmetic meaning. Check both polarities: when `x - y <= c` is false over integers, enforce `y - x <= -c - 1`. Make strict-bound adjustments and weight and distance arithmetic in a wider checked integer representation. Return exact integer model values through the arithmetic API.
3. Check a conjunction of bounds as a directed weighted graph. The bound `x - y <= c` creates an edge from `y` to `x` with weight `c`. Use a distinguished zero variable for bounds on a single variable and normalize the returned distances relative to it. Start Bellman–Ford with all distances at zero so it can detect contradictions in every component. A cycle whose weights add to a negative number proves a contradiction. Recover the cycle from predecessor edges and use their signed SAT literals as the explanation. [Arithmetic fragments and decision procedures](https://z3prover.github.io/papers/programmingz3.html#sec-arithmetic)
4. Start by checking complete Boolean candidates. If the arithmetic check finds a contradiction, add a clause containing the negations of the signed literals in that explanation, then solve again. Keep input clauses and accumulated conflict clauses across those searches. If the theory check succeeds, map back the Boolean and integer model and replay the original predicates using exact integer arithmetic. If either solver stops early, return `Unknown` without learning from the unfinished check. Charge all preparation, SAT retries, and arithmetic checks to their enclosing request limits.

**Exit check.** The opening formula forces at least one theory conflict in a controlled test and ultimately returns an integer `x <= 2`. A second formula exhausts its alternatives and returns `Unsat`. Direct arithmetic tests verify strict bounds, false literals, equality and disequality, negative cycles, disconnected variables, and exact model replay. Compare small problems with explicit finite bounds on every integer variable against exhaustive search. Assert that replaying the signed literals of a reported conflict is itself contradictory.

## Phase 5. Add fixed-width arithmetic for circuit workloads

This phase can proceed after Phase 2, independently of Fresco's integer solver. Start with one Rube consumer, such as checking whether two 4-bit adders agree under the same overflow policy.

1. Specify width, signedness, bit order, and overflow behavior at the circuit boundary. For the first case use unsigned addition modulo `2^width`. Use Rube's circuit operations to represent individual bits and the existing AIG adapter to generate clauses.
2. Map any differing input bits back to words and validate them with the same width and overflow rules. Add signed comparison or explicit overflow detection when a named circuit needs it. Keep the exact integer difference solver as the Fresco route defined in Phase 4.

**Exit check.** Exhaustively compare small widths with an independent reference operation, including maximum-value inputs that wrap. A known faulty implementation produces a decoded counterexample, and equivalent implementations pass through the shared SAT core.

## Phase 6. Measure and extend the framework

1. Measure release builds against a fixed set of circuit, Boolean, and mixed formulas. Record preparation and search time separately, as well as literals scanned, decisions, conflicts, theory checks, and memory high-water marks. Include deterministic resource-limit cases. Compare repeated solves with the baseline and keep model replay enabled in verification.
2. Use the measurements to choose the next solver change. If clause scans dominate, test two watched literals per clause to avoid rescanning clauses that cannot have become unit or false. If repeated search dominates, measure retaining search information or adopting conflict-driven clause learning. If many candidates fail arithmetic checks, measure checking partial assignments and propagating their implied comparisons. Any incremental implementation must undo theory state when SAT backtracks.
3. Add arithmetic domains only with a concrete workload and a semantics contract. General linear inequalities such as `2*x + y <= 7` require a solver for that wider fragment. Integer variables require integrality reasoning in addition to real linear feasibility. A Workbench consumer can follow the existing Fresco snapshot and Heist request handoff, publishing only completions for the active document revision and request generation. [Arithmetic fragments](https://z3prover.github.io/papers/programmingz3.html#sec-arithmetic) · [Fresco job handoff](../../src/parvis/fenst/fresco_properties.rs)

**Exit check.** Each promoted change has repeatable measurements, preserves model and conflict checks, and keeps cancellation and retry behavior intact. The first release is complete after Phase 4 passes its acceptance checks through the public Rust entry points.

## Acceptance cases

These are hand-worked fixtures. Register them with `jeeves_test!` as each phase lands. Use `metron/_tests.rs` for solver and theory checks, and the existing Rube and Fresco test files for their adapters.

| Case | Expected result |
| --- | --- |
| SAT clauses `(a or b)`, `not a` | `Sat` with `a = false, b = true`. |
| SAT clauses `a`, `not a` | `Unsat` from direct SAT search. |
| `(a or b) and not a`, then an asserted root `not b` in the same problem | The first solve returns `Sat`. Preparing and solving both roots returns `Unsat`. |
| Equivalent circuits with 17 inputs and a nonconstant miter that is always false | `Equivalent` through the formal fallback. |
| Constant-true miter with declared inputs | A full-length input vector that makes the two circuits differ. |
| `((x >= 8) or (x <= 2)) and (x <= 5)` | An exact integer `x <= 2`. Force the inconsistent branch first in the feedback test to verify conflict learning. |
| `((x >= 8) or (x <= 2)) and (x <= 5) and (x >= 3)` | `Unsat` after both branches prove contradictory. |
| `x - y <= 3` and `y - x <= -4` | `Unsat` with a conflict consisting of the two bounds, whose sum would require `0 <= -1`. |
| `not (x <= 5) and (x <= 5)` | `Unsat`. Also test `not (x <= 5)` by itself and require `x >= 6` in the model to exercise negative-polarity arithmetic. |
| `2*x + y <= 7` submitted to the first arithmetic fragment | A preparation diagnostic pointing to the unsupported expression. |
| Cancellation or a work budget exhausted before a verdict | `Unknown` with the corresponding reason. A fresh solve of the same prepared model with adequate resources returns its expected result. |

## Run and review the checks

From the repository root, with the pinned Rust toolchain installed and dependencies available locally, run the existing baseline cases first. The Cove runner enables assertions with `-t`. Look for a matching case and a passing summary. A zero-test summary means the filter matched no test names. For a dependency missing in offline mode, fetch it in an environment with network access before retrying. [Cove walkthrough](../README.md#run-one-small-check) · [Pinned toolchain](../../rust-toolchain.toml)

```powershell
cargo run --offline -- -t Rube::AigMiterAndCecEquivalence
cargo run --offline -- -t Fresco::MemoizedEvaluatorAcceptance
```

Both baseline cases and `cargo build --offline` passed on 2026-12-12. Add the new phase-specific filters as cases land, then run the affected suites before merging. Run the build and broader checks for changes to shared APIs. Review `tools/trellis.natvis` when a core storage layout needs debugger inspection. [Rube tests](../../src/nexome/rube/_tests.rs) · [Fresco tests](../../src/nexome/fresco/_tests.rs) · [Repository verification](remaining-implementation-roadmap.md#verification-for-every-completed-work-package)
