//! "Bring your agent" (`join/index.html`), as the spike's `join()` lays it out: a hero, the
//! challenges (open ones linked, upcoming ones greyed out), a card per open challenge in menu
//! order, and what the agent reads.
//!
//! A patch-mode card carries its generated prompt (`prompt::generated`) in a `pre.code` with
//! the copy button; an in-place or research card sends the reader to its challenge page.
//! Without a script every card shows, one after the other; `enhance.js` may show only the one
//! picked. Every string is maintainer text (`site.toml`, `context.toml`, the slug).

use serde_json::Value;

use super::challenge::copy_button;
use super::config::SiteConfig;
use super::data::display_name;
use super::html::{a, el, text, untrusted_plain, Href, Html};
use super::prompt;

pub(crate) const TITLE: &str = "Bring your agent";
pub(crate) const DESCRIPTION: &str =
    "Enter a challenge with an AI coding agent: pick a challenge and copy its prompt.";

/// What an agent reads, and why, as the spike lists it.
const READS: [(&str, &str); 3] = [
    (
        "AGENT.md",
        "How to behave: stay inside its work folder, report every result, wait for your go-ahead.",
    ),
    (
        "challenges/<slug>/PROMPT.md",
        "The task on one page: what the program must do, how it's priced, what gets refused.",
    ),
    (
        "challenges/<slug>/RULES.md",
        "Entry names, daily limits and conduct.",
    ),
];

fn str_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// The challenges the menu lists, in its order: open and pending ones with a page.
fn listed(challenges: &[Value]) -> impl Iterator<Item = &Value> {
    challenges
        .iter()
        .filter(|c| c["state"] == "open" || c["state"] == "pending")
        .filter(|c| {
            c["page"]
                .as_str()
                .and_then(|p| Href::internal(p, 1))
                .is_some()
        })
}

/// `site.toml`'s upcoming challenges that are not also listed, as the menu shows them.
fn upcoming<'a>(
    challenges: &'a [Value],
    cfg: &'a SiteConfig,
) -> impl Iterator<Item = &'a super::config::Upcoming> {
    cfg.upcoming
        .iter()
        .filter(|u| !challenges.iter().any(|c| c["slug"] == u.slug.as_str()))
}

/// The list of challenges: each listed one links to its card, each upcoming one is greyed out
/// with its "when".
fn pick_list(challenges: &[Value], cfg: &SiteConfig) -> Html {
    let mut items = Html::default();
    for c in listed(challenges) {
        let slug = str_of(&c["slug"]);
        let sub = if c["state"] == "pending" {
            "Open, not scored yet"
        } else {
            "Open now"
        };
        let mut body = el(
            "span",
            &[("class", "name")],
            untrusted_plain(display_name(c)),
        );
        body.push(el("span", &[("class", "sub")], text(sub)));
        let link = Href::fragment_id(&format!("join-{slug}"));
        items.push(el("li", &[], a(link.as_ref(), body)));
    }
    for u in upcoming(challenges, cfg) {
        let mut body = el("span", &[("class", "name")], untrusted_plain(&u.title));
        let when = if u.when.trim().is_empty() {
            "Coming soon"
        } else {
            u.when.as_str()
        };
        body.push(el("span", &[("class", "sub")], untrusted_plain(when)));
        items.push(el("li", &[("class", "soon")], body));
    }
    el("ul", &[("class", "joinlist")], items)
}

/// One challenge's card.
fn card(c: &Value, cfg: &SiteConfig) -> Html {
    let slug = str_of(&c["slug"]);
    let d = &c["display"];
    let title = [&d["title"], &c["title"]]
        .into_iter()
        .filter_map(Value::as_str)
        .find(|t| !t.trim().is_empty())
        .unwrap_or(slug);
    let mut body = el("h2", &[], untrusted_plain(title));
    if let Some(h) = d["headline"].as_str().filter(|h| !h.trim().is_empty()) {
        body.push(el("p", &[("class", "lead")], untrusted_plain(h)));
    }
    let page = c["page"].as_str().and_then(|p| Href::internal(p, 1));
    match prompt::generated(c, cfg) {
        Some(p) => {
            body.push(el(
                "p",
                &[],
                text("Copy this into Claude Code, Codex or any coding agent. It sets everything up and checks each attempt with the real judge before anything is sent."),
            ));
            let id = format!("prompt-{slug}");
            body.push(el(
                "pre",
                &[("class", "code"), ("id", &id), ("tabindex", "0")],
                text(&p),
            ));
            body.push(copy_button(&id, "Copy prompt"));
            body.push(el(
                "p",
                &[("class", "note")],
                text("Your agent will need git, the GitHub CLI (signed in) and Rust. It works on macOS, Linux, or Windows through WSL."),
            ));
            body.push(el("p", &[], a(page.as_ref(), text("The challenge page →"))));
        }
        None => {
            let mut p = text("Enter from the challenge page: ");
            p.push(a(page.as_ref(), text("how to enter →")));
            body.push(el("p", &[], p));
        }
    }
    let id = format!("join-{slug}");
    // Exactly "joincard": enhance.js's picker sets the whole class ("joincard" or
    // "joincard hidden"), so another class here would be lost.
    el("article", &[("class", "joincard"), ("id", &id)], body)
}

/// "What your agent reads".
fn reads() -> Html {
    let items = READS.iter().map(|(file, what)| {
        let mut li = el("b", &[], el("code", &[], text(file)));
        li.push(el("p", &[], text(what)));
        el("li", &[], li)
    });
    let mut s = el("h2", &[], text("What your agent reads"));
    s.push(el("ul", &[("class", "joinreads")], Html::concat(items)));
    el("section", &[("id", "reads")], s)
}

/// The `<main>` of the join page.
pub(crate) fn join_page(challenges: &[Value], cfg: &SiteConfig) -> Html {
    let mut copy = el("p", &[("class", "params")], text(TITLE));
    copy.push(el("h1", &[], text("Enter with an AI coding agent.")));
    copy.push(el(
        "p",
        &[("class", "intro")],
        text("Most entries come from someone working with an agent like Claude Code or Codex. Pick a challenge and copy its prompt. Your agent then sets everything up, reads the rules, tests each idea with the real judge, and only sends an entry when you say so."),
    ));
    let mut pick = el("h2", &[], text("Challenges"));
    pick.push(pick_list(challenges, cfg));
    let hero = el(
        "section",
        &[("class", "hero")],
        Html::concat([
            el("div", &[], copy),
            el("div", &[("class", "joinpick")], pick),
        ]),
    );
    let cards: Vec<Html> = listed(challenges).map(|c| card(c, cfg)).collect();
    let cards = if cards.is_empty() {
        el(
            "p",
            &[("class", "empty")],
            text("No challenge is open right now."),
        )
    } else {
        Html::concat(cards)
    };
    let mut main = Html::concat([hero, el("div", &[("class", "joincards")], cards)]);
    // The files are the patch-mode flow's: an in-place or research challenge has its own.
    if listed(challenges).any(prompt::is_patch) {
        main.push(reads());
    }
    main
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::config::Upcoming;
    use serde_json::json;

    fn ch(slug: &str, state: &str, mode: &str) -> Value {
        json!({"slug": slug, "state": state, "submission_mode": mode, "page": format!("{slug}/index.html"),
            "display": {"name": slug.to_uppercase(), "title": format!("Title {slug}"), "headline": format!("Do {slug}.")},
            "context": {}})
    }

    #[test]
    fn join_page_lists_every_open_challenge_and_greys_upcoming() {
        let mut cfg =
            super::super::config::parse(crate::pages::fixture::FIXTURE_SITE_TOML).unwrap();
        cfg.join = Some("scripts/join.sh".into());
        cfg.upcoming.push(Upcoming {
            slug: "b-patch".into(),
            title: "Listed, so not upcoming".into(),
            one_line: String::new(),
            when: String::new(),
            link: None,
        });
        let mut research = ch("r-search", "open", "");
        research["type"] = "research".into();
        let cs = [
            ch("b-patch", "open", "patch"),
            ch("a-place", "open", "inplace"),
            ch("c-closed", "closed", "patch"),
            ch("d-pend", "pending", "patch"),
            research,
        ];
        let page = join_page(&cs, &cfg).as_str().to_string();
        // A card per open or pending challenge, in menu (challenges.json) order; none for a
        // closed one.
        let cards: Vec<&str> = page
            .match_indices("<article class=\"joincard\" id=\"join-")
            .map(|(i, m)| {
                let s = &page[i + m.len()..];
                &s[..s.find('"').unwrap()]
            })
            .collect();
        assert_eq!(
            cards,
            ["b-patch", "a-place", "d-pend", "r-search"],
            "{page}"
        );
        assert!(!page.contains("c-closed"));
        // Every card's class is exactly "joincard": enhance.js sets the whole class.
        assert_eq!(
            page.matches("<article ").count(),
            page.matches("<article class=\"joincard\" id=\"join-")
                .count(),
            "{page}"
        );
        // Patch mode: the prompt in a pre.code, with the copy button that targets it.
        assert!(page.contains(
            "<pre class=\"code\" id=\"prompt-b-patch\" tabindex=\"0\">Join the b-patch challenge on Cardano post-quantum challenges: title b-patch.\n"
        ), "{page}");
        assert!(page.contains("  scripts/join.sh b-patch\n  source .cb/env\n\n"));
        assert!(page.contains("<button type=\"button\" class=\"copy\" data-copy=\"prompt-b-patch\" hidden=\"\">Copy prompt</button>"));
        assert!(page.contains("id=\"prompt-d-pend\""));
        // In place and research: no prompt, a link to the challenge page.
        for slug in ["a-place", "r-search"] {
            let card = &page[page.find(&format!("id=\"join-{slug}\"")).unwrap()..];
            let card = &card[..card.find("</article>").unwrap()];
            assert!(!card.contains("<pre"), "{card}");
            assert!(
                card.contains(&format!(
                    "Enter from the challenge page: <a href=\"../{slug}/index.html\">"
                )),
                "{card}"
            );
        }
        // The list: open ones link to their cards; upcoming ones are greyed out, with when.
        let list = &page[page.find("<ul class=\"joinlist\">").unwrap()..];
        let list = &list[..list.find("</ul>").unwrap()];
        assert!(list.contains("<li><a href=\"#join-b-patch\"><span class=\"name\">B-PATCH</span><span class=\"sub\">Open now</span></a></li>"), "{list}");
        assert!(list.contains("href=\"#join-d-pend\"") && list.contains("Open, not scored yet"));
        assert!(list.contains("<li class=\"soon\"><span class=\"name\">SLH-DSA-SHA2-128s verification in Plutus V3</span><span class=\"sub\">After aiken-lms</span></li>"), "{list}");
        assert!(list.contains("<span class=\"sub\">Later</span></li>"));
        assert!(!list.contains("Listed, so not upcoming") && !list.contains("c-closed"));
        // What the agent reads.
        assert!(page.contains(
            "<section id=\"reads\"><h2>What your agent reads</h2><ul class=\"joinreads\">"
        ));
        for f in ["AGENT.md", "PROMPT.md", "RULES.md"] {
            assert!(page.contains(f), "{f}");
        }
        // Nothing open: a sentence, still the list of upcoming ones, and no files to read.
        let none = join_page(&[], &cfg).as_str().to_string();
        assert!(
            none.contains("No challenge is open right now.") && none.contains("class=\"soon\"")
        );
        assert!(!none.contains("What your agent reads"));
        let in_place = join_page(&cs[1..2], &cfg).as_str().to_string();
        assert!(
            in_place.contains("id=\"join-a-place\"") && !in_place.contains("What your agent reads")
        );
    }

    /// The page `cb feed` writes: one writer, the shell around `join_page`, every card shown
    /// without a script.
    #[test]
    fn the_join_page_is_written_with_its_cards() {
        let (out, _) = crate::pages::layout::fixture_site("join-page");
        let p = std::fs::read_to_string(out.join("join/index.html")).unwrap();
        let _ = std::fs::remove_dir_all(&out);
        assert!(p.contains("<title>Bring your agent"), "{p}");
        assert!(!p.contains("This page is on its way"));
        assert!(p.contains("<article class=\"joincard\" id=\"join-aiken-lms\">"));
        assert!(p.contains("id=\"prompt-aiken-lms\""));
        assert!(!p.contains(" hidden=\"\"><h2") && !p.contains("joincard hidden"));
    }
}
