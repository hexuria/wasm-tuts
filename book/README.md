# The PDF books

The course is published as PDFs generated from this repository:

| PDF | What it holds |
|---|---|
| `wasm-tuts.pdf` | the complete book: preface, both parts and all nine lessons |
| `parts/01-rust-and-webassembly.pdf` | Part 1: core wasm, boundary crossing and components |
| `parts/02-wasmtime-deep-dives.pdf` | Part 2: embedding, hardening, scale, async and WIT design |
| `lessons/<lesson>.pdf` (9 files) | one lesson, bite-size |

Every lesson chapter has the same shape:

1. **Primer** (`primer.md`): the big picture, mental model and common misconceptions.
2. **The validated lesson** (`README.md`): exact commands, real output snippets, quizzes, gotchas and version pitfalls.
3. **Answers**: quiz answers folded in the Markdown are collected at the end of the chapter with links both ways.

## Getting the PDFs

- **From CI:** the `book` job in [ci.yml](../.github/workflows/validate.yml) uploads `target/book/pdf/` as the `wasm-tuts-pdfs` artifact.
- **From a release:** pushing a tag starting with `v` runs [release.yml](../.github/workflows/release.yml), builds every PDF from that commit and attaches them to the GitHub Release.
- **Locally:** install the pinned toolchain (which includes Typst), then from the repo root:

  ```sh
  cargo xtask book                                  # all 12 PDFs into target/book/pdf/
  cargo xtask book course/01-rust-and-webassembly/02-webassembly-hands-on
  cargo xtask book --no-pdf                         # only Typst sources in target/book/typ/
  cargo xtask book --verbose                        # report loose README/file drift details
  ```

## Installing Typst

`./scripts/setup.sh` installs Typst **0.15.1** under `/opt/wasm-tuts` and links it into `/usr/local/bin`. To install it manually instead:

```sh
cargo install typst-cli --version 0.15.1 --locked
```

or download the release binary and put `typst` on `PATH`. Set `TYPST=/path/to/typst` if it is somewhere else.

## How it works

```text
book/template/book.typ       page style, title page, code and callout styles
book/front/preface.md        preface of the complete and part PDFs
book/front/using-the-pdfs.md note at the start of each lesson PDF
course/<part>/README.md      part overview
course/<part>/<lesson>/primer.md and README.md
xtask/src/book.rs            Markdown to Typst, assembly and compilation
xtask/src/sync.rs            shared Markdown/code-block comparison helpers
```

`cargo xtask book` reads Markdown with pulldown-cmark, writes one Typst file per PDF to `target/book/typ/`, then runs `typst compile` with the repository as its root. Nothing in `target/book/` is meant to be edited or committed.

The wasm course adapts the rust-tuts architecture rather than copying it blindly: lessons are documentation chapters backed by complete multi-crate example workspaces, not single Cargo exercise crates. That is why `src/exercises.rs` and `src/solutions.rs` are optional in this port and why `scripts/validate-examples.sh` remains the executable-course validator.

## Publishing a release

Pushing a tag that starts with `v` runs the release workflow. Write notes first in `book/releases/<tag>.md`; its first line is `# <release title>` and the rest becomes the release notes. The release carries:

| File | What it is |
|---|---|
| `wasm-tuts.pdf` | the complete book |
| `wasm-tuts-part-01-rust-and-webassembly.pdf`, `wasm-tuts-part-02-wasmtime-deep-dives.pdf` | one part each |
| `wasm-tuts-all-lessons.zip` | all lesson PDFs in one download |
| `<lesson>.pdf` files | one PDF per lesson |

Run `sh book/release-assets.sh` after `cargo xtask book` to inspect the same file set locally under `target/book/release/`.
