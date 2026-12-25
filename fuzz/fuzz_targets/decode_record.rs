//! Fuzz `DuelRecord::decode`: arbitrary bytes must not panic, hang or read out of
//! bounds. The record is what a host gets after a duel and gives back to `restore`;
//! a malformed record is an error, never a crash.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = ocgcore::record::DuelRecord::decode(data);
});