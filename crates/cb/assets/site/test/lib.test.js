// Tests of lib.js, the pure functions the page scripts share. Run with
// `node --test crates/cb/assets/site/test/lib.test.js`; the Rust test
// `site_js_unit_tests` runs it too.
"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const CB = require("../lib.js");

test("relTime", () => {
  const now = Date.parse("2026-12-05T00:00:00Z");
  assert.equal(CB.relTime("2026-12-04T23:59:30Z", now), "just now");
  assert.equal(CB.relTime("2026-12-04T23:00:00Z", now), "60 min ago");
  assert.equal(CB.relTime("2026-12-04T12:00:00Z", now), "12 h ago");
  assert.equal(CB.relTime("2026-12-01T00:00:00Z", now), "4 days ago");
  assert.equal(CB.relTime("2026-01-01T00:00:00Z", now), "2026-01-01");
  assert.equal(CB.relTime("nope", now), "");
});
test("filters round-trip and never throw", () => {
  assert.deepEqual(CB.parseFilter("#attempts?by=alice&status=bad"), { by: "alice", status: "bad" });
  assert.deepEqual(CB.parseFilter("#attempts?by=%E0%A4%A"), { by: "", status: "" });
  assert.equal(CB.filterHash({ by: "alice", status: "" }), "#attempts?by=alice");
  assert.equal(CB.rowMatches({ by: "bob", status: "bad" }, { by: "", status: "bad" }), true);
  assert.equal(CB.rowMatches({ by: "bob", status: "bad" }, { by: "alice", status: "" }), false);
});
test("links", () => {
  assert.equal(CB.legacyTarget("#ledger-cbor", ["ledger-cbor"]), "ledger-cbor/index.html");
  assert.equal(CB.legacyTarget("#../x", ["ledger-cbor"]), null);
  assert.equal(CB.safeGithubUrl("javascript:alert(1)"), null);
  assert.equal(CB.safeGithubUrl("https://github.com.evil.io/"), null);
  assert.equal(CB.safeGithubUrl("https://github.com/o/r/pull/1"), "https://github.com/o/r/pull/1");
  assert.deepEqual(CB.prsFor({ pulls: [{ number: 1, challenges: ["a"] }, { number: 2, challenges: ["b"] }] }, "a").map(p => p.number), [1]);
});

// Beyond the brief: the edges the page relies on.
test("relTime at its boundaries and on odd input", () => {
  const now = Date.parse("2026-12-05T00:00:00Z");
  assert.equal(CB.relTime("2026-12-04T23:58:31Z", now), "just now"); // 89 s
  assert.equal(CB.relTime("2026-12-04T23:58:30Z", now), "2 min ago"); // 90 s
  assert.equal(CB.relTime("2026-12-03T12:00:01Z", now), "36 h ago"); // just under 36 h
  assert.equal(CB.relTime("2026-12-03T12:00:00Z", now), "2 days ago");
  assert.equal(CB.relTime("2026-10-21T00:00:00Z", now), "2026-10-21"); // 45 days
  assert.equal(CB.relTime("2026-12-05T00:00:30Z", now), "just now"); // clock skew
  assert.equal(CB.relTime("2026-12-09T00:00:00Z", now), "2026-12-09"); // the future: a date
  for (const bad of [undefined, null, 5, {}, "", "2026-13-45T00:00:00Z"]) {
    assert.equal(CB.relTime(bad, now), "");
  }
  assert.equal(CB.relTime("2026-12-04T23:00:00Z", NaN), "");
});
test("a filter hash is always on #attempts and survives hostile values", () => {
  for (const f of [{ by: "", status: "" }, {}, null, { by: "a&status=x#y" }, { by: "\"><img>", status: "bad" }]) {
    const h = CB.filterHash(f);
    assert.ok(h.startsWith("#attempts"), h);
    assert.ok(!/[\s"<>#]/.test(h.slice(1)), h);
    assert.deepEqual(CB.parseFilter(h), { by: (f && typeof f.by === "string") ? f.by : "", status: (f && typeof f.status === "string") ? f.status : "" });
  }
  assert.equal(CB.filterHash({ by: "", status: "" }), "#attempts");
  assert.equal(CB.filterHash({ by: "alice", status: "bad" }), "#attempts?by=alice&status=bad");
  for (const h of [undefined, null, 7, "", "#", "#attempts", "#enter", "#attemptsx?by=a", "attempts?by=a", "#attempts?by", "#attempts?=x&&", "#attempts?%", "#attempts?status=%E0%A4%A&by=bob"]) {
    const f = CB.parseFilter(h);
    assert.equal(typeof f.by, "string");
    assert.equal(typeof f.status, "string");
  }
  assert.deepEqual(CB.parseFilter("#attempts?status=%E0%A4%A&by=bob"), { by: "bob", status: "" });
  assert.deepEqual(CB.parseFilter("#attempts?status=bad"), { by: "", status: "bad" });
  assert.deepEqual(CB.parseFilter("#enter?by=bob"), { by: "", status: "" });
  assert.equal(CB.rowMatches({ status: "bad" }, { by: "bob", status: "" }), false); // a row with no author
  assert.equal(CB.rowMatches({ by: "bob", status: "bad" }, { by: "bob", status: "bad" }), true);
});
test("legacy targets name only a listed slug", () => {
  const slugs = ["ledger-cbor", "aiken-lms"];
  assert.equal(CB.legacyTarget("#aiken-lms", slugs), "aiken-lms/index.html");
  for (const h of ["", "#", "#main", "#Aiken-lms", "#aiken-lms/", "#aiken-lms?x", "#%61iken-lms", "#javascript:alert(1)", "#//evil.example", "#-a", null, 3]) {
    assert.equal(CB.legacyTarget(h, slugs), h === "#%61iken-lms" ? "aiken-lms/index.html" : null, String(h));
  }
  assert.equal(CB.legacyTarget("#a", null), null);
  assert.equal(CB.legacyTarget("#a/b", ["a/b"]), null); // a listed value that is not a slug
});
test("safeGithubUrl accepts only plain github.com paths", () => {
  for (const u of ["https://github.com/", "https://github.com/o/r/pulls", "https://github.com/o/r/pull/12"]) {
    assert.equal(CB.safeGithubUrl(u), u);
  }
  for (const u of ["http://github.com/o", "https://github.com", "https://github.com@evil.io/", "https://evil.io/https://github.com/",
    "https://github.com/o/r\"onclick=x", "https://github.com/o r", "//github.com/o", " https://github.com/o", "HTTPS://github.com/o", null, 1, {}]) {
    assert.equal(CB.safeGithubUrl(u), null, String(u));
  }
});
test("prsFor reads only well-formed state", () => {
  for (const s of [null, undefined, "x", {}, { pulls: "x" }, { pulls: [null, 3, { challenges: "a" }] }]) {
    assert.deepEqual(CB.prsFor(s, "a"), []);
  }
  assert.ok(Object.isFrozen(CB));
});
test("a pull request links only into the page's own repository", () => {
  const repo = "Ryun1/cardano-pq-challenges";
  assert.equal(CB.prUrl("https://github.com/Ryun1/cardano-pq-challenges/pull/12", repo), "https://github.com/Ryun1/cardano-pq-challenges/pull/12");
  // GitHub's own spelling of the owner may differ in case: the link is rebuilt from the page's.
  assert.equal(CB.prUrl("https://github.com/ryun1/Cardano-PQ-Challenges/pull/7", repo), "https://github.com/Ryun1/cardano-pq-challenges/pull/7");
  for (const u of ["https://github.com/evil/repo/pull/12", "https://github.com/Ryun1/cardano-pq-challenges/pull/12/files",
    "https://github.com/Ryun1/cardano-pq-challenges/pull/0", "https://github.com/Ryun1/cardano-pq-challenges/pull/12#x",
    "https://github.com/Ryun1/cardano-pq-challenges/issues/12", "https://github.com/Ryun1/cardano-pq-challenges/pull/",
    "https://github.com/Ryun1/cardano-pq-challenges-x/pull/12", "javascript:alert(1)", null, 12]) {
    assert.equal(CB.prUrl(u, repo), null, String(u));
  }
  for (const r of ["", "Ryun1", "Ryun1/..", "a/b/c", "a b/c", null, "Ryun1/x\"/pull/1"]) {
    assert.equal(CB.prUrl("https://github.com/" + r + "/pull/1", r), null, String(r));
  }
});
