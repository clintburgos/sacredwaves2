## Summary

<!-- Describe what this PR changes and why in 1-3 concise sentences. -->

## Verification Checklist

- [ ] Every new or modified `.rs` file starts with a single-sentence `//!` docstring; every `.lean` file has a single-sentence `/-! ... -/` docstring.
- [ ] Zero new external crates added (`Cargo.toml` dependencies unchanged) and zero web frameworks introduced.
- [ ] Zero `#[allow(clippy::...)]` or `#![allow(clippy::...)]` suppressions added.
- [ ] Lean 4 proofs and `crates/sacredwaves_core/tests/theorem_gate.rs` remain 1-to-1 aligned with zero `sorry`, `sorryAx`, or custom `axiom` declarations.
- [ ] Local gates pass:
  - `cd proofs && lake exe cache get && lake build && lake env lean SacredWaves/AxiomAudit.lean`
  - `sh -n scripts/install.sh`
  - `node --check crates/sacredwaves_core/web/app.js`
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`
  - `cargo test -p sacredwaves_core --no-default-features`
  - `cargo test --workspace --release`
  - `cargo run --release -p sacredwaves_core --example sculpt_demo`
  - `cargo run --release -p sacredwaves_core --example chimera_demo`
  - `cargo run --release -p sacredwaves_cli -- demo`
  - `cargo run --release -p sacredwaves_cli -- torture-suite --synthetic`
  - MSRV (`1.85.0`): `cargo check --workspace && cargo test -p sacredwaves_core --no-default-features`
