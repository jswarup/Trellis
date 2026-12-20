// flux/file/metadata.rs -------------------------------------------------------------------------
//! Flux file read limits, error types, integrity metadata, format enum, and `FluxValue` AST.

use super::*;
use crate::flux::{FieldExp, FieldImp, FluxError, IFluxExportSource, IFluxImportSource};
use crate::silo::{Arr, Buff, Stash};
use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FluxReadLimits
{
    pub _MaxFileBytes:       u64,
    pub _MaxHeaderBytes:     u32,
    pub _MaxMetadataBytes:   u32,
    pub _MaxStringBytes:     u32,
    pub _MaxDepth:           u32,
    pub _MaxContainerItems:  u32,
    pub _MaxTotalValues:     u32,
    pub _MaxAllocationBytes: usize,
}

impl Default for FluxReadLimits
{
    // Construct the default FluxReadLimits
    fn default() -> Self
    {
        return Self {
            _MaxFileBytes:       64 * 1024 * 1024,
            _MaxHeaderBytes:     64 * 1024,
            _MaxMetadataBytes:   1024 * 1024,
            _MaxStringBytes:     16 * 1024 * 1024,
            _MaxDepth:           64,
            _MaxContainerItems:  1_000_000,
            _MaxTotalValues:     10_000_000,
            _MaxAllocationBytes: 512 * 1024 * 1024,
        };
    }
}

impl FluxReadLimits
{
    // Construct FluxReadLimits
    pub const fn New() -> Self
    {
        return Self {
            _MaxFileBytes:       64 * 1024 * 1024,
            _MaxHeaderBytes:     64 * 1024,
            _MaxMetadataBytes:   1024 * 1024,
            _MaxStringBytes:     16 * 1024 * 1024,
            _MaxDepth:           64,
            _MaxContainerItems:  1_000_000,
            _MaxTotalValues:     10_000_000,
            _MaxAllocationBytes: 512 * 1024 * 1024,
        };
    }

    // Require strict Flux decoding
    pub const fn Strict() -> Self
    {
        return Self {
            _MaxFileBytes:       16 * 1024 * 1024,
            _MaxHeaderBytes:     64,
            _MaxMetadataBytes:   512 * 1024,
            _MaxStringBytes:     1024 * 1024,
            _MaxDepth:           64,
            _MaxContainerItems:  100_000,
            _MaxTotalValues:     1_000_000,
            _MaxAllocationBytes: 64 * 1024 * 1024,
        };
    }

    // Construct with max file bytes
    pub const fn WithMaxFileBytes(mut self, bytes: u64) -> Self
    {
        self._MaxFileBytes = bytes;
        return self;
    }

    // Construct with max depth
    pub const fn WithMaxDepth(mut self, depth: u32) -> Self
    {
        self._MaxDepth = depth;
        return self;
    }

    // Construct with max total values
    pub const fn WithMaxTotalValues(mut self, count: u32) -> Self
    {
        self._MaxTotalValues = count;
        return self;
    }

    // Construct with max metadata bytes
    pub const fn WithMaxMetadataBytes(mut self, bytes: u32) -> Self
    {
        self._MaxMetadataBytes = bytes;
        return self;
    }
}

//-------------------------------------------------------------------------------------------------

/// Structured error conditions for Flux file encoding, decoding, and I/O.
#[derive(Clone, Debug, PartialEq)]
pub enum FluxFileError
{
    Io(String),
    Syntax
    {
        offset:  usize,
        message: String,
    },
    LimitExceeded
    {
        limit:  &'static str,
        actual: u64,
        max:    u64,
        offset: usize,
    },
    ChecksumMismatch
    {
        region:   &'static str,
        expected: u32,
        actual:   u32,
    },
    UnsupportedVersion
    {
        major: u16,
        minor: u16,
    },
    UnsupportedFeatures(u32),
    InvalidMetadata(String),
    DuplicateKey
    {
        key:    String,
        offset: usize,
    },
    TypeMismatch
    {
        expected: &'static str,
        found:    &'static str,
        offset:   usize,
    },
    FormatMismatch(String),
    InvalidHeader(String),
    UnexpectedEof
    {
        offset: usize,
    },
    TrailingContent
    {
        offset: usize,
    },
}

impl fmt::Display for FluxFileError
{
    // Format file and codec errors with their byte offsets when available
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result
    {
        match self {
            Self::Io(msg) => write!(f, "Flux I/O error: {msg}"),
            Self::Syntax { offset, message } => {
                write!(f, "Flux syntax error at byte {offset}: {message}")
            }
            Self::LimitExceeded { limit, actual, max, offset } => {
                write!(f,
                       "Flux limit exceeded for {limit} at byte {offset}: {actual} > {max}")
            }
            Self::ChecksumMismatch { region, expected, actual } => {
                write!(f,
                       "Flux checksum mismatch for {region}: expected 0x{expected:08x}, got 0x{actual:08x}")
            }
            Self::UnsupportedVersion { major, minor } => {
                write!(f, "Unsupported Flux version: {major}.{minor}")
            }
            Self::UnsupportedFeatures(feat) => write!(f, "Unsupported Flux features: 0x{feat:08x}"),
            Self::InvalidMetadata(msg) => write!(f, "Invalid Flux metadata: {msg}"),
            Self::DuplicateKey { key, offset } => {
                write!(f, "Duplicate Flux key '{key}' at byte {offset}")
            }
            Self::TypeMismatch { expected, found, offset } => {
                write!(f,
                       "Flux type mismatch at byte {offset}: expected {expected}, found {found}")
            }
            Self::FormatMismatch(msg) => write!(f, "Flux format mismatch: {msg}"),
            Self::InvalidHeader(msg) => write!(f, "Invalid Flux header: {msg}"),
            Self::UnexpectedEof { offset } => {
                write!(f, "Unexpected EOF in Flux file at byte {offset}")
            }
            Self::TrailingContent { offset } => {
                write!(f, "Trailing content in Flux file at byte {offset}")
            }
        }
    }
}

impl std::error::Error for FluxFileError {}

impl From<FluxFileError> for String
{
    // Convert the source value into the destination representation
    fn from(err: FluxFileError) -> Self
    {
        return err.to_string();
    }
}

impl From<std::io::Error> for FluxFileError
{
    // Convert the source value into the destination representation
    fn from(err: std::io::Error) -> Self
    {
        return Self::Io(err.to_string());
    }
}

impl From<FluxError> for FluxFileError
{
    // Convert the source value into the destination representation
    fn from(err: FluxError) -> Self
    {
        return match err {
            FluxError::InvalidSyntax => {
                Self::Syntax { offset:  0,
                               message: "Invalid syntax".into(), }
            }
            FluxError::TypeMismatch => {
                Self::TypeMismatch { expected: "compatible type",
                                     found:    "incompatible type",
                                     offset:   0, }
            }
            FluxError::UnexpectedEof => Self::UnexpectedEof { offset: 0 },
            FluxError::Overflow => {
                Self::LimitExceeded { limit:  "numeric overflow",
                                      actual: 0,
                                      max:    0,
                                      offset: 0, }
            }
        };
    }
}

//-------------------------------------------------------------------------------------------------

/// Verification status of a Flux file's declared checksums.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FluxIntegrityStatus
{
    Verified,
    Unchecked,
    Corrupted,
}

//-------------------------------------------------------------------------------------------------

/// Standard document metadata stored in every Flux container.
#[derive(Clone, Debug, PartialEq)]
pub struct FluxFileMetadata
{
    pub _Schema:           String,
    pub _SchemaVersion:    u64,
    pub _DocumentId:       String,
    pub _DocumentRevision: u64,
    pub _CreatedUtc:       Option<String>,
    pub _ModifiedUtc:      Option<String>,
    pub _ProducerName:     String,
    pub _ProducerVersion:  String,
}

impl FluxFileMetadata
{
    pub fn Schema(&self) -> &str { return &self._Schema; }
    pub fn SchemaVersion(&self) -> u64 { return self._SchemaVersion; }
    pub fn DocumentId(&self) -> &str { return &self._DocumentId; }
    pub fn DocumentRevision(&self) -> u64 { return self._DocumentRevision; }
    pub fn CreatedUtc(&self) -> Option<&str> { return self._CreatedUtc.as_deref(); }
    pub fn ModifiedUtc(&self) -> Option<&str> { return self._ModifiedUtc.as_deref(); }
    pub fn ProducerName(&self) -> &str { return &self._ProducerName; }
    pub fn ProducerVersion(&self) -> &str { return &self._ProducerVersion; }

    // Extract the encoded value
    pub fn Extract(metadata: &FluxValue) -> Result<Self, FluxFileError>
    {
        let schema = metadata.Get("Schema")?.Text()?;
        if schema.is_empty() {
            return Err(FluxFileError::InvalidMetadata("Schema must not be empty".into()));
        }
        let schemaVersion = metadata.Get("SchemaVersion")?.UInt()?;
        if schemaVersion == 0 {
            return Err(FluxFileError::InvalidMetadata("SchemaVersion must be greater than zero"
                                                          .into()));
        }
        let docId = metadata.Get("DocumentId")?.Text()?;
        if docId.len() != 32
           || !docId.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
           || docId.bytes().all(|b| b == b'0')
        {
            return Err(FluxFileError::InvalidMetadata("DocumentId must be 32 non-zero lowercase hex digits".into()));
        }
        let docRev = metadata.Get("DocumentRevision")?.UInt()?;
        let createdUtc = match metadata.Get("CreatedUtc") {
            Ok(FluxValue::Null) => None,
            Ok(v) => {
                let s = v.Text()?;
                FluxFile::ValidateTime(v)?;
                Some(s.to_string())
            }
            Err(_) => return Err(FluxFileError::InvalidMetadata("Missing CreatedUtc".into())),
        };
        let modifiedUtc = match metadata.Get("ModifiedUtc") {
            Ok(FluxValue::Null) => None,
            Ok(v) => {
                let s = v.Text()?;
                FluxFile::ValidateTime(v)?;
                Some(s.to_string())
            }
            Err(_) => return Err(FluxFileError::InvalidMetadata("Missing ModifiedUtc".into())),
        };
        let producer = metadata.Get("Producer")?;
        let prodName = producer.Get("Name")?.Text()?;
        let prodVer = producer.Get("Version")?.Text()?;
        if prodName.is_empty() || prodVer.is_empty() {
            return Err(FluxFileError::InvalidMetadata("Producer Name and Version must not be empty".into()));
        }
        if let Ok(extension) = metadata.Get("Extensions")
           && !matches!(extension, FluxValue::Object(_))
        {
            return Err(FluxFileError::InvalidMetadata("Flux metadata Extensions must be an object"
                                                          .into()));
        }
        return Ok(Self { _Schema:           schema.to_string(),
                         _SchemaVersion:    schemaVersion,
                         _DocumentId:       docId.to_string(),
                         _DocumentRevision: docRev,
                         _CreatedUtc:       createdUtc,
                         _ModifiedUtc:      modifiedUtc,
                         _ProducerName:     prodName.to_string(),
                         _ProducerVersion:  prodVer.to_string(), });
    }
}

//-------------------------------------------------------------------------------------------------

/// Summary record describing an inspected Flux file without full deserialization.
#[derive(Clone, Debug, PartialEq)]
pub struct FluxFileInfo
{
    pub _Format:        FluxFileFormat,
    pub _Metadata:      FluxFileMetadata,
    pub _FileBytes:     u64,
    pub _MetadataBytes: u64,
    pub _PayloadBytes:  u64,
    pub _Integrity:     FluxIntegrityStatus,
}

impl FluxFileInfo
{
    pub fn Format(&self) -> FluxFileFormat { return self._Format; }
    pub fn Metadata(&self) -> &FluxFileMetadata { return &self._Metadata; }
    pub fn FileBytes(&self) -> u64 { return self._FileBytes; }
    pub fn MetadataBytes(&self) -> u64 { return self._MetadataBytes; }
    pub fn PayloadBytes(&self) -> u64 { return self._PayloadBytes; }
    pub fn Integrity(&self) -> FluxIntegrityStatus { return self._Integrity; }
}

//-------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FluxFileFormat
{
    Binary,
    Text,
}

impl FluxFileFormat
{
    // Construct from path
    pub fn FromPath(path: &Path) -> Result<Self, FluxFileError>
    {
        let extension = path.extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or("")
                            .to_ascii_lowercase();
        return match extension.as_str() {
            "flx" => Ok(Self::Binary),
            "tflx" => Ok(Self::Text),
            _ => {
                Err(FluxFileError::FormatMismatch("Choose a filename ending in .flx or .tflx"
                                                      .into()))
            }
        };
    }

    // Detect the encoded format
    pub fn Detect(bytes: Arr<'_, u8>) -> Result<Self, FluxFileError>
    {
        let raw: &[u8] = bytes.into();
        if raw.starts_with(MAGIC) {
            return Ok(Self::Binary);
        }
        if raw.starts_with(b"TFLX 1.0\r\n") || raw.starts_with(b"TFLX 1.0\n") {
            return Ok(Self::Text);
        }
        return Err(FluxFileError::FormatMismatch("Unrecognized file format: expected TRFLX binary magic or TFLX 1.0 text preamble".into()));
    }
}

//-------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum FluxValue
{
    Null,
    Bool(bool),
    U64(u64),
    F64(f64),
    String(String),
    Array(Buff<FluxValue>),
    Object(Buff<(String, FluxValue)>),
}

impl FluxValue
{
    // Record the current values
    pub fn Record(fields: Buff<(&str, Self)>) -> Self
    {
        return Self::Object(Buff::FromDispenser(fields.Size(), |i| {
                                (fields[i].0.to_string(), fields[i].1.clone())
                            }));
    }

    // Resolve the requested value
    pub fn Get(&self, key: &str) -> Result<&Self, FluxFileError>
    {
        if let Self::Object(fields) = self {
            let mut index = 0;
            while index < fields.Size() {
                if fields[index].0 == key {
                    return Ok(&fields[index].1);
                }
                index += 1;
            }
        }
        return Err(FluxFileError::Syntax { offset:  0,
                                           message: format!("Missing Flux field: {key}"), });
    }

    pub fn Text(&self) -> Result<&str, FluxFileError>
    {
        if let Self::String(value) = self {
            return Ok(value);
        }
        return Err(FluxFileError::TypeMismatch { expected: "String",
                                                 found:    "non-String",
                                                 offset:   0, });
    }

    pub fn UInt(&self) -> Result<u64, FluxFileError>
    {
        if let Self::U64(value) = self {
            return Ok(*value);
        }
        return Err(FluxFileError::TypeMismatch { expected: "U64",
                                                 found:    "non-U64",
                                                 offset:   0, });
    }

    // Create the real constant expression
    pub fn Real(&self) -> Result<f64, FluxFileError>
    {
        if let Self::F64(value) = self {
            return Ok(*value);
        }
        return Err(FluxFileError::TypeMismatch { expected: "F64",
                                                 found:    "non-F64",
                                                 offset:   0, });
    }

    pub fn Boolean(&self) -> Result<bool, FluxFileError>
    {
        if let Self::Bool(value) = self {
            return Ok(*value);
        }
        return Err(FluxFileError::TypeMismatch { expected: "Bool",
                                                 found:    "non-Bool",
                                                 offset:   0, });
    }

    pub fn Items(&self) -> Result<Arr<'_, Self>, FluxFileError>
    {
        if let Self::Array(values) = self {
            return Ok(values.Arr());
        }
        return Err(FluxFileError::TypeMismatch { expected: "Array",
                                                 found:    "non-Array",
                                                 offset:   0, });
    }

    // Construct from source
    pub fn FromSource(source: &dyn IFluxExportSource) -> Result<Self, FluxFileError>
    {
        return Self::FromSourceWithLimits(source, FluxReadLimits::default());
    }

    // Construct from source with limits
    pub fn FromSourceWithLimits(source: &dyn IFluxExportSource, limits: FluxReadLimits)
                                -> Result<Self, FluxFileError>
    {
        let mut field = FieldExp::Null;
        source.FetchFieldExp(&mut field);
        return Self::Collect(field, 0, &mut 0, limits);
    }

    // Collect the exported field descriptors
    fn Collect(field: FieldExp<'_>, depth: u32, count: &mut u32, limits: FluxReadLimits)
               -> Result<Self, FluxFileError>
    {
        Self::Budget(depth, count, limits)?;
        return Ok(match field {
            FieldExp::Null => Self::Null,
            FieldExp::Bool(v) => Self::Bool(v),
            FieldExp::U64(v) => Self::U64(v),
            FieldExp::F64(v) => Self::F64(v),
            FieldExp::Str(v) => {
                if v.len() as u64 > limits._MaxStringBytes as u64 {
                    return Err(FluxFileError::LimitExceeded { limit:  "string length",
                                                              actual: v.len() as u64,
                                                              max:    limits._MaxStringBytes as u64,
                                                              offset: 0, });
                }
                Self::String(v.to_string())
            }
            FieldExp::String(v) => {
                if v.len() as u64 > limits._MaxStringBytes as u64 {
                    return Err(FluxFileError::LimitExceeded { limit:  "string length",
                                                              actual: v.len() as u64,
                                                              max:    limits._MaxStringBytes as u64,
                                                              offset: 0, });
                }
                Self::String(v)
            }
            FieldExp::FluxSource(source) => {
                let mut next = FieldExp::Null;
                source.FetchFieldExp(&mut next);
                Self::Collect(next, depth + 1, count, limits)?
            }
            FieldExp::Arr(mut next) => {
                let mut values = Stash::New();
                let mut field = FieldExp::Null;
                let mut items = 0u32;
                while next(&mut field) {
                    items += 1;
                    if items > limits._MaxContainerItems {
                        return Err(FluxFileError::LimitExceeded { limit:  "container items",
                                                                  actual: items as u64,
                                                                  max:    limits._MaxContainerItems
                                                                          as u64,
                                                                  offset: 0, });
                    }
                    values.Push(Self::Collect(std::mem::replace(&mut field, FieldExp::Null),
                                              depth + 1,
                                              count,
                                              limits)?);
                }
                Self::Array(values.IntoBuff())
            }
            FieldExp::Obj(mut next) => {
                let mut fields = Stash::New();
                let mut keys = BTreeSet::new();
                let mut key = String::new();
                let mut field = FieldExp::Null;
                let mut items = 0u32;
                while next(&mut key, &mut field) {
                    items += 1;
                    if items > limits._MaxContainerItems {
                        return Err(FluxFileError::LimitExceeded { limit:  "container items",
                                                                  actual: items as u64,
                                                                  max:    limits._MaxContainerItems
                                                                          as u64,
                                                                  offset: 0, });
                    }
                    if !keys.insert(key.clone()) {
                        return Err(FluxFileError::DuplicateKey { key:    key.clone(),
                                                                 offset: 0, });
                    }
                    let value = Self::Collect(std::mem::replace(&mut field, FieldExp::Null),
                                              depth + 1,
                                              count,
                                              limits)?;
                    fields.Push((std::mem::take(&mut key), value));
                }
                Self::Object(fields.IntoBuff())
            }
        });
    }

    // Check the remaining codec resource budget
    pub(super) fn Budget(depth: u32, count: &mut u32, limits: FluxReadLimits) -> Result<(), FluxFileError>
    {
        *count += 1;
        if depth > limits._MaxDepth {
            return Err(FluxFileError::LimitExceeded { limit:  "nesting depth",
                                                      actual: depth as u64,
                                                      max:    limits._MaxDepth as u64,
                                                      offset: 0, });
        }
        if *count > limits._MaxTotalValues {
            return Err(FluxFileError::LimitExceeded { limit:  "total values",
                                                      actual: *count as u64,
                                                      max:    limits._MaxTotalValues as u64,
                                                      offset: 0, });
        }
        return Ok(());
    }

    // Apply import
    pub fn ApplyImport(&self, target: &mut dyn IFluxImportSource) -> Result<(), FluxFileError>
    {
        let mut field = FieldImp::Null;
        target.FetchFieldImp(&mut field);
        return self.FeedFieldImp(field);
    }

    // Resolve the import destination and deliver the matching typed field value
    pub fn FeedFieldImp(&self, mut field: FieldImp<'_>) -> Result<(), FluxFileError>
    {
        field.Resolve();
        match (self, field) {
            (Self::Null, FieldImp::Null) => return Ok(()),
            (Self::Bool(v), f) => return f.TryPostBool(*v).map_err(FluxFileError::from),
            (Self::U64(v), f) => return f.TryPostU64(*v).map_err(FluxFileError::from),
            (Self::F64(v), f) => return f.TryPostF64(*v).map_err(FluxFileError::from),
            (Self::String(s), f) => {
                return f.TryPostString(s.clone()).map_err(FluxFileError::from);
            }
            (Self::Array(values), FieldImp::Arr(mut importer)) => {
                let mut index = 0;
                while index < values.Size() {
                    let child = importer.Next().map_err(FluxFileError::from)?;
                    values[index].FeedFieldImp(child)?;
                    index += 1;
                }
                return Ok(());
            }
            (Self::Object(fields), FieldImp::Obj(mut importer)) => {
                let mut index = 0;
                while index < fields.Size() {
                    let (key, val) = &fields[index];
                    let child = importer.Field(key.as_str()).map_err(FluxFileError::from)?;
                    val.FeedFieldImp(child)?;
                    index += 1;
                }
                return importer.Commit().map_err(FluxFileError::from);
            }
            _ => {
                return Err(FluxFileError::TypeMismatch { expected: "compatible type",
                                                         found:    "incompatible type",
                                                         offset:   0, });
            }
        }
    }
}

impl IFluxExportSource for FluxValue
{
    // Expose fields to the Flux export sink
    fn FetchFieldExp<'a>(&'a self, field: &mut FieldExp<'a>)
    {
        *field = match self {
            Self::Null => FieldExp::Null,
            Self::Bool(v) => FieldExp::Bool(*v),
            Self::U64(v) => FieldExp::U64(*v),
            Self::F64(v) => FieldExp::F64(*v),
            Self::String(v) => FieldExp::Str(v),
            Self::Array(values) => {
                let mut index = 0;
                FieldExp::Arr(Box::new(move |item| {
                                  if index == values.Size() {
                                      return false;
                                  }
                                  *item = FieldExp::FluxSource(&values[index]);
                                  index += 1;
                                  return true;
                              }))
            }
            Self::Object(fields) => {
                let mut index = 0;
                FieldExp::Obj(Box::new(move |key, item| {
                                  if index == fields.Size() {
                                      return false;
                                  }
                                  *key = fields[index].0.clone();
                                  *item = FieldExp::FluxSource(&fields[index].1);
                                  index += 1;
                                  return true;
                              }))
            }
        };
    }
}

