// Run jco's async transpile of flow.wasm on Node. jco's output for a
// component with async functions uses JSPI (WebAssembly.Suspending and
// WebAssembly.promising), so this needs a Node with JSPI on by default
// (Node 26.15.0 has it; Node 22 does not).
//
// usage: node scripts/jco-async.mjs <jco-out-dir> <preview2-shim-dir>
import { readFile } from 'node:fs/promises';
import { pathToFileURL } from 'node:url';
import path from 'node:path';

const [outDir, shimDir] = process.argv.slice(2);
if (!outDir || !shimDir) {
  console.error('usage: node scripts/jco-async.mjs <jco-out-dir> <preview2-shim-dir>');
  process.exit(2);
}
console.log(`node ${process.version}: WebAssembly.Suspending is ${typeof WebAssembly.Suspending}, WebAssembly.promising is ${typeof WebAssembly.promising}`);
if (typeof WebAssembly.Suspending !== 'function' || typeof WebAssembly.promising !== 'function') {
  console.error('this Node has no JSPI, so jco async output cannot run here');
  process.exit(1);
}

const shim = await import(pathToFileURL(path.join(shimDir, 'dist/nodejs/index.js')));
const { instantiate } = await import(pathToFileURL(path.resolve(outDir, 'flow.js')));

const t0 = performance.now();
const now = () => Math.round(performance.now() - t0);
const imports = {
  'demo:flow/clock': {
    // async import: the calling task waits, the instance does not
    sleep: (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
    // sync import: block the whole thread, like the Rust host's sleep-blocking
    sleepBlocking: (ms) => { const end = performance.now() + ms; while (performance.now() < end) {} },
    nowMs: () => BigInt(now()),
  },
  'wasi:cli/environment': shim.cli.environment,
  'wasi:cli/exit': shim.cli.exit,
  'wasi:cli/stderr': shim.cli.stderr,
  'wasi:cli/stdin': shim.cli.stdin,
  'wasi:cli/stdout': shim.cli.stdout,
  'wasi:cli/terminal-input': shim.cli.terminalInput,
  'wasi:cli/terminal-output': shim.cli.terminalOutput,
  'wasi:cli/terminal-stderr': shim.cli.terminalStderr,
  'wasi:cli/terminal-stdin': shim.cli.terminalStdin,
  'wasi:cli/terminal-stdout': shim.cli.terminalStdout,
  'wasi:clocks/monotonic-clock': shim.clocks.monotonicClock,
  'wasi:io/error': shim.io.error,
  'wasi:io/poll': shim.io.poll,
  'wasi:io/streams': shim.io.streams,
};
const getCoreModule = async (file) => WebAssembly.compile(await readFile(path.join(outDir, file)));
const { api } = await instantiate(getCoreModule, imports);

let start = performance.now();
const overlapped = await Promise.all(['a', 'b', 'c'].map((m) => api.slowEcho(300, m)));
const asyncMs = Math.round(performance.now() - start);
for (const line of overlapped) console.log(`  ${line}`);
console.log(`async slow-echo x3: ${asyncMs} ms`);

start = performance.now();
for (const m of ['a', 'b', 'c']) console.log(`  ${api.slowEchoSync(300, m)}`);
const syncMs = Math.round(performance.now() - start);
console.log(`sync slow-echo-sync x3: ${syncMs} ms`);

if (!(asyncMs < 600)) throw new Error(`async calls did not overlap: ${asyncMs} ms`);
if (!(syncMs >= 890)) throw new Error(`sync calls overlapped unexpectedly: ${syncMs} ms`);
console.log('jco async output ran on JSPI: async calls overlapped, sync calls did not');
