use ecma_semantics::{
    Eval,
    math::{self, Unary},
    number::{from_binary16, to_binary16, to_uint8_clamp},
};

fn equal_bits(actual: f64, expected: f64) {
    if expected.is_nan() {
        assert!(actual.is_nan(), "expected NaN, got {actual}");
    } else {
        assert_eq!(
            actual.to_bits(),
            expected.to_bits(),
            "{actual:?} != {expected:?}"
        );
    }
}

#[test]
fn exact_math_preserves_js_special_values_and_ties() {
    for (op, input, expected) in [
        (Unary::Round, 0.5_f64.next_down(), 0.0),
        (Unary::Round, 0.5, 1.0),
        (Unary::Round, -0.5, -0.0),
        (Unary::Round, (-0.5_f64).next_down(), -1.0),
        (Unary::Round, -0.1, -0.0),
        (Unary::Round, -1.5, -1.0),
        (
            Unary::Round,
            4_503_599_627_370_497.0,
            4_503_599_627_370_497.0,
        ),
        (Unary::Ceil, -0.1, -0.0),
        (Unary::Floor, -0.0, -0.0),
        (Unary::Trunc, -0.1, -0.0),
        (Unary::Abs, -0.0, 0.0),
        (Unary::Sign, f64::NEG_INFINITY, -1.0),
        (Unary::Sign, -0.0, -0.0),
        (Unary::Sign, f64::NAN, f64::NAN),
        (Unary::Sqrt, -0.0, -0.0),
        (Unary::Sqrt, -1.0, f64::NAN),
        (Unary::Sqrt, 4.0, 2.0),
        (Unary::Clz32, f64::INFINITY, 32.0),
        (Unary::Clz32, -1.0, 0.0),
        (Unary::Clz32, 2.0, 30.0),
        (Unary::FRound, 16_777_217.0, 16_777_216.0),
        (Unary::FRound, -2.0_f64.powi(-150), -0.0),
        (Unary::F16Round, -0.0, -0.0),
    ] {
        equal_bits(op.eval(input), expected);
    }
    equal_bits(math::imul(4_294_967_295.0, 5.0), -5.0);
    equal_bits(math::imul(f64::INFINITY, 1.0), 0.0);
    equal_bits(math::min([]), f64::INFINITY);
    equal_bits(math::max([]), f64::NEG_INFINITY);
    for values in [[-0.0, 0.0], [0.0, -0.0]] {
        equal_bits(math::min(values), -0.0);
        equal_bits(math::max(values), 0.0);
    }
    equal_bits(math::min([f64::NEG_INFINITY, f64::NAN]), f64::NAN);
    equal_bits(math::max([f64::NAN, f64::INFINITY]), f64::NAN);
    for (input, expected) in [
        (f64::NAN, 0),
        (f64::NEG_INFINITY, 0),
        (-0.1, 0),
        (0.5, 0),
        (0.5_f64.next_up(), 1),
        (1.5, 2),
        (2.5, 2),
        (254.5, 254),
        (255.1, 255),
        (f64::INFINITY, 255),
    ] {
        assert_eq!(to_uint8_clamp(input), expected, "{input}");
    }
}

#[test]
fn every_binary16_encoding_and_rounding_boundary() {
    for bits in 0..=u16::MAX {
        let value = from_binary16(bits);
        if bits & 0x7c00 == 0x7c00 && bits & 0x03ff != 0 {
            assert!(value.is_nan());
            assert!(from_binary16(to_binary16(value)).is_nan());
        } else {
            assert_eq!(to_binary16(value), bits, "{bits:#06x}");
        }
    }
    // Adjacent finite half values have an exactly representable midpoint in
    // binary64. Test the tie itself and the immediately adjacent binary64
    // values, on both signs, including the normal/subnormal transition.
    for lower in 0..0x7bff_u16 {
        let upper = lower + 1;
        let midpoint = f64::midpoint(from_binary16(lower), from_binary16(upper));
        let even = if lower & 1 == 0 { lower } else { upper };
        for (input, expected) in [
            (midpoint.next_down(), lower),
            (midpoint, even),
            (midpoint.next_up(), upper),
        ] {
            assert_eq!(to_binary16(input), expected, "{input:?}");
            assert_eq!(to_binary16(-input), expected | 0x8000, "{input:?}");
        }
    }
    for (input, expected) in [
        (65_520.0_f64.next_down(), 0x7bff),
        (65_520.0, 0x7c00),
        (65_520.0_f64.next_up(), 0x7c00),
        (f64::MAX, 0x7c00),
        (1.000_488_281_250_000_2, 0x3c01),
    ] {
        assert_eq!(to_binary16(input), expected);
        assert_eq!(to_binary16(-input), expected | 0x8000);
    }
}

#[test]
fn exact_sum_handles_intermediate_overflow_cancellation_and_zero() -> Eval<()> {
    let tiny = f64::from_bits(1);
    equal_bits(math::sum_precise([])?, -0.0);
    equal_bits(math::sum_precise([-0.0, -0.0])?, -0.0);
    equal_bits(math::sum_precise([-0.0, 0.0])?, 0.0);
    equal_bits(math::sum_precise([tiny, -tiny])?, 0.0);
    equal_bits(
        math::sum_precise([f64::MAX, f64::MAX, -f64::MAX])?,
        f64::MAX,
    );
    equal_bits(
        math::sum_precise([-f64::MAX, -f64::MAX, f64::MAX])?,
        -f64::MAX,
    );
    equal_bits(math::sum_precise([f64::MAX, f64::MAX])?, f64::INFINITY);
    equal_bits(math::sum_precise([f64::MAX, -f64::MAX, tiny])?, tiny);
    equal_bits(math::sum_precise([1e16, 1.0, -1e16])?, 1.0);
    equal_bits(math::sum_precise([1.0, 2.0_f64.powi(-53)])?, 1.0);
    equal_bits(
        math::sum_precise([1.0, 2.0_f64.powi(-53), tiny])?,
        1.0_f64.next_up(),
    );
    equal_bits(
        math::sum_precise([1.0_f64.next_up(), 2.0_f64.powi(-53)])?,
        1.0_f64.next_up().next_up(),
    );
    equal_bits(
        math::sum_precise([f64::MAX, 2.0_f64.powi(970)])?,
        f64::INFINITY,
    );
    equal_bits(
        math::sum_precise([f64::MAX, 2.0_f64.powi(970), -tiny])?,
        f64::MAX,
    );
    equal_bits(
        math::sum_precise([f64::INFINITY, f64::NEG_INFINITY])?,
        f64::NAN,
    );
    equal_bits(math::sum_precise([f64::INFINITY, 1.0])?, f64::INFINITY);
    equal_bits(math::sum_precise([f64::NEG_INFINITY, f64::NAN])?, f64::NAN);
    let mut consumed = 0;
    let values = [f64::NAN, 1.0, 2.0].into_iter().inspect(|_| consumed += 1);
    assert!(math::sum_precise(values)?.is_nan());
    assert_eq!(consumed, 3);
    Ok(())
}

// Oracle: Python Fraction.from_float, exact rational sum, then Python's
// nearest-even float conversion. The fixed xorshift stream below determines
// the inputs; cancelling prefixes and reversing each sequence stress
// widely separated exponents and order independence.
const SUM_EXPECTED: [u64; 128] = [
    0xff43_040f_94ef_74fa,
    0x7eca_9074_edac_d510,
    0xfc00_1d5b_8138_1a8a,
    0xff7a_d9f3_40e4_2fb9,
    0xf680_68e3_94c1_1890,
    0x74dc_3480_1bf9_80da,
    0xe900_7b7a_9e46_3777,
    0xef7a_d3a0_5a6c_472d,
    0x7bc9_40a9_763c_d730,
    0x7ed8_a82e_58fb_969b,
    0x7cc4_67c1_47f1_6d44,
    0xf897_cde4_bc11_c77d,
    0x7efe_4082_92f5_daa9,
    0xf8c9_f68c_f967_8eeb,
    0xf967_515e_ca71_e8d8,
    0xc93b_6f30_a960_9ba7,
    0x71d8_ae94_41b2_65c4,
    0xfc35_e7f0_9c11_bdf7,
    0xfeb8_a0c3_e7dd_0295,
    0xfe2e_bcab_10c6_440a,
    0xfe37_afbe_33cf_d767,
    0xffbd_6fde_8158_80b5,
    0x74d5_473f_6cd8_4d94,
    0xee92_bb97_f710_1b39,
    0xe5ed_75bd_a2f1_772a,
    0xf6c6_5b69_c6ab_161c,
    0x7ad4_e51d_668e_d25b,
    0x7a5c_2198_aed9_7015,
    0x66f4_e961_140c_a023,
    0xfeff_0753_d1be_f787,
    0x7a68_6e6e_c96b_5891,
    0x6b3b_30a1_3cb7_2038,
    0x7c0d_928b_0d71_707c,
    0xf931_7813_0fb3_bc19,
    0xff26_d2cd_64eb_0e00,
    0x77d7_c317_a5a1_38d3,
    0x68dc_49dd_54ca_5ade,
    0xf8de_de06_dc93_4b42,
    0x7828_9883_c415_388e,
    0xf8af_a442_db39_89ce,
    0x7f18_2fb8_be8c_a3b7,
    0xf8d7_aa65_deaf_bf25,
    0x5964_f63e_03f7_70a1,
    0xfe47_1d5f_ca99_512f,
    0xecd7_119a_9cf7_0760,
    0x7119_8863_860d_0ad5,
    0xeefb_7c0b_e030_e59b,
    0xf13c_65c3_bbaf_8970,
    0xf0dc_6e12_35ab_5fe5,
    0x7416_13c2_19e7_cfdf,
    0xfc8c_8007_7fef_d459,
    0x73ca_b133_b112_53e1,
    0xf7e9_09e5_c67e_f2de,
    0x7124_2396_f10e_0e04,
    0xf2fe_0e26_948d_3a8a,
    0x7d67_a76b_2cec_178e,
    0x7ca4_667f_0648_84d6,
    0xff03_e405_ff5f_f1e1,
    0xf0a7_40fa_23c4_0d6f,
    0xfcb8_aff4_f06f_b3da,
    0xfcd5_b71b_5774_76a0,
    0x77a5_230c_e537_c856,
    0xe542_e4bc_70ae_4af1,
    0xfdde_d35f_4a47_4dae,
    0xf24d_85a0_99e5_722d,
    0x7d56_62b1_535e_bc21,
    0x7f9a_9d30_a91e_6e34,
    0xf71a_2039_0d7c_3f82,
    0xf380_1933_ee4d_eb82,
    0x7e0b_bdcc_76b5_9fcd,
    0xe99b_9c16_a6cd_c613,
    0x6a22_9fad_3e54_d520,
    0xf95c_1dab_b1fc_d997,
    0xf3b8_f1ed_628a_5fb4,
    0xfee0_f16c_1282_82c5,
    0x761a_b19e_7028_d45b,
    0xf8a9_bdb4_407d_0f44,
    0xfd5f_9c9a_f6a1_310a,
    0xf351_7efc_c458_e87f,
    0x7f2e_5b0a_a718_a1a7,
    0xfec8_8c95_4872_7d49,
    0x6d19_2a35_818d_9cde,
    0xf2d0_9d27_3282_e630,
    0xf073_364e_8901_7d09,
    0xf9ab_7508_3804_1ec6,
    0xffa3_0115_29b5_111a,
    0x729f_ca27_87a0_c18d,
    0x7c5c_f67d_4c56_f989,
    0x7ed9_5f95_a143_58d2,
    0x7899_aef6_4d72_d677,
    0x7b5d_c48d_117d_9c9d,
    0x7d37_a7e0_78b0_57f1,
    0x6eab_4458_6c0a_e35d,
    0xfef8_7d3e_8490_6264,
    0xf8c3_a1e6_2220_2838,
    0xe6c5_5734_6653_7cd6,
    0x7d2a_c1d3_04d6_01a9,
    0xf6b4_2c9c_3fdc_81c9,
    0x7a43_165e_3c8c_ab05,
    0xf546_4cfc_2b31_f3d9,
    0x6fe6_1600_2fef_5c6d,
    0x7bb8_815e_07dc_4403,
    0xfe29_2599_487f_421d,
    0x7961_9c78_a1ef_5332,
    0x776b_4119_4ca6_3b97,
    0xfeca_e94d_fc98_0839,
    0xfb03_8d46_cfa1_62c4,
    0x7dbc_6dee_d0ab_c86b,
    0xf533_4599_32b1_02c5,
    0x698f_7983_6ddf_b0d8,
    0x7c23_a1f8_441f_5e54,
    0x7bf9_66ff_fcf3_3560,
    0xf7cc_6664_b122_dd00,
    0x7e91_13eb_5794_6971,
    0x7550_4b8b_f9d1_478d,
    0xfbb4_487f_fec0_ff5a,
    0x7a2b_043b_c232_2cf0,
    0xe91a_abd1_84b9_e408,
    0x76d8_15c6_07a7_0032,
    0x7ddf_d1a8_14f1_f393,
    0xfbc3_8473_4930_016c,
    0x7b9a_e3cc_525f_84a4,
    0x7dc6_e165_ddf6_c141,
    0xe043_2627_4c35_cff8,
    0x6eb6_53b5_0402_d8d0,
    0xfaba_e6f5_b4b9_b795,
    0xfd03_7ef2_5752_c01c,
    0x7c8a_dd4d_2c64_35cb,
];

#[test]
fn exact_sum_matches_independent_rational_oracle() -> Eval<()> {
    let mut state = 0xa11c_e5ee_df00_d123_u64;
    for (case, expected) in SUM_EXPECTED.into_iter().enumerate() {
        let mut inputs = Vec::new();
        for _ in 0..24 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let bits = if (state >> 52) & 0x7ff == 0x7ff {
                state ^ (1 << 52)
            } else {
                state
            };
            inputs.push(f64::from_bits(bits));
        }
        inputs.extend_from_within(..case % 17);
        for value in &mut inputs[24..] {
            *value = -*value;
        }
        assert_eq!(
            math::sum_precise(inputs.iter().copied())?.to_bits(),
            expected,
            "case {case}"
        );
        assert_eq!(
            math::sum_precise(inputs.iter().rev().copied())?.to_bits(),
            expected,
            "reversed case {case}"
        );
    }
    Ok(())
}
