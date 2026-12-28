# Contributing to `sacredwaves2`

`sacredwaves2` prioritizes minimal, deterministic math and transparent code over dependency sprawl. All contributions must preserve the invariants below.

## Architectural Rules

1. **Single-Sentence Module Docstrings:** Every `.rs` file must start with a single-sentence `//!` docstring describing its isolated responsibility. Every `.lean` file must include a single-sentence `/-! ... -/` docstring.
2. **Rustdoc Completeness:** `sacredwaves_core` enables `#![warn(missing_docs)]`; all `pub` items, fields, and variants require `///` comments so `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` passes cleanly.
3. **Zero New External Crates:** Do not add runtime dependencies beyond `hound`, `symphonia`, `rustfft`, and `num-complex` (plus `proptest` in dev-dependencies). The local workbench uses raw `std::net::TcpListener` and vanilla HTML/CSS/JS.
4. **Zero Clippy Suppressions:** Never use `#[allow(clippy::...)]` or `#![allow(clippy::...)]`. Fix the underlying idioms directly.
5. **Lean 4 <-> Rust `theorem_gate` Parity:** Every non-private `theorem` and `lemma` in `proofs/SacredWaves/*.lean` must compile with zero `sorry`, `sorryAx`, or custom `axiom` declarations and map 1-to-1 to an active `#[test]` `prop_<snake_case>` invariant in `crates/sacredwaves_core/tests/theorem_gate.rs`.
6. **Portability:** Never hardcode `$HOME` or author-specific paths in code, tests, defaults, or docs. Use `demo:corner1..4` and `$SACREDWAVES_FIXTURES_DIR`.

## Verification Commands

Run all gates before opening a pull request:

```sh
# Formal proofs & axiom audit (optional locally without elan; enforced in CI)
cd proofs && lake exe cache get && lake build && lake env lean SacredWaves/AxiomAudit.lean
! grep -rnE '\b(sorry|sorryAx|axiom)\b' SacredWaves.lean SacredWaves/

# Formatting, lint, docs, feature isolation, tests, and examples
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
cargo test -p sacredwaves_core --no-default-features
cargo test --workspace --release
cargo run --release -p sacredwaves_core --example sculpt_demo
cargo run --release -p sacredwaves_core --example chimera_demo

# Zero-file CLI & installer smoke checks
sh -n scripts/install.sh
cargo run --release -p sacredwaves_cli -- demo
cargo run --release -p sacredwaves_cli -- torture-suite --synthetic
```
