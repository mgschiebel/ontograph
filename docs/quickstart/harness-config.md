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

`tools/call` returns the §3.3 envelope directly as the JSON-RPC `result` object: `status`,
`facts`, `citations`, `path`, `ontology_terms` and `completeness`. It does not wrap the envelope
in MCP `content` blocks or `structuredContent`.

Whether a specific third-party harness accepts that carrier is **untested**. The recorded smoke
in [transcript.txt](transcript.txt) is the scripted client's run, not a harness run.
