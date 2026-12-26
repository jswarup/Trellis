# Chapter 5 — `fleck`: Sketches, Constraints, Extrusions, and Wall Checks

- **Estimated Runtime:** ~10 minutes
- **Audience:** Beginners wanting to understand parametric 2D-to-3D CAD in Trellis
- **Prerequisites:** Chapter 4 (`xeom`)
- **Companion Files:** [src/atrium/fleck/sketch.rs](../../src/atrium/fleck/sketch.rs), [sketch_edit.rs](../../src/atrium/fleck/sketch_edit.rs), [sketch_constraint.rs](../../src/atrium/fleck/sketch_constraint.rs), [extrusion.rs](../../src/atrium/fleck/extrusion.rs), [wall_check.rs](../../src/atrium/fleck/wall_check.rs), [bore_edit.rs](../../src/atrium/fleck/bore_edit.rs), [plate-two-holes.tflx](../examples/plate-two-holes.tflx)

## Learning Goals
- Understand how `SketchDocument` tracks entities, append-only polyline vertices, revisions, and persistent constraints.
- See how `ConstraintSolver` commits atomic, undoable edits—and preserves the revision on no-ops.
- Walk through the **60 × 40 × 8 mm plate with a hole**: extrusion, `TrimmedCurve`, `wall.too_thin`, bore preview, approval, and undo.

---

## Script

### [00:00 – 01:00] Opening Example: A Plate With a Thin Wall
**[VISUAL / ON-SCREEN]**
Open the [plate-two-holes.tflx](../examples/plate-two-holes.tflx) example and show a 60 × 40 × 8 mm plate in the viewport. Highlight a circular hole at `(8, 20)` with radius `6 mm`, leaving just `2 mm` of material on the left edge. Title: **Chapter 5: `fleck` — Sketches, Constraints, and Solids**.

**[NARRATION]**
Suppose you design a 60 by 40 by 8 millimeter plate with a hole centered 8 millimeters from the left edge.
With a 5 mm hole radius, you have `8 − 5 = 3 mm` of solid wall left. Grow that radius to 6 mm and you only have **2 mm** left.
In this chapter, we'll trace how **`fleck`** stores that sketch, enforces constraints, extrudes a watertight 3D solid, flags the thin wall, previews a safe fix, and undoes it cleanly.

---

### [01:00 – 02:45] `SketchDocument` and Append-Only Undo History
**[VISUAL / ON-SCREEN]**
Show the `SketchDocument` box containing:
- `_Entities` (Line, Circle, Arc, Ellipse, Polyline)
- `_PointArena` (append-only vertex pool for polylines)
- `_Layers`, `_Groups`, `_Dimensions`
- `_Constraints` (`SketchConstraintRule` saved in optional Flux `"Constraints"`)
- `_Revision` counter ticking up on each committed edit

**[NARRATION]**
Everything starts in **`SketchDocument`**. Every edit increments its **`_Revision`** counter.
Polyline vertices live in an append-only **`_PointArena`**. Why append-only? Because when you undo an edit that moved a polyline vertex, the old `PolylineHeader` just points right back to its untouched original slice in the arena—no fragile index shifting!
And `SketchHistory` applies reversible **`SketchPatch`** objects so every edit (including linked radius/diameter annotations) undoes and redoes as one atomic step.

**[CALLOUT / TEXT OVERLAY]**
`Append-only _PointArena → Undo restores the original offset cleanly.`

---

### [02:45 – 04:45] Constraint Solving That Tells the Truth
**[VISUAL / ON-SCREEN]**
Table showing `SolverStatus`:
- `Unconstrained` — zero rules supplied (`_Converged = false`)
- `DidNotConverge` — hit iteration cap before meeting tolerance
- `Converged` — residuals within tolerance
- `Unsupported` — unsupported target

Show all five mapped primitives: `Line`, `Circle`, `Arc`, `EllipseCenter`, and `PolylineVertex`.

**[NARRATION]**
Earlier versions of the constraint solver had a sneaky bug: if you extracted control points with *zero* constraints, `Solve` reported "converged in 0 iterations"—and still bumped the document revision!
Now, **`ConstraintSolver`** returns a clear **`SolverStatus`**. With zero rules, it reports **`Unconstrained`** and `_Converged = false`.
Every single `SketchPrimitive` variant—`Line`, `Circle`, `Arc`, `EllipseCenter`, and `PolylineVertex`—maps cleanly through **`ConstraintMapping`**. And **`CommitToDocument`** validates every target before writing a single patch: if an arc collapses, the earlier line stays untouched. If nothing moved, the revision doesn't budge.

And rules themselves can now be saved inside `SketchDocument` as **`SketchConstraintRule`** records and round-tripped through `SketchFlux`!

**[CALLOUT / TEXT OVERLAY]**
`CommitToDocument: all-or-nothing patch · No-op preserves _Revision`

---

### [04:45 – 07:00] Extrusion Topology and `TrimmedCurve`
**[VISUAL / ON-SCREEN]**
Show the 60 × 40 mm plate extruding along `Z` by `8 mm`. Color-code faces by their persistent **`ExtrusionFace`** key:
- `Start(outer)` / `End(outer)` caps
- `Wall { source: bore_id, edge: 0 }` curved bore wall
Animate `ExtrusionEdge::SplitAt(mid)` splitting the edge while keeping the exact same `wall` key and `TrimmedCurve` metadata.

**[NARRATION]**
When `SketchExtrude` turns our 2D sketch into a 3D **`Extrusion`**, it doesn't just dump raw triangles—it records **who made each face**.
Every cap and wall carries a stable **`ExtrusionFace`** key tied to its sketch entity ID, so even if you translate the plate by a billion units or change drawing detail, the same bore key still finds all of its triangles.
And each swept **`ExtrusionEdge`** stores `curved: bool` plus an optional analytic **`TrimmedCurve`** (Circle or Ellipse) evaluated directly through `xeom::Ellipse3` and `Trim3`. Calling **`SplitAt`** divides an edge at an interior sample while preserving both its parent face key and its exact curve definition.

**[CALLOUT / TEXT OVERLAY]**
`ExtrusionEdge = wall key + sample range + end + curved + Option<TrimmedCurve>`

---

### [07:00 – 09:00] Wall Diagnostics & Bore Approval Workflow
**[VISUAL / ON-SCREEN]**
Show three status badges:
- `wall.too_thin` (red) — `2.0 mm < 3.0 mm`, shortfall `1.0 mm`, `radius_limit = Some(5.0)`
- `wall.meets_minimum` (green) — `3.0 mm >= 3.0 mm`
- `wall.sampled` (amber) — enclosing curve is sampled; compliance withheld

Then animate: **Preview smaller bore (6 → 5 mm)** → **Review tab** → **Apply to sketch** → **Undo (restores 6 mm & 2 mm warning)**.

**[NARRATION]**
In **`wall_check.rs`**, Trellis checks every circular through-hole against your minimum wall rule and returns stable status codes: `wall.too_thin`, `wall.meets_minimum`, or `wall.sampled` when an enclosing curve is only approximated.
For our 6 mm hole, it pinpoints the exact closest points `(0, 20, 4)` and `(2, 20, 4)` mm, reports a 1 mm shortfall, and computes the largest safe radius at the fixed center: **5 mm**.

When you click **Preview smaller bore**, **`BoreProposal::Prepare`** builds a private copy of the sketch, extrudes it, checks that the wall really passes, and leaves your live sketch untouched. Only when you explicitly approve does the live sketch update—along with any linked diameter annotation—in one undoable step.

**[CALLOUT / TEXT OVERLAY]**
`Preview (isolated copy) → Verify (wall.meets_minimum) → Apply (1 undoable patch)`

---

### [09:00 – 10:00] Recap & Next Chapter
**[VISUAL / ON-SCREEN]**
Preview two 20 mm cubes overlapping by 10 mm.

**[NARRATION]**
Next, in **Chapter 6**, we tackle one of the hardest problems in 3D CAD: **solid Boolean operations**—why naive mesh code gets two cubes hilariously wrong, and how Trellis fixes it.

---

## Chapter Recap & Exercise
- **Check your understanding:** Why does `BoreProposal` rebuild a copy instead of mutating the live sketch? (*So a failed or cancelled proposal never pollutes your document or undo stack.*)
- **Try it:** Run `cargo test -p trellis --lib -- ExtrusionWall BoreApproval ConstraintPolyline SketchConstraintFlux` to exercise every flow from this chapter.
