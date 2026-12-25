# Comparing solid kernels

Suppose you want to drill a 12 mm hole through a plate. A **solid kernel**
calculates which material remains. The operation here is called a
**difference**. A **union** keeps material from either solid and an
**intersection** keeps only material shared by both.

## Choose the solver

| What you want to do | What to use |
| --- | --- |
| Combine boxes, including the result of an earlier native operation | The [native solver](fleck.md#42-combining-orthogonal-solids) is the default. It works with straight edges aligned to a shared set of axes. |
| Cut a round bore or combine extrusions on differently tilted planes | Choose the experimental Open CASCADE backend with `backend="occt"`. It needs the Python feature and a local copy of the OCP bindings. |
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
cargo test -p trellis --lib --no-default-features --features tests,python -- OcctKernelComparison --nocapture
```

The test switch requires the comparison to run. Without it, the test prints
a skip message and returns. Look for the startup time, mean intersection
times and a passing test. The install lives under `target` and a full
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

## How Trellis checks a result

1. [Fleck](../../src/atrium/fleck/sketch_csg.rs) defines `IBooleanKernel`.
   Rust callers pass two borrowed assets and a `CsgOp`. Success hands back
   an owned asset or an empty result. A failure returns a `CsgError`.
2. The [Rust adapter](../../src/parvis/python/occt.rs) reads the original
   extrusions in world coordinates, including each circle's centre and
   radius. It accepts at most 128 contours and 16,384 section points across
   both inputs. Sampled arcs and ellipses are unsupported.
3. The [Python adapter](../../src/parvis/python/occt.py) rebuilds each solid,
   checks its volume against the source, applies the operation and checks
   validity and shell closure. It measures the solid before creating the
   triangles for display. Foreign shapes stay inside that call.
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

Across three unoptimized Windows runs, initializing the adapter took
0.57 to 1.70 seconds. Each run averaged ten warm intersections of overlapping
cubes, reusing the Rust kernel instances. Run averages ranged from 17 to
26 microseconds for the native solver and 7.5 to 12.7 milliseconds for
Open CASCADE. Timings include validation and asset construction.
Machine load and Python startup affect the results. The OCP
wheel download was about 46 MB and the isolated installation used about
152 MB of disk space.

Keep this backend opt-in. Execution is synchronous and the output caps do
not bound memory inside Open CASCADE. The returned boundary has no editable
recipe, persistent face keys or support for further Boolean operations.
Production use still needs cancellation, peak memory measurements,
reference tracking and a distribution review.
