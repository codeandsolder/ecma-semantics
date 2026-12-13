use core::cmp::Ordering;
use num_bigint::BigInt;
use num_traits::{FromPrimitive, Signed, ToPrimitive, Zero};

use crate::{JsStr, JsString, number};

/// A symbol identity supplied by the embedding runtime. Compare only values
/// belonging to the same identity domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SymbolId(pub u64);

#[derive(Debug, Clone, Copy)]
pub enum Primitive<'a> {
    Undefined,
    Null,
    Boolean(bool),
    Number(f64),
    BigInt(&'a BigInt),
    String(JsStr<'a>),
    Symbol(SymbolId),
}

#[derive(Debug, Clone)]
pub enum Value {
    Undefined,
    Null,
    Boolean(bool),
    Number(f64),
    BigInt(BigInt),
    String(JsString),
    Symbol(SymbolId),
}

impl Value {
    #[must_use = "Use the borrowed primitive without cloning"]
    pub const fn borrow(&self) -> Primitive<'_> {
        match self {
            Self::Undefined => Primitive::Undefined,
            Self::Null => Primitive::Null,
            Self::Boolean(value) => Primitive::Boolean(*value),
            Self::Number(value) => Primitive::Number(*value),
            Self::BigInt(value) => Primitive::BigInt(value),
            Self::String(value) => Primitive::String(value.view()),
            Self::Symbol(value) => Primitive::Symbol(*value),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::enum_variant_names,
    reason = "Variants name the standard ECMAScript exception classes"
)]
pub enum JsError {
    TypeError,
    RangeError,
    SyntaxError,
    UriError,
}

/// A known JS exception is distinct from an implementation-dependent result
/// or a caller-selected resource limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvalError {
    Throws(JsError),
    ImplementationDependent,
    ResourceLimit,
}

pub type Eval<T> = Result<T, EvalError>;

/// Embedders select limits. Resource exhaustion is not a JS `RangeError`.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_bigint_bits: u64,
    pub max_string_units: usize,
}

impl Limits {
    #[must_use = "Use the caller-selected evaluation limits"]
    pub const fn new(max_bigint_bits: u64, max_string_units: usize) -> Self {
        Self {
            max_bigint_bits,
            max_string_units,
        }
    }

    fn check(self, value: Primitive<'_>) -> Eval<()> {
        match value {
            Primitive::String(text) if text.len_utf16() > self.max_string_units => {
                Err(EvalError::ResourceLimit)
            }
            Primitive::BigInt(value) if value.bits() > self.max_bigint_bits => {
                Err(EvalError::ResourceLimit)
            }
            _ => Ok(()),
        }
    }

    fn bigint(self, value: BigInt) -> Eval<Value> {
        if value.bits() > self.max_bigint_bits {
            return Err(EvalError::ResourceLimit);
        }
        Ok(Value::BigInt(value))
    }
}

/// Caller-selected numeric behavior for implementation-dependent operations.
///
/// No global engine setting is used. Decimal and radix inputs supplied to
/// these methods are syntactically validated by the conversion layer.
pub trait MathBackend {
    /// Approximate an operation after its specification-defined exact cases
    /// have been resolved by the Math dispatcher.
    ///
    /// # Errors
    /// Returns an implementation-dependent result when no approximation profile is selected.
    fn approximate(&self, operation: crate::math::Approximate<'_>) -> Eval<f64>;

    /// Convert a validated decimal literal or integer prefix.
    /// # Errors
    /// Returns an implementation-dependent result when permitted rounding differs.
    fn decimal(&self, literal: &str, rounding: number::DecimalRounding) -> Eval<f64>;

    /// Convert a validated nonstandard radix integer (not a power of two or decimal).
    /// # Errors
    /// Returns an implementation-dependent result if the radix is not portable.
    fn nonstandard_integer(&self, digits: &str, radix: u32) -> Eval<f64>;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Portable;
impl MathBackend for Portable {
    fn approximate(&self, _: crate::math::Approximate<'_>) -> Eval<f64> {
        Err(EvalError::ImplementationDependent)
    }

    fn decimal(&self, literal: &str, rounding: number::DecimalRounding) -> Eval<f64> {
        number::portable_decimal(literal, rounding)
    }

    fn nonstandard_integer(&self, digits: &str, _: u32) -> Eval<f64> {
        // ECMA-262 permits implementation-approximated integers in these radices.
        if digits.bytes().all(|byte| byte == b'0') {
            Ok(0.0)
        } else {
            Err(EvalError::ImplementationDependent)
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Native;
impl MathBackend for Native {
    fn approximate(&self, operation: crate::math::Approximate<'_>) -> Eval<f64> {
        Ok(operation.native())
    }

    fn decimal(&self, literal: &str, _: number::DecimalRounding) -> Eval<f64> {
        Ok(number::native_decimal(literal))
    }

    fn nonstandard_integer(&self, digits: &str, radix: u32) -> Eval<f64> {
        Ok(number::native_radix_integer(digits, radix))
    }
}

impl Primitive<'_> {
    #[must_use = "Use the ECMAScript truthiness result"]
    pub fn truthy(self) -> bool {
        match self {
            Self::Undefined | Self::Null => false,
            Self::Boolean(value) => value,
            Self::Number(value) => value != 0.0 && !value.is_nan(),
            Self::BigInt(value) => !value.is_zero(),
            Self::String(value) => !value.is_empty(),
            Self::Symbol(_) => true,
        }
    }

    /// Abstract `ToNumber` rejects `BigInt`. The Number constructor does not.
    /// # Errors
    /// Returns a `TypeError` for a `BigInt` or Symbol operand, or an implementation-dependent numeric conversion.
    pub fn to_number(self, backend: &impl MathBackend) -> Eval<f64> {
        Ok(match self {
            Self::Undefined => f64::NAN,
            Self::Null => 0.0,
            Self::Boolean(value) => f64::from(u8::from(value)),
            Self::Number(value) => value,
            Self::String(value) => number::string_to_number(value, backend)?,
            Self::BigInt(_) | Self::Symbol(_) => return Err(EvalError::Throws(JsError::TypeError)),
        })
    }

    /// # Errors
    /// Returns a `TypeError` for a Symbol operand or an implementation-dependent numeric conversion.
    pub fn number_constructor(self, backend: &impl MathBackend) -> Eval<f64> {
        if let Self::BigInt(value) = self {
            return Ok(value.to_f64().unwrap_or_else(|| {
                if value.is_negative() {
                    f64::NEG_INFINITY
                } else {
                    f64::INFINITY
                }
            }));
        }
        self.to_number(backend)
    }

    /// # Errors
    /// Returns a `TypeError` for a Symbol operand; the String constructor's descriptive-symbol operation is separate.
    pub fn to_string(self) -> Eval<JsString> {
        Ok(match self {
            Self::Undefined => JsString::from("undefined"),
            Self::Null => JsString::from("null"),
            Self::Boolean(true) => JsString::from("true"),
            Self::Boolean(false) => JsString::from("false"),
            Self::Number(value) => JsString::from(number::number_to_string(value)),
            Self::BigInt(value) => JsString::from(value.to_string()),
            Self::String(value) => value.to_owned(),
            Self::Symbol(_) => return Err(EvalError::Throws(JsError::TypeError)),
        })
    }

    #[must_use = "Use the ECMAScript typeof result"]
    pub const fn typeof_name(self) -> &'static str {
        match self {
            Self::Undefined => "undefined",
            Self::Null => "object",
            Self::Boolean(_) => "boolean",
            Self::Number(_) => "number",
            Self::BigInt(_) => "bigint",
            Self::String(_) => "string",
            Self::Symbol(_) => "symbol",
        }
    }

    /// # Errors
    /// Propagates primitive string conversion errors.
    pub fn to_property_key(self) -> Eval<PropertyKey> {
        match self {
            Self::Symbol(id) => Ok(PropertyKey::Symbol(id)),
            other => other.to_string().map(PropertyKey::String),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PropertyKey {
    String(JsString),
    Symbol(SymbolId),
}

#[must_use = "Use strict equality rather than proof-fact identity"]
pub fn strict_equal(left: Primitive<'_>, right: Primitive<'_>) -> bool {
    match (left, right) {
        (Primitive::Undefined, Primitive::Undefined) | (Primitive::Null, Primitive::Null) => true,
        (Primitive::Boolean(a), Primitive::Boolean(b)) => a == b,
        (Primitive::Number(a), Primitive::Number(b)) => number::js_number_equal(a, b),
        (Primitive::BigInt(a), Primitive::BigInt(b)) => a == b,
        (Primitive::String(a), Primitive::String(b)) => a == b,
        (Primitive::Symbol(a), Primitive::Symbol(b)) => a == b,
        _ => false,
    }
}

#[must_use = "Use SameValue equality including signed zero and NaN"]
pub fn same_value(left: Primitive<'_>, right: Primitive<'_>) -> bool {
    match (left, right) {
        (Primitive::Number(a), Primitive::Number(b)) => {
            (a.is_nan() && b.is_nan()) || a.to_bits() == b.to_bits()
        }
        _ => strict_equal(left, right),
    }
}
#[must_use = "Use SameValueZero equality"]
pub fn same_value_zero(left: Primitive<'_>, right: Primitive<'_>) -> bool {
    strict_equal(left, right)
        || matches!((left,right),(Primitive::Number(a),Primitive::Number(b)) if a.is_nan() && b.is_nan())
}

// Compare integer and binary64 without rounding the integer to binary64.
fn bigint_number_order(integer: &BigInt, number: f64) -> Option<Ordering> {
    if number.is_nan() {
        return None;
    }
    if number == f64::INFINITY {
        return Some(Ordering::Less);
    }
    if number == f64::NEG_INFINITY {
        return Some(Ordering::Greater);
    }
    let truncated = BigInt::from_f64(number.trunc())?;
    let order = integer.cmp(&truncated);
    if order != Ordering::Equal {
        return Some(order);
    }
    Some(if number.fract() > 0.0 {
        Ordering::Less
    } else if number.fract() < 0.0 {
        Ordering::Greater
    } else {
        Ordering::Equal
    })
}

/// `StringToBigInt`. Invalid grammar is represented as `None`, not zero.
/// A separate bound prevents untrusted input from allocating an unbounded `BigInt`.
/// # Errors
/// Returns a resource-limit failure if the input or result exceeds caller limits; invalid syntax returns `Ok(None)`.
pub fn string_to_bigint(text: JsStr<'_>, limits: Limits) -> Eval<Option<BigInt>> {
    if text.len_utf16() > limits.max_string_units {
        return Err(EvalError::ResourceLimit);
    }
    let Some(text) = text.as_utf8() else {
        return Ok(None);
    };
    let text = text.trim_matches(number::is_js_whitespace);
    if text.is_empty() {
        return Ok(Some(BigInt::ZERO));
    }
    let (radix, digits, negative) = if let Some((radix, digits)) = number::radix_prefix(text) {
        (radix, digits, false)
    } else {
        (
            10,
            text.strip_prefix(['+', '-']).unwrap_or(text),
            text.starts_with('-'),
        )
    };
    if digits.is_empty() || !digits.bytes().all(|byte| char::from(byte).is_digit(radix)) {
        return Ok(None);
    }
    let digits = digits.trim_start_matches('0');
    // Every nonzero digit contributes at least one bit after the first.
    if u64::try_from(digits.len()).unwrap_or(u64::MAX) > limits.max_bigint_bits {
        return Err(EvalError::ResourceLimit);
    }
    if digits.is_empty() {
        return Ok(Some(BigInt::ZERO));
    }
    let Some(mut value) = BigInt::parse_bytes(digits.as_bytes(), radix) else {
        return Ok(None);
    };
    if negative {
        value = -value;
    }
    if value.bits() > limits.max_bigint_bits {
        return Err(EvalError::ResourceLimit);
    }
    Ok(Some(value))
}

/// # Errors
/// Returns a resource-limit failure when parsing a `StringToBigInt` operand exceeds the supplied limits.
pub fn abstract_equal(
    left: Primitive<'_>,
    right: Primitive<'_>,
    backend: &impl MathBackend,
    limits: Limits,
) -> Eval<bool> {
    use Primitive as P;
    limits.check(left)?;
    limits.check(right)?;
    Ok(match (left, right) {
        (P::Null | P::Undefined, P::Null | P::Undefined) => true,
        (P::Boolean(a), P::Boolean(b)) => a == b,
        (P::Boolean(a), other) => {
            abstract_equal(P::Number(f64::from(u8::from(a))), other, backend, limits)?
        }
        (other, P::Boolean(b)) => {
            abstract_equal(other, P::Number(f64::from(u8::from(b))), backend, limits)?
        }
        (P::Number(a), P::String(b)) | (P::String(b), P::Number(a)) => {
            number::js_number_equal(a, number::string_to_number(b, backend)?)
        }
        (P::BigInt(a), P::Number(b)) | (P::Number(b), P::BigInt(a)) => {
            bigint_number_order(a, b) == Some(Ordering::Equal)
        }
        (P::BigInt(a), P::String(b)) | (P::String(b), P::BigInt(a)) => {
            string_to_bigint(b, limits)?.as_ref() == Some(a)
        }
        _ => strict_equal(left, right),
    })
}

/// `IsLessThan` after `ToPrimitive`. `None` is the ECMAScript unordered result,
/// e.g. NaN or invalid `StringToBigInt`, not missing analysis evidence.
/// # Errors
/// Returns a `TypeError` for invalid numeric coercion (such as Symbol), or a resource-limit failure in `StringToBigInt`.
pub fn compare(
    left: Primitive<'_>,
    right: Primitive<'_>,
    backend: &impl MathBackend,
    limits: Limits,
) -> Eval<Option<Ordering>> {
    use Primitive as P;
    limits.check(left)?;
    limits.check(right)?;
    Ok(match (left, right) {
        (P::String(a), P::String(b)) => Some(a.cmp(&b)),
        (P::BigInt(a), P::BigInt(b)) => Some(a.cmp(b)),
        (P::BigInt(a), P::String(b)) => string_to_bigint(b, limits)?.map(|b| a.cmp(&b)),
        (P::String(a), P::BigInt(b)) => string_to_bigint(a, limits)?.map(|a| a.cmp(b)),
        (P::BigInt(a), other) => bigint_number_order(a, other.to_number(backend)?),
        (other, P::BigInt(b)) => {
            bigint_number_order(b, other.to_number(backend)?).map(Ordering::reverse)
        }
        (a, b) => a.to_number(backend)?.partial_cmp(&b.to_number(backend)?),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Power,
    Shl,
    Shr,
    UnsignedShr,
    And,
    Or,
    Xor,
    StrictEq,
    StrictNe,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl BinaryOp {
    /// Map an operator token at the parser boundary. Logical short-circuiting
    /// and reference operations must be evaluated by the caller.
    #[must_use = "Use the recognized operator at the parser boundary"]
    pub fn from_token(token: &str) -> Option<Self> {
        Some(match token {
            "+" => Self::Add,
            "-" => Self::Subtract,
            "*" => Self::Multiply,
            "/" => Self::Divide,
            "%" => Self::Remainder,
            "**" => Self::Power,
            "<<" => Self::Shl,
            ">>" => Self::Shr,
            ">>>" => Self::UnsignedShr,
            "&" => Self::And,
            "|" => Self::Or,
            "^" => Self::Xor,
            "===" => Self::StrictEq,
            "!==" => Self::StrictNe,
            "==" => Self::Eq,
            "!=" => Self::Ne,
            "<" => Self::Lt,
            "<=" => Self::Le,
            ">" => Self::Gt,
            ">=" => Self::Ge,
            _ => return None,
        })
    }
}

/// # Errors
/// Returns ECMAScript exceptions, implementation-dependent math results, or caller resource-limit failures.
pub fn binary(
    op: BinaryOp,
    left: Primitive<'_>,
    right: Primitive<'_>,
    backend: &impl MathBackend,
    limits: Limits,
) -> Eval<Value> {
    use BinaryOp as O;
    use Primitive as P;
    limits.check(left)?;
    limits.check(right)?;
    match op {
        O::StrictEq => return Ok(Value::Boolean(strict_equal(left, right))),
        O::StrictNe => return Ok(Value::Boolean(!strict_equal(left, right))),
        O::Eq => {
            return Ok(Value::Boolean(abstract_equal(
                left, right, backend, limits,
            )?));
        }
        O::Ne => {
            return Ok(Value::Boolean(!abstract_equal(
                left, right, backend, limits,
            )?));
        }
        O::Lt | O::Le | O::Gt | O::Ge => {
            let order = compare(left, right, backend, limits)?;
            return Ok(Value::Boolean(order.is_some_and(|order| match op {
                O::Lt => order.is_lt(),
                O::Le => order.is_le(),
                O::Gt => order.is_gt(),
                O::Ge => order.is_ge(),
                _ => false,
            })));
        }
        O::Add if matches!(left, P::String(_)) || matches!(right, P::String(_)) => {
            let a = left.to_string()?;
            let b = right.to_string()?;
            let len = a.view().len_utf16().saturating_add(b.view().len_utf16());
            if len > limits.max_string_units {
                return Err(EvalError::ResourceLimit);
            }
            return Ok(Value::String(a.concat(b.view())));
        }
        _ => {}
    }
    if let (P::BigInt(a), P::BigInt(b)) = (left, right) {
        return bigint_binary(op, a, b, limits);
    }
    let a = left.to_number(backend)?;
    let b = right.to_number(backend)?;
    let result = match op {
        O::Add => a + b,
        O::Subtract => a - b,
        O::Multiply => a * b,
        O::Divide => a / b,
        O::Remainder => a % b,
        O::Power => crate::math::Approximate::Pow(a, b).eval(backend)?,
        O::Shl => f64::from(number::to_int32(a).wrapping_shl(number::to_uint32(b) & 31)),
        O::Shr => f64::from(number::to_int32(a) >> (number::to_uint32(b) & 31)),
        O::UnsignedShr => f64::from(number::to_uint32(a) >> (number::to_uint32(b) & 31)),
        O::And => f64::from(number::to_int32(a) & number::to_int32(b)),
        O::Or => f64::from(number::to_int32(a) | number::to_int32(b)),
        O::Xor => f64::from(number::to_int32(a) ^ number::to_int32(b)),
        _ => return Err(EvalError::Throws(JsError::TypeError)),
    };
    Ok(Value::Number(result))
}

fn bigint_binary(op: BinaryOp, a: &BigInt, b: &BigInt, limits: Limits) -> Eval<Value> {
    use BinaryOp as O;
    if a.bits() > limits.max_bigint_bits || b.bits() > limits.max_bigint_bits {
        return Err(EvalError::ResourceLimit);
    }
    let result = match op {
        O::Add => a + b,
        O::Subtract => a - b,
        O::Multiply => {
            if !a.is_zero()
                && !b.is_zero()
                && a.bits().saturating_add(b.bits()).saturating_sub(1) > limits.max_bigint_bits
            {
                return Err(EvalError::ResourceLimit);
            }
            a * b
        }
        O::Divide | O::Remainder => {
            if b.is_zero() {
                return Err(EvalError::Throws(JsError::RangeError));
            }
            if op == O::Divide { a / b } else { a % b }
        }
        O::Power => {
            if b.is_negative() {
                return Err(EvalError::Throws(JsError::RangeError));
            }
            if b.is_zero() {
                return limits.bigint(BigInt::from(1));
            }
            if a.is_zero() || a.bits() == 1 {
                return limits.bigint(if a.is_negative() && (b % 2u8) != BigInt::ZERO {
                    BigInt::from(-1)
                } else {
                    a.abs()
                });
            }
            let exponent = b.to_u32().ok_or(EvalError::ResourceLimit)?;
            if a.bits()
                .saturating_sub(1)
                .saturating_mul(u64::from(exponent))
                .saturating_add(1)
                > limits.max_bigint_bits
            {
                return Err(EvalError::ResourceLimit);
            }
            a.pow(exponent)
        }
        O::Shl | O::Shr => {
            let leftward = (op == O::Shl) != b.is_negative();
            if a.is_zero() {
                return limits.bigint(BigInt::ZERO);
            }
            let Some(shift) = b.abs().to_usize() else {
                return if leftward {
                    Err(EvalError::ResourceLimit)
                } else {
                    limits.bigint(BigInt::from(if a.is_negative() { -1 } else { 0 }))
                };
            };
            if leftward {
                if a.bits()
                    .saturating_add(u64::try_from(shift).unwrap_or(u64::MAX))
                    > limits.max_bigint_bits
                {
                    return Err(EvalError::ResourceLimit);
                }
                a << shift
            } else if u64::try_from(shift).unwrap_or(u64::MAX) >= a.bits() {
                BigInt::from(if a.is_negative() { -1 } else { 0 })
            } else {
                a >> shift
            }
        }
        O::And => a & b,
        O::Or => a | b,
        O::Xor => a ^ b,
        _ => return Err(EvalError::Throws(JsError::TypeError)),
    };
    limits.bigint(result)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Plus,
    Minus,
    BitNot,
    Not,
    Void,
    Typeof,
}

impl UnaryOp {
    /// Map an operator token at the parser boundary. Logical short-circuiting
    /// and reference operations must be evaluated by the caller.
    #[must_use = "Use the recognized operator at the parser boundary"]
    pub fn from_token(token: &str) -> Option<Self> {
        Some(match token {
            "+" => Self::Plus,
            "-" => Self::Minus,
            "~" => Self::BitNot,
            "!" => Self::Not,
            "void" => Self::Void,
            "typeof" => Self::Typeof,
            _ => return None,
        })
    }
}

/// # Errors
/// Returns ECMAScript coercion exceptions or caller resource-limit failures.
pub fn unary(
    op: UnaryOp,
    value: Primitive<'_>,
    backend: &impl MathBackend,
    limits: Limits,
) -> Eval<Value> {
    use UnaryOp as O;
    limits.check(value)?;
    match op {
        O::Not => Ok(Value::Boolean(!value.truthy())),
        O::Void => Ok(Value::Undefined),
        O::Typeof => Ok(Value::String(JsString::from(value.typeof_name()))),
        O::Plus => Ok(Value::Number(value.to_number(backend)?)),
        O::Minus | O::BitNot => {
            if let Primitive::BigInt(value) = value {
                if value.bits() > limits.max_bigint_bits {
                    return Err(EvalError::ResourceLimit);
                }
                return limits.bigint(if op == O::Minus { -value } else { !value });
            }
            let number = value.to_number(backend)?;
            Ok(Value::Number(if op == O::Minus {
                -number
            } else {
                f64::from(!number::to_int32(number))
            }))
        }
    }
}
