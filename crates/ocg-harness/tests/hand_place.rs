//! Fork extension md A17: `Duel::query_hand_place` against the duel itself. Runs `duelbench golden check` with
//! `PLACEQ=1`: every idle and battle prompt of the golden duels queries every hand command, and the golden transcripts must stay
//! identical (the query changes nothing the host can see); then each chosen command's place prompt is compared.
//! Needs `corpus/` (`tools/fetch_corpus.sh`); slow in a debug build, so ignored by default:
//! `cargo test --release -p ocg-harness --test hand_place -- --ignored --nocapture`.

use std::collections::BTreeMap;
use std::process::Command;

#[test]
#[ignore = "needs corpus/; run with --release --ignored"]
fn the_hand_place_query_matches_the_place_prompts() {
    let out = Command::new(env!("CARGO_BIN_EXE_duelbench"))
        .args(["golden", "check"])
        .env("PLACEQ", "1")
        .output()
        .expect("duelbench runs");
    let text = String::from_utf8_lossy(&out.stdout);
    println!("{text}");
    assert!(
        out.status.success(),
        "golden transcripts changed with the queries interleaved"
    );
    let mut counts: BTreeMap<(u32, String), usize> = BTreeMap::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("placeq kind ") else {
            continue;
        };
        let (kind, rest) = rest.split_once(": ").unwrap();
        let (outcome, n) = rest.rsplit_once(": ").unwrap();
        counts.insert(
            (kind.parse().unwrap(), outcome.to_owned()),
            n.parse().unwrap(),
        );
    }
    for ((kind, outcome), n) in &counts {
        assert!(
            !outcome.contains("DIFFERENT")
                && !outcome.contains("MISSING")
                && !outcome.contains("PROMPTED"),
            "kind {kind}: {n} x {outcome}"
        );
    }
    // every kind the md client drags from the hand was compared against a real place prompt
    // (100: a Battle Phase activation, 101: an Extra Deck card's Special Summon)
    for kind in [0u32, 3, 4, 5, 100, 101] {
        let compared: usize = counts
            .iter()
            .filter(|((k, o), _)| *k == kind && (o.ends_with("equal") || o.ends_with("contains")))
            .map(|(_, n)| n)
            .sum();
        assert!(compared > 0, "kind {kind} never compared: {counts:?}");
    }
}
