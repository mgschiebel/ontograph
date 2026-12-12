# Oxigraph fork with a redb backend as the durable store

Use a fork of **Oxigraph 0.5.14** with a **redb 5.0.1** storage backend, confined to `storage/` plus
feature wiring, as the service's durable store. It is the only candidate at the first purity tier that
also clears the invariants and the Transform axes: no C/C++ source, 4.86 MiB stripped static-musl,
compatible with the fixture, crash-recoverable, with commit-version allocation, CAS and a unique
transform-id check in one transaction. The cost is a 1,584-line fork to maintain and a 6.7–7.0×
install-time load (T2). Decision method: invariants binary; axes tiered; order **purity →
performance → size → maturity → maintenance**.

## Considered Options

- **Oxilite 0.10.0 on rusqlite** — tier-3 purity (SQLite in C), 6.63 MiB (T1 size), load 3.3× (T1),
  R6 native. The fallback if the fork's maintenance cost is rejected, not the first choice.
- **Oxilite 0.10.0 on Turso** — tier-3 purity (mandatory SimSIMD C), 15.85 MiB (T2 on the 8/16/32
  scale), property-path p95 318× (T3). Rejected.
- **Oxigraph 0.5.14 + RocksDB** — tier-3 purity (C++), 8.32 MiB (T2), no backend seam, so a fork is
  needed anyway. Rejected.
- **Memory-only Oxigraph** — 3.91 MiB and fast, but no crash recovery or version pinning; invariant
  failure, not a tier trade-off.
- **Bespoke three-index store over redb** — tier-1 purity, but weeks of work and no query/update
  engine; the control, not the choice.

## Consequences

- Maintain a 1,584-line diff against Oxigraph upstream (storage adapter plus wiring); the diff is
  committed as `docs/research/ontology-graph-provider/27-p2-redb-fork.diff`.
- Install-time load is 6.7–7.0× the in-memory baseline (T2); query p95 is 1.4× BGP, 2.4× path and
  ~1× graph (T1). Revisit if bulk ingest stops being an install-time cost.
- R6 commit versions live in the adapter; R11 (validity/retraction) stays service code. The Transform
  façade is validated in #30.
- Size is 4.86 MiB, leaving 3.14 MiB inside the T1 ceiling for TLS, MCP and the pack loader. The 8 MiB
  figure is now a tier boundary, not an absolute ceiling.
- If the fork's maintenance surface is later judged unacceptable, the tier-3 Oxilite+rusqlite fallback
  is the known unblocker, with the 7.88 MiB aggregate caveat.
