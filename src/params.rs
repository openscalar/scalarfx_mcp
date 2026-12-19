//! Tool parameter structs: the SDK request shape plus an optional broker
//! slot pin and JSON-Schema descriptions for AI callers.
//!
//! Every tool parameter carries `slot` — the broker account to act on. Omit
//! it to use the server's default slot (the lowest one, or the one pinned
//! via `SCALARFX_BROKER_SLOT` at startup).

use scalarfx_sdk::{
    BookFilter, CalcMarginRequest, CalcProfitRequest, Client, ClosePositionRequest,
    MarketOrderRequest, ModifyOrderRequest, ModifyPositionRequest, OrderCheckRequest,
    PendingOrderRequest,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Anything that can pin a broker slot for a single call.
pub trait Slot {
    fn slot(&self) -> Option<i32>;
}

/// Resolve the client for one call: a per-call slot wins over the client's
/// default pin.
pub fn pinned(client: &Client, slot: Option<i32>) -> Client {
    match slot {
        Some(s) => client.clone().with_slot(s),
        None => client.clone(),
    }
}

/// User-level tools (no broker involved): no slot.
#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
pub struct EmptyParams {}

/// Fetch one Agent Skill document via the live skills registry.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct GetSkillParams {
    #[schemars(description = "Skill name from `list_skills`, e.g. `scalarfx-setup`")]
    pub name: String,
    #[serde(default)]
    #[schemars(
        description = "Optional file inside the skill directory, e.g. `references/indicators.md`; omitted = the skill's SKILL.md"
    )]
    pub path: Option<String>,
}

// ---------------------------------------------------------------------------
// Read tools
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
pub struct AccountParams {
    #[serde(default)]
    #[schemars(description = "Broker slot; omitted = server default (lowest slot)")]
    pub slot: Option<i32>,
}
impl Slot for AccountParams {
    fn slot(&self) -> Option<i32> {
        self.slot
    }
}

#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
pub struct SymbolsParams {
    #[serde(default)]
    #[schemars(description = "Broker slot; omitted = server default (lowest slot)")]
    pub slot: Option<i32>,
}
impl Slot for SymbolsParams {
    fn slot(&self) -> Option<i32> {
        self.slot
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct SymbolSpecParams {
    #[schemars(description = "Exact symbol name, e.g. BTCUSDm")]
    pub name: String,
    #[serde(default)]
    #[schemars(description = "Broker slot; omitted = server default (lowest slot)")]
    pub slot: Option<i32>,
}
impl Slot for SymbolSpecParams {
    fn slot(&self) -> Option<i32> {
        self.slot
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct QuoteParams {
    #[schemars(description = "Exact symbol name, e.g. BTCUSDm")]
    pub symbol: String,
    #[serde(default)]
    #[schemars(description = "Broker slot; omitted = server default (lowest slot)")]
    pub slot: Option<i32>,
}
impl Slot for QuoteParams {
    fn slot(&self) -> Option<i32> {
        self.slot
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct BookParams {
    #[schemars(description = "Exact symbol name, e.g. BTCUSDm")]
    pub symbol: String,
    #[serde(default)]
    #[schemars(description = "Broker slot; omitted = server default (lowest slot)")]
    pub slot: Option<i32>,
}
impl Slot for BookParams {
    fn slot(&self) -> Option<i32> {
        self.slot
    }
}

#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
pub struct RecentTicksParams {
    #[schemars(description = "Exact symbol name, e.g. BTCUSDm")]
    pub symbol: String,
    #[serde(default)]
    #[schemars(description = "How many recent ticks (server default 100, cap 10000)")]
    pub count: Option<usize>,
    #[serde(default)]
    #[schemars(description = "Broker slot; omitted = server default (lowest slot)")]
    pub slot: Option<i32>,
}
impl Slot for RecentTicksParams {
    fn slot(&self) -> Option<i32> {
        self.slot
    }
}

#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
pub struct CandlesParams {
    #[schemars(description = "Exact symbol name, e.g. BTCUSDm")]
    pub symbol: String,
    #[serde(default)]
    #[schemars(description = "Timeframe: M1, M5, M15, M30, H1, H4, D1 (default M1)")]
    pub tf: Option<String>,
    #[serde(default)]
    #[schemars(description = "Number of bars (default 100)")]
    pub count: Option<usize>,
    #[serde(default)]
    #[schemars(description = "UTC epoch-second window start; with `to` an exclusive-end window")]
    pub from: Option<i64>,
    #[serde(default)]
    #[schemars(description = "UTC epoch-second window end (exclusive)")]
    pub to: Option<i64>,
    #[serde(default)]
    #[schemars(description = "Bars to skip counting back from the most recent (0 = current bar)")]
    pub from_pos: Option<usize>,
    #[serde(default)]
    #[schemars(description = "Broker slot; omitted = server default (lowest slot)")]
    pub slot: Option<i32>,
}
impl Slot for CandlesParams {
    fn slot(&self) -> Option<i32> {
        self.slot
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ChartParams {
    #[schemars(description = "Exact symbol name, e.g. BTCUSDm")]
    pub symbol: String,
    #[schemars(description = "Timeframe: M1, M5, M15, M30, H1, H4, D1")]
    pub tf: String,
    #[schemars(
        description = "`current`, a UTC day `YYYY-MM-DD`, or an inclusive span `YYYY-MM-DD..YYYY-MM-DD`"
    )]
    pub range: String,
    #[serde(default)]
    #[schemars(description = "Number of newest bars for range=current (default 500)")]
    pub count: Option<usize>,
    #[serde(default)]
    #[schemars(description = "Broker slot; omitted = server default (lowest slot)")]
    pub slot: Option<i32>,
}
impl Slot for ChartParams {
    fn slot(&self) -> Option<i32> {
        self.slot
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct DealsParams {
    #[schemars(description = "UTC epoch-second window start (inclusive)")]
    pub from: i64,
    #[schemars(description = "UTC epoch-second window end (exclusive)")]
    pub to: i64,
    #[serde(default)]
    #[schemars(description = "Broker slot; omitted = server default (lowest slot)")]
    pub slot: Option<i32>,
}
impl Slot for DealsParams {
    fn slot(&self) -> Option<i32> {
        self.slot
    }
}

/// History orders share the deals window shape.
pub type HistoryOrdersParams = DealsParams;

#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
pub struct PositionsParams {
    #[serde(default)]
    #[schemars(description = "Filter by exact symbol name")]
    pub symbol: Option<String>,
    #[serde(default)]
    #[schemars(description = "Group mask with * / ? wildcards, `!` to exclude")]
    pub group: Option<String>,
    #[serde(default)]
    #[schemars(description = "Filter by exact ticket")]
    pub ticket: Option<i64>,
    #[serde(default)]
    #[schemars(description = "Broker slot; omitted = server default (lowest slot)")]
    pub slot: Option<i32>,
}
impl Slot for PositionsParams {
    fn slot(&self) -> Option<i32> {
        self.slot
    }
}
impl PositionsParams {
    pub fn to_filter(&self) -> BookFilter {
        BookFilter {
            symbol: self.symbol.clone(),
            group: self.group.clone(),
            ticket: self.ticket,
        }
    }
}

/// Pending orders share the positions filter shape.
pub type OrdersParams = PositionsParams;

// ---------------------------------------------------------------------------
// Checks & calculations
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct OrderCheckParams {
    #[schemars(
        description = "Deal action: 3 = market, 5 = pending, 6 = modify position, 7 = modify order, 8 = cancel"
    )]
    pub action: u32,
    #[serde(default)]
    #[schemars(description = "Symbol name")]
    pub symbol: Option<String>,
    #[serde(default)]
    #[schemars(description = "Volume in lots")]
    pub volume: Option<f64>,
    #[serde(default, rename = "type")]
    #[schemars(description = "Order type: 0 = buy, 1 = sell")]
    pub order_type: Option<u32>,
    #[serde(default)]
    #[schemars(description = "Price")]
    pub price: Option<f64>,
    #[serde(default)]
    #[schemars(description = "Stop-limit price")]
    pub stoplimit: Option<f64>,
    #[serde(default)]
    #[schemars(description = "Stop-loss price (0 = none)")]
    pub sl: Option<f64>,
    #[serde(default)]
    #[schemars(description = "Take-profit price (0 = none)")]
    pub tp: Option<f64>,
    #[serde(default)]
    #[schemars(description = "Filling policy: 0 = FOK, 2 = return")]
    pub type_filling: Option<u32>,
    #[serde(default)]
    #[schemars(description = "Order expiration type: 0 = GTC")]
    pub type_time: Option<u32>,
    #[serde(default)]
    #[schemars(description = "Expiration epoch seconds (0 = none)")]
    pub expiration: Option<i64>,
    #[serde(default)]
    #[schemars(description = "Modification: position ticket")]
    pub position: Option<i64>,
    #[serde(default)]
    #[schemars(description = "Modification: counter position ticket")]
    pub position_by: Option<i64>,
    #[serde(default)]
    #[schemars(description = "Modification: order ticket")]
    pub order: Option<i64>,
    #[serde(default)]
    #[schemars(description = "Slippage in points")]
    pub deviation: Option<i64>,
    #[serde(default)]
    #[schemars(description = "Order comment")]
    pub comment: Option<String>,
    #[serde(default)]
    #[schemars(description = "Broker slot; omitted = server default (lowest slot)")]
    pub slot: Option<i32>,
}
impl Slot for OrderCheckParams {
    fn slot(&self) -> Option<i32> {
        self.slot
    }
}
impl OrderCheckParams {
    pub fn to_request(&self) -> OrderCheckRequest {
        OrderCheckRequest {
            action: self.action,
            symbol: self.symbol.clone().unwrap_or_default(),
            volume: self.volume.unwrap_or_default(),
            r#type: self.order_type.unwrap_or_default(),
            price: self.price.unwrap_or_default(),
            stoplimit: self.stoplimit.unwrap_or_default(),
            sl: self.sl.unwrap_or_default(),
            tp: self.tp.unwrap_or_default(),
            type_filling: self.type_filling.unwrap_or_default(),
            type_time: self.type_time.unwrap_or_default(),
            expiration: self.expiration.unwrap_or_default(),
            position: self.position.unwrap_or_default(),
            position_by: self.position_by.unwrap_or_default(),
            order: self.order.unwrap_or_default(),
            deviation: self.deviation.unwrap_or_default(),
            comment: self.comment.clone().unwrap_or_default(),
        }
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct CalcProfitParams {
    #[schemars(description = "Deal action (3 = market)")]
    pub action: u32,
    #[schemars(description = "Symbol name")]
    pub symbol: String,
    #[schemars(description = "Volume in lots")]
    pub volume: f64,
    #[schemars(description = "Open price")]
    pub price_open: f64,
    #[schemars(description = "Close price")]
    pub price_close: f64,
    #[serde(default)]
    #[schemars(description = "Broker slot; omitted = server default (lowest slot)")]
    pub slot: Option<i32>,
}
impl Slot for CalcProfitParams {
    fn slot(&self) -> Option<i32> {
        self.slot
    }
}
impl CalcProfitParams {
    pub fn to_request(&self) -> CalcProfitRequest {
        CalcProfitRequest {
            action: self.action,
            symbol: self.symbol.clone(),
            volume: self.volume,
            price_open: self.price_open,
            price_close: self.price_close,
        }
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct CalcMarginParams {
    #[schemars(description = "Deal action (3 = market)")]
    pub action: u32,
    #[schemars(description = "Symbol name")]
    pub symbol: String,
    #[schemars(description = "Volume in lots")]
    pub volume: f64,
    #[schemars(description = "Execution price")]
    pub price: f64,
    #[serde(default)]
    #[schemars(description = "Broker slot; omitted = server default (lowest slot)")]
    pub slot: Option<i32>,
}
impl Slot for CalcMarginParams {
    fn slot(&self) -> Option<i32> {
        self.slot
    }
}
impl CalcMarginParams {
    pub fn to_request(&self) -> CalcMarginRequest {
        CalcMarginRequest {
            action: self.action,
            symbol: self.symbol.clone(),
            volume: self.volume,
            price: self.price,
        }
    }
}

// ---------------------------------------------------------------------------
// Trading tools (destructive)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct OpenMarketParams {
    #[schemars(description = "Symbol name, e.g. BTCUSDm / BTCUSD")]
    pub symbol: String,
    #[schemars(description = "`buy` or `sell`")]
    pub side: String,
    #[schemars(description = "Volume in lots")]
    pub volume: f64,
    #[serde(default)]
    #[schemars(description = "Stop-loss price (0 = none)")]
    pub sl: Option<f64>,
    #[serde(default)]
    #[schemars(description = "Take-profit price (0 = none)")]
    pub tp: Option<f64>,
    #[serde(default)]
    #[schemars(description = "Order comment (server truncates to 26 chars)")]
    pub comment: Option<String>,
    #[serde(default)]
    #[schemars(description = "Broker slot; omitted = server default (lowest slot)")]
    pub slot: Option<i32>,
}
impl Slot for OpenMarketParams {
    fn slot(&self) -> Option<i32> {
        self.slot
    }
}
impl OpenMarketParams {
    pub fn to_request(&self) -> MarketOrderRequest {
        MarketOrderRequest {
            symbol: self.symbol.clone(),
            side: self.side.clone(),
            volume: self.volume,
            sl: self.sl.unwrap_or_default(),
            tp: self.tp.unwrap_or_default(),
            comment: self.comment.clone().unwrap_or_default(),
        }
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct PendingParams {
    #[schemars(description = "Symbol name")]
    pub symbol: String,
    #[schemars(
        description = "Pending kind: buy_limit, sell_limit, buy_stop, sell_stop, buy_stop_limit, sell_stop_limit"
    )]
    pub kind: String,
    #[schemars(description = "Volume in lots")]
    pub volume: f64,
    #[schemars(description = "Trigger price")]
    pub price: f64,
    #[serde(default)]
    #[schemars(description = "Stop-loss price (0 = none)")]
    pub sl: Option<f64>,
    #[serde(default)]
    #[schemars(description = "Take-profit price (0 = none)")]
    pub tp: Option<f64>,
    #[serde(default)]
    #[schemars(description = "Stop-limit price (0 = none)")]
    pub stoplimit: Option<f64>,
    #[serde(default)]
    #[schemars(description = "Order comment")]
    pub comment: Option<String>,
    #[serde(default)]
    #[schemars(description = "Broker slot; omitted = server default (lowest slot)")]
    pub slot: Option<i32>,
}
impl Slot for PendingParams {
    fn slot(&self) -> Option<i32> {
        self.slot
    }
}
impl PendingParams {
    pub fn to_request(&self) -> PendingOrderRequest {
        PendingOrderRequest {
            symbol: self.symbol.clone(),
            kind: self.kind.clone(),
            volume: self.volume,
            price: self.price,
            sl: self.sl.unwrap_or_default(),
            tp: self.tp.unwrap_or_default(),
            stoplimit: self.stoplimit.unwrap_or_default(),
            comment: self.comment.clone().unwrap_or_default(),
        }
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ModifyPositionParams {
    #[schemars(description = "Position ticket")]
    pub ticket: i64,
    #[schemars(description = "New stop-loss (0 = none)")]
    pub sl: f64,
    #[schemars(description = "New take-profit (0 = none)")]
    pub tp: f64,
    #[serde(default)]
    #[schemars(description = "Broker slot; omitted = server default (lowest slot)")]
    pub slot: Option<i32>,
}
impl Slot for ModifyPositionParams {
    fn slot(&self) -> Option<i32> {
        self.slot
    }
}
impl ModifyPositionParams {
    pub fn to_request(&self) -> ModifyPositionRequest {
        ModifyPositionRequest {
            sl: self.sl,
            tp: self.tp,
        }
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ModifyOrderParams {
    #[schemars(description = "Pending-order ticket")]
    pub ticket: i64,
    #[schemars(description = "New trigger price")]
    pub price: f64,
    #[serde(default)]
    #[schemars(description = "New stop-loss (0 = none)")]
    pub sl: Option<f64>,
    #[serde(default)]
    #[schemars(description = "New take-profit (0 = none)")]
    pub tp: Option<f64>,
    #[serde(default)]
    #[schemars(description = "Broker slot; omitted = server default (lowest slot)")]
    pub slot: Option<i32>,
}
impl Slot for ModifyOrderParams {
    fn slot(&self) -> Option<i32> {
        self.slot
    }
}
impl ModifyOrderParams {
    pub fn to_request(&self) -> ModifyOrderRequest {
        ModifyOrderRequest {
            price: self.price,
            sl: self.sl.unwrap_or_default(),
            tp: self.tp.unwrap_or_default(),
        }
    }
}

#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
pub struct ClosePositionParams {
    #[schemars(description = "Position ticket")]
    pub ticket: i64,
    #[serde(default)]
    #[schemars(description = "Lots to close; omitted closes the whole position")]
    pub volume: Option<f64>,
    #[serde(default)]
    #[schemars(description = "Broker slot; omitted = server default (lowest slot)")]
    pub slot: Option<i32>,
}
impl Slot for ClosePositionParams {
    fn slot(&self) -> Option<i32> {
        self.slot
    }
}
impl ClosePositionParams {
    pub fn to_request(&self) -> ClosePositionRequest {
        ClosePositionRequest {
            volume: self.volume,
        }
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct CancelOrderParams {
    #[schemars(description = "Pending-order ticket")]
    pub ticket: i64,
    #[serde(default)]
    #[schemars(description = "Broker slot; omitted = server default (lowest slot)")]
    pub slot: Option<i32>,
}
impl Slot for CancelOrderParams {
    fn slot(&self) -> Option<i32> {
        self.slot
    }
}

#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
pub struct CloseAllParams {
    #[serde(default)]
    #[schemars(description = "Broker slot; omitted = server default (lowest slot)")]
    pub slot: Option<i32>,
}
impl Slot for CloseAllParams {
    fn slot(&self) -> Option<i32> {
        self.slot
    }
}

// ---------------------------------------------------------------------------
// Broker account management (user registry — not slot-pinned calls)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct AddBrokerParams {
    #[schemars(
        description = "Trade server name of the broker account, exactly as listed in your trading terminal"
    )]
    pub server: String,
    #[schemars(description = "MT5 account login number")]
    pub account: i64,
    #[schemars(
        description = "Account password. Validated against the live broker before it is stored, so a dead login never lands in the database."
    )]
    pub password: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct EditBrokerParams {
    #[schemars(description = "Registry slot of the broker account to edit")]
    pub slot: i32,
    #[serde(default)]
    #[schemars(description = "New trade server; omitted = unchanged")]
    pub server: Option<String>,
    #[serde(default)]
    #[schemars(description = "New account login; omitted = unchanged")]
    pub account: Option<i64>,
    #[serde(default)]
    #[schemars(
        description = "New password; omitted = unchanged. The merged credentials are validated against the live broker before they are stored."
    )]
    pub password: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct DeleteBrokerParams {
    #[schemars(description = "Registry slot of the broker account to remove")]
    pub slot: i32,
}
