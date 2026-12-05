//! Number formatting shared by the pages and the agent briefs: a port of the
//! old page script's `decimalsFor`, `fmt`/`val` and `targetText`, so the
//! numbers read the same as they did there.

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

/// A whole number with `,` between thousands (`en-US`).
fn grouped(v: f64) -> String {
    let digits = format!("{:.0}", v.abs());
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if v < 0.0 && digits != "0" {
        out.push('-');
    }
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(d);
    }
    out
}

/// A finite value at `dec` decimals (below 1000), else whole with separators, else to 5
/// significant digits with trailing zeros dropped.
fn fmt(v: f64, dec: usize) -> String {
    let a = v.abs();
    if dec > 0 && a < 1000.0 {
        return format!("{v:.dec$}");
    }
    if v.fract() == 0.0 || a >= 1000.0 {
        return grouped(v.round());
    }
    let magnitude = a.log10().floor() as i64;
    let d = (4 - magnitude).clamp(0, 20) as usize;
    let s = format!("{v:.d$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// "1.3418", "1.607×" (speedup), "41" (whole). "–" for None.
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

/// "≥ 1.3553" / "> …" / "≤ …" / "< …": to_beat rounded away from the record at `decimals`. None without to_beat.
pub(crate) fn target_text(c: &Value) -> Option<String> {
    let mut t = c["to_beat"].as_f64().filter(|t| t.is_finite())?;
    let maxi = c["direction"] == "maximise";
    let dec = decimals(c);
    if dec > 0 {
        let k = 10f64.powi(dec as i32);
        t = if maxi {
            (t * k - 1e-9).ceil() / k
        } else {
            (t * k + 1e-9).floor() / k
        };
    }
    let step = c["min_improvement_bips"].as_u64().unwrap_or(0) > 0;
    let op = match (maxi, step) {
        (true, true) => "≥",
        (true, false) => ">",
        (false, true) => "≤",
        (false, false) => "<",
    };
    Some(format!("{op} {}", value_text(c, Some(t))))
}
