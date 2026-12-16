//! Plays whole vanilla duels on the oracle with the random responder.
use ocg_harness::corpus::Corpus;
use ocg_harness::driver::{play, vanilla_oracle_duel, Responder};
use ocg_harness::oracle::OracleLib;
use std::path::PathBuf;

fn setup() -> Option<(OracleLib, Corpus)> {
    let r = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (lib, cs, cdb) = (
        r.join("oracle/build/libocgcore.so"),
        r.join("corpus/CardScripts"),
        r.join("corpus/BabelCDB/cards.cdb"),
    );
    if !(lib.exists() && cs.exists() && cdb.exists()) {
        assert!(
            std::env::var_os("OCG_SKIP_ORACLE_TESTS").is_some(),
            "oracle or corpus missing: run oracle/build.sh and tools/fetch_corpus.sh"
        );
        return None;
    }
    let corpus = Corpus::load(
        &[&cdb],
        vec![cs.clone(), cs.join("official"), cs.join("unofficial")],
    )
    .unwrap();
    Some((OracleLib::load(&lib).unwrap(), corpus))
}

#[test]
fn a_vanilla_duel_plays_to_the_end_on_the_oracle() {
    let Some((lib, corpus)) = setup() else { return };
    let mut d = vanilla_oracle_duel(&lib, &corpus, [1, 2, 3, 4], 7);
    let t = play(&mut d, &mut Responder::new(99), 20_000);
    eprintln!(
        "responses={} ended={} win={:?} bytes={} hash={:016x}",
        t.responses,
        t.ended,
        t.win,
        t.bytes.len(),
        t.hash()
    );
    assert!(t.ended, "duel did not finish within the response cap");
    assert!(t.win.is_some(), "duel ended without MSG_WIN");
    assert!(t.responses > 10, "suspiciously short duel");
    assert!(t.logs.is_empty(), "oracle logged errors: {:?}", t.logs);
}

#[test]
fn many_seeds_all_finish_without_retries_or_errors() {
    let Some((lib, corpus)) = setup() else { return };
    for seed in 0..25u64 {
        let mut d = vanilla_oracle_duel(&lib, &corpus, [seed + 1, 2, 3, 4], seed);
        let t = play(&mut d, &mut Responder::new(seed * 31 + 5), 20_000);
        assert!(t.ended, "seed {seed}: duel did not finish");
        assert!(t.logs.is_empty(), "seed {seed}: {:?}", t.logs);
    }
}

/// Phase 0 self-check: separate processes (so address-space layout differs) must produce the
/// same transcript for the same inputs. Pointer-ordered containers in the C++ would show here.
#[test]
fn oracle_transcripts_are_identical_across_processes() {
    if setup().is_none() {
        return;
    }
    let exe = env!("CARGO_BIN_EXE_oracle_run");
    for (duel_seed, deck_seed, responder_seed) in [(1u64, 7u64, 99u64), (5, 3, 17), (123, 456, 789)]
    {
        let run = || {
            let out = std::process::Command::new(exe)
                .args([
                    duel_seed.to_string(),
                    deck_seed.to_string(),
                    responder_seed.to_string(),
                ])
                .output()
                .expect("spawn");
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8(out.stdout).unwrap()
        };
        let runs: Vec<String> = (0..4).map(|_| run()).collect();
        assert!(runs.iter().all(|r| *r == runs[0]), "nondeterministic across processes for seeds {duel_seed}/{deck_seed}/{responder_seed}: {runs:?}");
        eprintln!("{}", runs[0].trim());
    }
}
