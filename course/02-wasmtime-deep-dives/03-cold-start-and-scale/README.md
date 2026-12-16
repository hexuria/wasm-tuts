# Cold start and scale

> Grounded rewrite, validated on 2026-12-14 with rustc 1.97.1, wasmtime/wasmtime-wasi 51.0.1, wit-bindgen 0.64.1 and `wasmtime wizer` on a 32-vCPU Intel Xeon Platinum 8259CL Linux VM (125 GiB RAM), then re-measured on a second machine, a 4-vCPU Xeon VM on Linux 6.18 (section 7 shows both). The original interactive page is at https://claude.ai/artifact/AHfTHjHPdfSS5c2poWXSgi; the host and guest are in `course/02-wasmtime-deep-dives/03-cold-start-and-scale/`.

*Rust and WebAssembly, deep dive 3 of 5*

Deep dive 2 ended on a rule: one fresh store per tenant, dropped after any trap. This one asks what that rule costs, and how to make it cost almost nothing. Every step of a cold start was timed on a real Wasmtime host, then each step was removed in turn, then the result was put under load on four threads.

wasmtime 51.0.1 (crate and CLI), wasmtime-wasi 51.0.1, wit-bindgen 0.64.1, rustc 1.97.1, guest built for wasm32-wasip2. Validate with:

```sh
cd course/02-wasmtime-deep-dives/03-cold-start-and-scale
cargo build --release -p warm --target wasm32-wasip2
cp target/wasm32-wasip2/release/warm.wasm warm.wasm
wasmtime wizer -S cli -f init --keep-init-func -o warm-wizer.wasm warm.wasm
cargo build --release -p cold-host
./target/release/cold-host matrix
./target/release/cold-host load 4 2000 fresh warm-wizer.wasm pooling
./target/release/cold-host load 4 2000 fresh warm-wizer.wasm pooling-batch
```

## The guest: slow to start on purpose

A realistic component does work before it can answer: it parses config, builds a lookup table, warms a cache. This one builds a 4 MiB prime sieve. It does that lazily, on the first request, the way most Rust code does with `OnceLock`. It also counts the requests its instance has served, which lesson 6 uses to see state that outlives a request.

```wit
package demo:warm@0.1.0;

world service {
  /// Expensive one-time setup. Called by Wizer at build time, or lazily by `handle`.
  export init: func();
  /// One request.
  export handle: func(query: string) -> string;
}
```

```rust
wit_bindgen::generate!({ world: "service", path: "../wit" });

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

const LIMIT: usize = 1 << 25; // primes below 33,554,432

/// A 4 MiB bitset of composites, built once.
static SIEVE: OnceLock<Vec<u64>> = OnceLock::new();
/// Requests this instance has served. Per instance, never reset.
static SERVED: AtomicU64 = AtomicU64::new(0);

fn build() -> Vec<u64> {
    let mut bits = vec![0u64; LIMIT / 64];
    bits[0] |= 0b11; // 0 and 1 are not prime
    let mut i = 2;
    while i * i < LIMIT {
        if bits[i / 64] & (1 << (i % 64)) == 0 {
            let mut j = i * i;
            while j < LIMIT {
                bits[j / 64] |= 1 << (j % 64);
                j += i;
            }
        }
        i += 1;
    }
    bits
}

fn sieve() -> &'static [u64] {
    SIEVE.get_or_init(build)
}

struct Warm;

impl Guest for Warm {
    fn init() {
        sieve();
    }

    fn handle(query: String) -> String {
        let n = SERVED.fetch_add(1, Ordering::Relaxed) + 1;
        let (verb, arg) = query.split_once(' ').unwrap_or((&query, ""));
        let was_ready = SIEVE.get().is_some();
        let body = match verb {
            "is-prime" => {
                let x: usize = arg.parse().unwrap_or(0);
                let s = sieve();
                format!("{x} prime: {}", x < LIMIT && s[x / 64] & (1 << (x % 64)) == 0)
            }
            "count" => format!("this instance has served {n} requests"),
            _ => format!("unknown query {verb:?}"),
        };
        format!("{body} (sieve was {})", if was_ready { "ready" } else { "built just now" })
    }
}

export!(Warm);
```

`init` does nothing a request wouldn't do anyway. It exists so a tool can run the setup ahead of time, which is lesson 4. The host is one binary, `cold-host`, with three modes: `breakdown`, `matrix` and `load`. Its store and linker are deep dive 1's, with WASI linked and nothing granted.

## 1. Where the time goes

A cold start is a chain of separate steps, and most hosts pay for all of them on every request without knowing which one hurts. `breakdown` times each one on its own.

```rust
/// Every step of a cold start, timed separately.
fn breakdown(file: &str) -> Result<()> {
    let step = |label: &str, t: Instant| println!("{label:<44}{}", ms(t.elapsed()));

    let t = Instant::now();
    let engine = Engine::default();
    step("Engine::default()", t);

    let bytes = std::fs::read(file)?;
    let t = Instant::now();
    let component = Component::new(&engine, &bytes)?;
    step(&format!("Component::new ({} KiB of wasm)", bytes.len() >> 10), t);

    let t = Instant::now();
    let cwasm = engine.precompile_component(&bytes)?;
    step(&format!("engine.precompile_component (-> {} KiB)", cwasm.len() >> 10), t);
    let cfile = format!("{file}.cwasm");
    std::fs::write(&cfile, &cwasm)?;

    let t = Instant::now();
    // SAFETY: the file was produced just above by this same engine configuration.
    let component2 = unsafe { Component::deserialize_file(&engine, &cfile)? };
    step("Component::deserialize_file (mmap .cwasm)", t);
    drop(component2);

    let t = Instant::now();
    let linker = linker(&engine)?;
    step("Linker::new + add WASI", t);

    let t = Instant::now();
    let mut store = new_store(&engine);
    let svc = Service::instantiate(&mut store, &component, &linker)?;
    step("Store::new + Service::instantiate", t);

    let t = Instant::now();
    let pre = ServicePre::new(linker.instantiate_pre(&component)?)?;
    step("linker.instantiate_pre (once)", t);

    let t = Instant::now();
    let mut store2 = new_store(&engine);
    let svc2 = pre.instantiate(&mut store2)?;
    step("Store::new + ServicePre::instantiate", t);
    drop(svc2);

    let t = Instant::now();
    let r = svc.call_handle(&mut store, "is-prime 33554393")?;
    step("first request", t);
    println!("  -> {r}");
    let t = Instant::now();
    let r = svc.call_handle(&mut store, "is-prime 1000003")?;
    step("second request, same instance", t);
    println!("  -> {r}");
    Ok(())
}
```

```text
$ ./target/release/cold-host breakdown warm.wasm
Engine::default()                               0.146 ms
Component::new (75 KiB of wasm)                26.416 ms
engine.precompile_component (-> 213 KiB)       24.275 ms
Component::deserialize_file (mmap .cwasm)       0.266 ms
Linker::new + add WASI                          0.124 ms
Store::new + Service::instantiate               0.209 ms
linker.instantiate_pre (once)                   0.018 ms
Store::new + ServicePre::instantiate            0.032 ms
first request                                 113.836 ms
  -> 33554393 prime: true (sieve was built just now)
second request, same instance                   0.013 ms
  -> 1000003 prime: true (sieve was ready)
```

| Step                                      | Time     | Paid how often                                                                |
|-------------------------------------------|----------|-------------------------------------------------------------------------------|
| Compile with Cranelift (`Component::new`) | 26.4 ms  | Once per component per process, unless you load a precompiled file (lesson 2) |
| Instantiate (`Service::instantiate`)      | 0.209 ms | Every fresh instance; 0.032 ms through `InstancePre` (lesson 3)               |
| The guest's own setup (first request)     | 113.8 ms | Every fresh instance, until you snapshot it (lesson 4)                        |
| A request once warm                       | 0.013 ms | Every request                                                                 |

The surprise for most people is the third row. Wasmtime's part is under a quarter of a millisecond; the guest's own setup is five hundred times that, and nothing in the engine can see it, because to Wasmtime it's just a slow first call.

## 2. Compile once, load many times

`Component::new` runs Cranelift. `Engine::precompile_component` runs the same compiler but hands you the machine code as bytes, a `.cwasm` file. Loading that file later is an `mmap` and some relocation:

```js
    let t = Instant::now();
    let cwasm = engine.precompile_component(&bytes)?;
    step(&format!("engine.precompile_component (-> {} KiB)", cwasm.len() >> 10), t);
    let cfile = format!("{file}.cwasm");
    std::fs::write(&cfile, &cwasm)?;

    let t = Instant::now();
    // SAFETY: the file was produced just above by this same engine configuration.
    let component2 = unsafe { Component::deserialize_file(&engine, &cfile)? };
    step("Component::deserialize_file (mmap .cwasm)", t);
```

**26.4 ms**  
Compile 75 KiB of wasm

**0.266 ms**  
Deserialize the 213 KiB .cwasm

**about 100×**  
For the Wizer snapshot: 36.8 ms against 0.391 ms

The call is `unsafe` for a real reason. Wasmtime checks that the file came from a compatible engine (same Wasmtime version, same relevant `Config`, same target), but it can't check that the machine code inside wasn't tampered with, and it will jump into it. Treat a `.cwasm` like a shared library: build it in your pipeline, ship it read-only, and never load one a tenant uploaded. The CLI does the same job with `wasmtime compile`, and `wasmtime run --allow-precompiled` loads the result.

A long-running server compiles once at boot and keeps the `Component`, so this matters most for processes that start often: autoscaled workers, CLIs, serverless runtimes that boot a process per burst.

## 3. `InstancePre`: link once, instantiate many times

`Service::instantiate(&mut store, &component, &linker)` resolves every import against the linker by name each time: 14 WASI interfaces here, each with its functions and resource types checked. `linker.instantiate_pre` does that resolution once and keeps the answers. `bindgen!` generates a typed wrapper for it, `ServicePre`:

```rust
    let t = Instant::now();
    let pre = ServicePre::new(linker.instantiate_pre(&component)?)?;
    step("linker.instantiate_pre (once)", t);

    let t = Instant::now();
    let mut store2 = new_store(&engine);
    let svc2 = pre.instantiate(&mut store2)?;
    step("Store::new + ServicePre::instantiate", t);
```

| Path                                     | warm.wasm | warm-wizer.wasm |
|------------------------------------------|-----------|-----------------|
| `Store::new` + `Service::instantiate`    | 0.209 ms  | 1.544 ms        |
| `linker.instantiate_pre`, once           | 0.018 ms  | 0.031 ms        |
| `Store::new` + `ServicePre::instantiate` | 0.032 ms  | 0.032 ms        |

Two things show here. `ServicePre` is about six times faster for the plain component. And the first-ever instantiation of the 4 MiB snapshot cost 1.5 ms, while every later one cost 32 µs. Most likely that first one also built the copy-on-write memory image for the module, which lesson 5 is about. Both `InstancePre` and the image are per component, so a server builds them once at boot, wraps the `InstancePre` in an `Arc`, and shares it with every worker thread, as lesson 6's code does.

## 4. Wizer: run the setup at build time

Wizer runs your init function once, then writes the instance's whole state (linear memory, globals) into a new component as data segments. Every instance of the new component starts where init finished. It now ships inside the Wasmtime CLI as `wasmtime wizer`, and it handles components.

First attempt, with no options beyond the init function:

```text
$ wasmtime wizer -f init --keep-init-func -o warm-wizer.wasm warm.wasm
Error: …
    0: component imports instance `wasi:io/poll@0.2.9`, but a matching implementation was not found in the linker
    1: instance export `pollable` has the wrong type
    2: resource implementation is missing
```

The component imports WASI (Rust's std pulls it in), so Wizer's linker has to provide it, even though init never calls it. `-S cli` links WASI the way `wasmtime run` does:

```text
$ time wasmtime wizer -S cli -f init --keep-init-func -o warm-wizer.wasm warm.wasm
()

real    0m0.151s
user    0m0.126s
sys 0m0.023s
$ ls -l warm.wasm warm-wizer.wasm
   64454  warm.wasm
 4259131  warm-wizer.wasm
```

The snapshot is about 4.2 MB bigger, and almost all of it is one thing: a 4,201,184-byte data section in 23 segments, the sieve itself. That's the trade, laid out plainly: you ship the result of the computation instead of the computation. `--keep-init-func` keeps `init` exported so the snapshot still matches the `service` world and the same host binds to it. Without it, Wizer removes the export.

```text
$ ./target/release/cold-host breakdown warm-wizer.wasm
Engine::default()                               0.145 ms
Component::new (4171 KiB of wasm)              36.778 ms
engine.precompile_component (-> 4365 KiB)      30.167 ms
Component::deserialize_file (mmap .cwasm)       0.391 ms
Linker::new + add WASI                          0.130 ms
Store::new + Service::instantiate               1.544 ms
linker.instantiate_pre (once)                   0.031 ms
Store::new + ServicePre::instantiate            0.032 ms
first request                                   0.047 ms
  -> 33554393 prime: true (sieve was ready)
second request, same instance                   0.006 ms
  -> 1000003 prime: true (sieve was ready)
```

**113.8 ms**  
First request, plain: "built just now"

**0.047 ms**  
First request, snapshot: "ready"

**+10 ms**  
Compile time for the bigger file, paid once

### What Wizer can't snapshot

- **Imports.** Wizer's own help says it: "The initialization function may not call any imported functions. Doing so will trigger a trap and wizer will exit." Reading a file, an environment variable or the clock in init is out. Pure computation over data compiled into the guest is in.
- **Host state.** A snapshot holds linear memory and globals. It can't hold a host resource handle, a socket or an open file, so anything like that must be opened per instance, after the snapshot.
- **Anything that should differ per instance.** Whatever init leaves in memory is frozen into the file and shared by every instance from then on. That's the point for a lookup table and a hazard for anything meant to be unique, such as a seed or a nonce. Those have to be made per instance, after the snapshot.
- **Reference types.** The help lists them as not supported yet, along with modules that import memories, tables or globals.

## 5. Memory images and the allocator

If every instance had to copy 4 MiB of data segments into fresh memory, the snapshot would only move the cost from compute to `memcpy`. Wasmtime avoids that on Linux with copy-on-write: it keeps the module's initial memory as a file-backed image and maps it into each new instance, so pages are shared until the guest writes one. `Config::memory_init_cow(false)` turns that off. `matrix` measures three allocators with and without the snapshot:

```rust
fn engine(strategy: &str) -> Result<Engine> {
    let mut config = Config::new();
    match strategy {
        "on-demand" => {}
        "on-demand-no-cow" => {
            config.memory_init_cow(false);
        }
        "pooling" | "pooling-resident" | "pooling-pagemap" | "pooling-batch" => {
            let mut pool = PoolingAllocationConfig::default();
            pool.total_component_instances(200).total_core_instances(600).total_memories(200)
                .total_tables(600).max_memory_size(64 << 20);
            if strategy == "pooling-resident" {
                // Reset the first 2 MiB of each memory with memset instead of madvise.
                pool.linear_memory_keep_resident(2 << 20).table_keep_resident(64 << 10);
            }
            if strategy == "pooling-pagemap" {
                // Ask Linux (6.7+) which pages were dirtied and reset only those.
                pool.pagemap_scan(wasmtime::Enabled::Yes);
            }
            if strategy == "pooling-batch" {
                // Queue decommits and flush them 64 at a time.
                pool.decommit_batch_size(64);
            }
            config.allocation_strategy(InstanceAllocationStrategy::Pooling(pool));
        }
        _ => panic!("unknown strategy {strategy}"),
    }
    Engine::new(&config)
}
```

```text
$ ./target/release/cold-host matrix \
  # 500 instantiations, then 30 instantiate + request, each averaged
component         allocator             instantiate instantiate + request
warm.wasm         on-demand                 23.6 µs        113.836 ms
warm.wasm         on-demand-no-cow          76.2 µs        112.982 ms
warm.wasm         pooling                   23.2 µs        115.870 ms
warm-wizer.wasm   on-demand                 29.6 µs          0.066 ms
warm-wizer.wasm   on-demand-no-cow        4525.5 µs          4.550 ms
warm-wizer.wasm   pooling                   24.7 µs          0.047 ms
```

*Instantiate plus first request, warm-wizer.wasm:*

- pooling: 0.047 ms
- on-demand: 0.033 ms
- on-demand, no COW: 1.208 ms

&nbsp;

- **Copy-on-write is what makes the snapshot pay.** Without it, instantiating the snapshot costs 1.2 ms of copying; with it, 11 µs. For the plain 75 KiB component the difference is 12 µs, because there's little to copy.
- **Pooling is a small win for one thread.** 9.5 µs against 11 µs here. Its bigger jobs are deep dive 2's admission control and avoiding `mmap` per instance, and it changes the scaling picture in lesson 7.
- **No allocator fixes the plain component.** Every row for `warm` is about 102 ms, because the time is the guest building its sieve. Lesson 1's lesson again: measure the guest, not just the engine.

The image is built from data segments at known offsets. Wizer output suits it perfectly; a guest whose state ends up somewhere only known at run time (computed during a request) gets no help from it.

## 6. Fresh or reused, under load

Now the question deep dive 2 left open. `load` runs N threads; each serves M requests, either through one instance it keeps (`reuse`) or through a fresh store and instance per request (`fresh`). Every thread's last request is `count`, which asks the instance how many requests it has seen.

```rust
/// N threads each serve M requests, fresh instance per request or one reused instance per thread.
fn load(threads: usize, per_thread: usize, mode: &str, file: &str, strategy: &str) -> Result<()> {
    let engine = engine(strategy)?;
    let component = Component::from_file(&engine, file)?;
    let pre = Arc::new(ServicePre::new(linker(&engine)?.instantiate_pre(&component)?)?);
    let fresh = mode == "fresh";
    let start = Instant::now();
    let handles: Vec<_> = (0..threads).map(|i| {
        let (engine, pre) = (engine.clone(), pre.clone());
        std::thread::spawn(move || -> Result<(Vec<Duration>, String)> {
            let mut lat = Vec::with_capacity(per_thread);
            let mut kept = None;
            let mut last = String::new();
            for r in 0..per_thread {
                let t = Instant::now();
                if fresh || kept.is_none() {
                    let mut s = new_store(&engine);
                    let svc = pre.instantiate(&mut s)?;
                    kept = Some((s, svc));
                }
                let (s, svc) = kept.as_mut().unwrap();
                let q = if r + 1 == per_thread { "count".to_string() } else { format!("is-prime {}", 1_000_003 + 2 * (i * per_thread + r)) };
                last = svc.call_handle(s, &q)?;
                if fresh { kept = None; }
                lat.push(t.elapsed());
            }
            Ok((lat, last))
        })
    }).collect();
    let mut all = Vec::new();
    let mut last = String::new();
    for h in handles { let (l, s) = h.join().unwrap()?; all.extend(l); last = s; }
    let wall = start.elapsed();
    all.sort();
    let pct = |p: f64| all[((all.len() as f64 * p) as usize).min(all.len() - 1)];
    println!("{mode:<6} {threads} threads x {per_thread} on {} ({strategy}): {:>8.0} req/s   p50 {:>8.1} µs   p99 {:>8.1} µs   max {:>8.1} µs",
        file.trim_start_matches("../"), all.len() as f64 / wall.as_secs_f64(),
        pct(0.50).as_secs_f64() * 1e6, pct(0.99).as_secs_f64() * 1e6, all[all.len() - 1].as_secs_f64() * 1e6);
    println!("       last thread's final \"count\": {last}");
    Ok(())
}
```

```text
$ ./target/release/cold-host load 4 5000 reuse warm-wizer.wasm pooling
$ ./target/release/cold-host load 4 5000 fresh warm-wizer.wasm pooling
   … (each run twice, then fresh with the other allocators, then the plain component)
reuse  4 threads x 5000 on warm-wizer.wasm (pooling):  2662292 req/s   p50      0.8 µs   p99      1.6 µs   max   1738.0 µs
       last thread's final "count": this instance has served 5000 requests (sieve was ready)
fresh  4 threads x 5000 on warm-wizer.wasm (pooling):    18870 req/s   p50    194.6 µs   p99    451.2 µs   max   2365.3 µs
       last thread's final "count": this instance has served 1 requests (sieve was ready)
reuse  4 threads x 5000 on warm-wizer.wasm (pooling):  2847431 req/s   p50      0.8 µs   p99      1.5 µs   max   1792.5 µs
       last thread's final "count": this instance has served 5000 requests (sieve was ready)
fresh  4 threads x 5000 on warm-wizer.wasm (pooling):    19244 req/s   p50    194.7 µs   p99    338.4 µs   max   2419.9 µs
       last thread's final "count": this instance has served 1 requests (sieve was ready)
fresh  4 threads x 5000 on warm-wizer.wasm (on-demand):    15010 req/s   p50    245.0 µs   p99    607.7 µs   max   4898.4 µs
       last thread's final "count": this instance has served 1 requests (sieve was ready)
fresh  4 threads x 5000 on warm-wizer.wasm (on-demand-no-cow):     2102 req/s   p50   1849.8 µs   p99   2858.2 µs   max  16169.6 µs
       last thread's final "count": this instance has served 1 requests (sieve was ready)
fresh  4 threads x 10 on warm.wasm (pooling):       38 req/s   p50 108185.0 µs   p99 141549.0 µs   max 141549.0 µs
       last thread's final "count": this instance has served 1 requests (sieve was built just now)
reuse  4 threads x 10 on warm.wasm (pooling):      332 req/s   p50      1.0 µs   p99 119671.5 µs   max 119671.5 µs
       last thread's final "count": this instance has served 10 requests (sieve was ready)
```

| 4 threads, warm-wizer    | req/s        | p50      | p99           | Final count   |
|--------------------------|--------------|----------|---------------|---------------|
| Reuse, pooling           | 2.7 to 2.8 M | 0.8 µs   | 1.5 µs        | 5000 requests |
| Fresh, pooling           | about 19,000 | 195 µs   | 340 to 450 µs | 1 request     |
| Fresh, on-demand         | 15,010       | 245 µs   | 608 µs        | 1 request     |
| Fresh, on-demand, no COW | 2,102        | 1,850 µs | 2,858 µs      | 1 request     |

Reuse is about 140 times faster. It's also the one row where the answer to `count` is "5000". That number is the whole risk in one line: request 5000 could see what requests 1 to 4999 left in memory. A counter is harmless; a parsed auth header, a cached user record or a half-built response from a request that trapped is not.

**Reuse when** one trusted caller owns the instance, the guest is written to keep no per-request state (or you've audited it), and you still drop the instance on any trap. A per-tenant instance that serves only that tenant's requests is a common middle ground.

**Fresh when** requests come from different users or tenants, you don't control the guest, or one request's failure must never be seen by the next. `wasmtime serve` takes this side for wasi:http: a new instance per request by default, as part three showed.

The last two lines of the transcript put the guest's setup back in. Fresh instances of the plain component manage 38 requests a second, because each one rebuilds the sieve. Reusing them hides that in the p50 (1 µs) but not the p99 (120 ms): every thread's first request still builds it. Snapshotting fixes both.

## 7. Across threads: the part that didn't scale

The answer depends on the machine, and two validation machines disagreed about the details. Both agree on the headline: fresh instances don't scale with threads the way the guest's own work would.

Machine A, a 32-vCPU Xeon Platinum 8259CL VM on Linux 6.8 (2,000 requests per thread):

```text
pooling        1 thread x 2000: 19500 req/s
pooling        2 threads x 2000: 23540 req/s
pooling        4 threads x 2000: 42097 req/s
pooling-batch  1 thread x 2000: 13553 req/s
pooling-batch  2 threads x 2000: 18796 req/s
pooling-batch  4 threads x 2000: 20065 req/s
```

Four threads were only about 2.2 times one thread, and in separate 4-thread, 5,000-request runs `decommit_batch_size(64)` was consistently slower: default pooling 36,490, 40,967 and 32,023 req/s against batching 21,416, 20,720 and 20,290 req/s.

Machine B, a 4-vCPU Xeon VM on Linux 6.18 (CPU reported as `Intel(R) Xeon(R) Processor @ 2.10GHz`), three rounds of `cold-host load <threads> 5000 fresh warm-wizer.wasm <strategy>`:

```text
pooling        1 thread:  34384  35664  32181 req/s
pooling        2 threads: 12694  13488  13013 req/s
pooling        4 threads: 19625  19659  18341 req/s
pooling-batch  1 thread:  42017  51213  43170 req/s
pooling-batch  2 threads: 23095  24630  23012 req/s
pooling-batch  4 threads: 33436  33201  33347 req/s
```

Here four threads were slower than one, which is what the original page reported (its numbers: 39.5k on one thread, 12.4k on two), and batching helped in every round, about 1.7 times at four threads. `linear_memory_keep_resident(2 MiB)` was worse on both machines (machine B, two 4-thread runs: 15,038 and 14,608 req/s against 20,046 and 18,300 for the default), and `pagemap_scan` made no clear difference on either (18,812 and 19,249).

So the original advice "batching helps" is not universal, and neither is the opposite. Run `cold-host load` for each strategy on the hardware and kernel you deploy to before you pick one.

To find out why fresh instances cost more than reuse, the original experiment ran fresh instantiations under `strace`. The default pooling run made about three `madvise` calls per instance, including `MADV_DONTNEED` over the instance's whole memory slot. That's how the pool resets a slot for its next tenant: it tells the kernel to throw the pages away, so the next instance sees the copy-on-write image again.

Throwing pages away changes the process's page tables, and every core that might have those pages in its TLB has to be told. With one thread that's cheap. With several threads on several cores, each reset interrupts the others. That explanation still fits the poor scaling, but it does not tell you whether batching wins. Machine B shows what batching changes. Under `strace -f -c`, 2,000 fresh instances with the default pool made 6,001 `madvise` calls (three per instance, as the original page said). With `decommit_batch_size(64)` they made 1 `madvise` and 93 `process_madvise` calls. Fewer, larger resets mean fewer interruptions for the other cores, which fits batching's win there. Why machine A lost with batching was not established. Its kernel was older (6.8), but whether it took the `process_madvise` path was not checked. Treat the TLB-shootdown explanation as inference, not a directly measured fact.

| Setting                              | What it does                                                           | Result in this validation rerun                                      |
|--------------------------------------|------------------------------------------------------------------------|---------------------------------------------------------------------|
| `decommit_batch_size(64)`            | Queues freed slots and resets them 64 at a time                        | Machine A: about half the default at 4 threads. Machine B: about 1.7 times the default |
| `linear_memory_keep_resident(2 MiB)` | Resets the first 2 MiB with `memset` instead of `madvise`              | Worse on both machines at 4 threads                                 |
| `pagemap_scan(Enabled::Yes)`         | Asks Linux 6.7+ which pages were dirtied and resets only those         | No measurable change here                                           |

The deeper fixes are architectural. Reuse instances within one tenant as lesson 6 described, keep resets off the hot path, or give each core its own process so page-table changes stay local. I didn't test the multi-process layout; it's the standard answer, not a measured one here.

The broader point stands: the single-threaded microbenchmark everyone quotes (tens of microseconds per fresh instance) did not scale linearly at four threads on this machine. Measure at the concurrency you'll run, on the hardware you'll run.

## 8. Lab: cold starts in your browser

These are the same two components, transpiled by jco, running on your browser's engine. Compiling happens once per component and is kept, like a `Component` or `InstancePre`. Each cold start then instantiates a fresh instance and sends it `is-prime 33554393`.

> ▶ **Interactive: Reuse against fresh** — this runs live in the browser on the [original page](https://claude.ai/artifact/AHfTHjHPdfSS5c2poWXSgi#lab) (controls: “5 cold starts, warm.wasm”, “50 cold starts, warm-wizer.wasm”, “Run both”).
>
> Nothing run yet.
>
> *Instantiate plus first request:*

Things to notice:

- The snapshot's instantiate time is higher here than on the host. Browsers have no copy-on-write image, so each fresh instance copies the 4 MiB of data segments. That's lesson 5's "no COW" row, live.
- Even so, the snapshot's instantiate plus first request beats the plain component's first request, because copying 4 MiB is faster than computing it.
- In the second test, the reused instance ends at a count equal to the number of requests and the fresh one ends at 1, the same state carry-over as the host's.

## 9. The recipe

1.  **Build:** move guest setup into an exported init, snapshot it with `wasmtime wizer -S cli -f init --keep-init-func`, then precompile the result with your exact engine config. Ship the `.cwasm` as a trusted artifact.
2.  **Boot:** one `Engine` with the pooling allocator; `Component::deserialize_file`; one `InstancePre` per component, shared in an `Arc`.
3.  **Per request:** `Store::new` and `pre.instantiate`, with deep dive 2's limits. Reuse an instance only when the caller and the guest's state model allow it.
4.  **Measure:** time the guest's first request separately from instantiation, run the load at real concurrency, and look at `madvise` counts before you believe a scaling number.

## Quiz

Eight questions.

**1.** A fresh instance of the plain component takes about 102 ms to answer. Which change helps most?

- (a) The pooling allocator
- (b) InstancePre
- (c) Snapshotting init with Wizer
- (d) Precompiling to .cwasm

<details><summary>Answer</summary>

**(c)** Snapshotting init with Wizer

Nearly all of it is the guest building its sieve. Engine-side changes shave microseconds; the snapshot removes the 100 ms.

</details>

**2.** Why is `Component::deserialize_file` unsafe?

- (a) It may read the file twice
- (b) Wasmtime can check engine compatibility but not that the machine code is untampered, and it will execute it
- (c) It leaks the mmap
- (d) It skips WASI linking

<details><summary>Answer</summary>

**(b)** Wasmtime can check engine compatibility but not that the machine code is untampered, and it will execute it

Treat a .cwasm like a shared library from your own build, never a tenant upload.

</details>

**3.** What does `linker.instantiate_pre` save on each later instantiation?

- (a) Compiling
- (b) Resolving and type-checking every import by name
- (c) Allocating linear memory
- (d) Running the start function

<details><summary>Answer</summary>

**(b)** Resolving and type-checking every import by name

It resolves imports once. Here that took instantiation from 209 µs to 32 µs.

</details>

**4.** Wizer failed with 'component imports instance wasi:io/poll… not found in the linker', though init never touches WASI. The fix?

- (a) Remove std from the guest
- (b) Pass -S cli so Wizer links WASI
- (c) Use --keep-init-func
- (d) Build for wasm32-unknown-unknown

<details><summary>Answer</summary>

**(b)** Pass -S cli so Wizer links WASI

Instantiating needs every import satisfied, called or not. Calling an import during init would still trap.

</details>

**5.** Instantiating the 4 MiB snapshot cost 1.2 ms with `memory_init_cow(false)` and 11 µs without. What's the difference?

- (a) Cranelift optimisation
- (b) Copying data segments into each instance against mapping a shared copy-on-write image
- (c) The pooling allocator
- (d) Fuel metering

<details><summary>Answer</summary>

**(b)** Copying data segments into each instance against mapping a shared copy-on-write image

With COW, pages are shared until written. Browsers lack it, which is why the lab's snapshot instantiates slower than the host's.

</details>

**6.** Reuse ran at about 2.8 M req/s and fresh at 19 k. What did the final `count` show?

- (a) Both 1
- (b) Reuse 5000, fresh 1: reused instances keep state between requests
- (c) Both 5000
- (d) Reuse 1, fresh 5000

<details><summary>Answer</summary>

**(b)** Reuse 5000, fresh 1: reused instances keep state between requests

That leftover state is the whole security cost of reuse.

</details>

**7.** Fresh instances: 39.5 k req/s on one thread, 12.4 k on two. What did strace point to?

- (a) Lock contention in the Linker
- (b) About three madvise calls per instance resetting pool slots, which disturb every core
- (c) The guest's sieve
- (d) Epoch ticks

<details><summary>Answer</summary>

**(b)** About three madvise calls per instance resetting pool slots, which disturb every core

Resetting a slot discards pages, which changes page tables process-wide. Machine B's `strace` counted 6,001 `madvise` calls for 2,000 fresh instances. Whether batching those resets helps depended on the machine: it was faster on machine B and slower on machine A.

</details>

**8.** Which pool setting made 4-thread fresh-instance throughput worse on both validation machines?

- (a) decommit_batch_size(64) only
- (b) linear_memory_keep_resident(2 MiB) only
- (c) pagemap_scan
- (d) both decommit_batch_size(64) and linear_memory_keep_resident(2 MiB)

<details><summary>Answer</summary>

**(b)** linear_memory_keep_resident(2 MiB) only

Keep-resident was slower on both machines. `pagemap_scan` made no clear difference on either. `decommit_batch_size(64)` split them: about half the default on machine A, about 1.7 times the default on machine B. The original answer treated batching as a universal win, and the first rewrite treated it as a universal loss. Neither holds on every machine.

</details>

## What I couldn't check

- The numbers come from two VMs, and they disagree about batching. On each machine the sign of the batching result was the same across three rounds. Read the ratios, not the exact figures, and measure on your own hardware.
- Machine A's poor batching result was not explained. Its syscall pattern was not traced.
- The TLB-shootdown explanation in lesson 7 is my inference from the `madvise` counts and the thread scaling. I didn't measure shootdowns, and I didn't test one process per core.
- `pagemap_scan` appeared not to take effect here (same `madvise` count, no `ioctl`). I didn't find out whether that's this kernel, this VM or my configuration.
- The Wizer limits on imports and reference types are quoted from `wasmtime wizer --help`; I didn't write a guest that breaks them.
- I ran the lab in Node, not in a browser. Your numbers depend on your browser and machine.

## Next: deep dive 4

**Async components in WASI 0.3.** Everything so far has been synchronous: one call in, one answer out, the instance blocked meanwhile. The next part checks where native async, streams and futures across component boundaries actually stand, in the spec and in Wasmtime.

Code blocks are excerpts of the source that was compiled; transcripts are pasted unedited from the runs, except where a line notes that runs were grouped. The lab bundles jco's output for both components and the preview2-shim browser WASI with esbuild; the core modules are stored gzipped in the page and inflated before compiling.
