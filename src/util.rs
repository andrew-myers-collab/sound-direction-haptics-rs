//! Small numeric helpers that match the Python behavior of the original.

use std::cmp::Ordering;

/// Sum floats like Python 3.12+ `sum()` (Neumaier compensated sum).
pub fn py_sum<I: IntoIterator<Item = f64>>(items: I) -> f64 {
    let mut iter = items.into_iter();
    let mut total = match iter.next() {
        Some(v) => v,
        None => return 0.0,
    };
    let mut comp = 0.0_f64;
    for x in iter {
        let t = total + x;
        if total.abs() >= x.abs() {
            comp += (total - t) + x;
        } else {
            comp += (x - t) + total;
        }
        total = t;
    }
    if comp != 0.0 && comp.is_finite() {
        total += comp;
    }
    total
}

/// Median of a list. None for an empty list.
pub fn median(vals: &[f64]) -> Option<f64> {
    let mut s = vals.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    let n = s.len();
    if n == 0 {
        return None;
    }
    if n % 2 == 1 {
        Some(s[n / 2])
    } else {
        Some(0.5 * (s[n / 2 - 1] + s[n / 2]))
    }
}

/// Round to `digits` decimals like Python `round(x, digits)`.
pub fn round_to(x: f64, digits: usize) -> f64 {
    if !x.is_finite() {
        return x;
    }
    format!("{:.*}", digits, x).parse::<f64>().unwrap_or(x)
}

/// Shortest text of a float like Python `repr(float)`.
pub fn py_repr(x: f64) -> String {
    if x.is_nan() {
        return "NaN".to_string();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".to_string() } else { "-Infinity".to_string() };
    }
    let s = format!("{:?}", x);
    match s.find('e') {
        None => s,
        Some(pos) => {
            let mant = &s[..pos];
            let exp = &s[pos + 1..];
            let (sign, digits) = match exp.strip_prefix('-') {
                Some(d) => ("-", d),
                None => ("+", exp),
            };
            let digits = if digits.len() < 2 { format!("0{}", digits) } else { digits.to_string() };
            format!("{}e{}{}", mant, sign, digits)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn py_sum_is_compensated() {
        // A plain loop gives 0.0 here; Python sum() gives 1.0.
        assert_eq!(py_sum(vec![1e16, 1.0, -1e16]), 1.0);
        assert_eq!(py_sum(Vec::<f64>::new()), 0.0);
        assert_eq!(py_sum(vec![0.1, 0.2, 0.3]), 0.6);
    }

    #[test]
    fn median_odd_even_empty() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(&[1.0, 2.0, 3.0, 4.0]), Some(2.5));
        assert_eq!(median(&[]), None);
    }

    #[test]
    fn round_and_repr_like_python() {
        assert_eq!(py_repr(round_to(0.97599, 3)), "0.976");
        assert_eq!(py_repr(round_to(30.0, 2)), "30.0");
        assert_eq!(py_repr(round_to(-0.001, 2)), "-0.0");
        assert_eq!(py_repr(round_to(2.675, 2)), "2.67");
        assert_eq!(py_repr(1e-7), "1e-07");
        assert_eq!(py_repr(1.5e16), "1.5e+16");
        assert_eq!(py_repr(0.15), "0.15");
    }
}
