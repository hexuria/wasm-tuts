#![allow(dead_code)]
//! Text-to-code sync: does a Markdown code block match the file that backs it?
//!
//! A block is backed by the file its `▶` line names:
//! - `▶ Run: `cargo run -p <pkg> --example <name>`` names `examples/<name>.rs`,
//! - a `▶ ...` line with a link `(snippets/<name>.rs)` names that snippet.
//!
//! The block matches when it equals the file after dropping the checker's lines
//! (a first line starting with `// Lesson` or `// Primer`, `// expect...` headers
//! and the comment lines of an `// expect-stdout:` block), or, when the file is a
//! single `fn main() { ... }`, the dedented body of `main`.
//!
//! Primers (`primer.md`) must match exactly: `cargo xtask check` fails otherwise.
//! Lesson READMEs sometimes show a block abridged on purpose, so for them a
//! mismatch is only reported by `cargo xtask book`.

use std::fs;
use std::path::{Path, PathBuf};

/// A fenced code block with the file named by the `▶` line after it, if any.
pub struct Block {
    pub lang: String,
    pub lines: Vec<String>,
    /// 1-based line number of the opening fence.
    pub line: usize,
    pub backing: Option<PathBuf>,
}

/// Fenced code blocks of a Markdown file, in order, with their backing files
/// resolved relative to `dir`.
pub fn blocks(md: &str, dir: &Path) -> Vec<Block> {
    let lines: Vec<&str> = md.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim_start();
        if let Some(info) = t.strip_prefix("```") {
            let indent = lines[i].len() - t.len();
            let start = i;
            let lang = info
                .trim()
                .split([',', ' '])
                .next()
                .unwrap_or("")
                .to_string();
            let mut body = Vec::new();
            i += 1;
            while i < lines.len() && lines[i].trim() != "```" {
                let l = lines[i];
                body.push(
                    l.get(indent.min(l.len() - l.trim_start().len())..)
                        .unwrap_or(l)
                        .trim_end()
                        .to_string(),
                );
                i += 1;
            }
            i += 1; // closing fence
            let mut j = i;
            while j < lines.len() && lines[j].trim().is_empty() {
                j += 1;
            }
            let backing = lines.get(j).and_then(|l| backing_of(l.trim(), dir));
            out.push(Block {
                lang,
                lines: body,
                line: start + 1,
                backing,
            });
        } else {
            i += 1;
        }
    }
    out
}

/// The file a `▶` line names, if it names one.
pub fn backing_of(line: &str, dir: &Path) -> Option<PathBuf> {
    let rest = line.strip_prefix('▶')?;
    if let Some(p) = rest.find("--example ") {
        let name: String = rest[p + 10..]
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        return Some(dir.join("examples").join(format!("{name}.rs")));
    }
    if let Some(p) = rest.find("(snippets/") {
        let tail = &rest[p + 1..];
        let end = tail.find(')')?;
        return Some(dir.join(&tail[..end]));
    }
    None
}

/// The file's text as a reader should see it: without the checker's lines.
pub fn shown_lines(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_stdout = false;
    for (i, l) in src.lines().enumerate() {
        let t = l.trim();
        if i == 0 && (t.starts_with("// Lesson") || t.starts_with("// Primer")) {
            continue;
        }
        if t.starts_with("// expect") {
            in_stdout = t == "// expect-stdout:";
            continue;
        }
        if in_stdout {
            if t.starts_with("//") {
                continue;
            }
            in_stdout = false;
        }
        out.push(l.trim_end().to_string());
    }
    trim_blank(out)
}

fn trim_blank(mut v: Vec<String>) -> Vec<String> {
    while v.last().is_some_and(|l| l.is_empty()) {
        v.pop();
    }
    while v.first().is_some_and(|l| l.is_empty()) {
        v.remove(0);
    }
    v
}

/// The dedented body of `fn main`, when the file is nothing but `fn main() { ... }`.
pub fn main_body(shown: &[String]) -> Option<Vec<String>> {
    let first = shown.first()?;
    let last = shown.last()?;
    if first != "fn main() {" || last != "}" {
        return None;
    }
    let body = shown[1..shown.len() - 1]
        .iter()
        .map(|l| l.strip_prefix("    ").unwrap_or(l).to_string())
        .collect();
    Some(trim_blank(body))
}

/// Does `block` show the same code as the file at `path`?
pub fn matches(block: &[String], path: &Path) -> Result<bool, String> {
    let src =
        fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let shown = shown_lines(&src);
    let block = trim_blank(block.to_vec());
    Ok(block == shown || main_body(&shown).is_some_and(|b| b == block))
}

/// A looser test for lesson READMEs, which often show part of an example:
/// the block may be any run of lines of the file, of the dedented body of
/// `main`, or of the items before `main` followed by that body.
pub fn loosely_matches(block: &[String], path: &Path) -> bool {
    let Ok(src) = fs::read_to_string(path) else {
        return false;
    };
    let shown = shown_lines(&src);
    let block = trim_blank(block.to_vec());
    if block.is_empty() {
        return true;
    }
    let mut candidates = vec![shown.clone()];
    if let Some(i) = shown.iter().position(|l| l == "fn main() {")
        && let Some(j) = shown.iter().rposition(|l| l == "}")
        && j > i
    {
        let body: Vec<String> = shown[i + 1..j]
            .iter()
            .map(|l| l.strip_prefix("    ").unwrap_or(l).to_string())
            .collect();
        let mut items = shown[..i].to_vec();
        items.extend(body.iter().cloned());
        candidates.push(body);
        candidates.push(items);
    }
    candidates
        .iter()
        .any(|c| c.windows(block.len()).any(|w| w == block.as_slice()))
}

/// Problems with a primer: Rust blocks without a backing file, and blocks that
/// differ from their file. Empty when the primer is in sync (or absent).
pub fn primer_problems(dir: &Path) -> Vec<String> {
    let path = dir.join("primer.md");
    let Ok(md) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for b in blocks(&md, dir) {
        let at = format!("primer.md:{}", b.line);
        match &b.backing {
            None if b.lang == "rust" => out.push(format!(
                "{at}: rust block has no ▶ line naming an example or snippet"
            )),
            None => {}
            Some(p) => match matches(&b.lines, p) {
                Ok(true) => {}
                Ok(false) => out.push(format!(
                    "{at}: block differs from {}",
                    p.strip_prefix(dir).unwrap_or(p).display()
                )),
                Err(e) => out.push(format!("{at}: {e}")),
            },
        }
    }
    out
}
