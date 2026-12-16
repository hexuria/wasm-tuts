#!/usr/bin/env bash
set -euo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
step() { printf '\n== %s ==\n' "$*"; }

serve_pid=
tenant_backup=
cleanup() {
  if [ -n "$serve_pid" ]; then
    kill "$serve_pid" 2>/dev/null || true
  fi
  if [ -n "$tenant_backup" ] && [ -d "$tenant_backup/tenants" ]; then
    rm -rf "$ROOT/course/02-wasmtime-deep-dives/02-multi-tenant-hardening/tenants"
    mv "$tenant_backup/tenants" "$ROOT/course/02-wasmtime-deep-dives/02-multi-tenant-hardening/tenants"
    rmdir "$tenant_backup" 2>/dev/null || true
  fi
}
trap cleanup EXIT

step 'toolchain on PATH'
# A different Node earlier on PATH (nvm, a distro package, a preinstalled
# runner Node) silently changes results: Node 22 has no JSPI, so lesson 08's
# jco async output cannot run there. Fail early instead.
node_major=$(node -p 'process.versions.node.split(".")[0]')
echo "node $(node --version) at $(command -v node); jco $(jco --version)"
if [ "$node_major" -lt 26 ]; then
  echo "node $(node --version) is first on PATH; the course needs Node 26+ (scripts/setup.sh installs 26.15.0 in /usr/local/bin)" >&2
  exit 1
fi

step 'lesson 01: core modules, wasm-bindgen and WASI'
cd "$ROOT/course/01-rust-and-webassembly/01-webassembly-in-rust-from-zero"
cargo build --manifest-path add/Cargo.toml --target wasm32-unknown-unknown --release
cargo build --manifest-path memory/Cargo.toml --target wasm32-unknown-unknown --release
node scripts/validate.mjs
cargo build --manifest-path bindgen/Cargo.toml --target wasm32-unknown-unknown --release
wasm-bindgen --target web --out-dir bindgen/pkg bindgen/target/wasm32-unknown-unknown/release/hello_bindgen.wasm
node scripts/validate-bindgen.mjs
cargo build --manifest-path wasi/Cargo.toml --target wasm32-wasip2 --release
test "$(wasmtime run wasi/target/wasm32-wasip2/release/hello.wasm Yuri)" = 'hello, Yuri from a component'

step 'lesson 02: bytes, validation, imports and memory'
cd "$ROOT/course/01-rust-and-webassembly/02-webassembly-hands-on"
wasm-tools parse wat/square.wat -o wat/square.wasm
wasm-tools parse wat/memory.wat -o wat/memory.wasm
node scripts/validate.mjs

step 'lesson 03: wasm-bindgen edge cases and components'
cd "$ROOT/course/01-rust-and-webassembly/03-crossing-the-boundary"
(cd part2 && cargo build --target wasm32-unknown-unknown --release)
wasm-bindgen --target web --out-dir part2/pkg part2/target/wasm32-unknown-unknown/release/part2.wasm
node scripts/validate-bindgen.mjs | tee /tmp/lesson03-bindgen.out
grep -q 'half(-4)=2147483646' /tmp/lesson03-bindgen.out
grep -q 'half(8) after panic=4' /tmp/lesson03-bindgen.out
grep -q 'install_panic_hook() after panic threw RuntimeError: unreachable' /tmp/lesson03-bindgen.out
(cd shapes && cargo build --target wasm32-wasip2 --release)
(cd shapes && cargo build --target wasm32-unknown-unknown --release)
wasm-tools component new shapes/target/wasm32-unknown-unknown/release/shapes.wasm -o shapes/shapes.component.wasm
test "$(wasm-tools component wit shapes/target/wasm32-wasip2/release/shapes.wasm | grep -c '^  import')" = 14
test "$(wasm-tools component wit shapes/shapes.component.wasm | grep -c '^  import')" = 0
test "$(wasmtime run --invoke 'area(circle(2.0))' shapes/shapes.component.wasm)" = '12.566370614359172'
test "$(wasmtime run --invoke 'area(rect((3.0, 4.0)))' shapes/shapes.component.wasm)" = '12'
test "$(wasmtime run --invoke 'parse-shape("rect 3 4")' shapes/shapes.component.wasm)" = 'ok(rect((3, 4)))'
wasmtime run --invoke 'parse-shape("hexagon 1")' shapes/shapes.component.wasm | grep -F 'can' | grep -F 'hexagon 1' >/dev/null
rm -rf shapes/out
jco transpile shapes/shapes.component.wasm -o shapes/out --name shapes --instantiation async --minify --no-typescript >/dev/null

step 'lesson 04: wac composition and wasmtime serve'
cd "$ROOT/course/01-rust-and-webassembly/04-components-that-meet-the-world"
cargo build --release -p counter --target wasm32-unknown-unknown
cargo build --release -p memstore --target wasm32-unknown-unknown
wasm-tools component new target/wasm32-unknown-unknown/release/counter.wasm -o counter.wasm
wasm-tools component new target/wasm32-unknown-unknown/release/memstore.wasm -o memstore.wasm
wac plug counter.wasm --plug memstore.wasm -o visits.wasm
wac compose visits.wac --dep demo:memstore=memstore.wasm --dep demo:counter=counter.wasm -o visits-composed.wasm
wasm-tools component wit visits-composed.wasm | grep -q 'export demo:visits/counter@0.1.0'
cargo build --release -p web --target wasm32-wasip2
cp target/wasm32-wasip2/release/web.wasm web.wasm
wac plug web.wasm --plug visits.wasm -o site.wasm
wasmtime serve -S cli --addr 127.0.0.1:18091 site.wasm >/tmp/lesson04-serve.log 2>&1 &
serve_pid=$!
for _ in $(seq 1 50); do curl -fsS 127.0.0.1:18091/visits/docs >/tmp/lesson04-first.json 2>/dev/null && break; sleep .1; done
curl -fsS 127.0.0.1:18091/visits/docs >/tmp/lesson04-second.json
curl -fsS '127.0.0.1:18091/hello/yuri?shout=1' | grep -qx 'HELLO, YURI!'
curl -fsS -X POST --data 'hello wasm' 127.0.0.1:18091/echo | grep -qx '10 bytes, reversed: msaw olleh'
curl -fsS 127.0.0.1:18091/headers | grep -q '^user-agent: curl/'
curl -sS -X DELETE 127.0.0.1:18091/nope | grep -qx 'no route for Method::Delete /nope'
python3 -c 'import sys; sys.stdout.write("x" * 1048577)' >/tmp/lesson04-big-body
test "$(curl -sS -o /tmp/lesson04-big-response -w '%{http_code}' -X POST --data-binary @/tmp/lesson04-big-body 127.0.0.1:18091/echo)" = 413
grep -qx 'echo body is limited to 1048576 bytes' /tmp/lesson04-big-response
kill "$serve_pid" 2>/dev/null || true
wait "$serve_pid" 2>/dev/null || true
python3 - <<'PY'
import json
one=json.loads(open('/tmp/lesson04-first.json').read())
two=json.loads(open('/tmp/lesson04-second.json').read())
assert one['visits'] == 1 and two['visits'] == 1, (one, two)
PY

step 'lesson 05: embedding Wasmtime, resources and dynamic calls'
cd "$ROOT/course/02-wasmtime-deep-dives/01-embedding-wasmtime"
cargo build --release -p plugin --target wasm32-unknown-unknown
wasm-tools component new target/wasm32-unknown-unknown/release/plugin.wasm -o plugin.wasm
cargo build --release -p plugin --target wasm32-wasip2
cp target/wasm32-wasip2/release/plugin.wasm plugin-wasi.wasm
cargo build --release -p host
./target/release/host plugin.wasm 'visit /' 'visit /' 'list stats' | tee /tmp/lesson05-basic.out
grep -q '"/: 2"' /tmp/lesson05-basic.out
grep -q 'host table: 0 live entries' /tmp/lesson05-basic.out
./target/release/host plugin.wasm 'leak 3' 'list stats' | tee /tmp/lesson05-leak.out
grep -q 'host table: 3 live entries' /tmp/lesson05-leak.out
./target/release/host --dynamic plugin.wasm 'visit /x' 'big 70000' | tee /tmp/lesson05-dynamic.out
grep -q 'QuotaExceeded(1024)' /tmp/lesson05-dynamic.out
SHOW_TABLE=1 ./target/release/host --wasi plugin-wasi.wasm 'hello cli' 'list' | tee /tmp/lesson05-wasi.out
grep -q 'captured stdout: "1 env vars visible\\nhello, ada, from cli\\n"' /tmp/lesson05-wasi.out
grep -q 'live rep 0: dyn core::any::Any' /tmp/lesson05-wasi.out

step 'lesson 06: multi-tenant hardening'
cd "$ROOT/course/02-wasmtime-deep-dives/02-multi-tenant-hardening"
cargo build --release -p tenant --target wasm32-wasip2
cp target/wasm32-wasip2/release/tenant.wasm tenant.wasm
cargo build --release -p tenant-host
./target/release/tenant-host pool 1000 16 | tee /tmp/lesson06-pool.out
grep -q '333 instances live' /tmp/lesson06-pool.out
if SKIP_DEADLINE_FIX=1 ./target/release/tenant-host epoch 5 10 0 spin >/tmp/lesson06-epoch-skip.out 2>&1; then
  echo 'epoch without initial deadline unexpectedly instantiated' >&2
  exit 1
fi
grep -q 'wasm trap: interrupt' /tmp/lesson06-epoch-skip.out
./target/release/tenant-host epoch 5 10 0 'work 1000000' spin 'work 1000' | tee /tmp/lesson06-epoch.out
grep -q 'Trap::Interrupt' /tmp/lesson06-epoch.out
grep -q 'Trap::CannotEnterComponent' /tmp/lesson06-epoch.out
./target/release/tenant-host memory 4 'alloc 1' 'alloc 2' 'alloc 8' 'alloc 1' | tee /tmp/lesson06-memory.out
grep -q 'refused' /tmp/lesson06-memory.out
./target/release/tenant-host bench 50000000 | tee /tmp/lesson06-bench.out
grep -q '^fuel' /tmp/lesson06-bench.out
if [ -d tenants ]; then
  tenant_backup=$(mktemp -d)
  mv tenants "$tenant_backup/tenants"
fi
rm -rf tenants
./target/release/tenant-host isolate | tee /tmp/lesson06-isolate.out
grep -q 'Operation not permitted' /tmp/lesson06-isolate.out
grep -q 'Trap::Interrupt' /tmp/lesson06-isolate.out
rm -rf tenants
if [ -n "$tenant_backup" ]; then
  mv "$tenant_backup/tenants" tenants
  rmdir "$tenant_backup" 2>/dev/null || true
  tenant_backup=
fi

step 'lesson 07: cold start, Wizer and allocator strategies'
cd "$ROOT/course/02-wasmtime-deep-dives/03-cold-start-and-scale"
cargo build --release -p warm --target wasm32-wasip2
cp target/wasm32-wasip2/release/warm.wasm warm.wasm
if wasmtime wizer -f init --keep-init-func -o /tmp/lesson07-no-cli.wasm warm.wasm >/tmp/lesson07-wizer-no-cli.out 2>&1; then
  echo 'wizer without -S cli unexpectedly succeeded' >&2
  exit 1
fi
grep -q 'wasi:io/poll' /tmp/lesson07-wizer-no-cli.out
wasmtime wizer -S cli -f init --keep-init-func -o warm-wizer.wasm warm.wasm >/dev/null
cargo build --release -p cold-host
./target/release/cold-host breakdown warm.wasm | tee /tmp/lesson07-breakdown.out
grep -q 'first request' /tmp/lesson07-breakdown.out
./target/release/cold-host matrix | tee /tmp/lesson07-matrix.out
grep -q 'warm-wizer.wasm' /tmp/lesson07-matrix.out
./target/release/cold-host load 1 100 fresh warm-wizer.wasm pooling | tee /tmp/lesson07-load.out
grep -q 'fresh  1 threads x 100' /tmp/lesson07-load.out

step 'lesson 08: async components and WASI 0.3'
cd "$ROOT/course/02-wasmtime-deep-dives/04-async-components-wasi-0-3"
cargo build --release -p flow --target wasm32-wasip2
cp target/wasm32-wasip2/release/flow.wasm flow.wasm
cargo build --release -p flow-host
./target/release/flow-host overlap | tee /tmp/lesson08-overlap.out
# Three 300 ms calls overlap: all done well before 600 ms. Exact
# milliseconds vary with machine load, so check a range, not a value.
overlap_last=$(sed -n 's/.*done at \([0-9]*\) ms.*/\1/p' /tmp/lesson08-overlap.out | sort -n | tail -1)
test "$overlap_last" -ge 300
test "$overlap_last" -lt 450
./target/release/flow-host overlap-sync | tee /tmp/lesson08-overlap-sync.out
sync_last=$(sed -n 's/.*done at \([0-9]*\) ms.*/\1/p' /tmp/lesson08-overlap-sync.out | sort -n | tail -1)
test "$sync_last" -ge 900
./target/release/flow-host total | grep -q 'total(1..=1000) = 500500'
./target/release/flow-host future | grep -q 'future resolved: hello from later'
./target/release/flow-host stream | tee /tmp/lesson08-stream.out
grep -q 'stream ended' /tmp/lesson08-stream.out
./target/release/flow-host many 1000 | tee /tmp/lesson08-many.out
grep -q '1000 calls of a 200 ms wait on one instance' /tmp/lesson08-many.out
cargo build --release -p p3hello --target wasm32-wasip2
cp target/wasm32-wasip2/release/p3hello.wasm p3hello.wasm
wasmtime run p3hello.wasm | tee /tmp/lesson08-p3.out
grep -q 'all three done' /tmp/lesson08-p3.out
if wasmtime run -S p3=n p3hello.wasm >/tmp/lesson08-p3-off.out 2>&1; then
  echo 'p3hello unexpectedly ran with p3 disabled' >&2
  exit 1
fi
grep -q 'wasi:clocks/monotonic-clock@0.3.0' /tmp/lesson08-p3-off.out
rm -rf jco-out
jco transpile flow.wasm -o jco-out --name flow --instantiation async --no-typescript -q
node scripts/jco-async.mjs jco-out "$(dirname "$(dirname "$(readlink -f "$(command -v jco)")")")/node_modules/@bytecodealliance/preview2-shim" | tee /tmp/lesson08-jco-async.out
grep -q 'async calls overlapped, sync calls did not' /tmp/lesson08-jco-async.out

step 'lesson 09: WIT versioning and resources'
cd "$ROOT/course/02-wasmtime-deep-dives/05-wit-api-design"
cargo build --release -p kv_guest_0_2_0 --target wasm32-wasip2
cargo build --release -p kv_guest_1_0_0 --target wasm32-wasip2
cargo build --release -p kv_guest_1_1_0 --target wasm32-wasip2
cp target/wasm32-wasip2/release/kv_guest_0_2_0.wasm guest-0.2.0.wasm
cp target/wasm32-wasip2/release/kv_guest_1_0_0.wasm guest-1.0.0.wasm
cp target/wasm32-wasip2/release/kv_guest_1_1_0.wasm guest-1.1.0.wasm
cargo build --release -p kv-host
./target/release/kv-host 1.1.0 guest-1.0.0.wasm | tee /tmp/lesson09-link.out
grep -q 'run returned: done' /tmp/lesson09-link.out
if ./target/release/kv-host 1.1.0-enum guest-1.0.0.wasm >/tmp/lesson09-enum.out 2>&1; then
  echo 'enum change unexpectedly linked' >&2
  exit 1
fi
grep -q 'wrong type' /tmp/lesson09-enum.out
./scripts/wit-matrix.sh
wasm-tools component targets ci-world guest-1.0.0.wasm
if wasm-tools component targets ci-world-0.2.12 guest-1.0.0.wasm >/tmp/lesson09-targets-exact.out 2>&1; then
  echo 'targets unexpectedly accepted different exact WASI versions' >&2
  exit 1
fi
wasm-tools component targets --semver-compatible ci-world-0.2.12 guest-1.0.0.wasm
cargo build --release -p resource-guest --target wasm32-wasip2
cp target/wasm32-wasip2/release/resource_guest.wasm blob.wasm
cargo build --release -p res-host
./target/release/res-host blob.wasm | tee /tmp/lesson09-resource.out
grep -q 'archived = ' /tmp/lesson09-resource.out
if cargo build -p resource-guest --features misuse --target wasm32-wasip2 >/tmp/lesson09-misuse.out 2>&1; then
  echo 'resource misuse unexpectedly compiled' >&2
  exit 1
fi
grep -q 'borrow of moved value' /tmp/lesson09-misuse.out

step 'all example smoke validations passed'
