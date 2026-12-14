#!/bin/sh
# Collects the built PDFs into target/book/release/ under the names used on the
# GitHub Releases page. Run `cargo xtask book` first.
set -eu
src=target/book/pdf
out=target/book/release
rm -rf "$out"
mkdir -p "$out"
cp "$src/wasm-tuts.pdf" "$out/wasm-tuts.pdf"
for part in "$src"/parts/*.pdf; do
  cp "$part" "$out/wasm-tuts-part-$(basename "$part")"
done
cp "$src"/lessons/*.pdf "$out/"
(cd "$src/lessons" && zip -q -X "$OLDPWD/$out/wasm-tuts-all-lessons.zip" ./*.pdf)
ls -l "$out"
