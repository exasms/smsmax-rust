//! Estimates how many SMS segments, and so credits, a text takes.
//!
//! One credit is one segment, and a send costs segments × recipients. The
//! numbers SMSMAX answers with
//! ([`SentMessage::credits_reserved`](crate::messages::SentMessage::credits_reserved),
//! [`Otp::credits`](crate::otp::Otp::credits)) are the ones that count.

/// GSM 03.38 basic character set (one unit each).
const GSM7_BASIC: &str = "@£$¥èéùìòÇ\nØø\rÅåΔ_ΦΓΛΩΠΨΣΘΞÆæßÉ !\"#¤%&'()*+,-./0123456789:;<=>?¡ABCDEFGHIJKLMNOPQRSTUVWXYZÄÖÑÜ§¿abcdefghijklmnopqrstuvwxyzäöñüà";

/// GSM 03.38 extension table (an escape plus the character: two units each).
const GSM7_EXTENSION: &str = "\u{000C}^{}\\[~]|€";

/// The encoding a text is sent in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Encoding {
    /// English, digits and common symbols: 160 units, or 153 per segment when split.
    Gsm7,
    /// Any Thai character or emoji: 70 units, or 67 per segment when split.
    Ucs2,
}

/// Result of [`count`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Segments {
    /// Encoding of the whole text.
    pub encoding: Encoding,
    /// Length in the encoding's units. An emoji takes two in UCS-2.
    pub units: usize,
    /// Number of segments, which is the credits per recipient. `0` for empty text.
    pub segments: usize,
}

/// Counts the segments of `text`, trimmed at both ends as the API does.
///
/// ```
/// use smsmax::segments::{Encoding, count};
///
/// assert_eq!(count("Hello").encoding, Encoding::Gsm7);
/// assert_eq!(count(&"ก".repeat(70)).segments, 1);
/// assert_eq!(count(&"ก".repeat(71)).segments, 2);
/// ```
pub fn count(text: &str) -> Segments {
    let text = text.trim();
    let gsm7 = text
        .chars()
        .all(|c| GSM7_BASIC.contains(c) || GSM7_EXTENSION.contains(c));
    let (encoding, single, split) = if gsm7 {
        (Encoding::Gsm7, 160, 153)
    } else {
        (Encoding::Ucs2, 70, 67)
    };
    let width = |c: char| match encoding {
        Encoding::Gsm7 if GSM7_EXTENSION.contains(c) => 2,
        Encoding::Gsm7 => 1,
        Encoding::Ucs2 => c.len_utf16(),
    };

    let units = text.chars().map(width).sum();
    let segments = if units == 0 {
        0
    } else if units <= single {
        1
    } else {
        // A two-unit character is never cut in half between segments.
        let (mut segments, mut used) = (1, 0);
        for w in text.chars().map(width) {
            if used + w > split {
                segments += 1;
                used = 0;
            }
            used += w;
        }
        segments
    };
    Segments {
        encoding,
        units,
        segments,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits() {
        let segments = |s: String| count(&s).segments;
        assert_eq!(segments(String::new()), 0);
        assert_eq!(segments("a".repeat(160)), 1);
        assert_eq!(segments("a".repeat(161)), 2);
        assert_eq!(segments("a".repeat(306)), 2);
        assert_eq!(segments("a".repeat(307)), 3);
        assert_eq!(segments("ก".repeat(70)), 1);
        assert_eq!(segments("ก".repeat(71)), 2);
        assert_eq!(segments("ก".repeat(134)), 2);
        assert_eq!(segments("ก".repeat(135)), 3);
    }

    #[test]
    fn one_thai_character_or_emoji_switches_the_whole_text() {
        assert_eq!(count(&format!("{}ก", "a".repeat(70))).segments, 2);
        let emoji = count("hi 😀");
        assert_eq!((emoji.encoding, emoji.units), (Encoding::Ucs2, 5));
    }

    #[test]
    fn two_unit_characters() {
        assert_eq!(count("€").units, 2);
        assert_eq!(count(&"€".repeat(80)).segments, 1);
        // 153 is odd: 76 fit in a segment, not 76.5.
        assert_eq!(count(&"€".repeat(153)).segments, 3);
    }

    #[test]
    fn trims_like_the_api() {
        assert_eq!(count("  hi \n").units, 2);
    }
}
