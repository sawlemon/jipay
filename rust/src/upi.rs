//! UPI IDs and pay links. Port of lib/splitlib/upi.py.

use std::collections::HashSet;
use std::sync::LazyLock;

use percent_encoding::{utf8_percent_encode, AsciiSet, CONTROLS};

const KNOWN_HANDLES: &[&str] = &[
    "abfspay", "airtel", "apl", "axisb", "axisbank", "axl", "barodampay", "boi", "cnrb", "dbs", "fam",
    "fbl", "federal", "freecharge", "goaxb", "hdfcbank", "hsbc", "ibl", "icici", "idbi", "idfcbank",
    "ikwik", "indus", "jio", "jupiteraxis", "kbl", "kotak", "kmbl", "mahb", "naviaxis", "okaxis",
    "okhdfcbank", "okicici", "oksbi", "paytm", "pingpay", "pnb", "pthdfc", "ptaxis", "ptsbi", "ptyes",
    "pty", "ptys", "rapl", "rbl", "sbi", "sib", "slc", "superyes", "timecosmos", "uco", "unionbank",
    "upi", "utbi", "waaxis", "wahdfcbank", "waicici", "wasbi", "yapl", "ybl", "yesbank", "yesbankltd",
    "yesg", "axisgo", "kiwiyes", "yespop", "fifederal", "niyoicici", "sliceaxis", "mobikwik",
    "postbank",
];

static KNOWN: LazyLock<HashSet<&'static str>> =
    LazyLock::new(|| KNOWN_HANDLES.iter().copied().collect());

fn valid_vpa(vpa: &str) -> bool {
    // [a-z0-9][a-z0-9._-]{1,254}@[a-z][a-z0-9]{1,63}
    let Some(at) = vpa.find('@') else { return false };
    let (local, handle) = (&vpa[..at], &vpa[at + 1..]);
    if !(2..=255).contains(&local.len()) || !(2..=64).contains(&handle.len()) {
        return false;
    }
    let b = local.as_bytes();
    if !(b[0].is_ascii_lowercase() || b[0].is_ascii_digit()) {
        return false;
    }
    if !b[1..]
        .iter()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'.' || *c == b'_' || *c == b'-')
    {
        return false;
    }
    let h = handle.as_bytes();
    if !h[0].is_ascii_lowercase() {
        return false;
    }
    h[1..].iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

/// Returns (vpa, error, warning). vpa is None on error.
pub fn check_vpa(text: &str) -> (Option<String>, Option<String>, Option<String>) {
    let vpa = text.trim().to_lowercase();
    if vpa.is_empty() {
        return (None, Some("Enter a UPI ID, like name@okaxis".into()), None);
    }
    if vpa.matches('@').count() != 1 {
        return (
            None,
            Some("A UPI ID has exactly one @, like name@okaxis".into()),
            None,
        );
    }
    if !valid_vpa(&vpa) {
        return (
            None,
            Some(
                "That doesn't look like a UPI ID. Use letters, numbers, dots, dashes or _ before the @"
                    .into(),
            ),
            None,
        );
    }
    let handle = vpa.split('@').nth(1).unwrap_or("").to_string();
    let warning = if KNOWN.contains(handle.as_str()) {
        None
    } else {
        Some(format!("@{handle} isn't a handle we know. Check the name to be sure"))
    };
    (Some(vpa), None, warning)
}

const ENC: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'$')
    .add(b'%')
    .add(b'&')
    .add(b'\'')
    .add(b'(')
    .add(b')')
    .add(b'*')
    .add(b'+')
    .add(b',')
    .add(b'/')
    .add(b':')
    .add(b';')
    .add(b'<')
    .add(b'=')
    .add(b'>')
    .add(b'?')
    .add(b'@')
    .add(b'[')
    .add(b'\\')
    .add(b']')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}');

fn q(s: &str) -> String {
    utf8_percent_encode(s, ENC).to_string()
}

/// upi://pay link any UPI app opens. amount in paise; None leaves it for the payer to type.
pub fn pay_link(vpa: &str, name: &str, amount: Option<i64>, note: Option<&str>) -> String {
    let pn: String = name.chars().take(40).collect();
    let mut out = format!("upi://pay?pa={}&pn={}", q(vpa), q(&pn));
    if let Some(a) = amount {
        if a != 0 {
            out.push_str(&format!("&am={}.{:02}", a / 100, a % 100));
        }
    }
    out.push_str("&cu=INR");
    if let Some(n) = note {
        if !n.is_empty() {
            let tn: String = n.chars().take(50).collect();
            out.push_str(&format!("&tn={}", q(&tn)));
        }
    }
    out
}

const IOS_APPS: [(&str, &str); 3] = [
    ("Google Pay", "gpay://upi/pay?"),
    ("PhonePe", "phonepe://pay?"),
    ("Paytm", "paytmmp://pay?"),
];

/// [(app, link)] for iOS from a upi://pay link.
pub fn app_links(link: &str) -> Vec<(String, String)> {
    let query = link.split('?').nth(1).unwrap_or("");
    IOS_APPS
        .iter()
        .map(|(app, prefix)| (app.to_string(), format!("{prefix}{query}")))
        .collect()
}

pub fn check_link(vpa: &str) -> String {
    format!("upi://pay?pa={}&cu=INR", q(vpa))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_vpa_ok() {
        let (vpa, err, warn) = check_vpa("  Test.Ravi@OKAXIS ");
        assert_eq!(vpa.as_deref(), Some("test.ravi@okaxis"));
        assert!(err.is_none());
        assert!(warn.is_none());
        assert!(check_vpa("testravi").0.is_none());
        assert!(check_vpa("a@b@okaxis").0.is_none());
        assert!(check_vpa("test ravi@okaxis").0.is_none());
        let (vpa, err, warn) = check_vpa("testravi@newbank");
        assert_eq!(vpa.as_deref(), Some("testravi@newbank"));
        assert!(err.is_none());
        assert!(warn.unwrap().contains("@newbank"));
    }

    #[test]
    fn links_match_python() {
        assert_eq!(
            pay_link("test.ravi@okaxis", "Test Ravi", Some(41237), Some("Goa trip")),
            "upi://pay?pa=test.ravi%40okaxis&pn=Test%20Ravi&am=412.37&cu=INR&tn=Goa%20trip"
        );
        assert_eq!(
            check_link("test.ravi@okaxis"),
            "upi://pay?pa=test.ravi%40okaxis&cu=INR"
        );
    }
}
