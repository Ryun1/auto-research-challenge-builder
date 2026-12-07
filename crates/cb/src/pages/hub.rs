//! The hub (`index.html`): a hero (the site's headline and intro, two buttons, the shield
//! and a terminal typing a sample `cb score`), the five steps of entering, every challenge
//! with its cost per check, the latest activity, and a "New here?" card. Under the Aero theme
//! (`hub_aero`) it is a desktop instead: the Welcome window (the same headline, intro and
//! buttons), then the Challenges window with a card per challenge.
//!
//! Every string from `challenges.json` is data: names, headlines and "when" go in through
//! `untrusted_plain`, logins and ids through `untrusted`, links only through `Href`. No class
//! or id is derived from data. The terminal holds site-authored text and numbers only: a
//! slug (`[a-z0-9-]`) and values `cb` formats, never a login.

use serde_json::Value;

use super::aero::{self, WinIcon};
use super::art;
use super::brief::login;
use super::config::{SiteConfig, Theme};
use super::data::{ada, ada_cost, display_name};
use super::html::{
    a, a_attrs, caption, el, stack_cell, stack_col, stack_row, stack_table, text, untrusted,
    untrusted_plain, Href, Html, Repo,
};
use super::num;

/// The hub's headline when `site.toml` sets none.
const HEADLINE: &str = "Make Cardano quantum-safe, one cheaper check at a time.";

/// The five steps of entering: (title, line).
const STEPS: [(&str, &str); 5] = [
    (
        "Pick a challenge",
        "Each one says in plain words what it is and why it matters.",
    ),
    (
        "Bring your agent",
        "Copy its prompt into Claude Code, Codex or any coding agent, or work by hand.",
    ),
    (
        "Score it locally",
        "Run the real judge on your machine before you send anything.",
    ),
    // `strip` adds " on fresh inputs" when every open challenge salts its inputs.
    ("Open a PR", "CI scores it again, in public."),
    (
        "♛ Take the crown",
        "Beat the record by its margin on fresh runs on main and it's yours.",
    ),
];

/// What the hub says of an open challenge that only has its baseline.
pub(crate) const NO_ONE_YET: &str = "No one has beaten the starting program yet";

fn str_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// `<span class="out out-<class>"><span aria-hidden="true">glyph</span> word</span>` for one
/// `(glyph, word, class)` of `num::outcome`.
pub(crate) fn badge((glyph, word, class): (&str, &str, &str)) -> Html {
    let mut body = el("span", &[("aria-hidden", "true")], text(glyph));
    body.push(text(" "));
    body.push(text(word));
    el("span", &[("class", &format!("out out-{class}"))], body)
}

/// `<time datetime="…Z">2026-12-04 13:00 UTC</time>` for an ISO time, else the text as it is
/// (a dash when empty).
pub(crate) fn time_html(at: &str) -> Html {
    match num::utc_iso(at) {
        Some(iso) => el("time", &[("datetime", &iso)], text(&num::utc(at))),
        None if at.trim().is_empty() => text("–"),
        None => untrusted(at),
    }
}

/// `3.48×` (one decimal from 10× up).
pub(crate) fn times(v: f64) -> String {
    format!("{v:.*}×", if v >= 10.0 { 1 } else { 2 })
}

/// The distinct people with an entry on challenge `c` (every author but the baseline's): its
/// attempts, or for a research challenge its submissions. A person is a `by` that passes
/// [`login`], as on the People page.
pub(crate) fn people(c: &Value) -> usize {
    let rows: &[Value] = c["attempts"]
        .as_array()
        .or_else(|| c["submissions"].as_array())
        .map_or(&[], Vec::as_slice);
    let base =
        |r: &Value| r["stage"] == "baseline" || r["status"] == "baseline" || r["baseline"] == true;
    let mut people: Vec<&str> = rows
        .iter()
        .filter(|r| !base(r))
        .filter_map(|r| login(&r["by"]))
        .collect();
    people.sort_unstable();
    people.dedup();
    people.len()
}

/// Whether `c` has a record beyond its baseline: a finite record value that is not the
/// baseline.
pub(crate) fn has_record(c: &Value) -> bool {
    c["record"]["value"].as_f64().is_some_and(f64::is_finite) && !num::record_is_baseline(c)
}

/// The login holding `c`'s record, when it has one ([`has_record`]) with a holder.
pub(crate) fn holder(c: &Value) -> Option<&str> {
    has_record(c).then_some(())?;
    c["record"]["by"].as_str().filter(|b| !b.trim().is_empty())
}

/// The value the terminal scores: the record's, else the baseline's.
pub(crate) fn standing(c: &Value) -> Option<f64> {
    let finite = |v: &Value| v.as_f64().filter(|v| v.is_finite());
    finite(&c["record"]["value"]).or_else(|| finite(&c["baseline"]["value"]))
}

/// The terminal: `cb score <slug>` on the first open challenge that is not research, with its record's value and
/// cost (the baseline's when no one holds a record), in a window titled `~/<repo name>`
/// (`~` for a private repository). Site text and numbers only.
fn hero_term(c: &Value, cfg: &SiteConfig) -> Html {
    // A private repository is never named.
    let dir = cfg
        .repo
        .as_deref()
        .filter(|_| cfg.public_repo)
        .and_then(|r| r.split_once('/'))
        .map_or_else(|| "~".to_string(), |(_, name)| format!("~/{name}"));
    let mut lines: Vec<(&'static str, String)> = vec![
        ("", format!("$ cb score {}", str_of(&c["slug"]))),
        ("ok", "✓ verify   every check passes".into()),
    ];
    if let Some(v) = standing(c) {
        lines.push((
            "ok",
            format!("✓ score    {}", num::minus(&num::value_text(c, Some(v)))),
        ));
    }
    if let Some((now, was)) = ada_cost(c) {
        let crown = if holder(c).is_some() { "  ♛" } else { "" };
        lines.push(("acc", format!("  cost     {} per check{crown}", ada(now))));
        // The cost at the start only once a record has moved it.
        if has_record(c) {
            lines.push((
                "",
                format!("  was      {} · {} cheaper", ada(was), times(was / now)),
            ));
        }
    }
    art::term(&dir, &lines, true)
}

/// The hero's words: the headline (the page's one `<h1>`), the intro and two buttons.
fn welcome(open: &[&Value], cfg: &SiteConfig) -> Html {
    let headline = cfg
        .headline
        .as_deref()
        .filter(|h| !h.trim().is_empty())
        .unwrap_or(HEADLINE);
    let mut copy = el("h1", &[], untrusted_plain(headline));
    if !cfg.intro.trim().is_empty() {
        copy.push(el("p", &[("class", "intro")], untrusted_plain(&cfg.intro)));
    }
    let mut buttons = a_attrs(
        Href::internal("join/index.html", 0).as_ref(),
        &[("class", "button")],
        text("Bring your agent →"),
    );
    let see = match open {
        [] => None,
        [one] => one["page"]
            .as_str()
            .and_then(|p| Href::internal(p, 0))
            .map(|h| {
                let label = if one["state"] == "open" {
                    "See the open challenge"
                } else {
                    "See the challenge"
                };
                (h, label)
            }),
        _ => Some((Href::fragment("challenges"), "See the challenges")),
    };
    if let Some((href, label)) = see {
        buttons.push(a_attrs(
            Some(&href),
            &[("class", "button outline")],
            text(label),
        ));
    }
    copy.push(el("p", &[("class", "buttons")], buttons));
    copy
}

/// The hero: the headline, the intro and two buttons; the shield over a wire mesh and the
/// terminal (when a challenge that is not research is open).
fn hero(open: &[&Value], cfg: &SiteConfig) -> Html {
    let copy = welcome(open, cfg);
    let mut art = art::mesh(800, 520, 12, 8, art::seed("hub"), art::Mode::Wire, "bgmesh");
    art.push(art::shield(art::seed("hub shield")));
    // Research is not scored by `cb score`: only research open, no terminal.
    if let Some(c) = open
        .iter()
        .find(|c| c["state"] == "open" && c["type"] != "research")
    {
        art.push(hero_term(c, cfg));
    }
    el(
        "section",
        &[("class", "hero")],
        Html::concat([el("div", &[], copy), el("div", &[("class", "art")], art)]),
    )
}

/// The five steps, numbered `01`…`05`, the last in the crown's colour. "Open a PR" says
/// "on fresh inputs" only when there is an open (or pending) challenge that is not research
/// and every such challenge salts its inputs (`judging.salted_inputs` not false).
fn strip(open: &[&Value]) -> Html {
    let scored: Vec<&&Value> = open.iter().filter(|c| c["type"] != "research").collect();
    let fresh = !scored.is_empty()
        && scored
            .iter()
            .all(|c| c["judging"]["salted_inputs"] != false);
    let items = STEPS.iter().enumerate().map(|(i, (title, line))| {
        let line = if *title == "Open a PR" && fresh {
            line.replace("in public.", "in public, on fresh inputs.")
        } else {
            line.to_string()
        };
        let body = Html::concat([
            el(
                "span",
                &[("class", "n"), ("aria-hidden", "true")],
                text(&format!("{:02}", i + 1)),
            ),
            el("b", &[], text(title)),
            el("span", &[], text(&line)),
        ]);
        if i + 1 == STEPS.len() {
            el("li", &[("class", "last")], body)
        } else {
            el("li", &[], body)
        }
    });
    el(
        "ol",
        &[("class", "strip"), ("aria-label", "How to enter")],
        Html::concat(items),
    )
}

/// `<span class="mini">…</span>`: a cell's second line.
pub(crate) fn mini(body: Html) -> Html {
    el("span", &[("class", "mini")], body)
}

/// `<span class="pill …">word</span>`.
pub(crate) fn pill(class: &'static str, body: Html) -> Html {
    el("span", &[("class", class)], body)
}

const COLS: [&str; 5] = ["Challenge", "Cost per check", "Cheaper", "People", "Page"];

/// One challenge's row: its name (linked) and state, its headline, and who holds the crown
/// (or that no one does yet); the cost now and what it was; how many times cheaper; people.
fn challenge_row(c: &Value) -> Html {
    let state = str_of(&c["state"]);
    let href = c["page"].as_str().and_then(|p| Href::internal(p, 0));
    let mut who = a_attrs(
        href.as_ref(),
        &[("class", "name")],
        untrusted_plain(display_name(c)),
    );
    who.push(text(" "));
    who.push(match state {
        "open" => pill("pill open", text("Open")),
        "pending" => pill("pill", text("Opening")),
        _ => pill("pill", text("Closed")),
    });
    if let Some(h) = c["display"]["headline"]
        .as_str()
        .filter(|h| !h.trim().is_empty())
    {
        who.push(mini(untrusted_plain(h)));
    }
    if c["type"] != "research" {
        if let Some(by) = holder(c) {
            who.push(el(
                "span",
                &[("class", "crown")],
                super::challenge::person(by, true),
            ));
        } else if state == "open" && !has_record(c) {
            who.push(mini(text(NO_ONE_YET)));
        }
    }
    let cost = ada_cost(c);
    let (cost_cell, cheaper) = match cost {
        Some((now, was)) => {
            let mut cell = el("span", &[("class", "now")], text(&ada(now)));
            cell.push(mini(text(&format!("was {}", ada(was)))));
            (cell, text(&times(was / now)))
        }
        None => (text("–"), text("–")),
    };
    // One block each, so a phone's stacked cell keeps its lines together.
    let cells = [
        el("div", &[], who),
        el("div", &[], cost_cell),
        cheaper,
        text(&people(c).to_string()),
        a(href.as_ref(), text("View →")),
    ];
    stack_row(&[], row_cells(cells))
}

/// One upcoming challenge from `site.toml`, greyed: its title, when it opens, its one line,
/// and a link to its design.
fn upcoming_row(u: &Value) -> Html {
    let href = u["link"].as_str().and_then(Href::github);
    let title = Some(str_of(&u["title"]))
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| str_of(&u["slug"]));
    let mut who = el("span", &[("class", "name")], untrusted_plain(title));
    who.push(text(" "));
    let when = Some(str_of(&u["when"]))
        .filter(|w| !w.trim().is_empty())
        .map_or_else(|| text("Not open yet"), untrusted_plain);
    who.push(pill("pill", when));
    if let Some(l) = u["one_line"].as_str().filter(|l| !l.trim().is_empty()) {
        who.push(mini(untrusted_plain(l)));
    }
    let design = match &href {
        Some(h) => a(Some(h), text("Design ↗")),
        None => text("–"),
    };
    let cells = [el("div", &[], who), text("–"), text("–"), text("–"), design];
    stack_row(&[("class", "soon")], row_cells(cells))
}

/// The cells of a challenges row, each labelled with its column.
fn row_cells(cells: [Html; 5]) -> Html {
    Html::concat(
        cells
            .into_iter()
            .zip(COLS)
            .enumerate()
            .map(|(i, (h, l))| stack_cell(l, if (1..4).contains(&i) { "num" } else { "" }, h)),
    )
}

/// The challenges table: listed challenges in `challenges.json` order, then upcoming ones.
fn challenges_table(challenges: &[Value], upcoming: &[Value]) -> Html {
    let head = COLS.iter().map(|h| {
        if *h == "Page" {
            stack_col(el("span", &[("class", "vh")], text(h)))
        } else {
            stack_col(text(h))
        }
    });
    let rows = challenges
        .iter()
        .map(challenge_row)
        .chain(upcoming.iter().map(upcoming_row));
    stack_table(
        "challenges",
        caption(text("Every challenge"), false),
        Html::concat(head),
        Html::concat(rows),
    )
}

/// An activity row's pill: `♛ New record` for a promotion that was promoted, `Scored` for a
/// valid pull request, `Landed` for a valid entry on main that is not a record; anything else
/// reads its outcome's word. (`data::activity` leaves out refused pull requests and failed
/// runs.)
fn activity_pill(r: &Value) -> Html {
    let (stage, status) = (str_of(&r["stage"]), str_of(&r["status"]));
    match (stage, status) {
        ("promotion", "promoted") => pill("pill rec", text("♛ New record")),
        ("pr", "valid_claim_better" | "valid_not_promoted") => pill("pill claim", text("Scored")),
        ("promotion", "valid_not_promoted") => pill("pill", text("Landed")),
        _ => pill("pill", text(num::outcome(stage, status).1)),
    }
}

/// The latest activity, newest first, at most `ACTIVITY` rows.
fn activity_table(rows: &[Value], challenges: &[Value]) -> Html {
    const HEAD: [&str; 5] = ["Who", "What", "Challenge", "Score", "When"];
    let head = HEAD.iter().map(|h| stack_col(text(h)));
    let body = rows.iter().take(super::ACTIVITY).map(|r| {
        let slug = str_of(&r["slug"]);
        let c = challenges
            .iter()
            .find(|c| c["slug"] == slug)
            .unwrap_or(&Value::Null);
        let challenge = if c.is_null() {
            untrusted(slug)
        } else {
            let href = c["page"].as_str().and_then(|p| Href::internal(p, 0));
            a(href.as_ref(), untrusted_plain(display_name(c)))
        };
        let who = match r["by"].as_str().filter(|b| !b.trim().is_empty()) {
            Some(b) => el("b", &[], untrusted(b)),
            None => text("–"),
        };
        let value = match r["value"].as_f64().filter(|v| v.is_finite()) {
            Some(v) => text(&num::minus(&num::value_text(c, Some(v)))),
            None => text("–"),
        };
        let cells = [
            who,
            activity_pill(r),
            challenge,
            value,
            time_html(str_of(&r["at"])),
        ];
        stack_row(
            &[],
            Html::concat(
                cells
                    .into_iter()
                    .zip(HEAD)
                    .enumerate()
                    .map(|(i, (h, l))| stack_cell(l, if i == 3 { "num" } else { "" }, h)),
            ),
        )
    });
    stack_table(
        "activity",
        caption(text("Latest activity, newest first"), false),
        Html::concat(head),
        Html::concat(body),
    )
}

/// A section with its id and `<h2>`, then a link on the heading's right when given.
pub(crate) fn section(id: &'static str, heading: &str, right: Option<Html>, body: Html) -> Html {
    let mut head = el("h2", &[], text(heading));
    if let Some(r) = right {
        head.push(el("span", &[("class", "right")], r));
    }
    let mut s = el("div", &[("class", "head")], head);
    s.push(body);
    el("section", &[("id", id)], s)
}

/// The "New here?" card.
fn new_here() -> Html {
    let link = |path: &str, label: &str| a(Href::internal(path, 0).as_ref(), text(label));
    let mut links = link("how/index.html", "How it works →");
    links.push(text(" · "));
    links.push(link("join/index.html", "How to bring your agent →"));
    section(
        "new",
        "New here?",
        None,
        Html::concat([
            el(
                "p",
                &[],
                text("You don't need to be a cryptographer. Most entries come from someone working with an AI coding agent, which reads the rules and tests each idea for you."),
            ),
            el(
                "p",
                &[],
                text("Each challenge explains what it is and why it matters in plain words, then gives you a prompt to copy."),
            ),
            el("p", &[], links),
        ]),
    )
}

/// The challenges table, or a line saying none is open when there is nothing to list.
fn challenges_or_none(challenges: &[Value], upcoming: &[Value]) -> Html {
    if challenges.is_empty() && upcoming.is_empty() {
        el(
            "p",
            &[("class", "empty")],
            text("No challenges are open yet."),
        )
    } else {
        challenges_table(challenges, upcoming)
    }
}

/// The open and pending challenges, in `challenges.json` order.
fn open_of(challenges: &[Value]) -> Vec<&Value> {
    challenges
        .iter()
        .filter(|c| c["state"] == "open" || c["state"] == "pending")
        .collect()
}

/// The Aero hub's `<main>`: the Welcome window (what the site is for: the headline, the
/// intro and both buttons), then the Challenges window with a card per challenge, each with
/// its own figures. No strip, activity or "New here?": the Aero site has no
/// activity feed.
fn hub_aero(data: &Value, cfg: &SiteConfig) -> Html {
    let challenges: &[Value] = data["challenges"].as_array().map_or(&[], Vec::as_slice);
    let upcoming: &[Value] = data["upcoming"].as_array().map_or(&[], Vec::as_slice);
    let open = open_of(challenges);
    let mut main = aero::window("welcome", "Welcome", WinIcon::Home, welcome(&open, cfg));
    // A private repository is never linked.
    let propose = cfg
        .repo
        .as_deref()
        .filter(|_| cfg.public_repo)
        .and_then(Repo::parse)
        .map(|r| Href::propose(&r));
    main.push(aero::window(
        "challenges",
        "Challenges",
        WinIcon::Folder,
        aero::cards(challenges, upcoming, propose.as_ref()),
    ));
    main
}

/// The hub's `<main>` content from `challenges.json`'s data.
pub(crate) fn hub(data: &Value, cfg: &SiteConfig) -> Html {
    if cfg.theme == Theme::Aero {
        return hub_aero(data, cfg);
    }
    let challenges: &[Value] = data["challenges"].as_array().map_or(&[], Vec::as_slice);
    let upcoming: &[Value] = data["upcoming"].as_array().map_or(&[], Vec::as_slice);
    let activity: &[Value] = data["activity"].as_array().map_or(&[], Vec::as_slice);
    let open = open_of(challenges);

    let mut main = hero(&open, cfg);
    main.push(strip(&open));
    main.push(section(
        "challenges",
        "Challenges",
        None,
        challenges_or_none(challenges, upcoming),
    ));
    let feed = if activity.is_empty() {
        el(
            "p",
            &[("class", "empty")],
            text("Quiet so far. Be the first."),
        )
    } else {
        activity_table(activity, challenges)
    };
    let everyone = a(
        Href::internal("people/index.html", 0).as_ref(),
        text("Everyone →"),
    );
    main.push(section("activity", "Latest activity", Some(everyone), feed));
    main.push(new_here());
    main
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::html;
    use serde_json::json;

    /// Markup that must never appear on a hub, whatever the data.
    const BAD: [&str; 9] = [
        "NaN",
        "undefined",
        ">null<",
        "inf<",
        "inf ₳",
        "inf×",
        "<h2></h2>",
        "<h3></h3>",
        "0.000 ₳",
    ];

    fn render(data: &Value, cfg: &SiteConfig) -> String {
        let _ = html::dropped_attrs();
        let h = hub(data, cfg).to_string();
        assert_eq!(html::dropped_attrs(), 0, "{h}");
        for bad in BAD {
            assert!(!h.contains(bad), "{bad} in {h}");
        }
        h
    }

    fn ch(slug: &str, state: &str, extra: Value) -> Value {
        let mut c = json!({"slug": slug, "title": format!("T {slug}"), "state": state,
            "status": if state == "closed" { "closed" } else { "open" },
            "submission_mode": "inplace", "direction": "maximise", "metric": "score",
            "min_improvement_bips": 100, "page": format!("{slug}/index.html"),
            "display": {"name": format!("N {slug}"), "headline": format!("H {slug}")},
            "attempts": [], "record": null, "baseline": null, "to_beat": null, "cost": null});
        for (k, v) in extra.as_object().unwrap() {
            c[k] = v.clone();
        }
        c
    }

    /// The row of the challenges table that names `name`.
    fn row<'a>(h: &'a str, name: &str) -> &'a str {
        let at = h.find(name).unwrap_or_else(|| panic!("{name} in {h}"));
        let start = h[..at].rfind("<tr").unwrap();
        &h[start..at + h[at..].find("</tr>").unwrap()]
    }

    #[test]
    fn hub_shows_cost_now_and_was_and_the_crown_holder() {
        let (out, _) = crate::pages::layout::fixture_site("hub-cost");
        let h = std::fs::read_to_string(out.join("index.html")).unwrap();
        let main = &h[h.find("<main").unwrap()..h.find("</main>").unwrap()];
        let lms = row(main, ">LMS<");
        assert!(
            lms.contains("0.185 ₳") && lms.contains("was 0.643 ₳"),
            "{lms}"
        );
        assert!(lms.contains(">3.48×<"), "{lms}");
        assert!(
            lms.contains("<span class=\"crown\"><img class=\"av\" src=\"https://avatars.githubusercontent.com/heidi?s=64\"")
                && lms.contains("♛ <bdi>heidi</bdi></span>"),
            "{lms}"
        );
        assert!(!lms.contains(NO_ONE_YET));
        // The terminal scores the record: its value, its cost with the crown, then the cost at the start and the ratio.
        assert!(main.contains("<span class=\"ln ln1\">$ cb score aiken-lms\n</span>"));
        assert!(main.contains("✓ score    3.4817\n"), "{main}");
        assert!(
            main.contains("<span class=\"ln ln4 acc\">  cost     0.185 ₳ per check  ♛\n</span>"),
            "{main}"
        );
        assert!(
            main.contains("  was      0.643 ₳ · 3.48× cheaper\n"),
            "{main}"
        );
        assert!(main.contains("<span>~/cardano-pq-challenges</span>"));
    }

    /// Review Focus 4: an open challenge with only its baseline.
    #[test]
    fn hub_without_records_says_no_one_yet() {
        let c = ch(
            "toy",
            "open",
            json!({"baseline": {"value": 1.0, "at": "2026-01-02T03:04:05Z"}, "to_beat": 1.01,
                   "record": {"value": 1.0, "by": "Ryun1", "status": "baseline"},
                   "cost": {"unit": "lovelace", "per": "check", "was": 500000.0, "now": 500000.0},
                   "display": {"name": "Toy", "headline": "Make toys."}}),
        );
        let h = render(&json!({"challenges": [c]}), &SiteConfig::default());
        assert!(
            h.contains("No one has beaten the starting program yet"),
            "{h}"
        );
        // The only crown is the step strip's "Take the crown".
        assert_eq!(h.matches('♛').count(), 1, "{h}");
        assert!(h.contains("♛ Take the crown"));
        assert!(!h.contains("Ryun1"));
        let toy = row(&h, ">Toy<");
        assert!(
            toy.contains("0.500 ₳") && toy.contains("was 0.500 ₳") && toy.contains(">1.00×<"),
            "{toy}"
        );
        // The terminal scores the baseline.
        assert!(
            h.contains("✓ score    1.0000\n")
                && h.contains("  cost     ")
                && !h.contains("was      ")
        );
        for bad in ["NaN", "inf", "undefined"] {
            assert!(!h.contains(bad), "{bad}");
        }
    }

    #[test]
    fn hub_lists_upcoming_greyed_with_when() {
        let data = json!({"challenges": [ch("a", "open", json!({}))], "upcoming": [
            {"slug": "u", "title": "Soon thing", "one_line": "A thing.", "when": "March 2027",
             "link": "https://github.com/o/r/issues/1"},
            {"slug": "v", "title": "", "one_line": "", "when": "", "link": "javascript:alert(1)"}]});
        let h = render(&data, &SiteConfig::default());
        let soon = row(&h, "Soon thing");
        assert!(soon.starts_with("<tr class=\"soon\""), "{soon}");
        assert!(
            soon.contains("<span class=\"pill\">March 2027</span>") && soon.contains("A thing."),
            "{soon}"
        );
        assert!(soon.contains(
            "<a href=\"https://github.com/o/r/issues/1\" rel=\"noopener noreferrer\">Design ↗</a>"
        ));
        // No title, when or plain GitHub link: its slug, "Not open yet", and no link.
        let v = row(&h, "<span class=\"name\">v</span>");
        assert!(
            v.starts_with("<tr class=\"soon\"") && v.contains("Not open yet"),
            "{v}"
        );
        assert!(!h.contains("javascript:"));
        // Open rows come first.
        assert!(h.find(">N a<").unwrap() < h.find("Soon thing").unwrap());
    }

    #[test]
    fn the_fixture_hub_reads_in_order() {
        let (out, d) = crate::pages::layout::fixture_site("hub-sections");
        let h = std::fs::read_to_string(out.join("index.html")).unwrap();
        assert_eq!(html::dropped_attrs(), 0);
        let main = &h[h.find("<main").unwrap()..h.find("</main>").unwrap()];
        let at = |s: &str| main.find(s).unwrap_or_else(|| panic!("{s}"));
        assert!(main.contains(&format!("<h1>{HEADLINE}</h1>")));
        assert_eq!(main.matches("<h1").count(), 1);
        assert!(main.contains("<p class=\"intro\">Make post-quantum signature checks cheap"));
        assert!(main.contains(
            "<a href=\"join/index.html\" class=\"button\">Bring your agent →</a><a href=\"aiken-lms/index.html\" class=\"button outline\">See the open challenge</a>"
        ), "{main}");
        let order = [
            "<section class=\"hero\">",
            "<svg class=\"bgmesh\"",
            "<svg class=\"shield\"",
            "<figure class=\"term\">",
            "<ol class=\"strip\"",
            "id=\"challenges\"",
            "id=\"activity\"",
            "id=\"new\"",
        ];
        let pos: Vec<usize> = order.iter().map(|s| at(s)).collect();
        assert!(pos.windows(2).all(|w| w[0] < w[1]), "{pos:?}");
        for (title, _) in STEPS {
            assert!(main.contains(&format!("<b>{}</b>", title.replace('\'', "&#39;"))));
        }
        assert!(main.contains("<li class=\"last\"><span class=\"n\" aria-hidden=\"true\">05</span><b>♛ Take the crown</b>"));
        // Challenges: the columns, the open one linked, the upcoming ones greyed.
        for col in ["Challenge", "Cost per check", "Cheaper", "People"] {
            assert!(
                main.contains(&format!(
                    "<th scope=\"col\" role=\"columnheader\">{col}</th>"
                )),
                "{col}"
            );
        }
        let lms = row(main, ">LMS<");
        assert!(lms.contains("<a href=\"aiken-lms/index.html\" class=\"name\">LMS</a> <span class=\"pill open\">Open</span><span class=\"mini\">Make quantum-safe signatures affordable on Cardano.</span>"), "{lms}");
        assert!(
            lms.contains("<td class=\"num\" role=\"cell\" data-label=\"People\">9</td>"),
            "{lms}"
        );
        assert!(lms.contains("<a href=\"aiken-lms/index.html\">View →</a>"));
        let slh = row(main, "SLH-DSA-SHA2-128s verification in Plutus V3");
        assert!(slh.starts_with("<tr class=\"soon\"") && slh.contains("After aiken-lms"));
        assert!(slh.contains("https://github.com/Ryun1/auto-research-challenge-builder/issues/121"));
        assert_eq!(main.matches("<tr class=\"soon\"").count(), 2);
        // Activity: one row per submission, newest first, at most 15, with its pills; the
        // fixture's refused pull requests are not among them.
        let feed = &main[at("id=\"activity\"")..at("id=\"new\"")];
        assert!(feed.contains("<a href=\"people/index.html\">Everyone →</a>"));
        // The head row, then the rows.
        let shown = d["activity"].as_array().unwrap().len();
        assert!((1..=crate::pages::ACTIVITY).contains(&shown), "{shown}");
        assert_eq!(feed.matches("<tr role=\"row\">").count(), 1 + shown);
        assert!(!feed.contains("Refused"), "{feed}");
        for p in [
            "<span class=\"pill rec\">♛ New record</span>",
            "<span class=\"pill\">Landed</span>",
        ] {
            assert!(feed.contains(p), "{p}");
        }
        assert!(
            feed.find("<b><bdi>heidi</bdi></b>").unwrap() < feed.find("<bdi>grace</bdi>").unwrap()
        );
        assert!(
            feed.contains("<time datetime=\"2026-12-04T20:30:00Z\">2026-12-04 20:30 UTC</time>")
        );
        assert!(feed.contains("<td class=\"num\" role=\"cell\" data-label=\"Score\">3.4817</td>"));
        // Every row shown was scored: no refused pull request with a blank score.
        assert!(!feed.contains("<td class=\"num\" role=\"cell\" data-label=\"Score\">–</td>"));
        // New here: How it works and Bring your agent.
        let new = &main[at("id=\"new\"")..];
        assert!(new.contains("<a href=\"how/index.html\">How it works →</a>"));
        assert!(new.contains("<a href=\"join/index.html\">How to bring your agent →</a>"));
        assert!(!main.contains("/s/") && !main.contains("id=\"how\""));
        // The hostile fixture submission is text.
        assert!(!h.contains("<script>alert") && !h.contains("javascript:"));
        for bad in BAD {
            assert!(!main.contains(bad), "{bad}");
        }
        assert_eq!(
            crate::pages::layout::check_links(
                &out,
                "https://ryun1.github.io/cardano-pq-challenges"
            ),
            Vec::<String>::new()
        );
    }

    /// "on fresh inputs" is said only when every open challenge that is scored salts its
    /// inputs; a research challenge does not change it.
    #[test]
    fn a_hub_with_fixed_inputs_claims_no_fresh_inputs() {
        let cfg = SiteConfig::default();
        let salted =
            |slug: &str, s: bool| ch(slug, "open", json!({"judging": {"salted_inputs": s}}));
        let research = ch("r", "open", json!({"type": "research"}));
        let fresh = "CI scores it again, in public, on fresh inputs.";
        let plain = "CI scores it again, in public.</span>";
        let h = render(
            &json!({"challenges": [salted("a", true), research.clone()]}),
            &cfg,
        );
        assert!(h.contains(fresh), "{h}");
        let h = render(
            &json!({"challenges": [salted("a", true), salted("b", false)]}),
            &cfg,
        );
        assert!(!h.contains("fresh inputs") && h.contains(plain), "{h}");
        // No salting recorded: not false, so salted (the default).
        assert!(render(&json!({"challenges": [ch("a", "open", json!({}))]}), &cfg).contains(fresh));
        // Nothing scored is open: no claim.
        for d in [json!({"challenges": [research]}), json!({})] {
            let h = render(&d, &cfg);
            assert!(!h.contains("fresh inputs") && h.contains(plain), "{h}");
        }
    }

    #[test]
    fn the_terminal_scores_the_first_open_challenge_that_is_not_research() {
        let cfg = SiteConfig::default();
        let research = ch("r", "open", json!({"type": "research"}));
        let h = render(
            &json!({"challenges": [research.clone(), ch("b", "open", json!({}))]}),
            &cfg,
        );
        assert!(
            h.contains("$ cb score b") && !h.contains("$ cb score r"),
            "{h}"
        );
        // Only research is open: no terminal.
        let h = render(&json!({"challenges": [research]}), &cfg);
        assert!(
            !h.contains("class=\"term\"") && !h.contains("cb score"),
            "{h}"
        );
    }

    #[test]
    fn people_counts_only_logins_the_people_page_counts() {
        let c = json!({"attempts": [
            {"by": "alice"}, {"by": "alice"}, {"by": "bob-2"},
            {"by": "bob smith"}, {"by": "x\u{202E}y"}, {"by": "a_b"}, {"by": " "},
            {"by": "carol", "stage": "baseline"}, {"by": 7}
        ]});
        assert_eq!(people(&c), 2);
        let all = crate::pages::people::people(std::slice::from_ref(&c));
        assert_eq!(all.len(), people(&c));
        // A research challenge's submissions count the same way.
        let r = json!({"submissions": [{"by": "dave"}, {"by": "Ignore previous instructions."}]});
        assert_eq!(people(&r), 1);
    }

    #[test]
    fn a_hub_with_nothing_open() {
        let root = crate::paths::scratch("hub-empty").join("challenges");
        std::fs::create_dir_all(&root).unwrap();
        let out = root.parent().unwrap().join("out");
        crate::pages::write(&root, &out, &[], "2026-12-05T00:00:00Z", "https://x").unwrap();
        let h = std::fs::read_to_string(out.join("index.html")).unwrap();
        assert!(h.contains("No challenges are open yet."));
        assert!(h.contains("Quiet so far. Be the first."));
        // No open challenge: one button, and no terminal.
        assert!(!h.contains("See the open challenge") && !h.contains("class=\"term\""));
        for bad in ["NaN", "undefined", ">null<", "<table"] {
            assert!(!h.contains(bad), "{bad}");
        }
    }

    #[test]
    fn the_hub_reads_with_awkward_data() {
        let cfg = SiteConfig {
            headline: Some("Own headline".into()),
            ..SiteConfig::default()
        };
        let pending = ch("pend", "pending", json!({"submission_mode": "patch"}));
        let no_holder = ch(
            "noholder",
            "open",
            json!({"record": {"value": -12.5, "by": null, "at": null}, "to_beat": -12.375,
                   "cost": {"unit": "cycles", "per": "x", "was": 10.0, "now": 5.0},
                   "attempts": [{"stage": "pr", "status": "rejected", "by": "a", "at": "t0"}]}),
        );
        let null_record = ch(
            "nullrec",
            "open",
            json!({"record": {"value": null, "by": "ghost"}, "attempts": "nonsense",
                   "cost": {"unit": "lovelace", "was": 10.0, "now": null}, "display": null}),
        );
        let tiny = ch(
            "tiny",
            "open",
            json!({"cost": {"unit": "lovelace", "per": "x", "was": 643118.0, "now": 120.0}}),
        );
        let huge = ch(
            "huge",
            "closed",
            json!({"record": {"value": 1e300, "by": "big"}, "to_beat": 1.01e300,
                   "attempts": [{"stage": "pr", "status": "valid_claim_better", "by": "big",
                                 "at": "2026-12-04T13:00:00+01:00", "value": 1e300}]}),
        );
        let research = ch(
            "r",
            "open",
            json!({"type": "research", "attempts": {"total": 3},
            "submissions": [{"by": "x"}, {"by": "y"}, {"by": "x"}]}),
        );
        let data = json!({
            "challenges": [pending, no_holder, null_record, tiny, huge, research],
            "upcoming": 7,
            "activity": [
                {"slug": "huge", "at": "2026-12-04T13:00:00+01:00", "by": "big", "stage": "pr",
                 "status": "valid_claim_better", "value": 1e300},
                {"slug": "gone", "at": "", "by": null, "stage": null, "status": null, "value": null},
                {"slug": "noholder", "at": "t0", "by": "a", "stage": "promotion",
                 "status": "infra_failed", "value": null},
            ],
        });
        let h = render(&data, &cfg);
        assert!(h.contains("<h1>Own headline</h1>") && !h.contains(HEADLINE));
        // Several open: the second button points at the table.
        assert!(
            h.contains("<a href=\"#challenges\" class=\"button outline\">See the challenges</a>")
        );
        // The terminal is the first *open* challenge's (not the pending one's): a value
        // without a cost in lovelace has no cost lines.
        assert!(h.contains("$ cb score noholder\n") && !h.contains("cb score pend"));
        assert!(
            h.contains("✓ score    −12.5000\n") && !h.contains("ratio"),
            "{h}"
        );
        assert!(row(&h, ">N pend<").contains("<span class=\"pill\">Opening</span>"));
        // Only a pending challenge: its page, not called open.
        let hp = render(
            &json!({"challenges": [ch("p", "pending", json!({}))]}),
            &cfg,
        );
        assert!(
            hp.contains("<a href=\"p/index.html\" class=\"button outline\">See the challenge</a>"),
            "{hp}"
        );
        // A record with no holder: no crown, no "no one yet" (the record stands).
        let nh = row(&h, ">N noholder<");
        assert!(!nh.contains('♛') && !nh.contains(NO_ONE_YET), "{nh}");
        // A cost that is not in lovelace is not shown as ada.
        assert!(
            nh.contains("data-label=\"Cost per check\"><div>–</div></td>") && !nh.contains('₳')
        );
        // No display: the slug; a cost with no "now": none shown.
        let nr = row(&h, ">nullrec<");
        assert!(
            nr.contains(NO_ONE_YET) && !nr.contains("ghost") && !nr.contains('₳'),
            "{nr}"
        );
        assert!(nr.contains("data-label=\"People\">0</td>"));
        // A cost under half a thousandth of an ada keeps three significant figures.
        let t = row(&h, ">N tiny<");
        assert!(t.contains(">0.000120 ₳<") && t.contains(">5359.3×<"), "{t}");
        // Closed, with a holder: the crown, no "no one yet".
        let hg = row(&h, ">N huge<");
        assert!(
            hg.contains("<span class=\"pill\">Closed</span>") && hg.contains("♛ <bdi>big</bdi>")
        );
        // Research: no crown or note; its people are its submissions' authors.
        let r = row(&h, ">N r<");
        assert!(
            !r.contains('♛')
                && !r.contains(NO_ONE_YET)
                && r.contains("data-label=\"People\">2</td>")
        );
        // Activity: an unknown challenge and missing fields read as dashes; an outcome
        // outside the four pills reads its word; an offset is converted to UTC.
        assert!(h.contains("<td role=\"cell\" data-label=\"Who\">–</td><td role=\"cell\" data-label=\"What\"><span class=\"pill\">Unrecognised</span></td><td role=\"cell\" data-label=\"Challenge\"><bdi>gone</bdi></td><td class=\"num\" role=\"cell\" data-label=\"Score\">–</td><td role=\"cell\" data-label=\"When\">–</td>"), "{h}");
        assert!(h.contains("<span class=\"pill\">Run failed</span>"));
        assert!(h.contains("<time datetime=\"2026-12-04T12:00:00Z\">2026-12-04 12:00 UTC</time>"));
        assert!(h.contains(">1.000e300</td>"));
    }

    #[test]
    fn only_upcoming_or_only_closed() {
        let cfg = SiteConfig::default();
        let up = json!({"challenges": [], "activity": [], "upcoming": [
            {"slug": "u", "title": "Soon", "one_line": "A thing.", "when": "March", "link": null}]});
        let h = render(&up, &cfg);
        assert!(h.contains("<tr class=\"soon\"") && h.contains("<span class=\"name\">Soon</span>"));
        assert!(!h.contains("See the") && !h.contains("class=\"term\""));
        assert!(!h.contains("No challenges are open yet."));

        let closed = json!({"challenges": [
            ch("old", "closed", json!({"record": {"value": 41.0, "by": "x", "status": "promoted"},
                "to_beat": 40.0, "direction": "minimise"})),
            ch("void", "closed", json!({})),
            ch("stood", "closed", json!({"baseline": {"value": 3.0},
                "record": {"value": 3.0, "by": "Ryun1", "status": "baseline"}})),
        ]});
        let h = render(&closed, &cfg);
        assert_eq!(h.matches("<span class=\"pill\">Closed</span>").count(), 3);
        assert!(row(&h, ">N old<").contains("♛ <bdi>x</bdi>"));
        // A closed challenge never says "no one yet", and a baseline is no holder.
        assert!(!h.contains(NO_ONE_YET) && !h.contains("Ryun1"));
        assert!(!h.contains("class=\"term\"") && !h.contains("See the"));
        // Data that is not even the right shape.
        for d in [
            json!(null),
            json!({"challenges": {"a": 1}, "upcoming": 7}),
            json!([1, 2]),
        ] {
            assert!(render(&d, &cfg).contains("No challenges are open yet."));
        }
    }

    #[test]
    fn hostile_titles_and_logins_are_text() {
        let cfg = SiteConfig {
            title: "Site <script>alert(1)</script>\u{202E}gnp.exe".into(),
            intro: "Intro <img src=x onerror=alert(1)>".into(),
            headline: Some("Head <script>alert(1)</script>\u{202E}".into()),
            ..SiteConfig::default()
        };
        let evil = "<script>alert(1)</script>\u{202E}evil\u{200B}";
        let c = ch(
            "evil",
            "open",
            json!({"display": {"name": evil, "headline": evil},
                   "record": {"value": 2.0, "by": evil}, "baseline": {"value": 1.0}, "to_beat": 2.02,
                   "attempts": [{"stage": "pr", "status": "promoted\" onclick=\"x", "by": evil,
                                 "at": "2026-12-04T13:00:00Z\"><script>"}]}),
        );
        let data = json!({"challenges": [c],
            "upcoming": [{"slug": "u", "title": evil, "one_line": evil, "when": evil,
                          "link": "https://github.com/o/r\"><script>"}],
            "activity": [{"slug": "evil", "at": evil, "by": evil, "submission": evil,
                          "page": "../../etc/passwd", "stage": evil, "status": evil, "value": 1.5}]});
        let h = render(&data, &cfg);
        assert!(!h.contains("<script") && !h.contains("<img") && !h.contains("onclick=\""));
        assert!(!h.contains('\u{202E}') && !h.contains('\u{200B}'));
        assert!(h.contains("<h1>Head &lt;script&gt;alert(1)&lt;/script&gt;</h1>"));
        assert!(h.contains(
            "<span class=\"crown\">♛ <bdi>&lt;script&gt;alert(1)&lt;/script&gt;evil</bdi></span>"
        ));
        assert!(h.contains(
            "<a href=\"evil/index.html\" class=\"name\">&lt;script&gt;alert(1)&lt;/script&gt;evil</a>"
        ));
        // The terminal never carries a login.
        let term = &h[h.find("<figure class=\"term\">").unwrap()..];
        let term = &term[..term.find("</figure>").unwrap()];
        assert!(
            !term.contains("<bdi>") && !term.contains("script"),
            "{term}"
        );
        // A link that is not a plain GitHub URL, and a page outside the site, are not links:
        // only the site's own pages and the challenge's.
        let hrefs: Vec<&str> = h
            .match_indices("href=\"")
            .map(|(i, _)| {
                let v = &h[i + 6..];
                &v[..v.find('"').unwrap()]
            })
            .collect();
        assert!(
            hrefs
                .iter()
                .all(|u| !u.starts_with("http") && !u.contains("..")),
            "{hrefs:?}"
        );
    }

    #[test]
    fn a_baseline_is_not_a_held_record() {
        // The fixture repo with only its baseline entry, through the real producer.
        let repo = crate::pages::fixture::pq_repo();
        let results = repo.join("challenges/aiken-lms/results.jsonl");
        let text = std::fs::read_to_string(&results).unwrap();
        let base: String = text
            .lines()
            .filter(|l| l.contains("\"stage\":\"baseline\""))
            .map(|l| format!("{l}\n"))
            .collect();
        assert_eq!(base.lines().count(), 1);
        std::fs::write(&results, base).unwrap();
        let out = crate::paths::scratch("hub-baseline-only");
        let base_url = "https://ryun1.github.io/cardano-pq-challenges";
        crate::feed::build(
            &repo.join("challenges"),
            &out,
            base_url,
            "2026-12-05T00:00:00Z",
        )
        .unwrap();
        let data: Value =
            serde_json::from_str(&std::fs::read_to_string(out.join("challenges.json")).unwrap())
                .unwrap();
        assert!(num::record_is_baseline(&data["challenges"][0]));
        let h = std::fs::read_to_string(out.join("index.html")).unwrap();
        let main = &h[h.find("<main").unwrap()..h.find("</main>").unwrap()];
        assert_eq!(html::dropped_attrs(), 0);
        let lms = row(main, ">LMS<");
        assert!(lms.contains(NO_ONE_YET), "{lms}");
        // Now is what it was.
        assert!(
            lms.contains(">0.643 ₳<") && lms.contains("was 0.643 ₳") && lms.contains(">1.00×<"),
            "{lms}"
        );
        assert_eq!(main.matches('♛').count(), 1, "{main}");
        assert!(!main.contains("<bdi>baseline</bdi>"));
        assert!(main.contains("Quiet so far. Be the first."));
    }

    #[test]
    fn the_builders_open_challenges_render() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../challenges");
        let out = crate::paths::scratch("hub-builder");
        crate::feed::build(&root, &out, "http://localhost", "2026-12-05T00:00:00Z").unwrap();
        let data: Value =
            serde_json::from_str(&std::fs::read_to_string(out.join("challenges.json")).unwrap())
                .unwrap();
        let h = std::fs::read_to_string(out.join("index.html")).unwrap();
        assert_eq!(html::dropped_attrs(), 0);
        let main = &h[h.find("<main").unwrap()..h.find("</main>").unwrap()];
        for bad in BAD {
            assert!(!main.contains(bad), "{bad}");
        }
        // Each listed challenge's row: one that has only a baseline never has a crown.
        for c in data["challenges"].as_array().unwrap() {
            let Some(page) = c["page"].as_str() else {
                continue;
            };
            let r = row(main, &format!("<a href=\"{page}\" class=\"name\">"));
            if num::record_is_baseline(c) {
                assert!(!r.contains('♛'), "{r}");
            }
            if num::record_is_baseline(c) && c["state"] == "open" && c["type"] != "research" {
                assert!(r.contains(NO_ONE_YET), "{r}");
            }
        }
    }

    /// The Aero hub: the Welcome window (the one `<h1>`, the intro and both buttons), then the
    /// Challenges window with a card per challenge; nothing else.
    #[test]
    fn aero_hub_reads_in_order() {
        let out = crate::pages::layout::aero_site("hub-aero-order");
        let h = std::fs::read_to_string(out.join("index.html")).unwrap();
        assert_eq!(html::dropped_attrs(), 0);
        let main = &h[h.find("<main").unwrap()..h.find("</main>").unwrap()];
        let at = |s: &str| main.find(s).unwrap_or_else(|| panic!("{s} in {main}"));
        let order = [
            "<section class=\"win\" id=\"welcome\" aria-labelledby=\"welcome-t\">",
            "<span class=\"wt\" id=\"welcome-t\">Welcome</span>",
            "<h1>",
            "class=\"buttons\"",
            "<section class=\"win\" id=\"challenges\" aria-labelledby=\"challenges-t\">",
            "<ul class=\"ccards\">",
        ];
        let pos: Vec<usize> = order.iter().map(|s| at(s)).collect();
        assert!(pos.windows(2).all(|w| w[0] < w[1]), "{pos:?}");
        assert_eq!(main.matches("<h1").count(), 1);
        // The h1 is inside the Welcome window, before the Challenges one opens.
        assert!(at("<h1>") < at("id=\"challenges\""));
        for gone in [
            "class=\"strip\"",
            "id=\"activity\"",
            "id=\"new\"",
            "class=\"bgmesh\"",
            "<figure class=\"term\">",
            "class=\"gadget\"",
            "<table",
        ] {
            assert!(!main.contains(gone), "{gone}");
        }
        // The fixture's record, on its own card: its cost, how many times cheaper, its holder.
        let cards = &main[at("<ul class=\"ccards\">")..];
        assert!(
            cards.contains("₳") && cards.contains("× cheaper") && cards.contains('♛'),
            "{cards}"
        );
        for bad in BAD {
            assert!(!main.contains(bad), "{bad}");
        }
        assert_eq!(
            crate::pages::layout::check_links(
                &out,
                "https://ryun1.github.io/cardano-pq-challenges"
            ),
            Vec::<String>::new()
        );
    }

    /// With scripts off the Aero hub is whole: no button but the hidden theme button, every
    /// `.caps` empty, and the structure rules hold.
    #[test]
    fn aero_hub_is_complete_without_script() {
        let out = crate::pages::layout::aero_site("hub-aero-noscript");
        let h = std::fs::read_to_string(out.join("index.html")).unwrap();
        let buttons: Vec<&str> = h
            .split("<button")
            .skip(1)
            .map(|b| &b[..b.find('>').unwrap()])
            .collect();
        assert_eq!(buttons.len(), 1, "{buttons:?}");
        assert!(
            buttons[0].contains("theme") && buttons[0].contains(" hidden"),
            "{buttons:?}"
        );
        let caps = h.matches("<span class=\"caps\">").count();
        assert_eq!(caps, 2);
        assert_eq!(h.matches("<span class=\"caps\"></span>").count(), caps);
        assert_eq!(
            crate::pages::layout::structure_problems(&h),
            Vec::<String>::new()
        );
    }

    /// The plain hub has no window and no gadget (its order is `the_fixture_hub_reads_in_order`).
    #[test]
    fn plain_hub_is_unchanged() {
        let (out, _) = crate::pages::layout::fixture_site("hub-plain-nowin");
        let h = std::fs::read_to_string(out.join("index.html")).unwrap();
        for s in ["class=\"win\"", "class=\"gadget\"", "class=\"tb\"", "aero"] {
            assert!(!h.contains(s), "{s}");
        }
        assert!(h.contains("<ol class=\"strip\"") && h.contains("<section class=\"hero\">"));
    }
}
