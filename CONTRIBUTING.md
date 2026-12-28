# Contributing to `sacredwaves2`

`sacredwaves2` prioritizes minimal, deterministic math and transparent code over dependency sprawl. All contributions must preserve the invariants below.

## Architectural Rules

1. **Single-Sentence Module Docstrings:** Every `.rs` file must start with a single-sentence `//!` docstring describing its isolated responsibility. Every `.lean` file must include a single-sentence `/-! ... -/` docstring.
2. **Zero New External Crates:** Do not add runtime dependencies beyond `hound`, `symphonia`, `rustfft`, and `num-complex` (plus `proptest` in dev-dependencies). The local workbench uses raw `std::net::TcpListener` and plain embedded HTML/CSS/JS.
3. **Zero Clippy Suppressions:** Never use `#[allow(clippy::...)]` or `#![allow(clippy::...)]`. Fix the underlying code.
4. **Lean 4 <-> Rust `theorem_gate` Parity:** Every theorem in `proofs/SacredWaves/*.lean` must compile with zero `sorry`, `sorryAx`, or custom `axiom` declarations and map 1-to-1 to an active `#[test]` `prop_<snake_case>` invariant in `crates/sacredwaves_core/tests/theorem_gate.rs`.
5. **Portability:** Never hardcode `$HOME` or user-specific paths in code, tests, or documentation. Use `demo:corner1..4` and `$SACREDWAVES_FIXTURES_DIR`.

## Verification Commands

Run all gates before opening a pull request:

```bash
# Formal proofs (optional locally if elan is not installed; always enforced in CI)
cd proofs && lake exe cache get && lake build

# Formatting, lint, feature isolation, tests, and example
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p sacredwaves_core --no-default-features
cargo test --workspace --release
cargo run --release -p sacredwaves_core --example sculpt_demo

# Zero-file CLI smoke checks
cargo run --release -p sacredwaves_cli -- demo
cargo run --release -p sacredwaves_cli -- torture-suite --synthetic
```
