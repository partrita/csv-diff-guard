//! Python-compatible number formatting helpers used by the checks and report renderers.

/// Python `f"{n:,}"` — thousands separators, negative sign kept.
pub fn thousands(n: i64) -> String {
    if n < 0 {
        return format!("-{}", group_digits(&(n as i128).unsigned_abs().to_string()));
    }
    group_digits(&n.to_string())
}

/// Python `f"{n:+,}"` — always a sign, thousands separators.
pub fn signed_thousands(n: i64) -> String {
    if n < 0 {
        format!("-{}", group_digits(&(n as i128).unsigned_abs().to_string()))
    } else {
        format!("+{}", group_digits(&n.to_string()))
    }
}

fn group_digits(digits: &str) -> String {
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    let len = digits.len();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Python `f"{value:+.1f}%"`.
pub fn signed_pct(value: f64) -> String {
    if value.is_sign_negative() || value < 0.0 {
        format!("-{:.1}%", value.abs())
    } else {
        format!("+{:.1}%", value)
    }
}

/// Python `f"{value:g}"` (default precision 6).
pub fn fmt_g(value: f64) -> String {
    if value.is_nan() {
        return "nan".to_string();
    }
    if value.is_infinite() {
        return if value > 0.0 {
            "inf".to_string()
        } else {
            "-inf".to_string()
        };
    }
    if value == 0.0 {
        return if value.is_sign_negative() {
            "-0".to_string()
        } else {
            "0".to_string()
        };
    }
    // 6 significant digits, rounded like Python's printf-style %g.
    let sci = format!("{:.5e}", value);
    let (mant, exp_text) = sci.split_once('e').unwrap_or((sci.as_str(), "0"));
    let exp: i32 = exp_text.parse().unwrap_or(0);
    let (sign, mant) = match mant.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", mant),
    };
    let digits: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    if !(-4..6).contains(&exp) {
        // Exponential form: trim trailing zeros of the mantissa.
        let mut trimmed = mant.to_string();
        if trimmed.contains('.') {
            while trimmed.ends_with('0') {
                trimmed.pop();
            }
            if trimmed.ends_with('.') {
                trimmed.pop();
            }
        }
        let exp_sign = if exp < 0 { '-' } else { '+' };
        format!("{}{}e{}{:02}", sign, trimmed, exp_sign, exp.abs())
    } else {
        // Fixed form: place the decimal point using the exponent.
        let point = 1 + exp; // digits to the left of the decimal point
        let mut out = if point <= 0 {
            format!("0.{}{}", "0".repeat((-point) as usize), digits)
        } else if (point as usize) >= digits.len() {
            format!("{}{}", digits, "0".repeat(point as usize - digits.len()))
        } else {
            format!(
                "{}.{}",
                &digits[..point as usize],
                &digits[point as usize..]
            )
        };
        if out.contains('.') {
            while out.ends_with('0') {
                out.pop();
            }
            if out.ends_with('.') {
                out.pop();
            }
        }
        format!("{}{}", sign, out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands_and_signed() {
        assert_eq!(thousands(400), "400");
        assert_eq!(thousands(1234567), "1,234,567");
        assert_eq!(thousands(-44), "-44");
        assert_eq!(thousands(0), "0");
        assert_eq!(signed_thousands(-44), "-44");
        assert_eq!(signed_thousands(0), "+0");
        assert_eq!(signed_thousands(12345), "+12,345");
    }

    #[test]
    fn signed_percent() {
        assert_eq!(signed_pct(-11.0), "-11.0%");
        assert_eq!(signed_pct(225.0), "+225.0%");
        assert_eq!(signed_pct(0.0), "+0.0%");
        assert_eq!(signed_pct(-80.0), "-80.0%");
    }

    #[test]
    fn g_format_matches_python() {
        assert_eq!(fmt_g(5.0), "5");
        assert_eq!(fmt_g(2.0), "2");
        assert_eq!(fmt_g(10.0), "10");
        assert_eq!(fmt_g(25.0), "25");
        assert_eq!(fmt_g(0.0), "0");
        assert_eq!(fmt_g(29.437), "29.437");
        assert_eq!(fmt_g(5.5), "5.5");
        assert_eq!(fmt_g(123456.0), "123456");
        assert_eq!(fmt_g(1234567.0), "1.23457e+06");
        assert_eq!(fmt_g(1e-5), "1e-05");
        assert_eq!(fmt_g(1.0 / 3.0), "0.333333");
        assert_eq!(fmt_g(100.0), "100");
        assert_eq!(fmt_g(250.0), "250");
        assert_eq!(fmt_g(0.0001), "0.0001");
        assert_eq!(fmt_g(999999.5), "1e+06");
        assert_eq!(fmt_g(50.0), "50");
        assert_eq!(fmt_g(30.0), "30");
    }
}
