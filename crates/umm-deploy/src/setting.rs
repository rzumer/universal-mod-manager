//! One key of a settings file outside the game folder, in the file's own format: an ini file
//! ([`crate::ini`]) or a JSON object ([`crate::json`], its key at the top level). Everything
//! else in the file keeps its bytes.

use umm_gamedef::SettingFormat;

/// The key's value, if the file sets it (for JSON, as compact JSON).
pub(crate) fn get(format: SettingFormat, text: &str, section: &str, key: &str) -> Option<String> {
    match format {
        SettingFormat::Ini => crate::ini::get(text, section, key),
        SettingFormat::Json => crate::json::get_value(text, key),
    }
}

/// The text with the key set to `value`, or removed with `None`. `None` when the file is not
/// what its format says (a JSON file that is not an object).
pub(crate) fn set(
    format: SettingFormat,
    text: &str,
    section: &str,
    key: &str,
    value: Option<&str>,
) -> Option<String> {
    match format {
        SettingFormat::Ini => Some(crate::ini::set(text, section, key, value)),
        SettingFormat::Json => crate::json::set_value(text, key, value),
    }
}

/// Whether the file has the section (a JSON file has none: always).
pub(crate) fn has_section(format: SettingFormat, text: &str, section: &str) -> bool {
    match format {
        SettingFormat::Ini => crate::ini::has_section(text, section),
        SettingFormat::Json => true,
    }
}

/// The text without the section, if it sets no key.
pub(crate) fn remove_empty_section(format: SettingFormat, text: &str, section: &str) -> String {
    match format {
        SettingFormat::Ini => crate::ini::remove_empty_section(text, section),
        SettingFormat::Json => text.to_string(),
    }
}

/// Whether the file sets any key at all.
pub(crate) fn has_keys(format: SettingFormat, text: &str) -> bool {
    match format {
        SettingFormat::Ini => crate::ini::has_keys(text),
        SettingFormat::Json => crate::json::has_members(text),
    }
}
