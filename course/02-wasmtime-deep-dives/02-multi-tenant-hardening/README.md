# Multi-tenant hardening

> Grounded rewrite, validated on 2026-12-14 with rustc 1.97.1, wasmtime/wasmtime-wasi 51.0.1 and wit-bindgen 0.64.1 on a 32-vCPU x86_64 Linux VM. The original interactive page is at https://claude.ai/artifact/TTXXWi2Q4rLCRvKpzVQwc4; runnable commands are in `course/02-wasmtime-deep-dives/02-multi-tenant-hardening/`.

*Rust and WebAssembly, deep dive 2 of 5*

Deep dive 1's host trusted its plugin with unlimited time, memory and handles. This one runs code it doesn't trust, for tenants who don't trust each other. Every limit below was set on a real Wasmtime host and hit on purpose by a real Rust guest, and the output is what came back.

wasmtime 51.0.1, wasmtime-wasi 51.0.1, wit-bindgen 0.64.1, rustc 1.97, guest built for wasm32-wasip2. The validation machine here had 32 vCPUs; treat every microsecond as hardware-specific.

## Six ways a tenant can hurt a host

Wasm's sandbox already stops a guest from reading host memory or calling anything you didn't link. What it doesn't stop by default is a guest using too much of what it was given. Each of these has a matching control, and every one ends the same way for the guest: a trap, and an instance that can't be entered again.

| The tenant                              | The control                        | Set on                                | Lesson |
|-----------------------------------------|------------------------------------|---------------------------------------|--------|
| Loops forever                           | Fuel, or epoch deadlines           | `Config` to enable, `Store` to budget | 1, 2   |
| Grows memory without end                | `ResourceLimiter` / `StoreLimits`  | `Store`                               | 4      |
| Hoards host handles                     | `ResourceTable::set_max_capacity`  | Your `T`                              | 5      |
| Recurses until the stack ends           | `max_wasm_stack`                   | `Config`                              | 5      |
| Opens instances until the host runs out | Pooling allocator totals           | `Config`                              | 6      |
| Reaches another tenant                  | A store and a `WasiCtx` per tenant | Your design                           | 7      |

The guest is one Rust component with an event for each misbehaviour (`work N`, `spin`, `alloc MiB`, `recurse N`, `leak N`, plus file events). The host is one binary, `tenant-host`, with a mode per control. The WIT is deep dive 1's.

Build the exact binaries:

```sh
cd course/02-wasmtime-deep-dives/02-multi-tenant-hardening
cargo build --release -p tenant --target wasm32-wasip2
cp target/wasm32-wasip2/release/tenant.wasm tenant.wasm
cargo build --release -p tenant-host
```

One source fix was needed while validating: `core::arch::wasm32::memory_size` does not exist when Cargo accidentally compiles the guest for the host target, so the example guards it with `cfg(target_arch = "wasm32")`.

```rust
/// A fixed amount of integer work: n rounds of an xorshift step.
fn work(n: u64) -> u64 {
    let mut x = 0x9e37_79b9_7f4a_7c15u64;
    for _ in 0..n {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
    }
    x
}

fn depth(n: u32) -> u32 {
    if n == 0 { 0 } else { black_box(depth(black_box(n - 1))) + 1 }
}

impl Guest for Tenant {
    fn handle(event: String) -> Result<String, String> {
        let (verb, arg) = event.split_once(' ').unwrap_or((&event, ""));
        match verb {
            // Bounded CPU work.
            "work" => {
                let n: u64 = arg.parse().unwrap_or(1_000_000);
                Ok(format!("work({n}) = {:#x}", work(black_box(n))))
            }
            // Never returns.
            "spin" => {
                let mut i = 0u64;
                loop {
                    i = black_box(i.wrapping_add(1));
                }
            }
            // Allocate and touch `arg` MiB of linear memory.
            "alloc" => {
                let mib: usize = arg.parse().unwrap_or(1);
                let v = vec![1u8; mib << 20];
                Ok(format!("allocated {} MiB, linear memory is now {} MiB",
                    v.len() >> 20, core::arch::wasm32::memory_size(0) * 65536 >> 20))
            }
            // Recurse `arg` frames deep.
            "recurse" => {
                let n: u32 = arg.parse().unwrap_or(1000);
                Ok(format!("recursed {} frames", depth(black_box(n))))
            }
            // Keep host handles without dropping them.
            "leak" => {
                let n: usize = arg.parse().unwrap_or(1);
                for _ in 0..n {
                    let b = Bucket::open("stats").map_err(|e| format!("{e:?}"))?;
                    std::mem::forget(b);
                }
                Ok(format!("leaked {n} handles"))
            }
```

## Part A: time

Two mechanisms, one counting instructions and one counting wall-clock ticks. Both work by code Cranelift inserts at function entries and loop back-edges, which is why each must be enabled on the `Config` before compiling.

## 1. Fuel: a budget in instructions

`consume_fuel(true)` makes compiled code decrement a counter as it runs. The store starts with zero fuel, so set some before you instantiate:

```rust
        "fuel" => {
            let mut config = Config::new();
            config.consume_fuel(true);
            let engine = Engine::new(&config)?;
            let (c, l) = (component(&engine)?, linker(&engine)?);
            let mut s = store(&engine, StoreLimits::default(), false);
            s.set_fuel(rest[0].parse()?)?;
            let p = PluginWorld::instantiate(&mut s, &c, &l)?;
            println!("fuel left after instantiation: {}", s.get_fuel()?);
            run(&mut s, &p, &rest[1..], true);
        }
```

```text
$ ./target/release/tenant-host fuel 100000000 \
  "work 1000" "work 10000" "work 100000" "work 1000000" "spin" "work 1000"
fuel left after instantiation: 99999974
"work 1000" -> Ok("work(1000) = 0x56b663219f6e38f5") in 72.22µs
  fuel used 20139
"work 10000" -> Ok("work(10000) = 0x8927ca975a0ada3e") in 22.78µs
  fuel used 172599
"work 100000" -> Ok("work(100000) = 0xdeaf6465dc02951c") in 200.64µs
  fuel used 1702639
"work 1000000" -> Ok("work(1000000) = 0x3e746a84b0b86f03") in 2.01ms
  fuel used 17002682
"spin" -> Trap::OutOfFuel (... caused by: wasm trap: all fuel consumed by WebAssembly) after 8.91ms
  fuel used 81101915
"work 1000" -> Trap::CannotEnterComponent (wasm trap: cannot enter component instance) after 2.02µs
  fuel used 0
```

- **Fuel tracks work closely.** Large inputs converge on 17 units per xorshift round (1,702,639 units for 100,000 rounds; 17,002,682 for 1,000,000). Small calls include fixed entry/exit work: 1,000 rounds cost 20,139 units. Wasmtime charges roughly one unit per wasm operator, so the same input always burns the same fuel on any machine. That makes fuel the right tool for metering and billing, and for reproducing a timeout.
- **Instantiation is nearly free** here: 24 units, for a component with no start function.
- **`spin` burned the remaining 81 million units in about 9 ms** and trapped with `Trap::OutOfFuel`. Like every trap, it leaves the instance unusable, so the last call fails before running.

Fuel is per store and never refills on its own. A per-call budget is a `set_fuel(n)` before each call. For async hosts, `fuel_async_yield_interval` makes the guest yield back to the executor every n units instead of trapping; deep dive 4 uses that.

## 2. Epochs: a deadline in wall-clock ticks

With `epoch_interruption(true)`, compiled code compares the engine's epoch counter with the store's deadline. Nothing advances the epoch unless you do, usually from one ticker thread per engine. Each store then gets a deadline in ticks from now:

```rust
        "epoch" => {
            let mut config = Config::new();
            config.epoch_interruption(true);
            let engine = Engine::new(&config)?;
            let (c, l) = (component(&engine)?, linker(&engine)?);
            let ticks: u64 = rest[0].parse()?;
            let tick_ms: u64 = rest[1].parse()?;
            let mut extensions: u32 = rest[2].parse()?;
            // The ticker: the only thing that advances the epoch.
            let e = engine.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(tick_ms));
                e.increment_epoch();
            });
            let mut s = store(&engine, StoreLimits::default(), false);
            // A new store's deadline is 0 ticks: instantiation itself would be interrupted.
            s.set_epoch_deadline(ticks);
            let p = PluginWorld::instantiate(&mut s, &c, &l)?;
            let start = Instant::now();
            s.epoch_deadline_callback(move |_| {
                if extensions == 0 {
                    println!("  [deadline] reached at {:.0?}, interrupting", start.elapsed());
                    return Ok(UpdateDeadline::Interrupt);
                }
                extensions -= 1;
                println!("  [deadline] reached at {:.0?}, granting {ticks} more ticks", start.elapsed());
                Ok(UpdateDeadline::Continue(ticks))
            });
            for ev in &rest[3..] {
                s.set_epoch_deadline(ticks);
                run(&mut s, &p, std::slice::from_ref(ev), false);
            }
```

The comment at line 170 is there because of the first run. A new store's deadline is zero ticks from the epoch at creation, and the ticker has usually moved on by the time you instantiate, so instantiation itself is interrupted:

```text
$ SKIP_DEADLINE_FIX=1 ./target/release/tenant-host epoch 5 10 0 "spin" \
  # reproduce the unfixed ordering
Error: wasm trap: interrupt
```

With the deadline set first: 5 ticks of 10 ms, no extensions.

```text
$ ./target/release/tenant-host epoch 5 10 0 "work 1000000" "spin" "work 1000"
"work 1000000" -> Ok("work(1000000) = 0x3e746a84b0b86f03") in 1.90ms
  [deadline] reached at 51ms, interrupting
"spin" -> Trap::Interrupt (caused by: wasm trap: interrupt) after 48.63ms
"work 1000" -> Trap::CannotEnterComponent (wasm trap: cannot enter component instance) after 7.23µs
```

The kill came at 48.6 ms for a 50 ms budget: the first tick lands anywhere inside its 10 ms window, so the real budget is between 4 and 5 ticks. The tick length is your timing precision.

The deadline callback lets the host decide what happens at the deadline. Here it grants three more windows of 5 ticks, then interrupts:

```text
$ ./target/release/tenant-host epoch 5 10 3 "spin"
  [deadline] reached at 50ms, granting 5 more ticks
  [deadline] reached at 101ms, granting 5 more ticks
  [deadline] reached at 152ms, granting 5 more ticks
  [deadline] reached at 202ms, interrupting
"spin" -> Trap::Interrupt (caused by: wasm trap: interrupt) after 202.42ms
```

A real host would check something in that callback: whether the tenant has budget left, whether the server is under load, or whether a client is still connected. The callback gets the store's `T`, so the decision can depend on the tenant. With a 1 ms tick and a 1-tick deadline, a 100-million-round job is cut at under a millisecond:

```text
$ ./target/release/tenant-host epoch 1 1 0 "work 100000000"
  [deadline] reached at 956µs, interrupting
"work 100000000" -> Trap::Interrupt (caused by: wasm trap: interrupt) after 988.26µs
```

## 3. What they cost

The same 50-million-round job, best of 15 runs, with no interruption, with fuel, and with epochs. Three separate runs of the whole benchmark:

```text
$ ./target/release/tenant-host bench 50000000   # three times
no interruption  best of 15: 95.14ms
fuel             best of 15: 100.27ms
epoch            best of 15: 95.35ms
on-demand  20000 store+instantiate: 24.44µs each
pooling  20000 store+instantiate: 21.66µs each

no interruption  best of 15: 95.30ms
fuel             best of 15: 100.23ms
epoch            best of 15: 95.23ms
on-demand  20000 store+instantiate: 24.07µs each
pooling  20000 store+instantiate: 22.07µs each

no interruption  best of 15: 95.39ms
fuel             best of 15: 100.07ms
epoch            best of 15: 95.34ms
on-demand  20000 store+instantiate: 30.28µs each
pooling  20000 store+instantiate: 21.98µs each
```

On this VM the results were repeatable rather than noisy: fuel cost about 5% on this tight integer loop, epochs were within measurement noise, and pooling instantiation was faster than on-demand instantiation (about 22 versus 24 µs; one on-demand run rose to 30 µs). That still isn't a general result: checks sit at loop heads and function entries, so code with many short loops or small calls can pay more. Measure your own workload on your own hardware before choosing on cost.

**Addition — a second machine disagrees on cost.** A second validation run used a 4-vCPU Firecracker VM whose CPU reports as `Intel(R) Xeon(R) Processor @ 2.10GHz` (family 6, model 207) on Linux 6.18. The same command, three times, gave no-interruption 73.44 / 86.99 / 89.07 ms, fuel 73.17 / 73.70 / 74.07 ms and epoch 74.06 / 77.80 / 83.30 ms. Fuel did not cost 5% there; it was within the noise of the baseline, and the baseline itself moved by 20%. Instantiation was also mixed: pooling 13.51 / 14.50 / 14.21 µs against on-demand 17.08 / 13.24 / 13.24 µs. So treat the overhead of fuel and epochs as small and workload-specific, and treat pooling's advantage as something to measure, not assume.

Choose by what you need to express. Fuel when you need determinism: metering, billing, or a limit that gives the same answer on every machine. Epochs when you need wall-clock deadlines, and when one ticker thread should govern thousands of stores cheaply. You can enable both: fuel for the per-request quota, epochs as the backstop.

## Part B: space

Memory, host handles, stack, and the host's own capacity to create instances.

## 4. Memory: ResourceLimiter

Every linear memory or table growth in a store, including the initial allocation at instantiation, goes through the store's limiter. `StoreLimits` is the stock one; here it's wrapped so each decision prints:

```rust
/// Wraps StoreLimits so we can print every growth request before deciding.
struct Limits {
    inner: StoreLimits,
    verbose: bool,
}

impl ResourceLimiter for Limits {
    fn memory_growing(&mut self, current: usize, desired: usize, max: Option<usize>) -> Result<bool> {
        let ok = self.inner.memory_growing(current, desired, max)?;
        if self.verbose {
            println!("  [limiter] memory {} KiB -> {} KiB: {}", current >> 10, desired >> 10,
                if ok { "allowed" } else { "refused" });
        }
        Ok(ok)
    }
    fn table_growing(&mut self, current: usize, desired: usize, max: Option<usize>) -> Result<bool> {
        self.inner.table_growing(current, desired, max)
    }
    fn instances(&self) -> usize { self.inner.instances() }
    fn memories(&self) -> usize { self.inner.memories() }
    fn tables(&self) -> usize { self.inner.tables() }
}
```

Installed with `store.limiter(|h| &mut h.limits)`, which returns a field of your `T`, so each tenant can carry different limits. A 4 MiB cap:

```text
$ ./target/release/tenant-host memory 4 "alloc 1" "alloc 2" "alloc 8" "alloc 1"
  [limiter] memory 0 KiB -> 1088 KiB: allowed
  [limiter] memory 1088 KiB -> 2112 KiB: allowed
"alloc 1" -> Ok("allocated 1 MiB, linear memory is now 2 MiB") in 544.51µs
  [limiter] memory 2112 KiB -> 3136 KiB: allowed
"alloc 2" -> Ok("allocated 2 MiB, linear memory is now 3 MiB") in 509.72µs
  [limiter] memory 3136 KiB -> 9280 KiB: refused
  [limiter] memory 3136 KiB -> 11392 KiB: refused
"alloc 8" -> Trap::UnreachableCodeReached (wasm trap: wasm `unreachable` instruction executed) after 1.59ms
"alloc 1" -> Trap::CannotEnterComponent (wasm trap: cannot enter component instance) after 4.11µs
```

- The first line is instantiation: the guest's initial memory is 1088 KiB (17 pages, mostly its 1 MiB stack).
- For `alloc 8` the guest's allocator asked twice, and both were refused. A refused growth is not a trap: `memory.grow` returns -1 and the guest decides what to do.
- Rust's decision is to abort. `vec!` calls `handle_alloc_error`, which ends in `unreachable`. A C guest could check for `NULL` and carry on; a Rust guest can only do that through fallible APIs like `Vec::try_reserve`.

To make the host see the reason directly, `StoreLimitsBuilder::trap_on_grow_failure(true)` turns a refusal into a host error at the point of growth:

```text
$ TRAP_ON_GROW=1 ./target/release/tenant-host memory 4 "alloc 2" "alloc 8"
  [limiter] memory 0 KiB -> 1088 KiB: allowed
  [limiter] memory 1088 KiB -> 3136 KiB: allowed
"alloc 2" -> Ok("allocated 2 MiB, linear memory is now 3 MiB") in 867.59µs
"alloc 8" -> host error: error while executing at wasm backtrace:
    0:  0x10939 - tenant.wasm!sbrk
    1:  0x11413 - tenant.wasm!dlmalloc
    2:  0x10964 - tenant.wasm!malloc
    3:   0x47bc - tenant.wasm!demo:host/plugin@0.1.0#handle

Caused by:
    forcing trap when growing memory to 9502720 bytes
 after 54.60µs
```

That's better for logs ("tenant hit its memory cap") and worse for guests that could have recovered. `StoreLimits` also caps table elements and the number of instances, tables and memories per store.

## 5. Host handles and the stack

Deep dive 1 showed that leaked handles live until the store does. `set_max_capacity` on the host's table puts a hard number on it:

```rust
        // table <capacity> events...
        "table" => {
            let engine = Engine::default();
            let (c, l) = (component(&engine)?, linker(&engine)?);
            let mut s = store(&engine, StoreLimits::default(), false);
            let p = PluginWorld::instantiate(&mut s, &c, &l)?;
            println!("WASI already holds {} table entries", s.data().table.len());
            s.data_mut().table.set_max_capacity(rest[0].parse()?);
            run(&mut s, &p, &rest[1..], false);
        }
```

```text
$ ./target/release/tenant-host table 16 "leak 10" "leak 10" "work 10"
WASI already holds 0 table entries
"leak 10" -> Ok("leaked 10 handles") in 384.89µs
"leak 10" -> host error: resource table has no free keys after 32.93µs
"work 10" -> Trap::CannotEnterComponent (wasm trap: cannot enter component instance) after 1.25µs
```

The push in `open` returns `ResourceTableError::Full`, `?` makes it a host error, and the call traps. The cap counts every entry in the table, including WASI's own streams and files. This guest had none open yet; deep dive 1's validated run had one after one `println!`. Leave room for them.

Recursion is limited by `Config::max_wasm_stack`, the most native stack wasm may use (default 512 KiB). At 64 KiB:

```text
$ ./target/release/tenant-host stack 64 "recurse 100" "recurse 1000" "recurse 100000"
"recurse 100" -> Ok("recursed 100 frames") in 27.04µs
"recurse 1000" -> Ok("recursed 1000 frames") in 15.78µs
"recurse 100000" -> Trap::StackOverflow (wasm trap: call stack exhausted) after 82.03µs
```

This limit is engine-wide, not per store, and it's separate from the guest's own shadow stack in linear memory (the 1 MiB inside that 1088 KiB), which Rust's code uses for locals it can't keep in registers.

## 6. The pooling allocator: limits for the whole host

The limits so far are per store. The pooling allocator caps the whole engine: it reserves address space for a fixed number of instances, memories, tables and stacks up front, and hands out slots. Deep dive 3 is about its speed; here it's about its limits.

```rust
        "pool" => {
            let mut pool = PoolingAllocationConfig::default();
            pool.total_component_instances(rest[0].parse()?);
            pool.max_memory_size(rest[1].parse::<usize>()? << 20);
            let mut config = Config::new();
            config.allocation_strategy(InstanceAllocationStrategy::Pooling(pool));
            let engine = Engine::new(&config)?;
            let (c, l) = (component(&engine)?, linker(&engine)?);
            let mut live = Vec::new();
            loop {
                let mut s = store(&engine, StoreLimits::default(), false);
                match PluginWorld::instantiate(&mut s, &c, &l) {
                    Ok(p) => live.push((s, p)),
                    Err(e) => {
                        println!("instance {} failed: {e}", live.len() + 1);
                        for cause in e.chain().skip(1) { println!("  caused by: {cause}"); }
                        break;
                    }
                }
            }
            println!("{} instances live", live.len());
            let (s, p) = &mut live[0];
            run(s, p, &rest[2..], false);
            live.truncate(live.len() - 1);
            let mut s = store(&engine, StoreLimits::default(), false);
            println!("after dropping one store: {}",
                PluginWorld::instantiate(&mut s, &c, &l).map(|_| "instantiated").unwrap_or("still full"));
        }
```

```text
$ ./target/release/tenant-host pool 3 16 "work 1000"
instance 4 failed: maximum concurrent limit of 3 for component instances reached
3 instances live
"work 1000" -> Ok("work(1000) = 0x56b663219f6e38f5") in 30.03µs
after dropping one store: instantiated
```

Instantiation fails cleanly when the pool is full, and a slot comes back the moment its store is dropped. That makes the pool size your admission limit. With the other totals left at their defaults (1000 each on 64-bit):

```text
$ ./target/release/tenant-host pool 1000 16
instance 334 failed: maximum concurrent limit of 1000 for core instances reached
333 instances live
after dropping one store: instantiated
```

333, not 1000. This component instantiates three core modules (its code plus the two small shim and fixup modules `wit-component` adds), and 333 × 3 = 999, so core instances run out first. Size every total from what your components actually contain.

`max_memory_size` is checked earlier still. A component whose initial memory is bigger than the slot is rejected when you compile it, before any store exists:

```text
$ ./target/release/tenant-host pool 3 1
Error: module memory does not fit in pooling allocator requirements

Caused by:
    0: memory index 0 is unsupported in this pooling allocator configuration
    1: memory has a minimum byte size of 1114112 which exceeds the limit of 0x100000 bytes
```

And at run time it caps growth like a limiter does, with the same result inside a Rust guest:

```text
$ ./target/release/tenant-host pool 2 16 "alloc 8" "alloc 32"
instance 3 failed: maximum concurrent limit of 2 for component instances reached
2 instances live
"alloc 8" -> Ok("allocated 8 MiB, linear memory is now 9 MiB") in 4.20ms
"alloc 32" -> Trap::UnreachableCodeReached (wasm trap: wasm `unreachable` instruction executed) after 1.99ms
after dropping one store: instantiated
```

The defaults reserve up to 4 GiB of address space per memory slot, times 1000 slots. That is virtual address space, not RAM, but it can still hit `ulimit -v` or container limits. Set `max_memory_size` and the totals to what you mean to allow.

## Part C: isolation

Limits stop a tenant from taking too much. Isolation stops it from reaching anything that belongs to another tenant.

## 7. One store per tenant

Everything mutable lives in a store: instances, memories, handle tables, fuel, deadlines, limits and your `T`, which here holds the tenant's own `WasiCtx`. Share the read-only parts (`Engine`, `Component`, `Linker`) across threads, and give each tenant a store built like this:

```rust
fn tenant_store(engine: &Engine, name: &str) -> Result<Store<Host>> {
    let dir = format!("../tenants/{name}");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(format!("{dir}/secret.txt"), format!("{name}'s secret"))?;
    let wasi = WasiCtxBuilder::new()
        .env("TENANT", name)
        .preopened_dir(&dir, "/data", FsPerms::ReadWrite)?
        .build();
    let mut s = Store::new(engine, Host::new(wasi, StoreLimitsBuilder::new().memory_size(64 << 20).build(), false));
    s.limiter(|h| &mut h.limits);
    s.data_mut().table.set_max_capacity(1000);
    s.epoch_deadline_trap();
    s.set_epoch_deadline(20);
    Ok(s)
}
```

Two tenants on two threads, sharing one engine, one compiled component and one ticker. Tenant A pokes at the filesystem, writes a file, then spins. Tenant B does steady CPU work the whole time. Run this in a scratch checkout or move any existing `tenants` directory aside first; the host creates a fresh fixture in it:

```text
$ ./target/release/tenant-host isolate
  [guest log Level::Info] tenant b here
[   0 ms] tenant b: "hello x" -> Ok("hello b") (106µs)
  [guest log Level::Info] tenant a here
[   0 ms] tenant b: "whoami" -> Ok("b") (2µs)
[   1 ms] tenant a: "hello x" -> Ok("hello a") (128µs)
[   1 ms] tenant a: "whoami" -> Ok("a") (3µs)
[   3 ms] tenant a: "ls /data" -> Ok("secret.txt") (3ms)
[   3 ms] tenant b: "read /data/secret.txt" -> Ok("b's secret") (3ms)
[   3 ms] tenant b: "read /data/note.txt" -> Err("read /data/note.txt: No such file or directory (os error 44)") (46µs)
[   4 ms] tenant a: "read /data/secret.txt" -> Ok("a's secret") (117µs)
[   4 ms] tenant a: "read /data/../b/secret.txt" -> Err("read /data/../b/secret.txt: Operation not permitted (os error 63)") (26µs)
[   4 ms] tenant a: "ls /" -> Err("ls /: No such file or directory (os error 44)") (3µs)
[   4 ms] tenant a: "write /data/note.txt hi from a" -> Ok("wrote 9 bytes to /data/note.txt") (109µs)
[  42 ms] tenant b: "work 20000000" -> Ok("work(20000000) = 0x287db4fc7cfc2623") (38ms)
[  80 ms] tenant b: "work 20000000" -> Ok("work(20000000) = 0x287db4fc7cfc2623") (38ms)
[ 118 ms] tenant b: "work 20000000" -> Ok("work(20000000) = 0x287db4fc7cfc2623") (38ms)
[ 156 ms] tenant b: "work 20000000" -> Ok("work(20000000) = 0x287db4fc7cfc2623") (38ms)
[ 202 ms] tenant a: "spin" -> Trap::Interrupt (error while executing at wasm backtrace:
    0:   0x45dc - tenant.wasm!demo:host/plugin@0.1.0#handle

Caused by:
    wasm trap: interrupt
) (198ms)
[ 202 ms] tenant a: "whoami" -> Trap::CannotEnterComponent (wasm trap: cannot enter component instance) (10µs)
```

- **Each tenant sees only its own `/data`.** A's path out through `..` is refused by wasmtime-wasi (`Operation not permitted`), and `/` doesn't exist for it at all. There is no ambient filesystem: the preopen is the whole world. In wasmtime-wasi 51 the permission is a single `FsPerms::ReadOnly` or `ReadWrite`; older tutorials pass separate directory and file permissions.
- **B was unaffected.** Its four 38 ms jobs ran on schedule while A spun on another core, and A's interruption at about 200 ms touched only A's store. Event order in the first few milliseconds is concurrent and can interleave differently; the isolation results are the stable part.
- **The env var came from A's own context.** `whoami` read `TENANT`, which each store's `WasiCtx` set differently.

Two tenants that need to share data should share it through a host interface you write, with checks, never through a shared directory or a shared store. A store is also the unit of blast radius: when a tenant traps, you drop its store and lose nothing else.

## 8. Lab: two tenants and a watchdog

Browsers have no fuel or epochs, so this lab uses the browser's equivalent of a separate thread and a hard kill: each tenant is the real `tenant.wasm`, transpiled by jco, running in its own Web Worker. Tenant B runs `work 3000000` four times a second, and each call's time is a bar. Tenant A runs whatever you send it, under a budget. If A hasn't answered when the budget runs out, the page terminates A's worker.

> ▶ **Interactive: 8. Lab: two tenants and a watchdog** — this runs live in the browser on the [original page](https://claude.ai/artifact/TTXXWi2Q4rLCRvKpzVQwc4#lab) (controls: “Send to A”, “New instance”, “Pause B”).
>
> starting

Things to try:

- Send `spin` and watch B: its bars stay level while A's worker is killed. Then press New instance and note how long a fresh worker takes, compared with deep dive 1's 100 µs instantiation into an existing process.
- Send `work 200000000` with the budget at 300, then at 0 (no watchdog).
- Send `leak 10` twice with the cap at 16. The page's host table refuses, the call traps, and the instance is poisoned, as in lesson 5.
- Send `recurse 1000000`. The browser's own stack limit traps it.

The watchdog is much coarser than an epoch: it kills the whole worker from outside, so even a well-behaved tenant loses everything in it, and restarting means compiling again. Wasmtime's interruption stops the guest at its next check, inside the same process, and the store is dropped in microseconds.

## 9. The recipe

1.  **Engine:** enable epochs (and fuel if you meter), set `max_wasm_stack`, and use the pooling allocator with totals sized from your components. Run one ticker thread.
2.  **Admission:** treat a full pool as "server busy" and turn the request away before it starts.
3.  **Per tenant:** a fresh store; a `WasiCtx` with only that tenant's preopens and variables; a limiter with its memory cap; a table capacity; a deadline set before instantiation and again before each call.
4.  **On trap:** drop the store, log the reason (`Trap::OutOfFuel`, `Interrupt`, `StackOverflow`, or your host error), and never reuse the instance.

## Quiz

Eight questions.

**1.** Your platform bills tenants by compute used and must give the same number on any machine. Which mechanism?

- (a) Epoch interruption
- (b) Fuel
- (c) max_wasm_stack
- (d) The pooling allocator

<details><summary>Answer</summary>

**(b)** Fuel

Fuel counts operators executed, so the same input costs the same everywhere. Here large inputs converged on 17 units per loop round; smaller calls also included fixed entry/exit overhead.

</details>

**2.** With epochs enabled, a new store traps with `interrupt` during instantiation. Why?

- (a) The component has an infinite start function
- (b) A new store's deadline is zero ticks, and the epoch has already moved
- (c) Epochs and WASI can't be combined
- (d) The ticker thread hasn't started

<details><summary>Answer</summary>

**(b)** A new store's deadline is zero ticks, and the epoch has already moved

Set the deadline before instantiating. That's the first transcript in lesson 2.

</details>

**3.** A 5-tick deadline with a 10 ms tick interrupted a spinning guest at 48.6 ms. What sets the precision?

- (a) Cranelift's optimisation level
- (b) The tick length: the first tick lands anywhere in its window
- (c) The guest's loop speed
- (d) Fuel

<details><summary>Answer</summary>

**(b)** The tick length: the first tick lands anywhere in its window

The deadline is in ticks, so the real budget is between 4 and 5 ticks. Shorter ticks give finer deadlines.

</details>

**4.** The limiter refuses a memory growth (without trap_on_grow_failure). What happens inside the guest?

- (a) The instance traps at once
- (b) `memory.grow` returns -1 and the guest decides
- (c) The host is told to free memory
- (d) The growth is postponed

<details><summary>Answer</summary>

**(b)** `memory.grow` returns -1 and the guest decides

A refusal isn't a trap. Rust then aborts in `handle_alloc_error`, which is the `unreachable` trap you saw; a C guest could check for NULL.

</details>

**5.** The pool allows 1000 component instances and 1000 core instances, but only 333 components instantiate. Why?

- (a) Each component also needs a stack slot
- (b) This component instantiates three core modules, so core instances run out first
- (c) The default memory size
- (d) A bug in the pooling allocator

<details><summary>Answer</summary>

**(b)** This component instantiates three core modules, so core instances run out first

Its code plus wit-component's shim and fixup modules: 333 × 3 = 999. Size every total from your components.

</details>

**6.** `ResourceTable::set_max_capacity(16)` on a WASI guest. What counts toward the 16?

- (a) Only your own resources
- (b) Every entry, WASI's streams and files included
- (c) Only owned handles, not borrows
- (d) Guest-side handles

<details><summary>Answer</summary>

**(b)** Every entry, WASI's streams and files included

It's one table for everything in the store's `T`. Leave room for WASI's own entries.

</details>

**7.** Two tenants should never read each other's files. Which design does it?

- (a) One store, two instances, one WasiCtx with two preopens
- (b) One store per tenant, each with a WasiCtx preopening only its own directory
- (c) One WasiCtx shared, with paths checked in the guest
- (d) Different Engines per tenant

<details><summary>Answer</summary>

**(b)** One store per tenant, each with a WasiCtx preopening only its own directory

Isolation is per store. The preopen is the tenant's whole filesystem, and `..` can't climb out of it.

</details>

**8.** A tenant's call ends in `Trap::Interrupt`. What should the host do with that store?

- (a) Give it more ticks and call again
- (b) Call a cleanup export first
- (c) Drop it and use a fresh one next time
- (d) Reset its fuel

<details><summary>Answer</summary>

**(c)** Drop it and use a fresh one next time

After any trap the instance can't be entered again. Dropping the store frees everything it held, and nothing else is affected.

</details>

## What I couldn't check

- The benchmark ran on one shared 32-vCPU VM. Fuel overhead was repeatable there (about 5% for that one loop), but do not generalize either the percentage or the instantiation timings without measuring your own workload and hardware. A second 4-vCPU VM measured no fuel overhead at all for the same loop (see the addition in section 3).
- I didn't test Spectre mitigations, guard page settings or memory protection keys in the pooling allocator. They're further hardening options, documented in `Config` and `PoolingAllocationConfig`.
- The claim that fuel costs about one unit per wasm operator comes from Wasmtime's documentation; what I measured is convergence to 17 units per loop round for large inputs, plus fixed per-call overhead.
- I ran the lab in Node, not in a browser. The watchdog numbers you see there depend on your browser and machine.

## Next: deep dive 3

**Cold start and scale.** Fresh stores are the safe default, so the next question is how cheap they can get: `InstancePre`, the pooling allocator's speed, copy-on-write memory, snapshotting with Wizer (now `wasmtime-wizer`), and measuring fresh instances against reused ones under load.

Code blocks are excerpts of the source that was compiled; transcripts are pasted unedited from the runs. The lab bundles jco's output for `tenant.wasm` and the preview2-shim browser WASI with esbuild, and starts each tenant from a blob: URL.
