use core::cmp::Ordering;
use ecma_semantics::{
    BigInt, BinaryOp, Eval, EvalError, JsError, JsStr, JsString, Limits, Native, Portable,
    Primitive as P, SymbolId, UnaryOp, Value, abstract_equal, binary, compare, number, same_value,
    same_value_zero, strict_equal, string, unary,
};

const LIMITS: Limits = Limits::new(4096, 4096);

const fn num(result: &Eval<Value>) -> Option<u64> {
    match result {
        Ok(Value::Number(n)) => Some(n.to_bits()),
        _ => None,
    }
}
fn str_val(result: Eval<Value>) -> Option<JsString> {
    match result {
        Ok(Value::String(s)) => Some(s),
        _ => None,
    }
}

#[test]
fn number_grammar_and_rounding() {
    for (input, expected) in [
        ("", 0.0),
        ("\u{feff} -0\u{a0}", -0.0),
        ("+Infinity", f64::INFINITY),
        ("0x20000000000001", 9_007_199_254_740_992.0),
        ("0x20000000000003", 9_007_199_254_740_996.0),
        (".5", 0.5),
        ("1.e2", 100.0),
        ("1e-9999", 0.0),
        ("-1e-9999", -0.0),
        ("-0x1", f64::NAN),
        ("inf", f64::NAN),
        ("0b2", f64::NAN),
        ("\u{85}1", f64::NAN),
        ("1_0", f64::NAN),
        ("1e", f64::NAN),
    ] {
        let actual = number::string_to_number(JsStr::from_utf8(input), &Native).unwrap_or(f64::NAN);
        assert!(
            if expected.is_nan() {
                actual.is_nan()
            } else {
                actual.to_bits() == expected.to_bits()
            },
            "{input}: {actual:?}"
        );
    }
    let lone = JsString::from_utf16([0xd800]);
    assert!(number::string_to_number(lone.view(), &Portable).is_ok_and(f64::is_nan));
    assert_eq!(number::number_to_string(-0.0), "0");
    assert_eq!(number::number_to_string(1e21), "1e+21");
}

#[test]
fn equality_modes_and_exact_bigint_comparison() -> Eval<()> {
    assert!(!strict_equal(P::Boolean(true), P::Number(1.0)));
    assert!(abstract_equal(
        P::Boolean(true),
        P::Number(1.0),
        &Portable,
        LIMITS
    )?);
    assert!(!abstract_equal(P::Null, P::Number(0.0), &Portable, LIMITS)?);
    assert!(abstract_equal(P::Null, P::Undefined, &Portable, LIMITS)?);
    assert!(strict_equal(P::Number(-0.0), P::Number(0.0)));
    assert!(!same_value(P::Number(-0.0), P::Number(0.0)));
    assert!(same_value_zero(P::Number(-0.0), P::Number(0.0)));
    assert!(same_value(P::Number(f64::NAN), P::Number(f64::NAN)));
    assert!(!strict_equal(P::Number(f64::NAN), P::Number(f64::NAN)));
    let large = BigInt::from(9_007_199_254_740_993u64);
    assert_eq!(
        compare(
            P::BigInt(&large),
            P::Number(9_007_199_254_740_992.0),
            &Portable,
            LIMITS
        )?,
        Some(Ordering::Greater)
    );
    assert!(!abstract_equal(
        P::BigInt(&large),
        P::Number(9_007_199_254_740_992.0),
        &Portable,
        LIMITS
    )?);
    assert!(abstract_equal(
        P::BigInt(&large),
        P::String(JsStr::from_utf8("9007199254740993")),
        &Portable,
        LIMITS
    )?);
    assert_eq!(
        compare(
            P::BigInt(&large),
            P::String(JsStr::from_utf8("1.5")),
            &Portable,
            LIMITS
        )?,
        None
    );
    assert!(strict_equal(P::Symbol(SymbolId(4)), P::Symbol(SymbolId(4))));
    Ok(())
}

#[test]
fn arithmetic_types_and_backend_policy() {
    use BinaryOp as O;
    let run = |op, a, b| binary(op, a, b, &Portable, LIMITS);
    assert_eq!(
        num(&run(
            O::Add,
            P::Number(9_007_199_254_740_992.0),
            P::Number(1.0)
        )),
        Some(9_007_199_254_740_992.0f64.to_bits())
    );
    assert_eq!(
        num(&run(O::Remainder, P::Number(-4.0), P::Number(2.0))),
        Some((-0.0f64).to_bits())
    );
    assert_eq!(
        num(&run(O::UnsignedShr, P::Number(-1.0), P::Number(0.0))),
        Some(4_294_967_295.0f64.to_bits())
    );
    assert_eq!(
        num(&run(O::Shl, P::Number(1.0), P::Number(33.0))),
        Some(2.0f64.to_bits())
    );
    assert_eq!(
        str_val(run(
            O::Add,
            P::String(JsStr::from_utf8("x")),
            P::Boolean(false)
        )),
        Some(JsString::from("xfalse"))
    );
    assert!(matches!(
        run(O::Power, P::Number(2.0), P::Number(3.0)),
        Err(EvalError::ImplementationDependent)
    ));
    assert_eq!(
        num(&binary(
            O::Power,
            P::Number(2.0),
            P::Number(3.0),
            &Native,
            LIMITS
        )),
        Some(8.0f64.to_bits())
    );
    let big = BigInt::from(1);
    let zero = BigInt::ZERO;
    assert!(matches!(
        run(O::Add, P::BigInt(&big), P::Number(1.0)),
        Err(EvalError::Throws(JsError::TypeError))
    ));
    assert!(matches!(
        run(O::Divide, P::BigInt(&big), P::BigInt(&zero)),
        Err(EvalError::Throws(JsError::RangeError))
    ));
    assert!(matches!(
        unary(UnaryOp::Plus, P::BigInt(&big), &Portable, LIMITS),
        Err(EvalError::Throws(JsError::TypeError))
    ));
    assert!(matches!(
        binary(
            O::Shl,
            P::BigInt(&big),
            P::BigInt(&BigInt::from(10000)),
            &Portable,
            LIMITS
        ),
        Err(EvalError::ResourceLimit)
    ));
}

#[test]
fn string_intrinsics_preserve_surrogates_and_distinguish_errors() -> Eval<()> {
    let emoji = JsStr::from_utf8("😀");
    let high = string::char_at(emoji.into(), 0.0);
    let low = string::char_at(emoji.into(), 1.0);
    assert_eq!(high.view().units().collect::<Vec<_>>(), [0xd83d]);
    assert_eq!(low.view().units().collect::<Vec<_>>(), [0xde00]);
    assert_eq!(high.concat(low.view()), emoji.to_owned());
    assert_eq!(string::slice(emoji.into(), -1.0, None), low);
    assert_eq!(string::index_of(emoji.into(), low.view(), 0.0), Some(1));
    assert_eq!(string::quote_json(low.view()), "\"\\ude00\"");
    assert_eq!(
        string::decode_uri_component(JsStr::from_utf8("%F0%9F%98%80"))?,
        emoji.to_owned()
    );
    assert_eq!(string::decode_uri_component(low.view())?, low);
    assert!(matches!(
        string::decode_uri_component(JsStr::from_utf8("%ED%A0%80")),
        Err(EvalError::Throws(JsError::UriError))
    ));
    assert_eq!(
        string::from_char_code([65.0, -1.0, 0x1_0000u32.into()])
            .view()
            .units()
            .collect::<Vec<_>>(),
        [65, 65535, 0]
    );
    assert_eq!(
        number::canonical_array_index(JsStr::from_utf8("4294967294")),
        Some(4_294_967_294)
    );
    assert_eq!(
        number::canonical_array_index(JsStr::from_utf8("4294967295")),
        None
    );
    assert_eq!(
        number::canonical_numeric_index(JsStr::from_utf8("-0"), &Portable)
            .ok()
            .flatten()
            .map(f64::to_bits),
        Some((-0.0f64).to_bits())
    );
    Ok(())
}

#[test]
fn to_integer_or_infinity_collapses_fractional_negative_zero() {
    for number in [-0.75, -0.0, 0.0, f64::NAN] {
        assert_eq!(
            number::to_integer_or_infinity(number).to_bits(),
            0.0f64.to_bits()
        );
    }
}
