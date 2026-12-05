# Spike: site redesign (throwaway reference, 2026-12-05)

The visual and copy target for `../2026-12-05-site-redesign-design.md`. Not code to keep:
it is a client-rendered prototype that breaks the site's CSP on purpose (inline styles).

- `site/`: serve with `python3 -m http.server --directory site`, open `/#/`, add `?demo` for
  synthetic data (20 records, 7 people). The final state (v6) is the target; `shots/` has
  v3 (layout), v4 (art), v5 (header menu), v6 (How it works).
- `docs/`: drafts of README.md, AGENT.md, scripts/join.sh and the aiken-lms RULES/SCORING/SAFETY
  and BRIEF (BRIEF becomes PROMPT.md). `STRUCTURE.md` is superseded by the design doc.
