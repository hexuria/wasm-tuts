//! `cargo xtask book`: build the PDF books from the lesson sources.
//!
//! Inputs, all in the repo:
//! - `book/template/book.typ`: page style, title page, code and callout styles
//! - `book/front/*.md`: preface and lesson-PDF introductory text
//! - `course/<part>/README.md`: the part overview (first chapter of each part)
//! - `course/<part>/<lesson>/primer.md` and `README.md`: one chapter per lesson
//! - optional `course/<part>/<lesson>/src/exercises.rs` and `src/solutions.rs`:
//!   read by Typst at compile time when a lesson uses the rust-tuts exercise
//!   layout. Most wasm-tuts lessons instead keep complete multi-crate example
//!   workspaces in the lesson directory.
//!
//! Outputs, in `target/book/`:
//! - `typ/`: the generated Typst sources (one per PDF)
//! - `pdf/lessons/<package>.pdf`: one per lesson
//! - `pdf/parts/<part>.pdf`: one per part
//! - `pdf/wasm-tuts.pdf`: the complete book
//!
//! Markdown is converted with pulldown-cmark. Quiz answers and solutions that
//! the READMEs fold into `<details>` move to the end of their chapter, with a
//! link each way; hints stay in place. Links to other lessons become links
//! inside the PDF when that lesson is in it, and GitHub links otherwise.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::sync;

const REPO_URL: &str = "https://github.com/hexuria/wasm-tuts";

/// One deep-dive lesson.
struct Lesson {
    dir: PathBuf,
    /// Repo-relative path, e.g. `course/01-rust-and-webassembly/02-webassembly-hands-on`.
    rel: String,
    pkg: String,
    title: String,
}

/// One part of the course.
struct Part {
    dir: PathBuf,
    rel: String,
    /// `01-rust-and-webassembly`
    slug: String,
    title: String,
    number: usize,
    lessons: Vec<Lesson>,
}

fn rel_path(root: &Path, p: &Path) -> String {
    p.strip_prefix(root)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

fn first_heading(md: &str) -> String {
    md.lines()
        .find_map(|l| l.strip_prefix("# "))
        .unwrap_or("Untitled")
        .replace("\\_", "_")
        .trim()
        .to_string()
}

fn parts(root: &Path, lessons: &[PathBuf]) -> Vec<Part> {
    let mut out: Vec<Part> = Vec::new();
    for dir in lessons {
        let part_dir = dir.parent().unwrap().to_path_buf();
        if dir
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("00-"))
        {
            continue;
        }
        if out.last().is_none_or(|p| p.dir != part_dir) {
            let md = fs::read_to_string(part_dir.join("README.md")).unwrap_or_default();
            out.push(Part {
                rel: rel_path(root, &part_dir),
                slug: part_dir.file_name().unwrap().to_string_lossy().to_string(),
                title: first_heading(&md),
                number: out.len() + 1,
                dir: part_dir.clone(),
                lessons: Vec::new(),
            });
        }
        let md = fs::read_to_string(dir.join("README.md")).unwrap_or_default();
        out.last_mut().unwrap().lessons.push(Lesson {
            rel: rel_path(root, dir),
            pkg: crate::package_name(dir),
            title: first_heading(&md),
            dir: dir.clone(),
        });
    }
    out
}

// ---------------------------------------------------------------- Typst text

/// Escape plain text for Typst markup.
fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '\\' | '#' | '$' | '*' | '_' | '`' | '<' | '>' | '@' | '[' | ']' | '~' | '=' | '-'
            | '+' | '/' | '^' | '.' | '\'' | '"' => {
                o.push('\\');
                o.push(c);
            }
            _ => o.push(c),
        }
    }
    o
}

/// A Typst string literal.
fn lit(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '"' => o.push_str("\\\""),
            '\n' => o.push_str("\\n"),
            '\t' => o.push_str("    "),
            '\r' => {}
            _ => o.push(c),
        }
    }
    o.push('"');
    o
}

/// Soft-wrap terminal-output lines for print without dropping characters.
/// Continuation lines are indented; source Markdown remains byte-exact.
fn wrap_terminal_output(text: &str, width: usize) -> String {
    let mut out = String::new();
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }
        let len = line.chars().count();
        // Do not insert a bare newline into a pasted shell command. Long
        // commands in the Markdown use explicit shell continuations instead.
        if len <= width || line.trim_start().starts_with('$') {
            out.push_str(line);
            continue;
        }
        let chars: Vec<char> = line.chars().collect();
        let leading = chars.iter().take_while(|c| c.is_whitespace()).count();
        let continuation = " ".repeat((leading + 2).min(width / 2));
        let first = width.min(len);
        out.extend(chars[..first].iter());
        let mut pos = first;
        let room = width.saturating_sub(continuation.len()).max(20);
        while pos < len {
            let end = (pos + room).min(len);
            out.push('\n');
            out.push_str(&continuation);
            out.extend(chars[pos..end].iter());
            pos = end;
        }
    }
    out
}

fn label_part(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

/// GitHub's heading anchor: lowercase, punctuation dropped, spaces to dashes.
fn github_slug(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter_map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                Some(c)
            } else if c == ' ' {
                Some('-')
            } else {
                None
            }
        })
        .collect()
}

// Placeholder for a link target, resolved once all labels are known:
// \u{1}<label>\u{1}<fallback url>\u{1}
const MARK: char = '\u{1}';

fn link_target(label: &str, fallback: &str) -> String {
    format!("{MARK}{label}{MARK}{fallback}{MARK}")
}

fn pin_commit_links(src: &str, commit: &str) -> String {
    if commit.is_empty() || commit == "unknown" {
        return src.to_string();
    }
    src.replace(
        &format!("{REPO_URL}/tree/main/"),
        &format!("{REPO_URL}/tree/{commit}/"),
    )
    .replace(
        &format!("{REPO_URL}/blob/main/"),
        &format!("{REPO_URL}/blob/{commit}/"),
    )
}

fn resolve_links(src: &str, labels: &HashSet<String>) -> String {
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    while let Some(i) = rest.find(MARK) {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        let j = tail.find(MARK).unwrap();
        let label = &tail[..j];
        let tail2 = &tail[j + 1..];
        let k = tail2.find(MARK).unwrap();
        let url = &tail2[..k];
        if labels.contains(label) {
            out.push_str(&format!("<{label}>"));
        } else {
            out.push_str(&lit(url));
        }
        rest = &tail2[k + 1..];
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------- converter

/// How a Markdown file maps into the document.
struct Source<'a> {
    root: &'a Path,
    /// Repo-relative path of the Markdown file.
    rel: String,
    /// Label prefix for anchors in this file (the chapter's label).
    prefix: String,
    /// Typst heading level for Markdown level 1; `None` drops `#` headings.
    h1: Option<usize>,
    /// Typst heading level for Markdown level 2 (deeper levels follow).
    h2: usize,
}

/// Something folded into `<details>` that moves to the end of the chapter.
struct Deferred {
    n: usize,
    summary: String,
    body: String,
    back: String,
    here: String,
}

struct Frame {
    buf: String,
    summary: Option<String>,
}

/// Per-chapter conversion state.
struct Chapter<'a> {
    labels: &'a mut HashSet<String>,
    deferred: Vec<Deferred>,
    drift: Vec<String>,
}

impl Chapter<'_> {
    fn define(&mut self, out: &mut String, label: String) {
        if self.labels.insert(label.clone()) {
            out.push_str(&format!("#metadata(none) <{label}>\n"));
        }
    }

    /// Resolve a Markdown link destination found in `src`.
    fn link(&self, src: &Source, dest: &str) -> String {
        if dest.starts_with("http://")
            || dest.starts_with("https://")
            || dest.starts_with("mailto:")
        {
            return lit(dest);
        }
        let (path, frag) = match dest.split_once('#') {
            Some((p, f)) => (p, Some(f)),
            None => (dest, None),
        };
        let file_dir = Path::new(&src.rel).parent().unwrap_or(Path::new(""));
        let target = if path.is_empty() {
            src.rel.clone()
        } else {
            normalize(&file_dir.join(path))
        };
        let full = src.root.join(&target);
        let kind = if full.is_dir() { "tree" } else { "blob" };
        let mut url = format!("{REPO_URL}/{kind}/main/{target}");
        if let Some(f) = frag {
            url.push('#');
            url.push_str(f);
        }
        // Which chapter label does the target file belong to?
        let md_dir = if full.is_dir() {
            Some(target.clone())
        } else if target.ends_with("/README.md") || target.ends_with("/primer.md") {
            Some(target.rsplit_once('/').unwrap().0.to_string())
        } else {
            None
        };
        match md_dir {
            Some(d) => {
                let base = chapter_label_for_dir(&d);
                let label = match frag {
                    Some(f) => format!("{base}--{}", label_part(f)),
                    None => base,
                };
                link_target(&label, &url)
            }
            None => lit(&url),
        }
    }

    fn convert(&mut self, md: &str, src: &Source) -> String {
        let mut opts = Options::empty();
        opts.insert(Options::ENABLE_TABLES);
        opts.insert(Options::ENABLE_STRIKETHROUGH);
        let mut stack = vec![Frame {
            buf: String::new(),
            summary: None,
        }];
        let mut code: Option<(String, String)> = None; // (lang, text)
        let mut heading: Option<(usize, String)> = None; // (md level, plain text)
        let mut lists: Vec<bool> = Vec::new();
        let mut table_head = false;
        let mut runline_stack: Vec<bool> = Vec::new();
        // Backing files of README code blocks, for the drift report.
        let backed: Vec<sync::Block> = sync::blocks(md, src.root.join(&src.rel).parent().unwrap());
        let mut block_line = 0;

        macro_rules! out {
            () => {
                &mut stack.last_mut().unwrap().buf
            };
        }

        for (ev, range) in Parser::new_ext(md, opts).into_offset_iter() {
            if let Some((_, text)) = code.as_mut() {
                match ev {
                    Event::Text(t) => {
                        text.push_str(&t);
                        continue;
                    }
                    Event::End(TagEnd::CodeBlock) => {}
                    _ => continue,
                }
            }
            match ev {
                Event::Start(Tag::Heading { level, .. }) => {
                    heading = Some((heading_num(level), String::new()));
                    stack.push(Frame {
                        buf: String::new(),
                        summary: None,
                    });
                }
                Event::End(TagEnd::Heading(_)) => {
                    let content = stack.pop().unwrap().buf;
                    let (lvl, plain) = heading.take().unwrap();
                    let typ_level = if lvl == 1 {
                        src.h1
                    } else {
                        Some(src.h2 + lvl - 2)
                    };
                    if let Some(l) = typ_level {
                        let slug = format!("{}--{}", src.prefix, label_part(&github_slug(&plain)));
                        let mut s = String::new();
                        self.define(&mut s, slug);
                        s.push_str(&format!("#heading(level: {l})[{}]\n\n", content.trim()));
                        out!().push_str(&s);
                    }
                }
                Event::Start(Tag::Paragraph) => {
                    let is_run = md[range.clone()].trim_start().starts_with('▶');
                    runline_stack.push(is_run);
                    if is_run {
                        out!().push_str("#runline[");
                    }
                }
                Event::End(TagEnd::Paragraph) => {
                    if runline_stack.pop().unwrap_or(false) {
                        out!().push(']');
                    }
                    out!().push_str("\n\n");
                }
                Event::Start(Tag::BlockQuote(_)) => out!().push_str("#callout["),
                Event::End(TagEnd::BlockQuote(_)) => out!().push_str("]\n\n"),
                Event::Start(Tag::CodeBlock(kind)) => {
                    block_line = md[..range.start].matches('\n').count() + 1;
                    let lang = match kind {
                        CodeBlockKind::Fenced(info) => {
                            info.split([',', ' ']).next().unwrap_or("").to_string()
                        }
                        CodeBlockKind::Indented => String::new(),
                    };
                    code = Some((lang, String::new()));
                }
                Event::End(TagEnd::CodeBlock) => {
                    let (lang, text) = code.take().unwrap();
                    let text = text.trim_end_matches('\n');
                    if let Some(b) = backed.iter().find(|b| b.line == block_line)
                        && let Some(p) = &b.backing
                        && p.parent().is_some_and(|d| d.ends_with("examples"))
                        && !sync::loosely_matches(&b.lines, p)
                    {
                        self.drift.push(format!(
                            "{}:{} ({})",
                            src.rel,
                            b.line,
                            rel_path(src.root, p)
                        ));
                    }
                    let plain_output = matches!(lang.as_str(), "" | "text" | "txt" | "console" | "output");
                    let lang = if plain_output {
                        "none".to_string()
                    } else {
                        lit(&lang)
                    };
                    let text = if plain_output {
                        wrap_terminal_output(text, 92)
                    } else {
                        text.to_string()
                    };
                    out!().push_str(&format!("#codeblock({lang}, {})\n\n", lit(&text)));
                }
                Event::Start(Tag::List(start)) => {
                    lists.push(start.is_some());
                    match start {
                        Some(n) => out!().push_str(&format!("#enum(start: {n}, ")),
                        None => out!().push_str("#list("),
                    }
                }
                Event::End(TagEnd::List(_)) => {
                    lists.pop();
                    out!().push_str(")\n\n");
                }
                Event::Start(Tag::Item) => out!().push('['),
                Event::End(TagEnd::Item) => {
                    let b = out!();
                    let trimmed = b.trim_end().len();
                    b.truncate(trimmed);
                    b.push_str("], ");
                }
                Event::Start(Tag::Table(aligns)) => {
                    out!().push_str(&format!("#table(columns: {}, ", aligns.len()));
                }
                Event::End(TagEnd::Table) => out!().push_str(")\n\n"),
                Event::Start(Tag::TableHead) => {
                    table_head = true;
                    out!().push_str("table.header(");
                }
                Event::End(TagEnd::TableHead) => {
                    table_head = false;
                    out!().push_str("), ");
                }
                Event::Start(Tag::TableRow) | Event::End(TagEnd::TableRow) => {}
                Event::Start(Tag::TableCell) => {
                    out!().push_str(if table_head { "[#strong[" } else { "[" })
                }
                Event::End(TagEnd::TableCell) => {
                    out!().push_str(if table_head { "]], " } else { "], " })
                }
                Event::Start(Tag::Emphasis) => out!().push_str("#emph["),
                Event::Start(Tag::Strong) => out!().push_str("#strong["),
                Event::Start(Tag::Strikethrough) => out!().push_str("#strike["),
                Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough) => {
                    out!().push(']')
                }
                Event::Start(Tag::Link { dest_url, .. }) => {
                    let t = self.link(src, &dest_url);
                    out!().push_str(&format!("#link({t})["));
                }
                Event::End(TagEnd::Link) => out!().push(']'),
                Event::Start(Tag::Image { .. }) => out!().push_str("#emph["),
                Event::End(TagEnd::Image) => out!().push(']'),
                Event::Text(t) => {
                    if let Some((_, plain)) = heading.as_mut() {
                        plain.push_str(&t);
                    }
                    out!().push_str(&esc(&t));
                }
                Event::Code(t) => {
                    if let Some((_, plain)) = heading.as_mut() {
                        plain.push_str(&t);
                    }
                    out!().push_str(&format!("#raw({});", lit(&t)));
                }
                Event::SoftBreak => out!().push(' '),
                Event::HardBreak => out!().push_str("\\\n"),
                Event::Rule => {
                    out!().push_str("#line(length: 100%, stroke: 0.5pt + luma(200))\n\n")
                }
                Event::Html(h) | Event::InlineHtml(h) => {
                    self.html(&h, src, &mut stack);
                }
                Event::Start(Tag::HtmlBlock) | Event::End(TagEnd::HtmlBlock) => {}
                _ => {}
            }
        }
        while stack.len() > 1 {
            // Unclosed <details>: keep its content in place.
            let f = stack.pop().unwrap();
            out!().push_str(&f.buf);
        }
        stack.pop().unwrap().buf
    }

    /// Handle raw HTML: anchors, `<details>`/`<summary>`, `<br>`, comments.
    /// Anything else is shown as text, as it is in the Markdown source.
    fn html(&mut self, h: &str, src: &Source, stack: &mut Vec<Frame>) {
        let mut rest = h;
        while !rest.is_empty() {
            let Some(lt) = rest.find('<') else {
                stack
                    .last_mut()
                    .unwrap()
                    .buf
                    .push_str(&esc(rest.trim_matches('\n')));
                break;
            };
            if lt > 0 {
                let text = &rest[..lt];
                if !text.trim().is_empty() {
                    stack.last_mut().unwrap().buf.push_str(&esc(text));
                }
            }
            rest = &rest[lt..];
            let lower = rest.to_ascii_lowercase();
            if lower.starts_with("<!--") {
                let end = rest.find("-->").map_or(rest.len(), |e| e + 3);
                rest = &rest[end..];
            } else if lower.starts_with("<details") {
                let end = rest.find('>').map_or(rest.len(), |e| e + 1);
                rest = &rest[end..];
                stack.push(Frame {
                    buf: String::new(),
                    summary: None,
                });
            } else if lower.starts_with("<summary>") {
                let end = lower.find("</summary>").unwrap_or(rest.len());
                let s = rest[9..end].trim().to_string();
                stack.last_mut().unwrap().summary = Some(s);
                rest = &rest[(end + 10).min(rest.len())..];
            } else if lower.starts_with("</details>") {
                rest = &rest[10..];
                if stack.len() > 1 {
                    let f = stack.pop().unwrap();
                    let summary = f.summary.unwrap_or_else(|| "Details".into());
                    let body = f.buf.trim().to_string();
                    if summary.to_lowercase().starts_with("hint") {
                        stack
                            .last_mut()
                            .unwrap()
                            .buf
                            .push_str(&format!("#hint({})[{body}]\n\n", lit(&summary)));
                    } else {
                        let n = self.deferred.len() + 1;
                        let here = format!("{}--ref-{n}", src.prefix);
                        let back = format!("{}--ans-{n}", src.prefix);
                        let mut s = String::new();
                        self.define(&mut s, here.clone());
                        s.push_str(&format!("#deferred({n}, {}, <{back}>)\n\n", lit(&summary)));
                        stack.last_mut().unwrap().buf.push_str(&s);
                        self.deferred.push(Deferred {
                            n,
                            summary,
                            body,
                            back,
                            here,
                        });
                    }
                }
            } else if lower.starts_with("<a id=") || lower.starts_with("<a name=") {
                let q1 = rest.find('"').unwrap_or(0);
                let q2 = rest[q1 + 1..].find('"').map_or(q1, |e| q1 + 1 + e);
                let id = &rest[q1 + 1..q2];
                let label = format!("{}--{}", src.prefix, label_part(id));
                let mut s = String::new();
                self.define(&mut s, label);
                stack.last_mut().unwrap().buf.push_str(&s);
                let end = lower.find("</a>").map_or(rest.len(), |e| e + 4);
                rest = &rest[end..];
            } else if lower.starts_with("</a>") {
                rest = &rest[4..];
            } else if lower.starts_with("<br") {
                stack.last_mut().unwrap().buf.push_str("\\\n");
                let end = rest.find('>').map_or(rest.len(), |e| e + 1);
                rest = &rest[end..];
            } else {
                // Not a tag we handle (often a generic like <T> in prose): show it.
                let end = rest.find('>').map_or(rest.len(), |e| e + 1);
                stack.last_mut().unwrap().buf.push_str(&esc(&rest[..end]));
                rest = &rest[end..];
            }
        }
    }

    /// The end-of-chapter section with everything that was folded away.
    fn deferred_section(&mut self, level: usize, prefix: &str) -> String {
        if self.deferred.is_empty() {
            return String::new();
        }
        let mut s = String::new();
        let label = format!("{prefix}--answers");
        self.define(&mut s, label);
        s.push_str(&format!(
            "#heading(level: {level})[Answers and solutions]\n\n"
        ));
        for d in &self.deferred {
            s.push_str(&format!("#metadata(none) <{}>\n", d.back));
            s.push_str(&format!(
                "#answer({}, {}, <{}>)[{}]\n\n",
                d.n,
                lit(&d.summary),
                d.here,
                d.body
            ));
            self.labels.insert(d.back.clone());
        }
        s
    }
}

fn heading_num(l: HeadingLevel) -> usize {
    match l {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

fn normalize(p: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                parts.pop();
            }
            std::path::Component::CurDir => {}
            other => parts.push(other.as_os_str().to_string_lossy().to_string()),
        }
    }
    parts.join("/")
}

/// The chapter label for a directory: lesson package dirs and part dirs.
fn chapter_label_for_dir(rel_dir: &str) -> String {
    format!("ch-{}", label_part(rel_dir.trim_end_matches('/')))
}

// ---------------------------------------------------------------- assembly

/// Typst source for one lesson chapter at heading level `level`.
fn lesson_chapter(
    root: &Path,
    l: &Lesson,
    level: usize,
    labels: &mut HashSet<String>,
    drift: &mut Vec<String>,
) -> String {
    let prefix = chapter_label_for_dir(&l.rel);
    let mut ch = Chapter {
        labels,
        deferred: Vec::new(),
        drift: Vec::new(),
    };
    let mut s = String::new();
    s.push_str(&format!("#heading(level: {level})[{}]\n", esc(&l.title)));
    ch.define(&mut s, prefix.clone());
    s.push_str(&format!(
        "#chapter-info({}, {})\n\n",
        lit(&l.pkg),
        lit(&format!("{REPO_URL}/tree/main/{}", l.rel))
    ));
    if let Ok(md) = fs::read_to_string(l.dir.join("primer.md")) {
        let src = Source {
            root,
            rel: format!("{}/primer.md", l.rel),
            prefix: prefix.clone(),
            h1: Some(level + 1),
            h2: level + 2,
        };
        s.push_str(&ch.convert(&md, &src));
        ch.drift.clear(); // primer drift is a checker failure, not a report item
    }
    if let Ok(md) = fs::read_to_string(l.dir.join("README.md")) {
        let src = Source {
            root,
            rel: format!("{}/README.md", l.rel),
            prefix: prefix.clone(),
            h1: None,
            h2: level + 1,
        };
        s.push_str(&ch.convert(&md, &src));
    }
    s.push_str(&ch.deferred_section(level + 1, &prefix));
    let ex = l.dir.join("src/exercises.rs");
    let so = l.dir.join("src/solutions.rs");
    if ex.exists() || so.exists() {
        s.push_str(&format!(
            "#heading(level: {})[The exercise code]\n\n",
            level + 1
        ));
        s.push_str(&format!(
            "The listings below are read from the lesson crate when the book is built. \
             Work in #raw({}); and check it with #raw({});.\n\n",
            lit(&format!("{}/src/exercises.rs", l.rel)),
            lit(&format!("cargo test -p {}", l.pkg))
        ));
        if ex.exists() {
            s.push_str(&format!(
                "#heading(level: {})[Stubs: src/exercises.rs]\n\n",
                level + 2
            ));
            s.push_str(&format!(
                "#code-file({})\n\n",
                lit(&format!("/{}/src/exercises.rs", l.rel))
            ));
        }
        if so.exists() {
            s.push_str(&format!(
                "#heading(level: {})[Reference solutions: src/solutions.rs]\n\n",
                level + 2
            ));
            s.push_str(&format!(
                "#code-file({})\n\n",
                lit(&format!("/{}/src/solutions.rs", l.rel))
            ));
        }
    }
    drift.append(&mut ch.drift);
    s
}

/// Typst source for a part's overview chapter.
fn part_overview(
    root: &Path,
    p: &Part,
    level: usize,
    labels: &mut HashSet<String>,
    drift: &mut Vec<String>,
) -> String {
    let prefix = chapter_label_for_dir(&p.rel);
    let mut ch = Chapter {
        labels,
        deferred: Vec::new(),
        drift: Vec::new(),
    };
    let mut s = String::new();
    s.push_str(&format!(
        "#heading(level: {level})[{} at a glance]\n",
        esc(&p.title)
    ));
    ch.define(&mut s, prefix.clone());
    if let Ok(md) = fs::read_to_string(p.dir.join("README.md")) {
        let src = Source {
            root,
            rel: format!("{}/README.md", p.rel),
            prefix: prefix.clone(),
            h1: None,
            h2: level + 1,
        };
        s.push_str(&ch.convert(&md, &src));
    }
    s.push_str(&ch.deferred_section(level + 1, &prefix));
    drift.append(&mut ch.drift);
    s
}

/// Front matter from `book/front/<name>.md`, as an unnumbered chapter.
fn front(root: &Path, name: &str, level: usize, labels: &mut HashSet<String>) -> String {
    let rel = format!("book/front/{name}.md");
    let Ok(md) = fs::read_to_string(root.join(&rel)) else {
        return String::new();
    };
    let mut ch = Chapter {
        labels,
        deferred: Vec::new(),
        drift: Vec::new(),
    };
    let src = Source {
        root,
        rel,
        prefix: format!("front-{name}"),
        h1: Some(level),
        h2: level + 1,
    };
    ch.convert(&md, &src)
}

fn git(root: &Path, args: &[&str]) -> String {
    Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "unknown".into())
}

fn roman(n: usize) -> &'static str {
    [
        "0", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X",
    ]
    .get(n)
    .copied()
    .unwrap_or("?")
}

struct Doc {
    name: String,
    out: PathBuf,
    typ: String,
}

fn header(
    edition: &str,
    title: &str,
    subtitle: &str,
    chapter_level: usize,
    toc_depth: usize,
) -> String {
    format!(
        "// Generated by `cargo xtask book`. Do not edit: change the Markdown or the template.\n\
         #import \"/book/template/book.typ\": *\n\
         #show: book.with(title: {}, subtitle: {}, edition: {}, chapter-level: {chapter_level}, toc-depth: {toc_depth})\n\n",
        lit(title),
        lit(subtitle),
        lit(edition)
    )
}

pub fn run(root: &Path, all_lessons: &[PathBuf], args: &[String]) -> ExitCode {
    let no_pdf = args.iter().any(|a| a == "--no-pdf");
    let verbose = args.iter().any(|a| a == "--verbose");
    let picked: Vec<String> = args
        .iter()
        .filter(|a| !a.starts_with("--"))
        .map(|a| a.trim_end_matches('/').to_string())
        .collect();
    let parts = parts(root, all_lessons);
    let commit = git(root, &["rev-parse", "--short", "HEAD"]);
    let date = git(root, &["log", "-1", "--format=%cs"]);
    let edition = format!("Built from commit {commit} ({date})");
    let book_title = "WebAssembly in Rust, Validated";
    let out_dir = crate::target_dir().join("book");
    // Typst requires the input file to be inside `--root`. Keep generated
    // sources in the checkout even when CARGO_TARGET_DIR points elsewhere;
    // only the compiled PDF artifacts follow the target directory override.
    let typ_dir = root.join("target/book/typ");
    let pdf_dir = out_dir.join("pdf");
    for d in [&typ_dir, &pdf_dir.join("lessons"), &pdf_dir.join("parts")] {
        fs::create_dir_all(d).unwrap();
    }

    let mut docs: Vec<Doc> = Vec::new();
    let mut drift: Vec<String> = Vec::new();
    let want = |rel: &str| {
        picked.is_empty()
            || picked
                .iter()
                .any(|p| rel.ends_with(p.as_str()) || p.ends_with(rel))
    };

    // One PDF per lesson.
    for p in &parts {
        for l in &p.lessons {
            if !want(&l.rel) {
                continue;
            }
            let mut labels = HashSet::new();
            let mut d = Vec::new();
            let mut typ = header(
                &edition,
                &l.title,
                &format!("{} · Part {}: {}", book_title, roman(p.number), p.title),
                1,
                2,
            );
            typ.push_str("#title-page()\n#outline-page()\n");
            typ.push_str(&front(root, "using-the-pdfs", 1, &mut labels));
            typ.push_str(&lesson_chapter(root, l, 1, &mut labels, &mut d));
            typ.push_str(&front(root, "license", 1, &mut labels));
            if picked.is_empty() || verbose {
                drift.extend(d);
            }
            docs.push(Doc {
                name: l.pkg.clone(),
                out: pdf_dir.join("lessons").join(format!("{}.pdf", l.pkg)),
                typ: pin_commit_links(&resolve_links(&typ, &labels), &commit),
            });
        }
    }
    drift.sort();
    drift.dedup();

    if picked.is_empty() {
        // One PDF per part.
        for p in &parts {
            let mut labels = HashSet::new();
            let mut d = Vec::new();
            let mut typ = header(
                &edition,
                &format!("Part {}: {}", roman(p.number), p.title),
                book_title,
                1,
                1,
            );
            typ.push_str("#title-page()\n#outline-page()\n");
            typ.push_str(&front(root, "preface", 1, &mut labels));
            typ.push_str(&part_overview(root, p, 1, &mut labels, &mut d));
            for l in &p.lessons {
                typ.push_str(&lesson_chapter(root, l, 1, &mut labels, &mut d));
            }
            typ.push_str(&front(root, "license", 1, &mut labels));
            docs.push(Doc {
                name: p.slug.clone(),
                out: pdf_dir.join("parts").join(format!("{}.pdf", p.slug)),
                typ: pin_commit_links(&resolve_links(&typ, &labels), &commit),
            });
        }
        // The complete book.
        let mut labels = HashSet::new();
        let mut d = Vec::new();
        let mut typ = header(
            &edition,
            book_title,
            "From core modules to components, embedding and Wasmtime operations, with validated examples",
            2,
            2,
        );
        typ.push_str("#title-page()\n#outline-page()\n");
        typ.push_str(&front(root, "preface", 2, &mut labels));
        for p in &parts {
            typ.push_str(&format!(
                "#part-page({}, {})\n",
                lit(&format!("Part {}", roman(p.number))),
                lit(&p.title)
            ));
            typ.push_str(&part_overview(root, p, 2, &mut labels, &mut d));
            for l in &p.lessons {
                typ.push_str(&lesson_chapter(root, l, 2, &mut labels, &mut d));
            }
        }
        typ.push_str(&front(root, "license", 2, &mut labels));
        docs.push(Doc {
            name: "wasm-tuts".into(),
            out: pdf_dir.join("wasm-tuts.pdf"),
            typ: pin_commit_links(&resolve_links(&typ, &labels), &commit),
        });
    }

    for d in &docs {
        fs::write(typ_dir.join(format!("{}.typ", d.name)), &d.typ).unwrap();
    }
    eprintln!(
        "wrote {} Typst sources to {}",
        docs.len(),
        rel_path(root, &typ_dir)
    );
    if !drift.is_empty() {
        eprintln!(
            "note: {} README code blocks differ from the file their ▶ line names \
             (some show output or a variant on purpose; run with --verbose to list them)",
            drift.len()
        );
        if verbose {
            for x in &drift {
                eprintln!("  {x}");
            }
        }
    }
    if no_pdf {
        return ExitCode::SUCCESS;
    }

    // Compile, a few at a time.
    let typst = std::env::var("TYPST").unwrap_or_else(|_| "typst".into());
    let mut failed = Vec::new();
    let jobs: usize = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 4));
    for chunk in docs.chunks(jobs) {
        let handles: Vec<_> = chunk
            .iter()
            .map(|d| {
                let typst = typst.clone();
                let src = typ_dir.join(format!("{}.typ", d.name));
                let out = d.out.clone();
                let root = root.to_path_buf();
                let name = d.name.clone();
                std::thread::spawn(move || {
                    let o = Command::new(&typst)
                        .arg("compile")
                        .arg("--root")
                        .arg(&root)
                        .arg(&src)
                        .arg(&out)
                        .output();
                    (name, o)
                })
            })
            .collect();
        for h in handles {
            let (name, o) = h.join().unwrap();
            match o {
                Ok(o) if o.status.success() => {
                    let warn = String::from_utf8_lossy(&o.stderr);
                    if verbose && !warn.trim().is_empty() {
                        eprintln!("{name}: {warn}");
                    }
                    eprintln!("  built {name}");
                }
                Ok(o) => {
                    eprintln!("  FAIL {name}\n{}", String::from_utf8_lossy(&o.stderr));
                    failed.push(name);
                }
                Err(e) => {
                    eprintln!(
                        "cannot run `{typst}`: {e}\nInstall Typst 0.15 (see book/README.md) or set TYPST to its path."
                    );
                    return ExitCode::FAILURE;
                }
            }
        }
    }
    if failed.is_empty() {
        eprintln!("\n{} PDFs in {}", docs.len(), rel_path(root, &pdf_dir));
        ExitCode::SUCCESS
    } else {
        eprintln!(
            "\n{} of {} PDFs failed: {}",
            failed.len(),
            docs.len(),
            failed.join(", ")
        );
        ExitCode::FAILURE
    }
}
