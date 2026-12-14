import { readFile } from 'node:fs/promises';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { dirname, join } from 'node:path';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const bytes = await readFile(join(root, 'part2/pkg/part2_bg.wasm'));
const mod = await import(pathToFileURL(join(root, 'part2/pkg/part2.js')).href);
await mod.default({ module_or_path: bytes });

function show(label, f) {
  try {
    console.log(`${label}=${JSON.stringify(f())}`);
  } catch (e) {
    console.log(`${label} threw ${e.constructor.name}: ${e.message}`);
  }
}

show('greet(Yuri)', () => mod.greet('Yuri'));
show('half(-4)', () => mod.half(-4));
show('half(4294967295)', () => mod.half(4294967295));
show('parse_port("443")', () => mod.parse_port('443'));
show('parse_port("65536")', () => mod.parse_port('65536'));
show('parse_port("x")', () => mod.parse_port('x'));

const c = new mod.Counter('clicks');
show('counter.bump()', () => c.bump());
show('counter.count', () => c.count);
show('counter.finish()', () => c.finish());
show('counter.bump() after finish', () => c.bump());

show('get_item([1],2) first panic', () => mod.get_item([1], 2));
show('half(8) after panic', () => mod.half(8));
show('install_panic_hook() after panic', () => mod.install_panic_hook());
show('half(10) after hook attempt', () => mod.half(10));
