//! Differential harness. Dev-only; unsafe FFI to the C++ oracle lives here.
#![allow(unsafe_code)]

/// mimalloc for every binary that links the harness (the oracle's C++ side keeps the C library's allocator).
#[cfg(feature = "mimalloc")]
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

pub mod core;
pub mod corpus;
pub mod driver;
pub mod oracle;
pub mod prompt;
pub mod rust_core;
