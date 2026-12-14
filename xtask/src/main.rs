//! Repository tasks. Currently `cargo xtask book` builds the PDF books.

mod book;
mod sync;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .map(|p| if p.is_absolute() { p } else { root().join(p) })
        .unwrap_or_else(|| root().join("target"))
}

/// All lesson directories: course/<part>/<lesson>/README.md, sorted.
fn lessons() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let course = root().join("course");
    let mut parts: Vec<_> = fs::read_dir(&course)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    parts.sort();
    for part in parts {
        let mut ls: Vec<_> = fs::read_dir(&part)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.join("README.md").exists())
            .collect();
        ls.sort();
        out.extend(ls);
    }
    out
}

/// The stable slug used for PDF file names.
fn package_name(dir: &Path) -> String {
    dir.file_name().unwrap().to_string_lossy().to_string()
}

fn usage() {
    eprintln!("usage: cargo xtask book [--no-pdf] [--verbose] [lesson-dir ...]");
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("book") => book::run(&root(), &lessons(), &args[1..].to_vec()),
        _ => {
            usage();
            ExitCode::FAILURE
        }
    }
}
