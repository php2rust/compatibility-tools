//! The charsets a `<meta>` can switch the input to. libxml knows UTF-8,
//! ISO-8859-1 and US-ASCII itself and leaves the others to iconv: those
//! with one byte per character are in `charsets`, the others here are
//! `encoding_rs`'s, without what iconv refuses.
//!
//! Upstream: none

use encoding_rs::{Encoding, GB18030, GBK, ISO_2022_JP, SHIFT_JIS, X_USER_DEFINED};

use crate::charsets::{self, Charset};

/// The rest of the input after `<meta charset=...>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decoded {
    /// The charset switches nothing.
    Unchanged,
    Text(String),
    /// Bytes which the charset does not have, or a charset not known here.
    Undecodable,
}

/// `bytes` in the charset.
pub fn decode(label: &str, bytes: &[u8]) -> Decoded {
    let label = label.trim_ascii_end().to_ascii_lowercase();
    let encoding = Encoding::for_label(label.as_bytes());
    // An escape sequence is all of ISO-2022-JP which is ASCII and reads
    // differently
    if bytes.is_ascii() && (encoding != Some(ISO_2022_JP) || !bytes.contains(&0x1b)) {
        return Decoded::Unchanged;
    }
    match label.as_str() {
        "utf-8" | "utf8" => return Decoded::Unchanged,
        // libxml's own: the document ends in front of the first other byte
        "ascii" | "us-ascii" => {
            return Decoded::Text(bytes.iter().map_while(|&b| ascii(b)).collect());
        }
        _ => {}
    }
    match (charsets::find(&label), encoding) {
        // libxml reports an unsupported encoding and goes on as before
        (Charset::Unknown, _) => Decoded::Unchanged,
        (Charset::OneByte(table), _) => table
            .decode(bytes)
            .map_or(Decoded::Undecodable, Decoded::Text),
        (Charset::Other, Some(encoding)) => decode_multi_byte(encoding, &label, bytes),
        (Charset::Other, None) => Decoded::Undecodable,
    }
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
