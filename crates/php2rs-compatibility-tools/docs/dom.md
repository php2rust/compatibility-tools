# php2rs_compatibility_tools::dom

Module: the part of PHP's DOM
extension that Symfony's XML consumers use, with the diagnostics libxml
reports while parsing and validating against an XML Schema. MIT. No PHP or libxml source is used: every rule is
written from PHP 8.4.27's observed behaviour on libxml 2.9.14, recorded in
the oracle (`scripts/record.sh dom` → `tests/dom/data/parse.json`,
`scripts/record.sh dom-schema` → `tests/dom/data/schema.json`), and the
XML 1.0, Namespaces and XML Schema 1.0 specifications. Stage logs:
`m1-c-xml-x1.md` in symfony-rs (parser),
`m1-c-xml-x2.md` in symfony-rs (schemas).

Nothing here reads a file or the network. What libxml would fetch is
refused (`LoadError::Refused`, with a line and column).

| Contract | Evidence |
|---|---|
| `load_xml(bytes, LoadOptions { validate_on_parse })` = `DOMDocument::loadXML()` with XmlUtils's settings (`validateOnParse`, `LIBXML_NONET \| LIBXML_COMPACT`) or plain: whether it loads, and `libxml_get_errors()` (level, code, trimmed message, line, column), in libxml's order and with its recovery after errors | 457 of 472 recorded documents, both modes, every error |
| The tree: document (`encoding`, `xmlVersion`, `xmlStandalone`), document type (`name`, `publicId`, `systemId`), elements (`nodeName`, `localName`, `prefix`, `namespaceURI`, `getLineNo()`, attributes with the same fields and `value`), text, CDATA, comments, PIs, entity references | Same documents |
| Read-only navigation: `childNodes`, `parentNode`, siblings, `documentElement`, `textContent`, `getAttribute`, `hasAttribute`, `getElementsByTagName` (by local name, as PHP 8.4 compares it) | Unit use in consumers (X3); symfony-translation's recorded `tag_names` |
| Encodings: UTF-8 (with or without a byte-order mark), UTF-16 LE/BE (byte-order mark or `<?` detection), ISO-8859-1 and its glibc names, US-ASCII; invalid UTF-8 as libxml reports it; the 102 charsets of iconv with one byte per character (ISO-8859-*, windows-125x, KOI8-*, code pages, ... `data/dom/charsets.tsv`) under all their names; "Unsupported encoding" for a name that iconv and ICU do not know | Recorded encoding cases; charsets.json (`scripts/record.sh dom-charsets`): 436 documents, all equal |
| Bounds: 256 open elements, 50,000-byte names, 10,000,000-byte attribute values, entity nesting 40, 10,000,000 characters of attribute-entity expansion | Recorded limit cases |
| `''` → `LoadError::Empty` (PHP's `ValueError` text) | Recorded |
| `xpath::evaluate(&doc, expression)` = `DOMXPath::evaluate()` without a context node, for a subset: unions of absolute and relative location paths on the child axis and `//`, node tests `*`, unprefixed names (no namespace), `text()`, `node()`, predicates `[text()="…"]`, `[@name]`, `[n]`; relative paths from the document element; node sets in document order; `XPathError::Invalid` (PHP's `false`) for unterminated literals, empty or unfinished expressions and bytes that are not UTF-8, the expression cut at its first NUL; anything else `XPathError::Refused` | symfony-translation's recorded `evaluate` (37 of 38, `//q:context` refused) and QtFileLoader loads |
| `Schema::parse(bytes, resolver)` and `Schema::validate(&doc, file)` = `schemaValidateSource()` after XmlUtils's `loadXML()`: the result and `libxml_get_errors()` (level, code, message, file, line, column), in libxml's order, for the schema features listed in the X2 stage log (those of the XLIFF 1.2/2.0/2.2, `xml.xsd` and constraint-mapping schemas) | 1,322 of 1,325 recorded documents against 65 schemas, 922 errors; the other 3 refused |
| XML Schema token values and enumeration facets: collapse XML whitespace and preserve other Unicode whitespace | PHP 8.4.27 vectors (tests/schema_token.rs) |
| Empty complexContent extension: inherit a complex base type without additional members | PHP 8.4.27 vectors (tests/schema_extension.rs) |
| `xs:all` (a type's whole content model, elements at most once) and complexContent extensions that add particles after the base's (none of the two an `all` or mixed) or attributes, `xs:anyType` as the base included; other combinations are refused | 2,177 recorded documents against 21 schemas (tests/schema_all_extension.rs) |
| XML Schema pattern escape for ASCII XML name characters; non-ASCII inputs requiring the escape are refused | PHP 8.4.27 vectors (tests/schema_namechar.rs) |
| XML Schema integer lexical values and enumeration equality, including signed zero; integer bounds are refused | PHP 8.4.27 vectors (tests/schema_integer.rs) |
| `xs:int`: lexical values, bounds and enumerations of elements and attributes (no white space around a value but with an enumeration, as libxml) | 174 PHP 8.4.27 vectors (tests/schema_integer.rs) |
| XML Schema boolean lexical values; boolean enumeration facets are refused | PHP 8.4.27 vectors (tests/schema_boolean.rs) |
| Repeated XML Schema choices containing nested choices | PHP 8.4.27 vectors (tests/schema_nested_choice.rs) |
| Schema errors libxml reports for a malformed schema (not well-formed, not a schema, duplicate global element, unresolved type or element reference, unknown top-level element) | Recorded |
| Imports read only through the caller's resolver; patterns matched in linear time | `imports_come_only_from_the_resolver`, `linear_on_nested_quantifiers` |
| `modern::XmlDocument::create_from_string(bytes, XmlOptions { no_blanks })` = PHP 8.4's `Dom\XMLDocument::createFromString()` (with `LIBXML_NONET \| LIBXML_NOERROR`, and `LIBXML_NOBLANKS` or not): `ValueError` for `''`, `DOMException` "XML fragment is not well-formed" when libxml finds the source not well-formed; the tree (namespace declarations listed first as `xmlns` attributes, repeated declarations kept); the blank text `LIBXML_NOBLANKS` drops (literal blanks only, not when they are an element's only content, when its first or last child so far is text, or under `xml:space="preserve"`). Then `getAttribute()` (`null` when absent), `getElementsByTagName()` by qualified name, `textContent`, `removeChild()`, `removeAttributeNode()`, and `save_html(node)` = `saveHtml()` of the node imported into an empty `Dom\HTMLDocument` (HTML5 serialization: local names for HTML, SVG and MathML elements, `xml:`/`xmlns:`/`xlink:` attribute names, HTML void and raw-text elements, an imported `template` empty, CDATA as text, `<?target data>`) | 86 recorded cases (`scripts/record.sh dom-modern`: 43 documents, with and without `LIBXML_NOBLANKS`), `tests/dom/modern.rs` |
| `libxml_use_internal_errors($use)`: sets the flag and returns the previous value (`None` reads it); per thread, starting `false`. Nothing here raises warnings or keeps a global error buffer, so the flag is what callers read back (XmlUtils, `m1-c-xml-x3.md` in symfony-rs) | `returns_the_previous_value`; symfony-config's recorded `flags` |

Refused (`LoadError::Refused`), where PHP would read a file or the network
or use iconv: an external DTD subset or an external parameter entity
with `validate_on_parse`, a reference in content to an external entity
with `validate_on_parse`, encodings with more than one byte per character
other than the ones above, EBCDIC, names only ICU knows, invalid UTF-16, and
a byte that its charset does not have or that iconv puts together with the
one before it (`windows-1255`, `windows-1258`).

Refused (`SchemaError::Refused`, `RefusalReason::UnsupportedSchema` with
the schema line) for any schema construct outside that list, and
(`UnresolvedImport`) for an import the resolver does not supply; at
validation (`UnsupportedInstance`), `xsi:type` and entity references.

Differences from the XML Schema recommendation kept because libxml 2.9.14
has them (all recorded): `dateTime` values are not whitespace-collapsed,
`NMTOKENS` accepts an empty list, `anyURI` accepts spaces, a `fixed` value
on an attribute reference is not checked, and the "Expected is ( … )"
lists follow libxml's automaton rather than the set of allowed names.

`modern::XmlDocument` refuses (`RefusalReason::UnsupportedDocument`) a
document whose internal subset declares anything and a reference to a
declared entity: declarations change which blanks libxml drops, and
`Dom\` entity references are not modelled.

Not claimed: validity errors (5xx) and I/O warnings (15xx) for documents
with a document type; `internalSubset`; DTD-defaulted attributes and
namespace declarations; libxml's entity-amplification check (billion
laughs fails here too, with different errors); `normalizeDocument()`
(an identity on every recorded parse); `schemaValidate($path)` reading a
file (the caller reads it); SimpleXML (symfony-translation reads the
tree as SimpleXML would) and XPath beyond the subset above.
