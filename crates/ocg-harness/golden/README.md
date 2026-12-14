# Golden transcripts

`transcripts.txt` holds, for 6 seeds of each deck in `decks/` plus 6 vanilla duels, the outcome and an FNV-1a hash of
everything the host sees during the duel (every `process` status, every message byte, every response). It was recorded from
the engine before the performance work and is the oracle-free safety net for refactors: a change that alters any rule
evaluation, message or ordering changes a hash.

```
cargo build --release -p ocg-harness --bin duelbench
target/release/duelbench golden check    # exits 1 and lists the transcripts that differ
target/release/duelbench golden write    # re-record, only when a change is MEANT to alter behaviour
```

`duelbench` also benchmarks: `vanilla`, `deck <deck.txt> [deckB.txt]` (env `SEEDS`, `CAP`, `PHASES=1` for the setup phases).
Deck files list the main deck codes, then `extra:` and the Extra Deck codes. Needs `corpus/` (`tools/fetch_corpus.sh`).
