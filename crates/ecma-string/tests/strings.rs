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
    let supplementary = JsString::from("😀");
    let private_use = JsString::from("\u{e000}");
    assert!(supplementary < private_use);
    assert_eq!(low.view().to_well_formed(), JsString::from("�"));
}

#[test]
fn repeated_prefixes_and_empty_search_match_utf16_reference() {
    let text = JsString::from("ababababac");
    assert_eq!(text.view().find(JsStr::from_utf8("ababac"), 0), Some(4));
    assert_eq!(text.view().find(JsStr::from_utf8(""), usize::MAX), Some(10));
}

#[test]
fn append_preserves_length_and_canonical_seams_for_mixed_inputs() {
    // Includes both surrogate boundaries, ASCII, BMP and complete pairs.
    let samples: &[&[u16]] = &[
        &[],
        &[0],
        &[0x61],
        &[0xe000],
        &[0xd800],
        &[0xdbff],
        &[0xdc00],
        &[0xdfff],
        &[0xd83d, 0xde00],
        &[0xdc00, 0xd800],
        &[0xd800, 0xd800],
        &[0xdc00, 0xdc00],
        &[0x61, 0xd800, 0x62],
    ];
    for first in samples {
        for second in samples {
            for third in samples {
                let mut expected = Vec::new();
                let mut actual = JsString::new();
                for fragment in [first, second, third] {
                    expected.extend_from_slice(fragment);
                    let fragment = JsString::from_utf16(fragment.iter().copied());
                    actual.append(fragment.view());
                    assert_eq!(actual.units().collect::<Vec<_>>(), expected);
                    assert_eq!(actual.len_utf16(), expected.len());
                    let utf8 = String::from_utf16(&expected).ok();
                    assert_eq!(actual.as_utf8(), utf8.as_deref());
                    assert_eq!(actual.view().is_well_formed(), utf8.is_some());
                    assert_eq!(actual, JsString::from_utf16(expected.iter().copied()));
                    assert_eq!(JsStr::from_wtf8(actual.view().as_wtf8()), Ok(actual.view()));
                }
            }
        }
    }
}

#[test]
fn repeated_surrogate_appends_remain_lossless() {
    let high = JsString::from_utf16([0xd83d]);
    let low = JsString::from_utf16([0xde00]);
    let mut actual = JsString::from("prefix");
    for _ in 0..4096 {
        actual.append(high.view());
        assert!(!actual.view().is_well_formed());
        actual.append(low.view());
        assert!(actual.view().is_well_formed());
    }
    assert_eq!(actual.len_utf16(), 8198);
    assert_eq!(
        actual.into_utf8(),
        Ok(format!("prefix{}", "😀".repeat(4096)))
    );
}

#[test]
fn split_and_search_observe_nonoverlapping_unit_sequences() {
    use ecma_string::{find_units, split};
    let text = JsString::from("a😀a😀");
    let low = JsString::from_utf16([0xde00]);
    let parts = split(text.view(), low.view(), u32::MAX);
    assert_eq!(
        parts
            .iter()
            .map(|s| s.units().collect::<Vec<_>>())
            .collect::<Vec<_>>(),
        [vec![0x61, 0xd83d], vec![0x61, 0xd83d], vec![]]
    );
    assert_eq!(
        split(text.view(), JsStr::from_utf8(""), 2),
        [JsString::from("a"), JsString::from_utf16([0xd83d])]
    );
    assert_eq!(
        split(JsStr::from_utf8(""), JsStr::from_utf8(""), u32::MAX),
        Vec::<JsString>::new()
    );
    assert_eq!(
        split(JsStr::from_utf8(""), JsStr::from_utf8("x"), u32::MAX),
        [JsString::new()]
    );
    assert_eq!(
        split(JsStr::from_utf8("aaaaa"), JsStr::from_utf8("aa"), u32::MAX),
        [JsString::new(), JsString::new(), JsString::from("a")]
    );
    let units: Vec<_> = text.units().collect();
    for start in 0..=units.len() + 1 {
        assert_eq!(
            find_units(&units, &[0xde00], start),
            text.view().find(low.view(), start)
        );
        assert_eq!(find_units(&units, &[], start), Some(start.min(units.len())));
    }
}

fn short_strings(maximum: usize) -> Vec<Vec<u16>> {
    let alphabet = [0x61, 0x62, 0xd83d, 0xde00];
    let mut result = vec![vec![]];
    let mut previous = result.clone();
    for _ in 0..maximum {
        let next = previous
            .iter()
            .flat_map(|prefix| {
                alphabet.into_iter().map(move |unit| {
                    let mut value = prefix.clone();
                    value.push(unit);
                    value
                })
            })
            .collect::<Vec<_>>();
        result.extend(next.iter().cloned());
        previous = next;
    }
    result
}

#[test]
fn forward_reverse_and_anchored_search_match_utf16_reference() {
    use ecma_string::UnitView;
    let needles = short_strings(3)
        .into_iter()
        .map(|units| {
            let text = JsString::from_utf16(units.iter().copied());
            (units, text)
        })
        .collect::<Vec<_>>();
    for haystack in short_strings(4) {
        let text = JsString::from_utf16(haystack.iter().copied());
        for (needle, pattern) in &needles {
            for position in 0..=haystack.len() + 1 {
                let clamped = position.min(haystack.len());
                let (first, last) = if needle.is_empty() {
                    (Some(clamped), Some(clamped))
                } else {
                    (
                        haystack[clamped..]
                            .windows(needle.len())
                            .position(|window| window == needle)
                            .map(|offset| clamped + offset),
                        haystack
                            .windows(needle.len())
                            .enumerate()
                            .take_while(|(offset, _)| *offset <= clamped)
                            .filter_map(|(offset, window)| (window == needle).then_some(offset))
                            .last(),
                    )
                };
                let anchored = position
                    .checked_add(needle.len())
                    .and_then(|end| haystack.get(position..end))
                    .is_some_and(|window| window == needle);
                for view in [UnitView::Text(text.view()), UnitView::Snapshot(&haystack)] {
                    assert_eq!(
                        view.find(pattern.view(), position),
                        first,
                        "{haystack:?} {needle:?} {position}"
                    );
                    assert_eq!(
                        view.rfind(pattern.view(), position),
                        last,
                        "{haystack:?} {needle:?} {position}"
                    );
                    assert_eq!(
                        view.matches_at(pattern.view(), position),
                        anchored,
                        "{haystack:?} {needle:?} {position}"
                    );
                }
            }
        }
    }
}
