# Embedding Wasmtime in Rust

> Grounded rewrite, validated on 2026-12-14 with rustc 1.97.1, wasmtime/wasmtime-wasi 51.0.1, wit-bindgen 0.64.1 and wasm-tools 1.264.0 on a 32-vCPU x86_64 Linux VM. The original interactive page is at https://claude.ai/artifact/AjffD6HDrDkkLnwsKypDrx; the complete host and guest are in `course/02-wasmtime-deep-dives/01-embedding-wasmtime/`.

*Rust and WebAssembly, deep dive 1 of 5*

Parts one to three ran components with `wasmtime run`, `wasmtime serve` and jco. This one is the other side: a Rust program that is the runtime. It compiles a plugin component, hands it a logger and a key-value store it implements itself, keeps the plugin's handles in its own table, survives the plugin's traps, and links WASI with exactly the access it chooses.

Build and run the same evidence with:

```sh
cd course/02-wasmtime-deep-dives/01-embedding-wasmtime
cargo build --release -p plugin --target wasm32-unknown-unknown
wasm-tools component new target/wasm32-unknown-unknown/release/plugin.wasm -o plugin.wasm
cargo build --release -p plugin --target wasm32-wasip2
cp target/wasm32-wasip2/release/plugin.wasm plugin-wasi.wasm
cargo build --release -p host
./target/release/host plugin.wasm 'visit /' 'leak 3' 'visit /'
SHOW_TABLE=1 ./target/release/host --wasi plugin-wasi.wasm 'hello cli' 'list'
```

Timings in the transcripts below are machine-dependent; resource lifetimes, traps and table counts are the stable part.

## Part A: a host program

One WIT package, `demo:host`. The host provides `logging` and `kv`; the plugin exports `plugin`. Everything below is one Rust binary, `host`, around 190 lines.

## 1. Five types, and who owns what

This is the contract between host and plugin. The interesting part is `bucket`: a resource the host creates and owns, which the plugin can only refer to by handle.

```wit
package demo:host@0.1.0;

/// Logging the host provides. Plain functions, no state on the guest side.
interface logging {
  enum level { debug, info, warn, error }
  log: func(level: level, msg: string);
}

/// Storage the host owns. The guest only ever holds handles.
interface kv {
  variant error {
    no-such-bucket(string),
    quota-exceeded(u64),
  }

  resource bucket {
    /// Open a bucket the host has provisioned for this plugin.
    open: static func(name: string) -> result<bucket, error>;
    get: func(key: string) -> option<list<u8>>;
    set: func(key: string, value: list<u8>) -> result<_, error>;
    keys: func() -> list<string>;
  }
}

/// What a plugin exports.
interface plugin {
  /// Handle one event and say what happened.
  handle: func(event: string) -> result<string, string>;
}

world plugin-world {
  import logging;
  import kv;
  export plugin;
}
```

Every Wasmtime host is built from the same five pieces. Getting their lifetimes right is most of the design work:

| Type          | What it is                                                                                                                   | Lives                              | Cost here                               |
|---------------|------------------------------------------------------------------------------------------------------------------------------|------------------------------------|-----------------------------------------|
| `Engine`      | Compiler settings and the shared code memory. Cheap to clone (it's reference counted) and shared across threads.             | The whole process                  | Created once                            |
| `Component`   | Compiled machine code for one component. Immutable, shareable, instantiable any number of times.                             | As long as you keep it             | 15 to 27 ms to compile the 48,340-byte wrapped plugin on the validation machine |
| `Linker<T>`   | A table from import names to host functions. Holds no instance state, so one linker serves every store.                      | Built once, reused                 | Negligible                              |
| `Store<T>`    | Owns instances, their linear memories, their handle tables and your `T`. Nothing inside is freed until the store is dropped. | One per tenant, request or session | The unit of isolation                   |
| `PluginWorld` | The bindings struct `bindgen!` generates. Just indices into a store; every call takes `&mut store`.                          | As long as its store               | 139 to 377 µs to instantiate on the validation machine             |

The split is the point. Compile once into a `Component`, build one `Linker`, then make as many cheap `Store`s as you have tenants. Deep dives 2 and 3 lean on this: a store is what you put limits on, and instantiation is what you make fast.

A `Store` never garbage-collects an instance inside it. If you instantiate a thousand times into one store, you have a thousand instances until the store goes. Long-lived stores are a memory leak waiting for traffic.

## 2. What `bindgen!` writes

The host side starts with Wasmtime's own macro, not wit-bindgen. Two options matter here: `with` maps the WIT resource to a Rust type of ours, and `imports: { default: trappable }` lets every host function fail with a trap.

```js
wasmtime::component::bindgen!({
    world: "plugin-world",
    path: "../wit",
    // Use our own type for the resource, so the table holds a real Rust value.
    with: { "demo:host/kv.bucket": BucketHandle },
    // Every import may return Err(wasmtime::Error), which traps the guest.
    imports: { default: trappable },
});
```

To read the output, set `WASMTIME_DEBUG_BINDGEN=/tmp/bg` and rebuild; the macro writes its expansion to a file (here 620 lines). For the resource it generates one trait. Paths are shortened below; nothing else is changed:

```rust
pub trait HostBucket {
    /// Open a bucket the host has provisioned for this plugin.
    fn open(
        &mut self,
        name: String,
    ) -> wasmtime::Result<Result<Resource<Bucket>, Error>>;
    fn get(
        &mut self,
        self_: Resource<Bucket>,
        key: String,
    ) -> wasmtime::Result<Option<Vec<u8>>>;
    fn set(
        &mut self,
        self_: Resource<Bucket>,
        key: String,
        value: Vec<u8>,
    ) -> wasmtime::Result<Result<(), Error>>;
    fn keys(
        &mut self,
        self_: Resource<Bucket>,
    ) -> wasmtime::Result<
        Vec<String>,
    >;
    fn drop(
        &mut self,
        rep: Resource<Bucket>,
    ) -> wasmtime::Result<()>;
}
```

Three things to notice:

- **Methods get `self_: Resource<Bucket>`, not `&Bucket`.** The host gets a handle, not the value, and looks the value up in its own table. For a method that handle is a borrow: `this.owned()` returns `false` (you'll see it in the output in lesson 7).
- **`drop` is the destructor.** It runs when the guest drops its last owned handle.
- **Two layers of result.** The outer `wasmtime::Result` is the trap channel; the inner `Result<_, Error>` is the WIT `result` the guest sees. Lesson 6 is about not confusing them.

And the glue that registers them in the linker, which is exactly what you'd write by hand without the macro:

```js
inst.resource(
    "bucket",
    wasmtime::component::ResourceType::host::<Bucket>(),
    move |mut store, rep| -> wasmtime::Result<()> {
        let resource = wasmtime::component::Resource::new_own(rep);
        wasmtime::ToWasmtimeResult::to_wasmtime_result(HostBucket::drop(
            &mut host_getter(store.data_mut()),
            resource,
        ))
    },
)?;
inst.func_wrap(
    "[static]bucket.open",
    move |mut caller: wasmtime::StoreContextMut<'_, T>,
          (arg0,): (String,)| {
        let host = &mut host_getter(caller.data_mut());
        let r = HostBucket::open(host, arg0);
        Ok((wasmtime::ToWasmtimeResult::to_wasmtime_result(r)?,))
    },
)?;
```

`ResourceType::host::<Bucket>()` ties the WIT resource to the Rust type, so a handle to some other host type can't be passed where a bucket is expected. `host_getter` is how the glue gets from the store's `T` to whatever implements `HostBucket`; with `HasSelf<Host>` and `|h| h` it is `T` itself. A larger host would pass `|s| &mut s.kv` with `HasSelf<KvState>`, so each interface sees only its own field.

Exports come out as typed methods: `plugin.demo_host_plugin().call_handle(&mut store, "visit /docs")` returns `wasmtime::Result<Result<String, String>>`. Older tutorials call `post_return` after every call. In wasmtime 51 that method is deprecated and does nothing; cleanup runs inside the call.

## 3. Implementing the world

The store's `T` is the host's whole world: a resource table, a WASI context (lesson 7), the buckets themselves and a quota.

```rust
/// What one entry in the host's ResourceTable holds for a `bucket`.
pub struct BucketHandle {
    name: String,
}

/// The `T` in `Store<T>`: everything host functions can reach.
struct Host {
    table: ResourceTable,
    wasi: WasiCtx,
    buckets: BTreeMap<String, BTreeMap<String, Vec<u8>>>,
    quota: u64,
}

impl Host {
    fn new(wasi: WasiCtx) -> Self {
        let mut buckets = BTreeMap::new();
        buckets.insert("stats".to_string(), BTreeMap::new());
        Host { table: ResourceTable::new(), wasi, buckets, quota: 1024 }
    }
}

// WASI's own resources (streams, files) live in the same ResourceTable.
impl WasiView for Host {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
    }
}

impl demo::host::logging::Host for Host {
    fn log(&mut self, level: Level, msg: String) -> Result<()> {
        println!("  [guest log {level:?}] {msg}");
        Ok(())
    }
}

impl demo::host::kv::Host for Host {}
```

The resource, complete. Each method looks the handle up in the table, which returns an error (and so a trap) if the handle is stale or the wrong type:

```rust
impl HostBucket for Host {
    fn open(&mut self, name: String) -> Result<Result<Resource<BucketHandle>, KvError>> {
        if !self.buckets.contains_key(&name) {
            return Ok(Err(KvError::NoSuchBucket(name)));
        }
        let res = self.table.push(BucketHandle { name: name.clone() })?;
        println!("  [host] open({name:?}) -> table rep {}", res.rep());
        Ok(Ok(res))
    }

    fn get(&mut self, this: Resource<BucketHandle>, key: String) -> Result<Option<Vec<u8>>> {
        let name = &self.table.get(&this)?.name;
        Ok(self.buckets[name].get(&key).cloned())
    }

    fn set(
        &mut self,
        this: Resource<BucketHandle>,
        key: String,
        value: Vec<u8>,
    ) -> Result<Result<(), KvError>> {
        if key.contains('\0') {
            // Not the guest's fault in WIT terms: a contract violation. Trap.
            wasmtime::bail!("bucket key contains a NUL byte");
        }
        if value.len() as u64 > self.quota {
            return Ok(Err(KvError::QuotaExceeded(self.quota)));
        }
        let name = self.table.get(&this)?.name.clone();
        self.buckets.get_mut(&name).unwrap().insert(key, value);
        Ok(Ok(()))
    }

    fn keys(&mut self, this: Resource<BucketHandle>) -> Result<Vec<String>> {
        println!("  [host] keys() on rep {}, owned: {}", this.rep(), this.owned());
        let name = &self.table.get(&this)?.name;
        Ok(self.buckets[name].keys().cloned().collect())
    }

    fn drop(&mut self, this: Resource<BucketHandle>) -> Result<()> {
        let rep = this.rep();
        let b = self.table.delete(this)?;
        println!("  [host] drop bucket {:?} (table rep {rep})", b.name);
        Ok(())
    }
}
```

And the part of `main` that wires it up: compile, link, make a store, instantiate, call.

```rust
    let engine = Engine::default();
    let t = Instant::now();
    let component = Component::from_file(&engine, &path)?;
    println!("compiled {path} in {:?}", t.elapsed());

    let mut linker = Linker::new(&engine);
    PluginWorld::add_to_linker::<Host, HasSelf<Host>>(&mut linker, |h| h)?;
    // … WASI setup, lesson 7 …
    let mut store = Store::new(&engine, Host::new(b.build()));
    // …
    let t = Instant::now();
    let plugin = PluginWorld::instantiate(&mut store, &component, &linker)?;
    println!("instantiated in {:?}", t.elapsed());

    for event in &events {
        println!("handle({event:?})");
        match plugin.demo_host_plugin().call_handle(&mut store, event) {
            Ok(Ok(s)) => println!("  -> Ok({s:?})"),
            Ok(Err(e)) => println!("  -> Err({e:?})"),
            Err(trap) => println!("  -> trap: {trap:?}"),
        }
        println!("  host table: {} live entries", store.data().table.len());
    }
```

The plugin is the guest from part three's toolchain: `wit_bindgen::generate!`, built for `wasm32-unknown-unknown` and wrapped with `wasm-tools component new`. Its `visit` event:

```rust
wit_bindgen::generate!({ world: "plugin-world", path: "../wit" });

use demo::host::kv::{Bucket, Error};
use demo::host::logging::{log, Level};
use exports::demo::host::plugin::Guest;

struct Plugin;

fn count(bucket: &Bucket, key: &str) -> Result<u64, Error> {
    let n = bucket
        .get(key)
        .map(|v| u64::from_le_bytes(v.try_into().unwrap_or([0; 8])))
        .unwrap_or(0)
        + 1;
    bucket.set(key, &n.to_le_bytes())?;
    Ok(n)
}

impl Guest for Plugin {
    fn handle(event: String) -> Result<String, String> {
        let (verb, arg) = event.split_once(' ').unwrap_or((&event, ""));
        match verb {
            // Count a visit in the "stats" bucket.
            "visit" => {
                let stats = Bucket::open("stats").map_err(|e| format!("{e:?}"))?;
                log(Level::Debug, &format!("guest holds handle {}", stats.handle()));
                let n = count(&stats, arg).map_err(|e| format!("{e:?}"))?;
                log(Level::Info, &format!("{arg} has {n} visits"));
                Ok(format!("{arg}: {n}"))
            } // `stats` is dropped here, which calls the host's drop
            // List what the bucket holds.
            "list" => {
                let stats = Bucket::open("stats").map_err(|e| format!("{e:?}"))?;
                Ok(stats.keys().join(","))
```

One run, three events. Lines starting `[host]` come from `HostBucket`; `[guest log]` lines are the plugin calling the host's `log`:

```text
$ ./target/release/host plugin.wasm "visit /docs" "leak 3" "visit /docs"
compiled plugin.wasm in 19.615221ms
instantiated in 116.083µs
handle("visit /docs")
  [host] open("stats") -> table rep 0
  [guest log Level::Debug] guest holds handle 1
  [guest log Level::Info] /docs has 1 visits
  [host] drop bucket "stats" (table rep 0)
  -> Ok("/docs: 1")
  host table: 0 live entries
handle("leak 3")
  [host] open("stats") -> table rep 0
  [guest log Level::Debug] guest holds handle 1
  [host] open("stats") -> table rep 1
  [guest log Level::Debug] guest holds handle 2
  [host] open("stats") -> table rep 1
  [guest log Level::Debug] guest holds handle 3
  -> Ok("leaked 3 handles")
  host table: 3 live entries
handle("visit /docs")
  [host] open("stats") -> table rep 3
  [guest log Level::Debug] guest holds handle 4
  [guest log Level::Info] /docs has 2 visits
  [host] drop bucket "stats" (table rep 3)
  -> Ok("/docs: 2")
  host table: 3 live entries
```

## Part B: resources the host owns

The plugin never sees a bucket. It sees small integers, and the host decides what they mean.

## 4. ResourceTable

`wasmtime::component::ResourceTable` is a typed slab. `push(value)` stores a value and returns a `Resource<T>` whose `rep()` is the slot number. `get` and `get_mut` check the slot holds a `T`. `delete` takes the value back out and frees the slot for reuse.

Read the run above again with that in mind:

- The first `visit` pushes into slot 0, and when the guest's `stats` goes out of scope the host's `drop` deletes it. 0 live entries.
- `leak 3` opens three buckets and calls `mem::forget` on each, so no drop ever reaches the host. Slots 0, 1 and 2 stay occupied: 3 live entries.
- The next `visit` gets slot 3 and frees it again. The three leaked entries are still there, and they stay until the `Store` is dropped.

That last point is the one to design around. A guest can leak host memory through handles as easily as through its own heap, and the host can't tell a leak from a long-lived handle. `ResourceTable::set_max_capacity` puts a ceiling on it; deep dive 2 uses that with the other limits. Parent and child resources, like a WASI stream that must not outlive its body, are tracked with `push_child`, and the table refuses to delete a parent that still has children.

## 5. Two handle tables

In the run, the guest said it held handle 1 while the host's slot was 0, and later handle 4 for slot 3. They're different numbers because they are different tables:

**The guest's handle table**  
Kept by Wasmtime per component instance. These are the `i32`s the guest's core code passes around. The first is 1; the component model keeps index 0 unused. The guest can only name handles in its own table.

**The host's ResourceTable**  
Yours, in the store's `T`. The guest handle maps to a `rep`, and the rep is the slot. Wasmtime translates on every call, so the guest never learns a rep.

That translation is why a plugin can't forge a handle to another plugin's bucket. A number it makes up either isn't in its own table (trap) or names something it already holds.

> ▶ **Interactive: Be the host** — this runs live in the browser on the [original page](https://claude.ai/artifact/AjffD6HDrDkkLnwsKypDrx#two) (controls: “call_handle”, “New store”).
>
> This is the same `plugin.wasm`, transpiled by jco, running in this page. The page's JavaScript implements `logging` and `kv` the same way the Rust host does, including a table with a last-in, first-out free list like the one in the run above. Green rows are the guest calling in; blue rows are the host.

Things to try:

- Press `leak 3`, then `visit /docs` a few times. The visits reuse one slot while the three leaked ones stay blue.
- Press `big 5000`, then raise the quota above 5000 and press it again.
- Press `nul` or `panic now`, then anything else. Only **New store** brings the plugin back.
- Press `hello world`. It traps too; lesson 7 explains why.

## 6. WIT errors, host traps, guest traps

A call into a component can end three ways, and the host should treat them very differently:

| Outcome    | From                                                                      | The host sees                                | Afterwards                      |
|------------|---------------------------------------------------------------------------|----------------------------------------------|---------------------------------|
| WIT error  | A host import returned `Ok(Err(KvError::…))`, or the guest returned `Err` | `Ok(Err(…))`                                 | Instance is fine; call it again |
| Host trap  | A host import returned `Err(wasmtime::Error)`                             | `Err(…)` with your message under "Caused by" | Instance is dead                |
| Guest trap | Panic, `unreachable`, out-of-bounds access, a bad handle                  | `Err(…)` with a wasm backtrace               | Instance is dead                |

`open secrets` and `big 5000` are the first kind; the plugin gets an `Err` it can handle. `nul` sends a key with a NUL byte, which this host treats as a broken contract and refuses with `bail!`:

```text
$ ./target/release/host plugin.wasm "nul" "visit /docs"
compiled plugin.wasm in 26.810991ms
instantiated in 169.486µs
handle("nul")
  [guest log Level::Warn] about to send a NUL byte
  [host] open("stats") -> table rep 0
  -> trap: error while executing at wasm backtrace:
    0:   0xb2cd - wit-component:shim!indirect-demo:host/kv@0.1.0-[method]bucket.set
    1:    0xfc1 - plugin.wasm!demo:host/plugin@0.1.0#handle

Caused by:
    bucket key contains a NUL byte

  host table: 1 live entries
handle("visit /docs")
  -> trap: wasm trap: cannot enter component instance
  host table: 1 live entries
```

Frame 0 is the shim `wasm-tools component new` generated for the import, so the backtrace points at the exact WIT function that trapped. After that the instance refuses to be entered at all. The component model forbids re-entering an instance that trapped, because it may have been stopped halfway through changing its own memory. Note also the one live table entry: the bucket opened just before the trap is never dropped.

A guest panic looks the same from outside. On `wasm32-unknown-unknown`, Rust's panic aborts with `unreachable`:

```text
$ ./target/release/host plugin.wasm "panic now"
compiled plugin.wasm in 20.022164ms
instantiated in 148.494µs
handle("panic now")
  -> trap: error while executing at wasm backtrace:
    0:   0x3965 - plugin.wasm!__rustc[6ef78fba13ac776c]::__rust_abort
    1:   0x1fbc - plugin.wasm!__rustc[6ef78fba13ac776c]::__rust_start_panic
    2:   0x23d0 - plugin.wasm!__rustc[6ef78fba13ac776c]::rust_panic
    3:   0x23b4 - plugin.wasm!std[9b61791517946214]::panicking::panic_with_hook
    4:   0x2176 - plugin.wasm!std[9b61791517946214]::panicking::panic_handler::{closure#0}
    5:   0x2110 - plugin.wasm!std[9b61791517946214]::sys::backtrace::__rust_end_short_backtrace::<std[9b61791517946214]::panicking::panic_handler::{closure#0}, !>
    6:   0x44f2 - plugin.wasm!__rustc[6ef78fba13ac776c]::rust_begin_unwind
    7:   0x515f - plugin.wasm!core[9b3796e30d99ddb7]::panicking::panic_fmt
    8:   0x1619 - plugin.wasm!demo:host/plugin@0.1.0#handle

Caused by:
    wasm trap: wasm `unreachable` instruction executed

  host table: 0 live entries
```

The rule of thumb: put anything the plugin can reasonably handle in the WIT as a `result`, and trap only when continuing would be unsafe or meaningless. A trap costs the whole instance and everything in it, so a host that traps for "bucket not found" forces a fresh instance on every typo.

## Part C: WASI, and hosts that don't know the world

Real plugins use the standard library, and real platforms load components they've never seen.

## 7. Linking WASI, with exactly the access you mean

The `hello` event reads an environment variable and prints. Built for `wasm32-unknown-unknown` there is no environment, and Rust's standard library panics rather than pretend:

```text
$ ./target/release/host plugin.wasm "hello cli"
compiled plugin.wasm in 23.989943ms
instantiated in 156.96µs
handle("hello cli")
  -> trap: error while executing at wasm backtrace:
    0:   0x3965 - plugin.wasm!__rustc[6ef78fba13ac776c]::__rust_abort
    1:   0x1fbc - plugin.wasm!__rustc[6ef78fba13ac776c]::__rust_start_panic
    2:   0x23d0 - plugin.wasm!__rustc[6ef78fba13ac776c]::rust_panic
    3:   0x23b4 - plugin.wasm!std[9b61791517946214]::panicking::panic_with_hook
    4:   0x2176 - plugin.wasm!std[9b61791517946214]::panicking::panic_handler::{closure#0}
    5:   0x2110 - plugin.wasm!std[9b61791517946214]::sys::backtrace::__rust_end_short_backtrace::<std[9b61791517946214]::panicking::panic_handler::{closure#0}, !>
    6:   0x44f2 - plugin.wasm!__rustc[6ef78fba13ac776c]::rust_begin_unwind
    7:   0x515f - plugin.wasm!core[9b3796e30d99ddb7]::panicking::panic_fmt
    8:   0x46ac - plugin.wasm!std[9b61791517946214]::sys::env::unsupported::env
    9:   0x468a - plugin.wasm!std[9b61791517946214]::env::vars_os
   10:   0x4694 - plugin.wasm!std[9b61791517946214]::env::vars
   11:    0xd98 - plugin.wasm!demo:host/plugin@0.1.0#handle

Caused by:
    wasm trap: wasm `unreachable` instruction executed

  host table: 0 live entries
```

Frame 8, `sys::env::unsupported::env`, is the giveaway. Built for `wasm32-wasip2` instead, the same crate becomes a component directly, with fourteen additional WASI imports:

```wit
world root {
  import demo:host/logging@0.1.0;
  import demo:host/kv@0.1.0;

  export demo:host/plugin@0.1.0;
}
```

```wit
world root {
  import demo:host/logging@0.1.0;
  import demo:host/kv@0.1.0;
  import wasi:io/poll@0.2.12;
  import wasi:clocks/monotonic-clock@0.2.12;
  import wasi:io/error@0.2.12;
  import wasi:io/streams@0.2.12;
  import wasi:cli/stdout@0.2.12;
  import wasi:cli/stderr@0.2.12;
  import wasi:cli/stdin@0.2.12;
  import wasi:cli/environment@0.2.12;
  import wasi:cli/exit@0.2.12;
  import wasi:cli/terminal-input@0.2.12;
  import wasi:cli/terminal-output@0.2.12;
  import wasi:cli/terminal-stdin@0.2.12;
  import wasi:cli/terminal-stdout@0.2.12;
  import wasi:cli/terminal-stderr@0.2.12;

  export demo:host/plugin@0.1.0;
}
  …
}
```

Those come from the Rust target/support crates, not from imports we wrote in `wit/host.wit`, and our linker doesn't have them yet:

```text
$ ./target/release/host plugin-wasi.wasm "hello cli"
compiled plugin-wasi.wasm in 35.196649ms
Error: component imports instance `wasi:io/poll@0.2.12`, but a matching implementation was not found in the linker

Caused by:
    0: instance export `pollable` has the wrong type
    1: resource implementation is missing
```

There is a version pitfall before even reaching this point. A plain rustc 1.97.1 `wasm32-wasip2` build of the plugin imports WASI 0.2.9, while wasmtime-wasi 51.0.1's linker provides WASI 0.2.12. Those did **not** link here: the first failure was the `pollable` resource implementation. The validated fix in `course/02-wasmtime-deep-dives/01-embedding-wasmtime/plugin` is to use `wasip2 = "=2.0.2"` (the lockfile records the exact `2.0.2+wasi-0.2.12` build metadata) directly for the environment call inside a `#[cfg(target_os = "wasi")]` block. In this build that makes the component emit the 0.2.12 imports shown above. The `cfg` is essential: without it, the `wasm32-unknown-unknown` build also acquires WASI imports and the no-WASI panic demonstration disappears.

`wasmtime-wasi` implements all of them. The store's `T` implements `WasiView` (it's in the `Host` code in lesson 3), and one call adds them to the linker. What the plugin may actually do is decided by the `WasiCtx`:

```rust
    // A WasiCtx grants nothing unless the builder says so.
    let stdout = MemoryOutputPipe::new(4096);
    let mut b = WasiCtxBuilder::new();
    if bare {
        // WASI linked, but the context grants nothing.
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker)?;
    }
    if with_wasi {
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker)?;
        b.stdout(stdout.clone()).inherit_stderr().env("PLUGIN_USER", "ada");
    }
    let mut store = Store::new(&engine, Host::new(b.build()));
```

Link WASI but build the context with no grants, and the plugin runs but sees nothing: no variables, and its output goes nowhere.

```text
$ ./target/release/host --wasi-bare plugin-wasi.wasm "hello cli"
compiled plugin-wasi.wasm in 40.477208ms
instantiated in 134.926µs
handle("hello cli")
  -> Ok("said hello to nobody")
  host table: 1 live entries
```

Grant one variable and capture stdout in memory:

```text
$ SHOW_TABLE=1 host --wasi plugin-wasi.wasm "hello cli" "list"
compiled plugin-wasi.wasm in 37.429286ms
instantiated in 124.145µs
handle("hello cli")
1 env vars visible
  -> Ok("said hello to ada")
  host table: 1 live entries
handle("list")
  [host] open("stats") -> table rep 1
  [host] keys() on rep 1, owned: false
  [host] drop bucket "stats" (table rep 1)
  -> Ok("")
  host table: 1 live entries
  live rep 0: dyn core::any::Any
captured stdout: "1 env vars visible\nhello, ada, from cli\n"
```

Three things in that output:

- **One variable visible**, the one the host granted. No arguments, no files, no sockets, no inherited environment: WASI here is capability-based by construction, so leaving a builder call out is the same as denying it.
- **WASI's resources share our table.** In the validated wasmtime-wasi 51.0.1 run, slot 0 held one resource entry after `hello` (the captured stdout pipe; inherited stderr did not appear as a second guest resource), so our bucket got slot 1. The original draft claimed two entries and slot 2; that did not reproduce. `ResourceTable` only reports the entry as `dyn core::any::Any` when inspected this way. One table per store, for everyone's resources.
- **`owned: false`** on `keys()`: a method's `self` arrives as a borrowed handle, as lesson 2 said.

Two things a production host does that this one doesn't: use `add_to_linker_async` with an async store so WASI I/O doesn't block a thread (deep dive 4), and give each tenant its own `WasiCtx` with its own preopened directory and nothing else (deep dive 2).

## 8. Calling a component without `bindgen!`

A platform that loads arbitrary components can't generate bindings at compile time. It can still inspect a component's type, find exports by name and call them with dynamically typed `Val`s:

```rust
    if dynamic {
        // No bindgen: look the export up by name and call it with `Val`s.
        let ty = component.component_type();
        for (name, _) in ty.imports(&engine) { println!("import {name}"); }
        for (name, _) in ty.exports(&engine) { println!("export {name}"); }
        let instance = linker.instantiate(&mut store, &component)?;
        let iface = instance
            .get_export_index(&mut store, None, "demo:host/plugin@0.1.0")
            .expect("plugin interface");
        let idx = instance.get_export_index(&mut store, Some(&iface), "handle").unwrap();
        let func: Func = instance.get_func(&mut store, idx).unwrap();
        for event in &events {
            let mut results = [Val::Bool(false)];
            func.call(&mut store, &[Val::String(event.clone())], &mut results)?;
            println!("handle({event:?}) -> {:?}", results[0]);
        }
        return Ok(());
    }
```

```text
$ ./target/release/host --dynamic plugin.wasm "visit /docs" "open secrets"
compiled plugin.wasm in 19.531332ms
import demo:host/logging@0.1.0
import demo:host/kv@0.1.0
export demo:host/plugin@0.1.0
  [host] open("stats") -> table rep 0
  [guest log Level::Debug] guest holds handle 1
  [guest log Level::Info] /docs has 1 visits
  [host] drop bucket "stats" (table rep 0)
handle("visit /docs") -> Result(Ok(Some(String("/docs: 1"))))
handle("open secrets") -> Result(Err(Some(String("Error::NoSuchBucket(\"secrets\")"))))
```

`result<string, string>` becomes `Val::Result(Ok(Some(Val::String(…))))`: the `Option` is there because either side of a WIT `result` may have no payload. The arguments are type-checked against the component at call time, so a wrong shape is an error, not memory corruption. The typed path checks once, when you look the function up, and skips the boxing; prefer it whenever the world is known, and keep `Val` for tooling, generic gateways and tests.

## Quiz

Eight questions. Each explains itself once you answer.

**1.** Which object owns a plugin instance's linear memory, its handle table and your host state?

- (a) The `Engine`
- (b) The `Component`
- (c) The `Store<T>`
- (d) The `Linker<T>`

<details><summary>Answer</summary>

**(c)** The `Store<T>`

The store owns instances and everything they reference, plus your `T`. Engine, Component and Linker hold no per-instance state, which is why they can be shared.

</details>

**2.** The plugin's `stats` bucket goes out of scope in Rust. What runs on the host?

- (a) Nothing; the host table is cleaned when the call returns
- (b) `HostBucket::drop`, with an owned `Resource` for that rep
- (c) `ResourceTable::delete` is called by Wasmtime automatically
- (d) The plugin's own destructor frees the host's memory

<details><summary>Answer</summary>

**(b)** `HostBucket::drop`, with an owned `Resource` for that rep

The guest's drop of its last owned handle calls the destructor registered with `inst.resource(…)`, which calls your `drop`. Deleting the table entry is your code's job.

</details>

**3.** A host import returns `Err(wasmtime::Error)`. What does the host's `call_handle` return, and can you call the plugin again?

- (a) `Ok(Err(…))`, and yes
- (b) `Err(…)`, and yes
- (c) `Err(…)`, and no: the instance can't be entered again
- (d) It panics the host process

<details><summary>Answer</summary>

**(c)** `Err(…)`, and no: the instance can't be entered again

That's a trap. The call returns `Err` with your message under "Caused by", and any further call fails with "cannot enter component instance".

</details>

**4.** The guest says it holds handle 1 while the host pushed slot 0. Why?

- (a) An off-by-one in wit-bindgen
- (b) The guest's handle table and the host's ResourceTable are separate; Wasmtime maps one to the other
- (c) The guest adds 1 so that 0 can mean null in Rust
- (d) jco and Wasmtime number handles differently

<details><summary>Answer</summary>

**(b)** The guest's handle table and the host's ResourceTable are separate; Wasmtime maps one to the other

Each instance has its own handle table, kept by the runtime, with index 0 unused. Your ResourceTable is a second table. The guest never sees reps.

</details>

**5.** A plugin leaks three bucket handles with `mem::forget`. When are the host's three entries freed?

- (a) At the end of that call
- (b) At the next garbage collection
- (c) When the `Store` is dropped, unless the host removes them itself
- (d) Never

<details><summary>Answer</summary>

**(c)** When the `Store` is dropped, unless the host removes them itself

The host can't tell a leak from a handle the guest means to keep. Everything goes when the store does, which is why stores should be short-lived or capped.

</details>

**6.** Which should be a WIT `result` error rather than a host trap?

- (a) The guest passed a handle of the wrong type
- (b) The bucket the guest asked for doesn't exist
- (c) The host's own invariants are broken
- (d) The guest is out of fuel

<details><summary>Answer</summary>

**(b)** The bucket the guest asked for doesn't exist

A missing bucket is ordinary and recoverable. Traps are for situations where continuing is unsafe, because a trap kills the instance.

</details>

**7.** `std::env::vars()` inside a component built for `wasm32-unknown-unknown`:

- (a) Returns an empty iterator
- (b) Returns the host's environment
- (c) Panics, so the call traps
- (d) Fails to compile

<details><summary>Answer</summary>

**(c)** Panics, so the call traps

That target has no environment, and std panics in `sys::env::unsupported` rather than return something misleading. Build for `wasm32-wasip2` and link WASI instead.

</details>

**8.** You link WASI with `add_to_linker_sync` and build `WasiCtxBuilder::new().build()` with no other calls. The plugin calls `println!` and reads `PLUGIN_USER`. What happens?

- (a) It prints to the host's stdout and sees the host's environment
- (b) It traps because nothing was granted
- (c) It runs, its output is discarded and the variable isn't set
- (d) Instantiation fails

<details><summary>Answer</summary>

**(c)** It runs, its output is discarded and the variable isn't set

Linking WASI makes the imports exist; the context decides what they do. An empty context has no variables and sends output nowhere.

</details>

## What I couldn't check

- I ran the page's lab in Node with jsdom, not in a real browser.
- The lab's host table is the page's JavaScript copying the Rust host's behaviour. The guest's handle numbers in it are real (jco keeps its own guest handle table), but no Wasmtime code runs in the page.
- Timings are single runs in one container and vary by a factor of two between runs. They're there for scale, not to compare with your machine.
- The statements about which types are `Send` or `Sync`, and that a `Store` never frees instances early, come from Wasmtime's documentation, not from a test I wrote.

## Next: deep dive 2

**Multi-tenant hardening.** This host trusts its plugin with unlimited time and memory. Next comes fuel and epoch interruption, `ResourceLimiter` and table caps, the pooling allocator, and how to give each tenant its own store and capabilities so one can't starve or reach another.

Every code block is the complete or excerpted source that was compiled; transcripts are pasted unedited from the runs. The lab bundles jco's output for `plugin.wasm` with esbuild (whitespace and syntax minified, nothing edited) and embeds its core modules as base64.
