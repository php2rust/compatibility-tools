//! libxml2 2.9.14's HTML serializer (`htmlDocDumpMemoryFormat()`), as
//! `DOMDocument::saveHTML()` runs it on a document, with
//! `formatOutput` as `format`.
//!
//! Text and attribute values are escaped as `xmlEncodeEntitiesReentrant()`
//! does for an HTML document; `href`, `action`, `src` and `<a name>` are
//! URI-escaped (`xmlURIEscapeStr()`); the output encoding is the one a
//! `<meta http-equiv="Content-Type">` names, or libxml's "HTML" encoder,
//! which writes characters above U+007F as HTML 4 entities or decimal
//! character references.
//!
//! Upstream: none

use crate::dom_html::tables::ENTITIES;
use crate::dom_html::{Document, Kind, NodeId, element, is_blank, is_boolean_attribute};

/// The output encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Encoding {
    /// No `Content-Type` meta: libxml's "HTML" encoder.
    Html,
    /// UTF-8, or an encoding libxml has no converter for: as it is.
    Utf8,
    /// ISO-8859-1 (and its names): bytes, references above U+00FF.
    Latin1,
    /// US-ASCII: references above U+007F.
    Ascii,
}

/// `saveHTML()` of the document; `None` for a `<meta>` charset other
/// than UTF-8, ISO-8859-1 and US-ASCII, which libxml writes with iconv.
pub fn serialize(doc: &Document, format: bool) -> Option<Vec<u8>> {
    let encoding = match meta_encoding(doc) {
        None => Encoding::Html,
        Some(name) => {
            let name = name.to_ascii_lowercase();
            let name = name
                .trim_end_matches(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'));
            match name {
                "iso-8859-1" | "iso_8859-1" | "latin1" | "latin-1" | "l1" | "iso8859-1"
                | "iso-ir-100" | "cp819" | "ibm819" | "csisolatin1" => Encoding::Latin1,
                "us-ascii" | "ascii" | "us" | "ansi_x3.4-1968" | "iso646-us" => Encoding::Ascii,
                "utf-8" | "utf8" => Encoding::Utf8,
                _ => return None,
            }
        }
    };
    let mut out = Vec::new();
    let mut writer = Writer {
        doc,
        format,
        out: &mut out,
    };
    writer.node(0, None);
    Some(encode(&out, encoding))
}

/// `saveHTML($node)`: `htmlNodeDumpFormatOutput()` with no encoding.
pub fn serialize_node(doc: &Document, node: NodeId, format: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut writer = Writer {
        doc,
        format,
        out: &mut out,
    };
    writer.node(node, doc.parent(node));
    out
}

/// `htmlGetMetaEncoding()`: the charset of the first
/// `<meta http-equiv="Content-Type" content="...charset=...">` in the
/// document's `<html>` and `<head>`.
fn meta_encoding(doc: &Document) -> Option<String> {
    let element_named = |parent: NodeId, names: &[&str]| -> Option<(NodeId, &str)> {
        doc.children(parent).iter().find_map(|&c| {
            let name = doc.name(c)?;
            names.contains(&name).then_some((c, name))
        })
    };
    let mut metas_parent = 0;
    let mut first_meta = None;
    match element_named(0, &["html", "head", "meta"]) {
        None => return None,
        Some((html, "html")) => match element_named(html, &["head", "meta"]) {
            None => return None,
            Some((head, "head")) => metas_parent = head,
            Some((meta, _)) => {
                metas_parent = html;
                first_meta = Some(meta);
            }
        },
        Some((head, "head")) => metas_parent = head,
        Some((meta, _)) => first_meta = Some(meta),
    }
    let children = doc.children(metas_parent);
    let start = first_meta.map_or(0, |m| children.iter().position(|&c| c == m).unwrap_or(0));
    for &meta in &children[start..] {
        if doc.name(meta) != Some("meta") {
            continue;
        }
        let mut http = false;
        let mut content = None;
        for attribute in doc.attributes(meta) {
            let Some(value) = &attribute.value else {
                continue;
            };
            if attribute.name.eq_ignore_ascii_case("http-equiv")
                && value.eq_ignore_ascii_case(b"Content-Type")
            {
                http = true;
            } else if attribute.name.eq_ignore_ascii_case("content") {
                content = Some(value.as_slice());
            }
            if let (true, Some(content)) = (http, content) {
                return charset(content);
            }
        }
    }
    None
}

/// The charset of a `Content-Type` value, as libxml finds it (`None`
/// for one that is not UTF-8, which names no encoding this supports).
fn charset(content: &[u8]) -> Option<String> {
    let content = str::from_utf8(content).ok()?;
    let found = ["charset=", "Charset=", "CHARSET="]
        .iter()
        .find_map(|p| content.find(p).map(|i| i + 8))
        .or_else(|| {
            ["charset =", "Charset =", "CHARSET ="]
                .iter()
                .find_map(|p| content.find(p).map(|i| i + 9))
        })?;
    Some(content[found..].trim_start_matches([' ', '\t']).to_owned())
}

/// The output encoder, as `xmlCharEncOutput()` drives libxml's
/// converters over the whole output (`htmlDocDumpMemoryFormat()` flushes
/// it once at the end): a converter that fails (`-2`) hands the bytes at
/// the failure to `xmlGetUTF8Char()`, whose character is written as a
/// decimal reference before the converter goes on; when that fails too
/// the output stops there. Bytes left over (a sequence cut short at the
/// end) are dropped.
fn encode(input: &[u8], encoding: Encoding) -> Vec<u8> {
    let convert = match encoding {
        Encoding::Utf8 => return input.to_vec(),
        Encoding::Html => utf8_to_html,
        Encoding::Latin1 => utf8_to_latin1,
        Encoding::Ascii => utf8_to_ascii,
    };
    let mut out = Vec::with_capacity(input.len());
    let mut rest = input;
    while let Converted::Failed(processed) = convert(rest, &mut out) {
        rest = &rest[processed..];
        let Some((code, len)) = utf8_char(rest) else {
            break;
        };
        out.extend_from_slice(format!("&#{code};").as_bytes());
        rest = &rest[len..];
    }
    out
}

/// How a converter ended.
enum Converted {
    /// At the end, or at a sequence cut short there.
    Done,
    /// `-2` after this many bytes.
    Failed(usize),
}

/// A converter's sequence: the lead byte's value bits and how many
/// continuation bytes follow; `None` for a continuation byte or a byte
/// above 0xF7 in front.
const fn lead(byte: u8) -> Option<(u32, usize)> {
    let bits = byte as u32;
    match byte {
        0..0x80 => Some((bits, 0)),
        0x80..0xc0 | 0xf8.. => None,
        0xc0..0xe0 => Some((bits & 0x1f, 1)),
        0xe0..0xf0 => Some((bits & 0x0f, 2)),
        0xf0..0xf8 => Some((bits & 0x07, 3)),
    }
}

/// `UTF8ToHtml()`: characters above U+007F as HTML 4 entities or decimal
/// references. A byte that is not a continuation ends its sequence (and
/// is taken with it); what was read so far is the character.
fn utf8_to_html(input: &[u8], out: &mut Vec<u8>) -> Converted {
    let mut i = 0;
    while i < input.len() {
        let processed = i;
        let Some((mut code, trailing)) = lead(input[i]) else {
            return Converted::Failed(processed);
        };
        i += 1;
        if input.len() - i < trailing {
            break;
        }
        for _ in 0..trailing {
            let byte = input[i];
            i += 1;
            if byte & 0xc0 != 0x80 {
                break;
            }
            code = code << 6 | u32::from(byte & 0x3f);
        }
        if let Ok(byte) = u8::try_from(code)
            && byte < 0x80
        {
            out.push(byte);
        } else {
            out.push(b'&');
            match entity_name(code) {
                Some(name) => out.extend_from_slice(name.as_bytes()),
                None => out.extend_from_slice(format!("#{code}").as_bytes()),
            }
            out.push(b';');
        }
    }
    Converted::Done
}

/// `UTF8Toisolat1()`: a byte for each character up to U+00FF; a
/// sequence with a byte that is not a continuation, or a character above
/// U+00FF, fails.
fn utf8_to_latin1(input: &[u8], out: &mut Vec<u8>) -> Converted {
    let mut i = 0;
    while i < input.len() {
        let processed = i;
        let Some((mut code, trailing)) = lead(input[i]) else {
            return Converted::Failed(processed);
        };
        i += 1;
        if input.len() - i < trailing {
            break;
        }
        for _ in 0..trailing {
            let byte = input[i];
            i += 1;
            if byte & 0xc0 != 0x80 {
                return Converted::Failed(processed);
            }
            code = code << 6 | u32::from(byte & 0x3f);
        }
        match u8::try_from(code) {
            Ok(byte) => out.push(byte),
            Err(_) => return Converted::Failed(processed),
        }
    }
    Converted::Done
}

/// `UTF8Toascii()`: sequences read as [`utf8_to_html`] reads them; a
/// character above U+007F fails.
fn utf8_to_ascii(input: &[u8], out: &mut Vec<u8>) -> Converted {
    let mut i = 0;
    while i < input.len() {
        let processed = i;
        let Some((mut code, trailing)) = lead(input[i]) else {
            return Converted::Failed(processed);
        };
        i += 1;
        if input.len() - i < trailing {
            break;
        }
        for _ in 0..trailing {
            let byte = input[i];
            i += 1;
            if byte & 0xc0 != 0x80 {
                break;
            }
            code = code << 6 | u32::from(byte & 0x3f);
        }
        match u8::try_from(code) {
            Ok(byte) if byte < 0x80 => out.push(byte),
            _ => return Converted::Failed(processed),
        }
    }
    Converted::Done
}

/// `xmlGetUTF8Char()`: the character at the front and its length. It
/// checks the continuation bytes but not the lead byte (`\xBF\xBF` is
/// U+07FF) nor the value; `None` where it fails, and for U+0000.
fn utf8_char(bytes: &[u8]) -> Option<(u32, usize)> {
    let continuation = |i: usize| {
        bytes
            .get(i)
            .filter(|&&b| b & 0xc0 == 0x80)
            .map(|&b| u32::from(b & 0x3f))
    };
    let first = *bytes.first()?;
    let lead = u32::from(first);
    let (code, len) = if first & 0x80 == 0 {
        (lead, 1)
    } else {
        let second = continuation(1)?;
        if first & 0xe0 == 0xe0 {
            let third = continuation(2)?;
            if first & 0xf0 != 0xf0 {
                ((lead & 0x0f) << 12 | second << 6 | third, 3)
            } else if first & 0xf8 == 0xf0 {
                let fourth = continuation(3)?;
                ((lead & 0x07) << 18 | second << 12 | third << 6 | fourth, 4)
            } else {
                return None;
            }
        } else {
            ((lead & 0x1f) << 6 | second, 2)
        }
    };
    (code > 0).then_some((code, len))
}

/// `htmlEntityValueLookup()`: a scan of the table in its order, stopping
/// at the first larger value.
fn entity_name(code: u32) -> Option<&'static str> {
    for &(value, name) in ENTITIES {
        if value >= code {
            return (value == code).then_some(name);
        }
    }
    None
}

/// `xmlEncodeEntitiesReentrant()` (and `xmlEncodeAttributeEntities()`
/// for `attribute`) for an HTML document: bytes above 0x7F are copied as
/// they are, control bytes other than tab, line feed and carriage return
/// dropped.
fn escape(text: &[u8], attribute: bool, out: &mut Vec<u8>) {
    let mut i = 0;
    while let Some(&byte) = text.get(i) {
        let rest = &text[i..];
        match byte {
            b'<' => {
                if attribute
                    && rest.starts_with(b"<!--")
                    && let Some(end) = find(rest, b"-->")
                {
                    out.extend_from_slice(&rest[..end + 3]);
                    i += end + 3;
                    continue;
                }
                out.extend_from_slice(b"&lt;");
            }
            b'>' => out.extend_from_slice(b"&gt;"),
            b'&' => {
                if attribute
                    && rest.get(1) == Some(&b'{')
                    && let Some(end) = rest.iter().position(|&b| b == b'}')
                {
                    out.extend_from_slice(&rest[..=end]);
                    i += end + 1;
                    continue;
                }
                out.extend_from_slice(b"&amp;");
            }
            b'\n' | b'\t' | b'\r' | 0x20.. => out.push(byte),
            _ => {}
        }
        i += 1;
    }
}

/// The first `needle` in `haystack`.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// `xmlURIEscapeStr(value, "@/:=?;#%&,+<>")`.
fn uri_escape(value: &[u8], out: &mut Vec<u8>) {
    for &b in value {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) || b"@/:=?;#%&,+<>".contains(&b) {
            out.push(b);
        } else {
            out.extend_from_slice(format!("%{b:02X}").as_bytes());
        }
    }
}

/// `xmlBufWriteQuotedString()`.
fn quoted(value: &[u8], out: &mut Vec<u8>) {
    if value.contains(&b'"') {
        if value.contains(&b'\'') {
            out.push(b'"');
            for &b in value {
                if b == b'"' {
                    out.extend_from_slice(b"&quot;");
                } else {
                    out.push(b);
                }
            }
            out.push(b'"');
        } else {
            out.push(b'\'');
            out.extend_from_slice(value);
            out.push(b'\'');
        }
    } else {
        out.push(b'"');
        out.extend_from_slice(value);
        out.push(b'"');
    }
}

struct Writer<'a> {
    doc: &'a Document,
    format: bool,
    out: &'a mut Vec<u8>,
}

impl Writer<'_> {
    fn is_text(&self, id: NodeId) -> bool {
        matches!(self.doc.kind(id), Kind::Text(_))
    }

    /// Whether `id` starts with `p` (`p`, `pre`, `param`: no line breaks
    /// are added inside them).
    fn starts_with_p(&self, id: Option<NodeId>) -> bool {
        id.and_then(|p| self.doc.name(p))
            .is_some_and(|n| n.starts_with('p'))
    }

    fn not_inline(name: &str) -> bool {
        element(name).is_some_and(|e| !e.inline)
    }

    fn next_sibling(&self, id: NodeId) -> Option<NodeId> {
        let parent = self.doc.parent(id)?;
        let siblings = self.doc.children(parent);
        let i = siblings.iter().position(|&c| c == id)?;
        siblings.get(i + 1).copied()
    }

    /// `htmlNodeDumpFormatOutput()` for a node and its descendants.
    fn node(&mut self, id: NodeId, parent: Option<NodeId>) {
        match self.doc.kind(id) {
            Kind::Document => {
                for &c in self.doc.children(id) {
                    if let Kind::DocumentType { .. } = self.doc.kind(c) {
                        self.doctype(c);
                    }
                }
                let children: Vec<NodeId> = self
                    .doc
                    .children(id)
                    .iter()
                    .copied()
                    .filter(|&c| !matches!(self.doc.kind(c), Kind::DocumentType { .. }))
                    .collect();
                for c in children {
                    self.node(c, Some(id));
                }
                self.out.push(b'\n');
            }
            Kind::DocumentType { .. } => {}
            Kind::Element { name, attributes } => {
                let info = element(name);
                self.out.push(b'<');
                self.out.extend_from_slice(name.as_bytes());
                for attribute in attributes {
                    self.attribute(name, &attribute.name, attribute.value.as_deref());
                }
                let children = self.doc.children(id);
                if info.is_some_and(|e| e.empty) {
                } else if children.is_empty() {
                    if !(info.is_some_and(|e| e.save_end_tag) && name != "html" && name != "body") {
                        self.out.extend_from_slice(b"></");
                        self.out.extend_from_slice(name.as_bytes());
                    }
                } else {
                    self.out.push(b'>');
                    let first = children[0];
                    let last = children[children.len() - 1];
                    if self.format
                        && Self::not_inline(name)
                        && !self.is_text(first)
                        && first != last
                        && !name.starts_with('p')
                    {
                        self.out.push(b'\n');
                    }
                    for &c in children {
                        self.node(c, Some(id));
                    }
                    if self.format
                        && Self::not_inline(name)
                        && !self.is_text(last)
                        && first != last
                        && !name.starts_with('p')
                    {
                        self.out.push(b'\n');
                    }
                    self.out.extend_from_slice(b"</");
                    self.out.extend_from_slice(name.as_bytes());
                }
                self.out.push(b'>');
                if self.format
                    && Self::not_inline(name)
                    && let Some(next) = self.next_sibling(id)
                    && !self.is_text(next)
                    && parent.is_some_and(|p| p != 0)
                    && !self.starts_with_p(parent)
                {
                    self.out.push(b'\n');
                }
            }
            Kind::Text(text) => {
                let raw = parent.and_then(|p| self.doc.name(p)).is_some_and(|n| {
                    n.eq_ignore_ascii_case("script") || n.eq_ignore_ascii_case("style")
                });
                if raw {
                    self.out.extend_from_slice(text.as_bytes());
                } else {
                    escape(text.as_bytes(), false, self.out);
                }
            }
            Kind::Cdata(text) => self.out.extend_from_slice(text.as_bytes()),
            Kind::Comment(text) => {
                self.out.extend_from_slice(b"<!--");
                self.out.extend_from_slice(text.as_bytes());
                self.out.extend_from_slice(b"-->");
            }
            Kind::ProcessingInstruction { target, data } => {
                self.out.extend_from_slice(b"<?");
                self.out.extend_from_slice(target.as_bytes());
                if let Some(data) = data {
                    self.out.push(b' ');
                    self.out.extend_from_slice(data.as_bytes());
                }
                self.out.push(b'>');
            }
        }
    }

    /// `htmlDtdDumpOutput()`.
    fn doctype(&mut self, id: NodeId) {
        let Kind::DocumentType {
            name,
            public_id,
            system_id,
        } = self.doc.kind(id)
        else {
            return;
        };
        self.out.extend_from_slice(b"<!DOCTYPE ");
        self.out
            .extend_from_slice(name.as_deref().unwrap_or("(null)").as_bytes());
        if let Some(public_id) = public_id {
            self.out.extend_from_slice(b" PUBLIC ");
            quoted(public_id.as_bytes(), self.out);
            if let Some(system_id) = system_id {
                self.out.push(b' ');
                quoted(system_id.as_bytes(), self.out);
            }
        } else if let Some(system_id) = system_id
            && system_id != "about:legacy-compat"
        {
            self.out.extend_from_slice(b" SYSTEM ");
            quoted(system_id.as_bytes(), self.out);
        }
        self.out.extend_from_slice(b">\n");
    }

    /// `htmlAttrDumpOutput()`.
    fn attribute(&mut self, element: &str, name: &str, value: Option<&[u8]>) {
        self.out.push(b' ');
        self.out.extend_from_slice(name.as_bytes());
        let Some(value) = value else { return };
        if is_boolean_attribute(name) {
            return;
        }
        self.out.push(b'=');
        let mut escaped = Vec::new();
        escape(value, true, &mut escaped);
        let uri = name.eq_ignore_ascii_case("href")
            || name.eq_ignore_ascii_case("action")
            || name.eq_ignore_ascii_case("src")
            || (name.eq_ignore_ascii_case("name") && element.eq_ignore_ascii_case("a"));
        if uri {
            let start = escaped
                .iter()
                .position(|&b| !is_blank(b))
                .unwrap_or(escaped.len());
            let mut uri_escaped = Vec::new();
            uri_escape(&escaped[start..], &mut uri_escaped);
            quoted(&uri_escaped, self.out);
        } else {
            quoted(&escaped, self.out);
        }
    }
}
