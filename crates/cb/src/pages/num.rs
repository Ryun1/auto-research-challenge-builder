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

/// `v` rounded to a whole number, with `,` between thousands (`en-US`) from five digits.
fn grouped(v: f64) -> String {
    let n = v.abs().round();
    let mut out = String::new();
    if v < 0.0 && n != 0.0 {
        out.push('-');
    }
    out.push_str(&group_digits(&digits(n)));
    out
}

/// A run of digits with `,` between thousands when it has five or more (`12,345`, `1234`).
/// The one grouping style on the site: the same in page text, SVG labels and the briefs.
fn group_digits(d: &str) -> String {
    if d.len() < 5 {
        return d.to_string();
    }
    let mut out = String::with_capacity(d.len() + d.len() / 3);
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A byte count as `262,144 bytes (256 KiB)`; the KiB or MiB part only for an exact multiple.
pub(crate) fn bytes_text(n: u64) -> String {
    let unit = if n >= 1 << 20 && n.is_multiple_of(1 << 20) {
        format!(" ({} MiB)", n >> 20)
    } else if n >= 1 << 10 && n.is_multiple_of(1 << 10) {
        format!(" ({} KiB)", n >> 10)
    } else {
        String::new()
    };
    format!("{} bytes{unit}", group_digits(&n.to_string()))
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
/// None when no printed number lies on the right side (the next one past `t` overflows,
/// near ±`f64::MAX`): a bar printed on the wrong side is never shown.
fn bar(t: f64, dec: usize, up: bool) -> Option<String> {
    let l = layout(t, dec);
    let s = render(t, l);
    let Some(p) = parse(&s) else {
        return Some(s);
    };
    let wrong_side = if up { p < t } else { p > t };
    if !wrong_side {
        return Some(s);
    }
    let step = unit(&s, l);
    let next = if up { p + step } else { p - step };
    let s = render(next, l);
    let right_side = parse(&s).is_some_and(|q| if up { q >= t } else { q <= t });
    (next.is_finite() && right_side).then_some(s)
}

/// `value_text` of `v`, with more decimals when the usual ones would print it on the other
/// side of the challenge's bar than it is (`1.009996` beside `≥ 1.0100` reads `1.009996`, not
/// `1.0100`), as `ratio_text` does for ratios.
pub(crate) fn value_by_bar(c: &Value, v: Option<f64>) -> String {
    let s = value_text(c, v);
    let (Some(v), Some(bar)) = (v.filter(|v| v.is_finite()), challenge_bar(c)) else {
        return s;
    };
    let maxi = c["direction"] == "maximise";
    let side = clears(maxi, v, bar);
    let x = if is_speedup(c) { "×" } else { "" };
    let printed = |t: &str| parse(t.trim_end_matches('×'));
    if printed(&s).is_none_or(|p| clears(maxi, p, bar) == side) {
        return s;
    }
    for d in decimals(c).max(1) + 1..=17 {
        let t = fixed(v, d);
        if printed(&t).is_some_and(|p| clears(maxi, p, bar) == side) {
            return t + x;
        }
    }
    // Seventeen decimals are not enough (a value a ulp from a small bar): the shortest form
    // that reads back as `v` itself.
    format!("{v:e}") + x
}

/// The step `bips` as a fraction (bips / 10 000), uncapped, as `pipeline::record` takes it:
/// a step over 10 000 bips (100%) gives the bar the pipeline would decide by, even one past
/// zero.
pub(crate) fn step_frac(bips: u64) -> f64 {
    bips as f64 / 10_000.0
}

/// The bar a value must clear against `record` with step `bips`: `(threshold, strict)`, from
/// `pipeline::unpaired_bar`, the rule `pipeline::record` decides by. The one derivation of a
/// bar on the site: `to_beat` and `to_beat_strict` in the challenge JSON, and every sentence
/// that names what a decision had to beat or reach (a paired ratio is this against 1). None
/// when the numbers overflow.
pub(crate) fn bar_for(maximise: bool, record: f64, bips: u64) -> Option<(f64, bool)> {
    crate::pipeline::unpaired_bar(record, step_frac(bips), maximise)
}

/// The step in percent: `1%`, `2.5%`; None when it is 0.
pub(crate) fn step_pct(bips: u64) -> Option<String> {
    if bips == 0 {
        return None;
    }
    let pct = format!("{:.2}", bips as f64 / 100.0);
    Some(format!(
        "{}%",
        pct.trim_end_matches('0').trim_end_matches('.')
    ))
}

/// `Minimum step`: `1% past the record`, or `… past the baseline` while the baseline is the
/// standing value; `any improvement` with no step, or when the bar is strict (the record
/// itself decides: a record at or below zero, where the step term falls on the near side).
pub(crate) fn min_step(c: &Value) -> String {
    if challenge_bar(c).is_some_and(|b| b.1) {
        return "any improvement".into();
    }
    let past = if record_is_baseline(c) {
        "the baseline"
    } else {
        "the record"
    };
    match step_pct(c["min_improvement_bips"].as_u64().unwrap_or(0)) {
        Some(pct) => format!("{pct} past {past}"),
        None => "any improvement".into(),
    }
}

/// Said while the baseline is the standing value (page and hub): `No record yet: the first
/// record needs ≥ 1.0100, 1% past the baseline.`, with no step part when there is none and no
/// bar part when there is no bar.
pub(crate) fn no_record_note(c: &Value) -> String {
    let Some(bar) = target_text(c) else {
        return "No record yet.".into();
    };
    let step = challenge_bar(c)
        .filter(|b| !b.1)
        .and(step_pct(c["min_improvement_bips"].as_u64().unwrap_or(0)));
    match step {
        Some(pct) => format!(
            "No record yet: the first record needs {}, {pct} past the baseline.",
            minus(&bar)
        ),
        None => format!("No record yet: the first record needs {}.", minus(&bar)),
    }
}

/// What a paired promotion's runs had to measure against the record, with step `bips`: `at
/// least 1.0100×`, `more than 1×` (no step), `at most 0.9900×`, `less than 1×`.
pub(crate) fn ratio_needed(maximise: bool, bips: u64) -> String {
    let (t, strict) = bar_for(maximise, 1.0, bips).unwrap_or((1.0, true));
    let t = if t == 1.0 {
        "1".to_string()
    } else {
        minus(&format!("{t:.4}"))
    };
    match (maximise, strict) {
        (true, false) => format!("at least {t}×"),
        (true, true) => format!("more than {t}×"),
        (false, false) => format!("at most {t}×"),
        (false, true) => format!("less than {t}×"),
    }
}

/// Whether the challenge's promotions are decided against the record on the same samples
/// (`cb score --against-record`, the Promote workflow's mode for every promotion): its newest
/// decision on main (`promoted` or `valid_not_promoted`) carries a paired ratio on every run.
/// The page knows only from the entries: before the first decision on main, false.
pub(crate) fn paired_promotions(c: &Value) -> bool {
    let attempts = c["attempts"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    attempts
        .iter()
        .find(|e| {
            e["stage"] == "promotion"
                && matches!(
                    e["status"].as_str(),
                    Some("promoted" | "valid_not_promoted")
                )
        })
        .and_then(|e| e["runs"].as_array())
        .is_some_and(|runs| {
            !runs.is_empty() && runs.iter().all(|r| r["paired_ratio"].as_f64().is_some())
        })
}

/// Said under the bar (page, hub and brief) when promotions are paired and there is a bar:
/// the bar is what a claim must reach at the pull request; on main the runs are compared with
/// the record on the same samples.
pub(crate) fn paired_bar_note(c: &Value) -> Option<String> {
    if c["state"] == "closed" || challenge_bar(c).is_none() || !paired_promotions(c) {
        return None;
    }
    let bips = c["min_improvement_bips"].as_u64().unwrap_or(0);
    Some(format!(
        "At the pull request a claim must reach this; on main both runs must measure {} the \
         record on the same samples.",
        ratio_needed(c["direction"] == "maximise", bips)
    ))
}

/// Whether `x` clears the bar `(t, strict)` in the challenge's direction.
pub(crate) fn clears(maximise: bool, x: f64, (t, strict): (f64, bool)) -> bool {
    match (maximise, strict) {
        (true, false) => x >= t,
        (true, true) => x > t,
        (false, false) => x <= t,
        (false, true) => x < t,
    }
}

/// The challenge's own bar: `to_beat` with `to_beat_strict` (the producer's `bar_for`). An
/// entry without `to_beat_strict` is strict only when it has no step.
pub(crate) fn challenge_bar(c: &Value) -> Option<(f64, bool)> {
    let t = c["to_beat"].as_f64().filter(|t| t.is_finite())?;
    let strict = c["to_beat_strict"]
        .as_bool()
        .unwrap_or_else(|| step_frac(c["min_improvement_bips"].as_u64().unwrap_or(0)) == 0.0);
    Some((t, strict))
}

/// "≥ 1.3553" / "> …" / "≤ …" / "< …": the challenge's bar (`challenge_bar`) rounded away from
/// the record at `decimals`. None without one.
pub(crate) fn target_text(c: &Value) -> Option<String> {
    bar_text(c, challenge_bar(c)?)
}

/// `target_text` for the bar `(t, strict)`; strict reads `>`/`<`. None when `t` is not finite.
pub(crate) fn bar_text(c: &Value, (t, strict): (f64, bool)) -> Option<String> {
    let t = Some(t).filter(|t| t.is_finite())?;
    let maxi = c["direction"] == "maximise";
    let op = match (maxi, strict) {
        (true, false) => "≥",
        (true, true) => ">",
        (false, false) => "≤",
        (false, true) => "<",
    };
    let b = bar(t, decimals(c), maxi)?;
    let x = if is_speedup(c) { "×" } else { "" };
    Some(format!("{op} {b}{x}"))
}

/// "+34.18%" / "−2.00%" / "±0.00%" (better-signed: positive means better in the challenge's direction).
pub(crate) fn gain_text(c: &Value, v: f64, base: f64) -> String {
    change_text(v, base, c["direction"] == "maximise")
}

/// The change from `base` to `v` in percent of `|base|`, signed so that `+` is better: up when
/// `higher_better`, else down. Two decimals, U+2212 for minus, `±0.00%` when it rounds to zero;
/// `–` when either value is not finite or `base` is 0.
pub(crate) fn change_text(v: f64, base: f64, higher_better: bool) -> String {
    if !v.is_finite() || !base.is_finite() || base == 0.0 {
        return "–".into();
    }
    let diff = if higher_better { v - base } else { base - v };
    let p = diff / base.abs() * 100.0;
    if !p.is_finite() {
        return "–".into();
    }
    let digits = if p.abs() < 1e6 {
        fixed(p.abs(), 2)
    } else {
        format!("{:.2e}", p.abs())
    };
    let sign = if digits.bytes().all(|b| matches!(b, b'0' | b'.')) {
        "±"
    } else if p > 0.0 {
        "+"
    } else {
        "−"
    };
    format!("{sign}{digits}%")
}

/// A measured value (`runs[].metrics`): whole numbers as they are (`1852`), fractions at up to
/// 4 decimals (5 significant digits below 1) with trailing zeros dropped, U+2212 for minus,
/// whole from 1e6, `,` between thousands from five digits (`3,383,000,000`, `615,000`),
/// scientific below 1e-9 and from 1e15; `–` when not finite.
pub(crate) fn measure_text(v: f64) -> String {
    if !v.is_finite() {
        return "–".into();
    }
    let a = v.abs();
    if a != 0.0 && !(SCI_LOW..SCI_HIGH).contains(&a) {
        return minus(&format!("{v:.3e}"));
    }
    if a >= 1e6 {
        return minus(&grouped(v));
    }
    // At least 4 decimals; below 1, enough for 5 significant digits.
    let d = if a > 0.0 && a < 1.0 {
        (4 - a.log10().floor() as i64).clamp(4, 13) as usize
    } else {
        4
    };
    let s = render(v, Layout::Sig(d));
    // The whole part grouped as `grouped` does (`12,345.5`).
    let (sign, rest) = s.split_at(usize::from(s.starts_with('-')));
    let (whole, frac) = rest.split_at(rest.find('.').unwrap_or(rest.len()));
    minus(&format!("{sign}{}{frac}", group_digits(whole)))
}

/// `measure_text` for a page, as text: grouped with `,` like every other number on it.
pub(crate) fn measure_html(v: f64) -> super::html::Html {
    super::html::text(&measure_text(v))
}

/// A printed number with U+2212 for each ASCII minus, as the pages print negatives
/// (`-12.5000` → `−12.5000`, `1.000e-12` → `1.000e−12`).
pub(crate) fn minus(s: &str) -> String {
    s.replace('-', "\u{2212}")
}

/// Seconds since 1970-01-01T00:00:00Z of an ISO time [`utc`] understands (in UTC, years
/// 0000–9999), or None.
pub(crate) fn epoch(s: &str) -> Option<i64> {
    utc_parts(s)?;
    epoch_seconds(s)
}

/// The UTC (year, month, day) of `t` seconds since 1970-01-01.
pub(crate) fn ymd(t: i64) -> (i64, i64, i64) {
    civil_from_days(t.div_euclid(86_400))
}

/// How an attempt's (stage, status) reads everywhere on the site: (glyph, word, class), the
/// class naming its colour (`out-<class>`). Lenient on purpose: a status at a stage where the
/// pipeline does not write it still gets that status's word (`rejected` reads `Rejected on
/// main` at `promotion` and `Failed checks` at any other stage), and an unknown status reads
/// `?` `Unrecognised`.
pub(crate) fn outcome(stage: &str, status: &str) -> (&'static str, &'static str, &'static str) {
    match (stage, status) {
        (_, "baseline") => ("◆", "Baseline", "base"),
        (_, "promoted") => ("▲", "Record", "good"),
        (_, "valid_claim_better") => ("◌", "Claims a record", "wait"),
        (_, "valid_not_promoted") => ("●", "Valid, not a record", "plain"),
        ("promotion", "rejected") => ("✕", "Rejected on main", "bad"),
        (_, "rejected") => ("✕", "Failed checks", "bad"),
        (_, "infra_failed") => ("!", "Run failed", "warn"),
        _ => ("?", "Unrecognised", "plain"),
    }
}

/// What an attempt that was promoted reads once a later promotion has taken the record.
pub(crate) const FORMER_RECORD: (&str, &str, &str) = ("△", "Former record", "good");

/// Whether `attempts[i]` of `c` is the current record: a decision on main that promoted it,
/// with no promotion on main after it (attempts are newest first), and a record that is not
/// the baseline. Every page that badges an attempt asks this, so a beaten record reads
/// `Former record` everywhere.
pub(crate) fn holds_record(c: &Value, i: usize) -> bool {
    let promoted = |e: &Value| e["stage"] == "promotion" && e["status"] == "promoted";
    let attempts = c["attempts"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let Some(e) = attempts.get(i) else {
        return false;
    };
    promoted(e)
        && !record_is_baseline(c)
        && c["record"]["at"].as_str().is_some_and(|t| !t.is_empty())
        && c["record"]["at"] == e["at"]
        && !attempts[..i].iter().any(promoted)
}

/// `outcome` of `attempts[i]` of `c`, except that a promotion no longer holding the record
/// reads `FORMER_RECORD`.
pub(crate) fn attempt_outcome(c: &Value, i: usize) -> (&'static str, &'static str, &'static str) {
    let e = &c["attempts"][i];
    let (stage, status) = (
        e["stage"].as_str().unwrap_or(""),
        e["status"].as_str().unwrap_or(""),
    );
    if (stage, status) == ("promotion", "promoted") && !holds_record(c, i) {
        FORMER_RECORD
    } else {
        outcome(stage, status)
    }
}

/// Whether the challenge's standing value is its baseline, not a record someone holds:
/// `record.status` is `"baseline"`, or there is no record but there is a baseline. Pages show
/// such a value as `Baseline`, never with a holder.
pub(crate) fn record_is_baseline(c: &Value) -> bool {
    let rec = &c["record"];
    rec["status"] == "baseline" || (!rec.is_object() && c["baseline"].is_object())
}

/// Days from 1970-01-01 to the proleptic Gregorian date `y-m-d` (H. Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date `days` after 1970-01-01, as (year, month, day).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Seconds since 1970-01-01T00:00:00Z of `YYYY-MM-DDTHH:MM:SS[.fraction](Z|+HH:MM|-HH:MM)`
/// (the fraction is dropped), or None for anything else, including an impossible date.
fn epoch_seconds(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    // Every byte is checked before any slice, so a slice never splits a character.
    let num = |from: usize, len: usize| -> Option<i64> {
        let d = b.get(from..from + len)?;
        d.iter()
            .all(u8::is_ascii_digit)
            .then(|| d.iter().fold(0, |n, c| n * 10 + i64::from(c - b'0')))
    };
    let at = |i: usize, c: u8| b.get(i) == Some(&c);
    if !(at(4, b'-') && at(7, b'-') && at(10, b'T') && at(13, b':') && at(16, b':')) {
        return None;
    }
    let (y, mo, d) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    let (h, mi, se) = (num(11, 2)?, num(14, 2)?, num(17, 2)?);
    if !(1..=12).contains(&mo) || d < 1 || d > days_in_month(y, mo) || h > 23 || mi > 59 || se > 59
    {
        return None;
    }
    let mut i = 19;
    if at(i, b'.') {
        i += 1;
        let start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == start || i - start > 9 {
            return None;
        }
    }
    let offset = match b.get(i) {
        Some(b'Z') if b.len() == i + 1 => 0,
        Some(&sign @ (b'+' | b'-')) if b.len() == i + 6 && at(i + 3, b':') => {
            let (oh, om) = (num(i + 1, 2)?, num(i + 4, 2)?);
            if oh > 23 || om > 59 {
                return None;
            }
            let o = oh * 3600 + om * 60;
            if sign == b'-' {
                -o
            } else {
                o
            }
        }
        _ => return None,
    };
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + se - offset)
}

/// (year, month, day, hour, minute, second) in UTC of `s` as [`epoch_seconds`] reads it,
/// when the year is 0000–9999 in UTC.
fn utc_parts(s: &str) -> Option<[i64; 6]> {
    let t = epoch_seconds(s)?;
    let (days, secs) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    let (y, m, d) = civil_from_days(days);
    (0..=9999)
        .contains(&y)
        .then_some([y, m, d, secs / 3600, secs % 3600 / 60, secs % 60])
}

/// `s` as `YYYY-MM-DDTHH:MM:SSZ` in UTC (for `<time datetime>`), or None when it is not an
/// ISO time [`utc`] understands.
pub(crate) fn utc_iso(s: &str) -> Option<String> {
    let [y, m, d, h, mi, se] = utc_parts(s)?;
    Some(format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{se:02}Z"))
}

/// `2026-12-04T13:00:00Z` → `2026-12-04 13:00 UTC` (seconds dropped; an offset converted to
/// UTC). Anything else is returned unchanged, for the caller to escape as text.
pub(crate) fn utc(s: &str) -> String {
    match utc_parts(s) {
        Some([y, m, d, h, mi, _]) => format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02} UTC"),
        None => s.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Review B Important 2: the bar is the pipeline's rule. `x` is what the pipeline's
    /// unpaired `clears` would decide, written out here as in `pipeline::record`.
    #[test]
    fn the_bar_is_the_pipelines_rule() {
        let pipeline = |maxi: bool, rec: f64, m: f64, x: f64| {
            if maxi {
                x > rec && x >= rec * (1.0 + m)
            } else {
                x < rec && x <= rec * (1.0 - m)
            }
        };
        for maxi in [true, false] {
            for rec in [-2.0, -0.5, 0.0, 1e-12, 0.5, 1.0, 2.0, 1234.5] {
                for bips in [0, 1, 100, 2500, 10_000, 10_001, 30_000] {
                    let bar = bar_for(maxi, rec, bips).unwrap();
                    for k in -400..=400 {
                        let x = rec + k as f64 * 0.01 * rec.abs().max(0.01);
                        assert_eq!(
                            clears(maxi, x, bar),
                            pipeline(maxi, rec, bips as f64 / 10_000.0, x),
                            "maxi {maxi} rec {rec} bips {bips} x {x}"
                        );
                    }
                }
            }
        }
        // The cases the review named.
        let text = |dir: &str, rec: f64, bips: u64| {
            let bar = bar_for(dir == "maximise", rec, bips).unwrap();
            let c = json!({"direction": dir, "metric": "m", "min_improvement_bips": bips,
                "record": {"value": rec}, "to_beat": bar.0, "to_beat_strict": bar.1,
                "attempts": [{"value": 0.5}]});
            minus(&target_text(&c).unwrap())
        };
        assert_eq!(text("maximise", -2.0, 100), "> −2.0000");
        assert_eq!(text("maximise", 0.0, 100), "> 0.0000");
        assert_eq!(text("maximise", 2.0, 100), "≥ 2.0200");
        assert_eq!(text("minimise", 2.0, 100), "≤ 1.9800");
        assert_eq!(text("minimise", -2.0, 100), "< −2.0000");
        assert_eq!(text("minimise", 0.0, 100), "< 0.0000");
        assert_eq!(text("maximise", 2.0, 0), "> 2.0000");
        assert_eq!(text("minimise", 2.0, 0), "< 2.0000");
        // A step over 100% is still the pipeline's step: the bar is what it would decide by.
        assert_eq!(text("maximise", 1.0, 10_001), "≥ 2.0001");
        assert_eq!(text("minimise", 2.0, 10_001), "≤ −0.0002");
        assert_eq!(step_frac(10_000), 1.0);
        assert_eq!(step_frac(10_001), 1.0001);
        // Overflow: no bar.
        assert_eq!(bar_for(true, f64::MAX, 100), None);
        assert_eq!(bar_for(false, f64::NAN, 100), None);
        // A paired ratio's bar is the same rule with the record at 1.
        assert_eq!(ratio_needed(true, 100), "at least 1.0100×");
        assert_eq!(ratio_needed(false, 100), "at most 0.9900×");
        assert_eq!(ratio_needed(true, 0), "more than 1×");
        assert_eq!(ratio_needed(true, 10_001), "at least 2.0001×");
        assert_eq!(ratio_needed(false, 10_001), "at most −0.0001×");
        // "Minimum step" says what the bar says (Review S29 D7).
        let step = |rec: f64| {
            let bar = bar_for(true, rec, 100).unwrap();
            min_step(
                &json!({"direction": "maximise", "min_improvement_bips": 100,
                "record": {"value": rec, "status": "promoted"}, "to_beat": bar.0, "to_beat_strict": bar.1}),
            )
        };
        assert_eq!(step(2.0), "1% past the record");
        assert_eq!(step(-2.0), "any improvement");
        assert_eq!(step(0.0), "any improvement");
    }

    /// Review B Minor 2: a value is never printed on the other side of the bar than it is.
    /// Near ±`f64::MAX` a bar is on the right side of `t` or not printed at all.
    #[test]
    fn a_bar_near_the_largest_float_is_right_or_absent() {
        for t in [f64::MAX, -f64::MAX, f64::MAX / 1.0001, -f64::MAX / 1.0001] {
            for up in [true, false] {
                if let Some(s) = bar(t, 4, up) {
                    let p = parse(&s).unwrap();
                    assert!(if up { p >= t } else { p <= t }, "{t} {up} {s}");
                }
            }
        }
    }

    #[test]
    fn a_value_is_never_printed_across_the_bar() {
        let c = json!({"direction": "maximise", "metric": "m", "min_improvement_bips": 100,
            "record": {"value": 1.0}, "to_beat": 1.01, "to_beat_strict": false,
            "attempts": [{"value": 1.009996}]});
        assert_eq!(target_text(&c).unwrap(), "≥ 1.0100");
        assert_eq!(value_text(&c, Some(1.009996)), "1.0100");
        assert_eq!(value_by_bar(&c, Some(1.009996)), "1.009996");
        assert_eq!(value_by_bar(&c, Some(1.01)), "1.0100");
        assert_eq!(value_by_bar(&c, Some(1.2)), "1.2000");
        let c = json!({"direction": "minimise", "metric": "m", "min_improvement_bips": 0,
            "record": {"value": 5.0}, "to_beat": 5.0, "to_beat_strict": true,
            "attempts": [{"value": 4.99996}]});
        // 4.99996 clears `< 5.0000`; at four decimals it would read 5.0000.
        assert_eq!(value_by_bar(&c, Some(4.99996)), "4.99996");
        assert_eq!(value_by_bar(&c, Some(5.0)), "5.0000");
        assert_eq!(value_by_bar(&c, None), "–");
        // A ulp under a bar of 0.001: no fixed form up to 17 decimals reads under it.
        let c = json!({"direction": "maximise", "metric": "m", "min_improvement_bips": 0,
            "record": {"value": 0.0009}, "to_beat": 0.001, "to_beat_strict": false,
            "attempts": [{"value": 0.001}]});
        let v = f64::from_bits(0.001f64.to_bits() - 1);
        let s = value_by_bar(&c, Some(v));
        assert_eq!(s.parse::<f64>(), Ok(v), "{s}");
        assert_eq!(s, format!("{v:e}"));
    }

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
            Some("≤ 4950")
        );
        assert_eq!(
            target_text(&ch("maximise", "cycles", 1234.4)).as_deref(),
            Some("≥ 1235")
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
        // Grouped from five digits: four stay whole.
        assert_eq!(t(&whole, -1234.5), "-1235");
        assert_eq!(t(&whole, 1234.5), "1235");
        assert_eq!(t(&whole, 12345.4), "12,345");
        assert_eq!(t(&four, 0.00005), "0.00005"); // under one step of 4 decimals: never "0.0000"
        assert_eq!(t(&four, -1.00005), "-1.0001");
        // Fractional at 0 decimals: 5 significant digits.
        assert_eq!(t(&whole, 1.5), "1.5");
        assert_eq!(t(&whole, 2.36363636), "2.3636");
        assert_eq!(t(&whole, 1234.56), "1235");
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

    #[test]
    fn outcomes_read_the_same_everywhere() {
        assert_eq!(outcome("baseline", "baseline"), ("◆", "Baseline", "base"));
        assert_eq!(outcome("promotion", "promoted"), ("▲", "Record", "good"));
        assert_eq!(
            outcome("pr", "valid_claim_better"),
            ("◌", "Claims a record", "wait")
        );
        for stage in ["pr", "promotion"] {
            assert_eq!(
                outcome(stage, "valid_not_promoted"),
                ("●", "Valid, not a record", "plain")
            );
            assert_eq!(outcome(stage, "infra_failed"), ("!", "Run failed", "warn"));
        }
        assert_eq!(outcome("pr", "rejected"), ("✕", "Failed checks", "bad"));
        assert_eq!(
            outcome("promotion", "rejected"),
            ("✕", "Rejected on main", "bad")
        );
        assert_eq!(outcome("", ""), ("?", "Unrecognised", "plain"));
        assert_eq!(outcome("pr", "<b>x</b>"), ("?", "Unrecognised", "plain"));
    }

    #[test]
    fn number_formatting_matches_the_old_page() {
        let speed = json!({"direction": "maximise", "metric": "speedup", "to_beat": 1.6229650533555537,
                           "min_improvement_bips": 100, "record": {"value": 1.6068960924312412}});
        assert_eq!(decimals(&speed), 3);
        assert_eq!(value_text(&speed, Some(1.6068960924312412)), "1.607×");
        assert_eq!(target_text(&speed).as_deref(), Some("≥ 1.623×"));
        let mini = json!({"direction": "minimise", "metric": "length", "to_beat": 40.0, "min_improvement_bips": 0,
                          "baseline": {"value": 41.0}});
        assert_eq!(target_text(&mini).as_deref(), Some("< 40"));
        assert_eq!(gain_text(&mini, 40.0, 41.0), "+2.44%");
        assert_eq!(value_text(&mini, None), "–");
    }

    #[test]
    fn changes_and_measures_print_as_the_rules_say() {
        let maxi = json!({"direction": "maximise"});
        assert_eq!(gain_text(&maxi, 1.3418, 1.0), "+34.18%");
        assert_eq!(gain_text(&maxi, 0.98, 1.0), "−2.00%");
        assert_eq!(gain_text(&maxi, 1.0, 1.0), "±0.00%");
        assert_eq!(gain_text(&maxi, 1.00001, 1.0), "±0.00%");
        assert_eq!(gain_text(&maxi, -1.0, -2.0), "+50.00%");
        assert_eq!(gain_text(&maxi, 1.0, 0.0), "–");
        assert_eq!(gain_text(&maxi, f64::NAN, 1.0), "–");
        assert_eq!(gain_text(&maxi, f64::MAX, -f64::MAX), "–");
        assert_eq!(gain_text(&maxi, 1e300, 1.0), "+1.00e302%");
        assert_eq!(change_text(1672.0, 1852.0, false), "+9.72%");
        assert_eq!(change_text(1672.0, 1852.0, true), "−9.72%");
        for (v, t) in [
            (1852.0, "1852"),
            (1.3418, "1.3418"),
            (1.20005, "1.2001"),
            (0.5, "0.5"),
            (0.000123456, "0.00012346"),
            (9_999.5, "9999.5"),
            (12_345.25, "12,345.25"),
            (999_999.0, "999,999"),
            (3_383_000_000.0, "3,383,000,000"),
            (-2_500_000.4, "\u{2212}2,500,000"),
            (-12_345.5, "\u{2212}12,345.5"),
            (-0.25, "\u{2212}0.25"),
            (0.0, "0"),
            (-0.0, "0"),
            (1e15, "1.000e15"),
            (1e-12, "1.000e\u{2212}12"),
            (f64::NAN, "–"),
            (f64::INFINITY, "–"),
        ] {
            assert_eq!(measure_text(v), t, "{v}");
        }
        // On a page: the same text, one grouping style everywhere.
        assert_eq!(measure_html(3_383_000_000.0).as_str(), "3,383,000,000");
        assert_eq!(bytes_text(262_144), "262,144 bytes (256 KiB)");
        assert_eq!(bytes_text(1 << 20), "1,048,576 bytes (1 MiB)");
        assert_eq!(bytes_text(64), "64 bytes");
        assert_eq!(bytes_text(1000), "1000 bytes");
        assert_eq!(measure_html(1852.0).as_str(), "1852");
        assert_eq!(measure_html(f64::NAN).as_str(), "–");
    }

    #[test]
    fn epochs_and_dates() {
        assert_eq!(epoch("1970-01-02T00:00:00Z"), Some(86_400));
        assert_eq!(
            epoch("2026-12-04T14:00:00+01:00"),
            epoch("2026-12-04T13:00:00Z")
        );
        assert_eq!(epoch("garbage"), None);
        assert_eq!(epoch("0000-01-01T00:00:00+01:00"), None);
        assert_eq!(ymd(epoch("2026-12-05T00:00:00Z").unwrap()), (2026, 12, 5));
        assert_eq!(ymd(-1), (1969, 12, 31));
    }

    #[test]
    fn times_print_in_utc_or_as_given() {
        assert_eq!(utc("2026-12-04T13:00:00Z"), "2026-12-04 13:00 UTC");
        assert_eq!(
            utc_iso("2026-12-04T13:00:00Z").as_deref(),
            Some("2026-12-04T13:00:00Z")
        );
        // Seconds and fractions are dropped, not rounded.
        assert_eq!(utc("2026-12-04T13:00:59.999Z"), "2026-12-04 13:00 UTC");
        // An offset is converted, across a day, a month and a year.
        assert_eq!(utc("2026-12-04T13:30:00+02:00"), "2026-12-04 11:30 UTC");
        assert_eq!(utc("2026-12-31T23:30:00-01:00"), "2027-01-01 00:30 UTC");
        assert_eq!(utc("2024-03-01T00:10:00+00:30"), "2024-02-29 23:40 UTC");
        assert_eq!(utc("1970-01-01T00:00:00Z"), "1970-01-01 00:00 UTC");
        assert_eq!(utc("2000-02-29T12:00:00Z"), "2000-02-29 12:00 UTC");
        // Anything else comes back unchanged (the caller escapes it).
        for s in [
            "",
            "t0",
            "2026-12-04",
            "2026-12-04 13:00:00Z",
            "2026-12-04T13:00:00",
            "2026-12-04T13:00:00z",
            "2026-12-04T13:00:00ZZ",
            "2026-12-04T13:00:00Z ",
            "2026-13-04T13:00:00Z",
            "2026-02-29T13:00:00Z",
            "1900-02-29T13:00:00Z",
            "2026-12-00T13:00:00Z",
            "2026-12-04T24:00:00Z",
            "2026-12-04T13:60:00Z",
            "2026-12-04T13:00:60Z",
            "2026-12-04T13:00:00.Z",
            "2026-12-04T13:00:00.1234567890Z",
            "2026-12-04T13:00:00+2:00",
            "2026-12-04T13:00:00+24:00",
            "2026-12-04T13:00:00+02:00Z",
            "+026-12-04T13:00:00Z",
            "２０２６-12-04T13:00:00Z",
            "2026-12-04T13:00:00\u{202E}Z",
            "2026-12-04T13:00:0é",
            "0000-01-01T00:30:00+01:00",
            "9999-12-31T23:30:00-01:00",
            "<script>alert(1)</script>",
        ] {
            assert_eq!(utc(s), s, "{s:?}");
            assert_eq!(utc_iso(s), None, "{s:?}");
        }
        assert_eq!(utc("0000-01-01T00:00:00Z"), "0000-01-01 00:00 UTC");
        assert_eq!(utc("9999-12-31T23:59:59Z"), "9999-12-31 23:59 UTC");
        // No panic on any prefix of a time with a multi-byte character in it.
        let s = "2026-12-04T13:00:00.5+02:00—é🦀";
        for (i, _) in s.char_indices() {
            let _ = utc(&s[..i]);
            let _ = utc(&s[i..]);
        }
    }
}
