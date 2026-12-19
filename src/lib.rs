//! # scalarfx_mcp
//!
//! An MCP server exposing the scalarfx MetaTrader 5 core-node API over
//! streamable HTTP. Every tool is a thin wrapper over a [`scalarfx_sdk`]
//! method; tool parameters add an optional `slot` pin so one MCP connection
//! can act across a user's broker accounts.
//!
//! ## Authentication
//!
//! Each request carries `Authorization: Bearer <scalarfx api key>`; that key
//! identifies the user for the call (per-key SDK clients are cached in
//! memory, never logged or returned).
//!
//! The server is configured from the environment (see `src/main.rs`):
//! `SCALARFX_URL`, `SCALARFX_API_KEY` (optional — a fallback identity for
//! requests without the header; unset/empty means the header is required),
//! optional `SCALARFX_BROKER_SLOT` (default slot when a tool omits `slot`),
//! `SCALARFX_MCP_BIND_ADDR`, and the live Agent Skills registry settings
//! (`SCALARFX_SKILLS_REPO` / `SCALARFX_SKILLS_REF` / `SCALARFX_SKILLS_TTL_SECS`).

pub mod params;
pub mod skills;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use rmcp::handler::server::wrapper::Json;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, tool, tool_handler, tool_router};
use scalarfx_sdk::{
    AccountDto, AddBrokerRequest, BookDto, BrokerAccountDto, CalcMarginDto, CalcProfitDto,
    CandleDto, CloseAllPositionsDto, DealDto, EditBrokerRequest, MyBrokerAccountsDto,
    OrderCheckResponse, OrderDto, PositionDto, QuoteDto, SdkError, SymbolDto, TradeReceiptDto,
    VersionDto,
};
use skills::{SkillContent, SkillMeta, SkillRegistry};

use params::Slot;
use params::{
    AccountParams, AddBrokerParams, BookParams, CalcMarginParams, CalcProfitParams,
    CancelOrderParams, CandlesParams, ChartParams, CloseAllParams, ClosePositionParams,
    DealsParams, DeleteBrokerParams, EditBrokerParams, EmptyParams, GetSkillParams,
    HistoryOrdersParams, ModifyOrderParams, ModifyPositionParams, OpenMarketParams,
    OrderCheckParams, PendingParams, PositionsParams, QuoteParams, RecentTicksParams,
    SymbolSpecParams, SymbolsParams, pinned,
};

/// Wrap an SDK failure as a tool-level MCP error. The message carries the
/// HTTP status and the server's own error text, which is what an AI caller
/// needs to react (401 → bad key, 422 → broker refusal, 404 → missing slot).
fn tool_err(e: SdkError) -> ErrorData {
    ErrorData::internal_error(e.to_string(), None)
}

/// Wrap a skills-registry failure (GitHub fetch, validation) as a tool error.
fn skills_err(e: anyhow::Error) -> ErrorData {
    ErrorData::internal_error(e.to_string(), None)
}

/// Extract a scalarfx API key from request headers.
///
/// `Authorization: Bearer <key>` (scheme case-insensitive) → `Some(key)`;
/// no header → `None` (the caller falls back to the server's env-bound key);
/// a malformed header → `Err(invalid_params)`. The key itself is never
/// logged.
pub fn bearer_api_key(headers: &http::HeaderMap) -> Result<Option<String>, ErrorData> {
    let Some(raw) = headers.get(http::header::AUTHORIZATION) else {
        return Ok(None);
    };
    let raw = raw
        .to_str()
        .map_err(|_| ErrorData::invalid_params("Authorization header is not valid UTF-8", None))?;
    let (scheme, token) = raw.split_once(' ').ok_or_else(|| {
        ErrorData::invalid_params("Authorization header must be `Bearer <api key>`", None)
    })?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return Err(ErrorData::invalid_params(
            "Authorization scheme must be `Bearer`",
            None,
        ));
    }
    let token = token.trim();
    if token.is_empty() {
        return Err(ErrorData::invalid_params(
            "Authorization header carries an empty API key",
            None,
        ));
    }
    Ok(Some(token.to_string()))
}

/// The MCP server: resolves a [`scalarfx_sdk`] client per call from the
/// request's `Authorization: Bearer <key>` (cached per key); the env-bound
/// fallback is used only when a request carries no header and a fallback key
/// is configured. Optionally re-pins the per-call broker slot.
#[derive(Clone)]
pub struct ScalarFxMcp {
    base_url: String,
    default_slot: Option<i32>,
    /// Client built from `SCALARFX_API_KEY`, when one is configured; used for
    /// requests without an `Authorization` header.
    fallback: Option<scalarfx_sdk::Client>,
    /// Per-key clients, keyed by bearer token. Held in memory for the server
    /// lifetime; never logged or returned by any tool.
    keyed: Arc<Mutex<HashMap<String, scalarfx_sdk::Client>>>,
    /// Live Agent Skills registry (`list_skills` / `get_skill`). Shared
    /// across sessions; no API key involved.
    skills: Arc<SkillRegistry>,
}

impl ScalarFxMcp {
    pub fn new(
        fallback: Option<scalarfx_sdk::Client>,
        base_url: String,
        default_slot: Option<i32>,
        skills: Arc<SkillRegistry>,
    ) -> Self {
        Self {
            base_url,
            default_slot,
            fallback,
            keyed: Arc::new(Mutex::new(HashMap::new())),
            skills,
        }
    }

    /// The env-bound fallback client, or a clear error when no key is
    /// configured and the request carried no `Authorization` header.
    fn fallback_or_err(&self) -> Result<scalarfx_sdk::Client, ErrorData> {
        self.fallback.clone().ok_or_else(|| {
            ErrorData::invalid_params(
                "no API key configured on this server — send \
                 `Authorization: Bearer <scalarfx api key>`",
                None,
            )
        })
    }

    /// The SDK client for one tool call. A `Bearer` key on the request builds
    /// (and caches) a client for that key; without a header the configured
    /// fallback is used (error when none). Non-HTTP transports (no injected
    /// request parts) also use the fallback.
    fn client_for(
        &self,
        ctx: &RequestContext<RoleServer>,
    ) -> Result<scalarfx_sdk::Client, ErrorData> {
        let Some(parts) = ctx.extensions.get::<http::request::Parts>() else {
            return self.fallback_or_err();
        };
        let Some(key) = bearer_api_key(&parts.headers)? else {
            return self.fallback_or_err();
        };
        let mut keyed = self.keyed.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(client) = keyed.get(&key) {
            return Ok(client.clone());
        }
        let mut client = scalarfx_sdk::Client::new(&self.base_url, &key).map_err(|e| {
            ErrorData::invalid_params(
                format!("Authorization header carries an unusable scalarfx API key: {e}"),
                None,
            )
        })?;
        if let Some(slot) = self.default_slot {
            client = client.with_slot(slot);
        }
        keyed.insert(key, client.clone());
        Ok(client)
    }
}

#[tool_router]
impl ScalarFxMcp {
    // -- infrastructure --------------------------------------------------------

    #[tool(
        description = "Liveness of the scalarfx core node: {\"status\":\"ok\"} when reachable. No broker or slot involved.",
        annotations(title = "Health", read_only_hint = true)
    )]
    async fn health(
        &self,
        Parameters(_p): Parameters<EmptyParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<serde_json::Value>, ErrorData> {
        Ok(Json(
            self.client_for(&ctx)?.health().await.map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "Version of the scalarfx core node (build info). No broker or slot involved.",
        annotations(title = "Version", read_only_hint = true)
    )]
    async fn version(
        &self,
        Parameters(_p): Parameters<EmptyParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<VersionDto>, ErrorData> {
        Ok(Json(
            self.client_for(&ctx)?.version().await.map_err(tool_err)?,
        ))
    }

    // -- reads ---------------------------------------------------------------

    #[tool(
        description = "Account state of the resolved broker: balance, equity, margin, leverage, currency and trade permissions.",
        annotations(title = "Account", read_only_hint = true)
    )]
    async fn account(
        &self,
        Parameters(p): Parameters<AccountParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<AccountDto>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .account()
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "Every tradable symbol on the resolved broker (name, description, volume step, trade execution).",
        annotations(title = "List symbols", read_only_hint = true)
    )]
    async fn list_symbols(
        &self,
        Parameters(p): Parameters<SymbolsParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<Vec<SymbolDto>>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .symbols()
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "The specification of one symbol by exact name.",
        annotations(title = "Symbol specification", read_only_hint = true)
    )]
    async fn symbol_spec(
        &self,
        Parameters(p): Parameters<SymbolSpecParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<Vec<SymbolDto>>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .symbol_spec(&p.name)
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "Latest tick snapshot (bid/ask/last) of one symbol.",
        annotations(title = "Quote", read_only_hint = true)
    )]
    async fn quote(
        &self,
        Parameters(p): Parameters<QuoteParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<QuoteDto>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .quote(&p.symbol)
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "Current market-depth (DOM) snapshot of one symbol: best bids and asks. Empty on brokers that do not provide depth.",
        annotations(title = "Market depth", read_only_hint = true)
    )]
    async fn book(
        &self,
        Parameters(p): Parameters<BookParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<BookDto>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .book(&p.symbol)
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "The most recent ticks of one symbol (polling; for push streams use a WebSocket client).",
        annotations(title = "Recent ticks", read_only_hint = true)
    )]
    async fn recent_ticks(
        &self,
        Parameters(p): Parameters<RecentTicksParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<Vec<QuoteDto>>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .ticks(
                    &p.symbol,
                    p.count.unwrap_or(scalarfx_sdk::DEFAULT_TICK_COUNT),
                )
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "OHLCV candle bars for one symbol and timeframe (M1..D1), optionally a UTC epoch-second window.",
        annotations(title = "Candles", read_only_hint = true)
    )]
    async fn candles(
        &self,
        Parameters(p): Parameters<CandlesParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<Vec<CandleDto>>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .candles(
                    &p.symbol,
                    p.tf.as_deref().unwrap_or("M1"),
                    p.count.unwrap_or(100),
                    p.from,
                    p.to,
                    p.from_pos.unwrap_or(0),
                )
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "Chart bars: `current`, a UTC day (YYYY-MM-DD) or an inclusive span (YYYY-MM-DD..YYYY-MM-DD).",
        annotations(title = "Chart", read_only_hint = true)
    )]
    async fn chart(
        &self,
        Parameters(p): Parameters<ChartParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<Vec<CandleDto>>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .chart(&p.symbol, &p.tf, &p.range, p.count.unwrap_or(500))
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "Executed deals in a UTC epoch-second window (from inclusive, to exclusive).",
        annotations(title = "Deals", read_only_hint = true)
    )]
    async fn list_deals(
        &self,
        Parameters(p): Parameters<DealsParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<Vec<DealDto>>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .deals(p.from, p.to)
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "Pending orders in a UTC epoch-second window (from inclusive, to exclusive).",
        annotations(title = "Order history", read_only_hint = true)
    )]
    async fn list_history_orders(
        &self,
        Parameters(p): Parameters<HistoryOrdersParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<Vec<OrderDto>>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .history_orders(p.from, p.to)
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "Open positions on the resolved broker, optionally filtered by symbol, group mask or ticket.",
        annotations(title = "Positions", read_only_hint = true)
    )]
    async fn list_positions(
        &self,
        Parameters(p): Parameters<PositionsParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<Vec<PositionDto>>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .positions(&p.to_filter())
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "Pending orders on the resolved broker, optionally filtered by symbol, group mask or ticket.",
        annotations(title = "Pending orders", read_only_hint = true)
    )]
    async fn list_orders(
        &self,
        Parameters(p): Parameters<PositionsParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<Vec<OrderDto>>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .orders(&p.to_filter())
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "Pre-trade validation of a hypothetical order against the broker (does not execute anything).",
        annotations(title = "Check order", read_only_hint = true)
    )]
    async fn check_order(
        &self,
        Parameters(p): Parameters<OrderCheckParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<OrderCheckResponse>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .order_check(&p.to_request())
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "Expected profit of a hypothetical order (price_open → price_close).",
        annotations(title = "Calculate profit", read_only_hint = true)
    )]
    async fn calc_profit(
        &self,
        Parameters(p): Parameters<CalcProfitParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<CalcProfitDto>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .calc_profit(&p.to_request())
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "Required margin of a hypothetical order.",
        annotations(title = "Calculate margin", read_only_hint = true)
    )]
    async fn calc_margin(
        &self,
        Parameters(p): Parameters<CalcMarginParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<CalcMarginDto>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .calc_margin(&p.to_request())
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "Broker accounts registered for this user: quota, slots in use and their servers.",
        annotations(title = "List broker accounts", read_only_hint = true)
    )]
    async fn list_broker_accounts(
        &self,
        Parameters(_p): Parameters<EmptyParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<MyBrokerAccountsDto>, ErrorData> {
        Ok(Json(
            self.client_for(&ctx)?
                .my_broker_accounts()
                .await
                .map_err(tool_err)?,
        ))
    }

    // -- trading (destructive) ------------------------------------------------

    #[tool(
        description = "Open a position at market execution. Destructive: moves real (or demo) money. Returns the trade receipt with ticket, deal and execution price.",
        annotations(title = "Open market order", destructive_hint = true)
    )]
    async fn open_market(
        &self,
        Parameters(p): Parameters<OpenMarketParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<TradeReceiptDto>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .open_market(&p.to_request())
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "Place a pending order (buy/sell limit or stop, with optional stop-limit). Destructive.",
        annotations(title = "Place pending order", destructive_hint = true)
    )]
    async fn place_pending(
        &self,
        Parameters(p): Parameters<PendingParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<TradeReceiptDto>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .place_pending(&p.to_request())
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "Change the stop-loss / take-profit of an open position. Destructive.",
        annotations(title = "Modify position", destructive_hint = true)
    )]
    async fn modify_position(
        &self,
        Parameters(p): Parameters<ModifyPositionParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<TradeReceiptDto>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .modify_position(p.ticket, &p.to_request())
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "Change the price, stops or expiration of a pending order. Destructive.",
        annotations(title = "Modify order", destructive_hint = true)
    )]
    async fn modify_order(
        &self,
        Parameters(p): Parameters<ModifyOrderParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<TradeReceiptDto>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .modify_order(p.ticket, &p.to_request())
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "Cancel a pending order by ticket. Destructive.",
        annotations(title = "Cancel order", destructive_hint = true)
    )]
    async fn cancel_order(
        &self,
        Parameters(p): Parameters<CancelOrderParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<TradeReceiptDto>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .cancel_order(p.ticket)
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "Close one position (wholly, or partially with `volume`). Destructive.",
        annotations(title = "Close position", destructive_hint = true)
    )]
    async fn close_position(
        &self,
        Parameters(p): Parameters<ClosePositionParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<TradeReceiptDto>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .close_position(p.ticket, &p.to_request())
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "EMERGENCY: close every open position on the resolved broker, best effort. Returns one receipt per closed position and per-ticket failures. Destructive.",
        annotations(title = "Close ALL positions", destructive_hint = true)
    )]
    async fn close_all(
        &self,
        Parameters(p): Parameters<CloseAllParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<CloseAllPositionsDto>, ErrorData> {
        Ok(Json(
            pinned(&self.client_for(&ctx)?, p.slot())
                .close_all()
                .await
                .map_err(tool_err)?,
        ))
    }

    // -- broker account management (user registry) ---------------------------

    #[tool(
        description = "Register a broker account on the next free slot (subject to the user's quota). Credentials are validated against the live broker before they are stored; invalid logins are rejected with the broker's error. Destructive: changes which brokers this user can trade.",
        annotations(title = "Add broker account", destructive_hint = true)
    )]
    async fn add_broker(
        &self,
        Parameters(p): Parameters<AddBrokerParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<BrokerAccountDto>, ErrorData> {
        Ok(Json(
            self.client_for(&ctx)?
                .add_broker(&AddBrokerRequest {
                    server: p.server,
                    account: p.account,
                    password: p.password,
                })
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "Change a broker account's credentials (server / account / password; omitted fields stay unchanged). The merged result is validated against the live broker before it is stored. Destructive: replaces the credentials of one slot.",
        annotations(title = "Edit broker account", destructive_hint = true)
    )]
    async fn edit_broker(
        &self,
        Parameters(p): Parameters<EditBrokerParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<BrokerAccountDto>, ErrorData> {
        Ok(Json(
            self.client_for(&ctx)?
                .edit_broker(
                    p.slot,
                    &EditBrokerRequest {
                        server: p.server,
                        account: p.account,
                        password: p.password,
                    },
                )
                .await
                .map_err(tool_err)?,
        ))
    }

    #[tool(
        description = "Remove a broker account from the user's registry, freeing its slot. Destructive: any positions on that broker become unreachable through this API key.",
        annotations(title = "Delete broker account", destructive_hint = true)
    )]
    async fn delete_broker(
        &self,
        Parameters(p): Parameters<DeleteBrokerParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Json<serde_json::Value>, ErrorData> {
        self.client_for(&ctx)?
            .delete_broker(p.slot)
            .await
            .map_err(tool_err)?;
        Ok(Json(serde_json::json!({ "deleted": true, "slot": p.slot })))
    }

    // -- agent skills ---------------------------------------------------------

    #[tool(
        description = "List the scalarfx Agent Skills (name + description), fetched live from the skills repo (openscalar/scalarfx_skills) with a TTL cache. No API key needed.",
        annotations(title = "List skills", read_only_hint = true)
    )]
    async fn list_skills(&self) -> Result<Json<Vec<SkillMeta>>, ErrorData> {
        self.skills.list().await.map(Json).map_err(skills_err)
    }

    #[tool(
        description = "Fetch one Agent Skill document: the named skill's SKILL.md, or a file inside its directory (e.g. references/indicators.md). No API key needed.",
        annotations(title = "Get skill", read_only_hint = true)
    )]
    async fn get_skill(
        &self,
        Parameters(p): Parameters<GetSkillParams>,
    ) -> Result<Json<SkillContent>, ErrorData> {
        self.skills
            .get(&p.name, p.path.as_deref())
            .await
            .map(Json)
            .map_err(skills_err)
    }
}

#[tool_handler(
    name = "scalarfx",
    version = "0.2.0",
    instructions = "scalarfx MT5 core-node API. Every tool takes an optional `slot` to pin a broker account; omit it for the server default (lowest slot). Trading tools are destructive — `close_all` is an emergency sweep that closes everything on the resolved broker. Broker refusals arrive as tool errors carrying the broker retcode. The `add_broker` / `edit_broker` / `delete_broker` tools manage the user's broker registry itself (their `slot` is the registry slot, not a trade pin) and validate credentials against the live broker. The `list_skills` / `get_skill` tools serve the scalarfx Agent Skills (workflows and safety rules for using this API) and need no API key."
)]
impl ServerHandler for ScalarFxMcp {}
