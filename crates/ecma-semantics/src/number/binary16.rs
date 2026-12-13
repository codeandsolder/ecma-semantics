//! Direct binary64/binary16 conversion with round-ties-to-even.
use super::round_significand;

const SIGN: u16 = 0x8000;
const INF: u16 = 0x7c00;

/// Encode a Number in IEEE binary16 without an intermediate binary32 value.
/// NaN payloads are not observable ECMAScript Number semantics.
#[must_use = "Use the binary16 representation"]
pub fn to_binary16(value: f64) -> u16 {
    let bits = value.to_bits();
    let sign = if value.is_sign_negative() { SIGN } else { 0 };
    let exponent = i32::try_from((bits >> 52) & 0x7ff).unwrap_or_default() - 1023;
    if value.is_nan() {
        return 0x7e00;
    }
    if exponent > 15 {
        return sign | INF;
    }
    if exponent < -25 {
        return sign;
    }
    let significand = (bits & ((1_u64 << 52) - 1)) | (1 << 52);
    let shift = if exponent < -14 { 28 - exponent } else { 42 };
    let rounded = round_significand(
        significand >> shift,
        significand & (1 << (shift - 1)) != 0,
        significand & ((1 << (shift - 1)) - 1) != 0,
    );
    // Subnormal carry produces the minimum normal. Normal carry increases
    // the encoded exponent, including the overflow threshold.
    let magnitude = if exponent < -14 {
        rounded
    } else {
        (u64::try_from(exponent + 14).unwrap_or_default() << 10) + rounded
    };
    sign | u16::try_from(magnitude).unwrap_or(INF)
}

/// Decode an IEEE binary16 representation into an ECMAScript Number.
#[must_use = "Use the decoded Number"]
pub fn from_binary16(bits: u16) -> f64 {
    let exponent = u64::from((bits >> 10) & 31);
    let fraction = u64::from(bits & 1023);
    let sign = u64::from(bits & SIGN) << 48;
    match exponent {
        0 => {
            // Every binary16 subnormal is an exact binary64 value.
            let magnitude = f64::from(bits & 1023) * (1.0 / 16_777_216.0);
            f64::from_bits(magnitude.to_bits() | sign)
        }
        31 if fraction != 0 => f64::NAN,
        31 => f64::from_bits(sign | f64::INFINITY.to_bits()),
        _ => f64::from_bits(sign | ((exponent + 1008) << 52) | (fraction << 42)),
    }
}
