# Comparing solid kernels

Suppose you want to drill a 12 mm hole through a plate. A **solid kernel**
calculates which material remains. The operation here is called a
**difference**. A **union** keeps material from either solid and an
**intersection** keeps only material shared by both.

## Choose the solver

| What you want to do | What to use |
| --- | --- |
| Combine boxes, including the result of an earlier native operation | The [native solver](fleck.md#42-combining-orthogonal-solids) is the default. It works with straight edges aligned to a shared set of axes. |
| Cut a round bore, combine tilted extrusions or change an earlier cutter | Choose the experimental Open CASCADE backend with `backend="occt"`. It accepts original extrusions and earlier results from this backend. It needs the Python feature and a local copy of the OCP bindings. |
| Combine imported display meshes, or edit a face from an Open CASCADE result | These operations remain unsupported. Keep the original sketches so you can rebuild the part. |

Both solvers require matching units. A successful operation returns a
`GeometryAsset` or, if no solid remains, `None`. For instance, two boxes
that touch along a face have zero shared volume. Python raises `ValueError`
for a failed calculation. Look for the backend, operation and cause in the
message. A missing OCP installation produces `KernelUnavailable`. Trellis
never switches solvers automatically.

## Try the optional backend

The [OCP package](https://pypi.org/project/cadquery-ocp-novtk/) provides
Python access to Open CASCADE. The commands below use the version tested
with 64-bit Python 3.10 on Windows. Open PowerShell in the Trellis repository
with the project toolchain and Python available. Skip the install command if
you already have the package in this directory.

```powershell
python -m pip --isolated install --disable-pip-version-check --no-user --only-binary=:all: --target target/ocp-evaluation "cadquery-ocp-novtk==7.9.3.1.1"
$env:PYTHONPATH = (Resolve-Path target/ocp-evaluation).Path
$env:PYO3_PYTHON = "python"
$env:TRELLIS_OCCT_TEST = "1"
cargo test -p trellis --lib --no-default-features --features tests,python -- Occt --test-threads=1 --nocapture
```

The test switch requires the comparison to run. Without it, the test prints
a skip message and returns. Look for the startup time, mean intersection
times and two passing tests. The install lives under `target` and a full
`cargo clean` removes it. Ordinary native builds need no Python package.

In a [Python-enabled Trellis session](python.md#41-in-process-repl--console-host-pythonconsoleengine)
started with that Python path, try the following example. Both sketches lie
on the same plane. We place the hole centre 8 mm from the left edge and use
a radius of 6 mm, leaving 2 mm of material on that side.

```python
import trellis

plate = trellis.SketchDocument()
plate.add_line(0, 0, 60, 0)
plate.add_line(60, 0, 60, 40)
plate.add_line(60, 40, 0, 40)
plate.add_line(0, 40, 0, 0)
tool = trellis.SketchDocument()
tool.add_circle(8, 20, 6)

part = plate.extrude(8).boolean(tool.extrude(8), "difference", backend="occt")
assert part is not None
print(round(part.model_volume, 3), part.model_units + "³")
```

Expect `18295.221 mm³`. Subtract the area of the circle from the area of
the rectangle, then multiply by the depth. The same call with the default
solver rejects the circular tool.

## Change one of two holes

Suppose the left wall must be at least 3 mm thick and the first hole may
move. Its centre is 8 mm from the edge, so a 6 mm radius leaves just 2 mm.
Can you move that hole 1 mm right while keeping a second hole in place?

Continue in the same Python session. The following example makes a new
candidate called `trial` and keeps the original two-hole plate in `pair`.

```python
def cylinder(x, radius):
    sketch = trellis.SketchDocument()
    sketch.add_circle(x, 20, radius)
    return sketch.extrude(8)

second = cylinder(45, 4)
pair = part.boolean(second, "difference", backend="occt")
assert pair is not None
steps = pair.boolean_steps()
print(steps[1], steps[4]["inputs"])

trial = pair.replace_boolean_source(1, cylinder(9, 6))
assert trial is not None
print(round(trial.model_volume, 3))
assert trial.boolean(second, "intersection", backend="occt") is None

probe = cylinder(2.5, 0.25)
assert pair.boolean(probe, "intersection", backend="occt") is None
inside = trial.boolean(probe, "intersection", backend="occt")
assert inside is not None
assert abs(inside.model_volume - probe.model_volume) < 1e-7
```

Read `pair.boolean_steps()` from top to bottom. Each row gives a zero-based
step number, operation, volume and length unit. Extrusions include depth and
sketch revision. A single circular profile also reports its world centre
and radius. Operations list the two steps they consume, in order.

| Step | What the example records |
| --- | --- |
| 0 | Plate extruded to 8 mm |
| 1 | First cutter at x = 8 mm, radius 6 mm |
| 2 | Subtract step 1 from step 0 |
| 3 | Second cutter at x = 45 mm, radius 4 mm |
| 4 | Subtract step 3 from step 2 |

The left wall in `trial` is now 9 − 6 = 3 mm. Both versions have the same
volume of 17,893.097 mm³ to three decimal places. To check the location,
the script tests a thin cylinder at x = 2.5 mm. It fits inside the old hole
and lies entirely in material after the edit. The second cutter still finds
an empty hole. The original remains available for comparison. The
[package test](../../truss/kaa/tests/test_smoke.py) repeats these checks
when `TRELLIS_OCCT_TEST=1`.

Step numbers belong to one result. Read them again after combining two
recipes because the second branch receives new numbers. Replacing a step
requires an extrusion and matching units. If an intermediate cut removes
all material, the error identifies the failing step. An empty final operation
returns `None`. A mesh or a native result has no Open CASCADE steps.

## Save and reopen the two-hole plate

To try a ready-made example from the repository root, open the
[saved plate](../examples/plate-two-holes.tflx) with the optional backend.

```python
import trellis

pair = trellis.GeometryAsset.open_boolean("wiki/examples/plate-two-holes.tflx")
print(round(pair.model_volume, 3), len(pair.boolean_steps()))  # 17893.097 5
```

In the same Python session, save the original plate in a writable folder.
Choose a new name if you want to keep an existing file. Flux uses `.flx`
for binary files and `.tflx` for readable text.

```python
pair.save_boolean("plate.flx")
```

You can close Python now. In a fresh Trellis session with the [optional
backend](#try-the-optional-backend) available, use the same folder. Check
the cutter position before choosing a step to replace.

```python
import trellis

original = trellis.GeometryAsset.open_boolean("plate.flx")
first = original.boolean_steps()[1]
assert first["center"] == [8, 20, 0] and first["radius"] == 6

tool = trellis.SketchDocument()
tool.add_circle(9, 20, 6)
trial = original.replace_boolean_source(1, tool.extrude(8))
assert trial is not None
trial.save_boolean("trial.tflx")
restored = trellis.GeometryAsset.open_boolean("trial.tflx")
print(restored.boolean_steps()[1]["center"])
```

Expect `[9.0, 20.0, 0.0]`. The first file still contains the original
8 mm location. The [package test](../../truss/kaa/tests/test_smoke.py)
runs this edit across two Python processes and checks the material at
the old edge of the hole.

The [Flux recipe reader](../../src/atrium/fleck/geometry/recipe/recording.rs)
uses schema `trellis.boolean-recipe` version 1. It restores the extrusion
profiles, source entity numbers, revisions, workplanes, depths, units and
ordered operations. Each operation must consume the correct two earlier
branches. On replay, Trellis checks the measured volumes and final world
bounds. If a step fails, compare the step number in the error with the
original `boolean_steps()` list. Matching volumes and bounds alone cannot
prove the position of an internal hole.

A recipe saves a snapshot of the inputs used to construct one solid.
Save the sketch separately to keep its constraints, dimensions and layers.
A native Boolean result or a plain mesh has no Open CASCADE recipe and
`save_boolean` rejects it before writing the file.

## How Trellis checks a result

1. [Fleck](../../src/atrium/fleck/sketch_csg.rs) defines `IBooleanKernel`.
   Rust callers pass two borrowed assets and a `CsgOp`. Success hands back
   an owned asset or an empty result. A failure returns a `CsgError`.
2. The [Rust adapter](../../src/parvis/python/occt.rs) reads the original
   extrusions in world coordinates, including each circle's centre and
   radius. The [recipe](../../src/atrium/fleck/geometry/recipe.rs) owns
   the input snapshots. A recipe can contain up to 63 steps, including
   at most 31 combinations, 128 contours and 16,384 section points in total.
   Reusing one branch twice counts twice. Sampled arcs and ellipses are
   unsupported.
3. The [Python adapter](../../src/parvis/python/occt.py) rebuilds each solid,
   checks its volume against the source, applies the operation and checks
   validity and shell closure. It measures the solid before creating the
   triangles for display. Foreign shapes stay inside that call. Replay
   runs the full recipe and checks the previous volumes of unchanged
   steps to a relative tolerance of `1e-8`, even for an empty final result.
   Each step also checks what its inputs can produce. A union must contain
   at least the larger input volume. An intersection cannot exceed the
   smaller one. A cut can remove at most the cutter's volume. These limits
   catch impossible results. The probe in the example above checks placement.
4. [Boundary checks](../../src/atrium/fleck/geometry/boundary.rs) reject
   invalid triangles, edges without exactly two opposite uses and vertices
   with disconnected groups of faces. The mesh must agree with the measured
   bounds and signed volume. Trellis limits output to 200,000 triangles
   and 600,000 vertices.

For planar inputs the bounds tolerance is `1e-8` model units and the relative
volume tolerance is `1e-8`. When either input contains a circle, the display
mesh may deviate by 0.02% of the largest extent in its bounds and 0.5% in
volume. These are checks on the display approximation. `ModelVolume()`
reports the kernel measurement, `ModelUnits()` the length unit and
`ModelVertex(i)` a double-precision world point.

## Local comparison on 25 December 2026

The [comparison test](../../src/parvis/python/_tests.rs) exercised all three
operations on coincident, overlapping, touching and separated cubes. Both
solvers agreed on [all 12 cases](../plans/solid-modeling-and-diagnosis.md#orthogonal-solid-results-on-25-december-2026),
including emptiness, bounds and volume. Additional Open CASCADE checks used
the following independent expectations.

| Fixture | Expected volume in cubic model units |
| --- | ---: |
| Cube intersected with a rotated square prism | 7,000 |
| Cube minus that prism | 1,000 |
| Cube united with that prism | 10,000 |
| Cube minus a tilted 4 × 4 × 4 cavity | 7,936 |
| Plate minus a cylindrical tool | 18,295.221 rounded |

In three unoptimized Windows runs before recipe support, initializing the adapter took
0.57 to 1.70 seconds. Each run averaged ten warm intersections of overlapping
cubes, reusing the Rust kernel instances. Run averages ranged from 17 to
26 microseconds for the native solver and 7.5 to 12.7 milliseconds for
Open CASCADE. Timings include validation and asset construction.
Machine load and Python startup affect the results. The OCP
wheel download was about 46 MB and the isolated installation used about
152 MB of disk space.

With recipes enabled, a subsequent unoptimized run of the same cube test
averaged 31 microseconds for the native solver and 15.6 milliseconds for
Open CASCADE. The full test suite was running at the same time. A controlled
comparison would be needed to isolate the cost of retaining the inputs.

Keep this backend opt-in. Execution is synchronous and the output caps do
not bound memory inside Open CASCADE. The adapter has no
persistent mapping from returned triangles to source faces. Production use
still needs cancellation during kernel work, peak memory measurements,
reference tracking and a distribution review.
