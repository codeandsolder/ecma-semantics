use ecma_semantics::{
    EvalError, JsError, Portable, Primitive as P, formatting::DecimalFormat as F,
};

#[test]
fn decimal_formats_round_the_exact_binary64_value() {
    for (method, value, count, expected) in [
        (F::Fixed, 2.55, P::Number(1.0), "2.5"),
        (F::Fixed, 1.25, P::Number(1.0), "1.3"),
        (F::Fixed, -1.25, P::Number(1.0), "-1.3"),
        (F::Fixed, -0.0001, P::Number(2.0), "-0.00"),
        (F::Fixed, -0.0, P::Number(2.0), "0.00"),
        (
            F::Fixed,
            1_000_000_000_000_000_128.0,
            P::Undefined,
            "1000000000000000128",
        ),
        (F::Fixed, 1e21, P::Number(4.0), "1e+21"),
        (F::Fixed, 0.125, P::Number(2.0), "0.13"),
        (F::Fixed, 0.005, P::Number(2.0), "0.01"),
        (F::Fixed, 0.005_f64.next_down(), P::Number(2.0), "0.00"),
        (F::Fixed, 9.999, P::Number(2.0), "10.00"),
        (F::Exponential, 9.999, P::Number(1.0), "1.0e+1"),
        (F::Exponential, 0.0, P::Number(2.0), "0.00e+0"),
        (F::Exponential, 0.000_001_23, P::Undefined, "1.23e-6"),
        (F::Exponential, 1200.0, P::Undefined, "1.2e+3"),
        (
            F::Exponential,
            f64::from_bits(1),
            P::Number(4.0),
            "4.9407e-324",
        ),
        (F::Precision, 0.000_001_23, P::Number(3.0), "0.00000123"),
        (F::Precision, 0.000_000_123, P::Number(3.0), "1.23e-7"),
        (F::Precision, 999.9, P::Number(3.0), "1.00e+3"),
        (F::Precision, 12.0, P::Number(4.0), "12.00"),
        (F::Precision, -0.0, P::Number(4.0), "0.000"),
        (F::Precision, 0.0, P::Undefined, "0"),
    ] {
        assert_eq!(
            method.call(value, count, &Portable).as_deref(),
            Ok(expected),
            "{method:?}({value}, {count:?})"
        );
    }
}

#[test]
fn decimal_format_argument_order_matches_each_builtin() {
    let range = Err(EvalError::Throws(JsError::RangeError));
    assert_eq!(F::Fixed.call(f64::NAN, P::Number(101.0), &Portable), range);
    assert_eq!(
        F::Exponential.call(f64::NAN, P::Number(101.0), &Portable),
        Ok("NaN".into())
    );
    assert_eq!(
        F::Precision.call(f64::INFINITY, P::Number(0.0), &Portable),
        Ok("Infinity".into())
    );
    assert_eq!(F::Precision.call(1.0, P::Null, &Portable), range);
    assert_eq!(
        F::Fixed.call(1.25, P::String("1.9".into()), &Portable),
        Ok("1.3".into())
    );
    assert_eq!(
        F::Fixed.call(1.25, P::Number(f64::NAN), &Portable),
        Ok("1".into())
    );
    for method in [F::Fixed, F::Exponential, F::Precision] {
        assert_eq!(
            method.call(
                f64::INFINITY,
                P::Symbol(ecma_semantics::SymbolId(0)),
                &Portable
            ),
            Err(EvalError::Throws(JsError::TypeError))
        );
    }
}
