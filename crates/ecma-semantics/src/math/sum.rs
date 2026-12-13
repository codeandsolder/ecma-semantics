//! A fixed-width exact superaccumulator for `Math.sumPrecise`.
//!
//! Finite binary64 values are integers in units of 2^-1074. The maximum
//! magnitude of one such integer is less than 2^2098; fewer than 2^53
//! inputs therefore require fewer than 2151 magnitude bits. Keep separate
//! positive and negative sums, then subtract and round exactly once.
use crate::number::round_significand;
use crate::{Eval, EvalError, JsError};

const WORDS: usize = 34;
const MAX_COUNT: u64 = (1 << 53) - 1;
const SIGN: u64 = 1 << 63;
type Magnitude = [u64; WORDS];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    MinusZero,
    Finite,
    PositiveInfinity,
    NegativeInfinity,
    NaN,
}

/// Streaming exact summation of already-evaluated Number values.
/// The empty sum and the sum of only negative zeros are negative zero.
#[derive(Debug)]
pub struct SumPrecise {
    positive: Magnitude,
    negative: Magnitude,
    count: u64,
    state: State,
}

impl Default for SumPrecise {
    fn default() -> Self {
        Self::new()
    }
}

impl SumPrecise {
    #[must_use = "Use the empty exact accumulator"]
    pub const fn new() -> Self {
        Self {
            positive: [0; WORDS],
            negative: [0; WORDS],
            count: 0,
            state: State::MinusZero,
        }
    }

    /// Add one Number, without rounding finite intermediate sums.
    ///
    /// # Errors
    /// The ECMAScript item-count limit produces a `RangeError`.
    pub fn push(&mut self, value: f64) -> Eval<()> {
        if self.count >= MAX_COUNT {
            return Err(EvalError::Throws(JsError::RangeError));
        }
        self.count += 1;
        if self.state == State::NaN || value.is_nan() {
            self.state = State::NaN;
            return Ok(());
        }
        if value.is_infinite() {
            let incoming = if value.is_sign_negative() {
                State::NegativeInfinity
            } else {
                State::PositiveInfinity
            };
            self.state = match self.state {
                State::PositiveInfinity | State::NegativeInfinity if self.state != incoming => {
                    State::NaN
                }
                _ => incoming,
            };
        } else if matches!(self.state, State::MinusZero | State::Finite) {
            if value.to_bits() == SIGN {
                return Ok(());
            }
            self.state = State::Finite;
            let bits = value.to_bits();
            let exponent = usize::try_from((bits >> 52) & 0x7ff).unwrap_or_default();
            let fraction = bits & ((1 << 52) - 1);
            let significand = if exponent == 0 {
                fraction
            } else {
                fraction | (1 << 52)
            };
            let shift = exponent.saturating_sub(1);
            let magnitude = if value.is_sign_negative() {
                &mut self.negative
            } else {
                &mut self.positive
            };
            add_shifted(magnitude, significand, shift);
        }
        Ok(())
    }

    /// Round the exact mathematical sum to binary64.
    #[must_use = "Use the correctly rounded sum"]
    pub fn finish(mut self) -> f64 {
        match self.state {
            State::MinusZero => -0.0,
            State::PositiveInfinity => f64::INFINITY,
            State::NegativeInfinity => f64::NEG_INFINITY,
            State::NaN => f64::NAN,
            State::Finite => match self.positive.iter().rev().cmp(self.negative.iter().rev()) {
                core::cmp::Ordering::Equal => 0.0,
                core::cmp::Ordering::Greater => {
                    subtract(&mut self.positive, &self.negative);
                    rounded(&self.positive, 0)
                }
                core::cmp::Ordering::Less => {
                    subtract(&mut self.negative, &self.positive);
                    rounded(&self.negative, SIGN)
                }
            },
        }
    }
}

/// Sum all already-evaluated Number values with one final rounding.
///
/// # Errors
/// Returns `RangeError` if the ECMAScript input count limit is exceeded.
pub fn sum_precise(values: impl IntoIterator<Item = f64>) -> Eval<f64> {
    let mut accumulator = SumPrecise::new();
    for value in values {
        accumulator.push(value)?;
    }
    Ok(accumulator.finish())
}

fn add_shifted(words: &mut Magnitude, significand: u64, shift: usize) {
    if significand == 0 {
        return;
    }
    let offset = shift / 64;
    let low_bits = shift % 64;
    let low = significand << low_bits;
    let high = if low_bits == 0 {
        0
    } else {
        significand >> (64 - low_bits)
    };
    let (word, carry) = words[offset].overflowing_add(low);
    words[offset] = word;
    let (word, carry) = words[offset + 1].carrying_add(high, carry);
    words[offset + 1] = word;
    if carry {
        for word in &mut words[offset + 2..] {
            *word = word.wrapping_add(1);
            if *word != 0 {
                break;
            }
        }
    }
}

fn subtract(left: &mut Magnitude, right: &Magnitude) {
    let mut borrow = false;
    for (left, right) in left.iter_mut().zip(right) {
        (*left, borrow) = left.borrowing_sub(*right, borrow);
    }
}

fn rounded(words: &Magnitude, sign: u64) -> f64 {
    let Some(last) = words.iter().rposition(|word| *word != 0) else {
        return f64::from_bits(sign);
    };
    let bits = last * 64 + usize::try_from(64 - words[last].leading_zeros()).unwrap_or_default();
    if bits <= 52 {
        // Subnormal: no rounding needed.
        return f64::from_bits(sign | words[0]);
    }
    if bits > 2098 {
        return f64::from_bits(sign | f64::INFINITY.to_bits());
    }
    let shift = bits - 53;
    let offset = shift / 64;
    let within = shift % 64;
    let mut top = words[offset] >> within;
    if within != 0 {
        top |= words.get(offset + 1).copied().unwrap_or_default() << (64 - within);
    }
    if shift != 0 {
        let half_index = (shift - 1) / 64;
        let half_bit = 1_u64 << ((shift - 1) % 64);
        let half = words[half_index] & half_bit != 0;
        let sticky = words[half_index] & (half_bit - 1) != 0
            || words[..half_index].iter().any(|word| *word != 0);
        top = round_significand(top, half, sticky);
    }
    let mut exponent = bits - 52;
    if top == 1 << 53 {
        top >>= 1;
        exponent += 1;
    }
    f64::from_bits(
        sign | (u64::try_from(exponent).unwrap_or_default() << 52) | (top & ((1 << 52) - 1)),
    )
}
