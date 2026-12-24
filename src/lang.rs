//! The language of the interface: English or Thai.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static THAI: AtomicBool = AtomicBool::new(false);

pub fn thai() -> bool {
    THAI.load(Relaxed)
}

pub fn set_thai(on: bool) {
    THAI.store(on, Relaxed);
}

/// Whether to start in Thai: the user's own pick if there is one, else what the computer uses.
pub fn starts_thai(picked: Option<&str>, system: Option<&str>) -> bool {
    picked.or(system).is_some_and(|l| l == "th" || l.starts_with("th-") || l.starts_with("th_"))
}

pub fn tr(english: &'static str, thai_text: &'static str) -> &'static str {
    if thai() { thai_text } else { english }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_pick_beats_the_system_language() {
        assert!(starts_thai(None, Some("th-TH")) && starts_thai(Some("th"), Some("en-US")));
        assert!(!starts_thai(None, Some("en-TH")) && !starts_thai(Some("en"), Some("th-TH")));
        assert!(!starts_thai(None, None));
    }
}
