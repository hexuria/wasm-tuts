# Rust and WebAssembly

The first part builds the mental and mechanical foundation: what a WebAssembly module is, how Rust reaches `wasm32` targets, how values cross the JavaScript boundary, and how the component model turns Rust crates into composable, typed components.

Every lesson was rewritten against real command output. The runnable projects live directly in their lesson directories because each lesson contains multi-crate workspaces rather than a single exercise crate.

| # | Lesson | Examples |
|---|---|---|
| 1 | [WebAssembly in Rust, from zero](01-webassembly-in-rust-from-zero/README.md) | `course/01-rust-and-webassembly/01-webassembly-in-rust-from-zero` |
| 2 | [WebAssembly, hands on](02-webassembly-hands-on/README.md) | `course/01-rust-and-webassembly/02-webassembly-hands-on` |
| 3 | [Crossing the boundary, for real](03-crossing-the-boundary/README.md) | `course/01-rust-and-webassembly/03-crossing-the-boundary` |
| 4 | [Components that meet the world](04-components-that-meet-the-world/README.md) | `course/01-rust-and-webassembly/04-components-that-meet-the-world` |

Read the primer in each lesson first, then the lesson. Run the commands exactly as shown before changing them; `VALIDATION.md` records the measured outputs and the claims that did not survive contact with the tools.
