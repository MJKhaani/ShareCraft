//! Editing for masked setup fields. Never return passphrase text to the OS.
use std::ops::Range;
use zeroize::{Zeroize, Zeroizing};

pub fn end(value: &[u8]) -> usize {
    std::str::from_utf8(value)
        .unwrap_or_default()
        .encode_utf16()
        .count()
}

fn byte_at(text: &str, mut offset: usize) -> Option<usize> {
    for (index, ch) in text.char_indices() {
        if offset == 0 {
            return Some(index);
        }
        offset = offset.checked_sub(ch.len_utf16())?;
    }
    (offset == 0).then_some(text.len())
}

// macOS sends explicit UTF-16 replacement ranges for some input methods.
// Reject invalid ranges and oversized input without submitting a partial edit.
pub fn replace(value: &mut Zeroizing<Vec<u8>>, range: Option<Range<usize>>, text: &str) -> bool {
    if text.len() > 1024 || text.chars().any(char::is_control) {
        return false;
    }
    let (a, b) = if let Some(range) = range {
        let Ok(old) = std::str::from_utf8(value) else {
            return false;
        };
        let (Some(a), Some(b)) = (byte_at(old, range.start), byte_at(old, range.end)) else {
            return false;
        };
        (a, b)
    } else {
        (value.len(), value.len())
    };
    if a > b || value.len() - (b - a) + text.len() > 1024 {
        return false;
    }
    let mut next = Zeroizing::new(Vec::with_capacity(1024));
    next.extend_from_slice(&value[..a]);
    next.extend_from_slice(text.as_bytes());
    next.extend_from_slice(&value[b..]);
    value.zeroize();
    *value = next;
    true
}

#[test]
fn native_edits_preserve_exact_bytes() {
    let mut v = Zeroizing::new(Vec::new());
    assert!(replace(&mut v, None, " a🔑b "));
    assert_eq!(end(&v), 6);
    assert!(!replace(&mut v, Some(3..4), "x"));
    assert!(replace(&mut v, Some(2..4), "é"));
    assert!(!replace(&mut v, None, "\r"));
    assert!(!replace(&mut v, None, &"a".repeat(1024)));
    assert_eq!(&v[..], " aéb ".as_bytes());
    assert!(replace(&mut v, Some(0..5), "another phrase"));
    assert_eq!(&v[..], b"another phrase");
}
