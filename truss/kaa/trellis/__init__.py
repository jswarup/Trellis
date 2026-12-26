"""Trellis algorithms and systems framework.

High-performance algorithms, geometry processing, and systems framework
providing unified Rust and Python APIs.
"""

from __future__ import annotations

from trellis._trellis import (
    ByteCorpus,
    CrankSlider,
    DecoderInference,
    DecoderModel,
    DecoderRun,
    DecoderStepReport,
    Document,
    FrescoContext,
    GenerationReport,
    GeometryAsset,
    GeometryService,
    InspectionInfo,
    Job,
    LeastSquaresDiagnostics,
    LeastSquaresSolver,
    Session,
    Settings,
    ShelfRun,
    SketchDocument,
    Tensor,
    decode_byte_tokens,
    encode_byte_tokens,
    inspect,
    load_geometry,
    open,
    run,
    run_road_network,
    series_coverage,
    trajectory_pair_distances,
    version,
)

__version__: str = version()

__all__: list[str] = [
    "ByteCorpus",
    "CrankSlider",
    "DecoderInference",
    "DecoderModel",
    "DecoderRun",
    "DecoderStepReport",
    "Document",
    "FrescoContext",
    "GenerationReport",
    "GeometryAsset",
    "GeometryService",
    "InspectionInfo",
    "Job",
    "LeastSquaresDiagnostics",
    "LeastSquaresSolver",
    "Session",
    "Settings",
    "ShelfRun",
    "SketchDocument",
    "Tensor",
    "decode_byte_tokens",
    "encode_byte_tokens",
    "inspect",
    "load_geometry",
    "open",
    "run",
    "run_road_network",
    "series_coverage",
    "trajectory_pair_distances",
    "version",
]
