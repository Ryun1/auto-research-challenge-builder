/* SPIKE v3 — website first, light technical accents. Throwaway. Reads live challenges.json; MOCK fields cb doesn't emit yet. */
(function () {
  "use strict";
  var $ = function (s) { return document.querySelector(s); };
  function esc(s) { return String(s == null ? "" : s).replace(/[&<>"']/g, function (c) { return { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]; }); }
  var REPO = "Ryun1/cardano-pq-challenges";
  var LIMITS = { cpu: 10e9, mem: 16.5e6, script: 16384 };

  // MOCK: per-challenge display + plain-language copy + agent prompt. Would come from challenge.toml [display] and BRIEF.md.
  var DISPLAY = {
    "aiken-lms": {
      name: "LMS", full: "LMS signatures in Plutus V3", params: "RFC 8554 · SHA-256 · H10 · W4", lang: "Plutus V3",
      headline: "Make quantum-safe signatures affordable on Cardano.",
      plain: [
        "Every Cardano wallet today proves ownership with a signature (Ed25519) that a large enough quantum computer could forge.",
        "LMS is a different kind of signature, built only from hash functions, which quantum computers are not expected to break. Cardano smart contracts can already check one, but it's expensive: about 0.64 ₳ and nearly 40% of everything one transaction is allowed to compute.",
        "Your job: make that check cheaper, without ever accepting a bad signature. Every saving brings quantum-safe vaults and wallets on Cardano closer to practical."
      ],
      tree:
        "        public key (root)\n" +
        "        ┌────────┴────────┐\n" +
        "        ●                 ●\n" +
        "     ┌──┴──┐           ┌──┴──┐\n" +
        "     ●     ●    · · ·  ●     ●\n\n" +
        "   1,024 one-time keys (leaves)\n" +
        "   signature = 1 leaf + 10 hashes up",
      baseline: { fee: 643118.05, cpu_max: 3878718848, mem_max: 6993123, bytes: 1855 },
      prompt: function (login) {
        return [
          "Join the Cardano post-quantum challenge <v>aiken-lms</v>:",
          "make a Plutus V3 LMS (RFC 8554) verifier cheaper to run.",
          "My GitHub login is <v>" + login + "</v>.",
          "",
          "In a new folder, run:",
          "  gh repo fork " + REPO + " --clone",
          "  cd cardano-pq-challenges",
          "  scripts/join.sh aiken-lms",
          "",
          "Read AGENT.md and challenges/aiken-lms/BRIEF.md; their rules",
          "are required. Edit only work/aiken-lms/program.flat.hex and src/.",
          "Judge every attempt with `cb score aiken-lms` and tell me the",
          "result. Open a pull request only when I say."
        ];
      }
    },
    "plutus-slh-dsa": { name: "SLH-DSA", full: "SLH-DSA in Plutus V3", headline: "A quantum-safe signature you can reuse safely, checked on-chain." },
    "zkposp-guest-cycles": { name: "zkPoSP", full: "Key-ownership proofs (CIP-0197)", headline: "Prove you own a Cardano key without revealing it, for less." }
  };

  var DATA = null, DEMO = false;

  // ---------- format ----------
  function ada(l) { return (l / 1e6).toFixed(3) + " ₳"; }
  function x(v) { return v.toFixed(v >= 10 ? 1 : 2) + "×"; }
  function pct(v) { return (v * 100).toFixed(v < 0.1 ? 1 : 0) + "%"; }
  function day(iso) { return new Date(iso).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric" }); }
  function ago(iso) {
    var s = (Date.now() - new Date(iso).getTime()) / 1000;
    return s < 3600 ? Math.max(1, Math.round(s / 60)) + " min ago" : s < 86400 ? Math.round(s / 3600) + " h ago" : Math.round(s / 86400) + " days ago";
  }
  var CARDN = 0;
  function card(title, body, right, cls) {
    var n = title ? String(++CARDN).padStart(2, "0") + " /" : "";
    return '<section class="card ' + (cls || "") + '">' + (title ? '<div class="head"><h2 data-n="' + n + '">' + esc(title) + "</h2>" + (right ? '<span class="right">' + right + "</span>" : "") + "</div>" : "") + body + "</section>";
  }

  // ---------- art ----------
  function rng(seed) { var s = seed % 2147483647 || 1; return function () { s = (s * 16807) % 2147483647; return (s - 1) / 2147483646; }; }
  // Jittered-grid triangle mesh. mode "wire": outlines + a few glowing vertices; "fill": faceted low-poly fill.
  function mesh(w, h, cols, rows, seed, mode, colors) {
    var r = rng(seed), P = [], out = "";
    for (var j = 0; j <= rows; j++) { P.push([]); for (var i = 0; i <= cols; i++) {
      var edgeX = i === 0 || i === cols, edgeY = j === 0 || j === rows;
      P[j].push([w * i / cols + (edgeX ? 0 : (r() - .5) * w / cols * .8), h * j / rows + (edgeY ? 0 : (r() - .5) * h / rows * .8)]);
    } }
    function tri(a, b, c) {
      var pts = [a, b, c].map(function (p) { return p[0].toFixed(1) + "," + p[1].toFixed(1); }).join(" ");
      if (mode === "fill") {
        var cy = (a[1] + b[1] + c[1]) / 3, col = colors[Math.floor(r() * colors.length)];
        out += '<polygon points="' + pts + '" style="fill:' + col + ';fill-opacity:' + (0.35 + 0.6 * (1 - cy / h) * (0.6 + r() * 0.4)).toFixed(2) + '"/>';
      } else out += '<polygon points="' + pts + '"/>';
    }
    for (j = 0; j < rows; j++) for (i = 0; i < cols; i++) {
      var p = P[j][i], q = P[j][i + 1], u = P[j + 1][i], v = P[j + 1][i + 1];
      if ((i + j) % 2) { tri(p, q, v); tri(p, v, u); } else { tri(p, q, u); tri(q, v, u); }
    }
    if (mode !== "fill") for (j = 1; j < rows; j++) for (i = 1; i < cols; i++) if (r() < .18) out += '<circle cx="' + P[j][i][0].toFixed(1) + '" cy="' + P[j][i][1].toFixed(1) + '" r="' + (1.5 + r() * 1.5).toFixed(1) + '"/>';
    return out;
  }
  function bgMesh(seed) { return '<svg class="bgmesh" viewBox="0 0 800 520" preserveAspectRatio="xMidYMid slice" aria-hidden="true">' + mesh(800, 520, 12, 8, seed, "wire") + "</svg>"; }
  function shield(seed) {
    var path = "M115 6 L214 40 L206 142 C198 196 152 232 115 252 C78 232 32 196 24 142 L16 40 Z";
    return '<svg class="shield" viewBox="0 0 230 258" aria-hidden="true"><defs><clipPath id="sh' + seed + '"><path d="' + path + '"/></clipPath></defs>' +
      '<g clip-path="url(#sh' + seed + ')">' + mesh(230, 258, 5, 6, seed, "fill", ["var(--accent)", "var(--accent)", "var(--green)", "#7b61ff"]) + "</g>" +
      '<path class="rim" d="' + path + '"/>' +
      '<text x="115" y="140" text-anchor="middle" style="font:700 30px var(--mono);fill:#fff;opacity:.92">pq</text></svg>';
  }
  function term(title, lines, cls, animate) {
    return '<div class="term ' + (cls || "") + '"><div class="bar"><i></i><i></i><i></i><span>' + esc(title) + "</span></div><pre>" +
      lines.map(function (l, i) { return animate ? '<span class="ln" style="animation-delay:' + (0.35 + i * 0.32).toFixed(2) + 's">' + l + "</span>" : l; }).join(animate ? "" : "\n") + "</pre></div>";
  }
  var CROWN =
    "    ·      ✦      ·\n" +
    "   /\\     /\\     /\\\n" +
    "  /  \\   /  \\   /  \\\n" +
    " /    \\_/    \\_/    \\\n" +
    " |  ◆      ◆      ◆  |\n" +
    " |___________________|";

  // ---------- model ----------
  function avgRuns(a, k) {
    var rs = (a.runs || []).filter(function (r) { return r.metrics && typeof r.metrics[k] === "number"; });
    return rs.length ? rs.reduce(function (t, r) { return t + r.metrics[k]; }, 0) / rs.length : null;
  }
  function recordsOf(c) { return (c.attempts || []).filter(function (a) { return a.status === "promoted"; }).sort(function (a, b) { return a.at < b.at ? -1 : 1; }); }
  function peopleOf(c) { var p = {}; (c.attempts || []).forEach(function (a) { if (a.by && a.stage !== "baseline") p[a.by] = 1; }); return Object.keys(p); }
  function costOf(c, a) {
    var b = (DISPLAY[c.slug] || {}).baseline;
    if (!b || !a) return null;
    return { fee: b.fee / a.value, cpu: avgRuns(a, "cpu_max"), mem: avgRuns(a, "mem_max"), bytes: avgRuns(a, "script_bytes"), ratio: a.value };
  }
  function data() { return DEMO ? demoize(DATA) : DATA; }
  function demoize(src) {
    var d = JSON.parse(JSON.stringify(src)), c = d.challenges[0], seed = 7;
    function rnd() { seed = (seed * 16807) % 2147483647; return seed / 2147483647; }
    var people = ["Ryun1", "alice-uplc", "kwxm", "mmontin", "bezirg", "ladyb", "nullfox"];
    var models = [["Claude Fable 5.2", "Claude Code"], ["GPT-6 Sol", "Codex"], ["Opus 5.5", "Claude Code"], ["", ""], ["Gemini 4 Pro", "Jules"]];
    var t = new Date("2026-11-10T09:00:00Z").getTime(), v = 1, out = [];
    for (var i = 0; i < 20; i++) {
      t += (8 + rnd() * 40) * 3600e3;
      if (rnd() < 0.6) out.push({ at: new Date(t - 3e6).toISOString(), status: rnd() < 0.5 ? "rejected" : "landed", stage: "pr", value: v * (0.95 + rnd() * 0.04), by: people[Math.floor(rnd() * 7)], submission: "x", runs: [] });
      v *= 1 + (i === 4 ? 0.9 : 0.02 + rnd() * 0.12);
      var who = people[Math.floor(rnd() * 7)], m = models[Math.floor(rnd() * models.length)];
      out.push({ at: new Date(t).toISOString(), status: "promoted", stage: "promotion", value: v, by: who, model: m[0], harness: m[1], pr: 10 + i,
        submission: who.toLowerCase() + "-idea-" + (i + 1), summary: ["Unroll the W4 chains", "Share the I‖q prefix", "Partially applied builtins", "Inline the sha2_256 driver", "Trim program size", "Constant counters"][i % 6],
        runs: [{ metrics: { cpu_max: 3.878e9 / v * (0.92 + rnd() * 0.1), mem_max: 6.99e6 / v * (0.92 + rnd() * 0.1), script_bytes: 2000 + rnd() * 9000, fits_tx: true } }] });
    }
    c.attempts = out;
    var last = recordsOf(c).pop();
    c.record = { at: last.at, by: last.by, submission: last.submission, value: last.value };
    c.to_beat = last.value * 1.01;
    d.activity = out.slice().reverse().slice(0, 12).map(function (a) { return { at: a.at, by: a.by, slug: c.slug, status: a.status, submission: a.submission, value: a.value }; });
    return d;
  }

  // ---------- pieces ----------
  function promptBlock(slug, login) {
    var disp = DISPLAY[slug] || {};
    if (!disp.prompt) return '<p class="empty">This challenge isn\'t open yet. Its prompt will appear here when it opens.</p>';
    var lines = disp.prompt(login ? esc(login) : '<span class="k">&lt;your-github-login&gt;</span>');
    return '<div class="code"><button class="copy" type="button">Copy</button><pre>' +
      lines.map(function (l) { return l.replace(/<v>/g, '<span class="v">').replace(/<\/v>/g, "</span>"); }).join("\n") + "</pre></div>";
  }
  function wireCopy(root) {
    root.querySelectorAll(".copy").forEach(function (b) {
      b.addEventListener("click", function () {
        if (navigator.clipboard) navigator.clipboard.writeText(b.parentNode.querySelector("pre").textContent.trim());
        b.textContent = "Copied"; setTimeout(function () { b.textContent = "Copy"; }, 1200);
      });
    });
  }
  function steps() {
    var s = [["Get a copy", "Fork the repository. One command sets you up."], ["Improve it", "Make the program cheaper, yourself or with an AI agent."], ["Check it", "Run the real judge on your machine before sending."], ["Send it", "Open a pull request. It's scored on fresh signatures."], ["♛ Take the crown", "Beat the record by 1% on two fresh runs and it's yours."]];
    return '<div class="steps">' + s.map(function (r, i) { return '<div class="step' + (i === 4 ? " last" : "") + '"><span class="n">0' + (i + 1) + "</span><b>" + r[0] + "</b><p>" + r[1] + "</p></div>"; }).join("") + "</div>";
  }

  function chartSVG(c, mode) {
    var disp = DISPLAY[c.slug], recs = recordsOf(c);
    var times = (c.attempts || []).map(function (a) { return new Date(a.at).getTime(); });
    if (c.baseline && c.baseline.at) times.push(new Date(c.baseline.at).getTime());
    var t0 = Math.min.apply(null, times), t1 = Date.now();
    var val = function (v) { return mode === "ada" ? disp.baseline.fee / v / 1e6 : v; };
    var pts = [{ t: t0, v: val(1) }].concat(recs.map(function (r) { return { t: new Date(r.at).getTime(), v: val(r.value), r: r }; }));
    var hi = Math.max.apply(null, pts.map(function (p) { return p.v; }).concat(mode === "ada" ? [] : [c.to_beat])) * 1.12;
    var W = 1060, H = 280, L = 64, R = 12, T = 12, B = 28;
    var sx = function (t) { return L + (W - L - R) * (t - t0) / Math.max(1, t1 - t0); };
    var sy = function (v) { return T + (H - T - B) * (1 - v / hi); };
    var g = '<g class="grid">';
    for (var i = 0; i <= 4; i++) { var v = hi * i / 4; g += '<line x1="' + L + '" x2="' + (W - R) + '" y1="' + sy(v) + '" y2="' + sy(v) + '"/><text x="' + (L - 10) + '" y="' + (sy(v) + 4) + '" text-anchor="end">' + (mode === "ada" ? v.toFixed(2) + " ₳" : v.toFixed(1) + "×") + "</text>"; }
    g += '</g><text x="' + L + '" y="' + (H - 6) + '">' + esc(day(new Date(t0).toISOString())) + '</text><text x="' + (W - R) + '" y="' + (H - 6) + '" text-anchor="end">today</text>';
    var d = "M" + sx(pts[0].t) + "," + sy(pts[0].v);
    for (var j = 1; j < pts.length; j++) d += "H" + sx(pts[j].t) + "V" + sy(pts[j].v);
    d += "H" + sx(t1);
    var area = d + "V" + sy(0) + "H" + sx(t0) + "Z";
    var dots = pts.slice(1).map(function (p) { return '<circle class="pt" r="5" cx="' + sx(p.t) + '" cy="' + sy(p.v) + '"><title>' + esc(p.r.by + " · " + x(p.r.value)) + "</title></circle>"; }).join("");
    var bar = mode === "ada" ? "" : '<line class="barline" x1="' + L + '" x2="' + (W - R) + '" y1="' + sy(c.to_beat) + '" y2="' + sy(c.to_beat) + '"/><text x="' + (W - R - 4) + '" y="' + (sy(c.to_beat) - 8) + '" text-anchor="end" style="fill:var(--amber)">next record ≥ ' + c.to_beat.toFixed(2) + "×</text>";
    return '<svg viewBox="0 0 ' + W + " " + H + '" role="img" aria-label="Record over time">' + g + '<path class="area" d="' + area + '"/><path class="step" d="' + d + '"/>' + bar + dots + "</svg>";
  }

  // ---------- pages ----------
  function home(d) {
    var rows = d.challenges.map(function (c) {
      var disp = DISPLAY[c.slug] || {}, recs = recordsOf(c), cur = costOf(c, recs[recs.length - 1]);
      return '<tr class="go" data-go="#/c/' + esc(c.slug) + '"><td><span class="name">' + esc(disp.full) + '</span> <span class="pill open">Open</span><span class="mini">' + esc(disp.headline) + "</span></td>" +
        '<td class="n"><span class="g">' + (cur ? ada(cur.fee) : ada(disp.baseline.fee)) + '</span><span class="mini">was ' + ada(disp.baseline.fee) + "</span></td>" +
        '<td class="n">' + (cur ? x(cur.ratio) : "1.00×") + '</td><td class="n">' + peopleOf(c).length + '</td><td class="n"><a href="#/c/' + esc(c.slug) + '">View →</a></td></tr>';
    }).concat((d.upcoming || []).map(function (u) {
      var disp = DISPLAY[u.slug] || {};
      return '<tr class="soon"><td><span class="name">' + esc(disp.full || u.title) + '</span> <span class="pill">' + esc(u.when) + '</span><span class="mini">' + esc(disp.headline || u.one_line) + '</span></td><td class="n">—</td><td class="n">—</td><td class="n">—</td><td class="n"><a href="' + esc(u.link) + '">Design ↗</a></td></tr>';
    })).join("");

    var feed = (d.activity || []).slice(0, 5).map(function (a) {
      var what = a.status === "promoted" ? '<span class="pill rec">♛ New record</span>' : a.status === "rejected" ? '<span class="pill rej">Refused</span>' : /claim/.test(a.status) ? '<span class="pill claim">Scored</span>' : '<span class="pill">Landed</span>';
      return "<tr><td><b>" + esc(a.by) + '</b><span class="mini">' + ago(a.at) + "</span></td><td>" + what + '</td><td class="n">' + (typeof a.value === "number" ? x(a.value) : "") + "</td></tr>";
    }).join("");

    var demoRec = (d.challenges[0] && recordsOf(d.challenges[0]).pop()) || null, dc = demoRec ? costOf(d.challenges[0], demoRec) : null;
    var termLines = [
      '<span class="dim">$</span> cb score aiken-lms',
      '<span class="ok">✓</span> verify   <span class="dim">217/217 fresh cases</span>',
      '<span class="ok">✓</span> score    <span class="dim">64 fresh signatures</span>',
      '  fee      <span class="ok">' + (dc ? ada(dc.fee) : "0.185 ₳") + '</span> <span class="dim">per check</span>',
      '  ratio    <span class="acc">' + (dc ? x(dc.ratio) : "3.48×") + '</span> <span class="dim">cheaper</span>  <span class="gold">♛</span>',
      '<span class="dim">$</span> <span class="cursor"></span>'
    ];
    return '<section class="hero split">' + bgMesh(11) + '<div><div class="eyebrow">Open challenges · Cardano</div>' +
      "<h1>Post-quantum signatures on Cardano, priced in ada.</h1>" +
      '<p class="lede">Quantum computers may one day forge the signatures that protect Cardano wallets today. Quantum-safe signatures can already be checked on Cardano, but checking them costs too much. These challenges are about making that cheap. Anyone can enter, alone or with an AI coding agent, and every attempt is scored in public.</p>' +
      '<div class="buttons"><a class="button" href="#/join">Bring your agent →</a><a class="button ghost" href="#/c/aiken-lms">See the open challenge</a></div>' +
      '</div><div class="art">' + shield(5) + term("~/cardano-pq-challenges", termLines, "", true) + "</div></section>" +
      steps() + '<div class="divider">· ─ · ─ · ─ · ─ · ─ · ◆ · ─ · ─ · ─ · ─ · ─ ·</div>' +
      card("Challenges", '<table><thead><tr><th>Signature</th><th class="n">Cost per check</th><th class="n">Cheaper</th><th class="n">People</th><th></th></tr></thead><tbody>' + rows + "</tbody></table>") +
      '<div class="grid w">' +
      card("Latest activity", feed ? "<table><tbody>" + feed + "</tbody></table>" : '<p class="empty">Quiet so far. Be the first.</p>', '<a href="#/people">Everyone →</a>') +
      card("New here?", '<p class="d" style="margin-top:0">You don\'t need to be a cryptographer. Most entries come from someone working with an AI coding agent, which reads the rules and tests each idea for you.</p><p class="d">Each challenge explains what it is and why it matters in plain words, then gives you a prompt to copy.</p><a href="#/join">How to bring your agent →</a>') +
      "</div>";
  }

  function challenge(d, slug) {
    var c = d.challenges.filter(function (z) { return z.slug === slug; })[0];
    if (!c) return card("Not found", "<p>No challenge called " + esc(slug) + ".</p>");
    var disp = DISPLAY[slug], b = disp.baseline, recs = recordsOf(c), top = recs[recs.length - 1], cur = costOf(c, top);
    var nPeople = peopleOf(c).length;

    var hero = '<div class="crumb"><a href="#/">Challenges</a> / ' + esc(disp.full) + "</div>" +
      '<section class="hero" style="padding-top:0"><div class="eyebrow"><span class="pill open">Open</span>' + esc(disp.params) + "</div>" +
      "<h1>" + esc(disp.headline) + "</h1>" +
      '<div class="grid w" style="margin-top:26px"><div class="explain">' + disp.plain.map(function (p) { return "<p>" + esc(p) + "</p>"; }).join("") +
      '<div class="buttons"><a class="button" href="#enter">Enter this challenge →</a><a class="button ghost" href="#/how">How it\'s scored</a></div></div>' +
      '<div class="art"><div class="meshwrap"><svg viewBox="0 0 500 360" preserveAspectRatio="xMidYMid slice" style="width:100%;height:100%" aria-hidden="true">' + mesh(500, 360, 9, 6, 23, "wire") + "</svg></div>" +
        term("lms-key.txt", [esc(disp.tree).replace("public key (root)", '<span class="root">public key (root)</span>').replace(/●/g, '<span class="node">●</span>')], "tree", false) + '<p class="facts">How an LMS key works: one public key, 1,024 one-time keys below it. Checking a signature means hashing your way up the tree.</p></div></div></section>';

    var summary = cur
      ? "Checking one signature now costs <b class=\"g\">" + ada(cur.fee) + "</b>, down from " + ada(b.fee) + ". That's <b>" + x(cur.ratio) + " cheaper</b> than where we started."
      : "No one has beaten the starting program yet. Checking one signature costs " + ada(b.fee) + ".";
    var stats = card("Where it stands", '<p class="summary">' + summary + "</p>" +
      '<div class="stats">' +
      '<div class="stat hl"><div class="k">Cost per check</div><div class="v">' + (cur ? ada(cur.fee) : ada(b.fee)) + '</div><div class="s">started at ' + ada(b.fee) + "</div></div>" +
      '<div class="stat"><div class="k">Score</div><div class="v">' + (cur ? x(cur.ratio) : "1.00×") + '</div><div class="s">times cheaper · higher wins</div></div>' +
      '<div class="stat"><div class="k">Record holder</div><div class="v" style="font-family:var(--sans);font-size:22px;padding-top:5px">' + (top ? '<span class="crown">♛ ' + esc(top.by) + "</span>" : "—") + '</div><div class="s">' + (top ? "since " + day(top.at) : "the starting program") + "</div></div>" +
      '<div class="stat t"><div class="k">To take the crown</div><div class="v">≥ ' + c.to_beat.toFixed(2) + '×</div><div class="s">1% better than the record</div></div>' +
      "</div>", nPeople + (nPeople === 1 ? " person" : " people") + " · " + recs.length + (recs.length === 1 ? " record" : " records"));

    var chart = card("Progress", '<div class="chart" id="chart">' + chartSVG(c, "x") + "</div>",
      '<span class="seg"><button data-m="x" class="on">Times cheaper</button><button data-m="ada">₳ per check</button></span>');

    var budget = cur ? card("Room left in a transaction",
      '<p class="d" style="margin-top:0">Every Cardano transaction has a fixed allowance. The less of it one signature check takes, the more is left for everything else.</p>' +
      [["Compute", cur.cpu / LIMITS.cpu, b.cpu_max / LIMITS.cpu], ["Memory", cur.mem / LIMITS.mem, b.mem_max / LIMITS.mem], ["Program size", cur.bytes / LIMITS.script, b.bytes / LIMITS.script]].map(function (r) {
        return '<div class="bar"><span>' + r[0] + '</span><span class="track"><i class="base" style="width:' + (100 * Math.max(r[1], r[2])) + '%"></i><i class="now" style="width:' + (100 * r[1]) + '%"></i></span><span class="val">' + pct(r[1]) + ' <span class="f">/ ' + pct(r[2]) + "</span></span></div>";
      }).join("") + '<div class="legend"><span><i style="background:var(--green)"></i>Now</span><span><i style="background:var(--line)"></i>Where it started</span></div>') : "";

    var board = recs.slice().reverse().map(function (a, i) {
      return "<tr" + (i >= 5 ? ' class="more" hidden' : "") + "><td>" + (i === 0 ? '<span class="crown">♛ ' + esc(a.by) + "</span>" : "<b>" + esc(a.by) + "</b>") + '<span class="mini">' + esc(a.model ? "with " + a.model : "") + "</span></td>" +
        "<td>" + esc(a.summary || "") + '</td><td class="n">' + x(a.value) + '<span class="mini">' + ada(costOf(c, a).fee) + '</span></td><td class="n"><span class="mini">' + day(a.at) + "</span></td></tr>";
    }).join("");
    var records = card("Records", board ? '<table><thead><tr><th>Who</th><th>What they changed</th><th class="n">Score</th><th class="n">When</th></tr></thead><tbody>' + board + "</tbody></table>" +
        (recs.length > 5 ? '<button class="more-btn" id="showall" type="button">Show all ' + recs.length + " records</button>" : "")
      : '<p class="empty">The starting program still holds. The first valid entry that beats it by 1% takes the crown.</p>');

    var enter = '<div id="enter">' + card("Enter", '<div class="grid w"><div>' +
      '<div class="tabs"><button data-t="agent" class="on">With an AI agent</button><button data-t="hand">By hand</button></div>' +
      '<div class="field"><label for="login">Your GitHub username</label><input id="login" placeholder="alice" autocomplete="off" spellcheck="false"></div>' +
      '<div id="enterbody"></div></div><div>' +
      '<h3 style="margin:4px 0 12px;font-size:17px">The rules, briefly</h3><ol class="rules">' +
      "<li><b>Change only the program</b> (<code>program.flat.hex</code>) and its source.</li>" +
      "<li><b>Never accept a bad signature.</b> It's tested on 217 fresh cases, valid and broken.</li>" +
      "<li><b>Beat the record by 1%</b>, measured on 64 fresh signatures.</li>" +
      "<li><b>One entry per pull request</b>, up to 10 a day.</li>" +
      "<li><b>Be honest</b> about which AI model helped, or leave it out.</li></ol>" +
      '<p class="small"><a href="#/how">How it\'s scored</a> · <a href="#/how">how results are checked</a> · <a href="https://github.com/' + REPO + "/blob/main/challenges/" + esc(slug) + '/RULES.md">Full rules</a></p>' +
      "</div></div>") + "</div>";

    return hero + stats + chart + budget + records + enter;
  }

  function wireChallenge(root, c) {
    root.querySelectorAll(".seg button").forEach(function (b) {
      b.addEventListener("click", function () {
        b.parentNode.querySelectorAll("button").forEach(function (o) { o.classList.toggle("on", o === b); });
        $("#chart").innerHTML = chartSVG(c, b.dataset.m);
      });
    });
    var sa = $("#showall");
    if (sa) sa.addEventListener("click", function () { root.querySelectorAll("tr.more").forEach(function (t) { t.hidden = false; }); sa.remove(); });
    var tab = "agent";
    function render() {
      var login = ($("#login").value || "").trim().toLowerCase();
      var body = tab === "agent"
        ? '<p class="d" style="margin-top:0">Copy this into Claude Code, Codex or any coding agent. It sets everything up and checks each attempt with the real judge before anything is sent.</p>' + promptBlock(c.slug, login)
        : '<p class="d" style="margin-top:0">You\'ll need git, the GitHub CLI and Rust installed. Then:</p><div class="code"><button class="copy" type="button">Copy</button><pre>' +
          '<span class="c"># 1. Get your own copy (once)</span>\ngh repo fork ' + REPO + " --clone\ncd cardano-pq-challenges\nscripts/join.sh " + esc(c.slug) + "\n\n" +
          '<span class="c"># 2. Edit work/' + esc(c.slug) + '/program.flat.hex, then check it</span>\ncb score ' + esc(c.slug) + "\n\n" +
          '<span class="c"># 3. Send it</span>\ncb submit ' + esc(c.slug) + ' --summary "what you changed"</pre></div>' +
          '<p class="small"><span class="mock">proposed</span> <code>join.sh</code> and <code>cb submit</code> don\'t exist yet.</p>';
      $("#enterbody").innerHTML = body; wireCopy($("#enterbody"));
    }
    root.querySelectorAll(".tabs button").forEach(function (b) {
      b.addEventListener("click", function () { tab = b.dataset.t; root.querySelectorAll(".tabs button").forEach(function (o) { o.classList.toggle("on", o === b); }); render(); });
    });
    $("#login").addEventListener("input", render);
    render();
  }

  function join(d, sel) {
    var all = d.challenges.map(function (c) { return { slug: c.slug, open: true }; }).concat((d.upcoming || []).map(function (u) { return { slug: u.slug, open: false, when: u.when }; }));
    sel = sel || all[0].slug;
    var list = all.map(function (a) {
      var disp = DISPLAY[a.slug] || {};
      return '<button type="button" data-s="' + esc(a.slug) + '" class="' + (a.slug === sel ? "on" : a.open ? "" : "off") + '">' + esc(disp.name || a.slug) + '<span class="sub">' + (a.open ? "Open now" : esc(a.when)) + "</span></button>";
    }).join("");
    var disp = DISPLAY[sel] || {};
    return '<section class="hero"><div class="eyebrow">Bring your agent</div><h1>Enter with an AI coding agent.</h1>' +
      '<p class="lede">Most entries come from someone working with an agent like Claude Code or Codex. Pick a challenge and copy its prompt. Your agent then sets everything up, reads the rules, tests each idea with the real judge, and only sends an entry when you say so.</p></section>' +
      '<div class="grid side">' + card("Challenge", '<div class="list" id="jlist">' + list + "</div>") +
      card(disp.full || sel, '<p class="d" style="margin-top:0">' + esc(disp.headline || "") + "</p>" + promptBlock(sel, null) +
        '<p class="small" style="margin-top:14px">Your agent will need git, the GitHub CLI (signed in) and Rust. Works on macOS, Linux, or Windows via WSL.</p>') + "</div>" +
      card("What your agent reads", '<div class="grid" style="gap:22px;grid-template-columns:repeat(3,1fr)"><div><b>AGENT.md</b><p class="d">How to behave: stay inside its work folder, report every result, wait for your go-ahead.</p></div><div><b>BRIEF.md</b><p class="d">The task on one page: what the program must do, how it\'s priced, what gets refused.</p></div><div><b>RULES.md</b><p class="d">Entry names, daily limits and conduct.</p></div></div>');
  }

  function people(d) {
    var m = {};
    d.challenges.forEach(function (c) {
      var recs = recordsOf(c), holder = recs.length ? recs[recs.length - 1].by : null;
      (c.attempts || []).forEach(function (a) {
        if (!a.by || a.stage === "baseline") return;
        var p = m[a.by] || (m[a.by] = { who: a.by, attempts: 0, records: 0, best: 0, models: {}, first: a.at });
        p.attempts++; if (a.status === "promoted") { p.records++; p.best = Math.max(p.best, a.value); }
        if (a.model) p.models[a.model] = 1; if (a.at < p.first) p.first = a.at;
        if (a.by === holder) p.crown = (DISPLAY[c.slug] || {}).name;
      });
    });
    var list = Object.keys(m).map(function (k) { return m[k]; }).sort(function (a, b) { return b.records - a.records || b.best - a.best; });
    var rows = list.map(function (p) {
      return "<tr><td>" + (p.crown ? '<span class="crown">♛ </span>' : "") + '<a href="https://github.com/' + esc(p.who) + '"><b>' + esc(p.who) + "</b></a>" + (p.crown ? '<span class="mini crown">Holds the ' + esc(p.crown) + " record</span>" : "") + "</td>" +
        '<td class="n">' + p.records + '</td><td class="n">' + p.attempts + '</td><td class="n">' + (p.best ? x(p.best) : "—") + '</td><td class="d">' + (Object.keys(p.models).map(esc).join(", ") || "—") + '</td><td class="n"><span class="mini">' + day(p.first) + "</span></td></tr>";
    }).join("");
    return '<section class="hero split">' + bgMesh(41) + '<div><div class="eyebrow">People</div><h1>' + list.length + (list.length === 1 ? " person has" : " people have") + " taken part.</h1>" +
      '<p class="lede">The <span class="crown">♛ crown</span> goes to whoever holds a challenge\'s current record, and moves when someone beats it.</p></div>' +
      '<div class="art"><pre class="asciiart">' + esc(CROWN) + "</pre></div></section>" +
      card("Standings", '<table><thead><tr><th>Who</th><th class="n">Records</th><th class="n">Entries</th><th class="n">Best</th><th>AI models used</th><th class="n">Joined</th></tr></thead><tbody>' + rows +
        (list.length < 5 ? '<tr><td colspan="6" class="empty">There\'s plenty of room on the first board. <a href="#/join">Bring your agent →</a></td></tr>' : "") + "</tbody></table>");
  }

  function doc(eyebrow, title, lede, sections, art) {
    var first = true;
    var toc = sections.map(function (s) {
      if (s[0] === null) return '<div class="tocgroup">' + esc(s[1]) + "</div>";
      var on = first; first = false;
      return '<a href="#' + s[0] + '"' + (on ? ' class="on"' : "") + ">" + esc(s[1]) + "</a>";
    }).join("");
    return '<section class="hero split">' + bgMesh(eyebrow.length * 7) + '<div><div class="eyebrow">' + eyebrow + "</div><h1>" + title + '</h1><p class="lede">' + lede + "</p></div>" + '<div class="art">' + (art || "") + "</div></section>" +
      '<div class="grid side"><div class="toc"><div class="list" id="toc">' + toc + "</div></div>" +
      card("", '<div class="prose">' + sections.map(function (s, i) { return s[0] === null ? '<h2 class="group' + (i ? "" : " first") + '" id="g-' + (i ? "safe" : "score") + '">' + esc(s[1]) + "</h2>" : '<h3 id="' + s[0] + '">' + esc(s[1]) + "</h3>" + s[2]; }).join("") + "</div>") + "</div>";
  }
  function how() {
    var secs = [[null, "How it's scored"]].concat(scoring(), [[null, "Why it's safe"]], safety());
    return doc("How it works", "How entries are scored, and why you can trust the result.",
      "One number decides: how much cheaper your program is to run on Cardano than the starting program, on signatures nobody has seen before. And two promises: a wrong program can't take the record, and nothing you send runs anywhere with secrets.",
      secs, shield(9) + feeTerm());
  }
  function scoring() {
    return [
      ["s-idea", "The idea", "<p>Running a smart contract on Cardano costs a fee. The fee depends on how much compute and memory the contract uses and how big it is. We measure your program the way the network would, and compare its fee with the starting program's.</p>"],
      ["s-fee", "The fee", '<div class="formula">fee = memory × 0.0577 + compute × 0.0000721 + bytes × 15 <span class="f">lovelace</span></div><p>Size is paid every time the program runs, so a smaller program and a faster program both help. Trading one for the other is most of the game.</p>'],
      ["s-score", "The score", '<div class="formula">score = starting fee ÷ your fee <span class="f">(higher wins)</span></div><p>The starting program costs about <b class="g">0.643 ₳</b> per check. A score of 3.48× means about <b class="g">0.185 ₳</b>.</p>'],
      ["s-fresh", "Fresh signatures every time", "<p>Each run makes a new key and 64 new signatures from a random seed, so there's no fixed test to memorise. Before any of that, your program must answer all 217 correctness cases (see <a href=\"#y-wrong\">can a wrong answer win?</a> below).</p>"],
      ["s-steps", "From entry to crown", '<pre class="asciiflow">' +
        ' <b>your PR</b> ──▶ <b>checked</b> ──▶ <b>scored</b> ──▶ <b>added to main</b> ──▶ <b>2 fresh runs</b> ──▶ <span class="a">♛ record</span>\n' +
        '               │            │                              │\n' +
        '               ▼            ▼                              ▼\n' +
        '          <span class="r">✗ refused</span>    <span class="g">a claim</span>                  <span class="r">✗ not past the bar</span>\n' +
        '        <span class="f">(push again)</span>  <span class="f">(posted on PR)</span>              <span class="f">(still credited)</span></pre>' +
        '<ol class="rules"><li>Your pull request is checked and scored once. That score is a <b>claim</b>.</li><li>If the claim is valid, your entry is <b>added to the main repository</b> with you as author, whether or not it beats the record.</li><li>Two more runs with fresh signatures must both beat the record by 1%. Then it\'s the <span class="crown">♛ record</span>.</li></ol><p class="note">A claim that only just clears the bar can miss on the confirming runs. Aim comfortably past it.</p>'],
      ["s-not", "Shown, but not scored", "<p>The cost inside an example wallet contract, and whether the worst case fits in one transaction, are shown for context but don't change your score.</p>"]
    ];
  }
  function feeTerm() { return term("fee.txt", ['<span class="dim">#</span> one LMS check, priced like mainnet', "", "  memory   × <span class=\"acc\">0.0577</span>", "+ compute  × <span class=\"acc\">0.0000721</span>", "+ bytes    × <span class=\"acc\">15</span>", "  <span class=\"dim\">─────────────────────</span>", "= fee      <span class=\"ok\">lovelace</span>", "", "score = <span class=\"dim\">start fee</span> ÷ <span class=\"ok\">your fee</span>"], "", false); }
  function safety() {
    var cls = [["Valid signatures", 16, "random positions in the key"], ["Edge positions", 7, "first and last keys; empty and long messages"], ["Tampered headers", 21, "fields with extra bytes set"], ["Wrong types", 30, "out-of-range values, mismatched settings"], ["Wrong sizes", 8, "too short, too long, empty"], ["Flipped bits", 87, "one bit changed anywhere"], ["Tampered keys", 48, "one byte of the public key changed"]];
    return [
      ["y-wrong", "Can a wrong answer win?", "<p>No. Every run draws fresh keys and signatures, so a program that's right only on examples it has seen will fail. Each group of tests is there to catch one kind of shortcut:</p><table><thead><tr><th>Test group</th><th class=\"n\">Cases</th><th>What it tries</th></tr></thead><tbody>" +
        cls.map(function (r) { return "<tr><td>" + r[0] + '</td><td class="n">' + r[1] + '</td><td class="d">' + r[2] + "</td></tr>"; }).join("") + '</tbody></table><p style="margin-top:14px">Every expected answer is checked against an independent reference. Six real broken programs and 37 simulated shortcuts are kept as proof: each one must fail.</p>'],
      ["y-ci", "Can an entry attack the scoring system?", "<p>Nothing in your pull request is run as code. The judge runs the main repository's own code and treats your entry as data, with no secrets and no network. Only the final step that adds an entry can write to the repository, and it checks everything again first.</p>"],
      ["y-node", "Is the judge the real Cardano node?", "<p>It's a faithful re-implementation with extra safety checks. Every new record is also checked against the real node's evaluator. Where the two are known to differ, the judge is the stricter one.</p>"],
      ["y-use", "Can I use a record in production?", '<p class="note">Not as it is. Records aren\'t audited, and LMS keys are one-time: signing twice with the same leaf leaks the key. Treat a record as a fast starting point for a proper review.</p>'],
      ["y-report", "Found a problem?", '<p>If you find a wrong program that passes, or a judge bug that could change a result, please report it privately through the <a href="https://github.com/' + REPO + '/security">security policy</a>. For anything else, <a href="https://github.com/' + REPO + '/issues/new/choose">open an issue</a>.</p>']
    ];
  }

  var MENU_DEMO = null;
  function buildMenuOnce(d) { if (MENU_DEMO !== DEMO) { MENU_DEMO = DEMO; buildMenu(d); } }
  // ---------- header menu ----------
  function buildMenu(d) {
    var open = d.challenges.map(function (c) {
      var disp = DISPLAY[c.slug] || {}, recs = recordsOf(c), cur = costOf(c, recs[recs.length - 1]);
      return '<a role="menuitem" href="#/c/' + esc(c.slug) + '"><span class="dot"></span><span><b>' + esc(disp.full || c.slug) + "</b><small>" + esc(disp.headline || "") + "</small></span>" +
        '<span class="mval">' + (cur ? ada(cur.fee) : "") + "</span></a>";
    }).join("");
    var soon = (d.upcoming || []).map(function (u) {
      var disp = DISPLAY[u.slug] || {};
      return '<span class="soon"><span class="dot off"></span><span><b>' + esc(disp.full || u.title) + "</b><small>" + esc(u.when) + "</small></span></span>";
    }).join("");
    $("#cmenupanel").innerHTML = '<div class="mlabel">Open now</div>' + open + (soon ? '<div class="mlabel">Coming up</div>' + soon : "") +
      '<a role="menuitem" class="all" href="#/">All challenges →</a>';
  }
  function wireMenu() {
    var m = $("#cmenu"), b = m.querySelector(".menubtn");
    function set(o) { m.classList.toggle("open", o); b.setAttribute("aria-expanded", o ? "true" : "false"); }
    b.addEventListener("click", function (e) { e.stopPropagation(); set(!m.classList.contains("open")); });
    m.addEventListener("mouseenter", function () { if (matchMedia("(hover: hover)").matches) set(true); });
    m.addEventListener("mouseleave", function () { set(false); });
    document.addEventListener("click", function (e) { if (!m.contains(e.target)) set(false); });
    document.addEventListener("keydown", function (e) { if (e.key === "Escape") { set(false); b.focus(); } });
    m.querySelector(".menupanel").addEventListener("click", function (e) { if (e.target.closest("a")) set(false); });
  }

  // ---------- router ----------
  var joinSel = null, pendingScroll = null;
  function route() {
    var d = data(), h = location.hash.replace(/^#/, "") || "/", main = $("#main"), r = "home";
    CARDN = 0;
    if (h.charAt(0) !== "/") { var el = document.getElementById(h); if (el) el.scrollIntoView({ behavior: "smooth" }); return; }
    if (h.indexOf("/c/") === 0) { r = "home"; var slug = h.slice(3); main.innerHTML = challenge(d, slug); var c = d.challenges.filter(function (z) { return z.slug === slug; })[0]; if (c) wireChallenge(main, c); }
    else if (h === "/people") { r = "people"; main.innerHTML = people(d); }
    else if (h === "/scoring" || h === "/safety") { pendingScroll = h === "/safety" ? "g-safe" : null; location.replace("#/how"); return; }
    else if (h === "/how") { r = "how"; main.innerHTML = how(); }
    else if (h === "/join") { r = "join"; main.innerHTML = join(d, joinSel); main.querySelectorAll("#jlist button").forEach(function (b) { b.addEventListener("click", function () { joinSel = b.dataset.s; route(); }); }); }
    else main.innerHTML = home(d);
    document.querySelectorAll("#nav [data-r]").forEach(function (a) { a.classList.toggle("on", a.dataset.r === r); });
    document.querySelectorAll("#cmenupanel a").forEach(function (a) { a.classList.toggle("cur", a.getAttribute("href") === "#" + h); });
    buildMenuOnce(d);
    main.querySelectorAll("tr[data-go]").forEach(function (tr) { tr.addEventListener("click", function () { location.hash = tr.dataset.go; }); });
    main.querySelectorAll('a[href^="#"]:not([href^="#/"])').forEach(function (a) {
      a.addEventListener("click", function (e) {
        e.preventDefault(); var t = document.getElementById(a.getAttribute("href").slice(1)); if (t) t.scrollIntoView({ behavior: "smooth", block: "start" });
        if (a.parentNode.classList.contains("list")) a.parentNode.querySelectorAll("a").forEach(function (o) { o.classList.toggle("on", o === a); });
      });
    });
    wireCopy(main);
    if (pendingScroll && document.getElementById(pendingScroll)) { document.getElementById(pendingScroll).scrollIntoView(); pendingScroll = null; }
    else if (r !== "join") window.scrollTo(0, 0);
  }

  var root = document.documentElement;
  if (window.matchMedia && matchMedia("(prefers-color-scheme: dark)").matches) root.dataset.theme = "dark";
  $("#theme").addEventListener("click", function () { root.dataset.theme = root.dataset.theme === "dark" ? "light" : "dark"; });
  if (/demo/.test(location.search)) { DEMO = true; $("#demo").checked = true; }
  $("#demo").addEventListener("change", function (e) { DEMO = e.target.checked; route(); });
  fetch("data/challenges.json").then(function (r) { return r.json(); })
    .then(function (v) { DATA = v; wireMenu(); window.addEventListener("hashchange", route); route(); if (/menu/.test(location.search)) $("#cmenu").classList.add("open"); })
    .catch(function (e) { $("#main").textContent = "Could not load data: " + e; });
})();
