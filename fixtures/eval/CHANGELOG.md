# Evaluation fixture changelog

`smoke.json` is test data for the #45 harness contract, not the #19 60–100-question
evaluation fixture (which stays owner-authored). Each entry pins the exact
`smoke.json` bytes by SHA-256; a changed fixture needs a new entry and version.

- v2 (2026-12-14) — e9423d6f1cdafb10ded295a40ecf2216b26c7959c603e4d9ba6ce32d8743c153 — test pack moved to graph-rag-t37 v2 (its refusal is now exercised); fixture version bumped.
- v1 (2026-12-12) — d7ae104779655014065e0c7b4c023f979a59aa5a1eafc429d850a28a04d11ecb — initial smoke fixture: eight scripted questions with mechanical gold paths over the pinned #37 test pack (`graph-rag-t37` v1) and synthetic graph (v1, `b46f5adf54e0a14054d38ba1f46f8029aa695af1cb9868cb6a4759d55f6a97bf`), covering the two-hop pack trace, a three-hop synthetic path, the curated and machine-extracted facts, the executable-not-requirement-bearing test, a stale edge, and an uncited intermediate (discordant loss).
