import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const hex = '00 61 73 6d 01 00 00 00 01 07 01 60 02 7f 7f 01 7f 03 02 01 00 07 07 01 03 61 64 64 00 00 0a 09 01 07 00 20 00 20 01 6a 0b';
const bytes = Uint8Array.from(hex.split(/\s+/).map((x) => parseInt(x, 16)));
console.log(`hand_add_bytes=${bytes.length}`);
const { instance } = await WebAssembly.instantiate(bytes);
console.log(`hand_add(2,3)=${instance.exports.add(2, 3)}`);
console.log(`hand_add(2147483647,1)=${instance.exports.add(2147483647, 1)}`);

const corrupt = bytes.slice();
corrupt[1] = 0x62;
try {
  await WebAssembly.instantiate(corrupt);
  console.log('corrupt_magic=accepted');
} catch (e) {
  console.log(`corrupt_magic=${e.constructor.name}: ${e.message}`);
}

const square = await readFile(join(root, 'wat/square.wasm'));
const logs = [];
const { instance: sq } = await WebAssembly.instantiate(square, {
  env: { log: (n) => logs.push(n) },
});
console.log(`square(9)=${sq.exports.square(9)} host_log=${logs.join(',')}`);
try {
  await WebAssembly.instantiate(square, {});
  console.log('missing_import=accepted');
} catch (e) {
  console.log(`missing_import=${e.constructor.name}: ${e.message}`);
}

const memBytes = await readFile(join(root, 'wat/memory.wasm'));
const { instance: mem } = await WebAssembly.instantiate(memBytes);
const view = new Uint8Array(mem.exports.mem.buffer);
console.log(`memory_initial=${new TextDecoder().decode(view.subarray(0, 12))}`);
mem.exports.poke(0, 74);
console.log(`after_poke=${new TextDecoder().decode(view.subarray(0, 12))}`);
view[16] = 33;
console.log(`js_write_addr16=${view[16]} memory_bytes=${mem.exports.mem.buffer.byteLength}`);
