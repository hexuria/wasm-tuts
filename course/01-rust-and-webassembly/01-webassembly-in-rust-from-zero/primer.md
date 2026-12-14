# Primer: WebAssembly in Rust, from zero

WebAssembly is not a smaller JavaScript, and it is not a container format. It is a small, typed binary instruction format whose execution engine is deliberately simple: a stack machine, typed locals, explicit linear memory, and imports/exports that cross the host boundary. Once that model is clear, the rest of the toolchain becomes much easier to reason about.

## The mental model

A module is a closed unit of code and state layout. It has no objects, no DOM, no files, and no ambient host powers. It can call only the functions its host gave it as imports, and it can expose only the functions and memory it exports. A Rust function compiled to wasm is still Rust code, but after compilation the host sees only numeric parameters and results. Strings, slices and structures become integers: pointers, lengths and discriminants in linear memory.

This is why the first lesson builds a module without wasm-bindgen. The tooling normally hides the boundary, but the boundary does not disappear. Seeing the bytes, the memory and the JavaScript `WebAssembly` API once makes the later generated glue legible instead of magical.

## Three different targets, three different contracts

Rust has several wasm targets because “WebAssembly” names the instruction format, not the environment:

- `wasm32-unknown-unknown` means no operating-system contract. Rust can compute and use memory, but printing, files, clocks and environment variables have nowhere to go unless you provide them.
- `wasm32-wasip2` means the WASI 0.2 component-model contract. The resulting component can import standard WASI interfaces such as clocks, streams and standard output.
- JavaScript hosts usually need generated glue because JavaScript numbers, strings and objects do not automatically match wasm's numeric boundary.

The target chooses the contract before you write a line of application code. Many confusing wasm errors are really contract mismatches: the module expects an import the host does not provide, or the host expects a component while the build produced a core module.

## What the exercises assume

You do not need to memorize the binary format. You do need to be comfortable with these ideas:

1. wasm functions operate on a typed stack;
2. linear memory is one byte-addressed array;
3. every host capability crosses an explicit import;
4. Rust source types are richer than the boundary types;
5. byte sizes and import lists are observable facts, not implementation trivia.

## Common misconceptions

- **“Wasm is sandboxed, so it is safe by default.”** It is isolated from host memory, but it can still burn CPU, allocate memory, or misuse any powerful capability you deliberately import.
- **“A wasm file is a component.”** Core modules and components are related but different. Components add typed interfaces and composition; core modules use numeric imports and exports.
- **“wasm-bindgen changes how Rust compiles.”** It mostly generates boundary glue and metadata around the same compiled code.
