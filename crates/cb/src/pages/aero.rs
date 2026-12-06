//! The Aero hub's pieces: a window (a title bar over a client area) and the glass gadget
//! with the best record so far. Markup only; `aero.css` draws them, and `enhance.js` fills a
//! window's empty `.caps` with its caption buttons. With scripts off a window is a static
//! panel.
//!
//! Names, logins and costs are data: names go in through `untrusted_plain`, logins through
//! `untrusted`, costs as `cb` formats them. No class or id is derived from data.

use serde_json::Value;

use super::data::{ada, ada_cost, display_name};
use super::html::{el, text, untrusted, untrusted_plain, Html};
use super::hub::{has_record, holder, times};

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

/// One `<div><dt>…</dt><dd>…</dd></div>` of the gadget.
fn item(term: Html, value: Html, class: Option<&'static str>) -> Html {
    let dd = match class {
        Some(c) => el("dd", &[("class", c)], value),
        None => el("dd", &[], value),
    };
    el("div", &[], Html::concat([el("dt", &[], term), dd]))
}

/// The glass gadget: of the open challenges that are not research and have a cost in ada,
/// the one with the best record (the most times cheaper: its cost now and at the start, how
/// many times cheaper, and ♛ its holder); when none has a record, the first one's starting
/// cost and "No one yet". `None` when there is no such challenge.
pub(crate) fn gadget(open: &[&Value]) -> Option<Html> {
    let costed: Vec<(&Value, (f64, f64))> = open
        .iter()
        .filter(|c| c["state"] == "open" && c["type"] != "research")
        .filter_map(|c| Some((*c, ada_cost(c)?)))
        .collect();
    let (first, _) = costed.first()?;
    let best =
        costed
            .iter()
            .filter(|(c, _)| has_record(c))
            .fold(None::<&(&Value, (f64, f64))>, |b, x| match b {
                Some(b) if b.1 .1 / b.1 .0 >= x.1 .1 / x.1 .0 => Some(b),
                _ => Some(x),
            });
    let name = |c: &Value, tail: &str| {
        let mut h = untrusted_plain(display_name(c));
        h.push(text(tail));
        h
    };
    let small = |s: &str| el("small", &[], text(s));
    let items = match best {
        Some((c, (now, was))) => {
            let mut cost = text(&ada(*now));
            cost.push(small(&format!("was {}", ada(*was))));
            let mut items = vec![
                item(name(c, ": cost per check"), cost, None),
                item(
                    text("Cheaper than the start"),
                    text(&times(was / now)),
                    None,
                ),
            ];
            if let Some(by) = holder(c) {
                let mut who = text("♛ ");
                who.push(untrusted(by));
                items.push(item(text("Record holder"), who, Some("gold")));
            }
            items
        }
        None => {
            let was = costed[0].1 .1;
            let mut cost = text(&ada(was));
            cost.push(small("the starting program"));
            let mut none = text("No one yet");
            none.push(small("be the first"));
            vec![
                item(name(first, ": cost per check"), cost, None),
                item(text("Record holder"), none, None),
            ]
        }
    };
    Some(el(
        "aside",
        &[("class", "gadget"), ("aria-label", "Best result so far")],
        el("dl", &[], Html::concat(items)),
    ))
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

    /// The `dd`s of the gadget, joined.
    fn dds(h: &str) -> String {
        h.split("<dd")
            .skip(1)
            .map(|s| &s[..s.find("</dd>").unwrap()])
            .collect()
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
    fn gadget_picks_best_record_or_start_or_nothing() {
        let _ = crate::pages::html::dropped_attrs();
        let lms = ch(
            "lms",
            json!({"record": {"value": 3.48, "by": "Ryun1", "status": "promoted"},
                "cost": {"now": 184_714.0, "was": 643_000.0, "unit": "lovelace"}}),
        );
        let slh = ch(
            "slh",
            json!({"cost": {"now": 7_646_000.0, "was": 7_646_000.0, "unit": "lovelace"}}),
        );
        let h = gadget(&[&slh, &lms]).unwrap().to_string();
        assert!(
            h.starts_with("<aside class=\"gadget\" aria-label=\"Best result so far\"><dl>"),
            "{h}"
        );
        let d = dds(&h);
        for s in ["0.185 ₳", "3.48×", "♛", "Ryun1", "was 0.643 ₳"] {
            assert!(d.contains(s), "{s} in {d}");
        }
        assert!(
            h.contains("LMS: cost per check") && !h.contains("SLH"),
            "{h}"
        );
        // Only unbeaten: the first one's starting cost, and no one holds it.
        let h = gadget(&[&slh, &ch("b", json!({}))]).unwrap().to_string();
        let d = dds(&h);
        assert!(
            d.contains("7.646 ₳") && d.contains("No one yet") && !d.contains('♛'),
            "{d}"
        );
        assert!(h.contains("SLH: cost per check"), "{h}");
        // Research, pending, closed or without a cost in ada: nothing.
        let research = ch("r", json!({"type": "research", "cost": null}));
        let pending = ch("p", json!({"state": "pending"}));
        let closed = ch("c", json!({"state": "closed"}));
        let score = ch(
            "s",
            json!({"cost": {"now": 2.0, "was": 3.0, "unit": "score"}}),
        );
        assert!(gadget(&[&research, &pending, &closed, &score]).is_none());
        assert!(gadget(&[]).is_none());
        // A hostile name or holder is text.
        let bad = ch(
            "x",
            json!({"display": {"name": "<script>n"}, "record": {"value": 2.0, "by": "<b>x"},
                "cost": {"now": 1.0e6, "was": 2.0e6, "unit": "lovelace"}}),
        );
        let h = gadget(&[&bad]).unwrap().to_string();
        assert!(!h.contains("<script>") && !h.contains("<b>x"), "{h}");
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
    }
}
