# MCP harness configuration

The service is a stdio MCP server. Point a harness at the binary and the store directory:

```json
{
  "mcpServers": {
    "ontograph": {
      "command": "ontograph",
      "args": ["/tmp/ontograph-quickstart"]
    }
  }
}
```

- `command` must resolve on the harness's `PATH`. From a checkout without an installed binary,
  use the absolute path to `target/debug/ontograph`.
- `args[0]` is the **store directory** produced by `ontograph install`, which contains
  `store.redb` and `pack.json`. It is not the pack directory.
- This block is local-only: stdin/stdout, no URL, no port, no auth, no network listener. The
  binary's only other listener is `--http` bound to a loopback address, which is a separate
  option and not part of this block.
- There is no session. The first call is `server/discover`; the service speaks MCP revision
  `2026-07-28`. If `discover` returns nothing usable to a client, it may fall back to
  `initialize`; that is answered with `2025-11-25` or `2025-06-18` — never the native revision,
  which such a client silently rejects. On the normal path no handshake is sent (OpenCode 2.6.6
  goes straight to `tools/list`).
- `tools/list` answers the six served tools with their `inputSchema`, so a harness that builds its
  tool catalog from it needs no shim, before or after an `initialize`.

## Result carrier

`tools/call` results carry MCP's standard carrier alongside the §3.3 envelope, not instead of
it: `status`, `facts`, `citations`, `path`, `ontology_terms` and `completeness` stay at the top
level of the JSON-RPC `result` object, `content` is one `{"type": "text", "text": "<the envelope
JSON>"}` block, and `structuredContent` is the same envelope object. A plain client can read the
top level; a harness that expects the standard carrier can read `content`/`structuredContent`.
Refusals are still results (`status: "refused"`, no `isError`); a genuine fault stays a JSON-RPC
error frame, and `server/discover` is a plain result with no carrier.

Every `tools/call` result also carries `resultType: "complete"`, which revision `2026-07-28`
requires. The recorded smoke in [transcript.txt](transcript.txt) is the scripted client's run;
OpenCode 2.5.1 is the third-party harness known to connect over stdio.
