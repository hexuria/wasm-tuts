# Components that meet the world

> Grounded rewrite, validated on 2026-12-14 with rustc 1.97.1, wit-bindgen 0.64.1, wasip2 2.0.2+wasi-0.2.12, wasm-tools 1.264.0, wac 0.12.1, Wasmtime 51.0.1 and jco 1.43.0. The original interactive page is at https://claude.ai/artifact/QKviXryz3VgUotPeFr1pKS; the composed server is runnable in `course/01-rust-and-webassembly/04-components-that-meet-the-world/`.

*Rust and WebAssembly, part three*

Part two's components only exported functions. Real ones need things from outside: storage, other components, an HTTP server. Here a Rust counter imports its storage, gets composed with a Rust store into one component, and then sits behind a `wasi:http` handler you can send requests to, right in this page.

Generated code and addresses differ between versions. Reproduce the full composition with:

```sh
cd course/01-rust-and-webassembly/04-components-that-meet-the-world
cargo build --release -p counter --target wasm32-unknown-unknown
cargo build --release -p memstore --target wasm32-unknown-unknown
wasm-tools component new target/wasm32-unknown-unknown/release/counter.wasm -o counter.wasm
wasm-tools component new target/wasm32-unknown-unknown/release/memstore.wasm -o memstore.wasm
wac plug counter.wasm --plug memstore.wasm -o visits.wasm
cargo build --release -p web --target wasm32-wasip2
cp target/wasm32-wasip2/release/web.wasm web.wasm
wac plug web.wasm --plug visits.wasm -o site.wasm
wasmtime serve -S cli --addr 127.0.0.1:8080 site.wasm
```

Validated artifact sizes here: counter 35,255 bytes, memstore 26,489, visits 61,893, web 129,903 and site 196,508.

## Part A: a component that needs something

One WIT package, `demo:visits`, three Rust crates. The first is a visit counter that keeps no state of its own: it asks an imported `store` for every number.

## 1. A world with an import

A world lists what a component exports and what it imports. Exports are promises the component keeps; imports are promises someone else must keep before the component can even be instantiated. Here is the whole package:

```wit
package demo:visits@0.1.0;

/// Somewhere to keep numbers by name. The `app` world imports it,
/// so whoever instantiates `app` has to supply it.
interface store {
  get: func(key: string) -> option<u64>;
  set: func(key: string, value: u64);
  keys: func() -> list<string>;
}

interface counter {
  /// Count one visit to `path` and return the new total.
  hit: func(path: string) -> u64;
  /// The `n` most visited paths, highest first.
  top: func(n: u32) -> list<tuple<string, u64>>;
}

world app {
  import store;
  export counter;
}

world memstore {
  export store;
}

world web-imports {
  import counter;
}
```

For an import, `wit_bindgen::generate!` writes plain Rust functions in a module named after the interface, here `demo::visits::store::{get, set, keys}`. Calling one is an ordinary function call in Rust and a call through a core wasm import underneath. Exports stay a trait you implement, as in part two. The counter, complete:

```rust
wit_bindgen::generate!({ world: "app", path: "../wit" });

use demo::visits::store;
use exports::demo::visits::counter::Guest;

struct Counter;

/// "/Docs/" and "/docs" count as the same page.
fn normalize(path: &str) -> String {
    let p = path.trim().trim_end_matches('/').to_ascii_lowercase();
    if p.is_empty() { "/".into() } else if p.starts_with('/') { p } else { format!("/{p}") }
}

impl Guest for Counter {
    fn hit(path: String) -> u64 {
        let key = normalize(&path);
        let n = store::get(&key).unwrap_or(0) + 1; // a call out to whoever supplies `store`
        store::set(&key, n);
        n
    }

    fn top(n: u32) -> Vec<(String, u64)> {
        let mut all: Vec<(String, u64)> = store::keys()
            .into_iter()
            .map(|k| { let v = store::get(&k).unwrap_or(0); (k, v) })
            .collect();
        all.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        all.truncate(n as usize);
        all
    }
}

export!(Counter);
```

It builds as a core module and gets wrapped into a component, exactly as in part two:

```sh
cargo build --release -p counter --target wasm32-unknown-unknown
wasm-tools component new target/wasm32-unknown-unknown/release/counter.wasm -o counter.wasm
wasm-tools component wit counter.wasm
```

```text
package root:component;

world root {
  import demo:visits/store@0.1.0;
  export demo:visits/counter@0.1.0;
}
```

Try to run it on its own and the runtime refuses before any of your code runs, because nothing satisfies the import:

```sh
$ wasmtime run --invoke 'hit("x")' counter.wasm
Error: failed to run main module `counter.wasm`

Caused by:
    0: component imports instance `demo:visits/store@0.1.0`, but a matching implementation was not found in the linker
    1: instance export `get` has the wrong type
    2: function implementation is missing
```

> ▶ **Interactive: Be the host: supply store from JavaScript** — this runs live in the browser on the [original page](https://claude.ai/artifact/QKviXryz3VgUotPeFr1pKS#import) (controls: “hit(path)”, “top(5)”, “Empty the Map”).
>
> This is `counter.wasm`, transpiled by jco. The page passes it a `store` written in JavaScript, backed by a `Map`. Every call is traced: black rows are the counter's core wasm, blue rows are the page's JavaScript.
>
> Switch the store to "forgets every write" and `hit` returns the same number every time. The counter can't tell: it trusts whatever implementation it was handed, which is the point of an import.

## 2. Imports in the ABI

Part two traced the canonical ABI for exports: the host lowers arguments into the guest's memory and lifts results back out. Imports run the same rules in the other direction. The guest lowers into its own memory and calls a core import; the host lifts from that memory, runs, and lowers its results back into the guest's memory.

| WIT                                             | core wasm                              | why                                                                                                                                                                                                                                                             |
|-------------------------------------------------|----------------------------------------|-----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| `get: func(key: string) -> option<u64>`         | `(param i32 i32 i32)`                  | `option<u64>` flattens to two values (an `i32` tag and an `i64`). An import may return at most one flat value, so the guest passes a third argument: a pointer to a return area the host writes into. Tag at offset 0, payload at offset 8.                     |
| `set: func(key: string, value: u64)`            | `(param i32 i32 i64)`                  | Nothing comes back, and three flat parameters is well under the limit of 16.                                                                                                                                                                                    |
| `keys: func() -> list<string>`                  | `(param i32)`                          | The host must put a list into guest memory it doesn't own, so it calls the guest's exported `cabi_realloc`: once for the array of (pointer, length) pairs, 8 bytes and align 4 each, then once per string. The return area gets the array's pointer and length. |
| `hit: func(path: string) -> u64`                | `(param i32 i32) (result i64)`         | An export, for contrast: one flat result comes back directly.                                                                                                                                                                                                   |
| `top: func(n: u32) -> list<tuple<string, u64>>` | `(param i32) (result i32) + cabi_post` | An export returns a pointer to its own return area instead of taking one, and the host calls `cabi_post_…#top` afterwards so the guest can free what it handed out.                                                                                             |

Run `hit("/Docs/")` in the lab above and read the trace. It shows all of it:

- The host asks the counter's allocator for 6 bytes, writes `/Docs/` there and calls the core export with that pointer and length.
- The counter normalises the key into a new `String` and calls the core import `get` with its pointer, its length 5 and a return-area pointer just below 1048576. That's the shadow stack: on this target the stack occupies the first megabyte of memory and grows down, and wit-bindgen reserves an import's return area in the calling function's frame. Exports instead return pointers above 1048576, into a static return area in the data section.
- jco's glue lifts the string, calls the page's `get`, and writes the `option` into that return area. Then `set` passes the new count as an `i64`.

Now press `top(5)` after a few hits. Before the counter can sort anything, the host answers `keys()` by calling `cabi_realloc(0, 0, 4, 8·n)` for the pair array and `cabi_realloc(0, 0, 1, len)` for each key: the host allocating inside the guest, on the guest's terms.

Exact addresses depend on the toolchain and the allocator. What stays fixed is the shape: who allocates, in whose memory, and where results go.

## Part B: composing components

JavaScript was a fine host, but the store could just as well be another component. Plugging one component's export into another's import gives you a new component with fewer imports.

## 3. wac plug

The second crate exports `store` and nothing else. It keeps its map in a `thread_local`, since a component instance is single-threaded and that avoids a `static mut`:

```rust
wit_bindgen::generate!({ world: "memstore", path: "../wit" });

use exports::demo::visits::store::Guest;
use std::cell::RefCell;
use std::collections::BTreeMap;

thread_local! {
    static MAP: RefCell<BTreeMap<String, u64>> = const { RefCell::new(BTreeMap::new()) };
}

struct MemStore;

impl Guest for MemStore {
    fn get(key: String) -> Option<u64> {
        MAP.with_borrow(|m| m.get(&key).copied())
    }
    fn set(key: String, value: u64) {
        MAP.with_borrow_mut(|m| { m.insert(key, value); });
    }
    fn keys() -> Vec<String> {
        MAP.with_borrow(|m| m.keys().cloned().collect())
    }
}

export!(MemStore);
```

`wac plug` takes a socket (a component with imports) and one or more plugs (components whose exports match some of those imports), and writes out a component that instantiates both and wires them together:

```sh
wac plug counter.wasm --plug memstore.wasm -o visits.wasm
wasm-tools component wit visits.wasm
```

```text
package root:component;

world root {
  export demo:visits/counter@0.1.0;
}
```

The `store` import is gone: it is satisfied inside. Nothing was merged or relinked. `visits.wasm` is 61,893 bytes, close to the two inputs together (35,255 and 26,489) plus the wiring and metadata, because it simply contains both components and a few lines that wire them up. The top level of `wasm-tools print visits.wasm`, with the two nested components elided:

```wat
(component
  (component (;0;) …)                                   ;; memstore
  (instance (;0;) (instantiate 0))
  (alias export 0 "demo:visits/store@0.1.0" (instance (;1;)))
  (component (;1;) …)                                   ;; counter
  (instance (;2;) (instantiate 1
      (with "demo:visits/store@0.1.0" (instance 1))))
  (alias export 2 "demo:visits/counter@0.1.0" (instance (;3;)))
  (export (;4;) "demo:visits/counter@0.1.0" (instance 3))
)
```

For anything beyond "plug A into B", wac has its own small language. This file (`course/01-rust-and-webassembly/04-components-that-meet-the-world/visits.wac`) produces the same wiring (61,975 bytes here; the small difference from `wac plug` is names and metadata):

```wit
package demo:composed;

let store = new demo:memstore {};
let counter = new demo:counter { store: store.store };

export counter.counter;
```

```sh
wac compose visits.wac --dep demo:memstore=memstore.wasm --dep demo:counter=counter.wasm -o visits.wasm
```

The composed component runs anywhere a component runs, with no host code at all:

```sh
$ wasmtime run --invoke 'hit("/Docs/")' visits.wasm
1
```

That prints 1 every time, because each `wasmtime run` makes a fresh instance with an empty map. Keep that in mind for lesson 7.

## 4. Shared nothing

Composing doesn't make the two components share anything. Each keeps its own linear memory, its own allocator and its own copy of the Rust standard library. A string passed from counter to store is lifted out of counter's memory and lowered into store's, with store's own `cabi_realloc`. Neither side can read the other's memory, and neither can be handed a pointer into it.

**counter**  
Its own memory and allocator. Imports `store`; exports `counter`.

**adapter, generated**  
Lifts from one memory, lowers into the other. Built when the composed component is compiled; neither crate contains it.

**memstore**  
Its own memory and allocator. Exports `store`.

> ▶ **Interactive: Watch a string cross between two Rust components** — this runs live in the browser on the [original page](https://claude.ai/artifact/QKviXryz3VgUotPeFr1pKS#nothing) (controls: “hit(path)”, “top(5)”, “New instance”).
>
> This is `visits.wasm`, transpiled by jco. The page supplies no imports: the store is the Rust one inside. Black rows run in counter, green rows in memstore. The notes read each string out of the memory it was passed in.

Look at the addresses. In the build I traced, counter's allocator hands out 1114120 for the incoming path, and memstore's allocator hands out 1114120 too. Same number, two different memories: each Rust allocator starts from the same place in its own address space. Then memstore receives the key at an address its own allocator chose, and the value comes back through memstore's return area (1050200) into the return area counter passed to its import.

Who does the copying depends on the runtime. jco turns the composition into separate core modules plus a small generated adapter module (here `visits.core5.wasm`, 1.56 KiB), which imports one component's memory and reaches the other through helper functions that copy bytes. wasmtime compiles the same kind of adapter straight into the composed component's machine code. Either way, a call between components costs a copy of every string and list it carries. For a counter that's nothing. For megabytes of data per call, pass a resource or a stream instead of a list.

## Part C: an HTTP handler

The third crate is a request handler for `wasi:http`. It imports the counter, so it's one more plug away from a complete server.

## 5. wasi:http in one screen

A server component exports one function, from the `wasi:http/incoming-handler` interface:

```text
handle: func(request: incoming-request, response-out: response-outparam);
```

It returns nothing. The response goes out through `response-outparam.set`, which consumes the outparam, so it can be called at most once; if the handler never calls it, the host replies with an error. The world for a server is `wasi:http/proxy`: it exports the handler and imports the HTTP types, I/O streams and polling, both clocks, random, stdin, stdout and stderr, and an outgoing handler for making requests of its own.

Everything is a resource with an owner, and the rules are spelled out in the WIT:

| Resource            | What you do with it                                                                          | Rule to remember                                                                                                    |
|---------------------|----------------------------------------------------------------------------------------------|---------------------------------------------------------------------------------------------------------------------|
| `incoming-request`  | Read `method`, `path-with-query`, `authority`, `headers`; take the body once with `consume`. | Its `headers` are a child resource: drop them before the request.                                                   |
| `incoming-body`     | `stream()` gives an `input-stream` of the bytes.                                             | The stream must be dropped before the body, or consumed by `incoming-body.finish`.                                  |
| `outgoing-response` | Built from `fields`; set the status; take its `outgoing-body`.                               | Handed to `response-outparam.set`, which takes ownership.                                                           |
| `outgoing-body`     | `write()` gives an `output-stream`.                                                          | The stream must be dropped before `finish`, or `finish` traps. A body dropped without `finish` counts as corrupted. |

Setting the outparam before writing the body is allowed and normal: the host can send the status and headers while the body is still being produced.

## 6. The handler

The `wasip2` crate ships the WASI 0.2 bindings already generated, including an `export!` for the proxy world, plus `std::io::Read` and `Write` on the stream resources. wit-bindgen generates only our own import, the counter. The crate builds straight to a component, since the `wasm32-wasip2` target links with `wasm-component-ld`:

```rust
// Our own import: the visit counter, from demo:visits.
wit_bindgen::generate!({ world: "web-imports", path: "../wit" });

use std::io::Write;
use wasip2::exports::http::incoming_handler::Guest;
use wasip2::http::types::{
    Fields, IncomingRequest, Method, OutgoingBody, OutgoingResponse, ResponseOutparam,
};

struct Web;

impl Guest for Web {
    fn handle(request: IncomingRequest, out: ResponseOutparam) {
        let path = request.path_with_query().unwrap_or_else(|| "/".into());
        let (route, query) = path.split_once('?').unwrap_or((&path, ""));

        let (status, ctype, body): (u16, &str, String) = match (request.method(), route) {
            (Method::Get, "/") => (200, "text/plain", "Routes: GET /hello/{name}, POST /echo, \
                GET /visits/{page}, GET /visits, GET /headers\n".into()),

            (Method::Get, r) if r.starts_with("/hello/") => {
                let name = &r["/hello/".len()..];
                let shout = query.split('&').any(|kv| kv == "shout=1");
                let msg = format!("Hello, {name}!\n");
                (200, "text/plain", if shout { msg.to_uppercase() } else { msg })
            }

            (Method::Post, "/echo") => {
                const MAX_ECHO_BYTES: usize = 1024 * 1024;
                let incoming = request.consume().expect("body taken once");
                let mut stream = incoming.stream().expect("stream taken once");
                let mut bytes = Vec::new();
                let mut chunk = [0_u8; 8192];
                let mut too_large = false;
                loop {
                    // Fully qualified because the generated resource also has an inherent read(len).
                    let n = std::io::Read::read(&mut stream, &mut chunk).unwrap();
                    if n == 0 { break; }
                    if bytes.len() + n > MAX_ECHO_BYTES {
                        too_large = true;
                        break;
                    }
                    bytes.extend_from_slice(&chunk[..n]);
                }
                drop(stream);   // a child resource: it must go before its parent,
                drop(incoming); // or dropping the body traps
                if too_large {
                    (413, "text/plain", format!("echo body is limited to {MAX_ECHO_BYTES} bytes\n"))
                } else {
                    let text = String::from_utf8_lossy(&bytes);
                    (200, "text/plain", format!("{} bytes, reversed: {}\n",
                        bytes.len(), text.chars().rev().collect::<String>()))
                }
            }

            (Method::Get, "/visits") => {
                let lines: String = demo::visits::counter::top(5).iter()
                    .map(|(p, n)| format!("{n:>4}  {p}\n")).collect();
                (200, "text/plain", if lines.is_empty() { "no visits yet\n".into() } else { lines })
            }

            (Method::Get, r) if r.starts_with("/visits/") => {
                let page = &r["/visits".len()..];
                let n = demo::visits::counter::hit(page);
                (200, "application/json", format!("{{\"page\":\"{page}\",\"visits\":{n}}}\n"))
            }

            (Method::Get, "/headers") => {
                let list: String = request.headers().entries().iter()
                    .map(|(k, v)| format!("{k}: {}\n", String::from_utf8_lossy(v))).collect();
                (200, "text/plain", list)
            }

            (m, r) => (404, "text/plain", format!("no route for {m:?} {r}\n")),
        };

        let headers = Fields::from_list(&[
            ("content-type".into(), ctype.as_bytes().to_vec()),
            ("x-served-by".into(), b"rust-component".to_vec()),
        ]).unwrap();
        let response = OutgoingResponse::new(headers);
        response.set_status_code(status).unwrap();
        let out_body = response.body().unwrap();
        ResponseOutparam::set(out, Ok(response)); // headers can go out before the body
        {
            let mut stream = out_body.write().unwrap();
            stream.write_all(body.as_bytes()).unwrap();
            stream.flush().unwrap();
        } // the stream must be dropped before the body is finished
        OutgoingBody::finish(out_body, None).unwrap();
    }
}

wasip2::http::proxy::export!(Web);
```

```sh
cargo build --release -p web --target wasm32-wasip2
wac plug web.wasm --plug visits.wasm -o site.wasm
```

`site.wasm` is the whole server: handler, counter and store, three Rust components in one file of 196,508 bytes in this validated build (the original 160,885-byte figure did not reproduce). Its world imports only WASI and exports only the handler. Two details in the code above are there because of the resource rules: the request body's stream is dropped before the body, and the response's output stream lives in its own block so it's gone before `OutgoingBody::finish`.

## 7. Running on wasmtime serve

`wasmtime serve` is a small HTTP server that calls a component's `incoming-handler` for each request. The first try fails:

```sh
$ wasmtime serve site.wasm
Error: component imports instance `wasi:cli/environment@0.2.12`, but a matching implementation was not found in the linker
```

`serve` supplies the proxy world's imports by default, and this component also imports `wasi:cli/environment`, `wasi:cli/exit` and the five `wasi:cli/terminal-*` interfaces. The handler never calls them; they come from Rust's standard library and its runtime on `wasm32-wasip2`. `-S cli` adds them:

```sh
$ wasmtime serve -S cli site.wasm
Serving HTTP on http://0.0.0.0:8080/
```

These are real responses from that server, with the `date` header removed. curl's `-i` shows the headers:

```sh
$ curl -i localhost:8080/hello/yuri?shout=1
HTTP/1.1 200 OK
content-type: text/plain
x-served-by: rust-component
transfer-encoding: chunked

HELLO, YURI!

$ curl -X POST --data 'hello wasm' localhost:8080/echo
10 bytes, reversed: msaw olleh

$ curl localhost:8080/headers
accept: */*
user-agent: curl/7.81.0

$ curl -X DELETE localhost:8080/nope
no route for Method::Delete /nope
```

The body length isn't known up front because the handler streams it, so the response is chunked. curl's `Host` header doesn't appear in `/headers`: wasmtime doesn't pass it on as a header, and a handler reads the host from `request.authority()` instead.

**Addition — bound streaming input.** The first draft buffered all of `/echo` before reversing it. That is fine for a ten-byte demo and wrong for a network service: any client could make the instance allocate until it trapped. The validated implementation now reads in 8 KiB chunks and returns 413 after 1 MiB. Small-request output is unchanged; a 1,048,577-byte body returned `413` and `echo body is limited to 1048576 bytes` in validation.

### Every request gets a fresh instance

Now the counter:

```sh
$ curl localhost:8080/visits/docs
{"page":"/docs","visits":1}
$ curl localhost:8080/visits/docs
{"page":"/docs","visits":1}
$ curl localhost:8080/visits/about
{"page":"/about","visits":1}
```

The count never moves, and the counter isn't broken. wasmtime 51's `--max-instance-reuse-count` defaults to 1 for WASIp2 components, so every request runs in a brand-new instance whose memstore starts empty. Allow reuse and the same three requests count:

```sh
$ wasmtime serve -S cli --max-instance-reuse-count 100 site.wasm
$ curl localhost:8080/visits/docs
{"page":"/docs","visits":1}
$ curl localhost:8080/visits/docs
{"page":"/docs","visits":2}
$ curl localhost:8080/visits/docs
{"page":"/docs","visits":3}
```

Wait two seconds and the next request says 1 again: an idle instance is dropped after `--idle-instance-timeout`, 1 second by default. The help text gives different defaults for WASIp3 components (reuse up to 128 requests, 16 at once), because WASIp3 handlers can be called concurrently. The lesson holds for any host: memory inside an instance is a cache at best. State that must survive belongs behind an import the host keeps, which is exactly what the `store` interface makes room for.

## 8. Send it a request

The same `site.wasm`, transpiled by jco, running in this page. preview2-shim's browser build supplies the WASI imports and turns a browser `Request` into an `incoming-request`. No network is involved: the request goes from this page's JavaScript straight into the component.

> ▶ **Interactive: A Rust HTTP server inside this page** — this runs live in the browser on the [original page](https://claude.ai/artifact/QKviXryz3VgUotPeFr1pKS#try) (controls: “Send”).
>
> Every core import the handler makes, with nested calls into the counter (black) and memstore (green). The numbers after a resource name are handles, indexes into the component's resource table, not pointers.

Things to try:

- Send `/visits/docs` a few times, then `/visits`. Tick the box and do it again.
- Send `POST /echo` and find `consume`, `stream`, the reads, and the two drops in the order the WIT requires.
- Send `/visits/Docs/` and follow the path: the handler passes it from its memory, the counter receives it in its own, and memstore gets the normalised key in a third.

## Quiz

Seven questions. Each explains itself once you answer.

**1.** counter.wasm imports store and exports counter. memstore.wasm exports store. What does the output of wac plug counter.wasm --plug memstore.wasm import?

- (a) Nothing: it only exports counter
- (b) store, re-exported from memstore
- (c) store and counter

<details><summary>Answer</summary>

**(a)** Nothing: it only exports counter

The plug satisfies the socket's only import inside the composed component, so its world is just the counter export.

</details>

**2.** In core wasm, the import get: func(key: string) -\> option\<u64\> takes (i32, i32, i32). What is the third i32?

- (a) The length of the key in UTF-16 units
- (b) A pointer to a return area where the host writes the option
- (c) A handle to the store resource

<details><summary>Answer</summary>

**(b)** A pointer to a return area where the host writes the option

option\<u64\> flattens to two values, more than the single flat result an import may return, so the caller passes a pointer to a return area.

</details>

**3.** When a JavaScript host implements keys() -\> list\<string\> for the counter, how does the list get into the counter's memory?

- (a) The host calls the counter's exported cabi_realloc and writes into the space it returns
- (b) The host grows the counter's memory and writes past the old end
- (c) The counter passes a buffer big enough for any list

<details><summary>Answer</summary>

**(a)** The host calls the counter's exported cabi_realloc and writes into the space it returns

The guest owns its memory and its allocator. The host asks it for space, once for the pair array and once per string.

</details>

**4.** In the composed visits.wasm, counter calls store.get("/docs"). Where does memstore read the key from?

- (a) From counter's memory, at the pointer counter passed
- (b) From a copy in memstore's own memory, allocated with memstore's cabi_realloc
- (c) From a memory the two components share

<details><summary>Answer</summary>

**(b)** From a copy in memstore's own memory, allocated with memstore's cabi_realloc

Components share nothing. The adapter lifts the string out of counter's memory and lowers it into memstore's.

</details>

**5.** A handler writes its body through the output-stream from outgoing-body.write(). What has to happen before OutgoingBody::finish?

- (a) The output-stream must be dropped
- (b) response-outparam.set must not have been called yet
- (c) The stream must be flushed and then the request dropped

<details><summary>Answer</summary>

**(a)** The output-stream must be dropped

The output-stream is a child resource of the body. If it is still alive, finish traps. Setting the outparam first is fine.

</details>

**6.** With wasmtime 51 and its defaults, you serve site.wasm and request /visits/docs three times. What comes back?

- (a) visits 1, 2, 3
- (b) visits 1, 1, 1
- (c) An error, because memstore has no persistent storage

<details><summary>Answer</summary>

**(b)** visits 1, 1, 1

--max-instance-reuse-count defaults to 1 for WASIp2 components, so each request gets a fresh instance with an empty map.

</details>

**7.** Why did wasmtime serve site.wasm refuse to start until -S cli was added?

- (a) The component imports wasi:cli interfaces outside the proxy world, pulled in by Rust's standard library
- (b) serve only accepts components built for wasm32-wasip1
- (c) The handler prints to stdout, which serve forbids

<details><summary>Answer</summary>

**(a)** The component imports wasi:cli interfaces outside the proxy world, pulled in by Rust's standard library

serve supplies the proxy world's imports. This component also imports wasi:cli/environment, exit and the terminal interfaces, which -S cli adds.

</details>

## Where to go next

- **WASIp3:** native `async` functions, `stream` and `future` types in WIT, and handlers that can serve several requests at once.
- **Resources across components:** export a resource from one component and hold handles to it in another, instead of copying lists.
- **Outgoing HTTP:** the proxy world already imports `wasi:http/outgoing-handler`, so the handler can make requests of its own.

Every demo runs real output of the tools named at the top. The Rust shown is the complete source of each crate. The JavaScript generated by jco and the browser build of preview2-shim are bundled with esbuild (whitespace and syntax minified, nothing edited), and the core wasm modules jco produced are embedded as base64; identical modules are stored once. The page only wraps core imports and exports with a logging layer to draw the traces. The wasmtime and curl output was recorded from wasmtime 51.0.1 on Linux.
