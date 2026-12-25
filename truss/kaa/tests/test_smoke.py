# truss/kaa/tests/test_smoke.py -------------------------------------------------------------

"""Smoke tests for the installed `trellis` Python package."""

import os
import unittest


class TestTrellisPackage(unittest.TestCase):
    def test_import_and_version(self):
        import trellis

        self.assertTrue(hasattr(trellis, "__version__"))
        self.assertTrue(hasattr(trellis, "version"))
        self.assertEqual(trellis.version(), trellis.__version__)
        self.assertRegex(trellis.__version__, r"^\d+\.\d+\.\d+")

    def test_session_creation(self):
        import trellis

        session = trellis.Session()
        self.assertIn("Trellis Session", repr(session))
        self.assertEqual(session.version(), trellis.__version__)

    def test_fresco_example(self):
        import trellis

        uri = "example://Fresco/MathView"
        document = trellis.open(uri)
        self.assertIsInstance(document, trellis.Document)
        info = trellis.inspect(document, root="Matrix_A", coordinates=(1, 0))
        self.assertIsInstance(info, trellis.InspectionInfo)
        self.assertEqual(info.name, "Matrix_A")
        self.assertIn("Var(A[1,0])", info.selected_term)

    def test_solid_operations(self):
        import trellis

        sketch = trellis.SketchDocument()
        sketch.add_line(0, 0, 4, 0)
        sketch.add_line(4, 0, 4, 3)
        sketch.add_line(4, 3, 0, 3)
        sketch.add_line(0, 3, 0, 0)
        block = sketch.extrude(5)
        cut = block.boolean(sketch.extrude(2), "difference")
        self.assertIsInstance(cut, trellis.GeometryAsset)
        self.assertEqual(cut.model_units, "mm")
        self.assertAlmostEqual(cut.model_volume, 36)
        self.assertAlmostEqual(block.model_volume, 60)
        self.assertIsNone(cut.boolean(block, "difference"))
        with self.assertRaises(ValueError):
            block.boolean(block, "union", backend="unknown")

    @unittest.skipUnless(os.getenv("TRELLIS_OCCT_TEST") == "1", "needs the optional OCP package")
    def test_moving_a_bore_preserves_volume_and_changes_material(self):
        import trellis

        def cylinder(x, radius):
            sketch = trellis.SketchDocument()
            sketch.add_circle(x, 20, radius)
            return sketch.extrude(8)

        plate = trellis.SketchDocument()
        plate.add_line(0, 0, 60, 0)
        plate.add_line(60, 0, 60, 40)
        plate.add_line(60, 40, 0, 40)
        plate.add_line(0, 40, 0, 0)
        part = plate.extrude(8).boolean(cylinder(8, 6), "difference", backend="occt")
        second = cylinder(45, 4)
        pair = part.boolean(second, "difference", backend="occt")
        trial = pair.replace_boolean_source(1, cylinder(9, 6))

        self.assertEqual(pair.boolean_steps()[1]["center"][0], 8)
        self.assertEqual(trial.boolean_steps()[1]["center"][0], 9)
        self.assertEqual(trial.boolean_steps()[4]["inputs"], (2, 3))
        self.assertAlmostEqual(pair.model_volume, trial.model_volume)
        self.assertIsNone(trial.boolean(second, "intersection", backend="occt"))
        probe = cylinder(2.5, 0.25)
        self.assertIsNone(pair.boolean(probe, "intersection", backend="occt"))
        inside = trial.boolean(probe, "intersection", backend="occt")
        self.assertAlmostEqual(inside.model_volume, probe.model_volume)

    def test_parse_obj(self):
        import trellis

        session = trellis.Session()
        obj_data = (
            "v 0.0 0.0 0.0\n"
            "v 1.0 0.0 0.0\n"
            "v 0.0 1.0 0.0\n"
            "f 1 2 3\n"
        )
        asset = session.parse_obj(obj_data)
        self.assertIsNone(asset.model_units)
        self.assertIsNone(asset.model_volume)
        self.assertEqual(asset.vertex_count, 3)
        self.assertEqual(asset.face_count, 1)
        self.assertFalse(asset.is_point_cloud)

        positions = asset.vertex_positions()
        self.assertEqual(len(positions), 3)

        faces = asset.faces()
        self.assertEqual(len(faces), 1)
        self.assertEqual(faces[0], [0, 1, 2])

    def test_parse_pts(self):
        import trellis

        session = trellis.Session()
        pts_data = (
            "2\n"
            "1.0 2.0 3.0 200 255 0 0\n"
            "4.0 5.0 6.0 100 0 255 0\n"
        )
        asset = session.parse_pts(pts_data)
        self.assertEqual(asset.point_count, 2)
        self.assertTrue(asset.is_point_cloud)

        colors = asset.vertex_colors()
        self.assertEqual(len(colors), 2)

    def test_error_handling(self):
        import trellis

        session = trellis.Session()
        with self.assertRaises(FileNotFoundError):
            session.load_geometry("non_existent_file_xyz_123.obj")

        with self.assertRaises(ValueError):
            session.parse_obj("corrupted obj content")

    def test_fresco_tensor_numpy_and_solver(self):
        import numpy as np
        import trellis

        ctx = trellis.FrescoContext()
        src = np.array([[1.0, 2.0], [3.0, 4.0]], dtype=np.float64)
        a = ctx.tensor_from_numpy(src)
        src[0, 0] = 999.0  # Copy semantics: source mutation must not affect Tensor
        v = ctx.tensor_from_list([2], [10.0, 20.0])

        mv = a @ v
        self.assertEqual(mv.shape, (2,))
        arr = mv.to_numpy()
        self.assertTrue(np.allclose(arr, np.array([50.0, 110.0])))

        # Cross-context handle rejection
        other_ctx = trellis.FrescoContext()
        other_v = other_ctx.tensor_from_list([2], [1.0, 1.0])
        with self.assertRaises(ValueError):
            _ = a @ other_v

        # Least-squares Rosenbrock solve across backends
        r0 = ctx.parse("10 * (y - x^2)")
        r1 = ctx.parse("1 - x")
        for backend in ("symbolic", "forward_ad", "reverse_ad"):
            solver = ctx.prepare_least_squares([r0, r1], ["x", "y"], backend=backend)
            diag = solver.solve([-1.2, 1.0])
            self.assertTrue(diag.converged)
            self.assertEqual(diag.status, "ResidualSatisfied")
            self.assertTrue(np.allclose(diag.best_x_numpy(), np.array([1.0, 1.0]), atol=1e-8))

    def test_labyrinth_decoder_and_checkpoint(self):
        import tempfile, os, trellis

        corpus = trellis.ByteCorpus.default_fixture(32)
        model = trellis.DecoderModel.fixture_default(4, 0.2)
        run = model.alloc_init(3)
        rep = run.train_corpus(corpus, 8)
        self.assertEqual(rep.step, 8)

        inf = run.alloc_inference(16)
        inf.prefill_bytes("tre")
        gen = inf.generate(4, 16)
        self.assertGreater(gen.position, 4)

        raw = run.encode_checkpoint("smoke_v1")
        restored = trellis.DecoderRun.decode_checkpoint(raw, "smoke_v1")
        self.assertEqual(restored.params_list(), run.params_list())
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "smoke.tflx")
            run.save_checkpoint("smoke_v1", path)
            reloaded = trellis.DecoderInference.load(path, 16)
            reloaded.prefill_bytes("tre")
            reloaded.generate(4, 16)
            self.assertEqual(reloaded.tokens(), inf.tokens())


if __name__ == "__main__":
    unittest.main()

