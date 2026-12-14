# Primer: Async components in WASI 0.3

Synchronous component calls have a simple rule: the instance is busy until the call returns. Component-model async changes that rule. A WIT function can suspend while waiting, allowing many logical calls to make progress on one instance without one host thread per call.

## Async is an ABI feature, not only a language feature

Rust `async` and component-model async are related but not interchangeable. The WIT interface must say a function is asynchronous, the guest bindings must lower or lift it using the component-model callback ABI, and the host must drive those callbacks correctly. Merely writing `async fn` in Rust does not create an async component interface.

The same caution applies to JavaScript. `jco` can transpile asynchronous component output, but running it may require JavaScript runtime capabilities such as JSPI. Toolchain support is therefore a matrix: specification, host, guest target, bindings generator and JavaScript engine all have to line up.

## Concurrency inside one instance is deliberate

A component instance has mutable memory and resource tables. Letting many calls overlap inside it is not the same as unrestricted multithreaded access. The component model coordinates suspension and re-entry through its ABI. This is why `wasi:http` WASI 0.3 handlers can be invoked concurrently while older synchronous instances cannot.

Do not treat this as a free scalability switch. Shared guest state still needs correct synchronization or ownership design. Async can reduce thread and instance overhead, but it does not remove data races or logical contention.

## Streams and futures are first-class boundary values

WASI 0.3 exposes streaming and future values in WIT. This moves long-lived data transfer and asynchronous completion into the type system instead of encoding them awkwardly as repeated synchronous calls. The ownership rules still matter: a stream is a resource-like boundary object whose lifetime and backpressure behavior must be respected.

## Version sensitivity is the lesson

WASI 0.3 is real and ratified, but “supported” means different things in different tools. Wasmtime may run it by default, Rust target availability may depend on compiler version, and JavaScript execution may lag transpilation. Official documentation and actual command output are more reliable than version-number intuition.

## Common misconceptions

- **“Async removes the need for isolation.”** Concurrent calls still share one instance's state.
- **“If the spec is ratified every runtime is ready.”** Specification, host runtime, guest target and JS host support move independently.
- **“A stream is just a list.”** It has lifecycle, backpressure and asynchronous completion semantics.
