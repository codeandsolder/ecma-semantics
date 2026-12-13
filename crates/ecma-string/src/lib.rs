//! Lossless ECMAScript strings, stored as canonical WTF-8.
//!
//! UTF-16 code units, not Unicode scalar values or bytes, define the
//! observable length, indexing, slicing, and ordering of JS strings.
//! Valid UTF-8 is retained as a Rust string, so borrowing it is O(1).

use core::{
    cmp::Ordering,
    fmt,
    hash::{Hash, Hasher},
    ops::Range,
};

/// A checked, borrowed view of canonical WTF-8.
#[derive(Clone, Copy)]
pub struct JsStr<'a> {
    view: View<'a>,
    metadata: Metadata,
}

#[derive(Clone, Copy)]
struct Metadata {
    units: usize,
    ascii: bool,
}

impl Metadata {
    const EMPTY: Self = Self {
        units: 0,
        ascii: true,
    };

    fn utf8(text: &str) -> Self {
        let ascii = text.is_ascii();
        Self {
            units: if ascii {
                text.len()
            } else {
                text.encode_utf16().count()
            },
            ascii,
        }
    }
}

#[derive(Clone, Copy)]
enum View<'a> {
    Utf8(&'a str),
    Wtf8(&'a [u8]),
}

/// Invalid or noncanonical WTF-8 input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidWtf8;

impl fmt::Display for InvalidWtf8 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid canonical WTF-8")
    }
}

impl std::error::Error for InvalidWtf8 {}

/// Decode one generalized UTF-8 code point, including surrogate values.
/// Reject overlong encodings, malformed continuation bytes and > U+10FFFF.
fn decode(bytes: &[u8]) -> Option<(u32, usize)> {
    let first = *bytes.first()?;
    let (width, minimum, mut point) = match first {
        0..=0x7f => return Some((u32::from(first), 1)),
        0xc2..=0xdf => (2, 0x80, u32::from(first & 0x1f)),
        0xe0..=0xef => (3, 0x800, u32::from(first & 0x0f)),
        0xf0..=0xf4 => (4, 0x0001_0000, u32::from(first & 0x07)),
        _ => return None,
    };
    for &byte in bytes.get(1..width)? {
        if byte & 0xc0 != 0x80 {
            return None;
        }
        point = (point << 6) | u32::from(byte & 0x3f);
    }
    (point >= minimum && point <= 0x0010_ffff).then_some((point, width))
}

const fn high(point: u32) -> bool {
    point >= 0xd800 && point <= 0xdbff
}
const fn low(point: u32) -> bool {
    point >= 0xdc00 && point <= 0xdfff
}

fn validate(bytes: &[u8]) -> Result<Metadata, InvalidWtf8> {
    let mut remaining = bytes;
    let mut previous_high = false;
    let mut metadata = Metadata::EMPTY;
    while !remaining.is_empty() {
        let (point, width) = decode(remaining).ok_or(InvalidWtf8)?;
        if previous_high && low(point) {
            return Err(InvalidWtf8);
        }
        previous_high = high(point);
        metadata.units += if point >= 0x0001_0000 { 2 } else { 1 };
        metadata.ascii &= point < 0x80;
        remaining = &remaining[width..];
    }
    Ok(metadata)
}

impl<'a> JsStr<'a> {
    #[must_use = "The returned view carries the validated string representation"]
    pub fn from_utf8(text: &'a str) -> Self {
        Self {
            view: View::Utf8(text),
            metadata: Metadata::utf8(text),
        }
    }

    /// Reject malformed bytes and separately encoded adjacent surrogate pairs.
    /// # Errors
    /// The bytes must be canonical WTF-8.
    pub fn from_wtf8(bytes: &'a [u8]) -> Result<Self, InvalidWtf8> {
        if let Ok(text) = core::str::from_utf8(bytes) {
            return Ok(Self::from_utf8(text));
        }
        Ok(Self {
            view: View::Wtf8(bytes),
            metadata: validate(bytes)?,
        })
    }

    #[must_use = "The returned view is absent for strings containing lone surrogates"]
    pub const fn as_utf8(self) -> Option<&'a str> {
        match self.view {
            View::Utf8(text) => Some(text),
            View::Wtf8(_) => None,
        }
    }

    #[must_use = "Use the canonical encoded bytes"]
    pub const fn as_wtf8(self) -> &'a [u8] {
        match self.view {
            View::Utf8(text) => text.as_bytes(),
            View::Wtf8(bytes) => bytes,
        }
    }

    #[must_use = "Use the emptiness test"]
    pub const fn is_empty(self) -> bool {
        self.as_wtf8().is_empty()
    }
    #[must_use = "Check well-formedness before requiring UTF-8"]
    pub const fn is_well_formed(self) -> bool {
        self.as_utf8().is_some()
    }

    pub fn code_points(self) -> impl Iterator<Item = u32> + Clone + 'a {
        let mut bytes = self.as_wtf8();
        core::iter::from_fn(move || {
            let (point, width) = decode(bytes)?;
            bytes = &bytes[width..];
            Some(point)
        })
    }

    pub fn units(self) -> impl Iterator<Item = u16> + Clone + 'a {
        let mut points = self.code_points();
        let mut pending = None;
        core::iter::from_fn(move || {
            if let Some(unit) = pending.take() {
                return Some(unit);
            }
            let point = points.next()?;
            if point < 0x0001_0000 {
                return u16::try_from(point).ok();
            }
            let offset = point - 0x0001_0000;
            pending = u16::try_from(0xdc00 + (offset & 0x3ff)).ok();
            u16::try_from(0xd800 + (offset >> 10)).ok()
        })
    }

    #[must_use = "Use the ECMAScript code-unit length"]
    pub const fn len_utf16(self) -> usize {
        self.metadata.units
    }

    #[must_use = "Use the ASCII classification"]
    pub const fn is_ascii(self) -> bool {
        self.metadata.ascii
    }

    #[must_use = "Use the requested UTF-16 code unit if it exists"]
    pub fn unit_at(self, index: usize) -> Option<u16> {
        if self.metadata.ascii {
            self.as_wtf8().get(index).copied().map(u16::from)
        } else {
            self.units().nth(index)
        }
    }

    #[must_use = "Use the code point starting at the requested code-unit position"]
    pub fn code_point_at(self, index: usize) -> Option<u32> {
        let mut units = self.units().skip(index);
        let first = u32::from(units.next()?);
        if high(first)
            && let Some(second) = units.next().map(u32::from)
            && low(second)
        {
            return Some(0x0001_0000 + ((first - 0xd800) << 10) + second - 0xdc00);
        }
        Some(first)
    }

    /// Slice by UTF-16 units. Out-of-bounds ranges return `None`.
    #[must_use = "Use the lossless slice when the range is valid"]
    pub fn slice(self, range: Range<usize>) -> Option<JsString> {
        let count = range.end.checked_sub(range.start)?;
        if self.metadata.ascii {
            let text = self.as_utf8()?.get(range)?;
            return Some(JsString::from(text));
        }
        let mut units = self.units().skip(range.start);
        // An empty slice beyond the end is invalid too.
        if range.end > self.len_utf16() {
            return None;
        }
        let mut builder = Builder::new();
        for _ in 0..count {
            builder.push_unit(units.next()?);
        }
        Some(builder.finish())
    }

    #[must_use = "The returned string owns the copied code units"]
    pub fn to_owned(self) -> JsString {
        JsString {
            storage: match self.view {
                View::Utf8(text) => Storage::Utf8(text.to_owned()),
                View::Wtf8(bytes) => Storage::Wtf8(bytes.to_vec()),
            },
            metadata: self.metadata,
        }
    }

    /// Find a sequence of UTF-16 units using linear-time prefix matching.
    /// Returns a UTF-16 index; a start beyond the end is clamped.
    #[must_use = "Use the matching UTF-16 position"]
    pub fn find(self, needle: JsStr<'_>, start: usize) -> Option<usize> {
        let start = start.min(self.len_utf16());
        if needle.len_utf16() > self.len_utf16() - start {
            return None;
        }
        if self.is_ascii() {
            if !needle.is_ascii() {
                return None;
            }
            return self
                .as_utf8()?
                .get(start..)?
                .find(needle.as_utf8()?)
                .map(|offset| start + offset);
        }
        let pattern: Vec<_> = needle.units().collect();
        if pattern.is_empty() {
            return Some(start);
        }
        let mut prefix = vec![0; pattern.len()];
        let mut matched = 0;
        for index in 1..pattern.len() {
            while matched > 0 && pattern[index] != pattern[matched] {
                matched = prefix[matched - 1];
            }
            if pattern[index] == pattern[matched] {
                matched += 1;
            }
            prefix[index] = matched;
        }
        matched = 0;
        for (index, unit) in self.units().enumerate().skip(start) {
            while matched > 0 && unit != pattern[matched] {
                matched = prefix[matched - 1];
            }
            if unit == pattern[matched] {
                matched += 1;
            }
            if matched == pattern.len() {
                return Some(index + 1 - matched);
            }
        }
        None
    }

    #[must_use = "The returned string replaces each lone surrogate"]
    pub fn to_well_formed(self) -> JsString {
        if self.is_well_formed() {
            return self.to_owned();
        }
        let text: String = self
            .code_points()
            .map(|point| char::from_u32(point).unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect();
        JsString::from(text)
    }
}

impl fmt::Debug for JsStr<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(text) = self.as_utf8() {
            text.fmt(f)
        } else {
            f.debug_list().entries(self.units()).finish()
        }
    }
}

impl PartialEq for JsStr<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.as_wtf8() == other.as_wtf8()
    }
}
impl Eq for JsStr<'_> {}
impl Hash for JsStr<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_wtf8().hash(state);
    }
}
impl PartialOrd for JsStr<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for JsStr<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.units().cmp(other.units())
    }
}

#[derive(Clone)]
enum Storage {
    Utf8(String),
    Wtf8(Vec<u8>),
}

/// Owned JavaScript string. Equality and hashing use canonical bytes; ordering
/// uses UTF-16 units, which differs from UTF-8 order for supplementary characters.
#[derive(Clone)]
pub struct JsString {
    storage: Storage,
    metadata: Metadata,
}

impl JsString {
    #[must_use = "The returned value is the empty string or builder"]
    pub const fn new() -> Self {
        Self {
            storage: Storage::Utf8(String::new()),
            metadata: Metadata::EMPTY,
        }
    }

    #[must_use = "Use the losslessly encoded string"]
    pub fn from_utf16(units: impl IntoIterator<Item = u16>) -> Self {
        let mut builder = Builder::new();
        builder.extend(units);
        builder.finish()
    }

    /// # Errors
    /// Reject invalid/noncanonical WTF-8.
    pub fn from_wtf8(bytes: Vec<u8>) -> Result<Self, InvalidWtf8> {
        match String::from_utf8(bytes) {
            Ok(text) => Ok(Self::from(text)),
            Err(error) => {
                let bytes = error.into_bytes();
                let metadata = validate(&bytes)?;
                Ok(Self {
                    storage: Storage::Wtf8(bytes),
                    metadata,
                })
            }
        }
    }

    #[must_use = "Use the borrowed string without copying"]
    pub const fn view(&self) -> JsStr<'_> {
        JsStr {
            view: match &self.storage {
                Storage::Utf8(text) => View::Utf8(text.as_str()),
                Storage::Wtf8(bytes) => View::Wtf8(bytes.as_slice()),
            },
            metadata: self.metadata,
        }
    }

    /// # Errors
    /// Returns the original string if it contains an unpaired surrogate.
    pub fn into_utf8(self) -> Result<String, Self> {
        match self.storage {
            Storage::Utf8(text) => Ok(text),
            storage @ Storage::Wtf8(_) => Err(Self {
                storage,
                metadata: self.metadata,
            }),
        }
    }

    #[must_use = "Concatenation returns a new string without mutating its operands"]
    pub fn concat(&self, other: JsStr<'_>) -> Self {
        if let (Some(left), Some(right)) = (self.view().as_utf8(), other.as_utf8()) {
            let mut text = left.to_owned();
            text.push_str(right);
            return Self::from(text);
        }
        let mut builder = Builder::new();
        builder.push_str(self.view());
        builder.push_str(other);
        builder.finish()
    }
}

impl From<String> for JsString {
    fn from(text: String) -> Self {
        Self {
            metadata: Metadata::utf8(&text),
            storage: Storage::Utf8(text),
        }
    }
}
impl From<&str> for JsString {
    fn from(text: &str) -> Self {
        Self::from(text.to_owned())
    }
}
impl Default for JsString {
    fn default() -> Self {
        Self::new()
    }
}
impl fmt::Debug for JsString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.view().fmt(f)
    }
}
impl PartialEq for JsString {
    fn eq(&self, other: &Self) -> bool {
        self.view() == other.view()
    }
}
impl Eq for JsString {}
impl Hash for JsString {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.view().hash(state);
    }
}
impl PartialOrd for JsString {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for JsString {
    fn cmp(&self, other: &Self) -> Ordering {
        self.view().cmp(&other.view())
    }
}

/// Canonicalizing UTF-16 builder. A pending high surrogate may join the next
/// low surrogate even when those units came from different strings.
#[derive(Default)]
pub struct Builder {
    bytes: Vec<u8>,
    pending: Option<u16>,
}

impl Builder {
    #[must_use = "The returned value is the empty string or builder"]
    pub const fn new() -> Self {
        Self {
            bytes: Vec::new(),
            pending: None,
        }
    }

    fn emit(&mut self, point: u32) {
        if let Some(character) = char::from_u32(point) {
            self.bytes
                .extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
        } else {
            // The only non-scalar points admitted here are surrogate units.
            let parts = [
                0xe0 | (point >> 12),
                0x80 | ((point >> 6) & 63),
                0x80 | (point & 63),
            ];
            self.bytes
                .extend(parts.into_iter().filter_map(|part| u8::try_from(part).ok()));
        }
    }

    pub fn push_unit(&mut self, unit: u16) {
        let point = u32::from(unit);
        if let Some(previous) = self.pending.take() {
            let previous = u32::from(previous);
            if low(point) {
                self.emit(0x0001_0000 + ((previous - 0xd800) << 10) + point - 0xdc00);
                return;
            }
            self.emit(previous);
        }
        if high(point) {
            self.pending = Some(unit);
        } else {
            self.emit(point);
        }
    }

    pub fn push_str(&mut self, text: JsStr<'_>) {
        let mut bytes = text.as_wtf8();
        if bytes.is_empty() {
            return;
        }
        if let Some(previous) = self.pending.take() {
            let previous = u32::from(previous);
            if let Some((point, width)) = decode(bytes)
                && low(point)
            {
                self.emit(0x0001_0000 + ((previous - 0xd800) << 10) + point - 0xdc00);
                bytes = &bytes[width..];
            } else {
                self.emit(previous);
            }
        }
        // Keep a trailing high surrogate pending so the next append can merge
        // the seam. All interior canonical bytes can be copied directly.
        if let Some(tail) = bytes.len().checked_sub(3)
            && let Some((point, 3)) = decode(&bytes[tail..])
            && high(point)
        {
            self.pending = u16::try_from(point).ok();
            bytes = &bytes[..tail];
        }
        self.bytes.extend_from_slice(bytes);
    }

    #[must_use = "Use the completed canonical string"]
    pub fn finish(mut self) -> JsString {
        if let Some(unit) = self.pending.take() {
            self.emit(u32::from(unit));
        }
        match String::from_utf8(self.bytes) {
            Ok(text) => JsString::from(text),
            Err(error) => {
                let bytes = error.into_bytes();
                let units = JsStr {
                    view: View::Wtf8(&bytes),
                    metadata: Metadata::EMPTY,
                }
                .units()
                .count();
                JsString {
                    storage: Storage::Wtf8(bytes),
                    metadata: Metadata {
                        units,
                        ascii: false,
                    },
                }
            }
        }
    }
}

impl Extend<u16> for Builder {
    fn extend<T: IntoIterator<Item = u16>>(&mut self, iter: T) {
        for unit in iter {
            self.push_unit(unit);
        }
    }
}
