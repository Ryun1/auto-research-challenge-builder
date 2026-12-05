//! The site's decorative art: a low-poly triangle mesh (a wire background or faceted fill),
//! the "pq" shield, a terminal window, and the ASCII crown and wordmark.
//!
//! Everything is markup built with `html.rs` and classes styled in `style.css`: no `style`
//! attribute and no `clipPath` (neither is allowed). Rendering is deterministic: a mesh is
//! seeded with [`seed`] (a stable hash of the page and slug, never `DefaultHasher`) through an
//! xorshift64* generator, and every coordinate is rounded to one decimal, so the same input
//! always writes the same bytes. Each SVG is `aria-hidden`: it is decoration only.

use super::html::{el, text, Html};

/// How [`mesh`] draws its triangles.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the pages draw the art from the next change on")
)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Mode {
    /// Outlines, with a dot on about 1 in 7 inner vertices.
    Wire,
    /// Facets, each with a class `f0`…`f5`: `f0`/`f1` in the top third, `f2`/`f3` in the
    /// middle, `f4`/`f5` in the bottom third (two tones per band), so `style.css` can fade
    /// the fill from top to bottom.
    Fill,
}

/// FNV-1a, 64-bit: a hash that is the same on every Rust version and platform.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the pages draw the art from the next change on")
)]
pub(crate) fn seed(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// xorshift64*: uniform numbers in `[0, 1)` from a 64-bit seed.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        // Zero is xorshift's fixed point; any other start will do.
        Rng(if seed == 0 {
            0x9e37_79b9_7f4a_7c15
        } else {
            seed
        })
    }

    fn next(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        // The top 53 bits, as a fraction.
        (x.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// `v` rounded to one decimal.
fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

type Pt = (f64, f64);

fn points(t: &[Pt]) -> String {
    t.iter()
        .map(|(x, y)| format!("{x:.1},{y:.1}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `poly` clipped to the convex polygon `clip` (Sutherland–Hodgman), its vertices rounded
/// to one decimal with repeats dropped; empty when fewer than three distinct vertices remain.
fn clip_convex(poly: &[Pt], clip: &[Pt]) -> Vec<Pt> {
    let cross = |a: Pt, b: Pt, p: Pt| (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
    // Twice the signed area: which side of each edge is inside.
    let turn: f64 = (0..clip.len())
        .map(|k| {
            let (a, b) = (clip[k], clip[(k + 1) % clip.len()]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum::<f64>()
        .signum();
    let mut out = poly.to_vec();
    for k in 0..clip.len() {
        let (a, b) = (clip[k], clip[(k + 1) % clip.len()]);
        let input = std::mem::take(&mut out);
        for (n, &p) in input.iter().enumerate() {
            let prev = input[(n + input.len() - 1) % input.len()];
            let (sp, sq) = (turn * cross(a, b, p), turn * cross(a, b, prev));
            if (sp >= 0.0) != (sq >= 0.0) {
                let t = sq / (sq - sp);
                out.push((prev.0 + t * (p.0 - prev.0), prev.1 + t * (p.1 - prev.1)));
            }
            if sp >= 0.0 {
                out.push(p);
            }
        }
        if out.is_empty() {
            return out;
        }
    }
    let mut kept: Vec<Pt> = Vec::new();
    for (x, y) in out {
        let p = (round1(x), round1(y));
        if kept.last() != Some(&p) {
            kept.push(p);
        }
    }
    if kept.len() > 1 && kept.first() == kept.last() {
        kept.pop();
    }
    if kept.len() < 3 {
        kept.clear();
    }
    kept
}

/// The spike's `mesh()`: a `cols` × `rows` grid over `w` × `h` whose inner vertices are
/// jittered by up to 40% of a cell, each cell cut into two triangles along a diagonal the
/// generator picks. With `clip` (a convex polygon), each triangle is clipped to it and
/// dropped when nothing is left; the generator's draws do not depend on what is kept.
fn facets(
    (w, h, cols, rows): (u32, u32, u32, u32),
    seed: u64,
    mode: Mode,
    clip: Option<&[Pt]>,
) -> Html {
    let mut r = Rng::new(seed);
    let (w, h) = (f64::from(w), f64::from(h));
    let (cw, ch) = (w / f64::from(cols), h / f64::from(rows));
    let mut grid: Vec<Vec<Pt>> = Vec::new();
    for j in 0..=rows {
        let mut row = Vec::new();
        for i in 0..=cols {
            let dx = if i == 0 || i == cols {
                0.0
            } else {
                (r.next() - 0.5) * cw * 0.8
            };
            let dy = if j == 0 || j == rows {
                0.0
            } else {
                (r.next() - 0.5) * ch * 0.8
            };
            row.push((
                round1(f64::from(i) * cw + dx).clamp(0.0, w),
                round1(f64::from(j) * ch + dy).clamp(0.0, h),
            ));
        }
        grid.push(row);
    }
    let mut out = Html::default();
    let mut tri = |t: [Pt; 3], r: &mut Rng| {
        let cy = (t[0].1 + t[1].1 + t[2].1) / 3.0;
        // Drawn before clipping, so the sequence never depends on what is kept.
        let class = match mode {
            Mode::Fill => {
                let band = ((3.0 * cy / h) as usize).min(2);
                Some(["f0", "f1", "f2", "f3", "f4", "f5"][2 * band + usize::from(r.next() < 0.5)])
            }
            Mode::Wire => None,
        };
        let poly = match clip {
            Some(c) => clip_convex(&t, c),
            None => t.to_vec(),
        };
        if poly.is_empty() {
            return;
        }
        let pts = points(&poly);
        out.push(match class {
            Some(class) => el(
                "polygon",
                &[("class", class), ("points", &pts)],
                Html::default(),
            ),
            None => el("polygon", &[("points", &pts)], Html::default()),
        });
    };
    for j in 0..rows as usize {
        for i in 0..cols as usize {
            let (p, q, u, v) = (
                grid[j][i],
                grid[j][i + 1],
                grid[j + 1][i],
                grid[j + 1][i + 1],
            );
            if r.next() < 0.5 {
                tri([p, q, v], &mut r);
                tri([p, v, u], &mut r);
            } else {
                tri([p, q, u], &mut r);
                tri([q, v, u], &mut r);
            }
        }
    }
    if mode == Mode::Wire {
        for row in &grid[1..rows as usize] {
            for &(x, y) in &row[1..cols as usize] {
                if r.next() < 1.0 / 7.0 {
                    let rad = round1(1.5 + r.next() * 1.5);
                    out.push(el(
                        "circle",
                        &[
                            ("cx", &format!("{x:.1}")),
                            ("cy", &format!("{y:.1}")),
                            ("r", &format!("{rad:.1}")),
                        ],
                        Html::default(),
                    ));
                }
            }
        }
    }
    out
}

/// A `w` × `h` SVG of class `class` (`viewBox="0 0 w h"`, covering its box: `xMidYMid
/// slice`) holding a mesh of `cols` × `rows` cells, each two triangles. See [`Mode`].
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the pages draw the art from the next change on")
)]
pub(crate) fn mesh(
    w: u32,
    h: u32,
    cols: u32,
    rows: u32,
    seed: u64,
    mode: Mode,
    class: &'static str,
) -> Html {
    el(
        "svg",
        &[
            ("class", class),
            ("aria-hidden", "true"),
            ("focusable", "false"),
            ("viewBox", &format!("0 0 {w} {h}")),
            ("preserveAspectRatio", "xMidYMid slice"),
        ],
        facets((w, h, cols, rows), seed, mode, None),
    )
}

/// The shield's outline in its 230 × 258 box.
const SHIELD: &str =
    "M115 6 L214 40 L206 142 C198 196 152 232 115 252 C78 232 32 196 24 142 L16 40 Z";

/// [`SHIELD`] as a convex polygon, its two curves cut into 16 segments each (chords, so the
/// polygon lies just inside the curved rim).
fn shield_outline() -> Vec<Pt> {
    let cubic = |p0: Pt, p1: Pt, p2: Pt, p3: Pt| {
        (1..=16).map(move |k| {
            let t = f64::from(k) / 16.0;
            let s = 1.0 - t;
            let (a, b, c, d) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
            (
                a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0,
                a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1,
            )
        })
    };
    let mut out = vec![(115.0, 6.0), (214.0, 40.0), (206.0, 142.0)];
    out.extend(cubic(
        (206.0, 142.0),
        (198.0, 196.0),
        (152.0, 232.0),
        (115.0, 252.0),
    ));
    out.extend(cubic(
        (115.0, 252.0),
        (78.0, 232.0),
        (32.0, 196.0),
        (24.0, 142.0),
    ));
    out.push((16.0, 40.0));
    out
}

#[cfg(test)]
/// Whether `(x, y)` is inside the shield (even-odd ray casting on [`shield_outline`]).
fn in_shield(x: f64, y: f64) -> bool {
    let o = shield_outline();
    let mut inside = false;
    for (k, &(xi, yi)) in o.iter().enumerate() {
        let (xj, yj) = o[(k + o.len() - 1) % o.len()];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
    }
    inside
}

/// The "pq" shield: a 5 × 6 fill mesh, each facet clipped to [`shield_outline`] here, in
/// place of a `clipPath`, which is not allowed (a polygon of at least 3 vertices, more where
/// it meets the curves), then the rim (`path.rim`) and the text (`text.shieldtext`).
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the pages draw the art from the next change on")
)]
pub(crate) fn shield(seed: u64) -> Html {
    let mut body = facets((230, 258, 5, 6), seed, Mode::Fill, Some(&shield_outline()));
    body.push(el(
        "path",
        &[("class", "rim"), ("d", SHIELD)],
        Html::default(),
    ));
    body.push(el(
        "text",
        &[
            ("class", "shieldtext"),
            ("x", "115"),
            ("y", "140"),
            ("text-anchor", "middle"),
        ],
        text("pq"),
    ));
    el(
        "svg",
        &[
            ("class", "shield"),
            ("aria-hidden", "true"),
            ("focusable", "false"),
            ("viewBox", "0 0 230 258"),
        ],
        body,
    )
}

/// A terminal window, `figure.term`: a title bar (three dots and `title`), then `lines` in a
/// `<pre>`, each `(class, text)` (an empty class: bare text). With `typed`, line *i* (from 1;
/// at most 8) is `span.ln.ln{i}`, which `style.css` shows one after another, and a blinking
/// `span.cursor` follows the last; without, the lines are joined by newlines. Each typed line
/// ends in a newline inside its span, so copied text, the page without CSS and a screen
/// reader keep the lines apart.
///
/// `title` and the lines are site-authored text, escaped with `text`: participant text (a
/// login, a summary) must go through `untrusted` first and is not for this window as it is.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the pages draw the art from the next change on")
)]
pub(crate) fn term(title: &str, lines: &[(&'static str, String)], typed: bool) -> Html {
    assert!(
        !typed || lines.len() <= 8,
        "term: a typed window has at most 8 lines"
    );
    let mut pre = Html::default();
    for (i, (class, line)) in lines.iter().enumerate() {
        if typed {
            let class = format!("ln ln{} {class}", i + 1);
            pre.push(el(
                "span",
                &[("class", class.trim_end())],
                text(&format!("{line}\n")),
            ));
        } else {
            if i > 0 {
                pre.push(text("\n"));
            }
            pre.push(if class.is_empty() {
                text(line)
            } else {
                el("span", &[("class", class)], text(line))
            });
        }
    }
    if typed {
        pre.push(el("span", &[("class", "cursor")], Html::default()));
    }
    let dot = || el("i", &[], Html::default());
    let bar = el(
        "div",
        &[("class", "bar")],
        Html::concat([dot(), dot(), dot(), el("span", &[], text(title))]),
    );
    el(
        "figure",
        &[("class", "term")],
        Html::concat([bar, el("pre", &[("tabindex", "0")], pre)]),
    )
}

/// The People page's crown.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the pages draw the art from the next change on")
)]
pub(crate) const CROWN: &str = "    ·      ✦      ·
   /\\     /\\     /\\
  /  \\   /  \\   /  \\
 /    \\_/    \\_/    \\
 |  ◆      ◆      ◆  |
 |___________________|";

/// The footer's "cardano-pq" wordmark, when `site.toml` sets none.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the pages draw the art from the next change on")
)]
pub(crate) const WORDMARK: &str = "┌─┐┌─┐┬─┐┌┬┐┌─┐┌┐┌┌─┐  ┌─┐┌─┐
│  ├─┤├┬┘ ││├─┤││││ │──├─┘│─┼┐
└─┘┴ ┴┴└──┴┘┴ ┴┘└┘└─┘  ┴  └─┘└";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::layout::structure_problems;

    /// `frag` inside a page that passes `structure_problems` on its own.
    fn page(frag: &str) -> String {
        format!(
            "<!doctype html>\n<html lang=\"en\"><head><title>Site</title></head><body><a href=\"#main\" class=\"skip\">Skip</a><header><a href=\"index.html\" class=\"site-title\">Site</a></header><main id=\"main\" tabindex=\"-1\"><h1>T</h1>{frag}</main></body></html>"
        )
    }

    fn sample_term(typed: bool) -> Html {
        term(
            "~/cardano-pq-challenges",
            &[
                ("dim", "$ cb score aiken-lms".to_string()),
                ("ok", "✓ verify   217/217 fresh cases".to_string()),
                ("", "  fee      0.185 ₳ per check".to_string()),
            ],
            typed,
        )
    }

    /// Every value of `attr="…"` in `s`.
    fn values<'a>(s: &'a str, attr: &str) -> Vec<&'a str> {
        let pat = format!(" {attr}=\"");
        s.match_indices(&pat)
            .map(|(i, _)| {
                let rest = &s[i + pat.len()..];
                &rest[..rest.find('"').unwrap()]
            })
            .collect()
    }

    /// The vertices of each `<polygon>` in `s`.
    fn polygons(s: &str) -> Vec<Vec<(f64, f64)>> {
        values(s, "points")
            .into_iter()
            .map(|p| {
                p.split(' ')
                    .map(|xy| {
                        let (x, y) = xy.split_once(',').unwrap();
                        (x.parse().unwrap(), y.parse().unwrap())
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn seed_is_fnv1a_64() {
        assert_eq!(seed(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(seed("a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(seed("foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn mesh_is_deterministic() {
        for mode in [Mode::Wire, Mode::Fill] {
            let a = mesh(800, 520, 12, 8, seed("hub"), mode, "bgmesh").to_string();
            let b = mesh(800, 520, 12, 8, seed("hub"), mode, "bgmesh").to_string();
            let c = mesh(800, 520, 12, 8, seed("people"), mode, "bgmesh").to_string();
            assert_eq!(a, b);
            assert_ne!(a, c);
        }
        assert_eq!(shield(5).to_string(), shield(5).to_string());
        assert_ne!(shield(5).to_string(), shield(9).to_string());
        // A zero seed is not xorshift's fixed point.
        assert_ne!(
            mesh(100, 100, 3, 3, 0, Mode::Wire, "m").to_string(),
            mesh(100, 100, 3, 3, 1, Mode::Wire, "m").to_string()
        );
    }

    #[test]
    fn mesh_draws_two_triangles_a_cell_and_some_dots() {
        let wire = mesh(800, 520, 12, 8, seed("hub"), Mode::Wire, "bgmesh").to_string();
        assert!(wire.starts_with(
            "<svg class=\"bgmesh\" aria-hidden=\"true\" focusable=\"false\" viewBox=\"0 0 800 520\""
        ));
        assert_eq!(polygons(&wire).len(), 12 * 8 * 2);
        assert!(polygons(&wire).iter().all(|p| p.len() == 3));
        // About 1 in 7 of the 77 inner vertices.
        let dots = wire.matches("<circle").count();
        assert!((3..=25).contains(&dots), "{dots} dots");
        assert!(!wire.contains(" class=\"f"));

        let fill = mesh(230, 258, 5, 6, 5, Mode::Fill, "facets").to_string();
        assert_eq!(polygons(&fill).len(), 5 * 6 * 2);
        assert_eq!(fill.matches("<circle").count(), 0);
        let classes = values(&fill, "class");
        assert!(classes[1..]
            .iter()
            .all(|c| ["f0", "f1", "f2", "f3", "f4", "f5"].contains(c)));
        // Every vertex is inside the box.
        for p in polygons(&wire).iter().chain(&polygons(&fill)) {
            for &(x, y) in p {
                assert!((0.0..=800.0).contains(&x) && (0.0..=520.0).contains(&y));
            }
        }
    }

    #[test]
    fn art_never_uses_style_and_passes_the_structure_check() {
        let arts = [
            mesh(800, 520, 12, 8, 11, Mode::Wire, "bgmesh"),
            mesh(500, 360, 9, 6, 23, Mode::Fill, "meshwrap"),
            shield(5),
            sample_term(true),
            sample_term(false),
        ];
        for a in arts {
            let s = a.to_string();
            assert!(!s.contains("style="), "{s}");
            assert!(!s.contains("clipPath") && !s.contains("clip-path"), "{s}");
            assert_eq!(structure_problems(&page(&s)), Vec::<String>::new(), "{s}");
        }
    }

    #[test]
    fn coordinates_have_at_most_one_decimal() {
        let arts = [
            mesh(800, 520, 12, 8, 11, Mode::Wire, "bgmesh").to_string(),
            mesh(333, 217, 7, 5, 3, Mode::Fill, "m").to_string(),
            shield(9).to_string(),
        ];
        for s in &arts {
            let mut numbers: Vec<&str> = Vec::new();
            for attr in ["points", "cx", "cy", "r", "x", "y"] {
                for v in values(s, attr) {
                    numbers.extend(v.split([' ', ',']));
                }
            }
            assert!(numbers.len() > 50);
            for n in numbers {
                let decimals = n.split_once('.').map_or(0, |(_, d)| d.len());
                assert!(decimals <= 1, "{n}");
                assert!(n.parse::<f64>().is_ok_and(f64::is_finite), "{n}");
            }
        }
    }

    #[test]
    fn in_shield_reads_the_outline() {
        assert!(in_shield(115.0, 130.0));
        assert!(in_shield(20.0, 45.0));
        assert!(in_shield(115.0, 248.0));
        assert!(!in_shield(5.0, 5.0));
        assert!(!in_shield(225.0, 250.0));
        assert!(!in_shield(115.0, 3.0));
        assert!(!in_shield(40.0, 240.0));
    }

    #[test]
    fn shield_facets_lie_inside_the_shield_and_fill_it() {
        let outline = shield_outline();
        // Distance from `p` to the outline's nearest edge.
        let to_edge = |p: Pt| {
            (0..outline.len())
                .map(|k| {
                    let (a, b) = (outline[k], outline[(k + 1) % outline.len()]);
                    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy))
                        .clamp(0.0, 1.0);
                    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
                })
                .fold(f64::INFINITY, f64::min)
        };
        let area = |p: &[Pt]| {
            (0..p.len())
                .map(|k| {
                    let (a, b) = (p[k], p[(k + 1) % p.len()]);
                    a.0 * b.1 - b.0 * a.1
                })
                .sum::<f64>()
                .abs()
                / 2.0
        };
        for s in [1, 5, 9, seed("how"), seed("people")] {
            let svg = shield(s).to_string();
            let facets = polygons(&svg);
            assert!(
                facets.len() >= 40 && facets.len() <= 60,
                "{} kept",
                facets.len()
            );
            for f in &facets {
                // A triangle, plus at most one vertex for each outline vertex it takes in.
                assert!((3..=3 + outline.len()).contains(&f.len()), "{f:?}");
                for &(x, y) in f {
                    assert!(
                        in_shield(x, y) || to_edge((x, y)) <= 0.1,
                        "({x}, {y}) outside by {}",
                        to_edge((x, y))
                    );
                }
            }
            // No gaps and no overlap: the facets cover the shield.
            let covered: f64 = facets.iter().map(|f| area(f)).sum();
            assert!((covered / area(&outline) - 1.0).abs() < 0.005, "{covered}");
            assert_eq!(svg.matches("<path class=\"rim\"").count(), 1);
            assert!(svg.contains("<text class=\"shieldtext\""));
            assert!(svg.contains(">pq</text></svg>"));
        }
    }

    #[test]
    fn shield_clipping_never_shifts_the_draws() {
        // Every facet has its class whether or not it is kept, so the shield's classes are
        // the fill mesh's for the same seed, in order, less the facets clipped away.
        let full = mesh(230, 258, 5, 6, 5, Mode::Fill, "m").to_string();
        let full_classes = values(&full, "class")[1..].to_vec();
        let svg = shield(5).to_string();
        let kept: Vec<_> = values(&svg, "class")
            .into_iter()
            .filter(|c| c.starts_with('f'))
            .collect();
        let mut it = full_classes.iter();
        assert!(kept.iter().all(|k| it.any(|c| c == k)));
    }

    #[test]
    fn term_is_a_figure_with_a_title_bar() {
        let s = sample_term(false).to_string();
        assert!(
            s.starts_with("<figure class=\"term\"><div class=\"bar\">"),
            "{s}"
        );
        assert!(s.contains("<span>~/cardano-pq-challenges</span>"));
        assert!(!s.contains("cursor") && !s.contains("ln1"));
        assert!(s.contains("<span class=\"dim\">$ cb score aiken-lms</span>\n"));
        // A line without a class is bare text.
        assert!(s.contains("\n  fee      0.185 ₳ per check</pre>"), "{s}");

        let t = sample_term(true).to_string();
        assert!(t.contains("<span class=\"ln ln1 dim\">$ cb score aiken-lms\n</span>"));
        assert!(t.contains("<span class=\"ln ln2 ok\">"));
        assert!(t.contains("<span class=\"ln ln3\">  fee"));
        assert!(
            t.contains("</span><span class=\"cursor\"></span></pre></figure>"),
            "{t}"
        );
    }

    #[test]
    #[should_panic(expected = "at most 8")]
    fn a_typed_term_has_at_most_eight_lines() {
        let lines: Vec<_> = (0..9).map(|i| ("dim", i.to_string())).collect();
        term("t", &lines, true);
    }

    #[test]
    fn term_escapes_its_lines() {
        for typed in [false, true] {
            let s = term(
                "<i>",
                &[("ok", "<b>".to_string()), ("", "&".to_string())],
                typed,
            )
            .to_string();
            assert!(s.contains("&lt;b&gt;") && s.contains("&amp;"), "{s}");
            assert!(s.contains("<span>&lt;i&gt;</span>"), "{s}");
            assert!(!s.contains("<b>"));
        }
    }

    #[test]
    fn the_ascii_art_is_the_spikes() {
        assert_eq!(CROWN.lines().count(), 6);
        assert!(CROWN.contains("◆"));
        assert_eq!(WORDMARK.lines().count(), 3);
        assert!(WORDMARK.starts_with("┌─┐┌─┐┬─┐"));
        for art in [CROWN, WORDMARK] {
            assert!(!art.contains(['<', '>', '&']));
        }
    }
}
