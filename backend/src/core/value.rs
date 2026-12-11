use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue};
use uuid::Uuid;

/// Engine-neutral canonical value representation used across SQL querying,
/// data grid editing, export streaming, and cross-engine migration pipelines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum CanonicalValue {
    Null,
    Bool(bool),
    I64(i64),
    U64(u64),
    F64(f64),
    Decimal(String),
    String(String),
    Bytes(Vec<u8>),
    Date(NaiveDate),
    Time(NaiveTime),
    DateTime(NaiveDateTime),
    DateTimeUtc(DateTime<Utc>),
    Uuid(Uuid),
    Json(JsonValue),
}

impl CanonicalValue {
    /// Converts a `CanonicalValue` into a compact JSON representation suitable for
    /// grid display, JSON export, and API responses.
    pub fn to_json_value(&self) -> JsonValue {
        match self {
            CanonicalValue::Null => JsonValue::Null,
            CanonicalValue::Bool(b) => JsonValue::Bool(*b),
            CanonicalValue::I64(n) => JsonValue::Number((*n).into()),
            CanonicalValue::U64(n) => JsonValue::Number((*n).into()),
            CanonicalValue::F64(f) => serde_json::Number::from_f64(*f)
                .map(JsonValue::Number)
                .unwrap_or_else(|| JsonValue::String(f.to_string())),
            CanonicalValue::Decimal(d) => JsonValue::String(d.clone()),
            CanonicalValue::String(s) => JsonValue::String(s.clone()),
            CanonicalValue::Bytes(b) => JsonValue::String(format!("base64:{}", B64.encode(b))),
            CanonicalValue::Date(d) => JsonValue::String(d.format("%Y-%m-%d").to_string()),
            CanonicalValue::Time(t) => JsonValue::String(t.format("%H:%M:%S%.f").to_string()),
            CanonicalValue::DateTime(dt) => {
                JsonValue::String(dt.format("%Y-%m-%d %H:%M:%S%.f").to_string())
            }
            CanonicalValue::DateTimeUtc(dt) => JsonValue::String(dt.to_rfc3339()),
            CanonicalValue::Uuid(u) => JsonValue::String(u.to_string()),
            CanonicalValue::Json(v) => v.clone(),
        }
    }

    /// Formats a `CanonicalValue` as a plain string for CSV export or SQL literal preview.
    pub fn to_display_string(&self) -> String {
        match self {
            CanonicalValue::Null => String::new(),
            CanonicalValue::Bool(b) => b.to_string(),
            CanonicalValue::I64(n) => n.to_string(),
            CanonicalValue::U64(n) => n.to_string(),
            CanonicalValue::F64(f) => f.to_string(),
            CanonicalValue::Decimal(d) => d.clone(),
            CanonicalValue::String(s) => s.clone(),
            CanonicalValue::Bytes(b) => format!("base64:{}", B64.encode(b)),
            CanonicalValue::Date(d) => d.format("%Y-%m-%d").to_string(),
            CanonicalValue::Time(t) => t.format("%H:%M:%S%.f").to_string(),
            CanonicalValue::DateTime(dt) => dt.format("%Y-%m-%d %H:%M:%S%.f").to_string(),
            CanonicalValue::DateTimeUtc(dt) => dt.to_rfc3339(),
            CanonicalValue::Uuid(u) => u.to_string(),
            CanonicalValue::Json(v) => v.to_string(),
        }
    }

    /// Formats a `CanonicalValue` as a safe SQL literal for DML preview display.
    /// Actual execution uses parameterized bindings wherever possible.
    pub fn to_sql_literal(&self) -> String {
        match self {
            CanonicalValue::Null => "NULL".to_string(),
            CanonicalValue::Bool(b) => {
                if *b {
                    "TRUE".to_string()
                } else {
                    "FALSE".to_string()
                }
            }
            CanonicalValue::I64(n) => n.to_string(),
            CanonicalValue::U64(n) => n.to_string(),
            CanonicalValue::F64(f) => {
                if f.is_finite() {
                    f.to_string()
                } else {
                    format!("'{}'", f)
                }
            }
            CanonicalValue::Decimal(d) => {
                if d.parse::<Decimal>().is_ok() {
                    d.clone()
                } else {
                    format!("'{}'", d.replace('\'', "''"))
                }
            }
            CanonicalValue::String(s) => format!("'{}'", s.replace('\'', "''")),
            CanonicalValue::Bytes(b) => format!("X'{}'", hex::encode(b)),
            CanonicalValue::Date(d) => format!("'{}'", d.format("%Y-%m-%d")),
            CanonicalValue::Time(t) => format!("'{}'", t.format("%H:%M:%S%.f")),
            CanonicalValue::DateTime(dt) => {
                format!("'{}'", dt.format("%Y-%m-%d %H:%M:%S%.f"))
            }
            CanonicalValue::DateTimeUtc(dt) => format!("'{}'", dt.to_rfc3339()),
            CanonicalValue::Uuid(u) => format!("'{}'", u),
            CanonicalValue::Json(v) => format!("'{}'", v.to_string().replace('\'', "''")),
        }
    }

    /// Converts a JSON value (e.g. from inline Data Grid edits) into a `CanonicalValue`.
    pub fn from_json_value(v: &JsonValue) -> Self {
        match v {
            JsonValue::Null => CanonicalValue::Null,
            JsonValue::Bool(b) => CanonicalValue::Bool(*b),
            JsonValue::Number(n) => {
                if let Some(i) = n.as_i64() {
                    CanonicalValue::I64(i)
                } else if let Some(u) = n.as_u64() {
                    CanonicalValue::U64(u)
                } else if let Some(f) = n.as_f64() {
                    CanonicalValue::F64(f)
                } else {
                    CanonicalValue::String(n.to_string())
                }
            }
            JsonValue::String(s) => CanonicalValue::String(s.clone()),
            JsonValue::Array(_) | JsonValue::Object(_) => CanonicalValue::Json(v.clone()),
        }
    }

    /// Writes a deterministic, cross-engine canonical byte representation into `hasher`
    /// for Level-2 BLAKE3 checksum verification.
    pub fn write_canonical_hash_bytes(&self, hasher: &mut blake3::Hasher) {
        match self {
            CanonicalValue::Null => {
                hasher.update(&[0x00]);
            }
            CanonicalValue::Bool(b) => {
                hasher.update(&[0x01, if *b { 1 } else { 0 }]);
            }
            CanonicalValue::I64(n) => {
                hasher.update(&[0x02]);
                hasher.update(&n.to_le_bytes());
            }
            CanonicalValue::U64(n) => {
                hasher.update(&[0x03]);
                hasher.update(&n.to_le_bytes());
            }
            CanonicalValue::F64(f) => {
                hasher.update(&[0x04]);
                // Normalize -0.0 to +0.0 for deterministic hashing.
                let norm = if *f == 0.0 { 0.0_f64 } else { *f };
                hasher.update(&norm.to_bits().to_le_bytes());
            }
            CanonicalValue::Decimal(d) => {
                hasher.update(&[0x05]);
                let normalized = d
                    .trim()
                    .parse::<Decimal>()
                    .map(|dec| dec.normalize().to_string())
                    .unwrap_or_else(|_| d.trim().to_string());
                let bytes = normalized.as_bytes();
                hasher.update(&(bytes.len() as u64).to_le_bytes());
                hasher.update(bytes);
            }
            CanonicalValue::String(s) => {
                hasher.update(&[0x06]);
                let bytes = s.as_bytes();
                hasher.update(&(bytes.len() as u64).to_le_bytes());
                hasher.update(bytes);
            }
            CanonicalValue::Bytes(b) => {
                hasher.update(&[0x07]);
                hasher.update(&(b.len() as u64).to_le_bytes());
                hasher.update(b);
            }
            CanonicalValue::Date(d) => {
                hasher.update(&[0x08]);
                let s = d.format("%Y-%m-%d").to_string();
                hasher.update(s.as_bytes());
            }
            CanonicalValue::Time(t) => {
                hasher.update(&[0x09]);
                let s = t.format("%H:%M:%S%.6f").to_string();
                hasher.update(s.as_bytes());
            }
            CanonicalValue::DateTime(dt) => {
                hasher.update(&[0x0A]);
                hasher.update(&dt.and_utc().timestamp_micros().to_le_bytes());
            }
            CanonicalValue::DateTimeUtc(dt) => {
                hasher.update(&[0x0A]);
                hasher.update(&dt.timestamp_micros().to_le_bytes());
            }
            CanonicalValue::Uuid(u) => {
                hasher.update(&[0x0B]);
                hasher.update(u.as_bytes());
            }
            CanonicalValue::Json(v) => {
                hasher.update(&[0x0C]);
                let canonical = canonicalize_json(v);
                let serialized = serde_json::to_string(&canonical).unwrap_or_default();
                let bytes = serialized.as_bytes();
                hasher.update(&(bytes.len() as u64).to_le_bytes());
                hasher.update(bytes);
            }
        }
    }
}

fn canonicalize_json(value: &JsonValue) -> JsonValue {
    match value {
        JsonValue::Array(arr) => JsonValue::Array(arr.iter().map(canonicalize_json).collect()),
        JsonValue::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut sorted = Map::with_capacity(map.len());
            for k in keys {
                if let Some(v) = map.get(k) {
                    sorted.insert(k.clone(), canonicalize_json(v));
                }
            }
            JsonValue::Object(sorted)
        }
        other => other.clone(),
    }
}

/// Ordered row of `CanonicalValue` cells matching a query result's `columns` list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanonicalRow {
    pub values: Vec<CanonicalValue>,
}

impl CanonicalRow {
    pub fn to_json_object(&self, columns: &[String]) -> JsonValue {
        let mut map = Map::with_capacity(columns.len());
        for (idx, col) in columns.iter().enumerate() {
            let val = self
                .values
                .get(idx)
                .map(CanonicalValue::to_json_value)
                .unwrap_or(JsonValue::Null);
            map.insert(col.clone(), val);
        }
        JsonValue::Object(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_hash_normalizes_decimals_json_keys_and_zero_float() {
        let mut h1 = blake3::Hasher::new();
        CanonicalValue::Decimal("10.500".into()).write_canonical_hash_bytes(&mut h1);
        let mut h2 = blake3::Hasher::new();
        CanonicalValue::Decimal("10.5".into()).write_canonical_hash_bytes(&mut h2);
        assert_eq!(h1.finalize(), h2.finalize());

        let mut j1 = blake3::Hasher::new();
        CanonicalValue::Json(serde_json::json!({"b": 1, "a": 2}))
            .write_canonical_hash_bytes(&mut j1);
        let mut j2 = blake3::Hasher::new();
        CanonicalValue::Json(serde_json::json!({"a": 2, "b": 1}))
            .write_canonical_hash_bytes(&mut j2);
        assert_eq!(j1.finalize(), j2.finalize());

        let mut f1 = blake3::Hasher::new();
        CanonicalValue::F64(-0.0).write_canonical_hash_bytes(&mut f1);
        let mut f2 = blake3::Hasher::new();
        CanonicalValue::F64(0.0).write_canonical_hash_bytes(&mut f2);
        assert_eq!(f1.finalize(), f2.finalize());
    }
}
