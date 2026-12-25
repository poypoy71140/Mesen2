//! Textes en français ou en anglais.

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set_english(on: bool) {
    ENGLISH.store(on, Ordering::Relaxed);
}
pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}
/// Choisit le texte selon la langue réglée.
pub fn t(fr: &'static str, en: &'static str) -> &'static str {
    if english() { en } else { fr }
}
pub fn yes_no(on: bool) -> &'static str {
    if on { t("OUI", "ON") } else { t("NON", "OFF") }
}
