# Authoring a pack

A **pack** is a manifest of **pinned references** plus byte-verbatim Turtle payloads, loaded
offline. It is not a directory of Turtle the service browses: every payload is named, hashed and
sized in `manifest.json`, and the loader refuses anything that does not match. The pack digest is
the SHA-256 of the manifest bytes; it names the snapshot every ingested graph was loaded under.
Sources: `GLOSSARY.md` *Pack*, *Pinned reference*, *Pack digest*; spec §2.2; ADR-0002.

Read [the graph model](../reference/graph-model.md#pack-binding) for how the digest is recorded
and [the vocabulary reference](../reference/vocabulary.md) for what may be pinned. This guide is
the manifest and loader contract.

## Layout

```text
my-pack/
  manifest.json
  ontology.ttl
  facts.ttl
```

`manifest.json` is the only required file. Every other file is an entry payload and must be
reachable from the manifest's `path`. Paths are relative to the pack directory. There is **no
pack-build verb**: you write the manifest by hand, or with whatever script you prefer, then run
`graph-rag install <store-dir> <pack-dir>`.

## Manifest fields

### Top level

| Field | Required | Meaning |
|---|---|---|
| `pack` | yes | Pack id. `install` fails if it is missing or not a string. |
| `packVersion` | yes | Publisher version string. `install` fails if missing. |
| `created` | no | Informational timestamp; the loader accepts and ignores it. |
| `entries` | yes | Array of payload pins. `install` fails if the array is missing. |
| `refusals` | no | Array of `{iri, reason}` refused import targets. |

The install report and `server/discover` publish `pack.id`, `pack.version` and
`pack.digest`; the digest is computed from the manifest bytes, not stored in the manifest (that
would be self-referential). Source: `install.rs` (`read_manifest`), `discover.rs`.

### Entry fields

Each entry is one pinned payload.

| Field | Required | Meaning and what the loader does with it |
|---|---|---|
| `iri` | yes | Absolute IRI naming the document. It is the import target a payload's `owl:imports` is matched against. Entry IRIs must be unique; a duplicate is a `Manifest` refusal. The IRI is never dereferenced. |
| `path` | yes | Relative path to the payload. Absolute paths and `..` are a `UnsafePath` refusal; the canonical path must stay under the pack directory (a symlink out is refused). |
| `sha256` | yes | Lowercase hex SHA-256 of the payload bytes, with no `sha256:` prefix. A mismatch is a `Verify` refusal that names the file, the entry IRI and both digests. |
| `size` | yes | Payload byte length. A mismatch is a `Verify` refusal. Checked before the payload is parsed. |
| `mediaType` | yes | Must be exactly `text/turtle`. Anything else is an `UnsupportedMediaType` refusal and the bytes are never parsed. SHACL shapes are Turtle too. |
| `origin` | optional | Curation record: where the bytes came from and when, as a free string. Type-checked, and reported verified. |
| `license` | optional | `{id, url?}`. `id` must be a string and `url` an absolute IRI; either malformed is a `Manifest` refusal. An id outside the known-open set (CC0, CC-BY…, Apache-2.0, MIT) loads, and the report names it as accepted-unverified. |
| `publisherVersion` | optional | Publisher version string. Type-checked; not compared with `packVersion` or used by the loader. |
| `role` | optional | `ontology`, `facts`, `shapes` or `schema`. `shapes` is semantic: the loader validates every other entry against it before the single commit (#44). Any other string loads and is reported accepted-unverified. |

The loader requires the first five and type-checks the last four. A missing metadata field is
accepted and reported under `manifest.accepted_unverified` with `field is absent`; so is an
unknown licence id or an undocumented role. The install report's `manifest.verified` and
`manifest.accepted_unverified` lists say which fields were checked (#83). Source: `pack.rs`
(`parse_manifest`, `manifest_metadata`).

### Refusals

`refusals` lists import IRIs the service must **not** load, each with a reason. The loader
consults the list only when a parsed `owl:imports` target is not one of the entries: the edge is
recorded, the target is skipped, and the load continues. Any other unpinned target is a
`RemoteReference` refusal naming the IRI.

An entry in `refusals` that no payload imports, or that names a pinned entry, refuses the install
(#49). A refusal is not a licence to fetch: nothing dereferences the IRI, at load or at query
time.

### Licensing

Pack payloads must be open artefacts whose licence permits **verbatim redistribution**. Open
licences such as CC0, CC BY and CC BY-SA are the intended case; CC0 anchors (for example a
pinned identifier list) are fine. Proprietary, ISO/CIS or otherwise redistribution-restricted
material is out of scope for a pack. Record the licence per entry; a reviewer must be able to
reproduce the bytes and the terms. The loader checks the licence shape and recognises the
common open ids, but it cannot verify that a named licence covers the bytes: an unknown id is
reported as accepted-unverified. Compliance remains the author's and installer's responsibility.
Source: spec §2.2; research #28/#29.

## The loader pipeline and its refusals

`load_pack` runs in this order. Nothing is committed until the final single commit, so every
refusal before it leaves the store untouched.

| Step | What happens | Refusal if it fails |
|---|---|---|
| 1 | Read `manifest.json`; SHA-256 its bytes as the pack digest. | `Manifest` (missing/unreadable manifest) |
| 2 | Parse the manifest: `entries` array, required string/numeric fields, unique entry IRIs. | `Manifest` (malformed, missing field, duplicate IRI) |
| 3 | Resolve the pack root and check every `path`: relative, no `..`, canonical target stays under the root. | `UnsafePath` |
| 4 | Check every `mediaType` is `text/turtle`. | `UnsupportedMediaType` |
| 5 | Read and verify **every** payload's size and SHA-256 before parsing any of them. | `Verify` (missing payload, size mismatch, digest mismatch) |
| 6 | Parse only the verified bytes as Turtle; collect every `owl:imports` edge. | `Verify` (parse failure, naming the file and entry IRI) |
| 7 | For each import: map to an entry IRI; else accept if listed in `refusals`; else fail naming the IRI. A non-IRI object or a `file:` IRI also fails. | `RemoteReference` |
| 8 | Topologically order entries, dependencies first; detect cycles. | `ImportCycle` (names the cycle) |
| 9 | If the store already binds a pack digest: same digest is an idempotent no-op; a different digest is refused. | `Verify` (rebind conflict) |
| 10 | One commit: all parsed quads, the graph digest binding, and the graph-level citation quads. | `Store` |
| 11 | Post-store check that mapped imports and imported content are present. | `Verify` (post-store check) |

Step 11 runs after the commit and the store contract has no rollback; a failed post-store check
can leave the commit in place. This is a recorded shortcut in the loader, not a claim that a
failed load is always atomic. Source: `pack.rs`; spec §2.2.

The loader never observes `SERVICE`; that is a query-time refusal (#46). It also has no network
path: a remote-looking IRI is refused or mapped, never fetched.

## Building a manifest by hand

1. Write the payload, then measure the exact bytes:

   ```sh
   sha256sum ontology.ttl
   wc -c < ontology.ttl
   ```

2. Put the hex digest and byte count into the entry. Do not add a `sha256:` prefix to the entry
   field; the prefix appears only in the pack digest the service reports.

3. Write `manifest.json` with the top-level `pack`, `packVersion` and `entries`. Then install:

   ```sh
   graph-rag install /tmp/my-store /path/to/my-pack
   ```

   The service reads `manifest.json` and reports the SHA-256 of those exact manifest bytes as
   `pack.digest`. Changing any manifest byte changes the digest even when the payloads are
   unchanged; that is a different snapshot and, for the same entry IRIs, an install refusal
   requiring migration.

4. The install prints one JSON report on stdout: pack identity, counts, validation state and
   refusals. Then start the server on the store and sanity-check it:

   ```text
   server/discover  -> _meta["graph-rag/manifest"].pack.digest equals the install report digest
   describe <one class or predicate IRI> -> status "ok" and a citation carrying that digest
   query "SELECT ..."                    -> status "ok"; terms are declared for strict mode
   ```

   The install report, the discover manifest and every citation must name the same digest; they
   are derived from the same store binding, so a disagreement means the store or sidecar is not
   the one you installed.

A complete, checked example with exact digests and expected output is
[the minimal pack](../examples/minimal-pack/README.md).

## Pack responsibilities a manifest cannot express yet

- Bulk pack data has no per-statement actor or validity. Its citation is graph-level: the pack
  entity is the assertor, validity is open, and trust defaults to `curated` (ADR-0004). A
  per-claim actor or interval requires a Transform-written assertion.
- A pack cannot be edited in place. A correction is a new digest; replacing a pack for the same
  entry IRIs is refused by install until migration, and `rollback` restores the previous snapshot.
- The loader validates SHACL only for entries marked `role: shapes`, and only the subset in
  [validation.md](validation.md). Unsupported constructs refuse the install; nothing is validated
  for a pack with no shapes entry.
