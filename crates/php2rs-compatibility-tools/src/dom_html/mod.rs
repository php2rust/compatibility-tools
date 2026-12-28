//! `DOMDocument::loadHTML()` and `saveHTML()` as PHP 8.4.27 runs them on
//! libxml2 2.9.14.
//!
//! libxml's HTML 4 parser ([`load_html`]) and serializer ([`save_html`]),
//! and the tree they build. Unlike the rest of this repository, the rules
//! here are derived from libxml2 2.9.14's own sources (`HTMLparser.c`,
//! `HTMLtree.c`, `SAX2.c`, `entities.c`; MIT, copyright (C) 1998-2012
//! Daniel Veillard, `LICENSE-libxml2`), by the owner's exception in the
//! repository's AGENTS.md; they are checked against what PHP produces
//! (`tests/data/load_html.json`).
//!
//! Upstream: none

mod encodings;
mod parser;
mod serializer;
pub mod tables;

use std::error::Error;
use std::fmt;

/// Why [`load_html`] did not load a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadError {
    /// `''`: PHP throws a `ValueError` ([`LoadError::MESSAGE`]).
    Empty,
    /// Bytes above 0x7F in a document that does not start with `<?xm`
    /// (libxml would guess the encoding: a `<meta>` charset further on,
    /// else ISO-8859-1), or a `<meta>` charset in front of them which they
    /// cannot be decoded with.
    Refused,
}

impl LoadError {
    /// `ValueError`'s message for an empty string.
    pub const MESSAGE: &'static str =
        "DOMDocument::loadHTML(): Argument #1 ($source) must not be empty";
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str(Self::MESSAGE),
            Self::Refused => f.write_str("non-ASCII HTML without a UTF-8 signal is not supported"),
        }
    }
}

impl Error for LoadError {}

/// `$doc->loadHTML($source)` with no options, libxml's errors dropped
/// (`libxml_use_internal_errors(true)`).
///
/// The bytes are read as libxml reads them: ASCII as it is; after a
/// leading `<?xm` (the `<?xml encoding="UTF-8">` callers put first), as
/// UTF-8 up to the first invalid sequence and as ISO-8859-1 from there on,
/// or from a `<meta>` naming another charset on, as that charset.
///
/// # Errors
///
/// [`LoadError::Empty`] for `''`; [`LoadError::Refused`] for other
/// non-ASCII input, and for what cannot be decoded with the charset of a
/// `<meta>` in front of it.
pub fn load_html(source: &[u8]) -> Result<Document, LoadError> {
    let loaded = load_html_with(source, false)?;
    if loaded.is_undecodable {
        return Err(LoadError::Refused);
    }
    Ok(loaded.document)
}

/// What [`load_html_with`] loaded.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub document: Document,
    /// `$doc->encoding`: the first `<meta>` charset, as it is written.
    pub encoding: Option<String>,
    /// Whether bytes after that `<meta>` cannot be decoded with its charset.
    /// libxml reports `XML_I18N_CONV_FAILED` and stops somewhere in them;
    /// here the document ends at the `<meta>`.
    pub is_undecodable: bool,
}

/// [`load_html`], with libxml's `HTML_PARSE_IGNORE_ENC` when
/// `ignores_declared_encoding` is set: no `<meta>` charset counts then.
///
/// # Errors
///
/// [`LoadError::Empty`] for `''`; [`LoadError::Refused`] for non-ASCII
/// input which does not start with `<?xm`.
pub fn load_html_with(source: &[u8], ignores_declared_encoding: bool) -> Result<Loaded, LoadError> {
    if source.is_empty() {
        return Err(LoadError::Empty);
    }
    let encoding = if source.is_ascii() {
        parser::Input::Ascii
    } else if source.starts_with(b"<?xm") {
        parser::Input::Utf8
    } else {
        return Err(LoadError::Refused);
    };
    Ok(parser::parse(source, encoding, ignores_declared_encoding))
}

/// `$doc->saveHTML()` with `$doc->formatOutput` (true adds libxml's
/// newlines between block elements).
///
/// The output goes through libxml's output encoder, as PHP's does: with
/// no `<meta http-equiv="Content-Type">` (or a `<meta charset>`, which
/// libxml 2.9.14 does not read) its "HTML" encoder, entities and
/// character references above U+007F; ISO-8859-1 and US-ASCII as libxml
/// converts to them. Attribute bytes that are not UTF-8 are decoded as
/// those encoders decode them, and where an encoder fails libxml stops
/// writing: the output ends there, as PHP's string does.
///
/// # Errors
///
/// [`SaveError`] when the document's `<meta http-equiv="Content-Type">`
/// names a charset other than UTF-8, ISO-8859-1 and US-ASCII.
pub fn save_html(doc: &Document, format_output: bool) -> Result<Vec<u8>, SaveError> {
    serializer::serialize(doc, format_output).ok_or(SaveError)
}

/// `$doc->saveHTML($node)` with `$doc->formatOutput`: the node and its
/// descendants as libxml's `htmlNodeDumpFormatOutput()` writes them with
/// no encoding, so characters above U+007F stay UTF-8.
#[must_use]
pub fn save_html_node(doc: &Document, node: NodeId, format_output: bool) -> Vec<u8> {
    serializer::serialize_node(doc, node, format_output)
}

/// [`save_html`] refused the document: its `<meta>` charset is one libxml
/// would convert to with iconv.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveError;

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            "saveHTML() to a charset other than UTF-8, ISO-8859-1 and US-ASCII is not supported",
        )
    }
}

impl Error for SaveError {}

/// A node id: the index in [`Document::nodes`]. The document is node 0.
pub type NodeId = usize;

/// An attribute: libxml keeps an attribute written without a value
/// (`<p hidden>`) as one with no children, which the serializer writes
/// as its name alone.
///
/// The value is bytes, as libxml keeps it: `DOMElement::setAttribute()`
/// stores what it is given, UTF-8 or not, and the serializer writes it
/// as libxml does (see [`save_html`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribute {
    pub name: String,
    pub value: Option<Vec<u8>>,
}

impl Attribute {
    /// The attribute's string value (`''` for one without a value).
    #[must_use]
    pub fn value(&self) -> &[u8] {
        self.value.as_deref().unwrap_or_default()
    }
}

/// What a node is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Document,
    /// `<!DOCTYPE name PUBLIC "public" "system">`.
    DocumentType {
        name: Option<String>,
        public_id: Option<String>,
        system_id: Option<String>,
    },
    Element {
        name: String,
        attributes: Vec<Attribute>,
    },
    Text(String),
    /// The content of `<script>` and `<style>`, which libxml keeps as
    /// CDATA sections and writes as it is.
    Cdata(String),
    Comment(String),
    ProcessingInstruction {
        target: String,
        data: Option<String>,
    },
}

/// A node of the tree.
#[derive(Debug, Clone)]
pub struct Node {
    pub kind: Kind,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
}

/// An HTML document (libxml's `htmlDocPtr`).
#[derive(Debug, Clone)]
pub struct Document {
    pub nodes: Vec<Node>,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    /// An empty document.
    #[must_use]
    pub fn new() -> Self {
        Self {
            nodes: vec![Node {
                kind: Kind::Document,
                parent: None,
                children: Vec::new(),
            }],
        }
    }

    /// A new node, not yet in the tree.
    pub fn create(&mut self, kind: Kind) -> NodeId {
        self.nodes.push(Node {
            kind,
            parent: None,
            children: Vec::new(),
        });
        self.nodes.len() - 1
    }

    /// Appends `child` to `parent`'s children.
    pub fn append(&mut self, parent: NodeId, child: NodeId) {
        self.nodes[child].parent = Some(parent);
        self.nodes[parent].children.push(child);
    }

    /// Appends text to `parent`: to its last child when that is a text
    /// node, as libxml merges adjacent text.
    pub fn append_text(&mut self, parent: NodeId, text: &str) {
        if let Some(&last) = self.nodes[parent].children.last()
            && let Kind::Text(content) = &mut self.nodes[last].kind
        {
            content.push_str(text);
            return;
        }
        let node = self.create(Kind::Text(text.to_owned()));
        self.append(parent, node);
    }

    /// The node's kind.
    #[must_use]
    pub fn kind(&self, id: NodeId) -> &Kind {
        &self.nodes[id].kind
    }

    /// The node's children.
    #[must_use]
    pub fn children(&self, id: NodeId) -> &[NodeId] {
        &self.nodes[id].children
    }

    /// The node's parent.
    #[must_use]
    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id].parent
    }

    /// `$doc->documentElement`: the document's first element child.
    #[must_use]
    pub fn document_element(&self) -> Option<NodeId> {
        self.children(0)
            .iter()
            .copied()
            .find(|&c| matches!(self.kind(c), Kind::Element { .. }))
    }

    /// `$parent->removeChild($child)`: detaches the child (its node stays
    /// in [`Document::nodes`], out of the tree); `false` when it is not a
    /// child of `parent`.
    pub fn remove_child(&mut self, parent: NodeId, child: NodeId) -> bool {
        let Some(i) = self.nodes[parent].children.iter().position(|&c| c == child) else {
            return false;
        };
        self.nodes[parent].children.remove(i);
        self.nodes[child].parent = None;
        true
    }

    /// The element's name, or `None` for another node.
    #[must_use]
    pub fn name(&self, id: NodeId) -> Option<&str> {
        match &self.nodes[id].kind {
            Kind::Element { name, .. } => Some(name),
            _ => None,
        }
    }

    /// The element's attributes (none for another node).
    #[must_use]
    pub fn attributes(&self, id: NodeId) -> &[Attribute] {
        match &self.nodes[id].kind {
            Kind::Element { attributes, .. } => attributes,
            _ => &[],
        }
    }

    /// The element's attribute `name`.
    #[must_use]
    pub fn attribute(&self, id: NodeId, name: &str) -> Option<&Attribute> {
        self.attributes(id).iter().find(|a| a.name == name)
    }

    /// Sets the element's attribute: in place when it has one of that
    /// name (libxml's `xmlSetProp()`, which `DOMElement::setAttribute()`,
    /// `xsl:attribute` and `xsl:copy` of an attribute use), else at the
    /// end. The value ends at its first NUL byte, as libxml's C string
    /// does (`setAttribute('title', "a\0b")` stores `a`).
    pub fn set_attribute(&mut self, id: NodeId, mut attribute: Attribute) {
        if let Some(value) = &mut attribute.value
            && let Some(nul) = value.iter().position(|&b| b == 0)
        {
            value.truncate(nul);
        }
        if let Kind::Element { attributes, .. } = &mut self.nodes[id].kind {
            if let Some(existing) = attributes.iter_mut().find(|a| a.name == attribute.name) {
                existing.value = attribute.value;
            } else {
                attributes.push(attribute);
            }
        }
    }
}

/// `IS_BLANK_CH`: space, tab, line feed, carriage return.
#[must_use]
pub const fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r')
}

/// `IS_CHAR`: the code points XML allows.
#[must_use]
pub const fn is_char(c: u32) -> bool {
    matches!(c, 0x9 | 0xA | 0xD | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x1_0000..=0x10_FFFF)
}

/// `htmlTagLookup()`: the HTML 4 element of that (lowercase) name.
#[must_use]
pub fn element(name: &str) -> Option<&'static tables::Element> {
    tables::ELEMENTS
        .binary_search_by(|e| e.name.cmp(name))
        .ok()
        .map(|i| &tables::ELEMENTS[i])
}

/// `htmlIsBooleanAttr()`: written without a value (case-insensitive).
#[must_use]
pub fn is_boolean_attribute(name: &str) -> bool {
    tables::BOOLEAN_ATTRIBUTES
        .iter()
        .any(|a| a.eq_ignore_ascii_case(name))
}
