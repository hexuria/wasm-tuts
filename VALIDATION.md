# Validation report

Date: 2026-12-14. Every result below comes from a command run in this repository or from the cited official document; no output was invented.

## Machine and environment

Validation machine: Ubuntu 22.04 x86_64 Linux 6.8.0-1061-aws, 32 vCPUs (`Intel(R) Xeon(R) Platinum 8259CL CPU @ 2.50GHz`), 125 GiB RAM. Timings are hardware-specific.

The reproducible pinned environment is installed by `scripts/setup.sh`. It explicitly installs `python3` as well as the compiler/system packages because the lesson 04 HTTP assertions use Python:

| Tool | Exact version or result |
|---|---|
| rustup | 1.29.3 (edbc831ce 2026-11-02) |
| pinned rustc/cargo | rustc 1.97.1 (8bab26f4f 2026-07-14), cargo 1.97.1 |
| current stable rustc, checked separately | rustc 1.100.1 (20ddd0171 2026-11-25) |
| Rust targets in pinned toolchain | wasm32-unknown-unknown, wasm32-wasip2 |
| Node / npm | v26.15.0 / 11.21.3 |
| @bytecodealliance/jco | 1.43.0 |
| wasm-bindgen CLI and crate | 0.2.130 |
| wasm-tools | 1.264.0 (9929c14cf 2026-12-02) |
| wit-bindgen CLI/crate | 0.64.1 |
| Wasmtime CLI/crate | CLI 51.0.1 (af889753a 2026-12-04), crate 51.0.1 |
| wac-cli | 0.12.1 |
| wasm-opt/binaryen | wasm-opt version 134, release archive `version_134.a` |
| Typst | 0.15.1 (9dfd3a08), used for PDF book generation |
| Wizer | `wasmtime wizer` subcommand of Wasmtime 51.0.1; it has no `--version` flag |

Clean-machine proof: `docker run --rm -v "$PWD:/repo" -w /repo ubuntu:24.04 bash -lc './scripts/setup.sh'` exited 0 and printed the versions above.

## Reproduce everything

```sh
./scripts/setup.sh
./scripts/validate-examples.sh
```

The validation script builds every crate/project under `course/01-rust-and-webassembly/01-webassembly-in-rust-from-zero` through `course/02-wasmtime-deep-dives/05-wit-api-design`, runs the Node validators, composes components, starts `wasmtime serve`, invokes the Rust hosts, checks the WIT matrix and target checks, and confirms expected failure cases. CI runs the same two commands in `.github/workflows/validate.yml`.

## Required claims

| # | Claim | Result | Evidence |
|---|---|---|---|
| 1 | wasm-bindgen glue converts `u32` with `>>> 0` with no range check, so `half(-4)` returns 2147483646 | **Partly wrong mechanism; numeric result confirmed** | `half(-4)=2147483646`. Generated `half` calls `wasm.half(n)` directly; only the return uses `ret >>> 0`. Input wrapping comes from JS-to-wasm numeric conversion. The `option<u32>` path does use `(n) >>> 0`. See `course/01-rust-and-webassembly/03-crossing-the-boundary/part2/pkg/part2.js` after building. |
| 2 | After a panic the instance still answers calls but `set_hook` traps | **Confirmed** | `get_item([1],2)` threw `RuntimeError: unreachable`; `half(8) after panic=4`; `install_panic_hook() after panic threw RuntimeError: unreachable`; `half(10)=5` afterward. |
| 3 | A wasm32-wasip2 build that prints nothing still imports about 14 WASI interfaces | **Confirmed exactly** | `wasm-tools component wit shapes/target/wasm32-wasip2/release/shapes.wasm` had 14 `import wasi:...` lines; the `wasm32-unknown-unknown` + `component new` build had 0. |
| 4 | `wasmtime serve` gives each request a fresh instance unless `--max-instance-reuse-count` is set | **Confirmed** | Default repeated `/visits/docs` responses all had `visits:1`; with `--max-instance-reuse-count 10` they were 1, 2, 3. `-S cli` is required for this Rust/wasip2 server. |
| 5 | With epoch interruption, deadline must be set before instantiation or instantiation is interrupted | **Confirmed** | `SKIP_DEADLINE_FIX=1 tenant-host epoch 5 10 0 spin` exited 1 with `Error: wasm trap: interrupt` during instantiation. Setting the deadline first let instantiation finish and `spin` trapped after about 48–50 ms. |
| 6 | Default pooling allocator totals fit only about 333 components (3 core instances each) | **Confirmed exactly** | `tenant-host pool 1000 16`: `instance 334 failed: maximum concurrent limit of 1000 for core instances reached`; `333 instances live`. |
| 7 | Wizer snapshot cut guest init from about 117 ms to about 0.04 ms | **Confirmed within timing noise** | Matrix run: plain `warm.wasm` instantiate+request 113.836 ms; `warm-wizer.wasm` pooling 0.047 ms (on-demand 0.066 ms). Hardware above. |
| 8 | Fresh instances do not scale from 1 to 4 threads, and decommit batching helps | **Scaling claim confirmed on both machines; batching is machine-dependent** | Machine A (this table's machine): pooling 19,500 / 23,540 / 42,097 req/s at 1/2/4 threads (only 2.16× at 4); repeated 4-thread runs: default 36,490/40,967/32,023, batching 21,416/20,720/20,290 req/s. Machine B (second run, below): 4 threads *slower* than 1 (about 34k vs 19k req/s), and batching about 1.7× faster at 4 threads in three of three rounds. See `validation/second-run/cold-host-load.txt`. |
| 9 | WASI 0.3.0 ratified June 11, 2026; Wasmtime 51 runs it by default | **Confirmed** | Bytecode Alliance `WASI 0.3` article metadata `article:published_time=2026-06-11` and says the spec passed the WASI Subgroup vote. Component-model docs say Wasmtime 46+ enables WASI 0.3 and component-model-async by default. docs.rs lists `component-model-async` in wasmtime 51.0.1 defaults and `p3` in wasmtime-wasi 51.0.1 defaults. `wasmtime run p3hello.wasm` ran with no flags. |
| 10 | 10,000 concurrent async calls on one instance took about 266 ms | **Confirmed approximately** | Validation run: `10000 calls of a 200 ms wait on one instance: 269 ms`; last call started at 56 ms and finished at 269 ms. Hardware above. |
| 11 | Rust has no stable wasip3 target yet; jco async output needs JSPI | **Rust part wrong for current stable; JSPI need confirmed; the first run's 'Node 26 has no JSPI' was wrong** | Rust's platform-support page lists `wasm32-wasip3` as tier 2, first stable in 1.100.0. Pinned rustc 1.97.1 does not list the target and `rustup target add` refuses it; stable rustc 1.100.1 installs it, builds `p3hello` (134,610 bytes) and `wasmtime run` prints all four lines. jco 1.43 output uses `WebAssembly.Suspending` (5 sites) and `WebAssembly.promising` (7). The second run found both are functions in Node 26.15.0 with no flag and ran the output (`scripts/jco-async.mjs`: async calls overlapped in 332–345 ms, sync took 904 ms). Node 22.23.5 throws `WebAssembly.Suspending is not a constructor`, even with `--experimental-wasm-jspi`. |
| 12 | Of 27 host/guest WIT version pairs on Wasmtime 51, only 6 link; enum case or parameter breaks even as a minor version | **Confirmed exactly** | `course/02-wasmtime-deep-dives/05-wit-api-design/matrix-results.tsv`: 6 links, 21 failures. Linking pairs: host/guest 1.0.0/1.0.0, 1.0.1/1.0.0, 1.1.0/1.0.0, 1.1.0/1.1.0, 0.2.0/0.2.0, 0.2.1/0.2.0. Both enum and parameter variants failed in both directions. |
| 13 | Wasmtime links imports by semver, but `wasm-tools component targets` only accepts exact versions | **Wrong as written for wasm-tools 1.264.0** | Runtime semver linking confirmed. `targets` exact matching is only the default: 0.2.12 world against a 0.2.9 guest failed by default but `wasm-tools component targets --semver-compatible` exited 0; same for acme:kv 1.1.0 world vs 1.0.0 guest. |

## Second independent validation (2026-12-14)

After the first validation was merged, the whole course was validated again on a different machine to check the first run's results, especially the four places where it had overturned the original lessons. Evidence files are in `validation/second-run/`.

Machine B: Ubuntu 24.04.5 LTS, Linux 6.18.44 (Firecracker/KVM guest), 4 vCPUs reported as `Intel(R) Xeon(R) Processor @ 2.10GHz` (family 6, model 207), 15 GiB RAM. `scripts/setup.sh` exited 0 in 48 s and installed the same versions as the table above. `scripts/validate-examples.sh` exited 0 (23 min 36 s with cold caches; most of that is the fat-LTO host builds on 4 cores). CI on this pull request is the clean-machine proof for the new checks.

| # | Claim | Machine B result | Agrees with first run? |
|---|---|---|---|
| 1 | `half(-4)` returns 2147483646 via `>>> 0` | Same: `half` passes `n` straight to `wasm.half(n)` and only the return uses `ret >>> 0`; `maybe_half` uses `(n) >>> 0` | Yes |
| 2 | After a panic the instance still answers, `set_hook` traps | Same assertions pass | Yes |
| 3 | wasip2 build that prints nothing imports about 14 WASI interfaces | Exactly 14; unknown-unknown component 0 | Yes |
| 4 | `wasmtime serve` gives a fresh instance per request unless `--max-instance-reuse-count` is set | Same; `wasmtime serve --help` (51.0.1): reuse "defaults to 1 for WASIp2 components and 128 for WASIp3 components" | Yes |
| 5 | Epoch deadline must be set before instantiation | `SKIP_DEADLINE_FIX=1` run fails with `wasm trap: interrupt` | Yes |
| 6 | Default pooling totals fit about 333 components | `333 instances live`; docs.rs `PoolingAllocationConfig` 51.0.1: `total_core_instances` and `total_component_instances` default to 1000 | Yes |
| 7 | Wizer cut guest init from about 117 ms to about 0.04 ms | 118.133 ms → 0.036 ms (on-demand), 0.032 ms (pooling); second run 117.935 → 0.025 ms | Yes |
| 8 | Fresh instances don't scale 1→4 threads; batching helps | Pooling 34,384/35,664/32,181 req/s at 1 thread, 12,694/13,488/13,013 at 2, 19,625/19,659/18,341 at 4. Batching 42,017/51,213/43,170, 23,095/24,630/23,012, 33,436/33,201/33,347. Keep-resident worse (15,038 and 14,608 vs 20,046 and 18,300); pagemap unchanged | **No**: batching helped here. Lesson 07 now reports both machines |
| 9 | WASI 0.3.0 ratified June 11, 2026; Wasmtime 51 runs it by default | Bytecode Alliance article dated Jun 11, 2026: "The WASI Subgroup voted to ratify WASI 0.3.0"; "Wasmtime 46 will ship WASI 0.3.0 with Component Model Async enabled by default". `wasmtime run p3hello.wasm` works with no flags | Yes |
| 10 | 10,000 concurrent async calls on one instance took about 266 ms | 256, 253, 251 ms | Yes |
| 11 | No stable wasip3 target; jco async needs JSPI | Stable 1.100.1 has it (tier 2 since 1.100.0). JSPI is needed, and Node 26.15.0 has it: jco output ran | **Partly**: Rust part agrees; first run's "Node 26.15.0 has no JSPI" was wrong |
| 12 | 27 WIT pairs, only 6 link; enum case or parameter breaks | `scripts/wit-matrix.sh` reproduced `matrix-results.tsv` byte for byte | Yes |
| 13 | `targets` accepts only exact versions | `wasm-tools component targets --help` (1.264.0) documents `--semver-compatible`; default is exact | Yes |

Fixes made in the second run:

- **Lesson 03:** the wasip2 `shapes.wasm` was 109,713 bytes here, not 109,721. The binary embeds a Cargo registry path; rebuilding with `--remap-path-prefix=$HOME/.cargo=/home/ubuntu/.cargo` gave exactly 109,721. Added as a gotcha.
- **Lesson 06:** fuel showed no measurable overhead on machine B (73.17–74.07 ms against a noisy 73.44–89.07 ms baseline), and pooling was not consistently faster than on-demand. Added as a second-machine note.
- **Lesson 07:** decommit batching is reported as machine-dependent with both data sets and the `strace` counts. Quiz 8 now asks the one thing both machines agree on (keep-resident was slower).
- **Lesson 08:** jco's async output runs on Node 26.15.0. Added `scripts/jco-async.mjs`. Corrected "1.97.1 lists `wasm32-wasip3`" (it does not) and cited the Rust platform-support page.
- **Lesson 09:** added `scripts/wit-matrix.sh`, which re-runs all 27 pairs and diffs them against `matrix-results.tsv`.
- **Scripts and CI:** `validate-examples.sh` fails early when Node < 26 is first on `PATH`, runs the jco async check and the full matrix, and checks lesson 08 overlap timing as a range. The old exact-value check (300–302 ms) failed at 322 ms when the machine was busy. `setup.sh` warns when the caller's `PATH` resolves `node` to something other than the pinned Node. The likeliest reason the first run saw no JSPI is a Node 22 earlier on `PATH`. On machine B, `/opt/node22/bin` came before `/usr/local/bin`, and plain `node` was v22.23.5 until `PATH` was fixed.

## Per-lesson validation notes and fixes

| Lesson | Result and evidence | Fixes recorded |
|---|---|---|
| 01 | Rust `add` module 356 bytes, hand module 41 bytes; `memory.wasm` 23,099 bytes; `count_vowels("WebAssembly")=3`; bindgen output 25,317 bytes; WASI greeting printed exactly. | Corrected vowel count 4→3; clarified hand-assembled vs Rust-produced bytes; corrected bindgen artifact names (`hello_bindgen`). |
| 02 | Hand module 41 bytes; overflow wraps; corrupt magic gives `CompileError`; missing import gives `TypeError`; memory poke produced `Jello, wasm!`. | Added Node CLI equivalent and real outputs. No behavioral contradiction found. CI exposed that the generated `.wasm` files were ignored and absent from a fresh checkout, so the standalone commands and validation script now parse `square.wat` and `memory.wat` with `wasm-tools parse` before running Node. |
| 03 | All bindgen edge cases reproduced. `shapes` wasip2 artifact 109,721 bytes and 14 WASI imports; unknown-target core 76,220 bytes, component 78,646 bytes and 0 imports. WAVE invocations matched lesson outputs. | Corrected u32 conversion mechanism and artifact sizes. Dependency fix: exact `js-sys = "=0.2.87"` could not be used because 0.2.87 is yanked; examples use semver-compatible `js-sys = "0.3"`/`web-sys = "0.3"` while wasm-bindgen is exactly 0.2.130. |
| 04 | Composition and HTTP behavior reproduced. Artifact sizes: counter 35,255; memstore 26,489; visits 61,893; web 129,903; site 196,508 bytes. Plain `wasmtime serve` failed on missing `wasi:cli/environment@0.2.12`; `-S cli` fixed it. | Corrected site and composition sizes and made `-S cli` central rather than incidental. Added the missing runnable `visits.wac` composition input. Security audit fix: `/echo` now streams in 8 KiB chunks and rejects bodies over 1 MiB with 413 instead of buffering an unbounded request; both the original 10-byte response and the 413 response are asserted. |
| 05 | Typed host calls, traps, leaked handles and dynamic `Val` calls reproduced. `leak 3` left 3 host table entries; dynamic `big 70000` returned `Error::QuotaExceeded(1024)`. | Corrected the displayed host commands to the real `./target/release/host` path and replaced stale `guest.wasm` backtrace transcripts with output from the actual `plugin.wasm` build. Corrected WASI table count: validated run had 1 live entry after `hello`, not 2; bucket used rep 1, not rep 2. Fixed an additional version pitfall: a plain rustc 1.97.1 wasip2 plugin imports WASI 0.2.9, but wasmtime-wasi 51 provides 0.2.12 and the resource imports did not link; the guest now uses `wasip2 = "=2.0.2"` (locked to `2.0.2+wasi-0.2.12`) behind `cfg(target_os = "wasi")`, producing 0.2.12 imports without contaminating the `wasm32-unknown-unknown` build. |
| 06 | Fuel, epochs, memory limits, table limits, stack limits, pooling and filesystem isolation behavior reproduced. Pool total exactly 333. | Fixed guest compile for accidental native builds with a `cfg(target_arch = "wasm32")` memory-size helper. Improved host trap classification to inspect the whole error chain (`{e:?}`) so fuel/epoch/memory/stack failures show their real trap causes. Documented `SKIP_DEADLINE_FIX=1` for reproducing the unfixed epoch ordering. The validator now moves a pre-existing `tenants` directory aside and restores it after the isolation lab rather than deleting reader data; the lesson transcript no longer tells readers to `rm -rf tenants`, and host commands use the real executable path. Re-ran the 50-million-round benchmark three times: fuel cost about 5%, epochs were within noise, and pooling instantiation was faster than on-demand, contradicting the original noisy/no-overhead transcript. Replaced the isolation transcript with a fresh-directory run including the actual `hello x` events and verbose interrupt cause. |
| 07 | Wizer without `-S cli` failed for missing `wasi:io/poll`; with `-S cli` it succeeded in about 0.15 s. `warm.wasm` 64,454 bytes; snapshot 4,259,131 bytes. Matrix and load results in required claims 7–8. | Corrected sizes/timings and executable/module paths in the displayed host commands. Major correction: `decommit_batch_size(64)` was not a universal win and was consistently slower on machine A (the second validation on machine B found it about 1.7× faster; the lesson now reports both). Quiz answer updated. |
| 08 | Async overlap completed three 300 ms calls in about 302 ms; sync version took 901 ms; stream/future/total behaved as written. WASI 0.3 guest ran by default; `-S p3=n` and `-W component-model-async=n` failed as expected. | Added missing `async-spawn` feature during implementation. Corrected host command paths and added overlap-sync/total/future smoke assertions. `p3hello` needed an explicit `world hello`; copied `wasmtime-wasi` WIT alone did not provide it and its `package.wit` conflicted with the demo package. Corrected stable-target status as above. |
| 09 | Complete 27-pair matrix reproduced; resource ownership transfer and Rust move-error misuse case reproduced. | Cargo package names cannot contain dots, so guests use underscore names. crates.io has no wasmtime `=51.1`, so examples use `=51.0.1`. Generated `call_run` returns `wasmtime::Error`; host wraps with `Ok(...?)`. Generated resource marker types required the documented raw-rep/downcast workaround in `res-host`. Corrected `targets --semver-compatible` facts. Corrected displayed host executable paths and replaced nonexistent `g100.wasm` in target-check commands with `guest-1.0.0.wasm`. |

## Course-structure and PDF validation

On 2026-12-14 the lessons were reorganized into `course/<part>/<lesson>/README.md` with a `primer.md` per lesson, following the rust-tuts structure and colocating each multi-crate runnable workspace inside its lesson directory. `cargo xtask book` generated and compiled all 12 PDFs (9 lesson PDFs, 2 part PDFs and the complete book) locally with Typst 0.15.1; `sh book/release-assets.sh` collected the release-shaped assets successfully. PDF prose is generated from the validated Markdown, but visual page layout was not manually proofread page by page.

Review-driven PDF/toolchain fixes were also validated locally: external `CARGO_TARGET_DIR` builds succeed because generated Typst sources stay inside the checkout; source links are pinned to the commit being typeset, with builds from source archives falling back to `main` when no git commit exists; long terminal-output lines are soft-wrapped for print without dropping characters, while transcript commands use explicit shell continuations so copied commands remain runnable; `scripts/setup.sh` installs `zip` and also installs the pinned repository toolchain/targets when `RUST_TOOLCHAIN` selects another default; and the release workflow explicitly publishes a matching draft release. A final `./scripts/validate-examples.sh` run exited 0, a clean Ubuntu 24.04 container run of `./scripts/setup.sh` exited 0 with Typst 0.15.1 and zip present, and all 12 final PDFs compiled and opened with nonzero page counts.

## Things not verified or not directly measured

- The original browser-hosted interactive artifacts were not rerun in a browser. Each lesson now has CLI/Node/host equivalents; browser behavior may differ by engine.
- jco's async output was executed on Node 26.15.0 only for `slow-echo` and `slow-echo-sync` (second run). Streams and futures were not exercised through jco, and it was not run in a browser.
- Why decommit batching was slower on machine A but faster on machine B was not established. Machine B's `strace` shows batching replaces 6,001 `madvise` calls with 93 `process_madvise` calls per 2,000 instances; machine A's syscalls were not traced.
- The TLB-shootdown explanation for poor fresh-instance scaling remains an inference from page-reset behavior; shootdowns were not directly measured.
- One-process-per-core deployment was not tested.
- WASI 0.3 cancellation, backpressure, `error-context`, stackful lifts and threads were not tested.
- Wizer reference-type/import edge cases were taken from `wasmtime wizer --help`; no deliberately invalid snapshot guest was written.
- The exact content of WASI 0.2.9 WIT used in `ci-world` was reconstructed for the version-name test from the 0.2.12 WIT by relabelling versions and gates. This is sufficient for testing exact-name versus semver-name matching, but it is not an official byte-for-byte 0.2.9 distribution.

## Official version-sensitive references

- Bytecode Alliance, “WASI 0.3”: https://bytecodealliance.org/articles/WASI-0.3 (published 2026-06-11; states the specification passed the WASI Subgroup vote)
- Component Model documentation, “Running components with Wasmtime”: https://component-model.bytecodealliance.org/running-components/wasmtime.html (states Wasmtime 46+ enables WASI 0.3 and component-model async by default)
- wasmtime 51.0.1 feature list: https://docs.rs/crate/wasmtime/51.0.1/features
- wasmtime-wasi 51.0.1 feature list: https://docs.rs/crate/wasmtime-wasi/51.0.1/features
- Rust platform support, `wasm32-wasip3`: https://doc.rust-lang.org/rustc/platform-support/wasm32-wasip3.html (tier 2; "first available on stable in Rust 1.100.0")
- wasmtime 51.0.1 `PoolingAllocationConfig`: https://docs.rs/wasmtime/51.0.1/wasmtime/struct.PoolingAllocationConfig.html (pool totals default to 1000; `decommit_batch_size` defaults to 1)
