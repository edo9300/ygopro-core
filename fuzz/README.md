# Fuzz targets

`cargo-fuzz` targets for the pure-argument entry points of the core. The crate is
outside the workspace (its own `[workspace]`), so `cargo test --workspace` never
builds it.

Requirements: a nightly Rust (`cargo-fuzz` drives `-Z` flags) and `cargo-fuzz`
itself. Inside `devenv shell` the fenix nightly toolchain provides the compiler;
install the driver once with `cargo install cargo-fuzz` or take `pkgs.cargo-fuzz`.

```
cd fuzz
cargo +nightly fuzz run decode_record            # one target, default corpus
cargo +nightly fuzz run decode_record -- -max_total_time=60
```

`decode_record` feeds arbitrary bytes to `DuelRecord::decode` (the save/restore
record reader). A panic or an out-of-bounds read ends the run with a crashing
input under `fuzz/artifacts/`.