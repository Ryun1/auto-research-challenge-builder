//! The People page (`people/index.html`): a hero (the count of people, what the crown means,
//! the ASCII crown over a wire mesh), then the standings across every listed challenge, as
//! the spike's `people()` lays them out: who, records, entries, best, the AI models used and
//! when they joined, the holder of a challenge's current record marked "Holds the <name>
//! record ♛". With fewer than five people, a card invites more.
//!
//! A person is a login that passes `brief::login` (`^[A-Za-z0-9-]{1,39}$`): an entry under
//! any other `by` counts for no one, so the page only ever prints a login that is safe as it
//! is. Models are submission text and go through `untrusted`.

use serde_json::Value;

use super::art;
use super::brief::login;
use super::config::SiteConfig;
use super::data::display_name;
use super::html::{
    a, a_attrs, caption, el, stack_cell, stack_col, stack_row, stack_table, text, untrusted,
    untrusted_plain, visible, Href, Html,
};
use super::hub::{has_record, holder, mini, section, NO_ONE_YET};
use super::num;

pub(crate) const TITLE: &str = "People";
pub(crate) const DESCRIPTION: &str =
    "Everyone who has entered a challenge, and who holds each record.";

/// Below this many people, the page invites more.
const INVITE_BELOW: usize = 5;
/// A model name is cut to this many characters, and a person shows at most `MODELS_SHOWN`.
const MAX_MODEL: usize = 60;
const MODELS_SHOWN: usize = 5;

const COLS: [&str; 6] = [
    "Who",
    "Records",
    "Entries",
    "Best",
    "AI models used",
    "Joined",
];

/// One person's standing across every challenge.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Person {
    pub login: String,
    /// Promotions on main that set a record (stage `promotion`, status `promoted`), the
    /// beaten ones included.
    pub records: u32,
    /// Distinct entries: a submission id counts once however many rows it has; a row without
    /// one counts on its own.
    pub entries: u32,
    /// The best record they set, as (slug, value): on the challenge where it beats the
    /// baseline by the most, in that challenge's direction.
    pub best: Option<(String, f64)>,
    /// The `--model` of their entries as they show (whitespace controls as spaces, invisible
    /// characters dropped), distinct, sorted.
    pub models: Vec<String>,
    /// The time of their first entry, as the results give it.
    pub joined: String,
    /// The slugs of the challenges whose current record they hold.
    pub holds: Vec<String>,
}

fn str_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn arr(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// `v` against the baseline in the challenge's direction (above 1 is better), for ranking a
/// person's records across challenges; None without a usable baseline.
fn gain(c: &Value, v: f64) -> Option<f64> {
    let base = c["baseline"]["value"].as_f64()?;
    let g = if c["direction"] == "maximise" {
        v / base
    } else {
        base / v
    };
    (base > 0.0 && v > 0.0 && g.is_finite()).then_some(g)
}

/// A time as seconds for ordering: one that does not parse sorts last.
fn joined_key(at: &str) -> (bool, i64, &str) {
    match num::epoch(at) {
        Some(t) => (false, t, at),
        None => (true, 0, at),
    }
}

/// Everyone with an entry on `challenges` (the baseline is no one's), most records first,
/// then most entries, then who joined first, then by login.
pub(crate) fn people(challenges: &[Value]) -> Vec<Person> {
    struct Acc {
        p: Person,
        subs: Vec<String>,
        /// (gain, slug, value) of the best record so far.
        best: Option<(Option<f64>, String, f64)>,
    }
    let mut acc: Vec<Acc> = Vec::new();
    for c in challenges {
        let slug = str_of(&c["slug"]);
        let maxi = c["direction"] == "maximise";
        for e in arr(&c["attempts"]) {
            if e["stage"] == "baseline" || e["status"] == "baseline" {
                continue;
            }
            let Some(who) = login(&e["by"]) else {
                continue;
            };
            let i = match acc.iter().position(|x| x.p.login == who) {
                Some(i) => i,
                None => {
                    acc.push(Acc {
                        p: Person {
                            login: who.to_string(),
                            records: 0,
                            entries: 0,
                            best: None,
                            models: Vec::new(),
                            joined: String::new(),
                            holds: Vec::new(),
                        },
                        subs: Vec::new(),
                        best: None,
                    });
                    acc.len() - 1
                }
            };
            let x = &mut acc[i];
            match e["submission"].as_str().filter(|s| !s.is_empty()) {
                Some(id) => {
                    let key = format!("{slug}/{id}");
                    if !x.subs.contains(&key) {
                        x.subs.push(key);
                        x.p.entries += 1;
                    }
                }
                None => x.p.entries += 1,
            }
            let at = str_of(&e["at"]);
            if x.p.joined.is_empty() || joined_key(at) < joined_key(&x.p.joined) {
                x.p.joined = at.to_string();
            }
            // Compared as it shows, so two names that render alike count once.
            let model = visible(str_of(&e["model"]));
            let model = model.trim();
            if !model.is_empty() && !x.p.models.iter().any(|m| m == model) {
                x.p.models.push(model.to_string());
            }
            let value = e["value"].as_f64().filter(|v| v.is_finite());
            let promoted = e["stage"] == "promotion" && e["status"] == "promoted";
            if let (true, Some(v)) = (promoted, value) {
                x.p.records += 1;
                let g = gain(c, v);
                let better = match &x.best {
                    None => true,
                    Some((_, bslug, bv)) if bslug == slug => {
                        if maxi {
                            v > *bv
                        } else {
                            v < *bv
                        }
                    }
                    Some((bg, _, _)) => g.is_some_and(|g| bg.is_none_or(|b| g > b)),
                };
                if better {
                    x.best = Some((g, slug.to_string(), v));
                }
            }
        }
    }
    for c in challenges.iter().filter(|c| c["type"] != "research") {
        if let Some(h) = holder(c) {
            if let Some(x) = acc.iter_mut().find(|x| x.p.login == h) {
                x.p.holds.push(str_of(&c["slug"]).to_string());
            }
        }
    }
    let mut out: Vec<Person> = acc
        .into_iter()
        .map(|mut x| {
            x.p.best = x.best.map(|(_, s, v)| (s, v));
            x.p.models.sort();
            x.p
        })
        .collect();
    out.sort_by(|a, b| {
        b.records
            .cmp(&a.records)
            .then(b.entries.cmp(&a.entries))
            .then_with(|| joined_key(&a.joined).cmp(&joined_key(&b.joined)))
            .then_with(|| a.login.cmp(&b.login))
    });
    out
}

/// The challenge with slug `slug`.
fn find<'a>(challenges: &'a [Value], slug: &str) -> Option<&'a Value> {
    challenges.iter().find(|c| c["slug"] == slug)
}

/// The day someone joined, `<time datetime="…">2026-12-01</time>`; the text as it is when it
/// is not a time; a dash when empty.
fn day(at: &str) -> Html {
    match (num::epoch(at), num::utc_iso(at)) {
        (Some(t), Some(iso)) => {
            let (y, m, d) = num::ymd(t);
            el(
                "time",
                &[("datetime", &iso)],
                text(&format!("{y:04}-{m:02}-{d:02}")),
            )
        }
        _ if at.trim().is_empty() => text("–"),
        _ => untrusted(at),
    }
}

/// One person's row.
fn row(p: &Person, challenges: &[Value]) -> Html {
    let mut who = a_attrs(
        Href::user(&p.login).as_ref(),
        &[("class", "name")],
        super::challenge::person(&p.login, false),
    );
    for slug in &p.holds {
        let name = find(challenges, slug).map_or(slug.as_str(), display_name);
        let mut crown = text("Holds the ");
        crown.push(untrusted_plain(name));
        crown.push(text(" record ♛"));
        who.push(el("span", &[("class", "crown")], crown));
    }
    let best = match &p.best {
        Some((slug, v)) => {
            let c = find(challenges, slug).unwrap_or(&Value::Null);
            let mut cell = text(&num::minus(&num::value_text(c, Some(*v))));
            cell.push(mini(untrusted_plain(display_name(c))));
            el("div", &[], cell)
        }
        None => text("–"),
    };
    let models = if p.models.is_empty() {
        text("–")
    } else {
        let mut out = Html::default();
        for (i, m) in p.models.iter().take(MODELS_SHOWN).enumerate() {
            if i > 0 {
                out.push(text(", "));
            }
            out.push(untrusted(&super::clip(m, MAX_MODEL)));
        }
        if p.models.len() > MODELS_SHOWN {
            out.push(text(&format!(
                " and {} more",
                p.models.len() - MODELS_SHOWN
            )));
        }
        out
    };
    let cells = [
        el("div", &[], who),
        text(&p.records.to_string()),
        text(&p.entries.to_string()),
        best,
        models,
        day(&p.joined),
    ];
    stack_row(
        &[],
        Html::concat(
            cells
                .into_iter()
                .zip(COLS)
                .enumerate()
                .map(|(i, (h, l))| stack_cell(l, if (1..4).contains(&i) { "num" } else { "" }, h)),
        ),
    )
}

/// The `<main>` of the People page from the listed challenges.
pub(crate) fn people_page(challenges: &[Value], _cfg: &SiteConfig) -> Html {
    let list = people(challenges);
    let headline = match list.len() {
        0 => "No one has taken part yet.".to_string(),
        1 => "1 person has taken part.".to_string(),
        n => format!("{n} people have taken part."),
    };
    let mut copy = el("p", &[("class", "params")], text(TITLE));
    copy.push(el("h1", &[], text(&headline)));
    copy.push(el(
        "p",
        &[("class", "intro")],
        text("The ♛ crown goes to whoever holds a challenge's current record, and moves when someone beats it."),
    ));
    let scored = challenges.iter().any(|c| c["type"] != "research");
    let held = challenges
        .iter()
        .any(|c| c["type"] != "research" && has_record(c));
    if scored && !held {
        copy.push(el(
            "p",
            &[("class", "empty")],
            text(&format!("{NO_ONE_YET}.")),
        ));
    }
    let mut art = art::mesh(
        800,
        520,
        12,
        8,
        art::seed("people"),
        art::Mode::Wire,
        "bgmesh",
    );
    art.push(el(
        "pre",
        &[("class", "asciiart"), ("aria-hidden", "true")],
        text(art::CROWN),
    ));
    let hero = el(
        "section",
        &[("class", "hero")],
        Html::concat([el("div", &[], copy), el("div", &[("class", "art")], art)]),
    );

    let mut body = Html::default();
    if !list.is_empty() {
        let head = COLS.iter().map(|h| stack_col(text(h)));
        body.push(stack_table(
            "people",
            caption(text("Everyone who has entered, most records first"), false),
            Html::concat(head),
            Html::concat(list.iter().map(|p| row(p, challenges))),
        ));
    }
    if list.len() < INVITE_BELOW {
        let mut invite = text("There's plenty of room on the first board. ");
        invite.push(a(
            Href::internal("join/index.html", 1).as_ref(),
            text("Bring your agent →"),
        ));
        body.push(el("p", &[("class", "invite")], invite));
    }
    Html::concat([hero, section("standings", "Standings", None, body)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::layout::fixture_site;
    use crate::patch::is_invisible;
    use serde_json::json;

    fn cfg() -> SiteConfig {
        SiteConfig::default()
    }

    fn by<'a>(list: &'a [Person], login: &str) -> &'a Person {
        list.iter().find(|p| p.login == login).unwrap()
    }

    #[test]
    fn people_excludes_the_baseline_and_counts_records() {
        let (out, d) = fixture_site("people-counts");
        let _ = std::fs::remove_dir_all(&out);
        let cs = d["challenges"].as_array().unwrap();
        let list = people(cs);
        let order: Vec<&str> = list.iter().map(|p| p.login.as_str()).collect();
        // Most records, then most entries, then who joined first.
        assert_eq!(
            order,
            ["alice", "carol", "frank", "grace", "heidi", "bob", "dave", "erin", "mallory"]
        );
        assert!(!order.contains(&"baseline"));
        let alice = by(&list, "alice");
        assert_eq!((alice.records, alice.entries), (2, 2));
        assert_eq!(alice.best, Some(("aiken-lms".into(), 1.3418)));
        assert_eq!(alice.models, ["claude-fable-5-2"]);
        assert_eq!(alice.joined, "2026-12-01T14:00:00Z");
        // bob's one submission, rejected twice: one entry, no record, no best.
        let bob = by(&list, "bob");
        assert_eq!((bob.records, bob.entries, bob.best.clone()), (0, 1, None));
        assert!(by(&list, "dave").models.is_empty());
        assert_eq!(by(&list, "carol").models, ["gpt-6"]);
        // Six records in all.
        assert_eq!(list.iter().map(|p| p.records).sum::<u32>(), 6);

        let page = people_page(cs, &cfg()).as_str().to_string();
        assert!(
            page.contains("<h1>9 people have taken part.</h1>"),
            "{page}"
        );
        assert!(page.contains("<pre class=\"asciiart\" aria-hidden=\"true\">"));
        // Nine people: no invitation.
        assert!(!page.contains("class=\"invite\""));
        assert!(page.contains(
            "<a href=\"https://github.com/alice\" class=\"name\" rel=\"noopener noreferrer\"><img class=\"av\" src=\"https://avatars.githubusercontent.com/alice?s=64\" alt=\"\" width=\"24\" height=\"24\" loading=\"lazy\" decoding=\"async\" referrerpolicy=\"no-referrer\"><bdi>alice</bdi></a>"
        ));
    }

    #[test]
    fn crown_goes_to_the_current_record_holder_only() {
        let (out, d) = fixture_site("people-crown");
        let _ = std::fs::remove_dir_all(&out);
        let cs = d["challenges"].as_array().unwrap();
        let list = people(cs);
        for p in &list {
            let want: &[&str] = if p.login == "heidi" {
                &["aiken-lms"]
            } else {
                &[]
            };
            assert_eq!(p.holds, want, "{}", p.login);
        }
        let page = people_page(cs, &cfg()).as_str().to_string();
        let crown = "<span class=\"crown\">Holds the LMS record ♛</span>";
        assert_eq!(page.matches(crown).count(), 1, "{page}");
        let heidi = page.find("github.com/heidi").unwrap();
        let crowned = page.find(crown).unwrap();
        assert!(crowned > heidi && !page[heidi..crowned].contains("</tr>"));
        assert!(!page.contains(NO_ONE_YET));

        // Only a baseline: no one, no crown, no NaN; the invitation and the empty note.
        let base = json!([{"slug": "x", "direction": "maximise", "state": "open",
            "baseline": {"value": 1.0, "at": "2026-12-01T00:00:00Z"},
            "record": {"value": 1.0, "status": "baseline"},
            "attempts": [{"stage": "baseline", "status": "baseline", "by": "baseline",
                          "value": 1.0, "at": "2026-12-01T00:00:00Z"}]}]);
        let cs = base.as_array().unwrap();
        assert!(people(cs).is_empty());
        let page = people_page(cs, &cfg()).as_str().to_string();
        assert!(
            page.contains("<h1>No one has taken part yet.</h1>"),
            "{page}"
        );
        assert!(page.contains(&format!("<p class=\"empty\">{NO_ONE_YET}.</p>")));
        assert!(!page.contains("Holds the"));
        assert!(!page.contains("NaN"));
        assert!(page.contains(
            "<p class=\"invite\">There&#39;s plenty of room on the first board. <a href=\"../join/index.html\">Bring your agent →</a></p>"
        ), "{page}");

        // A former holder keeps the records but not the crown.
        let mut two = cs.to_vec();
        two[0]["record"] =
            json!({"value": 3.0, "by": "bea", "at": "2026-12-03T00:00:00Z", "status": "promoted"});
        two[0]["attempts"] = json!([
            {"stage": "promotion", "status": "promoted", "by": "bea", "submission": "bea-2", "value": 3.0, "at": "2026-12-03T00:00:00Z"},
            {"stage": "promotion", "status": "promoted", "by": "al", "submission": "al-1", "value": 2.0, "at": "2026-12-02T00:00:00Z"},
        ]);
        let list = people(&two);
        assert_eq!(by(&list, "bea").holds, ["x"]);
        assert!(by(&list, "al").holds.is_empty());
        assert_eq!(by(&list, "al").records, 1);
        let page = people_page(&two, &cfg()).as_str().to_string();
        assert_eq!(page.matches("Holds the x record ♛").count(), 1);
        assert!(page.contains("<h1>2 people have taken part.</h1>"));
    }

    #[test]
    fn records_are_promotions_and_models_dedupe_on_what_shows() {
        let cs = json!([{"slug": "x", "direction": "maximise", "state": "open",
        "baseline": {"value": 1.0, "at": "2026-12-01T00:00:00Z"},
        "record": {"value": 2.0, "by": "al", "at": "2026-12-02T00:00:00Z", "status": "promoted"},
        "attempts": [
            {"stage": "promotion", "status": "promoted", "by": "al", "submission": "al-1",
             "value": 2.0, "at": "2026-12-02T00:00:00Z", "model": "gpt\u{200B}-6"},
            // A pr row that says "promoted" is not a record.
            {"stage": "pr", "status": "promoted", "by": "al", "submission": "al-2",
             "value": 9.0, "at": "2026-12-03T00:00:00Z", "model": "gpt-6"},
            // A baseline status on another stage is no one's entry.
            {"stage": "promotion", "status": "baseline", "by": "bo", "submission": "bo-1",
             "value": 1.0, "at": "2026-12-01T00:00:00Z"},
        ]}]);
        let list = people(cs.as_array().unwrap());
        assert_eq!(list.len(), 1, "{list:?}");
        let al = by(&list, "al");
        assert_eq!((al.records, al.entries), (1, 2));
        assert_eq!(al.best, Some(("x".into(), 2.0)));
        assert_eq!(al.models, ["gpt-6"]);
    }

    #[test]
    fn hostile_logins_and_models_are_escaped_or_dropped() {
        use crate::pages::fixture::{pq_repo, HOSTILE_NOTES, HOSTILE_SUMMARY};
        // The fixture (mallory-xss's hostile summary and `<b>m</b>` model) with three more
        // entries: mallory takes the record with a hostile model, and two logins that fail
        // the login rule enter.
        let repo = pq_repo();
        let results = repo.join("challenges/aiken-lms/results.jsonl");
        let text = std::fs::read_to_string(&results).unwrap();
        let mut extra = String::new();
        let last: Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
        for (i, (who, model)) in [
            ("<img src=x onerror=alert(1)>", "m"),
            ("javascript:alert(1)", "m"),
            (
                "mallory",
                "<img src=x onerror=alert(1)> \u{202E}evil\u{202C}",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let mut e = last.clone();
            e["at"] = format!("2026-12-05T0{i}:00:00Z").into();
            e["submission"] = format!("mallory-x{i}").into();
            e["by"] = who.into();
            e["model"] = model.into();
            e["summary"] = HOSTILE_SUMMARY.into();
            e["notes"] = HOSTILE_NOTES.into();
            e["value"] = (4.0 + i as f64).into();
            extra.push_str(&format!("{e}\n"));
        }
        std::fs::write(&results, format!("{text}{extra}")).unwrap();
        let out = crate::paths::scratch("people-hostile");
        crate::pages::write(
            &repo.join("challenges"),
            &out,
            &["aiken-lms".into()],
            "t",
            "https://x.io/pq",
        )
        .unwrap();
        let page = std::fs::read_to_string(out.join("people/index.html")).unwrap();
        let _ = std::fs::remove_dir_all(&out);
        let main = &page[page.find("<main").unwrap()..page.find("</main>").unwrap()];
        // The two logins that fail the rule are no one: still nine people.
        assert!(
            main.contains("<h1>9 people have taken part.</h1>"),
            "{main}"
        );
        // The only images are avatars of logins that pass the login rule.
        assert_eq!(
            main.matches("<img ").count(),
            main.matches("<img class=\"av\" src=\"https://avatars.githubusercontent.com/")
                .count(),
            "{main}"
        );
        for bad in [
            "<b>m",
            "javascript:",
            "onerror=alert(1)>",
            "AAAAAAAA",
            "BBBBBBBB",
        ] {
            assert!(!main.contains(bad), "{bad}");
        }
        assert!(!page.chars().any(|c| is_invisible(c) && c != '\n'));
        // The models are escaped text inside <bdi>.
        assert!(main.contains("<bdi>&lt;b&gt;m&lt;/b&gt;</bdi>"), "{main}");
        assert!(
            main.contains("<bdi>&lt;img src=x onerror=alert(1)&gt; evil</bdi>"),
            "{main}"
        );
        // mallory's last promotion is the record: the crown is in mallory's row.
        let row = &main[main.find("github.com/mallory").unwrap()..];
        let row = &row[..row.find("</tr>").unwrap()];
        assert!(row.contains("Holds the LMS record ♛"), "{row}");
        assert_eq!(main.matches("Holds the").count(), 1);

        // A holder whose login fails the rule is no one, and so wears no crown.
        let evil = "<img src=x onerror=alert(1)>";
        let cs = json!([{"slug": "x", "direction": "maximise", "state": "open",
            "baseline": {"value": 1.0, "at": "2026-12-01T00:00:00Z"},
            "record": {"value": 2.0, "by": evil, "at": "2026-12-02T00:00:00Z", "status": "promoted"},
            "attempts": [{"stage": "promotion", "status": "promoted", "by": evil, "model": evil,
                          "submission": "javascript:alert(1)", "value": 2.0, "at": "2026-12-02T00:00:00Z"}]}]);
        let cs = cs.as_array().unwrap();
        assert!(people(cs).is_empty());
        let page = people_page(cs, &cfg()).as_str().to_string();
        for bad in ["<img", "onerror", "javascript:", "Holds the"] {
            assert!(!page.contains(bad), "{bad}");
        }
    }
}
