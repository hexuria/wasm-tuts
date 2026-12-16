# Async components in WASI 0.3

> Grounded rewrite, validated on 2026-12-14 with wasmtime/wasmtime-wasi 51.0.1, wit-bindgen 0.64.1, wasm-tools 1.264.0, jco 1.43.0, rustc 1.97.1 (pinned) and rustc 1.100.1 (current stable check) on a 32-vCPU Intel Xeon Platinum 8259CL Linux VM. The original interactive page is at https://claude.ai/artifact/PJhxz6nDwLT3FKYX6SrR3F; host and guests are in `course/02-wasmtime-deep-dives/04-async-components-wasi-0-3/`.

*Rust and WebAssembly, deep dive 4 of 5*

Everything so far was synchronous: a call goes in, the instance is busy until the answer comes out. WASI 0.3 and component model async change that. A function can be `async` in WIT, an instance can run many calls at once, and `stream<T>` and `future<T>` cross component boundaries as values. This part checks where that actually stands, then builds and runs it.

Status checked on 2026-12-14. Reproduce the main runs with:

```sh
cd course/02-wasmtime-deep-dives/04-async-components-wasi-0-3
cargo build --release -p flow --target wasm32-wasip2
cp target/wasm32-wasip2/release/flow.wasm flow.wasm
cargo build --release -p flow-host
./target/release/flow-host overlap
./target/release/flow-host many 10000
cargo build --release -p p3hello --target wasm32-wasip2
cp target/wasm32-wasip2/release/p3hello.wasm p3hello.wasm
wasmtime run p3hello.wasm
```

Official sources used for version-sensitive claims: the Bytecode Alliance article [WASI 0.3](https://bytecodealliance.org/articles/WASI-0.3) (`article:published_time` 2026-06-11), the component-model documentation [Running components with Wasmtime](https://component-model.bytecodealliance.org/running-components/wasmtime.html), and the docs.rs feature pages for [wasmtime 51.0.1](https://docs.rs/crate/wasmtime/51.0.1/features) and [wasmtime-wasi 51.0.1](https://docs.rs/crate/wasmtime-wasi/51.0.1/features).

## 1. Where WASI 0.3 stands

Short version: the spec is ratified, Wasmtime runs it by default, and Rust guests work through wit-bindgen. The pinned rustc 1.97.1 cannot install prebuilt `wasm32-wasip3` artifacts, but current stable rustc 1.100.1 can; jco transpiles async output, and that output needs JSPI, which Node 26.15.0 has on by default (Node 22 does not).

| Piece       | Status                                                                                                                                                                                                                                                                                           | How I know                                                                                                         |
|-------------|--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|--------------------------------------------------------------------------------------------------------------------|
| WASI 0.3.0  | Ratified by the WASI Subgroup on June 11, 2026. Patch releases planned about every two months.                                                                                                                                                                                                   | Bytecode Alliance article "WASI 0.3" and the v0.3.0 release on the WASI repo                                       |
| Wasmtime    | The article says Wasmtime 45 ran the release candidate and 46 ships 0.3.0 with component model async on by default. In 51.0.1, the `wasmtime` crate's default features include `component-model-async`, `wasmtime-wasi`'s defaults are `p1, p2, p3`, and the CLI runs a 0.3 guest with no flags. | The article, plus `Cargo.toml` features and runs here (lesson 7)                                                   |
| jco         | The article says jco supports all of WASI 0.3. Its async output needs JSPI (`WebAssembly.Suspending` and `WebAssembly.promising`). | jco 1.43 transpiled this component, and the output ran on Node 26.15.0, where both JSPI functions exist with no flags (section 8). On Node 22.23.5 it fails with `WebAssembly.Suspending is not a constructor`. |
| Rust guests | wit-bindgen 0.64 generates async bindings by default. The pinned `rustc 1.97.1` does not list `wasm32-wasip3` at all (`rustup target list --toolchain 1.97.1` shows only `wasm32-wasip1`, `wasm32-wasip1-threads` and `wasm32-wasip2`), and `rustup target add` refuses it: no prebuilt std. The Rust platform-support page for `wasm32-wasip3` lists it as tier 2, first available on stable in Rust 1.100.0. Current stable `rustc 1.100.1` is different: it installs the target and this lesson's `p3hello` builds and runs for `wasm32-wasip3`. Thus the blanket claim "Rust has no stable wasip3 target" is false as of 2026-12-14; it is true only for the pinned 1.97.1 toolchain used to reproduce the original text.                                                                                                                                           | Runs here. So both guests on this page are built for `wasm32-wasip2`; their WIT functions are still async.         |

What changed in the WASI interfaces themselves, from the article and the 0.3.0 WIT that ships inside wasmtime-wasi:

- **wasi:io is gone.** No `pollable`, no `input-stream` resource. Waiting is an async function; byte streams are `stream<u8>`.
- **wasi:cli:** `stdout.write-via-stream` takes a `stream<u8>` and returns a `future` for the outcome.
- **wasi:clocks:** `monotonic-clock.subscribe-duration` became `async wait-for` and `wait-until`; `wall-clock` was renamed `system-clock`.
- **wasi:sockets:** the `network` resource and the start/finish pairs are gone; `connect` is one async function.
- **wasi:http:** the `proxy` world is replaced by `service` and `middleware`. I didn't build an HTTP component for 0.3 here.

## 2. Async in WIT, and the guest

One world, one host import interface and one export interface. Each pair has a sync and an async version, so lesson 4 can put them side by side.

```wit
package demo:flow@0.1.0;

interface clock {
  /// A host timer. `async`: the calling task waits, the instance doesn't.
  sleep: async func(ms: u32);
  /// The same wait, but sync: the whole instance blocks.
  sleep-blocking: func(ms: u32);
  /// Milliseconds since the host started.
  now-ms: func() -> u64;
}

interface api {
  /// Wait `ms` on the host timer, then echo.
  slow-echo: async func(ms: u32, msg: string) -> string;
  /// The same, as a plain sync export calling the blocking timer.
  slow-echo-sync: func(ms: u32, msg: string) -> string;
  /// Return a stream at once; produce `n` numbers, one every `every-ms`.
  ticks: async func(n: u32, every-ms: u32) -> stream<u32>;
  /// Read a stream from the caller to its end and add it up.
  total: async func(xs: stream<u32>) -> u64;
  /// Return a future at once; resolve it after `ms`.
  later: async func(ms: u32, msg: string) -> future<string>;
}

world flow {
  import clock;
  export api;
}
```

The guest is ordinary async Rust. wit-bindgen turns each `async func` into an `async fn` in the trait, and each async import into a function returning a future. `spawn_local` (feature `async-spawn`) starts work that keeps running after the export has returned.

```rust
wit_bindgen::generate!({ world: "flow", path: "../wit" });

use demo::flow::clock;
use exports::demo::flow::api::Guest;
use wit_bindgen::{FutureReader, StreamReader, spawn_local};

struct Flow;

impl Guest for Flow {
    async fn slow_echo(ms: u32, msg: String) -> String {
        let t0 = clock::now_ms();
        clock::sleep(ms).await;
        format!("{msg}: started at {t0} ms, done at {} ms", clock::now_ms())
    }

    fn slow_echo_sync(ms: u32, msg: String) -> String {
        let t0 = clock::now_ms();
        clock::sleep_blocking(ms);
        format!("{msg}: started at {t0} ms, done at {} ms", clock::now_ms())
    }

    async fn ticks(n: u32, every_ms: u32) -> StreamReader<u32> {
        let (mut tx, rx) = wit_stream::new();
        // Keeps running after `ticks` has returned the reader.
        spawn_local(async move {
            for i in 1..=n {
                clock::sleep(every_ms).await;
                if tx.write_one(i).await.is_some() {
                    break; // the reader went away
                }
            }
        });
        rx
    }

    async fn total(mut xs: StreamReader<u32>) -> u64 {
        let mut sum = 0;
        while let Some(x) = xs.next().await {
            sum += u64::from(x);
        }
        sum
    }

    async fn later(ms: u32, msg: String) -> FutureReader<String> {
        let (tx, rx) = wit_future::new(|| "never written".to_string());
        spawn_local(async move {
            clock::sleep(ms).await;
            let _ = tx.write(msg).await;
        });
        rx
    }
}

export!(Flow);
```

What the toolchain made of it, from `wasm-tools print` on the component. Async exports are lifted with `async (callback …)`; the async import is lowered with `async`; the sync ones look like they always did.

```wat
  (core func $"#core-func64 indirect-demo:flow/clock@0.1.0-[async-lower]sleep" (canon lower (func $sleep) async))
  (func $slow-echo (type 33) (canon lift (core func $"[async-lift]demo:flow/api@0.1.0#slow-echo") (memory $memory) (realloc $realloc) string-encoding=utf8 async (callback $"[callback][async-lift]demo:flow/api@0.1.0#slow-echo")))
  (func $slow-echo-sync (type 34) (canon lift (core func $demo:flow/api@0.1.0#slow-echo-sync) (memory $memory) (realloc $realloc) string-encoding=utf8 (post-return $cabi_post_demo:flow/api@0.1.0#slow-echo-sync)))
  (func $ticks (type 35) (canon lift (core func $"[async-lift]demo:flow/api@0.1.0#ticks") async (callback $"[callback][async-lift]demo:flow/api@0.1.0#ticks")))
  (func $total (type 36) (canon lift (core func $"[async-lift]demo:flow/api@0.1.0#total") async (callback $"[callback][async-lift]demo:flow/api@0.1.0#total")))
  (func $later (type 37) (canon lift (core func $"[async-lift]demo:flow/api@0.1.0#later") (memory $memory) (realloc $realloc) string-encoding=utf8 async (callback $"[callback][async-lift]demo:flow/api@0.1.0#later")))
```

The guest also needs new built-ins from the runtime. These are the ones this component imports (`uniq -c` counts, so each is imported once):

```text
      1 canon context.get i32 0
      1 canon context.set i32 0
      1 canon future.cancel-read 24
      1 canon future.cancel-write 24
      1 canon future.drop-readable 24
      1 canon future.drop-writable 24
      1 canon future.new 24
      1 canon future.read 24 (memory $memory
      1 canon future.write 24 (memory $memory
      1 canon stream.cancel-read 25
      1 canon stream.cancel-read 26
      1 canon stream.cancel-write 25
      1 canon stream.drop-readable 25
      1 canon stream.drop-readable 26
      1 canon stream.drop-writable 25
      1 canon stream.drop-writable 26
      1 canon stream.new 25
      1 canon stream.new 26
      1 canon stream.read 25 (memory $memory
      1 canon stream.read 26 (memory $memory
      1 canon stream.write 25 (memory $memory
      1 canon stream.write 26 (memory $memory
      1 canon subtask.cancel
      1 canon subtask.drop
      1 canon task.cancel
      1 canon task.return (result 24
      1 canon task.return (result 25
      1 canon task.return (result string
      1 canon task.return (result u64
      1 canon waitable-set.drop
      1 canon waitable-set.new
      1 canon waitable-set.poll (memory $memory
      1 canon waitable.join
```

Three groups matter. `waitable-set.*` and `waitable.join` are how a task says what it's waiting for. `subtask.*` is the caller's handle on an async import call in flight. `stream.*` and `future.*` are the new value types, one set of functions per element type (two stream types here: `stream<u32>` and the unit stream wit-bindgen uses internally, which lesson 8 explains).

## 3. The host side

On the host, `bindgen!` splits the import interface in two. Sync imports go in the usual `Host` trait with `&mut self`. Async imports go in `HostWithStore` and take an `Accessor` instead, because an async import must not hold `&mut` to the store across an `.await`: other tasks on the same instance need the store meanwhile. From the generated code:

```rust
            pub trait HostWithStore<T>: wasmtime::component::HasData + Send {
                /// A host timer. `async`: the calling task waits, the instance doesn't.
                fn sleep(
                    accessor: &wasmtime::component::Accessor<T, Self>,
                    ms: u32,
                ) -> impl ::core::future::Future<Output = ()> + Send;
            }
            pub trait Host: Send {
                /// The same wait, but sync: the whole instance blocks.
                fn sleep_blocking(&mut self, ms: u32) -> ();
                /// Milliseconds since the host started.
                fn now_ms(&mut self) -> u64;
            }
```

The async import is registered with `func_wrap_concurrent`; the future it returns runs alongside everything else in the store:

```js
                inst.func_wrap_concurrent(
                    "sleep",
                    move |caller: &wasmtime::component::Accessor<T>, (arg0,): (u32,)| {
                        wasmtime::component::__internal::Box::pin(async move {
                            let host = &caller.with_getter::<D>(host_getter);
                            let r = <D as HostWithStore<T>>::sleep(host, arg0).await;
                            Ok(r)
                        })
                    },
                )?;
```

My implementations, plus the store setup. The async `sleep` is a tokio timer; the sync `sleep-blocking` really blocks the thread.

```rust
wasmtime::component::bindgen!({ world: "flow", path: "../wit" });

struct Host {
    wasi: WasiCtx,
    table: ResourceTable,
    start: Instant,
}

impl WasiView for Host {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
    }
}

// The async import: bindgen! puts it in `HostWithStore`, with an Accessor instead of &mut self.
impl demo::flow::clock::HostWithStore<Host> for HasSelf<Host> {
    async fn sleep(_accessor: &Accessor<Host, Self>, ms: u32) {
        tokio::time::sleep(Duration::from_millis(ms.into())).await;
    }
}

// The sync imports: the usual &mut self trait.
impl demo::flow::clock::Host for Host {
    fn sleep_blocking(&mut self, ms: u32) {
        std::thread::sleep(Duration::from_millis(ms.into()));
    }
    fn now_ms(&mut self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
}
```

Calls happen inside `store.run_concurrent`. It takes an async closure with an `Accessor`, and every export call made through that accessor runs concurrently on the one store. Generated export wrappers like `call_slow_echo` take the accessor and use `call_concurrent`.

```rust
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let mode = std::env::args().nth(1).unwrap_or_default();
    let engine = Engine::new(&Config::new())?;
    let component = Component::from_file(&engine, "../flow.wasm")?;
    let mut linker = Linker::new(&engine);
    wasmtime_wasi::p2::add_to_linker_async(&mut linker)?;
    Flow::add_to_linker::<_, HasSelf<Host>>(&mut linker, |h| h)?;

    let start = Instant::now();
    let host = Host { wasi: WasiCtx::builder().build(), table: ResourceTable::new(), start };
    let mut store = Store::new(&engine, host);
    let instance = linker.instantiate_async(&mut store, &component).await?;
    let flow = Flow::new(&mut store, &instance)?;
    // The sync export, typed with owned params so calls can be queued concurrently.
    let api_idx = instance.get_export_index(&mut store, None, "demo:flow/api@0.1.0").unwrap();
    let sync_idx = instance.get_export_index(&mut store, Some(&api_idx), "slow-echo-sync").unwrap();
    let slow_sync = instance.get_typed_func::<(u32, String), (String,)>(&mut store, &sync_idx)?;

    store
        .run_concurrent(async move |a| -> Result<()> {
            let api = flow.demo_flow_api();
            match mode.as_str() {
                // Three calls into ONE instance at once.
                "overlap" => {
                    let (x, y, z) = tokio::join!(
                        api.call_slow_echo(a, 300, "a".into()),
                        api.call_slow_echo(a, 300, "b".into()),
                        api.call_slow_echo(a, 300, "c".into()),
                    );
                    println!("{}  {}", t(start), x?);
                    println!("{}  {}", t(start), y?);
                    println!("{}  {}", t(start), z?);
                }
```

Two things that cost me a compile each. The closure must be `async move`, or the bindings borrowed from outside don't live long enough. And `TypedFunc::call_concurrent` requires `'static` params, so a sync export typed as `(u32, &str)` won't do; I typed it as `(u32, String)` with `get_export_index` (lines 104 to 107).

## 4. One instance, many calls

Three calls to the async `slow-echo` with 300 ms each, all on the same instance:

```text
$ ./target/release/flow-host overlap
  304 ms  a: started at 1 ms, done at 302 ms
  304 ms  b: started at 2 ms, done at 304 ms
  304 ms  c: started at 2 ms, done at 304 ms
```

All three start within 2 ms and finish together at about 300 ms. While one task waits on the host timer, the instance runs the others. The same three calls through the sync export and the blocking import:

```text
$ ./target/release/flow-host overlap-sync
  901 ms  a: started at 0 ms, done at 300 ms
  901 ms  b: started at 300 ms, done at 600 ms
  901 ms  c: started at 600 ms, done at 901 ms
```

Back to back: 900 ms. Each line is printed at 901 ms because the host prints after all three have returned. Two things block here, and this run doesn't separate them: the sync export can't give the instance back while it waits, and my `std::thread::sleep` blocks the host's only thread, which stops all host work. I didn't test the mixed cases (sync export calling an async import, or the reverse).

Then many calls. Each one is a 200 ms wait, all launched at once with `try_join_all` on one instance:

```text
$ ./target/release/flow-host many 1000; ./target/release/flow-host many 10000
1000 calls of a 200 ms wait on one instance: 206 ms
last: #999: started at 4 ms, done at 206 ms
10000 calls of a 200 ms wait on one instance: 269 ms
last: #9999: started at 43 ms, done at 267 ms
```

| Calls on one instance | Wall time | Last call started at |
|-----------------------|-----------|----------------------|
| 3 sync                | 901 ms    | 600 ms               |
| 3 async               | 304 ms    | 2 ms                 |
| 1,000 async           | 206 ms    | 4 ms                 |
| 10,000 async          | 269 ms    | 56 ms                |

Ten thousand concurrent calls cost about 66 ms over the wait itself, mostly in starting them: the last one started 43 ms in. That's about 4 µs per call to start a task, enter the guest, lower the import, and later deliver the result, on one core.

This changes deep dive 3's trade-off. There, concurrency meant many instances, each fresh, and the cost was instantiation and page resets. Here one instance serves many callers at once, so its state is shared between them by design. That's fine for one tenant's requests and wrong across tenants. Deep dive 2's rule still holds: one store per tenant.

## 5. Streams

`ticks` returns a `stream<u32>` straight away and keeps writing to it after it has returned, from the task it spawned. On the host, the generated wrapper gives back a `StreamReader<u32>`; I pipe it into a `StreamConsumer` that forwards each item to a channel.

```rust
/// Host end of a guest's stream<u32>: forward each item to a channel.
struct ToChannel(mpsc::UnboundedSender<u32>);

impl<D> StreamConsumer<D> for ToChannel {
    type Item = u32;
    fn poll_consume(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        mut store: StoreContextMut<D>,
        mut src: Source<'_, u32>,
        _finish: bool,
    ) -> Poll<Result<StreamResult>> {
        let mut buf = Vec::with_capacity(64);
        src.read(&mut store, &mut buf)?;
        for x in buf {
            let _ = self.0.send(x);
        }
        Poll::Ready(Ok(StreamResult::Completed))
    }
}
```

```js
                // The guest returns a stream at once and keeps writing to it.
                "stream" => {
                    let reader = api.call_ticks(a, 5, 200).await?;
                    println!("{}  ticks() returned a stream", t(start));
                    let (tx, mut rx) = mpsc::unbounded_channel();
                    a.with(|mut s| reader.pipe(&mut s, ToChannel(tx)))?;
                    while let Some(x) = rx.recv().await {
                        println!("{}  item {x}", t(start));
                    }
                    println!("{}  stream ended", t(start));
                }
```

```text
$ ./target/release/flow-host stream
    0 ms  ticks() returned a stream
  202 ms  item 1
  402 ms  item 2
  604 ms  item 3
  806 ms  item 4
 1006 ms  item 5
 1007 ms  stream ended
```

The call returns at 0 ms with the stream, and the items arrive every 200 ms after that. A sync function can't do this: it can return a list, but only once the whole list exists.

The other direction: the host makes a stream from a `Vec` with `StreamReader::new` and passes it in; the guest's `total` reads it to the end with `xs.next().await`.

```js
                // The host writes a stream; the guest reads it.
                "total" => {
                    let xs: Vec<u32> = (1..=1000).collect();
                    let reader = a.with(|mut s| StreamReader::new(&mut s, xs))?;
                    let sum = api.call_total(a, reader).await?;
                    println!("{}  total(1..=1000) = {sum}", t(start));
                }
```

```text
$ ./target/release/flow-host total
    0 ms  total(1..=1000) = 500500
```

How the elements cross: a stream has a readable end and a writable end, each a handle in some instance's table. Passing the readable end in a call or a return moves the handle. Elements are copied only when both a read and a write are pending, straight from the writer's buffer into the reader's, so neither side copies into a shared queue. In the lab you'll see a write either complete at once (a read was waiting) or come back `BLOCKED` until the reader shows up.

The guest's write loop checks the result of `write_one`: it returns the value back if the reader has gone, and the loop stops. That's the only cancellation this page shows; I didn't test dropping a stream halfway from the host.

## 6. Futures

A `future<T>` is a stream that carries exactly one value. `later` returns one at once and writes it after `ms`. In the guest, `wit_future::new` takes a closure that supplies a default value: if the writer is dropped without writing, the reader still gets something. Here that would be `"never written"`.

```rust
/// Host end of a guest's future<string>: hand the value to a oneshot.
struct ToOneshot(Option<oneshot::Sender<String>>);

impl<D> FutureConsumer<D> for ToOneshot {
    type Item = String;
    fn poll_consume(
        mut self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        mut store: StoreContextMut<D>,
        mut src: Source<'_, String>,
        _finish: bool,
    ) -> Poll<Result<()>> {
        let mut v = None;
        src.read(&mut store, &mut v)?;
        if let (Some(v), Some(tx)) = (v, self.0.take()) {
            let _ = tx.send(v);
        }
        Poll::Ready(Ok(()))
    }
}
```

```js
                // The guest returns a future at once and writes it later.
                "future" => {
                    let fut = api.call_later(a, 300, "hello from later".into()).await?;
                    println!("{}  later() returned a future", t(start));
                    let (tx, rx) = oneshot::channel();
                    a.with(|mut s| fut.pipe(&mut s, ToOneshot(Some(tx))))?;
                    let v = rx.await?;
                    println!("{}  future resolved: {v}", t(start));
                }
```

```text
$ ./target/release/flow-host future
    0 ms  later() returned a future
  302 ms  future resolved: hello from later
```

The pattern is useful for "accepted now, result later" APIs: the call returns as soon as the work is queued, and the caller decides when, or whether, to wait. WASI 0.3 uses it the other way round: `write-via-stream` returns a future for the outcome of the whole write, which the next lesson awaits.

## 7. A real WASI 0.3 guest

The first component used my own WIT. This one uses WASI 0.3.0 itself: it imports `wasi:clocks/monotonic-clock@0.3.0` and `wasi:cli/stdout@0.3.0`, exports `wasi:cli/run@0.3.0`, and runs three clock waits at once. The WIT comes from the copy shipped inside wasmtime-wasi 51.

```rust
wit_bindgen::generate!({ world: "hello", path: "wit", generate_all });

use exports::wasi::cli::run::Guest;
use futures::stream::{FuturesUnordered, StreamExt};
use wasi::cli::stdout;
use wasi::clocks::monotonic_clock;

struct Hello;

impl Guest for Hello {
    async fn run() -> Result<(), ()> {
        // WASI 0.3 stdout takes a stream<u8> and returns a future for the outcome.
        let (mut out, rx) = wit_stream::new();
        let finished = stdout::write_via_stream(rx);

        let t0 = monotonic_clock::now();
        let ms = |since: u64| (monotonic_clock::now() - since) / 1_000_000;

        // Three waits on the WASI 0.3 clock, all in flight at once.
        let mut waits: FuturesUnordered<_> = [300u64, 100, 200]
            .into_iter()
            .map(|wait| async move {
                monotonic_clock::wait_for(wait * 1_000_000).await;
                wait
            })
            .collect();
        while let Some(wait) = waits.next().await {
            let line = format!("{:>4} ms  the {wait} ms wait finished\n", ms(t0));
            out.write_all(line.into_bytes()).await;
        }
        let line = format!("{:>4} ms  all three done\n", ms(t0));
        out.write_all(line.into_bytes()).await;

        drop(out); // ends the stream, so stdout can finish
        finished.await.map_err(|_| ())
    }
}

export!(Hello);
```

```text
$ wasmtime run p3hello.wasm
 101 ms  the 100 ms wait finished
 201 ms  the 200 ms wait finished
 301 ms  the 300 ms wait finished
 301 ms  all three done
$ wasmtime run -S p3=n p3hello.wasm
Error: failed to run main module `p3hello.wasm`

Caused by:
    0: component imports instance `wasi:clocks/monotonic-clock@0.3.0`, but a matching implementation was not found in the linker
$ wasmtime run -W component-model-async=n p3hello.wasm
Error: failed to parse WebAssembly module

Caused by:
    async component functions require the component model async feature (at offset 0x4d)
```

It runs with no flags, the waits finish in order of length, not of launch, and turning either feature off fails at the step you'd expect: `-S p3=n` at linking, `-W component-model-async=n` at parsing.

One honest wrinkle. Because it's built for `wasm32-wasip2`, Rust's std still imports WASI 0.2.9 interfaces alongside the 0.3.0 ones:

```text
$ wasm-tools component wit p3hello.wasm | grep -E "import|export"
  import wasi:clocks/types@0.3.0;
  import wasi:clocks/monotonic-clock@0.3.0;
  import wasi:cli/types@0.3.0;
  import wasi:cli/stdout@0.3.0;
  import wasi:io/poll@0.2.9;
  import wasi:clocks/monotonic-clock@0.2.9;
  import wasi:io/error@0.2.9;
  import wasi:io/streams@0.2.9;
  import wasi:cli/stdout@0.2.9;
  … ten more wasi:cli 0.2.9 imports …
  export wasi:cli/run@0.3.0;
```

Wasmtime links both versions, so it runs. That version mixing is still useful to understand, but the final sentence in the original draft is now dated.

**Addition — current stable wasip3 check.** With `rustc 1.100.1 (20ddd0171 2026-11-25)`, `rustup target add wasm32-wasip3` succeeds. Building the same `p3hello` crate with `RUSTUP_TOOLCHAIN=stable cargo build --target wasm32-wasip3 --release` produced a 134,610-byte component, and `wasmtime run target/wasm32-wasip3/release/p3hello.wasm` printed:

```text
 102 ms  the 100 ms wait finished
 201 ms  the 200 ms wait finished
 301 ms  the 300 ms wait finished
 301 ms  all three done
```

Unlike the wasip2 build, its `wasm-tools component wit` output imports only WASI 0.3.0 interfaces. The pinned 1.97.1 toolchain still cannot install the target, so version-pin the tutorial or use current stable deliberately.

## 8. The callback ABI, underneath

Core wasm has no way to suspend a function in the middle. The component model offers two ways around that. A stackful lift needs the runtime to switch stacks (in browsers, JSPI). A callback lift, which wit-bindgen uses for `async fn` exports, needs nothing special: the export returns early, and the runtime calls it back.

1.  **Start.** The runtime calls `[async-lift]slow-echo`. The guest runs its Rust future until it can't go on, then returns a code.
2.  **The code.** `EXIT` (0): done, the result was already passed to `task.return`. `YIELD` (1): call me back soon. `WAIT` (2) with a waitable-set index in the upper bits: call me back when something in that set has an event.
3.  **Waiting on an import.** Calling the async-lowered `sleep` returns at once with a packed status, `STARTED | subtask<<4`. The guest joins that subtask to a waitable set.
4.  **The callback.** When the subtask returns, the runtime calls `[callback][async-lift]slow-echo(event, handle, code)` with `SUBTASK, handle, RETURNED`. The guest polls its future again, gets the string, calls `task.return`, drops its handles and returns `EXIT`.

Each task's state lives in the guest's own memory, found through `context.get` and `context.set`. That's why one instance can hold thousands of tasks: a task is a heap allocation, not a stack.

The trace also shows wit-bindgen machinery you won't find in the spec. After a `YIELD`, it polls its waitable set once. Then, to sleep until woken, it creates a stream of unit values for the task, starts a read on it that blocks, and joins that read to the set. When the subtask's event arrives, it cancels the read and drops the stream. I've labelled those "wake-up stream" calls and hidden them by default in the lab; that's my reading of the trace, not documented behaviour.

To trace it in a browser without JSPI, I didn't use jco. The lab instantiates the guest's real core module directly, the one compiled from the Rust above, and supplies the component built-ins itself: a handle table, waitable sets, subtasks, streams and the callback loop, in about 300 lines of JavaScript. It covers what `slow-echo`, `slow-echo-sync` and `ticks` need, and throws on anything else.

It's a teaching host, written against what this guest calls. It is not a conforming component model runtime: no type checking of lifts and lowers, no reentrance rules, no backpressure, no cancellation from the caller.

**Addition — running jco's real async output on Node.** The first rewrite of this lesson said jco's async output could not run because Node 26.15.0 lacked JSPI. A second validation run found the opposite: on the Node 26.15.0 that `scripts/setup.sh` installs, `typeof WebAssembly.Suspending` and `typeof WebAssembly.promising` are both `"function"`, with no flag. Node 22.23.5 has neither, and even with its `--experimental-wasm-jspi` flag both stay `undefined` and jco's output fails the same way. The likely cause of the first result is a Node 22 that came earlier on `PATH`; `scripts/validate-examples.sh` now checks the Node version first.

`scripts/jco-async.mjs` runs jco's output for `flow.wasm`, with the `clock` import written in JavaScript (`sleep` returns a promise, `sleep-blocking` spins) and WASI from jco's bundled `preview2-shim`. The shim path is found from the `jco` on `PATH`, not from `npm root -g`, because another Node's npm can come first on `PATH` (an nvm install, for example) while `jco` is still the course's:

```sh
jco transpile flow.wasm -o jco-out --name flow --instantiation async --no-typescript -q
node scripts/jco-async.mjs jco-out "$(dirname "$(dirname "$(readlink -f "$(command -v jco)")")")/node_modules/@bytecodealliance/preview2-shim"
```

```text
node v26.15.0: WebAssembly.Suspending is function, WebAssembly.promising is function
  a: started at 22 ms, done at 329 ms
  b: started at 56 ms, done at 363 ms
  c: started at 27 ms, done at 331 ms
async slow-echo x3: 345 ms
  a: started at 364 ms, done at 665 ms
  b: started at 666 ms, done at 966 ms
  c: started at 967 ms, done at 1267 ms
sync slow-echo-sync x3: 904 ms
jco async output ran on JSPI: async calls overlapped, sync calls did not
```

It is the same result as the Wasmtime host in section 4: three async calls overlap on one instance, and the sync export runs them one after another. Three runs gave 345, 338 and 332 ms for the async calls and 904 ms each time for the sync ones. The emitted `flow.js` has 5 `new WebAssembly.Suspending(...)` sites and 7 uses of `WebAssembly.promising`, so on an engine without JSPI it throws at instantiation with `TypeError: WebAssembly.Suspending is not a constructor`. The script checks first and says so:

```text
$ /opt/node22/bin/node scripts/jco-async.mjs jco-out "$SHIM"
node v22.23.5: WebAssembly.Suspending is undefined, WebAssembly.promising is undefined
this Node has no JSPI, so jco async output cannot run here
```

Use the hand-written lab host to see the callback ABI one call at a time. Use jco when you want the real thing on Node 26+ or a browser that ships JSPI.

## 9. Lab: the async ABI, traced

Blue lines are the host calling into the guest (a call or a callback event). Green lines are the guest calling the host (an import or a built-in) and the code it returns. Each run uses a fresh instance.

> ▶ **Interactive: 9. Lab: the async ABI, traced** — this runs live in the browser on the [original page](https://claude.ai/artifact/PJhxz6nDwLT3FKYX6SrR3F#lab) (controls: “3 async calls at once”, “3 sync calls”, “ticks: a stream of 5”).
>
> Shaded: a task's life. Blue ticks: the host entered the guest for it. Red tick: `task.return`.

Things to notice:

- **Async:** all three tasks start, lower `sleep`, get `STARTED` and return `YIELD` within a few milliseconds. Then nothing runs in the guest until the timers fire. The frame counter keeps climbing: the page's thread is free.
- **Sync:** one call at a time, no codes, no events. My `sleep-blocking` busy-waits, so the frame counter stops for the whole run. That's the browser version of lesson 4's blocked host thread.
- **Ticks:** `task.return` hands over the stream's readable end early, yet the task's life goes on. Each `stream.write` completes at once if the page is already waiting to read, and returns `BLOCKED` otherwise.
- **Handles:** every run ends with 0 handles left. Subtasks, sets and stream ends are all dropped by the guest.

## Quiz

Eight questions.

**1.** Three calls to the async `slow-echo` (300 ms each) on one instance took about 300 ms. What let them overlap?

- (a) Wasmtime made three instances
- (b) While one task waited on the async-lowered host timer, the instance ran the other tasks
- (c) Each call ran on its own thread
- (d) The guest cached the result

<details><summary>Answer</summary>

**(b)** While one task waited on the async-lowered host timer, the instance ran the other tasks

One instance, many tasks. A task waiting on a subtask gives the instance back.

</details>

**2.** Why does `bindgen!` give async imports an `Accessor` instead of `&mut self`?

- (a) Accessor is faster
- (b) Holding &mut store data across an .await would lock out every other task on the instance
- (c) WASI requires it
- (d) So the import can trap

<details><summary>Answer</summary>

**(b)** Holding &mut store data across an .await would lock out every other task on the instance

An Accessor lets the import reach the store only in short with() calls, between awaits.

</details>

**3.** What does a callback-lifted export return when it can't make progress until a subtask finishes?

- (a) EXIT
- (b) YIELD
- (c) WAIT with a waitable-set index in the upper bits
- (d) A pointer to its stack

<details><summary>Answer</summary>

**(c)** WAIT with a waitable-set index in the upper bits

The runtime calls the callback again when something in that set has an event.

</details>

**4.** Why can callback lifting work in a browser without JSPI?

- (a) Browsers support stack switching
- (b) The export returns early and keeps its task state in linear memory, so no wasm stack has to be suspended
- (c) It runs on a web worker
- (d) It doesn't: it needs JSPI

<details><summary>Answer</summary>

**(b)** The export returns early and keeps its task state in linear memory, so no wasm stack has to be suspended

The lab is the proof: a plain JS host drives the real core module.

</details>

**5.** `ticks` returned at 0 ms and items came at 200, 400… ms. What kept producing after the return?

- (a) The host polled the guest
- (b) A task the guest started with spawn_local
- (c) A WASI timer thread
- (d) The stream buffered all five in advance

<details><summary>Answer</summary>

**(b)** A task the guest started with spawn_local

The export's own task ends with task.return; the spawned task holds the writable end and keeps writing.

</details>

**6.** When are a stream's elements copied?

- (a) Into a runtime queue on every write
- (b) When a read and a write are both pending, directly from writer to reader
- (c) Only when the stream is dropped
- (d) Never: memory is shared

<details><summary>Answer</summary>

**(b)** When a read and a write are both pending, directly from writer to reader

A write with no pending read returns BLOCKED and copies nothing until the reader arrives.

</details>

**7.** The WASI 0.3 guest is built for wasm32-wasip2. What does its import list show?

- (a) Only 0.3.0 imports
- (b) 0.3.0 imports for what it uses, plus 0.2.9 imports from Rust's std
- (c) Only 0.2.9 imports
- (d) No imports

<details><summary>Answer</summary>

**(b)** 0.3.0 imports for what it uses, plus 0.2.9 imports from Rust's std

A host with only 0.3 would refuse the mixed wasip2 build. On the pinned 1.97.1 toolchain a wasip3 std is unavailable; on current stable 1.100.1 it is available and was validated.

</details>

**8.** 10,000 concurrent calls of a 200 ms wait on one instance took 269 ms here. What's the security catch?

- (a) None
- (b) They all share the instance's memory and state, so concurrency is only safe within one tenant
- (c) They leak handles
- (d) Timers drift

<details><summary>Answer</summary>

**(b)** They all share the instance's memory and state, so concurrency is only safe within one tenant

Deep dive 2's rule still applies: one store per tenant, then as much concurrency inside it as you like.

</details>

## What I couldn't check

- jco's async output was run on Node 26.15.0 for `slow-echo` and `slow-echo-sync` only (`scripts/jco-async.mjs`). Its streams (`ticks`, `total`) and futures (`later`) were not exercised through jco, and it was not run in a browser.
- The status of WASI 0.3, Wasmtime 45 and 46, and jco comes from the Bytecode Alliance article and the WASI release page. What I checked myself is Wasmtime 51 and wit-bindgen 0.64.
- Cancellation (`subtask.cancel`, dropping a stream from the host), backpressure (`backpressure.set`), `error-context`, stackful lifts and threads weren't tried.
- Lesson 4 doesn't separate the two causes of the sync slowdown, and I didn't test mixing sync and async across the boundary.
- The "wake-up stream" explanation in lesson 8 is my reading of the trace, not something I found documented.
- Timings come from one 4-core VM; the per-call figure is rough. I ran the lab in Node with jsdom, not in a browser.

## Next: deep dive 5

**WIT API design.** Versioning, resources and ownership, how an interface can change without breaking the components built against it, and what to think about when other teams will build against yours.

Code blocks are excerpts of the source that was compiled; transcripts are pasted unedited from the runs. The lab runs the guest's core module (extracted by jco) on a small JavaScript implementation of the callback async ABI, bundled with esbuild; the core module is stored gzipped in the page and inflated before compiling.
