//! JDF-R426: one phone number and one website out of what operators write.

use super::policy::AgenciesPolicy;

/// The first phone number of the text as written, without the further numbers, notes and
/// extension ranges after it: `222 744 900, 725 100 725`, `546 411 053-7`. A Czech number ends
/// after its nine digits; any other at the first character no number has, where a bracket or
/// slash belongs to an area code only (`+48 (18) 337 55 21`). `None` when the text has no digit.
pub(super) fn phone(text: &str, policy: &AgenciesPolicy) -> Option<Box<str>> {
    let national = policy.phone_national_digits;
    let start = text.find(|c: char| c == '+' || c.is_ascii_digit())?;
    let start = start - usize::from(text[..start].ends_with('('));
    let text = &text[start..];
    let mut digits = String::new();
    // Where each digit ends.
    let mut ends = Vec::new();
    for (at, c) in text.char_indices() {
        match c {
            '0'..='9' => {
                digits.push(c);
                ends.push(at + 1);
            }
            '+' if digits.is_empty() => {}
            '(' | ')' | '/' if digits.len() < national => {}
            '-' => {}
            _ if c.is_whitespace() => {}
            _ => break,
        }
    }

    let code = &*policy.phone_calling_code;
    let calling = digits.strip_prefix("00").unwrap_or(&digits);
    let abroad = text.trim_start_matches('(').starts_with('+') || digits.starts_with('0');
    let length = if calling.starts_with(code) && calling.len() >= code.len() + national {
        digits.len() - calling.len() + code.len() + national
    } else if abroad {
        digits.len()
    } else {
        digits.len().min(national)
    };
    let end = *ends.get(length.checked_sub(1)?)?;
    Some(text[..end].into())
}

/// The first website of the text, with the prefix when it has no scheme. A space in the place
/// of a dot after `www`, or beside a dot, is repaired (`www atlas-bus.cz`). `None` when what is
/// left has no usable host.
pub(super) fn website(text: &str, policy: &AgenciesPolicy) -> Option<Box<str>> {
    let text = text.trim();
    let (scheme, text) = policy
        .url_schemes
        .iter()
        .find_map(|scheme| {
            let (head, rest) = text.split_at_checked(scheme.len())?;
            head.eq_ignore_ascii_case(scheme).then_some((scheme, rest))
        })
        .unwrap_or((&policy.url_prefix, text));
    let mut words = text
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';'))
        .filter(|word| !word.is_empty());
    let mut site = words.next()?.to_owned();
    for word in words {
        if site.eq_ignore_ascii_case("www") {
            site.push('.');
        } else if !(site.ends_with('.') || word.starts_with('.')) {
            break;
        }
        site.push_str(word);
    }
    let host = site.split(['/', '?', '#', ':']).next()?;
    let usable = host.contains('.')
        && host.split('.').all(|label| {
            !label.is_empty() && label.chars().all(|c| c.is_alphanumeric() || c == '-')
        });
    usable.then(|| format!("{scheme}{site}").into())
}

#[cfg(test)]
mod tests {
    use super::super::policy::Policy;
    use super::*;

    #[test]
    fn r426_the_first_phone_number_is_published() {
        let policy = Policy::builtin().agencies;
        for (text, number) in [
            ("222 744 900", Some("222 744 900")),
            ("+420234704560", Some("+420234704560")),
            ("222 744 900, 725 100 725", Some("222 744 900")),
            ("222 744 900 725 100 725", Some("222 744 900")),
            (
                "+420 222 744 900, 420 725 100 725",
                Some("+420 222 744 900"),
            ),
            ("420 725 100 725 / 222 744 900", Some("420 725 100 725")),
            ("00 420 607 609 707", Some("00 420 607 609 707")),
            ("296 191 817 (296 192 150)", Some("296 191 817")),
            ("737 248 869 (po-pá 7:00-15:30)", Some("737 248 869")),
            ("tel. 546 411 053-7", Some("546 411 053")),
            ("předprodej - 725 345 107, 725 345 114", Some("725 345 107")),
            ("(+420) 222 744 900", Some("(+420) 222 744 900")),
            // Foreign numbers have their own lengths, area codes and extensions.
            ("+49 3501 7111-0", Some("+49 3501 7111-0")),
            (
                "+48 (18) 337 55 21, +48 663 763 954",
                Some("+48 (18) 337 55 21"),
            ),
            ("+48 663 763 954 (8:00)", Some("+48 663 763 954")),
            ("09971/78-480", Some("09971/78-480")),
            ("0322-5642187", Some("0322-5642187")),
            ("neuvedeno", None),
            ("+", None),
        ] {
            assert_eq!(phone(text, &policy).as_deref(), number, "{text}");
        }
    }

    #[test]
    fn r426_websites_are_repaired_or_left_out() {
        let policy = Policy::builtin().agencies;
        for (text, site) in [
            ("www.dpp.cz", Some("http://www.dpp.cz")),
            ("https://pid.cz", Some("https://pid.cz")),
            ("HTTP://www.dpp.cz", Some("http://www.dpp.cz")),
            ("www atlas-bus.cz", Some("http://www.atlas-bus.cz")),
            ("http:// www. dpp .cz", Some("http://www.dpp.cz")),
            ("www.arriva.cz, www.dpp.cz", Some("http://www.arriva.cz")),
            (
                "www.icomtransport.cz/csad-slany/",
                Some("http://www.icomtransport.cz/csad-slany/"),
            ),
            ("info@dpp.cz", None),
            ("www..cz", None),
            ("nemáme", None),
        ] {
            assert_eq!(website(text, &policy).as_deref(), site, "{text}");
        }
    }
}
