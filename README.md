# Rust and WebAssembly, a hands-on course

A validated, runnable course on WebAssembly from a Rust developer's point of view: from hand-built modules and linear memory, through wasm-bindgen and the component model, to embedding Wasmtime and running it in production. This branch rewrites the original interactive export against real tool output and includes the complete examples used for validation.

Each lesson below keeps the original teaching order and quiz questions, but version-sensitive claims, byte sizes, command output and quiz answers were checked against real runs. Where an interactive browser lab cannot be represented in markdown, the lesson links to a runnable replacement under `examples/`. Corrections and additions are marked in the text. See [VALIDATION.md](VALIDATION.md) for the claim-by-claim evidence table, exact versions, fixes and unverified items.

## Lessons, in order

| # | Lesson | What it covers | Live page |
|---|--------|----------------|-----------|
| 1 | [WebAssembly in Rust, from zero](01-rust-webassembly-basics.md) | What wasm is, Rust's wasm targets, a module with no helpers, the binary byte by byte, linear memory, wasm-bindgen, WASI and components | [open](https://claude.ai/artifact/4bpd9mrjeG1YHEbDke6PzQ) |
| 2 | [WebAssembly, hands on](02-webassembly-hands-on.md) | The stack machine, a module byte by byte, imports and exports, linear memory | [open](https://claude.ai/artifact/8Fsw3vsAkm1nQ2jwoBywLU) |
| 3 | [Rust and wasm, part two: crossing the boundary](03-rust-and-wasm-part-two.md) | wasm-bindgen glue traced, types, exported structs and ownership, errors versus panics, calling JS; WIT, building components, the canonical ABI | [open](https://claude.ai/artifact/Y6vjN7JdNRdWgkCtA4LzUd) |
| 4 | [Rust and wasm, part three: components that meet the world](04-rust-and-wasm-part-three.md) | Worlds with imports, imports in the ABI, `wac plug` and shared-nothing composition, a `wasi:http` handler on `wasmtime serve` | [open](https://claude.ai/artifact/QKviXryz3VgUotPeFr1pKS) |
| 5 | [Deep dive 1: Embedding Wasmtime in Rust](05-deep-dive-1-embedding-wasmtime.md) | Engine, Component, Linker, Store; `bindgen!` output; host resources and `ResourceTable`; two handle tables; traps versus WIT errors; WASI grants; calling without `bindgen!` | [open](https://claude.ai/artifact/AjffD6HDrDkkLnwsKypDrx) |
| 6 | [Deep dive 2: Multi-tenant hardening](06-deep-dive-2-multi-tenant-hardening.md) | Fuel, epochs and deadlines, `ResourceLimiter`, table and stack caps, the pooling allocator, one store per tenant | [open](https://claude.ai/artifact/TTXXWi2Q4rLCRvKpzVQwc4) |
| 7 | [Deep dive 3: Cold start and scale](07-deep-dive-3-cold-start-and-scale.md) | Where start-up time goes, precompiling, `InstancePre`, Wizer snapshots, memory images and copy-on-write, fresh versus reused instances, scaling across threads | [open](https://claude.ai/artifact/AHfTHjHPdfSS5c2poWXSgi) |
| 8 | [Deep dive 4: Async components in WASI 0.3](08-deep-dive-4-async-components-wasi-0-3.md) | Where WASI 0.3 stands, async in WIT and the guest, the host side with `Accessor`, many calls on one instance, streams and futures, a real WASI 0.3 guest, the callback ABI traced | [open](https://claude.ai/artifact/PJhxz6nDwLT3FKYX6SrR3F) |
| 9 | [Deep dive 5: WIT API design](09-deep-dive-5-wit-api-design.md) | How Wasmtime matches package versions, what breaks whatever the version says, `@since` and `@unstable`, checking a component in CI, own and borrow resources, designing for change | [open](https://claude.ai/artifact/HgtZrvYoWWLQBbdeDBbj95) |

## Reproduce

```sh
./scripts/setup.sh
./scripts/validate-examples.sh
```

`setup.sh` installs the pinned toolchain: rustc 1.97.1 (edition 2024), wasm-bindgen 0.2.130, wit-bindgen 0.64.1, wasm-tools 1.264.0, jco 1.43.0, Node 26.15.0, wac 0.12.1, wasm-opt/binaryen 134.a and Wasmtime 51.0.1. `validate-examples.sh` builds and runs every example in `examples/lesson01` through `examples/lesson09`. GitHub Actions runs both commands. A Devin repository blueprint also runs `scripts/setup.sh` so future Devin sessions start with the same toolchain.
