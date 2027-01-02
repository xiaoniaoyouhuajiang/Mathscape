//! Raw-byte SHA-256 digests, pinned raw blobs, canonical JSON hashing, and strict JSON parsing.
//!
//! Invariant (`proposal.md` §06):
//! - Raw file / blob digests are ALWAYS computed over the exact raw bytes BEFORE decoding.
//! - Re-serializing decoded structs with `serde_json` must NEVER masquerade as a raw-byte digest.
//! - Canonical object digests (`canonical_json_sha256`) match Task A's
//!   `json.dumps(obj, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False)`.

use std::{fmt, sync::Arc};

use schemars::JsonSchema;
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{self, DeserializeOwned, MapAccess, SeqAccess, Visitor},
};
use serde_json::{Map, Number, Value};
use sha2::{Digest, Sha256};

use crate::error::GymContractError;

/// Keys forbidden anywhere in untrusted generator/sample parameter payloads.
///
/// Mirrors `synthesis/gym/generators.py::FORBIDDEN_CODE_KEYS`. Note that `"lambda"`
/// is intentionally NOT listed because `time_observation/v1` legitimately uses
/// `"lambda"` for eigenvalues.
pub const FORBIDDEN_CODE_KEYS: &[&str] = &[
    "code",
    "python",
    "python_code",
    "generator_code",
    "script",
    "source",
    "exec",
    "eval",
    "bytecode",
    "module_path",
    "import",
    "__import__",
    "compile",
    "callable",
    "function",
    "fn",
    "expr_code",
    "hook",
    "callback",
    "plugin",
];

/// Validated lowercase content digest formatted as `sha256:<64 lowercase hex>`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, JsonSchema)]
#[serde(transparent)]
pub struct ContentHash(String);

impl ContentHash {
    /// Parse and validate a `sha256:<64 lowercase hex>` digest string.
    pub fn parse(raw: impl Into<String>) -> Result<Self, GymContractError> {
        let s = raw.into();
        let Some(hex) = s.strip_prefix("sha256:") else {
            return Err(GymContractError::InvalidDigest(s));
        };
        if hex.len() != 64 || !hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(GymContractError::InvalidDigest(s));
        }
        Ok(Self(s))
    }

    /// Borrow the full `sha256:<hex>` representation.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Borrow the 64-char lowercase hex suffix.
    pub fn hex(&self) -> &str {
        &self.0["sha256:".len()..]
    }
}

impl fmt::Display for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for ContentHash {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for ContentHash {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        Self::parse(s).map_err(de::Error::custom)
    }
}

/// Compute `sha256:<64 lowercase hex>` strictly over raw bytes without normalization.
pub fn sha256_raw_bytes(bytes: &[u8]) -> ContentHash {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(7 + 64);
    out.push_str("sha256:");
    for b in digest {
        use fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    ContentHash(out)
}

/// An immutable raw byte blob paired with its raw-byte SHA-256 digest and decoded view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pinned<T> {
    pub raw: Arc<[u8]>,
    pub digest: ContentHash,
    pub decoded: T,
}

impl<T> Pinned<T> {
    /// Verify the raw-byte digest against an expected pin.
    pub fn verify_digest(&self, expected: &ContentHash) -> Result<(), GymContractError> {
        if &self.digest != expected {
            return Err(GymContractError::PinMismatch {
                field: "raw_bytes_sha256",
                expected: expected.to_string(),
                actual: self.digest.to_string(),
            });
        }
        Ok(())
    }
}

impl<T: DeserializeOwned> Pinned<T> {
    /// Hash `raw` bytes first, reject duplicate JSON keys, then deserialize `T`.
    pub fn from_raw_json(raw: impl Into<Arc<[u8]>>) -> Result<Self, GymContractError> {
        let raw: Arc<[u8]> = raw.into();
        let digest = sha256_raw_bytes(&raw);
        let value = parse_strict_json(&raw)?;
        let decoded: T = serde_json::from_value(value)
            .map_err(|e| GymContractError::SchemaViolation(e.to_string()))?;
        Ok(Self {
            raw,
            digest,
            decoded,
        })
    }
}

/// Parse UTF-8 JSON bytes while strictly rejecting duplicate object keys at any depth.
pub fn parse_strict_json(raw: &[u8]) -> Result<Value, GymContractError> {
    let text = std::str::from_utf8(raw)
        .map_err(|e| GymContractError::InvalidJson(format!("invalid UTF-8: {e}")))?;
    let mut de = serde_json::Deserializer::from_str(text);
    let value = StrictValue::deserialize(&mut de).map_err(|e| {
        let msg = e.to_string();
        if let Some(rest) = msg.strip_prefix("DUPLICATE_KEY:") {
            let key = rest.split(" at line ").next().unwrap_or(rest);
            GymContractError::DuplicateJsonKey(key.to_owned())
        } else {
            GymContractError::InvalidJson(msg)
        }
    })?;
    de.end()
        .map_err(|e| GymContractError::InvalidJson(format!("trailing tokens: {e}")))?;
    Ok(value.0)
}

struct StrictValue(Value);

impl<'de> Deserialize<'de> for StrictValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct StrictVisitor;

        impl<'de> Visitor<'de> for StrictVisitor {
            type Value = StrictValue;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("any valid JSON value without duplicate object keys")
            }

            fn visit_bool<E>(self, v: bool) -> Result<Self::Value, E> {
                Ok(StrictValue(Value::Bool(v)))
            }

            fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E> {
                Ok(StrictValue(Value::Number(Number::from(v))))
            }

            fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E> {
                Ok(StrictValue(Value::Number(Number::from(v))))
            }

            fn visit_f64<E>(self, v: f64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Number::from_f64(v)
                    .map(|n| StrictValue(Value::Number(n)))
                    .ok_or_else(|| de::Error::custom("non-finite float forbidden"))
            }

            fn visit_str<E>(self, v: &str) -> Result<Self::Value, E> {
                Ok(StrictValue(Value::String(v.to_owned())))
            }

            fn visit_string<E>(self, v: String) -> Result<Self::Value, E> {
                Ok(StrictValue(Value::String(v)))
            }

            fn visit_none<E>(self) -> Result<Self::Value, E> {
                Ok(StrictValue(Value::Null))
            }

            fn visit_unit<E>(self) -> Result<Self::Value, E> {
                Ok(StrictValue(Value::Null))
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut out = Vec::new();
                while let Some(elem) = seq.next_element::<StrictValue>()? {
                    out.push(elem.0);
                }
                Ok(StrictValue(Value::Array(out)))
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut out = Map::new();
                while let Some((k, v)) = map.next_entry::<String, StrictValue>()? {
                    if out.contains_key(&k) {
                        return Err(de::Error::custom(format!("DUPLICATE_KEY:{k}")));
                    }
                    out.insert(k, v.0);
                }
                Ok(StrictValue(Value::Object(out)))
            }
        }

        deserializer.deserialize_any(StrictVisitor)
    }
}

/// Serialize a JSON value canonically to match Task A's
/// `json.dumps(obj, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False)`.
pub fn canonical_json_bytes(value: &Value) -> Result<Vec<u8>, GymContractError> {
    let mut out = String::new();
    write_canonical_json(value, &mut out)?;
    Ok(out.into_bytes())
}

/// Compute `sha256:<64 lowercase hex>` of a canonical JSON encoding.
pub fn canonical_json_sha256(value: &Value) -> Result<ContentHash, GymContractError> {
    let bytes = canonical_json_bytes(value)?;
    Ok(sha256_raw_bytes(&bytes))
}

fn write_canonical_json(value: &Value, out: &mut String) -> Result<(), GymContractError> {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                out.push_str(&i.to_string());
            } else if let Some(u) = n.as_u64() {
                out.push_str(&u.to_string());
            } else if let Some(f) = n.as_f64() {
                if !f.is_finite() {
                    return Err(GymContractError::FloatForbidden(
                        "non-finite number in canonical JSON".to_owned(),
                    ));
                }
                out.push_str(&n.to_string());
            } else {
                out.push_str(&n.to_string());
            }
        }
        Value::String(s) => {
            let escaped = serde_json::to_string(s)
                .map_err(|e| GymContractError::InvalidJson(e.to_string()))?;
            out.push_str(&escaped);
        }
        Value::Array(items) => {
            out.push('[');
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                write_canonical_json(item, out)?;
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort_unstable();
            out.push('{');
            for (idx, key) in keys.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                let escaped_key = serde_json::to_string(key)
                    .map_err(|e| GymContractError::InvalidJson(e.to_string()))?;
                out.push_str(&escaped_key);
                out.push(':');
                write_canonical_json(&map[*key], out)?;
            }
            out.push('}');
        }
    }
    Ok(())
}

/// Recursively reject any floating-point JSON number in exact mathematical payloads.
pub fn reject_floats(value: &Value, path: &str) -> Result<(), GymContractError> {
    match value {
        Value::Number(n) => {
            if n.is_f64() {
                return Err(GymContractError::FloatForbidden(path.to_owned()));
            }
        }
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                reject_floats(item, &format!("{path}[{i}]"))?;
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                reject_floats(v, &format!("{path}.{k}"))?;
            }
        }
        Value::Null | Value::Bool(_) | Value::String(_) => {}
    }
    Ok(())
}

/// Recursively reject forbidden executable-code keys in parameter or review payloads.
pub fn reject_code_keys(value: &Value, path: &str) -> Result<(), GymContractError> {
    match value {
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                reject_code_keys(item, &format!("{path}[{i}]"))?;
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                let lower = k.to_ascii_lowercase();
                if FORBIDDEN_CODE_KEYS.contains(&lower.as_str()) {
                    return Err(GymContractError::CodeKeyForbidden(format!("{path}.{k}")));
                }
                reject_code_keys(v, &format!("{path}.{k}"))?;
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
    Ok(())
}
