"""Private Open CASCADE adapter for Trellis. Only numeric geometry crosses the boundary."""

from math import isfinite

from OCP.BRep import BRep_Tool
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common, BRepAlgoAPI_Cut, BRepAlgoAPI_Fuse
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepBuilderAPI import (
    BRepBuilderAPI_MakeEdge, BRepBuilderAPI_MakeFace,
    BRepBuilderAPI_MakePolygon, BRepBuilderAPI_MakeWire,
)
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.BRepPrimAPI import BRepPrimAPI_MakePrism
from OCP.Bnd import Bnd_Box
from OCP.GProp import GProp_GProps
from OCP.TopAbs import TopAbs_FACE, TopAbs_REVERSED, TopAbs_SHELL, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.TopLoc import TopLoc_Location
from OCP.TopoDS import TopoDS
from OCP.gp import gp_Ax2, gp_Circ, gp_Dir, gp_Pnt, gp_Vec


def parts(shape, kind):
    cursor = TopExp_Explorer(shape, kind)
    while cursor.More():
        yield cursor.Current()
        cursor.Next()


def combine(tool, left, right):
    operation = tool(left, right)
    if not operation.IsDone():
        raise ValueError("Open CASCADE could not complete the Boolean")
    return operation.Shape()


def prism(vector, ring):
    radius, points = ring
    if radius:
        axis = gp_Ax2(gp_Pnt(*points[0]), gp_Dir(*vector))
        edge = BRepBuilderAPI_MakeEdge(gp_Circ(axis, radius)).Edge()
        wire = BRepBuilderAPI_MakeWire(edge).Wire()
    else:
        polygon = BRepBuilderAPI_MakePolygon()
        cursor = iter(points)
        while (point := next(cursor, None)) is not None:
            polygon.Add(gp_Pnt(*point))
        polygon.Close()
        wire = polygon.Wire()
    face = BRepBuilderAPI_MakeFace(wire, True).Face()
    return BRepPrimAPI_MakePrism(face, gp_Vec(*vector)).Shape()


def volume(shape):
    if shape.IsNull() or not BRepCheck_Analyzer(shape).IsValid():
        raise ValueError("Open CASCADE reported an invalid shape")
    if not all(map(BRep_Tool.IsClosed_s, parts(shape, TopAbs_SHELL))):
        raise ValueError("Open CASCADE reported an open shell")
    properties = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, properties, True)
    measured = properties.Mass()
    if not isfinite(measured):
        raise ValueError("Open CASCADE reported a nonfinite volume")
    return measured


def operand(spec):
    vector, groups, expected = spec
    result = None
    contours = iter(groups)
    while (group := next(contours, None)) is not None:
        outer, holes = group
        body = prism(vector, outer)
        cuts = iter(holes)
        while (hole := next(cuts, None)) is not None:
            body = combine(BRepAlgoAPI_Cut, body, prism(vector, hole))
        result = body if result is None else combine(BRepAlgoAPI_Fuse, result, body)
    measured = volume(result)
    if abs(measured - expected) > 1e-8 * expected:
        raise ValueError("Rebuilt volume disagrees with the source extrusion")
    return result, measured


def evaluate(steps):
    tools = {"union": BRepAlgoAPI_Fuse, "intersection": BRepAlgoAPI_Common,
             "difference": BRepAlgoAPI_Cut}
    shapes, volumes = [], []
    cursor = iter(steps)
    while (step := next(cursor, None)) is not None:
        index = len(volumes)
        try:
            if step[0] == "extrude":
                shape, measured = operand(step[1])
            else:
                operation, left, right = step
                shape = combine(tools[operation], shapes[left], shapes[right])
                # Each branch has exactly one consumer in the flattened recipe.
                shapes[left] = shapes[right] = None
                measured = volume(shape)
                if next(parts(shape, TopAbs_SOLID), None) is None:
                    if index + 1 != len(steps):
                        raise ValueError("No material remains for the next operation")
                    volumes.append(0.0)
                    return volumes, None
            shapes.append(shape)
            volumes.append(measured)
        except Exception as error:
            raise ValueError(f"step {index} ({step[0]}) failed ({error})") from error
    return volumes, tessellate(shapes[-1])


def tessellate(shape):
    bounds = Bnd_Box()
    BRepBndLib.AddOptimal_s(shape, bounds, False, False)
    x, y, z, xx, yy, zz = bounds.Get()
    deviation = max(xx - x, yy - y, zz - z) * 1e-4
    mesher = BRepMesh_IncrementalMesh(shape, deviation, False, 0.08, False)
    if not mesher.IsDone():
        raise ValueError("Open CASCADE tessellation failed")

    # Adjacent faces have separate node tables. Weld coincident seam nodes in world space.
    vertices, faces, ids = [], [], {}
    surfaces = parts(shape, TopAbs_FACE)
    while (raw := next(surfaces, None)) is not None:
        face = TopoDS.Face_s(raw)
        location = TopLoc_Location()
        mesh = BRep_Tool.Triangulation_s(face, location)
        if mesh is None or mesh.NbTriangles() == 0:
            raise ValueError("A face has no tessellation")
        if len(faces) + mesh.NbTriangles() > 200_000:
            raise ValueError("Boolean preview exceeds 200,000 triangles")
        transform = location.Transformation()
        index = [None]
        # OCCT numbers both tables from one.
        nodes = mesh.NbNodes()
        if nodes > 600_000:
            raise ValueError("Boolean face exceeds 600,000 nodes")
        while len(index) <= nodes:
            point = mesh.Node(len(index)).Transformed(transform).Coord()
            key = tuple(map(lambda value: round(value, 9), point))
            if key not in ids:
                ids[key] = len(vertices)
                vertices.append(point)
            index.append(ids[key])
        i, count = 1, mesh.NbTriangles()
        while i <= count:
            a, b, c = mesh.Triangle(i).Get()
            i += 1
            if face.Orientation() == TopAbs_REVERSED:
                b, c = c, b
            faces.append((index[a], index[b], index[c]))
    return ((x, y, z), (xx, yy, zz)), vertices, faces
