use ecma_semantics::{
    Eval, EvalError, MathBackend, Native, Portable,
    math::{ApproxUnary as U, Approximate},
    number::DecimalRounding,
};

fn check(operation: Approximate<'_>, expected: Option<f64>) {
    let portable = operation.eval(&Portable);
    if let Some(expected) = expected {
        for actual in [portable, operation.eval(&Native)] {
            assert!(
                actual.is_ok_and(|value| {
                    if expected.is_nan() {
                        value.is_nan()
                    } else {
                        value.to_bits() == expected.to_bits()
                    }
                }),
                "{operation:?}: {actual:?}, expected {expected:?}"
            );
        }
    } else {
        assert_eq!(
            portable,
            Err(EvalError::ImplementationDependent),
            "{operation:?}"
        );
        assert!(operation.eval(&Native).is_ok(), "{operation:?}");
    }
}

#[test]
fn special_results_are_portable_but_approximations_are_not() {
    let nan = Some(f64::NAN);
    let z = Some(0.0);
    let nz = Some(-0.0);
    let inf = Some(f64::INFINITY);
    let ninf = Some(f64::NEG_INFINITY);
    let one = Some(1.0);
    let none = None;
    for (op, expected) in [
        (U::Acos, [none, none, nan, nan, z, none]),
        (U::Acosh, [nan, nan, inf, nan, z, nan]),
        (U::Asin, [z, nz, nan, nan, none, none]),
        (U::Asinh, [z, nz, inf, ninf, none, none]),
        (U::Atan, [z, nz, none, none, none, none]),
        (U::Atanh, [z, nz, nan, nan, inf, ninf]),
        (U::Cbrt, [z, nz, inf, ninf, none, none]),
        (U::Cos, [one, one, nan, nan, none, none]),
        (U::Cosh, [one, one, inf, inf, none, none]),
        (U::Exp, [one, one, inf, z, none, none]),
        (U::Expm1, [z, nz, inf, Some(-1.0), none, none]),
        (U::Log, [ninf, ninf, inf, nan, z, nan]),
        (U::Log1p, [z, nz, inf, nan, none, ninf]),
        (U::Log10, [ninf, ninf, inf, nan, z, nan]),
        (U::Log2, [ninf, ninf, inf, nan, z, nan]),
        (U::Sin, [z, nz, nan, nan, none, none]),
        (U::Sinh, [z, nz, inf, ninf, none, none]),
        (U::Tan, [z, nz, nan, nan, none, none]),
        (U::Tanh, [z, nz, one, Some(-1.0), none, none]),
    ] {
        check(Approximate::Unary(op, f64::NAN), nan);
        for (input, expected) in [0.0, -0.0, f64::INFINITY, f64::NEG_INFINITY, 1.0, -1.0]
            .into_iter()
            .zip(expected)
        {
            check(Approximate::Unary(op, input), expected);
        }
    }
}

#[test]
fn quadrants_and_hypot_respect_special_result_precedence() {
    for (y, x, expected) in [
        (-0.0, 0.0, Some(-0.0)),
        (0.0, 0.0, Some(0.0)),
        (0.0, -0.0, None),
        (-0.0, -0.0, None),
        (-3.0, f64::INFINITY, Some(-0.0)),
        (3.0, f64::INFINITY, Some(0.0)),
        (3.0, f64::NEG_INFINITY, None),
        (f64::INFINITY, f64::INFINITY, None),
        (f64::NAN, f64::INFINITY, Some(f64::NAN)),
    ] {
        check(Approximate::Atan2 { y, x }, expected);
    }
    for (values, expected) in [
        (&[][..], Some(0.0)),
        (&[-0.0, 0.0], Some(0.0)),
        (&[f64::NAN, f64::NEG_INFINITY], Some(f64::INFINITY)),
        (&[f64::NAN, 1.0], Some(f64::NAN)),
        (&[3.0, 4.0], None),
        (&[2.0], None),
    ] {
        check(Approximate::Hypot(values), expected);
    }
    assert_eq!(
        Approximate::Hypot(&[3.0, 4.0])
            .eval(&Native)
            .map(f64::to_bits),
        Ok(5.0_f64.to_bits())
    );
    // A naive sum of squares would overflow here despite the finite norm.
    let large = Approximate::Hypot(&[3e200, 4e200, 0.0]).eval(&Native);
    assert!(large.is_ok_and(|value| ((value / 5e200) - 1.0).abs() <= 2.0 * f64::EPSILON));
    let small = Approximate::Hypot(&[3e-200, 4e-200, 0.0]).eval(&Native);
    assert!(small.is_ok_and(|value| ((value / 5e-200) - 1.0).abs() <= 2.0 * f64::EPSILON));
}

struct ProbeProfile;

impl MathBackend for ProbeProfile {
    fn approximate(&self, _: Approximate<'_>) -> Eval<f64> {
        Ok(42.0)
    }

    fn decimal(&self, literal: &str, rounding: DecimalRounding) -> Eval<f64> {
        Native.decimal(literal, rounding)
    }

    fn nonstandard_integer(&self, digits: &str, radix: u32) -> Eval<f64> {
        Native.nonstandard_integer(digits, radix)
    }
}

#[test]
fn caller_profile_controls_only_implementation_approximated_results() {
    assert_eq!(
        Approximate::Unary(U::Sin, 1.0)
            .eval(&ProbeProfile)
            .map(f64::to_bits),
        Ok(42.0_f64.to_bits())
    );
    assert_eq!(
        Approximate::Unary(U::Sin, -0.0)
            .eval(&ProbeProfile)
            .map(f64::to_bits),
        Ok((-0.0_f64).to_bits())
    );
    assert_eq!(
        Approximate::Pow(f64::NAN, 0.0)
            .eval(&ProbeProfile)
            .map(f64::to_bits),
        Ok(1.0_f64.to_bits())
    );
    use ecma_semantics::{BinaryOp, Limits, Primitive, Value, binary};
    let power = binary(
        BinaryOp::Power,
        Primitive::Number(2.0),
        Primitive::Number(3.0),
        &ProbeProfile,
        Limits::new(0, 0),
    );
    assert!(matches!(power, Ok(Value::Number(value)) if value.to_bits() == 42.0_f64.to_bits()));
}
