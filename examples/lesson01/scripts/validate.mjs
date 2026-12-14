import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const addBytes = await readFile(join(root, 'add/target/wasm32-unknown-unknown/release/hello_wasm.wasm'));
const { instance: addInstance } = await WebAssembly.instantiate(addBytes);
console.log(`add.wasm bytes=${addBytes.length}`);
console.log(`add(2,3)=${addInstance.exports.add(2, 3)}`);
console.log(`add(2147483647,1)=${addInstance.exports.add(2147483647, 1)}`);
console.log(`first64hex=${addBytes.subarray(0, 64).toString('hex').replace(/(..)/g, '$1 ').trim()}`);

const memoryBytes = await readFile(join(root, 'memory/target/wasm32-unknown-unknown/release/memory_demo.wasm'));
const { instance: memoryInstance } = await WebAssembly.instantiate(memoryBytes);
const { memory, alloc_bytes, count_vowels } = memoryInstance.exports;
const input = new TextEncoder().encode('WebAssembly');
const ptr = alloc_bytes(input.length);
new Uint8Array(memory.buffer, ptr, input.length).set(input);
console.log(`memory.wasm bytes=${memoryBytes.length}`);
console.log(`alloc_ptr=${ptr} count_vowels(WebAssembly)=${count_vowels(ptr, input.length)}`);
console.log(`memory_bytes=${memory.buffer.byteLength}`);
