use ecma_semantics::{EvalError, JsStr, JsString, Native, Portable, number};

#[test]
fn prefixes_follow_ecmascript_grammar_and_preserve_signed_zero() {
    for (input, radix, expected) in [
        ("\u{feff}-0Xf!", 0, -15.0),
        ("0x10", 10, 0.0),
        ("0x10", 16, 16.0),
        ("011", 0, 11.0),
        ("-000tail", 10, -0.0),
        ("1", -1, f64::NAN),
        ("0x", 0, f64::NAN),
        ("\u{0085}12", 0, f64::NAN),
        ("9007199254740993", 10, 9_007_199_254_740_992.0),
        ("18446744073709551616", 10, 18_446_744_073_709_551_616.0),
        ("20000000000003", 16, 9_007_199_254_740_996.0),
    ] {
        let actual = number::parse_int(input.into(), radix, &Portable);
        assert!(
            actual.is_ok_and(|value| {
                if expected.is_nan() {
                    value.is_nan()
                } else {
                    value.to_bits() == expected.to_bits()
                }
            }),
            "{input:?} radix {radix}: {actual:?}"
        );
    }
    for (input, expected) in [
        ("+Infinityrest", f64::INFINITY),
        ("-Infinityrest", f64::NEG_INFINITY),
        ("1e+", 1.0),
        ("-.5e+2rest", -50.0),
        ("12.5e-2x", 0.125),
        ("1.e2", 100.0),
        ("-0garbage", -0.0),
        ("0x20", 0.0),
        ("+.", f64::NAN),
        ("\u{0085}12", f64::NAN),
    ] {
        let actual = number::parse_float(input.into(), &Portable);
        assert!(
            actual.is_ok_and(|value| {
                if expected.is_nan() {
                    value.is_nan()
                } else {
                    value.to_bits() == expected.to_bits()
                }
            }),
            "{input:?}: {actual:?}"
        );
    }
    let lone = JsString::from_utf16([0xfeff, 0x31, 0x32, 0xd800, 0x33]);
    assert_eq!(
        number::parse_int(lone.view(), 10, &Portable).map(f64::to_bits),
        Ok(12.0f64.to_bits())
    );
    assert_eq!(
        number::parse_float(lone.view(), &Portable).map(f64::to_bits),
        Ok(12.0f64.to_bits())
    );
    assert!(number::string_to_number(lone.view(), &Portable).is_ok_and(f64::is_nan));
}

#[test]
fn portable_decimal_rounding_only_declines_when_permitted_results_disagree() {
    let midpoint = JsStr::from_utf8("1.00000000000000011102230246251565404236316680908203125");
    assert_eq!(
        number::string_to_number(midpoint, &Portable),
        Err(EvalError::ImplementationDependent)
    );
    assert_eq!(
        number::string_to_number(midpoint, &Native).map(f64::to_bits),
        Ok(1.0f64.to_bits())
    );
    assert_eq!(
        number::parse_float(midpoint, &Portable),
        Err(EvalError::ImplementationDependent)
    );
    let above = JsStr::from_utf8("1.00000000000000011102230246251565404236316680908203126");
    assert_eq!(
        number::string_to_number(above, &Native).map(f64::to_bits),
        Ok(1.0f64.to_bits() + 1)
    );
    for input in [
        "1.00000000000000000000000000001",
        "100000000000000000000000000000e-29",
    ] {
        assert_eq!(
            number::string_to_number(input.into(), &Portable).map(f64::to_bits),
            Ok(1.0f64.to_bits())
        );
    }
    let above_integer_midpoint = JsStr::from_utf8("1180591620717411434497");
    assert_eq!(
        number::parse_int(above_integer_midpoint, 10, &Portable),
        Err(EvalError::ImplementationDependent)
    );
    assert_eq!(
        number::parse_int(above_integer_midpoint, 10, &Native).map(f64::to_bits),
        Ok(2.0f64.powi(70).to_bits() + 1)
    );
    assert_eq!(
        number::parse_int("zz".into(), 36, &Portable),
        Err(EvalError::ImplementationDependent)
    );
    assert_eq!(
        number::parse_int("zz".into(), 36, &Native).map(f64::to_bits),
        Ok(1295.0f64.to_bits())
    );
    let huge = "z".repeat(4096);
    assert_eq!(
        number::parse_int(huge.as_str().into(), 36, &Native).map(f64::to_bits),
        Ok(f64::INFINITY.to_bits())
    );
}
