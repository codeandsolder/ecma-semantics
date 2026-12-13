use ecma_string::{JsStr, JsString};

#[test]
fn every_single_unit_roundtrips() {
    for unit in 0..=u16::MAX {
        let text = JsString::from_utf16([unit]);
        assert_eq!(text.view().units().collect::<Vec<_>>(), [unit]);
        assert_eq!(
            text.view().is_well_formed(),
            !(0xd800..=0xdfff).contains(&unit)
        );
        assert_eq!(JsStr::from_wtf8(text.view().as_wtf8()), Ok(text.view()));
    }
}

#[test]
fn all_surrogate_pairs_merge_across_seams() {
    for high in 0xd800..=0xdbff {
        for low in [0xdc00, 0xddff, 0xdfff] {
            let left = JsString::from_utf16([high]);
            let right = JsString::from_utf16([low]);
            let combined = left.concat(right.view());
            assert_eq!(combined.view().units().collect::<Vec<_>>(), [high, low]);
            assert!(combined.view().is_well_formed());
            assert_eq!(combined, JsString::from_utf16([high, low]));
        }
    }
}

#[test]
fn rejects_malformed_and_noncanonical_bytes() {
    for bytes in [
        &[0xc0, 0x80][..],
        &[0xed, 0xa0, 0x80, 0xed, 0xb0, 0x80],
        &[0xf4, 0x90, 0x80, 0x80],
        &[0xe1, 0x80],
        &[0x80],
    ] {
        assert!(JsStr::from_wtf8(bytes).is_err());
    }
}

#[test]
fn unit_operations_do_not_use_scalar_boundaries() {
    let text = JsString::from("a😀b");
    let view = text.view();
    assert_eq!(view.len_utf16(), 4);
    assert_eq!(view.unit_at(1), Some(0xd83d));
    assert_eq!(view.unit_at(2), Some(0xde00));
    assert_eq!(view.code_point_at(1), Some(0x1f600));
    assert_eq!(view.code_point_at(2), Some(0xde00));
    let low = JsString::from_utf16([0xde00]);
    assert_eq!(view.slice(2..3), Some(low.clone()));
    assert_eq!(view.find(low.view(), 0), Some(2));
    assert_eq!(view.find(low.view(), 3), None);
    assert_eq!(view.slice(4..4), Some(JsString::new()));
    assert_eq!(view.slice(5..5), None);
    assert!(JsString::from("😀") < JsString::from("\u{e000}"));
    assert_eq!(low.view().to_well_formed(), JsString::from("�"));
}

#[test]
fn repeated_prefixes_and_empty_search_match_utf16_reference() {
    let text = JsString::from("ababababac");
    assert_eq!(text.view().find(JsStr::from_utf8("ababac"), 0), Some(4));
    assert_eq!(text.view().find(JsStr::from_utf8(""), usize::MAX), Some(10));
}
