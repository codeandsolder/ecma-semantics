//! Primitive-only String methods over either unit representation.
//! Callers establish builtin identity and evaluate arguments first.
use crate::{Eval, MathBackend, Primitive, UnitView, Value, number};

use super::{
    at, char_at, char_code_at, code_point_at, ends_with, includes, index_of, last_index_of,
    slice_range, starts_with, substr_range, substring_range,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    CharAt,
    CharCodeAt,
    CodePointAt,
    At,
    Slice,
    Substring,
    Substr,
    IndexOf,
    LastIndexOf,
    StartsWith,
    EndsWith,
    Includes,
}

impl Method {
    /// Resolve a standard String property name, not a runtime property read.
    #[must_use = "Use the recognized String method"]
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "charAt" => Self::CharAt,
            "charCodeAt" => Self::CharCodeAt,
            "codePointAt" => Self::CodePointAt,
            "at" => Self::At,
            "slice" => Self::Slice,
            "substring" => Self::Substring,
            "substr" => Self::Substr,
            "indexOf" => Self::IndexOf,
            "lastIndexOf" => Self::LastIndexOf,
            "startsWith" => Self::StartsWith,
            "endsWith" => Self::EndsWith,
            "includes" => Self::Includes,
            _ => return None,
        })
    }

    /// Coerce primitive arguments and execute the indexed or search operation.
    ///
    /// The caller admits input coercions and the result separately. The work
    /// callback admits potentially linear search or slice work before it occurs.
    /// No object coercion, regexp checks or argument evaluation happens here.
    ///
    /// # Errors
    /// Propagates coercion errors and caller work-admission failures.
    pub fn call<'a>(
        self,
        text: UnitView<'_>,
        arguments: impl IntoIterator<Item = Primitive<'a>>,
        backend: &impl MathBackend,
        admit: impl FnOnce(usize) -> Eval<()>,
    ) -> Eval<Value> {
        let mut arguments = arguments.into_iter();
        let first = arguments.next().unwrap_or(Primitive::Undefined);
        match self {
            Self::CharAt | Self::CharCodeAt | Self::CodePointAt | Self::At => {
                let index = first.to_number(backend)?;
                Ok(match self {
                    Self::CharAt => Value::String(char_at(text, index)),
                    Self::CharCodeAt => Value::Number(char_code_at(text, index)),
                    Self::CodePointAt => code_point_at(text, index)
                        .map_or(Value::Undefined, |point| Value::Number(f64::from(point))),
                    _ => at(text, index).map_or(Value::Undefined, Value::String),
                })
            }
            Self::Slice | Self::Substring | Self::Substr => {
                let first = first.to_number(backend)?;
                let second = optional_number(arguments.next(), backend)?;
                let range = match self {
                    Self::Slice => slice_range(text.len_utf16(), first, second),
                    Self::Substring => substring_range(text.len_utf16(), first, second),
                    _ => substr_range(text.len_utf16(), first, second),
                };
                admit(range.len())?;
                Ok(Value::String(text.slice(range).unwrap_or_default()))
            }
            _ => {
                let needle = first.to_string()?;
                let position = optional_number(arguments.next(), backend)?;
                admit(
                    text.len_utf16()
                        .saturating_add(needle.len_utf16())
                        .saturating_add(1),
                )?;
                let needle = needle.view();
                let start = position.unwrap_or(0.0);
                Ok(match self {
                    Self::IndexOf => index_result(index_of(text, needle, start)),
                    Self::LastIndexOf => index_result(last_index_of(text, needle, position)),
                    Self::StartsWith => Value::Boolean(starts_with(text, needle, start)),
                    Self::EndsWith => Value::Boolean(ends_with(text, needle, position)),
                    _ => Value::Boolean(includes(text, needle, start)),
                })
            }
        }
    }
}

fn optional_number(value: Option<Primitive<'_>>, backend: &impl MathBackend) -> Eval<Option<f64>> {
    match value {
        None | Some(Primitive::Undefined) => Ok(None),
        Some(value) => value.to_number(backend).map(Some),
    }
}

fn index_result(index: Option<usize>) -> Value {
    Value::Number(index.map_or(-1.0, |index| {
        number::js_number_from_u64(u64::try_from(index).unwrap_or(u64::MAX))
    }))
}
