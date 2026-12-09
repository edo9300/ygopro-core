use ocg_harness::corpus::Corpus;
use ocg_harness::oracle::OracleLib;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn setup() -> Option<(OracleLib, Corpus)> {
    let r = root();
    let lib = r.join("oracle/build/libocgcore.so");
    let cs = r.join("corpus/CardScripts");
    let cdb = r.join("corpus/BabelCDB/cards.cdb");
    if !(lib.exists() && cs.exists() && cdb.exists()) {
        eprintln!("skipping: oracle or corpus not built");
        return None;
    }
    let corpus = Corpus::load(&[&cdb], vec![cs.clone(), cs.join("official"), cs.join("unofficial")]).unwrap();
    Some((OracleLib::load(&lib).unwrap(), corpus))
}

#[test]
fn oracle_reports_api_version() {
    let Some((l, _)) = setup() else { return };
    assert_eq!(l.version(), (11, 0));
}

#[test]
fn startup_scripts_load_in_the_oracle() {
    let Some((l, corpus)) = setup() else { return };
    assert!(corpus.len() > 10_000);
    let (status, duel) = l.create_duel(&corpus, [1, 2, 3, 4], 0);
    assert_eq!(status, 0);
    let mut d = duel.unwrap();
    assert!(d.load_script("constant.lua"), "logs: {:?}", d.logs());
    assert!(d.load_script("utility.lua"), "logs: {:?} missing: {:?}", d.logs(), d.missing_scripts());
    let missing = d.missing_scripts();
    assert!(missing.iter().all(|m| m == "c0.lua"), "{missing:?}");
    assert!(d.logs().is_empty(), "{:?}", d.logs());
}
