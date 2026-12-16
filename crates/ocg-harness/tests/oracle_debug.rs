use ocg_harness::corpus::Corpus;
use ocg_harness::driver::{play, vanilla_oracle_duel, Responder};
use ocg_harness::oracle::OracleLib;
use std::path::PathBuf;

#[test]
#[ignore = "debug aid: prints the message id histogram of a capped duel"]
fn histogram() {
    let r = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cs = r.join("corpus/CardScripts");
    let corpus = Corpus::load(
        &[&r.join("corpus/BabelCDB/cards.cdb")],
        vec![cs.clone(), cs.join("official"), cs.join("unofficial")],
    )
    .unwrap();
    let lib = OracleLib::load(&r.join("oracle/build/libocgcore.so")).unwrap();
    let mut d = vanilla_oracle_duel(&lib, &corpus, [1, 2, 3, 4], 7);
    let t = play(&mut d, &mut Responder::new(99), 3000);
    let mut hist = std::collections::BTreeMap::new();
    let mut seq = Vec::new();
    // walk frames in the transcript (responses are tagged 0xFF + len + bytes)
    let b = &t.bytes;
    let mut i = 0;
    while i < b.len() {
        if b[i] == 0xFF {
            let n = u32::from_le_bytes(b[i + 1..i + 5].try_into().unwrap()) as usize;
            i += 5 + n;
            seq.push(("resp".to_string(), 0));
            continue;
        }
        let n = u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize;
        let id = b[i + 4];
        *hist.entry(id).or_insert(0u32) += 1;
        seq.push((format!("{id}"), n));
        i += 4 + n;
    }
    eprintln!("{hist:?}");
    eprintln!("last 40: {:?}", &seq[seq.len().saturating_sub(40)..]);
}
