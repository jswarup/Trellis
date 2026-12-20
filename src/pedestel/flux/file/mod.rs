// flux/file/mod.rs ------------------------------------------------------------------------------
//! Bounded native FLX/TFLX storage over the existing Flux export descriptors.

pub mod codec;
pub mod metadata;

pub use codec::{Crc32c, StreamEncodeBinary};
pub use metadata::{
    FluxFileError, FluxFileFormat, FluxFileInfo, FluxFileMetadata, FluxIntegrityStatus,
    FluxReadLimits, FluxValue,
};
use codec::{BinaryBytes, TextValue, ValueParser};

use crate::flux::{FieldImp, IFluxExportSource, IFluxImportSource};
use crate::silo::{Arr, Buff, Stash, USeg};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

const MAGIC: &[u8; 8] = b"TRFLX\r\n\x1a";
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);


pub struct FluxFile
{
    _Metadata:          FluxValue,
    _Payload:           FluxValue,
    _IntegrityVerified: bool,
}

impl FluxFile
{
    // Construct FluxFile
    pub fn New(schema: &str, version: u64, payload: FluxValue) -> Result<Self, FluxFileError>
    {
        let metadata = FluxValue::Record(crate::Buff![
            ("Schema", FluxValue::String(schema.into())),
            ("SchemaVersion", FluxValue::U64(version)),
            ("DocumentId", FluxValue::String(Self::NewId()?)),
            ("DocumentRevision", FluxValue::U64(0)),
            ("CreatedUtc", FluxValue::Null),
            ("ModifiedUtc", FluxValue::Null),
            (
                "Producer",
                FluxValue::Record(crate::Buff![
                    ("Name", FluxValue::String("Trellis".into())),
                    (
                        "Version",
                        FluxValue::String(env!("CARGO_PKG_VERSION").into())
                    ),
                ])
            ),
        ]);
        return Self::FromParts(metadata, payload);
    }

    // Construct from parts
    pub fn FromParts(metadata: FluxValue, payload: FluxValue) -> Result<Self, FluxFileError>
    {
        let _ = FluxFileMetadata::Extract(&metadata)?;
        return Ok(Self { _Metadata:          metadata,
                         _Payload:           payload,
                         _IntegrityVerified: false, });
    }

    // Validate time
    pub fn ValidateTime(value: &FluxValue) -> Result<(), FluxFileError>
    {
        if matches!(value, FluxValue::Null) {
            return Ok(());
        }
        let text = value.Text()?;
        let b = text.as_bytes();
        if b.len() != 30
           || b[4] != b'-'
           || b[7] != b'-'
           || b[10] != b'T'
           || b[13] != b':'
           || b[16] != b':'
           || b[19] != b'.'
           || b[29] != b'Z'
        {
            return Err(FluxFileError::InvalidMetadata("Invalid UTC Flux timestamp format"
                                                          .into()));
        }
        let number = |start, end| {
            text.get(start..end)
                .and_then(|s| s.parse::<u32>().ok())
                .ok_or_else(|| FluxFileError::InvalidMetadata("Invalid UTC digits".into()))
        };
        let year = number(0, 4)?;
        let month = number(5, 7)?;
        let day = number(8, 10)?;
        let leap =
            year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
        let days = match month {
            4 | 6 | 9 | 11 => 30,
            2 if leap => 29,
            2 => 28,
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            _ => 0,
        };
        if year == 0
           || day == 0
           || day > days
           || number(11, 13)? > 23
           || number(14, 16)? > 59
           || number(17, 19)? > 59
           || !b[20..29].iter().all(u8::is_ascii_digit)
        {
            return Err(FluxFileError::InvalidMetadata("Invalid UTC calendar value".into()));
        }
        return Ok(());
    }

    pub fn Metadata(&self) -> &FluxValue { return &self._Metadata; }
    pub fn Payload(&self) -> &FluxValue { return &self._Payload; }
    pub fn IntegrityVerified(&self) -> bool { return self._IntegrityVerified; }

    // Import payload
    pub fn ImportPayload(&self, target: &mut dyn IFluxImportSource)
                         -> Result<(), FluxFileError>
    {
        return self._Payload.ApplyImport(target);
    }

    // Decode stream
    pub fn DecodeStream(input: Arr<'_, u8>, target: &mut dyn IFluxImportSource)
                        -> Result<FluxFileInfo, FluxFileError>
    {
        return Self::DecodeStreamWithLimits(input, target, FluxReadLimits::default());
    }

    // Decode stream with limits
    pub fn DecodeStreamWithLimits(input: Arr<'_, u8>, target: &mut dyn IFluxImportSource,
                                  limits: FluxReadLimits)
                                  -> Result<FluxFileInfo, FluxFileError>
    {
        let bytes: &[u8] = input.into();
        let info = Self::InspectBytes(input, limits)?;
        if info.Format() == FluxFileFormat::Binary {
            let split = 64 + info.MetadataBytes() as usize;
            let payloadBytes = &bytes[split..split + info.PayloadBytes() as usize];
            let mut parser = ValueParser::New(payloadBytes, limits, split);
            let mut field = FieldImp::Null;
            target.FetchFieldImp(&mut field);
            parser.StreamImportBinary(field, 0)?;
            return Ok(info);
        }
        let file = Self::DecodeWithLimits(input, limits)?;
        file.ImportPayload(target)?;
        return Ok(info);
    }

    // Encode stream binary
    pub fn EncodeStreamBinary(schema: &str, version: u64, source: &dyn IFluxExportSource)
                              -> Result<Buff<u8>, FluxFileError>
    {
        return Self::EncodeStreamBinaryWithLimits(schema,
                                                  version,
                                                  source,
                                                  FluxReadLimits::default());
    }

    // Encode stream binary with limits
    pub fn EncodeStreamBinaryWithLimits(schema: &str, version: u64,
                                        source: &dyn IFluxExportSource,
                                        limits: FluxReadLimits)
                                        -> Result<Buff<u8>, FluxFileError>
    {
        let metadata = FluxValue::Record(crate::Buff![
            ("Schema", FluxValue::String(schema.into())),
            ("SchemaVersion", FluxValue::U64(version)),
            ("DocumentId", FluxValue::String(Self::NewId()?)),
            ("DocumentRevision", FluxValue::U64(0)),
            ("CreatedUtc", FluxValue::Null),
            ("ModifiedUtc", FluxValue::Null),
            (
                "Producer",
                FluxValue::Record(crate::Buff![
                    ("Name", FluxValue::String("Trellis".into())),
                    (
                        "Version",
                        FluxValue::String(env!("CARGO_PKG_VERSION").into())
                    ),
                ])
            ),
        ]);
        let metadataBytes = BinaryBytes(&metadata, limits)?;
        let mut payloadBytes = Stash::New();
        StreamEncodeBinary(source, &mut payloadBytes, limits)?;
        let mc = Crc32c(metadataBytes.Arr());
        let pc = Crc32c(payloadBytes.Arr());
        let length = 64 + metadataBytes.Size() + payloadBytes.Size();
        if length as u64 > limits._MaxFileBytes {
            return Err(FluxFileError::LimitExceeded { limit:  "file bytes",
                                                      actual: length as u64,
                                                      max:    limits._MaxFileBytes,
                                                      offset: length as usize, });
        }
        let mut header = [0u8; 64];
        header[..8].copy_from_slice(MAGIC);
        header[8..10].copy_from_slice(&1u16.to_le_bytes());
        header[12..16].copy_from_slice(&64u32.to_le_bytes());
        header[24..32].copy_from_slice(&u64::from(length).to_le_bytes());
        header[32..40].copy_from_slice(&u64::from(metadataBytes.Size()).to_le_bytes());
        header[40..48].copy_from_slice(&u64::from(payloadBytes.Size()).to_le_bytes());
        header[48..52].copy_from_slice(&mc.to_le_bytes());
        header[52..56].copy_from_slice(&pc.to_le_bytes());
        let hc = Crc32c(Arr::from(&header[..]));
        header[20..24].copy_from_slice(&hc.to_le_bytes());
        return Ok(Buff::FromDispenser(length, |i| {
            if i < 64 {
                return header[i as usize];
            }
            if i < 64 + metadataBytes.Size() {
                return metadataBytes[i - 64];
            }
            return payloadBytes[i - 64 - metadataBytes.Size()];
        }));
    }

    // Encode the supplied value
    pub fn Encode(&self, format: FluxFileFormat) -> Result<Buff<u8>, FluxFileError>
    {
        return self.EncodeWithLimits(format, FluxReadLimits::default());
    }

    // Encode with limits
    pub fn EncodeWithLimits(&self, format: FluxFileFormat, limits: FluxReadLimits)
                            -> Result<Buff<u8>, FluxFileError>
    {
        let metadata = BinaryBytes(&self._Metadata, limits)?;
        if metadata.Size() as u64 > limits._MaxMetadataBytes as u64 {
            return Err(FluxFileError::LimitExceeded { limit:  "metadata bytes",
                                                      actual: metadata.Size() as u64,
                                                      max:    limits._MaxMetadataBytes as u64,
                                                      offset: 64, });
        }
        let payload = BinaryBytes(&self._Payload, limits)?;
        let mc = Crc32c(metadata.Arr());
        let pc = Crc32c(payload.Arr());
        if format == FluxFileFormat::Text {
            let mut text = String::from("TFLX 1.0\nFeatures u64(0);\nMetadata ");
            TextValue(&self._Metadata, &mut text, 0, limits)?;
            if text.len() as u64 > limits._MaxMetadataBytes as u64 {
                return Err(FluxFileError::LimitExceeded { limit:  "text metadata bytes",
                                                          actual: text.len() as u64,
                                                          max:    limits._MaxMetadataBytes as u64,
                                                          offset: 0, });
            }
            text.push_str(";\nData ");
            TextValue(&self._Payload, &mut text, 0, limits)?;
            text.push_str(&format!(";\nIntegrity crc32c(0x{mc:08x}, 0x{pc:08x});\nEnd;\n"));
            if text.len() as u64 > limits._MaxFileBytes {
                return Err(FluxFileError::LimitExceeded { limit:  "file bytes",
                                                          actual: text.len() as u64,
                                                          max:    limits._MaxFileBytes,
                                                          offset: text.len(), });
            }
            return Ok(Buff::FromDispenser(text.len() as u32, |i| {
                text.as_bytes()[i as usize]
            }));
        }
        let length = 64 + metadata.Size() + payload.Size();
        if length as u64 > limits._MaxFileBytes {
            return Err(FluxFileError::LimitExceeded { limit:  "file bytes",
                                                      actual: length as u64,
                                                      max:    limits._MaxFileBytes,
                                                      offset: length as usize, });
        }
        let mut header = [0u8; 64];
        header[..8].copy_from_slice(MAGIC);
        header[8..10].copy_from_slice(&1u16.to_le_bytes());
        header[12..16].copy_from_slice(&64u32.to_le_bytes());
        header[24..32].copy_from_slice(&u64::from(length).to_le_bytes());
        header[32..40].copy_from_slice(&u64::from(metadata.Size()).to_le_bytes());
        header[40..48].copy_from_slice(&u64::from(payload.Size()).to_le_bytes());
        header[48..52].copy_from_slice(&mc.to_le_bytes());
        header[52..56].copy_from_slice(&pc.to_le_bytes());
        let hc = Crc32c(Arr::from(&header[..]));
        header[20..24].copy_from_slice(&hc.to_le_bytes());
        return Ok(Buff::FromDispenser(length, |i| {
            if i < 64 {
                return header[i as usize];
            }
            if i < 64 + metadata.Size() {
                return metadata[i - 64];
            }
            return payload[i - 64 - metadata.Size()];
        }));
    }

    // Decode the encoded input
    pub fn Decode(input: Arr<'_, u8>) -> Result<Self, FluxFileError>
    {
        return Self::DecodeWithLimits(input, FluxReadLimits::default());
    }

    // Decode with limits
    pub fn DecodeWithLimits(input: Arr<'_, u8>, limits: FluxReadLimits)
                            -> Result<Self, FluxFileError>
    {
        let bytes: &[u8] = input.into();
        if bytes.len() as u64 > limits._MaxFileBytes {
            return Err(FluxFileError::LimitExceeded { limit:  "file bytes",
                                                      actual: bytes.len() as u64,
                                                      max:    limits._MaxFileBytes,
                                                      offset: 0, });
        }
        if bytes.starts_with(MAGIC) {
            if bytes.len() < 64 {
                return Err(FluxFileError::UnexpectedEof { offset: bytes.len() });
            }
            let word = |offset: usize| {
                u32::from_le_bytes([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]])
            };
            let wide = |offset: usize| {
                u64::from_le_bytes([
                    bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3],
                    bytes[offset + 4], bytes[offset + 5], bytes[offset + 6], bytes[offset + 7],
                ])
            };
            let major = u16::from_le_bytes([bytes[8], bytes[9]]);
            let minor = u16::from_le_bytes([bytes[10], bytes[11]]);
            let headerLen = word(12);
            let features = word(16);
            if major != 1 || minor != 0 {
                return Err(FluxFileError::UnsupportedVersion { major,
                                                               minor, });
            }
            if features != 0 {
                return Err(FluxFileError::UnsupportedFeatures(features));
            }
            if headerLen != 64 || bytes[56..64] != [0; 8] {
                return Err(FluxFileError::InvalidHeader("Header length must be 64 and reserved bytes zero".into()));
            }
            let mut header = [0u8; 64];
            header.copy_from_slice(&bytes[..64]);
            header[20..24].fill(0);
            let expectedHc = word(20);
            let actualHc = Crc32c(Arr::from(&header[..]));
            if actualHc != expectedHc {
                return Err(FluxFileError::ChecksumMismatch { region:   "header",
                                                             expected: expectedHc,
                                                             actual:   actualHc, });
            }
            let ml = wide(32);
            let pl = wide(40);
            let fl = wide(24);
            if ml == 0
               || pl == 0
               || fl != bytes.len() as u64
               || ml.checked_add(pl).and_then(|n| n.checked_add(64)) != Some(bytes.len() as u64)
            {
                return Err(FluxFileError::InvalidHeader("Invalid region length or file size mismatch".into()));
            }
            if ml > limits._MaxMetadataBytes as u64 {
                return Err(FluxFileError::LimitExceeded { limit:  "metadata bytes",
                                                          actual: ml,
                                                          max:    limits._MaxMetadataBytes as u64,
                                                          offset: 64, });
            }
            let split = 64 + ml as usize;
            let expectedMc = word(48);
            let actualMc = Crc32c(Arr::from(&bytes[64..split]));
            if actualMc != expectedMc {
                return Err(FluxFileError::ChecksumMismatch { region:   "metadata",
                                                             expected: expectedMc,
                                                             actual:   actualMc, });
            }
            let expectedPc = word(52);
            let actualPc = Crc32c(Arr::from(&bytes[split..]));
            if actualPc != expectedPc {
                return Err(FluxFileError::ChecksumMismatch { region:   "payload",
                                                             expected: expectedPc,
                                                             actual:   actualPc, });
            }
            let mut metadataParser = ValueParser::New(&bytes[64..split], limits, 64);
            let metadata = metadataParser.BinaryRoot()?;
            let mut payloadParser = ValueParser::New(&bytes[split..], limits, split);
            payloadParser._Allocated = metadataParser._Allocated;
            let payload = payloadParser.BinaryRoot()?;
            let mut file = Self::FromParts(metadata, payload)?;
            file._IntegrityVerified = true;
            return Ok(file);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| FluxFileError::Syntax {
            offset:  0,
            message: "Flux text must be UTF-8".into(),
        })?;
        let body = text.strip_prefix("TFLX 1.0\r\n")
                       .or_else(|| text.strip_prefix("TFLX 1.0\n"))
                       .ok_or_else(|| {
                           FluxFileError::FormatMismatch("Unrecognized Flux text preamble".into())
                       })?;
        let mut parser = ValueParser::New(body.as_bytes(), limits, bytes.len() - body.len());
        parser.Token("Features")?;
        let features = parser.Value(0)?.UInt()?;
        if features != 0 {
            return Err(FluxFileError::UnsupportedFeatures(features as u32));
        }
        parser.Token(";")?;
        parser.Token("Metadata")?;
        let metadata = parser.Value(0)?;
        if parser._Pos > limits._MaxMetadataBytes as usize {
            return Err(FluxFileError::LimitExceeded { limit:  "metadata bytes",
                                                      actual: parser._Pos as u64,
                                                      max:    limits._MaxMetadataBytes as u64,
                                                      offset: parser.GlobalOffset(), });
        }
        parser.Token(";")?;
        parser.Token("Data")?;
        let payload = parser.Value(0)?;
        parser.Token(";")?;
        parser.Token("Integrity")?;
        parser.Space();
        let verified = !parser.Remaining().starts_with(b"none");
        if !verified {
            parser.Token("none")?;
        } else {
            parser.Token("crc32c")?;
            parser.Token("(")?;
            let mc = parser.Hex(8)? as u32;
            parser.Token(",")?;
            let pc = parser.Hex(8)? as u32;
            parser.Token(")")?;
            let actualMc = Crc32c(BinaryBytes(&metadata, limits)?.Arr());
            let actualPc = Crc32c(BinaryBytes(&payload, limits)?.Arr());
            if actualMc != mc {
                return Err(FluxFileError::ChecksumMismatch { region:   "metadata",
                                                             expected: mc,
                                                             actual:   actualMc, });
            }
            if actualPc != pc {
                return Err(FluxFileError::ChecksumMismatch { region:   "payload",
                                                             expected: pc,
                                                             actual:   actualPc, });
            }
        }
        parser.Token(";")?;
        parser.Token("End")?;
        parser.Token(";")?;
        parser.Space();
        if parser._Pos != parser._Bytes.len() {
            return Err(FluxFileError::TrailingContent { offset: parser.GlobalOffset(), });
        }
        let mut file = Self::FromParts(metadata, payload)?;
        file._IntegrityVerified = verified;
        return Ok(file);
    }

    // Inspect bytes
    pub fn InspectBytes(input: Arr<'_, u8>, limits: FluxReadLimits)
                        -> Result<FluxFileInfo, FluxFileError>
    {
        let bytes: &[u8] = input.into();
        if bytes.len() as u64 > limits._MaxFileBytes {
            return Err(FluxFileError::LimitExceeded { limit:  "file bytes",
                                                      actual: bytes.len() as u64,
                                                      max:    limits._MaxFileBytes,
                                                      offset: 0, });
        }
        if bytes.starts_with(MAGIC) {
            if bytes.len() < 64 {
                return Err(FluxFileError::UnexpectedEof { offset: bytes.len() });
            }
            let word = |offset: usize| {
                u32::from_le_bytes([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]])
            };
            let wide = |offset: usize| {
                u64::from_le_bytes([
                    bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3],
                    bytes[offset + 4], bytes[offset + 5], bytes[offset + 6], bytes[offset + 7],
                ])
            };
            let major = u16::from_le_bytes([bytes[8], bytes[9]]);
            let minor = u16::from_le_bytes([bytes[10], bytes[11]]);
            let headerLen = word(12);
            let features = word(16);
            if major != 1 || minor != 0 {
                return Err(FluxFileError::UnsupportedVersion { major,
                                                               minor, });
            }
            if features != 0 {
                return Err(FluxFileError::UnsupportedFeatures(features));
            }
            if headerLen != 64 || bytes[56..64] != [0; 8] {
                return Err(FluxFileError::InvalidHeader("Header length must be 64 and reserved bytes zero".into()));
            }
            let mut header = [0u8; 64];
            header.copy_from_slice(&bytes[..64]);
            header[20..24].fill(0);
            let expectedHc = word(20);
            let actualHc = Crc32c(Arr::from(&header[..]));
            if actualHc != expectedHc {
                return Err(FluxFileError::ChecksumMismatch { region:   "header",
                                                             expected: expectedHc,
                                                             actual:   actualHc, });
            }
            let ml = wide(32);
            let pl = wide(40);
            let fl = wide(24);
            if ml == 0
               || pl == 0
               || fl != bytes.len() as u64
               || ml.checked_add(pl).and_then(|n| n.checked_add(64)) != Some(bytes.len() as u64)
            {
                return Err(FluxFileError::InvalidHeader("Invalid region length or file size mismatch".into()));
            }
            if ml > limits._MaxMetadataBytes as u64 {
                return Err(FluxFileError::LimitExceeded { limit:  "metadata bytes",
                                                          actual: ml,
                                                          max:    limits._MaxMetadataBytes as u64,
                                                          offset: 64, });
            }
            let split = 64 + ml as usize;
            let expectedMc = word(48);
            let actualMc = Crc32c(Arr::from(&bytes[64..split]));
            if actualMc != expectedMc {
                return Err(FluxFileError::ChecksumMismatch { region:   "metadata",
                                                             expected: expectedMc,
                                                             actual:   actualMc, });
            }
            let expectedPc = word(52);
            let actualPc = Crc32c(Arr::from(&bytes[split..]));
            if actualPc != expectedPc {
                return Err(FluxFileError::ChecksumMismatch { region:   "payload",
                                                             expected: expectedPc,
                                                             actual:   actualPc, });
            }
            // Parse metadata only - avoid staging/allocating the payload AST
            let metadataVal = ValueParser::BinaryWithLimits(&bytes[64..split], limits, 64)?;
            let metadata = FluxFileMetadata::Extract(&metadataVal)?;
            return Ok(FluxFileInfo { _Format:        FluxFileFormat::Binary,
                                     _Metadata:      metadata,
                                     _FileBytes:     fl,
                                     _MetadataBytes: ml,
                                     _PayloadBytes:  pl,
                                     _Integrity:     FluxIntegrityStatus::Verified, });
        }
        let file = Self::DecodeWithLimits(input, limits)?;
        let metadata = FluxFileMetadata::Extract(file.Metadata())?;
        let integrity = if file.IntegrityVerified() {
            FluxIntegrityStatus::Verified
        } else {
            FluxIntegrityStatus::Unchecked
        };
        return Ok(FluxFileInfo { _Format:        FluxFileFormat::Text,
                                 _Metadata:      metadata,
                                 _FileBytes:     bytes.len() as u64,
                                 _MetadataBytes: 0,
                                 _PayloadBytes:  0,
                                 _Integrity:     integrity, });
    }

    // Build a read-only inspection result
    pub fn Inspect(path: &Path) -> Result<FluxFileInfo, FluxFileError>
    {
        return Self::InspectWithLimits(path, FluxReadLimits::default());
    }

    // Inspect with limits
    pub fn InspectWithLimits(path: &Path, limits: FluxReadLimits)
                             -> Result<FluxFileInfo, FluxFileError>
    {
        let mut file = std::fs::File::open(path)?;
        let size = file.metadata()?.len();
        if size > limits._MaxFileBytes {
            return Err(FluxFileError::LimitExceeded { limit:  "file bytes",
                                                      actual: size,
                                                      max:    limits._MaxFileBytes,
                                                      offset: 0, });
        }
        let mut data = Buff::FromDispenser(size as u32, |_| 0u8);
        file.read_exact(data.MutArr().into())?;
        return Self::InspectBytes(data.Arr(), limits);
    }

    // Verify the encoded file integrity
    pub fn Verify(path: &Path) -> Result<FluxFileInfo, FluxFileError>
    {
        return Self::VerifyWithLimits(path, FluxReadLimits::default());
    }

    // Verify with limits
    pub fn VerifyWithLimits(path: &Path, limits: FluxReadLimits)
                            -> Result<FluxFileInfo, FluxFileError>
    {
        let file = Self::ReadWithLimits(path, limits)?;
        let metadata = FluxFileMetadata::Extract(file.Metadata())?;
        let integrity = if file.IntegrityVerified() {
            FluxIntegrityStatus::Verified
        } else {
            FluxIntegrityStatus::Unchecked
        };
        let size = std::fs::metadata(path)?.len();
        return Ok(FluxFileInfo { _Format:        FluxFileFormat::FromPath(path)?,
                                 _Metadata:      metadata,
                                 _FileBytes:     size,
                                 _MetadataBytes: 0,
                                 _PayloadBytes:  0,
                                 _Integrity:     integrity, });
    }

    // Convert between binary and text Flux formats
    pub fn Convert(src: &Path, dst: &Path, dst_format: FluxFileFormat)
                   -> Result<(), FluxFileError>
    {
        let file = Self::Read(src)?;
        let bytes = file.Encode(dst_format)?;
        let name = dst.file_name()
                      .ok_or_else(|| FluxFileError::Io("Choose a destination file name".into()))?
                      .to_string_lossy();
        let nonce = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temp = dst.with_file_name(format!(".{name}.{}.{}.tmp", std::process::id(), nonce));
        let mut created = false;
        let result = (|| -> Result<(), FluxFileError> {
            let mut f = std::fs::OpenOptions::new().write(true)
                                                   .create_new(true)
                                                   .open(&temp)?;
            created = true;
            f.write_all(bytes.Arr().into())?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(&temp, dst)?;
            return Ok(());
        })();
        if result.is_err() && created {
            let _ = std::fs::remove_file(&temp);
        }
        return result;
    }

    // Read from the input source
    pub fn Read(path: &Path) -> Result<Self, FluxFileError>
    {
        return Self::ReadWithLimits(path, FluxReadLimits::default());
    }

    // Read with limits
    pub fn ReadWithLimits(path: &Path, limits: FluxReadLimits) -> Result<Self, FluxFileError>
    {
        let format = FluxFileFormat::FromPath(path)?;
        let mut file = std::fs::File::open(path)?;
        let size = file.metadata()?.len();
        if size > limits._MaxFileBytes {
            return Err(FluxFileError::LimitExceeded { limit:  "file bytes",
                                                      actual: size,
                                                      max:    limits._MaxFileBytes,
                                                      offset: 0, });
        }
        let mut data = Buff::FromDispenser(size as u32, |_| 0u8);
        file.read_exact(data.MutArr().into())?;
        let bytes: &[u8] = data.Arr().into();
        if (format == FluxFileFormat::Binary) != bytes.starts_with(MAGIC) {
            return Err(FluxFileError::FormatMismatch("File contents do not match the .flx/.tflx extension".into()));
        }
        let mut trailing = [0u8];
        if file.read(&mut trailing)? != 0 {
            return Err(FluxFileError::Io("File changed while reading".into()));
        }
        return Self::DecodeWithLimits(data.Arr(), limits);
    }

    // Save the current value
    pub fn Save(&self, path: &Path) -> Result<(), FluxFileError>
    {
        let format = FluxFileFormat::FromPath(path)?;
        let bytes = self.Encode(format)?;
        let name = path.file_name()
                       .ok_or_else(|| FluxFileError::Io("Choose a file name".into()))?
                       .to_string_lossy();
        let nonce = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temp = path.with_file_name(format!(".{name}.{}.{}.tmp", std::process::id(), nonce));
        let mut created = false;
        let result = (|| -> Result<(), FluxFileError> {
            let mut file = std::fs::OpenOptions::new().write(true)
                                                      .create_new(true)
                                                      .open(&temp)?;
            created = true;
            file.write_all(bytes.Arr().into())?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&temp, path)?;
            return Ok(());
        })();
        if result.is_err() && created {
            let _ = std::fs::remove_file(&temp);
        }
        return result.map_err(|e| {
                         FluxFileError::Io(format!("Could not save {}: {e}", path.display()))
                     });
    }

    // Construct id
    pub fn NewId() -> Result<String, FluxFileError>
    {
        let mut bytes = [0u8; 16];
        #[cfg(windows)]
        {
            #[link(name = "bcrypt")]
            unsafe extern "system" {
                // B crypt gen random
                fn BCryptGenRandom(algorithm: *mut std::ffi::c_void, buffer: *mut u8, length: u32,
                                   flags: u32)
                                   -> i32;
            }
            // SAFETY: `bytes` is a 16-byte stack buffer and flag 2 selects `BCRYPT_USE_SYSTEM_PREFERRED_RNG`.
            if unsafe { BCryptGenRandom(std::ptr::null_mut(), bytes.as_mut_ptr(), 16, 2) } < 0 {
                return Err(FluxFileError::Io("Could not generate a document identity".into()));
            }
        }
        #[cfg(not(windows))]
        std::fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut bytes))
                                           .map_err(|e| FluxFileError::Io(e.to_string()))?;
        let mut id = String::with_capacity(32);
        USeg::FromLen(16).Traverse(|i| id.push_str(&format!("{:02x}", bytes[i as usize])));
        return Ok(id);
    }
}

//-------------------------------------------------------------------------------------------------
