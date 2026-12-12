use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use gpui::SharedString;

thread_local! {
    static MESSAGES: RefCell<BTreeMap<String, String>> = const { RefCell::new(BTreeMap::new()) };
}

pub(super) const MAX_CATALOG: u64 = 8 * 1024 * 1024;

pub(super) fn translate(source: &str) -> SharedString {
    MESSAGES.with_borrow(|messages| {
        messages
            .get(source)
            .map_or_else(|| source.to_owned(), Clone::clone)
            .into()
    })
}

pub(super) fn select(directory: &Path, code: &str) {
    let messages = catalogs(directory)
        .remove(code)
        .and_then(|path| {
            let bytes = fs::read(&path).ok()?;
            if path.extension()?.to_str()? == "qm" {
                Some(read_qm(&bytes))
            } else {
                Some(read_po(std::str::from_utf8(&bytes).ok()?))
            }
        })
        .unwrap_or_default();
    MESSAGES.set(messages);
}

pub(super) fn catalogs(directory: &Path) -> BTreeMap<String, PathBuf> {
    let mut catalogs = BTreeMap::new();
    for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
        let path = entry.path();
        let Some(locale) = path.file_stem().and_then(|value| value.to_str()) else {
            continue;
        };
        let is_qm = path.extension().is_some_and(|ext| ext == "qm");
        let locale = if is_qm {
            locale.strip_prefix("mmc_").unwrap_or(locale)
        } else {
            locale
        };
        if locale == "en"
            || !valid_code(locale)
            || !(is_qm || path.extension().is_some_and(|ext| ext == "po"))
            || !entry.file_type().is_ok_and(|kind| kind.is_file())
            || !entry
                .metadata()
                .is_ok_and(|metadata| metadata.len() <= MAX_CATALOG)
        {
            continue;
        }
        if is_qm {
            catalogs.entry(locale.to_owned()).or_insert(path);
        } else {
            catalogs.insert(locale.to_owned(), path);
        }
    }
    catalogs
}

pub(super) fn valid_code(locale: &str) -> bool {
    !locale.is_empty()
        && locale
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

// MultiMC publishes Qt Linguist catalogs with UTF-8 source strings and
// big-endian UTF-16 translations in the messages section.
pub(super) fn read_qm(mut bytes: &[u8]) -> BTreeMap<String, String> {
    const MAGIC: &[u8] = &[
        0x3c, 0xb8, 0x64, 0x18, 0xca, 0xef, 0x9c, 0x95, 0xcd, 0x21, 0x1c, 0xbf, 0x60, 0xa1, 0xbd,
        0xdd,
    ];
    fn field<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
        let size = u32::from_be_bytes(*input.split_off(..4)?.first_chunk::<4>()?);
        if size == u32::MAX {
            return Some(&[]);
        }
        input.split_off(..size as usize)
    }
    fn messages(mut bytes: &[u8]) -> Option<BTreeMap<String, String>> {
        let mut catalog = BTreeMap::new();
        let mut source = "";
        let mut translation = None;
        while let Some(tag) = bytes.split_off_first() {
            match tag {
                1 => {
                    if let Some(text) = translation.take()
                        && !source.is_empty()
                    {
                        catalog.entry(source.to_owned()).or_insert(text);
                    }
                    source = "";
                }
                3 => {
                    let raw = field(&mut bytes)?;
                    if translation.is_none() && !raw.is_empty() && raw.len().is_multiple_of(2) {
                        let units = raw
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .copied()
                            .map(u16::from_be_bytes);
                        translation = char::decode_utf16(units)
                            .collect::<Result<String, _>>()
                            .ok();
                    }
                }
                6 => source = std::str::from_utf8(field(&mut bytes)?).ok()?,
                7 | 8 => {
                    field(&mut bytes)?;
                }
                _ => return None,
            }
        }
        Some(catalog)
    }
    if let Some(sections) = bytes.strip_prefix(MAGIC) {
        bytes = sections;
        while let Some(tag) = bytes.split_off_first() {
            let Some(data) = field(&mut bytes) else { break };
            if *tag == 0x69 {
                return messages(data).unwrap_or_default();
            }
        }
    }
    BTreeMap::new()
}

#[derive(Default)]
struct Entry {
    id: String,
    translation: String,
    fuzzy: bool,
    plural: bool,
}

impl Entry {
    fn add(self, result: &mut BTreeMap<String, String>) {
        if !self.fuzzy && !self.plural && !self.id.is_empty() && !self.translation.is_empty() {
            result.entry(self.id).or_insert(self.translation);
        }
    }
}

enum Part {
    Other,
    Id,
    Translation,
}

fn read_po(contents: &str) -> BTreeMap<String, String> {
    let mut result = BTreeMap::new();
    let mut entry = Entry::default();
    let mut part = Part::Other;
    for line in contents
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
    {
        if line.is_empty()
            || line.starts_with('#')
            || line.starts_with("msgctxt ")
            || line.starts_with("msgid ")
        {
            if !entry.translation.is_empty() {
                std::mem::take(&mut entry).add(&mut result);
            } else if line.is_empty() {
                entry = Entry::default();
            }
            part = Part::Other;
        }
        if let Some(flags) = line.strip_prefix("#,") {
            entry.fuzzy = flags.split(',').any(|flag| flag.trim() == "fuzzy");
        } else if let Some(value) = line.strip_prefix("msgid ") {
            entry.id = quoted(value);
            part = Part::Id;
        } else if line.starts_with("msgid_plural ") || line.starts_with("msgstr[") {
            entry.plural = true;
            part = Part::Other;
        } else if let Some(value) = line.strip_prefix("msgstr ") {
            entry.translation = quoted(value);
            part = Part::Translation;
        } else if line.starts_with('"') {
            match part {
                Part::Id => entry.id.push_str(&quoted(line)),
                Part::Translation => entry.translation.push_str(&quoted(line)),
                Part::Other => {}
            }
        }
    }
    entry.add(&mut result);
    result
}

fn quoted(value: &str) -> String {
    serde_json::from_str::<String>(value.trim()).unwrap_or_default()
}
