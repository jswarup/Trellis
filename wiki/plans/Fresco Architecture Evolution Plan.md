# Fresco Architecture Evolution Plan

**Status.** This design plan records the baseline at `845922d`. Commit `aa7d4a4` implemented the first pass of packages 0–5, and `a449a22` tightened snapshot validation and stale-job cancellation. Read the packages for design rationale and acceptance cases. The integrated roadmap tracks current workbench, numerical, and Python follow-up. [Current Fresco guide](../modules/fresco.md) · [Integrated evolution roadmap](remaining-implementation-roadmap.md#stage-3-reuse-proven-model-contracts)

## The calculation we want to improve

Imagine that two plotted curves both use the same expression, `t = x * x + 1`. Fresco can give both curves the same expression ID for `t`. The repository then holds that expression once, although a calculation can still reach it along two paths. This is a directed acyclic graph, or DAG. For a single binding of `x`, the evaluator could reuse the value of `t`. For the next point on the curve, `x` may change and the old value must expire. On screen, the two occurrences must still be individually selectable.

That example exposes three different decisions. The repository owns the formula. One evaluation owns the temporary answers for one set of inputs. The document owns the identity of each visible occurrence. Keeping these lifetimes explicit lets us reduce repeated work while preserving numerical results, editing behavior, and cancellation.

## Starting point and delivery order

Try a smaller version of the shared calculation on paper. Let `p = x + y`, and use `p` twice in `p * p`. If `x = 2` and `y = 3`, you get 25. You can calculate `p` once and use 5 twice. Change `x` to 4, and you must calculate `p` again under the new inputs. This is what the plan means by **memoization** within an input set.

The next packages ask related questions about different kinds of reuse. **Interning** can give identical stored expressions the same ID during construction. **Compact storage** can keep supported nodes in a representation that uses fewer separate allocations. A **snapshot** is the owned expression data a worker can use even while the editor moves on to another request. The acceptance checks ask which of those changes helps a particular workload, how much it costs, and whether the answer and the program’s failure behavior stay correct.

| Package | Behavior at the original baseline | Proposed deliverable and prerequisite |
| --- | --- | --- |
| 0. Record the baseline | The performance example exercises seven workloads. The focused library test filter passed 50 tests during review. | Add measurements for missing cases and record the public contracts before changing storage or execution. |
| 1. Reuse work in a graph | The reference evaluator tracks repeated visits. Differentiation already has a dense ID-indexed memo per variable. The compiler already produces a reusable multi-root program and a separate workspace. | After 0, pilot per-pass value reuse in the reference evaluator. Keep existing differentiation and compilation as comparison cases. |
| 2. Share identical structure | Nodes can already share a child ID. Separate constructor calls can still create identical built-in expressions. | After 0, and measured separately from 1, add opt-in structural interning for one producer. |
| 3. Compact built-in nodes | `ExprRepos` owns a `Stash<ExprEntry>`. Built-in and extension objects use boxes. `Inspect` already returns borrowed `ExprView` values. | After 0, prototype compact storage behind the borrowed read contract. Integrate the index from 2 only after its independent acceptance checks pass. |
| 4. Hand a validated snapshot to a worker | Math View evaluation clones the document and controller during preparation. Both plot command paths clone the document. | Measure at 0, then compare the current handoff with a compact owned snapshot from 3. Migrate one command at a time. |
| 5. Pay for requested diagnostics | The value-returning evaluation path goes through outcome collection. Several counters also enforce limits. | After 1 fixes the meaning of visits, separate optional reporting from mandatory accounting. Measure independently of storage changes. |

Ship each accepted package on its own. A failed storage experiment can leave the evaluator improvement in place. A failed snapshot experiment can leave the existing desktop path in service. [Repository](../../src/nexome/fresco/exprrepos.rs) · [Reference evaluator](../../src/nexome/fresco/eval.rs) · [Differentiation](../../src/nexome/fresco/diff.rs) · [Compiled execution](../../src/nexome/fresco/compiled.rs) · [Math View](../../src/parvis/fascia/math_view.rs) · [Plot submission](../../src/parvis/fascia/app.rs)

## Trellis implementation contract

The engineering directives and Rust layout guide apply to every package. During review, use `CpuOutputPartition` as the model: a reader can identify who owns a value, the exact range a worker may change, how that permission moves, and when the caller can use the result. Apply the same questions to a repository transaction or evaluation workspace even when it runs on one thread. [Engineering directives](../../agents/AGENTS.md) · [Rust formatting](../../agents/FORMATTING.md) · [Reference implementation](../../src/salvus/flock/kernel.rs)

| Boundary to review | Requirement for the implementation |
| --- | --- |
| Storage and access | Use `Buff` for fixed owned storage and `Stash` for appendable storage. Pass `Arr` for borrowed reads and `MutArr` for exclusive writes. Core APIs and data structures use project containers. Keep allocation and conversion costs visible. |
| Identity and traversal | Use repository-local `u32` IDs, counts and segment bounds, with `u32::MAX` for an invalid index. Validate bounds and checked arithmetic before constructing a view. Use `USeg` traversal, search and sorting. A hash index here is a sorted project array with exact comparison on collisions. |
| State and concurrency | Functional structs own private underscore-prefixed fields. Public fields belong only to passive records. Use exclusive borrows, unique owners and scoped workers where their lifetimes fit. Keep graph nodes free of `Rc`, `RefCell`, `Cell` and shared `Arc` ownership. `UnsafeCell` is reserved for low-level synchronization primitives. |
| Integration | Fresco owns expression semantics, Fenst owns document and layout semantics, Fascia owns UI requests and completion, Heist runs jobs, and Flux owns serialization. Carry owned input across an asynchronous boundary. Keep serialization compatible with the existing repository format. |
| Rust changes and review | Use PascalCase methods and types, camelCase locals, and the repository’s field, brace and alignment conventions. Introduce an interface trait only for a meaningful shared contract and use the `I` prefix for a pure interface. Put regression cases in the owning component’s `_tests.rs` with `jeeves_test!`. Review the diff and update the debugger visualizer if a core storage layout changes. |

## 0. Establish the comparisons

1. Run the performance example on the parent revision and each candidate using the same build profile, compiler, machine, workload sizes and inputs. Keep setup, parsing, publication, evaluation, layout and worker submission as separate measurements. Record allocation count, cumulative bytes, peak live bytes where available, and median elapsed time over repeated runs. Report spread and run count. The first local debug run is a reproducibility check, not a release performance target.
2. Reproduce the shared-graph fixture first. The current depth-five case has **7 repository nodes, 63 visits, 62 edges traversed, 56 shared visits, and value 5000**. Also retain the depth-50 chain, the four-element tensor result, Flux round trip, repeated evaluations, and the complete solver case. On this checkout the solver finished with `ResidualSatisfied` at approximately `[1, 1]`.
3. Add a sparse case where a small root is evaluated in a large repository, a repeated but independently constructed subexpression, and a Math View document with one small selected root and many unrelated roots. For the last case, time the UI-side preparation separately from queue delay and worker execution. Compare bytes copied with the reachable node and edge counts.
4. Inventory public and internal consumers of `Store`, `ExprEntry`, `At<T>`, `TryAt<T>`, `Inspect`, repository import/export, and Math View requests. Capture existing fixtures for older serialized data, extension inspection, ID stability, failure counters and cancellation. A successful baseline includes a repeatable command, expected output, and a named workload for each proposed optimization. [Performance harness](../../examples/fresco_perf.rs) · [Core tests](../../src/nexome/fresco/_tests.rs)

## 1. Evaluate a shared node once per input set

**First change.** Add an internal evaluator path that borrows the repository and bindings and exclusively owns temporary values during a single call. Start with fixed, ID-indexed slots for the measured dense case. Start fresh for each input set. If repeated allocation dominates, let the caller reuse a workspace with generation stamps. Invalidate stamps when bindings, repository revision, or the pass changes, and clear on generation wrap. Compare a sorted sparse table only if the small-root fixture shows that dense initialization or memory dominates.

**Traversal.** Validate the ID before looking up a slot. Distinguish unseen, active, and successfully completed nodes. Compute children on demand and record the parent value only after success. Preserve child order, operand signs, and short-circuit behavior. For a conditional with a valid true branch and an invalid operation in the false branch, evaluation must succeed when the condition selects true. Cancellation, deadline and depth checks must still apply on reuse. For a depth limit defined over the full path, reuse must account for the cached subtree’s depth or fall back to the bounded walk. An interrupted or failed call must leave no reusable partial value.

**Who else can use it?** Compare this implementation with `DiffCtx`, which already memoizes derivative IDs for a fixed variable across source roots. Keep derivative IDs within their transaction. Compilation has different requirements, including explicit rejection of unsupported lazy nodes. Layout needs a distinct occurrence for every displayed use. Share only a proven common operation such as checked child enumeration. Reuse layout measurements only when style, font metrics, and layout constraints match. [Borrowed expression views](../../src/nexome/fresco/exprview.rs) · [Math layout](../../src/parvis/fenst/math_layout.rs)

**Acceptance.** Test a diamond-shaped graph, repeated roots, different bindings, two variables differentiated in the same repository, a cycle or invalid edge, a deep path to an already visited node, cancellation, and an unselected failing branch. Record requests, memo hits and actual computations separately. The shared fixture must keep value 5000 and compute each reached pure node at most once in the memoized mode. Keep existing outcome counters and budget behavior on the existing entry points until equivalence is demonstrated. Two occurrences of a shared term must remain independently selectable.

## 2. Let one producer reuse identical expressions

Start with opt-in interning for the built-in expressions emitted by symbolic differentiation. Interning means looking up the exact structure before allocating another copy. Existing constructors, explicit fresh variable creation, and IDs already returned to clients retain their semantics. This pilot can be compared on the same derivative workload with interning on and off.

1. Form a key from the expression kind and exact payload. Use variable **identity**, function name bytes, ordered child IDs, the common/flipped operand boundary, logical operation, and exact floating-point bits as applicable. Distinct same-name variables, signed zeros, and distinct NaN bit patterns must remain distinguishable. Keep extension nodes outside the index unless they later define an explicit equality contract.
2. Store sorted pairs of deterministic structural hash and candidate ID. Use project search methods to locate a matching range, then compare the entire candidate structure. Exercise a forced collision in a test. Validate arity, child IDs and capacity before publishing. Measure insertion shifts as well as lookup cost on low-reuse inputs.
3. Make index edits part of `ExprTransaction`. A failed operation must restore the old node count, name lookups and interning results. Truncating a sorted array to its former length can discard a surviving entry after a middle insertion. Rebuild from surviving entries or maintain a reversible insertion log. Test rollback, reuse of a discarded numeric ID, and retry. Scope this guarantee to changes the transaction actually journals.

**Acceptance.** Independently built identical derivatives can share an ID in the pilot. Reordered subtraction or division operands remain distinct. Existing direct constructors produce the same observable identities as before. Compare node count, compiled operation count, construction time, allocated bytes, evaluation results, and Flux round-trip results. Enable the path for this producer only if a representative workload benefits and the low-reuse cost is documented. [Construction and transactions](../../src/nexome/fresco/exprrepos.rs) · [Polynomial operands](../../src/nexome/fresco/polyexpr.rs)

## 3. Store built-in nodes compactly

Prototype the representation first in an immutable read model. The live repository exposes `At<T>() -> &T` and public boxed entries. A borrowed view assembled from a child pool cannot satisfy a request for a reference to a concrete, separately stored `SumExpr`. Keeping the prototype behind `Inspect` lets us test the layout without breaking that public contract.

| Data | Proposed owner and representation | Check at construction or publication |
| --- | --- | --- |
| Literals, variable references, logical nodes, conditionals | One tagged entry per ID with inline scalar values or child IDs | Preserve float bits, variable namespace, operator arity and child order. |
| Sums, products, powers | Contiguous child IDs in one owner, with first index, count and common operand count per node | Checked end calculation, valid pool bounds, and common count at most total count. Reconstruct the borrowed `PolyView`. |
| Named functions | One argument ID plus an owned name or an index into a name table | Preserve byte-exact names. Add name pooling only if measurements justify it. |
| Empty or extension entries | Preserve empty slots and the extension object’s documented inspection behavior | Keep unsupported-node errors distinct from invalid IDs. Route supported extensions through their existing view. |

Implement read parity for all eight built-in kinds first. Compare `Inspect`, evaluation, differentiation input, and Flux field output for every kind. Measure bytes per node **including** pooled children, names and any compatibility storage. Only move mutable construction to this layout after the caller inventory identifies a compatible path for typed access. One option is to store existing concrete leaf types inline. Keep typed composite storage on the legacy path while external callers need concrete references. Removing a public typed lookup requires a separate API decision.

Extend checkpoints for every newly appendable pool and index **before** using that pool in parsing, differentiation or import. Force failure after children have been appended and before their parent is published. Compare every surviving node, variable attribute and name lookup, then retry successfully. Import an existing Flux fixture, export it, and compare ordered typed fields and values. Keep repository IDs stable on this path. If a private snapshot remaps reachable IDs, retain an explicit mapping at its boundary. [Storage and Flux adapter](../../src/nexome/fresco/exprrepos.rs) · [Bounded staged publication](../../src/nexome/fresco/exprshard.rs)

## 4. Hand validated inputs to evaluation and plot jobs

**Freeze at a visible boundary.** The editor owns mutable staging. After validation, create an immutable snapshot with fixed owned node, child, variable and root data. Preserve document identity, revision, requested root order, tensor shape and variable bindings. Validate reachable IDs, cycles, arity, depth, node counts and byte budgets before publication. Preserve document-level checks for names and labels in Fenst. If a root references an extension the snapshot cannot represent, retain the compatible job path and report that fallback in measurements. [Document validation](../../src/parvis/fenst/fresco_document.rs)

**Pilot one command.** Begin with Math View evaluation. Compare an owned snapshot of the reachable roots against the current full document clone. Charge traversal, compaction and any remapping to UI preparation if they run there. A flat buffer clone still copies bytes. If preparation is costly, build reusable immutable data at document publication and measure the resulting edit latency as well. Use a move into a job for a single consumer. Evaluate shared ownership only for an independently outliving asynchronous job where the documented Trellis exception is required, and restrict it to the immutable snapshot owner.

**Complete the handoff.** Give the worker its own writable workspace. Return an owned result tagged with document ID, revision, root selection and request generation. Fascia publishes it only for the still-current request. On cancellation, queue rejection, tab close, or an edit overtaking the worker, release the input and result owners and preserve the usable document. After evaluation passes, apply the same checks separately to 2D curves, 3D surfaces and example-open routes. [Evaluation snapshot](../../src/parvis/fascia/math_view.rs) · [UI job routing](../../src/parvis/fascia/app.rs)

**Acceptance.** Submit revision A, edit to B, complete B first and A last. Only B may update the view. Repeat while changing bindings, cancelling and closing the tab. Verify old and new plot samples, coordinates, error reporting and root labels. For a small root in a large document, report UI preparation time, edit time, copy size and peak memory with two overlapping jobs. Adopt the new path only where the measured user-facing cost improves.

## 5. Make detailed reporting optional while preserving limits

Classify each counter in `EvalState` by its consumers. Node, edge, result and shared-visit accounting can be required to enforce `EvalLimits`; depth, deadlines and cancellation remain active on value-only calls. Separate those checks from optional statistics such as the reported peak depth. Preserve the full outcome path and its partial counters on error. Use the existing value and outcome entry points to select the behavior. A private strategy or helper is justified only if both paths share the same evaluation logic without duplicating it.

Run the same calculation through both paths with each limit set just below, at, and above the required work. Compare results, error kinds, lazy branches, cancellation and deadline behavior. Keep the existing partial-counter regression on the outcome path. Measure the small scalar, shared graph and repeated evaluation fixtures with diagnostics on and off. Apply the same change to compilation only if a measured caller needs it. [Evaluation limits and counters](../../src/nexome/fresco/eval.rs) · [Regression suite](../../src/nexome/fresco/_tests.rs)

## Verification and release decision

From the repository root, use the focused checks while developing. The performance example reports comparison data. Its debug timings are suitable for reproducing the fixtures. Use repeated, matched release builds for optimization decisions.

```powershell
cargo test -p trellis --lib fresco --offline
cargo test -p trellis --lib fascia --offline
cargo run -p trellis --example fresco_perf --release --offline
```

For each integrated package, run the project build, all-target checks and both test runners. Exercise the desktop interactions in package 4. For storage or public API changes, also exercise existing Python embedded and installed-package smoke cases, including cross-context rejection, and verify type-stub parity. [Python bindings](../../src/parvis/python/fresco.rs) · [Package smoke tests](../../truss/kaa/tests/test_smoke.py) · [Type stubs](../../truss/kaa/trellis/__init__.pyi)

```powershell
cargo build --offline
cargo check --all-targets --offline
cargo clippy --all-targets --offline -- -D warnings
cargo test --offline
cargo run --offline -- -t
git diff --check
```

Record each package’s before/after results, affected callers, directive review, and disposition in its implementation review. A meaningful improvement must exceed run-to-run variation on the named workload. Report cost increases on the comparison workloads and make the adoption decision explicit. Semantic parity, exact rollback for newly staged state, and correct stale-result handling are required regardless of speed. [Consolidated roadmap](remaining-implementation-roadmap.md)
