import { readFileSync, writeFileSync } from 'node:fs';
const [pkg, tpl, data, out] = process.argv.slice(2);
const m = await import(pkg + '/tplspike.js');
const t0 = performance.now();
await m.default({ module_or_path: readFileSync(pkg + '/tplspike_bg.wasm') });
const t1 = performance.now();
const bytes = readFileSync(tpl);
const a = JSON.parse(m.analyze(bytes));
const t2 = performance.now();
const json = readFileSync(data, 'utf8');
let o; const ts = [];
for (let i = 0; i < 5; i++) { const s = performance.now(); o = m.render(bytes, json); ts.push(performance.now() - s); }
writeFileSync(out, o);
console.log(JSON.stringify({ init_ms: (t1-t0).toFixed(1), analyze_ms: (t2-t1).toFixed(1), layouts: a.slides.map(s=>s.layout), render_ms: ts.map(x=>x.toFixed(0)), bytes: o.length }));
try { m.render(bytes, '{"slides":[{"layout":"nope"}]}'); } catch (e) { console.log('error surfaced:', e.message); }
