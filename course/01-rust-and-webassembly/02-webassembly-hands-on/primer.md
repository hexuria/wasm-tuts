# Primer: WebAssembly, hands on

This lesson is deliberately small and mechanical. Before adding Rust, wasm-bindgen, WASI or components, it makes the engine itself visible: bytes become a module, validation accepts or rejects it, instantiation resolves imports, and execution uses a stack.

## Why start below Rust

Rust developers usually meet WebAssembly through a build command. That is useful, but it hides the exact thing the host runtime consumes. A wasm module is not source code and not an object file in the usual sense. It is a validated binary whose sections declare types, functions, memory, exports and code. When validation fails, the runtime is not criticizing your Rust; it is rejecting malformed or type-incorrect wasm.

The hands-on labs therefore use byte arrays and small WAT modules. WAT is the text form of WebAssembly. It is not another runtime or a different abstraction: `wasm-tools parse` turns it into the same binary format the engine consumes.

## The stack machine

Most wasm instructions do not name registers. They push values onto an implicit operand stack or consume values from it. `i32.const 2` pushes one integer, `i32.const 3` pushes another, and `i32.add` consumes both and pushes their sum. Validation tracks the type of every stack slot, so malformed arithmetic is rejected before execution.

The type system is intentionally small: `i32`, `i64`, `f32`, `f64`, vector types and reference types. Everything richer in Rust—strings, structs, slices, enums—is compiled into those primitive values plus memory layout conventions.

## Imports are exact, not approximate

An import has a module name, a field name and a type. At instantiation the host must supply a matching object. If `env.log` is declared as a function and `env` is missing, instantiation fails before any user code runs. That is why host capability bugs often appear as link errors rather than runtime exceptions inside the guest.

## Linear memory is bytes, not objects

A memory is contiguous byte storage measured in 64 KiB pages. A guest can read and write its own memory; a host can too when the memory is exported. There is no automatic string encoding, object graph or pointer validation beyond bounds checks. If JavaScript writes `J` over the first byte of `Hello`, the guest memory really changes to `Jello`.

## Common misconceptions

- **“Validation is optional.”** Real engines validate before instantiation or execution.
- **“Overflow is an error.”** `i32` arithmetic wraps modulo \(2^{32}\) unless an instruction explicitly traps.
- **“Memory import/export is a detail.”** It is often the central ABI between guest and host.
