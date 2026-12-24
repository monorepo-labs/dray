//! Bodies a first read leaves out (`lib/thin.ts`).

use serde_json::Value;

/// Whether the server cut this call's `input`, or its result's `structured`. A
/// row drawing one shows no figure computed from it.
pub fn is_cut(value: &Value) -> bool {
    value.get("_cut") == Some(&Value::Bool(true))
}
