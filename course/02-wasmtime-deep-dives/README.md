# Wasmtime deep dives

The second part embeds and operates WebAssembly components from Rust. It moves from the basic `Engine`/`Store` object model to tenant isolation, cold-start performance, component-model async, and WIT interface design.

The runnable hosts and guests live directly in their lesson directories. These are multi-crate Wasmtime workspaces, so the course keeps them as complete example workspaces rather than forcing them into one exercise crate per lesson.

| # | Lesson | Examples |
|---|---|---|
| 1 | [Embedding Wasmtime in Rust](01-embedding-wasmtime/README.md) | `course/02-wasmtime-deep-dives/01-embedding-wasmtime` |
| 2 | [Multi-tenant hardening](02-multi-tenant-hardening/README.md) | `course/02-wasmtime-deep-dives/02-multi-tenant-hardening` |
| 3 | [Cold start and scale](03-cold-start-and-scale/README.md) | `course/02-wasmtime-deep-dives/03-cold-start-and-scale` |
| 4 | [Async components in WASI 0.3](04-async-components-wasi-0-3/README.md) | `course/02-wasmtime-deep-dives/04-async-components-wasi-0-3` |
| 5 | [WIT API design](05-wit-api-design/README.md) | `course/02-wasmtime-deep-dives/05-wit-api-design` |

The timing numbers are hardware-specific. The stable lessons are the object lifetimes, trap boundaries, isolation properties, linking rules and version behavior, all of which are exercised by `scripts/validate-examples.sh`.
