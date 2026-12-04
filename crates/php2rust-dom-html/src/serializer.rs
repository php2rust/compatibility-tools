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

use std::fmt::Write as _;

use crate::tables::ENTITIES;
use crate::{Document, Kind, NodeId, element, is_blank, is_boolean_attribute};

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
    let mut out = String::new();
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
    let mut out = String::new();
    let mut writer = Writer {
        doc,
        format,
        out: &mut out,
    };
    writer.node(node, doc.parent(node));
    out.into_bytes()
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
                && value.eq_ignore_ascii_case("Content-Type")
            {
                http = true;
            } else if attribute.name.eq_ignore_ascii_case("content") {
                content = Some(value.as_str());
            }
            if let (true, Some(content)) = (http, content) {
                return charset(content);
            }
        }
    }
    None
}

/// The charset of a `Content-Type` value, as libxml finds it.
fn charset(content: &str) -> Option<String> {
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

/// The output encoder.
fn encode(text: &str, encoding: Encoding) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        let code = u32::from(c);
        if let Ok(byte) = u8::try_from(c)
            && (byte < 0x80 || matches!(encoding, Encoding::Latin1))
        {
            out.push(byte);
            continue;
        }
        match encoding {
            Encoding::Utf8 => {
                let mut buf = [0; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            }
            Encoding::Html => match entity_name(code) {
                Some(name) => {
                    out.push(b'&');
                    out.extend_from_slice(name.as_bytes());
                    out.push(b';');
                }
                None => out.extend_from_slice(format!("&#{code};").as_bytes()),
            },
            Encoding::Latin1 | Encoding::Ascii => {
                out.extend_from_slice(format!("&#{code};").as_bytes());
            }
        }
    }
    out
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
/// for `attribute`) for an HTML document.
fn escape(text: &str, attribute: bool, out: &mut String) {
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        match c {
            '<' => {
                if attribute
                    && rest.starts_with("<!--")
                    && let Some(end) = rest.find("-->")
                {
                    out.push_str(&rest[..end + 3]);
                    rest = &rest[end + 3..];
                    continue;
                }
                out.push_str("&lt;");
            }
            '>' => out.push_str("&gt;"),
            '&' => {
                if attribute
                    && rest[1..].starts_with('{')
                    && let Some(end) = rest.find('}')
                {
                    out.push_str(&rest[..=end]);
                    rest = &rest[end + 1..];
                    continue;
                }
                out.push_str("&amp;");
            }
            '\n' | '\t' | '\r' => out.push(c),
            c if u32::from(c) >= 0x20 => out.push(c),
            _ => {}
        }
        rest = &rest[c.len_utf8()..];
    }
}

/// `xmlURIEscapeStr(value, "@/:=?;#%&,+<>")`.
fn uri_escape(value: &str, out: &mut String) {
    for &b in value.as_bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) || b"@/:=?;#%&,+<>".contains(&b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
}

/// `xmlBufWriteQuotedString()`.
fn quoted(value: &str, out: &mut String) {
    if value.contains('"') {
        if value.contains('\'') {
            out.push('"');
            out.push_str(&value.replace('"', "&quot;"));
            out.push('"');
        } else {
            out.push('\'');
            out.push_str(value);
            out.push('\'');
        }
    } else {
        out.push('"');
        out.push_str(value);
        out.push('"');
    }
}

struct Writer<'a> {
    doc: &'a Document,
    format: bool,
    out: &'a mut String,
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
                self.out.push('\n');
            }
            Kind::DocumentType { .. } => {}
            Kind::Element { name, attributes } => {
                let info = element(name);
                self.out.push('<');
                self.out.push_str(name);
                for attribute in attributes {
                    self.attribute(name, &attribute.name, attribute.value.as_deref());
                }
                let children = self.doc.children(id);
                if info.is_some_and(|e| e.empty) {
                } else if children.is_empty() {
                    if !(info.is_some_and(|e| e.save_end_tag) && name != "html" && name != "body") {
                        self.out.push_str("></");
                        self.out.push_str(name);
                    }
                } else {
                    self.out.push('>');
                    let first = children[0];
                    let last = children[children.len() - 1];
                    if self.format
                        && Self::not_inline(name)
                        && !self.is_text(first)
                        && first != last
                        && !name.starts_with('p')
                    {
                        self.out.push('\n');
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
                        self.out.push('\n');
                    }
                    self.out.push_str("</");
                    self.out.push_str(name);
                }
                self.out.push('>');
                if self.format
                    && Self::not_inline(name)
                    && let Some(next) = self.next_sibling(id)
                    && !self.is_text(next)
                    && parent.is_some_and(|p| p != 0)
                    && !self.starts_with_p(parent)
                {
                    self.out.push('\n');
                }
            }
            Kind::Text(text) => {
                let raw = parent.and_then(|p| self.doc.name(p)).is_some_and(|n| {
                    n.eq_ignore_ascii_case("script") || n.eq_ignore_ascii_case("style")
                });
                if raw {
                    self.out.push_str(text);
                } else {
                    escape(text, false, self.out);
                }
            }
            Kind::Cdata(text) => self.out.push_str(text),
            Kind::Comment(text) => {
                self.out.push_str("<!--");
                self.out.push_str(text);
                self.out.push_str("-->");
            }
            Kind::ProcessingInstruction { target, data } => {
                self.out.push_str("<?");
                self.out.push_str(target);
                if let Some(data) = data {
                    self.out.push(' ');
                    self.out.push_str(data);
                }
                self.out.push('>');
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
        self.out.push_str("<!DOCTYPE ");
        self.out.push_str(name.as_deref().unwrap_or("(null)"));
        if let Some(public_id) = public_id {
            self.out.push_str(" PUBLIC ");
            quoted(public_id, self.out);
            if let Some(system_id) = system_id {
                self.out.push(' ');
                quoted(system_id, self.out);
            }
        } else if let Some(system_id) = system_id
            && system_id != "about:legacy-compat"
        {
            self.out.push_str(" SYSTEM ");
            quoted(system_id, self.out);
        }
        self.out.push_str(">\n");
    }

    /// `htmlAttrDumpOutput()`.
    fn attribute(&mut self, element: &str, name: &str, value: Option<&str>) {
        self.out.push(' ');
        self.out.push_str(name);
        let Some(value) = value else { return };
        if is_boolean_attribute(name) {
            return;
        }
        self.out.push('=');
        let mut escaped = String::new();
        escape(value, true, &mut escaped);
        let uri = name.eq_ignore_ascii_case("href")
            || name.eq_ignore_ascii_case("action")
            || name.eq_ignore_ascii_case("src")
            || (name.eq_ignore_ascii_case("name") && element.eq_ignore_ascii_case("a"));
        if uri {
            let trimmed = escaped.trim_start_matches(|c: char| c.is_ascii() && is_blank(c as u8));
            let mut uri_escaped = String::new();
            uri_escape(trimmed, &mut uri_escaped);
            quoted(&uri_escaped, self.out);
        } else {
            quoted(&escaped, self.out);
        }
    }
}
