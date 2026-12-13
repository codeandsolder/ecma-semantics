//! Primitive-only calls to deterministic Math functions. Callers establish
//! builtin identity and evaluate every argument before entering this layer.
use core::cmp::Ordering;

use crate::{Eval, MathBackend, Primitive};

use super::{ApproxUnary, Approximate, Unary, imul};

/// Callable Math operations accepting ordinary primitive arguments.
///
/// Randomness and iterator-taking sumPrecise are intentionally separate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    Unary(Unary),
    ApproxUnary(ApproxUnary),
    Imul,
    Pow,
    Atan2,
    Hypot,
    Min,
    Max,
}

impl Function {
    /// Resolve a standard Math property name, not a runtime property read.
    #[must_use = "Use the recognized Math function"]
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "abs" => Self::Unary(Unary::Abs),
            "ceil" => Self::Unary(Unary::Ceil),
            "floor" => Self::Unary(Unary::Floor),
            "trunc" => Self::Unary(Unary::Trunc),
            "round" => Self::Unary(Unary::Round),
            "sign" => Self::Unary(Unary::Sign),
            "sqrt" => Self::Unary(Unary::Sqrt),
            "fround" => Self::Unary(Unary::FRound),
            "f16round" => Self::Unary(Unary::F16Round),
            "clz32" => Self::Unary(Unary::Clz32),
            "acos" => Self::ApproxUnary(ApproxUnary::Acos),
            "acosh" => Self::ApproxUnary(ApproxUnary::Acosh),
            "asin" => Self::ApproxUnary(ApproxUnary::Asin),
            "asinh" => Self::ApproxUnary(ApproxUnary::Asinh),
            "atan" => Self::ApproxUnary(ApproxUnary::Atan),
            "atanh" => Self::ApproxUnary(ApproxUnary::Atanh),
            "cbrt" => Self::ApproxUnary(ApproxUnary::Cbrt),
            "cos" => Self::ApproxUnary(ApproxUnary::Cos),
            "cosh" => Self::ApproxUnary(ApproxUnary::Cosh),
            "exp" => Self::ApproxUnary(ApproxUnary::Exp),
            "expm1" => Self::ApproxUnary(ApproxUnary::Expm1),
            "log" => Self::ApproxUnary(ApproxUnary::Log),
            "log1p" => Self::ApproxUnary(ApproxUnary::Log1p),
            "log10" => Self::ApproxUnary(ApproxUnary::Log10),
            "log2" => Self::ApproxUnary(ApproxUnary::Log2),
            "sin" => Self::ApproxUnary(ApproxUnary::Sin),
            "sinh" => Self::ApproxUnary(ApproxUnary::Sinh),
            "tan" => Self::ApproxUnary(ApproxUnary::Tan),
            "tanh" => Self::ApproxUnary(ApproxUnary::Tanh),
            "imul" => Self::Imul,
            "pow" => Self::Pow,
            "atan2" => Self::Atan2,
            "hypot" => Self::Hypot,
            "min" => Self::Min,
            "max" => Self::Max,
            _ => return None,
        })
    }

    /// Apply the operation's own coercion and arity rules to evaluated arguments.
    ///
    /// Missing fixed-arity arguments are undefined. Extra arguments are not
    /// coerced. Variadic operations coerce every argument, including those
    /// after a NaN or infinity.
    ///
    /// # Errors
    /// Propagates primitive conversion or approximation errors. The caller
    /// owns argument evaluation, object coercion and resource admission.
    pub fn call<'a>(
        self,
        arguments: impl IntoIterator<Item = Primitive<'a>>,
        backend: &impl MathBackend,
    ) -> Eval<f64> {
        let mut arguments = arguments.into_iter();
        match self {
            Self::Min | Self::Max => {
                let (initial, order) = match self {
                    Self::Min => (f64::INFINITY, Ordering::Less),
                    _ => (f64::NEG_INFINITY, Ordering::Greater),
                };
                arguments.try_fold(initial, |best, argument| {
                    Ok(super::select_extremum(
                        best,
                        argument.to_number(backend)?,
                        order,
                    ))
                })
            }
            Self::Hypot => {
                let values = arguments
                    .map(|argument| argument.to_number(backend))
                    .collect::<Eval<Vec<_>>>()?;
                Approximate::Hypot(&values).eval(backend)
            }
            Self::Unary(operation) => Ok(operation.eval(next_number(&mut arguments, backend)?)),
            Self::ApproxUnary(operation) => {
                Approximate::Unary(operation, next_number(&mut arguments, backend)?).eval(backend)
            }
            Self::Imul | Self::Pow | Self::Atan2 => {
                let left = next_number(&mut arguments, backend)?;
                let right = next_number(&mut arguments, backend)?;
                match self {
                    Self::Imul => Ok(imul(left, right)),
                    Self::Pow => Approximate::Pow(left, right).eval(backend),
                    _ => Approximate::Atan2 { y: left, x: right }.eval(backend),
                }
            }
        }
    }
}

fn next_number<'a>(
    arguments: &mut impl Iterator<Item = Primitive<'a>>,
    backend: &impl MathBackend,
) -> Eval<f64> {
    arguments
        .next()
        .unwrap_or(Primitive::Undefined)
        .to_number(backend)
}
