# Chapter 6 — Solid Booleans, Recipes, Boundary Validation, and Kernels

- **Estimated Runtime:** ~8 minutes
- **Audience:** Anyone curious about CSG (Constructive Solid Geometry) and reliable 3D modeling
- **Prerequisites:** Chapter 5 (`fleck`)
- **Companion Files:** [src/atrium/fleck/sketch_csg.rs](../../src/atrium/fleck/sketch_csg.rs), [geometry/boundary.rs](../../src/atrium/fleck/geometry/boundary.rs), [geometry/recipe.rs](../../src/atrium/fleck/geometry/recipe.rs), [solid-kernels.md](../modules/solid-kernels.md)

## Learning Goals
- Understand why display-normalized triangle-centroid CSG breaks on two simple cubes.
- Learn how Trellis's exact orthogonal cell-based Boolean engine computes union, intersection, and difference.
- See how `BooleanRecipe` replays edits and how `Boundary` validates closed manifolds and face-history lineage.

---

## Script

### [00:00 – 01:30] The Two-Cube Disaster
**[VISUAL / ON-SCREEN]**
Show two 20 mm cubes (`8,000 mm³` each) at offsets `10 mm` (overlapping), `20 mm` (touching), and `40 mm` (separated). Overlay a red warning box: **Old centroid test: "8 intersection triangles" for ALL three cases!** Title: **Chapter 6: Solid Booleans and Kernels**.

**[NARRATION]**
Take two 20-millimeter cubes. Slide the second one sideways by 10 mm so they overlap—their intersection should be **4,000 mm³**.
Slide it to 20 mm so they just kiss—intersection should be **empty**.
Slide it to 40 mm so they're miles apart—still **empty**.
In the old centroid-based mesh code, each cube was centered and scaled independently for display, so all three cases falsely reported **8 intersection triangles**! That's why Trellis never trusts display coordinates for engineering answers.

**[CALLOUT / TEXT OVERLAY]**
`Rule: Display meshes are for your eyes. Model coordinates are for math.`

---

### [01:30 – 03:30] Exact Orthogonal Booleans in `sketch_csg.rs`
**[VISUAL / ON-SCREEN]**
Show a 3D grid sliced by the separating planes of Cube A (`x = 0, 20`) and Cube B (`x = 10, 30`). Highlight the middle cell `[10, 20] × [0, 20] × [0, 20]` glowing green (`4,000 mm³`).

**[NARRATION]**
For axis-aligned orthogonal solids in the same physical frame and units, **`sketch_csg.rs`** throws away centroid guessing and uses an exact plane-partition grid.
Every separating plane from both solids cuts space into open rectangular cells. Each cell is either *entirely inside* or *entirely outside* each solid—no ambiguity!
Only faces where material actually changes become output triangles.
The results are exact in `f64`:
- Overlap at 10 mm: Union **`12,000`**, Intersection **`4,000`**, Difference **`4,000 mm³`**
- Touching at 20 mm: Union **`16,000`**, Intersection **`empty`**
- Separated at 40 mm: Union **`16,000`**, Intersection **`empty`**

And if you pass incompatible tilted axes, mismatched units, or a non-manifold edge/point contact, `SketchCsg::Evaluate` returns a clear `CsgError`—never a fake volume.

**[CALLOUT / TEXT OVERLAY]**
`Distinguish empty result (Ok(None)) from invalid input (Err(CsgError)).`

---

### [03:30 – 05:15] `BooleanRecipe`: Replayable Edit History
**[VISUAL / ON-SCREEN]**
Show a flat ordered recipe list:
- Step 0: `Source(Plate)` — `48,000 mm³`
- Step 1: `Source(CutBox)` — `1,000 mm³`
- Step 2: `Apply { op: Difference, left: 0, right: 1, volume: Some(47,000) }`
Animate replacing Step 1 with a new cut box: Step 0 stays untouched, Step 2 clears its cached volume and replays cleanly.

**[NARRATION]**
To keep Boolean results editable without storing fragile foreign pointers, **`BooleanRecipe`** records a bounded, ordered list of steps—up to 63 steps, 16,384 points, and 128 loops.
You can replace one source occurrence with **`BooleanRecipe::Replace`**, keep cached volumes on unaffected branches, and only publish the new solid when **`Finish`** confirms every replayed step agrees with the validated boundary.

**[CALLOUT / TEXT OVERLAY]**
`BooleanRecipe: bounded · pure snapshots · verified on Finish()`

---

### [05:15 – 07:15] `Boundary` Validation, Face Lineage, and Open CASCADE
**[VISUAL / ON-SCREEN]**
Checklist beside a unit tetrahedron (`V = 1/6`):
- ✅ Finite coordinates & positive volume
- ✅ Bounds match analytic solid bounds
- ✅ Signed triangle volume agrees with analytic volume
- ✅ Every edge paired by two opposite triangles
- ✅ Single connected vertex fan (no pinched hourglass vertex)
- ✅ Cancellation checked (`CsgError::Cancelled`)
- ✅ `FaceHistoryEntry` lineage (`Preserved`, `Modified`, `Generated`, `Deleted`)

**[NARRATION]**
What about *non-orthogonal* solids—like an angled cut or a round bore—where we compare against the optional **Open CASCADE** adapter?
Every tessellation returned by an external kernel must pass **`GeometryAsset::FromKernelBoundaryChecked`** before Trellis accepts it. It checks bounds, signed volume, closed two-manifold edge pairing, connected vertex fans, work limits, and cooperative cancellation.
And **`WithFaceHistory`** validates face-lineage entries—rejecting duplicate IDs and refusing `Preserved` or `Modified` faces that don't name their parent!

**[CALLOUT / TEXT OVERLAY]**
`External kernel results are untrusted until FromKernelBoundaryChecked passes.`

---

### [07:15 – 08:00] Recap & Next Chapter
**[VISUAL / ON-SCREEN]**
Transition from 3D solid geometry to a clean digital logic gate and math equation.

**[NARRATION]**
We've conquered 3D geometry. Now let's pivot to **logic, math, and formal verification** in **Chapter 7**: `rube`, `fresco`, and `metron`.

---

## Chapter Recap & Exercise
- **Check your understanding:** What is the difference between `Ok(None)` and `Err(CsgError::IncompatibleAxes)` in `SketchCsg::Evaluate`? (*`Ok(None)` means valid solids produced no material; `Err` means the inputs couldn't be compared.*)
- **Try it:** Run `cargo test -p trellis --lib -- SketchCsg CsgKernelBoundary BoundaryFaceHistory CsgRecipe`.

---

## Exhaustive Module, File & Data-Structure Reference

### Complete File Inventory (CSG, Recipes, Boundary & OCCT Adapter)

| File | Key Types / Responsibility |
| --- | --- |
| `src/atrium/fleck/sketch_csg.rs` | `CsgOp` (`Union`, `Difference`, `Intersection`), `CsgError`, `CsgSolid`, `IOrthogonal` (exact plane-partition cell solver for `Extrusion` and `CsgSolid`), `SketchCsg::Evaluate` / `Apply`. |
| `src/atrium/fleck/geometry/boundary.rs` | `Boundary`, `FaceHistoryStatus` (`Preserved`, `Modified`, `Generated`, `Deleted`), `FaceHistoryEntry`, `ClosedEdges`, `FromKernelBoundary`, `FromKernelBoundaryChecked` (`CsgError::Cancelled`), `WithFaceHistory`, `FaceHistory`. |
| `src/atrium/fleck/geometry/recipe.rs` | `BooleanStep` (`Source(Box<Extrusion>)`, `Apply { op, left, right, volume }`), `BooleanRecipe` (`Join`, `Replace`, `Finish`, limits: 63 steps, 16,384 points, 128 loops). |
| `src/atrium/fleck/geometry/recipe/recording.rs` | Flux persistence and replay verification for `BooleanRecipe`. |
| `src/parvis/python/occt.rs` | Optional `OcctKernel` bridge to Open CASCADE for non-orthogonal solid Booleans and comparison checks. |
| `src/parvis/python/occt.py` | Python-side OCCT helper script returning analytic bounds, volume, and tessellation to `FromKernelBoundaryChecked`. |

### Data Flow Diagram

```mermaid
flowchart LR
    A["Extrusion / CsgSolid A"] --> Eval["SketchCsg::Evaluate (sketch_csg.rs)"]
    B["Extrusion / CsgSolid B"] --> Eval
    Eval --> Cell["Plane-partition cells (f64)"]
    Cell --> Solid["CsgSolid + GeometryAsset"]
    A --> Recipe["BooleanRecipe::Join / Replace (recipe.rs)"]
    B --> Recipe
    Recipe --> OCCT["Optional OcctKernel (occt.rs / occt.py)"]
    OCCT --> Val["FromKernelBoundaryChecked (boundary.rs)"]
    Val --> Hist["WithFaceHistory (FaceHistoryEntry)"]
    Hist --> Fin["Recipe::Finish verifies replay"]
```
