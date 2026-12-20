// e57.rs -----------------------------------------------------------------------------------------
//! Streaming reader for ASTM E57 1.0 point clouds, supporting single-scan and multi-scan files,
//! optional poses/metadata, single/double floats, integers, and scaled integers.

use crate::fleck::{ BBox3f, Dir3f, GeometryAsset, GeometryVertex, Pt3f, ptio::RGB };
use crate::fresco::TensorShape;
use crate::heist::ScopedExecutor;
use crate::rube::OrderedHandoffQueue;
use crate::silo::{ Arr, Buff, IArrMut, MutArr, Stash, USeg };
use glam::{ DQuat, DVec3 };
use roxmltree::{ Document, Node };
use std::fs::File;
use std::io::{ BufReader, Read, Seek, SeekFrom };
use std::path::Path;
use std::sync::atomic::{ AtomicBool, Ordering };

// Streaming E57 point-cloud decoding, scan metadata, and bounded packet batches.

//-------------------------------------------------------------------------------------------------

const PAGE:         u64 = 1024;
const PAYLOAD:      u64 = PAGE - 4;
const BATCH_BYTES:  u32 = 8 * 1024 * 1024;
const MAX_FIELDS:   usize = 64;
const MAX_PACKETS:  u32 = 256;

/// Decoded point record containing coordinates and the available E57 point attributes.
#[derive( Clone, Copy, Default, Debug, PartialEq)]
pub struct E57Point
{
    pub Position:  Pt3f,
    pub Normal:    Dir3f,
    pub Intensity: f32,
    pub Color:     RGB,
}

/// Scan metadata record containing identity, point count, bounds, and attribute ranges.
#[derive( Clone, Debug, PartialEq)]
pub struct E57ScanInfo
{
    pub _Name:           String,
    pub _Guid:           String,
    pub _RecordCount:    u64,
    pub _Bounds:         Option< ( [f64; 3], [f64; 3])>,
    pub _IntensityRange: ( f32, f32),
    pub _ColorMax:       [f32; 3],
}

//-------------------------------------------------------------------------------------------------

/// File offsets include page checksums. Section lengths and packet lengths exclude them.
struct Pages
{
    _File:   BufReader< File>,
    _Data:   [u8; PAGE as usize],
    _Cursor: usize,
}

// Translate the physical offset into a logical stream offset
fn  Logical( offset: u64) -> Result< u64, String>
{
    if offset % PAGE >= PAYLOAD
    {
        return Err( "E57 offset points into a checksum".into());
    }
    return Ok( offset / PAGE * PAYLOAD + offset % PAGE);
}

impl Pages
{
    // Advance to the next item
    fn  Next( &mut self) -> Result< (), String>
    {
        self._File.read_exact( &mut self._Data).map_err( |e| e.to_string())?;
        let     (data, checksum) = self._Data.split_at( PAYLOAD as usize);
        if crc32c::crc32c( data).to_be_bytes() != checksum
        {
            return Err( "E57 page checksum mismatch".into());
        }
        self._Cursor = 0;
        return Ok( ());
    }

    // Move the input cursor to the requested offset
    fn  Seek( &mut self, offset: u64) -> Result< (), String>
    {
        Logical( offset)?;
        self._File.seek( SeekFrom::Start( offset - offset % PAGE)).map_err( |e| e.to_string())?;
        self.Next()?;
        self._Cursor = ( offset % PAGE) as usize;
        return Ok( ());
    }

    // Read from the input source
    fn  Read( &mut self, mut dest: &mut [u8]) -> Result< (), String>
    {
        while !dest.is_empty()
        {
            if self._Cursor == PAYLOAD as usize
            {
                self.Next()?;
            }
            let     n = dest.len().min( PAYLOAD as usize - self._Cursor);
            let     (head, tail) = dest.split_at_mut( n);
            head.copy_from_slice( &self._Data[self._Cursor..self._Cursor + n]);
            self._Cursor += n;
            dest = tail;
        }
        return Ok( ());
    }
}

//-------------------------------------------------------------------------------------------------

#[derive( Clone, Copy, PartialEq, Eq)]
enum FieldRole
{
    CartX,
    CartY,
    CartZ,
    NormX,
    NormY,
    NormZ,
    Intensity,
    Red,
    Green,
    Blue,
    Skip,
}

#[derive( Clone, Copy)]
enum FieldEncoding
{
    Float32,
    Float64,
    Integer
    {
        _Min:  i64,
        _Bits: u32,
    },
    ScaledInteger
    {
        _Min:    i64,
        _Bits:   u32,
        _Scale:  f64,
        _Offset: f64,
    },
}

impl FieldEncoding
{
    // Bits per record
    fn  BitsPerRecord( self) -> u32
    {
        return match self
        {
            Self::Float32 => 32,
            Self::Float64 => 64,
            Self::Integer { _Bits, .. } | Self::ScaledInteger { _Bits, .. } => _Bits,
        };
    }

    // Decode the next typed value
    fn  ReadValue( self, stream: &[u8], idx: u32) -> f64
    {
        return match self
        {
            Self::Float32 =>
            {
                let     off = ( idx as usize) * 4;
                f64::from( f32::from_le_bytes( [stream[off], stream[off + 1], stream[off + 2], stream[off + 3]]))
            }
            Self::Float64 =>
            {
                let     off = ( idx as usize) * 8;
                f64::from_le_bytes( [
                    stream[off], stream[off + 1], stream[off + 2], stream[off + 3],
                    stream[off + 4], stream[off + 5], stream[off + 6], stream[off + 7],
                ])
            }
            Self::Integer { _Min, _Bits } =>
            {
                let     raw = ReadPackedInt( stream, idx, _Bits, _Min);
                raw as f64
            }
            Self::ScaledInteger { _Min, _Bits, _Scale, _Offset } =>
            {
                let     raw = ReadPackedInt( stream, idx, _Bits, _Min);
                ( raw as f64) * _Scale + _Offset
            }
        };
    }
}

// Decode a packed integer
fn  ReadPackedInt( stream: &[u8], idx: u32, bits: u32, minVal: i64) -> i64
{
    if bits == 0
    {
        return minVal;
    }
    if bits == 8
    {
        return minVal.wrapping_add( i64::from( stream[idx as usize]));
    }
    if bits == 16
    {
        let     off = ( idx as usize) * 2;
        let     raw = u16::from_le_bytes( [stream[off], stream[off + 1]]);
        return minVal.wrapping_add( i64::from( raw));
    }
    if bits == 32 && minVal == 0
    {
        let     off = ( idx as usize) * 4;
        let     raw = u32::from_le_bytes( [stream[off], stream[off + 1], stream[off + 2], stream[off + 3]]);
        return i64::from( raw);
    }

    let     bitPos = ( idx as u64) * u64::from( bits);
    let     byteIdx = ( bitPos / 8) as usize;
    let     bitShift = ( bitPos % 8) as u32;
    let     mut acc = 0u128;
    let     neededBytes = ( ( bitShift + bits) as usize).div_ceil( 8);
    let     mut b = 0usize;
    while b < neededBytes && byteIdx + b < stream.len()
    {
        acc |= u128::from( stream[byteIdx + b]) << ( b * 8);
        b += 1;
    }
    let     mask = if bits >= 64 { u128::MAX >> ( 128 - bits) } else { ( 1u128 << bits) - 1 };
    let     unsigned = ( ( acc >> bitShift) & mask) as i128;
    return ( i128::from( minVal) + unsigned) as i64;
}

/// Decoder field layout used to interpret one E57 compressed-vector channel.
#[derive( Clone, Copy)]
struct FieldSpec
{
    _Role:     FieldRole,
    _Encoding: FieldEncoding,
}

/// Parsed scan state retaining its metadata and compressed-vector field descriptions.
struct Scan
{
    _Info:        E57ScanInfo,
    _Offset:      u64,
    _DataOffset:  u64,
    _SectionBytes: u64,
    _Rotation:    DQuat,
    _Translation: DVec3,
    _Fields:      Buff< FieldSpec>,
    _NavVisFast:  bool,
}

// Find the required named metadata child
fn  Child< 'a>( node: Node< 'a, 'a>, name: &str) -> Result< Node< 'a, 'a>, String>
{
    return node.children().find( |n| n.has_tag_name( name)).ok_or_else( || format!( "Missing E57 {name}"));
}

// Find an optional metadata child
fn  OptChild< 'a>( node: Node< 'a, 'a>, name: &str) -> Option< Node< 'a, 'a>>
{
    return node.children().find( |n| n.has_tag_name( name));
}

// Read an optional floating-point metadata component
fn  OptComponent64( node: Node, name: &str, defaultVal: f64) -> Result< f64, String>
{
    return match OptChild( node, name)
    {
        Some( c) =>
        {
            let     t = c.text().unwrap_or( "").trim();
            if t.is_empty() { Ok( defaultVal) } else { t.parse().map_err( |_| format!( "Invalid E57 {name}")) }
        }
        None => Ok( defaultVal),
    };
}

// Decode a three-component metadata vector
fn  Vector64( node: Node) -> Result< DVec3, String>
{
    return Ok( DVec3::new(
        OptComponent64( node, "x", 0.0)?,
        OptComponent64( node, "y", 0.0)?,
        OptComponent64( node, "z", 0.0)?,
    ));
}

// Compute the bit width required by the integer range
fn  BitsForRange( minVal: i64, maxVal: i64) -> Result< u32, String>
{
    if maxVal < minVal
    {
        return Err( "Invalid E57 integer field bounds".into());
    }
    let     span = ( i128::from( maxVal) - i128::from( minVal)) as u128;
    let     bits = if span == 0 { 0 } else { 128 - span.leading_zeros() };
    if bits > 64
    {
        return Err( "Unsupported E57 integer bit width > 64".into());
    }
    return Ok( bits);
}

// Parse field spec
fn  ParseFieldSpec( node: Node) -> Result< FieldSpec, String>
{
    let     role = match node.tag_name().name()
    {
        "cartesianX" => FieldRole::CartX,
        "cartesianY" => FieldRole::CartY,
        "cartesianZ" => FieldRole::CartZ,
        "normalX" => FieldRole::NormX,
        "normalY" => FieldRole::NormY,
        "normalZ" => FieldRole::NormZ,
        "intensity" => FieldRole::Intensity,
        "colorRed" => FieldRole::Red,
        "colorGreen" => FieldRole::Green,
        "colorBlue" => FieldRole::Blue,
        _ => FieldRole::Skip,
    };

    let     ty = node.attribute( "type").ok_or_else( || format!( "Missing E57 field type on {}", node.tag_name().name()))?;
    let     encoding = match ty
    {
        "Float" =>
        {
            match node.attribute( "precision")
            {
                Some( "single") => FieldEncoding::Float32,
                Some( "double") | None => FieldEncoding::Float64,
                Some( other) => return Err( format!( "Unsupported E57 float precision '{other}'")),
            }
        }
        "Integer" =>
        {
            let     minVal = node.attribute( "minimum").unwrap_or( "0").parse::< i64>()
                .map_err( |_| "Invalid E57 integer minimum")?;
            let     maxVal = node.attribute( "maximum").unwrap_or( "255").parse::< i64>()
                .map_err( |_| "Invalid E57 integer maximum")?;
            let     bits = BitsForRange( minVal, maxVal)?;
            FieldEncoding::Integer { _Min: minVal, _Bits: bits }
        }
        "ScaledInteger" =>
        {
            let     minVal = node.attribute( "minimum").unwrap_or( "0").parse::< i64>()
                .map_err( |_| "Invalid E57 scaled integer minimum")?;
            let     maxVal = node.attribute( "maximum").unwrap_or( "65535").parse::< i64>()
                .map_err( |_| "Invalid E57 scaled integer maximum")?;
            let     scale = node.attribute( "scale").unwrap_or( "1").parse::< f64>()
                .map_err( |_| "Invalid E57 scaled integer scale")?;
            let     offset = node.attribute( "offset").unwrap_or( "0").parse::< f64>()
                .map_err( |_| "Invalid E57 scaled integer offset")?;
            if !scale.is_finite() || !offset.is_finite()
            {
                return Err( "Non-finite E57 scale or offset".into());
            }
            let     bits = BitsForRange( minVal, maxVal)?;
            FieldEncoding::ScaledInteger { _Min: minVal, _Bits: bits, _Scale: scale, _Offset: offset }
        }
        other => return Err( format!( "Unsupported E57 field type '{other}'")),
    };

    return Ok( FieldSpec { _Role: role, _Encoding: encoding });
}

// Check the field descriptors against the supported NavVis fast decoding layout
fn  IsNavVisFastLayout( fields: Arr< '_, FieldSpec>) -> bool
{
    if fields.Size() != 10
    {
        return false;
    }
    let     expectedRoles = [
        FieldRole::CartX, FieldRole::CartY, FieldRole::CartZ,
        FieldRole::NormX, FieldRole::NormY, FieldRole::NormZ,
        FieldRole::Intensity, FieldRole::Red, FieldRole::Green, FieldRole::Blue,
    ];
    return USeg::FromLen( 10).Span( |i| {
        let     f = fields[i];
        f._Role == expectedRoles[i as usize] && match f._Encoding
        {
            FieldEncoding::Float32 => i < 7,
            FieldEncoding::Integer { _Min: 0, _Bits: 8 } => i >= 7,
            _ => false,
        }
    });
}

impl Scan
{
    // Parse all
    fn  ParseAll( xml: &str) -> Result< Buff< Self>, String>
    {
        let     doc = Document::parse( xml).map_err( |e| e.to_string())?;
        let     data = Child( doc.root_element(), "data3D")?;
        let     mut scans = Stash::< Self>::New();
        for scanNode in data.children().filter( Node::is_element)
        {
            if !scanNode.has_tag_name( "vectorChild")
            {
                continue;
            }
            scans.Push( Self::ParseOne( scanNode)?);
        }
        if scans.IsEmpty()
        {
            return Err( "Missing E57 vectorChild scan".into());
        }
        return Ok( scans.IntoBuff());
    }

    // Parse one
    fn  ParseOne( scan: Node) -> Result< Self, String>
    {
        let     points = Child( scan, "points")?;
        if points.attribute( "type") != Some( "CompressedVector")
            || Child( points, "codecs")?.children().any( |n| n.is_element())
        {
            return Err( "Unsupported E57 compressed vector or codec".into());
        }

        let     proto = Child( points, "prototype")?;
        let     mut fields = Stash::< FieldSpec>::New();
        let     mut hasX = false;
        let     mut hasY = false;
        let     mut hasZ = false;
        for node in proto.children().filter( Node::is_element)
        {
            if fields.Size() as usize >= MAX_FIELDS
            {
                return Err( "E57 prototype exceeds maximum supported field count".into());
            }
            let     spec = ParseFieldSpec( node)?;
            match spec._Role
            {
                FieldRole::CartX => hasX = true,
                FieldRole::CartY => hasY = true,
                FieldRole::CartZ => hasZ = true,
                _ => {}
            }
            fields.Push( spec);
        }
        if !hasX || !hasY || !hasZ
        {
            return Err( "E57 scan prototype must define cartesianX, cartesianY, and cartesianZ".into());
        }

        let     count = points.attribute( "recordCount").unwrap_or_default().parse::< u64>()
            .map_err( |_| "Invalid E57 count")?;
        let     offset = points.attribute( "fileOffset").unwrap_or_default().parse::< u64>()
            .map_err( |_| "Invalid E57 offset")?;

        let     ( rotation, translation) = if let Some( pose) = OptChild( scan, "pose")
        {
            let     q = if let Some( rot) = OptChild( pose, "rotation")
            {
                let     xyz = Vector64( rot)?;
                let     w = OptComponent64( rot, "w", 1.0)?;
                DQuat::from_xyzw( xyz.x, xyz.y, xyz.z, w)
            }
            else
            {
                DQuat::IDENTITY
            };
            let     shift = if let Some( tr) = OptChild( pose, "translation")
            {
                Vector64( tr)?
            }
            else
            {
                DVec3::ZERO
            };
            if !q.is_normalized() || !shift.is_finite()
            {
                return Err( "Invalid E57 pose".into());
            }
            ( q, shift)
        }
        else
        {
            ( DQuat::IDENTITY, DVec3::ZERO)
        };

        let     name = OptChild( scan, "name").and_then( |n| n.text()).unwrap_or( "").trim().to_string();
        let     guid = OptChild( scan, "guid").and_then( |n| n.text()).unwrap_or( "").trim().to_string();

        let     bounds = if let Some( cb) = OptChild( scan, "cartesianBounds")
        {
            let     minB = [
                OptComponent64( cb, "xMinimum", 0.0)?,
                OptComponent64( cb, "yMinimum", 0.0)?,
                OptComponent64( cb, "zMinimum", 0.0)?,
            ];
            let     maxB = [
                OptComponent64( cb, "xMaximum", 0.0)?,
                OptComponent64( cb, "yMaximum", 0.0)?,
                OptComponent64( cb, "zMaximum", 0.0)?,
            ];
            Some( ( minB, maxB))
        }
        else
        {
            None
        };

        let     intensityRange = if let Some( il) = OptChild( scan, "intensityLimits")
        {
            let     lo = OptComponent64( il, "intensityMinimum", 0.0)? as f32;
            let     hi = OptComponent64( il, "intensityMaximum", 255.0)? as f32;
            if hi > lo { ( lo, hi) } else { ( 0.0, 255.0) }
        }
        else
        {
            ( 0.0, 255.0)
        };

        let     colorMax = if let Some( cl) = OptChild( scan, "colorLimits")
        {
            let     rMax = OptComponent64( cl, "colorRedMaximum", 255.0)? as f32;
            let     gMax = OptComponent64( cl, "colorGreenMaximum", 255.0)? as f32;
            let     bMax = OptComponent64( cl, "colorBlueMaximum", 255.0)? as f32;
            [
                if rMax > 0.0 { rMax } else { 255.0 },
                if gMax > 0.0 { gMax } else { 255.0 },
                if bMax > 0.0 { bMax } else { 255.0 },
            ]
        }
        else
        {
            [255.0, 255.0, 255.0]
        };

        let     fieldsBuff = fields.IntoBuff();
        let     fast = IsNavVisFastLayout( fieldsBuff.Arr());

        return Ok( Self {
            _Info: E57ScanInfo {
                _Name:           name,
                _Guid:           guid,
                _RecordCount:    count,
                _Bounds:         bounds,
                _IntensityRange: intensityRange,
                _ColorMax:       colorMax,
            },
            _Offset:       offset,
            _DataOffset:   0,
            _SectionBytes: 0,
            _Rotation:     rotation,
            _Translation:  translation,
            _Fields:       fieldsBuff,
            _NavVisFast:   fast,
        });
    }
}

//-------------------------------------------------------------------------------------------------

/// Owns the E57 input and scan metadata used for streaming point decoding.
pub struct E57Reader
{
    _Pages:      Pages,
    _Scans:      Buff< Scan>,
    _TotalCount: u64,
}

// Decode the requested word
fn  Word( bytes: &[u8], offset: usize) -> u64
{
    return u64::from_le_bytes( [
        bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3],
        bytes[offset + 4], bytes[offset + 5], bytes[offset + 6], bytes[offset + 7],
    ]);
}

impl E57Reader
{
    // Open the requested input resource
    pub fn  Open( path: &Path) -> Result< Self, String>
    {
        let     file = File::open( path).map_err( |e| e.to_string())?;
        let     length = file.metadata().map_err( |e| e.to_string())?.len();
        let     mut pages = Pages {
            _File:   BufReader::with_capacity( 512 * 1024, file),
            _Data:   [0; PAGE as usize],
            _Cursor: 0,
        };
        pages.Next()?;
        let     header = &pages._Data;
        if &header[..8] != b"ASTM-E57" || Word( header, 8) != 1 || Word( header, 16) != length
            || Word( header, 40) != PAGE || !length.is_multiple_of( PAGE)
        {
            return Err( "Invalid or unsupported E57 1.0 header".into());
        }
        let     offset = Word( header, 24);
        let     size = Word( header, 32);
        if size > 16 * 1024 * 1024 || size > Logical( length)?.saturating_sub( Logical( offset)?)
        {
            return Err( "Invalid or oversized E57 metadata".into());
        }
        pages.Seek( offset)?;
        let     mut xml = Buff::FromDispenser( size as u32, |_| 0u8);
        pages.Read( xml.MutArr().AsMutSlice())?;
        let     mut scans = Scan::ParseAll( xml.Arr().TryStr().map_err( |e| e.to_string())?)?;

        let     logicalFileLen = Logical( length)?;
        let     mut totalCount = 0u64;
        let     mut s = 0u32;
        while s < scans.Size()
        {
            let     scanOffset = scans[s]._Offset;
            let     count = scans[s]._Info._RecordCount;
            pages.Seek( scanOffset)?;
            let     mut section = [0; 32];
            pages.Read( &mut section)?;
            let     start = Logical( scanOffset)?;
            let     bytes = Word( &section, 8);
            let     data = Word( &section, 16);
            if section[0] != 1 || start < 48 || Logical( data)? != start + 32
                || bytes > logicalFileLen.saturating_sub( start) || count == 0 || bytes < 32
            {
                return Err( "Invalid E57 compressed vector section or point count".into());
            }
            scans[s]._DataOffset = data;
            scans[s]._SectionBytes = bytes - 32;
            totalCount = totalCount.checked_add( count).ok_or( "E57 total point count overflow")?;
            s += 1;
        }

        return Ok( Self {
            _Pages:      pages,
            _Scans:      scans,
            _TotalCount: totalCount,
        });
    }

    pub fn  ScanCount( &self) -> u32 { return self._Scans.Size(); }

    pub fn  ScanInfo( &self, index: u32) -> Option< &E57ScanInfo>
    {
        return if index < self._Scans.Size() { Some( &self._Scans[index]._Info) } else { None };
    }

    pub fn  TotalCount( &self) -> u64 { return self._TotalCount; }

    pub fn  Count( &self) -> u32
    {
        return self._TotalCount.min( u64::from( u32::MAX)) as u32;
    }

    /// Compute a uniform stride >= 1 so streamed E57 clouds stay within `max_points`.
    pub fn  RecommendedLodStride( &self, max_points: u64) -> u64
    {
        return self._TotalCount.div_ceil( max_points.max( 1)).max( 1);
    }

    /// Streams all points of a single scan in file order, in world coordinates.
    pub fn  VisitScan(
        &mut self,
        scanIndex: u32,
        cancelled: &AtomicBool,
        mut visit: impl FnMut( USeg, Arr< '_, E57Point>),
    ) -> Result< (), String>
    {
        if scanIndex >= self._Scans.Size()
        {
            return Err( format!( "E57 scan index {} out of bounds", scanIndex));
        }
        return self.VisitScanInternal( scanIndex, 0, cancelled, &mut visit);
    }

    // Visit scan internal
    fn  VisitScanInternal(
        &mut self,
        scanIndex: u32,
        baseOffset: u32,
        cancelled:  &AtomicBool,
        visit:      &mut impl FnMut( USeg, Arr< '_, E57Point>),
    ) -> Result< (), String>
    {
        Check( cancelled)?;
        let     workers = Workers();
        let     scan = &self._Scans[scanIndex];
        self._Pages.Seek( scan._DataOffset)?;
        let     mut remaining = scan._SectionBytes;
        let     scanRecordCount = scan._Info._RecordCount;

        let     approxPtsPerBatch = 512 * 1024u32;
        let     cap = scanRecordCount.min( u64::from( approxPtsPerBatch)) as u32;
        let     mut output = Buff::FromDispenser( cap.max( 1), |_| E57Point::default());
        let     mut queue = OrderedHandoffQueue::New( Batch::New());
        let     mut batch = Batch::New();
        let     mut localBase = 0u64;

        batch.Read( &mut self._Pages, &mut remaining, scan, cancelled)?;
        loop
        {
            let     end = localBase.checked_add( u64::from( batch._Count)).ok_or( "E57 point count overflow")?;
            if end > scanRecordCount || ( end == scanRecordCount) != ( remaining == 0)
            {
                return Err( "E57 record count differs from packet data".into());
            }
            if batch._Count > output.Size()
            {
                output = Buff::FromDispenser( batch._Count, |_| E57Point::default());
            }
            let     sequence = batch._Sequence;
            queue.Accept( false, sequence, batch).map_err( |e| format!( "E57 handoff failed {e:?}"))?;
            let     mut next = queue.TakeRecycled().ok_or_else( || "E57 handoff buffer missing".to_string())?;
            let     active = queue.Active().ok_or_else( || "E57 active batch missing".to_string())?;
            next._Sequence = sequence + 1;
            std::thread::scope( |scope| -> Result< (), String> {
                let     read = scope.spawn( || next.Read( &mut self._Pages, &mut remaining, scan, cancelled));
                active.Decode( scan, &workers, output.MutArr().Slice( 0, active._Count))?;
                Check( cancelled)?;
                let     rangeBase = baseOffset.saturating_add( localBase as u32);
                visit( USeg::WithLen( rangeBase, active._Count), output.Arr().Slice( 0, active._Count));
                return read.join().map_err( |_| "E57 reader stopped")?;
            })?;
            queue.CompletePublish();
            if end == scanRecordCount
            {
                return Ok( ());
            }
            localBase = end;
            batch = next;
        }
    }

    /// Delivers all points across all scans in file order, in world coordinates.
    pub fn  Visit(
        mut self,
        cancelled: &AtomicBool,
        mut visit: impl FnMut( USeg, Arr< '_, E57Point>),
    ) -> Result< (), String>
    {
        let     mut globalBase = 0u32;
        let     mut s = 0u32;
        while s < self._Scans.Size()
        {
            let     scanCount = self._Scans[s]._Info._RecordCount;
            self.VisitScanInternal( s, globalBase, cancelled, &mut visit)?;
            globalBase = globalBase.saturating_add( scanCount.min( u64::from( u32::MAX)) as u32);
            s += 1;
        }
        return Ok( ());
    }

    /// Uniformly sample the ordered scan(s) for display. Pass u32::MAX to keep every vertex.
    pub fn  IntoGeometry( mut self, maxPoints: u32, cancelled: &AtomicBool) -> Result< GeometryAsset, String>
    {
        if maxPoints == 0
        {
            return Err( "E57 display needs a nonzero point limit".into());
        }
        let     step = self._TotalCount.div_ceil( u64::from( maxPoints)).max( 1) as u32;
        let     estVerts = self._TotalCount.div_ceil( u64::from( step)).min( u64::from( maxPoints)) as u32;
        let     mut vertices = Stash::WithCapacity( estVerts);
        let     mut bounds = BBox3f::Empty();

        let     mut globalBase = 0u32;
        let     mut s = 0u32;
        while s < self._Scans.Size()
        {
            let     ( intMin, intMax) = self._Scans[s]._Info._IntensityRange;
            let     intSpan = if intMax > intMin { intMax - intMin } else { 255.0 };
            let     scanCount = self._Scans[s]._Info._RecordCount;
            self.VisitScanInternal( s, globalBase, cancelled, &mut |range, points| {
                let     mut i = ( step - range.First() % step) % step;
                while i < points.Size()
                {
                    let     point = points[i];
                    bounds.Extend( point.Position);
                    let     RGB { _R: r, _G: g, _B: b } = point.Color;
                    let     color = [f32::from( r) / 255.0, f32::from( g) / 255.0, f32::from( b) / 255.0, 1.0];
                    let     normInt = ( ( point.Intensity - intMin) / intSpan).clamp( 0.0, 1.0);
                    vertices.Push( GeometryVertex::New( point.Position.Pos(), color).WithIntensity( normInt));
                    i = i.saturating_add( step);
                }
            })?;
            globalBase = globalBase.saturating_add( scanCount.min( u64::from( u32::MAX)) as u32);
            s += 1;
        }

        let     bounds = ( bounds.Min(), bounds.Max());
        let     ( center, scale) = GeometryAsset::Normalization( bounds)?;
        Workers().ForEachMut( vertices.MutArr(), |_, _, mut part| {
            part.TraverseMut( |v| {
                let     pos = GeometryAsset::Local( v.Position(), center, scale);
                *v = GeometryVertex::New( pos, v.Color()).WithIntensity( v.Intensity());
            });
        });
        return Ok( GeometryAsset::FromPointCloudData( vertices.IntoBuff(), bounds));
    }
}

// Check the current input and operation state
fn  Check( cancelled: &AtomicBool) -> Result< (), String>
{
    if cancelled.load( Ordering::Acquire)
    {
        return Err( "Loading cancelled.".into());
    }
    return Ok( ());
}

// Choose the decoding worker count
fn  Workers() -> ScopedExecutor
{
    let     count = std::thread::available_parallelism().map_or( 1, |n| n.get() as u32);
    return ScopedExecutor::New( count.min( 4));
}

//-------------------------------------------------------------------------------------------------

/// Compressed-vector packet boundaries and channel data used during E57 decoding.
struct Packet
{
    _Offset:        u32,
    _Count:         u32,
    _StreamOffsets: [u32; MAX_FIELDS],
    _StreamLengths: [u32; MAX_FIELDS],
}

/// Reusable E57 channel-decoding state for producing the next batch of points.
struct Batch
{
    _Sequence: u32,
    _Bytes:    Buff< u8>,
    _Packets:  Stash< Packet>,
    _Count:    u32,
}

impl Batch
{
    // Construct Batch
    fn  New() -> Self
    {
        return Self {
            _Sequence: 0,
            _Bytes:    Buff::FromDispenser( BATCH_BYTES, |_| 0),
            _Packets:  Stash::WithCapacity( MAX_PACKETS),
            _Count:    0,
        };
    }

    // Read from the input source
    fn  Read( &mut self, pages: &mut Pages, remaining: &mut u64, scan: &Scan, cancelled: &AtomicBool) -> Result< (), String>
    {
        self._Packets.Clear();
        self._Count = 0;
        let     mut offset = 0u32;
        let     numFields = scan._Fields.Size();
        let     headerSize = 6 + 2 * numFields;
        let     mut headerBuf = [0u8; 6 + 2 * MAX_FIELDS];

        while *remaining != 0 && BATCH_BYTES - offset >= 65536 && self._Packets.Size() < MAX_PACKETS
        {
            Check( cancelled)?;
            pages.Read( &mut headerBuf[..headerSize as usize])?;
            let     field = |i: usize| u32::from( u16::from_le_bytes( [headerBuf[i], headerBuf[i + 1]]));
            let     length = field( 2) + 1;
            let     streamCount = field( 4);
            if headerBuf[0] != 1 || streamCount != numFields
            {
                return Err( "Invalid or unsupported E57 data packet".into());
            }

            let     mut streamOffsets = [0u32; MAX_FIELDS];
            let     mut streamLengths = [0u32; MAX_FIELDS];
            let     mut totalPayload = 0u32;
            let     mut count = u32::MAX;

            let     mut k = 0u32;
            while k < numFields
            {
                let     sLen = field( 6 + 2 * k as usize);
                streamOffsets[k as usize] = offset + totalPayload;
                streamLengths[k as usize] = sLen;
                totalPayload = totalPayload.checked_add( sLen).ok_or( "E57 packet size overflow")?;

                let     bits = scan._Fields[k]._Encoding.BitsPerRecord();
                if let Some( perFieldCount) = ( sLen * 8).checked_div( bits)
                {
                    // Exact record count from the first non-zero-bit field (typically cartesianX)
                    if count == u32::MAX
                    {
                        count = perFieldCount;
                    }
                    let     expectedBytes = count.saturating_mul( bits).div_ceil( 8);
                    if sLen < expectedBytes || sLen > expectedBytes + u32::from( !scan._NavVisFast)
                    {
                        return Err( "Inconsistent E57 packet stream lengths".into());
                    }
                }
                k += 1;
            }

            if count == u32::MAX || count == 0 || length != ( headerSize + totalPayload).next_multiple_of( 4)
                || u64::from( length) > *remaining
            {
                return Err( "Invalid or unsupported E57 data packet length".into());
            }

            let     readLen = length - headerSize;
            pages.Read( self._Bytes.MutArr().Slice( offset, readLen).AsMutSlice())?;
            self._Packets.Push( Packet {
                _Offset:        offset,
                _Count:         count,
                _StreamOffsets: streamOffsets,
                _StreamLengths: streamLengths,
            });
            self._Count += count;
            offset += readLen;
            *remaining -= u64::from( length);
        }
        return Ok( ());
    }

    // Decode the encoded input
    fn  Decode( &self, scan: &Scan, workers: &ScopedExecutor, mut output: MutArr< '_, E57Point>) -> Result< (), String>
    {
        let     mut jobs = Stash::WithCapacity( self._Packets.Size());
        let     mut i = 0;
        while i < self._Packets.Size()
        {
            let     packet = &self._Packets[i];
            let     ( dest, rest) = output.SplitAt( packet._Count);
            jobs.Push( ( packet, dest));
            output = rest;
            i += 1;
        }
        let     invalid = AtomicBool::new( false);
        workers.ForEachMut( jobs.MutArr(), |_, _, mut part| {
            part.TraverseMut( |( packet, dest)| {
                let     ok = if scan._NavVisFast
                {
                    packet.DecodeNavVisFast( self._Bytes.Arr(), scan, dest)
                }
                else
                {
                    packet.DecodeGeneric( self._Bytes.Arr(), scan, dest)
                };
                if !ok
                {
                    invalid.store( true, Ordering::Relaxed);
                }
            });
        });
        if invalid.load( Ordering::Relaxed)
        {
            return Err( "Non-finite E57 point".into());
        }
        return Ok( ());
    }
}

impl Packet
{
    // Decode nav vis fast
    fn  DecodeNavVisFast( &self, bytes: Arr< '_, u8>, scan: &Scan, dest: &mut MutArr< '_, E57Point>) -> bool
    {
        // NavVis stores seven contiguous rows of floats, then three rows of RGB bytes.
        let     Ok( shape) = TensorShape::Matrix( 7, self._Count) else
        {
            return false;
        };
        let     stride = shape.Strides()[0];
        let     floatBytes = shape.TotalElements() * 4;
        let     data: &[u8] = bytes.Slice( self._Offset, floatBytes).into();
        let     words: &[[u8; 4]] = bytemuck::cast_slice( data);
        let     rgb = bytes.Slice( self._Offset + floatBytes, stride * 3);
        let     translateOnly = scan._Rotation == DQuat::IDENTITY;
        return dest.USeg().Span( |i| {
            let     value = |column: u32| f64::from( f32::from_le_bytes( words[( column * stride + i) as usize]));
            let     xyz = DVec3::new( value( 0), value( 1), value( 2));
            let     dir = DVec3::new( value( 3), value( 4), value( 5));
            let     (xyz, normal) = if translateOnly { (xyz, dir) } else { (scan._Rotation * xyz, scan._Rotation * dir) };
            let     pos = xyz + scan._Translation;
            let     intensity = value( 6) as f32;
            dest[i] = E57Point {
                Position:  [pos.x as f32, pos.y as f32, pos.z as f32].into(),
                Normal:    [normal.x as f32, normal.y as f32, normal.z as f32].into(),
                Intensity: intensity,
                Color:     RGB { _R: rgb[i], _G: rgb[stride + i], _B: rgb[2 * stride + i] },
            };
            pos.is_finite() && normal.is_finite() && intensity.is_finite()
        });
    }

    // Decode generic
    fn  DecodeGeneric( &self, bytes: Arr< '_, u8>, scan: &Scan, dest: &mut MutArr< '_, E57Point>) -> bool
    {
        let     fields = scan._Fields.Arr();
        let     numFields = fields.Size();
        let     colorMax = scan._Info._ColorMax;

        return dest.USeg().Span( |i| {
            let     mut x = 0.0f64;
            let     mut y = 0.0f64;
            let     mut z = 0.0f64;
            let     mut nx = 0.0f64;
            let     mut ny = 0.0f64;
            let     mut nz = 0.0f64;
            let     mut intensity = 0.0f32;
            let     mut r = 255u8;
            let     mut g = 255u8;
            let     mut b = 255u8;

            let     mut k = 0u32;
            while k < numFields
            {
                let     spec = fields[k];
                if spec._Role != FieldRole::Skip
                {
                    let     off = self._StreamOffsets[k as usize];
                    let     len = self._StreamLengths[k as usize];
                    let     slice: &[u8] = bytes.Slice( off, len).into();
                    let     val = spec._Encoding.ReadValue( slice, i);
                    match spec._Role
                    {
                        FieldRole::CartX => x = val,
                        FieldRole::CartY => y = val,
                        FieldRole::CartZ => z = val,
                        FieldRole::NormX => nx = val,
                        FieldRole::NormY => ny = val,
                        FieldRole::NormZ => nz = val,
                        FieldRole::Intensity => intensity = val as f32,
                        FieldRole::Red => r = ( ( val / f64::from( colorMax[0])) * 255.0).clamp( 0.0, 255.0).round() as u8,
                        FieldRole::Green => g = ( ( val / f64::from( colorMax[1])) * 255.0).clamp( 0.0, 255.0).round() as u8,
                        FieldRole::Blue => b = ( ( val / f64::from( colorMax[2])) * 255.0).clamp( 0.0, 255.0).round() as u8,
                        FieldRole::Skip => {}
                    }
                }
                k += 1;
            }

            let     pos = scan._Rotation * DVec3::new( x, y, z) + scan._Translation;
            let     normal = scan._Rotation * DVec3::new( nx, ny, nz);
            dest[i] = E57Point {
                Position:  [pos.x as f32, pos.y as f32, pos.z as f32].into(),
                Normal:    [normal.x as f32, normal.y as f32, normal.z as f32].into(),
                Intensity: intensity,
                Color:     RGB { _R: r, _G: g, _B: b },
            };
            pos.is_finite() && normal.is_finite() && intensity.is_finite()
        });
    }
}

//-------------------------------------------------------------------------------------------------
