import { readFile } from 'node:fs/promises';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { dirname, join } from 'node:path';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const mod = await import(pathToFileURL(join(root, 'bindgen/pkg/hello_bindgen.js')).href);
const bytes = await readFile(join(root, 'bindgen/pkg/hello_bindgen_bg.wasm'));
await mod.default({ module_or_path: bytes });
console.log(`greet(Yuri)=${mod.greet('Yuri')}`);
console.log(`generated_bytes=${bytes.length}`);
