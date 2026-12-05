//! Number formatting shared by the pages and the agent briefs, after the old
//! page script's `decimalsFor`, `fmt`/`val` and `targetText`. Where they
//! differ, this is the reference: halves round away from zero, a zero never
//! has a minus sign, a non-finite value never prints digits, very large and
//! very small values print in scientific form, and a bar never rounds toward
//! the record.

use serde_json::Value;

/// A maximised metric whose name says `speedup`: shown as `1.607×`.
fn is_speedup(c: &Value) -> bool {
    c["direction"] == "maximise"
        && c["metric"]
            .as_str()
            .is_some_and(|m| m.to_ascii_lowercase().contains("speedup"))
}

/// 3 for a maximised "speedup" metric; else 4 if any baseline/record/to_beat/attempt value is not whole; else 0.
pub(crate) fn decimals(c: &Value) -> usize {
    if is_speedup(c) {
        return 3;
    }
    let mut vals = vec![
        &c["baseline"]["value"],
        &c["record"]["value"],
        &c["to_beat"],
    ];
    if let Some(a) = c["attempts"].as_array() {
        vals.extend(a.iter().map(|a| &a["value"]));
    }
    let fractional = vals.iter().any(|v| {
        v.as_f64()
            .is_some_and(|x| x.is_finite() && x.fract() != 0.0)
    });
    if fractional {
        4
    } else {
        0
    }
}

/// How a finite number is printed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Layout {
    /// Exactly this many decimals.
    Fixed(usize),
    /// This many decimals, then trailing zeros (and a bare point) dropped: 5 significant digits.
    Sig(usize),
    /// Rounded to a whole number, `,` between thousands.
    Whole,
    /// Scientific, 4 significant digits: `1.000e300`.
    Sci,
}

/// Below this (and above 0) or at and above `SCI_HIGH`, a value prints in scientific form.
const SCI_LOW: f64 = 1e-9;
const SCI_HIGH: f64 = 1e15;

/// The layout of finite `v` at `dec` decimals. A non-zero value never prints as zero.
fn layout(v: f64, dec: usize) -> Layout {
    let a = v.abs();
    if a == 0.0 {
        return Layout::Fixed(dec);
    }
    if !(SCI_LOW..SCI_HIGH).contains(&a) {
        return Layout::Sci;
    }
    if dec > 0 && a < 1000.0 && a >= 10f64.powi(-(dec as i32)) {
        return Layout::Fixed(dec);
    }
    if a >= 1000.0 || v.fract() == 0.0 {
        return Layout::Whole;
    }
    // 5 significant digits; SCI_LOW bounds this at 13 decimals.
    Layout::Sig((4 - a.log10().floor() as i64).clamp(0, 13) as usize)
}

/// `n` (whole, ≥ 0) as its decimal digits.
fn digits(n: f64) -> String {
    format!("{n:.0}")
}

/// Halves round away from zero (`f64::round`), here and in `Whole`; JS on this site must match
/// this, not the other way round.
fn fixed(v: f64, d: usize) -> String {
    let n = (v.abs() * 10f64.powi(d as i32)).round();
    let mut s = digits(n);
    if d > 0 {
        if s.len() <= d {
            s = "0".repeat(d + 1 - s.len()) + &s;
        }
        s.insert(s.len() - d, '.');
    }
    if v < 0.0 && n != 0.0 {
        s.insert(0, '-');
    }
    s
}

/// `v` rounded to a whole number, with `,` between thousands (`en-US`).
fn grouped(v: f64) -> String {
    let n = v.abs().round();
    let d = digits(n);
    let mut out = String::with_capacity(d.len() + d.len() / 3 + 1);
    if v < 0.0 && n != 0.0 {
        out.push('-');
    }
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn render(v: f64, l: Layout) -> String {
    match l {
        Layout::Fixed(d) => fixed(v, d),
        Layout::Sig(d) => {
            let s = fixed(v, d);
            if s.contains('.') {
                s.trim_end_matches('0').trim_end_matches('.').to_string()
            } else {
                s
            }
        }
        Layout::Whole => grouped(v),
        Layout::Sci => format!("{v:.3e}"),
    }
}

/// The number a rendering stands for (separators dropped).
fn parse(s: &str) -> Option<f64> {
    s.replace(',', "").parse().ok()
}

/// One step of the last printed digit of `s`, laid out as `l`.
fn unit(s: &str, l: Layout) -> f64 {
    match l {
        Layout::Fixed(d) | Layout::Sig(d) => 10f64.powi(-(d as i32)),
        Layout::Whole => 1.0,
        Layout::Sci => {
            let exp: i32 = s
                .split_once('e')
                .and_then(|(_, e)| e.parse().ok())
                .unwrap_or(0);
            10f64.powi(exp - 3)
        }
    }
}

/// A finite value as printed: `1.3418`, `41`, `3,383,000,000`, `1.000e300`.
fn fmt(v: f64, dec: usize) -> String {
    render(v, layout(v, dec))
}

/// "1.3418", "1.607×" (speedup), "41" (whole). "–" for None, NaN or an infinity.
pub(crate) fn value_text(c: &Value, v: Option<f64>) -> String {
    let Some(v) = v.filter(|v| v.is_finite()) else {
        return "–".into();
    };
    let t = fmt(v, decimals(c));
    if is_speedup(c) {
        t + "×"
    } else {
        t
    }
}

/// `t` as printed in `t`'s layout, rounded away from the record: up when `up`, else down.
/// The printed number is never between the record and `t`.
fn bar(t: f64, dec: usize, up: bool) -> String {
    let l = layout(t, dec);
    let s = render(t, l);
    let Some(p) = parse(&s) else {
        return s;
    };
    let wrong_side = if up { p < t } else { p > t };
    if !wrong_side {
        return s;
    }
    let step = unit(&s, l);
    let next = if up { p + step } else { p - step };
    if next.is_finite() {
        render(next, l)
    } else {
        s
    }
}

/// "≥ 1.3553" / "> …" / "≤ …" / "< …": to_beat rounded away from the record at `decimals`. None without to_beat.
pub(crate) fn target_text(c: &Value) -> Option<String> {
    let t = c["to_beat"].as_f64().filter(|t| t.is_finite())?;
    let maxi = c["direction"] == "maximise";
    let step = c["min_improvement_bips"].as_u64().unwrap_or(0) > 0;
    let op = match (maxi, step) {
        (true, true) => "≥",
        (true, false) => ">",
        (false, true) => "≤",
        (false, false) => "<",
    };
    let b = bar(t, decimals(c), maxi);
    let x = if is_speedup(c) { "×" } else { "" };
    Some(format!("{op} {b}{x}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A challenge whose `to_beat` is `t`; `whole` keeps every other value whole.
    fn ch(dir: &str, metric: &str, t: f64) -> Value {
        json!({"direction": dir, "metric": metric, "to_beat": t, "min_improvement_bips": 100,
               "baseline": {"value": 1.0}})
    }

    /// The number a bar text stands for.
    fn back(text: &str) -> f64 {
        let n = text
            .trim_start_matches(['≥', '≤', '>', '<', ' '])
            .trim_end_matches('×');
        parse(n).unwrap_or_else(|| panic!("{text}"))
    }

    #[test]
    fn a_bar_never_rounds_toward_the_record() {
        let mut vals = Vec::new();
        for base in [
            0.001, 1.0, 999.99995, 1000.0, 1e6, 1e15, 1e-9, 4950.99, 1234.4,
        ] {
            for f in [
                1.0 - 1e-7,
                1.0 - 1e-12,
                1.0,
                1.0 + 1e-12,
                1.0 + 1e-7,
                1.00005,
            ] {
                vals.push(base * f);
                vals.push(-base * f);
            }
        }
        vals.extend([0.0, 1e300, 1e-300, 1.01, 1.3418 * 1.01, 999.99996, 0.00015]);
        for t in vals {
            for dir in ["maximise", "minimise"] {
                for metric in ["fee_ratio", "speedup"] {
                    let c = ch(dir, metric, t);
                    let text = target_text(&c).unwrap();
                    let p = back(&text);
                    let ok = if dir == "maximise" { p >= t } else { p <= t };
                    assert!(ok, "{dir} {metric} {t:e}: {text}");
                    assert!(text.chars().count() <= 32, "{text}");
                    if t != 0.0 {
                        assert!(p != 0.0, "{dir} {t:e}: {text}");
                    }
                }
            }
        }
    }

    #[test]
    fn bars_above_a_thousand_round_away_from_the_record() {
        assert_eq!(
            target_text(&ch("minimise", "cycles", 4950.99)).as_deref(),
            Some("≤ 4,950")
        );
        assert_eq!(
            target_text(&ch("maximise", "cycles", 1234.4)).as_deref(),
            Some("≥ 1,235")
        );
        // Below a thousand, at the challenge's decimals; a value already on the bar stays.
        assert_eq!(
            target_text(&ch("maximise", "x", 1.3418 * 1.01)).as_deref(),
            Some("≥ 1.3553")
        );
        assert_eq!(
            target_text(&ch("minimise", "x", 0.12344)).as_deref(),
            Some("≤ 0.1234")
        );
        assert_eq!(
            target_text(&json!({"direction": "minimise", "to_beat": 40.0})).as_deref(),
            Some("< 40")
        );
    }

    #[test]
    fn values_print_as_the_rules_say() {
        let four = json!({"baseline": {"value": 1.5}});
        let whole = json!({"baseline": {"value": 2.0}});
        let speed = json!({"direction": "maximise", "metric": "speedup"});
        assert_eq!(decimals(&four), 4);
        assert_eq!(decimals(&whole), 0);
        assert_eq!(decimals(&speed), 3);
        let t = |c: &Value, v: f64| value_text(c, Some(v));
        assert_eq!(t(&four, 1.3418), "1.3418");
        assert_eq!(t(&speed, 1.6068960924312412), "1.607×");
        assert_eq!(t(&whole, 41.0), "41");
        // Zero has no sign.
        assert_eq!(t(&four, -0.0), "0.0000");
        assert_eq!(t(&whole, -0.0), "0");
        // Halves away from zero.
        assert_eq!(t(&whole, -1234.5), "-1,235");
        assert_eq!(t(&whole, 1234.5), "1,235");
        assert_eq!(t(&four, 0.00005), "0.00005"); // under one step of 4 decimals: never "0.0000"
        assert_eq!(t(&four, -1.00005), "-1.0001");
        // Fractional at 0 decimals: 5 significant digits.
        assert_eq!(t(&whole, 1.5), "1.5");
        assert_eq!(t(&whole, 2.36363636), "2.3636");
        assert_eq!(t(&whole, 1234.56), "1,235");
        assert_eq!(t(&whole, 3_383_000_000.0), "3,383,000,000");
        // Bounded at both ends.
        assert_eq!(t(&whole, 1e300), "1.000e300");
        assert_eq!(t(&whole, 1e-300), "1.000e-300");
        assert_eq!(t(&four, -2.5e-12), "-2.500e-12");
        assert_eq!(t(&whole, 1e15), "1.000e15");
        assert_eq!(t(&whole, 999_999_999_999_999.0), "999,999,999,999,999");
        // Never digits for a value that is not a finite number.
        for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(value_text(&four, Some(v)), "–");
            assert_eq!(target_text(&ch("maximise", "x", v)), None);
        }
        assert_eq!(value_text(&four, None), "–");
        assert_eq!(target_text(&json!({"direction": "maximise"})), None);
        assert_eq!(target_text(&json!({"to_beat": "1.5"})), None);
    }
}
