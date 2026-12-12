# Metron integration review and enhancement plan

**Reviewed 2026-12-12 at `88cebaf`.** The shared Boolean satisfiability (SAT) solver is in place. Keep it and repair the public entry points before declaring the first release complete. The changes below are proposed. The [original implementation plan](metron-implementation-plan.md) defines the intended scope and the [module guide](../modules/metron.md) describes the current types.

## Start with a wrong equivalence verdict

A circuit that copies its input should differ from a circuit that always returns false. Set the input to true and the outputs must be true and false. This is a *counterexample*, one concrete input that disproves equivalence.

Here are three complete text fixtures for Rube's `ParseAiger`. Each has one input and one output. The number on the second line names the input wire. The third line chooses the output. In this format, 0 means false and both 2 and 4 can name input wires.

| Fixture | Text with newlines written as `\n` | Output at true |
| --- | --- | --- |
| A, sparse identity | `aag 2 1 0 1 0\n4\n4\n` | true |
| B, constant false | `aag 1 1 0 1 0\n2\n0\n` | false |
| C, dense identity | `aag 1 1 0 1 0\n2\n2\n` | true |

I ran these through `CheckEquivalence` and checked the original circuits with `EvaluateAig`. **A against B returned `Equivalent`. A against C returned `Counterexample([true])`. Both verdicts are wrong.**

[Rube's CreateMiter](../../src/nexome/rube/aiger.rs#L1019) builds a comparison circuit called a *miter*. Its output should be true exactly where the original outputs differ. Both mapping loops assume the first input is wire 2. Wire 4 goes unmapped and the lookup silently supplies zero. The comparison can finish before formal search, and even a correct solver would be checking the wrong circuit. Replaying counterexamples catches the second failure. Validating both inputs before building the miter is necessary to prevent the first.

## Completeness against the original plan

| Original phase | Working today | Open acceptance work |
| --- | --- | --- |
| 0. Result contract | Models, contradictions, interruptions and preparation diagnostics have separate paths. | Preserve actual failure causes through all layers. Define which work a deadline covers. |
| 1. Boolean satisfiability (SAT) | [Iterative search](../../src/nexome/metron/sat.rs) supports clause normalization, backtracking, append and retry. | Reject unrepresentable IDs before packing. Check normalization against original clauses. |
| 2. Rube | [Tests](../../src/nexome/rube/_tests.rs#L1884) cover the direct adapter, constant outputs and a 17-input formal fallback. | Block release on the incorrect public verdicts above. Include malformed originals in public tests. |
| 3. Fresco Boolean expressions | [Preparation](../../src/nexome/fresco/constraints.rs#L706) handles multiple roots, shared expressions and both expression stores. | Make validation independent of root order. Exhaustively compare generated small graphs with source evaluation. |
| 4. Integer differences | [Arithmetic](../../src/nexome/metron/arith.rs) checks bounds such as `x - y <= 3`. The [satisfiability modulo theories (SMT) loop](../../src/nexome/metron/smt.rs#L175) rules out contradictory Boolean choices and retries. | Correct extreme bounds, verify conflicts independently, enumerate bounded mixed formulas and exercise prepared retries. |
| 5. Fixed-width arithmetic | Rube has an [adder](../../src/nexome/rube/adder.rs#L239) and a circuit translator. | Demonstrate word-level equivalence and decode a failing pair of operands through Metron. |
| 6. Measurement and extensions | Search counters and some workspace reuse exist. | Establish repeatable preparation, search, replay and memory measurements before choosing optimizations. |

The arithmetic contract covers integer differences with checked `i128` operations. Fresco admits finite integral stored `f64` constants of magnitude at most `2^53 - 1`. General linear inequalities, nonlinear arithmetic, sequential circuits and exact recovery of rounded source text remain outside this release.

## Other findings in priority order

The first four rows include results from temporary Rust probes against the public APIs. The remaining rows are code review findings.

| Priority | Evidence and consequence | Required regression |
| --- | --- | --- |
| Blocker | [CheckEquivalenceWithLimits](../../src/nexome/rube/aiger.rs#L1346) also returned `Equivalent` against B for undefined output `aag 2 1 0 1 0\n2\n4\n` and latch `aag 2 1 1 1 0\n2\n4 2\n4\n`. Direct [PrepareOutput](../../src/nexome/rube/aiger.rs#L1250) rejected both. | Both argument orders must give an error before constant folding, simulation or search. |
| High | [Lit::Pos](../../src/nexome/metron/sat.rs#L30) shifts a public variable ID left. `SatVar(0x80000000)` became variable zero and a one-variable problem accepted the clause. A malformed request can constrain a real variable. | Exercise both signs and `FromVar`, including high IDs and the invalid sentinel. Failed insertion must leave problem contents unchanged. |
| High | With a false guard on `x <= i128::MIN`, [the complement calculation](../../src/nexome/metron/arith.rs#L117) overflowed before subtracting one. [SMT](../../src/nexome/metron/smt.rs#L243) reported `PropagationBudgetExceeded` with default limits. Blocking-clause insertion errors receive the same label. | The complement bound is `i128::MAX` and `x = 0` works. Force a genuine path overflow and an append limit separately. Each must preserve its own cause. |
| High | [Boolean preparation](../../src/nexome/fresco/constraints.rs#L599) accepted a `Not` node with a zero-valued left child and an unexpected right child ID of 9999. Build A from 80 negations of 0 and B from 80 more around A. Preparing roots `[A, B]` succeeded while `[B, A]` hit the 128-level limit. Cached children bypass the depth check. | Reject wrong arity and the overlong path in either order. Accept valid sharing near the depth boundary. |
| High | [ArithWorkspace::CheckWithLimits](../../src/nexome/metron/arith.rs#L78) indexes caller-supplied models and endpoints without checking dimensions. The node count adds one unchecked. [DecodeInputs](../../src/nexome/rube/aiger.rs#L1234) assumes a sufficiently long model. | Short models, invalid endpoints and overflow in counts must give a diagnostic without panicking or allocating a huge buffer. |
| Medium | [FindDecl](../../src/nexome/fresco/constraints.rs#L174) picks the first matching ID. [Prepared solves](../../src/nexome/fresco/constraints.rs#L107) consume the problem and allocate a new workspace on each path. | Conflicting declarations fail in either order. Retrying after interruption must work without reading the graph again. |

## Target structure and reuse

Keep the current dependency direction. Rube and Fresco own source semantics. Metron owns the shared Boolean representation and integer reasoning. A *literal* is a Boolean variable or its negation. A *clause* says that at least one of its literals must be true. Both front ends can emit these same small objects directly.

```text
Rube circuit  -> validated wire map -> gate clauses ----------> SatProblem
Fresco roots  -> checked graph     -> Boolean clauses -----> SmtProblem
                                   -> integer comparisons ->   owns SatProblem + bounds

SatWorkspace reads SatProblem and returns a Boolean candidate.
SmtWorkspace checks candidates with ArithWorkspace and retries after conflicts.
Each adapter translates the model back to source IDs and checks the result.
```

| Proposed boundary | Reuse and ownership |
| --- | --- |
| Rube combinational view | Borrow the AND-inverter graph (AIG). Own a checked mapping from actual wire IDs to dense slots and retain declared input order. Share it between miter construction, simulation and SAT preparation. Keep circuit symbols, output selection and bit ordering in Rube. |
| Fresco graph walk | Extract the child, arity, cycle and cached-height checks from [CollectReachablePostOrder](../../src/nexome/fresco/compact.rs#L367) behind [IExprRead](../../src/nexome/fresco/eval.rs#L13). Process children before parents for eager preparation and compaction. Preserve lazy evaluation of unchosen branches elsewhere. Keep Boolean and integer caches separate because 0 and 1 are valid in both domains. |
| Metron clause construction | Put `EncodeAnd(z, a, b)`, `EncodeOr` and `Assert` on `SatProblem`. Let `SmtProblem` delegate to its private SAT problem. Replace the [Rube gate](../../src/nexome/rube/aiger.rs#L1312), [Fresco equality](../../src/nexome/fresco/constraints.rs#L580) and [Boolean](../../src/nexome/fresco/constraints.rs#L668) copies. Each adapter supplies source context on error. |
| Metron bound operations | Centralize checked direction reversal, strict-to-inclusive conversion and integer complement alongside `DiffConstraint`. Fresco recognizes supported syntax and maps variables. Arithmetic checks the resulting signed bounds. Keep the negation of a comparison distinct from negating its numeric bound. |
| Prepared problem and solve workspace | Follow [Fresco's AllocWorkspace](../../src/nexome/fresco/compiled.rs#L525) and the [CpuOutputPartition handoff](../../src/salvus/flock/kernel.rs). A prepared problem owns stable inputs. One caller exclusively mutates the session's learned clauses and scratch through `&mut`. The returned model owns its values and survives workspace reuse. |

**Hand-worked encoding check.** For `z = a AND b`, emit `(!z OR a)`, `(!z OR b)` and `(!a OR !b OR z)`. When both inputs are true the third clause forces `z` true. When either is false one of the first two forces it false. Fresco can use the same operation to join the two bounds for equality. OR follows by negating the inputs and output. This keeps the three clauses in one place without a new expression language or a general solver interface.

## Delivery sequence

Each implementation step should land with its own `jeeves_test!` regressions in the owning component. Steps 1 and 2 can proceed independently. Step 3 uses the corrected boundaries. Step 4 builds on the shared operations. Start the independent checks in step 5 alongside the fixes.

### 1. Restore trustworthy Rube verdicts

1. Add the fixtures above to [Rube tests](../../src/nexome/rube/_tests.rs). Check both argument orders through `CreateMiter`, `CheckEquivalence` and `CheckEquivalenceWithLimits`. Preserve the direct adapter tests.
2. Move validation ahead of both miter remaps. Check dimensions, latches, input and gate definitions, reference order, output references and allocation sizes. Map `Inputs()[i] >> 1` to shared input slot `i`. Use one remapping routine for both sides. Reserve zero and one for constants and reject missing definitions.
3. Funnel every counterexample through one decoder and replay it on both original circuits. Report a replay mismatch as an internal error. Keep the public convenience signatures.

**Done when** A/B yields a full-length distinguishing input, A/C is equivalent, invalid pairs fail, and inverted, reordered and multi-output cases match exhaustive evaluation. Retain the 17-input test with zero-budget interruption to demonstrate formal fallback.

### 2. Enforce the solver's input and result contracts

1. Validate variable IDs before packing either sign. Introduce checked creation from raw IDs, migrate internal callers to problem-issued IDs and deprecate unchecked construction. During migration route unrepresentable legacy values to a reserved invalid encoding that both polarities reject. Make hiding public tuple fields an explicit API change.
2. Share dimension checks between [AddDiffConstraint](../../src/nexome/metron/smt.rs#L104) and direct arithmetic calls. Check integer allocation and the extra zero node before incrementing counts. Provide a checked decoder for externally supplied models.
3. Compute the integer complement with `(-1i128).checked_sub(bound)`. Keep genuine arithmetic overflow and clause capacity failures distinct from actual budget stops. Preserve the underlying preparation error for invalid input. Update exhaustive matches and document any public enum changes.

**Done when** the malformed and extreme cases in the findings table pass in debug and release. Only a proved contradiction returns `Unsat`. An interrupted search reports its actual cause and a subsequent valid request works.

### 3. Consolidate encoding and source validation

1. Introduce the shared clause operations. Stage or roll back the complete gate on failure, including any new auxiliary variable. Test all eight assignments to `a, b, z` for each gate and inject a capacity failure on the second or third clause. Migrate Rube first, then Fresco Boolean and equality lowering. Remove the local copies after parity checks.
2. Use the shared Fresco walk on both live and compact readers. Count distinct reachable nodes, check depth on every path, and retain the original expression ID for diagnostics. Keep large per-node payloads indexed by reachable slots. Test a tiny root in a large repository.
3. Validate declarations once, reject conflicting domains and coalesce identical declarations. Sort by source ID and use [USeg::BinarySearch](../../src/pedestel/silo/useg.rs#L288) for lookup. Preserve same-name variables with different IDs. Keep the public result mapping stable.
4. Route strict inequalities, equality, disequality and false guards through the checked bound operations. Keep unsupported arithmetic diagnostics in Fresco.

**Done when** graph order and storage format agree on acceptance, each valid gate has exactly one correct output per input pair, and no partial gate survives failed construction.

### 4. Make repeated solves explicit and bounded

Start with a mutable solve session that owns one prepared `SmtProblem` and its workspace. This fits the current [learning loop](../../src/nexome/metron/smt.rs#L236), which appends a clause after a contradiction. Keep learned clauses only while the same constraints remain in force. Replacing or weakening the problem creates a fresh session. A future concurrent API can borrow an immutable base and keep learned clauses in each workspace if a real caller needs it.

- Add a reusable Fresco session and a single solve implementation. Keep `Solve`, `SolveWithStats` and `SolveFrescoConstraints` as convenience wrappers. Borrow source maps while decoding into owned results. Never return a view into scratch that the next call overwrites.
- Reuse `SatLimits::CheckInterrupt` and cumulative SAT accounting. Keep the documented formal-search scope of existing Rube limits. Offer an explicit whole-request path that also polls during validation, graph preparation, simulation, long clause and variable scans, theory checks and replay.
- Report counters on success, contradiction and interruption. Separate SAT decisions and propagations from theory checks and learned clauses. Follow the [EvalOutcome](../../src/nexome/fresco/eval.rs#L175) pattern for returning results with statistics.

**Done when** an interrupted solve can retry on the same preparation, a prior result stays unchanged, and solving unrelated problems in reused scratch matches fresh solves. Test cancellation before work, in a long scan and between theory rounds.

### 5. Close the original release checks

| Independent check | Acceptance |
| --- | --- |
| [SAT tests](../../src/nexome/metron/_tests.rs#L134) | Retain generated raw clauses and enumerate all 16 assignments for four variables. Evaluate raw clauses independently of `AddClause` and `VerifyModel`, which currently share normalized storage. Include empty, repeated and opposite literals. |
| [Fresco tests](../../src/nexome/fresco/_tests.rs#L3340) | Generate small shared Boolean graphs and compare all bindings on both readers. For mixed formulas explicitly constrain `x, y` to `[-2, 2]` and include one Boolean. Enumerate all 50 assignments against source conditions. Validate every returned model by ID using exact integer arithmetic. Include a separate large-value replay without a floating-point round trip. |
| [Arithmetic conflicts](../../src/nexome/metron/_tests.rs#L194) | Check each reported signed literal against the rejected candidate. Independently rebuild just the selected bounds and verify a negative cycle, for example by summing a connected cycle to derive `0 <= -1`. Check that the learned clause excludes the rejected assignment and preserves all feasible assignments of the bounded cases. |
| [Rube tests](../../src/nexome/rube/_tests.rs#L1906) | Compare small generated circuits against original truth tables. Also solve the asserted miter directly so constant and simulation shortcuts cannot hide encoder failures. |

**Release decision.** Close original phases 0–4 once their required cases pass through public entry points. Track the new reusable session and whole-request limits separately from those original requirements. Record the revision, commands and case counts in the module guide. Keep follow-on work separately reviewable.

### 6. Exercise fixed-width arithmetic and measure performance

- Reuse `Adder<4>`, `Aig::FromLayout` and the Rube adapter. Fix carry-in to zero, document bit order, and compare the four low bits against unsigned addition modulo 16 for all 256 operand pairs. Include `15 + 1 = 0`. Solve the miter directly as well as through equivalence. Break a carry connection in a test fixture and replay the decoded operands.
- Follow the [Fresco performance example](../../examples/fresco_perf.rs) for a release-mode benchmark. Capture a baseline before optimizing. Record the input seed, size, build, preparation time, first and repeated solve times, replay time, peak scratch space, literals scanned, decisions, conflicts and theory checks.
- [SAT search](../../src/nexome/metron/sat.rs#L424) currently scans clauses repeatedly and allocates assignments per solve. [Clause insertion](../../src/nexome/metron/sat.rs#L240) builds temporary storage and scans earlier literals for duplicates. Measure scratch reuse and short-clause construction first. Trial watched literals only if scans dominate. Re-run the same correctness corpus after each change.

**Done when** the word-level example proves agreement and detects the injected fault, and each performance change has comparable measurements with unchanged verdicts, replay and interruption behavior.

## Reproduce the baseline

From the repository root in PowerShell, use the [pinned Rust toolchain](../../rust-toolchain.toml) with dependencies already cached. The [Cove runner](../README.md#run-one-small-check) enables assertions with `-t`.

```powershell
cargo build --offline
cargo run --offline -- -t Metron
cargo run --offline -- -t Rube::Aig
```

The debug build passed on 2026-12-12. Running the built executable with these filters gave 10 passing cases for Metron (seven core and three Fresco) and six for Rube. A zero count means the filter missed the tests. An offline dependency error means the local cache is incomplete. The temporary probes described above are outside these counts. Convert them to permanent cases in steps 1–3. No solver changes or performance measurements are part of this review.
