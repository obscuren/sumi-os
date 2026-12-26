//! Decode one buffer at a time. Leave an incomplete scalar in the input for the next read.

use sumi_proto::web::{NAME_MAX, Why};

#[derive(Clone, Copy)]
pub(crate) enum Encoding {
    Utf8,
    Utf16 { little: bool },
    Single(&'static [char; 128]),
}

/// Content-Type parameters, also used with an HTML meta element's content attribute.
pub(crate) fn charset(content: &str) -> Option<String> {
    content.split(';').skip(1).find_map(|param| {
        let (key, value) = param.split_once('=')?;
        key.trim()
            .eq_ignore_ascii_case("charset")
            .then(|| value.trim().trim_matches(['"', '\'']).to_ascii_lowercase())
    })
}

pub(crate) fn choose(
    bytes: &[u8],
    header: Option<&str>,
    html: bool,
) -> Result<(Encoding, usize), Why> {
    use Encoding::*;
    if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        return Ok((Utf8, 3));
    }
    if bytes.starts_with(&[0xff, 0xfe]) {
        return Ok((Utf16 { little: true }, 2));
    }
    if bytes.starts_with(&[0xfe, 0xff]) {
        return Ok((Utf16 { little: false }, 2));
    }
    let declared = if html && header.is_none() {
        let start = &bytes[..bytes.len().min(1024)];
        let tags = String::from_utf8_lossy(start).to_ascii_lowercase();
        tags.split("<meta").skip(1).find_map(|tag| {
            let (params, _) = tag.split_once('>')?;
            let encoding = crate::html::attr(params, "charset")
                .or_else(|| charset(&crate::html::attr(params, "content")?))?;
            Some(encoding)
        })
    } else {
        None
    };
    let label = header.or(declared.as_deref()).unwrap_or("utf-8");
    let encoding = match label {
        "utf-8" | "utf8" => Utf8,
        "utf-16le" | "utf-16" => Utf16 { little: true },
        "utf-16be" => Utf16 { little: false },
        "iso-8859-1" | "latin-1" | "latin1" | "ascii" | "us-ascii" | "windows-1252" | "cp1252" => {
            Single(&CP1252)
        }
        "windows-1251" | "cp1251" => Single(&CP1251),
        "windows-1250" | "cp1250" => Single(&CP1250),
        "iso-8859-15" | "latin9" => Single(&LATIN9),
        _ => {
            let valid = (1..=NAME_MAX).contains(&label.len())
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b));
            return Err(Why::Charset(if valid { label } else { "unknown" }.into()));
        }
    };
    Ok((encoding, 0))
}

impl Encoding {
    /// Returns how many bytes were consumed. Only the last buffer can end in a broken letter.
    pub(crate) fn decode(self, bytes: &[u8], last: bool, put: impl FnMut(char)) -> usize {
        use std::char::REPLACEMENT_CHARACTER as BAD;
        match self {
            Self::Utf8 => {
                let mut n = bytes.len();
                // At most three bytes can be waiting for a UTF-8 continuation.
                if !last
                    && let Some(i) = bytes.iter().rposition(|b| b & 0xc0 != 0x80)
                    && n - i <= 3
                    && std::str::from_utf8(&bytes[i..]).is_err_and(|e| e.error_len().is_none())
                {
                    n = i;
                }
                String::from_utf8_lossy(&bytes[..n]).chars().for_each(put);
                n
            }
            Self::Utf16 { little } => {
                let read = |b: &[u8]| {
                    if little {
                        u16::from_le_bytes([b[0], b[1]])
                    } else {
                        u16::from_be_bytes([b[0], b[1]])
                    }
                };
                let mut n = bytes.len() & !1;
                if !last && n >= 2 && (0xd800..=0xdbff).contains(&read(&bytes[n - 2..n])) {
                    n -= 2;
                }
                let mut put = put;
                char::decode_utf16(bytes[..n].as_chunks::<2>().0.iter().map(|b| read(b)))
                    .map(|c| c.unwrap_or(BAD))
                    .for_each(&mut put);
                if last && n != bytes.len() {
                    put(BAD);
                    n += 1;
                }
                n
            }
            Self::Single(high) => {
                bytes
                    .iter()
                    .map(|&b| {
                        if b < 128 {
                            char::from(b)
                        } else {
                            high[usize::from(b - 128)]
                        }
                    })
                    .for_each(put);
                bytes.len()
            }
        }
    }
}

// The high halves of the single-byte character sets, in byte order.
// Python: bytes(range(128, 256)).decode(codec, "replace")
const CP1250: [char; 128] = [
    '€', '�', '‚', '�', '„', '…', '†', '‡', '�', '‰', 'Š', '‹', 'Ś', 'Ť', 'Ž', 'Ź', '�', '‘', '’',
    '“', '”', '•', '–', '—', '�', '™', 'š', '›', 'ś', 'ť', 'ž', 'ź', '\u{a0}', 'ˇ', '˘', 'Ł', '¤',
    'Ą', '¦', '§', '¨', '©', 'Ş', '«', '¬', '\u{ad}', '®', 'Ż', '°', '±', '˛', 'ł', '´', 'µ', '¶',
    '·', '¸', 'ą', 'ş', '»', 'Ľ', '˝', 'ľ', 'ż', 'Ŕ', 'Á', 'Â', 'Ă', 'Ä', 'Ĺ', 'Ć', 'Ç', 'Č', 'É',
    'Ę', 'Ë', 'Ě', 'Í', 'Î', 'Ď', 'Đ', 'Ń', 'Ň', 'Ó', 'Ô', 'Ő', 'Ö', '×', 'Ř', 'Ů', 'Ú', 'Ű', 'Ü',
    'Ý', 'Ţ', 'ß', 'ŕ', 'á', 'â', 'ă', 'ä', 'ĺ', 'ć', 'ç', 'č', 'é', 'ę', 'ë', 'ě', 'í', 'î', 'ď',
    'đ', 'ń', 'ň', 'ó', 'ô', 'ő', 'ö', '÷', 'ř', 'ů', 'ú', 'ű', 'ü', 'ý', 'ţ', '˙',
];
const CP1251: [char; 128] = [
    'Ђ', 'Ѓ', '‚', 'ѓ', '„', '…', '†', '‡', '€', '‰', 'Љ', '‹', 'Њ', 'Ќ', 'Ћ', 'Џ', 'ђ', '‘', '’',
    '“', '”', '•', '–', '—', '�', '™', 'љ', '›', 'њ', 'ќ', 'ћ', 'џ', '\u{a0}', 'Ў', 'ў', 'Ј', '¤',
    'Ґ', '¦', '§', 'Ё', '©', 'Є', '«', '¬', '\u{ad}', '®', 'Ї', '°', '±', 'І', 'і', 'ґ', 'µ', '¶',
    '·', 'ё', '№', 'є', '»', 'ј', 'Ѕ', 'ѕ', 'ї', 'А', 'Б', 'В', 'Г', 'Д', 'Е', 'Ж', 'З', 'И', 'Й',
    'К', 'Л', 'М', 'Н', 'О', 'П', 'Р', 'С', 'Т', 'У', 'Ф', 'Х', 'Ц', 'Ч', 'Ш', 'Щ', 'Ъ', 'Ы', 'Ь',
    'Э', 'Ю', 'Я', 'а', 'б', 'в', 'г', 'д', 'е', 'ж', 'з', 'и', 'й', 'к', 'л', 'м', 'н', 'о', 'п',
    'р', 'с', 'т', 'у', 'ф', 'х', 'ц', 'ч', 'ш', 'щ', 'ъ', 'ы', 'ь', 'э', 'ю', 'я',
];
const CP1252: [char; 128] = [
    '€', '�', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '�', 'Ž', '�', '�', '‘', '’',
    '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '�', 'ž', 'Ÿ', '\u{a0}', '¡', '¢', '£', '¤',
    '¥', '¦', '§', '¨', '©', 'ª', '«', '¬', '\u{ad}', '®', '¯', '°', '±', '²', '³', '´', 'µ', '¶',
    '·', '¸', '¹', 'º', '»', '¼', '½', '¾', '¿', 'À', 'Á', 'Â', 'Ã', 'Ä', 'Å', 'Æ', 'Ç', 'È', 'É',
    'Ê', 'Ë', 'Ì', 'Í', 'Î', 'Ï', 'Ð', 'Ñ', 'Ò', 'Ó', 'Ô', 'Õ', 'Ö', '×', 'Ø', 'Ù', 'Ú', 'Û', 'Ü',
    'Ý', 'Þ', 'ß', 'à', 'á', 'â', 'ã', 'ä', 'å', 'æ', 'ç', 'è', 'é', 'ê', 'ë', 'ì', 'í', 'î', 'ï',
    'ð', 'ñ', 'ò', 'ó', 'ô', 'õ', 'ö', '÷', 'ø', 'ù', 'ú', 'û', 'ü', 'ý', 'þ', 'ÿ',
];
const LATIN9: [char; 128] = [
    '\u{80}', '\u{81}', '\u{82}', '\u{83}', '\u{84}', '\u{85}', '\u{86}', '\u{87}', '\u{88}',
    '\u{89}', '\u{8a}', '\u{8b}', '\u{8c}', '\u{8d}', '\u{8e}', '\u{8f}', '\u{90}', '\u{91}',
    '\u{92}', '\u{93}', '\u{94}', '\u{95}', '\u{96}', '\u{97}', '\u{98}', '\u{99}', '\u{9a}',
    '\u{9b}', '\u{9c}', '\u{9d}', '\u{9e}', '\u{9f}', '\u{a0}', '¡', '¢', '£', '€', '¥', 'Š', '§',
    'š', '©', 'ª', '«', '¬', '\u{ad}', '®', '¯', '°', '±', '²', '³', 'Ž', 'µ', '¶', '·', 'ž', '¹',
    'º', '»', 'Œ', 'œ', 'Ÿ', '¿', 'À', 'Á', 'Â', 'Ã', 'Ä', 'Å', 'Æ', 'Ç', 'È', 'É', 'Ê', 'Ë', 'Ì',
    'Í', 'Î', 'Ï', 'Ð', 'Ñ', 'Ò', 'Ó', 'Ô', 'Õ', 'Ö', '×', 'Ø', 'Ù', 'Ú', 'Û', 'Ü', 'Ý', 'Þ', 'ß',
    'à', 'á', 'â', 'ã', 'ä', 'å', 'æ', 'ç', 'è', 'é', 'ê', 'ë', 'ì', 'í', 'î', 'ï', 'ð', 'ñ', 'ò',
    'ó', 'ô', 'õ', 'ö', '÷', 'ø', 'ù', 'ú', 'û', 'ü', 'ý', 'þ', 'ÿ',
];
