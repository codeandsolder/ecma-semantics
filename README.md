# ECMAScript semantics

Parser-, VM- and heap-independent Rust implementations of ECMAScript primitive
operations. The caller supplies already-evaluated primitive operands, identity
domains, resource limits and a numerical backend. The library does not invoke
object coercion hooks, execute JavaScript, or establish that a builtin is pristine.

## Crates

- `ecma-string`: checked borrowed views and owned canonical WTF-8 strings;
  UTF-16 length, indexing, slicing, iteration, comparison, search, concatenation
  and well-formed conversion. Borrowed UnitView accepts either canonical text or a cached UTF-16 snapshot; reverse search preserves overlapping matches. No dependencies.
- `ecma-semantics`: exact primitive arithmetic and bitwise operations,
  coercions, equality/ordering, BigInt operations, complete and prefix number parsing,
  property-key classification, exact decimal Number formatting (fixed, precision, exponential), exact Math operations, direct binary16 conversion,
  streaming exact sumPrecise, shared String indexing, slicing, substring/substr, forward/reverse search, prefix/suffix tests, code-point construction, URI-component
  decoding and JSON string quoting. Implementation-dependent Math operations and
  numeric parsing share explicitly selected portable/native backends. Unknown results,
  JavaScript exceptions and resource limits are distinct.

The portable backend does not guess implementation-approximated Math results.
Exact exceptional results, including the prescribed signed-zero cases, are
resolved before an approximation hook is called. For
long decimals it compares the spec-permitted binary64 rounding alternatives
and proves a value whenever they agree; nonstandard-radix parseInt can require
a concrete backend. Native selects nearest-even parsing, including arbitrary
radices, and host transcendental functions; it is not a fingerprint of a specific
JavaScript engine.
Consumers may implement MathBackend for a pinned engine profile. Symbol handles
are scoped to the caller's identity domain. Object ToPrimitive, getters, proxies,
boxing, heap storage and source rewriting belong to the consumer.

The API is experimental. This is the initial foundation, not a complete
ECMAScript standard library: Unicode data/case/normalization, broader String builtins,
general nondecimal formatting, remaining typed-array
conversions, versioned engine math and end-to-end conformance
remain work items. Resource limits currently bound primitive binary/unary
evaluation and BigInt parsing; standalone conversion and string functions are
low-level algorithms for inputs already admitted by the caller.

## Provenance

The exact-number projection and portable exponentiation helpers originate in
codeandsolder/js-redox. The design was informed by the independent Apache-2.0
[f2i-com/zipp.org](https://github.com/f2i-com/zipp.org) project (reviewed through
the codeandsolder/zipp-fast fork at ba4b664138db5ddd23901cbe28105c11e2776351)
and by OXC's canonical WTF-8 representation. No Zipp VM source is included in
this initial implementation. Future direct extracts must preserve upstream
licensing, attribution and change notices.

## Validation

Use the workspace's pinned Rust nightly, `cargo fmt --all -- --check` and
`cargo test --locked --workspace`. Shared CI uses the organization's sccache
workflow. Test against UTF-16 reference sequences and ECMAScript/Test262
behavior; profile workloads before changing representations or adopting
engine-specific approximations.

For a bit-exact differential measurement against a local Node/V8 executable
with `Math.f16round`, run:

```sh
cargo test --locked -p ecma-semantics --test node_math -- --ignored --nocapture
```

Shared CI also runs this differential suite with a pinned Node release.
The deterministic corpus checks decimal Number formatting and covers binary64 boundaries and sampled bit patterns,
including values densely sampled in bounded transcendental domains. A mismatch
in a portable result is a test failure; native approximation discrepancies are
reported per operation, not treated as failures. NaNs are compared by category,
while signed zero and every other result retain their exact bits. This is an
engine comparison, not a proof of universal or bit-exact native conformance.
