//! The charsets a `<meta>` can switch the input to. libxml knows UTF-8,
//! ISO-8859-1 and US-ASCII itself and leaves the others to iconv; here they
//! are `encoding_rs`'s, without what iconv refuses.
//!
//! Upstream: none

use encoding_rs::{
    Encoding, GB18030, GBK, ISO_2022_JP, MACINTOSH, SHIFT_JIS, WINDOWS_874, WINDOWS_1252,
    WINDOWS_1254, X_USER_DEFINED,
};

/// The rest of the input after `<meta charset=...>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decoded {
    /// The charset switches nothing.
    Unchanged,
    Text(String),
    /// Bytes which the charset does not have, or a charset not known here.
    Undecodable,
}

/// Labels of the WHATWG's which iconv does not have: libxml reports an
/// unsupported encoding and goes on as before.
const UNKNOWN_TO_ICONV: &[&str] = &[
    "csiso88596e",
    "csiso88596i",
    "csiso88598e",
    "csiso88598i",
    "dos-874",
    "koi",
    "logical",
    "visual",
    "x-mac-ukrainian",
];

/// `bytes` in the charset.
pub fn decode(label: &str, bytes: &[u8]) -> Decoded {
    let label = label.trim_ascii_end().to_ascii_lowercase();
    let encoding = Encoding::for_label(label.as_bytes());
    // An escape sequence is all of ISO-2022-JP which is ASCII and reads
    // differently
    if bytes.is_ascii() && (encoding != Some(ISO_2022_JP) || !bytes.contains(&0x1b)) {
        return Decoded::Unchanged;
    }
    let Some(encoding) = encoding else {
        return match label.as_str() {
            "iso-latin-1" | "iso latin 1" => Decoded::Text(latin1(bytes)),
            _ => Decoded::Undecodable,
        };
    };
    if UNKNOWN_TO_ICONV.contains(&label.as_str()) {
        return Decoded::Unchanged;
    }
    match label.as_str() {
        "utf-8" | "utf8" => return Decoded::Unchanged,
        // libxml's own: the document ends in front of the first other byte
        "ascii" | "us-ascii" => {
            return Decoded::Text(bytes.iter().map_while(|&b| ascii(b)).collect());
        }
        "ansi_x3.4-1968" | "koi8" => return Decoded::Undecodable,
        _ => {}
    }
    let is_windows_name = label.contains("125") || label == "windows-874";
    let map: fn(u8, char) -> Option<char> = if is_windows_name {
        if label.starts_with("x-") {
            |_, c| Some(c)
        } else {
            |b, c| (b < 0x80 || !(c.is_control() || c == '\u{5BA}')).then_some(c)
        }
    } else if encoding == WINDOWS_1252 || encoding == WINDOWS_1254 || encoding == WINDOWS_874 {
        // The WHATWG reads the names of ISO-8859-1, -9 and -11 as the
        // Windows code pages, which differ from 0x80 to 0x9F
        if label == "tis-620" {
            |b, c| (!(0x80..=0xa0).contains(&b)).then_some(c)
        } else {
            |b, c| {
                Some(if matches!(b, 0x80..=0x9f) {
                    char::from(b)
                } else {
                    c
                })
            }
        }
    } else if encoding == MACINTOSH && label != "x-mac-roman" {
        |b, c| {
            Some(match b {
                0xc6 => '\u{394}',
                0xf0 => '\u{E01E}',
                _ => c,
            })
        }
    } else if label == "koi8-u" {
        |b, c| {
            Some(match b {
                0xae => '\u{255D}',
                0xbe => '\u{256C}',
                _ => c,
            })
        }
    } else {
        return decode_multi_byte(encoding, &label, bytes);
    };
    // One byte is one character in all of these
    let mut text = String::with_capacity(bytes.len());
    for &byte in bytes {
        let Some(c) = encoding
            .decode_without_bom_handling_and_without_replacement(&[byte])
            .and_then(|c| map(byte, c.chars().next()?))
        else {
            return Decoded::Undecodable;
        };
        text.push(c);
    }
    Decoded::Text(text)
}

fn decode_multi_byte(encoding: &'static Encoding, label: &str, bytes: &[u8]) -> Decoded {
    // GB 2312 and EUC-KR without the additions of GBK and windows-949, and
    // Shift_JIS without NEC's and IBM's
    let is_refused: fn(u8, u8) -> bool = match label {
        "chinese" | "csgb2312" | "csiso58gb231280" | "gb2312" | "gb_2312" | "gb_2312-80"
        | "iso-ir-58" | "cseuckr" | "euc-kr" => |lead, trail| lead < 0xa1 || trail < 0xa1,
        "csshiftjis" | "ms_kanji" | "shift-jis" | "shift_jis" | "sjis" => {
            |lead, _| lead == 0x87 || lead >= 0xed
        }
        _ if encoding == X_USER_DEFINED => return Decoded::Undecodable,
        _ => |_, _| false,
    };
    let is_gb2312 = encoding == GBK && !label.ends_with("gbk");
    let mut at = 0;
    while let Some(&lead) = bytes.get(at) {
        let is_katakana = encoding == SHIFT_JIS && matches!(lead, 0xa1..=0xdf);
        if lead < 0x80 || is_katakana {
            at += 1;
            continue;
        }
        let is_unassigned = lead == 0x80 && (encoding == SHIFT_JIS || encoding == GB18030);
        if is_unassigned || is_refused(lead, bytes.get(at + 1).copied().unwrap_or_default()) {
            return Decoded::Undecodable;
        }
        at += 2;
    }
    let Some(text) = encoding.decode_without_bom_handling_and_without_replacement(bytes) else {
        return Decoded::Undecodable;
    };
    if is_gb2312 {
        return Decoded::Text(
            text.replace('\u{B7}', "\u{30FB}")
                .replace('\u{2014}', "\u{2015}"),
        );
    }
    Decoded::Text(text.into_owned())
}

fn ascii(byte: u8) -> Option<char> {
    byte.is_ascii().then(|| char::from(byte))
}

fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}
