use ocg_harness::oracle::OracleLib;
use std::path::PathBuf;

fn lib() -> Option<OracleLib> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../oracle/build/libocgcore.so");
    p.exists().then(|| OracleLib::load(&p).unwrap())
}

#[test]
fn oracle_reports_api_version() {
    let Some(l) = lib() else { return };
    assert_eq!(l.version(), (11, 0));
}

#[test]
fn duel_creation_status() {
    let Some(l) = lib() else { return };
    let (status, duel) = l.create_duel([1, 2, 3, 4], 0);
    eprintln!("status={status} created={}", duel.is_some());
    if let Some(mut d) = duel { eprintln!("logs={:?}", d.logs); let _ = d.messages(); }
}
