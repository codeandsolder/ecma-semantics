mod binary16;
pub use binary16::{from_binary16, to_binary16};

/// Convert an integer into the JavaScript Number domain. Precision loss above
/// 2^53 is intentional here: JavaScript itself stores the value as IEEE-754 f64.
#[expect(
    clippy::cast_precision_loss,
    reason = "JavaScript Number semantics intentionally round integers through IEEE-754 f64"
)]
#[must_use = "Use the rounded ECMAScript number"]
pub const fn js_number_from_u64(value: u64) -> f64 {
    value as f64
}

/// Signed counterpart; rounding is intentional JavaScript Number semantics.
#[expect(
    clippy::cast_precision_loss,
    reason = "JavaScript Number semantics intentionally round integers through IEEE-754 f64"
)]
#[must_use = "Use the rounded ECMAScript number"]
pub const fn js_number_from_i64(value: i64) -> f64 {
    value as f64
}

/// ECMAScript strict numeric equality without approximate float comparisons.
///
/// Equal finite or infinite IEEE-754 encodings compare equal, either signed
/// zero compares equal to the other, and NaN never compares equal (even when
/// its payload bits happen to match). This is *not* SameValue/Object.is.
#[must_use = "Use the comparison result with ECMAScript number equality semantics"]
pub const fn js_number_equal(left: f64, right: f64) -> bool {
    const ABS_MASK: u64 = 0x7fff_ffff_ffff_ffff;
    if left.is_nan() || right.is_nan() {
        return false;
    }
    let left_bits = left.to_bits();
    let right_bits = right.to_bits();
    left_bits == right_bits || ((left_bits & ABS_MASK) == 0 && (right_bits & ABS_MASK) == 0)
}

// Round a retained integer significand using the next bit and the OR of
// all remaining discarded bits. Shared by numeric format conversions.
pub(crate) const fn round_significand(significand: u64, halfway: bool, sticky: bool) -> u64 {
    if halfway && (sticky || significand & 1 != 0) {
        significand + 1
    } else {
        significand
    }
}

/// The engine-independent cases of ECMAScript `Number::exponentiate`.
///
/// ECMA-262 6.1.6.1.3 specifies exact exceptional results but leaves
/// ordinary finite nonzero powers implementation-approximated. An exact
/// mathematical answer, even when representable, is not a proof that every
/// JavaScript implementation returns that particular IEEE-754 encoding.
///
/// Return `None` rather than importing the host libm approximation into a
/// portable JavaScript rewrite.
#[must_use = "Use the result only when exponentiation has engine-independent semantics"]
pub fn js_number_exponentiate(base: f64, exponent: f64) -> Option<f64> {
    if exponent.is_nan() {
        return Some(f64::NAN);
    }
    if exponent == 0.0 {
        return Some(1.0);
    }
    if base.is_nan() {
        return Some(f64::NAN);
    }
    if base == 0.0 || base.is_infinite() {
        let odd = js_number_equal(exponent % 2.0, 1.0) || js_number_equal(exponent % 2.0, -1.0);
        let magnitude = if base.is_infinite() == (exponent > 0.0) {
            f64::INFINITY
        } else {
            0.0
        };
        return Some(if base.is_sign_negative() && odd {
            -magnitude
        } else {
            magnitude
        });
    }
    if exponent.is_infinite() {
        if js_number_equal(base.abs(), 1.0) {
            return Some(f64::NAN);
        }
        return Some(if (base.abs() > 1.0) == exponent.is_sign_positive() {
            f64::INFINITY
        } else {
            0.0
        });
    }
    if base < 0.0 && exponent.fract() != 0.0 {
        return Some(f64::NAN);
    }
    None
}

#[must_use = "Use the integer only when conversion is exact"]
pub fn exact_u64(value: f64) -> Option<u64> {
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    if value == 0.0 {
        return Some(0);
    }

    let bits = value.to_bits();
    let exponent_bits = u16::try_from((bits >> 52) & 0x07ff).ok()?;
    let exponent = i32::from(exponent_bits) - 1023;
    if !(0..=63).contains(&exponent) {
        return None;
    }

    let significand = (bits & ((1_u64 << 52) - 1)) | (1_u64 << 52);
    if exponent >= 52 {
        significand.checked_shl(u32::try_from(exponent - 52).ok()?)
    } else {
        let shift = u32::try_from(52 - exponent).ok()?;
        let fractional_mask = (1_u64 << shift) - 1;
        (significand & fractional_mask == 0).then_some(significand >> shift)
    }
}

#[must_use = "Use the integer only when conversion is exact"]
pub fn exact_i64(value: f64) -> Option<i64> {
    if value == 0.0 {
        return Some(0);
    }
    let negative = value.is_sign_negative();
    let magnitude = exact_u64(value.abs())?;
    if negative {
        if magnitude == 1_u64 << 63 {
            Some(i64::MIN)
        } else {
            i64::try_from(magnitude).ok()?.checked_neg()
        }
    } else {
        i64::try_from(magnitude).ok()
    }
}

#[must_use = "Use the integer only when conversion is exact"]
pub fn exact_u32(value: f64) -> Option<u32> {
    u32::try_from(exact_u64(value)?).ok()
}

#[must_use = "Use the integer only when conversion is exact"]
pub fn exact_usize(value: f64) -> Option<usize> {
    usize::try_from(exact_u64(value)?).ok()
}

/// ECMAScript whitespace, including line terminators. Not Rust's Unicode
/// `White_Space` property (which includes U+0085 and excludes U+FEFF).
#[must_use = "Use the ECMAScript whitespace classification"]
pub const fn is_js_whitespace(c: char) -> bool {
    matches!(c, '\u{0009}'..='\u{000d}' | ' ' | '\u{00a0}' | '\u{1680}' |
        '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' |
        '\u{205f}' | '\u{3000}' | '\u{feff}')
}

/// `ToIntegerOrInfinity` collapses NaN and both zeros to the mathematical zero.
#[must_use = "Use the converted mathematical integer or infinity"]
pub const fn to_integer_or_infinity(n: f64) -> f64 {
    let integer = n.trunc();
    if integer.is_nan() || integer == 0.0 {
        0.0
    } else {
        integer
    }
}

/// `ToUint32`, including finite values too large for any Rust integer cast.
#[expect(
    clippy::cast_possible_truncation,
    reason = "The truncated remainder is an integral value in the u32 range"
)]
#[expect(
    clippy::cast_sign_loss,
    reason = "Negative remainders are normalized into the u32 range"
)]
#[must_use = "Use the modulo 2^32 conversion"]
pub fn to_uint32(n: f64) -> u32 {
    if !n.is_finite() {
        return 0;
    }
    let remainder = n.trunc() % 4_294_967_296.0;
    (if remainder < 0.0 {
        remainder + 4_294_967_296.0
    } else {
        remainder
    }) as u32
}

#[must_use = "Use the signed modulo 2^32 conversion"]
pub fn to_int32(n: f64) -> i32 {
    i32::from_ne_bytes(to_uint32(n).to_ne_bytes())
}

#[must_use = "Use the clamped ECMAScript length"]
pub fn to_length(n: f64) -> u64 {
    exact_u64(to_integer_or_infinity(n).clamp(0.0, 9_007_199_254_740_991.0)).unwrap_or_default()
}

/// `Uint8ClampedArray` conversion: clamp and round ties to even.
#[expect(
    clippy::cast_possible_truncation,
    reason = "Clamped nearest-even integer is in the u8 range"
)]
#[expect(clippy::cast_sign_loss, reason = "The clamped value is nonnegative")]
#[must_use = "Use the clamped byte"]
pub const fn to_uint8_clamp(value: f64) -> u8 {
    if value.is_nan() {
        0
    } else {
        value.clamp(0.0, 255.0).round_ties_even() as u8
    }
}

/// Convert a complete `StringNumericLiteral`, not a prefix or source token.
/// Invalid syntax is NaN, including lone surrogates.
/// # Errors
/// Returns an implementation-dependent result if the selected backend cannot
/// establish the decimal conversion.
pub fn string_to_number(
    text: crate::JsStr<'_>,
    backend: &impl crate::MathBackend,
) -> crate::Eval<f64> {
    let Some(text) = text.as_utf8() else {
        return Ok(f64::NAN);
    };
    let text = text.trim_matches(is_js_whitespace);
    match text {
        "" => return Ok(0.0),
        "Infinity" | "+Infinity" => return Ok(f64::INFINITY),
        "-Infinity" => return Ok(f64::NEG_INFINITY),
        _ => {}
    }
    if let Some((radix, digits)) = radix_prefix(text) {
        return Ok(nondecimal_number(digits, radix));
    }
    if decimal_prefix(text.as_bytes()) != text.len() {
        return Ok(f64::NAN);
    }
    backend.decimal(text, DecimalRounding::Literal)
}

/// Distinguish the two decimal rounding permissions in ECMA-262.
/// Literal covers `StringNumericValue` (including `parseFloat`); `IntegerPrefix`
/// covers `parseInt` with radix 10.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecimalRounding {
    Literal,
    IntegerPrefix,
}

fn signed_text(text: &str) -> (bool, &str) {
    (
        text.starts_with('-'),
        text.strip_prefix(['+', '-']).unwrap_or(text),
    )
}

/// Round a validated decimal using the host's nearest-even binary64 parser.
/// No grammar recognition or prefix truncation is performed here.
#[must_use = "Use the nearest-even result"]
pub fn native_decimal(text: &str) -> f64 {
    text.parse().unwrap_or(f64::NAN)
}

/// Decide whether all spec-permitted decimal rounding choices agree.
///
/// The endpoint representation is bounded: 20 significant digits and one
/// exponent, regardless of input length. Zero-only suffixes introduce
/// no additional significant digits.
/// # Errors
/// Returns `ImplementationDependent` when the endpoint conversions differ.
pub fn portable_decimal(text: &str, rounding: DecimalRounding) -> crate::Eval<f64> {
    if text.len() <= 20 {
        return Ok(native_decimal(text));
    }
    if decimal_prefix(text.as_bytes()) != text.len() {
        return Ok(f64::NAN);
    }
    let (negative, unsigned) = signed_text(text);
    let (mantissa, exponent) = unsigned.split_once(['e', 'E']).unwrap_or((unsigned, "0"));
    let exponent = exponent.parse::<i64>().unwrap_or_else(|_| {
        if exponent.starts_with('-') {
            i64::MIN
        } else {
            i64::MAX
        }
    });
    let mut coefficient = 0u128;
    let mut digits = 0usize;
    let mut fractional = 0usize;
    let mut after_dot = false;
    let mut discarded_nonzero = false;
    for byte in mantissa.bytes() {
        if byte == b'.' {
            after_dot = true;
            continue;
        }
        fractional += usize::from(after_dot);
        let digit = byte - b'0';
        if digits == 0 && digit == 0 {
            continue;
        }
        digits += 1;
        if digits <= 20 {
            coefficient = coefficient * 10 + u128::from(digit);
        } else {
            discarded_nonzero |= digit != 0;
        }
    }
    if !discarded_nonzero {
        return Ok(native_decimal(text));
    }
    let omitted = i64::try_from(digits.saturating_sub(20)).unwrap_or(i64::MAX);
    let fractional = i64::try_from(fractional).unwrap_or(i64::MAX);
    let scale = exponent.saturating_add(omitted.saturating_sub(fractional));
    let signed = |value: f64| if negative { -value } else { value };
    let lower = signed(native_decimal(&format!("{coefficient}e{scale}")));
    let upper = match rounding {
        DecimalRounding::Literal => signed(native_decimal(&format!("{}e{scale}", coefficient + 1))),
        DecimalRounding::IntegerPrefix => native_decimal(text),
    };
    if lower.to_bits() == upper.to_bits() {
        Ok(lower)
    } else {
        Err(crate::EvalError::ImplementationDependent)
    }
}

/// Remove ECMAScript leading whitespace without requiring well-formed UTF-8.
/// Numeric prefixes are ASCII, but their trailing characters may contain
/// arbitrary UTF-16 code units.
fn leading_numeric_bytes(text: crate::JsStr<'_>) -> &[u8] {
    let leading = text
        .code_points()
        .map_while(char::from_u32)
        .take_while(|&point| is_js_whitespace(point))
        .map(char::len_utf8)
        .sum::<usize>();
    &text.as_wtf8()[leading..]
}

/// Parse the maximal decimal prefix, including signed Infinity.
/// # Errors
/// Returns an implementation-dependent result when permitted rounding differs.
pub fn parse_float(text: crate::JsStr<'_>, backend: &impl crate::MathBackend) -> crate::Eval<f64> {
    let bytes = leading_numeric_bytes(text);
    if bytes.starts_with(b"Infinity") || bytes.starts_with(b"+Infinity") {
        return Ok(f64::INFINITY);
    }
    if bytes.starts_with(b"-Infinity") {
        return Ok(f64::NEG_INFINITY);
    }
    let end = decimal_prefix(bytes);
    if end == 0 {
        return Ok(f64::NAN);
    }
    let Some(literal) = core::str::from_utf8(&bytes[..end]).ok() else {
        return Ok(f64::NAN);
    };
    backend.decimal(literal, DecimalRounding::Literal)
}

/// Parse the maximal integer prefix. The radix is the already-coerced `ToInt32`
/// value; zero requests inference. No accumulator overflow changes the prefix.
/// # Errors
/// Returns an implementation-dependent result when the backend cannot prove
/// the integer conversion.
pub fn parse_int(
    text: crate::JsStr<'_>,
    radix: i32,
    backend: &impl crate::MathBackend,
) -> crate::Eval<f64> {
    let bytes = leading_numeric_bytes(text);
    let (negative, bytes) = match bytes.first() {
        Some(b'-') => (true, &bytes[1..]),
        Some(b'+') => (false, &bytes[1..]),
        _ => (false, bytes),
    };
    let (radix, bytes) = match radix {
        0 | 16 if bytes.starts_with(b"0x") || bytes.starts_with(b"0X") => (16, &bytes[2..]),
        0 => (10, bytes),
        2..=36 => (u32::try_from(radix).unwrap_or_default(), bytes),
        _ => return Ok(f64::NAN),
    };
    let count = bytes
        .iter()
        .take_while(|&&byte| char::from(byte).is_digit(radix))
        .count();
    if count == 0 {
        return Ok(f64::NAN);
    }
    let Some(digits) = core::str::from_utf8(&bytes[..count]).ok() else {
        return Ok(f64::NAN);
    };
    let value = match radix {
        2 | 4 | 8 | 16 | 32 => nondecimal_number(digits, radix),
        10 => backend.decimal(digits, DecimalRounding::IntegerPrefix)?,
        _ => backend.nonstandard_integer(digits, radix)?,
    };
    Ok(if negative { -value } else { value })
}

/// Correctly rounded integer for any validated radix. Bound temporary storage
/// to the range of finite binary64 values, not the length of the input.
#[must_use = "Use the rounded integer"]
pub fn native_radix_integer(digits: &str, radix: u32) -> f64 {
    use num_traits::ToPrimitive as _;
    if !(2..=36).contains(&radix)
        || digits.is_empty()
        || !digits.bytes().all(|byte| char::from(byte).is_digit(radix))
    {
        return f64::NAN;
    }
    let mut value = num_bigint::BigUint::ZERO;
    for byte in digits.trim_start_matches('0').bytes() {
        let Some(digit) = char::from(byte).to_digit(radix) else {
            return f64::NAN;
        };
        value *= radix;
        value += digit;
        if value.bits() > 1024 {
            return f64::INFINITY;
        }
    }
    value.to_f64().unwrap_or(f64::INFINITY)
}

pub(crate) fn radix_prefix(text: &str) -> Option<(u32, &str)> {
    let radix = match text.as_bytes() {
        [b'0', b'x' | b'X', ..] => 16,
        [b'0', b'o' | b'O', ..] => 8,
        [b'0', b'b' | b'B', ..] => 2,
        _ => return None,
    };
    Some((radix, &text[2..]))
}

// Keep the leading 54 bits and a sticky bit. This is equivalent to rounding
// the entire integer to nearest, ties-to-even, but uses constant space.
fn nondecimal_number(digits: &str, radix: u32) -> f64 {
    if digits.is_empty() {
        return f64::NAN;
    }
    let width = radix.ilog2();
    let mut leading = 0u64;
    let mut count = 0u32;
    let mut sticky = false;
    for byte in digits.bytes() {
        let Some(digit) = char::from(byte).to_digit(radix) else {
            return f64::NAN;
        };
        for bit in (0..width).rev() {
            let one = (digit >> bit) & 1;
            if count == 0 && one == 0 {
                continue;
            }
            count = count.saturating_add(1);
            if count <= 54 {
                leading = (leading << 1) | u64::from(one);
            } else {
                sticky |= one != 0;
            }
        }
    }
    if count <= 53 {
        return js_number_from_u64(leading);
    }
    if count > 1024 {
        return f64::INFINITY;
    }
    let significand = round_significand(leading >> 1, leading & 1 != 0, sticky);
    js_number_from_u64(significand) * 2.0_f64.powi(i32::try_from(count - 53).unwrap_or_default())
}

// Longest complete StrDecimalLiteral prefix (excluding Infinity).
// An incomplete exponent is not part of that prefix.
fn decimal_prefix(bytes: &[u8]) -> usize {
    let sign = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let integer = bytes[sign..]
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    let mut end = sign + integer;
    let fraction = if bytes.get(end) == Some(&b'.') {
        end += 1;
        let fraction = bytes[end..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        end += fraction;
        fraction
    } else {
        0
    };
    if integer + fraction == 0 {
        return 0;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let mut start = end + 1;
        start += usize::from(matches!(bytes.get(start), Some(b'+' | b'-')));
        let digits = bytes[start..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        if digits != 0 {
            end = start + digits;
        }
    }
    end
}

/// ECMAScript shortest decimal formatting, not Rust Display or source rendering.
#[must_use = "Use the ECMAScript decimal rendering"]
pub fn number_to_string(number: f64) -> String {
    zmij_ecma::Buffer::new().format(number).to_owned()
}

#[must_use = "Use the index only if its spelling is canonical"]
pub fn canonical_array_index(key: crate::JsStr<'_>) -> Option<u32> {
    let key = key.as_utf8()?;
    match key.as_bytes() {
        [b'0'] => Some(0),
        [b'1'..=b'9', ..] if key.len() <= 10 && key.bytes().all(|byte| byte.is_ascii_digit()) => {
            key.parse::<u32>().ok().filter(|&index| index != u32::MAX)
        }
        _ => None,
    }
}

/// `CanonicalNumericIndexString` is different from an array index. It includes
/// "-0", NaN and infinities, whose validity is decided by the typed array.
/// # Errors
/// Propagates an implementation-dependent number conversion.
pub fn canonical_numeric_index(
    key: crate::JsStr<'_>,
    backend: &impl crate::MathBackend,
) -> crate::Eval<Option<f64>> {
    let Some(text) = key.as_utf8() else {
        return Ok(None);
    };
    if text == "-0" {
        return Ok(Some(-0.0));
    }
    let number = string_to_number(key, backend)?;
    Ok((number_to_string(number) == text).then_some(number))
}

#[cfg(test)]
mod tests {
    use super::{
        exact_i64, exact_u32, exact_u64, exact_usize, js_number_equal, js_number_exponentiate,
    };

    #[test]
    fn js_number_equality_preserves_signed_zero_and_nan_rules() {
        assert!(js_number_equal(-0.0, 0.0));
        assert!(js_number_equal(f64::INFINITY, f64::INFINITY));
        assert!(!js_number_equal(f64::INFINITY, f64::NEG_INFINITY));
        assert!(!js_number_equal(f64::NAN, f64::NAN));
        assert!(!js_number_equal(
            f64::from_bits(0x7ff8_0000_0000_0001),
            f64::from_bits(0x7ff8_0000_0000_0001)
        ));
        assert!(js_number_equal(42.0, 42.0));
        assert!(!js_number_equal(42.0, 42.000_000_000_000_01));
    }

    #[test]
    fn exponentiation_preserves_ecmascript_exceptional_values() {
        let cases = [
            (1.0, f64::NAN, f64::NAN),
            (-1.0, f64::INFINITY, f64::NAN),
            (1.0, f64::NEG_INFINITY, f64::NAN),
            (0.0, f64::NAN, f64::NAN),
            (f64::NAN, -0.0, 1.0),
            (f64::NAN, 2.0, f64::NAN),
            (-0.0, 3.0, -0.0),
            (-0.0, -3.0, f64::NEG_INFINITY),
            (-0.0, 2.0, 0.0),
            (-0.0, -2.0, f64::INFINITY),
            (-0.0, f64::NEG_INFINITY, f64::INFINITY),
            (0.0, -0.5, f64::INFINITY),
            (f64::NEG_INFINITY, 3.0, f64::NEG_INFINITY),
            (f64::NEG_INFINITY, -3.0, -0.0),
            (f64::NEG_INFINITY, 2.0, f64::INFINITY),
            (f64::NEG_INFINITY, -2.0, 0.0),
            (f64::NEG_INFINITY, f64::INFINITY, f64::INFINITY),
            (f64::INFINITY, -0.5, 0.0),
            (-0.0, 9_007_199_254_740_991.0, -0.0),
            (-0.0, 9_007_199_254_740_992.0, 0.0),
            (2.0, f64::INFINITY, f64::INFINITY),
            (2.0, f64::NEG_INFINITY, 0.0),
            (0.5, f64::INFINITY, 0.0),
            (0.5, f64::NEG_INFINITY, f64::INFINITY),
            (-2.0, 0.5, f64::NAN),
        ];
        for (base, exponent, expected) in cases {
            assert!(
                js_number_exponentiate(base, exponent).is_some_and(|actual| {
                    if expected.is_nan() {
                        actual.is_nan()
                    } else {
                        actual.to_bits() == expected.to_bits()
                    }
                }),
                "{base:?} ** {exponent:?} must yield {expected:?}"
            );
        }
    }

    #[test]
    fn exponentiation_does_not_guess_implementation_approximated_values() {
        for (base, exponent) in [(2.0, 1.5), (-2.0, 3.0), (1.0, 2.0), (2.0, 1.0), (0.5, -2.0)] {
            assert!(js_number_exponentiate(base, exponent).is_none());
        }
    }

    #[test]
    fn exact_unsigned_conversions_reject_fractional_and_out_of_range_values() {
        assert_eq!(exact_u64(42.0), Some(42));
        assert_eq!(exact_u64(42.5), None);
        assert_eq!(exact_u64(-1.0), None);
        assert_eq!(exact_u64(18_446_744_073_709_551_616.0), None);
        assert_eq!(exact_u32(4_294_967_295.0), Some(u32::MAX));
        assert_eq!(exact_u32(4_294_967_296.0), None);
        assert_eq!(exact_usize(7.0), Some(7));
    }

    #[test]
    fn exact_signed_conversion_handles_i64_min_without_saturation() {
        assert_eq!(exact_i64(-9_223_372_036_854_775_808.0), Some(i64::MIN));
        assert_eq!(exact_i64(9_223_372_036_854_775_808.0), None);
        assert_eq!(exact_i64(-42.0), Some(-42));
        assert_eq!(exact_i64(-42.5), None);
        assert_eq!(exact_i64(f64::NAN), None);
    }
}
