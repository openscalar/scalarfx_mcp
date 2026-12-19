# scalarfx_mcp

MCP server exposing the **scalarfx** MetaTrader 5 core-node API over
[streamable HTTP](https://modelcontextprotocol.io). Every trading tool is a
thin wrapper over a [`scalarfx_sdk`] method, so an MCP client (Claude, Codex, OpenCode, an agent
runtime, the MCP inspector) gets the full trading surface — market data,
orders, positions, and broker-account management. Identity is per call: a
request carries `Authorization: Bearer <scalarfx api key>`; without it the
server uses its env-bound key, if one is configured (unset → the header is
required). Two additional tools serve the scalarfx **Agent Skills** (workflow
documentation) fetched live from the skills repo — no API key needed.

```
MCP client → streamable HTTP → scalarfx_mcpd → REST/WS → scalarfxd → MT5 brokers
                            ↘ skills registry → GitHub (openscalar/scalarfx_skills)
```

## Tools (30)

| Group | Tools |
|---|---|
| Infrastructure | `health`, `version` |
| Reads | `account`, `list_symbols`, `symbol_spec`, `quote`, `recent_ticks`, `book`, `candles`, `chart`, `list_deals`, `list_history_orders`, `list_positions`, `list_orders`, `list_broker_accounts` |
| Checks & calcs | `check_order`, `calc_profit`, `calc_margin` |
| Trading (destructive) | `open_market`, `place_pending`, `modify_position`, `modify_order`, `cancel_order`, `close_position`, `close_all` |
| Broker management (destructive) | `add_broker`, `edit_broker`, `delete_broker` |
| Agent skills | `list_skills`, `get_skill` |

`list_skills` returns the skill index (name + description) from the skills
repo; `get_skill` fetches one skill's `SKILL.md` or a file inside its
directory (e.g. `references/indicators.md`). The index is cached (TTL, default
15 min) and a fetch failure serves the stale cache. These two tools need no
API key and no broker account — skills are public documentation.

Trading and management tools carry the `destructiveHint` annotation; read tools
carry `readOnlyHint`. Broker refusals arrive as tool errors carrying the HTTP
status and the broker retcode (e.g. `scalarfx HTTP 422: broker retcode 10017`).

### Broker slots

Every trading/read tool takes an optional `slot` pinning one of the user's
broker accounts; omit it for the server default (lowest slot). The management
tools (`add_broker` / `edit_broker` / `delete_broker`) use `slot` as the
*registry* slot, not a trade pin.

### First run (no broker account yet)

A freshly issued API key has no broker account yet. The server splits tools
into two groups in that state:

- **Work without any broker account:** `health`, `version`,
  `list_broker_accounts`, `add_broker`, `edit_broker`, `delete_broker` —
  these authenticate by API key alone, so the first account can be
  registered (and accounts managed after deleting the last one). `list_skills`
  and `get_skill` need no API key at all.
- **Fail until one account exists:** everything else. Without a `slot`
  pin the call returns `invalid API key` (the key is valid but resolves to
  no broker); with a pin it returns `no broker account at slot N`.

First-run flow for an MCP client:

1. `list_broker_accounts` → quota and slots in use (empty at first).
2. `add_broker` with `server` / `account` / `password` → credentials are
   validated against the **live** broker before storage; the slot is assigned
   within quota. A wrong login comes back as a tool error (HTTP 422 with the
   broker's message) and nothing is stored.
3. From there, `account`, market data, and the trading tools work on the
   default slot (lowest in use) or on an explicit `slot` pin.

## Authentication

Each MCP request may carry `Authorization: Bearer <scalarfx api key>`:

- **With the header** — that key identifies the user for the call. Per-key
  SDK clients are cached in memory for the server lifetime; keys are never
  logged and never returned by any tool.
- **Without the header** — the server falls back to the key bound from
  `SCALARFX_API_KEY` in its environment, if one is configured. Leave that
  variable unset to run as a pure provider: every client must then send its
  own key, and header-less calls are rejected with a clear error.

A malformed header (`Basic ...`, empty token, non-UTF-8 value) is rejected as
an invalid-params error — it never silently falls back to the env key.

## Configuration

Everything comes from the environment:

| Variable | Default | Purpose |
|---|---|---|
| `SCALARFX_API_KEY` | *(optional)* | fallback API key for header-less requests; unset = clients must send `Authorization` |
| `SCALARFX_URL` | `http://127.0.0.1:1337` | scalarfxd base URL |
| `SCALARFX_BROKER_SLOT` | *(unset)* | default slot when a tool call omits `slot` |
| `SCALARFX_MCP_BIND_ADDR` | `127.0.0.1:13380` | bind address |
| `SCALARFX_MCP_ALLOWED_HOSTS` | *(unset)* | extra request `Host` headers accepted (comma-separated) — required when reverse-proxied under a public domain (rmcp's DNS-rebinding guard allows localhost by default) |
| `SCALARFX_SKILLS_REPO` | `openscalar/scalarfx_skills` | GitHub `owner/repo` for the live Agent Skills registry |
| `SCALARFX_SKILLS_REF` | *(repo default branch)* | git ref skills are served from; unset auto-detects the default branch |
| `SCALARFX_SKILLS_TTL_SECS` | `900` | skill-index cache TTL in seconds |
| `RUST_LOG` | `info,scalarfx_mcp=debug` | log filter |

## Running

```sh
cargo run --release
# scalarfx MCP listening on http://127.0.0.1:13380/mcp
#
# Pure provider by default: every client must send its own
# `Authorization: Bearer <api key>`. Set SCALARFX_API_KEY for a
# single-user fallback identity instead.
```

Endpoints: `POST /mcp` (streamable HTTP), `GET /health`.

### Client setup

Any MCP client that speaks streamable HTTP. E.g. an OpenCode-style remote
config:

```json
{
  "mcp": {
    "scalarfx": {
      "type": "remote",
      "url": "https://mcp.scalarfx.xyz/mcp",
      "enabled": true,
      "headers": {
        "Authorization": "Bearer scalarfx_..."
      }
    }
  }
}
```

- `url` — the MCP endpoint (`http(s)://host:port/mcp`). Use **https** for
  anything beyond localhost — the API key travels in the `Authorization`
  header.
- `headers.Authorization` — the user's scalarfx API key; it overrides the
  server's env-bound key for every call. Omit the header to use the server's
  fallback key (single-user self-hosted setups).

Sessions are stateful (`Mcp-Session-Id`); a client configured with `headers`
sends them on every request of the session automatically.

## Security notes

- Identity is per call: the `Authorization: Bearer` key (when present)
  decides whose broker accounts are reachable; the env key is only the
  fallback for header-less requests. Serve over **https** beyond localhost.
- Per-key clients are cached in memory for the server lifetime; keys are
  never logged and never appear in any tool response.
- `add_broker` / `edit_broker` validate credentials against the **live**
  broker before anything is stored — a dead login is rejected (HTTP 422) and
  never lands in the database.
- Stored broker passwords are never returned in any tool response
  (`BrokerAccountDto` carries only slot / account / server).
- `close_all` is an emergency sweep: best-effort, multi-pass, and reported
  per-ticket (`closed` receipts + `failed` list).
- Skill content is fetched from the configured GitHub repo; skill names and
  paths are validated (slug names, no traversal) and only files under
  `skills/<name>/` can be served. `list_skills` / `get_skill` never touch user
  data or require a key.

## Development

```sh
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test          # 13 tests: JSON-Schema shapes, param → SDK request conversion, slot pinning, bearer parsing, skills frontmatter + path validation
```

Requires Rust 1.88+ (edition 2024). Built on `rmcp` (streamable HTTP server
transport + session manager) over `axum`, using `scalarfx_sdk` as the HTTP
client.

## License

[MIT](LICENSE)
