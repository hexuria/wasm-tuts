# Preface

This book is the [wasm-tuts](https://github.com/hexuria/wasm-tuts) course in print form. It teaches WebAssembly from a Rust developer's point of view: first the core execution model, then wasm-bindgen and components, then the operational details of embedding and running Wasmtime.

## How the book is built

The book is generated from the course repository by one command, `cargo xtask book`. Nothing in it is typeset separately:

- Each chapter is one lesson under `course/`. It starts with a **primer**: the big picture, mental model and misconceptions to avoid. The validated lesson follows: exact commands, measured output, quizzes and gotchas.
- Runnable evidence lives in complete workspaces under `course/01-rust-and-webassembly/01-webassembly-in-rust-from-zero` through `course/02-wasmtime-deep-dives/05-wit-api-design`. `scripts/validate-examples.sh` builds and runs those examples with the pinned toolchain.
- Quiz answers folded into the Markdown are collected at the end of each chapter, with links in both directions.
- Version-sensitive claims are recorded in `VALIDATION.md`, including exact tool versions, measurements, corrections and items that could not be verified.

Unlike rust-tuts, these lessons are not single Cargo exercise crates. Several lessons contain multiple guests, hosts, WIT packages and generated artifacts, so the course keeps each validated workspace intact instead of forcing it into a one-crate exercise shape.

## How to use it

Install the pinned toolchain and prove the examples before trusting any timing or output:

```sh
git clone https://github.com/hexuria/wasm-tuts
cd wasm-tuts
./scripts/setup.sh
./scripts/validate-examples.sh
```

Then read each lesson's primer first, followed by the lesson itself. Commands in the text are meant to be run from the repository root or from the example directory shown in the command block. Timings are hardware-specific; trap behavior, import lists, resource lifetimes, byte layouts and linking rules are the stable content.

## Conventions

- `code` in running text is Rust, WAT, WIT or a shell command.
- Blocks with no highlighting are command output, diagrams or terminal sessions.
- Links point inside this book when the target is in it, and to the repository on GitHub otherwise.
