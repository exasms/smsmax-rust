//! Thai mobile numbers.

/// Converts a Thai mobile number to E.164, the form SMSMAX always answers in.
///
/// Use it to match your own records with
/// [`Recipient::to`](crate::messages::Recipient::to) or
/// [`Otp::destination`](crate::otp::Otp::destination). It accepts the forms the
/// API documents (`0812345678`, `081-234-5678`, `+66 81 234 5678`,
/// `66812345678`) and returns `None` for anything else. The API makes the final
/// decision on what it accepts, so requests are not checked with this.
///
/// ```
/// use smsmax::phone::to_e164;
///
/// assert_eq!(to_e164("081-234-5678").as_deref(), Some("+66812345678"));
/// assert_eq!(to_e164("021234567"), None); // a landline
/// ```
pub fn to_e164(input: &str) -> Option<String> {
    let input = input.trim();
    let (international, rest) = match input.strip_prefix('+') {
        Some(rest) => (true, rest),
        None => (false, input),
    };
    if !rest
        .chars()
        .all(|c| c.is_ascii_digit() || c == ' ' || c == '-')
    {
        return None;
    }
    let digits: String = rest.chars().filter(char::is_ascii_digit).collect();

    let national = match digits.strip_prefix("66") {
        Some(national) => national,
        None if international => return None,
        None => digits.strip_prefix('0')?,
    };
    (national.len() == 9 && national.starts_with(['6', '8', '9'])).then(|| format!("+66{national}"))
}

#[cfg(test)]
mod tests {
    use super::to_e164;

    #[test]
    fn documented_forms() {
        for input in [
            "0812345678",
            "081-234-5678",
            "+66 81 234 5678",
            "66812345678",
            "+66812345678",
            " 0812345678 ",
        ] {
            assert_eq!(to_e164(input).as_deref(), Some("+66812345678"), "{input}");
        }
        assert_eq!(to_e164("0612345678").as_deref(), Some("+66612345678"));
        assert_eq!(to_e164("0912345678").as_deref(), Some("+66912345678"));
    }

    #[test]
    fn everything_else_is_none() {
        for input in [
            "021234567",
            "hello",
            "",
            "+",
            "0712345678",
            "081234567",
            "08123456789",
            "+0812345678",
            "+12025550100",
            "812345678",
            "0812345678x",
            "๐๘๑๒๓๔๕๖๗๘",
        ] {
            assert_eq!(to_e164(input), None, "{input}");
        }
    }
}
