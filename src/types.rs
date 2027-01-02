// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Domain types and Yandex Cloud Search API v2 protobuf/JSON wire mappings.

use std::collections::HashSet;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::WordstatError;

/// Device bucket filter supported by Wordstat Search API v2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Device {
    /// All devices combined.
    All,
    /// Desktop computers.
    Desktop,
    /// Smartphones.
    Phone,
    /// Tablets.
    Tablet,
}

impl Device {
    /// Wire enum string expected by `/v2/wordstat/*`.
    #[must_use]
    pub const fn wire_value(self) -> &'static str {
        match self {
            Self::All => "DEVICE_ALL",
            Self::Desktop => "DEVICE_DESKTOP",
            Self::Phone => "DEVICE_PHONE",
            Self::Tablet => "DEVICE_TABLET",
        }
    }

    /// Normalized lowercase name.
    #[must_use]
    pub const fn short_name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Desktop => "desktop",
            Self::Phone => "phone",
            Self::Tablet => "tablet",
        }
    }
}

impl FromStr for Device {
    type Err = WordstatError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "all" | "device_all" => Ok(Self::All),
            "desktop" | "device_desktop" => Ok(Self::Desktop),
            "phone" | "device_phone" => Ok(Self::Phone),
            "tablet" | "device_tablet" => Ok(Self::Tablet),
            _ => Err(WordstatError::Validation(format!(
                "Неизвестное устройство '{s}'. Допустимо: all, desktop, phone, tablet"
            ))),
        }
    }
}

impl Serialize for Device {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.wire_value())
    }
}

impl<'de> Deserialize<'de> for Device {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// Validates and deduplicates device list per Search API v2 limit (`<= 3`).
pub fn validate_devices(devices: &[Device]) -> Result<Vec<Device>, WordstatError> {
    if devices.len() > 3 {
        return Err(WordstatError::Validation(
            "devices может содержать не более 3 элементов".to_owned(),
        ));
    }
    let mut seen = HashSet::with_capacity(devices.len());
    for d in devices {
        if !seen.insert(*d) {
            return Err(WordstatError::Validation(format!(
                "devices не должен содержать дубликатов ('{}')",
                d.short_name()
            )));
        }
    }
    Ok(devices.to_vec())
}

/// Time aggregation granularity for `/v2/wordstat/dynamics`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Period {
    /// Daily granularity (last 60 days max).
    Daily,
    /// Weekly granularity (Monday..Sunday).
    Weekly,
    /// Monthly granularity (1st..last day of month).
    Monthly,
}

impl Period {
    /// Wire enum string expected by `/v2/wordstat/dynamics`.
    #[must_use]
    pub const fn wire_value(self) -> &'static str {
        match self {
            Self::Daily => "PERIOD_DAILY",
            Self::Weekly => "PERIOD_WEEKLY",
            Self::Monthly => "PERIOD_MONTHLY",
        }
    }

    /// Normalized lowercase name.
    #[must_use]
    pub const fn short_name(self) -> &'static str {
        match self {
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
        }
    }
}

impl FromStr for Period {
    type Err = WordstatError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "daily" | "period_daily" => Ok(Self::Daily),
            "weekly" | "period_weekly" => Ok(Self::Weekly),
            "monthly" | "period_monthly" => Ok(Self::Monthly),
            _ => Err(WordstatError::Validation(format!(
                "Неизвестный период '{s}'. Допустимо: daily, weekly, monthly"
            ))),
        }
    }
}

impl Serialize for Period {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.wire_value())
    }
}

impl<'de> Deserialize<'de> for Period {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// Regional distribution grouping for `/v2/wordstat/regions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RegionMode {
    /// All regions and cities.
    #[default]
    All,
    /// Only cities.
    Cities,
    /// Only regions/federal subjects.
    Regions,
}

impl RegionMode {
    /// Wire enum string expected by `/v2/wordstat/regions`.
    #[must_use]
    pub const fn wire_value(self) -> &'static str {
        match self {
            Self::All => "REGION_ALL",
            Self::Cities => "REGION_CITIES",
            Self::Regions => "REGION_REGIONS",
        }
    }

    /// Normalized lowercase name.
    #[must_use]
    pub const fn short_name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Cities => "cities",
            Self::Regions => "regions",
        }
    }
}

impl FromStr for RegionMode {
    type Err = WordstatError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "all" | "region_all" => Ok(Self::All),
            "cities" | "region_cities" => Ok(Self::Cities),
            "regions" | "region_regions" => Ok(Self::Regions),
            _ => Err(WordstatError::Validation(format!(
                "Неизвестный regionMode '{s}'. Допустимо: all, cities, regions"
            ))),
        }
    }
}

impl Serialize for RegionMode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.wire_value())
    }
}

impl<'de> Deserialize<'de> for RegionMode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// Validates and normalizes JSON region IDs (accepts positive integer or decimal string, max 100).
pub fn parse_region_ids_json(values: &[serde_json::Value]) -> Result<Vec<String>, WordstatError> {
    if values.len() > 100 {
        return Err(WordstatError::Validation(
            "regions может содержать не более 100 ID".to_owned(),
        ));
    }
    let mut out = Vec::with_capacity(values.len());
    for val in values {
        match val {
            serde_json::Value::Number(n) => {
                let id = n.as_i64().ok_or_else(|| {
                    WordstatError::Validation(format!("ID региона должен быть целым числом: {val}"))
                })?;
                if id <= 0 {
                    return Err(WordstatError::Validation(format!(
                        "ID региона должен быть положительным: {id}"
                    )));
                }
                out.push(id.to_string());
            }
            serde_json::Value::String(s) => out.push(parse_region_id_str(s)?),
            _ => {
                return Err(WordstatError::Validation(format!(
                    "ID региона должен быть положительным числом или числовой строкой: {val}"
                )));
            }
        }
    }
    Ok(out)
}

/// Validates a single string region ID (`> 0` digits only).
pub fn parse_region_id_str(raw: &str) -> Result<String, WordstatError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return Err(WordstatError::Validation(format!(
            "Некорректный ID региона '{raw}': ожидаются только цифры"
        )));
    }
    let parsed: i64 = trimmed.parse().map_err(|_| {
        WordstatError::Validation(format!("ID региона вне диапазона int64: '{raw}'"))
    })?;
    if parsed <= 0 {
        return Err(WordstatError::Validation(format!(
            "ID региона должен быть > 0: '{raw}'"
        )));
    }
    Ok(parsed.to_string())
}

/// Deserializes proto3 JSON `int64` encoded as either a string or an integer.
pub fn de_i64_from_str_or_num<'de, D>(deserializer: D) -> Result<i64, D::Error>
where
    D: Deserializer<'de>,
{
    struct Visitor;
    impl serde::de::Visitor<'_> for Visitor {
        type Value = i64;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an integer or decimal string representing int64")
        }

        fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Self::Value, E> {
            Ok(v)
        }

        fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Self::Value, E> {
            i64::try_from(v).map_err(|_| E::custom("int64 overflow"))
        }

        fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Self::Value, E> {
            v.trim()
                .parse::<i64>()
                .map_err(|_| E::custom(format!("invalid int64 string '{v}'")))
        }
    }
    deserializer.deserialize_any(Visitor)
}

/// Deserializes optional proto3 `int64` defaulting to `0` when absent/null.
pub fn de_i64_default<'de, D>(deserializer: D) -> Result<i64, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    struct Wrapper(#[serde(deserialize_with = "de_i64_from_str_or_num")] i64);
    Option::<Wrapper>::deserialize(deserializer).map(|opt| opt.map_or(0, |w| w.0))
}

/// Supported Yandex Cloud Search API v2 Wordstat operations and official prices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationKind {
    /// `/v2/wordstat/topRequests` (0.02 ₽ = 2 kop).
    Top,
    /// `/v2/wordstat/dynamics` (0.02 ₽ = 2 kop).
    Dynamics,
    /// `/v2/wordstat/regions` (0.05 ₽ = 5 kop).
    Regions,
    /// `/v2/wordstat/getRegionsTree` (free = 0 kop).
    RegionsTree,
    /// Raw `/v2/wordstat/*` escape hatch (conservative estimate 5 kop unless tree).
    Raw,
}

impl OperationKind {
    /// Official Search API v2 estimated cost in kopecks per upstream request.
    #[must_use]
    pub const fn cost_kopecks(self) -> i64 {
        match self {
            Self::Top | Self::Dynamics => 2,
            Self::Regions | Self::Raw => 5,
            Self::RegionsTree => 0,
        }
    }

    /// Relative path under `api_base`.
    #[must_use]
    pub const fn endpoint_path(self) -> &'static str {
        match self {
            Self::Top => "v2/wordstat/topRequests",
            Self::Dynamics => "v2/wordstat/dynamics",
            Self::Regions => "v2/wordstat/regions",
            Self::RegionsTree => "v2/wordstat/getRegionsTree",
            Self::Raw => "v2/wordstat/raw",
        }
    }

    /// Proto RPC method name.
    #[must_use]
    pub const fn method_name(self) -> &'static str {
        match self {
            Self::Top => "GetTop",
            Self::Dynamics => "GetDynamics",
            Self::Regions => "GetRegionsDistribution",
            Self::RegionsTree => "GetRegionsTree",
            Self::Raw => "RawRequest",
        }
    }

    /// Returns true for paid API methods.
    #[must_use]
    pub const fn is_billed(self) -> bool {
        self.cost_kopecks() > 0
    }
}

/// Billing & cache provenance attached to responses.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BillingMeta {
    /// RPC method name.
    pub method: String,
    /// Estimated cost in kopecks (`0` on cache hit).
    pub cost_kopecks: i64,
    /// Estimated cost in rubles (`0.0` on cache hit).
    pub estimated_cost_rub: f64,
    /// True if served from local SQLite cache.
    pub cached: bool,
    /// Number of upstream API requests consumed (`0` on cache hit).
    pub api_calls: u32,
    /// UTC RFC3339 timestamp when the payload was fetched from API or stored in cache.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<String>,
}

impl BillingMeta {
    /// Builds metadata for a live or cached single operation.
    #[must_use]
    pub fn for_op(op: OperationKind, cached: bool) -> Self {
        let cost = if cached { 0 } else { op.cost_kopecks() };
        Self {
            method: op.method_name().to_owned(),
            cost_kopecks: cost,
            estimated_cost_rub: cost as f64 / 100.0,
            cached,
            api_calls: u32::from(!cached),
            fetched_at: None,
        }
    }

    /// Attaches a formatted UTC RFC3339 timestamp from Unix milliseconds.
    #[must_use]
    pub fn with_fetched_at_ms(mut self, unix_ms: i64) -> Self {
        self.fetched_at = jiff::Timestamp::from_millisecond(unix_ms)
            .ok()
            .map(|ts| ts.to_string());
        self
    }
}

/// Normalized input parameters for `topRequests`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopRequestsParams {
    /// Search phrase (1..=400 chars).
    pub phrase: String,
    /// Number of phrases (`1..=2000`, default `50`).
    pub num_phrases: u16,
    /// Optional positive region IDs (`<= 100`).
    pub region_ids: Vec<String>,
    /// Optional device buckets (`<= 3`).
    pub devices: Vec<Device>,
}

/// Single phrase and its impression count.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PhraseCount {
    /// Search query string.
    pub phrase: String,
    /// Monthly impression count.
    #[serde(deserialize_with = "de_i64_from_str_or_num")]
    pub count: i64,
}

/// Deserialized response from `/v2/wordstat/topRequests`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TopRequestsApiResponse {
    /// Total impressions across all matching queries.
    #[serde(default, deserialize_with = "de_i64_default")]
    pub total_count: i64,
    /// Popular queries containing the phrase.
    #[serde(default)]
    pub results: Vec<PhraseCount>,
    /// Semantically associated queries.
    #[serde(default)]
    pub associations: Vec<PhraseCount>,
}

/// Normalized input parameters for `dynamics`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynamicsParams {
    /// Search phrase (only `+` operator allowed by Yandex).
    pub phrase: String,
    /// Aggregation period.
    pub period: Period,
    /// Optional start date input (`RFC3339`, `YYYY-MM-DD`, or `-Nd/-Nw/-Nm`).
    pub from_date: Option<String>,
    /// Optional end date input.
    pub to_date: Option<String>,
    /// Automatically snap dates to period boundaries when true.
    pub auto_align_dates: bool,
    /// Optional positive region IDs.
    pub region_ids: Vec<String>,
    /// Optional device buckets.
    pub devices: Vec<Device>,
}

/// Single time-series bucket returned by `/v2/wordstat/dynamics`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DynamicsPoint {
    /// RFC3339 timestamp or `YYYY-MM-DD` label.
    pub date: String,
    /// Impression count for the period.
    #[serde(deserialize_with = "de_i64_from_str_or_num")]
    pub count: i64,
    /// Share of total Yandex queries during the period.
    #[serde(default)]
    pub share: f64,
}

/// Deserialized response from `/v2/wordstat/dynamics`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DynamicsApiResponse {
    /// Chronological data points.
    #[serde(default)]
    pub results: Vec<DynamicsPoint>,
}

/// Normalized input parameters for `regions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegionsParams {
    /// Search phrase.
    pub phrase: String,
    /// Grouping mode (`all`, `cities`, `regions`).
    pub region_mode: RegionMode,
    /// Optional device buckets (supported by proto, omitted by other MCP servers).
    pub devices: Vec<Device>,
}

/// Regional demand row returned by `/v2/wordstat/regions`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RegionDistributionRow {
    /// Region ID string (`"213"`, `"225"`, ...).
    pub region: String,
    /// Impression count over last 30 days.
    #[serde(deserialize_with = "de_i64_from_str_or_num")]
    pub count: i64,
    /// Share of all Yandex queries in this region.
    #[serde(default)]
    pub share: f64,
    /// Affinity index (`>100` means higher relative interest than country average).
    #[serde(default)]
    pub affinity_index: f64,
}

/// Deserialized response from `/v2/wordstat/regions`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RegionsApiResponse {
    /// Distribution entries.
    #[serde(default)]
    pub results: Vec<RegionDistributionRow>,
}

/// Hierarchical node in `/v2/wordstat/getRegionsTree`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RegionNode {
    /// Region ID.
    pub id: String,
    /// Region display name.
    pub label: String,
    /// Optional child regions.
    #[serde(default)]
    pub children: Vec<Self>,
}

/// Deserialized response from `/v2/wordstat/getRegionsTree`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RegionTreeApiResponse {
    /// Top-level region tree nodes.
    #[serde(default)]
    pub regions: Vec<RegionNode>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_device_period_and_region_mode_case_insensitively() {
        assert_eq!("desktop".parse::<Device>().expect("d"), Device::Desktop);
        assert_eq!("DEVICE_PHONE".parse::<Device>().expect("p"), Device::Phone);
        assert_eq!(Device::Tablet.wire_value(), "DEVICE_TABLET");
        assert!("invalid".parse::<Device>().is_err());

        assert_eq!("weekly".parse::<Period>().expect("w"), Period::Weekly);
        assert_eq!(
            "PERIOD_MONTHLY".parse::<Period>().expect("m"),
            Period::Monthly
        );
        assert!("hourly".parse::<Period>().is_err());

        assert_eq!(
            "cities".parse::<RegionMode>().expect("c"),
            RegionMode::Cities
        );
        assert_eq!(
            "REGION_REGIONS".parse::<RegionMode>().expect("r"),
            RegionMode::Regions
        );
        assert!("zip".parse::<RegionMode>().is_err());
    }

    #[test]
    fn validates_devices_limits_and_uniqueness() {
        assert!(validate_devices(&[Device::Desktop, Device::Phone]).is_ok());
        assert!(validate_devices(&[Device::Desktop, Device::Desktop]).is_err());
        assert!(
            validate_devices(&[Device::All, Device::Desktop, Device::Phone, Device::Tablet])
                .is_err()
        );
    }

    #[test]
    fn parses_proto3_int64_as_string_or_integer() {
        let from_str: PhraseCount =
            serde_json::from_value(json!({"phrase": "тест", "count": "9876543210"})).expect("str");
        assert_eq!(from_str.count, 9_876_543_210);

        let from_num: PhraseCount =
            serde_json::from_value(json!({"phrase": "тест", "count": 42})).expect("num");
        assert_eq!(from_num.count, 42);

        let top: TopRequestsApiResponse = serde_json::from_value(json!({
            "totalCount": "1000",
            "results": [{"phrase": "a", "count": "500"}],
            "associations": []
        }))
        .expect("top");
        assert_eq!(top.total_count, 1000);
    }

    #[test]
    fn parses_region_ids_strictly() {
        let ids = parse_region_ids_json(&[json!(213), json!("2")]).expect("ids");
        assert_eq!(ids, vec!["213", "2"]);
        assert!(parse_region_ids_json(&[json!(0)]).is_err());
        assert!(parse_region_ids_json(&[json!(-5)]).is_err());
        assert!(parse_region_ids_json(&[json!(true)]).is_err());
        assert!(parse_region_ids_json(&[json!("abc")]).is_err());
        assert!(parse_region_ids_json(&vec![json!(1); 101]).is_err());
    }

    #[test]
    fn roundtrips_enums_operations_and_edge_deserialization() {
        for d in [Device::All, Device::Desktop, Device::Phone, Device::Tablet] {
            let s = serde_json::to_string(&d).expect("ser d");
            let back: Device = serde_json::from_str(&s).expect("de d");
            assert_eq!(back, d);
            assert!(!d.short_name().is_empty());
        }
        for p in [Period::Daily, Period::Weekly, Period::Monthly] {
            let s = serde_json::to_string(&p).expect("ser p");
            let back: Period = serde_json::from_str(&s).expect("de p");
            assert_eq!(back, p);
            assert!(!p.short_name().is_empty());
        }
        for r in [RegionMode::All, RegionMode::Cities, RegionMode::Regions] {
            let s = serde_json::to_string(&r).expect("ser r");
            let back: RegionMode = serde_json::from_str(&s).expect("de r");
            assert_eq!(back, r);
            assert!(!r.short_name().is_empty());
        }

        assert_eq!(OperationKind::Raw.endpoint_path(), "v2/wordstat/raw");
        assert_eq!(OperationKind::Raw.method_name(), "RawRequest");
        assert_eq!(OperationKind::RegionsTree.cost_kopecks(), 0);
        assert!(!OperationKind::RegionsTree.is_billed());
        assert_eq!(BillingMeta::for_op(OperationKind::Top, true).api_calls, 0);

        assert!(parse_region_id_str("").is_err());
        assert!(parse_region_id_str("0").is_err());
        assert!(parse_region_id_str("9999999999999999999999999").is_err());

        let missing: TopRequestsApiResponse = serde_json::from_value(json!({})).expect("default");
        assert_eq!(missing.total_count, 0);
        assert!(
            serde_json::from_value::<PhraseCount>(json!({"phrase": "x", "count": "bad"})).is_err()
        );
        assert!(
            serde_json::from_value::<PhraseCount>(json!({"phrase": "x", "count": 1.5})).is_err()
        );
    }
}
