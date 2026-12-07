//! The challenge page's record chart, as inline SVG built with `html.rs`: a step line of
//! records over time over its area, hollow dots for the other scored attempts, ticks for
//! failed checks, the bar as a dashed line, and the cost per check in ada on the right.
//!
//! Every coordinate is computed here from numbers and printed with one decimal, so the
//! output is deterministic and never holds a data string; text from a submission (ids,
//! logins) reaches only `<title>` elements, through `untrusted_plain`. Values that are not
//! finite and times that do not parse are left out, never drawn as `NaN`. Better is always
//! down, whatever the direction: progress runs down and to the right. The look is `style.css`'s, by class: no presentation attribute.

use serde_json::Value;

use super::html::{el, svg_avatar, text, untrusted_plain, Href, Html};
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
    /// Who made it (a login), for the avatar drawn at it; empty for the baseline.
    by: String,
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
                        by: str_of(&a["by"]).to_string(),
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
                        by: str_of(&a["by"]).to_string(),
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
                            by: str_of(&a["by"]).to_string(),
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
        by: String::new(),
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

/// The time axis: monotone, but not linear. Each gap between consecutive events (the baseline,
/// records, other attempts, failures, the end of the axis) gets a width in proportion to the
/// cube root of its length, so a long quiet stretch is squeezed and a burst of records is
/// spread out, and progress shows through time. A small margin comes before the first event.
#[derive(Debug)]
struct TimeScale {
    /// (time, position from 0), strictly increasing in both.
    knots: Vec<(i64, f64)>,
    /// The position of the end of the axis, after the margin: positive.
    total: f64,
}

impl TimeScale {
    fn new(t0: i64, t1: i64, events: &[i64]) -> TimeScale {
        let mut ts: Vec<i64> = events
            .iter()
            .copied()
            .filter(|t| (t0..=t1).contains(t))
            .chain([t0, t1])
            .collect();
        ts.sort_unstable();
        ts.dedup();
        let span: f64 = ts.windows(2).map(|p| ((p[1] - p[0]) as f64).cbrt()).sum();
        let span = if span > 0.0 { span } else { 1.0 };
        let mut at = span * 0.03;
        let mut knots = vec![(ts[0], at)];
        for p in ts.windows(2) {
            at += ((p[1] - p[0]) as f64).cbrt();
            knots.push((p[1], at));
        }
        TimeScale {
            total: at.max(span * 0.03 + 1.0),
            knots,
        }
    }

    /// Where `t` lies on the axis, 0 (its start) to 1 (its end); outside the events, clamped.
    fn frac(&self, t: i64) -> f64 {
        let k = &self.knots;
        let i = k.partition_point(|(kt, _)| *kt <= t);
        let at = if i == 0 {
            k[0].1
        } else if i == k.len() {
            k[k.len() - 1].1
        } else {
            let ((ta, ua), (tb, ub)) = (k[i - 1], k[i]);
            ua + (ub - ua) * ((t - ta) as f64 / (tb - ta) as f64)
        };
        at / self.total
    }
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
        // The axis starts at 0 when nothing is below it: the padding never makes a negative
        // tick that no score can reach.
        let floor = if lo0 >= 0.0 { 0.0 } else { -f64::MAX };
        let lo = (lo0 - span * pad_lo).max(floor);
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

/// The `[[targets]]` the chart draws as lines: comparable ones (scored as a program is) with a
/// label and a value above 0, within ten times the baseline either way so that one far target
/// does not flatten the records. Each as (label, value), at most three.
fn goals(c: &Value) -> Vec<(String, f64)> {
    let Some(base) = finite(&c["baseline"]["value"]).filter(|b| *b > 0.0) else {
        return Vec::new();
    };
    c["targets"]
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter(|t| t["comparable"] == "comparable")
        .filter_map(|t| {
            let label = str_of(&t["label"])
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let v = finite(&t["value"])?;
            (!label.is_empty() && v > 0.0 && v / base <= 10.0 && base / v <= 10.0)
                .then_some((label, v))
        })
        .take(3)
        .collect()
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
    for (label, v) in goals(c) {
        s.push_str(&format!("; {label}: {}", num::minus(&vt(c, Some(v)))));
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
        ". {n} since the baseline; {better} is better, drawn down."
    ));
    if !is_patch(c) {
        s.push_str(" PR checks are not shown: only decisions on main.");
    } else if series(c, "").is_some_and(|s| s.tries.iter().any(|p| p.claim)) {
        s.push(' ');
        s.push_str(CLAIM_NOTE);
    }
    Some(s)
}

/// The record chart, an image labelled with [`summary`]: an area under a step line through the
/// baseline and each record (a dot per record), hollow dots for other scored attempts, ticks
/// for failures, and the bar to beat as a dashed line while open. With a `[cost]` in lovelace
/// a right-hand axis gives each tick's cost per check in ada (the baseline's cost divided by
/// the score). Styled by classes only (`style.css`): no presentation attribute. None without
/// a baseline.
pub(crate) fn record_chart(c: &Value, generated_at: &str, size: ChartSize) -> Option<Html> {
    let s = series(c, generated_at)?;
    let label = summary(c)?;
    // The baseline's cost per check, when the chart has an ada axis.
    let was = super::data::ada_cost(c).map(|(_, was)| was);
    let (w, h, l, r, top) = match (size, was.is_some()) {
        (ChartSize::Wide, false) => (720.0, 260.0, 64.0, 24.0, 16.0),
        (ChartSize::Wide, true) => (720.0, 260.0, 64.0, 76.0, 16.0),
        (ChartSize::Narrow, false) => (360.0, 240.0, 48.0, 12.0, 14.0),
        (ChartSize::Narrow, true) => (360.0, 240.0, 48.0, 58.0, 14.0),
    };
    let bottom = h - 62.0; // the plot's floor; dates, then the failure band, below it
    let maxi = c["direction"] == "maximise";
    let speedup = vt(c, Some(1.0)).ends_with('×');

    let mut vals: Vec<f64> = s.records.iter().chain(&s.tries).map(|p| p.v).collect();
    vals.extend(s.to_beat.filter(|_| c["state"] != "closed"));
    let goals = goals(c);
    vals.extend(goals.iter().map(|g| g.1));
    let ys = Scale::new(&vals, 0.18, 0.22);
    let y = |v: f64| {
        let f = ys.frac(v);
        top + (if maxi { f } else { 1.0 - f }) * (bottom - top)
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
    let events: Vec<i64> = s
        .records
        .iter()
        .map(|p| p.t)
        .chain(s.tries.iter().map(|p| p.t))
        .chain(s.fails.iter().map(|f| f.0))
        .collect();
    let ts = TimeScale::new(t0, t1, &events);
    let x = |t: i64| l + ts.frac(t) * (w - l - r);
    let (cx, cy) = (|v: f64| coord(v, w), |v: f64| coord(v, h));
    let line = |class: &'static str, x1: f64, x2: f64, y1: f64, y2: f64, body: Html| {
        let mut attrs = vec![
            ("x1", cx(x1)),
            ("x2", cx(x2)),
            ("y1", cy(y1)),
            ("y2", cy(y2)),
        ];
        if !class.is_empty() {
            attrs.insert(0, ("class", class.to_string()));
        }
        let attrs: Vec<(&'static str, &str)> =
            attrs.iter().map(|(k, v)| (*k, v.as_str())).collect();
        el("line", &attrs, body)
    };
    let label_at = |class: &'static str, xx: f64, yy: f64, anchor: &str, words: &str| {
        let (xs, ys) = (cx(xx), cy(yy));
        let mut attrs = vec![
            ("x", xs.as_str()),
            ("y", ys.as_str()),
            ("text-anchor", anchor),
        ];
        if !class.is_empty() {
            attrs.insert(0, ("class", class));
        }
        el("text", &attrs, text(words))
    };

    let mut body = el("title", &[], text(&label));
    // Better is down for both directions (a maximised metric's axis is inverted), so the
    // records step down from the baseline and progress runs down and to the right.
    // Top right: the baseline's label has the top left (the axis starts at 0, so the baseline
    // is often near the top).
    body.push(label_at("better", w - r, top - 4.0, "end", "better ↓"));
    // y grid and labels, and their cost in ada on the right
    let mut grid = Html::default();
    let mut labels = Html::default();
    let mut ada = Html::default();
    for v in ys.ticks() {
        let yy = y(v);
        if !(top - 0.5..=bottom + 0.5).contains(&yy) {
            continue;
        }
        grid.push(line("", l, w - r, yy, yy, Html::default()));
        let t = num::minus(&ys.label(v)) + if speedup { "×" } else { "" };
        labels.push(label_at("", l - 8.0, yy + 4.0, "end", &t));
        if let Some(was) = was.filter(|_| v > 0.0) {
            ada.push(label_at(
                "",
                w - r + 8.0,
                yy + 4.0,
                "start",
                &super::data::ada(was / v),
            ));
        }
    }
    // x: a date every so many days, and the end of the axis
    const DAY: i64 = 86_400;
    let (y0, ..) = num::ymd(t0);
    let (y1, ..) = num::ymd(t1);
    let with_year = y0 != y1;
    // The time scale is not linear, so dates are spaced unevenly: every day (every so many
    // over a long span) is a candidate, and one is drawn only this far from the last drawn.
    let gap = if with_year { 96.0 } else { 70.0 };
    let every = ((t1 - t0) / DAY / 400).max(1);
    let day_text = |t: i64| {
        let (yy, m, d) = num::ymd(t);
        if with_year {
            format!("{yy:04}-{m:02}-{d:02}")
        } else {
            format!("{m:02}-{d:02}")
        }
    };
    let first = t0.div_euclid(DAY) * DAY + DAY;
    // A date label needs this much of the axis left before the end label: its own half
    // width, the end label's whole width and a gap, at the largest size style.css sets the
    // chart's text in (13 px wide, 12 px narrow).
    let room = if with_year { 120.0 } else { 64.0 };
    let mut last_x = f64::NEG_INFINITY;
    for i in 0..400 {
        let dt = first + i * every * DAY;
        if dt >= t1 {
            break;
        }
        let xx = x(dt);
        if xx < l || xx > w - r - room || xx - last_x < gap {
            continue;
        }
        last_x = xx;
        grid.push(line("", xx, xx, bottom, bottom + 4.0, Html::default()));
        labels.push(label_at("", xx, bottom + 16.0, "middle", &day_text(dt)));
    }
    labels.push(label_at("", w - r, bottom + 16.0, "end", &day_text(t1)));
    grid.push(line("", l, w - r, bottom, bottom, Html::default()));
    body.push(el("g", &[("class", "grid")], grid));
    body.push(el("g", &[("class", "axis")], labels));
    if !ada.is_empty() {
        body.push(el("g", &[("class", "axis-ada")], ada));
    }

    // the record step line, extended to the end of the axis, and its area: the ground gained,
    // between the line and the baseline's level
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
    let first_x = s.records.first().map_or(l, |p| x(p.t));
    let base_y = s.records.first().map_or(top, |p| y(p.v));
    let area = format!("{d} V{} H{} Z", cy(base_y), cx(first_x));
    body.push(el(
        "path",
        &[("class", "area"), ("d", &area)],
        Html::default(),
    ));
    body.push(el(
        "path",
        &[
            ("class", "rec-line"),
            ("d", &d),
            // The draw animation's dash is the whole line, however long it is.
            ("pathLength", "1"),
        ],
        Html::default(),
    ));

    // the bar to beat
    if let (Some(t), false) = (s.to_beat, c["state"] == "closed") {
        let ty = y(t);
        let mut g = line("", l, w - r, ty, ty, Html::default());
        if let Some(tt) = num::target_text(c).map(|t| num::minus(&t)) {
            // Under the line (the bar is always better than the record, so below it) and at its
            // start, where the line is still up at the baseline and the newest faces are not.
            g.push(label_at(
                "",
                l + 6.0,
                ty + 14.0,
                "start",
                &format!("bar {tt}"),
            ));
        }
        body.push(el("g", &[("class", "bar-line")], g));
    }

    // the comparable reference points: a dotted line each, its label at the start
    let mut gl = Html::default();
    for (label, v) in &goals {
        let gy = y(*v);
        gl.push(line("", l, w - r, gy, gy, Html::default()));
        // With an ada axis, what one check would cost at that score.
        let mut value = num::minus(&vt(c, Some(*v)));
        if let Some(was) = was {
            value.push_str(&format!(" · {}", super::data::ada(was / v)));
        }
        let words = match size {
            ChartSize::Wide => format!("{label} {value}"),
            ChartSize::Narrow => value,
        };
        gl.push(label_at("", l + 6.0, gy - 6.0, "start", &words));
    }
    if !gl.is_empty() {
        body.push(el("g", &[("class", "goal-line")], gl));
    }

    // labels: the baseline and the standing record at the end of the line, both above it
    // (the line steps down from the baseline; the bar's label is under the bar)
    let (end_x, end_y) = (x(t1), y(last));
    let only_base = s.records.len() == 1;
    let first_pt = &s.records[0];
    let above = |yy: f64| {
        if yy - 18.0 >= top {
            yy - 8.0
        } else {
            yy + 16.0
        }
    };
    if !only_base {
        let words = format!("Baseline {}", vt(c, Some(first_pt.v)));
        let (bx, by) = (x(first_pt.t), y(first_pt.v));
        // Above (the line steps down from it), unless that would cut its text off at the
        // picture's top edge (a baseline at the axis's start): then under the line.
        let ly = if by - 8.0 >= 13.0 {
            by - 8.0
        } else {
            by + 16.0
        };
        body.push(label_at("rec-label", bx, ly, "start", &words));
    }
    let end_word = if only_base {
        "Baseline"
    } else if c["state"] == "closed" {
        "Final record"
    } else {
        "Record"
    };
    let words = format!("{end_word} {}", vt(c, Some(last)));
    body.push(label_at(
        "rec-label rec-now",
        end_x,
        above(end_y),
        "end",
        &words,
    ));

    // points
    let mut pts = Html::default();
    let dot = |class: &'static str, p: &Pt, r: &str| {
        el(
            "circle",
            &[
                ("class", class),
                ("cx", &cx(x(p.t))),
                ("cy", &cy(y(p.v))),
                ("r", r),
            ],
            el("title", &[], untrusted_plain(&p.title)),
        )
    };
    for p in &s.tries {
        let class = if p.claim {
            "pt pt-try pt-claim"
        } else {
            "pt pt-try"
        };
        pts.push(dot(class, p, "3.5"));
    }
    for (i, p) in s.records.iter().enumerate() {
        let class = if i == 0 { "pt pt-base" } else { "pt pt-rec" };
        pts.push(dot(class, p, "4"));
    }
    body.push(el("g", &[("class", "pts")], pts));

    // Who: each person's GitHub avatar, in a ring, under each record (clear of the step down
    // into it) and on each other scored attempt's dot. A login that fails `Href::user`'s
    // rule gets none. The `<title>` is the point's own.
    let mut faces = Html::default();
    let face = |p: &Pt, size: f64, lift: f64, ring: &'static str| {
        let src = Href::avatar(&p.by, 64)?;
        // Under the point, unless that would reach below the plot onto the dates: then
        // above it. A face on its dot (lift 0) stays there.
        let (yv, r) = (y(p.v), size / 2.0 + 2.0);
        let py = if yv + lift + r <= bottom {
            yv + lift
        } else {
            yv - lift
        };
        let (px, py) = (x(p.t), py.clamp(r, h - r));
        let mut g = el(
            "circle",
            &[
                ("class", ring),
                ("cx", &cx(px)),
                ("cy", &cy(py)),
                ("r", &format!("{:.1}", size / 2.0 + 1.5)),
            ],
            Html::default(),
        );
        g.push(svg_avatar(
            &src,
            "av-img",
            px - size / 2.0,
            py - size / 2.0,
            size,
        ));
        g.push(el("title", &[], untrusted_plain(&p.title)));
        Some(el("g", &[], g))
    };
    for p in &s.tries {
        faces.push(face(p, 14.0, 0.0, "av-ring av-try").unwrap_or_default());
    }
    for p in s.records.iter().skip(1) {
        faces.push(face(p, 22.0, 20.0, "av-ring").unwrap_or_default());
    }
    if !faces.is_empty() {
        body.push(el("g", &[], faces));
    }

    // failed checks: ticks in a band under the x axis
    if !s.fails.is_empty() {
        let mut g = Html::default();
        for (t, title) in &s.fails {
            let xx = x(*t);
            g.push(line(
                "",
                xx,
                xx,
                bottom + 26.0,
                bottom + 38.0,
                el("title", &[], untrusted_plain(title)),
            ));
        }
        let words = if is_patch(c) {
            "failed checks"
        } else {
            "rejected on main"
        };
        g.push(label_at("", l, h - 6.0, "start", words));
        body.push(el("g", &[("class", "fails")], g));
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
            for tok in d.split(' ').filter(|t| *t != "Z") {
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

    /// Both sizes: no NaN/inf/undefined, every coordinate inside the viewBox, no attribute
    /// dropped.
    fn check(c: &Value) -> Vec<String> {
        let mut out = Vec::new();
        let _ = crate::pages::html::dropped_attrs();
        CLAMPED.with(|n| n.set(0));
        for svg in [
            record_chart(c, AT, ChartSize::Wide),
            record_chart(c, AT, ChartSize::Narrow),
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

    /// The chart is styled by classes only: no `style`, no presentation attributes; it is an
    /// image with a label; a step line over an area, a dot per record, a dashed bar line; and
    /// a right-hand axis in ₳ when the challenge has a cost in lovelace.
    #[test]
    fn chart_has_no_style_attribute_and_a_role_img_label() {
        let mut c = ch(
            "maximise",
            json!(1.0),
            json!(2.02),
            vec![
                base_entry(json!(1.0)),
                att(
                    "2026-12-02T12:00:00Z",
                    "promotion",
                    "promoted",
                    json!(1.5),
                    "a",
                ),
                att(
                    "2026-12-03T12:00:00Z",
                    "promotion",
                    "promoted",
                    json!(2.0),
                    "b",
                ),
            ],
        );
        for w in check(&c) {
            assert!(!w.contains("style="), "{w}");
            for attr in [
                " fill=\"",
                " stroke=\"",
                " stroke-width=\"",
                " stroke-dasharray=\"",
                " stroke-opacity=\"",
                " font-size=\"",
            ] {
                assert!(!w.contains(attr), "{attr} in {w}");
            }
            assert!(w.starts_with("<svg class=\"chart "), "{w}");
            assert!(
                w.contains(" role=\"img\" aria-label=\"Baseline 1.0000"),
                "{w}"
            );
            assert_eq!(count(&w, "class=\"area\""), 1, "{w}");
            assert_eq!(count(&w, "class=\"rec-line\""), 1, "{w}");
            assert_eq!(count(&w, "class=\"pt pt-rec\""), 2, "{w}");
            assert_eq!(count(&w, "class=\"bar-line\""), 1, "{w}");
            assert!(!w.contains("₳"), "no cost, no ada axis: {w}");
        }
        c["cost"] = json!({"unit": "lovelace", "per": "check", "was": 643118.0, "now": 321559.0});
        for w in check(&c) {
            let ada = &w[w.find("<g class=\"axis-ada\"").expect("an ada axis")..];
            let ada = &ada[..ada.find("</g>").unwrap()];
            // 1× is the baseline's cost, 2× half of it.
            assert!(
                ada.contains(">0.643 ₳<") && ada.contains(">0.322 ₳<"),
                "{ada}"
            );
            assert!(ada.contains("text-anchor=\"start\""), "{ada}");
        }
        // Not lovelace: no ada axis.
        c["cost"]["unit"] = json!("cycles");
        assert!(!check(&c)[0].contains("₳"));
    }

    #[test]
    fn no_baseline_no_chart() {
        let c = ch("maximise", Value::Null, Value::Null, vec![]);
        assert!(record_chart(&c, AT, ChartSize::Wide).is_none());
        assert!(summary(&c).is_none());
        let c = ch("maximise", json!(f64::NAN), json!(1.0), vec![]);
        assert!(record_chart(&c, AT, ChartSize::Wide).is_none());
    }

    /// A comparable reference point within ten times the baseline is a labelled line (its
    /// value only on the narrow chart) and is in the summary; a different-kind one or a far
    /// one is not drawn.
    #[test]
    fn comparable_targets_are_drawn_as_lines() {
        let mut c = ch(
            "maximise",
            json!(1.0),
            json!(1.025),
            vec![base_entry(json!(1.0))],
        );
        c["targets"] = json!([
            {"label": "Fits one transaction", "comparable": "comparable", "value": 4.49},
            {"label": "Builtin", "comparable": "different", "value": 3.0},
            {"label": "Far", "comparable": "comparable", "value": 86.9},
        ]);
        let s = check(&c);
        assert_eq!(count(&s[0], "class=\"goal-line\""), 1, "{}", s[0]);
        assert!(s[0].contains(">Fits one transaction 4.4900<"), "{}", s[0]);
        assert!(
            !s[0].contains("Builtin") && !s[0].contains("Far"),
            "{}",
            s[0]
        );
        assert!(
            s[1].contains(">4.4900<") && !s[1].contains(">Fits one"),
            "{}",
            s[1]
        );
        assert!(summary(&c)
            .unwrap()
            .contains("; Fits one transaction: 4.4900"));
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
        let d = &w[w.find("class=\"rec-line\" d=\"").unwrap() + 21..];
        assert_eq!(count(&d[..d.find('"').unwrap()], "V"), 1);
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
        // The claim (erin's), in the wide and the narrow chart, is dashed; every dashed dot's
        // tooltip says claim, and every claim tooltip is on a dashed dot.
        assert_eq!(page.matches("pt-claim").count(), 2);
        for dot in page
            .split("<circle ")
            .skip(1)
            .filter(|d| !d.starts_with("class=\"av-ring"))
        {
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

    /// A record at the bottom of the plot keeps its face off the dates, and a baseline at the
    /// top keeps its label inside the picture.
    #[test]
    fn faces_and_labels_stay_off_the_edges() {
        let c = ch(
            "minimise",
            json!(100.0),
            json!(9.0),
            vec![
                base_entry(json!(100.0)),
                att(
                    "2026-12-02T00:00:00Z",
                    "promotion",
                    "promoted",
                    json!(10.0),
                    "a",
                ),
            ],
        );
        for svg in check(&c) {
            let h: f64 = if svg.contains("chart-wide") {
                260.0
            } else {
                240.0
            };
            let bottom = h - 62.0;
            let i = svg.find("class=\"av-ring\"").expect("a face");
            let rest = &svg[i..];
            let num = |k: &str| -> f64 {
                let j = rest.find(k).unwrap() + k.len();
                rest[j..j + rest[j..].find('"').unwrap()].parse().unwrap()
            };
            assert!(num("cy=\"") + num(" r=\"") <= bottom + 0.5, "{svg}");
        }
        let c = ch(
            "maximise",
            json!(0.0),
            json!(2.0),
            vec![
                base_entry(json!(0.0)),
                att(
                    "2026-12-02T00:00:00Z",
                    "promotion",
                    "promoted",
                    json!(1.0),
                    "a",
                ),
            ],
        );
        for svg in check(&c) {
            let i = svg.find("\"start\">Baseline ").unwrap();
            let tag = &svg[svg[..i].rfind("<text").unwrap()..i];
            let j = tag.find(" y=\"").unwrap() + 4;
            let y: f64 = tag[j..j + tag[j..].find('"').unwrap()].parse().unwrap();
            assert!(y >= 13.0, "{tag}");
        }
    }

    /// The time axis squeezes a long quiet stretch and spreads a burst, and never runs back.
    #[test]
    fn time_scale_squeezes_quiet_stretches() {
        const H: i64 = 3_600;
        // a day of nothing, then four records an hour apart
        let ev = [0, 24 * H, 25 * H, 26 * H, 27 * H];
        let ts = TimeScale::new(0, 28 * H, &ev);
        let quiet = ts.frac(24 * H) - ts.frac(0);
        let busy = ts.frac(28 * H) - ts.frac(24 * H);
        // linear would give the quiet day 24/28 of the axis
        assert!(quiet < 0.5 && busy > 0.4, "{quiet} {busy}");
        assert!(ts.frac(0) > 0.0 && (ts.frac(28 * H) - 1.0).abs() < 1e-9);
        let mut prev = -1.0;
        for t in (-H..30 * H).step_by(600) {
            let f = ts.frac(t);
            assert!(
                f.is_finite() && (0.0..=1.0).contains(&f) && f >= prev,
                "{t} {f}"
            );
            prev = f;
        }
        // one instant only
        let one = TimeScale::new(5, 5 + 86_400, &[5, 5]);
        assert!(one.frac(5) < one.frac(5 + 86_400));
    }

    #[test]
    fn better_is_down_when_lower_is_better() {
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
            cy(&s[0], "pt pt-rec") > cy(&s[0], "pt pt-base"),
            "a lower record sits lower"
        );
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
        assert!(!s[0].contains("bar ") && !s[1].contains("bar "));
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
