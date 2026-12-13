//! Number-domain Math operations from ECMA-262 §21.3.2.
//! Object coercion, argument evaluation and observable iteration belong to the caller.
mod approximate;
mod call;
mod sum;

pub use approximate::{ApproxUnary, Approximate};
pub use call::Function;
pub use sum::{SumPrecise, sum_precise};

use crate::number::{from_binary16, to_binary16, to_int32, to_uint32};

/// Math operations whose Number result does not require an engine profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unary {
    Abs,
    Ceil,
    Floor,
    Trunc,
    Round,
    Sign,
    Sqrt,
    FRound,
    F16Round,
    Clz32,
}

impl Unary {
    #[must_use = "Use the exact ECMAScript Math result"]
    pub fn eval(self, value: f64) -> f64 {
        match self {
            Self::Abs => value.abs(),
            Self::Ceil => value.ceil(),
            Self::Floor => value.floor(),
            Self::Trunc => value.trunc(),
            Self::Round => round(value),
            Self::Sign => sign(value),
            Self::Sqrt => value.sqrt(),
            Self::FRound => fround(value),
            Self::F16Round => from_binary16(to_binary16(value)),
            Self::Clz32 => f64::from(to_uint32(value).leading_zeros()),
        }
    }
}

// Ties toward positive infinity, preserving the sign of a zero result.
// Adding 0.5 before flooring would introduce an extra rounding.
fn round(value: f64) -> f64 {
    let truncated = value.trunc();
    let fraction = value - truncated;
    if fraction >= 0.5 {
        truncated + 1.0
    } else if fraction < -0.5 {
        truncated - 1.0
    } else {
        truncated
    }
}

const fn sign(value: f64) -> f64 {
    if value.is_nan() || value == 0.0 {
        value
    } else {
        1.0_f64.copysign(value)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Math.fround explicitly converts to binary32 with nearest-even rounding"
)]
fn fround(value: f64) -> f64 {
    f64::from(value as f32)
}

/// Multiply modulo 2^32 and interpret the result as signed `Int32`.
#[must_use = "Use the ECMAScript signed product"]
pub fn imul(left: f64, right: f64) -> f64 {
    f64::from(to_int32(left).wrapping_mul(to_int32(right)))
}

/// Minimum of already-coerced numbers, including NaN and signed-zero order.
#[must_use = "Use the ECMAScript minimum"]
pub fn min(values: impl IntoIterator<Item = f64>) -> f64 {
    extremum(values, f64::INFINITY, core::cmp::Ordering::Less)
}

/// Maximum of already-coerced numbers, including NaN and signed-zero order.
#[must_use = "Use the ECMAScript maximum"]
pub fn max(values: impl IntoIterator<Item = f64>) -> f64 {
    extremum(values, f64::NEG_INFINITY, core::cmp::Ordering::Greater)
}

fn extremum(
    values: impl IntoIterator<Item = f64>,
    initial: f64,
    order: core::cmp::Ordering,
) -> f64 {
    values
        .into_iter()
        .fold(initial, |best, value| select_extremum(best, value, order))
}

fn select_extremum(best: f64, value: f64, order: core::cmp::Ordering) -> f64 {
    if best.is_nan() || value.is_nan() {
        f64::NAN
    } else if value.total_cmp(&best) == order {
        value
    } else {
        best
    }
}
