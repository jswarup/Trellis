# Fresco architecture evolution plan

**Baseline & status.** Commit `aa7d4a4` delivered the first pass of packages 0–5 (per-pass DAG memoization, opt-in derivative interning, compact read prototype behind `Inspect`, owned workbench snapshots, and optional evaluator diagnostics), and `a449a22` tightened snapshot validation and stale-job cancellation. Remaining follow-up work focuses on matched `--release` measurements, deciding full storage compaction promotion, and verifying Python boundary contracts. [Fresco module guide](../modules/fresco.md) · [Integrated evolution roadmap](remaining-implementation-roadmap.md#stage-3-reuse-proven-model-contracts)

---

## Core architecture problem

If two plotted curves both use `t = x * x + 1`, Fresco can assign both the same repository expression ID for `t`:

- **`ExprRepos` (`exprrepos.rs`)** owns the formula graph.
- **One evaluation call (`eval.rs`)** owns temporary answers valid only for one set of bindings (`x`, `y`, …).
- **The workbench document (`fresco_document.rs`)** owns the selectable identity of each visible occurrence.

Keeping these three lifetimes separate cuts redundant DAG visits without corrupting numerical values, transactional rollback, or editor selection.

## Packages (0–5) summary

| Package | Focus | Current status & design boundary |
| --- | --- | --- |
| **0. Baseline benchmarks** | Measure dense (`7 nodes, 63 visits, 56 shared, val = 5000`), depth-50, sparse small-root, and Math View UI prep latency. | [`fresco_perf.rs`](../../examples/fresco_perf.rs) harness implemented; requires matched `--release` comparisons before storage promotion. |
| **1. Per-pass DAG memoization** | Reuse pure node results within one input set without bypassing cycles, depth limits, short-circuit conditionals, or cancellation. | First pass implemented in [`eval.rs`](../../src/nexome/fresco/eval.rs) alongside `DiffCtx` derivative memoization and [`compiled.rs`](../../src/nexome/fresco/compiled.rs). |
| **2. Opt-in structural interning** | Hash + exact compare sorted table inside `ExprTransaction`, preserving signed zeros, distinct NaN bits, variable identity, and rollback on failure. | First pass implemented for symbolic differentiation in [`exprrepos.rs`](../../src/nexome/fresco/exprrepos.rs) and [`polyexpr.rs`](../../src/nexome/fresco/polyexpr.rs). |
| **3. Compact built-in node storage** | Immutable dense child pool & inline leaf layout behind borrowed `Inspect` (`ExprView` / `PolyView`) without breaking existing typed lookup contracts. | Read model implemented; migrating mutable repository construction depends on caller inventory and matched release benchmarks. |
| **4. Owned evaluation & plot snapshots** | Freeze validated reachable roots into immutable owned snapshots before handing jobs to Heist workers; reject stale completions via request generation. | Math View evaluation and direct 2D/3D plots dispatch through Heist with generation checks ([`fresco_document.rs`](../../src/parvis/fenst/fresco_document.rs), [`math_view.rs`](../../src/parvis/fascia/math_view.rs)). |
| **5. Optional diagnostics** | Enforce mandatory limits (`EvalLimits`, depth, deadline, cancellation) independently of optional reporting counters. | First pass separated in [`eval.rs`](../../src/nexome/fresco/eval.rs); extend to compilation only if measured workloads justify it. |

## Trellis contract boundaries

All Fresco evolution changes adhere to `CpuOutputPartition`-style explicit ownership and [Trellis directives](../../agents/AGENTS.md):
- **Containers & identity**: Use `Buff`, `Stash`, `Arr`, `MutArr`, `u32` IDs (`u32::MAX` sentinel), `USeg` traversal, and sorted arrays instead of `HashMap`, `Rc`, `Cell`, `RefCell`, or unnecessary `Arc`.
- **Transactions**: Every appendable pool or sorted index participates in `ExprTransaction` rollback so a failed edit restores exact node counts, name tables, and interning state.
- **Subsystem boundaries**: Fresco owns expression semantics; Fenst owns document validation/layout; Fascia owns UI requests and completion filtering; Heist owns execution; Flux owns serialization (`ExprShard`).

## Verification and release decision

Run focused checks while iterating, and matched `--release` benchmark comparisons before adopting storage or layout changes:

```powershell
cargo test -p trellis --lib fresco --offline
cargo test -p trellis --lib fascia --offline
cargo run -p trellis --example fresco_perf --release --offline
cargo run --offline -- -t Fresco
```

Before promoting further storage changes, verify full `cargo clippy --all-targets --offline -- -D warnings`, `git diff --check`, and Python embedded/installed smoke parity ([Python bindings](../../src/parvis/python/fresco.rs) · [Smoke tests](../../truss/kaa/tests/test_smoke.py) · [Type stubs](../../truss/kaa/trellis/__init__.pyi)). Only promote an optimization when repeated release runs exceed noise on the target workload without breaking rollback or stale-job cancellation.
