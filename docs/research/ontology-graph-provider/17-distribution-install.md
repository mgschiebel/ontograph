# How MCP servers are distributed, installed and authenticated in practice

Research for ticket 17 (`Distribution and installation model`), compiled 12 December 2026.

**Scope.** This file answers only the packaging, distribution and install questions. Protocol mechanics — transports, `server/discover`, tools/resources/prompts, OAuth resource-server obligations, result limits — are established in [04-mcp-agent-consumption.md](04-mcp-agent-consumption.md) and are cited there rather than re-derived. The protocol revision assumed is **`2026-07-28`**; where the shipped client or server behaviour targets an earlier revision, that is stated. Living documentation is cited with an access date of **2026-12-12**; GitHub issues and registry pages carry their publication dates. Registry facts were checked against the live API and the current docs on 2026-12-12.

---

## 1. There are two products hiding under "an MCP server"

Every distribution decision starts with a fork the protocol makes explicit:

- **A remote server** is a hosted HTTPS endpoint. The vendor runs it, the client connects to a URL, and the vendor controls upgrades. Directory listings, mobile/web surfaces and shared instances all live here.
- **A local server** is a subprocess the client launches over stdio. The operator installs something and the client runs it; the install artefact is a package, a container, a bundle or a binary ([stdio, rev 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio.md)).

The official MCP Registry does **not** host either one. It is a **metaregistry**: it stores metadata pointing at npm, PyPI, NuGet, Cargo, OCI registries or a public URL, and explicitly "hosts metadata about packages, but not the package code or binaries" ([Ecosystem Vision](https://github.com/modelcontextprotocol/registry/blob/main/docs/design/ecosystem-vision.md)). A registry entry is therefore a discovery record, not an installer; something else must resolve it into a running server.

That distinction explains most of what follows. "Distribution" for a remote server is a DNS name, a TLS certificate and a published URL. "Distribution" for a local server is a software supply chain.

---

## 2. What is actually in use

Most of the channels below are supported by the official registry as of the `2025-12-11` `server.json` schema ([Package Types](https://modelcontextprotocol.io/registry/package-types)); Homebrew is not a registry package type and is included because it is in use. Support is not the same as recommendation; the verdict column is my synthesis of the evidence in this section, not a registry ranking.

| Channel | What the operator gets | Where it is used | Verdict |
|---|---|---|---|
| **Remote Streamable HTTP** | A URL; OAuth or a token; nothing installed | GitHub, Linear, Supabase, Notion | **Primary for anything shared or directory-listed** |
| **npm / `npx`** | `npx -y pkg`, fetched into the npm cache on first run | Most local servers and most official Claude plugins | **Default, but the least reliable** |
| **PyPI / `uvx`** | `uvx pkg` or `pip install` | Neo4j MCP, sparql-llm, many Python servers | Same shape as npm, same class of failure |
| **OCI / Docker** | `docker run -i --rm …`; isolation, pinned tag/digest | GitHub local server, Docker MCP Catalog (300+ images) | **Best default for a local install that must be reproducible** |
| **Homebrew** | `brew install <formula>`; a compiled binary | ~35 formulae on 2026-12-12, incl. `github-mcp-server`, `neo4j-mcp`, `playwright-mcp`, `supabase-mcp-server`, `mcp-publisher` | Real but secondary; macOS/Linux only, not client-native |
| **Single binary / MCPB** | A `.mcpb` zip or a release binary, one-click install | Claude Desktop; Rust/Go servers avoiding a toolchain | **Good for desktop, outside the directory** |
| **Cargo** | `cargo install` (needs a Rust toolchain) | Rust servers | Niche; registry added it so Rust authors are not forced into MCPB |
| **HTTP+SSE** | Legacy endpoint | Holdouts only | **Legacy; deprecated and a removal candidate** |

### 2.1 Remote Streamable HTTP is now the recommended shape

Anthropic states it directly: "A remote server runs on infrastructure you host and is reachable over the internet. Claude connects to it from every Claude app, and a remote server is the recommended kind for a directory listing" ([Build an MCP server for Claude](https://claude.com/docs/connectors/building), accessed 2026-12-12). The registry's remote-server guide says remote servers "should use the Streamable HTTP transport", and that an `"sse"` remote should be published "only to support existing clients" ([Publishing Remote Servers](https://modelcontextprotocol.io/registry/remote-servers)).

The pattern is one URL plus browser sign-in. Supabase documents `https://mcp.supabase.com/mcp` with OAuth and "You don't need a personal access token (PAT)" for the normal path ([Supabase MCP](https://supabase.com/docs/guides/getting-started/mcp), accessed 2026-12-12). Linear documents `https://mcp.linear.app/mcp` with OAuth 2.1 and dynamic client registration ([Linear MCP](https://linear.app/docs/mcp), accessed 2026-12-12). GitHub documents both OAuth and PAT against `https://api.githubcopilot.com/mcp/` ([GitHub MCP Server README](https://github.com/github/github-mcp-server), accessed 2026-12-12).

### 2.2 npm/`npx` is the default local channel, and the weakest link

The official quickstart still teaches it, Claude Code's docs still show it, and the official plugin catalogue is full of it. But `npx` is a runtime-resolution mechanism, not an install: when the package is absent it is "installed to a folder in the npm cache, which is added to the PATH environment variable in the executed process", and the confirmation prompt is suppressed with `--yes` ([npm npx docs, v11](https://docs.npmjs.com/cli/v11/commands/npx), accessed 2026-12-12). Three consequences follow, all observed in the wild:

1. The client must find `npx` and then `node` on a `PATH` it may not share with the user's shell.
2. Every launch can resolve a different version, because an unpinned specifier is not a version.
3. State written next to the package lives in a cache directory that a reinstall, update or cache clear can delete.

Claude Code's own plugin catalogue illustrates the pinning spectrum in a single list: `npx -y @upstash/context7-mcp` (unpinned), `npx -y mongodb-mcp-server@1` (major pinned), `npx @playwright/mcp@latest` (explicitly floating) ([anthropics/claude-code#58510, opened 2026-05-12](https://github.com/anthropics/claude-code/issues/58510)).

### 2.3 PyPI/`uvx` is the same bet in Python

`sparql-llm` ships as `uvx sparql-llm` and as a pip package; its first start builds a LanceDB index over endpoint metadata, which "takes a few minutes", and the index location is controlled by `LANCEDB_PATH` ([sparql-llm README](https://github.com/sib-swiss/sparql-llm), accessed 2026-12-12). Neo4j's official server is `pip install neo4j-mcp-server`, configured by four `NEO4J_MCP_*` environment variables ([neo4j/mcp README](https://github.com/neo4j/mcp), accessed 2026-12-12). The ergonomics are good; the failure surface is identical to npm — a runtime must exist, a cache holds the code, and the operator must supply connection details.

### 2.4 OCI containers are the reliable local artefact

Docker's MCP Catalog describes itself as "300+ verified servers packaged as container images with versioning, provenance, and security updates"; local servers are "built and digitally signed by Docker", include build attestations, source provenance and signed SBOMs, and the gateway can verify signatures at runtime with `docker mcp gateway run --verify-signatures` ([Docker MCP Catalog](https://docs.docker.com/ai/mcp-catalog-and-toolkit/catalog/); [FAQ](https://docs.docker.com/ai/mcp-catalog-and-toolkit/faqs), accessed 2026-12-12). GitHub's local server is distributed the same way — `ghcr.io/github/github-mcp-server`, run with `docker run -i --rm`, with an OAuth callback port published to loopback ([GitHub MCP Server README](https://github.com/github/github-mcp-server)).

The registry's `oci` package type accepts Docker Hub, GHCR, Quay, Google Artifact Registry, Azure Container Registry and MCR, identifies the image as `registry/namespace/repository:tag` **or digest**, and verifies ownership through an `io.modelcontextprotocol.server.name` label ([Package Types](https://modelcontextprotocol.io/registry/package-types)). That is the most mature supply-chain story of any channel.

### 2.5 Homebrew is real, but it is a developer-tool channel

A live query of the Homebrew formula API on 2026-12-12 returned about 35 formulae whose names contain `mcp` after excluding unrelated packages (`libxdmcp`, `numcpp`), including server formulae and tooling (`mcp-inspector`, `mcp-proxy`, `mcp-publisher`). GitHub's server, Neo4j's, Playwright's and Supabase's are all installable that way ([formulae.brew.sh API](https://formulae.brew.sh/api/formula.json), queried 2026-12-12). It gives a checksummed binary and a clean upgrade command, but it only reaches macOS and Linux developers, and no MCP client resolves a Homebrew formula itself.

### 2.6 Bundles and single binaries are the desktop answer

`.mcpb` is "a zip archive containing a local MCP server and a `manifest.json`", installed by double-click in Claude Desktop, running over stdio with bundled dependencies and "no OAuth required" ([Build a desktop extension with MCPB](https://claude.com/docs/connectors/building/mcpb), accessed 2026-12-12). The format joined the MCP project in November 2025 as a way to give local servers one-click install "across any compatible client" ([MCP blog, 2025-11-20](https://blog.modelcontextprotocol.io/posts/2025-11-20-adopting-mcpb/)).

Two caveats bound it. Anthropic now says "Desktop extension listings in the directory are deprecated, and the directory no longer accepts local MCP servers packaged as desktop extensions (MCPB)" — local servers reach the directory only inside a plugin ([Publish to the directory](https://claude.com/docs/directory/publish), accessed 2026-12-12). And the registry does not validate the bundle's `fileSha256`; "MCP clients do validate the hash before installation" ([Package Types](https://modelcontextprotocol.io/registry/package-types)).

Cargo support was added for Rust servers specifically so authors can publish source (`cargo install`, toolchain required) or a prebuilt MCPB (no toolchain), and the docs say both paths are first-class ([Package Types](https://modelcontextprotocol.io/registry/package-types)). Note that even GitHub's Go server does not document a bare release binary as its local path: Docker first, `go build` second ([README](https://github.com/github/github-mcp-server)). "Single binary" is usually delivered through Homebrew, MCPB or a container, not as `curl | tar`.

A **VM or microVM image** is a different kind of artefact: it packages the *hosting* side, not the client install. It belongs to the remote option — the operator boots it and publishes a URL — and it is not something an MCP client can consume. No MCP directory or registry package type represents one; the nearest supported artefact is an OCI image.

### 2.7 What is legacy

- **HTTP+SSE.** Deprecated since `2025-03-26` and reclassified under the formal lifecycle policy in `2026-07-28`; the registry tells publishers to list an SSE remote only for existing clients. Linear still documents `/sse` as a fallback and calls it deprecated ([Linear MCP](https://linear.app/docs/mcp)).
- **DCR as the only client-registration path.** Deprecated in `2026-07-28` but still what shipping clients use; see section 5.
- **MCPB as a directory listing.** The format survives; directory distribution of it does not.

npm/npx is **not** legacy by any official statement. It remains the default. The accurate description is "ubiquitous and fragile", not "deprecated".

---

## 3. The registry, and the directories around it

### 3.1 It exists, it is live, and it is still a preview

The official registry at `https://registry.modelcontextprotocol.io` launched in preview on **2025-09-08** ([launch post](https://blog.modelcontextprotocol.io/posts/2025-09-08-mcp-registry-preview/)) and entered an **API freeze at v0.1 on 2025-10-24** while work continued toward v1 and general availability ([registry README](https://github.com/modelcontextprotocol/registry)). As of **2026-12-12** every page of its documentation still carries the preview banner: "Breaking changes or data resets may occur before general availability", and the aggregator guide adds that the registry "does not provide uptime or data durability guarantees" ([Registry FAQ](https://modelcontextprotocol.io/registry/faq); [Aggregators](https://modelcontextprotocol.io/registry/registry-aggregators)). The live API answers and returns real records with a `2025-12-11` schema, so it is operational; it is not contractual.

### 3.2 What publishing requires

`server.json` must carry a unique name, a description of at most **100 characters**, a version, and at least one of `packages` or `remotes` ([Quickstart](https://modelcontextprotocol.io/registry/quickstart)). The name is a reverse-DNS namespace tied to the authentication method: `io.github.<user>/*` for GitHub auth, `com.example/*` for domain auth ([Authentication](https://modelcontextprotocol.io/registry/authentication)).

Ownership is verified per package type, not by signature:

| Type | Verification |
|---|---|
| npm | `mcpName` in `package.json` must equal the registry name |
| PyPI | `mcp-name: <server>` in the package README (may be an HTML comment) |
| NuGet | same README marker |
| Cargo | same marker as **visible** text, because crates.io strips HTML comments |
| OCI | `io.modelcontextprotocol.server.name` image label |
| MCPB | URL must contain "mcp" plus a `fileSha256`; registry does not validate the hash |
| Remote-only | namespace ownership only; **the registry does not verify the remote URL** |

Sources: [Package Types](https://modelcontextprotocol.io/registry/package-types), [Publishing Remote Servers](https://modelcontextprotocol.io/registry/remote-servers). Publishing also runs an OSV.dev malware check on the exact package version and in a daily sweep ([registry README](https://github.com/modelcontextprotocol/registry); [Quickstart troubleshooting](https://modelcontextprotocol.io/registry/quickstart)).

The namespace auth has a live rough edge: `mcp-publisher login github` cannot publish to an organisation namespace because the GitHub App token cannot read org membership; the workaround is GitHub Actions OIDC or a PAT with `read:org` ([Authentication](https://modelcontextprotocol.io/registry/authentication); tracking issue [#1468, opened 2026-07-20, still open](https://github.com/modelcontextprotocol/registry/issues/1468)).

### 3.3 What it deliberately does not do

- **No private servers.** "The MCP Registry **does not** support private servers" — internal hostnames and private package registries are out; run a private registry implementing the same OpenAPI spec ([About](https://modelcontextprotocol.io/registry/about)).
- **No hosting of code or binaries.** Metadata only.
- **No direct host consumption.** "The MCP Registry is not intended to be directly consumed by host applications. Instead, host applications should consume other MCP registries, such as downstream marketplaces" ([About](https://modelcontextprotocol.io/registry/about)).
- **No security scanning of code.** It delegates scanning to the package registries and to aggregators, and focuses on namespace authentication and metadata ([About § Security Scanning](https://modelcontextprotocol.io/registry/about)).
- **No self-hosting support.** "The official MCP Registry codebase is **not** designed for self-hosting, and the registry maintainers cannot provide support for this use case" ([About](https://modelcontextprotocol.io/registry/about)).

### 3.4 The directories that actually reach users

The registry is upstream metadata. The things users click are downstream:

- **Anthropic's directory** (Claude apps and Claude Code), which reviews submissions. Remote servers are submitted as **MCP connectors**; local servers only as part of a plugin bundle. Connector listings are scanned automatically and default to "Community"; Verified requires a reviewer to test each tool ([Publish to the directory](https://claude.com/docs/directory/publish), accessed 2026-12-12).
- **Docker MCP Catalog** at `hub.docker.com/mcp`, 300+ containerised servers with Docker's own build, signing and SBOM process.
- **Third-party aggregators** (Smithery, PulseMCP and others) which ETL the official API, add ratings/scanning, and re-serve it; the registry explicitly expects this and provides `updated_since` incremental sync ([Aggregators](https://modelcontextprotocol.io/registry/registry-aggregators)).
- **Vendor-native listings** — Supabase and Linear both document installing from a client's connector directory.

For a third-party server, the practical sequence is: publish the artefact to npm/PyPI/OCI, publish metadata to the official registry under a verified namespace, then submit to the directories whose users you want. Each step is independent; none installs anything for the user.

---

## 4. Installation experience: what good servers ask, and where it breaks

### 4.1 What the best-regarded servers ask of an operator

| Server | Normal install | What the operator must supply | Effort |
|---|---|---|---|
| **GitHub** (remote) | Paste URL, or one-click VS Code button | OAuth sign-in, or a PAT in a header | ~1 minute |
| **GitHub** (local) | `docker run -i --rm -p 127.0.0.1:8085:8085 -e GITHUB_OAUTH_CALLBACK_PORT ghcr.io/github/github-mcp-server` | Docker running; browser for OAuth; fixed callback port | ~5 minutes |
| **Linear** | `claude mcp add --transport http linear-server https://mcp.linear.app/mcp`, then `/mcp` | Nothing but a browser | ~1 minute |
| **Supabase** | Paste `https://mcp.supabase.com/mcp` in the client; browser OAuth | Optional URL params: `project_ref`, `read_only`, `features` | ~1 minute |
| **Notion** | Add from the client's connector list | Nothing but a browser | ~1 minute |
| **Neo4j** (local) | `pip install neo4j-mcp-server` (or brew) | URI, username, password, database as env vars | ~5 minutes |
| **sparql-llm** (local) | `uvx sparql-llm` | A settings JSON listing endpoints; first start spends minutes building the index | ~10 minutes |
| **mcp-rdf-explorer** (local) | Edit `claude_desktop_config.json` to point at an absolute `python.exe` in a venv | A Turtle file or a SPARQL endpoint URL; venv setup | 10–30 minutes |

Sources: [GitHub README](https://github.com/github/github-mcp-server); [Linear MCP](https://linear.app/docs/mcp); [Supabase MCP](https://supabase.com/docs/guides/getting-started/mcp); [Notion MCP](https://developers.notion.com/docs/mcp); [neo4j/mcp](https://github.com/neo4j/mcp); [sparql-llm](https://github.com/sib-swiss/sparql-llm); [mcp-rdf-explorer](https://github.com/emekaokoye/mcp-rdf-explorer). All accessed 2026-12-12. Effort is my estimate for a competent operator, not a measured figure.

The pattern is stark. **Hosted services converge on one URL and a browser sign-in.** Local servers converge on one command, a handful of env vars, and a config block — and the graph/RDF comparables add ontology or endpoint metadata on top. Supabase's install page is long not because the operator does much, but because it enumerates a dozen clients; the operator's actual work is still "paste URL, sign in".

The install page itself is a distribution decision. A server that needs a matrix of per-client instructions is telling you its install is not standard.

### 4.2 Where installs reportedly fail

1. **`npx` cannot find Node when the client is a GUI.** Claude Desktop spawns with `shell: false`, so NVM/fnm/asdf/mise PATH changes never reach it. `spawn npx ENOENT` follows. The canonical thread is [modelcontextprotocol/servers#64, "MCP Servers Don't Work with NVM"](https://github.com/modelcontextprotocol/servers/issues/64) — opened **2024-11-26**, 91 comments, closed **2025-10-29** — with the standard fixes being an absolute `command` plus an `env.PATH`. Field reports continue into 2026 ([tomaspavlin/rohlik-mcp#6, 2025-10-11](https://github.com/tomaspavlin/rohlik-mcp/issues/6)).
2. **Windows treats `npx` as `npx.cmd`.** Bare `"command": "npx"` fails; the workaround is `cmd /c npx`. This affected "every official plugin" the reporter tested ([anthropics/claude-code#58510, opened 2026-05-12](https://github.com/anthropics/claude-code/issues/58510)). The issue was closed **2026-07-14** as *not planned* after going stale, not with a fix, and the current MCP docs do not mention the wrapper.
3. **A cache-resident install can lose the user's data.** The official memory server defaulted its graph file to a path inside the package directory; the maintainers record that "Under `npx` or an npm install the current default is inside `node_modules`, so a reinstall, an update or a cleared npx cache can delete the graph", and that "an `npx` cache entry for a new version is a different directory, so a new version cannot reliably find the previous version's file to migrate it" ([servers#5346, opened 2026-10-28, closed 2026-11-05](https://github.com/modelcontextprotocol/servers/issues/5346)).
4. **Remote auth fails at discovery, not at the tool.** Anthropic's troubleshooting is explicit: a common symptom is "your MCP server receives the initial request but your authorization server sees no traffic at all", because the `401` lacked a `resource_metadata` pointer and the well-known paths 404'd; the connection fails with "Couldn't reach the MCP server". Other named causes: `resource` not matching the URL exactly, more than one entry in `authorization_servers` (Claude uses only the first), a WAF in front of the IdP, and plain-HTTP token endpoints ([Authentication for connectors](https://claude.com/docs/connectors/building/authentication); [Claude Code MCP docs](https://code.claude.com/docs/en/mcp), accessed 2026-12-12).
5. **Remote auth state is client-local and opaque.** Linear's FAQ tells users to `rm -rf ~/.mcp-auth` and "update to a newer version of node" when a connection throws an internal server error, and documents separate `MCP_REMOTE_CONFIG_DIR` paths to hold two workspaces' auth ([Linear MCP](https://linear.app/docs/mcp)).
6. **Config files fail silently in small ways.** Claude Code warns about hidden whitespace in a pasted token, the same server name defined in two scopes with different endpoints, missing `${VAR}` references (loaded unexpanded), and an entry with a `url` but no `type` (read as stdio and skipped) ([Claude Code MCP docs § Configuration warnings](https://code.claude.com/docs/en/mcp)).
7. **Container pulls fail on registry auth.** GitHub's README warns that GHCR pull errors can mean an expired token and suggests `docker logout ghcr.io`.

Two structural observations. First, **most install failures are environment failures, not protocol failures** — PATH, shell, cache, config syntax, token placement. Second, no published install telemetry was found; every claim in this section comes from issue trackers and vendor troubleshooting pages, which over-represent failures.

### 4.3 What a good install looks like

The evidence supports a short checklist:

- **Remote:** one HTTPS URL, a `401` that points at protected-resource metadata, browser sign-in, and a token refresh that works. No config file if the client supports `claude mcp add`.
- **Local:** one command with a pinned version, all state under a documented user-owned path (not the package directory), and a container or bundled runtime so no system Node/Python is assumed.
- **Both:** a `README` section that is one page, not a per-client matrix; a way to verify without guessing (`claude mcp list`, `/mcp`, or a health tool).

A server that only documents `npx -y <pkg>` is one PATH problem away from a support ticket.

---

## 5. Authentication as shipped

### 5.1 What the spec requires of a conforming remote server

Established in [04 § 3](04-mcp-agent-consumption.md) and not repeated in full. The non-delegable checklist for `2026-07-28`:

- Serve RFC 9728 protected-resource metadata with at least one `authorization_servers` entry.
- Answer unauthenticated requests with `401` plus `WWW-Authenticate: Bearer resource_metadata="…", scope="…"`; answer insufficient scope with `403 insufficient_scope`.
- Validate bearer tokens itself, including audience binding per RFC 8707; **never** accept or pass through foreign tokens.
- Use HTTPS for all authorization-server endpoints and redirects (loopback excepted for native clients).
- Register clients by pre-registration or Client ID Metadata Documents, tolerating DCR (deprecated as of `2026-07-28` but retained for at least twelve months).

Sources: [Authorization](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/index.md), [Authorization Server Discovery](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/authorization-server-discovery.md), [Client Registration](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/client-registration.md), [Deprecated Features](https://modelcontextprotocol.io/specification/2026-07-28/deprecated.md).

Authorization is **optional** in MCP. A remote server that accepts anonymous calls is not non-conformant; it is choosing a different risk posture. A local stdio server "**SHOULD NOT**" use OAuth and should take credentials from the environment ([Authorization](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/index.md)).

### 5.2 What the largest client actually implements

Anthropic's connector documentation is the most detailed client-side statement found, and it is a revision behind the spec:

- Claude follows the **`2025-03-26`, `2025-06-18` and `2025-11-25`** authorization specifications, not `2026-07-28` ([Build an MCP server for Claude](https://claude.com/docs/connectors/building)).
- Supported auth types are `oauth_dcr`, `oauth_cimd`, `oauth_anthropic_creds` (Anthropic holds a client secret), `custom_connection` (customer enters its own client), `static_headers` (API key or bearer token), and `none` ([Authentication for connectors](https://claude.com/docs/connectors/building/authentication)).
- A machine-to-machine `client_credentials` grant "isn't supported". Headless callers use a static header or the enterprise-managed path instead.
- Claude requires the `401` to start sign-in and ignores `WWW-Authenticate` on a `200`; it uses only the **first** `authorization_servers` entry; its `resource` must equal the URL exactly as entered.
- CIMD is selected only when the AS advertises both `client_id_metadata_document_supported: true` and `"none"` in `token_endpoint_auth_methods_supported`; otherwise it falls back to DCR.
- `static_headers` is available on custom connectors on every plan including Free, and the docs warn: don't read the token from the query string, and don't use a shared static key to identify the user — every member's request carries the same key.

Claude Code independently supports `--header "Authorization: Bearer …"`, a `headersHelper` command for short-lived credentials, and pre-configured OAuth clients or `authServerMetadataUrl` for servers it cannot discover ([Claude Code MCP docs](https://code.claude.com/docs/en/mcp)).

### 5.3 What shipping servers do

| Server | Interactive auth | Headless / CI | Scoping |
|---|---|---|---|
| **GitHub** | OAuth via the host's GitHub App/OAuth App, or PAT | PAT in `Authorization`; GitHub App auth documented for non-interactive stdio | PAT scopes; toolsets; read-only flag |
| **Linear** | OAuth 2.1 + DCR; browser consent | `Authorization: Bearer <API key>`; API key with `Read` permission | `read` OAuth scope; `/mcp/readonly` endpoint; team selection at consent |
| **Supabase** | OAuth via DCR ("you don't need a PAT") | PAT in `Authorization` header | `project_ref`, `read_only`, `features` URL params; scoped OAuth grants |
| **Notion** | Hosted connector, browser sign-in | Not documented in the page reviewed | Account/workspace permissions (not detailed in the page reviewed) |
| **Neo4j** (local) | None; stdio | Store credentials in env (`NEO4J_MCP_USERNAME`/`PASSWORD`) | `NEO4J_MCP_READ_ONLY` |

Sources: [GitHub README](https://github.com/github/github-mcp-server); [Linear MCP](https://linear.app/docs/mcp); [Supabase MCP](https://supabase.com/docs/guides/getting-started/mcp); [Notion MCP](https://developers.notion.com/docs/mcp); [neo4j/mcp](https://github.com/neo4j/mcp). All accessed 2026-12-12.

The registry reinforces the same shape. A `remotes` entry can declare `headers` with `isSecret: true`, which is a first-class way to tell a host "ask the user for an `X-API-Key`" ([Publishing Remote Servers](https://modelcontextprotocol.io/registry/remote-servers)). Static tokens are not a workaround in the registry's model; they are a supported configuration.

### 5.4 What this means for a v1

The honest reading of the evidence:

- **Remote:** implement the resource-server side properly (PRM, `401`/`403`, audience validation, HTTPS), delegate the authorization server to an IdP, and support **DCR plus static bearer**. DCR because Claude and others still use it; static bearer because headless agents and CI have no browser and Claude does not support `client_credentials`. Add CIMD when the IdP can advertise it. A server that supports neither DCR nor a Claude-compatible CIMD configuration will not connect from today's Claude.
- **Local:** no MCP auth at all. Take datastore credentials from the environment or a config file; that is what the spec tells stdio servers to do and what every comparable does.
- **Both:** treat a static token as a *user* credential, not a tenant credential. Anthropic's docs are blunt that a shared key cannot identify the individual user.

The spec-conformant path and the shipping-client path are not the same path. Build the former; accept the latter.

---

## 6. Versioning, upgrade and artefacts

### 6.1 Two independent version axes

**Protocol revision** is negotiated per request. Every request carries its version in `_meta` (and `MCP-Protocol-Version` on HTTP); an unsupported version gets `UnsupportedProtocolVersionError` (`-32022`) listing what the server does support, and the client retries. There is no handshake. A server may be **dual-era** and serve modern (`2026-07-28`+) and legacy (`2025-11-25` and earlier) clients on the same endpoint ([Versioning and Compatibility, rev 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning.md)). This is the compatibility burden the protocol actually specifies.

**Server version** is application metadata. It appears in `serverInfo.version` from `server/discover`, in the registry entry, and in package tags. MCP does not define what a change in it means, does not define migrations, and gives clients no rollback primitive.

### 6.2 Registry versioning rules are strict and useful

- A version string is **required** and must be **unique per publication**; once published, the version string and other metadata **cannot be changed** ([Versioning Published MCP Servers](https://modelcontextprotocol.io/registry/versioning)).
- Semver is **recommended**, not required. Version **ranges are prohibited** (`^1.2.3`, `1.x`, `>=…`).
- Align the server version with the package version for local servers; align it with the API version for remote servers (the example URL is `…/mcp/v2.1`).
- Metadata-only republication uses a prerelease version (`1.2.3-1`) — with the documented trap that semver sorts prereleases *before* the release, so it will not become "latest".
- Aggregators are told to compare semver when possible, otherwise by publish time.
- Deletion is a **status**, not an erasure: `deleted` hides the entry but preserves the historical record ([FAQ](https://modelcontextprotocol.io/registry/faq)).

Immutable versions plus a retained history is the rollback mechanism: pin the old exact version and it is still there.

### 6.3 Client pinning is inconsistent, so floating is the default

`npx -y <pkg>` installs into a cache and resolves a version at launch; `@1` pins a major; `@latest` deliberately floats ([npm npx docs](https://docs.npmjs.com/cli/v11/commands/npx)). The official plugin catalogue contains all three forms ([claude-code#58510](https://github.com/anthropics/claude-code/issues/58510)). The registry stores exact versions, but only a host that reads the registry can use them.

Practical consequence: unless the install command names a version, **the user upgrades on every restart**. That is convenient for a stateless remote server and dangerous for a local server holding an index or a graph.

### 6.4 Upgrade hazards that actually bit

- **Cache directory change = data disappearance.** The memory-server issue above is the clean example: the new version cannot find the old version's file, and a cache clear deletes it ([servers#5346](https://github.com/modelcontextprotocol/servers/issues/5346)).
- **Docker volume shadowing.** The same issue records that the documented Docker setup mounts a named volume over `/app/dist`, which "also shadows the image's code with the volume's copy after first use" — an upgrade can silently run old code.
- **Module-path breaks.** GitHub's server records that `v2.0.0` "predates this module-path correction and cannot be used as a Go module", so a new release had to be tagged ([GitHub README](https://github.com/github/github-mcp-server)).
- **Tool renames.** GitHub keeps old tool names as aliases for backwards compatibility; without that, a rename is a breaking change for every stored prompt and permission rule.
- **Protocol drift.** A server built only for `2026-07-28` will refuse a legacy client; a client built only for legacy will fail against a modern-only server ([Versioning matrix](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning.md)).

### 6.5 The best migration pattern found: build, validate, swap

`sparql-llm` treats its search index as a versioned artefact built by a separate command. A rebuild writes to `data/lancedb-tmp`, is accepted only if it has "at least 80% of the documents of the current index", then replaces `data/lancedb`; otherwise the old index is kept and the command fails. The running API picks up the new index without a restart ([sparql-llm README](https://github.com/sib-swiss/sparql-llm)).

That is the only concrete, shipped answer found to "what happens to the installed corpus when the service version changes". Nothing in MCP provides it; the server must.

For an ontology-backed graph service this maps to: version the ontology document and the graph schema together, keep both outside the install directory, and make migration an explicit server command that validates before replacing — never a side effect of a package upgrade. None of the graph comparables reviewed documents such a migration. Neo4j's server assumes the database already exists and only adds read-only/timeout controls; `mcp-rdf-explorer` reads a Turtle file supplied at launch. That is an absence in the field, not a pattern to copy.

### 6.6 Signing and reproducible artefacts: available, not required

There is no MCP-level signature requirement, and the registry is not a signing authority. What exists per channel:

- **npm:** provenance attestations signed by Sigstore, logged in a public transparency ledger, linking package to source and build; publishing with provenance requires a supported cloud CI (GitHub Actions or GitLab) and `npm publish --provenance`. Verifiable with `npm audit signatures` ([npm provenance docs](https://docs.npmjs.com/generating-provenance-statements), last edited 2026-05-04).
- **PyPI:** PEP 740 digital attestations, including SLSA Provenance and PyPI Publish attestations, signed by Trusted Publishers (GitHub Actions, GitLab, Google Cloud); ActiveState is supported but does not currently produce attestations ([PyPI attestations](https://docs.pypi.org/attestations/), accessed 2026-12-12).
- **OCI:** Docker-built catalog images are signed and carry SBOMs and build provenance; `docker mcp gateway run --verify-signatures` checks at runtime ([Docker FAQ](https://docs.docker.com/ai/mcp-catalog-and-toolkit/faqs)).
- **MCPB:** `fileSha256` in the registry metadata; clients validate before install.
- **Homebrew:** formula checksums; integrity, not publisher identity.

The registry's own trust anchor is **namespace ownership plus package-ownership markers plus an OSV malware check**, not artefact signatures. That is worth stating plainly: a registry listing proves who published the metadata, not that the binary is what the source says.

---

## 7. Deliberate non-goals, and why

### 7.1 "Hosted SaaS" is a business choice, not a protocol feature

Nothing in MCP or the registry hosts a server for you. Anthropic defines a remote server as "infrastructure you host"; Docker's gateway docs open with "MCP servers are just programs that need to run somewhere". The registry hosts metadata only, does not support private servers, and is not designed for self-hosting.

But hosted SaaS clearly exists and works: Linear, Supabase, Notion and GitHub all run their own MCP endpoints as part of their product. So the accurate statement is not "hosted SaaS is a non-goal for MCP"; it is:

- The **protocol and registry** take no position and provide no hosting.
- A **vendor** may host, at the cost of running an internet-facing OAuth resource server, an IdP integration, per-user authorization, abuse handling and 24/7 uptime.
- A **third-party server project** that does not want that cost ships a local artefact and lets the operator host it.

Both are legitimate. The decision ticket has to pick one, because they produce different artefacts.

### 7.2 Multi-tenancy is not a protocol primitive

MCP's authorization model binds a token to **one resource server** (RFC 8707 audience). There is no tenant identifier in the core protocol, no tenant claim in the metadata, and no notion of a shared server partitioning data by customer. The spec's own answer to per-caller variation is **scope-filtered results and tool lists** — `tools/list` may vary by authorization, and `cacheScope: "private"` keeps those responses out of shared caches ([Tools](https://modelcontextprotocol.io/specification/2026-07-28/server/tools.md); [Caching](https://modelcontextprotocol.io/specification/2026-07-28/server/utilities/caching.md)).

What the ecosystem does instead:

- **Linear** scopes a connection to a subset of teams at consent time, and says multi-workspace requires separate auth contexts. That is authorization scoping, not tenancy.
- **Supabase** scopes a connection by `project_ref` URL parameter or a scoped OAuth grant, and states the non-goal bluntly: "**Don't give it to your customers**: The MCP server operates under the context of your developer permissions" ([Supabase MCP § Recommendations](https://supabase.com/docs/guides/getting-started/mcp)).
- **Anthropic** tells vendors to "Scope what each user can reach with your service's own per-user permissions rather than with a per-tenant OAuth app" ([Authentication](https://claude.com/docs/connectors/building/authentication)).
- **The registry** anticipates per-customer URLs as a *deployment* pattern: remote entries support `{tenant_id}` URL templates and per-customer URL patterns, but "Multiple server names can reference the same remote URL" and a URL grants no ownership ([Publishing Remote Servers](https://modelcontextprotocol.io/registry/remote-servers); [Publish to the directory](https://claude.com/docs/directory/publish)).
- **Enterprise-Managed Authorization** (Stable) is the sanctioned answer for centralised IdP control across many servers, not for one server hosting many tenants ([MCP blog, 2026-06-18](https://blog.modelcontextprotocol.io/posts/enterprise-managed-auth/)).

So multi-tenant hosting is *expressible* — one endpoint, per-user tokens, application-level row filtering, per-tenant URLs — but it is entirely application code. The protocol contributes audience binding and scope challenges, nothing more. That is why projects that do not want to build and operate tenant isolation declare it out of scope.

### 7.3 The reasons stated

Across the docs and issues reviewed, the recurring justifications are:

1. **No tenant primitive means isolation is custom code**, and a bug is a cross-customer data leak.
2. **Auth is per resource server**, so a tenant either gets its own audience/URL or shares one and relies on claims — both are your design, not the spec's.
3. **Operational surface**: OAuth discovery, IdP compatibility, WAF/egress allowlists, token refresh, uptime. Linear's FAQ alone lists reconnect, `~/.mcp-auth` corruption, WSL and Node-version problems.
4. **Support boundaries**: the registry will not host private servers or support self-hosting; Supabase tells developers not to expose its MCP server to their own customers.

---

## 8. Where the evidence is thin or contradictory

1. **The registry is preview, not GA.** More than a year of preview with no durability guarantee is a fact a distribution decision must absorb. Do not make the registry the only discovery path.
2. **Client auth lags the spec by a revision.** Claude documents `2025-03-26`–`2025-11-25` auth while the spec is `2026-07-28`; DCR is deprecated in the spec but remains Claude's fallback when an AS does not advertise CIMD. A server implementing only the newest registration path will fail for real users; one implementing only DCR is non-conformant. This mirrors 04's finding and remains unresolved.
3. **No published install-success data was found.** Every failure claim is from issue trackers or vendor troubleshooting pages. Popular servers accumulate unrelated issues; quiet servers have empty trackers. There is no measurement of install success by channel.
4. **The MCPB story is contradictory.** The November 2025 announcement promised one-click local install "across any compatible client"; by December 2026 Anthropic has deprecated MCPB *directory listings* and accepts local servers only inside plugins. The format lives; the distribution promise shrank.
5. **Windows `npx` was reported and closed stale, not fixed.** The issue affecting official plugins was closed `NOT_PLANNED` after inactivity; the current docs are silent on `cmd /c`. Treat Windows local install as unproven for any npx-based server.
6. **"Signed" means different things per channel.** npm/PyPI attestations are provenance, Docker signatures are publisher identity plus SBOM, MCPB is a bare hash, Homebrew is a checksum. None is an MCP requirement, and the registry does not verify any of these signatures or hashes itself.
7. **Homebrew coverage is a snapshot.** The ~35-formula count is one API query on one day; formula names are not a curated MCP catalogue.
8. **Hosted multi-tenancy exists in products but is undocumented as a pattern.** Linear's team scoping and Supabase's project scoping are the closest public descriptions, and neither is a general tenant model.

---

## 9. Decision inputs

Facts a distribution decision has to fit, not a recommendation:

1. **Two products, two artefacts.** A remote endpoint (URL + OAuth + ops) and a local install (container/bundle/binary) are different deliverables. Supporting both is a scope decision, not a packaging detail.
2. **Remote first for third-party reach.** Anthropic's directory and the registry's `remotes` treat a hosted Streamable HTTP endpoint as the listing shape; Docker's catalog carries both local containers and remote services. Local-only servers reach Anthropic users only inside a plugin.
3. **If local, ship a container or a bundle, not just `npx`.** npx is the default and the most fragile: PATH, Windows, cache and data-loss failures are all documented. OCI gives isolation, digests, signatures and SBOM; MCPB gives one-click desktop install; a binary via Homebrew is a developer convenience.
4. **Install must fit one page.** The best-regarded remote servers ask for a URL and a browser sign-in. The best local ones ask for one command plus env vars. A per-client instruction matrix is evidence of a non-standard install.
5. **Remote auth: OAuth resource server, IdP-delegated, DCR tolerated, static bearer supported.** PRM and `401`/`403` are non-delegable. CIMD is the future; DCR is what clients use today; `client_credentials` is not supported by Claude. A static token is the honest headless answer, but it identifies a user, not a tenant.
6. **Local auth: none in MCP.** Credentials for the datastore come from env or config; the spec says stdio should not do OAuth.
7. **Version explicitly.** Semver, immutable published versions, no ranges, package version aligned with server version, protocol revision negotiated separately. Old versions remain available, which is the rollback story.
8. **Own the data migration.** MCP has no migration concept. Keep state outside the install directory, and follow the build-validate-swap pattern for indexes rather than mutating in place.
9. **Sign what you ship, but do not expect the registry to check it.** Provenance/attestations are available on npm and PyPI, Docker signs and SBOMs its catalog, MCPB carries a hash. Namespace and package-ownership checks are the registry's only trust claims.
10. **State the non-goals.** Hosted SaaS and multi-tenancy are not protocol features; each is custom operational and application code. If they are out of scope, say so where operators will read it, as Supabase and the registry do.

---

## Sources

All URLs accessed 2026-12-12 unless a date is given.

**Official registry and directories**
[Registry](https://registry.modelcontextprotocol.io/) ·
[modelcontextprotocol/registry README](https://github.com/modelcontextprotocol/registry) ·
[About](https://modelcontextprotocol.io/registry/about) ·
[FAQ](https://modelcontextprotocol.io/registry/faq) ·
[Quickstart](https://modelcontextprotocol.io/registry/quickstart) ·
[Package Types](https://modelcontextprotocol.io/registry/package-types) ·
[Publishing Remote Servers](https://modelcontextprotocol.io/registry/remote-servers) ·
[Versioning Published MCP Servers](https://modelcontextprotocol.io/registry/versioning) ·
[Authentication](https://modelcontextprotocol.io/registry/authentication) ·
[Aggregators](https://modelcontextprotocol.io/registry/registry-aggregators) ·
[Ecosystem Vision](https://github.com/modelcontextprotocol/registry/blob/main/docs/design/ecosystem-vision.md) ·
[Launch post, 2025-09-08](https://blog.modelcontextprotocol.io/posts/2025-09-08-mcp-registry-preview/) ·
[#1468, opened 2026-07-20](https://github.com/modelcontextprotocol/registry/issues/1468)

**Client and directory documentation**
[Build an MCP server for Claude](https://claude.com/docs/connectors/building) ·
[Authentication for connectors](https://claude.com/docs/connectors/building/authentication) ·
[Build a desktop extension with MCPB](https://claude.com/docs/connectors/building/mcpb) ·
[Publish to the directory](https://claude.com/docs/directory/publish) ·
[Claude Code MCP docs](https://code.claude.com/docs/en/mcp) ·
[Claude Code errors](https://code.claude.com/docs/en/errors) ·
[MCPB adoption post, 2025-11-20](https://blog.modelcontextprotocol.io/posts/2025-11-20-adopting-mcpb/) ·
[Enterprise-Managed Authorization post, 2026-06-18](https://blog.modelcontextprotocol.io/posts/enterprise-managed-auth/)

**Protocol (distribution-relevant only)**
[Versioning and Compatibility, rev 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning.md) ·
[stdio, rev 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio.md) ·
[Authorization, rev 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/index.md) ·
[Tools, rev 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/server/tools.md) ·
[Caching, rev 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/server/utilities/caching.md)

**Package tooling and supply chain**
[npm npx docs (v11)](https://docs.npmjs.com/cli/v11/commands/npx) ·
[npm provenance statements (edited 2026-05-04)](https://docs.npmjs.com/generating-provenance-statements) ·
[PyPI attestations](https://docs.pypi.org/attestations/) ·
[Homebrew formula API (queried 2026-12-12)](https://formulae.brew.sh/api/formula.json) ·
[Docker MCP Catalog](https://docs.docker.com/ai/mcp-catalog-and-toolkit/catalog/) ·
[Docker MCP Catalog FAQ](https://docs.docker.com/ai/mcp-catalog-and-toolkit/faqs) ·
[Docker MCP Gateway](https://docs.docker.com/ai/mcp-gateway)

**Credible servers (READMEs and docs)**
[github/github-mcp-server](https://github.com/github/github-mcp-server) ·
[neo4j/mcp](https://github.com/neo4j/mcp) ·
[supabase/mcp](https://github.com/supabase/mcp) ·
[Supabase MCP guide](https://supabase.com/docs/guides/getting-started/mcp) ·
[Linear MCP](https://linear.app/docs/mcp) ·
[Notion MCP](https://developers.notion.com/docs/mcp) ·
[sib-swiss/sparql-llm](https://github.com/sib-swiss/sparql-llm) ·
[emekaokoye/mcp-rdf-explorer](https://github.com/emekaokoye/mcp-rdf-explorer)

**Install-failure evidence**
[modelcontextprotocol/servers#64, opened 2024-11-26, closed 2025-10-29](https://github.com/modelcontextprotocol/servers/issues/64) ·
[anthropics/claude-code#58510, opened 2026-05-12, closed 2026-07-14](https://github.com/anthropics/claude-code/issues/58510) ·
[modelcontextprotocol/servers#5346, opened 2026-10-28, closed 2026-11-05](https://github.com/modelcontextprotocol/servers/issues/5346) ·
[tomaspavlin/rohlik-mcp#6, 2025-10-11](https://github.com/tomaspavlin/rohlik-mcp/issues/6)
