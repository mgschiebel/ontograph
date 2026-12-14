# Fixture pack changelog

- v2 (2026-12-14) — bfb2957ea8766ff0314cb3d584238d5daac9bd30c0881f00c36fec55aa4501ad — the ontology now imports the schema.org extract named by the manifest refusal, so the refusal is exercised (#49).
- v1 (2026-12-12) — 7a84013a3d3b70c82c2173f815824e899373f1825eee21467c7c57937a93ebd5 — initial pack: ontology and facts payloads, plus a refusal for the unpinned schema.org extract.

The fixture vocabulary is local (`fx:` terms only). The service assertion, validity
and extraction-trust IRIs are deliberately deferred while #32/#35/#34 are open; the
synthetic graph records the seeded cases as plain entities so those decisions are not
pre-empted.
