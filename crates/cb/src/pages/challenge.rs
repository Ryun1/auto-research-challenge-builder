//! A challenge's page (`<slug>/index.html`), plain language first: the hero (what it is, in
//! the challenge's own words, and its diagram), where it stands (the cost per check, the
//! score, the record holder and the bar), the progress chart, the room left in a transaction,
//! the records and how to enter. The detail that used to follow (every attempt, the lineage,
//! the measured values, how it is judged) stays in `challenges.json` and `results.jsonl`; How
//! it works says how an entry is judged (`judging.rs`).
//!
//! Every string from a submission (login, model, summary) goes in through `untrusted`;
//! repository text (`context.toml`'s display fields) through `untrusted_plain`; links only
//! through `Href`: a diff path the data layer wrote, a pull request's number. No class or id
//! is derived from data. The diagram's terminal holds `context.toml`'s `diagram`, which
//! `context::Context` has already checked (printable characters and box drawing only).

use serde_json::Value;

use super::art;
use super::chart::{self, ChartSize};
use super::config::SiteConfig;
use super::data::{ada, ada_cost};
use super::html::{
    a, a_attrs, avatar, caption, el, stack_cell, stack_col, stack_row, stack_row_head, stack_table,
    text, untrusted, untrusted_plain, wrapped_table, Href, Html,
};
use super::hub::{self, has_record, holder, mini, pill, time_html, times, NO_ONE_YET};
use super::num;
use crate::patch::strip_invisible;

/// The page sits one directory down: `<slug>/index.html`.
const DEPTH: usize = 1;

/// How many records show before "Show all N records".
const RECORDS_SHOWN: usize = 5;

fn str_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn finite(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}

fn arr(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// A non-blank string, else None.
fn set(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.trim().is_empty())
}

fn section(id: &'static str, heading: &str, body: Html) -> Html {
    let mut inner = el("h2", &[], text(heading));
    inner.push(body);
    el("section", &[("id", id)], inner)
}

fn dl_row(term: &str, def: Html) -> Html {
    let mut row = el("dt", &[], text(term));
    row.push(el("dd", &[], def));
    row
}

fn td(body: Html) -> Html {
    el("td", &[], body)
}

fn thead(cols: &[&str]) -> Html {
    let ths = Html::concat(cols.iter().map(|c| el("th", &[("scope", "col")], text(c))));
    el("thead", &[], el("tr", &[], ths))
}

/// The metric in words: its label from `context.metrics`, else its key.
pub(crate) fn metric_label(c: &Value) -> String {
    let key = str_of(&c["metric"]);
    arr(&c["context"]["metrics"])
        .iter()
        .find(|m| m["key"] == key)
        .and_then(|m| set(&m["label"]))
        .unwrap_or(key)
        .to_string()
}

pub(crate) fn better_words(c: &Value) -> &'static str {
    if c["direction"] == "maximise" {
        "higher is better"
    } else {
        "lower is better"
    }
}

/// The attempt that set the standing record (newest first): the record's submission, else
/// (in place) the promoted entry at the record's time, which must be a non-empty string.
fn record_entry(c: &Value) -> Option<&Value> {
    if num::record_is_baseline(c) {
        return None;
    }
    let rec = &c["record"];
    let id = str_of(&rec["submission"]);
    let at = str_of(&rec["at"]);
    if id.is_empty() && at.is_empty() {
        return None;
    }
    arr(&c["attempts"]).iter().find(|a| {
        a["status"] == "promoted"
            && if id.is_empty() {
                a["at"] == at
            } else {
                a["submission"] == id
            }
    })
}

/// `value_text` with U+2212 for minus, as the page prints numbers.
fn vt(c: &Value, v: Option<f64>) -> String {
    num::minus(&num::value_text(c, v))
}

/// The challenge's display title: `display.title`, else its title, else its slug.
fn title(c: &Value) -> &str {
    set(&c["display"]["title"])
        .or_else(|| set(&c["title"]))
        .unwrap_or_else(|| str_of(&c["slug"]))
}

/// What one unit of the cost is, `[cost].per` ("signature check"), else "check".
fn per(c: &Value) -> Html {
    set(&c["cost"]["per"]).map_or_else(|| text("check"), untrusted_plain)
}

/// The promoted entries, newest first (as the attempts are listed).
fn records(c: &Value) -> Vec<&Value> {
    arr(&c["attempts"])
        .iter()
        .filter(|a| a["status"] == "promoted")
        .collect()
}

/// `1 record`, `6 records`.
fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// `#hero`: the state and the parameters, the headline (the page's one `<h1>`), the plain
/// paragraphs and two buttons; beside them the board (how many times cheaper, the record
/// holder, the bar); under both, the progress chart. Without `display.plain` the README's
/// summary stands in.
fn hero(c: &Value, generated_at: &str) -> Html {
    let state = str_of(&c["state"]);
    let crumb_href = Href::internal("index.html", DEPTH);
    let mut copy = el(
        "p",
        &[("class", "crumb")],
        Html::concat([
            a(crumb_href.as_ref(), text("Challenges")),
            text(" / "),
            untrusted_plain(title(c)),
        ]),
    );
    let mut eyebrow = match state {
        "open" => pill("pill open", text("Open")),
        "pending" => pill("pill", text("Opening")),
        _ => pill("pill", text("Closed")),
    };
    if let Some(p) = set(&c["display"]["params"]) {
        eyebrow.push(text(" "));
        eyebrow.push(el("span", &[("class", "params")], untrusted_plain(p)));
    }
    copy.push(el("p", &[("class", "eyebrow")], eyebrow));
    let headline = set(&c["display"]["headline"])
        .or_else(|| set(&c["context"]["one_line"]))
        .unwrap_or_else(|| title(c));
    copy.push(el("h1", &[], untrusted_plain(headline)));
    let plain: Vec<&str> = arr(&c["display"]["plain"]).iter().filter_map(set).collect();
    if plain.is_empty() {
        if let Some(s) = set(&c["summary"]) {
            copy.push(el("p", &[], untrusted_plain(s)));
        }
    }
    for p in plain {
        copy.push(el("p", &[], untrusted_plain(p)));
    }
    let (target, label) = if state == "closed" {
        ("records", "See the records")
    } else {
        ("enter", "Enter this challenge →")
    };
    let mut buttons = a_attrs(
        Some(&Href::fragment(target)),
        &[("class", "button")],
        text(label),
    );
    buttons.push(a_attrs(
        Href::internal("how/index.html", DEPTH).as_ref(),
        &[("class", "button outline")],
        text("How it works"),
    ));
    copy.push(el("p", &[("class", "buttons")], buttons));
    let mut hero = el("div", &[], copy);
    if let Some(b) = board(c) {
        hero.push(b);
    }
    if let Some(p) = progress(c, generated_at) {
        hero.push(p);
    }
    el("section", &[("id", "hero"), ("class", "hero")], hero)
}

/// One stat of `#stands`: its name, its value and a line under it.
fn stat(value_class: &'static str, key: &str, value: Html, sub: Html) -> Html {
    let mut body = el("dt", &[], text(key));
    body.push(el("dd", &[("class", value_class)], value));
    body.push(el("dd", &[("class", "s")], sub));
    el("div", &[("class", "stat")], body)
}

/// The sentence that opens `#stands`: what one check costs now and what it cost at the start
/// (with a `[cost]` in lovelace), else the record against the baseline; "No one has beaten
/// the starting program yet" while only the baseline stands; the closed and pending states.
fn stands_lead(c: &Value) -> Html {
    let state = str_of(&c["state"]);
    let base = finite(&c["baseline"]["value"]);
    let rec = finite(&c["record"]["value"]).filter(|_| has_record(c));
    if state == "pending" || base.is_none() {
        return text(if state == "closed" {
            "Closed without a result."
        } else {
            "The bar is set by the first run on main."
        });
    }
    let closed = state == "closed";
    let mut lead = text(if closed { "Closed. " } else { "" });
    match (rec, ada_cost(c)) {
        (Some(_), Some((now, was))) => {
            lead.push(text("One "));
            lead.push(per(c));
            lead.push(text(&format!(
                " now costs {}, down from {}. That's {} cheaper than where we started.",
                ada(now),
                ada(was),
                times(was / now)
            )));
        }
        (Some(v), None) => {
            let word = if closed {
                "The final record is"
            } else {
                "The record is"
            };
            lead.push(text(&format!(
                "{word} {}, {} on the starting program's {}.",
                vt(c, Some(v)),
                num::gain_text(c, v, base.unwrap_or(v)),
                vt(c, base)
            )));
        }
        (None, _) if closed => {
            lead.push(text(&format!(
                "No record was set; the baseline was {}.",
                vt(c, base)
            )));
        }
        (None, cost) => {
            lead.push(text(&format!("{NO_ONE_YET}.")));
            if let Some((_, was)) = cost {
                lead.push(text(" One "));
                lead.push(per(c));
                lead.push(text(&format!(" costs {}.", ada(was))));
            }
        }
    }
    lead
}

/// A person: their GitHub avatar (when the login passes `Href::user`'s rule) and their login,
/// crowned (`♛`) when they hold the record.
pub(crate) fn person(login: &str, crowned: bool) -> Html {
    let mut h = Html::default();
    if let Some(src) = Href::avatar(login, 64) {
        h.push(avatar(&src, "av", 24));
    }
    if crowned {
        h.push(text("♛ "));
    }
    h.push(untrusted(login));
    h
}

/// The board beside the hero's words (`#stands`): the standing result as one big figure, then
/// the record holder and the bar to take the crown (while open). With a `[cost]` in lovelace
/// the figure is what one check costs now ("0.185 ₳ per signature check"), and with a record
/// how many times cheaper, nearly as big ("3.48× cheaper"), and the cost at the start under
/// it ("was 0.643 ₳"); without a `[cost]`, the score. None while pending or without a baseline
/// (the lead sentence says why).
fn board(c: &Value) -> Option<Html> {
    let state = str_of(&c["state"]);
    let base = finite(&c["baseline"]["value"]);
    let mut body = Html::default();
    if state == "pending" || base.is_none() {
        body.push(el("p", &[("class", "lead")], stands_lead(c)));
        return Some(el("div", &[("id", "stands"), ("class", "board")], body));
    }
    let rec = finite(&c["record"]["value"]).filter(|_| has_record(c));
    // The big figure, and under it the plain sentence (`stands_lead`) unless there is a
    // record under a `[cost]`: then how many times cheaper, big, and the cost at the start.
    let (big, unit, cheaper, sub) = match (rec, ada_cost(c)) {
        (Some(_), Some((now, was))) => {
            let mut unit = text("per ");
            unit.push(per(c));
            let cheaper = format!("{} cheaper", times(was / now));
            (
                ada(now),
                unit,
                Some(cheaper),
                text(&format!("was {}", ada(was))),
            )
        }
        (None, Some((_, was))) => {
            let mut unit = text("per ");
            unit.push(per(c));
            (ada(was), unit, None, stands_lead(c))
        }
        (v, None) => {
            let mut unit = untrusted_plain(&metric_label(c));
            unit.push(text(&format!(", {}", better_words(c))));
            (vt(c, v.or(base)), unit, None, stands_lead(c))
        }
    };
    // A short unit ("cheaper", "per signature check") sits beside the figure; a metric's
    // label goes under it.
    let unit_class = if ada_cost(c).is_some() {
        "big-u"
    } else {
        "big-u big-label"
    };
    let mut fig = el("span", &[("class", "big-n")], text(&big));
    if !unit.is_empty() {
        fig.push(text(" "));
        fig.push(el("span", &[("class", unit_class)], unit));
    }
    body.push(el("p", &[("class", "big")], fig));
    if let Some(x) = cheaper {
        body.push(el("p", &[("class", "big-x")], text(&x)));
    }
    body.push(el("p", &[("class", "big-sub")], sub));
    let mut stats = Html::default();
    let (who, since) = match holder(c) {
        Some(login) => {
            let mut since = text("since ");
            since.push(time_html(str_of(&c["record"]["at"])));
            (person(login, true), since)
        }
        None if has_record(c) => (text("–"), time_html(str_of(&c["record"]["at"]))),
        None => (text("No one yet"), text("the starting program holds")),
    };
    stats.push(stat("v-holder", "Record holder", who, since));
    if state != "closed" {
        if let Some(t) = num::target_text(c) {
            stats.push(stat(
                "v-take",
                "To take the crown",
                text(&num::minus(&t)),
                text(&num::min_step(c)),
            ));
        }
    }
    body.push(el("dl", &[("class", "stats")], stats));
    if state != "closed" {
        if let Some(note) = num::paired_bar_note(c) {
            body.push(el("p", &[("class", "note")], text(&note)));
        }
    }
    let right = format!(
        "{} · {}",
        count(hub::people(c), "person", "people"),
        count(records(c).len(), "record", "records")
    );
    body.push(el("p", &[("class", "board-count")], text(&right)));
    Some(el("div", &[("id", "stands"), ("class", "board")], body))
}

/// `#progress`, under the hero's words and board: the chart at both sizes (each person's
/// avatar at their points) and the same facts as a sentence. None without a baseline.
fn progress(c: &Value, generated_at: &str) -> Option<Html> {
    let wide = chart::record_chart(c, generated_at, ChartSize::Wide)?;
    let narrow = chart::record_chart(c, generated_at, ChartSize::Narrow)?;
    let note = chart::summary(c)?;
    let mut body = el("h2", &[("class", "vh")], text("Progress"));
    body.push(wide);
    body.push(narrow);
    body.push(el("p", &[("class", "chart-note")], text(&note)));
    Some(el(
        "div",
        &[("id", "progress"), ("class", "hero-chart")],
        body,
    ))
}

/// `#about`, "About <name>": the diagram in a terminal window over a faceted mesh, with its
/// caption, and `[[links]]` as "Learn more" (the standard, the CIP, the reference
/// implementation). None with neither.
fn about_section(c: &Value) -> Option<Html> {
    let mut art_box = Html::default();
    if let Some(diagram) = c["display"]["diagram"].as_str() {
        // `context::Context` refuses invisible characters in these; dropped again here, as the
        // terminal takes its text as it is.
        let lines: Vec<(&'static str, String)> = diagram
            .trim_matches('\n')
            .lines()
            .map(|l| ("", strip_invisible(l)))
            .collect();
        let name = strip_invisible(set(&c["display"]["diagram_title"]).unwrap_or("diagram.txt"));
        let seed = art::seed(&format!("challenge {}", str_of(&c["slug"])));
        let mut art = art::mesh(500, 360, 9, 6, seed, art::Mode::Fill, "diagmesh");
        art.push(art::term(&name, &lines, false));
        if let Some(cap) = set(&c["display"]["diagram_caption"]) {
            art.push(el("p", &[("class", "diagcap")], untrusted_plain(cap)));
        }
        art_box = el("div", &[("class", "art diagram")], art);
    }
    let links: Vec<Html> = arr(&c["display"]["links"])
        .iter()
        .filter_map(|l| {
            let href = Href::external(str_of(&l["url"]))?;
            let label = set(&l["label"])?;
            let mut li = a(Some(&href), untrusted_plain(label));
            if let Some(n) = set(&l["note"]) {
                li.push(el("span", &[("class", "mini")], untrusted_plain(n)));
            }
            Some(el("li", &[], li))
        })
        .collect();
    if art_box.is_empty() && links.is_empty() {
        return None;
    }
    let mut body = Html::default();
    if !links.is_empty() {
        let mut more = el("h3", &[], text("Learn more"));
        more.push(el("ul", &[("class", "links")], Html::concat(links)));
        body.push(el("div", &[], more));
    }
    body.push(art_box);
    // The name is repository text: through `untrusted_plain`, never `text`.
    let mut h2 = text("About ");
    h2.push(untrusted_plain(super::data::display_name(c)));
    let mut sec = el("div", &[("class", "head")], el("h2", &[], h2));
    sec.push(el("div", &[("class", "about")], body));
    Some(el("section", &[("id", "about")], sec))
}

/// A share of a transaction's limit in words: `38%`, `under 1%`.
fn share(v: f64, limit: f64) -> String {
    let p = v / limit * 100.0;
    if p > 0.0 && p < 0.5 {
        "under 1%".into()
    } else {
        format!("{p:.0}%")
    }
}

/// A width in the budget bar's 1000-unit viewBox.
fn bar_width(v: f64, limit: f64) -> String {
    format!("{:.1}", (v / limit * 1000.0).clamp(0.0, 1000.0))
}

/// `#budget`, "Room left in a transaction": per `[[budget]]` entry with a limit and a value
/// now, its share in words ("Compute 38% of a transaction (was 39%)") and a bar of three
/// `rect`s, their widths attributes out of 1000: the limit, where it started, now. None
/// without one such entry.
fn budget_section(c: &Value) -> Option<Html> {
    let rows: Vec<Html> = arr(&c["budget"])
        .iter()
        .filter_map(|r| {
            let label = set(&r["label"]).or_else(|| set(&r["key"]))?;
            let limit = finite(&r["limit"]).filter(|l| *l > 0.0)?;
            let now = finite(&r["now"])?;
            let started = finite(&r["started"]);
            let mut pct = text(&share(now, limit));
            if let Some(s) = started.filter(|s| share(*s, limit) != share(now, limit)) {
                pct.push(text(" "));
                pct.push(el(
                    "span",
                    &[("class", "was")],
                    text(&format!("(was {})", share(s, limit))),
                ));
            }
            let rect = |class: &'static str, y: &str, h: &str, w: String| {
                el(
                    "rect",
                    &[
                        ("class", class),
                        ("x", "0"),
                        ("y", y),
                        ("width", &w),
                        ("height", h),
                    ],
                    Html::default(),
                )
            };
            let bars = Html::concat([
                rect("b-lim", "0", "12", "1000.0".into()),
                rect(
                    "b-was",
                    "0",
                    "12",
                    started.map_or("0.0".into(), |s| bar_width(s, limit)),
                ),
                rect("b-now", "3", "6", bar_width(now, limit)),
            ]);
            let svg = el(
                "svg",
                &[
                    ("class", "budget-bar"),
                    ("aria-hidden", "true"),
                    ("focusable", "false"),
                    ("viewBox", "0 0 1000 12"),
                    ("preserveAspectRatio", "none"),
                ],
                bars,
            );
            // One line each: the label, the bar, the share.
            let mut li = el("b", &[], untrusted_plain(label));
            li.push(svg);
            li.push(el("span", &[("class", "b-pct")], pct));
            Some(el("li", &[], li))
        })
        .collect();
    if rows.is_empty() {
        return None;
    }
    let mut lead = text("How much of a transaction's fixed allowance one ");
    lead.push(per(c));
    lead.push(text(
        " takes. The less it takes, the more is left for everything else.",
    ));
    let mut body = el("p", &[("class", "note")], lead);
    body.push(el("ul", &[("class", "budget")], Html::concat(rows)));
    let key = |class: &'static str, word: &str| {
        let mut li = el("span", &[("class", class)], Html::default());
        li.push(text(word));
        el("li", &[], li)
    };
    let legend = el(
        "ul",
        &[("class", "legend"), ("aria-hidden", "true")],
        Html::concat([
            key("key key-now", "Now"),
            key("key key-was", "Start"),
            key("key key-lim", "Limit"),
        ]),
    );
    Some(hub::section(
        "budget",
        "Room left in a transaction",
        Some(legend),
        body,
    ))
}

const RECORD_COLS: [&str; 5] = ["Who", "What they changed", "Result", "When", "Links"];

/// One record's row: who (♛ on the holder) and with which model, what they changed, the score
/// and its cost per check, when, and links to its pull request and its patch.
fn record_row(c: &Value, r: &Value, crowned: bool, repo: Option<&super::html::Repo>) -> Html {
    let by = set(&r["by"]);
    let mut who = match by {
        Some(b) if crowned => el("span", &[("class", "crown who")], person(b, true)),
        Some(b) => el("b", &[("class", "who")], person(b, false)),
        None => text("–"),
    };
    if let Some(m) = set(&r["model"]) {
        let mut with = text("with ");
        with.push(untrusted(m));
        who.push(mini(with));
    }
    let what = set(&r["summary"]).map_or_else(|| text("–"), untrusted);
    let v = finite(&r["value"]);
    let score_text = num::minus(&num::value_by_bar(c, v));
    // With a `[cost]`: the cost per check, then how many times cheaper and the score under it.
    let mut score = match (ada_cost(c), v.filter(|v| *v > 0.0)) {
        (Some((_, was)), Some(v)) => {
            let mut s = el(
                "b",
                &[("class", "now")],
                text(&format!("{} per check", ada(was / v))),
            );
            s.push(mini(text(&format!(
                "{} cheaper · score {score_text}",
                times(v)
            ))));
            s
        }
        _ => text(&score_text),
    };
    if score.is_empty() {
        score = text("–");
    }
    let mut links = Vec::new();
    let page = r["diff"]
        .as_str()
        .and_then(|d| super::submission::page_path(str_of(&c["slug"]), d))
        .and_then(|p| Href::internal(&p, DEPTH));
    if let Some(h) = &page {
        links.push(a(Some(h), text("See the changes")));
    }
    if let (Some(repo), Some(n)) = (repo, r["pr"].as_u64()) {
        links.push(a(Some(&Href::pr(repo, n)), text(&format!("PR #{n}"))));
    }
    if page.is_none() {
        if let Some(h) = r["diff"].as_str().and_then(|d| Href::internal(d, DEPTH)) {
            links.push(a(Some(&h), text("Patch")));
        }
    }
    let links = if links.is_empty() {
        text("–")
    } else {
        // One span: a phone's stacked cell is a grid, which would put the " · " on a line
        // of its own.
        let joined = Html::concat(links.into_iter().enumerate().map(|(i, l)| {
            if i == 0 {
                l
            } else {
                Html::concat([text(" · "), l])
            }
        }));
        el("span", &[], joined)
    };
    // Who is the row's header; one block each, so a phone's stacked cell keeps its lines.
    let mut cells = stack_row_head(el("div", &[], who));
    cells.push(stack_cell("What they changed", "", what));
    cells.push(stack_cell("Result", "num", el("div", &[], score)));
    cells.push(stack_cell("When", "", time_html(str_of(&r["at"]))));
    cells.push(stack_cell("Links", "", links));
    stack_row(&[], cells)
}

/// A records table of `rows`, captioned `name`.
fn records_table(name: &str, rows: Html) -> Html {
    let cols = Html::concat(RECORD_COLS.iter().map(|c| stack_col(text(c))));
    stack_table("records", caption(text(name), false), cols, rows)
}

/// `#records`: every record, newest first, the first five shown and the rest in a
/// `<details>` "Show all N records"; then the open pull requests (`enhance.js` lists them
/// from the deploy's `state.json`, under a static link to GitHub).
fn records_section(c: &Value, cfg: &SiteConfig) -> Html {
    let repo = public_repo(cfg);
    let recs = records(c);
    let crowned = has_record(c).then(|| record_entry(c)).flatten();
    let mut body = if recs.is_empty() {
        let words = match str_of(&c["state"]) {
            "pending" => "No records yet: the bar is set by the first run on main.".to_string(),
            "closed" => "No record was set.".to_string(),
            _ => match num::step_pct(c["min_improvement_bips"].as_u64().unwrap_or(0)) {
                Some(p) => format!("The starting program still holds. The first valid entry that beats it by {p} takes the crown."),
                None => "The starting program still holds. The first valid entry that beats it takes the crown.".to_string(),
            },
        };
        el("p", &[("class", "empty")], text(&words))
    } else {
        let row = |r: &&Value| {
            let crown = crowned.is_some_and(|e| std::ptr::eq(e, *r));
            record_row(c, r, crown, repo.as_ref().map(|(r, _)| r))
        };
        let (shown, more) = recs.split_at(recs.len().min(RECORDS_SHOWN));
        let mut body = records_table("Records, newest first", Html::concat(shown.iter().map(row)));
        if !more.is_empty() {
            let mut d = el(
                "summary",
                &[],
                text(&format!("Show all {} records", recs.len())),
            );
            d.push(records_table(
                "Earlier records",
                Html::concat(more.iter().map(row)),
            ));
            body.push(el("details", &[("class", "more")], d));
        }
        body
    };
    // The open pull requests: a static link, and enhance.js's list from state.json. Mounted
    // only for a public repository: a private one's pull requests are not published. The
    // repository a listed pull request must belong to is the one this page's own GitHub
    // links use (site.toml, checked), never anything state.json says.
    let pulls = repo
        .as_ref()
        .and_then(|(_, r)| Href::github(&format!("https://github.com/{r}/pulls")))
        .map(|h| el("p", &[], a(Some(&h), text("Open pull requests on GitHub"))))
        .unwrap_or_default();
    let slug = str_of(&c["slug"]);
    let mut box_attrs: Vec<(&'static str, &str)> = vec![("id", "open-prs")];
    if cfg.public_repo && crate::challenge::is_slug(slug) {
        box_attrs.push(("data-slug", slug));
        if let Some((_, r)) = &repo {
            box_attrs.push(("data-repo", r));
        }
    }
    body.push(el("div", &box_attrs, pulls));
    hub::section("records", "Records", None, body)
}

/// The `<main>` of a challenge's page, in order: `#hero` (holding `#stands` and, with a
/// baseline, `#progress`), `#records` right under the chart, `#budget` (with a
/// `[[budget]]`), `#enter` and `#about` (with a diagram or links). The progress chart's
/// time axis ends at `generated_at`; `base_url` (where the site is served) is printed in the
/// agent line of `#enter`.
pub(crate) fn challenge_page(
    c: &Value,
    _data: &Value,
    cfg: &SiteConfig,
    generated_at: &str,
    base_url: &str,
) -> Html {
    let mut main = hero(c, generated_at);
    main.push(records_section(c, cfg));
    if let Some(b) = budget_section(c) {
        main.push(b);
    }
    main.push(enter_section(c, cfg, base_url));
    if let Some(a) = about_section(c) {
        main.push(a);
    }
    main
}

// ---- Enter (every mode until the generated prompt replaces it), and the parts the research
// page still shows: what is not checked, why it matters, reference points and the data. ----
//
// Repository text (PROMPT.md, SUBMITTING.md steps, context.toml, targets, THREAT_MODEL.md)
// goes in through `text`/`untrusted_plain`.

use super::brief;
use super::html::Repo;
use super::prompt;

/// Text with `code` spans between backticks, as `brief::limit_rows` writes them.
pub(crate) fn code_text(s: &str) -> Html {
    Html::concat(s.split('`').enumerate().map(|(i, part)| {
        if i % 2 == 1 {
            el("code", &[], text(part))
        } else {
            text(part)
        }
    }))
}

/// The repository, when the site may link to it.
pub(crate) fn public_repo(cfg: &SiteConfig) -> Option<(Repo, &str)> {
    let r = cfg.repo.as_deref().filter(|_| cfg.public_repo)?;
    Some((Repo::parse(r)?, r))
}

/// `<button class="copy" data-copy="…" hidden>`: Task 12's script shows it and copies `target`.
pub(crate) fn copy_button(target: &str, label: &str) -> Html {
    el(
        "button",
        &[
            ("type", "button"),
            ("class", "copy"),
            ("data-copy", target),
            ("hidden", ""),
        ],
        text(label),
    )
}

/// The lead sentence of `#enter`, as the old page's `enter()` wrote it.
fn enter_lead(c: &Value) -> Html {
    let slug = str_of(&c["slug"]);
    if c["type"] == "research" {
        let mut lead = text("Open a pull request that adds one directory under ");
        lead.push(el(
            "code",
            &[],
            text(&format!("challenges/{slug}/submissions/")),
        ));
        lead.push(text(". CI judges it and comments the result on the PR."));
        return el("p", &[("class", "enter-lead")], lead);
    }
    // In place (patch mode has `patch_enter`).
    let mut lead = text("Open a pull request that changes only ");
    for (i, e) in arr(&c["editable"])
        .iter()
        .filter_map(Value::as_str)
        .enumerate()
    {
        if i > 0 {
            lead.push(text(", "));
        }
        lead.push(el("code", &[], text(&format!("challenges/{slug}/{e}"))));
    }
    lead.push(text(". CI scores it and comments the result on the PR."));
    el("p", &[("class", "enter-lead")], lead)
}

/// The `SUBMITTING.md` steps, each split into a head and a body at its first `. ` as before.
fn steps_list(c: &Value) -> Option<Html> {
    let steps: Vec<&str> = arr(&c["submit_steps"])
        .iter()
        .filter_map(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .collect();
    if steps.is_empty() {
        return None;
    }
    let items = steps.iter().map(|t| {
        let body = match t.find(". ").filter(|&i| i > 0 && i < 80) {
            Some(i) => {
                let mut b = el("span", &[("class", "step-head")], text(&t[..=i]));
                b.push(text(" "));
                b.push(el("span", &[("class", "step-body")], text(&t[i + 2..])));
                b
            }
            None => el("span", &[("class", "step-head")], text(t)),
        };
        el("li", &[], body)
    });
    Some(el("ol", &[("class", "steps")], Html::concat(items)))
}

/// `#limits`: what a submission must stay within, as a `<dl>`.
fn limits_html(c: &Value) -> Option<Html> {
    let rows = brief::limit_rows(c);
    if rows.is_empty() {
        return None;
    }
    let dl = Html::concat(
        rows.into_iter()
            .map(|(term, value)| dl_row(term, code_text(&value))),
    );
    let mut h = el("h3", &[("id", "limits")], text("Limits"));
    h.push(el("dl", &[("class", "limits")], dl));
    Some(h)
}

/// The note on a challenge no run on main has scored yet.
const PENDING_NOTE: &str =
    "No baseline has been scored yet: the bar is set by the first run on main.";

/// `#enter` of an open or pending patch-mode challenge: the generated prompt with its copy
/// button, the "By hand" commands in a `<details>`, the rules briefly, and where to read more.
fn patch_enter(c: &Value, cfg: &SiteConfig, agent_prompt: &str, lines: &[String]) -> Html {
    let slug = str_of(&c["slug"]);
    let mut body = el(
        "p",
        &[("class", "enter-lead")],
        text("Copy this into Claude Code, Codex or any coding agent. It sets everything up and checks each attempt with the real judge before anything is sent."),
    );
    if c["state"] == "pending" {
        body.push(el("p", &[("class", "enter-note")], text(PENDING_NOTE)));
    }
    // The generated prompt says so already; an `agent_prompt` of the maintainer's may not.
    if !cfg.public_repo && !agent_prompt.contains(brief::PRIVATE_REPO) {
        body.push(el(
            "p",
            &[("class", "enter-note")],
            text(brief::PRIVATE_REPO),
        ));
    }
    let id = format!("prompt-{slug}");
    body.push(el(
        "pre",
        &[("class", "code"), ("id", &id), ("tabindex", "0")],
        text(agent_prompt),
    ));
    body.push(copy_button(&id, "Copy prompt"));

    let mut hand = el("summary", &[], text("By hand"));
    let lead = format!(
        "You'll need git, the GitHub CLI (signed in) and Rust. {}",
        prompt::where_to_run(cfg, prompt::Audience::Page)
    );
    hand.push(el("p", &[], code_text(&lead)));
    let id = format!("byhand-{slug}");
    hand.push(el(
        "pre",
        &[("class", "code"), ("id", &id), ("tabindex", "0")],
        text(&lines.join("\n")),
    ));
    hand.push(copy_button(&id, "Copy commands"));
    hand.push(el(
        "p",
        &[],
        code_text(&format!(
            "Edit the files in `work/{slug}/` and check each change with `cb score {slug}`. `cb submit` scores your work again, commits the patch and opens the pull request; it also takes `--model \"…\"` and `--harness \"…\"`, the AI model and the tool you used, which are published as written: use the names their makers use in public, such as `Claude Opus 5.5` and `Claude Code`. {}",
            prompt::next_attempt(slug)
        )),
    ));
    body.push(el("details", &[("class", "byhand")], hand));

    let rules: Vec<&str> = arr(&c["display"]["rules"])
        .iter()
        .filter_map(Value::as_str)
        .filter(|r| !r.trim().is_empty())
        .collect();
    if !rules.is_empty() {
        body.push(el("h3", &[], text("The rules, briefly")));
        body.push(el(
            "ul",
            &[("class", "rules")],
            Html::concat(rules.iter().map(|r| el("li", &[], untrusted_plain(r)))),
        ));
    } else if let Some(l) = limits_html(c) {
        // No `rules` in context.toml: the limits a submission must stay within, as before.
        body.push(l);
    }
    let mut links = a(
        Href::internal("how/index.html", DEPTH).as_ref(),
        text("How it works"),
    );
    let path = format!("challenges/{slug}/RULES.md");
    // Linked only when `cb feed` found the file (`rules_file`).
    let rules_file = public_repo(cfg).filter(|_| c["rules_file"] == true);
    if let Some(h) = rules_file.and_then(|(r, _)| Href::blob(&r, &path)) {
        links.push(text(" · "));
        links.push(a(Some(&h), text("The full rules (RULES.md)")));
    }
    body.push(el("p", &[("class", "enter-links")], links));
    body
}

/// `#enter`. A closed challenge says so and nothing else. An open or pending patch-mode one
/// has `patch_enter`. In place and research, as before: the lead, the `SUBMITTING.md` steps,
/// the agent prompt and line, the limits. A pending challenge (no baseline yet) is open to
/// entries: it reads as an open one, with a note that the bar is not set yet.
fn enter_section(c: &Value, cfg: &SiteConfig, base_url: &str) -> Html {
    if c["state"] == "closed" {
        let p = el(
            "p",
            &[("class", "enter-lead")],
            text("This challenge is closed to new submissions."),
        );
        return section("enter", "Enter", p);
    }
    if let (Some(p), Some(lines)) = (prompt::generated(c, cfg), prompt::by_hand(c, cfg)) {
        return section("enter", "Enter", patch_enter(c, cfg, &p, &lines));
    }
    let slug = str_of(&c["slug"]);
    let mut body = enter_lead(c);
    if !cfg.public_repo {
        body.push(el(
            "p",
            &[("class", "enter-note")],
            text(brief::PRIVATE_REPO),
        ));
    }
    if c["state"] == "pending" {
        body.push(el("p", &[("class", "enter-note")], text(PENDING_NOTE)));
    }
    if let Some(steps) = steps_list(c) {
        body.push(steps);
    }
    let prompt = c["prompt"].as_str().filter(|p| !p.trim().is_empty());
    // Shown when the challenge has a brief; the base is checked again by `pages::base_url`.
    let agent = super::base_url(base_url)
        .ok()
        .filter(|_| c["agent"].is_string())
        .map(|base| format!("Read {base}/{slug}/agent.md and follow it."));
    if prompt.is_some() || agent.is_some() {
        body.push(el("h3", &[], text("With a coding agent")));
    }
    if let Some(p) = prompt {
        body.push(el("pre", &[("id", "agent-prompt")], text(p)));
        body.push(copy_button("agent-prompt", "Copy agent prompt"));
    }
    if let Some(line) = agent {
        let lead = if prompt.is_some() {
            "Or give your agent one line:"
        } else {
            "Give your agent one line:"
        };
        body.push(el("p", &[("class", "agent-lead")], text(lead)));
        body.push(el(
            "p",
            &[("class", "agent-line")],
            el("code", &[], text(&line)),
        ));
    }
    if let Some(l) = limits_html(c) {
        body.push(l);
    }
    section("enter", "Enter", body)
}

/// `#not-checked`: the threat model's sections, the context's cautions, and a link to the
/// whole threat model when the repository is public. None when there is nothing to say.
fn not_checked_section(c: &Value, cfg: &SiteConfig) -> Option<Html> {
    let mut body = Html::default();
    let sections = arr(&c["threat_model"]);
    for s in sections {
        let items: Vec<&str> = arr(&s["items"]).iter().filter_map(Value::as_str).collect();
        if items.is_empty() {
            continue;
        }
        body.push(el("h3", &[], untrusted_plain(str_of(&s["title"]))));
        body.push(el(
            "ul",
            &[],
            Html::concat(items.iter().map(|i| el("li", &[], untrusted_plain(i)))),
        ));
    }
    let cautions = super::judging::cautions(c);
    if !cautions.is_empty() {
        body.push(el("h3", &[], text("What the score leaves out")));
        body.push(el(
            "ul",
            &[],
            Html::concat(cautions.iter().map(|t| el("li", &[], untrusted_plain(t)))),
        ));
    }
    if body.is_empty() {
        return None;
    }
    if !sections.is_empty() {
        let path = format!("challenges/{}/THREAT_MODEL.md", str_of(&c["slug"]));
        if let Some(h) = public_repo(cfg).and_then(|(r, _)| Href::blob(&r, &path)) {
            body.push(el(
                "p",
                &[("class", "threat-link")],
                a(Some(&h), text("Read the full threat model")),
            ));
        }
    }
    Some(section(
        "not-checked",
        "What is checked, and what is not",
        body,
    ))
}

/// A `<p class=…>` of repository text, when it is not blank.
fn para(class: &'static str, s: &str) -> Option<Html> {
    (!s.trim().is_empty()).then(|| el("p", &[("class", class)], untrusted_plain(s)))
}

/// `#why`: `context.toml`, as the old page's `contextSection` (cautions are in
/// `#not-checked`). None without a one-line summary, as before.
fn why_section(c: &Value) -> Option<Html> {
    let x = &c["context"];
    let one = x["one_line"].as_str().filter(|s| !s.trim().is_empty())?;
    let mut body = el("p", &[("class", "ctx-lead")], untrusted_plain(one));
    body.push(para("ctx-p", str_of(&x["stakes"])).unwrap_or_default());
    let flow: Vec<&Value> = arr(&x["flow"])
        .iter()
        .filter(|f| !str_of(&f["label"]).trim().is_empty())
        .collect();
    if !flow.is_empty() {
        body.push(el("h3", &[], text("Where it sits")));
        let items = flow.iter().map(|f| {
            let here = f["this_challenge"] == true;
            let mut li = el(
                "span",
                &[("class", "ctx-step")],
                untrusted_plain(str_of(&f["label"])),
            );
            if here {
                li.push(text(" "));
                li.push(el(
                    "span",
                    &[("class", "out out-wait")],
                    text("this challenge"),
                ));
            }
            if let Some(d) = para("ctx-detail", str_of(&f["detail"])) {
                li.push(d);
            }
            if here {
                el("li", &[("class", "ctx-here")], li)
            } else {
                el("li", &[], li)
            }
        });
        body.push(el("ol", &[("class", "ctx-flow")], Html::concat(items)));
    }
    let k = &x["calls"];
    if let Some(v) = k["value"].as_str().filter(|s| !s.trim().is_empty()) {
        body.push(el("h3", &[], text("How often it runs")));
        body.push(el("p", &[("class", "ctx-p")], untrusted_plain(v)));
        body.push(para("ctx-detail", str_of(&k["basis"])).unwrap_or_default());
        let src = str_of(&k["source"]);
        body.push(
            para("ctx-source", &format!("Source: {src}"))
                .filter(|_| !src.trim().is_empty())
                .unwrap_or_default(),
        );
    }
    let levers: Vec<&Value> = arr(&x["value_levers"])
        .iter()
        .filter(|l| !str_of(&l["quantity"]).trim().is_empty())
        .collect();
    if !levers.is_empty() {
        body.push(el("h3", &[], text("What an improvement is worth")));
        let items = levers.iter().map(|l| {
            let est = l["is_estimate"] == true;
            let mut li = el(
                "strong",
                &[("class", "ctx-qty")],
                untrusted_plain(str_of(&l["quantity"])),
            );
            if est {
                li.push(text(" "));
                li.push(el("span", &[("class", "out out-plain")], text("estimate")));
            }
            if let Some(s) = para("ctx-detail", str_of(&l["statement"])) {
                li.push(s);
            }
            let src = str_of(&l["source"]);
            if !src.trim().is_empty() {
                let label = if est { "Method: " } else { "Source: " };
                li.push(para("ctx-source", &format!("{label}{src}")).unwrap_or_default());
            }
            el("li", &[], li)
        });
        body.push(el("ul", &[("class", "ctx-levers")], Html::concat(items)));
    }
    if let Some(w) = para("ctx-p", str_of(&x["why_this_instance"])) {
        body.push(el("h3", &[], text("Why these inputs")));
        body.push(w);
    }
    let sources: Vec<&str> = arr(&x["sources"])
        .iter()
        .filter_map(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .collect();
    if !sources.is_empty() {
        body.push(el("h3", &[], text("Sources")));
        body.push(el(
            "ul",
            &[("class", "ctx-list ctx-sources")],
            Html::concat(sources.iter().map(|s| el("li", &[], untrusted_plain(s)))),
        ));
    }
    Some(section("why", "Why it matters", body))
}

/// The `[[targets]]` with a label: the rows of either kind of `#targets`.
fn labelled_targets(c: &Value) -> Vec<&Value> {
    arr(&c["targets"])
        .iter()
        .filter(|t| !str_of(&t["label"]).trim().is_empty())
        .collect()
}

/// A target's name cell: its label, then its year.
fn target_name(t: &Value) -> Html {
    let mut name = el("strong", &[], untrusted_plain(str_of(&t["label"])));
    if let Some(y) = t["year"].as_u64() {
        name.push(text(" "));
        name.push(el("span", &[("class", "sub")], text(&y.to_string())));
    }
    name
}

/// A target's `status` and `comparable` in words.
fn status_word(s: &str) -> &str {
    match s {
        "measured-here" => "measured here",
        _ => s,
    }
}

fn comparable_word(s: &str) -> &str {
    match s {
        "exact" => "like for like",
        "different" => "different setup",
        _ => s,
    }
}

/// `#targets` of either kind: the note, the table, then each target's note and source.
fn targets_body(ts: &[&Value], table: Html) -> Html {
    let mut body = el(
        "p",
        &[("class", "block-note")],
        text("Outside results, for context. Never ranked with submissions."),
    );
    body.push(wrapped_table("targets", "Reference points", table));
    let notes = Html::concat(ts.iter().map(|t| {
        let mut li = el(
            "strong",
            &[],
            untrusted_plain(&format!("{}: ", str_of(&t["label"]))),
        );
        let note = str_of(&t["note"]);
        if !note.trim().is_empty() {
            li.push(untrusted_plain(&format!("{note} ")));
        }
        li.push(el(
            "span",
            &[("class", "ctx-source")],
            untrusted_plain(&format!("Source: {}", str_of(&t["source"]))),
        ));
        el("li", &[], li)
    }));
    body.push(el("ul", &[("class", "ctx-list ctx-sources")], notes));
    section("targets", "Reference points", body)
}

/// `#data`: the challenge's feed (when one was written), the site's data and the agent brief.
fn data_section(c: &Value) -> Html {
    let mut links = Vec::new();
    if let Some(f) = c["feed"].as_str() {
        if let Some(h) = Href::internal(f, DEPTH) {
            links.push(el("li", &[], a(Some(&h), untrusted_plain(f))));
        }
    }
    if let Some(h) = Href::internal("challenges.json", DEPTH) {
        links.push(el("li", &[], a(Some(&h), text("challenges.json"))));
    }
    if let Some(h) = c["agent"].as_str().and_then(|p| Href::internal(p, DEPTH)) {
        links.push(el(
            "li",
            &[],
            a(Some(&h), text("agent.md (the brief for coding agents)")),
        ));
    }
    section(
        "data",
        "Data",
        el("ul", &[("class", "data-links")], Html::concat(links)),
    )
}

// ---- Task 10: a research challenge's page. ----
//
// The page is complete without script: the state, the accepted submissions as a table, how to
// enter, why it matters, the reference points and the data. `#research-app` holds a sentence
// and a link to the data until `research.js` replaces it with the trade-off map, the direction
// tree and a submission's panel. The taxonomy and the deferred contracts are written here.
// Every field of an accepted submission (id, direction, parent, login) comes from a pull
// request: `untrusted`.

/// The data `research.js` draws from, embedded as `site-data`: only the research fields.
pub(crate) fn research_data(c: &Value) -> Value {
    let keys = [
        "slug",
        "axes",
        "submissions",
        "directions",
        "attempts",
        "taxonomy",
        "contracts",
        "runner",
    ];
    let fields: serde_json::Map<String, Value> = keys
        .iter()
        .map(|k| (k.to_string(), c[*k].clone()))
        .collect();
    serde_json::json!({ "challenge": fields })
}

/// The state in words, as the old page's badge read it.
fn state_words(state: &str) -> &'static str {
    match state {
        "pending" => "Open, baseline pending",
        "open" => "Open for submissions",
        "closed" => "Closed",
        _ => "Draft",
    }
}

/// A research submission's outcome (`pages::research_outcomes`) as a badge.
fn research_outcome(status: &str) -> Html {
    let (glyph, word, class) = match status {
        "accepted" => ("▲", "Accepted", "good"),
        "valid" => ("◌", "Valid, not yet accepted", "wait"),
        "rejected" => ("✕", "Failed checks", "bad"),
        "infra_failed" => ("!", "Run failed", "warn"),
        _ => ("?", "Unrecognised", "plain"),
    };
    super::hub::badge((glyph, word, class))
}

/// `#submissions`: every accepted submission, the baseline first, as the data lists them;
/// then every submission that was not accepted, with its outcome, so the page without script
/// lists every attempt.
fn research_subs_section(c: &Value) -> Html {
    let subs = arr(&c["submissions"]);
    let others: Vec<&Value> = arr(&c["outcomes"])
        .iter()
        .filter(|o| o["status"] != "accepted")
        .filter(|o| !subs.iter().any(|s| s["id"] == o["id"]))
        .collect();
    if subs.is_empty() && others.is_empty() {
        let p = el(
            "p",
            &[("class", "empty")],
            text("No submissions have been accepted yet."),
        );
        return section("submissions", "Accepted submissions", p);
    }
    let dash_or = |s: &str| {
        if s.trim().is_empty() {
            text("–")
        } else {
            untrusted(s)
        }
    };
    let rows = Html::concat(subs.iter().map(|s| {
        let novelty = if s["baseline"] == true {
            text("baseline")
        } else if s["novelty"] == "new" {
            text("new")
        } else if s["novelty"] == "builds-on" {
            let mut n = text("builds on ");
            n.push(dash_or(str_of(&s["parent"])));
            n
        } else {
            dash_or(str_of(&s["novelty"]))
        };
        let mut tr = el("th", &[("scope", "row")], dash_or(str_of(&s["id"])));
        tr.push(td(dash_or(str_of(&s["direction"]))));
        tr.push(td(novelty));
        tr.push(td(time_html(str_of(&s["at"]))));
        tr.push(td(dash_or(str_of(&s["by"]))));
        el("tr", &[], tr)
    }));
    let mut table = thead(&["Submission", "Direction", "Novelty", "Accepted", "By"]);
    table.push(el("tbody", &[], rows));
    let mut body = if subs.is_empty() {
        el(
            "p",
            &[("class", "empty")],
            text("No submissions have been accepted yet."),
        )
    } else {
        wrapped_table("research-subs", "Accepted submissions", table)
    };
    if !others.is_empty() {
        let rows = Html::concat(others.iter().map(|o| {
            let mut tr = el("th", &[("scope", "row")], dash_or(str_of(&o["id"])));
            tr.push(td(research_outcome(str_of(&o["status"]))));
            tr.push(td(time_html(str_of(&o["at"]))));
            tr.push(td(dash_or(str_of(&o["by"]))));
            el("tr", &[], tr)
        }));
        let mut t = thead(&["Submission", "Outcome", "Latest", "By"]);
        t.push(el("tbody", &[], rows));
        body.push(el("h3", &[], text("Not accepted")));
        body.push(wrapped_table(
            "research-subs",
            "Submissions not accepted",
            t,
        ));
    }
    section("submissions", "Submissions", body)
}

/// `#targets` for a research challenge: each reference point's value on each axis it reports.
fn research_targets_section(c: &Value) -> Option<Html> {
    let ts = labelled_targets(c);
    if ts.is_empty() {
        return None;
    }
    let axes: Vec<&str> = arr(&c["axes"])
        .iter()
        .filter_map(|a| a["id"].as_str())
        .filter(|id| ts.iter().any(|t| finite(&t["values"][*id]).is_some()))
        .collect();
    let mut cols = vec!["Reference"];
    cols.extend(axes.iter().copied());
    cols.push("Kind");
    let rows = Html::concat(ts.iter().map(|t| {
        let mut tr = td(target_name(t));
        for ax in &axes {
            let v = finite(&t["values"][*ax]).map_or(text("–"), num::measure_html);
            tr.push(el("td", &[("class", "num")], v));
        }
        let status = status_word(str_of(&t["status"]));
        let comparable = comparable_word(str_of(&t["comparable"]));
        tr.push(td(untrusted_plain(&format!("{status}, {comparable}"))));
        el("tr", &[], tr)
    }));
    let mut table = thead(&cols);
    table.push(el("tbody", &[], rows));
    Some(targets_body(&ts, table))
}

/// `#rules` "Rules at a glance": each axis (id, unit, which way is better), the open
/// contracts and the runner, from `challenge.toml` (the script does not draw these).
fn research_rules_section(c: &Value) -> Html {
    let axes: Vec<Html> = arr(&c["axes"])
        .iter()
        .filter_map(|a| {
            let id = a["id"].as_str().filter(|s| !s.trim().is_empty())?;
            let unit = a["unit"].as_str().filter(|u| !u.trim().is_empty());
            let better = if a["direction"] == "maximise" {
                "higher is better"
            } else {
                "lower is better"
            };
            let mut li = el("code", &[], untrusted_plain(id));
            li.push(untrusted_plain(&format!(
                " ({}, {better})",
                unit.unwrap_or("no unit")
            )));
            Some(el("li", &[], li))
        })
        .collect();
    let axes = if axes.is_empty() {
        text("–")
    } else {
        el("ul", &[("class", "research-axes")], Html::concat(axes))
    };
    let open: Vec<&str> = arr(&c["contracts"])
        .iter()
        .filter(|k| k["status"] != "deferred")
        .filter_map(|k| k["id"].as_str())
        .collect();
    let contracts = if open.is_empty() {
        text("–")
    } else {
        Html::concat(open.iter().enumerate().map(|(i, k)| {
            let mut h = if i > 0 { text(", ") } else { Html::default() };
            h.push(el("code", &[], untrusted_plain(k)));
            h
        }))
    };
    let runner = str_of(&c["runner"]);
    let mut dl = dl_row("Axes", axes);
    dl.push(dl_row("Open contracts", contracts));
    let deferred: Vec<Html> = arr(&c["contracts"])
        .iter()
        .filter(|k| k["status"] == "deferred")
        .filter_map(|k| {
            let mut li = el("code", &[], untrusted_plain(k["id"].as_str()?));
            if let Some(w) = k["admits_when"].as_str().filter(|w| !w.trim().is_empty()) {
                li.push(untrusted_plain(&format!(" — admits when: {w}")));
            }
            Some(el("li", &[], li))
        })
        .collect();
    if !deferred.is_empty() {
        dl.push(dl_row(
            "Deferred contracts",
            el("ul", &[("class", "deferred")], Html::concat(deferred)),
        ));
    }
    dl.push(dl_row(
        "Runner",
        if runner.trim().is_empty() {
            text("–")
        } else {
            untrusted_plain(runner)
        },
    ));
    section(
        "rules",
        "Rules at a glance",
        el("dl", &[("class", "facts")], dl),
    )
}

/// `#taxonomy`: each axis of variation with its values and how many accepted submissions use
/// each, then the taxonomy's rules. None when the challenge defines none.
fn research_taxonomy_section(c: &Value) -> Option<Html> {
    let t = &c["taxonomy"];
    let axes: Vec<&Value> = arr(&t["axes"])
        .iter()
        .filter(|a| a["id"].as_str().is_some_and(|i| !i.trim().is_empty()))
        .collect();
    if axes.is_empty() {
        return None;
    }
    let mut body = el(
        "p",
        &[("class", "block-note")],
        text("Axes of variation, with how many accepted submissions use each value."),
    );
    let note = |class: &'static str, s: &str| el("span", &[("class", class)], untrusted_plain(s));
    for a in axes {
        body.push(el("h3", &[], untrusted_plain(str_of(&a["id"]))));
        if let Some(d) = a["definition"].as_str().filter(|d| !d.trim().is_empty()) {
            body.push(el("p", &[("class", "tax-def")], untrusted_plain(d)));
        }
        let values = arr(&a["values"]).iter().filter_map(|v| {
            // A value may be one a participant proposed (research feed): submission text.
            let mut li = el("code", &[], untrusted(v["id"].as_str()?));
            let n = v["count"].as_u64().unwrap_or(0);
            let s = if n == 1 { "" } else { "s" };
            li.push(text(" "));
            li.push(note("tax-count", &format!("{n} submission{s}")));
            if v["proposed"] == true {
                li.push(text(" (proposed)"));
            }
            if let Some(d) = v["definition"].as_str().filter(|d| !d.trim().is_empty()) {
                li.push(note("tax-vdef", d));
            }
            Some(el("li", &[], li))
        });
        body.push(el("ul", &[("class", "tax-values")], Html::concat(values)));
    }
    let rules: Vec<Html> = arr(&t["rules"])
        .iter()
        .filter_map(|r| {
            let mut li = untrusted_plain(r["text"].as_str().filter(|x| !x.trim().is_empty())?);
            if let Some(why) = r["reason"].as_str().filter(|x| !x.trim().is_empty()) {
                li.push(note("tax-vdef", why));
            }
            Some(el("li", &[], li))
        })
        .collect();
    if !rules.is_empty() {
        body.push(el("h3", &[], text("Rules")));
        body.push(el("ul", &[("class", "tax-values")], Html::concat(rules)));
    }
    Some(section("taxonomy", "Taxonomy", body))
}

/// `#research-app`: what `research.js` replaces, a sentence and a link to the same data.
fn research_app(c: &Value) -> Html {
    let data = c["feed"]
        .as_str()
        .and_then(|f| Some((f, Href::internal(f, DEPTH)?)))
        .or_else(|| Some(("challenges.json", Href::internal("challenges.json", DEPTH)?)));
    let mut p = text(
        "The trade-off map, the direction tree and each submission's checks and measurements \
         are drawn by a script.",
    );
    if let Some((label, href)) = data {
        p.push(text(" The same data is in "));
        p.push(a(Some(&href), untrusted_plain(label)));
        p.push(text("."));
    }
    el(
        "div",
        &[("id", "research-app")],
        el("p", &[("class", "research-nojs")], p),
    )
}

/// The `<main>` of a research challenge's page: the header, the map (drawn by `research.js`),
/// the accepted submissions, the rules at a glance, how to enter, why it matters, what it does not check (the threat
/// model and the context's cautions), reference points and the data.
pub(crate) fn research_page(c: &Value, cfg: &SiteConfig, base_url: &str) -> Html {
    let title = c["title"]
        .as_str()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| str_of(&c["slug"]));
    let mut main = el("h1", &[], untrusted_plain(title));
    if let Some(s) = c["summary"].as_str().filter(|s| !s.trim().is_empty()) {
        main.push(el("p", &[("class", "summary")], untrusted_plain(s)));
    }
    main.push(el(
        "p",
        &[("class", "research-state")],
        text(&format!(
            "{} · Research challenge",
            state_words(str_of(&c["state"]))
        )),
    ));
    main.push(research_app(c));
    main.push(research_subs_section(c));
    main.push(research_rules_section(c));
    if let Some(t) = research_taxonomy_section(c) {
        main.push(t);
    }
    main.push(enter_section(c, cfg, base_url));
    for part in [
        why_section(c),
        not_checked_section(c, cfg),
        research_targets_section(c),
    ]
    .into_iter()
    .flatten()
    {
        main.push(part);
    }
    main.push(data_section(c));
    main
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::layout::{check_links, fixture_site};
    use serde_json::json;

    fn read(out: &std::path::Path, page: &str) -> String {
        std::fs::read_to_string(out.join(page)).unwrap()
    }

    /// The ids of the page's `<section>`s, in order.
    fn section_ids(p: &str) -> Vec<&str> {
        p.match_indices("<section id=\"")
            .map(|(i, _)| {
                let v = &p[i + 13..];
                &v[..v.find('"').unwrap()]
            })
            .collect()
    }

    #[test]
    fn challenge_page_has_the_trimmed_sections_in_order() {
        let (out, _) = fixture_site("trimmed-order");
        let p = read(&out, "aiken-lms/index.html");
        assert_eq!(
            section_ids(&p),
            ["hero", "records", "budget", "enter", "about"],
            "{p}"
        );
        for gone in ["id=\"attempts\"", "id=\"lineage\"", "id=\"measured\""] {
            assert!(!p.contains(gone), "{gone}");
        }
        // The hero: pill, params, the headline as the one h1, the plain words, the buttons;
        // the board (how many times cheaper, the holder, the bar); the chart.
        let hero = &p[p.find("id=\"hero\"").unwrap()..p.find("id=\"records\"").unwrap()];
        assert!(
            hero.contains("<span class=\"pill open\">Open</span>"),
            "{hero}"
        );
        assert!(hero.contains("RFC 8554 · SHA-256 · H10 · W4"), "{hero}");
        assert!(hero.contains("<h1>Make quantum-safe signatures affordable on Cardano.</h1>"));
        assert_eq!(p.matches("<h1").count(), 1);
        assert!(
            hero.contains("<p>Your job: make that check cheaper"),
            "{hero}"
        );
        assert!(hero.contains("href=\"#enter\"") && hero.contains("Enter this challenge →"));
        assert!(hero.contains("href=\"../how/index.html\""), "{hero}");
        let st = &hero[hero.find("id=\"stands\"").unwrap()..hero.find("id=\"progress\"").unwrap()];
        assert!(
            st.contains("<span class=\"big-n\">0.185 ₳</span> <span class=\"big-u\">per signature check</span>"),
            "{st}"
        );
        assert!(
            st.contains("<p class=\"big-x\">3.48× cheaper</p><p class=\"big-sub\">was 0.643 ₳</p>"),
            "{st}"
        );
        for k in ["Record holder", "To take the crown"] {
            assert!(st.contains(&format!("<dt>{k}</dt>")), "{k}: {st}");
        }
        assert!(!st.contains("<dt>Score</dt>"), "{st}");
        assert!(
            st.contains("♛ <bdi>heidi</bdi>") && st.contains("≥ 3.5166"),
            "{st}"
        );
        assert!(
            st.contains(
                "<img class=\"av\" src=\"https://avatars.githubusercontent.com/heidi?s=64\""
            ),
            "{st}"
        );
        let chart = &hero[hero.find("id=\"progress\"").unwrap()..];
        assert!(chart.contains("class=\"chart chart-wide\"") && chart.contains("3.4817"));
        assert!(chart.contains("href=\"https://avatars.githubusercontent.com/heidi?s=64\""));
        // About: the diagram in a terminal over a filled mesh, with its caption.
        let about = &p[p.find("id=\"about\"").unwrap()..];
        assert!(
            about.contains("<h2>About <bdi>LMS</bdi></h2>") || about.contains("<h2>About LMS</h2>"),
            "{about}"
        );
        assert!(
            about.contains("<figure class=\"term\">") && about.contains("<span>lms-key.txt</span>")
        );
        assert!(about.contains("public key (root)") && about.contains("class=\"f0\""));
        assert!(
            about.contains("How an LMS key works: one public key"),
            "{about}"
        );
        // Records: newest first, the holder crowned, the model, the patch and the PR.
        let rec = &p[p.find("id=\"records\"").unwrap()..p.find("id=\"budget\"").unwrap()];
        assert!(
            rec.find("heidi").unwrap() < rec.find("grace").unwrap(),
            "{rec}"
        );
        assert_eq!(rec.matches('♛').count(), 1, "{rec}");
        assert!(
            rec.contains("<a href=\"../aiken-lms/s/heidi-flat-chains.html\">See the changes</a>"),
            "{rec}"
        );
        assert!(rec.contains("3.48× cheaper"), "{rec}");
        assert!(
            rec.contains("https://github.com/Ryun1/cardano-pq-challenges/pull/10"),
            "{rec}"
        );
        assert!(rec.contains("with <bdi>"), "{rec}");
        assert!(!p.contains("<script>alert") && !p.contains("=\"javascript:"));
        for bad in ["NaN", "undefined", ">null<", "inf<", "inf ₳"] {
            assert!(!p.contains(bad), "{bad}");
        }
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
        assert_eq!(
            check_links(&out, "https://ryun1.github.io/cardano-pq-challenges"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn records_beyond_five_are_in_a_details() {
        let (out, d) = fixture_site("records-details");
        let c = &d["challenges"][0];
        let n = c["attempts"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| a["status"] == "promoted")
            .count();
        assert!(n >= 6, "{n}");
        let p = read(&out, "aiken-lms/index.html");
        let rec = &p[p.find("id=\"records\"").unwrap()..p.find("id=\"enter\"").unwrap()];
        let shown = &rec[..rec.find("<details").expect("a details")];
        let more = &rec[rec.find("<details").unwrap()..];
        assert_eq!(shown.matches("<tr role=\"row\"").count() - 1, 5, "{shown}");
        assert!(
            more.contains(&format!("<summary>Show all {n} records</summary>")),
            "{more}"
        );
        assert_eq!(
            more.matches("<tr role=\"row\"").count() - 1,
            n - 5,
            "{more}"
        );
        // The oldest record is in the details.
        assert!(more.contains("alice-prefix-once") && !shown.contains("alice-prefix-once"));
    }

    #[test]
    fn budget_bars_use_rect_widths_not_styles() {
        let (out, _) = fixture_site("budget-rects");
        let p = read(&out, "aiken-lms/index.html");
        let b = &p[p.find("id=\"budget\"").unwrap()..p.find("id=\"enter\"").unwrap()];
        assert!(!b.contains("style="), "{b}");
        assert_eq!(b.matches("<svg").count(), 3, "{b}");
        for svg in b.split("<svg").skip(1) {
            let svg = &svg[..svg.find("</svg>").unwrap()];
            assert!(svg.contains("viewBox=\"0 0 1000 "), "{svg}");
            let rects: Vec<f64> = svg
                .split("<rect")
                .skip(1)
                .map(|r| {
                    let w = &r[r.find("width=\"").unwrap() + 7..];
                    w[..w.find('"').unwrap()].parse().unwrap()
                })
                .collect();
            assert_eq!(rects.len(), 3, "{svg}");
            assert_eq!(rects[0], 1000.0, "the limit: {svg}");
            assert!(rects.iter().all(|w| (0.0..=1000.0).contains(w)), "{svg}");
        }
        assert!(
            b.contains("<span class=\"b-pct\">") && b.contains("% <span class=\"was\">(was "),
            "{b}"
        );
        assert!(
            b.contains("<b>Compute</b>") && b.contains("<b>Program size</b>"),
            "{b}"
        );
    }

    #[test]
    fn a_challenge_without_display_fields_renders_with_fallbacks() {
        let ctx = json!({"one_line": "Find a short ruler."});
        let mut c = json!({"slug": "g", "title": "Golomb", "state": "open", "direction": "minimise",
            "metric": "length", "submission_mode": "inplace", "min_improvement_bips": 0,
            "baseline": {"value": 181.0, "at": "2026-09-30T15:38:29Z"}, "record": null, "to_beat": 181.0,
            "attempts": [{"at": "2026-09-30T15:38:29Z", "stage": "baseline", "status": "baseline", "value": 181.0}],
            "context": ctx, "cost": null, "budget": []});
        c["display"] = crate::pages::data::display(&c["context"], "g", "Golomb");
        let s = render(&c);
        assert!(s.contains("<h1>Find a short ruler.</h1>"), "{s}");
        assert!(!s.contains("id=\"budget\""), "{s}");
        assert!(
            !s.contains("class=\"term\"") && !s.contains("<figure"),
            "{s}"
        );
        assert!(s.contains(crate::pages::hub::NO_ONE_YET), "{s}");
        // Only a baseline: no crown anywhere, as in `only_a_baseline_is_not_a_held_record`.
        assert!(!s.contains('♛'), "{s}");
        assert_eq!(section_ids(&s), ["hero", "records", "enter"], "{s}");
        assert!(
            s.contains("id=\"stands\"") && s.contains("id=\"progress\""),
            "{s}"
        );
    }

    #[test]
    fn every_builder_challenge_renders() {
        use crate::pages::layout::{structure_problems, walk_html};
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../challenges");
        let out = crate::paths::scratch("builder-challenges");
        crate::pages::write(&root, &out, &[], "2026-12-05T00:00:00Z", "https://x").unwrap();
        assert_eq!(check_links(&out, "https://x"), Vec::<String>::new());
        let mut pages: Vec<(String, String)> = walk_html(&out)
            .into_iter()
            .filter(|f| !f.ends_with("404.html"))
            .map(|f| {
                let t = std::fs::read_to_string(&f).unwrap();
                (f.display().to_string(), t)
            })
            .collect();
        // A draft gets no page on the site; its page still renders, from the same data.
        let data: Value = serde_json::from_str(&read(&out, "challenges.json")).unwrap();
        let cfg = crate::pages::config::load(&crate::pages::config::repo_root(&root));
        let candidates = root.join("../candidates");
        for slug in [
            "coin-select",
            "golomb-14",
            "lean-sum",
            "ledger-cbor",
            "pedersen",
            "sortnet-8",
        ] {
            if out.join(slug).join("index.html").exists() {
                continue;
            }
            let mut c =
                crate::pages::challenge(&root, &candidates, slug, false, &mut vec![]).unwrap();
            assert_eq!(c["status"], "draft", "{slug} has no page");
            crate::pages::add_page_fields(&mut c, &root);
            let at = "2026-12-05T00:00:00Z";
            let page = crate::pages::challenge_page(&c, &data, &cfg, at, "https://x");
            pages.push((slug.to_string(), page));
        }
        assert!(pages.len() > 6);
        for (name, t) in &pages {
            assert_eq!(structure_problems(t), Vec::<String>::new(), "{name}");
            for bad in ["NaN", "undefined", ">null<", "inf<", "inf ₳"] {
                assert!(!t.contains(bad), "{bad} in {name}");
            }
        }
        // In place, the page's sections in order; "budget" only when the data gives one.
        let ledger = read(&out, "ledger-cbor/index.html");
        let lc = data["challenges"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["slug"] == "ledger-cbor")
            .unwrap();
        let budget = lc["budget"].as_array().is_some_and(|b| {
            b.iter()
                .any(|e| e["limit"].is_number() && e["now"].is_number())
        });
        let mut want = vec!["hero"];
        if lc["display"]["diagram"].is_string() || lc["display"]["links"].is_array() {
            want.push("about");
        }
        if budget {
            want.push("budget");
        }
        want.extend(["records", "enter"]);
        assert_eq!(section_ids(&ledger), want, "{ledger}");
        let _ = std::fs::remove_dir_all(&out);
    }

    /// The board, on the fixture: the cost now, the cost then and how many times cheaper, the holder
    /// with the time they took it, the bar with its step, the counts.
    #[test]
    fn where_it_stands_states_the_bar_and_the_holder() {
        let (out, _) = fixture_site("stands");
        let p = read(&out, "aiken-lms/index.html");
        let st = &p[p.find("id=\"stands\"").unwrap()..p.find("id=\"progress\"").unwrap()];
        assert!(st.contains("6 records</p>"), "{st}");
        assert!(st.contains("<span class=\"big-n\">0.185 ₳</span>"), "{st}");
        assert!(
            st.contains("<p class=\"big-x\">3.48× cheaper</p><p class=\"big-sub\">was 0.643 ₳</p>"),
            "{st}"
        );
        assert!(
            st.contains("♛ <bdi>heidi</bdi></dd><dd class=\"s\">since <time datetime=\"2026-12-04T20:30:00Z\">"),
            "{st}"
        );
        assert!(
            st.contains(
                "<dd class=\"v-take\">≥ 3.5166</dd><dd class=\"s\">1% past the record</dd>"
            ),
            "{st}"
        );
        // The chart, both sizes, with its failure ticks.
        assert!(
            p.contains("class=\"chart chart-wide\"") && p.contains("class=\"chart chart-narrow\"")
        );
        assert!(p.contains("failed checks"));
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
    }

    #[test]
    fn a_pending_challenge_says_what_happens_next() {
        let repo = crate::pages::fixture::pq_repo();
        let r = repo.join("challenges/aiken-lms/results.jsonl");
        std::fs::write(&r, "").unwrap();
        let out = crate::paths::scratch("pending");
        crate::feed::build(
            &repo.join("challenges"),
            &out,
            "https://x",
            "2026-12-05T00:00:00Z",
        )
        .unwrap();
        let p = std::fs::read_to_string(out.join("aiken-lms/index.html")).unwrap();
        assert!(p.contains("The bar is set by the first run on main."));
        assert!(p.contains("No records yet: the bar is set by the first run on main."));
        // No chart and no stats yet.
        let main = &p[p.find("<main").unwrap()..p.find("</main>").unwrap()];
        assert!(!main.contains("class=\"chart") && !main.contains("class=\"stats\""));
        assert!(!main.contains('♛'), "{main}");
        for bad in ["NaN", "undefined", ">null<", "Infinity"] {
            assert!(!p.contains(bad), "{bad}");
        }
        assert_eq!(check_links(&out, "https://x"), Vec::<String>::new());
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
    }

    fn cfg() -> SiteConfig {
        crate::pages::config::SiteConfig::default()
    }

    fn render(c: &Value) -> String {
        let _ = crate::pages::html::dropped_attrs();
        let h = challenge_page(c, &json!({}), &cfg(), "2026-12-05T00:00:00Z", "https://x");
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
        let s = h.as_str().to_string();
        for bad in ["NaN", "undefined", ">null<", "inf<", "Infinity", "inf ₳"] {
            assert!(!s.contains(bad), "{bad} in {s}");
        }
        s
    }

    /// A challenge nobody has beaten: the producer writes `record: null` until a promotion;
    /// a record object marked `status: "baseline"` reads the same. No crown, and the cost now
    /// is the cost it started at.
    #[test]
    fn only_a_baseline_is_not_a_held_record() {
        let base = json!({"at": "2026-12-01T10:00:00Z", "stage": "baseline", "status": "baseline", "by": "maint",
                          "submission": "baseline", "commit": "", "value": 1.0});
        let ctx =
            json!({"cost": {"baseline": 643118.0, "unit": "lovelace", "per": "signature check"}});
        for record in [
            Value::Null,
            json!({"value": 1.0, "by": "maint", "at": "2026-12-01T10:00:00Z", "status": "baseline"}),
        ] {
            let c = json!({"slug": "x", "title": "X", "state": "open", "direction": "maximise", "metric": "fee_ratio",
                           "submission_mode": "patch", "min_improvement_bips": 100,
                           "baseline": {"value": 1.0, "at": "2026-12-01T10:00:00Z"},
                           "record": record, "to_beat": 1.01, "board": [], "attempts": [base.clone()], "patches": [],
                           "context": ctx.clone(), "cost": crate::pages::data::cost(&ctx, None)});
            let s = render(&c);
            assert!(
                s.contains(&format!("{NO_ONE_YET}. One signature check costs 0.643 ₳.")),
                "{s}"
            );
            assert!(
                s.contains("<span class=\"big-n\">0.643 ₳</span> <span class=\"big-u\">per signature check</span>"),
                "{s}"
            );
            assert!(s.contains("<dd class=\"v-holder\">No one yet</dd>"), "{s}");
            assert!(
                s.contains(
                    "<dd class=\"v-take\">≥ 1.0100</dd><dd class=\"s\">1% past the baseline</dd>"
                ),
                "{s}"
            );
            assert!(!s.contains('♛') && !s.contains("maint"), "{s}");
            assert!(
                s.contains("The starting program still holds. The first valid entry that beats it by 1% takes the crown."),
                "{s}"
            );
            assert!(s.contains("0 people · 0 records"), "{s}");
            // closed with no record
            let mut closed = c.clone();
            closed["state"] = json!("closed");
            let s = render(&closed);
            assert!(
                s.contains("Closed. No record was set; the baseline was 1.0000.")
                    && !s.contains("To take the crown")
                    && s.contains("No record was set.</p>"),
                "{s}"
            );
        }
    }

    /// A negative number prints with U+2212 wherever the page prints it.
    #[test]
    fn negative_numbers_carry_a_real_minus() {
        let c = json!({"slug": "x", "title": "X", "state": "open", "direction": "minimise", "metric": "m",
            "submission_mode": "patch", "min_improvement_bips": 0,
            "baseline": {"value": -2.0, "at": "2026-12-01T10:00:00Z"},
            "record": {"value": -3.5, "by": "a", "at": "2026-12-02T10:00:00Z", "submission": "a-x", "status": "promoted"},
            "to_beat": -3.6,
            "attempts": [
                {"at": "2026-12-02T10:00:00Z", "stage": "promotion", "status": "promoted", "by": "a", "submission": "a-x",
                 "value": -3.5},
                {"at": "2026-12-01T10:00:00Z", "stage": "baseline", "status": "baseline", "value": -2.0}]});
        let s = render(&c);
        assert!(
            s.contains("The record is −3.5000, +75.00% on the starting program&#39;s −2.0000."),
            "{s}"
        );
        assert!(s.contains("<span class=\"big-n\">−3.5000</span>"), "{s}");
        assert!(s.contains("<dd class=\"v-take\">&lt; −3.6000</dd>"), "{s}");
        assert!(s.contains(">−3.5000<"), "the record's row: {s}");
        for ascii in [">-2", ">-3", " -2", " -3"] {
            assert!(!s.contains(ascii), "{ascii}: {s}");
        }
    }

    /// Closed, minimised, in place: the final record against the baseline, no bar, the holder
    /// crowned in the records with a link to the commit's diff.
    #[test]
    fn closed_minimised_and_in_place() {
        let commit = "c365181c62898e047ecbeb19f803bac3da8fe6d7";
        let c = json!({"slug": "g", "title": "", "state": "closed", "direction": "minimise", "metric": "length",
            "submission_mode": "inplace", "min_improvement_bips": 0,
            "baseline": {"value": 181.0, "at": "2026-09-30T15:38:29Z"},
            "record": {"value": 127.0, "by": "Ryun1", "at": "2026-09-30T15:46:42Z", "status": "promoted"},
            "to_beat": 127.0,
            "attempts": [
                {"at": "2026-09-30T15:46:42Z", "stage": "promotion", "status": "promoted", "by": "Ryun1", "value": 127.0,
                 "commit": commit, "diff": format!("diffs/g/{commit}.patch"),
                 "runs": [{"metrics": {"length": 127, "<b>": "x<y"}}]},
                {"at": "2026-09-30T15:38:29Z", "stage": "baseline", "status": "baseline", "by": "Ryun1", "value": 181.0,
                 "commit": "", "runs": []}]});
        let s = render(&c);
        assert!(s.contains("<h1>g</h1>"), "{s}");
        assert!(
            s.contains(
                "Closed. The final record is 127, +29.83% on the starting program&#39;s 181."
            ),
            "{s}"
        );
        assert!(
            !s.contains("To take the crown") && !s.contains("bar "),
            "{s}"
        );
        assert!(s.contains("<span class=\"pill\">Closed</span>"), "{s}");
        assert!(s.contains("href=\"#records\"") && !s.contains("Enter this challenge"));
        let rec = &s[s.find("id=\"records\"").unwrap()..s.find("id=\"enter\"").unwrap()];
        assert!(
            rec.contains("<span class=\"crown who\"><img class=\"av\" src=\"https://avatars.githubusercontent.com/Ryun1?s=64\"")
                && rec.contains("♛ <bdi>Ryun1</bdi></span>"),
            "{rec}"
        );
        assert!(
            rec.contains(&format!(
                "<a href=\"../g/s/{commit}.html\">See the changes</a>"
            )),
            "{rec}"
        );
        // The links are one block: a phone's stacked cell (a grid) keeps them on one line.
        assert!(
            rec.contains(&format!(
                "data-label=\"Links\"><span><a href=\"../g/s/{commit}.html\">"
            )),
            "{rec}"
        );
        assert!(!s.contains("<b>") || !s.contains("x<y"), "{s}");
        assert!(!s.contains("x<y"));
    }

    /// A hostile record holder, model and summary are text; a diff path or pull request the
    /// data layer did not write is never a link.
    #[test]
    fn hostile_rows_are_text() {
        let evil = "\"><script>alert(1)</script>\u{202E}";
        let c = json!({"slug": "h", "title": evil, "state": "open", "direction": "maximise", "metric": evil,
            "min_improvement_bips": 250, "baseline": {"value": 2.0, "at": "t0"},
            "record": {"value": 3.0, "by": evil, "at": evil, "submission": "javascript:alert(1)", "status": "promoted"},
            "to_beat": 3.075,
            "display": {"name": evil, "title": evil, "headline": evil, "params": evil, "plain": [evil],
                        "diagram": "a\nb", "diagram_title": evil, "diagram_caption": evil},
            "cost": {"unit": "lovelace", "per": evil, "was": 100.0, "now": 50.0},
            "budget": [{"key": "k", "label": evil, "limit": 10.0, "started": 4.0, "now": 2.0}],
            "attempts": [{"at": evil, "status": "promoted", "stage": "promotion", "value": 3.0, "by": evil,
                          "model": evil, "summary": evil, "pr": 7, "submission": "javascript:alert(1)",
                          "diff": "javascript:alert(1)"}]});
        let s = render(&c);
        assert!(!s.contains("<script") && !s.contains('\u{202E}'), "{s}");
        assert!(s.contains("2.5% past the record"), "{s}");
        assert!(s.contains("♛ <bdi>"), "{s}");
        // Every href on the page is the site's own: nothing the rows wrote, and no pull request
        // without a public repository.
        let hrefs: Vec<&str> = s
            .split("href=\"")
            .skip(1)
            .map(|r| &r[..r.find('"').unwrap()])
            .collect();
        assert_eq!(
            hrefs,
            ["../index.html", "#enter", "../how/index.html"],
            "{s}"
        );
    }

    /// The research page still says what is not checked: the threat model's sections, the
    /// cautions and a link to the whole threat model. The challenge page no longer does.
    #[test]
    fn what_is_not_checked_stays_for_the_research_page() {
        let (out, d) = fixture_site("not-checked");
        let c = &d["challenges"][0];
        let cfg = SiteConfig {
            repo: Some("Ryun1/cardano-pq-challenges".into()),
            public_repo: true,
            ..SiteConfig::default()
        };
        let n = not_checked_section(c, &cfg).unwrap();
        let n = n.as_str();
        assert!(n.contains("Statefulness is the user&#39;s risk: a reused one-time key leaks."));
        assert!(n.contains("What the score leaves out"));
        assert!(n.contains(
            "https://github.com/Ryun1/cardano-pq-challenges/blob/main/challenges/aiken-lms/THREAT_MODEL.md"
        ));
        let p = read(&out, "aiken-lms/index.html");
        for gone in [
            "id=\"not-checked\"",
            "id=\"why\"",
            "id=\"judging\"",
            "id=\"targets\"",
        ] {
            assert!(!p.contains(gone), "{gone}");
        }
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
    }

    // Enter: the generated prompt in patch mode; today's content in place and research.

    #[test]
    fn enter_gives_the_prompt_then_by_hand_then_the_rules() {
        let (out, _) = fixture_site("enter");
        let p = std::fs::read_to_string(out.join("aiken-lms/index.html")).unwrap();
        let _ = std::fs::remove_dir_all(&out);
        let e = &p[p.find("<section id=\"enter\">").unwrap()..];
        let e = &e[..e.find("</section>").unwrap()];
        // In order: the prompt and its button, By hand, the rules, the links.
        let order = [
            "<pre class=\"code\" id=\"prompt-aiken-lms\" tabindex=\"0\">Join the aiken-lms challenge on Cardano post-quantum challenges: LMS signatures in Plutus V3.\n",
            "<button type=\"button\" class=\"copy\" data-copy=\"prompt-aiken-lms\" hidden=\"\">Copy prompt</button>",
            "<details class=\"byhand\"><summary>By hand</summary>",
            "<pre class=\"code\" id=\"byhand-aiken-lms\" tabindex=\"0\">scripts/get-cb.sh\nexport PATH=&quot;$PWD/bin:$PATH&quot;\ngit switch -c yourlogin-short-name\ncb work aiken-lms\ncb score aiken-lms\ncb submit aiken-lms --summary &quot;what you changed&quot;</pre>",
            "<button type=\"button\" class=\"copy\" data-copy=\"byhand-aiken-lms\" hidden=\"\">Copy commands</button>",
            "</details><h3>The rules, briefly</h3><ul class=\"rules\"><li>Change only the program (program.flat.hex) and its source.</li>",
            "<p class=\"enter-links\"><a href=\"../how/index.html\">How it works</a> · <a href=\"https://github.com/Ryun1/cardano-pq-challenges/blob/main/challenges/aiken-lms/RULES.md\"",
        ];
        let mut at = 0;
        for want in order {
            let i = e[at..]
                .find(want)
                .unwrap_or_else(|| panic!("{want}\n---\n{e}"));
            at += i + want.len();
        }
        assert!(e.contains("<code>gh repo fork Ryun1/cardano-pq-challenges --clone</code>"));
        assert!(e.contains("Change <code>yourlogin-short-name</code> to your GitHub login"));
        // Nothing of the old flow: no id paste block, no `cb patch` chain, no agent line,
        // no SUBMITTING.md steps or limits.
        for gone in [
            "ID=",
            "cb patch",
            "$ID",
            "enter-setup",
            "agent-prompt",
            "agent.md and follow it",
            "class=\"steps\"",
            "Limits",
            "builds-on-note",
        ] {
            assert!(!e.contains(gone), "{gone}: {e}");
        }
        // Nothing a Copy button copies holds `#`, `<` or `>` (the prompt is for an agent,
        // the commands for a shell).
        let block = &e[e.find("id=\"byhand-aiken-lms\" tabindex=\"0\">").unwrap()..];
        let block = &block[..block.find("</pre>").unwrap()];
        assert!(!block.contains(['#', '<']), "{block}");
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
    }

    /// Closed: the sentence and nothing else. Pending patch mode: the note and the generated
    /// prompt. In place: the editable paths, the steps, PROMPT.md and the limits.
    #[test]
    fn enter_in_every_state_and_mode() {
        let mut c = json!({"slug": "z", "title": "Z", "state": "closed", "direction": "maximise", "metric": "m",
            "submission_mode": "patch", "min_improvement_bips": 100, "editable": ["a/"], "max_bytes": 64,
            "max_patch_bytes": 32, "baseline": {"value": 1.0, "at": "2026-12-01T00:00:00Z"}, "record": null,
            "to_beat": 1.01, "attempts": [], "prompt": "Go.", "agent": "z/agent.md",
            "submit_steps": ["Fork it. Then edit."],
            "judging": {"statistic": "s", "pairing": "p", "runner": "r", "salted_inputs": false}});
        let enter = |s: &str| s[s.find("id=\"enter\"").unwrap()..].to_string();
        let s = render(&c);
        let e = enter(&s);
        assert!(
            e.contains("This challenge is closed to new submissions."),
            "{e}"
        );
        assert!(
            !e.contains("cb work") && !e.contains("agent-prompt") && !e.contains("Limits"),
            "{e}"
        );
        c["state"] = "pending".into();
        c["baseline"] = Value::Null;
        let s = render(&c);
        assert!(
            s.contains("No baseline has been scored yet") && s.contains("cb work z"),
            "{s}"
        );
        // Patch mode: the generated prompt, not PROMPT.md, the agent line or the steps.
        assert!(
            s.contains("<pre class=\"code\" id=\"prompt-z\" tabindex=\"0\">Join the "),
            "{s}"
        );
        assert!(
            !s.contains("agent-prompt") && !s.contains("follow it.") && !s.contains("step-head"),
            "{s}"
        );
        assert_eq!(
            s.matches("<button type=\"button\" class=\"copy\"").count(),
            2,
            "{s}"
        );
        // Without display rules: the limits in their place, as before.
        assert!(!s.contains("The rules, briefly"), "{s}");
        assert!(
            s.contains("<dt>Patch file</dt>") && s.contains("at most 32 bytes"),
            "{s}"
        );
        // RULES.md is linked only when `cb feed` found it (and the repository is public).
        let mut public = cfg();
        public.repo = Some("o/r".into());
        let page = |c: &Value| {
            challenge_page(c, &json!({}), &public, "2026-12-05T00:00:00Z", "https://x")
                .as_str()
                .to_string()
        };
        assert!(!page(&c).contains("RULES.md"));
        let mut with_rules = c.clone();
        with_rules["rules_file"] = true.into();
        assert!(
            page(&with_rules).contains("https://github.com/o/r/blob/main/challenges/z/RULES.md\"")
        );
        c["submission_mode"] = "inplace".into();
        c["state"] = "open".into();
        let s = render(&c);
        assert!(
            s.contains("Open a pull request that changes only <code>challenges/z/a/</code>."),
            "{s}"
        );
        // In place: today's content, the PROMPT.md text, agent line, steps and limits.
        assert!(
            s.contains("<pre id=\"agent-prompt\">Go.</pre>")
                && s.contains("Read https://x/z/agent.md and follow it.")
        );
        assert!(s.contains("<span class=\"step-head\">Fork it.</span> <span class=\"step-body\">Then edit.</span>"), "{s}");
        assert!(
            s.contains("<dt>Tree</dt>") && s.contains("at most 64 bytes"),
            "{s}"
        );
        assert!(
            !s.contains("prompt-z") && !s.contains("By hand") && !s.contains("cb submit"),
            "{s}"
        );
        // How it is judged is How it works' now (judging.rs).
        for gone in [
            "How it is judged",
            "A maintainer merges it.",
            "Large jumps",
            "id=\"not-checked\"",
            "id=\"why\"",
        ] {
            assert!(!s.contains(gone), "{gone}: {s}");
        }
        // Closed before any run on main: no "Final record –".
        let mut never = c.clone();
        never["state"] = "closed".into();
        never["baseline"] = Value::Null;
        never["record"] = Value::Null;
        let n = render(&never);
        assert!(
            n.contains("Closed without a result.") && !n.contains("Final record"),
            "{n}"
        );
    }
}
