// flux/file/codec.rs ----------------------------------------------------------------------------
//! Bounded binary/text Flux codecs, CRC32C checksum, and `ValueParser`.

use super::*;
use crate::flux::{FieldExp, FieldImp, IFluxExportSource};
use crate::silo::{Arr, Buff, IArr, Stash, USeg};
use std::collections::BTreeSet;

pub fn Crc32c(bytes: Arr<'_, u8>) -> u32
{
    let mut crc = u32::MAX;
    bytes.Traverse(|byte| {
             crc ^= u32::from(*byte);
             USeg::FromLen(8).Traverse(|_| {
                                 crc = (crc >> 1) ^ if crc & 1 != 0 { 0x82f6_3b78 } else { 0 }
                             });
         });
    return !crc;
}

// Decode a variable-length integer
pub(super) fn Varint(mut value: u64, out: &mut Stash<u8>)
{
    loop {
        let byte = (value & 127) as u8;
        value >>= 7;
        out.Push(byte | if value != 0 { 128 } else { 0 });
        if value == 0 {
            return;
        }
    }
}

// Binary bytes
pub(super) fn BinaryBytes(value: &FluxValue, limits: FluxReadLimits) -> Result<Buff<u8>, FluxFileError>
{
    // Encode the supplied value
    fn Encode(value: &FluxValue, out: &mut Stash<u8>, depth: u32, count: &mut u32,
              limits: FluxReadLimits)
              -> Result<(), FluxFileError>
    {
        FluxValue::Budget(depth, count, limits)?;
        match value {
            FluxValue::Null => out.Push(0),
            FluxValue::Bool(false) => out.Push(1),
            FluxValue::Bool(true) => out.Push(2),
            FluxValue::U64(v) => {
                out.Push(3);
                Varint(*v, out);
            }
            FluxValue::F64(v) => {
                out.Push(4);
                USeg::FromLen(8).Traverse(|i| out.Push(v.to_bits().to_le_bytes()[i as usize]));
            }
            FluxValue::String(s) => {
                if s.len() as u64 > limits._MaxStringBytes as u64 {
                    return Err(FluxFileError::LimitExceeded { limit:  "string length",
                                                              actual: s.len() as u64,
                                                              max:    limits._MaxStringBytes as u64,
                                                              offset: out.Size() as usize, });
                }
                out.Push(5);
                Varint(s.len() as u64, out);
                USeg::FromLen(s.len() as u32).Traverse(|i| out.Push(s.as_bytes()[i as usize]));
            }
            FluxValue::Array(values) => {
                out.Push(6);
                let mut index = 0;
                while index < values.Size() {
                    Encode(&values[index], out, depth + 1, count, limits)?;
                    index += 1;
                }
                out.Push(8);
            }
            FluxValue::Object(fields) => {
                out.Push(7);
                let mut keys = BTreeSet::new();
                let mut index = 0;
                while index < fields.Size() {
                    let (key, child) = &fields[index];
                    if !keys.insert(key.as_str()) {
                        return Err(FluxFileError::DuplicateKey { key:    key.clone(),
                                                                 offset: out.Size() as usize, });
                    }
                    Encode(&FluxValue::String(key.clone()),
                           out,
                           depth + 1,
                           count,
                           limits)?;
                    Encode(child, out, depth + 1, count, limits)?;
                    index += 1;
                }
                out.Push(8);
            }
        }
        if out.Size() as u64 > limits._MaxFileBytes {
            return Err(FluxFileError::LimitExceeded { limit:  "file bytes",
                                                      actual: out.Size() as u64,
                                                      max:    limits._MaxFileBytes,
                                                      offset: out.Size() as usize, });
        }
        return Ok(());
    }
    let mut out = Stash::New();
    Encode(value, &mut out, 0, &mut 0, limits)?;
    return Ok(out.IntoBuff());
}

//-------------------------------------------------------------------------------------------------

/// Stream-encodes an IFluxExportSource directly to binary without constructing an intermediate FluxValue tree.
pub fn StreamEncodeBinary(source: &dyn IFluxExportSource, out: &mut Stash<u8>,
                          limits: FluxReadLimits)
                          -> Result<(), FluxFileError>
{
    let mut field = FieldExp::Null;
    source.FetchFieldExp(&mut field);
    let mut count = 0u32;
    return StreamFieldExpBinary(field, out, 0, &mut count, limits);
}

// Stream field exp binary
pub(super) fn StreamFieldExpBinary(field: FieldExp<'_>, out: &mut Stash<u8>, depth: u32, count: &mut u32,
                        limits: FluxReadLimits)
                        -> Result<(), FluxFileError>
{
    if depth > limits._MaxDepth {
        return Err(FluxFileError::LimitExceeded { limit:  "nesting depth",
                                                  actual: depth as u64,
                                                  max:    limits._MaxDepth as u64,
                                                  offset: out.Size() as usize, });
    }
    *count += 1;
    if *count > limits._MaxTotalValues {
        return Err(FluxFileError::LimitExceeded { limit:  "total values",
                                                  actual: *count as u64,
                                                  max:    limits._MaxTotalValues as u64,
                                                  offset: out.Size() as usize, });
    }
    match field {
        FieldExp::Null => out.Push(0),
        FieldExp::Bool(false) => out.Push(1),
        FieldExp::Bool(true) => out.Push(2),
        FieldExp::U64(v) => {
            out.Push(3);
            Varint(v, out);
        }
        FieldExp::F64(v) => {
            out.Push(4);
            USeg::FromLen(8).Traverse(|i| out.Push(v.to_bits().to_le_bytes()[i as usize]));
        }
        FieldExp::Str(s) => {
            if s.len() as u64 > limits._MaxStringBytes as u64 {
                return Err(FluxFileError::LimitExceeded { limit:  "string length",
                                                          actual: s.len() as u64,
                                                          max:    limits._MaxStringBytes as u64,
                                                          offset: out.Size() as usize, });
            }
            out.Push(5);
            Varint(s.len() as u64, out);
            USeg::FromLen(s.len() as u32).Traverse(|i| out.Push(s.as_bytes()[i as usize]));
        }
        FieldExp::String(s) => {
            if s.len() as u64 > limits._MaxStringBytes as u64 {
                return Err(FluxFileError::LimitExceeded { limit:  "string length",
                                                          actual: s.len() as u64,
                                                          max:    limits._MaxStringBytes as u64,
                                                          offset: out.Size() as usize, });
            }
            out.Push(5);
            Varint(s.len() as u64, out);
            USeg::FromLen(s.len() as u32).Traverse(|i| out.Push(s.as_bytes()[i as usize]));
        }
        FieldExp::FluxSource(src) => {
            let mut next = FieldExp::Null;
            src.FetchFieldExp(&mut next);
            StreamFieldExpBinary(next, out, depth + 1, count, limits)?;
        }
        FieldExp::Arr(mut next) => {
            out.Push(6);
            let mut item = FieldExp::Null;
            let mut items = 0u32;
            while next(&mut item) {
                items += 1;
                if items > limits._MaxContainerItems {
                    return Err(FluxFileError::LimitExceeded { limit:  "container items",
                                                              actual: items as u64,
                                                              max:    limits._MaxContainerItems
                                                                      as u64,
                                                              offset: out.Size() as usize, });
                }
                StreamFieldExpBinary(std::mem::replace(&mut item, FieldExp::Null),
                                     out,
                                     depth + 1,
                                     count,
                                     limits)?;
            }
            out.Push(8);
        }
        FieldExp::Obj(mut next) => {
            out.Push(7);
            let mut keys = BTreeSet::new();
            let mut key = String::new();
            let mut item = FieldExp::Null;
            let mut items = 0u32;
            while next(&mut key, &mut item) {
                items += 1;
                if items > limits._MaxContainerItems {
                    return Err(FluxFileError::LimitExceeded { limit:  "container items",
                                                              actual: items as u64,
                                                              max:    limits._MaxContainerItems
                                                                      as u64,
                                                              offset: out.Size() as usize, });
                }
                if !keys.insert(key.clone()) {
                    return Err(FluxFileError::DuplicateKey { key:    key.clone(),
                                                             offset: out.Size() as usize, });
                }
                out.Push(5);
                Varint(key.len() as u64, out);
                USeg::FromLen(key.len() as u32).Traverse(|i| out.Push(key.as_bytes()[i as usize]));
                StreamFieldExpBinary(std::mem::replace(&mut item, FieldExp::Null),
                                     out,
                                     depth + 1,
                                     count,
                                     limits)?;
                key.clear();
            }
            out.Push(8);
        }
    }
    return Ok(());
}

//-------------------------------------------------------------------------------------------------

// Text string
pub(super) fn TextString(value: &str, out: &mut String)
{
    out.push('"');
    value.chars().for_each(|c| {
                     match c {
                         '"' => out.push_str("\\\""),
                         '\\' => out.push_str("\\\\"),
                         '\n' => out.push_str("\\n"),
                         '\r' => out.push_str("\\r"),
                         '\t' => out.push_str("\\t"),
                         c if c < '\u{20}' => out.push_str(&format!("\\u{:04x}", c as u32)),
                         c => out.push(c),
                     }
                 });
    out.push('"');
}

// Text value
pub(super) fn TextValue(value: &FluxValue, out: &mut String, depth: u32, limits: FluxReadLimits)
             -> Result<(), FluxFileError>
{
    if out.len() as u64 > limits._MaxFileBytes {
        return Err(FluxFileError::LimitExceeded { limit:  "text byte budget",
                                                  actual: out.len() as u64,
                                                  max:    limits._MaxFileBytes,
                                                  offset: out.len(), });
    }
    match value {
        FluxValue::Null => out.push_str("null"),
        FluxValue::Bool(v) => out.push_str(if *v { "true" } else { "false" }),
        FluxValue::U64(v) => out.push_str(&format!("u64({v})")),
        FluxValue::F64(v) if !v.is_finite() => {
            out.push_str(&format!("f64bits(0x{:016x})", v.to_bits()))
        }
        FluxValue::F64(v) => {
            let number = FloatLiteral(*v);
            out.push_str(&format!("f64({number})"));
        }
        FluxValue::String(v) => TextString(v, out),
        FluxValue::Array(values) => {
            out.push('[');
            let mut index = 0;
            while index < values.Size() {
                if index > 0 {
                    out.push_str(", ");
                }
                TextValue(&values[index], out, depth + 1, limits)?;
                index += 1;
            }
            out.push(']');
        }
        FluxValue::Object(fields) => {
            out.push('{');
            let mut index = 0;
            while index < fields.Size() {
                if index > 0 {
                    out.push(',');
                }
                out.push('\n');
                USeg::FromLen((depth + 1) * 2).Traverse(|_| out.push(' '));
                TextString(&fields[index].0, out);
                out.push_str(": ");
                TextValue(&fields[index].1, out, depth + 1, limits)?;
                index += 1;
            }
            if !fields.IsEmpty() {
                out.push('\n');
                USeg::FromLen(depth * 2).Traverse(|_| out.push(' '));
            }
            out.push('}');
        }
    }
    return Ok(());
}

//-------------------------------------------------------------------------------------------------

/// Borrows encoded input and tracks nesting/item limits while decoding Flux values.
pub(super) struct ValueParser<'a>
{
    pub(super) _Bytes:      &'a [u8],
    pub(super) _Pos:        usize,
    _Count:      u32,
    pub(super) _Allocated:  usize,
    _Limits:     FluxReadLimits,
    _BaseOffset: usize,
}

impl<'a> ValueParser<'a>
{
    // Construct ValueParser
    pub(super) fn New(bytes: &'a [u8], limits: FluxReadLimits, baseOffset: usize) -> Self
    {
        return Self { _Bytes:      bytes,
                      _Pos:        0,
                      _Count:      0,
                      _Allocated:  0,
                      _Limits:     limits,
                      _BaseOffset: baseOffset, };
    }

    pub(super) fn GlobalOffset(&self) -> usize { return self._BaseOffset + self._Pos; }
    pub(super) fn Remaining(&self) -> &'a [u8] { return &self._Bytes[self._Pos..]; }

    // Charge allocation
    fn ChargeAllocation(&mut self, bytes: usize) -> Result<(), FluxFileError>
    {
        let     total = self._Allocated.saturating_add(bytes);
        if total > self._Limits._MaxAllocationBytes
        {
            return Err(FluxFileError::LimitExceeded {
                limit: "decoded allocation bytes", actual: total as u64,
                max: self._Limits._MaxAllocationBytes as u64, offset: self.GlobalOffset(),
            });
        }
        self._Allocated = total;
        return Ok(());
    }

    // Construct a syntax error using the current absolute byte offset
    fn Error(&self, text: &str) -> FluxFileError
    {
        return FluxFileError::Syntax { offset:  self.GlobalOffset(),
                                       message: text.to_string(), };
    }

    // Transfer the selected entry to the caller
    fn Take(&mut self, count: usize) -> Result<&'a [u8], FluxFileError>
    {
        let end = self._Pos
                      .checked_add(count)
                      .filter(|n| *n <= self._Bytes.len())
                      .ok_or_else(|| {
                          FluxFileError::UnexpectedEof { offset: self.GlobalOffset(), }
                      })?;
        let value = &self._Bytes[self._Pos..end];
        self._Pos = end;
        return Ok(value);
    }

    // Decode a variable-length integer
    fn Varint(&mut self) -> Result<u64, FluxFileError>
    {
        let mut value = 0u64;
        let mut shift = 0;
        loop {
            let b = self.Take(1)?[0];
            if shift == 63 && b > 1 {
                return Err(self.Error("Varint overflow"));
            }
            value |= u64::from(b & 127) << shift;
            if b & 128 == 0 {
                if shift > 0 && b == 0 {
                    return Err(self.Error("Overlong varint"));
                }
                return Ok(value);
            }
            shift += 7;
            if shift > 63 {
                return Err(self.Error("Varint overflow"));
            }
        }
    }

    // Binary with limits
    pub(super) fn BinaryWithLimits(bytes: &'a [u8], limits: FluxReadLimits, baseOffset: usize)
                        -> Result<FluxValue, FluxFileError>
    {
        return Self::New(bytes, limits, baseOffset).BinaryRoot();
    }

    // Binary root
    pub(super) fn BinaryRoot(&mut self) -> Result<FluxValue, FluxFileError>
    {
        let value = self.BinaryValue(0)?;
        if !self.Remaining().is_empty() {
            return Err(FluxFileError::TrailingContent { offset: self.GlobalOffset(), });
        }
        return Ok(value);
    }

    // Binary value
    fn BinaryValue(&mut self, depth: u32) -> Result<FluxValue, FluxFileError>
    {
        FluxValue::Budget(depth, &mut self._Count, self._Limits)?;
        self.ChargeAllocation(size_of::<FluxValue>())?;
        return Ok(match self.Take(1)?[0] {
            0 => FluxValue::Null,
            1 => FluxValue::Bool(false),
            2 => FluxValue::Bool(true),
            3 => FluxValue::U64(self.Varint()?),
            4 => {
                FluxValue::F64(f64::from_bits(u64::from_le_bytes(self.Take(8)?
                                                                     .try_into()
                                                                     .unwrap())))
            }
            5 => {
                let length = self.Varint()?;
                if length > self._Limits._MaxStringBytes as u64 {
                    return Err(FluxFileError::LimitExceeded { limit:  "string length",
                                                              actual: length,
                                                              max:    self._Limits._MaxStringBytes
                                                                      as u64,
                                                              offset: self.GlobalOffset(), });
                }
                self.ChargeAllocation(length as usize)?;
                FluxValue::String(std::str::from_utf8(self.Take(length as usize)?).map_err(|_| {
                                                                                      self.Error("Invalid UTF-8 string")
                                                                                  })?.into())
            }
            tag @ (6 | 7) => {
                let mut values = Stash::New();
                let mut fields = Stash::New();
                let mut keys = BTreeSet::new();
                let mut items = 0u32;
                while self.Remaining().first() != Some(&8) {
                    items += 1;
                    if items > self._Limits._MaxContainerItems {
                        return Err(FluxFileError::LimitExceeded { limit:  "container items",
                                                                  actual: items as u64,
                                                                  max:    self._Limits._MaxContainerItems
                                                                          as u64,
                                                                  offset: self.GlobalOffset(), });
                    }
                    if tag == 6 {
                        values.Push(self.BinaryValue(depth + 1)?);
                    } else {
                        let key = self.BinaryValue(depth + 1)?;
                        let FluxValue::String(key) = key else {
                            return Err(self.Error("Expected object key"));
                        };
                        self.ChargeAllocation(size_of::<String>() + key.len())?;
                        if !keys.insert(key.clone()) {
                            return Err(FluxFileError::DuplicateKey { key,
                                                                     offset: self.GlobalOffset(), });
                        }
                        fields.Push((key, self.BinaryValue(depth + 1)?));
                    }
                }
                self.Take(1)?;
                if tag == 6 {
                    FluxValue::Array(values.IntoBuff())
                } else {
                    FluxValue::Object(fields.IntoBuff())
                }
            }
            _ => return Err(self.Error("Invalid Flux tag")),
        });
    }

    // Stream import binary
    pub fn StreamImportBinary(&mut self, mut field: FieldImp<'_>, depth: u32)
                              -> Result<(), FluxFileError>
    {
        field.Resolve();
        if depth > self._Limits._MaxDepth {
            return Err(FluxFileError::LimitExceeded { limit:  "nesting depth",
                                                      actual: depth as u64,
                                                      max:    self._Limits._MaxDepth as u64,
                                                      offset: self.GlobalOffset(), });
        }
        self._Count += 1;
        if self._Count > self._Limits._MaxTotalValues {
            return Err(FluxFileError::LimitExceeded { limit:  "total values",
                                                      actual: self._Count as u64,
                                                      max:    self._Limits._MaxTotalValues as u64,
                                                      offset: self.GlobalOffset(), });
        }
        let tag = self.Take(1)?[0];
        match tag {
            0 => {
                match field {
                    FieldImp::Null => return Ok(()),
                    FieldImp::FluxSink(flx) => {
                        return flx.TryFromFieldImp(FieldImp::Null).map_err(FluxFileError::from);
                    }
                    FieldImp::BoxedSink(mut flx) => {
                        return flx.TryFromFieldImp(FieldImp::Null).map_err(FluxFileError::from);
                    }
                    _ => {
                        return Err(FluxFileError::TypeMismatch { expected: "Null",
                                                                 found:    "non-Null",
                                                                 offset:   self.GlobalOffset(), });
                    }
                }
            }
            1 | 2 => {
                let v = tag == 2;
                return field.TryPostBool(v).map_err(FluxFileError::from);
            }
            3 => {
                let v = self.Varint()?;
                return field.TryPostU64(v).map_err(FluxFileError::from);
            }
            4 => {
                let bits = u64::from_le_bytes(self.Take(8)?.try_into().unwrap());
                let v = f64::from_bits(bits);
                return field.TryPostF64(v).map_err(FluxFileError::from);
            }
            5 => {
                let len = self.Varint()?;
                if len > self._Limits._MaxStringBytes as u64 {
                    return Err(FluxFileError::LimitExceeded { limit:  "string length",
                                                              actual: len,
                                                              max:    self._Limits._MaxStringBytes
                                                                      as u64,
                                                              offset: self.GlobalOffset(), });
                }
                let raw = self.Take(len as usize)?;
                let s = std::str::from_utf8(raw).map_err(|_| {
                                                    FluxFileError::Syntax { offset:
                                                                                self.GlobalOffset(),
                                                                            message:
                                                                                "Invalid UTF-8 string"
                                                                                    .into(), }
                                                })?;
                self.ChargeAllocation(s.len())?;
                return field.TryPostString(s.to_string())
                            .map_err(FluxFileError::from);
            }
            6 => {
                if let FieldImp::Arr(mut arr) = field {
                    let mut items = 0u32;
                    while self.Remaining().first() != Some(&8) {
                        items += 1;
                        if items > self._Limits._MaxContainerItems {
                            return Err(FluxFileError::LimitExceeded { limit:  "container items",
                                                                      actual: items as u64,
                                                                      max:    self._Limits
                                                                                  ._MaxContainerItems
                                                                              as u64,
                                                                      offset: self.GlobalOffset(), });
                        }
                        let child = arr.Next().map_err(FluxFileError::from)?;
                        self.StreamImportBinary(child, depth + 1)?;
                    }
                    self.Take(1)?;
                    return Ok(());
                }
                return Err(FluxFileError::TypeMismatch { expected: "Array",
                                                         found:    "non-Array",
                                                         offset:   self.GlobalOffset(), });
            }
            7 => {
                if let FieldImp::Obj(mut obj) = field {
                    let mut keys = BTreeSet::new();
                    let mut items = 0u32;
                    while self.Remaining().first() != Some(&8) {
                        items += 1;
                        if items > self._Limits._MaxContainerItems {
                            return Err(FluxFileError::LimitExceeded { limit:  "container items",
                                                                      actual: items as u64,
                                                                      max:    self._Limits
                                                                                  ._MaxContainerItems
                                                                              as u64,
                                                                      offset: self.GlobalOffset(), });
                        }
                        let keyTag = self.Take(1)?[0];
                        if keyTag != 5 {
                            return Err(FluxFileError::Syntax { offset:  self.GlobalOffset(),
                                                               message: "Object key must be a string"
                                                                            .into(), });
                        }
                        let keyLen = self.Varint()?;
                        if keyLen > u64::from(self._Limits._MaxStringBytes) {
                            return Err(FluxFileError::LimitExceeded { limit: "string length", actual: keyLen,
                                max: u64::from(self._Limits._MaxStringBytes), offset: self.GlobalOffset() });
                        }
                        let keyRaw = self.Take(keyLen as usize)?;
                        let key = std::str::from_utf8(keyRaw).map_err(|_| {
                                                                 FluxFileError::Syntax { offset:
                                                                                             self.GlobalOffset(),
                                                                                         message:
                                                                                             "Invalid UTF-8 object key"
                                                                                                 .into(), }
                                                             })?;
                        self.ChargeAllocation(size_of::<String>() + key.len())?;
                        if !keys.insert(key.to_string()) {
                            return Err(FluxFileError::DuplicateKey { key:    key.to_string(),
                                                                     offset: self.GlobalOffset(), });
                        }
                        let child = obj.Field(key).map_err(FluxFileError::from)?;
                        self.StreamImportBinary(child, depth + 1)?;
                    }
                    self.Take(1)?;
                    return obj.Commit().map_err(FluxFileError::from);
                }
                return Err(FluxFileError::TypeMismatch { expected: "Object",
                                                         found:    "non-Object",
                                                         offset:   self.GlobalOffset(), });
            }
            _ => {
                return Err(FluxFileError::Syntax { offset:  self.GlobalOffset(),
                                                   message: format!("Invalid Flux tag: {tag}"), });
            }
        }
    }

    // Consume permitted text whitespace
    pub(super) fn Space(&mut self)
    {
        loop {
            while self.Remaining()
                      .first()
                      .is_some_and(u8::is_ascii_whitespace)
            {
                self._Pos += 1;
            }
            if self.Remaining().first() != Some(&b'#') {
                return;
            }
            while self.Remaining().first().is_some_and(|b| *b != b'\n') {
                self._Pos += 1;
            }
        }
    }

    // Consume the required text token
    pub(super) fn Token(&mut self, token: &str) -> Result<(), FluxFileError>
    {
        self.Space();
        if !self.Remaining().starts_with(token.as_bytes()) {
            return Err(self.Error(&format!("Expected {token}")));
        }
        self._Pos += token.len();
        return Ok(());
    }

    // Decode the hexadecimal color
    pub(super) fn Hex(&mut self, count: usize) -> Result<u64, FluxFileError>
    {
        self.Token("0x")?;
        let text =
            std::str::from_utf8(self.Take(count)?).map_err(|_| self.Error("Invalid hex"))?;
        return u64::from_str_radix(text, 16).map_err(|_| self.Error("Invalid hex"));
    }

    // Decode a quoted text string
    fn Quoted(&mut self) -> Result<String, FluxFileError>
    {
        self.Token("\"")?;
        let mut out = String::new();
        loop {
            let b = self.Take(1)?[0];
            let character = match b {
                b'"' => return Ok(out),
                b'\\' => {
                    match self.Take(1)?[0] {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'u' => {
                            let text = std::str::from_utf8(self.Take(4)?).map_err(|_| {
                                                                             self.Error("Invalid escape")
                                                                         })?;
                            let mut code = u32::from_str_radix(text, 16).map_err(|_| {
                                                                            self.Error("Invalid Unicode escape")
                                                                        })?;
                            if (0xd800..=0xdbff).contains(&code) {
                                if self.Take(2)? != b"\\u" {
                                    return Err(self.Error("Missing low surrogate"));
                                }
                                let low = u32::from_str_radix(std::str::from_utf8(self.Take(4)?).map_err(|_| self.Error("Invalid surrogate"))?, 16).map_err(|_| self.Error("Invalid surrogate"))?;
                                if !(0xdc00..=0xdfff).contains(&low) {
                                    return Err(self.Error("Invalid low surrogate"));
                                }
                                code = 0x10000 + ((code - 0xd800) << 10) + low - 0xdc00;
                            }
                            char::from_u32(code).ok_or_else(|| self.Error("Invalid Unicode scalar"))?
                        }
                        _ => return Err(self.Error("Invalid escape")),
                    }
                }
                0..=31 => return Err(self.Error("Unescaped control character")),
                32..=127 => char::from(b),
                _ => {
                    self._Pos -= 1;
                    let length = if b < 0xe0 {
                        2
                    } else if b < 0xf0 {
                        3
                    } else {
                        4
                    };
                    let s = std::str::from_utf8(self.Take(length)?).map_err(|_| {
                                                                       self.Error("Invalid UTF-8")
                                                                   })?;
                    s.chars().next().ok_or_else(|| self.Error("Unexpected EOF"))?
                }
            };
            let bytes = character.len_utf8();
            let length = out.len() + bytes;
            if length > self._Limits._MaxStringBytes as usize {
                return Err(FluxFileError::LimitExceeded { limit: "string length", actual: length as u64,
                    max: self._Limits._MaxStringBytes as u64, offset: self.GlobalOffset() });
            }
            self.ChargeAllocation(bytes)?;
            out.push(character);
        }
    }

    // Decode the next structured value
    pub(super) fn Value(&mut self, depth: u32) -> Result<FluxValue, FluxFileError>
    {
        FluxValue::Budget(depth, &mut self._Count, self._Limits)?;
        self.ChargeAllocation(size_of::<FluxValue>())?;
        self.Space();
        let first = *self.Remaining()
                         .first()
                         .ok_or_else(|| self.Error("Expected value"))?;
        if first == b'"' {
            return Ok(FluxValue::String(self.Quoted()?));
        }
        if first == b'[' || first == b'{' {
            self._Pos += 1;
            let object = first == b'{';
            let end = if object { b'}' } else { b']' };
            let mut fields = Stash::New();
            let mut values = Stash::New();
            let mut keys = BTreeSet::new();
            self.Space();
            let mut items = 0u32;
            while self.Remaining().first() != Some(&end) {
                items += 1;
                if items > self._Limits._MaxContainerItems {
                    return Err(FluxFileError::LimitExceeded { limit:  "container items",
                                                              actual: items as u64,
                                                              max:    self._Limits._MaxContainerItems
                                                                      as u64,
                                                              offset: self.GlobalOffset(), });
                }
                if object {
                    let key = self.Quoted()?;
                    FluxValue::Budget(depth + 1, &mut self._Count, self._Limits)?;
                    self.ChargeAllocation(2 * size_of::<String>() + key.len())?;
                    if !keys.insert(key.clone()) {
                        return Err(FluxFileError::DuplicateKey { key,
                                                                 offset: self.GlobalOffset(), });
                    }
                    self.Token(":")?;
                    fields.Push((key, self.Value(depth + 1)?));
                } else {
                    values.Push(self.Value(depth + 1)?);
                }
                self.Space();
                if self.Remaining().first() == Some(&end) {
                    break;
                }
                self.Token(",")?;
                self.Space();
            }
            self.Take(1)?;
            return Ok(if object {
                FluxValue::Object(fields.IntoBuff())
            } else {
                FluxValue::Array(values.IntoBuff())
            });
        }
        if self.Remaining().starts_with(b"f64bits") {
            self.Token("f64bits")?;
            self.Token("(")?;
            let bits = self.Hex(16)?;
            self.Token(")")?;
            return Ok(FluxValue::F64(f64::from_bits(bits)));
        }
        if self.Remaining().starts_with(b"u64") || self.Remaining().starts_with(b"f64") {
            let unsigned = first == b'u';
            self.Token(if unsigned { "u64" } else { "f64" })?;
            self.Token("(")?;
            self.Space();
            let start = self._Pos;
            while self.Remaining()
                      .first()
                      .is_some_and(|b| !b.is_ascii_whitespace() && *b != b')')
            {
                self._Pos += 1;
            }
            let number = std::str::from_utf8(&self._Bytes[start..self._Pos]).map_err(|_| {
                                                                                self.Error("Invalid number")
                                                                            })?;
            self.Token(")")?;
            if unsigned {
                if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(self.Error("Invalid u64"));
                }
                return Ok(FluxValue::U64(number.parse().map_err(|_| {
                                                           self.Error("u64 overflow")
                                                       })?));
            }
            if !DecimalNumber(number) {
                return Err(self.Error("Invalid f64 literal"));
            }
            let value: f64 = number.parse().map_err(|_| self.Error("Invalid f64"))?;
            if !value.is_finite() {
                return Err(self.Error("Use f64bits for non-finite values"));
            }
            return Ok(FluxValue::F64(value));
        }
        if self.Remaining().starts_with(b"null") {
            self.Token("null")?;
            return Ok(FluxValue::Null);
        }
        if self.Remaining().starts_with(b"true") {
            self.Token("true")?;
            return Ok(FluxValue::Bool(true));
        }
        if self.Remaining().starts_with(b"false") {
            self.Token("false")?;
            return Ok(FluxValue::Bool(false));
        }
        return Err(self.Error("Expected typed Flux value"));
    }
}

//-------------------------------------------------------------------------------------------------

// Float literal
pub(super) fn FloatLiteral(value: f64) -> String
{
    let scientific = format!("{value:e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap();
    let exponent: i32 = exponent.parse().unwrap();
    if !(-6..=20).contains(&exponent) {
        return format!("{mantissa}e{exponent}");
    }
    let negative = mantissa.starts_with('-');
    let digits = mantissa.trim_start_matches('-').replace('.', "");
    let point = exponent + 1;
    let mut out = if negative {
        String::from("-")
    } else {
        String::new()
    };
    if point <= 0 {
        out.push_str("0.");
        USeg::FromLen((-point) as u32).Traverse(|_| out.push('0'));
        out.push_str(&digits);
    } else if point as usize >= digits.len() {
        out.push_str(&digits);
        USeg::FromLen(point as u32 - digits.len() as u32).Traverse(|_| out.push('0'));
        out.push_str(".0");
    } else {
        out.push_str(&digits[..point as usize]);
        out.push('.');
        out.push_str(&digits[point as usize..]);
    }
    return out;
}

// Decimal number
pub(super) fn DecimalNumber(text: &str) -> bool
{
    let bytes = text.as_bytes();
    let mut pos = 0;
    if bytes.first().is_some_and(|b| *b == b'+' || *b == b'-') {
        pos += 1;
    }
    let digits = |pos: &mut usize| {
        let start = *pos;
        while bytes.get(*pos).is_some_and(u8::is_ascii_digit) {
            *pos += 1;
        }
        return *pos > start;
    };
    if !digits(&mut pos) {
        return false;
    }
    if bytes.get(pos) == Some(&b'.') {
        pos += 1;
        if !digits(&mut pos) {
            return false;
        }
    }
    if bytes.get(pos).is_some_and(|b| *b == b'e' || *b == b'E') {
        pos += 1;
        if bytes.get(pos).is_some_and(|b| *b == b'+' || *b == b'-') {
            pos += 1;
        }
        if !digits(&mut pos) {
            return false;
        }
    }
    return pos == bytes.len();
}

//-------------------------------------------------------------------------------------------------
