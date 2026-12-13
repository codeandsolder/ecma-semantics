//! Independent, bit-exact differential check against a locally installed Node.
//! Native discrepancies are measurements, not conformance failures.
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    io::{self, Write as _},
    process::{Command, Stdio},
};

use ecma_semantics::{
    EvalError, JsError, Native, Portable, Primitive, formatting::DecimalFormat, math::Function,
};

const UNARY: &[&str] = &[
    "abs", "ceil", "floor", "trunc", "round", "sign", "sqrt", "fround", "f16round", "clz32",
    "acos", "acosh", "asin", "asinh", "atan", "atanh", "cbrt", "cos", "cosh", "exp", "expm1",
    "log", "log1p", "log10", "log2", "sin", "sinh", "tan", "tanh",
];
const BINARY: &[&str] = &["imul", "pow", "atan2", "hypot", "min", "max"];

// Read and write bit patterns, not JSON numbers or decimal approximations.
// This also preserves negative zero and avoids comparing unobservable NaN payloads.
const ORACLE: &str = r"
const fs = require('node:fs');
const bits = new DataView(new ArrayBuffer(8));
function decode(hex) {
    bits.setBigUint64(0, BigInt('0x' + hex));
    return bits.getFloat64(0);
}
function encode(value) {
    if (Number.isNaN(value)) return 'nan';
    bits.setFloat64(0, value);
    return bits.getBigUint64(0).toString(16);
}
const rows = fs.readFileSync(0, 'utf8').trimEnd().split('\n');
const results = rows.map(row => {
    const [name, ...args] = row.split(' ');
    if (name.startsWith('to')) {
        const [value, count] = args.map(decode);
        try { return value[name](count); }
        catch (error) { return 'throws:' + error.name; }
    }
    const fn = Math[name];
    if (typeof fn !== 'function') return 'unsupported';
    return encode(fn(...args.map(decode)));
});
process.stdout.write(results.join('\n') + '\n');
";

struct Case {
    name: &'static str,
    arguments: Vec<f64>,
}

const fn next_bits(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

const BOUNDARIES: [f64; 27] = [
    0.0,
    -0.0,
    f64::NAN,
    f64::INFINITY,
    f64::NEG_INFINITY,
    f64::MAX,
    f64::MIN,
    f64::MIN_POSITIVE,
    -f64::MIN_POSITIVE,
    f64::from_bits(1),
    -f64::from_bits(1),
    0.5,
    0.5_f64.next_down(),
    0.5_f64.next_up(),
    -0.5,
    1.0,
    1.0_f64.next_down(),
    1.0_f64.next_up(),
    -1.0,
    2.0,
    -2.0,
    65504.0,
    65520.0,
    65520.0_f64.next_down(),
    4_294_967_295.0,
    4_294_967_296.0,
    9_007_199_254_740_992.0,
];

fn corpus() -> Vec<Case> {
    let boundaries = BOUNDARIES;
    let mut cases = Vec::new();
    let mut seed = 0xbebc_1234_5678_9abc;
    for &name in UNARY {
        let values = boundaries.into_iter().chain((0..1024).flat_map(|_| {
            let arbitrary = f64::from_bits(next_bits(&mut seed));
            // Dense coverage around the bounded transcendental domains,
            // in addition to uniformly sampled binary64 bit patterns.
            let unit = f64::from_bits(0x3ff0_0000_0000_0000 | (next_bits(&mut seed) >> 12)) - 1.0;
            [
                arbitrary,
                unit.mul_add(2.0, -1.0),
                unit.mul_add(1500.0, -750.0),
            ]
        }));
        cases.extend(values.map(|value| Case {
            name,
            arguments: vec![value],
        }));
    }
    for &name in BINARY {
        for left in boundaries {
            for right in boundaries {
                cases.push(Case {
                    name,
                    arguments: vec![left, right],
                });
            }
        }
        for _ in 0..1024 {
            let left = f64::from_bits(next_bits(&mut seed));
            let right = f64::from_bits(next_bits(&mut seed));
            cases.push(Case {
                name,
                arguments: vec![left, right],
            });
        }
    }
    for name in ["hypot", "min", "max"] {
        for arguments in [
            vec![],
            vec![-0.0],
            vec![f64::MAX, 1.0, f64::MAX],
            vec![f64::NAN, f64::INFINITY, -0.0],
            vec![3.0, 4.0, 12.0],
        ] {
            cases.push(Case { name, arguments });
        }
    }
    cases
}

fn query_node(cases: &[Case]) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let mut input = String::new();
    for case in cases {
        input.push_str(case.name);
        for value in &case.arguments {
            write!(input, " {:016x}", value.to_bits())?;
        }
        input.push('\n');
    }
    let mut child = Command::new("node")
        .args(["-e", ORACLE])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("missing Node stdin"))?
        .write_all(input.as_bytes())?;
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "Node oracle failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ))
        .into());
    }
    Ok(String::from_utf8(output.stdout)?
        .lines()
        .map(str::to_owned)
        .collect())
}

fn matches_oracle(value: f64, expected: &str) -> bool {
    if expected == "nan" {
        value.is_nan()
    } else {
        u64::from_str_radix(expected, 16).is_ok_and(|bits| value.to_bits() == bits)
    }
}

#[derive(Default)]
struct Statistics {
    exact: usize,
    approximate: usize,
    native_differences: usize,
}

#[test]
#[ignore = "requires local Node with Math.f16round; run explicitly to measure engine differences"]
fn portable_math_matches_node_and_native_differences_are_measured()
-> Result<(), Box<dyn std::error::Error>> {
    let cases = corpus();
    let results = query_node(&cases)?;
    assert_eq!(results.len(), cases.len());
    let mut stats = BTreeMap::<&str, Statistics>::new();
    for (case, expected) in cases.iter().zip(&results) {
        assert_ne!(expected, "unsupported", "Math.{} is unavailable", case.name);
        let function = Function::from_name(case.name).ok_or_else(|| io::Error::other(case.name))?;
        let operands = || case.arguments.iter().copied().map(Primitive::Number);
        let stats = stats.entry(case.name).or_default();
        match function.call(operands(), &Portable) {
            Ok(value) => {
                stats.exact += 1;
                assert!(
                    matches_oracle(value, expected),
                    "portable Math.{}({:?}): {:016x} != {expected}",
                    case.name,
                    case.arguments,
                    value.to_bits()
                );
            }
            Err(EvalError::ImplementationDependent) => stats.approximate += 1,
            Err(error) => {
                return Err(io::Error::other(format!(
                    "unexpected Math.{} error: {error:?}",
                    case.name
                ))
                .into());
            }
        }
        let native = function
            .call(operands(), &Native)
            .map_err(|error| io::Error::other(format!("native Math.{}: {error:?}", case.name)))?;
        stats.native_differences += usize::from(!matches_oracle(native, expected));
    }
    println!("{} Math invocations", cases.len());
    for (name, stats) in stats {
        println!(
            "{name:9} exact={:5} approximate={:5} native_differences={:5}",
            stats.exact, stats.approximate, stats.native_differences
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires pinned Node; semantic CI invokes explicitly"]
fn decimal_formatting_matches_node() -> Result<(), Box<dyn std::error::Error>> {
    let mut seed = 0x7fed_abcd_1243_9876;
    let values = BOUNDARIES
        .into_iter()
        .chain([
            1e-6,
            1e-6_f64.next_down(),
            1e-7,
            1e21,
            1e21_f64.next_down(),
            9.999,
            2.55,
            1.25,
            0.125,
        ])
        .chain((0..1024).map(|_| f64::from_bits(next_bits(&mut seed))))
        .collect::<Vec<_>>();
    let counts = [
        None,
        Some(-1.0),
        Some(0.0),
        Some(1.0),
        Some(2.0),
        Some(6.0),
        Some(17.0),
        Some(50.0),
        Some(100.0),
        Some(101.0),
        Some(f64::NAN),
        Some(f64::INFINITY),
    ];
    let cases = ["toFixed", "toExponential", "toPrecision"]
        .into_iter()
        .flat_map(|name| {
            values.iter().flat_map(move |&value| {
                counts.into_iter().map(move |count| {
                    let arguments = core::iter::once(value).chain(count).collect();
                    Case { name, arguments }
                })
            })
        })
        .collect::<Vec<_>>();
    let results = query_node(&cases)?;
    assert_eq!(results.len(), cases.len());
    for (case, expected) in cases.iter().zip(&results) {
        let method = match case.name {
            "toFixed" => DecimalFormat::Fixed,
            "toExponential" => DecimalFormat::Exponential,
            _ => DecimalFormat::Precision,
        };
        let count = case
            .arguments
            .get(1)
            .map_or(Primitive::Undefined, |&value| Primitive::Number(value));
        let result = method.call(case.arguments[0], count, &Portable);
        if expected == "throws:RangeError" {
            assert_eq!(
                result,
                Err(EvalError::Throws(JsError::RangeError)),
                "{} {:?}",
                case.name,
                case.arguments
            );
        } else {
            assert_eq!(
                result.as_deref(),
                Ok(expected.as_str()),
                "{} {:?}",
                case.name,
                case.arguments
            );
        }
    }
    println!("{} decimal formatting invocations", cases.len());
    Ok(())
}
