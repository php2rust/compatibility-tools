//! The subset of PHP's DOM extension that Symfony's XML consumers use
//! (`DOMDocument::loadXML()`, the read-only node API and
//! `schemaValidateSource()`, a `DOMXPath::evaluate()` subset), with the
//! diagnostics libxml reports while parsing and validating.

// Sources: the observed behaviour of PHP 8.4.27 on libxml 2.9.14
// (`scripts/record.sh dom`), and the XML 1.0 and Namespaces specifications;
// no PHP or libxml source is used.

mod chars;
#[expect(clippy::module_inception, reason = "the path that the ports use")]
pub mod dom;
mod dtd;
mod encoding;
pub mod error;
pub mod libxml;
pub mod modern;
mod parser;
pub mod schema;
mod uri;
pub mod xpath;

pub use dom::{Attribute, Document, NodeId, NodeType};
pub use error::{ErrorLevel, LibxmlError, LoadError, Refusal, RefusalReason};
pub use libxml::libxml_use_internal_errors;
pub use parser::{LoadOptions, Loaded, load_xml};
pub use schema::{Schema, SchemaError, SchemaValidation, schema_validate_source};
pub use xpath::XPathError;
