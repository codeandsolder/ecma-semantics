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
    surrogates: usize,
}

impl Metadata {
    const EMPTY: Self = Self {
        units: 0,
        ascii: true,
        surrogates: 0,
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
            surrogates: 0,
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
        metadata.surrogates += usize::from(high(point) || low(point));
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
    pub fn as_utf8(self) -> Option<&'a str> {
        match self.view {
            View::Utf8(text) => Some(text),
            View::Wtf8(bytes) if self.is_well_formed() => core::str::from_utf8(bytes).ok(),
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
        self.metadata.surrogates == 0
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
        code_point_from_units(self.units().skip(index))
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
        if needle.is_empty() {
            return Some(start);
        }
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
        UnitPattern::new(&pattern)
            .matches(self.units().skip(start), false)
            .next()
            .map(|offset| start + offset)
    }

    /// Find the last match whose starting UTF-16 index is at most `start`.
    #[must_use = "Use the last matching UTF-16 position"]
    pub fn rfind(self, needle: JsStr<'_>, start: usize) -> Option<usize> {
        let start = start.min(self.len_utf16());
        if needle.is_empty() {
            return Some(start);
        }
        let end = start
            .saturating_add(needle.len_utf16())
            .min(self.len_utf16());
        if needle.len_utf16() > end {
            return None;
        }
        if self.is_ascii() {
            if !needle.is_ascii() {
                return None;
            }
            return self.as_utf8()?.get(..end)?.rfind(needle.as_utf8()?);
        }
        let pattern = needle.units().collect::<Vec<_>>();
        UnitPattern::new(&pattern)
            .matches(self.units().take(end), true)
            .last()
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

/// A reusable UTF-16 prefix automaton.
struct UnitPattern<'a> {
    units: &'a [u16],
    prefix: Vec<usize>,
}

impl<'a> UnitPattern<'a> {
    fn new(units: &'a [u16]) -> Self {
        let mut prefix = vec![0; units.len()];
        let mut matched = 0;
        for index in 1..units.len() {
            while matched > 0 && units[index] != units[matched] {
                matched = prefix[matched - 1];
            }
            if units[index] == units[matched] {
                matched += 1;
            }
            prefix[index] = matched;
        }
        Self { units, prefix }
    }

    fn matches(
        &self,
        haystack: impl Iterator<Item = u16>,
        overlapping: bool,
    ) -> impl Iterator<Item = usize> {
        let mut haystack = haystack.enumerate();
        let mut matched = 0;
        core::iter::from_fn(move || {
            if self.units.is_empty() {
                return None;
            }
            for (index, unit) in haystack.by_ref() {
                while matched > 0 && unit != self.units[matched] {
                    matched = self.prefix[matched - 1];
                }
                if unit == self.units[matched] {
                    matched += 1;
                }
                if matched == self.units.len() {
                    matched = if overlapping {
                        self.prefix[matched - 1]
                    } else {
                        0
                    };
                    return Some(index + 1 - self.units.len());
                }
            }
            None
        })
    }
}

/// Search a caller-cached UTF-16 snapshot with the same algorithm as `JsStr`.
#[must_use = "Use the UTF-16 match position"]
pub fn find_units(haystack: &[u16], needle: &[u16], start: usize) -> Option<usize> {
    let start = start.min(haystack.len());
    if needle.is_empty() {
        return Some(start);
    }
    UnitPattern::new(needle)
        .matches(haystack[start..].iter().copied(), false)
        .next()
        .map(|offset| start + offset)
}

/// Last UTF-16 match in a caller-cached snapshot, including overlapping matches.
#[must_use = "Use the last matching UTF-16 position"]
pub fn rfind_units(haystack: &[u16], needle: &[u16], start: usize) -> Option<usize> {
    let start = start.min(haystack.len());
    if needle.is_empty() {
        return Some(start);
    }
    let end = start.saturating_add(needle.len()).min(haystack.len());
    UnitPattern::new(needle)
        .matches(haystack[..end].iter().copied(), true)
        .last()
}

fn code_point_from_units(mut units: impl Iterator<Item = u16>) -> Option<u32> {
    let first = u32::from(units.next()?);
    if high(first)
        && let Some(second) = units.next().map(u32::from)
        && low(second)
    {
        return Some(0x0001_0000 + ((first - 0xd800) << 10) + second - 0xdc00);
    }
    Some(first)
}

/// Borrow either canonical WTF-8 text or a caller-cached UTF-16 snapshot.
///
/// Numeric indexing uses the same unit domain in both representations;
/// a snapshot avoids rescanning a multibyte string on repeated reads.
#[derive(Clone, Copy, Debug)]
pub enum UnitView<'a> {
    Text(JsStr<'a>),
    Snapshot(&'a [u16]),
}

impl<'a> From<JsStr<'a>> for UnitView<'a> {
    fn from(text: JsStr<'a>) -> Self {
        Self::Text(text)
    }
}

impl<'a> From<&'a [u16]> for UnitView<'a> {
    fn from(units: &'a [u16]) -> Self {
        Self::Snapshot(units)
    }
}

impl UnitView<'_> {
    #[must_use = "Use the UTF-16 length"]
    pub const fn len_utf16(self) -> usize {
        match self {
            Self::Text(text) => text.len_utf16(),
            Self::Snapshot(units) => units.len(),
        }
    }

    #[must_use = "Check whether the unit view is empty"]
    pub const fn is_empty(self) -> bool {
        self.len_utf16() == 0
    }

    #[must_use = "Use the requested unit"]
    pub fn unit_at(self, index: usize) -> Option<u16> {
        match self {
            Self::Text(text) => text.unit_at(index),
            Self::Snapshot(units) => units.get(index).copied(),
        }
    }

    #[must_use = "Use the code point beginning at the requested unit"]
    pub fn code_point_at(self, index: usize) -> Option<u32> {
        match self {
            Self::Text(text) => text.code_point_at(index),
            Self::Snapshot(units) => code_point_from_units(units.get(index..)?.iter().copied()),
        }
    }

    #[must_use = "Use the exact slice if in bounds"]
    pub fn slice(self, range: Range<usize>) -> Option<JsString> {
        match self {
            Self::Text(text) => text.slice(range),
            Self::Snapshot(units) => Some(JsString::from_utf16(units.get(range)?.iter().copied())),
        }
    }

    #[must_use = "Use the first matching UTF-16 position"]
    pub fn find(self, needle: JsStr<'_>, start: usize) -> Option<usize> {
        match self {
            Self::Text(text) => text.find(needle, start),
            Self::Snapshot(units) => find_units(units, &needle.units().collect::<Vec<_>>(), start),
        }
    }

    #[must_use = "Use the last matching UTF-16 position"]
    pub fn rfind(self, needle: JsStr<'_>, start: usize) -> Option<usize> {
        match self {
            Self::Text(text) => text.rfind(needle, start),
            Self::Snapshot(units) => rfind_units(units, &needle.units().collect::<Vec<_>>(), start),
        }
    }

    #[must_use = "Use the exact code-unit match"]
    pub fn matches_at(self, needle: JsStr<'_>, start: usize) -> bool {
        let Some(end) = start.checked_add(needle.len_utf16()) else {
            return false;
        };
        if end > self.len_utf16() {
            return false;
        }
        match self {
            Self::Text(text) if text.is_ascii() => text
                .as_utf8()
                .and_then(|text| text.get(start..end))
                .zip(needle.as_utf8())
                .is_some_and(|(text, needle)| text == needle),
            Self::Text(text) => text
                .units()
                .skip(start)
                .take(needle.len_utf16())
                .eq(needle.units()),
            Self::Snapshot(units) => units[start..end].iter().copied().eq(needle.units()),
        }
    }
}

/// Split on a primitive string separator, including surrogate halves and
/// an empty separator. The limit is the already-coerced `ToUint32` limit.
#[must_use = "Use the split JavaScript strings"]
pub fn split(text: JsStr<'_>, separator: JsStr<'_>, limit: u32) -> Vec<JsString> {
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    if limit == 0 {
        return Vec::new();
    }
    if separator.is_empty() {
        return text
            .units()
            .take(limit)
            .map(|unit| JsString::from_utf16([unit]))
            .collect();
    }
    if let (Some(text), Some(separator)) = (text.as_utf8(), separator.as_utf8()) {
        return text
            .split(separator)
            .take(limit)
            .map(JsString::from)
            .collect();
    }
    let units: Vec<_> = text.units().collect();
    let separator: Vec<_> = separator.units().collect();
    let pattern = UnitPattern::new(&separator);
    let mut previous = 0;
    let mut result = Vec::new();
    for index in pattern.matches(units.iter().copied(), false) {
        result.push(JsString::from_utf16(units[previous..index].iter().copied()));
        if result.len() == limit {
            return result;
        }
        previous = index + separator.len();
    }
    result.push(JsString::from_utf16(units[previous..].iter().copied()));
    result
}

impl<'a> From<&'a str> for JsStr<'a> {
    fn from(text: &'a str) -> Self {
        Self::from_utf8(text)
    }
}
impl<'a> From<&'a String> for JsStr<'a> {
    fn from(text: &'a String) -> Self {
        Self::from_utf8(text)
    }
}
impl<'a> From<&'a JsString> for JsStr<'a> {
    fn from(text: &'a JsString) -> Self {
        text.view()
    }
}
impl PartialEq<str> for JsStr<'_> {
    fn eq(&self, other: &str) -> bool {
        self.as_wtf8() == other.as_bytes()
    }
}
impl PartialEq<&str> for JsStr<'_> {
    fn eq(&self, other: &&str) -> bool {
        self == *other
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

    #[must_use = "Use the canonical byte length for storage accounting"]
    pub const fn len_bytes(&self) -> usize {
        self.view().as_wtf8().len()
    }

    #[must_use = "Use the ECMAScript code-unit length"]
    pub const fn len_utf16(&self) -> usize {
        self.metadata.units
    }

    #[must_use = "Use the emptiness test"]
    pub const fn is_empty(&self) -> bool {
        self.metadata.units == 0
    }

    #[must_use = "Use the UTF-8 view only if every code point is representable"]
    pub fn as_utf8(&self) -> Option<&str> {
        self.view().as_utf8()
    }

    pub fn units(&self) -> impl Iterator<Item = u16> + Clone + '_ {
        self.view().units()
    }

    /// # Errors
    /// Returns the original string if it contains an unpaired surrogate.
    pub fn into_utf8(self) -> Result<String, Self> {
        match self.storage {
            Storage::Utf8(text) => Ok(text),
            Storage::Wtf8(bytes) => match String::from_utf8(bytes) {
                Ok(text) => Ok(text),
                Err(error) => Err(Self {
                    storage: Storage::Wtf8(error.into_bytes()),
                    metadata: self.metadata,
                }),
            },
        }
    }

    /// Append without copying existing storage. Only the canonical seam
    /// may change. The UTF-8 fast path remains a native String append;
    /// after a surrogate append the byte storage can also hold valid UTF-8.
    pub fn append(&mut self, other: JsStr<'_>) {
        if other.is_empty() {
            return;
        }
        if let Storage::Utf8(text) = &mut self.storage
            && let Some(suffix) = other.as_utf8()
        {
            text.push_str(suffix);
            self.metadata.append(other.metadata, false);
            return;
        }
        let bytes = match &mut self.storage {
            Storage::Utf8(text) => core::mem::take(text).into_bytes(),
            Storage::Wtf8(bytes) => core::mem::take(bytes),
        };
        let mut builder = Builder {
            bytes,
            metadata: self.metadata,
        };
        builder.push_str(other);
        self.storage = Storage::Wtf8(builder.bytes);
        self.metadata = builder.metadata;
    }

    #[must_use = "Concatenation returns a new string without mutating its operands"]
    pub fn concat(&self, other: JsStr<'_>) -> Self {
        let mut result = self.clone();
        result.append(other);
        result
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
impl PartialEq<str> for JsString {
    fn eq(&self, other: &str) -> bool {
        self.view().as_wtf8() == other.as_bytes()
    }
}
impl PartialEq<&str> for JsString {
    fn eq(&self, other: &&str) -> bool {
        self == *other
    }
}

// Canonical byte equality and hashing agree with [u8], allowing borrowed
// lookup in hash maps of owned JS property names without allocation.
impl core::borrow::Borrow<[u8]> for JsString {
    fn borrow(&self) -> &[u8] {
        self.view().as_wtf8()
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

impl Metadata {
    const fn append(&mut self, other: Self, merged: bool) {
        self.units += other.units;
        self.ascii &= other.ascii;
        self.surrogates += other.surrogates;
        if merged {
            self.surrogates -= 2;
        }
    }
}

/// Append canonical bytes, coalescing a high/low surrogate pair at the seam.
fn append_encoded(bytes: &mut Vec<u8>, mut suffix: &[u8]) -> bool {
    let merged = if let Some(tail) = bytes.len().checked_sub(3)
        && let Some((first, 3)) = decode(&bytes[tail..])
        && high(first)
        && let Some((second, width)) = decode(suffix)
        && low(second)
        && let Some(point) =
            char::from_u32(0x0001_0000 + ((first - 0xd800) << 10) + second - 0xdc00)
    {
        bytes.truncate(tail);
        bytes.extend_from_slice(point.encode_utf8(&mut [0; 4]).as_bytes());
        suffix = &suffix[width..];
        true
    } else {
        false
    };
    bytes.extend_from_slice(suffix);
    merged
}

/// Canonicalizing UTF-16 builder. Adjacent surrogate halves are combined
/// across both unit and string appends.
pub struct Builder {
    bytes: Vec<u8>,
    metadata: Metadata,
}

impl Default for Builder {
    fn default() -> Self {
        Self::new()
    }
}

impl Builder {
    #[must_use = "Use the empty canonical builder"]
    pub const fn new() -> Self {
        Self {
            bytes: Vec::new(),
            metadata: Metadata::EMPTY,
        }
    }

    pub fn push_unit(&mut self, unit: u16) {
        let point = u32::from(unit);
        if let Some(character) = char::from_u32(point) {
            self.bytes
                .extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
            self.metadata.append(
                Metadata {
                    units: 1,
                    ascii: unit < 0x80,
                    surrogates: 0,
                },
                false,
            );
        } else {
            // A u16 non-scalar is necessarily a surrogate. Its three-byte
            // generalized UTF-8 encoding always fits these byte fields.
            let parts = [
                0xe0 | (unit >> 12),
                0x80 | ((unit >> 6) & 63),
                0x80 | (unit & 63),
            ]
            .map(|part| part.to_le_bytes()[0]);
            let merged = append_encoded(&mut self.bytes, &parts);
            self.metadata.append(
                Metadata {
                    units: 1,
                    ascii: false,
                    surrogates: 1,
                },
                merged,
            );
        }
    }

    pub fn push_str(&mut self, text: JsStr<'_>) {
        let merged = append_encoded(&mut self.bytes, text.as_wtf8());
        self.metadata.append(text.metadata, merged);
    }

    #[must_use = "Use the completed canonical string"]
    pub fn finish(self) -> JsString {
        let storage = if self.metadata.surrogates == 0 {
            match String::from_utf8(self.bytes) {
                Ok(text) => Storage::Utf8(text),
                Err(error) => Storage::Wtf8(error.into_bytes()),
            }
        } else {
            Storage::Wtf8(self.bytes)
        };
        JsString {
            storage,
            metadata: self.metadata,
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
