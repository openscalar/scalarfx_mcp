//! Tool-layer tests: JSON Schema shape (what AI callers see), parameter →
//! SDK request conversion, slot resolution, and per-call bearer-key parsing.
//! The MCP transport itself is verified live (streamable HTTP handshake
//! against a running server).

use http::HeaderValue;
use scalarfx_mcp::params::{
    AddBrokerParams, CloseAllParams, DeleteBrokerParams, EditBrokerParams, OpenMarketParams,
    OrderCheckParams, PositionsParams, Slot, pinned,
};
use scalarfx_sdk::Client;

fn headers_with_auth(value: &[u8]) -> http::HeaderMap {
    let mut h = http::HeaderMap::new();
    h.insert(
        http::header::AUTHORIZATION,
        HeaderValue::from_bytes(value).unwrap(),
    );
    h
}

#[test]
fn bearer_api_key_parsing() {
    use scalarfx_mcp::bearer_api_key;

    // No header → fallback (server env key).
    assert_eq!(bearer_api_key(&http::HeaderMap::new()).unwrap(), None);

    // Standard and case-variant schemes.
    let h = headers_with_auth(b"Bearer scalarfx_abc123");
    assert_eq!(
        bearer_api_key(&h).unwrap().as_deref(),
        Some("scalarfx_abc123")
    );
    let h = headers_with_auth(b"bearer scalarfx_xyz");
    assert_eq!(bearer_api_key(&h).unwrap().as_deref(), Some("scalarfx_xyz"));

    // Surrounding whitespace is trimmed; inner content preserved.
    let h = headers_with_auth(b"Bearer   scalarfx_key  ");
    assert_eq!(bearer_api_key(&h).unwrap().as_deref(), Some("scalarfx_key"));

    // Wrong scheme, missing token, empty token → invalid params (not fallback).
    let h = headers_with_auth(b"Basic scalarfx_abc");
    assert!(bearer_api_key(&h).is_err());
    let h = headers_with_auth(b"Bearer");
    assert!(bearer_api_key(&h).is_err());
    let h = headers_with_auth(b"Bearer    ");
    assert!(bearer_api_key(&h).is_err());

    // Non-UTF-8 header value.
    let h = headers_with_auth(&[0xff, 0xfe]);
    assert!(bearer_api_key(&h).is_err());
}

#[test]
fn open_market_schema_shape() {
    let schema = serde_json::to_value(schemars::schema_for!(OpenMarketParams)).unwrap();
    let props = &schema["properties"];
    // Descriptions must reach the schema — they are the AI's only guidance.
    assert!(props["symbol"]["description"].is_string());
    assert!(props["side"]["description"].is_string());
    assert!(props["volume"]["description"].is_string());
    assert!(props["slot"]["description"].is_string());

    let required: Vec<String> = schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert!(required.contains(&"symbol".to_string()));
    assert!(required.contains(&"side".to_string()));
    assert!(required.contains(&"volume".to_string()));
    // Optional fields must NOT be required.
    assert!(!required.contains(&"slot".to_string()));
    assert!(!required.contains(&"sl".to_string()));
    assert!(!required.contains(&"comment".to_string()));
}

#[test]
fn order_check_renames_type_and_defaults() {
    // The wire field is `type` (reserved in Rust as `order_type`).
    let schema = serde_json::to_value(schemars::schema_for!(OrderCheckParams)).unwrap();
    assert!(schema["properties"]["type"].is_object());
    assert!(!schema["properties"]["order_type"].is_object());

    let required: Vec<String> = schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(required, vec!["action".to_string()]);
}

#[test]
fn params_convert_to_sdk_requests() {
    let p = OpenMarketParams {
        symbol: "BTCUSD".into(),
        side: "buy".into(),
        volume: 0.01,
        sl: None,
        tp: Some(47500.0),
        comment: None,
        slot: Some(2),
    };
    let r = p.to_request();
    assert_eq!(r.symbol, "BTCUSD");
    assert_eq!(r.side, "buy");
    assert_eq!(r.volume, 0.01);
    assert_eq!(r.sl, 0.0); // None → 0.0 = no stop-loss
    assert_eq!(r.tp, 47500.0);
    assert_eq!(r.comment, "");
    assert_eq!(p.slot(), Some(2));

    let oc = OrderCheckParams {
        action: 3,
        symbol: Some("BTCUSD".into()),
        volume: Some(0.01),
        order_type: Some(0),
        price: None,
        stoplimit: None,
        sl: None,
        tp: None,
        type_filling: None,
        type_time: None,
        expiration: None,
        position: None,
        position_by: None,
        order: None,
        deviation: None,
        comment: None,
        slot: None,
    };
    let req = oc.to_request();
    assert_eq!(req.action, 3);
    assert_eq!(req.symbol, "BTCUSD");
    assert_eq!(req.volume, 0.01);
    assert_eq!(req.price, 0.0); // omitted → default
    assert_eq!(req.comment, "");

    let pf = PositionsParams {
        symbol: Some("BTCUSD".into()),
        group: None,
        ticket: Some(7),
        slot: None,
    };
    let f = pf.to_filter();
    assert_eq!(f.symbol.as_deref(), Some("BTCUSD"));
    assert_eq!(f.ticket, Some(7));
    assert_eq!(f.group, None);
}

#[test]
fn pinned_resolves_slot_without_touching_base() {
    let base = Client::new("http://127.0.0.1:1337", "k").unwrap();
    assert_eq!(pinned(&base, None).slot(), None);
    assert_eq!(pinned(&base, Some(3)).slot(), Some(3));
    assert_eq!(base.slot(), None); // the base client is unchanged
}

#[test]
fn close_all_params_default_has_no_slot() {
    let p = CloseAllParams::default();
    assert_eq!(p.slot(), None);
}

#[test]
fn broker_management_schemas() {
    // add: server/account/password all required, descriptions present.
    let schema = serde_json::to_value(schemars::schema_for!(AddBrokerParams)).unwrap();
    let mut required: Vec<String> = schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    required.sort();
    assert_eq!(
        required,
        vec![
            "account".to_string(),
            "password".to_string(),
            "server".to_string()
        ]
    );
    assert!(schema["properties"]["server"]["description"].is_string());
    assert!(schema["properties"]["password"]["description"].is_string());

    // edit: only `slot` required; server/account/password optional.
    let schema = serde_json::to_value(schemars::schema_for!(EditBrokerParams)).unwrap();
    assert_eq!(schema["required"], serde_json::json!(["slot"]));
    assert!(
        schema["properties"]["server"]["properties"].is_object()
            || schema["properties"]["server"]["type"] == serde_json::json!(["string", "null"])
    );

    // delete: single required slot.
    let schema = serde_json::to_value(schemars::schema_for!(DeleteBrokerParams)).unwrap();
    assert_eq!(schema["required"], serde_json::json!(["slot"]));
}
