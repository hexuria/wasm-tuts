# Rust and WebAssembly, a hands-on course

A validated, runnable course on WebAssembly from a Rust developer's point of view: from hand-built modules and linear memory, through wasm-bindgen and the component model, to embedding Wasmtime and running it in production.

The course follows the lesson structure used by [rust-tuts](https://github.com/hexuria/rust-tuts): every lesson has a `primer.md` for the mental model and a `README.md` for the validated lesson. The runnable evidence is colocated with each lesson in complete multi-crate workspaces, rather than being forced into single exercise crates.

Every version-sensitive claim, byte size, command output and quiz answer was checked against real runs. See [VALIDATION.md](VALIDATION.md) for the claim-by-claim evidence table, exact versions, fixes and unverified items.

## Quick start

```sh
# Install the pinned Rust, Node, WASI and component-model toolchain.
./scripts/setup.sh

# Build and run every validated example.
./scripts/validate-examples.sh

# Build every PDF (lesson PDFs, two part PDFs and the complete book).
cargo xtask book
```

## How a lesson works

```text
course/<part>/<lesson>/
├── primer.md       read first: the big picture and mental model
├── README.md       the validated lesson: commands, outputs, quizzes and gotchas
├── Cargo.toml      present in lessons backed by one Rust workspace
├── <guests/hosts>  runnable guest, host, WIT, WAT and validation projects
└── scripts/        Node/browser-equivalent checks where a lesson has them
```

The runnable projects live directly in each lesson directory. Some early lessons are collections of small crates; later lessons have a Cargo workspace at the lesson root. Read the primer first, then the lesson, and run the commands as you go. Quiz answers are folded in the Markdown and collected at the end of each PDF chapter.

## Learning path

### [Part 1: Rust and WebAssembly](course/01-rust-and-webassembly/README.md)

| # | Lesson | Examples |
|---|---|---|
| 1 | [WebAssembly in Rust, from zero](course/01-rust-and-webassembly/01-webassembly-in-rust-from-zero/README.md) | `course/01-rust-and-webassembly/01-webassembly-in-rust-from-zero` |
| 2 | [WebAssembly, hands on](course/01-rust-and-webassembly/02-webassembly-hands-on/README.md) | `course/01-rust-and-webassembly/02-webassembly-hands-on` |
| 3 | [Crossing the boundary, for real](course/01-rust-and-webassembly/03-crossing-the-boundary/README.md) | `course/01-rust-and-webassembly/03-crossing-the-boundary` |
| 4 | [Components that meet the world](course/01-rust-and-webassembly/04-components-that-meet-the-world/README.md) | `course/01-rust-and-webassembly/04-components-that-meet-the-world` |

### [Part 2: Wasmtime deep dives](course/02-wasmtime-deep-dives/README.md)

| # | Lesson | Examples |
|---|---|---|
| 1 | [Embedding Wasmtime in Rust](course/02-wasmtime-deep-dives/01-embedding-wasmtime/README.md) | `course/02-wasmtime-deep-dives/01-embedding-wasmtime` |
| 2 | [Multi-tenant hardening](course/02-wasmtime-deep-dives/02-multi-tenant-hardening/README.md) | `course/02-wasmtime-deep-dives/02-multi-tenant-hardening` |
| 3 | [Cold start and scale](course/02-wasmtime-deep-dives/03-cold-start-and-scale/README.md) | `course/02-wasmtime-deep-dives/03-cold-start-and-scale` |
| 4 | [Async components in WASI 0.3](course/02-wasmtime-deep-dives/04-async-components-wasi-0-3/README.md) | `course/02-wasmtime-deep-dives/04-async-components-wasi-0-3` |
| 5 | [WIT API design](course/02-wasmtime-deep-dives/05-wit-api-design/README.md) | `course/02-wasmtime-deep-dives/05-wit-api-design` |

## PDF books

The course is typeset with Typst, using the same PDF architecture as rust-tuts:

```sh
cargo xtask book                                         # all PDFs into target/book/pdf/
cargo xtask book course/02-wasmtime-deep-dives/03-cold-start-and-scale   # one lesson
cargo xtask book --no-pdf                                # only generated Typst sources
```

CI uploads the PDFs as the `wasm-tuts-pdfs` artifact. Tag releases starting with `v` build and attach them to GitHub Releases; see [book/README.md](book/README.md).

## Commands

| What | Command |
|---|---|
| Install the pinned wasm toolchain | `./scripts/setup.sh` |
| Build and run every example | `./scripts/validate-examples.sh` |
| Build all PDF books | `cargo xtask book` |
| Build one lesson PDF | `cargo xtask book course/<part>/<lesson>` |
| Generate Typst without compiling PDFs | `cargo xtask book --no-pdf` |

`setup.sh` installs rustc 1.97.1, wasm-bindgen 0.2.130, wit-bindgen 0.64.1, wasm-tools 1.264.0, jco 1.43.0, Node 26.15.0, wac 0.12.1, wasm-opt/binaryen 134.a, Wasmtime 51.0.1 and Typst 0.15.1. GitHub Actions runs the validation script and builds the PDFs. A Devin repository blueprint also runs `scripts/setup.sh` so future sessions start with the same toolchain.
