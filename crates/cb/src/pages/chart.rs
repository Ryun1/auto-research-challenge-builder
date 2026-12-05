//! The challenge page's pictures, as inline SVG built with `html.rs`: the record chart (a
//! step line of records over time, hollow dots for the other scored attempts, ticks for
//! failed checks) and the ruler (the bar on a scale with the baseline and each record).
//!
//! Every coordinate is computed here from numbers and printed with one decimal, so the
//! output is deterministic and never holds a data string; text from a submission (ids,
//! logins) reaches only `<title>` elements, through `untrusted_plain`. Values that are not
//! finite and times that do not parse are left out, never drawn as `NaN`. Better is always
//! up (chart) or to the right (ruler), whatever the direction.

use serde_json::Value;

use super::html::{el, text, untrusted_plain, Html};
use super::num;

/// The chart's two sizes: CSS shows one of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ChartSize {
    /// 720×260
    Wide,
    /// 360×240
    Narrow,
}

/// One point: seconds since 1970, value, its `<title>`, and whether the value is only a PR
/// claim (patch mode: a submission whose newest scored entry was not measured on main).
struct Pt {
    t: i64,
    v: f64,
    title: String,
    claim: bool,
}

/// What the chart draws, read from the challenge JSON.
struct Series {
    /// The baseline first, then each record (`promoted`), in time order.
    records: Vec<Pt>,
    /// Patch mode: the newest scored entry of each submission (id, else commit) that never
    /// became the record. In place: each scored promotion-stage entry that is not a record.
    tries: Vec<Pt>,
    /// `rejected` entries, PR-stage (patch mode) or promotion-stage (in place): (time, title).
    fails: Vec<(i64, String)>,
    to_beat: Option<f64>,
    /// End of the time axis: `generated_at` (open), else the newest point.
    now: i64,
}

/// Said in the chart's text (its accessible description and the note under it) when a
/// point is a value claimed at the pull request: such a point is drawn as a dashed hollow
/// dot (`pt-claim`), and its tooltip says "(claim, not measured on main)".
const CLAIM_NOTE: &str =
    "A dashed dot is a value claimed at the pull request, not measured on main.";

fn finite(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}

fn str_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// Patch mode: claims and decisions share a submission id, so claims can be drawn. In place
/// they cannot be paired (the PR's head commit is not the merge commit), so only decisions
/// on main are.
fn is_patch(c: &Value) -> bool {
    c["submission_mode"] == "patch"
}

/// `value_text` with U+2212 for minus, as the page prints numbers.
fn vt(c: &Value, v: Option<f64>) -> String {
    num::minus(&num::value_text(c, v))
}

/// How a point names its submitter: the id, a commit's first 7 digits, else the login.
fn who(a: &Value) -> &str {
    let id = str_of(&a["submission"]);
    let commit = str_of(&a["commit"]);
    if !id.is_empty() {
        id
    } else if super::data::is_commit(commit) {
        &commit[..7]
    } else {
        str_of(&a["by"])
    }
}

/// `Record: 1.3418, alice-unrolled, 2026-12-03 11:00 UTC`; a value from a PR-stage entry
/// reads `1.3601 (claim, not measured on main)`, as the lineage marks a claim.
fn point_title(c: &Value, word: &str, v: Option<f64>, a: &Value) -> String {
    let mut s = word.to_string();
    if v.is_some() {
        s.push_str(": ");
        s.push_str(&vt(c, v));
        if a["stage"] != "promotion" {
            s.push_str(" (claim, not measured on main)");
        }
    }
    for part in [who(a), &num::utc(str_of(&a["at"]))] {
        if !part.trim().is_empty() {
            s.push_str(", ");
            s.push_str(part);
        }
    }
    s
}

fn series(c: &Value, generated_at: &str) -> Option<Series> {
    let base = finite(&c["baseline"]["value"])?;
    let empty = Vec::new();
    let attempts = c["attempts"].as_array().unwrap_or(&empty);
    let at = |a: &Value| num::epoch(str_of(&a["at"]));

    let mut records: Vec<Pt> = Vec::new();
    let mut tries: Vec<(&str, Pt)> = Vec::new();
    let mut fails = Vec::new();
    let patch = is_patch(c);
    // Patch mode: a claim and its decision share the submission id (else, for an entry
    // without one, its commit).
    fn key_of(a: &Value) -> &str {
        match str_of(&a["submission"]) {
            "" => str_of(&a["commit"]),
            id => id,
        }
    }
    let promoted: Vec<&str> = attempts
        .iter()
        .filter(|a| a["status"] == "promoted")
        .map(key_of)
        .filter(|k| !k.is_empty())
        .collect();
    // Attempts are newest first: the first scored entry of an id is its newest.
    for a in attempts {
        let status = str_of(&a["status"]);
        let stage = str_of(&a["stage"]);
        let Some(t) = at(a) else { continue };
        let v = finite(&a["value"]);
        let (_, word, _) = num::outcome(stage, status);
        match status {
            "promoted" => {
                if let Some(v) = v {
                    records.push(Pt {
                        t,
                        v,
                        title: point_title(c, word, Some(v), a),
                        claim: false,
                    });
                }
            }
            "valid_claim_better" | "valid_not_promoted" if patch => {
                let key = key_of(a);
                let Some(v) = v else { continue };
                if promoted.contains(&key)
                    || (!key.is_empty() && tries.iter().any(|(k, _)| *k == key))
                {
                    continue;
                }
                // A later decision on main (newer, so already seen) names the outcome.
                let later = attempts
                    .iter()
                    .take_while(|b| !std::ptr::eq(*b, a))
                    .find(|b| !key.is_empty() && key_of(b) == key && b["stage"] == "promotion");
                let word =
                    later.map_or(word, |b| num::outcome("promotion", str_of(&b["status"])).1);
                tries.push((
                    key,
                    Pt {
                        t,
                        v,
                        title: point_title(c, word, Some(v), a),
                        claim: stage != "promotion",
                    },
                ));
            }
            // Patch mode: failed PR checks; in place: rejections on main.
            "rejected" if (stage == "promotion") != patch => {
                fails.push((t, point_title(c, word, None, a)));
            }
            "rejected" | "infra_failed" => {}
            // In place: every other scored decision on main (e.g. a merge that did not clear
            // the bar and was reverted), one dot per entry: its main commit is its own.
            _ if !patch && stage == "promotion" => {
                if let Some(v) = v {
                    let title = point_title(c, word, Some(v), a);
                    tries.push((
                        "",
                        Pt {
                            t,
                            v,
                            title,
                            claim: false,
                        },
                    ));
                }
            }
            _ => {}
        }
    }
    let mut times: Vec<i64> = records
        .iter()
        .map(|p| p.t)
        .chain(tries.iter().map(|(_, p)| p.t))
        .chain(fails.iter().map(|f| f.0))
        .collect();
    let base_entry = attempts
        .iter()
        .find(|a| a["status"] == "baseline" && at(a).is_some());
    let base_t = base_entry
        .and_then(at)
        .or_else(|| num::epoch(str_of(&c["baseline"]["at"])))
        .or_else(|| times.iter().min().copied())
        .or_else(|| num::epoch(generated_at))
        .unwrap_or(0);
    times.push(base_t);
    let base_title = match base_entry {
        Some(a) => format!(
            "Baseline: {}, {}",
            vt(c, Some(base)),
            num::utc(str_of(&a["at"]))
        ),
        None => format!("Baseline: {}", vt(c, Some(base))),
    };
    records.push(Pt {
        t: base_t,
        v: base,
        title: base_title,
        claim: false,
    });
    // The baseline sorts first among records at the same time.
    records.reverse();
    records.sort_by_key(|p| p.t);
    let newest = times.iter().copied().max().unwrap_or(base_t);
    // A closed challenge's line ends at its last point: nothing more will happen.
    let now = match num::epoch(generated_at) {
        Some(g) if c["state"] != "closed" => g.max(newest),
        _ => newest,
    };
    let mut tries: Vec<Pt> = tries.into_iter().map(|(_, p)| p).collect();
    tries.sort_by_key(|p| p.t);
    fails.sort_by_key(|f| f.0);
    Some(Series {
        records,
        tries,
        fails,
        to_beat: finite(&c["to_beat"]),
        now,
    })
}

/// A value scale with round ticks: a step of 1, 2 or 5 times a power of ten, about four of
/// them (today's `drawChart`). Bounds and step are finite and `lo < hi` for any finite input.
#[derive(Debug)]
struct Scale {
    lo: f64,
    hi: f64,
    step: f64,
}

impl Scale {
    fn new(vals: &[f64], pad_lo: f64, pad_hi: f64) -> Scale {
        let lo0 = vals.iter().copied().fold(f64::INFINITY, f64::min);
        let hi0 = vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let (lo0, hi0) = if lo0.is_finite() && hi0.is_finite() {
            (lo0, hi0)
        } else {
            (0.0, 0.0)
        };
        let span = match hi0 - lo0 {
            s if s > 0.0 && s.is_finite() => s,
            s if s > 0.0 => f64::MAX,
            _ if (hi0.abs() * 0.02).is_normal() => hi0.abs() * 0.02,
            _ => 1.0,
        };
        let s = Self::rounded(lo0, hi0, span, pad_lo, pad_hi);
        if s.ok() {
            return s;
        }
        // Subnormal ranges: a unit span keeps the arithmetic normal.
        let s = Self::rounded(lo0, hi0, 1.0, pad_lo, pad_hi);
        if s.ok() {
            s
        } else {
            Scale {
                lo: -1.0,
                hi: 1.0,
                step: 0.5,
            }
        }
    }

    fn rounded(lo0: f64, hi0: f64, span: f64, pad_lo: f64, pad_hi: f64) -> Scale {
        let lo = (lo0 - span * pad_lo).max(-f64::MAX);
        let hi = (hi0 + span * pad_hi).min(f64::MAX);
        let raw = hi / 4.0 - lo / 4.0;
        let mag = 10f64.powf(raw.log10().floor());
        let f = raw / mag;
        let k = if f <= 1.0 {
            1.0
        } else if f <= 2.0 {
            2.0
        } else if f <= 5.0 {
            5.0
        } else {
            10.0
        };
        let step = if (k * mag).is_finite() { k * mag } else { raw };
        let (rlo, rhi) = ((lo / step).floor() * step, (hi / step).ceil() * step);
        if rlo.is_finite() && rhi.is_finite() && rlo < rhi {
            Scale {
                lo: rlo,
                hi: rhi,
                step,
            }
        } else {
            Scale { lo, hi, step }
        }
    }

    fn ok(&self) -> bool {
        self.lo.is_finite()
            && self.hi.is_finite()
            && self.lo < self.hi
            && self.step.is_normal()
            && self.step > 0.0
            && (self.hi / 2.0 - self.lo / 2.0).is_normal()
    }

    /// Where `v` lies between `lo` (0) and `hi` (1), without overflowing.
    fn frac(&self, v: f64) -> f64 {
        (v / 2.0 - self.lo / 2.0) / (self.hi / 2.0 - self.lo / 2.0)
    }

    /// The tick values, at most 24.
    fn ticks(&self) -> Vec<f64> {
        (0..24)
            .map(|k| self.lo + k as f64 * self.step)
            .take_while(|v| *v <= self.hi + self.step / 2.0)
            .filter(|v| v.is_finite())
            .map(|v| if v.abs() < self.step * 1e-9 { 0.0 } else { v })
            .collect()
    }

    /// A tick's label: decimals from the step, scientific when that would be long.
    fn label(&self, v: f64) -> String {
        let dec = (-(self.step.log10() + 1e-9).floor()).max(0.0) as usize;
        if dec > 9 || v.abs() >= 1e15 {
            format!("{v:.2e}")
        } else {
            format!("{v:.dec$}")
        }
    }
}

/// A coordinate: clamped into `0..=max` and printed with one decimal. The scales keep every
/// coordinate inside; the clamp is a last guard, and tests count when it had to act.
fn coord(v: f64, max: f64) -> String {
    let c = if v.is_finite() {
        v.clamp(0.0, max)
    } else {
        0.0
    };
    #[cfg(test)]
    if c != v {
        CLAMPED.with(|n| n.set(n.get() + 1));
    }
    format!("{:.1}", (c * 10.0).round() / 10.0)
}

#[cfg(test)]
thread_local! {
    /// Coordinates `coord` had to change, on this thread.
    static CLAMPED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The plain words the chart and its note say: baseline, record, the bar, how many records.
pub(crate) fn summary(c: &Value) -> Option<String> {
    let base = finite(&c["baseline"]["value"])?;
    // The records the chart draws: a value and a time it can place.
    let records = c["attempts"].as_array().map_or(0, |a| {
        a.iter()
            .filter(|a| {
                a["status"] == "promoted"
                    && finite(&a["value"]).is_some()
                    && num::epoch(str_of(&a["at"])).is_some()
            })
            .count()
    });
    let mut s = format!("Baseline {}", vt(c, Some(base)));
    let closed = c["state"] == "closed";
    if num::record_is_baseline(c) {
        s.push_str("; no record yet");
    } else if let Some(r) = finite(&c["record"]["value"]) {
        let word = if closed { "final record" } else { "record" };
        s.push_str(&format!("; {word} {}", vt(c, Some(r))));
    }
    if !closed {
        if let Some(t) = num::target_text(c) {
            s.push_str(&format!("; to set a record: {}", num::minus(&t)));
        }
    }
    let better = if c["direction"] == "maximise" {
        "higher"
    } else {
        "lower"
    };
    let n = if records == 1 {
        "1 record".to_string()
    } else {
        format!("{records} records")
    };
    s.push_str(&format!(
        ". {n} since the baseline; {better} is better, drawn up."
    ));
    if !is_patch(c) {
        s.push_str(" PR checks are not shown: only decisions on main.");
    } else if series(c, "").is_some_and(|s| s.tries.iter().any(|p| p.claim)) {
        s.push(' ');
        s.push_str(CLAIM_NOTE);
    }
    Some(s)
}

/// Step line of records, hollow dots for other scored attempts, ticks for failures; None if no baseline.
pub(crate) fn record_chart(c: &Value, generated_at: &str, size: ChartSize) -> Option<Html> {
    let s = series(c, generated_at)?;
    let label = summary(c)?;
    let (w, h, l, r, top) = match size {
        ChartSize::Wide => (720.0, 260.0, 64.0, 24.0, 16.0),
        ChartSize::Narrow => (360.0, 240.0, 48.0, 12.0, 14.0),
    };
    let bottom = h - 62.0; // the plot's floor; dates, then the failure band, below it
    let maxi = c["direction"] == "maximise";
    let speedup = vt(c, Some(1.0)).ends_with('×');

    let mut vals: Vec<f64> = s.records.iter().chain(&s.tries).map(|p| p.v).collect();
    vals.extend(s.to_beat.filter(|_| c["state"] != "closed"));
    let ys = Scale::new(&vals, 0.18, 0.22);
    let y = |v: f64| {
        let f = ys.frac(v);
        top + (if maxi { 1.0 - f } else { f }) * (bottom - top)
    };
    let t0 = s
        .records
        .iter()
        .map(|p| p.t)
        .chain(s.tries.iter().map(|p| p.t))
        .chain(s.fails.iter().map(|f| f.0))
        .min()
        .unwrap_or(s.now);
    let t1 = if s.now > t0 { s.now } else { t0 + 86_400 };
    let total = (t1 - t0) as f64 * 1.03;
    let pad = (t1 - t0) as f64 * 0.03;
    let x = |t: i64| l + ((t - t0) as f64 + pad) / total * (w - l - r);
    let (cx, cy) = (|v: f64| coord(v, w), |v: f64| coord(v, h));

    let mut body = el("title", &[], text(&label));
    // Better is up for both directions (a minimised metric's axis is inverted).
    body.push(el(
        "text",
        &[
            ("class", "better"),
            ("x", &coord(l, w)),
            ("y", &coord(top - 4.0, h)),
            ("text-anchor", "start"),
            ("fill", "currentColor"),
        ],
        text("better ↑"),
    ));
    // y grid and labels
    let mut grid = Html::default();
    let mut labels = Html::default();
    for v in ys.ticks() {
        let yy = y(v);
        if !(top - 0.5..=bottom + 0.5).contains(&yy) {
            continue;
        }
        grid.push(el(
            "line",
            &[
                ("x1", &cx(l)),
                ("x2", &cx(w - r)),
                ("y1", &cy(yy)),
                ("y2", &cy(yy)),
            ],
            Html::default(),
        ));
        let t = num::minus(&ys.label(v)) + if speedup { "×" } else { "" };
        labels.push(el(
            "text",
            &[
                ("x", &cx(l - 8.0)),
                ("y", &cy(yy + 4.0)),
                ("text-anchor", "end"),
            ],
            text(&t),
        ));
    }
    // x: a date every so many days, and the end of the axis
    const DAY: i64 = 86_400;
    let (y0, ..) = num::ymd(t0);
    let (y1, ..) = num::ymd(t1);
    let with_year = y0 != y1;
    let px_per_day = (w - l - r) * DAY as f64 / total;
    let every = (if with_year { 96.0 } else { 70.0 } / px_per_day)
        .ceil()
        .clamp(1.0, 1e7) as i64;
    let day_text = |t: i64| {
        let (yy, m, d) = num::ymd(t);
        if with_year {
            format!("{yy:04}-{m:02}-{d:02}")
        } else {
            format!("{m:02}-{d:02}")
        }
    };
    let first = (t0 - (pad as i64)).div_euclid(DAY) * DAY + DAY;
    // A date label needs this much of the axis left before the end label: its own half
    // width, the end label's whole width and a gap, at the largest size style.css sets the
    // chart's text in (13 px wide, 12 px narrow).
    let room = if with_year { 120.0 } else { 64.0 };
    for i in 0..40 {
        let dt = first + i * every * DAY;
        if dt >= t1 {
            break;
        }
        let xx = x(dt);
        if xx < l || xx > w - r - room {
            continue;
        }
        grid.push(el(
            "line",
            &[
                ("x1", &cx(xx)),
                ("x2", &cx(xx)),
                ("y1", &cy(bottom)),
                ("y2", &cy(bottom + 4.0)),
            ],
            Html::default(),
        ));
        labels.push(el(
            "text",
            &[
                ("x", &cx(xx)),
                ("y", &cy(bottom + 16.0)),
                ("text-anchor", "middle"),
            ],
            text(&day_text(dt)),
        ));
    }
    labels.push(el(
        "text",
        &[
            ("x", &cx(w - r)),
            ("y", &cy(bottom + 16.0)),
            ("text-anchor", "end"),
        ],
        text(&day_text(t1)),
    ));
    grid.push(el(
        "line",
        &[
            ("x1", &cx(l)),
            ("x2", &cx(w - r)),
            ("y1", &cy(bottom)),
            ("y2", &cy(bottom)),
        ],
        Html::default(),
    ));
    body.push(el(
        "g",
        &[
            ("class", "grid"),
            ("stroke", "currentColor"),
            ("stroke-opacity", "0.2"),
        ],
        grid,
    ));
    body.push(el(
        "g",
        &[("class", "axis"), ("fill", "currentColor")],
        labels,
    ));

    // the bar to beat
    if let (Some(t), false) = (s.to_beat, c["state"] == "closed") {
        let ty = y(t);
        let mut g = el(
            "line",
            &[
                ("x1", &cx(l)),
                ("x2", &cx(w - r)),
                ("y1", &cy(ty)),
                ("y2", &cy(ty)),
            ],
            Html::default(),
        );
        if let Some(tt) = num::target_text(c).map(|t| num::minus(&t)) {
            g.push(el(
                "text",
                &[
                    ("x", &cx(w - r)),
                    ("y", &cy(ty - 6.0)),
                    ("text-anchor", "end"),
                    ("stroke", "none"),
                    ("fill", "currentColor"),
                ],
                text(&format!("bar {tt}")),
            ));
        }
        body.push(el(
            "g",
            &[
                ("class", "bar-line"),
                ("stroke", "currentColor"),
                ("stroke-dasharray", "4 4"),
            ],
            g,
        ));
    }

    // the record step line, extended to the end of the axis
    let mut d = String::new();
    for (i, p) in s.records.iter().enumerate() {
        let (px, py) = (cx(x(p.t)), cy(y(p.v)));
        if i == 0 {
            d.push_str(&format!("M{px} {py}"));
        } else {
            d.push_str(&format!(" H{px} V{py}"));
        }
    }
    let last = s.records.last().map_or(0.0, |p| p.v);
    d.push_str(&format!(" H{}", cx(x(t1))));
    body.push(el(
        "path",
        &[
            ("class", "rec-line"),
            ("d", &d),
            // The draw animation's dash is the whole line, however long it is.
            ("pathLength", "1"),
            ("fill", "none"),
            ("stroke", "currentColor"),
            ("stroke-width", "2"),
        ],
        Html::default(),
    ));

    // labels: the baseline at its point, the standing record at the end
    let (end_x, end_y) = (x(t1), y(last));
    let only_base = s.records.len() == 1;
    let first_pt = &s.records[0];
    let below = |yy: f64| {
        if yy + 18.0 <= bottom {
            yy + 16.0
        } else {
            yy - 8.0
        }
    };
    if !only_base {
        let bx = x(first_pt.t);
        let by = y(first_pt.v);
        body.push(el(
            "text",
            &[
                ("class", "rec-label"),
                ("x", &cx(bx)),
                ("y", &cy(below(by))),
                ("text-anchor", "start"),
                ("fill", "currentColor"),
            ],
            text(&format!("Baseline {}", vt(c, Some(first_pt.v)))),
        ));
    }
    let end_word = if only_base {
        "Baseline"
    } else if c["state"] == "closed" {
        "Final record"
    } else {
        "Record"
    };
    body.push(el(
        "text",
        &[
            ("class", "rec-label rec-now"),
            ("x", &cx(end_x)),
            ("y", &cy(below(end_y))),
            ("text-anchor", "end"),
            ("fill", "currentColor"),
        ],
        text(&format!("{end_word} {}", vt(c, Some(last)))),
    ));

    // points
    let mut pts = Html::default();
    for p in &s.tries {
        pts.push(el(
            "circle",
            &[
                (
                    "class",
                    if p.claim {
                        "pt pt-try pt-claim"
                    } else {
                        "pt pt-try"
                    },
                ),
                ("cx", &cx(x(p.t))),
                ("cy", &cy(y(p.v))),
                ("r", "3.5"),
                ("fill", "none"),
                ("stroke", "currentColor"),
                ("stroke-width", "1.5"),
            ],
            el("title", &[], untrusted_plain(&p.title)),
        ));
    }
    for (i, p) in s.records.iter().enumerate() {
        let class = if i == 0 { "pt pt-base" } else { "pt pt-rec" };
        pts.push(el(
            "circle",
            &[
                ("class", class),
                ("cx", &cx(x(p.t))),
                ("cy", &cy(y(p.v))),
                ("r", "4"),
                ("fill", "currentColor"),
            ],
            el("title", &[], untrusted_plain(&p.title)),
        ));
    }
    body.push(el("g", &[("class", "pts")], pts));

    // failed checks: ticks in a band under the x axis
    if !s.fails.is_empty() {
        let mut g = Html::default();
        for (t, title) in &s.fails {
            let xx = cx(x(*t));
            g.push(el(
                "line",
                &[
                    ("x1", &xx),
                    ("x2", &xx),
                    ("y1", &cy(bottom + 26.0)),
                    ("y2", &cy(bottom + 38.0)),
                ],
                el("title", &[], untrusted_plain(title)),
            ));
        }
        g.push(el(
            "text",
            &[
                ("x", &cx(l)),
                ("y", &cy(h - 6.0)),
                ("text-anchor", "start"),
                ("stroke", "none"),
                ("fill", "currentColor"),
            ],
            text(if is_patch(c) {
                "failed checks"
            } else {
                "rejected on main"
            }),
        ));
        body.push(el(
            "g",
            &[
                ("class", "fails"),
                ("stroke", "currentColor"),
                ("stroke-width", "2"),
            ],
            g,
        ));
    }

    let class = match size {
        ChartSize::Wide => "chart chart-wide",
        ChartSize::Narrow => "chart chart-narrow",
    };
    let vb = format!("0 0 {w:.0} {h:.0}");
    Some(el(
        "svg",
        &[
            ("class", class),
            ("viewBox", &vb),
            ("role", "img"),
            ("aria-label", &label),
            ("font-size", "11"),
        ],
        body,
    ))
}

/// The bar on a scale: baseline, each record, the bar. None if no baseline.
/// The ruler's band beyond the bar (better to the right): a tinted `rect` and a 45° hatch
/// drawn as one path, both clipped to `x0..x1` by `y0..y1`. Coloured by `style.css`.
fn ruler_zone(x0: f64, x1: f64, y0: f64, y1: f64) -> Html {
    let (w, h) = ((x1 - x0).max(0.0), y1 - y0);
    let mut d = String::new();
    // Each stroke runs up and to the right from (s, y1) to (s + h, y0), cut to the band.
    let mut s = x0 - h;
    while s < x1 && d.len() < 4096 {
        let (a, b) = ((x0 - s).max(0.0), (x1 - s).min(h));
        if b > a {
            d.push_str(&format!(
                "{}M{:.1} {:.1} L{:.1} {:.1}",
                if d.is_empty() { "" } else { " " },
                s + a,
                y1 - a,
                s + b,
                y1 - b
            ));
        }
        s += 5.0;
    }
    let mut g = el(
        "rect",
        &[
            ("class", "ruler-zone"),
            ("x", &format!("{x0:.1}")),
            ("y", &format!("{y0:.1}")),
            ("width", &format!("{w:.1}")),
            ("height", &format!("{h:.1}")),
            ("fill", "none"),
        ],
        Html::default(),
    );
    if !d.is_empty() {
        g.push(el(
            "path",
            &[("class", "ruler-hatch"), ("d", &d), ("fill", "none")],
            Html::default(),
        ));
    }
    g
}

pub(crate) fn ruler(c: &Value) -> Option<Html> {
    let base = finite(&c["baseline"]["value"])?;
    let (w, h, l, r) = (360.0, 64.0, 16.0, 16.0);
    let axis = 30.0;
    let maxi = c["direction"] == "maximise";
    let closed = c["state"] == "closed";
    let mut records: Vec<f64> = c["attempts"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|a| a["status"] == "promoted")
                .filter_map(|a| finite(&a["value"]))
                .collect()
        })
        .unwrap_or_default();
    records.reverse(); // oldest first
    let bar = finite(&c["to_beat"]).filter(|_| !closed);
    let mut vals = vec![base];
    vals.extend(&records);
    vals.extend(bar);
    let sc = Scale::new(&vals, 0.08, 0.08);
    let x = |v: f64| {
        let f = sc.frac(v);
        l + (if maxi { f } else { 1.0 - f }) * (w - l - r)
    };
    let (cx, cy) = (|v: f64| coord(v, w), |v: f64| coord(v, h));
    let anchor = |xx: f64| {
        if xx < w * 0.25 {
            "start"
        } else if xx > w * 0.75 {
            "end"
        } else {
            "middle"
        }
    };

    let mut aria = format!("Baseline {}", vt(c, Some(base)));
    if !records.is_empty() {
        let list: Vec<String> = records.iter().map(|v| vt(c, Some(*v))).collect();
        aria.push_str(&format!("; records {}", list.join(", ")));
    }
    let bar_text = bar
        .and_then(|_| num::target_text(c))
        .map(|t| num::minus(&t));
    if let Some(t) = &bar_text {
        aria.push_str(&format!("; bar {t}"));
    }
    aria.push_str("; better to the right.");

    let mut body = el("title", &[], text(&aria));
    if let Some(b) = bar.filter(|_| bar_text.is_some()) {
        body.push(ruler_zone(x(b), w - r, axis - 8.0, axis + 8.0));
    }
    body.push(el(
        "line",
        &[
            ("class", "ruler-axis"),
            ("x1", &cx(l)),
            ("x2", &cx(w - r)),
            ("y1", &cy(axis)),
            ("y2", &cy(axis)),
            ("stroke", "currentColor"),
            ("stroke-opacity", "0.4"),
        ],
        Html::default(),
    ));
    let bx = x(base);
    body.push(el(
        "circle",
        &[
            ("class", "pt pt-base"),
            ("cx", &cx(bx)),
            ("cy", &cy(axis)),
            ("r", "4"),
            ("fill", "currentColor"),
        ],
        el(
            "title",
            &[],
            text(&format!("Baseline {}", vt(c, Some(base)))),
        ),
    ));
    body.push(el(
        "text",
        &[
            ("x", &cx(bx)),
            ("y", &cy(axis + 22.0)),
            ("text-anchor", anchor(bx)),
            ("fill", "currentColor"),
        ],
        text(&format!("Baseline {}", vt(c, Some(base)))),
    ));
    for v in &records {
        body.push(el(
            "circle",
            &[
                ("class", "pt pt-rec"),
                ("cx", &cx(x(*v))),
                ("cy", &cy(axis)),
                ("r", "3.5"),
                ("fill", "currentColor"),
            ],
            el("title", &[], text(&format!("Record {}", vt(c, Some(*v))))),
        ));
    }
    if let (Some(b), Some(t)) = (bar, &bar_text) {
        let xx = x(b);
        body.push(el(
            "line",
            &[
                ("class", "ruler-bar"),
                ("x1", &cx(xx)),
                ("x2", &cx(xx)),
                ("y1", &cy(axis - 10.0)),
                ("y2", &cy(axis + 10.0)),
                ("stroke", "currentColor"),
                ("stroke-width", "2"),
            ],
            el("title", &[], text(&format!("bar {t}"))),
        ));
        body.push(el(
            "text",
            &[
                ("x", &cx(xx)),
                ("y", &cy(axis - 14.0)),
                ("text-anchor", anchor(xx)),
                ("fill", "currentColor"),
            ],
            text(&format!("bar {t}")),
        ));
    }
    let vb = format!("0 0 {w:.0} {h:.0}");
    Some(el(
        "svg",
        &[
            ("class", "ruler"),
            ("viewBox", &vb),
            ("role", "img"),
            ("aria-label", &aria),
            ("font-size", "11"),
        ],
        body,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const AT: &str = "2026-12-05T00:00:00Z";

    fn att(at: &str, stage: &str, status: &str, value: Value, id: &str) -> Value {
        json!({"at": at, "stage": stage, "status": status, "value": value, "by": "u", "submission": id, "commit": ""})
    }

    fn base_entry(v: Value) -> Value {
        att("2026-12-01T00:00:00Z", "baseline", "baseline", v, "")
    }

    fn ch(direction: &str, base: Value, to_beat: Value, attempts: Vec<Value>) -> Value {
        let mut attempts = attempts;
        attempts.reverse(); // the JSON lists them newest first
        json!({"state": "open", "direction": direction, "metric": "m", "min_improvement_bips": 100,
               "submission_mode": "patch",
               "baseline": {"value": base, "at": "2026-12-01T00:00:00Z"}, "to_beat": to_beat,
               "record": null, "attempts": attempts})
    }

    /// Every number in a coordinate attribute, and the viewBox's size.
    fn coords(svg: &str) -> (Vec<f64>, Vec<f64>, (f64, f64)) {
        let attr = |name: &str| -> Vec<String> {
            let pat = format!(" {name}=\"");
            svg.match_indices(&pat)
                .map(|(i, _)| {
                    let rest = &svg[i + pat.len()..];
                    rest[..rest.find('"').unwrap()].to_string()
                })
                .collect()
        };
        let vb: Vec<f64> = attr("viewBox")[0]
            .split(' ')
            .map(|n| n.parse().unwrap())
            .collect();
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        for n in ["x", "x1", "x2", "cx"] {
            xs.extend(attr(n).iter().map(|v| v.parse::<f64>().unwrap()));
        }
        for n in ["y", "y1", "y2", "cy"] {
            ys.extend(attr(n).iter().map(|v| v.parse::<f64>().unwrap()));
        }
        for d in attr("d") {
            let mut cmd = 'M';
            let mut want_x = true;
            for tok in d.split(' ') {
                let (c, rest) = match tok.chars().next() {
                    Some(c) if c.is_ascii_alphabetic() => (c, &tok[1..]),
                    _ => (cmd, tok),
                };
                if c != cmd {
                    want_x = c != 'V';
                    cmd = c;
                }
                let v: f64 = rest
                    .parse()
                    .unwrap_or_else(|_| panic!("path token {tok:?} in {d}"));
                match c {
                    'H' => xs.push(v),
                    'V' => ys.push(v),
                    _ => {
                        if want_x {
                            xs.push(v)
                        } else {
                            ys.push(v)
                        }
                        want_x = !want_x;
                    }
                }
            }
        }
        (xs, ys, (vb[2], vb[3]))
    }

    /// Both sizes and the ruler: no NaN/inf/undefined, every coordinate inside the viewBox,
    /// no attribute dropped.
    fn check(c: &Value) -> Vec<String> {
        let mut out = Vec::new();
        let _ = crate::pages::html::dropped_attrs();
        CLAMPED.with(|n| n.set(0));
        for svg in [
            record_chart(c, AT, ChartSize::Wide),
            record_chart(c, AT, ChartSize::Narrow),
            ruler(c),
        ] {
            let svg = svg.expect("a chart").as_str().to_string();
            for bad in ["NaN", "nan", "inf", "undefined", "null"] {
                assert!(!svg.contains(bad), "{bad} in {svg}");
            }
            let (xs, ys, (w, h)) = coords(&svg);
            assert!(!xs.is_empty() && !ys.is_empty());
            for v in &xs {
                assert!((0.0..=w).contains(v), "x {v} outside 0..{w}: {svg}");
            }
            for v in &ys {
                assert!((0.0..=h).contains(v), "y {v} outside 0..{h}: {svg}");
            }
            out.push(svg);
        }
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
        // The scales alone keep every coordinate inside: the clamp never had to act.
        assert_eq!(CLAMPED.with(|n| n.get()), 0, "a coordinate was clamped");
        out
    }

    fn count(s: &str, pat: &str) -> usize {
        s.matches(pat).count()
    }

    /// The band beyond the bar starts at the bar's mark and ends at the axis's right end, on
    /// either direction; its hatch stays inside it; a closed challenge has no bar and no band.
    #[test]
    fn the_ruler_hatches_the_band_beyond_the_bar() {
        let num = |s: &str, pat: &str| -> f64 {
            let i = s.find(pat).unwrap_or_else(|| panic!("{pat} in {s}")) + pat.len();
            s[i..].split('"').next().unwrap().parse().unwrap()
        };
        for dir in ["maximise", "minimise"] {
            let to_beat = if dir == "maximise" { 1.2 } else { 0.8 };
            let mut c = ch(
                dir,
                json!(1.0),
                json!(to_beat),
                vec![base_entry(json!(1.0))],
            );
            let r = check(&c).pop().unwrap();
            assert_eq!(count(&r, "class=\"ruler-zone\""), 1, "{r}");
            let zone = &r[r.find("class=\"ruler-zone\"").unwrap()..];
            let (x, w) = (num(zone, " x=\""), num(zone, " width=\""));
            assert_eq!(x, num(&r, "class=\"ruler-bar\" x1=\""), "{dir}: {r}");
            assert!((x + w - 344.0).abs() < 0.11, "{dir}: {r}");
            let pat = "class=\"ruler-hatch\" d=\"";
            let path = &r[r.find(pat).unwrap() + pat.len()..];
            let path = path.split('"').next().unwrap();
            let v: Vec<f64> = path
                .split(['M', 'L', ' '])
                .filter(|t| !t.is_empty())
                .map(|t| t.parse().unwrap())
                .collect();
            assert!(v.len() >= 8 && v.len().is_multiple_of(2), "{path}");
            for p in v.chunks(2) {
                assert!((x - 0.11..=x + w + 0.11).contains(&p[0]), "{dir}: {path}");
                assert!((21.9..=38.1).contains(&p[1]), "{dir}: {path}");
            }
            c["state"] = json!("closed");
            let closed = ruler(&c).unwrap();
            assert!(
                !closed.as_str().contains("ruler-zone"),
                "{}",
                closed.as_str()
            );
        }
    }

    #[test]
    fn no_baseline_no_chart() {
        let c = ch("maximise", Value::Null, Value::Null, vec![]);
        assert!(record_chart(&c, AT, ChartSize::Wide).is_none());
        assert!(ruler(&c).is_none());
        assert!(summary(&c).is_none());
        let c = ch("maximise", json!(f64::NAN), json!(1.0), vec![]);
        assert!(record_chart(&c, AT, ChartSize::Wide).is_none());
    }

    #[test]
    fn only_a_baseline() {
        let c = ch(
            "maximise",
            json!(1.0),
            json!(1.01),
            vec![base_entry(json!(1.0))],
        );
        let s = check(&c);
        assert_eq!(count(&s[0], "class=\"pt pt-base\""), 1);
        assert_eq!(count(&s[0], "pt-rec"), 0);
        assert!(s[0].contains("Baseline 1"), "{}", s[0]);
        // no baseline entry and no times at all: still a flat line
        let mut c = ch("maximise", json!(1.0), Value::Null, vec![]);
        c["baseline"]["at"] = json!("not a time");
        check(&c);
    }

    #[test]
    fn records_steps_tries_and_failures() {
        let c = ch(
            "maximise",
            json!(1.0),
            json!(1.2625),
            vec![
                base_entry(json!(1.0)),
                att("2026-12-01T10:00:00Z", "pr", "rejected", Value::Null, "bad"),
                att(
                    "2026-12-02T10:00:00Z",
                    "pr",
                    "valid_claim_better",
                    json!(1.2),
                    "a",
                ),
                att(
                    "2026-12-02T12:00:00Z",
                    "promotion",
                    "promoted",
                    json!(1.25),
                    "a",
                ),
                att(
                    "2026-12-03T10:00:00Z",
                    "pr",
                    "valid_not_promoted",
                    json!(1.1),
                    "b",
                ),
                att(
                    "2026-12-03T11:00:00Z",
                    "promotion",
                    "valid_not_promoted",
                    json!(1.11),
                    "b",
                ),
                att(
                    "2026-12-04T10:00:00Z",
                    "pr",
                    "valid_claim_better",
                    json!(1.3),
                    "e",
                ),
                att(
                    "2026-12-04T11:00:00Z",
                    "promotion",
                    "rejected",
                    Value::Null,
                    "e",
                ),
                att(
                    "2026-12-04T12:00:00Z",
                    "pr",
                    "infra_failed",
                    json!(9.0),
                    "i",
                ),
            ],
        );
        let s = check(&c);
        let w = &s[0];
        assert_eq!(count(w, "pt pt-rec"), 1, "{w}");
        assert_eq!(count(w, "pt pt-try"), 2, "{w}"); // b once (its newest), e; a became the record
        assert!(
            w.contains("Valid, not a record: 1.1100, b, 2026-12-03 11:00 UTC"),
            "{w}"
        );
        // e's only value is its PR claim: the dot says so, and so does the chart's own text.
        assert!(
            w.contains(
                "Rejected on main: 1.3000 (claim, not measured on main), e, 2026-12-04 10:00 UTC"
            ),
            "{w}"
        );
        assert!(!w.contains("Rejected on main: 1.3000,"), "{w}");
        // Its own mark: only e's dot is dashed (b's valid_not_promoted was measured on main).
        assert_eq!(count(w, "pt-claim"), 1, "{w}");
        assert!(w.contains("class=\"pt pt-try pt-claim\""), "{w}");
        assert!(w.contains(CLAIM_NOTE), "{w}");
        assert!(summary(&c).unwrap().contains(CLAIM_NOTE));
        assert!(
            w.contains("Failed checks, bad, 2026-12-01 10:00 UTC"),
            "{w}"
        );
        assert!(w.contains("failed checks") && w.contains("bar ≥ 1.2625"));
        assert!(w.contains("role=\"img\"") && w.contains("aria-label=\"Baseline 1.0000"));
        assert!(!w.contains("9.0000"), "infra failures are not drawn");
        // the step: one H…V pair per record, then a run to the end
        let d = &w[w.find(" d=\"").unwrap()..];
        assert_eq!(count(&d[..d.find("\" ").unwrap()], "V"), 1);
    }

    /// The fixture's erin-kc-appends was rejected on main with no value measured there: its
    /// dot is its PR claim, and says so; a chart with no such dot has no claim note.
    #[test]
    fn a_claimed_value_is_never_drawn_as_measured() {
        let (out, _) = crate::pages::layout::fixture_site("chart-claim");
        let page = std::fs::read_to_string(out.join("aiken-lms/index.html")).unwrap();
        assert!(
            page.contains(
                "Rejected on main: 1.3601 (claim, not measured on main), erin-kc-appends"
            ),
            "{page}"
        );
        assert!(!page.contains("Rejected on main: 1.3601,"));
        assert!(page.contains(CLAIM_NOTE));
        // The claims (erin's, and frank's PR claim while its runs on main are awaited), in
        // the wide and the narrow chart, are dashed; every dashed dot's tooltip says claim,
        // and every claim tooltip is on a dashed dot.
        assert_eq!(page.matches("pt-claim").count(), 4);
        for dot in page.split("<circle ").skip(1) {
            let title = &dot[dot.find("<title>").unwrap()..dot.find("</title>").unwrap()];
            assert_eq!(
                dot.starts_with("class=\"pt pt-try pt-claim\""),
                title.contains("(claim, not measured on main)"),
                "{dot}"
            );
        }
        // Only decisions on main: no claim note.
        let c = ch(
            "maximise",
            json!(1.0),
            json!(1.2),
            vec![
                base_entry(json!(1.0)),
                att(
                    "2026-12-02T12:00:00Z",
                    "promotion",
                    "promoted",
                    json!(1.25),
                    "a",
                ),
                att(
                    "2026-12-03T11:00:00Z",
                    "promotion",
                    "valid_not_promoted",
                    json!(1.1),
                    "b",
                ),
            ],
        );
        assert!(!summary(&c).unwrap().contains("claim"));
        for w in check(&c) {
            assert!(!w.contains("pt-claim") && !w.contains("dashed"), "{w}");
        }
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
    }

    /// In place, a claim and its promotion cannot be paired: only decisions on main are drawn.
    #[test]
    fn in_place_draws_only_decisions_on_main() {
        let commit = |n: u8| format!("{n:x}{}", "a".repeat(39));
        let row = |at: &str, stage: &str, status: &str, v: Value, n: u8| json!({"at": at, "stage": stage, "status": status, "value": v, "by": "u", "commit": commit(n)});
        let mut c = ch(
            "maximise",
            json!(1.0),
            json!(1.3),
            vec![
                row(
                    "2026-12-01T00:00:00Z",
                    "baseline",
                    "baseline",
                    json!(1.0),
                    1,
                ),
                row(
                    "2026-12-02T00:00:00Z",
                    "pr",
                    "valid_claim_better",
                    json!(1.21),
                    2,
                ),
                row(
                    "2026-12-02T01:00:00Z",
                    "promotion",
                    "promoted",
                    json!(1.2),
                    3,
                ),
                row(
                    "2026-12-03T00:00:00Z",
                    "pr",
                    "valid_not_promoted",
                    json!(1.1),
                    4,
                ),
                row("2026-12-03T01:00:00Z", "pr", "rejected", Value::Null, 5),
                row(
                    "2026-12-04T00:00:00Z",
                    "promotion",
                    "rejected",
                    Value::Null,
                    6,
                ),
                // merged, scored, not a record (then reverted): decisions on main, one dot each
                row(
                    "2026-12-04T02:00:00Z",
                    "promotion",
                    "valid_not_promoted",
                    json!(1.15),
                    7,
                ),
                row(
                    "2026-12-04T03:00:00Z",
                    "promotion",
                    "valid_not_promoted",
                    json!(1.15),
                    8,
                ),
                row(
                    "2026-12-04T04:00:00Z",
                    "promotion",
                    "infra_failed",
                    json!(1.5),
                    9,
                ),
            ],
        );
        c["submission_mode"] = json!("inplace");
        let decisions = c["attempts"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| a["stage"] == "promotion" && a["status"] == "valid_not_promoted")
            .count();
        let s = check(&c);
        let w = &s[0];
        assert_eq!(count(w, "pt pt-try"), decisions, "{w}");
        assert!(w.contains("Valid, not a record: 1.1500, 7aaaaaa, 2026-12-04 02:00 UTC"));
        assert!(w.contains("Valid, not a record: 1.1500, 8aaaaaa,"));
        assert!(!w.contains("1.2100") && !w.contains("1.1000") && !w.contains("1.5000"));
        assert_eq!(count(w, "pt pt-rec"), 1);
        assert!(w.contains("rejected on main") && !w.contains("failed checks"));
        assert!(
            w.contains("Rejected on main, 6aaaaaa, 2026-12-04 00:00 UTC"),
            "{w}"
        );
        assert!(!w.contains("5aaaaaa"), "a failed PR check is not drawn");
        assert!(summary(&c)
            .unwrap()
            .ends_with("PR checks are not shown: only decisions on main."));
        // patch mode: a hollow dot only for an id that was never promoted
        let p = ch(
            "maximise",
            json!(1.0),
            json!(1.3),
            vec![
                base_entry(json!(1.0)),
                att(
                    "2026-12-02T00:00:00Z",
                    "pr",
                    "valid_claim_better",
                    json!(1.21),
                    "a",
                ),
                att(
                    "2026-12-02T01:00:00Z",
                    "promotion",
                    "promoted",
                    json!(1.2),
                    "a",
                ),
                att(
                    "2026-12-03T00:00:00Z",
                    "pr",
                    "valid_claim_better",
                    json!(1.25),
                    "b",
                ),
            ],
        );
        let s = check(&p);
        assert_eq!(count(&s[0], "pt pt-try"), 1);
        // A PR-stage value is a claim, and says so.
        assert!(
            s[0].contains("Claims a record: 1.2500 (claim, not measured on main), b,")
                && !s[0].contains("1.2100")
        );
        assert!(!summary(&p).unwrap().contains("PR checks"));
        // a claim without a submission id falls back to its commit: drawn once, not dropped
        let mut p = p;
        let mut orphan = att(
            "2026-12-03T05:00:00Z",
            "pr",
            "valid_claim_better",
            json!(1.27),
            "",
        );
        orphan["commit"] = json!(commit(0xc));
        let mut twice = orphan.clone();
        twice["at"] = json!("2026-12-03T04:00:00Z");
        let rows = p["attempts"].as_array_mut().unwrap();
        rows.insert(0, twice);
        rows.insert(0, orphan);
        let s = check(&p);
        assert_eq!(count(&s[0], "pt pt-try"), 2, "{}", s[0]);
        assert!(s[0].contains(
            "Claims a record: 1.2700 (claim, not measured on main), caaaaaa, 2026-12-03 05:00 UTC"
        ));
    }

    /// A missing or unknown `submission_mode` reads as in place.
    #[test]
    fn an_unknown_mode_is_in_place() {
        for mode in [None, Some(json!("weird")), Some(json!(7))] {
            let mut c = ch(
                "maximise",
                json!(1.0),
                json!(1.3),
                vec![
                    base_entry(json!(1.0)),
                    att(
                        "2026-12-02T00:00:00Z",
                        "pr",
                        "valid_claim_better",
                        json!(1.2),
                        "a",
                    ),
                    att("2026-12-02T01:00:00Z", "pr", "rejected", Value::Null, "b"),
                ],
            );
            match mode {
                None => {
                    c.as_object_mut().unwrap().remove("submission_mode");
                }
                Some(m) => c["submission_mode"] = m,
            }
            let s = check(&c);
            assert_eq!(count(&s[0], "pt pt-try"), 0);
            assert!(!s[0].contains("failed checks") && !s[0].contains("<g class=\"fails\""));
            assert!(summary(&c).unwrap().ends_with("only decisions on main."));
        }
    }

    #[test]
    fn better_is_up_when_lower_is_better() {
        let c = ch(
            "minimise",
            json!(41.0),
            json!(39.0),
            vec![
                base_entry(json!(41.0)),
                att(
                    "2026-12-02T00:00:00Z",
                    "promotion",
                    "promoted",
                    json!(40.0),
                    "a",
                ),
            ],
        );
        let s = check(&c);
        let cy = |svg: &str, class: &str| -> f64 {
            let i = svg.find(class).unwrap();
            let rest = &svg[i..];
            let j = rest.find("cy=\"").unwrap() + 4;
            rest[j..j + rest[j..].find('"').unwrap()].parse().unwrap()
        };
        assert!(
            cy(&s[0], "pt pt-rec") < cy(&s[0], "pt pt-base"),
            "a lower record sits higher"
        );
        // ruler: better to the right
        let cx = |svg: &str, class: &str| -> f64 {
            let i = svg.find(class).unwrap();
            let rest = &svg[i..];
            let j = rest.find("cx=\"").unwrap() + 4;
            rest[j..j + rest[j..].find('"').unwrap()].parse().unwrap()
        };
        assert!(cx(&s[2], "pt pt-rec") > cx(&s[2], "pt pt-base"));
    }

    #[test]
    fn awkward_values_never_break_the_picture() {
        let same = "2026-12-02T00:00:00Z";
        let cases = vec![
            // a record equal to the baseline
            ch(
                "maximise",
                json!(1.0),
                json!(1.01),
                vec![
                    base_entry(json!(1.0)),
                    att(same, "promotion", "promoted", json!(1.0), "a"),
                ],
            ),
            // many attempts at the same time, and everything at one instant
            ch("maximise", json!(1.0), json!(1.5), {
                let mut v = vec![att(
                    "2026-12-01T00:00:00Z",
                    "baseline",
                    "baseline",
                    json!(1.0),
                    "",
                )];
                for i in 0..30 {
                    v.push(att(
                        "2026-12-01T00:00:00Z",
                        "pr",
                        "valid_not_promoted",
                        json!(1.0 + i as f64 / 100.0),
                        &format!("s{i}"),
                    ));
                }
                v.push(att(
                    "2026-12-01T00:00:00Z",
                    "pr",
                    "rejected",
                    Value::Null,
                    "x",
                ));
                v
            }),
            // negative values
            ch(
                "minimise",
                json!(-5.0),
                json!(-12.5),
                vec![
                    base_entry(json!(-5.0)),
                    att(same, "promotion", "promoted", json!(-12.0), "a"),
                ],
            ),
            // huge and tiny ranges
            ch(
                "maximise",
                json!(1.0),
                json!(1e300),
                vec![
                    base_entry(json!(1.0)),
                    att(same, "promotion", "promoted", json!(9e299), "a"),
                ],
            ),
            ch(
                "maximise",
                json!(-1.7e308),
                json!(1.7e308),
                vec![
                    base_entry(json!(-1.7e308)),
                    att(same, "promotion", "promoted", json!(1.6e308), "a"),
                ],
            ),
            ch(
                "minimise",
                json!(1e-9),
                json!(9e-10),
                vec![
                    base_entry(json!(1e-9)),
                    att(same, "promotion", "promoted", json!(9.5e-10), "a"),
                ],
            ),
            ch(
                "maximise",
                json!(1e-310),
                json!(2e-310),
                vec![base_entry(json!(1e-310))],
            ),
            ch(
                "maximise",
                json!(0.0),
                json!(0.0),
                vec![base_entry(json!(0.0))],
            ),
            // null, strings and a non-finite to_beat
            ch(
                "maximise",
                json!(1.0),
                json!("NaN"),
                vec![
                    base_entry(json!(1.0)),
                    att(same, "promotion", "promoted", Value::Null, "a"),
                    att(same, "pr", "valid_claim_better", json!("Infinity"), "b"),
                    att("garbage", "promotion", "promoted", json!(2.0), "c"),
                ],
            ),
        ];
        for c in &cases {
            check(c);
        }
        // a closed challenge draws no bar
        let mut c = cases[0].clone();
        c["state"] = json!("closed");
        let s = check(&c);
        assert!(!s[0].contains("bar ") && !s[2].contains("bar "));
        // and its time axis ends at its last point, not at generated_at
        assert!(
            s[0].contains(">12-02<") && !s[0].contains(">12-05<"),
            "{}",
            s[0]
        );
    }

    /// No date label on the x axis runs into the end-of-axis label, whatever day the axis
    /// ends on (the ledger-cbor chart printed "12-0312-05").
    #[test]
    fn date_labels_keep_clear_of_the_end_label() {
        for size in [ChartSize::Wide, ChartSize::Narrow] {
            for (start, end_day) in [("2026-11-12T00:00:00Z", 5), ("2025-12-20T00:00:00Z", 9)] {
                for hour in 0..24 {
                    let mut c = ch("maximise", json!(1.0), json!(1.2), vec![]);
                    c["baseline"]["at"] = json!(start);
                    c["attempts"] = json!([att(start, "baseline", "baseline", json!(1.0), "")]);
                    let at = format!("2026-12-{end_day:02}T{hour:02}:00:00Z");
                    let svg = record_chart(&c, &at, size).unwrap();
                    let svg = svg.as_str();
                    let g = &svg[svg.find("<g class=\"axis\"").unwrap()..];
                    let g = &g[..g.find("</g>").unwrap()];
                    let xs = |anchor: &str| -> Vec<f64> {
                        g.split("<text ")
                            .filter(|t| t.contains(&format!("text-anchor=\"{anchor}\"")))
                            .map(|t| {
                                let v = &t[t.find("x=\"").unwrap() + 3..];
                                v[..v.find('"').unwrap()].parse().unwrap()
                            })
                            .collect()
                    };
                    let end = xs("end");
                    let end_x = end.iter().cloned().fold(f64::MIN, f64::max);
                    let room = if start.starts_with("2025") {
                        120.0
                    } else {
                        64.0
                    };
                    for x in xs("middle") {
                        assert!(end_x - x >= room - 0.11, "{at}: {x} vs {end_x}: {g}");
                    }
                }
            }
        }
    }

    #[test]
    fn ticks_follow_the_1_2_5_rule() {
        let s = Scale::new(&[1.0, 1.3418, 1.3553], 0.18, 0.22);
        assert!(
            [0.1, 0.2, 0.05].iter().any(|k| (s.step - k).abs() < 1e-12),
            "{s:?}"
        );
        assert!(s.lo <= 1.0 && s.hi >= 1.3553);
        assert_eq!(s.label(1.1), "1.1");
        let s = Scale::new(&[5.0], 0.18, 0.22);
        assert!(s.lo < 5.0 && s.hi > 5.0 && s.ok());
    }

    #[test]
    fn hostile_ids_stay_in_titles() {
        let c = ch(
            "maximise",
            json!(1.0),
            json!(2.0),
            vec![
                base_entry(json!(1.0)),
                att(
                    "2026-12-02T00:00:00Z",
                    "pr",
                    "valid_claim_better",
                    json!(1.5),
                    "\"><script>alert(1)</script>",
                ),
            ],
        );
        let s = check(&c);
        assert!(!s[0].contains("<script") && s[0].contains("&lt;script&gt;"));
    }
}
