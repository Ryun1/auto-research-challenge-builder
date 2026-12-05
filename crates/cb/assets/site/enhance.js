// Enhancements on every page, after lib.js (CB). Each page is complete without this script;
// each feature runs on its own, so one that fails leaves the rest, and its part of the page,
// as the server wrote it. `hidden` controls are shown once they work; only the filter hides.
// Logins, statuses, PR titles, the hash and storage are untrusted: the DOM is built through
// el() (TAGS, checked classes), textContent and attr() (ATTRS; hrefs through CB), and a
// hash or stored value is used only if it equals one of the page's own values.
// crates/cb/src/pages/script_check.rs pins these helpers and refuses everything else.
"use strict";
(function () {
  if (typeof CB !== "object" || !CB) return;
  var root = document.body.getAttribute("data-root") || "";
  var ROOT = /^(\.\.\/)*$/.test(root) ? root : "";
  var THEMES = ["system", "light", "dark"];
  // The outcome classes the attempts rows carry (num::outcome), in the order offered.
  var OUTCOMES = ["good", "wait", "plain", "bad", "warn", "base"];
  var OUTCOME_LABELS = Object.freeze({
    good: "Record", wait: "Claims a record", plain: "Valid, not a record",
    bad: "Failed or rejected", warn: "Run failed", base: "Baseline"
  });

  // helpers (the same text as research.js's; the scan pins both)
  var ATTRS = Object.freeze({
    "class": 1, id: 1, "for": 1, value: 1, href: 1, rel: 1, title: 1, "aria-label": 1,
    "aria-live": 1, "data-theme": 1
  });
  var TAGS = Object.freeze({
    a: 1, bdi: 1, label: 1, li: 1, option: 1, p: 1, select: 1, span: 1, ul: 1
  });
  function has(o, k) { return Object.prototype.hasOwnProperty.call(o, k); }
  // The one way this file sets an attribute: a name from ATTRS, an href through safeUrl.
  function attr(e, key, value) {
    if (!has(ATTRS, key)) throw new Error("attribute not allowed: " + key);
    value = String(value);
    if (key === "href") {
      value = safeUrl(value);
      if (value === null) return e;
    }
    e.setAttribute(key, value);
    return e;
  }
  // This file links only to GitHub.
  function safeUrl(u) { return CB.safeGithubUrl(u); }
  // The only way this file makes an element: a name from TAGS, a class of plain words.
  function el(tag, cls, text) {
    if (!has(TAGS, tag)) throw new Error("element not allowed: " + tag);
    var e = document.createElement(tag);
    if (cls) {
      if (!/^[a-z][a-z0-9 -]*$/.test(cls)) throw new Error("class not allowed");
      e.className = cls;
    }
    if (text !== undefined && text !== null) e.textContent = String(text);
    return e;
  }
  function add(into) {
    for (var i = 1; i < arguments.length; i++) {
      var x = arguments[i];
      if (x === null || x === undefined || x === false) continue;
      into.appendChild(typeof x === "string" ? document.createTextNode(x) : x);
    }
    return into;
  }
  function each(list, f) { for (var i = 0; i < list.length; i++) f(list[i], i); }

  // index.html#<slug>, the old single-page hub's links
  // Only on the hub, and only to a slug the hub itself links as "<slug>/index.html" that is
  // not also an id on this page.
  function redirectLegacy() {
    if (ROOT !== "" || !location.hash) return;
    var slugs = [];
    each(document.querySelectorAll("main a[href]"), function (a) {
      var m = /^([a-z0-9-]+)\/index\.html$/.exec(a.getAttribute("href") || "");
      if (m && slugs.indexOf(m[1]) < 0 && !document.getElementById(m[1])) slugs.push(m[1]);
    });
    var legacy = CB.legacyTarget(location.hash, slugs); if (legacy !== null) location.replace(legacy);
  }

  // the theme: system, light, dark
  function storedTheme() {
    var t = null;
    try { t = localStorage.getItem("cb-theme"); } catch (e) { t = null; }
    return THEMES.indexOf(t) >= 0 ? t : "system";
  }
  function applyTheme(t) {
    var html = document.documentElement;
    if (t === "system") html.removeAttribute("data-theme");
    else attr(html, "data-theme", t);
  }
  function theme() {
    var t = storedTheme();
    applyTheme(t);
    var btn = document.querySelector("button.theme");
    if (!btn) return;
    function show() {
      var next = THEMES[(THEMES.indexOf(t) + 1) % THEMES.length];
      btn.textContent = "Theme: " + t;
      attr(btn, "aria-label", "Theme: " + t + ". Switch to " + next);
    }
    btn.addEventListener("click", function () {
      t = THEMES[(THEMES.indexOf(t) + 1) % THEMES.length];
      applyTheme(t);
      try { localStorage.setItem("cb-theme", t); } catch (e) { /* not kept: no storage */ }
      show();
    });
    show();
    btn.hidden = false;
  }

  // copy buttons
  function selectAndCopy(node) {
    try {
      var range = document.createRange();
      range.selectNodeContents(node);
      var sel = window.getSelection();
      sel.removeAllRanges();
      sel.addRange(range);
      return document.execCommand("copy") === true;
    } catch (e) {
      return false;
    }
  }
  function copyText(node, done) {
    var text = node.textContent;
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(function () { done(true); }, function () {
        done(selectAndCopy(node));
      });
    } else {
      done(selectAndCopy(node));
    }
  }
  function copyButton(btn) {
    var target = document.getElementById(btn.getAttribute("data-copy") || "");
    if (!target) return;
    var label = btn.textContent, timer = null;
    // The button's new words ("Copied") are read out, then it says what it does again.
    attr(btn, "aria-live", "polite");
    btn.addEventListener("click", function () {
      copyText(target, function (ok) {
        btn.textContent = ok ? "Copied" : "Selected. Copy it with your keyboard.";
        clearTimeout(timer);
        timer = setTimeout(function () { btn.textContent = label; }, 2000);
      });
    });
    btn.hidden = false;
  }
  function copyButtons() {
    each(document.querySelectorAll("button.copy[data-copy]"), function (b) {
      try { copyButton(b); } catch (e) { /* this button stays hidden */ }
    });
  }

  // relative times; the UTC time stays in title and datetime
  function times() {
    var now = Date.now();
    each(document.querySelectorAll("time[datetime]"), function (t) {
      var rel = CB.relTime(t.getAttribute("datetime"), now);
      if (!rel) return;
      if (!t.getAttribute("title")) attr(t, "title", t.textContent);
      t.textContent = rel;
    });
  }

  // the attempts filter
  function select(id, label, all, options) {
    var s = attr(el("select"), "id", id);
    add(s, attr(el("option", null, all), "value", ""));
    options.forEach(function (o) { add(s, attr(el("option", null, o[1]), "value", o[0])); });
    return { box: add(el("span", "filter"), attr(el("label", null, label), "for", id), " ", s), select: s };
  }
  function filters() {
    var form = document.querySelector("form.filters");
    var table = document.querySelector("table.attempts");
    if (!form || !table) return;
    var rows = table.querySelectorAll("tbody tr");
    var authors = [], present = [];
    each(rows, function (r) {
      var by = r.getAttribute("data-by"), st = r.getAttribute("data-status");
      if (by && authors.indexOf(by) < 0) authors.push(by);
      if (st && present.indexOf(st) < 0) present.push(st);
    });
    authors.sort();
    var outcomes = OUTCOMES.filter(function (s) { return present.indexOf(s) >= 0; });
    var outSel = select("filter-status", "Outcome", "All outcomes", outcomes.map(function (s) {
      return [s, OUTCOME_LABELS[s]];
    }));
    var bySel = select("filter-by", "Author", "All authors", authors.map(function (a) { return [a, a]; }));
    var count = attr(el("p", "filter-count"), "aria-live", "polite");
    // A value from the hash counts only when it is one of the options built above.
    function known(f) {
      return {
        by: authors.indexOf(f.by) >= 0 ? f.by : "",
        status: outcomes.indexOf(f.status) >= 0 ? f.status : ""
      };
    }
    function apply(f, say) {
      outSel.select.value = f.status;
      bySel.select.value = f.by;
      var shown = 0;
      each(rows, function (r) {
        var row = { by: r.getAttribute("data-by") || "", status: r.getAttribute("data-status") || "" };
        var ok = CB.rowMatches(row, f);
        r.hidden = !ok;
        if (ok) shown++;
      });
      if (say) count.textContent = shown + " of " + rows.length + " attempts";
    }
    function changed() {
      var f = known({ by: bySel.select.value, status: outSel.select.value });
      apply(f, true);
      history.replaceState(null, "", CB.filterHash(f));
    }
    outSel.select.addEventListener("change", changed);
    bySel.select.addEventListener("change", changed);
    form.addEventListener("submit", function (e) { e.preventDefault(); });
    var f = known(CB.parseFilter(location.hash));
    var active = !!(f.by || f.status);
    add(form, outSel.box, bySel.box, count);
    form.hidden = false;
    apply(f, active);
    window.addEventListener("hashchange", function () {
      var h = location.hash;
      if (h.indexOf("#attempts") === 0) apply(known(CB.parseFilter(h)), true);
    });
    if (active) document.getElementById("attempts").scrollIntoView();
  }

  // open pull requests, from the deploy's state.json on this site
  function openPrs() {
    var box = document.getElementById("open-prs");
    var slug = box ? box.getAttribute("data-slug") || "" : "";
    // Links only into the page's own repository (site.toml), never state.json's.
    var repo = box ? box.getAttribute("data-repo") || "" : "";
    if (!/^[a-z0-9-]+$/.test(slug) || typeof fetch !== "function") return;
    fetch(ROOT + "state.json", { cache: "no-store" }).then(function (r) {
      return r.ok ? r.json() : null;
    }).then(function (s) {
      if (!s || typeof s.generated_at !== "string") return;
      var prs = CB.prsFor(s, slug).slice(0, 50);
      if (!prs.length) return;
      var list = el("ul", "pr-list");
      prs.forEach(function (p) {
        // Title and login in <bdi>; a link only if its number is the label's.
        var url = CB.prUrl(p.url, repo);
        if (url && url.slice(url.lastIndexOf("/") + 1) !== String(p.number)) url = null;
        var link = add(el(url ? "a" : "span"), typeof p.number === "number" ? "#" + p.number + " " : "",
          el("bdi", null, typeof p.title === "string" ? p.title.slice(0, 200) : ""));
        if (url) attr(attr(link, "href", url), "rel", "noopener noreferrer");
        var item = add(el("li"), link);
        if (typeof p.author === "string" && p.author) add(item, " by ", el("bdi", null, p.author.slice(0, 64)));
        if (p.draft === true) add(item, " (draft)");
        add(list, item);
      });
      // state.json is written at deploy time: say how old the list is
      var asOf = CB.relTime(s.generated_at, Date.now());
      var head = el("p", null, (prs.length === 1 ? "1 open pull request touches" : prs.length + " open pull requests touch")
        + " this challenge" + (asOf ? " (as of " + asOf + ")" : "") + ":");
      box.insertBefore(list, box.firstChild);
      box.insertBefore(head, list);
    }).catch(function () { /* no state: the link to GitHub stays */ });
  }

  function guarded(f) {
    try { f(); } catch (e) { /* this feature stays as the server rendered it */ }
  }
  document.addEventListener("DOMContentLoaded", function () {
    guarded(function () { attr(document.documentElement, "class", "js"); });
    guarded(redirectLegacy);
    guarded(theme);
    guarded(copyButtons);
    guarded(times);
    guarded(filters);
    guarded(openPrs);
  });
})();
