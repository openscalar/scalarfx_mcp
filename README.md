# scalarfx_mcp

MCP server exposing the **scalarfx** MetaTrader 5 core-node API over
[streamable HTTP](https://modelcontextprotocol.io). Every tool is a thin
wrapper over a [`scalarfx_sdk`] method, so an MCP client (Claude, Codex, OpenCode, an agent
runtime, the MCP inspector) gets the full trading surface — market data,
orders, positions, and broker-account management — with one API key bound
server-side.

```
MCP client → streamable HTTP → scalarfx_mcpd → REST/WS → scalarfxd → MT5 brokers
```

## Tools (28)

| Group | Tools |
|---|---|
| Infrastructure | `health`, `version` |
| Reads | `account`, `list_symbols`, `symbol_spec`, `quote`, `recent_ticks`, `book`, `candles`, `chart`, `list_deals`, `list_history_orders`, `list_positions`, `list_orders`, `list_broker_accounts` |
| Checks & calcs | `check_order`, `calc_profit`, `calc_margin` |
| Trading (destructive) | `open_market`, `place_pending`, `modify_position`, `modify_order`, `cancel_order`, `close_position`, `close_all` |
| Broker management (destructive) | `add_broker`, `edit_broker`, `delete_broker` |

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
  registered (and accounts managed after deleting the last one).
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

## Configuration

Everything comes from the environment:

| Variable | Default | Purpose |
|---|---|---|
| `SCALARFX_API_KEY` | *(required)* | API key of the user to expose |
| `SCALARFX_URL` | `http://127.0.0.1:1337` | scalarfxd base URL |
| `SCALARFX_BROKER_SLOT` | *(unset)* | default slot when a tool call omits `slot` |
| `SCALARFX_MCP_BIND_ADDR` | `127.0.0.1:13380` | bind address |
| `RUST_LOG` | `info,scalarfx_mcp=debug` | log filter |

## Running

```sh
SCALARFX_API_KEY="scalarfx_..." cargo run --release
# scalarfx MCP listening on http://127.0.0.1:13380/mcp
```

Endpoints: `POST /mcp` (streamable HTTP), `GET /health`.

### Client setup

Any MCP client that speaks streamable HTTP; e.g. a generic config:

```json
{
  "mcpServers": {
    "scalarfx": {
      "url": "http://127.0.0.1:13380/mcp"
    }
  }
}
```

The API key never reaches the client — it is bound once in the server's
environment. Sessions are stateful (`Mcp-Session-Id`); the server keeps one
shared SDK client and clones it per session.

## Security notes

- The API key is held server-side; clients authenticate to MCP, not to
  scalarfx.
- `add_broker` / `edit_broker` validate credentials against the **live**
  broker before anything is stored — a dead login is rejected (HTTP 422) and
  never lands in the database.
- Stored broker passwords are never returned in any tool response
  (`BrokerAccountDto` carries only slot / account / server).
- `close_all` is an emergency sweep: best-effort, multi-pass, and reported
  per-ticket (`closed` receipts + `failed` list).

## Development

```sh
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test          # 6 tests: JSON-Schema shapes, param → SDK request conversion, slot pinning
```

Requires Rust 1.88+ (edition 2024). Built on `rmcp` (streamable HTTP server
transport + session manager) over `axum`, using `scalarfx_sdk` as the HTTP
client.

## License

[MIT](LICENSE)
