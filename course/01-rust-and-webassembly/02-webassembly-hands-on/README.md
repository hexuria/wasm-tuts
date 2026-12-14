# WebAssembly, hands on

> Grounded rewrite, validated on 2026-12-14 with Node 26.15.0 and wasm-tools 1.264.0. The original interactive page is at https://claude.ai/artifact/8Fsw3vsAkm1nQ2jwoBywLU; the same modules and failure cases are runnable in `course/01-rust-and-webassembly/02-webassembly-hands-on/`.

*Interactive lesson*

Five small labs, each one running real WebAssembly. No Rust toolchain is needed for this lesson. The first module is assembled byte by byte; the import and memory labs are written in WAT, so assemble them with the already-installed `wasm-tools` before running the Node driver.

**CLI replacement for the browser labs:**

```sh
cd course/01-rust-and-webassembly/02-webassembly-hands-on
wasm-tools parse wat/square.wat -o wat/square.wasm
wasm-tools parse wat/memory.wat -o wat/memory.wasm
node scripts/validate.mjs
```

Real output from Node 26.15.0:

```text
hand_add_bytes=41
hand_add(2,3)=5
hand_add(2147483647,1)=-2147483648
corrupt_magic=CompileError: WebAssembly.instantiate(): expected magic word 00 61 73 6d, found 00 62 73 6d @+0
square(9)=81 host_log=81
missing_import=TypeError: WebAssembly.instantiate(): Import #0 "env": module is not an object or function
memory_initial=Hello, wasm!
after_poke=Jello, wasm!
js_write_addr16=33 memory_bytes=65536
```

1.  [The mental model](#1-the-mental-model)
2.  [Lab 1: the stack machine](#2-lab-1-the-stack-machine)
3.  [Lab 2: a module, byte by byte](#3-lab-2-a-module-byte-by-byte)
4.  [Lab 3: imports and exports](#4-lab-3-imports-and-exports)
5.  [Lab 4: linear memory](#5-lab-4-linear-memory)
6.  [Quick check](#6-quick-check) and [where to go next](#7-where-to-go-next)

## 1. The mental model

WebAssembly (wasm) is a portable instruction format, not a language. Rust, C, Go and others compile *to* it, and a host (a browser, Node, Wasmtime, Spin) runs it in a sandbox.

**Module**  
A compiled, stateless unit: types, functions, imports, exports. Think of it as a class.

**Instance**  
A module plus its own memory and globals, created by the host. Think of it as an object.

**Stack machine**  
Instructions push and pop values on an operand stack. No registers.

**Linear memory**  
One flat, growable byte array. Pointers are just integer offsets into it.

**Imports**  
The only way out. A module can do nothing the host does not hand it.

**Four value types**  
The core spec numbers are `i32`, `i64`, `f32`, `f64`. Strings and structs are built on memory.

You will see two notations. The **binary format** (`.wasm`) is what ships. The **text format** (WAT, `.wat`) is the same thing written with S-expressions for people:

```wat
(module
  (func (export "add") (param i32 i32) (result i32)
    local.get 0
    local.get 1
    i32.add))
```

## 2. Lab 1: the stack machine

Every instruction takes its inputs off the top of the stack and pushes its result back. Pick a program and press Step.

> ▶ **Interactive: 2. Lab 1: the stack machine** — this runs live in the browser on the [original page](https://claude.ai/artifact/8Fsw3vsAkm1nQ2jwoBywLU#stack).

> ▶ **Interactive** — on the [original page](https://claude.ai/artifact/8Fsw3vsAkm1nQ2jwoBywLU#stack) this is a live control: “Step”, “Reset”.

Try **10 − 7** and watch the order: `i32.sub` pops 7 first, then 10, and computes `10 − 7`. The validator checks before running that every path leaves exactly the right types on the stack, which is why wasm can be compiled fast and safely.

## 3. Lab 2: a module, byte by byte

This is the entire `add` module from section 1: 41 bytes. Each section starts with an id byte and a length, so an engine can skip what it does not need.

|                                  |                                                                                                          |
|----------------------------------|----------------------------------------------------------------------------------------------------------|
| 00 61 73 6d                      | Magic number: `\0asm`                                                                                    |
| 01 00 00 00                      | Version 1                                                                                                |
| 01 07 01 60 02 7f 7f 01 7f       | **Type section** (id 1, 7 bytes): one signature, `60` = func, 2 params of `7f` (i32), 1 result i32       |
| 03 02 01 00                      | **Function section** (id 3): one function, using type 0                                                  |
| 07 07 01 03 61 64 64 00 00       | **Export section** (id 7): one export named `add` (3 bytes), kind `00` = function, index 0               |
| 0a 09 01 07 00 20 00 20 01 6a 0b | **Code section** (id 10): one body of 7 bytes, no locals, `local.get 0`, `local.get 1`, `i32.add`, `end` |

Notice the split: signatures live in one place, function bodies in another, names in a third. Your browser can start compiling the code section while the rest is still downloading.

### Run it

> ▶ **Interactive** — on the [original page](https://claude.ai/artifact/8Fsw3vsAkm1nQ2jwoBywLU#bytes) this is a live control: “Instantiate and call”.

### Break it

Wasm is validated before anything runs. Corrupt one byte and see what the engine says.

> ▶ **Interactive** — on the [original page](https://claude.ai/artifact/8Fsw3vsAkm1nQ2jwoBywLU#bytes) this is a live control: “Change the magic number”, “Make add return nothing”.

Also try `add(2147483647, 1)`. i32 arithmetic wraps around instead of failing, exactly like `wrapping_add` in Rust.

## 4. Lab 3: imports and exports

A wasm module cannot print, read files or open sockets on its own. It declares what it needs as imports, and the host decides what to plug in.

```wat
(module
  (import "env" "log" (func $log (param i32)))
  (func (export "square") (param i32) (result i32)
    (local i32)
    local.get 0
    local.get 0
    i32.mul
    local.tee 1     ;; keep a copy in local 1
    call $log       ;; hand it to the host
    local.get 1))
```

In JavaScript, the host supplies `env.log` when instantiating:

```text
WebAssembly.instantiate(bytes, {
  env: { log: (n) => console.log("wasm says", n) }
})
```

> ▶ **Interactive** — on the [original page](https://claude.ai/artifact/8Fsw3vsAkm1nQ2jwoBywLU#imports) this is a live control: “Call”, “Instantiate without env.log”.

Imports are a capability system. The same module run on a server only gets the functions that host chooses to give it. WASI is a standard set of these imports for files, clocks, sockets and so on.

## 5. Lab 4: linear memory

This module exports one 64 KiB page of memory, preloads `"Hello, wasm!"` at address 0 with a data segment, and exports `poke(addr, byte)`, which runs `i32.store8`.

```wat
(module
  (memory (export "mem") 1)
  (data (i32.const 0) "Hello, wasm!")
  (func (export "poke") (param i32 i32)
    local.get 0
    local.get 1
    i32.store8))
```

First 32 bytes of memory (address shown under each byte)

### Write from inside wasm

> ▶ **Interactive** — on the [original page](https://claude.ai/artifact/8Fsw3vsAkm1nQ2jwoBywLU#memory) this is a live control: “Call poke”.

### Write from JavaScript

The memory is a plain `ArrayBuffer`, shared with the host. JS can write it directly, and wasm sees the change.

> ▶ **Interactive** — on the [original page](https://claude.ai/artifact/8Fsw3vsAkm1nQ2jwoBywLU#memory) this is a live control: “Write at address 16”.

This is how strings cross the boundary: one side writes bytes, then passes a pointer and a length as two i32s. Tools like `wasm-bindgen` and the component model generate that glue for you.

## 6. Quick check

**Q:** After `i32.const 8`, `i32.const 2`, `i32.div_s`, what is on the stack?

<details><summary>Answer</summary>

4\. The second value pushed (2) is the divisor, popped first, so it computes 8 ÷ 2.

</details>

**Q:** Why can a module not read a file by itself?

<details><summary>Answer</summary>

It has no instructions for I/O. Everything outside its memory must come in as an import, so the host is always in control.

</details>

**Q:** A Rust function takes `&str`. What crosses the wasm boundary at the core level?

<details><summary>Answer</summary>

Two i32 values: a pointer into linear memory and a byte length. The bytes themselves sit in memory.

</details>

**Q:** Module or instance: which one owns the memory?

<details><summary>Answer</summary>

The instance. One compiled module can be instantiated many times, each with its own separate memory.

</details>

**Q:** What happens if the bytes are malformed?

<details><summary>Answer</summary>

Compilation fails with a CompileError before any code runs. You saw this in Lab 2.

</details>

## 7. Where to go next

- **Write WAT yourself.** `wat2wasm` from WABT or the `wat` crate turns text into the bytes you saw here; `wasm-tools print` goes the other way.
- **Look at what Rust emits.** Build a tiny `#[no_mangle] pub extern "C" fn` for `wasm32-unknown-unknown` and run `wasm-tools print` on it. You will find these same sections, plus a memory and a stack pointer global.
- **WASI.** The `wasm32-wasip1` and `wasm32-wasip2` targets give a module standard imports for files, clocks and networking, run by hosts like Wasmtime.
- **The component model.** Components wrap core modules and describe their imports and exports in WIT with real types (strings, records, results), so the pointer-and-length glue from Lab 4 is generated for you.
