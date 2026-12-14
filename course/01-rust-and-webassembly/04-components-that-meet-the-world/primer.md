# Primer: Components that meet the world

A core wasm module can compute, but real systems need typed interfaces, composition and host capabilities. The component model supplies those pieces without giving every component the same ambient powers.

## From core modules to components

A component still contains core wasm, but it describes imports and exports in WIT-level types. Instead of “export a function taking four integers,” a component can export `hit(page: string) -> u32`. Instead of sharing memory layouts by convention, components pass typed values across an ABI defined by the component model.

This is what makes composition practical. A counter component can import a small key-value store interface. A memstore component can export that interface. `wac` connects them by matching types and versions, producing one composed component whose external surface is smaller than the sum of its parts.

## Shared-nothing composition

Components do not share linear memory just because they are linked together. Each instance has its own memory and resource table. Values crossing between them are copied or represented as handles according to the canonical ABI. That costs something, but it buys a strong boundary: one component cannot accidentally scribble over another component's state.

This model is especially important for HTTP. A `wasi:http/incoming-handler` component receives a request resource and must produce a response through resource types whose ownership rules are explicit. The rules are not bureaucratic decoration. Dropping a child stream after its parent body, or finishing a body while its output stream is still alive, produces real runtime errors.

## Host capabilities are grants

`wasmtime serve` does not give a component the whole operating system. It provides the proxy world by default, and additional WASI families must be enabled. A Rust `wasm32-wasip2` binary may import parts of `wasi:cli` merely because of standard-library runtime behavior even if application code never uses them. The practical consequence is simple: look at the component's actual imports with `wasm-tools component wit` instead of guessing from source.

## Instances are not durable state

A server host may instantiate your component per request, reuse it a bounded number of times, or drop it after an idle timeout. In-instance memory is therefore a cache, not a database. State that must survive belongs outside the guest or behind a deliberate host service.

## Common misconceptions

- **“Composition merges memories.”** It connects typed interfaces; instances remain separate.
- **“If it compiles, the host can serve it.”** The host must also satisfy every import.
- **“A resource is just a pointer.”** It is a typed handle with ownership and drop rules.
