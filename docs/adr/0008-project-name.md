# Project name: Ontograph

Owner decision, 2026-12-19. `graph-rag` was the internal working name; the public name for the
0.1.0 release is **Ontograph**.

## Decision

1. **The product, binary, crate and image are `ontograph`.** `crates/ontograph`, package
   `ontograph`, binary `ontograph`, image `ontograph:<tag>`, rootfs path `/ontograph`.
2. **Every machine-visible name moves with it.** Environment variables are `ONTOGRAPH_*`
   (`ONTOGRAPH_RUNTIME_DIR`, `ONTOGRAPH_IDLE_SECONDS`, `ONTOGRAPH_PACK_CHILD_DIR`, the three
   ranking weights); the wire keys are `_meta["ontograph/manifest"]` and `_meta["ontograph/as_of"]`.
   There is no released version under the old names, so no aliases are kept.
3. **Data identities do not move.** The example pack stays `graph-rag-minimal-pack`, the #37
   fixture pack stays `graph-rag-t37`, and the fixture namespace stays
   `https://graph-rag.example/…`. A pack id is publisher-owned data: renaming it changes the
   manifest digest and therefore every recorded citation for no product gain. The `.example`
   namespace is illustrative, not a product URL.
4. **History is not rewritten.** `docs/research/…` and `docs/operator/transcript.txt` record what
   was true when they were written; the operator transcript carries a one-line note that its
   `graph-rag` spellings are the pre-rename names.

## Consequences

- The v0.1.0 tag moved onto the rename commit; nothing had been published, so no consumer breaks.
- The GitHub repository was renamed `mgschiebel/graph-rag` to `mgschiebel/ontograph` on 2026-12-19;
  GitHub redirects the old URLs, and research-doc links to old issue URLs still resolve.
- The name describes the category (an ontology graph service); the product's character comes from
  how agents use it, not from the name.
