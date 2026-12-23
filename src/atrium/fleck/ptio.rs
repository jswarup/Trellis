//-- ptio.rs -----------------------------------------------------------------------------------------------------------------------
use crate::{
    ShardTree,
    fleck::
    { BBox3f, Pt3f, PtsPointsDto },
    flux::instream::
    { FixedStream, IStream },
    shard::
    { Charset, IGrammar, Parser, Real },
    silo::
    { Arr, Buff, Stash, traits::IArr },
};
use std::fmt;
use std::io::BufRead;
use std::sync::atomic::{ AtomicBool, Ordering };

// PTS point-cloud records, text grammar, and import/export adapters.

//---------------------------------------------------------------------------------------------------------------------------------

/// Three-channel color record for a point-cloud sample.
#[derive( Clone, Copy, Debug, PartialEq)]
#[derive( Default)]
pub struct RGB
{
    pub _R: u8,
    pub _G: u8,
    pub _B: u8,
}

//---------------------------------------------------------------------------------------------------------------------------------
/// Represents a single point in a .pts point cloud with optional intensity and RGB color.
#[derive( Clone, Copy, Debug, PartialEq)]
#[derive( Default)]
pub struct PtsPoint
{
    pub _Pos: Pt3f,
    pub _Intensity: Option< f32>,
    pub _Color: Option< RGB>,
}

//---------------------------------------------------------------------------------------------------------------------------------

impl PtsPoint
{
    // Construct PtsPoint
    pub fn  New( x: f32, y: f32, z: f32) -> Self
    {
        Self {
            _Pos: Pt3f::New( x, y, z),
            _Intensity: None,
            _Color: None,
        }
    }

    // Construct with intensity
    pub fn  WithIntensity( x: f32, y: f32, z: f32, intensity: f32) -> Self
    {
        Self {
            _Pos: Pt3f::New( x, y, z),
            _Intensity: Some( intensity),
            _Color: None,
        }
    }

    // Construct with color
    pub fn  WithColor( x: f32, y: f32, z: f32, color: RGB) -> Self
    {
        Self {
            _Pos: Pt3f::New( x, y, z),
            _Intensity: None,
            _Color: Some( color),
        }
    }

    // Construct with intensity and color
    pub fn  WithIntensityAndColor( x: f32, y: f32, z: f32, intensity: f32, color: RGB) -> Self
    {
        Self {
            _Pos: Pt3f::New( x, y, z),
            _Intensity: Some( intensity),
            _Color: Some( color),
        }
    }
}

//---------------------------------------------------------------------------------------------------------------------------------
/// Represents an in-memory collection of point cloud points.
#[derive( Clone, PartialEq)]
pub struct PtsCloud
{
    pub _Points: Buff< PtsPoint>,
    pub _HeaderCount: u32,
}

//---------------------------------------------------------------------------------------------------------------------------------

impl Default for PtsCloud {
    // Construct the default PtsCloud
    fn  default() -> Self
    {
        Self::New()
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

impl PtsCloud
{
    // Construct PtsCloud
    pub fn  New() -> Self
    {
        Self {
            _Points: Buff::New(),
            _HeaderCount: u32::MAX,
        }
    }

    //-----------------------------------------------------------------------------------------------------------------------------

    // Construct with capacity
    pub fn  WithCapacity( capacity: u32) -> Self
    {
        Self {
            _Points: Buff::FromDispenser( capacity, |_| PtsPoint::default()),
            _HeaderCount: capacity,
        }
    }

    //-----------------------------------------------------------------------------------------------------------------------------

    // Append an item to the container
    pub fn  Push( &mut self, point: PtsPoint)
    {
        let     mut stash = Stash::WithCapacity( self._Points.Size() + 1);
        self._Points.Arr().Traverse( |pt| {
            stash.Push( *pt);
        });
        stash.Push( point);
        self._Points = stash.IntoBuff();
    }

    //-----------------------------------------------------------------------------------------------------------------------------

    pub fn  Count( &self) -> u32
    {
        self._Points.Size()
    }

    //-----------------------------------------------------------------------------------------------------------------------------

    pub fn  IsEmpty( &self) -> bool
    {
        self._Points.IsEmpty()
    }

    //-----------------------------------------------------------------------------------------------------------------------------

    pub fn  Points( &self) -> &Buff< PtsPoint>
    {
        &self._Points
    }

    //-----------------------------------------------------------------------------------------------------------------------------

    // Traverse point coordinates to calculate per-axis extrema
    pub fn  BoundingBox( &self) -> ( [f32; 3], [f32; 3])
    {
        if self._Points.IsEmpty() {
            return ( [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
        }
        let     arr = self._Points.Arr();
        let     mut bbox = BBox3f::Empty();
        arr.Traverse( |pt| {
            bbox.Extend( pt._Pos);
        });
        ( bbox.Min(), bbox.Max())
    }

    // Convert the calculated point-cloud bounds into a three-dimensional box
    pub fn  BBox( &self) -> BBox3f
    {
        let     ( bboxMin, bboxMax) = self.BoundingBox();
        BBox3f::New( Pt3f::from( bboxMin), Pt3f::from( bboxMax))
    }

    //-----------------------------------------------------------------------------------------------------------------------------

    // Convert to transfer record
    pub fn  ToDto( &self) -> PtsPointsDto
    {
        let     ( bboxMin, bboxMax) = self.BoundingBox();
        let     totalPoints = self._Points.Size();
        let     arr = self._Points.Arr();
        let     pointsBuff = Buff::FromDispenser( totalPoints, |i| {
            let     pt = arr[i];
            [pt._Pos._X, pt._Pos._Y, pt._Pos._Z]
        });
        PtsPointsDto {
            _Points: pointsBuff,
            _Count: totalPoints as usize,
            _BboxMin: bboxMin,
            _BboxMax: bboxMax,
        }
    }
}

//---------------------------------------------------------------------------------------------------------------------------------
/// Parse context that orchestrates point cloud accumulation into a PtsCloud target.
pub struct PtsParseCtx< 'a> {
    pub _Cloud: &'a mut PtsCloud,
}

//---------------------------------------------------------------------------------------------------------------------------------
/// Immutable Shard grammar that parses a .pts point cloud format.
pub struct PtsGrammar;
pub type PtsShard = PtsGrammar;

//---------------------------------------------------------------------------------------------------------------------------------

impl< 'a> IGrammar< PtsParseCtx< 'a>> for PtsGrammar
{
    // Match the grammar against the current input position
    fn  Match( &self, parser: &mut Parser, ctx: &mut PtsParseCtx< 'a>) -> bool
    {
        let     cloud = &mut *ctx._Cloud;
        let     estimatedCap = if cloud._HeaderCount != u32::MAX {
            cloud._HeaderCount
        } else {
            let     streamSz = parser.InStream().Size();
            ( streamSz / 32).max( 128)
        };
        let mut rows = PtsRows::New( estimatedCap);
        rows._HeaderCount = cloud._HeaderCount;
        let     matched = self.Match( parser, &mut rows);
        *cloud = rows.Finish();
        matched
    }
}

//-------------------------------------------------------------------------------------------------

/// Owns parsed points across batches. Only the first data row can supply a count.
struct PtsRows
{
    _Points:        Stash< PtsPoint>,
    _HeaderCount:   u32,
    _FirstLine:     bool,
}

impl PtsRows
{
    // Reserve from the input size without trusting a file's declared count
    fn  New( capacity: u32) -> Self
    {
        Self { _Points: Stash::WithCapacity( capacity), _HeaderCount: u32::MAX, _FirstLine: true }
    }

    // Transfer the completed cloud once, after all input has been accepted
    fn  Finish( self) -> PtsCloud
    {
        PtsCloud { _Points: self._Points.IntoBuff(), _HeaderCount: self._HeaderCount }
    }
}

//-------------------------------------------------------------------------------------------------

impl IGrammar< PtsRows> for PtsGrammar
{
    // Append complete rows using the same token rules for files and in-memory streams
    fn  Match( &self, parser: &mut Parser, rows: &mut PtsRows) -> bool
    {
        let     mut m = parser.CurrMark();
        let     commentGrammar = ShardTree!( ( "#" | "//" ) < *( Charset::EndLine().Negative()) < "\n");
        let     numGrammar = ShardTree!( Real);
        let     hspcGrammar = ShardTree!( +[ " \t," ] );
        let     nlGrammar = ShardTree!( ( ?'\r' < '\n' ) | '\r' );
        // Helper: skip whitespace, comments, and empty lines
        let     skippable = ShardTree!( *( commentGrammar | [" \r\n\t,"]));
        while m < parser.InStream().Size() {
            if let      Some( nextM) = parser.Parse( &skippable, m) {
                m = nextM;
            }
            if m >= parser.InStream().Size() {
                break;
            }
            // Parse tokens on this line
            let     mut lineNums: [f32; 8] = [0.0; 8];
            let     mut numCount = 0u32;
            while m < parser.InStream().Size() {
                let     currByte = parser.GetAt( m);
                if matches!( currByte, b'#' | b'/') && let Some( nextM) = parser.Parse( &commentGrammar, m) {
                    m = nextM;
                    break;
                }
                if currByte == b'\r' || currByte == b'\n' {
                    break;
                }
                let     tokenMark = m;
                if let      Some( nextM) = parser.Parse( &numGrammar, tokenMark) {
                    let     bytes = parser.InStream().BytesAt( tokenMark, nextM - tokenMark);
                    let     numStr = <&str>::from( bytes);
                    if let      Ok( val) = numStr.parse::< f32>()
                        && numCount < lineNums.len() as u32 {
                            lineNums[numCount as usize] = val;
                            numCount += 1;
                        }
                    m = nextM;
                } else {
                    // Unknown non-number token on line, skip byte
                    if let      Some( nextM) = parser.Incr( m) {
                        m = nextM;
                    } else {
                        break;
                    }
                }
                // Skip horizontal spaces after token
                if let      Some( nextM) = parser.Parse( &hspcGrammar, m) {
                    m = nextM;
                }
            }
            if rows._FirstLine && numCount == 1 {
                rows._HeaderCount = lineNums[0] as u32;
                rows._FirstLine = false;
            } else if numCount >= 3 {
                rows._FirstLine = false;
                let     pt = if numCount == 3 {
                    PtsPoint::New( lineNums[0], lineNums[1], lineNums[2])
                } else if numCount == 4 {
                    PtsPoint {
                        _Intensity: Some( lineNums[3]),
                        ..PtsPoint::New( lineNums[0], lineNums[1], lineNums[2])
                    }
                } else if numCount == 6 {
                    PtsPoint {
                        _Color: Some( RGB {
                            _R: lineNums[3] as u8,
                            _G: lineNums[4] as u8,
                            _B: lineNums[5] as u8,
                        }),
                        ..PtsPoint::New( lineNums[0], lineNums[1], lineNums[2])
                    }
                } else if numCount >= 7 {
                    PtsPoint {
                        _Intensity: Some( lineNums[3]),
                        _Color: Some( RGB {
                            _R: lineNums[4] as u8,
                            _G: lineNums[5] as u8,
                            _B: lineNums[6] as u8,
                        }),
                        ..PtsPoint::New( lineNums[0], lineNums[1], lineNums[2])
                    }
                } else {
                    PtsPoint::New( lineNums[0], lineNums[1], lineNums[2])
                };
                rows._Points.Push( pt);
            }
            // Advance past newline
            if let      Some( nextM) = parser.Parse( &nlGrammar, m) {
                m = nextM;
            }
        }
        parser.SetCurrMark( m);
        true
    }
}

//---------------------------------------------------------------------------------------------------------------------------------
/// Parse complete UTF-8 rows in batches. The temporary text buffer holds at most
/// the batch target plus one line, including a final line without a newline.
pub(crate) fn  ReadPts( reader: &mut impl BufRead, cancelled: &AtomicBool) -> Result< PtsCloud, String>
{
    const BATCH: usize = 64 * 1024;
    let mut text = String::with_capacity( BATCH);
    let mut rows = PtsRows::New( 128);
    loop {
        if cancelled.load( Ordering::Acquire) {
            return Err( "Loading cancelled.".into());
        }
        let     end = reader.read_line( &mut text).map_err( |error| error.to_string())? == 0;
        if !text.is_empty() && ( end || text.len() >= BATCH) {
            PtsGrammar.ParseStr( &text, &mut rows).map_err( |error| error.to_string())?;
            text.clear();
        }
        if end {
            break;
        }
    }
    drop( text);
    Ok( rows.Finish())
}

//-------------------------------------------------------------------------------------------------
/// Parses a .pts point cloud file from a string slice.
pub fn  ParsePts( input: &str) -> Result< PtsCloud, String>
{
    let     mut stream = FixedStream::from( input);
    ParsePtsStream( &mut stream)
}

//---------------------------------------------------------------------------------------------------------------------------------
/// Parses a .pts point cloud file from a raw byte slice.
pub fn  ParsePtsBytes( bytes: Arr< '_, u8>) -> Result<PtsCloud, String> {
    let     raw: &[u8] = bytes.into();
    let     s = std::str::from_utf8( raw).map_err( |e| e.to_string())?;
    ParsePts( s)
}

//---------------------------------------------------------------------------------------------------------------------------------
/// Parses a .pts point cloud file from an input stream.
pub fn  ParsePtsStream( stream: &mut dyn IStream) -> Result< PtsCloud, String>
{
    let     mut cloud = PtsCloud::New();
    let     mut ctx = PtsParseCtx { _Cloud: &mut cloud };
    PtsGrammar
        .ParseStream( stream, &mut ctx)
        .map( |_| cloud)
        .map_err( |e| e.to_string())
}

//---------------------------------------------------------------------------------------------------------------------------------

impl fmt::Debug for PtsCloud {
    // Format declared and actual point counts for debugging
    fn  fmt( &self, f: &mut fmt::Formatter< '_>) -> fmt::Result {
        f.debug_struct( "PtsCloud")
            .field( "count", &( self.Count() as usize))
            .field( "header_count", &self._HeaderCount)
            .finish()
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

impl fmt::Display for PtsCloud {
    // Format the point-cloud size
    fn  fmt( &self, f: &mut fmt::Formatter< '_>) -> fmt::Result {
        write!( f, "PtsCloud({} points)", self.Count())
    }
}

//---------------------------------------------------------------------------------------------------------------------------------
