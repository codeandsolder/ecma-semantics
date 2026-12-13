use ecma_semantics::{EvalError, JsError, JsStr, JsString, UnitView, string};

#[test]
fn indexing_and_search_observe_code_units_in_both_representations() {
    let units = [0x61, 0xd83d, 0xde00, 0xd800, 0x62, 0x61];
    let text = JsString::from_utf16(units);
    let low = JsString::from_utf16([0xde00]);
    for view in [UnitView::Text(text.view()), UnitView::Snapshot(&units)] {
        assert_eq!(string::char_at(view, f64::NAN), JsString::from("a"));
        assert_eq!(string::char_at(view, -1.0), JsString::new());
        assert_eq!(
            string::char_code_at(view, 2.9).to_bits(),
            f64::from(0xde00u16).to_bits()
        );
        assert!(string::char_code_at(view, f64::INFINITY).is_nan());
        assert_eq!(string::code_point_at(view, 1.0), Some(0x1f600));
        assert_eq!(string::code_point_at(view, 2.0), Some(0xde00));
        assert_eq!(string::code_point_at(view, 3.0), Some(0xd800));
        assert_eq!(string::code_point_at(view, 6.0), None);
        assert_eq!(string::at(view, -1.9), Some(JsString::from("a")));
        assert_eq!(string::at(view, -7.0), None);
        assert_eq!(string::at(view, f64::NEG_INFINITY), None);
        assert_eq!(string::slice(view, -4.0, Some(-3.0)), low);
        assert_eq!(string::slice(view, 3.0, Some(2.0)), JsString::new());
        assert_eq!(string::substring(view, 3.0, Some(2.0)), low);
        assert_eq!(
            string::substring(view, -1.0, Some(1.0)),
            JsString::from("a")
        );
        assert_eq!(string::substr(view, -4.0, Some(1.0)), low);
        assert_eq!(string::substr(view, 2.0, Some(-1.0)), JsString::new());
        assert_eq!(string::index_of(view, low.view(), 0.0), Some(2));
        assert_eq!(string::index_of(view, low.view(), 2.1), Some(2));
        assert_eq!(string::index_of(view, low.view(), 3.0), None);
        assert_eq!(string::last_index_of(view, "a".into(), None), Some(5));
        assert_eq!(
            string::last_index_of(view, "a".into(), Some(f64::NAN)),
            Some(5)
        );
        assert_eq!(string::last_index_of(view, "a".into(), Some(-1.0)), Some(0));
        assert!(string::starts_with(view, low.view(), 2.0));
        assert!(string::ends_with(view, low.view(), Some(3.0)));
        assert!(!string::ends_with(view, low.view(), None));
        assert!(string::includes(view, low.view(), 2.0));
        assert!(!string::includes(view, low.view(), 3.0));
        assert_eq!(
            string::last_index_of(view, JsStr::from_utf8(""), Some(f64::INFINITY)),
            Some(6)
        );
    }
}

#[test]
fn from_code_point_accepts_surrogates_but_rejects_nonintegral_values() {
    assert_eq!(
        string::from_code_point([0x61u16.into(), 0x1f600u32.into(), 0xd800u16.into()]),
        Ok(JsString::from_utf16([0x61, 0xd83d, 0xde00, 0xd800]))
    );
    assert_eq!(
        string::from_code_point([0xd83du16.into(), 0xde00u16.into()]),
        Ok(JsString::from("😀"))
    );
    for number in [1.5, -1.0, f64::NAN, f64::INFINITY, 0x11_0000u32.into()] {
        assert_eq!(
            string::from_code_point([number]),
            Err(EvalError::Throws(JsError::RangeError))
        );
    }
}

#[test]
fn string_method_dispatch_coerces_only_consumed_arguments_and_admits_work()
-> ecma_semantics::Eval<()> {
    use ecma_semantics::{Portable, Primitive as P, SymbolId, Value, string::Method};
    let text = UnitView::Text("ababa".into());
    let unexpected = P::Symbol(SymbolId(0));
    let never = |_| Err(EvalError::ResourceLimit);
    let admitted = |_| Ok(());
    let value = Method::At.call(text, [P::String("-1".into()), unexpected], &Portable, never)?;
    assert!(matches!(value, Value::String(value) if value == JsString::from("a")));
    assert!(matches!(
        Method::CodePointAt.call(text, [P::Number(5.0)], &Portable, never)?,
        Value::Undefined
    ));
    assert!(
        matches!(Method::LastIndexOf.call(text, [P::String("aba".into()), P::Undefined, unexpected], &Portable, admitted)?, Value::Number(value) if value.to_bits() == 2.0_f64.to_bits())
    );
    assert!(matches!(
        Method::EndsWith.call(text, [P::String("aba".into())], &Portable, admitted)?,
        Value::Boolean(true)
    ));
    assert!(matches!(
        Method::EndsWith.call(
            text,
            [P::String("aba".into()), P::Null],
            &Portable,
            admitted
        )?,
        Value::Boolean(false)
    ));
    let mut charged = 0;
    let value =
        Method::Substring.call(text, [P::Number(4.0), P::Number(1.0)], &Portable, |work| {
            charged = work;
            Ok(())
        })?;
    assert_eq!(charged, 3);
    assert!(matches!(value, Value::String(value) if value == JsString::from("bab")));
    assert!(matches!(
        Method::Slice.call(text, [], &Portable, never),
        Err(EvalError::ResourceLimit)
    ));
    assert!(matches!(
        Method::IndexOf.call(text, [unexpected], &Portable, never),
        Err(EvalError::Throws(JsError::TypeError))
    ));
    assert!(matches!(
        Method::IndexOf.call(text, [P::String("a".into()), unexpected], &Portable, never),
        Err(EvalError::Throws(JsError::TypeError))
    ));
    Ok(())
}
