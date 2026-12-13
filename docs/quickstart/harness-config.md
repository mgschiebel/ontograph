# MCP harness configuration

The service is a stdio MCP server. Point a harness at the binary and the store directory:

```json
{
  "mcpServers": {
    "graph-rag": {
      "command": "graph-rag",
      "args": ["/tmp/graph-rag-quickstart"]
    }
  }
}
```

- `command` must resolve on the harness's `PATH`. From a checkout without an installed binary,
  use the absolute path to `target/debug/graph-rag`.
- `args[0]` is the **store directory** produced by `graph-rag install`, which contains
  `store.redb` and `pack.json`. It is not the pack directory.
- This block is local-only: stdin/stdout, no URL, no port, no auth, no network listener. The
  binary's only other listener is `--http` bound to a loopback address, which is a separate
  option and not part of this block.
- There is no `initialize` handshake and no session. The first call must be `server/discover`;
  the service speaks MCP revision `2026-07-28` and rejects `initialize` as an unknown method.

## Result carrier

`tools/call` results carry MCP's standard carrier alongside the §3.3 envelope, not instead of
it: `status`, `facts`, `citations`, `path`, `ontology_terms` and `completeness` stay at the top
level of the JSON-RPC `result` object, `content` is one `{"type": "text", "text": "<the envelope
JSON>"}` block, and `structuredContent` is the same envelope object. A plain client can read the
top level; a harness that expects the standard carrier can read `content`/`structuredContent`.
Refusals are still results (`status: "refused"`, no `isError`); a genuine fault stays a JSON-RPC
error frame, and `server/discover` is a plain result with no carrier.

Whether a specific third-party harness accepts that carrier is **untested**. The recorded smoke
in [transcript.txt](transcript.txt) is the scripted client's run, not a harness run.
