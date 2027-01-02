//! Core scalar types, strongly-typed identifiers, domain enumeration, and frozen product defaults.

use std::fmt;

use schemars::JsonSchema;
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{self, Visitor},
};

use crate::error::GymContractError;

/// Frozen product defaults approved by the user from `proposal.md` §01.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GymProductDefaults {
    /// Single-item feedback never leaks sibling items in the same contrast group.
    pub single_item_feedback_independent_only: bool,
    /// Explicit early reveal is permitted after user confirmation and atomically records exposure.
    pub allow_explicit_early_reveal_with_exposure: bool,
    /// Research grants require explicit budget + material selection and do not auto-wake models.
    pub research_auto_wake_model_default: bool,
    /// 2D dynamic execution stays optional behind independent macOS VM security sign-off.
    pub dynamic_isolation_default_enabled: bool,
}

/// Canonical approved product defaults for 2A–2D.
pub const APPROVED_PRODUCT_DEFAULTS: GymProductDefaults = GymProductDefaults {
    single_item_feedback_independent_only: true,
    allow_explicit_early_reveal_with_exposure: true,
    research_auto_wake_model_default: false,
    dynamic_isolation_default_enabled: false,
};

/// Closed enum of the 6 `gym/1` mathematical domains.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
pub enum DomainTask {
    #[serde(rename = "linear_observation/v1")]
    LinearObservationV1,
    #[serde(rename = "affine_orbit/v1")]
    AffineOrbitV1,
    #[serde(rename = "time_observation/v1")]
    TimeObservationV1,
    #[serde(rename = "matrix_orbit/v1")]
    MatrixOrbitV1,
    #[serde(rename = "duality_farkas/v1")]
    DualityFarkasV1,
    #[serde(rename = "inequality_tightness/v1")]
    InequalityTightnessV1,
}

impl DomainTask {
    /// All 6 domains in canonical floor order.
    pub const ALL: [Self; 6] = [
        Self::LinearObservationV1,
        Self::AffineOrbitV1,
        Self::TimeObservationV1,
        Self::MatrixOrbitV1,
        Self::DualityFarkasV1,
        Self::InequalityTightnessV1,
    ];

    /// Canonical `gym/1` task identifier string.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LinearObservationV1 => "linear_observation/v1",
            Self::AffineOrbitV1 => "affine_orbit/v1",
            Self::TimeObservationV1 => "time_observation/v1",
            Self::MatrixOrbitV1 => "matrix_orbit/v1",
            Self::DualityFarkasV1 => "duality_farkas/v1",
            Self::InequalityTightnessV1 => "inequality_tightness/v1",
        }
    }
}

impl fmt::Display for DomainTask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Unsigned 64-bit seed serialized strictly as a canonical decimal string
/// so JavaScript `Number` never corrupts values above `2^53 - 1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, JsonSchema)]
#[schemars(with = "String")]
pub struct SeedU64(u64);

impl SeedU64 {
    /// Construct directly from a `u64`.
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// Return the underlying `u64`.
    pub const fn get(self) -> u64 {
        self.0
    }

    /// Return the canonical decimal representation.
    pub fn to_decimal_string(self) -> String {
        self.0.to_string()
    }

    /// Strictly parse a canonical decimal string (`"0"` or `[1-9][0-9]{0,19}` <= `u64::MAX`).
    pub fn parse_decimal_str(raw: &str) -> Result<Self, GymContractError> {
        if raw.is_empty() || raw.len() > 20 || !raw.bytes().all(|b| b.is_ascii_digit()) {
            return Err(GymContractError::InvalidSeed(raw.to_owned()));
        }
        if raw.len() > 1 && raw.starts_with('0') {
            return Err(GymContractError::InvalidSeed(raw.to_owned()));
        }
        let value = raw
            .parse::<u64>()
            .map_err(|_| GymContractError::InvalidSeed(raw.to_owned()))?;
        Ok(Self(value))
    }
}

impl fmt::Display for SeedU64 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl Serialize for SeedU64 {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_decimal_string())
    }
}

impl<'de> Deserialize<'de> for SeedU64 {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct SeedVisitor;

        impl<'de> Visitor<'de> for SeedVisitor {
            type Value = SeedU64;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a canonical u64 decimal string or non-negative u64 integer")
            }

            fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E> {
                Ok(SeedU64::new(v))
            }

            fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                u64::try_from(v)
                    .map(SeedU64::new)
                    .map_err(|_| E::custom(format!("seed out of u64 range: {v}")))
            }

            fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                SeedU64::parse_decimal_str(v).map_err(E::custom)
            }
        }

        deserializer.deserialize_any(SeedVisitor)
    }
}

/// Exact arbitrary-precision rational value over Q serialized canonically as `"p"` or `"p/q"`.
///
/// Rejects floats, booleans, zero denominators, `"-0"`, leading zeros, and non-reduced
/// denominators when represented within `i128` range.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, JsonSchema)]
#[schemars(with = "String")]
pub struct ExactRational(String);

impl ExactRational {
    /// Construct from an exact integer.
    pub fn from_i64(n: i64) -> Self {
        Self(n.to_string())
    }

    /// Construct from an exact numerator and strictly positive denominator, normalized to lowest terms.
    pub fn from_ratio(num: i128, den: i128) -> Result<Self, GymContractError> {
        if den == 0 {
            return Err(GymContractError::InvalidRational(format!("{num}/{den}")));
        }
        let (n, d) = if den < 0 { (-num, -den) } else { (num, den) };
        if n == 0 {
            return Ok(Self("0".to_owned()));
        }
        let g = gcd_u128(n.unsigned_abs(), d.unsigned_abs()) as i128;
        let rn = n / g;
        let rd = d / g;
        if rd == 1 {
            Ok(Self(rn.to_string()))
        } else {
            Ok(Self(format!("{rn}/{rd}")))
        }
    }

    /// Validate and parse a canonical exact rational string (`"p"` or `"p/q"`).
    pub fn parse(raw: &str) -> Result<Self, GymContractError> {
        if raw.is_empty() || raw.len() > 256 {
            return Err(GymContractError::InvalidRational(raw.to_owned()));
        }
        if let Some((num_s, den_s)) = raw.split_once('/') {
            if den_s.contains('/') {
                return Err(GymContractError::InvalidRational(raw.to_owned()));
            }
            validate_signed_int_token(num_s)
                .map_err(|()| GymContractError::InvalidRational(raw.to_owned()))?;
            validate_pos_int_token(den_s)
                .map_err(|()| GymContractError::InvalidRational(raw.to_owned()))?;
            if num_s == "0" || den_s == "1" {
                // Canonical form omits `/1` and writes zero as `"0"`.
                return Err(GymContractError::InvalidRational(raw.to_owned()));
            }
            if let (Ok(n), Ok(d)) = (num_s.parse::<i128>(), den_s.parse::<i128>())
                && gcd_u128(n.unsigned_abs(), d.unsigned_abs()) != 1
            {
                return Err(GymContractError::InvalidRational(raw.to_owned()));
            }
            Ok(Self(raw.to_owned()))
        } else {
            validate_signed_int_token(raw)
                .map_err(|()| GymContractError::InvalidRational(raw.to_owned()))?;
            Ok(Self(raw.to_owned()))
        }
    }

    /// Borrow the canonical exact string representation.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn validate_signed_int_token(s: &str) -> Result<(), ()> {
    if s.is_empty() || s == "-0" {
        return Err(());
    }
    let digits = s.strip_prefix('-').unwrap_or(s);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(());
    }
    if digits.len() > 1 && digits.starts_with('0') {
        return Err(());
    }
    Ok(())
}

fn validate_pos_int_token(s: &str) -> Result<(), ()> {
    if s.is_empty() || s == "0" || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(());
    }
    if s.starts_with('0') {
        return Err(());
    }
    Ok(())
}

const fn gcd_u128(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

impl fmt::Display for ExactRational {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for ExactRational {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for ExactRational {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct RationalVisitor;

        impl<'de> Visitor<'de> for RationalVisitor {
            type Value = ExactRational;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an exact integer or canonical rational string \"p\" / \"p/q\"")
            }

            fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E> {
                Ok(ExactRational::from_i64(v))
            }

            fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E> {
                Ok(ExactRational(v.to_string()))
            }

            fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                ExactRational::parse(v).map_err(E::custom)
            }
        }

        deserializer.deserialize_any(RationalVisitor)
    }
}

fn validate_id(
    kind: &'static str,
    raw: String,
    max_len: usize,
) -> Result<String, GymContractError> {
    if raw.is_empty()
        || raw.len() > max_len
        || raw.chars().any(|c| c.is_control())
        || raw.trim() != raw
    {
        return Err(GymContractError::InvalidIdentifier { kind, value: raw });
    }
    Ok(raw)
}

macro_rules! define_id_newtype {
    ($(#[$meta:meta])* $name:ident, $kind:literal, $max_len:expr) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, JsonSchema)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn parse(raw: impl Into<String>) -> Result<Self, GymContractError> {
                validate_id($kind, raw.into(), $max_len).map(Self)
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl Serialize for $name {
            fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
            where
                S: Serializer,
            {
                serializer.serialize_str(&self.0)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let s = String::deserialize(deserializer)?;
                Self::parse(s).map_err(de::Error::custom)
            }
        }
    };
}

define_id_newtype!(/// Opaque play session identifier (`gym_plays.play_id`).
    PlayId, "play_id", 128);
define_id_newtype!(/// Opaque desktop handle for a playable packet (never a filesystem path or teacher SHA).
    PacketHandle, "packet_handle", 128);
define_id_newtype!(/// Immutable packet identifier inside `ReaderPacket` / `TeacherPacket`.
    PacketId, "packet_id", 128);
define_id_newtype!(/// Item identifier within a contrast group / packet.
    ItemId, "item_id", 64);
define_id_newtype!(/// Candidate contrast group identifier.
    GroupId, "group_id", 128);
define_id_newtype!(/// Teaching / review / hint block identifier.
    BlockId, "block_id", 128);
define_id_newtype!(/// Dynamic fact identifier bound to verified evidence.
    FactId, "fact_id", 128);
define_id_newtype!(/// Asynchronous gym run identifier.
    RunId, "run_id", 128);
define_id_newtype!(/// Frozen research material bundle identifier.
    BundleId, "bundle_id", 128);
define_id_newtype!(/// Client-generated idempotency key for mutating commands.
    RequestId, "request_id", 128);
define_id_newtype!(/// Trusted generator or declarative recipe reference.
    GeneratorRef, "generator_ref", 160);
define_id_newtype!(/// Staged research proposal identifier.
    StageId, "stage_id", 128);
define_id_newtype!(/// Mother-structure family identifier for Gate B.
    FamilyId, "family_id", 128);
define_id_newtype!(/// Workspace / learner scope identifier.
    ScopeId, "scope_id", 128);
