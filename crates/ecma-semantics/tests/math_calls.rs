use ecma_semantics::{
    Eval, EvalError, JsError, Portable, Primitive as P, SymbolId, math::Function,
};

fn invoke(name: &str, values: &[P<'_>]) -> Eval<f64> {
    Function::from_name(name)
        .ok_or(EvalError::ImplementationDependent)?
        .call(values.iter().copied(), &Portable)
}

#[test]
fn math_calls_use_their_own_coercion_and_arity() -> Eval<()> {
    for (name, args, expected) in [
        ("round", &[P::String("-0.5".into())][..], -0.0),
        ("clz32", &[][..], 32.0),
        ("imul", &[P::Number(5.0)][..], 0.0),
        ("imul", &[P::Boolean(true), P::String("7".into())][..], 7.0),
        ("max", &[P::Null, P::Number(-0.0)][..], 0.0),
        ("min", &[P::Null, P::Number(-0.0)][..], -0.0),
        ("abs", &[P::Number(-1.0), P::Symbol(SymbolId(0))][..], 1.0),
        ("pow", &[P::Undefined, P::Number(0.0)][..], 1.0),
        (
            "hypot",
            &[P::Number(f64::NAN), P::Number(f64::INFINITY)][..],
            f64::INFINITY,
        ),
        ("sqrt", &[P::String("9".into())][..], 3.0),
    ] {
        assert_eq!(invoke(name, args)?.to_bits(), expected.to_bits(), "{name}");
    }
    assert!(invoke("round", &[])?.is_nan());
    for name in ["min", "max", "hypot"] {
        assert_eq!(
            invoke(name, &[P::Number(f64::NAN), P::Symbol(SymbolId(0))]),
            Err(EvalError::Throws(JsError::TypeError))
        );
    }
    assert_eq!(
        invoke("sin", &[P::Number(1.0)]),
        Err(EvalError::ImplementationDependent)
    );
    assert!(Function::from_name("random").is_none());
    assert!(Function::from_name("sumPrecise").is_none());
    assert!(Function::from_name("constructor").is_none());
    Ok(())
}
