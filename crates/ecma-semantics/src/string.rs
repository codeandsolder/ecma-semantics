//! String intrinsic algorithms after receiver and argument coercion.
//! Callers must establish intrinsic identity and handle object coercion.
use crate::{Eval, EvalError, JsError, JsStr, JsString, UnitView, number};
mod call;
pub use call::Method;

fn clamped_index(position: f64, length: usize) -> usize {
    let n = number::to_integer_or_infinity(position);
    if n <= 0.0 {
        return 0;
    }
    number::exact_usize(n).map_or(length, |value| value.min(length))
}

fn relative_index(position: f64, length: usize) -> usize {
    let n = number::to_integer_or_infinity(position);
    if n < 0.0 {
        number::exact_usize(-n).map_or(0, |value| length.saturating_sub(value))
    } else {
        clamped_index(n, length)
    }
}

fn integer_index(index: f64) -> Option<usize> {
    number::exact_usize(number::to_integer_or_infinity(index))
}

fn unit_string(unit: u16) -> JsString {
    JsString::from_utf16([unit])
}

#[must_use = "Use the single-unit string or empty string"]
pub fn char_at(text: UnitView<'_>, index: f64) -> JsString {
    integer_index(index)
        .and_then(|index| text.unit_at(index))
        .map_or_else(JsString::new, unit_string)
}

#[must_use = "Use the numeric code unit or NaN"]
pub fn char_code_at(text: UnitView<'_>, index: f64) -> f64 {
    integer_index(index)
        .and_then(|index| text.unit_at(index))
        .map_or(f64::NAN, f64::from)
}

#[must_use = "Use the code point if the index is in bounds"]
pub fn code_point_at(text: UnitView<'_>, index: f64) -> Option<u32> {
    text.code_point_at(integer_index(index)?)
}

#[must_use = "Use the relative unit, or undefined if out of bounds"]
pub fn at(text: UnitView<'_>, index: f64) -> Option<JsString> {
    let index = number::to_integer_or_infinity(index);
    let absolute = if index < 0.0 {
        text.len_utf16().checked_sub(number::exact_usize(-index)?)?
    } else {
        number::exact_usize(index)?
    };
    text.unit_at(absolute).map(unit_string)
}

/// Resolve the range before allocation, so a caller can admit its cost.
#[must_use = "Use the normalized UTF-16 slice range"]
pub fn slice_range(length: usize, start: f64, end: Option<f64>) -> core::ops::Range<usize> {
    let start = relative_index(start, length);
    let end = end
        .map_or(length, |end| relative_index(end, length))
        .max(start);
    start..end
}

#[must_use = "Use the sliced string"]
pub fn slice(text: UnitView<'_>, start: f64, end: Option<f64>) -> JsString {
    text.slice(slice_range(text.len_utf16(), start, end))
        .unwrap_or_default()
}

#[must_use = "Use the normalized UTF-16 substring range"]
pub fn substring_range(length: usize, start: f64, end: Option<f64>) -> core::ops::Range<usize> {
    let start = clamped_index(start, length);
    let end = end.map_or(length, |end| clamped_index(end, length));
    start.min(end)..start.max(end)
}

#[must_use = "Use the substring"]
pub fn substring(text: UnitView<'_>, start: f64, end: Option<f64>) -> JsString {
    text.slice(substring_range(text.len_utf16(), start, end))
        .unwrap_or_default()
}

#[must_use = "Use the normalized Annex B substr range"]
pub fn substr_range(length: usize, start: f64, count: Option<f64>) -> core::ops::Range<usize> {
    let start = relative_index(start, length);
    let count = count.map_or(length - start, |count| clamped_index(count, length - start));
    start..start + count
}

#[must_use = "Use the legacy substr result"]
pub fn substr(text: UnitView<'_>, start: f64, count: Option<f64>) -> JsString {
    text.slice(substr_range(text.len_utf16(), start, count))
        .unwrap_or_default()
}

#[must_use = "Use the matching unit index"]
pub fn index_of(text: UnitView<'_>, needle: JsStr<'_>, position: f64) -> Option<usize> {
    text.find(needle, clamped_index(position, text.len_utf16()))
}

#[must_use = "Use the last matching unit index"]
pub fn last_index_of(
    text: UnitView<'_>,
    needle: JsStr<'_>,
    position: Option<f64>,
) -> Option<usize> {
    let position = position
        .filter(|position| !position.is_nan())
        .unwrap_or(f64::INFINITY);
    text.rfind(needle, clamped_index(position, text.len_utf16()))
}

#[must_use = "Use the exact prefix match"]
pub fn starts_with(text: UnitView<'_>, needle: JsStr<'_>, position: f64) -> bool {
    text.matches_at(needle, clamped_index(position, text.len_utf16()))
}

#[must_use = "Use the exact suffix match"]
pub fn ends_with(text: UnitView<'_>, needle: JsStr<'_>, end: Option<f64>) -> bool {
    let length = text.len_utf16();
    let end = end.map_or(length, |end| clamped_index(end, length));
    end.checked_sub(needle.len_utf16())
        .is_some_and(|start| text.matches_at(needle, start))
}

#[must_use = "Use the exact inclusion result"]
pub fn includes(text: UnitView<'_>, needle: JsStr<'_>, position: f64) -> bool {
    index_of(text, needle, position).is_some()
}

#[must_use = "Use the resulting lossless JavaScript string"]
pub fn from_char_code(numbers: impl IntoIterator<Item = f64>) -> JsString {
    JsString::from_utf16(numbers.into_iter().map(|number| {
        let bytes = number::to_uint32(number).to_le_bytes();
        u16::from_le_bytes([bytes[0], bytes[1]])
    }))
}

/// Construct a string from already-coerced integral code points.
///
/// Surrogate code points are allowed; adjacent high/low units canonicalize.
///
/// # Errors
/// Returns `RangeError` for a non-integral or out-of-range code point.
pub fn from_code_point(numbers: impl IntoIterator<Item = f64>) -> Eval<JsString> {
    let mut builder = ecma_string::Builder::new();
    for number in numbers {
        let point = number::exact_u32(number)
            .filter(|&point| point <= 0x10_ffff)
            .ok_or(EvalError::Throws(JsError::RangeError))?;
        if let Ok(unit) = u16::try_from(point) {
            builder.push_unit(unit);
        } else if let Some(ch) = char::from_u32(point) {
            builder.extend(ch.encode_utf16(&mut [0; 2]).iter().copied());
        }
    }
    Ok(builder.finish())
}

/// JSON `QuoteJSONString`. Unlike a Rust JSON serializer, preserve lone
/// surrogates as escaped code units rather than discarding or replacing them.
#[must_use = "Use the escaped JSON string literal"]
pub fn quote_json(text: JsStr<'_>) -> String {
    use core::fmt::Write as _;
    let mut out = String::new();
    out.push('"');
    for point in text.code_points() {
        match point {
            0x22 => out.push_str("\\\""),
            0x5c => out.push_str("\\\\"),
            0x08 => out.push_str("\\b"),
            0x09 => out.push_str("\\t"),
            0x0a => out.push_str("\\n"),
            0x0c => out.push_str("\\f"),
            0x0d => out.push_str("\\r"),
            _ => {
                if let Some(ch) = char::from_u32(point).filter(|ch| *ch >= ' ') {
                    out.push(ch);
                } else {
                    // Formatting into a String is infallible.
                    let _ = write!(out, "\\u{point:04x}");
                }
            }
        }
    }
    out.push('"');
    out
}

/// Decode percent escapes as UTF-8 while preserving any unescaped lone
/// surrogates. Percent-encoded surrogate code points are invalid UTF-8.
/// # Errors
/// Returns a `URIError` for malformed escapes or invalid UTF-8.
pub fn decode_uri_component(text: JsStr<'_>) -> Eval<JsString> {
    let mut builder = ecma_string::Builder::new();
    let mut points = text.code_points().peekable();
    while let Some(point) = points.next() {
        if point != u32::from(b'%') {
            if point <= 0xffff {
                builder.push_unit(
                    u16::try_from(point).map_err(|_| EvalError::Throws(JsError::UriError))?,
                );
            } else if let Some(ch) = char::from_u32(point) {
                builder.extend(ch.encode_utf16(&mut [0; 2]).iter().copied());
            }
            continue;
        }
        let mut bytes = Vec::new();
        loop {
            let digit = |point: Option<u32>| {
                point
                    .and_then(char::from_u32)
                    .and_then(|ch| ch.to_digit(16))
                    .ok_or(EvalError::Throws(JsError::UriError))
            };
            let high = digit(points.next())?;
            let low = digit(points.next())?;
            bytes.push(
                u8::try_from(high * 16 + low).map_err(|_| EvalError::Throws(JsError::UriError))?,
            );
            if points.peek() == Some(&u32::from(b'%')) {
                points.next();
            } else {
                break;
            }
        }
        let decoded =
            core::str::from_utf8(&bytes).map_err(|_| EvalError::Throws(JsError::UriError))?;
        builder.extend(decoded.encode_utf16());
    }
    Ok(builder.finish())
}
