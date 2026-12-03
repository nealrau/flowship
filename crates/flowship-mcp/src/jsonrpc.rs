//! JSON-RPC 2.0 messages as MCP uses them: one object per line, no batches.

use serde_json::{Value, json};

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL_ERROR: i64 = -32603;
/// MCP 2026-07-28: the request's protocol version is not supported. `data`
/// carries `supported` (every version this server speaks) and `requested`.
pub const UNSUPPORTED_PROTOCOL_VERSION: i64 = -32022;

pub fn result(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

pub fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

pub fn error_with_data(id: &Value, code: i64, message: &str, data: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message, "data": data }
    })
}

pub fn notification(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

/// A request id MCP accepts: a string or an integer, never null.
pub fn is_valid_id(id: &Value) -> bool {
    match id {
        Value::String(_) => true,
        Value::Number(n) => n.is_i64() || n.is_u64(),
        _ => false,
    }
}

/// A map key that keeps 1 and "1" apart, as JSON-RPC does.
pub fn id_key(id: &Value) -> String {
    id.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        assert!(is_valid_id(&json!(1)));
        assert!(is_valid_id(&json!("a")));
        assert!(!is_valid_id(&json!(null)));
        assert!(!is_valid_id(&json!(1.5)));
        assert!(!is_valid_id(&json!({})));
        assert_ne!(id_key(&json!(1)), id_key(&json!("1")));
    }
}
