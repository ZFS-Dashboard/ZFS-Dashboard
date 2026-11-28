//! Small helpers bridging JavaScript semantics into Rust.
//!
//! The old frontend was written against loosely typed JSON (`any`). To keep
//! behaviour identical, the `Jv` extension trait reproduces the JavaScript
//! coercions that the TypeScript code relied upon (`Number(x) || 0`,
//! truthiness, `String(x)`, optional chaining).

use serde_json::Value;

/// JavaScript `Number(v)` coercion (may return NaN).
pub fn js_number(v: &Value) -> f64 {
    match v {
        Value::Null => 0.0,
        Value::Bool(b) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                0.0
            } else if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                i64::from_str_radix(hex, 16)
                    .map(|n| n as f64)
                    .unwrap_or(f64::NAN)
            } else if t == "Infinity" || t == "+Infinity" {
                f64::INFINITY
            } else if t == "-Infinity" {
                f64::NEG_INFINITY
            } else if t
                .chars()
                .any(|c| c.is_ascii_alphabetic() && c != 'e' && c != 'E')
            {
                f64::NAN
            } else {
                t.parse::<f64>().unwrap_or(f64::NAN)
            }
        }
        Value::Array(a) => match a.len() {
            0 => 0.0,
            1 => js_number(&a[0]),
            _ => f64::NAN,
        },
        Value::Object(_) => f64::NAN,
    }
}

/// JavaScript `parseInt(v)` (base 10) — NaN when no leading digits.
pub fn js_parse_int(v: &Value) -> f64 {
    let s = js_string(v);
    let s = s.trim_start();
    let (neg, rest) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    match digits.parse::<f64>() {
        Ok(n) => {
            if neg {
                -n
            } else {
                n
            }
        }
        Err(_) => f64::NAN,
    }
}

/// JavaScript `parseFloat(v)` — NaN when no leading number.
pub fn js_parse_float(v: &Value) -> f64 {
    let s = js_string(v);
    let s = s.trim_start();
    // Find the longest prefix that parses as a float.
    let mut end = 0;
    let bytes = s.as_bytes();
    let mut seen_digit = false;
    let mut seen_dot = false;
    let mut seen_e = false;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if c.is_ascii_digit() {
            seen_digit = true;
            end = i + 1;
        } else if (c == '+' || c == '-') && (i == 0 || matches!(bytes[i - 1] as char, 'e' | 'E')) {
        } else if c == '.' && !seen_dot && !seen_e {
            seen_dot = true;
        } else if (c == 'e' || c == 'E') && seen_digit && !seen_e {
            seen_e = true;
        } else {
            break;
        }
        i += 1;
    }
    if !seen_digit {
        if s.starts_with("Infinity") || s.starts_with("+Infinity") {
            return f64::INFINITY;
        }
        if s.starts_with("-Infinity") {
            return f64::NEG_INFINITY;
        }
        return f64::NAN;
    }
    s[..end].parse::<f64>().unwrap_or(f64::NAN)
}

/// JavaScript truthiness.
pub fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0 && !f.is_nan()).unwrap_or(false),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// JavaScript `String(v)`.
pub fn js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => {
            if let Some(f) = n.as_f64() {
                crate::format::fmt_num(f)
            } else {
                n.to_string()
            }
        }
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(|x| match x {
                Value::Null => String::new(),
                other => js_string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// `x || 0` after a numeric coercion (NaN → 0).
pub fn or0(n: f64) -> f64 {
    if n.is_nan() {
        0.0
    } else {
        n
    }
}

/// Convenience accessors on loosely typed JSON, mirroring `obj?.key` usage.
pub trait Jv {
    /// `obj?.key` (Null when missing / not an object).
    fn g(&self, key: &str) -> &Value;
    /// `obj?.a?.b?.c` using a dotted path.
    fn path(&self, dotted: &str) -> &Value;
    /// `String(obj?.key ?? '')` — empty string for null / missing.
    fn s(&self, key: &str) -> String;
    /// `obj?.key` as an optional non-empty string.
    fn os(&self, key: &str) -> Option<String>;
    /// `Number(obj?.key) || 0`.
    fn n(&self, key: &str) -> f64;
    /// `Number(obj?.key)` as Option (None for null / missing / NaN).
    fn on(&self, key: &str) -> Option<f64>;
    /// Truthiness of `obj?.key`.
    fn t(&self, key: &str) -> bool;
    /// `obj?.key ?? []` as a cloned vector.
    fn arr(&self, key: &str) -> Vec<Value>;
    /// Whether the value is null or missing.
    fn is_nullish(&self) -> bool;
}

static NULL: Value = Value::Null;

impl Jv for Value {
    fn g(&self, key: &str) -> &Value {
        match self {
            Value::Object(m) => m.get(key).unwrap_or(&NULL),
            Value::Array(a) => key
                .parse::<usize>()
                .ok()
                .and_then(|i| a.get(i))
                .unwrap_or(&NULL),
            _ => &NULL,
        }
    }
    fn path(&self, dotted: &str) -> &Value {
        dotted.split('.').fold(self, |acc, k| acc.g(k))
    }
    fn s(&self, key: &str) -> String {
        match self.g(key) {
            Value::Null => String::new(),
            v => js_string(v),
        }
    }
    fn os(&self, key: &str) -> Option<String> {
        match self.g(key) {
            Value::Null => None,
            v => {
                let s = js_string(v);
                if s.is_empty() {
                    None
                } else {
                    Some(s)
                }
            }
        }
    }
    fn n(&self, key: &str) -> f64 {
        or0(js_number(self.g(key)))
    }
    fn on(&self, key: &str) -> Option<f64> {
        match self.g(key) {
            Value::Null => None,
            v => {
                let n = js_number(v);
                if n.is_nan() {
                    None
                } else {
                    Some(n)
                }
            }
        }
    }
    fn t(&self, key: &str) -> bool {
        js_truthy(self.g(key))
    }
    fn arr(&self, key: &str) -> Vec<Value> {
        match self.g(key) {
            Value::Array(a) => a.clone(),
            _ => Vec::new(),
        }
    }
    fn is_nullish(&self) -> bool {
        self.is_null()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn number_coercion_matches_js() {
        assert_eq!(js_number(&json!("42")), 42.0);
        assert_eq!(js_number(&json!(" 1.5 ")), 1.5);
        assert_eq!(js_number(&json!("")), 0.0);
        assert!(js_number(&json!("12T")).is_nan());
        assert_eq!(js_number(&json!(null)), 0.0);
        assert_eq!(js_number(&json!(true)), 1.0);
        assert_eq!(js_number(&json!("1e3")), 1000.0);
        assert_eq!(or0(js_number(&json!("abc"))), 0.0);
    }

    #[test]
    fn parse_int_and_float() {
        assert_eq!(js_parse_int(&json!("31%")), 31.0);
        assert!(js_parse_int(&json!("-")).is_nan());
        assert_eq!(js_parse_int(&json!(12.9)), 12.0);
        assert_eq!(js_parse_float(&json!("1.25x")), 1.25);
        assert_eq!(js_parse_float(&json!("3e2abc")), 300.0);
        assert!(js_parse_float(&json!("x")).is_nan());
    }

    #[test]
    fn accessors() {
        let v = json!({"a": {"b": [1, {"c": "x"}]}, "n": "7", "e": "", "z": 0});
        assert_eq!(v.path("a.b.1.c").as_str(), Some("x"));
        assert_eq!(v.n("n"), 7.0);
        assert_eq!(v.n("missing"), 0.0);
        assert_eq!(v.os("e"), None);
        assert!(!v.t("z"));
        assert!(v.t("a"));
        assert_eq!(v.s("missing"), "");
        assert_eq!(v.arr("a").len(), 0);
        assert_eq!(v.g("a").arr("b").len(), 2);
    }

    #[test]
    fn string_coercion() {
        assert_eq!(js_string(&json!(3.0)), "3");
        assert_eq!(js_string(&json!([1, null, "a"])), "1,,a");
        assert_eq!(js_string(&json!(false)), "false");
    }
}
