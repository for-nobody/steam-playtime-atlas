//! The same bundled catalog is used by the shell and both report modes.
use std::{collections::BTreeMap, sync::OnceLock};

pub(crate) const TAGS: [&str; 4] = ["zh-CN", "zh-TW", "en-US", "ja-JP"];
pub(crate) fn resolve(explicit: u8, languages: &[&str]) -> usize {
    if (1..=4).contains(&explicit) {
        return usize::from(explicit - 1);
    }
    for language in languages {
        let tag = language.to_ascii_lowercase();
        let mut parts = tag.split(['-', '_']);
        let first = parts.next().unwrap_or("");
        let fields: Vec<_> = parts.collect();
        if fields
            .iter()
            .any(|s| s.is_empty() || s.len() > 8 || !s.bytes().all(|b| b.is_ascii_alphanumeric()))
            || fields.last().is_some_and(|s| s.len() == 1)
        {
            continue;
        }
        let mut base = fields
            .iter()
            .copied()
            .take_while(|s| s.len() > 1)
            .peekable();
        let script = base.next_if(|s| s.len() == 4 && s.bytes().all(|c| c.is_ascii_alphabetic()));
        let region = base.next_if(|s| {
            s.len() == 2 && s.bytes().all(|c| c.is_ascii_alphabetic())
                || s.len() == 3 && s.bytes().all(|c| c.is_ascii_digit())
        });
        if base.any(|s| s.len() < 5) {
            continue;
        }
        match first {
            "en" => return 2,
            "ja" => return 3,
            "zh" => {
                return match script {
                    Some("hans") => 0,
                    Some("hant") => 1,
                    _ => usize::from(matches!(region, Some("tw" | "hk" | "mo"))),
                };
            }
            _ => {}
        }
    }
    2
}
pub(crate) fn windows(explicit: u8) -> usize {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserPreferredUILanguages(
            flags: u32,
            count: *mut u32,
            buffer: *mut u16,
            size: *mut u32,
        ) -> i32;
    }
    let mut buf = vec![0u16; 8192];
    let mut size = buf.len() as u32;
    let mut count = 0;
    // MUI_LANGUAGE_NAME returns a double-NUL terminated list of BCP 47 tags.
    if unsafe { GetUserPreferredUILanguages(8, &mut count, buf.as_mut_ptr(), &mut size) } == 0 {
        return resolve(explicit, &[]);
    }
    let names = String::from_utf16_lossy(&buf[..size as usize]);
    resolve(
        explicit,
        &names.split('\0').take(count as usize).collect::<Vec<_>>(),
    )
}
pub(crate) fn text(index: usize, key: &str) -> &'static str {
    static CATALOG: OnceLock<BTreeMap<String, [String; 4]>> = OnceLock::new();
    let catalog = CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("messages.json")).expect("validated UI catalog")
    });
    catalog
        .get(key)
        .map(|row| {
            row.get(index)
                .filter(|s| !s.is_empty())
                .unwrap_or(&row[2])
                .as_str()
        })
        .unwrap_or("This message is unavailable.")
}

pub(crate) fn preference(parent: &std::path::Path) -> u8 {
    super::Store::open_read_only(parent)
        .and_then(|s| s.display())
        .map_or(0, |d| d.locale)
}
