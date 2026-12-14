# Primer: Embedding Wasmtime in Rust

Using `wasmtime run` is outsourcing the host to the Wasmtime CLI. Embedding Wasmtime means your Rust program becomes the host: it decides what to compile, which imports exist, how much state each instance may touch, what a trap means, and when an instance must be destroyed.

## The object ownership story

The central types answer different questions:

- `Engine` owns compilation configuration and compiled-code machinery. It is expensive to create incorrectly but cheap to share behind an `Arc`.
- `Component` is the compiled form of one component binary for that engine.
- `Linker<T>` is the catalog of host imports available under exact WIT names.
- `Store<T>` owns instances, memories, tables and your host state `T`. It is the unit of isolation and cleanup.
- `Instance` is the live guest inside one store.

Most embedding mistakes are ownership mistakes: sharing a store across tenants, dropping the wrong object first, or treating a component as though it were a running instance.

## Resources are typed capabilities

A WIT resource is not just an integer index. Inside the guest it is a handle meaningful only in that instance's table. On the host side, Wasmtime translates it into an entry in your `ResourceTable`. That separation is the point: a guest cannot forge another guest's resource merely by guessing a number.

This also means a host must think about lifecycle. If a guest leaks a handle, the host table entry stays alive. If a guest traps while holding resources, destructors may not run in the usual way. Resource accounting is part of API design, not an implementation detail.

## Traps are boundary failures, not API errors

A `result` in WIT is for expected failure: missing keys, quota exceeded, malformed input the guest can handle. A trap means execution cannot safely continue in that instance. Afterward Wasmtime refuses to re-enter the instance because its memory may be in an inconsistent state.

A good host therefore has two policies at once: recoverable domain errors travel through WIT results, while traps cause the store and everything inside it to be dropped.

## Common misconceptions

- **“The linker executes code.”** It only resolves imports; instantiation and calls happen through stores and instances.
- **“A host resource is automatically visible.”** It must be inserted into the host table and passed through the WIT call.
- **“Dynamic `Val` calls are the normal path.”** They are for generic tools and unknown worlds; typed generated bindings are safer when the world is known.
