//! ECMAScript `Number.prototype.toString` formatting for RFC 8785 (JCS).

use std::fmt::Write as _;

/// ECMAScript `Number.prototype.toString` for a finite double, which is the
/// number form RFC 8785 requires. `-0` gives `"0"`. `None` for NaN or infinity.
pub fn format_number(x: f64) -> Option<String> {
    if !x.is_finite() {
        return None;
    }
    if x == 0.0 {
        return Some("0".to_owned());
    }
    let sci = format!("{:e}", x.abs());
    let (mantissa, exp) = sci.split_once('e')?;
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let n = exp.parse::<i32>().ok()? + 1;
    let (digits, n) = even_on_tie(x.abs(), digits, n);
    let k = digits.len() as i32;

    let mut out = String::new();
    if x < 0.0 {
        out.push('-');
    }
    if k <= n && n <= 21 {
        out.push_str(&digits);
        out.extend(std::iter::repeat_n('0', (n - k) as usize));
    } else if 0 < n && n <= 21 {
        out.push_str(&digits[..n as usize]);
        out.push('.');
        out.push_str(&digits[n as usize..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', (-n) as usize));
        out.push_str(&digits);
    } else {
        let e = n - 1;
        out.push_str(&digits[..1]);
        if k > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        let _ = write!(out, "e{}{}", if e < 0 { '-' } else { '+' }, e.abs());
    }
    Some(out)
}

#[cfg(test)]
thread_local! {
    pub(crate) static EXACT_EXPANSIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn even_on_tie(a: f64, digits: String, n: i32) -> (String, i32) {
    let k = digits.len();
    let wider = format!("{a:.prec$e}", prec = k + 17);
    let tail_is_tie = wider.split_once('e').is_some_and(|(m, _)| {
        let sig: Vec<u8> = m.bytes().filter(|b| *b != b'.').collect();
        sig.get(k) == Some(&b'5') && sig[k + 1..].iter().all(|b| *b == b'0')
    });
    if !tail_is_tie {
        return (digits, n);
    }
    #[cfg(test)]
    EXACT_EXPANSIONS.with(|c| c.set(c.get() + 1));
    let exact = format!("{a:.1100e}");
    let Some((m, e)) = exact.split_once('e') else {
        return (digits, n);
    };
    let Ok(e) = e.parse::<i32>() else {
        return (digits, n);
    };
    let exact_digits: String = m.chars().filter(|c| *c != '.').collect();
    let exact_digits = exact_digits.trim_end_matches('0');
    if exact_digits.len() < 2 || !exact_digits.ends_with('5') {
        return (digits, n);
    }
    let lo = exact_digits[..exact_digits.len() - 1].to_owned();
    let (lo, lo_n) = (lo.trim_end_matches('0').to_owned(), e + 1);
    let (hi, hi_n) = increment(&exact_digits[..exact_digits.len() - 1], e + 1);
    let is_ours = |d: &str, nn: i32| d == digits && nn == n;
    if !is_ours(&lo, lo_n) && !is_ours(&hi, hi_n) {
        return (digits, n);
    }
    let round_trips = |d: &str, nn: i32| format!("0.{d}e{nn}").parse::<f64>().ok() == Some(a);
    let candidates: Vec<(String, i32)> = [(lo, lo_n), (hi, hi_n)]
        .into_iter()
        .filter(|(d, nn)| d.len() == k && round_trips(d, *nn))
        .collect();
    if candidates.len() == 2 {
        let even = |d: &str| (d.as_bytes()[d.len() - 1] - b'0').is_multiple_of(2);
        if let Some(c) = candidates.into_iter().find(|(d, _)| even(d)) {
            return c;
        }
    }
    (digits, n)
}

fn increment(d: &str, n: i32) -> (String, i32) {
    let mut b = d.as_bytes().to_vec();
    let mut i = b.len();
    loop {
        if i == 0 {
            b.insert(0, b'1');
            let s = String::from_utf8(b).unwrap_or_default();
            return (s.trim_end_matches('0').to_owned(), n + 1);
        }
        i -= 1;
        if b[i] == b'9' {
            b[i] = b'0';
        } else {
            b[i] += 1;
            break;
        }
    }
    let s = String::from_utf8(b).unwrap_or_default();
    (s.trim_end_matches('0').to_owned(), n)
}
