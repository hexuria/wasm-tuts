// Page style and building blocks for the PDF books.
//
// `cargo xtask book` generates one Typst file per PDF in target/book/typ/. Each
// starts with `#import "/book/template/book.typ": *` and `#show: book.with(...)`,
// then calls the functions below. Change the look of every PDF here.
//
// Fonts: only the fonts built into Typst (Libertinus Serif for text, DejaVu
// Sans Mono for code), so a build looks the same on every machine.

#let accent = rgb("#a33b16")
#let soft = luma(246)
#let rule-color = luma(205)

#let meta = state("book-meta", (title: "", subtitle: "", edition: "", chapter-level: 1, toc-depth: 2))

// ------------------------------------------------------------ document

#let book(title: "", subtitle: "", edition: "", chapter-level: 1, toc-depth: 2, body) = {
  set document(title: title, author: "The wasm-tuts authors")
  meta.update((title: title, subtitle: subtitle, edition: edition, chapter-level: chapter-level, toc-depth: toc-depth))
  set page(
    paper: "a4",
    margin: (x: 2.2cm, top: 2.4cm, bottom: 2.4cm),
    header: context {
      let n = counter(page).get().first()
      if n > 2 {
        set text(size: 8pt, fill: luma(110))
        let hs = query(heading.where(level: chapter-level).before(here()))
        let current = if hs.len() > 0 { hs.last().body } else { title }
        grid(columns: (1fr, auto), current, title)
        v(-4pt)
        line(length: 100%, stroke: 0.4pt + rule-color)
      }
    },
    footer: context {
      let n = counter(page).get().first()
      if n > 1 {
        set text(size: 8.5pt, fill: luma(110))
        align(center, str(n))
      }
    },
  )
  set text(font: "Libertinus Serif", size: 10.5pt, lang: "en")
  set par(justify: false, leading: 0.62em, spacing: 1.05em)
  set list(indent: 0.6em, spacing: 0.7em)
  set enum(indent: 0.6em, spacing: 0.7em)
  show link: it => text(fill: accent, it)
  set table(stroke: 0.5pt + rule-color, inset: 5pt)
  show table: set text(size: 9pt)
  show table: set par(justify: false)

  // Inline code.
  show raw.where(block: false): it => box(
    fill: soft,
    inset: (x: 2pt),
    outset: (y: 2.5pt),
    radius: 2pt,
    text(font: "DejaVu Sans Mono", size: 0.84em, it),
  )
  // Code blocks.
  show raw.where(block: true): it => block(
    fill: soft,
    stroke: (left: 2pt + luma(215)),
    inset: (x: 9pt, y: 7pt),
    radius: 2pt,
    width: 100%,
    breakable: true,
    text(font: "DejaVu Sans Mono", size: 7.9pt, it),
  )

  // Headings: parts and chapters start new pages.
  set heading(numbering: none)
  show heading: set text(fill: luma(25))
  show heading: set par(justify: false)
  show heading.where(level: chapter-level): it => {
    pagebreak(weak: true)
    v(1.2cm)
    block(below: 1.1em, {
      text(size: 22pt, weight: "bold", it.body)
      v(-2pt)
      line(length: 100%, stroke: 1.2pt + accent)
    })
  }
  show heading.where(level: chapter-level + 1): it => block(above: 1.8em, below: 0.9em,
    text(size: 15pt, weight: "bold", it.body))
  show heading.where(level: chapter-level + 2): it => block(above: 1.5em, below: 0.8em,
    text(size: 12.5pt, weight: "bold", it.body))
  show heading.where(level: chapter-level + 3): it => block(above: 1.3em, below: 0.7em,
    text(size: 11pt, weight: "bold", style: "italic", it.body))
  show heading.where(level: chapter-level + 4): it => block(above: 1.2em, below: 0.6em,
    text(size: 10.5pt, style: "italic", it.body))

  body
}

// ------------------------------------------------------------ front matter

#let title-page() = context {
  let m = meta.get()
  set page(header: none, footer: none)
  v(3.5cm)
  text(size: 30pt, weight: "bold", m.title)
  v(0.4cm)
  line(length: 40%, stroke: 2pt + accent)
  v(0.4cm)
  text(size: 14pt, fill: luma(70), m.subtitle)
  v(1fr)
  set text(size: 9.5pt, fill: luma(90))
  [Examples validated against rustc 1.97.1, Wasmtime 51.0.1 and the pinned toolchain in scripts/setup.sh.]
  linebreak()
  [Source: #link("https://github.com/hexuria/wasm-tuts")[github.com/hexuria/wasm-tuts] · #m.edition]
  pagebreak()
}

#let outline-page() = context {
  let m = meta.get()
  show outline.entry.where(level: 1): it => {
    if m.chapter-level == 2 { v(0.8em); strong(it) } else { v(0.25em); it }
  }
  outline(title: [Contents], depth: m.toc-depth, indent: 1.2em)
  pagebreak(weak: true)
}

#let part-page(number, title) = {
  pagebreak(weak: true)
  set page(header: none)
  v(6cm)
  show heading: it => align(center, text(size: 28pt, weight: "bold", it.body))
  heading(level: 1)[#number: #title]
  v(0.3cm)
  align(center, line(length: 30%, stroke: 2pt + accent))
  pagebreak()
}

// Under each lesson's chapter heading.
#let chapter-info(package, url) = block(below: 1.4em, text(size: 9pt, fill: luma(90))[
  Lesson #raw(package) · #link(url)[source on GitHub]
])

// ------------------------------------------------------------ blocks

#let codeblock(lang, src) = raw(src, lang: lang, block: true)

// The "▶ Run: ..." line under a code block: which file backs it.
#let runline(body) = block(above: 0.45em, below: 1.1em,
  text(size: 8.3pt, fill: luma(95), body))

#let callout(body) = block(
  width: 100%,
  inset: (x: 10pt, y: 8pt),
  fill: rgb("#fbf4ee"),
  stroke: (left: 2.5pt + accent),
  radius: 2pt,
  body,
)

#let hint(summary, body) = block(
  width: 100%,
  inset: (x: 10pt, y: 7pt),
  stroke: 0.5pt + rule-color,
  radius: 3pt,
  [#text(weight: "bold", size: 9.5pt, summary) #h(0.4em) #body],
)

// Where a folded answer or solution was: a link to the end of the chapter.
#let deferred(n, summary, target) = block(above: 0.6em, below: 1em,
  text(size: 9pt, fill: luma(80))[
    #sym.arrow.r #link(target)[#summary #n is at the end of this chapter, page #context counter(page).at(target).first()]
  ])

// The folded content, at the end of the chapter.
#let answer(n, summary, back, body) = block(
  width: 100%,
  above: 1.2em,
  breakable: true,
  [
    #text(weight: "bold")[#summary #n]
    #h(0.5em)
    #text(size: 8.5pt)[#link(back)[back to page #context counter(page).at(back).first()]]
    #v(0.2em)
    #body
  ],
)

// A whole file of the lesson crate, read when the PDF is built.
#let code-file(path) = raw(read(path), lang: "rust", block: true)
