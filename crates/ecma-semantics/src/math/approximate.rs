//! Engine-dependent Math functions, with the exact cases handled centrally.
use crate::{Eval, MathBackend, number::js_number_equal as equal};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApproxUnary {
    Acos,
    Acosh,
    Asin,
    Asinh,
    Atan,
    Atanh,
    Cbrt,
    Cos,
    Cosh,
    Exp,
    Expm1,
    Log,
    Log1p,
    Log10,
    Log2,
    Sin,
    Sinh,
    Tan,
    Tanh,
}

impl ApproxUnary {
    fn exact(self, value: f64) -> Option<f64> {
        use ApproxUnary as O;
        if value.is_nan() {
            return Some(value);
        }
        let zero = value == 0.0;
        let infinite = value.is_infinite();
        match self {
            O::Acos | O::Asin | O::Atanh if value.abs() > 1.0 => Some(f64::NAN),
            O::Acos | O::Acosh | O::Log | O::Log2 | O::Log10 if equal(value, 1.0) => Some(0.0),
            O::Acosh if value < 1.0 => Some(f64::NAN),
            O::Acosh if infinite => Some(value),
            O::Asin | O::Atan | O::Atanh | O::Sin | O::Tan | O::Tanh if zero => Some(value),
            O::Atanh if equal(value.abs(), 1.0) => Some(f64::INFINITY.copysign(value)),
            O::Asinh | O::Cbrt | O::Sinh if zero || infinite => Some(value),
            O::Cos | O::Sin | O::Tan if infinite => Some(f64::NAN),
            O::Cos | O::Cosh | O::Exp if zero => Some(1.0),
            O::Cosh if infinite => Some(f64::INFINITY),
            O::Exp if infinite => Some(if value.is_sign_positive() { value } else { 0.0 }),
            O::Expm1 if zero || equal(value, f64::INFINITY) => Some(value),
            O::Expm1 if infinite => Some(-1.0),
            O::Log | O::Log2 | O::Log10 if zero => Some(f64::NEG_INFINITY),
            O::Log | O::Log2 | O::Log10 if value < 0.0 => Some(f64::NAN),
            O::Log | O::Log2 | O::Log10 if infinite => Some(value),
            O::Log1p if equal(value, -1.0) => Some(f64::NEG_INFINITY),
            O::Log1p if value < -1.0 => Some(f64::NAN),
            O::Log1p if zero || infinite => Some(value),
            O::Tanh if infinite => Some(1.0_f64.copysign(value)),
            _ => None,
        }
    }

    fn native(self, value: f64) -> f64 {
        match self {
            Self::Acos => value.acos(),
            Self::Acosh => value.acosh(),
            Self::Asin => value.asin(),
            Self::Asinh => value.asinh(),
            Self::Atan => value.atan(),
            Self::Atanh => value.atanh(),
            Self::Cbrt => value.cbrt(),
            Self::Cos => value.cos(),
            Self::Cosh => value.cosh(),
            Self::Exp => value.exp(),
            Self::Expm1 => value.exp_m1(),
            Self::Log => value.ln(),
            Self::Log1p => value.ln_1p(),
            Self::Log10 => value.log10(),
            Self::Log2 => value.log2(),
            Self::Sin => value.sin(),
            Self::Sinh => value.sinh(),
            Self::Tan => value.tan(),
            Self::Tanh => value.tanh(),
        }
    }
}

/// A Number operation with implementation-approximated ordinary results.
///
/// Call the evaluation method, not the backend's approximation hook, to
/// preserve specification-mandated exceptional behavior.
#[derive(Debug, Clone, Copy)]
pub enum Approximate<'a> {
    Unary(ApproxUnary, f64),
    Pow(f64, f64),
    Atan2 { y: f64, x: f64 },
    Hypot(&'a [f64]),
}

impl Approximate<'_> {
    /// Evaluate the exact case or delegate the approximation to the profile.
    ///
    /// # Errors
    /// Propagates an implementation-dependent or backend resource-limit result.
    pub fn eval(self, backend: &impl MathBackend) -> Eval<f64> {
        self.exact().map_or_else(|| backend.approximate(self), Ok)
    }

    fn exact(self) -> Option<f64> {
        match self {
            Self::Unary(operation, value) => operation.exact(value),
            Self::Pow(base, exponent) => crate::number::js_number_exponentiate(base, exponent),
            Self::Atan2 { y, x } => {
                if y.is_nan() || x.is_nan() {
                    Some(f64::NAN)
                } else if y.is_finite() && x.is_sign_positive() && (y == 0.0 || x.is_infinite()) {
                    Some(0.0_f64.copysign(y))
                } else {
                    // Even the special quadrant angles involving pi are
                    // implementation-approximated in ECMA-262.
                    None
                }
            }
            Self::Hypot(values) => {
                if values.iter().any(|value| value.is_infinite()) {
                    Some(f64::INFINITY)
                } else if values.iter().any(|value| value.is_nan()) {
                    Some(f64::NAN)
                } else if values.iter().all(|value| *value == 0.0) {
                    Some(0.0)
                } else {
                    None
                }
            }
        }
    }

    pub(crate) fn native(self) -> f64 {
        match self {
            Self::Unary(operation, value) => operation.native(value),
            Self::Pow(base, exponent) => base.powf(exponent),
            Self::Atan2 { y, x } => y.atan2(x),
            Self::Hypot(values) => native_hypot(values),
        }
    }
}

// Scale first to avoid premature overflow and underflow; use compensated
// summation of the normalized squares. This is a native approximation,
// not an engine fingerprint or a correctly-rounded guarantee.
fn native_hypot(values: &[f64]) -> f64 {
    match values {
        [value] => value.abs(),
        [left, right] => left.hypot(*right),
        _ => {
            let scale = super::max(values.iter().map(|value| value.abs()));
            let mut sum = 0.0;
            let mut compensation = 0.0;
            for value in values {
                let normalized = value / scale;
                let term = normalized * normalized - compensation;
                let next = sum + term;
                compensation = (next - sum) - term;
                sum = next;
            }
            scale * sum.sqrt()
        }
    }
}
