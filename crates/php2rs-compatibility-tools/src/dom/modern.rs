//! The part of PHP 8.4's `Dom\` API that symfony/ux-icons' `IconFactory`
//! uses: `Dom\XMLDocument::createFromString()` (with or without
//! `LIBXML_NOBLANKS`), the tree it builds, `getAttribute()`,
//! `getElementsByTagName()`, `removeChild()`, `removeAttributeNode()`, and
//! `Dom\HTMLDocument::saveHtml()` of a node imported into an empty HTML
//! document. Written from PHP 8.4.27's observed behaviour on libxml 2.9.14
//! (`scripts/record.sh dom-modern` → `tests/data/modern.json`) and the
//! WHATWG HTML fragment serialization algorithm.
//!
//! A reference to an entity that the document declares stays a node, as in
//! PHP. Its replacement text is not kept: [`XmlDocument::text_content()`]
//! leaves it out. An attribute has the value with its references replaced,
//! and is serialized so (PHP writes `&name;` until `value` is assigned).
//!
//! Upstream: none

use std::{error, fmt};

use crate::dom::dom::{Attribute, Document, Element as ParsedElement, Kind, NodeId, NodeType};
use crate::dom::error::{LoadError, Refusal, RefusalReason};
use crate::dom::parser::{LoadOptions, load_xml_declaring};

/// The HTML namespace.
pub const HTML_NAMESPACE: &str = "http://www.w3.org/1999/xhtml";
/// The SVG namespace.
pub const SVG_NAMESPACE: &str = "http://www.w3.org/2000/svg";
/// The Mathematical Markup Language namespace.
pub const MATHML_NAMESPACE: &str = "http://www.w3.org/1998/Math/MathML";
/// The namespace of `xmlns` attributes.
pub const XMLNS_NAMESPACE: &str = "http://www.w3.org/2000/xmlns/";
/// The namespace bound to the `xml` prefix.
pub const XML_NAMESPACE: &str = "http://www.w3.org/XML/1998/namespace";
/// The XML Linking Language namespace.
pub const XLINK_NAMESPACE: &str = "http://www.w3.org/1999/xlink";

/// The `$options` of `Dom\XMLDocument::createFromString()` that change the
/// tree. `LIBXML_NONET` and `LIBXML_NOERROR` change nothing observable
/// here: nothing is fetched and no warning is raised.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct XmlOptions {
    /// `LIBXML_NOBLANKS`: drop the blank text nodes libxml finds
    /// ignorable.
    pub no_blanks: bool,
}

/// Why `Dom\XMLDocument::createFromString()` gave no document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CreateError {
    /// `''`: PHP's `ValueError`.
    Empty,
    /// The source is not well-formed: PHP's `DOMException`.
    NotWellFormed,
    /// A document this crate does not parse (see [`RefusalReason`]).
    Refused(Refusal),
}

impl CreateError {
    /// PHP's message for [`CreateError::Empty`].
    pub const EMPTY_MESSAGE: &'static str =
        "Dom\\XMLDocument::createFromString(): Argument #1 ($source) must not be empty";
    /// PHP's message for [`CreateError::NotWellFormed`].
    pub const NOT_WELL_FORMED_MESSAGE: &'static str = "XML fragment is not well-formed";

    /// The class of the exception PHP throws (`None` for a refusal).
    pub const fn class(&self) -> Option<&'static str> {
        match self {
            Self::Empty => Some("ValueError"),
            Self::NotWellFormed => Some("DOMException"),
            Self::Refused(_) => None,
        }
    }
}

impl fmt::Display for CreateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str(Self::EMPTY_MESSAGE),
            Self::NotWellFormed => f.write_str(Self::NOT_WELL_FORMED_MESSAGE),
            Self::Refused(r) => r.fmt(f),
        }
    }
}

impl error::Error for CreateError {}

/// `removeChild()` of a node that is not a child: PHP's `DOMException`
/// (`Not Found Error`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotFoundError;

impl fmt::Display for NotFoundError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Not Found Error")
    }
}

impl error::Error for NotFoundError {}

#[derive(Clone, Debug)]
struct Element {
    name: String,
    local_name: String,
    prefix: Option<String>,
    namespace_uri: Option<String>,
    /// Namespace declarations first (as `xmlns` attributes), then the
    /// attributes, each in document order, as PHP lists them.
    attributes: Vec<Attribute>,
}

#[derive(Clone, Debug)]
enum Payload {
    Document,
    DocumentType { name: String },
    Element(Element),
    Text(String),
    CData(String),
    Comment(String),
    Pi { target: String, data: String },
    EntityReference(String),
}

#[derive(Clone, Debug)]
struct Node {
    data: Payload,
    parent: Option<NodeId>,
    children: Vec<NodeId>,
}

/// A `Dom\XMLDocument`: an editable tree. Removed nodes stay valid, with
/// no parent.
#[derive(Clone, Debug)]
pub struct XmlDocument {
    nodes: Vec<Node>,
}

impl XmlDocument {
    /// `Dom\XMLDocument::createFromString($source, $options)`.
    ///
    /// # Errors
    ///
    /// [`CreateError`]: an empty or malformed source, or one this crate
    /// refuses (encodings it does not decode, element
    /// declarations, whose content models decide which blanks
    /// `LIBXML_NOBLANKS` drops).
    pub fn create_from_string(source: &[u8], options: XmlOptions) -> Result<Self, CreateError> {
        let (loaded, declares_elements) = load_xml_declaring(source, LoadOptions::default())
            .map_err(|e| match e {
                LoadError::Empty => CreateError::Empty,
                LoadError::Refused(r) => CreateError::Refused(r),
            })?;
        let doc = loaded.document.ok_or(CreateError::NotWellFormed)?;
        if declares_elements {
            return Err(CreateError::Refused(Refusal {
                reason: RefusalReason::UnsupportedDocument {
                    what: "element declarations".into(),
                },
                line: 1,
                column: 0,
            }));
        }
        let mut out = Self {
            nodes: vec![Node {
                data: Payload::Document,
                parent: None,
                children: Vec::new(),
            }],
        };
        let mut builder = Builder {
            doc: &doc,
            out: &mut out,
            no_blanks: options.no_blanks,
        };
        builder.copy_children(doc.root(), NodeId(0), false);
        Ok(out)
    }

    /// The document node.
    #[expect(
        clippy::unused_self,
        reason = "the document node belongs to a document; callers ask a document for it"
    )]
    pub const fn root(&self) -> NodeId {
        NodeId(0)
    }

    /// `$document->documentElement`.
    pub fn document_element(&self) -> Option<NodeId> {
        self.children(self.root())
            .iter()
            .copied()
            .find(|&c| matches!(self.nodes[c.0].data, Payload::Element(_)))
    }

    /// `$node->childNodes`.
    pub fn children(&self, id: NodeId) -> &[NodeId] {
        &self.nodes[id.0].children
    }

    /// `$node->parentNode`.
    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id.0].parent
    }

    /// `$node->nodeType`.
    pub fn node_type(&self, id: NodeId) -> NodeType {
        match &self.nodes[id.0].data {
            Payload::Document => NodeType::Document,
            Payload::DocumentType { .. } => NodeType::DocumentType,
            Payload::Element(_) => NodeType::Element,
            Payload::Text(_) => NodeType::Text,
            Payload::CData(_) => NodeType::CData,
            Payload::Comment(_) => NodeType::Comment,
            Payload::Pi { .. } => NodeType::ProcessingInstruction,
            Payload::EntityReference(_) => NodeType::EntityReference,
        }
    }

    /// `$node->nodeName`.
    pub fn node_name(&self, id: NodeId) -> &str {
        match &self.nodes[id.0].data {
            Payload::Document => "#document",
            Payload::DocumentType { name } | Payload::EntityReference(name) => name,
            Payload::Element(e) => &e.name,
            Payload::Text(_) => "#text",
            Payload::CData(_) => "#cdata-section",
            Payload::Comment(_) => "#comment",
            Payload::Pi { target, .. } => target,
        }
    }

    fn element(&self, id: NodeId) -> Option<&Element> {
        match &self.nodes[id.0].data {
            Payload::Element(e) => Some(e),
            _ => None,
        }
    }

    /// `$element->localName` (`None` for other nodes).
    pub fn local_name(&self, id: NodeId) -> Option<&str> {
        self.element(id).map(|e| e.local_name.as_str())
    }

    /// `$element->prefix`.
    pub fn prefix(&self, id: NodeId) -> Option<&str> {
        self.element(id).and_then(|e| e.prefix.as_deref())
    }

    /// `$element->namespaceURI`.
    pub fn namespace_uri(&self, id: NodeId) -> Option<&str> {
        self.element(id).and_then(|e| e.namespace_uri.as_deref())
    }

    /// `$node->data` of character data, comments and processing
    /// instructions.
    pub fn data(&self, id: NodeId) -> Option<&str> {
        match &self.nodes[id.0].data {
            Payload::Text(s)
            | Payload::CData(s)
            | Payload::Comment(s)
            | Payload::Pi { data: s, .. } => Some(s),
            _ => None,
        }
    }

    /// `$node->textContent`: for an element, the text and CDATA below it;
    /// for character data, comments and processing instructions, their
    /// data; `''` for the document and the document type (PHP's `null`).
    pub fn text_content(&self, id: NodeId) -> String {
        if let Some(data) = self.data(id) {
            return data.to_owned();
        }
        let mut out = String::new();
        if self.element(id).is_some() {
            self.collect_text(id, &mut out);
        }
        out
    }

    fn collect_text(&self, id: NodeId, out: &mut String) {
        for &c in self.children(id) {
            match &self.nodes[c.0].data {
                Payload::Text(s) | Payload::CData(s) => out.push_str(s),
                Payload::Element(_) => self.collect_text(c, out),
                _ => {}
            }
        }
    }

    /// `$element->attributes`: namespace declarations (as `xmlns`
    /// attributes) first, then the other attributes.
    pub fn attributes(&self, id: NodeId) -> &[Attribute] {
        self.element(id).map_or(&[], |e| e.attributes.as_slice())
    }

    /// `$element->getAttribute($qualifiedName)`: the first attribute with
    /// this qualified name, or `None` (PHP's `null`).
    pub fn get_attribute(&self, id: NodeId, qualified_name: &str) -> Option<&str> {
        self.attributes(id)
            .iter()
            .find(|a| a.name == qualified_name)
            .map(|a| a.value.as_str())
    }

    /// `$element->removeAttributeNode($element->attributes[$index])`: the
    /// removed attribute, or `None` when there is no such index.
    pub fn remove_attribute_node(&mut self, id: NodeId, index: usize) -> Option<Attribute> {
        match &mut self.nodes[id.0].data {
            Payload::Element(e) if index < e.attributes.len() => Some(e.attributes.remove(index)),
            _ => None,
        }
    }

    /// `$node->getElementsByTagName($qualifiedName)`: the descendant
    /// elements with this qualified name (`'*'`: all), in document order.
    pub fn get_elements_by_tag_name(&self, id: NodeId, qualified_name: &str) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack: Vec<NodeId> = self.children(id).iter().rev().copied().collect();
        while let Some(n) = stack.pop() {
            if let Some(e) = self.element(n) {
                if qualified_name == "*" || e.name == qualified_name {
                    out.push(n);
                }
                stack.extend(self.children(n).iter().rev().copied());
            }
        }
        out
    }

    /// `$parent->removeChild($child)`.
    ///
    /// # Errors
    ///
    /// [`NotFoundError`] when `child` is not a child of `parent`.
    pub fn remove_child(&mut self, parent: NodeId, child: NodeId) -> Result<NodeId, NotFoundError> {
        let at = self.nodes[parent.0]
            .children
            .iter()
            .position(|&c| c == child)
            .ok_or(NotFoundError)?;
        self.nodes[parent.0].children.remove(at);
        self.nodes[child.0].parent = None;
        Ok(child)
    }

    /// `$html->saveHtml($html->importNode($node, true))` with `$html` an
    /// empty `Dom\HTMLDocument`: the node and what is below it, serialized
    /// as HTML5 does.
    pub fn save_html(&self, id: NodeId) -> String {
        let mut out = String::new();
        self.serialize(id, &mut out);
        out
    }

    fn serialize(&self, id: NodeId, out: &mut String) {
        match &self.nodes[id.0].data {
            Payload::Document => {
                for &c in self.children(id) {
                    self.serialize(c, out);
                }
            }
            Payload::DocumentType { name } => {
                out.push_str("<!DOCTYPE ");
                out.push_str(name);
                out.push('>');
            }
            Payload::Element(e) => self.serialize_element(id, e, out),
            Payload::Text(s) | Payload::CData(s) => {
                if self.parent(id).is_some_and(|p| self.is_raw_text_element(p)) {
                    out.push_str(s);
                } else {
                    escape(s, false, out);
                }
            }
            Payload::Comment(s) => {
                out.push_str("<!--");
                out.push_str(s);
                out.push_str("-->");
            }
            Payload::Pi { target, data } => {
                out.push_str("<?");
                out.push_str(target);
                out.push(' ');
                out.push_str(data);
                out.push('>');
            }
            Payload::EntityReference(name) => {
                out.push('&');
                out.push_str(name);
                out.push(';');
            }
        }
    }

    fn serialize_element(&self, id: NodeId, e: &Element, out: &mut String) {
        let ns = e.namespace_uri.as_deref();
        let tag = if matches!(ns, Some(HTML_NAMESPACE | SVG_NAMESPACE | MATHML_NAMESPACE)) {
            e.local_name.as_str()
        } else {
            e.name.as_str()
        };
        out.push('<');
        out.push_str(tag);
        for a in &e.attributes {
            out.push(' ');
            match a.namespace_uri.as_deref() {
                None => out.push_str(&a.local_name),
                Some(XML_NAMESPACE) => {
                    out.push_str("xml:");
                    out.push_str(&a.local_name);
                }
                Some(XMLNS_NAMESPACE) => {
                    if a.local_name != "xmlns" {
                        out.push_str("xmlns:");
                    }
                    out.push_str(&a.local_name);
                }
                Some(XLINK_NAMESPACE) => {
                    out.push_str("xlink:");
                    out.push_str(&a.local_name);
                }
                Some(_) => out.push_str(&a.name),
            }
            out.push_str("=\"");
            escape(&a.value, true, out);
            out.push('"');
        }
        out.push('>');
        let html = ns == Some(HTML_NAMESPACE);
        if html && is_void(&e.local_name) {
            return;
        }
        // An HTML `template` serializes its content, a document fragment
        // that an imported tree leaves empty.
        if !(html && e.local_name == "template") {
            for &c in self.children(id) {
                self.serialize(c, out);
            }
        }
        out.push_str("</");
        out.push_str(tag);
        out.push('>');
    }

    /// Whether text below `id` is written as is: the HTML raw-text
    /// elements (`noscript` is not one: scripting is off).
    fn is_raw_text_element(&self, id: NodeId) -> bool {
        self.element(id).is_some_and(|e| {
            e.namespace_uri.as_deref() == Some(HTML_NAMESPACE)
                && matches!(
                    e.local_name.as_str(),
                    "style" | "script" | "xmp" | "iframe" | "noembed" | "noframes" | "plaintext"
                )
        })
    }

    fn push(&mut self, parent: NodeId, data: Payload) -> NodeId {
        let id = NodeId(self.nodes.len());
        self.nodes.push(Node {
            data,
            parent: Some(parent),
            children: Vec::new(),
        });
        self.nodes[parent.0].children.push(id);
        id
    }
}

/// HTML elements written without an end tag or content.
fn is_void(local_name: &str) -> bool {
    matches!(
        local_name,
        "area"
            | "base"
            | "basefont"
            | "bgsound"
            | "br"
            | "col"
            | "embed"
            | "frame"
            | "hr"
            | "img"
            | "input"
            | "keygen"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

/// HTML5's escaping: `&` and U+00A0 always; `"` in attribute values; `<`
/// and `>` in text.
fn escape(s: &str, attribute: bool, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            '"' if attribute => out.push_str("&quot;"),
            '<' if !attribute => out.push_str("&lt;"),
            '>' if !attribute => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
}

/// Copies a parsed [`Document`] into an [`XmlDocument`], dropping blank
/// text when asked.
struct Builder<'a> {
    doc: &'a Document,
    out: &'a mut XmlDocument,
    no_blanks: bool,
}

impl Builder<'_> {
    /// Copies the children of `from` below `to`. `preserve`: an
    /// `xml:space="preserve"` is in scope.
    fn copy_children(&mut self, from: NodeId, to: NodeId, preserve: bool) {
        let children = self.doc.children(from);
        for (i, &c) in children.iter().enumerate() {
            let data = match self.doc.kind(c) {
                Kind::Document => continue,
                Kind::DocumentType { name, .. } => Payload::DocumentType { name: name.clone() },
                Kind::EntityRef(name) => Payload::EntityReference(name.clone()),
                Kind::Element(e) => {
                    let element = Self::copy_element(e);
                    let preserve = match self.doc.get_attribute(c, "xml:space") {
                        "preserve" => true,
                        "default" => false,
                        _ => preserve,
                    };
                    let id = self.out.push(to, Payload::Element(element));
                    self.copy_children(c, id, preserve);
                    continue;
                }
                Kind::Text(s) => {
                    let next_is_reference = children
                        .get(i + 1)
                        .is_some_and(|&next| matches!(self.doc.kind(next), Kind::EntityRef(_)));
                    if self.no_blanks
                        && !preserve
                        && !self.doc.has_reference_text(c)
                        && is_blank(s)
                        && !next_is_reference
                        && self.ignorable(to, i + 1 == children.len())
                    {
                        continue;
                    }
                    Payload::Text(s.clone())
                }
                Kind::CData(s) => Payload::CData(s.clone()),
                Kind::Comment(s) => Payload::Comment(s.clone()),
                Kind::Pi { target, data } => Payload::Pi {
                    target: target.clone(),
                    data: data.clone(),
                },
            };
            self.out.push(to, data);
        }
    }

    /// Whether blank text read so far into `parent` is dropped, as observed
    /// with `LIBXML_NOBLANKS`: kept when it is the element's only content,
    /// or when the element's first or last child so far is text.
    fn ignorable(&self, parent: NodeId, at_end: bool) -> bool {
        let kept = self.out.children(parent);
        let is_text = |id: &NodeId| matches!(self.out.nodes[id.0].data, Payload::Text(_));
        match (kept.first(), kept.last()) {
            (None, _) => !at_end,
            (first, last) => !first.is_some_and(is_text) && !last.is_some_and(is_text),
        }
    }

    fn copy_element(e: &ParsedElement) -> Element {
        let mut attributes: Vec<Attribute> = e
            .namespaces
            .iter()
            .map(|(prefix, uri)| match prefix {
                None => Attribute {
                    name: "xmlns".into(),
                    local_name: "xmlns".into(),
                    prefix: None,
                    namespace_uri: Some(XMLNS_NAMESPACE.into()),
                    value: uri.clone(),
                },
                Some(p) => Attribute {
                    name: format!("xmlns:{p}"),
                    local_name: p.clone(),
                    prefix: Some("xmlns".into()),
                    namespace_uri: Some(XMLNS_NAMESPACE.into()),
                    value: uri.clone(),
                },
            })
            .collect();
        attributes.extend(e.attributes.iter().cloned());
        Element {
            name: e.name.clone(),
            local_name: e.local_name.clone(),
            prefix: e.prefix.clone(),
            namespace_uri: e.namespace_uri.clone(),
            attributes,
        }
    }
}

/// Text made only of XML blanks (space, tab, line feed, carriage return).
fn is_blank(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
}
