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

## Support audit (`audit.txt`)

`TYPED=1 PSEEDS=2 CAP=300 duelbench probe all` plays every card that has a script (three copies in a vanilla deck, two seeds,
through the typed `Duel::next` / `answer` interface). A card the engine refuses ends the duel with `DuelError::Unsupported`
and its reason is printed after the card code; a line that ends after `ok N/N` is a card that plays. The checked-in file lists
13,456 cards, all of which play. It only covers what a card registers while it is played alone: an effect that a script
registers later, in combination with other cards, can still be refused (the error then names the effect).

## Save / restore check

`TYPED=1 SNAP=40 duelbench deck <deck>` takes the duel's `DuelRecord` after about 40 responses, round-trips it through
`encode`/`decode`, restores it into a second duel and plays both in lockstep for 60 steps, comparing every event, request
and the final records.
