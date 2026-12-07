//! The Aero hub's pieces: a window (a title bar over a client area) and the challenge cards
//! the Challenges window holds, one per challenge. Markup only; `aero.css` draws them, and `enhance.js` fills a
//! window's empty `.caps` with its caption buttons. With scripts off a window is a static
//! panel.
//!
//! Names, logins and costs are data: names go in through `untrusted_plain`, logins through
//! `untrusted`, costs as `cb` formats them. No class or id is derived from data.

use serde_json::Value;

use super::data::{ada, ada_cost, display_name};
use super::html::{a, a_attrs, el, text, untrusted_plain, Href, Html};
use super::hub::{has_record, holder, people, standing, times, NO_ONE_YET};
use super::num;

/// A window's title-bar icon.
#[derive(Clone, Copy)]
pub(crate) enum WinIcon {
    /// A small blue screen: the Welcome window.
    Home,
    /// A yellow folder: the Challenges window.
    Folder,
}

/// One shape of an icon, its colour a class of the sheet.
fn shape(tag: &'static str, class: &'static str, attrs: &[(&'static str, &str)]) -> Html {
    let mut all = vec![("class", class)];
    all.extend_from_slice(attrs);
    el(tag, &all, Html::default())
}

/// The title bar's icon, hidden from screen readers (the title names the window).
fn icon(kind: WinIcon) -> Html {
    let (class, body) = match kind {
        WinIcon::Home => (
            "wi wi-home",
            Html::concat([
                shape(
                    "rect",
                    "wi-a",
                    &[
                        ("x", "1"),
                        ("y", "2"),
                        ("width", "16"),
                        ("height", "14"),
                        ("rx", "2"),
                    ],
                ),
                shape(
                    "rect",
                    "wi-b",
                    &[("x", "3"), ("y", "5"), ("width", "12"), ("height", "9")],
                ),
            ]),
        ),
        WinIcon::Folder => (
            "wi wi-folder",
            Html::concat([
                shape("path", "wi-c", &[("d", "M1.5 4h5l2 2h8v9.5h-15z")]),
                shape("path", "wi-d", &[("d", "M1.5 7.5h15")]),
            ]),
        ),
    };
    el(
        "svg",
        &[
            ("class", class),
            ("aria-hidden", "true"),
            ("focusable", "false"),
            ("viewBox", "0 0 18 18"),
            ("width", "18"),
            ("height", "18"),
        ],
        body,
    )
}

/// `<section class="win" id>`: the title bar (icon, title, an empty `.caps` for the script's
/// caption buttons), then the client area holding `body`. The title, id `<id>-t`, names the
/// region. `id` is a literal, never data.
pub(crate) fn window(id: &'static str, title: &str, icon_kind: WinIcon, body: Html) -> Html {
    let tid = format!("{id}-t");
    let bar = Html::concat([
        icon(icon_kind),
        el("span", &[("class", "wt"), ("id", &tid)], text(title)),
        el("span", &[("class", "caps")], Html::default()),
    ]);
    el(
        "section",
        &[("class", "win"), ("id", id), ("aria-labelledby", &tid)],
        Html::concat([
            el("div", &[("class", "tb")], bar),
            el("div", &[("class", "client")], body),
        ]),
    )
}

/// `<span class="pill …">word</span>`.
fn pill(class: &'static str, word: Html) -> Html {
    el("span", &[("class", class)], word)
}

/// The title line of a card: its name (or title) as a link when it has one, then a pill.
fn card_title(name: Html, href: Option<&Href>, pill_html: Html) -> Html {
    el(
        "h2",
        &[("class", "cc-h")],
        Html::concat([a(href, name), text(" "), pill_html]),
    )
}

/// One challenge's card: its name and state, its headline, its own figures (with a `[cost]`
/// in ada: the cost per check now, how many times cheaper and the cost at the start; else
/// the standing score), who holds the crown (or that no one does yet), how many people, and
/// a button to its page.
fn challenge_card(c: &Value) -> Html {
    let state = c["state"].as_str().unwrap_or("");
    let href = c["page"].as_str().and_then(|p| Href::internal(p, 0));
    let mut body = card_title(
        untrusted_plain(display_name(c)),
        href.as_ref(),
        match state {
            "open" => pill("pill open", text("Open")),
            "pending" => pill("pill", text("Opening")),
            _ => pill("pill", text("Closed")),
        },
    );
    if let Some(h) = c["display"]["headline"]
        .as_str()
        .filter(|h| !h.trim().is_empty())
    {
        body.push(el("p", &[("class", "cc-l")], untrusted_plain(h)));
    }
    match ada_cost(c) {
        Some((now, was)) => {
            let mut n = el("span", &[("class", "cc-n")], text(&ada(now)));
            n.push(text(" per check"));
            body.push(el("p", &[("class", "cc-fig")], n));
            let x = if has_record(c) {
                let mut x = el("b", &[], text(&format!("{} cheaper", times(was / now))));
                x.push(text(&format!(" · was {}", ada(was))));
                x
            } else {
                text("the starting program")
            };
            body.push(el("p", &[("class", "cc-x")], x));
        }
        None => {
            if let Some(v) = standing(c) {
                let n = el(
                    "span",
                    &[("class", "cc-n")],
                    text(&num::minus(&num::value_text(c, Some(v)))),
                );
                body.push(el("p", &[("class", "cc-fig")], n));
            }
        }
    }
    let mut foot = Html::default();
    if c["type"] != "research" {
        match holder(c) {
            Some(by) => foot.push(el(
                "span",
                &[("class", "crown")],
                super::challenge::person(by, true),
            )),
            None if state == "open" && !has_record(c) => {
                foot.push(el("span", &[], text(NO_ONE_YET)))
            }
            None => {}
        }
    }
    let n = people(c);
    foot.push(el(
        "span",
        &[],
        text(&if n == 1 {
            "1 person".to_string()
        } else {
            format!("{n} people")
        }),
    ));
    body.push(el("p", &[("class", "cc-foot")], foot));
    body.push(el(
        "p",
        &[],
        a_attrs(
            href.as_ref(),
            &[("class", "button")],
            text("Open the challenge →"),
        ),
    ));
    el("li", &[("class", "cc")], body)
}

/// An upcoming challenge's card, greyed: its title, when it opens, its one line and a link to
/// its design.
fn upcoming_card(u: &Value) -> Html {
    let str_of = |k: &str| u[k].as_str().filter(|s| !s.trim().is_empty());
    let title = str_of("title").or(str_of("slug")).unwrap_or("");
    let when = str_of("when").map_or_else(|| text("Not open yet"), untrusted_plain);
    let mut body = card_title(untrusted_plain(title), None, pill("pill", when));
    if let Some(l) = str_of("one_line") {
        body.push(el("p", &[("class", "cc-l")], untrusted_plain(l)));
    }
    if let Some(h) = u["link"].as_str().and_then(Href::github) {
        body.push(el(
            "p",
            &[],
            a_attrs(
                Some(&h),
                &[("class", "button outline")],
                text("Read the design ↗"),
            ),
        ));
    }
    el("li", &[("class", "cc soon")], body)
}

/// The card under the others: an invitation to propose a challenge, its button the repository's
/// proposal form.
fn propose_card(form: &Href) -> Html {
    el(
        "div",
        &[("class", "cc soon cc-new")],
        Html::concat([
            el("h2", &[("class", "cc-h")], text("Propose a challenge")),
            el(
                "p",
                &[("class", "cc-l")],
                text("Know a Cardano problem with a number worth improving? Describe it, how to measure it and the starting point, and it can become the next challenge."),
            ),
            el(
                "p",
                &[],
                a_attrs(
                    Some(form),
                    &[("class", "button outline")],
                    text("Propose a challenge ↗"),
                ),
            ),
        ]),
    )
}

/// The Challenges window's body: a card per challenge, in `challenges.json` order, then one
/// per upcoming challenge (a line says when there is none), then under them (with a public
/// repository) one to propose a challenge.
pub(crate) fn cards(challenges: &[Value], upcoming: &[Value], propose: Option<&Href>) -> Html {
    let mut out = if challenges.is_empty() && upcoming.is_empty() {
        el(
            "p",
            &[("class", "empty")],
            text("No challenges are open yet."),
        )
    } else {
        el(
            "ul",
            &[("class", "ccards")],
            Html::concat(
                challenges
                    .iter()
                    .map(challenge_card)
                    .chain(upcoming.iter().map(upcoming_card)),
            ),
        )
    };
    if let Some(form) = propose {
        out.push(propose_card(form));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ch(slug: &str, extra: Value) -> Value {
        let mut c = json!({"slug": slug, "state": "open", "display": {"name": slug.to_uppercase()},
            "baseline": {"value": 1.0}, "record": null,
            "cost": {"now": 643_000.0, "was": 643_000.0, "unit": "lovelace"}});
        for (k, v) in extra.as_object().unwrap() {
            c[k] = v.clone();
        }
        c
    }

    #[test]
    fn window_is_a_title_bar_over_a_client() {
        let w = window("welcome", "Welcome", WinIcon::Home, text("hi")).to_string();
        assert!(w.starts_with("<section class=\"win\" id=\"welcome\" aria-labelledby=\"welcome-t\"><div class=\"tb\"><svg class=\"wi wi-home\" aria-hidden=\"true\""), "{w}");
        assert!(w.contains("<span class=\"wt\" id=\"welcome-t\">Welcome</span><span class=\"caps\"></span></div><div class=\"client\">hi</div></section>"), "{w}");
        let f = window("challenges", "Challenges", WinIcon::Folder, Html::default()).to_string();
        assert!(
            f.contains("<svg class=\"wi wi-folder\" aria-hidden=\"true\""),
            "{f}"
        );
        assert!(
            f.starts_with(
                "<section class=\"win\" id=\"challenges\" aria-labelledby=\"challenges-t\">"
            ) && f.contains("<span class=\"wt\" id=\"challenges-t\">Challenges</span>"),
            "{f}"
        );
    }

    #[test]
    fn a_card_per_challenge_with_its_own_figures() {
        let _ = crate::pages::html::dropped_attrs();
        let lms = ch(
            "lms",
            json!({"page": "lms/index.html", "display": {"name": "LMS", "headline": "Cheaper LMS."},
                "record": {"value": 3.48, "by": "Ryun1", "status": "promoted"},
                "cost": {"now": 184_714.0, "was": 643_000.0, "unit": "lovelace"}}),
        );
        let slh = ch(
            "slh",
            json!({"cost": {"now": 7_646_000.0, "was": 7_646_000.0, "unit": "lovelace"}}),
        );
        let soon = json!({"slug": "z", "title": "Zed", "when": "Later", "one_line": "Soon.",
            "link": "https://github.com/o/r/issues/1"});
        let form = Href::propose(&crate::pages::html::Repo::parse("o/r").unwrap());
        let h = cards(&[lms, slh], &[soon], Some(&form)).to_string();
        assert!(
            h.starts_with("<ul class=\"ccards\"><li class=\"cc\">"),
            "{h}"
        );
        assert_eq!(h.matches("<li class=\"cc\">").count(), 2, "{h}");
        assert_eq!(h.matches("<li class=\"cc soon\">").count(), 1, "{h}");
        assert_eq!(
            h.matches("<div class=\"cc soon cc-new\">").count(),
            1,
            "{h}"
        );
        assert!(
            h.contains("<h2 class=\"cc-h\"><a href=\"lms/index.html\">LMS</a> <span class=\"pill open\">Open</span></h2>"),
            "{h}"
        );
        assert!(
            h.ends_with("<a href=\"https://github.com/o/r/issues/new?template=propose-a-challenge.yml\" class=\"button outline\" rel=\"noopener noreferrer\">Propose a challenge ↗</a></p></div>"),
            "{h}"
        );
        let lms_card = &h[..h.find("</li>").unwrap()];
        for s in [
            "<a href=\"lms/index.html\">LMS</a>",
            "Cheaper LMS.",
            "0.185 ₳</span> per check",
            "<b>3.48× cheaper</b> · was 0.643 ₳",
            "Ryun1",
            "Open the challenge →",
        ] {
            assert!(lms_card.contains(s), "{s} in {lms_card}");
        }
        let slh_card = &h[h.find("</li>").unwrap()..];
        let slh_card = &slh_card[..slh_card.find("cc soon").unwrap()];
        assert!(
            slh_card.contains("7.646 ₳") && slh_card.contains(NO_ONE_YET),
            "{slh_card}"
        );
        assert!(
            !slh_card.contains("cheaper") && !slh_card.contains('♛'),
            "{slh_card}"
        );
        assert!(h.contains("Zed") && h.contains("Later") && h.contains("Read the design ↗"));
        assert!(cards(&[], &[], None)
            .to_string()
            .contains("No challenges are open yet."));
        let none = cards(&[], &[], Some(&form)).to_string();
        assert!(
            none.contains("No challenges are open yet.") && none.contains("Propose a challenge")
        );
        // A hostile name or holder is text.
        let bad = ch(
            "x",
            json!({"display": {"name": "<script>n"}, "record": {"value": 2.0, "by": "<b>x"},
                "cost": {"now": 1.0e6, "was": 2.0e6, "unit": "lovelace"}}),
        );
        let h = cards(&[bad], &[], None).to_string();
        assert!(!h.contains("<script>") && !h.contains("<b>x"), "{h}");
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
    }
}
