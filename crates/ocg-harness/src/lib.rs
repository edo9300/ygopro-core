//! Test harness: corpus, prompt decoding and a seeded random player for the Rust core.
#![allow(unsafe_code)]

/// mimalloc for every binary that links the harness.
#[cfg(feature = "mimalloc")]
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

pub mod corpus;
pub mod driver;
pub mod prompt;
pub mod rust_core;
