// Loads the freestanding module (scripts/build-wasm-freestanding.sh) with plain WebAssembly.instantiate (no Emscripten glue,
// an empty import object) and drives a duel through the exported OCG_* C ABI, like crates/ocgcore-wasm/tests/abi.rs does
// natively. Also checks Lua's error path (setjmp/longjmp as wasm exceptions): an error in a script, an error raised by a
// native (Rust) function and caught by `pcall`, and one that escapes the script.
// Usage: node scripts/test-wasm-freestanding.mjs [path/to/ocgcore-wasm.wasm]
import { readFileSync } from 'node:fs';
import assert from 'node:assert/strict';

const path = process.argv[2] ?? new URL('../target/wasm32-unknown-unknown/release/ocgcore-wasm.wasm', import.meta.url);
const bytes = readFileSync(path);
const module = await WebAssembly.compile(bytes);
assert.deepEqual(WebAssembly.Module.imports(module), [], 'the module imports nothing');
const { exports: ocg } = await WebAssembly.instantiate(module, {});
const table = ocg.__indirect_function_table;
const u8 = () => new Uint8Array(ocg.memory.buffer);
const dv = () => new DataView(ocg.memory.buffer);

// --- host helpers -------------------------------------------------------------------------------------------------------
const utf8 = new TextDecoder();
const cstr = (p) => { const m = u8(); let e = p; while (m[e]) e++; return utf8.decode(m.subarray(p, e)); };
const alloc = (n) => { const p = ocg.malloc(n); assert.notEqual(p, 0); u8().fill(0, p, p + n); return p; };
const allocBytes = (b) => { const p = alloc(b.length + 1); u8().set(b, p); return p; };
const allocStr = (s) => allocBytes(new TextEncoder().encode(s));

// A JS function as a C function pointer (what Emscripten's addFunction does): a one-function wasm module that imports `f`
// with the C signature and re-exports it, placed in a new slot of the module's table. Every OCG callback takes i32s.
function addFunction(f, nparams, returnsI32) {
  const sig = [0x60, nparams, ...Array(nparams).fill(0x7f), ...(returnsI32 ? [1, 0x7f] : [0])];
  const section = (id, body) => [id, body.length, ...body];
  const name = (s) => [s.length, ...[...s].map((c) => c.charCodeAt(0))];
  const wrapper = new Uint8Array([
    0, 0x61, 0x73, 0x6d, 1, 0, 0, 0,
    ...section(1, [1, ...sig]), // type 0
    ...section(2, [1, ...name('e'), ...name('f'), 0, 0]), // import e.f: func type 0
    ...section(7, [1, ...name('f'), 0, 0]), // export f = func 0
  ]);
  const inst = new WebAssembly.Instance(new WebAssembly.Module(wrapper), { e: { f } });
  const slot = table.grow(1);
  table.set(slot, inst.exports.f);
  return slot;
}

// --- the duel -----------------------------------------------------------------------------------------------------------
const logs = [];
const scriptsAsked = [];
const cardReader = addFunction((_payload, code, data) => {
  // OCG_CardData (wasm32): code@0 alias@4 setcodes@8 type@12 level@16 attribute@20 race(u64)@24 attack@32 defense@36 ...
  const d = dv();
  d.setUint32(data + 0, code, true);
  d.setUint32(data + 12, 0x11, true); // monster | normal
  d.setUint32(data + 16, 4, true);
  d.setUint32(data + 20, 1, true);
  d.setBigUint64(data + 24, 1n, true);
  d.setInt32(data + 32, 1000, true);
  d.setInt32(data + 36, 1000, true);
}, 3, false);
const cardReaderDone = addFunction(() => {}, 2, false);
const scriptReader = addFunction((_payload, duel, name) => {
  const n = cstr(name);
  scriptsAsked.push(n);
  // answer like the C host does: OCG_LoadScript on the duel it was given (an empty script for every name)
  const buf = alloc(1);
  const r = ocg.OCG_LoadScript(duel, buf, 0, name);
  ocg.free(buf);
  return r;
}, 3, true);
const logHandler = addFunction((_payload, msg, type) => { logs.push([type, cstr(msg)]); }, 3, false);

const version = alloc(8);
ocg.OCG_GetVersion(version, version + 4);
console.log(`OCG version ${dv().getInt32(version, true)}.${dv().getInt32(version + 4, true)}`);

// OCG_DuelOptions (wasm32): seed[4]u64@0 flags@32 team1@40 team2@52 card_reader@64 payload1@68 script_reader@72 payload2@76
// log_handler@80 payload3@84 card_reader_done@88 payload4@92 enable_unsafe_libraries@96; 104 bytes
const opts = alloc(104);
{
  const d = dv();
  [1n, 2n, 3n, 4n].forEach((s, i) => d.setBigUint64(opts + i * 8, s, true));
  for (const team of [40, 52]) {
    d.setUint32(opts + team, 8000, true);
    d.setUint32(opts + team + 4, 5, true);
    d.setUint32(opts + team + 8, 1, true);
  }
  d.setUint32(opts + 64, cardReader, true);
  d.setUint32(opts + 72, scriptReader, true);
  d.setUint32(opts + 80, logHandler, true);
  d.setUint32(opts + 88, cardReaderDone, true);
}
const out = alloc(4);
assert.equal(ocg.OCG_CreateDuel(out, opts), 0, 'OCG_CreateDuel');
const duel = dv().getUint32(out, true);

// OCG_NewCardInfo (wasm32): team@0 duelist@1 code@4 con@8 loc@12 seq@16 pos@20; 24 bytes
const info = alloc(24);
for (let team = 0; team < 2; team++) {
  for (let i = 0; i < 10; i++) {
    const d = dv();
    d.setUint8(info, team);
    d.setUint32(info + 4, 100000 + team * 100 + i, true);
    d.setUint8(info + 8, team);
    d.setUint32(info + 12, 0x01, true); // deck
    d.setUint32(info + 16, i, true);
    d.setUint32(info + 20, 0x8, true); // face-down defense
    ocg.OCG_DuelNewCard(duel, info);
  }
}
ocg.OCG_StartDuel(duel);

const len = alloc(4);
let status = 2;
let total = 0;
let steps = 0;
for (; steps < 200 && status === 2; steps++) {
  status = ocg.OCG_DuelProcess(duel);
  const p = ocg.OCG_DuelGetMessage(duel, len);
  const n = dv().getUint32(len, true);
  assert.ok(n === 0 || p !== 0);
  total += n;
}
assert.equal(status, 1, `the duel should stop at the first prompt; logs: ${JSON.stringify(logs)}`);
assert.ok(total > 0, 'messages were produced');
assert.equal(ocg.OCG_DuelQueryCount(duel, 0, 0x2), 5, 'five cards drawn into the hand');
assert.ok(scriptsAsked.length > 0, 'the script reader was used');
const field = ocg.OCG_DuelQueryField(duel, len);
assert.ok(field !== 0 && dv().getUint32(len, true) > 0, 'OCG_DuelQueryField');
console.log(`duel: ${steps} OCG_DuelProcess steps, ${total} message bytes, awaiting a response; 5 cards in hand`);

// --- Lua errors ---------------------------------------------------------------------------------------------------------
const load = (name, source) => {
  const b = allocStr(source);
  const nm = allocStr(name);
  const before = logs.length;
  const r = ocg.OCG_LoadScript(duel, b, new TextEncoder().encode(source).length, nm);
  ocg.free(b);
  ocg.free(nm);
  return [r, logs.slice(before).map(([, m]) => m)];
};

// a native (Rust) function raises (`lua_error`, a longjmp = wasm throw across the Rust frame) and `pcall` catches it
let [r, got] = load('caught.lua', `
  local ok, err = pcall(Duel.GetLP)
  assert(not ok, "Duel.GetLP() with no argument must fail")
  Debug.Message("caught: " .. tostring(err))
  local ok2, err2 = pcall(error, "plain")
  assert(not ok2 and err2 == "plain")
  Debug.Message("lp " .. Duel.GetLP(0))
`);
assert.equal(r, 1, `caught.lua runs: ${JSON.stringify(got)}`);
assert.ok(got.some((m) => m.startsWith('caught: ')), JSON.stringify(got));
assert.ok(got.includes('lp 8000'), JSON.stringify(got));
console.log('pcall caught a native error:', got.find((m) => m.startsWith('caught: ')));

// a script error escapes: OCG_LoadScript answers 0 and the message is logged
[r, got] = load('boom.lua', 'error("boom from script")');
assert.equal(r, 0);
assert.ok(got.some((m) => m.includes('boom from script')), JSON.stringify(got));
console.log('uncaught script error logged:', got.find((m) => m.includes('boom')));

// a native error escapes the script
[r, got] = load('native.lua', 'Duel.GetLP()');
assert.equal(r, 0);
assert.ok(got.length > 0, 'native error logged');
console.log('uncaught native error logged:', got[0]);

// a syntax error
[r, got] = load('syntax.lua', 'this is not lua');
assert.equal(r, 0);
assert.ok(got.length > 0);

// the state survives the errors: the duel answers queries and the next script runs
[r, got] = load('after.lua', 'Debug.Message("still alive " .. Duel.GetLP(1))');
assert.equal(r, 1);
assert.deepEqual(got, ['still alive 8000']);
assert.equal(ocg.OCG_DuelQueryCount(duel, 1, 0x2), 5, 'player 2 drew five too');
assert.equal(ocg.OCG_DuelProcess(duel), 1, 'still awaiting the same response');

// the typed exports (OCGX_*): prompts as one buffer, answers checked by the engine, save and restore by replay
{
  const create = () => {
    assert.equal(ocg.OCG_CreateDuel(out, opts), 0);
    const h = dv().getUint32(out, true);
    for (let team = 0; team < 2; team++) {
      for (let i = 0; i < 10; i++) {
        const d = dv();
        d.setUint8(info, team);
        d.setUint32(info + 4, 100000 + team * 100 + i, true);
        d.setUint8(info + 8, team);
        d.setUint32(info + 12, 0x01, true);
        d.setUint32(info + 16, i, true);
        d.setUint32(info + 20, 0x8, true);
        ocg.OCG_DuelNewCard(h, info);
      }
    }
    ocg.OCG_StartDuel(h);
    return h;
  };
  const take = (p) => new Uint8Array(ocg.memory.buffer.slice(p, p + dv().getUint32(len, true)));
  const answer = (h, bytes) => {
    const b = alloc(bytes.length);
    new Uint8Array(ocg.memory.buffer).set(bytes, b);
    return ocg.OCGX_Answer(h, b, bytes.length);
  };
  const t = create();
  const first = take(ocg.OCGX_Next(t, len));
  assert.equal(first[0], 0, 'a progress, not an error');
  assert.equal(first[1], 0, 'the duel stops at a prompt');
  assert.equal(answer(t, [250]), 4, 'not a response');
  assert.equal(answer(t, [13, 1]), 2, 'a yes/no answer does not fit the idle menu');
  assert.equal(answer(t, [0, 0xe7, 0x03, 0, 0]), 3, 'Summon(999) is out of range');
  assert.ok(take(ocg.OCGX_LastError(t, len)).length > 0, 'the reason is available');
  assert.equal(answer(t, [0, 0, 0, 0, 0]), 0, 'Summon(0) is legal');
  assert.equal(answer(t, [0, 0, 0, 0, 0]), 1, 'no prompt is pending any more');
  const record = take(ocg.OCGX_Record(t, len)).slice();
  const second = take(ocg.OCGX_Next(t, len)).slice();
  const rec = alloc(record.length);
  new Uint8Array(ocg.memory.buffer).set(record, rec);
  assert.equal(ocg.OCGX_Restore(out, opts, rec, record.length), 0, 'OCGX_Restore');
  const restored = dv().getUint32(out, true);
  assert.deepEqual(take(ocg.OCGX_Next(restored, len)), second, 'the restored duel is in the same state');
  ocg.OCG_DestroyDuel(restored);
  ocg.OCG_DestroyDuel(t);
  console.log(`typed: prompt ${first.length} bytes, answers checked, restored from a ${record.length}-byte record`);
}

ocg.OCG_DestroyDuel(duel);
console.log(`ok (${bytes.length} bytes, no imports)`);
