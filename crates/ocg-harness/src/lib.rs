//! Differential harness. Dev-only; unsafe FFI to the C++ oracle lives here.
#![allow(unsafe_code)]

pub mod core;
pub mod corpus;
pub mod driver;
pub mod oracle;
pub mod prompt;
pub mod rust_core;
