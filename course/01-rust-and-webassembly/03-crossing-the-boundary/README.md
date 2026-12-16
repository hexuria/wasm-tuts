# Crossing the boundary, for real

> Grounded rewrite, validated on 2026-12-14 with rustc 1.97.1, wasm-bindgen 0.2.130, wit-bindgen 0.64.1, wasm-tools 1.264.0, Wasmtime 51.0.1 and jco 1.43.0. The original interactive page is at https://claude.ai/artifact/Y6vjN7JdNRdWgkCtA4LzUd; CLI equivalents live in `course/01-rust-and-webassembly/03-crossing-the-boundary/`.

*Rust and WebAssembly, part two*

Part one built modules by hand. Here every demo calls real Rust compiled by the toolchain: a wasm-bindgen module and a component built from WIT, both running in your browser right now. You can watch each call cross the boundary as plain numbers.

Generated code differs between versions. Reproduce the two halves with:

```sh
cd course/01-rust-and-webassembly/03-crossing-the-boundary
(cd part2 && cargo build --target wasm32-unknown-unknown --release)
wasm-bindgen --target web --out-dir part2/pkg part2/target/wasm32-unknown-unknown/release/part2.wasm
node scripts/validate-bindgen.mjs
(cd shapes && cargo build --target wasm32-wasip2 --release)
(cd shapes && cargo build --target wasm32-unknown-unknown --release)
wasm-tools component new shapes/target/wasm32-unknown-unknown/release/shapes.wasm -o shapes/shapes.component.wasm
wasmtime run --invoke 'area(circle(2.0))' shapes/shapes.component.wasm
```

## Part A: wasm-bindgen, opened up

One crate, `part2`, compiled for `wasm32-unknown-unknown` and run through `wasm-bindgen --target no-modules`. The page wraps the module's exports in a thin logging layer, so you see every call the generated glue makes.

## 1. What the glue actually does

Part one said wasm-bindgen writes the pointer-and-length bookkeeping for you. Here is that bookkeeping, live. The Rust side is one line:

```rust
#[wasm_bindgen]
pub fn greet(name: &str) -> String {
    format!("Hello, {name}!")
}
```

> ▶ **Interactive: Trace a call to greet()** — this runs live in the browser on the [original page](https://claude.ai/artifact/Y6vjN7JdNRdWgkCtA4LzUd#glue) (controls: “Call greet()”).
>
> Now try a name with ñ or an emoji. ASCII takes a fast path; anything else makes the glue grow the buffer to three bytes per UTF-16 unit, encode with `encodeInto`, then shrink it with a second `__wbindgen_realloc`.

The core export behind it is `(func (param i32 i32) (result i32 i32))`: two numbers in, two out. Returning both the pointer and the length directly uses wasm's multi-value returns; JS receives them as a two-element array. This is the generated function, unedited:

```js
function greet(name) {
    let deferred2_0;
    let deferred2_1;
    try {
        const ptr0 = passStringToWasm0(name, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.greet(ptr0, len0);
        deferred2_0 = ret[0];
        deferred2_1 = ret[1];
        return getStringFromWasm0(ret[0], ret[1]);
    } finally {
        wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
    }
}
```

Ownership goes like this: JS allocates in Rust's heap and Rust takes ownership of the input buffer, so Rust frees it. The returned `String` is handed to JS, which copies it out and gives the buffer back with `__wbindgen_free`. Every string crossing costs an allocation and a copy each way.

## 2. Types across the boundary

Each Rust type has a fixed lowering to core values. These rows are read from this build's generated glue and `wasm-tools print`, not from the docs.

| Rust type                      | Core wasm           | What the glue does                                                                               |
|--------------------------------|---------------------|--------------------------------------------------------------------------------------------------|
| `i32`, `u32`, `f64`            | `i32`, `i32`, `f64` | Bit patterns pass through the core call. There is no range check; generated output glue often applies `>>> 0` to a returned `u32`. |
| `bool`                         | `i32`               | Returns `ret !== 0`.                                                                             |
| `Option<u32>`                  | `f64`               | `None` is the sentinel `Number.MAX_SAFE_INTEGER`; JS sees `undefined`.                           |
| `&str`, `String` in            | `i32 i32`           | UTF-8 copy into a malloc'd buffer, as in lesson 1.                                               |
| `String`, `Vec<u32>` out       | result `i32 i32`    | Copied out (a `Vec<u32>` becomes a new `Uint32Array`), then freed.                               |
| `&[f64]`                       | `i32 i32`           | Copied in from a `Float64Array` or plain array.                                                  |
| `JsValue`, `&js_sys::Function` | `externref`         | The JS object itself crosses as a reference; Rust can hold it but never sees its bytes.          |
| `Result<T, JsError>`           | result `T i32 i32`  | Value, an externref-table slot for the error, and an is-error flag. The glue throws on the flag. |
| `#[wasm_bindgen] struct`       | `i32`               | A pointer into Rust's heap, held in a JS class. Lesson 3.                                        |

> ▶ **Interactive: Call them and see what crossed** — this runs live in the browser on the [original page](https://claude.ai/artifact/Y6vjN7JdNRdWgkCtA4LzUd#types) (controls: “Call”).

The `-4` case is worth remembering: `half(-4)` returns 2147483646. The original text said the input was converted with `-4 >>> 0`; that is not what this generated `half` glue does. It calls `wasm.half(n)` directly, and the JavaScript WebAssembly numeric conversion wraps `-4` to the `i32` bit pattern for 4294967292. Rust receives `u32::MAX - 3`, halves it, and the generated return statement `return ret >>> 0` presents the bits as an unsigned number. The `option<u32>` path does explicitly write `(n) >>> 0`. TypeScript's `number` won't catch either case; validate at the edge if it matters.

## 3. Exported structs and who owns them

A `#[wasm_bindgen]` struct lives in Rust's heap. JS gets a class whose only state is `__wbg_ptr`, the address of a box holding your struct.

```rust
#[wasm_bindgen]
pub struct Counter { count: u32, label: String }

#[wasm_bindgen]
impl Counter {
    #[wasm_bindgen(constructor)]
    pub fn new(label: String) -> Counter { /* … */ }
    pub fn bump(&mut self) -> u32 { /* … */ }
    #[wasm_bindgen(getter)]
    pub fn count(&self) -> u32 { self.count }
    pub fn finish(self) -> String { /* … */ }
}
```

The receiver decides what happens to the JS object:

| Rust                 | JS effect                                                                                                                   |
|----------------------|-----------------------------------------------------------------------------------------------------------------------------|
| `&self`, `&mut self` | Borrow. Pointer passed, object stays alive.                                                                                 |
| `self`               | Move. The glue zeroes `__wbg_ptr` before the call, so the JS object is now empty.                                           |
| `free()`             | Drop the Rust value now. Also wired to `Symbol.dispose` where the engine has it, so `using c = new Counter(…)` works there. |
| Forgotten            | A `FinalizationRegistry` frees it eventually, at the garbage collector's pace.                                              |

> ▶ **Interactive: Own a Counter** — this runs live in the browser on the [original page](https://claude.ai/artifact/Y6vjN7JdNRdWgkCtA4LzUd#structs) (controls: “new Counter("clicks")”, “c.bump()”, “c.count”, “c.finish()”, “c.free()”).

Call `bump()` after `finish()` or `free()` and the glue passes pointer 0; the Rust shim refuses it with "null pointer passed to rust". That is a runtime check, not the borrow checker, so this kind of mistake shows up only when the code runs.

## 4. Errors versus panics

Return `Result<T, JsError>` and the error becomes a thrown JS `Error` with your message. The instance stays healthy.

```rust
#[wasm_bindgen]
pub fn parse_port(s: &str) -> Result<u16, JsError> {
    let n: u32 = s.trim().parse()
        .map_err(|e| JsError::new(&format!("not a number: {e}")))?;
    u16::try_from(n)
        .map_err(|_| JsError::new("port must be 0..=65535"))
}
```

A panic is different. On `wasm32-unknown-unknown` panics abort: the module executes `unreachable`, JS gets `RuntimeError: unreachable`, and nothing unwinds.

```rust
#[wasm_bindgen]
pub fn get_item(items: Vec<u32>, i: usize) -> u32 {
    items[i] // out of bounds panics
}

#[wasm_bindgen]
pub fn install_panic_hook() {
    console_error_panic_hook::set_once();
}
```

> ▶ **Interactive: Break it on purpose** — this runs live in the browser on the [original page](https://claude.ai/artifact/Y6vjN7JdNRdWgkCtA4LzUd#errors) (controls: “Call”, “install_panic_hook()”, “New instance”).
>
> This lab has its own instance, so it can't disturb the other demos. Instance: fresh
>
> console.error, as captured by the page:

Two things to notice. With the hook, the message reaches `console.error`, but the JS exception is still a bare `RuntimeError: unreachable`. And after a panic, the instance still answers calls, but Rust never cleaned up: std still records a panic in progress. Try installing the hook after panicking: `std::panic::set_hook` refuses to run on a panicking thread, so it traps too. The same goes for any `RefCell` or lock that was held at the moment of the panic. Treat a panic as fatal and create a new instance.

## 5. Calling JavaScript from Rust

Three tools cover nearly everything: `extern "C"` blocks for your own imports, `js-sys` for built-ins like `Function` and `Promise`, and `web-sys` for browser APIs. `web-sys` is one huge crate with every API behind a Cargo feature, so you enable only what you touch.

```toml
[dependencies]
wasm-bindgen = "0.2"
wasm-bindgen-futures = "0.4"
js-sys = "0.3"
web-sys = { version = "0.3", features = [
    "Window", "Document", "Element",
    "HtmlElement", "Node",
] }
```

```rust
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = Date, js_name = now)]
    fn date_now() -> f64;
}

#[wasm_bindgen]
pub fn call_n(f: &js_sys::Function, n: u32) -> Result<u32, JsValue> {
    let mut acc = 0;
    for i in 0..n {
        let r = f.call1(&JsValue::NULL, &JsValue::from(i))?;
        acc += r.as_f64().unwrap_or(0.0) as u32;
    }
    Ok(acc)
}
```

```rust
#[wasm_bindgen]
pub fn add_badge(parent_id: &str, text: &str) -> Result<(), JsValue> {
    let doc = web_sys::window().ok_or("no window")?.document().ok_or("no document")?;
    let parent = doc.get_element_by_id(parent_id).ok_or("no such element")?;
    let el = doc.create_element("span")?;
    el.set_class_name("badge");
    el.set_text_content(Some(text));
    parent.append_child(&el)?;
    Ok(())
}

#[wasm_bindgen]
pub async fn wait_then_double(ms: i32, n: u32) -> Result<u32, JsValue> {
    let p = js_sys::Promise::new(&mut |resolve, _reject| {
        let w = web_sys::window().unwrap();
        w.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms).unwrap();
    });
    wasm_bindgen_futures::JsFuture::from(p).await?;
    Ok(n * 2)
}
```

> ▶ **Interactive: Let Rust call back** — this runs live in the browser on the [original page](https://claude.ai/artifact/Y6vjN7JdNRdWgkCtA4LzUd#js) (controls: “Call”, “rust_now()”).

A JS exception thrown inside the callback comes back to Rust as `Err(JsValue)` from `call1`, and `?` sends it back out, so JS catches its own error object. An `async fn` export returns a real `Promise`: the core export's result type is `externref`, and the future runs on the browser's microtask queue.

## Part B: components in practice

A second crate, `shapes`, implements a WIT interface with wit-bindgen. It was made a component with `wasm-tools component new` and transpiled with jco so your browser can run it.

## 6. Describe the interface in WIT

A component's boundary is declared up front. This file is the contract both sides generate code from:

```wit
// wit/shapes.wit
package demo:shapes@0.1.0;

interface geometry {
  record point {
    x: f64,
    y: f64,
  }

  variant shape {
    circle(f64),
    rect(tuple<f64, f64>),
    polygon(list<point>),
  }

  area: func(s: shape) -> f64;
  parse-shape: func(text: string) -> result<shape, string>;

  resource tally {
    constructor(label: string);
    add: func(s: shape) -> f64;
    report: func() -> string;
  }
}

world shapes {
  export geometry;
}
```

| WIT                     | Rust (wit-bindgen)      | JS (jco)                            |
|-------------------------|-------------------------|-------------------------------------|
| `record point`          | `struct Point`          | `{x, y}`                            |
| `variant shape`         | `enum Shape`            | `{tag: 'rect', val: [3, 4]}`        |
| `tuple<f64, f64>`       | `(f64, f64)`            | array                               |
| `list<point>`           | `Vec<Point>`            | array                               |
| `result<shape, string>` | `Result<Shape, String>` | returns, or throws `ComponentError` |
| `resource tally`        | `trait GuestTally`      | `class Tally`                       |
| `parse-shape`           | `parse_shape`           | `parseShape`                        |

A **world** lists what a component imports and exports; an **interface** groups types and functions. Names are kebab-case in WIT, and each language's generator converts them.

```rust
wit_bindgen::generate!({ world: "shapes", path: "wit" });

use exports::demo::shapes::geometry::{Guest, GuestTally, Point, Shape};
use std::cell::Cell;

struct Component;

impl Guest for Component {
    type Tally = Tally;

    fn area(s: Shape) -> f64 {
        match s {
            Shape::Circle(r) => std::f64::consts::PI * r * r,
            Shape::Rect((w, h)) => w * h,
            Shape::Polygon(pts) => shoelace(&pts),
        }
    }

    fn parse_shape(text: String) -> Result<Shape, String> { /* "rect 3 4" -> Shape::Rect((3.0, 4.0)) */ }
}

pub struct Tally { label: String, total: Cell<f64>, count: Cell<u32> }

impl GuestTally for Tally {
    fn new(label: String) -> Self { /* … */ }
    fn add(&self, s: Shape) -> f64 { /* … */ }   // note: &self, so state needs Cell
    fn report(&self) -> String { /* … */ }
}

export!(Component);
```

Every resource method receives a `borrow<tally>`, so wit-bindgen gives you `&self`, never `&mut self`. Mutable state goes in `Cell` or `RefCell`.

## 7. Build, inspect, run

There are two routes from that crate to a component, and they give different imports.

### Route 1: wasm32-wasip2

```sh
cargo build --target wasm32-wasip2 --release
```

The output is already a component (rustc links with `wasm-component-ld`). Because `std` on this target is built on WASI 0.2, it imports `wasi:cli/*`, `wasi:io/*` and `wasi:clocks` even though `area` never prints. Fine for Wasmtime, which provides them all. This validated build: 109,721 bytes (the lesson's original 96,731-byte figure did not reproduce with these exact tool versions).

**Addition — why your byte count may differ by a few bytes.** A second validation run on another machine built the same source with the same pinned tools and got 109,713 bytes, 8 bytes fewer. The difference is a path: the wasip2 build embeds panic locations from dependencies, and `strings shapes.wasm` shows one under the Cargo home, here `/root/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/wit-bindgen-0.64.1/src/resource.rs`. A longer `$CARGO_HOME` path gives a bigger file, rounded by data-segment alignment: rebuilding here with `RUSTFLAGS="--remap-path-prefix=$HOME/.cargo=/home/ubuntu/.cargo"` gave exactly 109,721 bytes, a 50-character prefix gave 109,753, and the 6-character `/cargo` still gave 109,713. If you compare sizes across machines or in CI, remap the prefix to one fixed value with `--remap-path-prefix`. The `wasm32-unknown-unknown` core module (76,220 bytes) and its component (78,646 bytes) matched exactly on both machines.

### Route 2: core module plus wasm-tools

```sh
cargo build --target wasm32-unknown-unknown --release
wasm-tools component new \
  target/wasm32-unknown-unknown/release/shapes.wasm \
  -o shapes.component.wasm
```

wit-bindgen embeds the WIT in a custom section; `component new` reads it and wraps the core module. No WASI imports at all, which is what the browser demo below needs. This validated core build is 76,220 bytes and the wrapped component is 78,646 bytes (the lesson's original 70,202-byte figure did not reproduce here).

### Ask a component what it is

```wit
$ wasm-tools component wit shapes.component.wasm
package root:component;

world root {
  export demo:shapes/geometry@0.1.0;
}
…
```

Run the same command on the wasip2 build and you get fourteen `import wasi:…@0.2.9` lines above that export.

### Run it on a host

Wasmtime can call an export directly. `--invoke` takes the call written in WAVE, a text syntax for component values. Output from Wasmtime 51, on either build:

```sh
$ wasmtime run --invoke 'area(circle(2.0))' shapes.component.wasm
12.566370614359172
$ wasmtime run --invoke 'area(rect((3.0, 4.0)))' shapes.component.wasm
12
$ wasmtime run --invoke 'parse-shape("rect 3 4")' shapes.component.wasm
ok(rect((3, 4)))
$ wasmtime run --invoke 'parse-shape("hexagon 1")' shapes.component.wasm
err("can\'t read a shape from \"hexagon 1\"")
```

### Run it in the browser

```sh
npx jco transpile shapes.component.wasm -o out --name shapes \
  --instantiation async --minify --no-typescript
```

Browsers don't run components yet, so jco splits one into core modules plus JS that does the lifting and lowering. This page passes those core modules in through `instantiate(getCoreModule, imports, instantiateCore)`, which is also how it gets to watch the calls in the next lesson.

## 8. The canonical ABI, watched live

Underneath, a component is still core wasm with numeric parameters. The **canonical ABI** says how every WIT type flattens into those numbers. Here are the core signatures from this build:

| WIT function                                         | Core export                            |
|------------------------------------------------------|----------------------------------------|
| `area(s: shape) -> f64`                              | `(param i32 i64 i64) (result f64)`     |
| `parse-shape(text: string) -> result<shape, string>` | `(param i32 i32) (result i32)`         |
| `[constructor]tally(label: string)`                  | `(param i32 i32) (result i32)`         |
| `[method]tally.add(self, s: shape) -> f64`           | `(param i32 i32 i64 i64) (result f64)` |
| `cabi_realloc(old_ptr, old_size, align, new_size)`   | `(param i32 i32 i32 i32) (result i32)` |

Why `i32 i64 i64` for a `shape`? A variant flattens to its discriminant plus enough slots for its largest case, and each slot takes the type that can hold every case's value there. Slot 1 holds an `f64` (circle, rect) or an `i32` pointer (polygon), which don't match, so it becomes `i64` and the float travels as its raw bits.

| Case                    | disc | slot 1    | slot 2    |
|-------------------------|------|-----------|-----------|
| `circle(f64)`           | 0    | bits of r | 0         |
| `rect(tuple<f64, f64>)` | 1    | bits of w | bits of h |
| `polygon(list<point>)`  | 2    | pointer   | length    |

> ▶ **Interactive: Call the component** — this runs live in the browser on the [original page](https://claude.ai/artifact/Y6vjN7JdNRdWgkCtA4LzUd#abi) (controls: “area()”, “parseShape(text)”, “new Tally("kitchen")”, “tally.add(shape)”, “tally.report()”, “dispose”).
>
> rect takes width and height

Four things to look for in the trace:

- **Strings and lists** go through `cabi_realloc`: the host asks the guest to allocate, then copies in. A polygon of three points asks for 48 bytes with alignment 8, three 16-byte records.
- **Large results** come back by pointer. More than one flat result won't fit, so `parse-shape` returns an address in guest memory where the result is laid out, and the host reads it.
- **Cleanup** is `cabi_post_…`: after reading that result, the host calls it so the guest can free the memory behind it.
- **Resources**: the constructor returns a handle (1), and the host keeps that. When you call a method, this component receives its own representation instead, here the address of the Rust `Tally`. Disposing calls the destructor with that same address.

Compare this with lesson 1. wasm-bindgen and the canonical ABI solve the same problem with the same tools: allocate in the guest, copy, pass pointer and length, free afterwards. The difference is that the canonical ABI is a spec any language can implement on either side, while wasm-bindgen's ABI is private between its macro and its CLI.

## Quick check

Pick an answer to see whether it's right. Explanations are folded under each question.

**1.** With wasm-bindgen 0.2.130, what core signature does `greet(name: &str) -> String` export?

- (a) `(param externref) (result externref)`
- (b) `(param i32 i32) (result i32 i32)`
- (c) `(param i32 i32 i32)`, writing the result through a pointer

<details><summary>Answer</summary>

**(b)** `(param i32 i32) (result i32 i32)`

The string goes in as a pointer and length into linear memory, and the returned `String` comes back as a pointer and length using multi-value results. Strings are copied as bytes, not passed as JS references.

</details>

**2.** You call `c.bump()` after `c.finish()`, where `finish` takes `self`. What happens?

- (a) It works on a stale copy of the counter.
- (b) The wasm instance traps with `unreachable`.
- (c) The glue passes pointer 0 and the Rust shim throws "null pointer passed to rust".

<details><summary>Answer</summary>

**(c)** The glue passes pointer 0 and the Rust shim throws "null pointer passed to rust".

A by-value `self` moves the Rust value out. The glue zeroes `__wbg_ptr` first, so later calls carry 0, which the generated shim checks for.

</details>

**3.** A Rust function panicked in a `wasm32-unknown-unknown` module. What should the JS side do?

- (a) Drop the instance and create a new one.
- (b) Catch the RuntimeError and keep calling; Rust unwound cleanly.
- (c) Install the panic hook, then retry the call.

<details><summary>Answer</summary>

**(a)** Drop the instance and create a new one.

Panics abort without unwinding, so locks, `RefCell` borrows and std's own panic state are left as they were. Even `set_hook` traps afterwards, as lesson 4 shows.

</details>

**4.** JS passes `-4` to a Rust `u32` parameter through wasm-bindgen. What does Rust receive?

- (a) A thrown TypeError before the call.
- (b) 4294967292
- (c) 0

<details><summary>Answer</summary>

**(b)** 4294967292

There is no range check. In the validated glue, `half` passes `n` directly into the wasm call; the JavaScript WebAssembly numeric conversion itself wraps the bit pattern of -4 to 4294967292. The generated `>>> 0` is on the returned u32, not the input.

</details>

**5.** Why does `area(s: shape)` lower to `(param i32 i64 i64)`?

- (a) Every component parameter is widened to 64 bits.
- (b) The two i64s are a pointer and length to the shape in memory.
- (c) A discriminant, then slots shared by all cases; f64 and i32 payloads in the same slot join to i64.

<details><summary>Answer</summary>

**(c)** A discriminant, then slots shared by all cases; f64 and i32 payloads in the same slot join to i64.

Variants flatten to a discriminant plus the joined slots of their cases. Circle and rect put f64s where polygon puts an i32 pointer and length, and the type that can carry both is i64. Floats travel as raw bits.

</details>

**6.** You need a component with no WASI imports, for a host that provides none. Which build?

- (a) `wasm32-unknown-unknown` with wit-bindgen, then `wasm-tools component new`
- (b) `cargo build --target wasm32-wasip2`
- (c) `wasm32-wasip1`, then `wasm-bindgen`

<details><summary>Answer</summary>

**(a)** `wasm32-unknown-unknown` with wit-bindgen, then `wasm-tools component new`

On `wasm32-wasip2`, std itself is built on WASI 0.2, so the component imports `wasi:cli` and friends even if your code never prints.

</details>

**7.** `parse-shape` returns `result<shape, string>` as a single `i32`. What is it?

- (a) 0 for ok, 1 for error
- (b) The address of a return area in guest memory, freed later by `cabi_post_…`
- (c) A resource handle

<details><summary>Answer</summary>

**(b)** The address of a return area in guest memory, freed later by `cabi_post_…`

Only one flat result is allowed, so anything bigger is written to memory and its address returned. The host reads the result, then calls the post-return function so the guest can free what it allocated.

</details>

### Where to go next

Rebuild both crates yourself and diff your `wasm-tools print` output against the tables here. Then try a world with an `import`, so the host has to supply a function, or plug two components together with `wac`. A natural part three is HTTP handlers on `wasi:http`, where these components become servers.

Everything that runs on this page is the real build output, embedded in the page: a 74 KB wasm-bindgen module and a 67 KB component core. The only edits to generated code are a one-line logging hook in the wasm-bindgen loader and removing jco's two export keywords so its output runs as a plain script.
