# WebAssembly in Rust, from zero

> Grounded rewrite, validated on 2026-12-14 with the pinned toolchain in `scripts/setup.sh` (Ubuntu 22.04 x86_64, rustc 1.97.1, wasm-bindgen 0.2.130, Wasmtime 51.0.1). The original interactive page is at https://claude.ai/artifact/4bpd9mrjeG1YHEbDke6PzQ; every lab below has a runnable CLI or Node equivalent under `course/01-rust-and-webassembly/01-webassembly-in-rust-from-zero/`.

*A hands-on primer*

Seven short lessons. Each one has code you can copy and run.

**Reproduce the real outputs:**

```sh
cd course/01-rust-and-webassembly/01-webassembly-in-rust-from-zero
cargo build --manifest-path add/Cargo.toml --target wasm32-unknown-unknown --release
cargo build --manifest-path memory/Cargo.toml --target wasm32-unknown-unknown --release
node scripts/validate.mjs
cargo build --manifest-path bindgen/Cargo.toml --target wasm32-unknown-unknown --release
wasm-bindgen --target web --out-dir bindgen/pkg bindgen/target/wasm32-unknown-unknown/release/hello_bindgen.wasm
node scripts/validate-bindgen.mjs
cargo build --manifest-path wasi/Cargo.toml --target wasm32-wasip2 --release
wasmtime run wasi/target/wasm32-wasip2/release/hello.wasm Yuri
```

The validation run here printed `add.wasm bytes=356`, `add(2147483647,1)=-2147483648`, `memory.wasm bytes=23099`, `count_vowels(WebAssembly)=3`, `generated_bytes=25317`, and `hello, Yuri from a component`.

## 1. What WebAssembly actually is

WebAssembly (wasm) is a portable binary instruction format for a **stack machine**. A host (a browser, Node, Wasmtime, Wasmer) loads a module, checks it, compiles it to native code, and runs it in a sandbox.

Four ideas carry most of the weight:

| Idea                    | What it means for you                                                                                                               |
|-------------------------|-------------------------------------------------------------------------------------------------------------------------------------|
| **Few value types**     | Core wasm only knows `i32`, `i64`, `f32`, `f64` (plus `v128` for SIMD and reference types). No strings, no structs at the boundary. |
| **Linear memory**       | One growable array of bytes. Your Rust heap, stack and statics live inside it. Pointers are just `i32` offsets into it on `wasm32`. |
| **Imports and exports** | A module can only touch the outside world through functions the host hands it. Everything else is sealed off.                       |
| **Validation**          | The host type-checks the whole module before running it, so a bad module fails to load instead of crashing mid-run.                 |

The mental model: Rust compiles your code down to a sandboxed little computer with one RAM stick and a list of buttons the host is allowed to press.

## 2. Rust's wasm targets

You pick a target triple, and that decides what the host is expected to provide.

| Target                   | Host gives you                                                             | Use it for                                           |
|--------------------------|----------------------------------------------------------------------------|------------------------------------------------------|
| `wasm32-unknown-unknown` | Nothing. No files, clock or stdout unless you import them.                 | Browser code, usually with wasm-bindgen.             |
| `wasm32-wasip1`          | WASI preview 1: files, env, clocks, stdout, as plain core-wasm imports.    | CLI-style programs on Wasmtime, Wasmer, Node's WASI. |
| `wasm32-wasip2`          | WASI 0.2 interfaces, and the output is a **component**, not a bare module. | Component-model runtimes and servers.                |

Install one with rustup:

```sh
rustup target add wasm32-unknown-unknown
rustup target add wasm32-wasip2
```

*The old name wasm32-wasi was renamed to wasm32-wasip1 .*

## 3. Your first module, no helpers

Start with the bare minimum so you can see what the tools later automate.

### Cargo.toml

```toml
[package]
name = "hello_wasm"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]   # produce a .wasm, not an rlib

[profile.release]
opt-level = "s"           # smaller binaries
lto = true
```

### src/lib.rs

```rust
#[unsafe(no_mangle)]                 // keep the symbol name "add"
pub extern "C" fn add(a: i32, b: i32) -> i32 {
    a + b
}
```

On edition 2021 you write `#[no_mangle]` instead. Edition 2024 requires the `unsafe(...)` wrapper because exporting a symbol by name can clash with other symbols.

### Build and load

```sh
cargo build --target wasm32-unknown-unknown --release
# output: target/wasm32-unknown-unknown/release/hello_wasm.wasm
```

```js
// index.js, served over http (not file://)
const { instance } = await WebAssembly.instantiateStreaming(
  fetch("hello_wasm.wasm")
);
console.log(instance.exports.add(2, 3)); // 5
```

> ▶ **Interactive: Try it: a real wasm add running here** — this runs live in the browser on the [original page](https://claude.ai/artifact/4bpd9mrjeG1YHEbDke6PzQ#first) (controls: “Call add()”).
>
> This page builds the module from raw bytes (shown in lesson 4) and calls its export.
>
> Try 2147483647 + 1. Wasm `i32.add` wraps around, while Rust's debug build would panic on overflow.

## 4. Inside the binary

The hand-assembled `add` module below is 41 bytes. Do not confuse it with the Rust release build: `course/01-rust-and-webassembly/01-webassembly-in-rust-from-zero/add/target/wasm32-unknown-unknown/release/hello_wasm.wasm` is 356 bytes because it also carries a memory, a stack-pointer global and Rust's metadata. Tap any byte of the 41-byte minimal encoding to see which section it belongs to and what it means.

```text
00 61 73 6d 01 00 00 00 01 07 01 60 02 7f 7f 01 7f 03 02 01 00 07 07 01 03 61 64 64 00 00 0a 09 01 07 00 20 00 20 01 6a 0b
```

**Header:** `00 61 73 6d` is "\0asm", then version 1.

| Section      | Bytes                     | Meaning                                                 |
|--------------|---------------------------|---------------------------------------------------------|
| Header       | `00 61 73 6d 01 00 00 00` | Magic "\0asm" and version 1.                            |
| Type (1)     | `60 02 7f 7f 01 7f`       | One function type: `(i32, i32) -> i32`. `7f` means i32. |
| Function (3) | `01 00`                   | One function, using type 0.                             |
| Export (7)   | `03 61 64 64 00 00`       | Export the name "add" as function 0.                    |
| Code (10)    | `20 00 20 01 6a 0b`       | `local.get 0`, `local.get 1`, `i32.add`, `end`.         |

The same thing in the text format (WAT), which tools like `wasm-tools print` or `wasm2wat` show you:

```wat
(module
  (func (export "add") (param i32 i32) (result i32)
    local.get 0
    local.get 1
    i32.add))
```

Notice there are no registers. Instructions push and pop an implicit stack: two `local.get`s push the arguments, `i32.add` pops both and pushes the sum, and whatever is left is the return value.

## 5. Linear memory: passing anything bigger than a number

Since the boundary only speaks numbers, a string crosses as a **pointer and a length** into linear memory. Rust exports the memory automatically as `memory`.

```rust
use std::alloc::{alloc, Layout};

#[unsafe(no_mangle)]
pub extern "C" fn alloc_bytes(len: usize) -> *mut u8 {
    unsafe { alloc(Layout::array::<u8>(len).unwrap()) }
}

/// Count the vowels in a UTF-8 string the host wrote into memory.
#[unsafe(no_mangle)]
pub extern "C" fn count_vowels(ptr: *const u8, len: usize) -> u32 {
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    let s = std::str::from_utf8(bytes).unwrap_or("");
    s.chars().filter(|c| "aeiouAEIOU".contains(*c)).count() as u32
}
```

```js
const { memory, alloc_bytes, count_vowels } = instance.exports;
const input = new TextEncoder().encode("WebAssembly");
const ptr = alloc_bytes(input.length);
new Uint8Array(memory.buffer, ptr, input.length).set(input);
console.log(count_vowels(ptr, input.length)); // 3 — validated; "WebAssembly" has three vowels
```

> ▶ **Interactive: Try it: watch a string land in memory** — this runs live in the browser on the [original page](https://claude.ai/artifact/4bpd9mrjeG1YHEbDke6PzQ#memory) (controls: “Write to memory”).
>
> The first 32 bytes of a fresh 64 KiB page. In Rust you would hand the module `(ptr, len)`.

**Q:** Why not just return a String?

<details><summary>Answer</summary>

A `String` is a pointer, capacity and length that only mean something inside your module's memory. The host can't use that layout, and someone has to free it. That bookkeeping (allocate, copy, decode, free) is exactly what wasm-bindgen generates for you in the next lesson.

</details>

**Q:** How big is memory?

<details><summary>Answer</summary>

Memory grows in 64 KiB pages. `wasm32` addresses up to 4 GiB. Rust's allocator calls `memory.grow` when it needs more. Growing can replace `memory.buffer` in JS, so re-create typed-array views after any call that might allocate.

</details>

## 6. wasm-bindgen: let the tools write the glue

For the browser, wasm-bindgen generates the JS and Rust glue so you can pass strings, structs, closures and JS objects directly.

```toml
[lib]
crate-type = ["cdylib"]

[dependencies]
wasm-bindgen = "0.2"
```

```rust
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    fn alert(s: &str);          // import a JS function
}

#[wasm_bindgen]
pub fn greet(name: &str) -> String {
    format!("Hello, {name}!")   // strings just work
}

#[wasm_bindgen]
pub fn shout(name: &str) {
    alert(&greet(name).to_uppercase());
}
```

Build, then generate the bindings. The CLI version has to match the crate version in your `Cargo.lock`.

```sh
cargo build --target wasm32-unknown-unknown --release
wasm-bindgen --target web --out-dir pkg \
  target/wasm32-unknown-unknown/release/hello_bindgen.wasm
```

```html
<script type="module">
  import init, { greet } from "./pkg/hello_bindgen.js";
  await init();
  console.log(greet("Yuri"));
</script>
```

Related crates you will meet quickly: `js-sys` (JS built-ins), `web-sys` (DOM and Web APIs, each behind a Cargo feature), and `wasm-bindgen-futures` (turn a JS Promise into a Rust Future). Frameworks like Leptos and Yew sit on top of these.

## 7. Outside the browser: WASI and components

WASI is a standard set of host interfaces (files, clocks, sockets, HTTP and more) so the same `.wasm` runs on any compliant runtime. With the `wasm32-wasip2` target, ordinary `std` code works:

```rust
// src/main.rs
fn main() {
    let name = std::env::args().nth(1).unwrap_or("world".into());
    println!("hello, {name} from a component");
}
```

```sh
cargo build --target wasm32-wasip2 --release
wasmtime run target/wasm32-wasip2/release/hello.wasm Yuri
# hello, Yuri from a component
```

### Modules versus components

|                | Core module                | Component                                              |
|----------------|----------------------------|--------------------------------------------------------|
| Boundary types | Numbers only               | Strings, lists, records, variants, resources           |
| Interface      | Ad hoc imports and exports | Described in WIT files                                 |
| Memory         | Shared with the host       | Each component keeps its own; values are copied across |
| Glue           | wasm-bindgen (browser)     | wit-bindgen (any language)                             |

```wit
// greeter.wit
package demo:greeter;

world greeter {
  export greet: func(name: string) -> string;
}
```

`wit-bindgen` turns that file into a Rust trait you implement, and a host written in any language can call `greet` with a real string. This is how server-side Rust, including Leptos SSR, can run as a portable component.

## Quick check

Pick an answer to see whether it's right. Each question also has the explanation folded underneath.

**1.** Which crate type produces a loadable .wasm from a library?

- (a) `rlib`
- (b) `cdylib`
- (c) `proc-macro`

<details><summary>Answer</summary>

**(b)** `cdylib`

`cdylib` makes a standalone dynamic library with a C-style export table, which for wasm is the module itself.

</details>

**2.** How does a `&str` cross a core-wasm boundary?

- (a) As a native string type
- (b) As JSON
- (c) As a pointer and length into linear memory

<details><summary>Answer</summary>

**(c)** As a pointer and length into linear memory

Core wasm only has numeric types, so the bytes live in memory and two `i32`s describe where.

</details>

**3.** You want `std::fs` to work on Wasmtime with component interfaces. Which target?

- (a) `wasm32-wasip2`
- (b) `wasm32-unknown-unknown`
- (c) `wasm64-unknown-unknown`

<details><summary>Answer</summary>

**(a)** `wasm32-wasip2`

`wasm32-unknown-unknown` has no OS, so file calls fail. `wasm32-wasip2` maps `std` onto WASI 0.2 and emits a component.

</details>

**4.** What does `6a` mean in the code section of the add module?

- (a) `local.get`
- (b) `i32.add`
- (c) `end`

<details><summary>Answer</summary>

**(b)** `i32.add`

`20` is `local.get`, `6a` is `i32.add`, and `0b` is `end`.

</details>

### Where to go next

Build the vowel counter from lesson 5 yourself, then rewrite it with wasm-bindgen and compare the generated JS. After that, write a small WIT world and implement it on `wasm32-wasip2`.
