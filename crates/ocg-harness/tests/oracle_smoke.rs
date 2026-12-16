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
        // Passing silently here would hide that nothing was compared.
        assert!(
            std::env::var_os("OCG_SKIP_ORACLE_TESTS").is_some(),
            "oracle or corpus missing: run oracle/build.sh and tools/fetch_corpus.sh \
             (or set OCG_SKIP_ORACLE_TESTS=1 to skip these tests knowingly)"
        );
        eprintln!("skipping: OCG_SKIP_ORACLE_TESTS is set");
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
    assert!(
        d.load_script("utility.lua"),
        "logs: {:?} missing: {:?}",
        d.logs(),
        d.missing_scripts()
    );
    let missing = d.missing_scripts();
    assert!(missing.iter().all(|m| m == "c0.lua"), "{missing:?}");
    assert!(d.logs().is_empty(), "{:?}", d.logs());
}

/// Runs a duel of vanilla-monster decks to the first prompt and returns every
/// message byte and log line produced.
fn run_to_first_prompt(l: &OracleLib, corpus: &Corpus, seed: [u64; 4]) -> (Vec<u8>, Vec<String>) {
    use ocg_harness::oracle::Status;
    // Deterministic deck: first 40 vanilla (normal, non-tuner-ish) monsters by code.
    let mut codes: Vec<u32> = corpus
        .codes()
        .filter(|c| {
            corpus
                .card(*c)
                .is_some_and(|r| r.typ == 0x11 && r.level <= 4 && *c > 100_000)
        })
        .collect();
    codes.sort_unstable();
    let deck = &codes[..40];
    let (status, duel) = l.create_duel(corpus, seed, 0);
    assert_eq!(status, 0);
    let mut d = duel.unwrap();
    assert!(d.load_script("constant.lua") && d.load_script("utility.lua"));
    for team in 0..2u8 {
        for (i, code) in deck.iter().enumerate() {
            d.new_card(team, *code, team, 0x01, i as u32, 0x8); // LOCATION_DECK, facedown defense
        }
    }
    d.start();
    let mut bytes = Vec::new();
    for _ in 0..10_000 {
        let st = d.process();
        bytes.extend(d.messages());
        if st != Status::Continue {
            break;
        }
    }
    (bytes, d.logs())
}

#[test]
fn oracle_is_deterministic_for_a_seed() {
    let Some((l, corpus)) = setup() else { return };
    let a = run_to_first_prompt(&l, &corpus, [11, 22, 33, 44]);
    let b = run_to_first_prompt(&l, &corpus, [11, 22, 33, 44]);
    assert!(!a.0.is_empty(), "no messages; logs {:?}", a.1);
    assert_eq!(a, b);
    // NOTE: the core does not shuffle at start (hosts do), so seeds only matter once a
    // shuffle/random effect runs; that is covered by later scenarios.
    // Every frame must decode and re-encode losslessly through the Rust wire layer.
    for frame in ocgcore::wire::frames(&a.0).unwrap() {
        let m = ocgcore::message::Message::decode(frame).unwrap();
        assert_eq!(m.encode(), frame);
    }
}

/// `Duel.GetLP` as the C++ does for argument handling: count check, then one int parameter.
fn rust_getlp(
    cx: &mut ocgcore::script::lua::Cx<'_>,
) -> Result<ocgcore::script::lua::Flow, ocgcore::script::lua::ScriptError> {
    cx.check_count(1)?;
    let _player: u8 = cx.int(1)?;
    cx.push_integer(0);
    Ok(ocgcore::script::lua::Flow::Return)
}

#[test]
fn parameter_errors_are_identical_in_oracle_and_rust() {
    let Some((l, corpus)) = setup() else { return };
    let (_, duel) = l.create_duel(&corpus, [1, 2, 3, 4], 0);
    let mut d = duel.unwrap();
    assert!(d.load_script("constant.lua") && d.load_script("utility.lua"));
    let mut rust = ocgcore::script::lua::State::new();
    rust.register("getlp", rust_getlp);

    // objects as arguments: the oracle's own Group/Effect objects vs ours
    {
        use ocgcore::script::lua::ObjKind;
        rust.install_object_tables();
        let g = rust.register_object(ObjKind::Group, 1, true);
        rust.set_global_object("rg", &g);
        let e = rust.register_object(ObjKind::Effect, 1, false);
        rust.set_global_object("re", &e);
        let mut dead = rust.register_object(ObjKind::Effect, 2, false);
        rust.set_global_object("rd", &dead);
        rust.delete_object(&mut dead);
        assert!(d.exec(
            "og = Group.CreateGroup(); oe = Effect.GlobalEffect(); od = Effect.GlobalEffect()",
            "=setup"
        ));
        // a deleted object needs a duel field on the oracle side, so only live ones are compared there
        for (o, r) in [("og", "rg"), ("oe", "re")] {
            let before = d.logs().len();
            assert!(!d.exec(&format!("Duel.GetLP({o})"), "=probe"));
            let om = d.logs()[before..].last().cloned().unwrap();
            let mut rm = None;
            assert!(
                !rust.load_script(format!("getlp({r})").as_bytes(), "=probe", &mut |m| rm =
                    Some(m.to_owned()))
            );
            assert_eq!(Some(om), rm, "object argument {o}");
        }
        // our deleted marker is reported as "Deleted", as the C++ does for LuaParam::DELETED
        let mut rm = None;
        assert!(!rust.load_script(b"getlp(rd)", "=probe", &mut |m| rm = Some(m.to_owned())));
        assert_eq!(
            rm.as_deref(),
            Some("probe:1: Parameter 1 should be \"Int\" but is \"Deleted\".")
        );
    }

    let args = [
        "'x'", "nil", "{}", "print", "", "1, 2", "2.5", "-0.4", "true", "0x1ff",
    ];
    for a in args {
        let before = d.logs().len();
        let oracle_ok = d.exec(&format!("Duel.GetLP({a})"), "=probe");
        let oracle_msg = d.logs()[before..].last().cloned();
        let rust_res = rust.exec(format!("getlp({a})").as_bytes(), "=probe");
        match (oracle_ok, oracle_msg, rust_res) {
            (true, _, Ok(())) => {}
            (false, Some(om), Err(ocgcore::script::lua::LuaError::Runtime(rm))) => {
                assert_eq!(om, rm, "argument list ({a})")
            }
            (ok, msg, res) => panic!("({a}): oracle ok={ok} msg={msg:?}, rust={res:?}"),
        }
    }
}

fn rust_guarded(
    cx: &mut ocgcore::script::lua::Cx<'_>,
) -> Result<ocgcore::script::lua::Flow, ocgcore::script::lua::ScriptError> {
    cx.check_action_permission()?;
    cx.push_integer(0);
    Ok(ocgcore::script::lua::Flow::Return)
}

#[test]
fn action_guard_message_and_load_errors_match_the_oracle() {
    let Some((l, corpus)) = setup() else { return };
    let (_, duel) = l.create_duel(&corpus, [1, 2, 3, 4], 0);
    let mut d = duel.unwrap();
    assert!(d.load_script("constant.lua") && d.load_script("utility.lua"));
    let mut rust = ocgcore::script::lua::State::new();
    rust.register("guarded", rust_guarded);

    // (oracle chunk, rust chunk): an action-only call, a plain runtime error, a syntax error
    let cases = [
        ("Duel.Draw(0, 1, 0)", "guarded()"),
        ("error('boom')", "error('boom')"),
        ("x =", "x ="),
    ];
    for (oracle_src, rust_src) in cases {
        let before = d.logs().len();
        assert!(!d.exec(oracle_src, "=probe"));
        let oracle_msg = d.logs()[before..]
            .last()
            .cloned()
            .expect("oracle logged an error");
        let mut rust_msg = None;
        assert!(
            !rust.load_script(rust_src.as_bytes(), "=probe", &mut |m| rust_msg =
                Some(m.to_owned()))
        );
        assert_eq!(Some(oracle_msg), rust_msg, "case {oracle_src}");
    }
}

#[test]
fn sandbox_globals_match_the_oracle() {
    let Some((l, corpus)) = setup() else { return };
    let (_, duel) = l.create_duel(&corpus, [1, 2, 3, 4], 0);
    let mut d = duel.unwrap();
    let mut rust = ocgcore::script::lua::State::new();
    let names = [
        "_G",
        "string",
        "table",
        "math",
        "io",
        "os",
        "debug",
        "package",
        "coroutine",
        "utf8",
        "require",
        "collectgarbage",
        "dofile",
        "loadfile",
        "load",
        "loadstring",
        "print",
        "select",
        "pcall",
        "setmetatable",
        "rawget",
        "tostring",
        "next",
        "unpack",
        "getmetatable",
    ];
    for n in names {
        let before = d.logs().len();
        assert!(!d.exec(&format!("error(type({n}))"), "=p"));
        let oracle = d.logs()[before..].last().cloned().unwrap();
        let mut got = None;
        assert!(
            !rust.load_script(format!("error(type({n}))").as_bytes(), "=p", &mut |m| got =
                Some(m.to_owned()))
        );
        assert_eq!(Some(oracle), got, "type of global `{n}`");
    }
    // spot-check library contents too: same function sets in string/table/math
    for lib in ["string", "table", "math"] {
        let code = format!("local t = {{}} for k in pairs({lib}) do t[#t+1] = k end table.sort(t) error(table.concat(t, ','))");
        let before = d.logs().len();
        assert!(!d.exec(&code, "=p"));
        let oracle = d.logs()[before..].last().cloned().unwrap();
        let mut got = None;
        assert!(!rust.load_script(code.as_bytes(), "=p", &mut |m| got = Some(m.to_owned())));
        assert_eq!(Some(oracle), got, "members of `{lib}`");
    }
}

#[test]
fn rng_stream_matches_the_oracle() {
    let Some((l, corpus)) = setup() else { return };
    let seed = [0x1234_5678_9abc_def0, 2, 3, 0xffff_ffff_ffff_fff1];
    let (_, duel) = l.create_duel(&corpus, seed, 0);
    let mut d = duel.unwrap();
    let mut rng = ocgcore::rng::Xoshiro256StarStar::new(seed);
    // (min, max) pairs, with None min meaning the one-argument form `GetRandomNumber(max)`
    let mut calls = Vec::new();
    for i in 0..300i32 {
        calls.push(match i % 5 {
            0 => (None, 1 + i),
            1 => (Some(1), 6),
            2 => (Some(0), 1_000_000),
            3 => (Some(7), 7), // degenerate range
            _ => (Some(100), 200 + i),
        });
    }
    for (min, max) in calls {
        let (src, lo) = match min {
            None => (format!("error(tostring(Duel.GetRandomNumber({max})))"), 0),
            Some(m) => (
                format!("error(tostring(Duel.GetRandomNumber({m}, {max})))"),
                m,
            ),
        };
        let before = d.logs().len();
        assert!(!d.exec(&src, "=p"));
        let line = d.logs()[before..].last().cloned().unwrap();
        let got: i32 = line.rsplit(' ').next().unwrap().parse().unwrap();
        assert_eq!(got, rng.next_in_range(lo, max), "call {src}");
    }
}
