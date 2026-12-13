# Fresco: expressions, tensors, and symbolic mathematics

## What can you do with a formula before you know its inputs?

Take the formula `x * x`. If you immediately replace `x` with 3, the answer is 9. If you keep the multiplication and its two inputs as an expression, you can evaluate the same formula later with 4 and get 16. You can also ask how quickly the answer changes as `x` changes. For this formula the derivative is `2 * x`.

Fresco stores the parts of an expression and the connections among them. This is what the guide means by a graph. Start with scalar expressions, where each result is a single number. The tensor sections extend that idea to collections of values with a shape, such as a row or a rectangular table.

### Evaluate a formula in the workbench

From the repository root, run `cargo run -- --ui` and choose **File > New Math View**. Select the built-in `Discriminant` root, which displays the formula `b² − 4ac`. A **root** is the expression you want a result for. Its parts include variables such as `a` and smaller expressions such as `b²`.

In **Bindings**, enter `a = 1`, `b = 3`, and `c = 2` in their individual fields. Click **Eval**. On paper, `b²` is 9 and `4ac` is 8, so expect 1 in the evaluation result. Then try `b = 5`. You should get 17 using the same displayed formula. The input values you supplied are the bindings. The formula stays available for another evaluation with different bindings. [Built-in examples](../../src/parvis/fenst/fresco_document.rs) · [Math View controls](../../src/parvis/fascia/math_view.rs)

**Path:** [`src/atrium/fresco/`](../../src/atrium/fresco/)

**Rust module:** `trellis::fresco`

Fresco parses formulas, evaluates scalar and tensor expressions, constructs symbolic derivatives, expands supported polynomials, and provides compiled evaluation and a least-squares solver. Tensor operations build scalar expression IDs behind the shaped result. Follow the roadmap for verification and integration work that remains. [Remaining implementation roadmap](../plans/remaining-implementation-roadmap.md)

## Components

| File | Types / entry points | Responsibility |
|---|---|---|
| [exprrepos.rs](../../src/atrium/fresco/exprrepos.rs) | `ExprRepos`, `ExprEntry`, `BaseExpr`, `ExprTransaction`, `ExprCheckpoint` | Boxed scalar nodes, expression/variable IDs, symbol index, interning index, tensor-variable hierarchy, rollback, and Flux I/O |
| [exprview.rs](../../src/atrium/fresco/exprview.rs) | `ExprView`, `PolyView`, `ExprReadError` | Backend-neutral borrowed inspection descriptors decoupled from concrete node storage |
| [exprshard.rs](../../src/atrium/fresco/exprshard.rs) | `ExprGrammar`, `ExprParseCtx`, `ExprShard`, `PublishLimits`, `PublishError` | Scalar grammar with isolated DAG staging and transactional publication |
| [eval.rs](../../src/atrium/fresco/eval.rs) | `IExprRead`, `EvalLimits`, `EvalCounters`, `EvalWorkspace`, `EvalOutcome` | Read-only repository contract and bounded interpretation with optional DAG memoization and cancellation |
| [compact.rs](../../src/atrium/fresco/compact.rs) | CompactExprStore | Compact storage for supported built-in expressions and reachable job snapshots |
| [compiled.rs](../../src/atrium/fresco/compiled.rs) | CompiledProgram, CompiledWorkspace | Compiled multi-root evaluation and numerical differentiation |
| [least_squares.rs](../../src/atrium/fresco/least_squares.rs) | LeastSquaresProblem, LeastSquaresResult | Prepares and solves supported numerical fitting problems |
| [diff.rs](../../src/atrium/fresco/diff.rs) | Differentiate, DifferentiateVector, Jacobian | Symbolic derivative expression construction |
| [polyexpr.rs](../../src/atrium/fresco/polyexpr.rs) | PolyExpr, Monomial, CanonicalPolynomial | Partitioned scalar operands and supported polynomial expansion/collection |
| [shape.rs](../../src/atrium/fresco/shape.rs) | TensorShape, ShapeError | Rank/dimensions, row-major indexing, slicing, broadcasting |
| [tensor.rs](../../src/atrium/fresco/tensor.rs) | TensorExpr, TensorError | Shape plus flat expression IDs, structural and algebraic tensor operations |
| [varexpr.rs](../../src/atrium/fresco/varexpr.rs) | VarAttrib, VarExpr, VarKind | Variable identity, shape, aggregate offsets, flags |
| realexpr.rs, sumexpr.rs, prodexpr.rs, powexpr.rs | RealExpr, SumExpr, ProdExpr, PowExpr | Scalar constants and arithmetic |
| logicexpr.rs, condexpr.rs, funcexpr.rs | LogicExpr, CondExpr, FuncExpr | Comparisons/logic, conditional branches, unary functions |
| [termtree.rs](../../src/atrium/fresco/termtree.rs) | `Term`, `ITermNode`, `AsTermNode`, `TermBinNode`, `TermTree!` | Compile-time tree construction and repository lowering (`PostTermTree`) |
| [fresco_document.rs](../../src/parvis/fenst/fresco_document.rs) | FrescoDocument, FrescoRoot, TensorOpIntent, FrescoDocLimits | Immutable document model, revisions, validation, and isolated scalar replacement |
| [fresco_properties.rs](../../src/parvis/fenst/fresco_properties.rs) | FrescoProperties, FrescoEvalController, EvalRequest, EvalResponse | Selection projection, numerical bindings, generation-tagged evaluation, and stale-result rejection |
| [math_layout.rs](../../src/parvis/fenst/math_layout.rs) | MathLayout, MathBox, MathDrawCommand, MathOccurrence, MathExportOptions | Backend-neutral layout, compact tensor intent, hit testing, and bounded text/SVG export |
| [math_text.rs](../../src/parvis/fascia/math_text.rs) | CosmicMathFontMetrics | cosmic-text font metrics adapter with accurate paragraph baseline offset measurement |
| [math_view.rs](../../src/parvis/fascia/math_view.rs) | FrescoViewerState, FrescoAction, FrescoCanvasProgram, ViewMathTab | Expression canvas, navigation, scalar editing, and controls for evaluation and export |
| [math_inspector.rs](../../src/parvis/fascia/math_inspector.rs) | view_math_inspector | Inspector sidebar for active root metrics and selected term properties/assumptions |
| [fresco_perf.rs](../../examples/fresco_perf.rs) | CountingAllocator, workload baselines | Reproducible timing and cumulative allocation profiling for parse, diff, poly, eval, and tensor workloads |

## Storage and identity

Think of the repository as the place that owns all parts of the formula. A multiplication stores IDs for its operands. Two operands can refer to the same expression, much as two cells in a spreadsheet can refer to the same cell. Follow an ID back to the repository that issued it to inspect the node.

`ExprRepos` holds separate `Stash` collections for expression entries and variable attributes, plus a sorted name-to-variable index. Its entries hold boxed expressions, and composite operands refer to `u32` IDs. `CompactExprStore` provides a separate representation for supported built-in nodes. The desktop evaluation snapshot uses it for the reachable portion of an expression when possible. [Repository](../../src/atrium/fresco/exprrepos.rs) · [Compact storage](../../src/atrium/fresco/compact.rs)

Expression IDs and variable IDs are different namespaces:

| Operation | Returned ID / value |
|---|---|
| VarCreate(name, reuse) | Expression ID; VarExpr::VarIndex gives its variable ID |
| ScalarVarCreate(name) | Result containing variable ID |
| VectorVarCreate / MatrixVarCreate / TensorVarCreate | Result containing aggregate variable ID |
| FindVar / FindVarExact | Variable ID, or u32::MAX |
| SubVar / SubVarLinear | Result containing a lower-rank or leaf variable ID |
| SubVarExpr / SubVarLinearExpr | Result containing scalar expression ID |
| Differentiate(repos, expressionId, variableId) | Result containing derivative expression ID |

Name search uses O(log V) comparisons. Insertion into the sorted index shifts O(V)
entries. Explicit raw scalar creation can preserve distinct same-name variables;
aggregate creation checks parent/generated-name collisions. Exact lookup precedes
bracket-alias normalization. IDs are meaningful only in their owning repository
and valid lifetime.

If you try an edit that inserts a new name between two existing names, rolling back must remove the new name and preserve lookup for the original two. `ExprTransaction` records a checkpoint and lets the caller commit or roll back. Rollback truncates the appended state and rebuilds the symbol index when it changed. The explicit `Intern*Create` paths can reuse IDs for structurally identical expressions and also maintain their lookup state through rollback. [Repository transaction tests](../../src/atrium/fresco/_tests.rs)

## Parsing and construction

ExprGrammar implements Shard's grammar interface with a mutable ExprParseCtx.
ExprShard is an alias for ExprGrammar. The grammar stages nodes; the convenience
ExprRepos::ParseExpr checks full input before publication.

Current syntax includes arithmetic, parentheses/braces, comparisons (including
single =), and/or/not/!, if/else with optional then, and unary function calls.
Identifiers support ASCII letters/underscore followed by letters, digits, and
selected punctuation such as dot, @, #, and $. Tensor indexing is available through
repository APIs; bracketed tensor names in FindVar are not proof of bracket syntax
support in the scalar parser.

Compatibility details:

- Powers associate left-to-right in the text parser.
- Unary minus binds before power.
- Incomplete exponent suffixes such as 1e are accepted by legacy numeric recovery.
- NodeTree/TermTree macro grouping is not the same as text-parser precedence;
  explicitly group mixed operations.

The parser tracks input positions and staged expression data. At the publication boundary, `PublishWithLimits` checks the staged nodes under limits such as depth and total work before mapping them into the repository in a transaction. If you compose the grammar inside a larger one, use the context’s transaction support where both the input position and staged state need to roll back. [Staging and publication](../../src/atrium/fresco/exprshard.rs)

## Tensor shapes and expressions

Picture a sheet with three rows and four columns. Its **shape** is `(3, 4)`, its **rank** is two because it takes two coordinates to locate a cell, and it contains twelve cells. In row-major order you store the first row’s four cells together, then the second row’s four, then the third row’s four. Count from zero. The cell at row 2, column 3 sits at flat index `2 × 4 + 3 = 11`. Selecting just row 2 leaves a vector of four cells. Selecting its column 3 leaves a single value, called a scalar.

Now imagine adding a column of three adjustments to a row of four readings. For each pair, take the adjustment from its row and the reading from its column. You get a three-by-four result. This is **broadcasting**: a dimension of length one can supply the same entry across the matching dimension of the result. The shape calculation tells Fresco whether the pairing is possible before anyone evaluates the individual sums.

From the repository root, run `cargo run -- -t Fresco::TensorShapeOperationsAndBroadcasting`. The test checks the offset 11 and combines shapes `(3, 1)` and `(1, 4)` to obtain `(3, 4)`. It checks the shape of the result, so you can work through it with an empty grid on paper. [Shape implementation](../../src/atrium/fresco/shape.rs) · [Fresco tests](../../src/atrium/fresco/_tests.rs)

TensorShape supports rank zero through six. Scalar() returns a scalar shape.
Vector, Matrix, and FromArr return Result and check zero dimensions/count overflow.
LinearIndex/MultiIndex use row-major layout; broadcasting aligns trailing axes and
accepts matching dimensions or singleton dimensions.

Tensor variables materialize all leading-prefix levels and scalar leaves.
For a tensor with shape (2,3,4), T[1] is a (3,4) slice, T[1,2] is a (4,) row,
and T[1,2,3] is scalar. Lower-rank attributes record a root aggregate ID and flat
offset. Recent tests cover multilevel indexing, collisions, shape rejection,
Jacobian prevalidation, and numerical broadcasting.

TensorExpr owns a shape and Buff<u32> of scalar expression IDs. Operations include
SubTensor/Row/Col, Transpose, Reshape, Flatten, elementwise broadcasting, scaling,
VectorDot, MatVecMul, MatMul, and OuterProduct. Construction/operations allocate
buffers and append scalar nodes; indexed tensor evaluation evaluates each root.

Illustrative vector evaluation:

```rust
let mut repos = ExprRepos::New();
let vId = repos.VectorVarCreate("v", 2).unwrap();
let v = TensorExpr::FromVar(&mut repos, vId).unwrap();
let bindings = [("v[0]", 3.0), ("v[1]", 4.0)];
let values = repos.EvaluateTensorNamed(&v, Arr::from(&bindings)).unwrap();
// values[0] == 3.0; values[1] == 4.0
```

Public shape mutation and raw field import can bypass checked constructors.
Hierarchy/output counts and element references need validation at every boundary;
constructor success alone does not establish validity after mutation or loading.

## Numerical evaluation and assumptions

Evaluate binds scalar values by variable ID through Arr<f64>. Named variants
allocate a repository-sized buffer, resolve names, and initialize unspecified slots
with NaN. Tensor variants return a flat Buff<f64> in shape order. WithLimits variants
bound depth, visited nodes, traversed edges, repeated shared-node visits and result
count; they also check an optional deadline and cancellation flag. EvalOutcome reports
visited-node, edge, shared-visit, result, and peak-depth counters on success.

Conditionals evaluate the branch selected by the condition. AND and OR skip their right operand when the left operand already determines the result. Logical results are numeric 0 or 1. The outcome methods report counters for the work done, including partial counts on failure. Value-only methods keep the limits in effect.

When two expressions share `x² + 1`, the memoized path can calculate it once for a particular set of inputs and reuse that value within the evaluation. `EvalWorkspace` provides storage for this work. Changing the input bindings starts a new pass. From the repository root, run `cargo run -- -t Fresco::MemoizedEvaluatorAcceptance` for a passing case that checks the final value and how often the evaluator computed or reused shared nodes. [Evaluation modes](../../src/atrium/fresco/eval.rs) · [Memoization tests](../../src/atrium/fresco/_tests.rs)

| Function group | Evaluator | Symbolic differentiation |
|---|---|---|
| sin, cos, exp, ln, sqrt | Supported | Supported, with domain/edge-case limitations |
| log (natural log alias), log10, tan, sinh, cosh, tanh | Supported | Not implemented |
| abs, floor, ceil, round | Supported | Not implemented |
| Logic / conditional nodes | Supported with lazy branches | Not implemented |

Selected errors cover invalid IDs, missing variable slots, division by zero,
negative-base fractional powers, invalid sqrt/log inputs, unsupported nodes/functions,
and depth limits. This is not universal finite-value validation: constants and
arithmetic can yield NaN/infinity, while NaN variable bindings are rejected.

VarKind::NonZero is bit index 4 in existing variable flags. HasBits queries it and
SetVarKind updates it by variable ID. Evaluation rejects zero on a visited NonZero
variable with AssumptionViolated; a NaN binding currently produces DomainError.
Unset means unknown. Flags are not currently used to guard normalization, frozen
after transformations, or inherited automatically across aggregate components.

Term-tree parity lowering changes grouping/domains in some cases. Nonzero
assumptions do not justify arbitrary IEEE floating-point regrouping.

## Symbolic calculus and polynomial transformations

Differentiate handles scalar arithmetic and the listed unary functions, appending
new expression nodes. DifferentiateVector computes one partial derivative per
scalar component; Jacobian returns residual-row / variable-column expression IDs.
Vector and Jacobian helpers check their inputs and use rollback on failure to restore staged repository state.

Current edge cases include an avoidable singularity for the derivative of x^0
at zero and evaluation of singular factors on inactive derivative paths.
Symbolic differentiation here is not forward/reverse automatic differentiation.

Monomial stores a floating coefficient and Buff<(u32, i32)> powers. The fields are
private. CanonicalPolynomial owns terms and supports expansion/collection and
conversion back to expressions for constants, variables, sums, pure products,
and nonnegative integral constant powers. General functions and divisions are
rejected; it does not convert arbitrary mathematical expressions.

Current normalization prunes coefficients below 1e-12 and sorts by total degree
without a complete tie-break. Structural equality is not an order-independent
canonical-equivalence test, nor a proof of exact identity with f64 coefficients.
The review records reproduced value loss and ordering differences.

## Persistence and integrations

Flux hooks support tagged heterogeneous expression/repository import and export.
Repository load stages nested changes, preserves the destination on failure, and
rebuilds the name index on commit. It does not yet perform full graph/shape validation.
Schema versions and external roots need an explicit format. Successful decoding does
not by itself establish a valid model.

For a numerical fitting problem, think of comparing a model’s predictions with measurements. Each difference is a **residual**. Least squares looks for parameters that reduce the sum of the squared residuals. `LeastSquaresProblem` prepares and solves supported problems. `CompiledProgram` prepares supported graphs for repeated evaluation, and its workspace supports forward and reverse automatic differentiation for supported operations. The Python bindings expose Fresco tensors and solver diagnostics. [Compiled evaluation](../../src/atrium/fresco/compiled.rs) · [Least squares](../../src/atrium/fresco/least_squares.rs) · [Python bindings](../../src/parvis/python/fresco.rs)

## Native Math View and Layout Engine

**File > New Math View** opens the built-in examples. Pick a root to display or evaluate. The toolbar exposes scalar editing and evaluation, and the **Actions** menu provides plotting and copy actions. If you change the selected expression or its inputs while a job runs, Fascia uses the request generation to decide whether the completed result still belongs to the current view. [Math View workflow and verification](../plans/remaining-implementation-roadmap.md#connect-prepared-math-view-services-to-fascia)

### Document and ownership

[FrescoDocument](../../src/parvis/fenst/fresco_document.rs) owns one ExprRepos and named
scalar or tensor roots. New documents receive a process-unique ID and revision 1;
roots are indexed within that immutable document. Explicit WithIdentity callers
supply their own identity/revision. There is no separate generated RootId.

New validates reachable expression/variable IDs, cycles, depth/work limits, power
and logical arity, and tensor dimensions/element counts. Defaults are depth 128,
10,000 visited expression occurrences and 256 roots. Names are limited to 1,024
UTF-8 bytes each, with a 65,536-byte budget across root labels and reachable
variable/function names (including repeated occurrences). Validation checks these
limits before comparing or copying labels. It uses an explicit work stack and
checks wide-node work before enqueueing its children.

The Math View tab owns its document and optional layout. Evaluation prepares an owned snapshot of the reachable portion of the selected expression. Extensions that expose a supported expression view can be included. Document validation rejects opaque expressions before the handoff. The worker gets its own evaluation state, and Fascia checks the result against the current request before displaying it. [Viewer state](../../src/parvis/fascia/math_view.rs) · [Snapshot construction](../../src/parvis/fenst/fresco_document.rs) · [Evaluation controller](../../src/parvis/fenst/fresco_properties.rs)

### Layout and semantic fidelity

[MathLayout](../../src/parvis/fenst/math_layout.rs) has flat project arenas for boxes,
child indices, drawing commands and semantic occurrences. Construction, measurement
and placement currently recurse with a bounded expression depth (default 64).
Box and occurrence limits are 4,096 and 2,048. Displayed identifiers are limited to
128 UTF-8 bytes; all generated text, including operators and omission labels, shares
a 65,536-byte layout budget checked before shaping. Failures become visible
diagnostics, clear the previous layout and disable stale hit testing.

Supported constructs include identifiers, constants, sums/products, fractions,
superscripts, functions, conditionals, comparisons, logical operators and matrix
grids. A root carrying `TensorOpIntent` receives a compact operation layout rather
than a lowered element grid. Parentheses preserve nested grouping and negative power
bases. Constants use round-trip formatting, with scientific notation for small/large
values. Identifiers remain literal names; bracketed text in a name is not tensor
metadata. Variable styling uses actual shape metadata. The validated command stream
can export bounded display text or escaped SVG.

Vector and matrix grids initially show up to 16 rows and 16 columns, with explicit
omitted row/column counts. Their measured bounds include padding, cells and omission
labels. Higher-rank roots report that slice navigation is required. General
subscript typesetting, radicals and slice navigation are not yet exposed.

Distinct MathOccurrence records identify each displayed occurrence and tensor cell.
Rank-aware MathCoordinates records keep vector coordinates such as [i] distinct
from matrix coordinates [i,j], without allocating per-occurrence vectors. Hit testing
chooses the smallest containing occurrence. No hit uses u32::MAX.

### Native canvas and inspector

[The text adapter](../../src/parvis/fascia/math_text.rs) uses Iced's shared paragraph/font
database through its advanced API. Measurement and painting use the same font,
bold/italic style, advanced shaping, alignment and line-height settings. Layout
stores paragraph-baseline offsets and glyph ink rectangles separately from advance
widths. Raster bounds and conservative outline bounds use the same shared font IDs
as the canvas. Placed bounds include negative side bearings, vertical overhangs and
all child extents; fractional exponents contribute both ascent and descent.
Text and geometry scale together under zoom.

The canvas supports click selection, a four-logical-pixel pan threshold, anchored
wheel zoom, root switching, Fit and Reset. A size sensor supplies the actual canvas
dimensions. Fit follows resizing until manual pan/zoom or Reset changes the view.
Manual zoom and Fit share a 0.000001x minimum; manual zoom is capped at 10x, Fit at
2.5x. Zoom Out cannot jump upward from a fitted scale. Wheel events with zero or
non-finite vertical delta are ignored, including horizontal-only scrolling.
Semantic color roles resolve against the current palette during painting.

[The inspector](../../src/parvis/fascia/math_inspector.rs) receives the active layout and
selection. It shows root kind/shape/document identity, selected node identity/kind,
literal or variable details, NonZero and tensor cell coordinates where available.
It does not currently report root node/depth statistics.

## Evaluation and storage packages (0–5)

Fresco separates three lifetimes so shared subexpressions (`t = x * x + 1`) cut redundant DAG visits without corrupting numerical values, rollback, or editor selection:
- **`ExprRepos` (`exprrepos.rs`)** owns the formula graph and `ExprTransaction` rollback (including hash + exact-compare interning during symbolic differentiation).
- **Evaluation passes (`eval.rs`, `compiled.rs`)** own per-call memoized values valid only for one binding assignment under `EvalLimits` (cycles, depth, deadline, cancellation) and optional `EvalCounters`.
- **Workbench documents (`fresco_document.rs`, `math_view.rs`)** own selectable occurrences and freeze validated reachable roots into `CompactExprStore` / owned snapshots before Heist evaluation or 2D/3D plotting, filtering completions by document ID, revision, and request generation.

Packages 0–5 (`fresco_perf.rs` baselines, per-pass DAG memoization, opt-in derivative interning, compact `Inspect` read views, owned snapshots, and separated diagnostics) are implemented first-pass; Stage 3 of [the evolution roadmap](../plans/remaining-implementation-roadmap.md#stage-3-reuse-proven-model-contracts) governs `--release` compaction promotion and Python boundary parity.

## Constraint solving (`constraints.rs`) and Folios (`folio.rs`)

- **Constraint Solving (`constraints.rs`)**: `PrepareFrescoConstraints` and `SolveFrescoConstraints` lower Boolean connectives (`and`, `or`, `not`, `0`/`1`) and integer difference comparisons (`x <= c`, `x - y <= c`, `<`, `>=`, `>`, `==`, `!=`) over any `IExprRead` source (`ExprRepos` or `CompactExprStore`) into `trellis::metron` (`SmtProblem` / `SmtWorkspace`), returning exact `i128`/Boolean models or `ConstraintDiagnostic` pointing to the offending expression ID. See [Metron module guide](metron.md).
- **System Folios (`folio.rs`)**: `Folio::FromJsonFile` / `FromJsonStr` deserializes biological/ODE system JSON models (`m_ParamAggr`, `m_FluxAggr`, `m_SpeciesAggr`, `m_SpeciesRateAggr`, `m_SpeciesInitValues`) via `Shard` (`JsonGrammar`) + `Flux`, materializing each aggregate as a `Vector(N)` root aggregate `Variable` with named `SubVar` members and dependent expressions (`Ident{ expr }`).

### Reuse parameters across species rates

Suppose two rates use `w * (a + b) * x` and `w * (a + b) * y`. With `w = 2`, `a = 3` and `b = 4`, both rates multiply a changing species by 14. When [Folio](../../src/atrium/fresco/folio.rs) loads the model, it follows the flux definitions and stores one shared formula for that 14 in `m_QuasiParam`. This is a *quasi-parameter*. Its value stays fixed while the species change.

1. Allocate a binding array with `folio.Repos().SzVar()` slots. Fill the slots for the model parameters and any Elmer multipliers (`PM.*` and `FM.*`) used by the formulas. Call `folio.ComputeQuasiParams(bindings.MutArr())` once and again whenever those inputs change. The call writes the quasi-parameter slots only after all formulas succeed.
2. Set `x = 3` and `y = 4`. Evaluate the rate bodies to get 42 and 56. To find a body, use `SubVarLinear(folio.SpeciesRateAggrVarId(), i)` and read that variable's `DepExpr()`. Skip a member if `HasDepExpr()` is false.
3. Inspect `folio.QuasiParamExprs()` for the formulas and `folio.AssertionExprs()` for the inequalities recorded in `m_Assertion`. Each list follows the order of its aggregate. An empty list has no aggregate and its variable ID is `u32::MAX`.

For example, rewriting `v * x / (k + x)` as `(v / k) * x / (1 + x / k)` needs two checks. Evaluate the assertions with the original parameter and species bindings. A result of 1 means true and 0 means false.

| Check | What happens when it is false |
| --- | --- |
| `k != 0` | The [canonicalizer](../../src/atrium/fresco/folio/quasi.rs) uses a scale of 1 and keeps `x` as the denominator. With `v = 10`, `k = 0` and `x = 3`, the rate is still 10. |
| `k + x != 0` | The original rate is undefined. Evaluating it reports division by zero. |

You can load the [saved canonical model](../../workdir/faslgcn.json) with `Folio::FromJsonFile("workdir/faslgcn.json")` from the repository root. When the file contains populated `m_QuasiParam` or `m_Assertion` entries, Folio reads their named definitions directly and keeps the saved rate equations. See [the Folio tests](../../src/atrium/fresco/_tests.rs) for both examples.

## Verification

From the repository root, run `cargo test -p trellis --lib fresco --offline` after dependencies are available locally. Look for a passing test summary. Start with `ExactRepositoryTransactionsAndRollback` if you’re studying edits and name lookup, `MemoizedEvaluatorAcceptance` if you’re studying shared work, or `MathViewTensorIntentScalarReplacementAndExport` if you’re following document edits through to their display. Try the workbench example above to check that the result appears where a user can find it. [Fresco tests](../../src/atrium/fresco/_tests.rs) · [Fenst tests](../../src/parvis/fenst/_tests.rs) · [Roadmap verification](../plans/remaining-implementation-roadmap.md#verification-for-every-completed-work-package)
