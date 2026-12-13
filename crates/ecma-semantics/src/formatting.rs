//! ECMA-262 decimal Number formatting.
//!
//! The decimal expansion of a finite binary64 value is exact and bounded,
//! even for subnormals.
//! Round that expansion once; formatting an already-rounded float or its
//! shortest representation would lose information.
use crate::{Eval, EvalError, JsError, MathBackend, Primitive, number};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecimalFormat {
    Fixed,
    Exponential,
    Precision,
}

impl DecimalFormat {
    /// Resolve a standard Number method name, not a runtime property read.
    #[must_use = "Use the recognized decimal formatting operation"]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "toFixed" => Some(Self::Fixed),
            "toExponential" => Some(Self::Exponential),
            "toPrecision" => Some(Self::Precision),
            _ => None,
        }
    }

    /// Format an unboxed Number receiver. The caller establishes builtin
    /// identity and evaluates arguments; this method coerces the first argument.
    ///
    /// # Errors
    /// Propagates argument coercion errors and the method-specific `RangeError`.
    pub fn call(
        self,
        value: f64,
        argument: Primitive<'_>,
        backend: &impl MathBackend,
    ) -> Eval<String> {
        let omitted = matches!(argument, Primitive::Undefined);
        if self == Self::Precision && omitted {
            return Ok(number::number_to_string(value));
        }
        let count = number::to_integer_or_infinity(argument.to_number(backend)?);
        if self != Self::Fixed && !value.is_finite() {
            return Ok(number::number_to_string(value));
        }
        let minimum = f64::from(u8::from(self == Self::Precision));
        if !(minimum..=100.0).contains(&count) {
            return Err(EvalError::Throws(JsError::RangeError));
        }
        let count = number::exact_i64(count)
            .and_then(|n| i32::try_from(n).ok())
            .ok_or(EvalError::Throws(JsError::RangeError))?;
        if !value.is_finite() || (self == Self::Fixed && value.abs() >= 1e21) {
            return Ok(number::number_to_string(value));
        }
        let sign = if value < 0.0 { "-" } else { "" };
        let magnitude = value.abs();
        if self == Self::Exponential && omitted {
            let decimal = Decimal::shortest(magnitude)?;
            return Ok(format!("{sign}{}", scientific(&decimal)));
        }
        let decimal = Decimal::exact(magnitude);
        let text = match self {
            Self::Fixed => {
                let digits = round_digits(&decimal.digits, decimal.exponent + 1 + count);
                let point = digit_count(&digits) - count;
                fixed(&digits, point)
            }
            Self::Exponential => scientific(&decimal.round_significant(count + 1)),
            Self::Precision => {
                let rounded = decimal.round_significant(count);
                if rounded.exponent < -6 || rounded.exponent >= count {
                    scientific(&rounded)
                } else {
                    fixed(&rounded.digits, rounded.exponent + 1)
                }
            }
        };
        Ok(format!("{sign}{text}"))
    }
}

/// Nonnegative coefficient digits and exponent of the most significant
/// decimal digit (zero is represented as digits="0", exponent=0).
struct Decimal {
    digits: String,
    exponent: i32,
}

fn digit_count(text: &str) -> i32 {
    // All coefficients originate from binary64 (at most 767 exact digits)
    // or the bounded formatting precision of at most 101 digits.
    i32::try_from(text.len()).unwrap_or(i32::MAX)
}

impl Decimal {
    fn exact(value: f64) -> Self {
        if value == 0.0 {
            return Self {
                digits: "0".into(),
                exponent: 0,
            };
        }
        let bits = value.to_bits();
        let biased = i32::try_from((bits >> 52) & 0x7ff).unwrap_or_default();
        let fraction = bits & ((1 << 52) - 1);
        let (mut significand, mut binary_exponent) = if biased == 0 {
            (fraction, -1074)
        } else {
            (fraction | (1 << 52), biased - 1075)
        };
        // Cancel powers of two before constructing the decimal coefficient.
        let trailing = significand.trailing_zeros();
        significand >>= trailing;
        binary_exponent += i32::try_from(trailing).unwrap_or_default();
        let mut coefficient = num_bigint::BigUint::from(significand);
        let scale = if binary_exponent >= 0 {
            coefficient <<= binary_exponent.unsigned_abs();
            0
        } else {
            coefficient *= num_bigint::BigUint::from(5_u8).pow(binary_exponent.unsigned_abs());
            -binary_exponent
        };
        let digits = coefficient.to_str_radix(10);
        let exponent = digit_count(&digits) - 1 - scale;
        Self { digits, exponent }
    }

    fn shortest(value: f64) -> Eval<Self> {
        if value == 0.0 {
            return Ok(Self {
                digits: "0".into(),
                exponent: 0,
            });
        }
        let text = number::number_to_string(value);
        let (mantissa, exponent) = if let Some((mantissa, exponent)) = text.split_once('e') {
            (
                mantissa,
                exponent
                    .parse::<i32>()
                    .map_err(|_| EvalError::ImplementationDependent)?,
            )
        } else {
            (text.as_str(), 0)
        };
        let before_dot = digit_count(mantissa.split('.').next().unwrap_or_default());
        let digits = mantissa.replace('.', "");
        let significant = digits.trim_start_matches('0');
        let leading_zeros = digit_count(&digits) - digit_count(significant);
        Ok(Self {
            exponent: exponent + before_dot - leading_zeros - 1,
            digits: significant.trim_end_matches('0').to_owned(),
        })
    }

    fn round_significant(self, count: i32) -> Self {
        let mut digits = round_digits(&self.digits, count);
        let mut exponent = self.exponent;
        if digit_count(&digits) > count {
            // Rounding 9.99... to 10.0... moves the decimal exponent.
            digits.pop();
            exponent += 1;
        }
        Self { digits, exponent }
    }
}

// Round at a decimal digit boundary, choosing the greater magnitude at ties.
// For fixed formatting the cut can be before the first significant digit.
fn round_digits(digits: &str, count: i32) -> String {
    if count < 0 {
        return "0".into();
    }
    let count = usize::try_from(count).unwrap_or_default();
    if count >= digits.len() {
        let mut output = digits.to_owned();
        output.extend(core::iter::repeat_n('0', count - digits.len()));
        return output;
    }
    let mut output = digits[..count].to_owned();
    if digits.as_bytes()[count] >= b'5' {
        // Remove a suffix of nines, increment the preceding digit, restore
        // the suffix as zeroes. A carry past the first digit adds one place.
        let carry = output.trim_end_matches('9').len();
        let zeros = count - carry;
        output.truncate(carry);
        if let Some(last) = output.pop() {
            output.push(char::from_u32(u32::from(last) + 1).unwrap_or('0'));
        } else {
            output.push('1');
        }
        output.extend(core::iter::repeat_n('0', zeros));
    }
    if output.is_empty() {
        "0".into()
    } else {
        output
    }
}

fn fixed(digits: &str, point: i32) -> String {
    if point <= 0 {
        let zeros = usize::try_from(point.unsigned_abs()).unwrap_or_default();
        return format!("0.{}{digits}", "0".repeat(zeros));
    }
    let point = usize::try_from(point).unwrap_or_default();
    if point >= digits.len() {
        return format!("{digits}{}", "0".repeat(point - digits.len()));
    }
    format!("{}.{}", &digits[..point], &digits[point..])
}

fn scientific(decimal: &Decimal) -> String {
    let significand = fixed(&decimal.digits, 1);
    format!("{significand}e{:+}", decimal.exponent)
}
