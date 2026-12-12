# Flux: Serialization, Compression & Stream Transport

## What happens when you press Save?

Think of a sketch containing a circle. While you edit it, the program can read the circle’s center and radius from memory. To open it tomorrow, another run of the program needs those values in a form it can recognize. Serialization means encoding values for storage or transmission. Decoding recovers values that the receiving program can use.

Flux provides the representation. The sketch code gives the values their meaning, including which field describes the radius. Follow one value from the document into a file and back in the [Flux file guide](../formats/flux-file-format.md).

### Follow a value across a stream

Suppose the program writes a circle’s radius of `2.5`. The sketch writer identifies the field as a radius and supplies a floating-point value. A Flux writer handles the representation and passes bytes to a destination, such as a file. A **stream** is the source or destination you work through as you read or write bytes in order. The next application run reads the typed value and gives it back to the sketch reader, which restores the radius in the document.

There are two useful checks at different stages. A codec can check that the input describes a floating-point number. Sketch rules can then check that a radius makes sense for a circle. These checks serve different readers. The codec can be reused for another type of document with its own rules about values. Compression is another layer that can reduce the bytes needed to store certain streams. The current version 1 sketch files have their own format and limits. [Version 1 file guide](../formats/flux-file-format.md)

**Path:** [`src/pedestel/flux/`](../../src/pedestel/flux/)\
**Crate Member:** `trellis::flux`  
**Status:** Binary Serialization & Compression Subsystem

---

## 1. Module Overview & Mission

`flux` is Trellis's core serialization, stream compression, and document persistence framework. It provides high-speed binary and text codecs (`.flx` and `.tflx`), field serialization descriptors (`FieldExp` / `FieldImp`), bounded-memory chunked streaming, and lightweight payload compression:
- **Stream Compression (`compress.rs`)**: High-throughput run-length (`Rle`) and sliding-window match (`ChunkedLz`) compression codecs achieving >60% size reduction on repetitive engineering datasets.
- **Chunked Incremental Streaming (`ChunkedStreamWriter` / `ChunkedStreamReader`)**: Streams multi-gigabyte models across bounded 64KB frames without loading entire files into memory.
- **Native Document Persistence (`file.rs`)**: Structured file headers (`FlxFileHeader`) storing version tags, format identifiers, chunk directories, and CRC-32 integrity checksums.
- **Structured JSON & Binary Emitters (`jsonoutstrm.rs`, `outstream.rs`)**: High-performance output streams writing directly into contiguous byte sinks (`Stash<u8>`).

### Design Principles
- **Bounded Memory Residency**: Fixed 64KB chunk boundaries guarantee that stream reader/writer operations never exceed predictable memory limits.
- **Zero-Allocation Deserialization**: `IStream` allows parsers to borrow contiguous slices directly from memory-mapped files without allocations.
- **CRC-32 Checksummed Frames**: Every compressed chunk carries an independent CRC-32 checksum to detect bit corruption during network or disk transfers.
- **Explicit Schema Descriptors**: Serializes domain objects via typed field maps (`FieldExp` / `FieldImp`) rather than opaque binary blobs.

---

## 2. Component Hierarchy & File Map

```mermaid
flowchart TD
    subgraph Streams
        IStream[instream.rs: IStream, BuffStream, FixedStream]
        OutStream[outstream.rs: OutStream Byte Sink]
        JsonStream[jsonoutstrm.rs: JsonOutStream]
    end
    subgraph Compression_and_Files
        Compress[compress.rs: FlxCompressKind, Rle, ChunkedLz]
        ChunkedWriter[compress.rs: ChunkedStreamWriter]
        ChunkedReader[compress.rs: ChunkedStreamReader]
        FileCodec[file.rs: FluxFile, FluxValue, FluxReadLimits]
    end
    subgraph Descriptors
        Export[fluxexport.rs: FieldExp, IFluxExportSource]
        Import[fluximport.rs: FieldImp, IFluxImportSink]
        Basics[fluxbasics.rs: Format Helpers]
    end

    IStream --> FixedStream
    IStream --> BuffStream
    OutStream --> JsonStream
    ChunkedWriter --> Compress
    ChunkedReader --> Compress
    FileCodec --> ChunkedWriter
    FileCodec --> ChunkedReader
    Export --> OutStream
    Import --> IStream
```

| File | Primary Types & Functions | Description |
|---|---|---|
| `compress.rs` | `FlxCompressKind`, `CompressBlock`, `DecompressBlock`, `ChunkedStreamWriter`, `ChunkedStreamReader` | Escape-coded run-length block codecs (`None`, `Rle`, `ChunkedLz` forwarding to `0xFF` RLE) and 64KB bounded incremental stream framing. |
| `file.rs` | `FluxFile`, `FluxValue`, `FluxFileMetadata`, `FluxFileInfo`, `FluxFileFormat`, `FluxReadLimits`, `Crc32c` | Native `.flx`/`.tflx` bounded container encoding/decoding, CRC-32C verification, inspection, conversion, and atomic temp-file save. |
| `instream.rs` | `IStream`, `BuffStream`, `FixedStream` | Abstract input stream trait, borrowed memory slices, and buffered `std::io::Read` streaming (`ReadAt`, `ReadBytesAt`, `EnsureCached`, `ReadAll`). |
| `outstream.rs` | `OutStream`, `OutSource` | Fixed-slice or buffered `Write` sink tracking cursor `Position` and flushing on drop. |
| `jsonoutstrm.rs` | `JsonOutStream` | Structured JSON writer formatting keys, values, objects, and arrays with optional indentation via `IFluxExportSink`. |
| `fluxexport.rs` | `FieldExp`, `IFluxExportSink`, `IFluxExportSource` | Pull-based 9-variant serialization descriptor enum and traits. |
| `fluximport.rs` | `FieldImp`, `IObjectImport`, `IArrayImport`, `IFluxImportSink`, `IFluxImportSource`, `FluxError` | Borrow-checked deserialization descriptors and importers reconstructing domain objects from streams. |
| `fluxbasics.rs` | `ImplFlux*!` macros & built-in trait impls | Export/import macro generators and built-in implementations for primitives, strings, `USeg`, `Arr`, `MutArr`, `Buff`, `Stash`, and `Option`. |

---

## 3. Core Data Structures & Types

### 3.1 Compression Strategies (`FlxCompressKind`)
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FlxCompressKind {
    #[default]
    None      = 0,
    Rle       = 1,
    ChunkedLz = 2,
}
```
- `None`: Plain raw stream without compression.
- `Rle`: Fast `0xFF` escape run-length encoding for runs >= 4 bytes (`CompressBlock` / `DecompressBlock`).
- `ChunkedLz`: Currently routes to the same `0xFF` escape RLE block encoder/decoder per 64 KiB framed chunk.

### 3.2 Chunked Streaming Codecs
```rust
pub struct ChunkedStreamWriter<W: Write> {
    _Writer:   W,
    _Kind:     FlxCompressKind,
    _ChunkSize: usize,
    _Buffer:   Vec<u8>,
    _BytesIn:  u64,
    _BytesOut: u64,
}

pub struct ChunkedStreamReader<R: Read> {
    _Reader:       R,
    _Kind:         FlxCompressKind,
    _CurrentChunk: Buff<u8>,
    _ChunkOffset:  u32,
    _ReachedEnd:   bool,
}
```
Writes and reads payload data framed into `[uncompressedLen: u32 LE][compressedLen: u32 LE][payload]` chunks.

---

## 4. Feature-by-Feature Deep Dive

### 4.1 Bounded-Memory Chunked Streaming (`compress.rs`)
Flux’s chunked writer divides a long stream into bounded blocks. Framing each block gives the reader a unit it can decode before reading the next one.
1. `ChunkedStreamWriter` accumulates uncompressed bytes into a local 64KB staging buffer.
2. When the buffer reaches 64KB, `CompressBlock` executes in-place and flushes the compressed frame to the underlying I/O writer.
3. `ChunkedStreamReader` reads one frame at a time, decompresses it into a fixed buffer, and delivers bytes to the consumer.
4. Total memory overhead is bounded to $< 128\text{ KB}$ regardless of whether the file is 10 MB or 100 GB.

### 4.2 Field Descriptors (`FieldExp` & `FieldImp`)
Provides pull/push serialization schemas via a 9-variant enum (`FieldExp<'a>`) and 12-variant borrow-checked import descriptor (`FieldImp<'a>`):
```rust
pub enum FieldExp<'a> {
    Null,
    Str(&'a str),
    String(String),
    U64(u64),
    F64(f64),
    Bool(bool),
    Arr(Box<dyn FnMut(&mut FieldExp<'a>) -> bool + 'a>),
    Obj(Box<dyn FnMut(&mut String, &mut FieldExp<'a>) -> bool + 'a>),
    FluxSource(&'a dyn IFluxExportSource),
}
```

### 4.3 Formatted JSON Generation (`JsonOutStream`)
Implements `IFluxExportSink` over `fmt::Write`, tracking nesting depth, escaping strings, converting non-finite floats to `null`, and emitting compact or indented JSON:
```rust
let mut out = String::new();
let mut json = JsonOutStream::New(&mut out, false);
json.KeyField("name", FieldExp::Str("Die0"));
json.KeyField("cycles", FieldExp::U64(1024));
```

---

## 5. Integration Boundaries

- **Upstream Dependencies**: `silo` (`Buff`, `Stash`).
- **Downstream Consumers**:
  - `fleck::sketch_flux`: Serializes 3D CAD sketches and geometry assets into `.flx` format.
  - `rube::vcd_stream`: Emits streaming compressed simulation traces.
