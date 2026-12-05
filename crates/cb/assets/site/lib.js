// Pure functions the page scripts share: no DOM, no requests, no storage. Loaded on every
// page before enhance.js as the frozen global CB; under Node (the tests in test/lib.test.js)
// it is the module's export. Every input may come from a pull request or the address bar:
// nothing here throws, and nothing returns a value it has not checked.
(function () {
  "use strict";
  var SLUG = /^[a-z0-9](?:[a-z0-9-]{0,62}[a-z0-9])?$/;
  // site.toml's repo rule: owner/name, neither "." nor "..".
  var REPO = /^[A-Za-z0-9-]{1,39}\/(?!\.\.?$)[A-Za-z0-9._-]{1,100}$/;

  function decode(s) {
    try { return decodeURIComponent(s); } catch (e) { return null; }
  }
  function pad(n) { return (n < 10 ? "0" : "") + n; }

  // "just now", "<n> min ago", "<n> h ago", "<n> days ago", else the UTC date; "" when
  // either time is not a time. A time in the future (past clock skew) reads as its date.
  function relTime(iso, nowMs) {
    if (typeof iso !== "string" || !/^\d{4}-\d\d-\d\dT/.test(iso)) return "";
    var t = Date.parse(iso);
    if (!isFinite(t) || typeof nowMs !== "number" || !isFinite(nowMs)) return "";
    var s = (nowMs - t) / 1000;
    if (s < 90 && s > -90) return "just now";
    // (Each count on its own line: the script scan refuses a quote after a `/` on its line.)
    var min = Math.round(s / 60), hours = Math.round(s / 3600), days = Math.round(s / 86400);
    if (s > 0 && s < 90 * 60) return min + " min ago";
    if (s > 0 && s < 36 * 3600) return hours + " h ago";
    if (s > 0 && s < 45 * 86400) return days + " days ago";
    var d = new Date(t);
    return d.getUTCFullYear() + "-" + pad(d.getUTCMonth() + 1) + "-" + pad(d.getUTCDate());
  }

  // "#attempts?by=alice&status=bad" -> {by: "alice", status: "bad"}. Any other hash, an
  // unknown key or a value that does not decode leaves that field "".
  function parseFilter(hash) {
    var f = { by: "", status: "" };
    if (typeof hash !== "string" || hash.indexOf("#attempts?") !== 0) return f;
    var seen = { by: false, status: false };
    hash.slice(10).split("&").forEach(function (kv) {
      var i = kv.indexOf("=");
      if (i < 0) return;
      var k = kv.slice(0, i), v = decode(kv.slice(i + 1));
      if (k === "by" && !seen.by && v !== null) { f.by = v; seen.by = true; }
      if (k === "status" && !seen.status && v !== null) { f.status = v; seen.status = true; }
    });
    return f;
  }

  // The inverse: "#attempts", then each non-empty field, percent-encoded.
  function filterHash(f) {
    var parts = [];
    if (f && typeof f.by === "string" && f.by) parts.push("by=" + encodeURIComponent(f.by));
    if (f && typeof f.status === "string" && f.status) parts.push("status=" + encodeURIComponent(f.status));
    return "#attempts" + (parts.length ? "?" + parts.join("&") : "");
  }

  // Whether row {by, status} passes filter f; an empty field matches every row.
  function rowMatches(row, f) {
    row = row || {};
    f = f || {};
    return (!f.by || row.by === f.by) && (!f.status || row.status === f.status);
  }

  // The old single-page hub linked "index.html#<slug>": that slug's page, if it is listed.
  function legacyTarget(hash, slugs) {
    if (typeof hash !== "string" || hash.charAt(0) !== "#" || !Array.isArray(slugs)) return null;
    var s = decode(hash.slice(1));
    return s !== null && SLUG.test(s) && slugs.indexOf(s) >= 0 ? s + "/index.html" : null;
  }

  // https://github.com/ and a plain path, else null.
  function safeGithubUrl(u) {
    return typeof u === "string" && /^https:\/\/github\.com\/[A-Za-z0-9._~\/-]*$/.test(u) ? u : null;
  }

  // A pull request's own page in `repo` (the page's checked "owner/name", never state.json's):
  // only when `u` is exactly that repository's /pull/<digits>, rebuilt from those parts.
  function prUrl(u, repo) {
    if (typeof u !== "string" || typeof repo !== "string" || !REPO.test(repo)) return null;
    var head = "https://github.com/" + repo + "/pull/";
    if (u.slice(0, head.length).toLowerCase() !== head.toLowerCase()) return null;
    var n = u.slice(head.length);
    return /^[1-9][0-9]{0,9}$/.test(n) ? head + n : null;
  }

  // The open pull requests state.json lists as touching challenge `slug`.
  function prsFor(state, slug) {
    if (!state || typeof state !== "object" || !Array.isArray(state.pulls)) return [];
    return state.pulls.filter(function (p) {
      return !!p && typeof p === "object" && Array.isArray(p.challenges) && p.challenges.indexOf(slug) >= 0;
    });
  }

  var CB = Object.freeze({
    relTime: relTime,
    parseFilter: parseFilter,
    filterHash: filterHash,
    rowMatches: rowMatches,
    legacyTarget: legacyTarget,
    safeGithubUrl: safeGithubUrl,
    prUrl: prUrl,
    prsFor: prsFor
  });
  if (typeof module === "object" && module && module.exports) module.exports = CB;
  else window.CB = CB;
})();
