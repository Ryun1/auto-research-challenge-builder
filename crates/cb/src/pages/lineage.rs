//! The lineage tree of a patch-mode challenge: who built on whom, from the baseline.
//!
//! Every edge is a participant's declared `builds_on`, free text the page never trusts: the
//! tree is walked with an explicit stack (no recursion), each submission is shown once (a
//! cycle, a self-parent or an id listed twice is not followed again), and the rendered depth
//! is capped at `MAX_DEPTH` with a visible note for what lies below. A parent is linked only
//! through the matching `patches` item's `page`; a declared parent that is not one is shown as
//! text, never built into a link.

use std::collections::HashMap;

use serde_json::Value;

use super::html::{a, el, lit, text, untrusted, Href, Html};
use super::num;

/// The deepest level drawn below the baseline. Deeper submissions are counted in a note (each
/// still has its row, and its link, in the attempts table).
pub(crate) const MAX_DEPTH: usize = 24;

/// A patch's verdict (`data::verdict`) as the site's outcome badge: glyph, word, class.
fn verdict_words(v: &str) -> (&'static str, &'static str, &'static str) {
    match v {
        "record" => ("▲", "Record", "good"),
        "former_record" => ("△", "Former record", "good"),
        "valid" => ("●", "Valid, not a record", "plain"),
        "rejected" => ("✕", "Rejected on main", "bad"),
        "deciding" => ("◌", "Deciding", "wait"),
        "failed_checks" => ("✕", "Failed checks", "bad"),
        "run_failed" => ("!", "Run failed", "warn"),
        _ => ("?", "Unrecognised", "plain"),
    }
}

/// `<span class="out out-…">`, as `hub::outcome_badge` draws it.
pub(super) fn verdict_badge(v: &str) -> Html {
    let (glyph, word, class) = verdict_words(v);
    let mut body = el("span", &[("aria-hidden", "true")], text(glyph));
    body.push(text(" "));
    body.push(text(word));
    el("span", &[("class", &format!("out out-{class}"))], body)
}

/// Whether a patch item's value was measured on main: one of its entries (`attempts`, indexes
/// into the challenge's attempts) is a decision on main with a value. Otherwise the value is
/// its PR-stage claim (`data::patches` falls back to it).
fn measured_on_main(c: &Value, item: &Value) -> bool {
    item["attempts"].as_array().is_some_and(|idx| {
        idx.iter().filter_map(Value::as_u64).any(|i| {
            usize::try_from(i)
                .ok()
                .and_then(|i| c["attempts"].get(i))
                .is_some_and(|a| {
                    a["stage"] == "promotion" && a["value"].as_f64().is_some_and(f64::is_finite)
                })
        })
    })
}

struct Node<'a> {
    id: &'a str,
    /// The declared parent; None when there is no string.
    parent: Option<&'a str>,
    item: &'a Value,
}

/// One submission's line: id (linked to its page), login, outcome and value; for a
/// submission whose parent is not in the tree, the declared parent as text.
fn line(c: &Value, n: &Node, depth: usize, show_parent: bool) -> Html {
    let href = n.item["page"]
        .as_str()
        .and_then(|p| Href::internal(p, depth));
    let mut h = a(href.as_ref(), untrusted(n.id));
    h.push(text(" · "));
    match n.item["by"].as_str().filter(|s| !s.trim().is_empty()) {
        Some(by) => h.push(untrusted(by)),
        None => h.push(text("—")),
    }
    h.push(text(" · "));
    h.push(verdict_badge(n.item["verdict"].as_str().unwrap_or("")));
    let value = n.item["value"].as_f64().filter(|v| v.is_finite());
    if value.is_some() {
        h.push(text(" · "));
        h.push(el(
            "span",
            &[("class", "num")],
            text(&num::minus(&num::value_text(c, value))),
        ));
        if !measured_on_main(c, n.item) {
            h.push(text(" (claim)"));
        }
    }
    if show_parent {
        h.push(text(" · builds on "));
        match n.parent {
            Some(p) => h.push(untrusted(p)),
            None => h.push(text("nothing declared")),
        }
    }
    h
}

enum Step {
    Open(usize, usize),
    Close,
}

/// The subtrees under `roots`, each node once (`seen` is shared across calls), as `<li>`s.
fn subtrees(
    c: &Value,
    nodes: &[Node],
    children: &[Vec<usize>],
    roots: &[usize],
    seen: &mut [bool],
    depth: usize,
    show_parent: bool,
) -> Html {
    let mut out = Html::default();
    let mut stack: Vec<Step> = roots.iter().rev().map(|&r| Step::Open(r, 1)).collect();
    while let Some(step) = stack.pop() {
        let (i, level) = match step {
            Step::Close => {
                out.push(lit("</ul></li>"));
                continue;
            }
            Step::Open(i, level) => (i, level),
        };
        if seen[i] {
            continue;
        }
        seen[i] = true;
        // The record's node is filled with the accent (style.css); the class is a literal.
        out.push(if nodes[i].item["verdict"] == "record" {
            lit("<li class=\"chain-rec\">")
        } else {
            lit("<li>")
        });
        out.push(line(c, &nodes[i], depth, show_parent && level == 1));
        let kids: Vec<usize> = children[i].iter().copied().filter(|&k| !seen[k]).collect();
        if kids.is_empty() {
            out.push(lit("</li>"));
        } else if level >= MAX_DEPTH {
            // Count what is below without drawing it; mark it seen so it is not drawn later.
            let mut hidden = 0usize;
            let mut todo = kids;
            while let Some(k) = todo.pop() {
                if !seen[k] {
                    seen[k] = true;
                    hidden += 1;
                    todo.extend(children[k].iter().copied().filter(|&x| !seen[x]));
                }
            }
            let note = format!(
                "… {hidden} more further down this line, not drawn here; each is in the attempts table."
            );
            out.push(el("p", &[("class", "chain-more")], text(&note)));
            out.push(lit("</li>"));
        } else {
            out.push(lit("<ul class=\"chain\">"));
            stack.push(Step::Close);
            stack.extend(kids.iter().rev().map(|&k| Step::Open(k, level + 1)));
        }
    }
    out
}

/// The lineage of a patch-mode challenge as nested `<ul class="chain">` from the baseline;
/// `depth` is the page's directory depth (for links). None unless `patches` is an array with
/// at least one item that has a string id.
pub(crate) fn lineage(c: &Value, depth: usize) -> Option<Html> {
    let items = c["patches"].as_array()?;
    let mut nodes: Vec<Node> = Vec::new();
    let mut index: HashMap<&str, usize> = HashMap::new();
    for item in items {
        let Some(id) = item["id"].as_str() else {
            continue;
        };
        // An id listed twice: the first stands.
        if id == "baseline" || index.contains_key(id) {
            continue;
        }
        index.insert(id, nodes.len());
        nodes.push(Node {
            id,
            parent: item["builds_on"].as_str(),
            item,
        });
    }
    if nodes.is_empty() {
        return None;
    }
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    let (mut roots, mut orphans) = (Vec::new(), Vec::new());
    for (i, n) in nodes.iter().enumerate() {
        match n.parent {
            Some("baseline") => roots.push(i),
            Some(p) => match index.get(p) {
                Some(&j) => children[j].push(i),
                None => orphans.push(i),
            },
            None => orphans.push(i),
        }
    }
    let mut seen = vec![false; nodes.len()];
    let mut base = el("span", &[("class", "chain-base")], text("Baseline"));
    if let Some(v) = c["baseline"]["value"].as_f64().filter(|v| v.is_finite()) {
        base.push(text(" · "));
        base.push(el(
            "span",
            &[("class", "num")],
            text(&num::minus(&num::value_text(c, Some(v)))),
        ));
    }
    let mut tree = lit("<li>");
    tree.push(base);
    let under = subtrees(c, &nodes, &children, &roots, &mut seen, depth, false);
    if !under.is_empty() {
        tree.push(el("ul", &[("class", "chain")], under));
    }
    tree.push(lit("</li>"));
    let mut tail = |label: &str, class: &'static str, starts: &[usize], seen: &mut [bool]| {
        let under = subtrees(c, &nodes, &children, starts, seen, depth, true);
        if !under.is_empty() {
            let mut li = text(label);
            li.push(el("ul", &[("class", "chain")], under));
            tree.push(el("li", &[("class", class)], li));
        }
    };
    tail(
        "Builds on a submission not in this record",
        "chain-orphans",
        &orphans,
        &mut seen,
    );
    // What is left never reaches the baseline: a self-parent or a loop of parents.
    let loops: Vec<usize> = (0..nodes.len()).filter(|&i| !seen[i]).collect();
    tail(
        "Builds on a loop of submissions that never reaches the baseline",
        "chain-loops",
        &loops,
        &mut seen,
    );
    Some(el("ul", &[("class", "chain")], tree))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn p(id: &str, parent: &str) -> Value {
        json!({"id": id, "builds_on": parent, "by": "x", "verdict": "valid", "value": 1.5,
               "page": format!("t/s/{id}.html")})
    }

    fn render(patches: Vec<Value>) -> String {
        let _ = crate::pages::html::dropped_attrs();
        let c = json!({"slug": "t", "direction": "maximise", "metric": "m",
                       "baseline": {"value": 1.0}, "patches": patches});
        let h = lineage(&c, 1)
            .map(|h| h.as_str().to_string())
            .unwrap_or_default();
        assert_eq!(crate::pages::html::dropped_attrs(), 0);
        // Balanced: every list and item that opens closes.
        assert_eq!(h.matches("<ul").count(), h.matches("</ul>").count(), "{h}");
        assert_eq!(h.matches("<li").count(), h.matches("</li>").count(), "{h}");
        h
    }

    /// How deep the `<ul>`s nest.
    fn nesting(h: &str) -> usize {
        let (mut d, mut max) = (0usize, 0usize);
        let mut rest = h;
        while let Some(i) = rest.find('<') {
            rest = &rest[i..];
            if rest.starts_with("<ul") {
                d += 1;
                max = max.max(d);
            } else if rest.starts_with("</ul>") {
                d -= 1;
            }
            rest = &rest[1..];
        }
        max
    }

    /// A value measured on main is shown as it is; one that is only a PR claim says so.
    #[test]
    fn a_value_not_measured_on_main_is_marked_a_claim() {
        let c = json!({"slug": "t", "direction": "maximise", "metric": "m", "baseline": {"value": 1.0},
            "attempts": [
                {"stage": "pr", "status": "valid_claim_better", "value": 1.36},
                {"stage": "promotion", "status": "promoted", "value": 1.34},
                {"stage": "promotion", "status": "rejected", "value": null},
                {"stage": "pr", "status": "valid_claim_better", "value": 1.4}],
            "patches": [
                {"id": "a-1", "builds_on": "baseline", "verdict": "record", "value": 1.34, "attempts": [3, 1]},
                {"id": "b-1", "builds_on": "a-1", "verdict": "deciding", "value": 1.36, "attempts": [0]},
                {"id": "e-1", "builds_on": "a-1", "verdict": "rejected", "value": 1.4, "attempts": [2, 3]},
                {"id": "z-1", "builds_on": "a-1", "verdict": "deciding", "value": 1.5, "attempts": [99, -1, "x"]}]});
        let h = lineage(&c, 1).unwrap();
        let h = h.as_str();
        assert!(h.contains(">1.3400</span><ul"), "{h}");
        // Only the record's node carries the class the stylesheet fills with the accent.
        assert_eq!(h.matches("<li class=\"chain-rec\">").count(), 1, "{h}");
        assert!(
            h.contains("<li class=\"chain-rec\"><span><bdi>a-1</bdi>"),
            "{h}"
        );
        for v in ["1.3600", "1.4000", "1.5000"] {
            assert!(h.contains(&format!(">{v}</span> (claim)")), "{v}: {h}");
        }
    }

    #[test]
    fn none_without_patches() {
        assert!(lineage(&json!({}), 1).is_none());
        assert!(lineage(&json!({"patches": []}), 1).is_none());
        assert!(lineage(&json!({"patches": [{"id": 7}, {"id": "baseline"}]}), 1).is_none());
        assert!(lineage(&json!({"patches": "x"}), 1).is_none());
    }

    #[test]
    fn children_in_first_appearance_order() {
        let h = render(vec![
            p("a-1", "baseline"),
            p("b-1", "baseline"),
            p("c-1", "a-1"),
        ]);
        let at = |s: &str| h.find(s).unwrap();
        assert!(at("a-1") < at("c-1") && at("c-1") < at("b-1"), "{h}");
        assert!(h.contains("href=\"../t/s/c-1.html\""));
        assert!(h.contains("Valid, not a record") && h.contains(">1.5</span> (claim)"));
        assert!(!h.contains("not in this record") && !h.contains("loop"));
    }

    #[test]
    fn a_cycle_and_a_self_parent_terminate_and_show_once() {
        let h = render(vec![
            p("a-1", "b-1"),
            p("b-1", "a-1"),
            p("s-1", "s-1"),
            p("k-1", "baseline"),
        ]);
        for id in ["a-1", "b-1", "s-1", "k-1"] {
            assert_eq!(h.matches(&format!("{id}.html")).count(), 1, "{id}: {h}");
        }
        let lp = h.find("never reaches the baseline").unwrap();
        assert!(h.find("a-1.html").unwrap() > lp && h.find("s-1.html").unwrap() > lp);
        assert!(h.find("k-1.html").unwrap() < lp);
    }

    #[test]
    fn an_id_listed_twice_is_drawn_once() {
        let h = render(vec![
            p("a-1", "baseline"),
            p("a-1", "nowhere"),
            p("c-1", "a-1"),
        ]);
        assert_eq!(h.matches("a-1.html").count(), 1, "{h}");
        assert_eq!(h.matches("c-1.html").count(), 1, "{h}");
        assert!(!h.contains("nowhere"));
    }

    #[test]
    fn thousands_of_children_under_one_parent() {
        let mut ps = vec![p("root-1", "baseline")];
        ps.extend((0..5000).map(|i| p(&format!("kid-{i}"), "root-1")));
        let h = render(ps);
        assert_eq!(h.matches("<li>").count(), 1 + 1 + 5000);
        assert!(h.find("kid-0.html").unwrap() < h.find("kid-4999.html").unwrap());
        assert_eq!(nesting(&h), 3);
    }

    #[test]
    fn a_chain_thousands_deep_is_cut_with_a_note() {
        let n = 20_000;
        let mut ps = vec![p("n-0", "baseline")];
        ps.extend((1..n).map(|i| p(&format!("n-{i}"), &format!("n-{}", i - 1))));
        // Runs on a small stack too: nothing recurses.
        let h = std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn(move || render(ps))
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(
            nesting(&h),
            MAX_DEPTH + 1,
            "the outer list plus MAX_DEPTH levels"
        );
        assert!(h.contains(&format!("… {} more further down this line", n - MAX_DEPTH)));
        assert!(!h.contains(&format!("n-{MAX_DEPTH}.html")));
        assert!(h.contains(&format!("n-{}.html", MAX_DEPTH - 1)));
    }

    #[test]
    fn an_unknown_parent_is_text_and_its_children_follow_it() {
        let h = render(vec![
            json!({"id": "m-1", "builds_on": "javascript:alert(1)//../../index", "by": "<b>m</b>",
                   "verdict": "<script>", "value": null, "page": "javascript:alert(1)"}),
            p("k-1", "m-1"),
            json!({"id": "q-1", "page": "t/s/q-1.html"}),
        ]);
        let orphans = h.find("Builds on a submission not in this record").unwrap();
        assert!(h.find("m-1").unwrap() > orphans && h.find("k-1").unwrap() > orphans);
        assert!(
            h.contains("builds on <bdi>javascript:alert(1)//../../index</bdi>"),
            "{h}"
        );
        assert!(h.contains("nothing declared") && h.contains("Unrecognised"));
        assert!(!h.contains("href=\"javascript") && !h.contains("<b>") && !h.contains("<script"));
        // k-1's parent is m-1, drawn above it: it does not repeat a parent.
        assert_eq!(h.matches("builds on").count(), 2, "{h}");
    }
}
