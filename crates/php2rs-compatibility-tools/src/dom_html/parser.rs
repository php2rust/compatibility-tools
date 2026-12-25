//! libxml2 2.9.14's HTML parser (`htmlParseDocument()` with the tree
//! builder of `SAX2.c`), as `DOMDocument::loadHTML()` runs it: no parser
//! options, so implied `<html>`, `<head>`, `<body>` and `<p>` elements,
//! the HTML 4 auto-closing rules, and no recovery mode. Without
//! `XML_PARSE_HUGE`, the tree builder refuses an element below more than
//! 256 open elements and the parser stops there, so the tree is at most
//! 257 elements deep, whatever the input.
//!
//! The input is UTF-8 ([`crate::dom_html::load_html`] decodes it): the markup is
//! ASCII, so characters are read as bytes, and the bytes of a multi-byte
//! character only ever land in text, attribute values, comments and
//! processing instructions.
//!
//! Upstream: none

use std::collections::HashSet;
use std::{mem, str};

use crate::dom_html::tables::{ENTITIES, START_CLOSE};
use crate::dom_html::{
    Attribute, Document, Kind, NodeId, element, is_blank, is_boolean_attribute, is_char,
};

/// `HTML_PARSER_BUFFER_SIZE`: the longest name `htmlParseHTMLName()` reads.
const NAME_LIMIT: usize = 100;
/// `HTML_PARSER_BIG_BUFFER_SIZE`: character data is reported in chunks of
/// this many bytes.
const CHUNK: usize = 1000;
/// `xmlParserMaxDepth`: the tree builder refuses an element that would be
/// opened below more than this many open elements.
const MAX_DEPTH: usize = 256;
/// The most attributes of a start tag whose names are compared one by one;
/// above it the names are in a set.
const MAX_COMPARED: usize = 16;

/// `allowPCData`: elements whose blank text `areBlanks()` keeps.
const ALLOW_PCDATA: &[&str] = &[
    "a",
    "abbr",
    "acronym",
    "address",
    "applet",
    "b",
    "bdo",
    "big",
    "blockquote",
    "body",
    "button",
    "caption",
    "center",
    "cite",
    "code",
    "dd",
    "del",
    "dfn",
    "div",
    "dt",
    "em",
    "font",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "i",
    "iframe",
    "ins",
    "kbd",
    "label",
    "legend",
    "li",
    "noframes",
    "noscript",
    "object",
    "p",
    "pre",
    "q",
    "s",
    "samp",
    "small",
    "span",
    "strike",
    "strong",
    "td",
    "th",
    "tt",
    "u",
    "var",
];

/// `htmlEndPriority`: an end tag only closes elements of lower or equal
/// priority.
fn end_priority(name: &str) -> u8 {
    match name {
        "div" => 150,
        "td" | "th" => 160,
        "tr" => 170,
        "thead" | "tbody" | "tfoot" => 180,
        "table" => 190,
        "head" | "body" => 200,
        "html" => 220,
        _ => 100,
    }
}

/// `htmlCheckAutoClose()`: whether the start tag `new` closes the open
/// element `old`.
fn closes(new: &str, old: &str) -> bool {
    START_CLOSE
        .binary_search_by(|&(o, n)| o.cmp(old).then_with(|| n.cmp(new)))
        .is_ok()
}

/// `htmlEntityLookup()`: the code point of an HTML 4 entity.
fn entity(name: &str) -> Option<u32> {
    ENTITIES.iter().find(|&&(_, n)| n == name).map(|&(v, _)| v)
}

/// The input's encoding as libxml reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// Only ASCII bytes.
    Ascii,
    /// After `<?xm` (`xmlDetectCharEncoding()`'s UTF-8): UTF-8, switched to
    /// ISO-8859-1 at the first invalid sequence or by a `<meta>` charset.
    Utf8,
}

/// The input refused: a `<meta>` charset this crate does not decode, in
/// front of non-ASCII bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unsupported;

/// Parses an HTML document as `DOMDocument::loadHTML()` does (the caller
/// refuses an empty string, as PHP does).
pub fn parse(raw: &[u8], encoding: Input) -> Result<Document, Unsupported> {
    let (input, fallback) = match encoding {
        Input::Ascii => (raw.to_vec(), None),
        Input::Utf8 => decode_utf8(raw),
    };
    let mut parser = Parser {
        input,
        raw,
        fallback,
        encoding_set: false,
        unsupported: false,
        pos: 0,
        doc: Document::new(),
        names: Vec::new(),
        nodes: Vec::new(),
        html: 0,
        depth: 0,
        eof: false,
    };
    parser.parse_document();
    if parser.unsupported {
        return Err(Unsupported);
    }
    Ok(parser.doc)
}

/// UTF-8 up to the first invalid sequence, ISO-8859-1 from there on (the
/// switch `htmlCurrentChar()` makes on that error), and where the switch
/// is in the result.
fn decode_utf8(raw: &[u8]) -> (Vec<u8>, Option<usize>) {
    match str::from_utf8(raw) {
        Ok(_) => (raw.to_vec(), None),
        Err(e) => {
            let (valid, rest) = raw.split_at(e.valid_up_to());
            let mut out = valid.to_vec();
            push_latin1(&mut out, rest);
            (out, Some(valid.len()))
        }
    }
}

/// ISO-8859-1 bytes as UTF-8.
fn push_latin1(out: &mut Vec<u8>, bytes: &[u8]) {
    for &b in bytes {
        push_utf8(out, u32::from(b));
    }
}

/// `xmlParseCharEncoding()`'s names for UTF-8 and ISO-8859-1.
fn known_encoding(name: &str) -> Option<bool> {
    match name.to_ascii_uppercase().as_str() {
        "UTF-8" | "UTF8" => Some(false),
        "ISO-8859-1" | "ISO-LATIN-1" | "ISO LATIN 1" => Some(true),
        _ => None,
    }
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "libxml's parser context flags (instate, input->encoding)"
)]
struct Parser<'a> {
    /// The input as UTF-8 (libxml's parser buffer).
    input: Vec<u8>,
    /// The bytes given to `loadHTML()`.
    raw: &'a [u8],
    /// Where the switch to ISO-8859-1 on invalid UTF-8 is in `input`.
    fallback: Option<usize>,
    /// `ctxt->input->encoding` is set: a `<meta>` charset was seen.
    encoding_set: bool,
    /// A `<meta>` charset this crate cannot decode the rest with.
    unsupported: bool,
    pos: usize,
    doc: Document,
    /// `ctxt->nameTab`: the open elements' names.
    names: Vec<String>,
    /// `ctxt->nodeTab`: the open elements.
    nodes: Vec<NodeId>,
    /// `ctxt->html`: 3 once a `<head>` was opened, 10 once a `<body>`.
    html: u8,
    /// `ctxt->depth`: misplaced `<html>`, `<head>` and `<body>` tags
    /// ignored, whose end tags are ignored too.
    depth: usize,
    /// `ctxt->instate == XML_PARSER_EOF`.
    eof: bool,
}

impl Parser<'_> {
    // ---- input (the CUR, NXT, NEXT, SKIP and CUR_CHAR macros) ----

    /// `CUR`: the current byte, 0 at the end.
    fn cur(&self) -> u8 {
        self.nxt(0)
    }

    /// `NXT(n)`.
    fn nxt(&self, n: usize) -> u8 {
        self.input.get(self.pos + n).copied().unwrap_or(0)
    }

    /// `UPP(n)`.
    fn upp(&self, n: usize) -> u8 {
        self.nxt(n).to_ascii_uppercase()
    }

    /// `CUR_CHAR`: a NUL byte inside the input reads as a space.
    fn cur_char(&self) -> u8 {
        if self.eof {
            return 0;
        }
        match self.input.get(self.pos) {
            Some(0) => b' ',
            Some(&b) => b,
            None => 0,
        }
    }

    const fn next(&mut self) {
        if self.pos < self.input.len() {
            self.pos += 1;
        }
    }

    fn skip(&mut self, n: usize) {
        self.pos = (self.pos + n).min(self.input.len());
    }

    fn skip_blanks(&mut self) {
        while is_blank(self.cur()) {
            self.pos += 1;
        }
    }

    fn name(&self) -> Option<&str> {
        self.names.last().map(String::as_str)
    }

    fn node(&self) -> Option<NodeId> {
        self.nodes.last().copied()
    }

    fn at_comment(&self) -> bool {
        self.cur() == b'<' && self.nxt(1) == b'!' && self.nxt(2) == b'-' && self.nxt(3) == b'-'
    }

    fn at_doctype(&self) -> bool {
        self.cur() == b'<'
            && self.nxt(1) == b'!'
            && (2..9).all(|i| self.upp(i) == b"DOCTYPE"[i - 2])
    }

    // ---- the tree builder (SAX2.c) ----

    fn start_element(&mut self, name: &str, attributes: Vec<(String, Option<String>)>) {
        // nodePush() refuses the element ("Excessive depth in document: 256
        // use XML_PARSE_HUGE option") and stops the parser. The element
        // is not in the tree, and nothing after its start tag is read.
        if self.nodes.len() > MAX_DEPTH {
            self.halt();
            return;
        }
        // xmlSAX2StartElement() splits the name at its prefix.
        let local = match name.split_once(':') {
            Some((prefix, local)) if !prefix.is_empty() && !local.is_empty() => local,
            _ => name,
        };
        let attributes = attributes
            .into_iter()
            .map(|(name, value)| {
                let value = match value {
                    None if is_boolean_attribute(&name) => Some(name.clone()),
                    value => value,
                };
                Attribute {
                    name,
                    value: value.map(String::into_bytes),
                }
            })
            .collect();
        let id = self.doc.create(Kind::Element {
            name: local.to_owned(),
            attributes,
        });
        match self.node() {
            Some(parent) => self.doc.append(parent, id),
            None => match self.doc.nodes[0].children.first().copied() {
                Some(first) if matches!(self.doc.kind(first), Kind::Element { .. }) => {
                    self.doc.append(first, id);
                }
                _ => self.doc.append(0, id),
            },
        }
        self.nodes.push(id);
    }

    fn end_element(&mut self) {
        self.nodes.pop();
    }

    /// `xmlHaltParser()`: the input ends here.
    const fn halt(&mut self) {
        self.eof = true;
        self.pos = self.input.len();
    }

    fn characters(&mut self, text: &[u8]) {
        if let Some(node) = self.node() {
            self.doc.append_text(node, &String::from_utf8_lossy(text));
        }
    }

    fn cdata(&mut self, text: &[u8]) {
        let Some(node) = self.node() else { return };
        let text = String::from_utf8_lossy(text);
        if let Some(&last) = self.doc.children(node).last()
            && let Kind::Cdata(content) = &mut self.doc.nodes[last].kind
        {
            content.push_str(&text);
            return;
        }
        let id = self.doc.create(Kind::Cdata(text.into_owned()));
        self.doc.append(node, id);
    }

    fn add_misc(&mut self, kind: Kind) {
        let id = self.doc.create(kind);
        let parent = self.node().unwrap_or(0);
        self.doc.append(parent, id);
    }

    /// `xmlSAX2InternalSubset()` for HTML: the document type replaces any
    /// earlier one, as the document's first child.
    fn internal_subset(
        &mut self,
        name: Option<String>,
        public_id: Option<String>,
        system_id: Option<String>,
    ) {
        let doc = &mut self.doc;
        let mut children = mem::take(&mut doc.nodes[0].children);
        children.retain(|&c| !matches!(doc.nodes[c].kind, Kind::DocumentType { .. }));
        doc.nodes[0].children = children;
        let id = doc.create(Kind::DocumentType {
            name,
            public_id,
            system_id,
        });
        doc.nodes[id].parent = Some(0);
        doc.nodes[0].children.insert(0, id);
    }

    // ---- the name stack ----

    fn name_push(&mut self, name: &str) {
        if self.html < 3 && name == "head" {
            self.html = 3;
        }
        if self.html < 10 && name == "body" {
            self.html = 10;
        }
        self.names.push(name.to_owned());
    }

    fn name_pop(&mut self) {
        self.names.pop();
    }

    /// `startElement` and `htmlnamePush()` for an implied element.
    fn open_implied(&mut self, name: &str) {
        self.name_push(name);
        self.start_element(name, Vec::new());
    }

    /// `endElement` and `htmlnamePop()` for the current element.
    fn close_current(&mut self) {
        self.end_element();
        self.name_pop();
    }

    // ---- htmlAutoClose(), htmlCheckImplied(), htmlCheckParagraph() ----

    fn auto_close(&mut self, new: Option<&str>) {
        let Some(new) = new else {
            self.auto_close_on_end();
            return;
        };
        while self.name().is_some_and(|old| closes(new, old)) {
            self.close_current();
        }
    }

    fn auto_close_on_end(&mut self) {
        while !self.names.is_empty() {
            self.close_current();
        }
    }

    /// `htmlAutoCloseOnClose()`: closes the elements an end tag ends.
    fn auto_close_on_close(&mut self, new: &str) {
        let priority = end_priority(new);
        let mut found = false;
        for name in self.names.iter().rev() {
            if name == new {
                found = true;
                break;
            }
            if end_priority(name) > priority {
                return;
            }
        }
        if !found {
            return;
        }
        while self.name().is_some_and(|name| name != new) {
            self.close_current();
        }
    }

    fn check_implied(&mut self, new: &str) {
        if new == "html" {
            return;
        }
        if self.names.is_empty() {
            self.open_implied("html");
        }
        if new == "body" || new == "head" {
            return;
        }
        if self.names.len() <= 1
            && matches!(new, "script" | "style" | "meta" | "link" | "title" | "base")
        {
            if self.html >= 3 {
                return;
            }
            self.open_implied("head");
        } else if !matches!(new, "noframes" | "frame" | "frameset") {
            if self.html >= 10 {
                return;
            }
            if self.names.iter().any(|n| n == "body" || n == "head") {
                return;
            }
            self.open_implied("body");
        }
    }

    fn check_paragraph(&mut self) {
        match self.name() {
            None | Some("html" | "head") => {
                self.auto_close(Some("p"));
                self.check_implied("p");
                self.open_implied("p");
            }
            Some(_) => {}
        }
    }

    /// `areBlanks()`: whether blank text is ignorable (it is kept all the
    /// same, but without implying a `<p>`).
    fn are_blanks(&self, text: &[u8]) -> bool {
        if !text.iter().all(|&b| is_blank(b)) {
            return false;
        }
        match self.cur() {
            0 => return true,
            b'<' => {}
            _ => return false,
        }
        let Some(name) = self.name() else {
            return true;
        };
        if name == "html" || name == "head" {
            return true;
        }
        if name == "body"
            && let Some(Kind::DocumentType {
                public_id: Some(id),
                ..
            }) = self
                .doc
                .children(0)
                .iter()
                .map(|&c| self.doc.kind(c))
                .find(|k| matches!(k, Kind::DocumentType { .. }))
            && (id.eq_ignore_ascii_case("-//W3C//DTD HTML 4.01//EN")
                || id.eq_ignore_ascii_case("-//W3C//DTD HTML 4//EN"))
        {
            return true;
        }
        let Some(node) = self.node() else {
            return false;
        };
        let last = self
            .doc
            .children(node)
            .iter()
            .rev()
            .copied()
            .find(|&c| !matches!(self.doc.kind(c), Kind::Comment(_)));
        match last {
            None => !ALLOW_PCDATA.contains(&name),
            Some(last) => match self.doc.kind(last) {
                Kind::Text(_) => false,
                Kind::Element { name, .. } => !ALLOW_PCDATA.contains(&name.as_str()),
                _ => true,
            },
        }
    }

    // ---- names, attributes, references ----

    /// `htmlParseHTMLName()`: a tag or attribute name, lowercased.
    fn parse_html_name(&mut self) -> Option<String> {
        let c = self.cur();
        if !c.is_ascii_alphabetic() && c != b'_' && c != b':' && c != b'.' {
            return None;
        }
        let mut name = String::new();
        while name.len() < NAME_LIMIT {
            let c = self.cur();
            if !(c.is_ascii_alphanumeric() || matches!(c, b':' | b'-' | b'_' | b'.')) {
                break;
            }
            name.push(char::from(c.to_ascii_lowercase()));
            self.next();
        }
        Some(name)
    }

    /// `htmlParseHTMLName_nonInvasive()`: the name of the start tag at
    /// `<`, without reading it.
    fn peek_html_name(&self) -> Option<String> {
        let c = self.nxt(1);
        if !c.is_ascii_alphabetic() && c != b'_' && c != b':' {
            return None;
        }
        let mut name = String::new();
        let mut i = 1;
        while name.len() < NAME_LIMIT {
            let c = self.nxt(i);
            if !(c.is_ascii_alphanumeric() || matches!(c, b':' | b'-' | b'_' | b'.')) {
                break;
            }
            name.push(char::from(c.to_ascii_lowercase()));
            i += 1;
        }
        Some(name)
    }

    /// `htmlParseName()`: an entity, document type or PI target name.
    fn parse_name(&mut self) -> Option<String> {
        let c = self.cur();
        if !c.is_ascii_alphabetic() && c != b'_' && c != b':' {
            return None;
        }
        let start = self.pos;
        while matches!(self.cur(), b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'-' | b':' | b'.')
        {
            self.pos += 1;
        }
        Some(String::from_utf8_lossy(&self.input[start..self.pos]).into_owned())
    }

    /// `htmlParseCharRef()`: the code point, 0 for none or one XML does
    /// not allow.
    fn parse_char_ref(&mut self) -> u32 {
        let mut value: u32 = 0;
        if self.cur() == b'&' && self.nxt(1) == b'#' && matches!(self.nxt(2), b'x' | b'X') {
            self.skip(3);
            while self.cur() != b';' {
                let Some(digit) = char::from(self.cur()).to_digit(16) else {
                    break;
                };
                if value < 0x11_0000 {
                    value = value * 16 + digit;
                }
                self.next();
            }
            if self.cur() == b';' {
                self.next();
            }
        } else if self.cur() == b'&' && self.nxt(1) == b'#' {
            self.skip(2);
            while self.cur() != b';' {
                let Some(digit) = char::from(self.cur()).to_digit(10) else {
                    break;
                };
                if value < 0x11_0000 {
                    value = value * 10 + digit;
                }
                self.next();
            }
            if self.cur() == b';' {
                self.next();
            }
        }
        if is_char(value) { value } else { 0 }
    }

    /// `htmlParseEntityRef()` at `&`: the name read (if any) and the
    /// entity's code point when the name is an HTML 4 entity followed by
    /// `;` (which is read too).
    fn parse_entity_ref(&mut self) -> (Option<String>, Option<u32>) {
        self.next();
        let Some(name) = self.parse_name() else {
            return (None, None);
        };
        if self.cur() == b';' {
            let value = entity(&name);
            if value.is_some() {
                self.next();
            }
            (Some(name), value)
        } else {
            (Some(name), None)
        }
    }

    /// `htmlParseHTMLAttribute()`: an attribute value up to `stop` (or,
    /// for 0, a blank or `>`), references replaced; a NUL ends the value,
    /// as libxml's C string does.
    fn parse_attribute_value_until(&mut self, stop: u8) -> String {
        let mut out: Vec<u8> = Vec::new();
        while self.cur() != 0 && self.cur() != stop {
            if stop == 0 && (self.cur() == b'>' || is_blank(self.cur())) {
                break;
            }
            if self.cur() == b'&' {
                if self.nxt(1) == b'#' {
                    push_utf8(&mut out, self.parse_char_ref());
                } else {
                    match self.parse_entity_ref() {
                        (None, _) => out.push(b'&'),
                        (Some(name), None) => {
                            out.push(b'&');
                            out.extend_from_slice(name.as_bytes());
                        }
                        (Some(_), Some(value)) => push_utf8(&mut out, value),
                    }
                }
            } else if self.fallback == Some(self.pos) {
                // The switch to ISO-8859-1 happens on this byte:
                // htmlCurrentChar() returns the first byte of its UTF-8
                // form (0xC2 or 0xC3) and NEXT skips the whole character.
                push_utf8(&mut out, u32::from(self.cur()));
                self.skip(2);
            } else {
                out.push(self.cur_char());
                self.next();
            }
        }
        if let Some(nul) = out.iter().position(|&b| b == 0) {
            out.truncate(nul);
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    /// `htmlParseAttValue()`.
    fn parse_att_value(&mut self) -> String {
        match self.cur() {
            quote @ (b'"' | b'\'') => {
                self.next();
                let value = self.parse_attribute_value_until(quote);
                if self.cur() == quote {
                    self.next();
                }
                value
            }
            _ => self.parse_attribute_value_until(0),
        }
    }

    /// `htmlParseAttribute()`: the name, and the value if there is `=`.
    fn parse_attribute(&mut self) -> Option<(String, Option<String>)> {
        let name = self.parse_html_name()?;
        self.skip_blanks();
        let value = if self.cur() == b'=' {
            self.next();
            self.skip_blanks();
            Some(self.parse_att_value())
        } else {
            None
        };
        Some((name, value))
    }

    // ---- markup ----

    /// `htmlParseStartTag()`: `Err(())` for no tag (-1), `Ok(true)` for a
    /// misplaced `<html>`, `<head>` or `<body>` that is dropped.
    fn parse_start_tag(&mut self) -> Result<bool, ()> {
        if self.eof || self.cur() != b'<' {
            return Err(());
        }
        self.next();
        let Some(name) = self.parse_html_name() else {
            while self.cur() != 0 && self.cur() != b'>' && !self.eof {
                self.next();
            }
            return Err(());
        };
        self.auto_close(Some(&name));
        self.check_implied(&name);
        let mut discard = false;
        if !self.names.is_empty() && name == "html" {
            discard = true;
            self.depth += 1;
        }
        if self.names.len() != 1 && name == "head" {
            discard = true;
            self.depth += 1;
        }
        if name == "body" {
            for _ in self.names.iter().filter(|n| *n == "body") {
                discard = true;
                self.depth += 1;
            }
        }
        self.skip_blanks();
        let mut attributes: Vec<(String, Option<String>)> = Vec::new();
        // The names in `attributes`, once there are too many to compare a
        // new name with each of them (libxml does, at any number).
        let mut seen: Option<HashSet<String>> = None;
        while self.cur() != 0 && self.cur() != b'>' && !(self.cur() == b'/' && self.nxt(1) == b'>')
        {
            if let Some((attribute, value)) = self.parse_attribute() {
                // An attribute given twice keeps its first value.
                let repeated = match &mut seen {
                    Some(seen) => !seen.insert(attribute.clone()),
                    None => attributes.iter().any(|(n, _)| *n == attribute),
                };
                if !repeated {
                    attributes.push((attribute, value));
                    if seen.is_none() && attributes.len() > MAX_COMPARED {
                        seen = Some(attributes.iter().map(|(n, _)| n.clone()).collect());
                    }
                }
            } else {
                while self.cur() != 0
                    && !is_blank(self.cur())
                    && self.cur() != b'>'
                    && !(self.cur() == b'/' && self.nxt(1) == b'>')
                {
                    self.next();
                }
            }
            self.skip_blanks();
        }
        if name == "meta" && !attributes.is_empty() {
            self.check_meta(&attributes);
        }
        if !discard {
            self.name_push(&name);
            self.start_element(&name, attributes);
        }
        Ok(discard)
    }

    /// `htmlCheckMeta()`: a `charset` attribute, or `http-equiv=
    /// "Content-Type"` with a `content` naming a charset.
    fn check_meta(&mut self, attributes: &[(String, Option<String>)]) {
        let mut http = false;
        let mut content = None;
        for (name, value) in attributes {
            let Some(value) = value else { continue };
            if name.eq_ignore_ascii_case("http-equiv") && value.eq_ignore_ascii_case("Content-Type")
            {
                http = true;
            } else if name.eq_ignore_ascii_case("charset") {
                self.check_encoding_direct(value);
            } else if name.eq_ignore_ascii_case("content") {
                content = Some(value.clone());
            }
        }
        if http && let Some(content) = content {
            self.check_encoding(&content);
        }
    }

    /// `htmlCheckEncoding()`: the charset in a `Content-Type` value.
    fn check_encoding(&mut self, content: &str) {
        let lower = content.to_ascii_lowercase();
        let Some(at) = lower.find("charset") else {
            return;
        };
        let mut rest = &content[at + 7..];
        if rest.as_bytes().first().is_some_and(|&b| is_blank(b)) {
            let Some(eq) = content.find('=') else { return };
            rest = &content[eq..];
        }
        if let Some(encoding) = rest.strip_prefix('=') {
            self.check_encoding_direct(encoding);
        }
    }

    /// `htmlCheckEncodingDirect()`: the first charset named switches the
    /// rest of the input to it.
    fn check_encoding_direct(&mut self, encoding: &str) {
        if self.encoding_set {
            return;
        }
        self.encoding_set = true;
        let encoding = encoding.trim_start_matches([' ', '\t']);
        // The input from here on, in the bytes given to loadHTML().
        let rest_is_ascii = match self.fallback {
            Some(at) if at <= self.pos => self.input[self.pos..].is_ascii(),
            _ => self.raw.get(self.pos..).is_none_or(<[u8]>::is_ascii),
        };
        match known_encoding(encoding) {
            // UTF-8 switches nothing; ASCII reads the same in every
            // encoding these documents use.
            Some(false) => {}
            _ if rest_is_ascii => {}
            Some(true) => match self.fallback {
                // Already ISO-8859-1.
                Some(at) if at <= self.pos => {}
                _ => {
                    self.input.truncate(self.pos);
                    push_latin1(&mut self.input, &self.raw[self.pos..]);
                    self.fallback = None;
                }
            },
            None => {
                self.unsupported = true;
                self.eof = true;
            }
        }
    }

    /// `htmlParseEndTag()`: whether the current element was closed.
    fn parse_end_tag(&mut self) -> bool {
        if self.cur() != b'<' || self.nxt(1) != b'/' {
            return false;
        }
        self.skip(2);
        let Some(name) = self.parse_html_name() else {
            return false;
        };
        self.skip_blanks();
        while self.cur() != 0 && self.cur() != b'>' {
            self.next();
        }
        if self.cur() == b'>' {
            self.next();
        }
        if self.depth > 0 && matches!(name.as_str(), "html" | "body" | "head") {
            self.depth -= 1;
            return false;
        }
        if !self.names.contains(&name) {
            return false;
        }
        self.auto_close_on_close(&name);
        if self.name() == Some(name.as_str()) {
            self.close_current();
            true
        } else {
            false
        }
    }

    /// `htmlParseElementInternal()`.
    fn parse_element(&mut self) {
        if self.eof {
            return;
        }
        let failed = self.parse_start_tag();
        let name = self.name().map(str::to_owned);
        let (Ok(_), Some(name)) = (failed, name) else {
            if self.cur() == b'>' {
                self.next();
            }
            return;
        };
        let info = element(&name);
        if self.cur() == b'/' && self.nxt(1) == b'>' {
            self.skip(2);
            self.close_current();
            return;
        }
        if self.cur() == b'>' {
            self.next();
        } else {
            // Couldn't find end of Start Tag: the element ends here.
            if self.name() == Some(name.as_str()) {
                self.end_element();
                self.name_pop();
            }
            self.finish_element();
            return;
        }
        if info.is_some_and(|e| e.empty) {
            self.close_current();
        }
    }

    /// `htmlParserFinishElementParsing()`.
    fn finish_element(&mut self) {
        if self.cur() == 0 {
            self.auto_close_on_end();
        }
    }

    /// `htmlParseScript()`: the content of `<script>` or `<style>` up to
    /// `</` and a letter.
    fn parse_script(&mut self) {
        let mut buf = Vec::new();
        loop {
            let c = self.cur_char();
            if c == 0 {
                break;
            }
            if c == b'<' && self.nxt(1) == b'/' && self.nxt(2).is_ascii_alphabetic() {
                break;
            }
            if is_char(u32::from(c)) {
                buf.push(c);
            }
            self.next();
        }
        if !buf.is_empty() {
            self.cdata(&buf);
        }
    }

    /// Reports a chunk of character data.
    fn char_data(&mut self, buf: &[u8]) {
        if !self.are_blanks(buf) {
            self.check_paragraph();
        }
        self.characters(buf);
    }

    /// `htmlParseCharData()`.
    fn parse_char_data(&mut self) {
        let mut buf = Vec::new();
        loop {
            let c = self.cur_char();
            if c == b'<' || c == b'&' || c == 0 {
                break;
            }
            if is_char(u32::from(c)) {
                buf.push(c);
            }
            // libxml copies whole characters, then flushes: never inside
            // a UTF-8 sequence.
            if buf.len() >= CHUNK && !(0x80..0xc0).contains(&self.nxt(1)) {
                self.char_data(&buf);
                buf.clear();
            }
            self.next();
        }
        if buf.is_empty() {
            if self.cur_char() == 0 {
                self.eof = true;
            }
        } else {
            self.char_data(&buf);
        }
    }

    /// `htmlParsePI()`.
    fn parse_pi(&mut self) {
        if self.cur() != b'<' || self.nxt(1) != b'?' {
            return;
        }
        self.skip(2);
        let Some(target) = self.parse_name() else {
            return;
        };
        if self.cur() == b'>' {
            self.skip(1);
            self.add_misc(Kind::ProcessingInstruction { target, data: None });
            return;
        }
        self.skip_blanks();
        let mut buf = Vec::new();
        loop {
            let c = self.cur_char();
            if c == 0 || c == b'>' {
                break;
            }
            if is_char(u32::from(c)) {
                buf.push(c);
            }
            self.next();
        }
        if self.cur_char() == b'>' {
            self.skip(1);
            self.add_misc(Kind::ProcessingInstruction {
                target,
                data: Some(String::from_utf8_lossy(&buf).into_owned()),
            });
        }
    }

    /// `htmlParseComment()`.
    fn parse_comment(&mut self) {
        if !self.at_comment() {
            return;
        }
        self.skip(4);
        let mut buf = Vec::new();
        let q = self.cur_char();
        if q == 0 {
            return;
        }
        self.next();
        let r = self.cur_char();
        if r == 0 {
            return;
        }
        self.next();
        let (mut q, mut r) = (q, r);
        let mut cur = self.cur_char();
        while cur != 0 && (cur != b'>' || r != b'-' || q != b'-') {
            self.next();
            let next = self.cur_char();
            if q == b'-' && r == b'-' && cur == b'!' && next == b'>' {
                cur = b'>';
                break;
            }
            if is_char(u32::from(q)) {
                buf.push(q);
            }
            q = r;
            r = cur;
            cur = next;
        }
        if cur == b'>' {
            self.next();
            self.add_misc(Kind::Comment(String::from_utf8_lossy(&buf).into_owned()));
        }
    }

    /// `htmlParseSystemLiteral()` and `htmlParsePubidLiteral()`.
    fn parse_literal(&mut self, pubid: bool) -> Option<String> {
        let quote = self.cur();
        if quote != b'"' && quote != b'\'' {
            return None;
        }
        self.next();
        let start = self.pos;
        let mut error = false;
        while self.cur() != 0 && self.cur() != quote {
            let c = self.cur();
            let ok = if pubid {
                c.is_ascii_alphanumeric()
                    || matches!(
                        c,
                        b' ' | b'\r'
                            | b'\n'
                            | b'-'
                            | b'\''
                            | b'('
                            | b')'
                            | b'+'
                            | b','
                            | b'.'
                            | b'/'
                            | b':'
                            | b'='
                            | b'?'
                            | b';'
                            | b'!'
                            | b'*'
                            | b'#'
                            | b'@'
                            | b'$'
                            | b'_'
                            | b'%'
                    )
            } else {
                is_char(u32::from(c))
            };
            error |= !ok;
            self.next();
        }
        if self.cur() != quote {
            return None;
        }
        let literal = String::from_utf8_lossy(&self.input[start..self.pos]).into_owned();
        self.next();
        (!error).then_some(literal)
    }

    /// `htmlParseDocTypeDecl()`.
    fn parse_doctype(&mut self) {
        self.skip(9);
        self.skip_blanks();
        let name = self.parse_name();
        self.skip_blanks();
        let mut public_id = None;
        let mut system_id = None;
        if (0..6).all(|i| self.upp(i) == b"SYSTEM"[i]) {
            self.skip(6);
            self.skip_blanks();
            system_id = self.parse_literal(false);
        } else if (0..6).all(|i| self.upp(i) == b"PUBLIC"[i]) {
            self.skip(6);
            self.skip_blanks();
            public_id = self.parse_literal(true);
            self.skip_blanks();
            if matches!(self.cur(), b'"' | b'\'') {
                system_id = self.parse_literal(false);
            }
        }
        self.skip_blanks();
        while self.cur() != 0 && self.cur() != b'>' {
            self.next();
        }
        if self.cur() == b'>' {
            self.next();
        }
        self.internal_subset(name, public_id, system_id);
    }

    /// `htmlParseReference()`.
    fn parse_reference(&mut self) {
        if self.cur() != b'&' {
            return;
        }
        if self.nxt(1) == b'#' {
            let c = self.parse_char_ref();
            if c == 0 {
                return;
            }
            let mut out = Vec::new();
            push_utf8(&mut out, c);
            self.check_paragraph();
            self.characters(&out);
            return;
        }
        let (name, value) = self.parse_entity_ref();
        self.check_paragraph();
        match (name, value) {
            (None, _) => self.characters(b"&"),
            (Some(name), None | Some(0)) => {
                self.characters(b"&");
                self.characters(name.as_bytes());
            }
            (Some(_), Some(value)) => {
                let mut out = Vec::new();
                push_utf8(&mut out, value);
                self.characters(&out);
            }
        }
    }

    /// `htmlParseContentInternal()`.
    fn parse_content(&mut self) {
        let mut current = self.name().map(str::to_owned);
        let mut depth = self.names.len();
        loop {
            if self.eof {
                break;
            }
            if self.cur() == b'<' && self.nxt(1) == b'/' {
                if self.parse_end_tag() && (current.is_some() || self.names.is_empty()) {
                    current = self.name().map(str::to_owned);
                    depth = self.names.len();
                }
                continue;
            } else if self.cur() == b'<'
                && (self.nxt(1).is_ascii_alphabetic() || matches!(self.nxt(1), b'_' | b':'))
            {
                let Some(name) = self.peek_html_name() else {
                    self.finish_element();
                    current = self.name().map(str::to_owned);
                    depth = self.names.len();
                    continue;
                };
                if self.name().is_some_and(|open| closes(&name, open)) {
                    self.auto_close(Some(&name));
                    continue;
                }
            }
            if !self.names.is_empty()
                && depth >= self.names.len()
                && current.as_deref() != self.name()
            {
                self.finish_element();
                current = self.name().map(str::to_owned);
                depth = self.names.len();
                continue;
            }
            if self.cur() != 0 && matches!(current.as_deref(), Some("script" | "style")) {
                self.parse_script();
                continue;
            }
            if self.at_doctype() {
                self.parse_doctype();
            }
            if self.at_comment() {
                self.parse_comment();
            } else if self.cur() == b'<' && self.nxt(1) == b'?' {
                self.parse_pi();
            } else if self.cur() == b'<' && self.nxt(1).is_ascii_alphabetic() {
                self.parse_element();
                current = self.name().map(str::to_owned);
                depth = self.names.len();
            } else if self.cur() == b'<' {
                self.characters(b"<");
                self.next();
            } else if self.cur() == b'&' {
                self.parse_reference();
            } else if self.cur() == 0 {
                self.auto_close_on_end();
                break;
            } else {
                self.parse_char_data();
            }
        }
    }

    /// `htmlParseDocument()`.
    fn parse_document(&mut self) {
        self.html = 1;
        self.skip_blanks();
        while self.at_comment() || (self.cur() == b'<' && self.nxt(1) == b'?') {
            self.parse_comment();
            self.parse_pi();
            self.skip_blanks();
        }
        if self.at_doctype() {
            self.parse_doctype();
        }
        self.skip_blanks();
        while self.at_comment() || (self.cur() == b'<' && self.nxt(1) == b'?') {
            self.parse_comment();
            self.parse_pi();
            self.skip_blanks();
        }
        self.parse_content();
        if self.cur() == 0 {
            self.auto_close_on_end();
        }
        let has_doctype = self
            .doc
            .children(0)
            .iter()
            .any(|&c| matches!(self.doc.kind(c), Kind::DocumentType { .. }));
        if !has_doctype {
            self.internal_subset(
                Some("html".to_owned()),
                Some("-//W3C//DTD HTML 4.0 Transitional//EN".to_owned()),
                Some("http://www.w3.org/TR/REC-html40/loose.dtd".to_owned()),
            );
        }
    }
}

/// Appends a code point as UTF-8 (a NUL for 0, as libxml writes it).
fn push_utf8(out: &mut Vec<u8>, c: u32) {
    match char::from_u32(c) {
        Some(ch) => {
            let mut buf = [0; 4];
            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
        }
        None => out.push(0),
    }
}
