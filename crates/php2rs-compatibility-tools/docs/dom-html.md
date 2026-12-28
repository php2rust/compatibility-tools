# php2rs_compatibility_tools::dom_html

`DOMDocument::loadHTML()` and `saveHTML()` as PHP 8.4.27 runs them on
libxml2 2.9.14: libxml's HTML 4 parser, the tree it builds, and its HTML
serializer. MIT.

Unlike the rest of this repository, this crate is derived from libxml2's
own sources (`HTMLparser.c`, `HTMLtree.c`, `SAX2.c`, `entities.c` of
libxml2 2.9.14; copyright (C) 1998-2012 Daniel Veillard, MIT,
[LICENSE-libxml2](../LICENSE-libxml2)), by the owner's exception in
the repository's AGENTS.md: libxml's HTML repairs (implied elements, the HTML 4 auto-close
table, end-tag priorities, dropped misplaced tags) are too many to learn
from outputs alone. Every rule is checked against PHP
(`scripts/record.sh dom-html` → `tests/dom_html/data/load_html.json`).

It is PHP's ext-dom, which the ports take from PHP, so it sits here: more
than one repository uses it (twig/twig's extras in php2rust/twigphp--Twig-rs,
tijsverkoyen/css-to-inline-styles, and lorenzo/pinky and
league/html-to-markdown once they move to their own repositories). It was
written in Twig-rs's inky-extra, spent a short time here (#25), lived in
Twig-rs's `ext/dom`, and came back when a second repository needed it. The Rust HTML parsers (html5ever and the
crates on it, xmloxide) build different trees: html5ever follows the WHATWG
algorithm, xmloxide differs from libxml on implied and auto-closed
elements; the `libxml` crate binds the C library, which needs `unsafe`.

| Contract | Evidence |
|---|---|
| `load_html(bytes)` = `$doc->loadHTML($bytes)` with no options and `libxml_use_internal_errors(true)`: the tree (document type, elements with attributes in order and valueless attributes, text, `script`/`style` content, comments, processing instructions), with libxml's implied `html`/`head`/`body`/`p`, auto-closing, end-tag priorities, misplaced `html`/`head`/`body` dropped, an attribute given twice in a start tag keeping its first value (above 16 attributes the names are in a set: a start tag with 100,000 attributes loads in 0.06 s, not in 21 s), character and entity references (HTML 4 entities), the 100-byte name limit, NUL, and the default HTML 4.0 Transitional document type | 440 recorded inputs (hand-written cases, and the inputs of twig/inky-extra's and twig/markdown-extra's recordings), each loaded two ways |
| The depth limit of libxml (`xmlParserMaxDepth`, without `XML_PARSE_HUGE`): an element below more than 256 open elements is refused, the `html`, `body` and `p` libxml adds included; nothing after its start tag is read, and what was read stays in the document. Text, comments, processing instructions and end tags at that depth are read. A hostile depth (100,000 open elements) gives the document of 256 | 35 recorded documents (`tests/dom_html/data/depth.json`, `scripts/record.sh dom-html-depth`): 254 to 1,000 open elements of eight kinds, the added `body`, what is no element at the limit, and wide documents, saved with and without `formatOutput`; 100,000 open elements on a 2 MiB stack |
| Input decoding: ASCII as it is; after a leading `<?xm` (the `<?xml encoding="UTF-8">` callers prepend) UTF-8, switched to ISO-8859-1 at the first invalid sequence (with libxml's quirk for an attribute value at the switch) or to another charset by a `<meta>` naming it (`charset` attribute or `http-equiv="Content-Type"`; the first one counts) | the 440 inputs with `<?xml encoding="UTF-8">` prepended, and as `mb_encode_numericentity()` leaves them; each byte from 0x80 on under 40 charsets, and words in 10 (`tests/dom_html/data/encodings.json`, `scripts/record.sh dom-html-encodings`) |
| `load_html_with(bytes, true)` = `LIBXML`'s `HTML_PARSE_IGNORE_ENC` (`1 << 21`): no `<meta>` charset counts. `Loaded::encoding` is `$doc->encoding`, `Loaded::is_undecodable` is libxml's `XML_I18N_CONV_FAILED` | Recorded with the charsets |
| `''` → `LoadError::Empty` (PHP's `ValueError` text) | Recorded |
| `save_html(doc, format_output)` = `$doc->saveHTML()` with `formatOutput`: libxml's newlines (with `formatOutput`), HTML 4 entity names or `&#N;` above U+007F, or raw UTF-8 / ISO-8859-1 bytes under a `<meta http-equiv="Content-Type">` charset (not `<meta charset>`), URI escaping of `href`, `action`, `src` and `<a name>`, boolean attributes by name, attribute quoting, raw `script`/`style` content | The 440 inputs × 2 loads, saved with and without `formatOutput` |
| The tree API: `Document` (an arena; node 0 is the document), `Kind`, `Attribute`, `create`, `append`, `append_text` (merging as libxml does), `set_attribute` (replacing in place, as `xmlSetProp()`), `children`, `parent`, `name`, `attributes`, `attribute`, `document_element` (`$doc->documentElement`), `remove_child` | Used by twig/inky-extra's pinky transforms and by css-to-inline-styles, checked there against PHP |
| Attribute values as bytes (`Attribute::value` is `Vec<u8>`), as `setAttribute()` stores them: `set_attribute` ends a value at its first NUL; the escaping copies bytes above 0x7F as they are (`%XX` in URI attributes); `save_html` runs libxml's output encoders over bytes that are not UTF-8 (`UTF8ToHtml`, `UTF8Toisolat1`, `UTF8Toascii`: overlong forms decoded, a non-continuation byte ending a sequence, `xmlGetUTF8Char()`'s `&#N;` after a failure) and stops writing where they fail, as libxml does; `save_html_node` writes the bytes | 340 recorded cases (`tests/dom_html/data/attribute_bytes.json`, `scripts/record.sh dom-html-bytes`): 34 values (cut-short, overlong, surrogate, above U+10FFFF, stray continuation bytes, NUL) × 5 metas (none, UTF-8, ISO-8859-1, US-ASCII, `<meta charset>`) × `title` / `href`, the document, its element and the `<p>` saved with and without `formatOutput` |
| `save_html_node(doc, node, format_output)` = `$doc->saveHTML($node)` (no encoding: UTF-8 stays as it is) | The 440 inputs: the document element saved alone, with and without `formatOutput`, and the document saved after `removeChild()` of it |

Refused: `LoadError::Refused` for non-ASCII input without a leading `<?xm`
(libxml would guess: a `<meta>` charset further on, else ISO-8859-1), and
for bytes which the charset of a `<meta>` in front of them does not have
(libxml leaves out a part of the rest; `load_html_with` ends the document
at the `<meta>`); `SaveError` for
`save_html` of a document whose `<meta http-equiv="Content-Type">` names a
charset other than UTF-8, ISO-8859-1 and US-ASCII. libxml's parse errors
are not produced (both callers drop them).

The charsets are `encoding_rs`'s, with what iconv reads differently corrected
where a charset is one byte per character. What stays different: the
Vietnamese windows-1258 keeps its combining marks apart (iconv composes
them), `koi8-ru` is read as KOI8-U, `koi8` is not decoded, a charset
that `encoding_rs` does not know is refused (libxml ignores one that iconv does
not know either), and in the
East Asian charsets some bytes that are not valid there (a lone 0x80 to
0x9F) and some vendor characters.
