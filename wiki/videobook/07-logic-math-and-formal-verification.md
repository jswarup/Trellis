# Chapter 7 — `rube`, `fresco`, and `metron`: Logic, Math, and Verification

- **Estimated Runtime:** ~9 minutes
- **Audience:** Beginners interested in digital circuits, symbolic math, and SAT/SMT solvers
- **Prerequisites:** Chapter 2 (`silo`)
- **Companion Files:** [src/atrium/rube/cycle.rs](../../src/atrium/rube/cycle.rs), [src/atrium/fresco/mod.rs](../../src/atrium/fresco/mod.rs), [src/atrium/metron/sat.rs](../../src/atrium/metron/sat.rs), [arith.rs](../../src/atrium/metron/arith.rs), [smt.rs](../../src/atrium/metron/smt.rs)

## Learning Goals
- Understand how `rube` separates staging, polling, publication, and discard via **`IStagedWork`**.
- See how `fresco` parses, evaluates, differentiates, and fits formulas.
- Follow a real SAT + integer-difference SMT feedback loop in `metron`.

---

## Script

### [00:00 – 01:00] Beyond Testing a Few Inputs
**[VISUAL / ON-SCREEN]**
Show a tester trying 5 inputs on a circuit with 65,536 possible combinations, then a formal solver checking *all* combinations and lighting up a green proof badge. Title: **Chapter 7: Logic, Math, and Verification**.

**[NARRATION]**
Unit tests check the examples you remembered to write down. Formal verification checks *every* possible input at once.
In this chapter, we meet the three analytical engines inside `atrium`: **`rube`** for digital circuits and staged cycles, **`fresco`** for formulas and fitting, and **`metron`** for SAT and SMT solving.

---

### [01:00 – 03:30] `rube`: Circuits and `IStagedWork`
**[VISUAL / ON-SCREEN]**
State machine diagram of `IStagedWork`:
`CanSubmit()` → `Submit()` → `Poll()` (`Pending` / `CompletedOk` / `CompletedErr`) → `Publish()` or `Discard()`.
Alongside it, show a tiny Dadda multiplier waveform settling over clock cycles.

**[NARRATION]**
**`rube`** models digital logic layouts—like AND gates, adders, and Dadda multipliers—and simulates them cycle by cycle with `SimEngine`.
Just as important is **`IStagedWork`** and **`CycleRunner`**. Whenever work unfolds in stages (whether it's a circuit step, a constraint solve, or a traffic simulation second), `IStagedWork` separates:
- **Submit** (reserve a slot),
- **Poll** (compute into private scratch memory),
- **Publish** (move the validated result into the visible state), and
- **Discard** (throw away failed scratch work without corrupting the last good row).

**[CALLOUT / TEXT OVERLAY]**
`IStagedWork: private scratch until Publish() · Discard() leaves prior state untouched`

---

### [03:30 – 05:30] `fresco`: Expressions, Derivatives, and Least Squares
**[VISUAL / ON-SCREEN]**
Show `ExprRepos` parsing `x^2 + 3*x - 1`, evaluating at `x = 2` → `9`, taking its derivative `2*x + 3` → `7`, and fitting a curve through noisy points with `LeastSquaresSolver`.

**[NARRATION]**
**`fresco`** is Trellis's math engine. It stores expressions in an arena (`ExprRepos`), evaluates them into a reusable `EvalWorkspace` with zero heap churn on hot paths, computes symbolic derivatives, and runs least-squares curve fitting with full diagnostics.
When the headless host answers `HostRequest::InspectFresco { formula, x }`, it's calling `fresco` directly.

**[CALLOUT / TEXT OVERLAY]**
`ExprRepos (parse/own) + EvalWorkspace (reusable scratch)`

---

### [05:30 – 08:15] `metron`: SAT, Difference Arithmetic, and SMT
**[VISUAL / ON-SCREEN]**
Animated feedback loop between two boxes:
- Left: **SAT solver** (`sat.rs`) chooses true/false assignments for Boolean clauses
- Right: **Difference Arithmetic** (`arith.rs`) checks integer bounds like `x - y <= 3`
Show a red arrow labeled **Conflict Clause** looping back from Arithmetic to SAT whenever a Boolean choice creates a negative cycle!

**[NARRATION]**
**`metron`** answers the question: *"Does *any* assignment satisfy all of these rules?"*
Its **SAT solver** handles pure Boolean logic using iterative DPLL search—unit propagation, decisions, backtracking, and strict step budgets so a hard problem can never hang forever.
Its **difference-arithmetic engine** checks exact `i128` integer inequalities like `x - y <= 3`. It protects extreme bounds (even `i128::MIN`!) and verifies every reported conflict independently.
And its **SMT loop** (`smt.rs`) connects them: SAT picks a Boolean choice, Arithmetic checks if the implied integer bounds are consistent, and if not, feeds a justified conflict clause back to SAT to rule out that impossible choice and keep searching.

**[CALLOUT / TEXT OVERLAY]**
`SAT guesses booleans → Arithmetic checks integer cycles → Conflict clause eliminates dead ends`

---

### [08:15 – 09:00] Recap & Next Chapter
**[VISUAL / ON-SCREEN]**
Show multiple interconnected nodes passing messages across queues (`karst`, `zephyr`, `crew`).

**[NARRATION]**
Next, in **Chapter 8**, we connect many components into complete **systems and distributed simulations**.

---

## Chapter Recap & Exercise
- **Check your understanding:** Why does `IStagedWork` separate `Poll` from `Publish`? (*So a failed or cancelled candidate can be discarded without ever appearing in the published state.*)
- **Try it:** Run `cargo test -p trellis --lib -- metron` to verify all 10 SAT, arithmetic, and SMT tests in ~0.02 seconds.

---

## Exhaustive Module, File & Data-Structure Reference

### Complete File Inventory (`rube`, `fresco`, `metron`)

| Module | File | Responsibility |
| --- | --- | --- |
| `rube` | `mod.rs`, `layout.rs`, `module.rs`, `port.rs`, `netlist.rs` | `Layout`, `ModuleId`, ports, netlists, sealing, and freezing. |
| `rube` | `gates.rs`, `latches.rs`, `adder.rs`, `dadda.rs`, `mac.rs` | Primitive `AndGate`, latches, ripple/word adders, Dadda multipliers, and MAC blocks. |
| `rube` | `engine.rs`, `eval.rs`, `trigger.rs`, `coro_kernel.rs` | `SimEngine` cycle-accurate execution, combinational/sequential evaluation, and triggers. |
| `rube` | `cycle.rs`, `command.rs`, `controller.rs` | `IStagedWork`, `PollStatus`, `CycleInput`, `CycleEvent`, `CycleRunner`, and staged commands. |
| `rube` | `aiger.rs`, `verilog.rs`, `verilog_shard.rs` | AIGER equivalence/import (`CheckEquivalenceWithLimits`), Verilog emission, and shard parser. |
| `rube` | `sdc.rs`, `sdc_shard.rs`, `sdf.rs`, `sta.rs` | Timing constraints (SDC), delay annotation (SDF), and static timing analysis (STA). |
| `rube` | `vcd.rs`, `vcd_model.rs`, `vcd_stream.rs`, `vcdio.rs`, `scene.rs`, `circuit_xplr.rs`, `_tests.rs` | VCD waveform parsing/streaming, schematic scene generation, and Explorer adapters. |
| `fresco` | `mod.rs`, `eval.rs`, `compiled.rs`, `compact.rs`, `exprview.rs`, `exprshard.rs`, `termtree.rs` | Expression parsing, compilation, compaction, and zero-churn `EvalWorkspace`. |
| `fresco` | `exprrepos/mod.rs`, `intern.rs`, `flux_io.rs` | `ExprRepos` interning arena and Flux persistence. |
| `fresco` | `varexpr.rs`, `realexpr.rs`, `sumexpr.rs`, `prodexpr.rs`, `powexpr.rs`, `polyexpr.rs`, `funcexpr.rs`, `condexpr.rs`, `logicexpr.rs` | Typed AST node families covering variables, arithmetic, polynomials, functions, conditionals, and Boolean logic. |
| `fresco` | `diff.rs`, `least_squares.rs`, `tensor.rs`, `shape.rs`, `folio.rs`, `folio/quasi.rs`, `constraints.rs`, `_tests.rs` | Symbolic differentiation, least-squares fitting, tensors, shapes, and Metron Boolean/difference-constraint preparation. |
| `metron` | `mod.rs`, `sat.rs`, `arith.rs`, `smt.rs`, `_tests.rs` | `SatVar`, `Lit`, iterative DPLL `SatSolver`, checked `i128` `ArithWorkspace`, and `SmtSolver` feedback loop. |

### Data Flow Diagram

```mermaid
flowchart LR
    V["Verilog / AIGER / Gates"] --> Layout["rube::Layout → SimEngine"]
    Expr["Formula text (exprshard.rs)"] --> Repos["fresco::ExprRepos"]
    Repos --> Eval["EvalWorkspace / diff / least_squares"]
    Repos --> Prep["fresco::constraints.rs"]
    Layout --> Aiger["rube::aiger.rs"]
    Prep --> SAT["metron::sat.rs (DPLL)"]
    Aiger --> SAT
    SAT -- "Boolean assignment" --> Arith["metron::arith.rs (i128 diff logic)"]
    Arith -- "Conflict clause" --> SAT
    Arith -- "Consistent" --> Model["Verified SAT / UNSAT / Budget"]
```
