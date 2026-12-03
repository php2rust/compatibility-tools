# php2rust-dom-html

`DOMDocument::loadHTML()` and `saveHTML()` as PHP 8.4.27 runs them on
libxml2 2.9.14: libxml's HTML 4 parser, the tree it builds, and its HTML
serializer. MIT.

Unlike the rest of this repository, this crate is derived from libxml2's
own sources (`HTMLparser.c`, `HTMLtree.c`, `SAX2.c`, `entities.c` of
libxml2 2.9.14; copyright (C) 1998-2012 Daniel Veillard, MIT,
[LICENSE-libxml2](LICENSE-libxml2)), by the owner's exception in
AGENTS.md: libxml's HTML repairs (implied elements, the HTML 4 auto-close
table, end-tag priorities, dropped misplaced tags) are too many to learn
from outputs alone. Every rule is checked against PHP
(`scripts/record.sh dom-html` → `tests/data/load_html.json`).

It came from php2rust/twigphp--Twig-rs (twig/inky-extra, where lorenzo/pinky
runs `loadHTML()` and XSL over the tree) and serves twig/markdown-extra's
league/html-to-markdown port too. The Rust HTML parsers (html5ever and the
crates on it, xmloxide) build different trees: html5ever follows the WHATWG
algorithm, xmloxide differs from libxml on implied and auto-closed
elements; the `libxml` crate binds the C library, which needs `unsafe`.

| Contract | Evidence |
|---|---|
| `load_html(bytes)` = `$doc->loadHTML($bytes)` with no options and `libxml_use_internal_errors(true)`: the tree (document type, elements with attributes in order and valueless attributes, text, `script`/`style` content, comments, processing instructions), with libxml's implied `html`/`head`/`body`/`p`, auto-closing, end-tag priorities, misplaced `html`/`head`/`body` dropped, character and entity references (HTML 4 entities), the 100-byte name limit, NUL, and the default HTML 4.0 Transitional document type | 436 recorded inputs (hand-written cases, and the inputs of twig/inky-extra's and twig/markdown-extra's recordings), each loaded two ways |
| Input decoding: ASCII as it is; after a leading `<?xm` (the `<?xml encoding="UTF-8">` callers prepend) UTF-8, switched to ISO-8859-1 at the first invalid sequence (with libxml's quirk for an attribute value at the switch) or by a `<meta>` naming ISO-8859-1 (`charset` attribute or `http-equiv="Content-Type"`; the first one counts) | the 436 inputs with `<?xml encoding="UTF-8">` prepended, and as `mb_encode_numericentity()` leaves them |
| `''` → `LoadError::Empty` (PHP's `ValueError` text) | Recorded |
| `save_html(doc, format_output)` = `$doc->saveHTML()` with `formatOutput`: libxml's newlines (with `formatOutput`), HTML 4 entity names or `&#N;` above U+007F, or raw UTF-8 / ISO-8859-1 bytes under a `<meta http-equiv="Content-Type">` charset (not `<meta charset>`), URI escaping of `href`, `action`, `src` and `<a name>`, boolean attributes by name, attribute quoting, raw `script`/`style` content | The 436 inputs × 2 loads, saved with and without `formatOutput` |
| The tree API: `Document` (an arena; node 0 is the document), `Kind`, `Attribute`, `create`, `append`, `append_text` (merging as libxml does), `set_attribute` (replacing in place, as `xmlSetProp()`), `children`, `parent`, `name`, `attributes`, `attribute` | Used by twig/inky-extra's pinky transforms, checked there against PHP |

Refused: `LoadError::Refused` for non-ASCII input without a leading `<?xm`
(libxml would guess: a `<meta>` charset further on, else ISO-8859-1), and
for a `<meta>` charset other than UTF-8 and ISO-8859-1 in front of
non-ASCII bytes (libxml would decode with iconv); `SaveError` for
`save_html` of a document whose `<meta http-equiv="Content-Type">` names a
charset other than UTF-8, ISO-8859-1 and US-ASCII. libxml's parse errors
are not produced (both callers drop them).
