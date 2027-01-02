//! `html_entity_decode($string)` with PHP's default flags (`ENT_QUOTES |
//! ENT_SUBSTITUTE | ENT_HTML401`, UTF-8); [`htmlspecialchars_with`] takes the
//! other flags. The rules of the decoding:
//!
//! - a named reference is one of the 252 HTML 4.01 entities, matched case
//!   sensitively and only with its `;` (`&apos;` is not one of them);
//! - a numeric reference is `&#` and decimal digits, or `&#x`/`&#X` and hex
//!   digits, any number of them, then `;`; it is decoded only for U+0009,
//!   U+000A, U+000D, U+0020–U+007E, U+00A0–U+D7FF and U+E000–U+10FFFF;
//! - anything else, invalid UTF-8 included, is kept as it is, and decoding
//!   is one pass (`&amp;lt;` gives `&lt;`).
//!
//! `htmlspecialchars($string, ENT_QUOTES, 'UTF-8')` ([`htmlspecialchars`])
//! writes `& " ' < >` as `&amp; &quot; &#039; &lt; &gt;`, existing references
//! included (`double_encode`), and gives `''` for a string that is not valid
//! UTF-8 (no `ENT_SUBSTITUTE`); recorded through `RedirectResponse`
//! (symfony-http-foundation's `json_redirect.json`).

// Sources: the PHP manual and the answers of PHP 8.4.27
// (`oracle/recorders/php_value_html_entity_decode.php`,
// `oracle/recorders/php_value_text_functions.php`).

use std::str;

/// The quotes that [`htmlspecialchars_with`] escapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quotes {
    /// `ENT_NOQUOTES`
    None,
    /// `ENT_COMPAT`: `"` only.
    Double,
    /// `ENT_QUOTES`: `"` and `'`.
    Both,
}

/// What [`htmlspecialchars_with`] makes of invalid UTF-8.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidUtf8 {
    /// Neither flag: the result is `''`.
    Empty,
    /// `ENT_IGNORE`, alone or with `ENT_SUBSTITUTE`: left out.
    Ignore,
    /// `ENT_SUBSTITUTE`: U+FFFD for each sequence.
    Substitute,
}

/// The document type, which says how [`htmlspecialchars_with`] writes `'`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doctype {
    /// `ENT_HTML401`, PHP's default: `&#039;`.
    Html401,
    /// `ENT_XML1`, `ENT_XHTML` and `ENT_HTML5`: `&apos;`.
    Other,
}

/// `htmlspecialchars($string, ENT_QUOTES, 'UTF-8')`.
pub fn htmlspecialchars(s: &[u8]) -> Vec<u8> {
    htmlspecialchars_with(s, Quotes::Both, InvalidUtf8::Empty, Doctype::Html401)
}

/// `htmlspecialchars($string, $flags, 'UTF-8')`, the flags as enums. PHP's
/// own default is [`Quotes::Both`], [`InvalidUtf8::Substitute`] and
/// [`Doctype::Html401`]. `ENT_DISALLOWED` and other
/// encodings are not here; [`htmlspecialchars_once_with`] is the function
/// with a false `$double_encode`.
pub fn htmlspecialchars_with(
    s: &[u8],
    quotes: Quotes,
    invalid: InvalidUtf8,
    doctype: Doctype,
) -> Vec<u8> {
    let single: &[u8] = match doctype {
        Doctype::Html401 => b"&#039;",
        Doctype::Other => b"&apos;",
    };
    let mut out = Vec::with_capacity(s.len());
    let mut rest = s;
    while !rest.is_empty() {
        let valid = match str::from_utf8(rest) {
            Ok(_) => rest.len(),
            Err(_) if invalid == InvalidUtf8::Empty => return Vec::new(),
            Err(error) => error.valid_up_to(),
        };
        for &b in &rest[..valid] {
            match b {
                b'&' => out.extend_from_slice(b"&amp;"),
                b'"' if quotes != Quotes::None => out.extend_from_slice(b"&quot;"),
                b'\'' if quotes == Quotes::Both => out.extend_from_slice(single),
                b'<' => out.extend_from_slice(b"&lt;"),
                b'>' => out.extend_from_slice(b"&gt;"),
                b => out.push(b),
            }
        }
        rest = &rest[valid..];
        if !rest.is_empty() {
            if invalid == InvalidUtf8::Substitute {
                out.extend_from_slice("\u{FFFD}".as_bytes());
            }
            rest = &rest[invalid_sequence(rest)..];
        }
    }
    out
}

/// `htmlspecialchars($string, $flags, 'UTF-8', double_encode: false)`: as
/// [`htmlspecialchars_with`], but a reference stays as it is. The names are
/// those of HTML 4.01, also for the other document types.
pub fn htmlspecialchars_once_with(
    s: &[u8],
    quotes: Quotes,
    invalid: InvalidUtf8,
    doctype: Doctype,
) -> Vec<u8> {
    if invalid == InvalidUtf8::Empty && str::from_utf8(s).is_err() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(s.len());
    let mut start = 0;
    let mut at = 0;
    while at < s.len() {
        let after = &s[at + 1..];
        if s[at] == b'&' && is_reference(after) {
            out.extend(htmlspecialchars_with(
                &s[start..at],
                quotes,
                invalid,
                doctype,
            ));
            let end = after.iter().position(|&byte| byte == b';');
            start = at + end.map_or(1, |end| end + 2);
            out.extend_from_slice(&s[at..start]);
            at = start;
        } else {
            at += 1;
        }
    }
    out.extend(htmlspecialchars_with(&s[start..], quotes, invalid, doctype));
    out
}

/// `htmlentities($string, $flags, 'UTF-8', double_encode: false)` with the
/// flag for `quotes`: a reference stays as it is, and a string that is not
/// valid UTF-8 gives `''`.
pub fn htmlentities_once(s: &[u8], quotes: Quotes) -> Vec<u8> {
    let Ok(text) = str::from_utf8(s) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(s.len());
    for (at, c) in text.char_indices() {
        let name = match c {
            '&' if is_reference(&s[at + 1..]) => None,
            '"' if quotes == Quotes::None => None,
            '\'' if quotes == Quotes::Both => Some(&b"#039"[..]),
            c => entity_name(c),
        };
        if let Some(name) = name {
            out.push(b'&');
            out.extend_from_slice(name);
            out.push(b';');
        } else {
            out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
        }
    }
    out
}

/// Whether `rest`, after a `&`, is the rest of a reference: to an entity of
/// HTML 4.01, or to any number up to U+10FFFF.
fn is_reference(rest: &[u8]) -> bool {
    let Some(end) = rest.iter().position(|&byte| byte == b';') else {
        return false;
    };
    let (digits, radix) = match &rest[..end] {
        [b'#', b'x' | b'X', digits @ ..] => (digits, 16),
        [b'#', digits @ ..] => (digits, 10),
        name => {
            return ENTITIES
                .binary_search_by(|(entity, _)| (*entity).cmp(name))
                .is_ok();
        }
    };
    !digits.is_empty()
        && digits
            .iter()
            .try_fold(0_u32, |value, &digit| {
                let value = value * radix + char::from(digit).to_digit(radix)?;
                (value <= 0x10_ffff).then_some(value)
            })
            .is_some()
}

fn entity_name(c: char) -> Option<&'static [u8]> {
    if c.is_ascii() && !matches!(c, '"' | '&' | '<' | '>') {
        return None;
    }
    ENTITIES
        .iter()
        .find(|(_, code)| *code == u32::from(c))
        .map(|(name, _)| *name)
}

/// How many bytes PHP takes as one invalid sequence at the start of
/// `bytes`, which is not valid there: a lead byte takes the bytes of its
/// sequence with it, up to one that can start a character. Rust's
/// `utf8_chunks()` splits differently.
fn invalid_sequence(bytes: &[u8]) -> usize {
    let length = match bytes.first() {
        Some(0xc2..=0xdf) => 2,
        Some(0xe0..=0xef) => 3,
        Some(0xf0..=0xf4) => 4,
        _ => 1,
    };
    let length = length.min(bytes.len());
    bytes[1..length]
        .iter()
        .position(|byte| matches!(byte, 0x00..=0x7f | 0xc2..=0xf4))
        .map_or(length, |taken| taken + 1)
}

/// `html_entity_decode($string)`.
pub fn html_entity_decode(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'&'
            && let Some((c, len)) = reference(&s[i + 1..])
        {
            let mut buf = [0; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            i += 1 + len;
            continue;
        }
        out.push(s[i]);
        i += 1;
    }
    out
}

/// The character a reference after `&` stands for, and the reference's
/// length up to and including its `;`.
fn reference(s: &[u8]) -> Option<(char, usize)> {
    // a reference is letters, digits and `#`; stopping at anything else
    // keeps a run of `&` linear
    let end = s
        .iter()
        .position(|&c| !(c.is_ascii_alphanumeric() || c == b'#'))?;
    if s[end] != b';' {
        return None;
    }
    let body = &s[..end];
    let code = if let Some(number) = body.strip_prefix(b"#") {
        let (digits, radix) = match number {
            [b'x' | b'X', hex @ ..] => (hex, 16),
            decimal => (decimal, 10),
        };
        if digits.is_empty() || !digits.iter().all(|c| char::from(*c).is_digit(radix)) {
            return None;
        }
        let mut value: u32 = 0;
        for &d in digits {
            value = value
                .checked_mul(radix)?
                .checked_add(char::from(d).to_digit(radix)?)?;
            if value > 0x10_ffff {
                return None;
            }
        }
        if !allowed(value) {
            return None;
        }
        value
    } else {
        let index = ENTITIES
            .binary_search_by(|(name, _)| (*name).cmp(body))
            .ok()?;
        ENTITIES[index].1
    };
    Some((char::from_u32(code)?, end + 1))
}

/// Code points a numeric reference may stand for under `ENT_HTML401`.
const fn allowed(c: u32) -> bool {
    matches!(c, 0x09 | 0x0A | 0x0D | 0x20..=0x7E | 0xA0..=0xD7FF | 0xE000..=0x10_FFFF)
}

/// The HTML 4.01 entities, sorted by name, as PHP 8.4.27's
/// `get_html_translation_table(HTML_ENTITIES, ENT_QUOTES | ENT_HTML401)`
/// lists them (its 253rd entry, `'` as `&#039;`, is numeric).
const ENTITIES: [(&[u8], u32); 252] = [
    (b"AElig", 0x00c6),
    (b"Aacute", 0x00c1),
    (b"Acirc", 0x00c2),
    (b"Agrave", 0x00c0),
    (b"Alpha", 0x0391),
    (b"Aring", 0x00c5),
    (b"Atilde", 0x00c3),
    (b"Auml", 0x00c4),
    (b"Beta", 0x0392),
    (b"Ccedil", 0x00c7),
    (b"Chi", 0x03a7),
    (b"Dagger", 0x2021),
    (b"Delta", 0x0394),
    (b"ETH", 0x00d0),
    (b"Eacute", 0x00c9),
    (b"Ecirc", 0x00ca),
    (b"Egrave", 0x00c8),
    (b"Epsilon", 0x0395),
    (b"Eta", 0x0397),
    (b"Euml", 0x00cb),
    (b"Gamma", 0x0393),
    (b"Iacute", 0x00cd),
    (b"Icirc", 0x00ce),
    (b"Igrave", 0x00cc),
    (b"Iota", 0x0399),
    (b"Iuml", 0x00cf),
    (b"Kappa", 0x039a),
    (b"Lambda", 0x039b),
    (b"Mu", 0x039c),
    (b"Ntilde", 0x00d1),
    (b"Nu", 0x039d),
    (b"OElig", 0x0152),
    (b"Oacute", 0x00d3),
    (b"Ocirc", 0x00d4),
    (b"Ograve", 0x00d2),
    (b"Omega", 0x03a9),
    (b"Omicron", 0x039f),
    (b"Oslash", 0x00d8),
    (b"Otilde", 0x00d5),
    (b"Ouml", 0x00d6),
    (b"Phi", 0x03a6),
    (b"Pi", 0x03a0),
    (b"Prime", 0x2033),
    (b"Psi", 0x03a8),
    (b"Rho", 0x03a1),
    (b"Scaron", 0x0160),
    (b"Sigma", 0x03a3),
    (b"THORN", 0x00de),
    (b"Tau", 0x03a4),
    (b"Theta", 0x0398),
    (b"Uacute", 0x00da),
    (b"Ucirc", 0x00db),
    (b"Ugrave", 0x00d9),
    (b"Upsilon", 0x03a5),
    (b"Uuml", 0x00dc),
    (b"Xi", 0x039e),
    (b"Yacute", 0x00dd),
    (b"Yuml", 0x0178),
    (b"Zeta", 0x0396),
    (b"aacute", 0x00e1),
    (b"acirc", 0x00e2),
    (b"acute", 0x00b4),
    (b"aelig", 0x00e6),
    (b"agrave", 0x00e0),
    (b"alefsym", 0x2135),
    (b"alpha", 0x03b1),
    (b"amp", 0x0026),
    (b"and", 0x2227),
    (b"ang", 0x2220),
    (b"aring", 0x00e5),
    (b"asymp", 0x2248),
    (b"atilde", 0x00e3),
    (b"auml", 0x00e4),
    (b"bdquo", 0x201e),
    (b"beta", 0x03b2),
    (b"brvbar", 0x00a6),
    (b"bull", 0x2022),
    (b"cap", 0x2229),
    (b"ccedil", 0x00e7),
    (b"cedil", 0x00b8),
    (b"cent", 0x00a2),
    (b"chi", 0x03c7),
    (b"circ", 0x02c6),
    (b"clubs", 0x2663),
    (b"cong", 0x2245),
    (b"copy", 0x00a9),
    (b"crarr", 0x21b5),
    (b"cup", 0x222a),
    (b"curren", 0x00a4),
    (b"dArr", 0x21d3),
    (b"dagger", 0x2020),
    (b"darr", 0x2193),
    (b"deg", 0x00b0),
    (b"delta", 0x03b4),
    (b"diams", 0x2666),
    (b"divide", 0x00f7),
    (b"eacute", 0x00e9),
    (b"ecirc", 0x00ea),
    (b"egrave", 0x00e8),
    (b"empty", 0x2205),
    (b"emsp", 0x2003),
    (b"ensp", 0x2002),
    (b"epsilon", 0x03b5),
    (b"equiv", 0x2261),
    (b"eta", 0x03b7),
    (b"eth", 0x00f0),
    (b"euml", 0x00eb),
    (b"euro", 0x20ac),
    (b"exist", 0x2203),
    (b"fnof", 0x0192),
    (b"forall", 0x2200),
    (b"frac12", 0x00bd),
    (b"frac14", 0x00bc),
    (b"frac34", 0x00be),
    (b"frasl", 0x2044),
    (b"gamma", 0x03b3),
    (b"ge", 0x2265),
    (b"gt", 0x003e),
    (b"hArr", 0x21d4),
    (b"harr", 0x2194),
    (b"hearts", 0x2665),
    (b"hellip", 0x2026),
    (b"iacute", 0x00ed),
    (b"icirc", 0x00ee),
    (b"iexcl", 0x00a1),
    (b"igrave", 0x00ec),
    (b"image", 0x2111),
    (b"infin", 0x221e),
    (b"int", 0x222b),
    (b"iota", 0x03b9),
    (b"iquest", 0x00bf),
    (b"isin", 0x2208),
    (b"iuml", 0x00ef),
    (b"kappa", 0x03ba),
    (b"lArr", 0x21d0),
    (b"lambda", 0x03bb),
    (b"lang", 0x2329),
    (b"laquo", 0x00ab),
    (b"larr", 0x2190),
    (b"lceil", 0x2308),
    (b"ldquo", 0x201c),
    (b"le", 0x2264),
    (b"lfloor", 0x230a),
    (b"lowast", 0x2217),
    (b"loz", 0x25ca),
    (b"lrm", 0x200e),
    (b"lsaquo", 0x2039),
    (b"lsquo", 0x2018),
    (b"lt", 0x003c),
    (b"macr", 0x00af),
    (b"mdash", 0x2014),
    (b"micro", 0x00b5),
    (b"middot", 0x00b7),
    (b"minus", 0x2212),
    (b"mu", 0x03bc),
    (b"nabla", 0x2207),
    (b"nbsp", 0x00a0),
    (b"ndash", 0x2013),
    (b"ne", 0x2260),
    (b"ni", 0x220b),
    (b"not", 0x00ac),
    (b"notin", 0x2209),
    (b"nsub", 0x2284),
    (b"ntilde", 0x00f1),
    (b"nu", 0x03bd),
    (b"oacute", 0x00f3),
    (b"ocirc", 0x00f4),
    (b"oelig", 0x0153),
    (b"ograve", 0x00f2),
    (b"oline", 0x203e),
    (b"omega", 0x03c9),
    (b"omicron", 0x03bf),
    (b"oplus", 0x2295),
    (b"or", 0x2228),
    (b"ordf", 0x00aa),
    (b"ordm", 0x00ba),
    (b"oslash", 0x00f8),
    (b"otilde", 0x00f5),
    (b"otimes", 0x2297),
    (b"ouml", 0x00f6),
    (b"para", 0x00b6),
    (b"part", 0x2202),
    (b"permil", 0x2030),
    (b"perp", 0x22a5),
    (b"phi", 0x03c6),
    (b"pi", 0x03c0),
    (b"piv", 0x03d6),
    (b"plusmn", 0x00b1),
    (b"pound", 0x00a3),
    (b"prime", 0x2032),
    (b"prod", 0x220f),
    (b"prop", 0x221d),
    (b"psi", 0x03c8),
    (b"quot", 0x0022),
    (b"rArr", 0x21d2),
    (b"radic", 0x221a),
    (b"rang", 0x232a),
    (b"raquo", 0x00bb),
    (b"rarr", 0x2192),
    (b"rceil", 0x2309),
    (b"rdquo", 0x201d),
    (b"real", 0x211c),
    (b"reg", 0x00ae),
    (b"rfloor", 0x230b),
    (b"rho", 0x03c1),
    (b"rlm", 0x200f),
    (b"rsaquo", 0x203a),
    (b"rsquo", 0x2019),
    (b"sbquo", 0x201a),
    (b"scaron", 0x0161),
    (b"sdot", 0x22c5),
    (b"sect", 0x00a7),
    (b"shy", 0x00ad),
    (b"sigma", 0x03c3),
    (b"sigmaf", 0x03c2),
    (b"sim", 0x223c),
    (b"spades", 0x2660),
    (b"sub", 0x2282),
    (b"sube", 0x2286),
    (b"sum", 0x2211),
    (b"sup", 0x2283),
    (b"sup1", 0x00b9),
    (b"sup2", 0x00b2),
    (b"sup3", 0x00b3),
    (b"supe", 0x2287),
    (b"szlig", 0x00df),
    (b"tau", 0x03c4),
    (b"there4", 0x2234),
    (b"theta", 0x03b8),
    (b"thetasym", 0x03d1),
    (b"thinsp", 0x2009),
    (b"thorn", 0x00fe),
    (b"tilde", 0x02dc),
    (b"times", 0x00d7),
    (b"trade", 0x2122),
    (b"uArr", 0x21d1),
    (b"uacute", 0x00fa),
    (b"uarr", 0x2191),
    (b"ucirc", 0x00fb),
    (b"ugrave", 0x00f9),
    (b"uml", 0x00a8),
    (b"upsih", 0x03d2),
    (b"upsilon", 0x03c5),
    (b"uuml", 0x00fc),
    (b"weierp", 0x2118),
    (b"xi", 0x03be),
    (b"yacute", 0x00fd),
    (b"yen", 0x00a5),
    (b"yuml", 0x00ff),
    (b"zeta", 0x03b6),
    (b"zwj", 0x200d),
    (b"zwnj", 0x200c),
];
