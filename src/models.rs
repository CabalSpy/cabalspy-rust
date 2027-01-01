//! Chains, wallet types and response models.
//!
//! Every response field is optional and defaulted. The API returns `null` in many
//! places, and adds fields over time; deserialization must never fail because of
//! that. Anything not modelled here is kept in the `extra` map on the larger
//! structs, so nothing is silently dropped.
//!
//! Two conventions worth knowing:
//!
//! 1. Timestamps inside `data` are not RFC 3339. They arrive as
//!    `"YYYY-MM-DD HH:MM:SS"` with no offset, and are UTC. Only `meta.timestamp`
//!    carries a `Z`. They are kept as `String` here so no timezone assumption is
//!    baked in; see [`crate::parse_api_timestamp`].
//! 2. `realized_pnl` is `total_sell - total_buy`. A wallet that bought and has
//!    not sold reports its whole investment as a loss and `-100` percent. Check
//!    `still_holding` before showing it to a user.

use std::collections::HashMap;
use std::fmt;

use serde::{Deserialize, Serialize};

// ── enums ────────────────────────────────────────────────────────────────────

/// A supported blockchain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Chain {
    Solana,
    Bnb,
    Base,
    Eth,
    /// Robinhood Chain, Robinhood's Ethereum L2 on the Arbitrum Orbit stack.
    Rh,
    /// Elysium, the Hyperliquid L2 (EVM, gas token HYPE).
    Elysium,
}

/// Every chain this crate knows about.
pub const CHAINS: [Chain; 6] = [Chain::Solana, Chain::Bnb, Chain::Base, Chain::Eth, Chain::Rh, Chain::Elysium];

impl Chain {
    pub fn as_str(self) -> &'static str {
        match self {
            Chain::Solana => "solana",
            Chain::Bnb => "bnb",
            Chain::Base => "base",
            Chain::Eth => "eth",
            Chain::Rh => "rh",
            Chain::Elysium => "elysium",
        }
    }

    /// The wallet types this chain actually has.
    pub fn wallet_types(self) -> &'static [WalletType] {
        match self {
            Chain::Solana => &[WalletType::Kol, WalletType::Smart, WalletType::Whale],
            Chain::Bnb | Chain::Base | Chain::Eth | Chain::Rh | Chain::Elysium => &[WalletType::Kol, WalletType::Smart],
        }
    }

    /// True when this chain has that wallet type.
    pub fn supports(self, wallet_type: WalletType) -> bool {
        self.wallet_types().contains(&wallet_type)
    }

    /// The chain's native currency.
    pub fn currency(self) -> &'static str {
        match self {
            Chain::Solana => "SOL",
            Chain::Bnb => "BNB",
            Chain::Base | Chain::Eth | Chain::Rh => "ETH",
            Chain::Elysium => "HYPE",
        }
    }

    /// Whether the REST API returns market cap and price here. True on every
    /// chain: [`crate::Tokens::stats`] and [`crate::Tokens::holders`] fill them
    /// everywhere. For unrealized PnL see [`Chain::has_rest_unrealized_pnl`].
    pub fn has_rest_marketcap(self) -> bool {
        true
    }

    /// Whether the REST API returns the live position fields here: unrealized
    /// PnL, remaining value and entry market cap. Solana only, `None` elsewhere.
    /// The websocket gateway is different: it sends them on every chain.
    pub fn has_rest_unrealized_pnl(self) -> bool {
        matches!(self, Chain::Solana)
    }

    /// Whether this chain has curated calls. True for Solana, BNB Chain,
    /// Ethereum and Robinhood Chain.
    pub fn has_calls(self) -> bool {
        CALL_CHAINS.contains(&self)
    }

    /// Whether [`crate::Tokens::almost_bonded`] covers this chain. True for
    /// Solana, BNB Chain and Robinhood Chain.
    pub fn has_almost_bonded(self) -> bool {
        ALMOST_BONDED_CHAINS.contains(&self)
    }

    /// Whether the deployer endpoints and the deployer stream cover this chain.
    /// True for Solana, BNB Chain, Base, Ethereum and Robinhood Chain.
    pub fn has_deployers(self) -> bool {
        DEPLOYER_CHAINS.contains(&self)
    }

    /// Whether the sniper endpoints, stream and webhooks cover this chain.
    /// True for every chain except Elysium.
    pub fn has_snipers(self) -> bool {
        crate::snipers::SNIPER_CHAINS.contains(&self)
    }
}

/// The chains the deployer endpoints and the deployer stream cover.
pub const DEPLOYER_CHAINS: [Chain; 5] = [Chain::Solana, Chain::Bnb, Chain::Base, Chain::Eth, Chain::Rh];

/// The chains with curated calls.
pub const CALL_CHAINS: [Chain; 4] = [Chain::Solana, Chain::Bnb, Chain::Eth, Chain::Rh];

/// The chains whose launchpads have a bonding curve that can be followed.
pub const ALMOST_BONDED_CHAINS: [Chain; 3] = [Chain::Solana, Chain::Bnb, Chain::Rh];

impl fmt::Display for Chain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The kind of wallet a label describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WalletType {
    /// Key Opinion Leader: a trader whose calls move markets.
    Kol,
    /// Smart money: identified by track record rather than reach.
    Smart,
    /// Whale. Solana only.
    Whale,
}

impl WalletType {
    pub fn as_str(self) -> &'static str {
        match self {
            WalletType::Kol => "kol",
            WalletType::Smart => "smart",
            WalletType::Whale => "whale",
        }
    }
}

impl fmt::Display for WalletType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A statistics window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Period {
    #[serde(rename = "6h")]
    H6,
    #[serde(rename = "1d")]
    D1,
    #[serde(rename = "7d")]
    D7,
    #[serde(rename = "30d")]
    D30,
}

impl Period {
    pub fn as_str(self) -> &'static str {
        match self {
            Period::H6 => "6h",
            Period::D1 => "1d",
            Period::D7 => "7d",
            Period::D30 => "30d",
        }
    }
}

impl fmt::Display for Period {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Which kind of signal to return.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SignalMode {
    Cluster,
    Entry,
    Exit,
}

impl SignalMode {
    pub fn as_str(self) -> &'static str {
        match self {
            SignalMode::Cluster => "cluster",
            SignalMode::Entry => "entry",
            SignalMode::Exit => "exit",
        }
    }
}

/// Which analytics view to return.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnalyticsMode {
    VolumeTrend,
    MostTraded,
    WinRate,
    TopPerformers,
}

impl AnalyticsMode {
    pub fn as_str(self) -> &'static str {
        match self {
            AnalyticsMode::VolumeTrend => "volume_trend",
            AnalyticsMode::MostTraded => "most_traded",
            AnalyticsMode::WinRate => "win_rate",
            AnalyticsMode::TopPerformers => "top_performers",
        }
    }
}

/// A tier of the curated calls. `Big` and `Whale` exist on Solana only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CallTier {
    /// "Gambles"
    Gamble,
    /// "Moderate Gamble"
    Moderate,
    /// "Good Token"
    Good,
    /// "Big Token"
    Big,
    /// "Whales Call"
    Whale,
}

impl CallTier {
    pub fn as_str(self) -> &'static str {
        match self {
            CallTier::Gamble => "gamble",
            CallTier::Moderate => "moderate",
            CallTier::Good => "good",
            CallTier::Big => "big",
            CallTier::Whale => "whale",
        }
    }
}

impl fmt::Display for CallTier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The window of [`crate::Calls::stats`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CallStatsPeriod {
    #[serde(rename = "1d")]
    D1,
    #[serde(rename = "7d")]
    D7,
    #[serde(rename = "30d")]
    D30,
    #[serde(rename = "90d")]
    D90,
}

impl CallStatsPeriod {
    pub fn as_str(self) -> &'static str {
        match self {
            CallStatsPeriod::D1 => "1d",
            CallStatsPeriod::D7 => "7d",
            CallStatsPeriod::D30 => "30d",
            CallStatsPeriod::D90 => "90d",
        }
    }
}

impl fmt::Display for CallStatsPeriod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Reads `null` as the type's default instead of failing.
pub(crate) fn null_as_default<'de, D, T>(deserializer: D) -> std::result::Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

// ── envelope ─────────────────────────────────────────────────────────────────

/// Metadata attached to every successful response.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct ResponseMeta {
    #[serde(default)]
    pub request_id: String,
    #[serde(default)]
    pub cached: bool,
    #[serde(default)]
    pub cache_age_seconds: i64,
    #[serde(default)]
    pub version: String,
    /// RFC 3339 with a `Z` suffix, unlike the timestamps inside `data`.
    #[serde(default)]
    pub timestamp: String,
}

/// Cursor pagination block.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct Pagination {
    #[serde(default)]
    pub limit: i64,
    /// 0 when the server reports no total (`null`, for example `/v1/calls` with a tier filter).
    #[serde(default, deserialize_with = "null_as_default")]
    pub total: i64,
    #[serde(default)]
    pub has_more: bool,
    #[serde(default)]
    pub next_cursor: Option<String>,
}

/// A full response: the payload plus pagination, meta and rate limit headers.
#[derive(Debug, Clone)]
pub struct Envelope<T> {
    pub data: T,
    pub pagination: Option<Pagination>,
    pub meta: ResponseMeta,
    pub rate_limit: crate::error::RateLimit,
    pub status: u16,
    /// Set when the request ran on the public demo key. See [`DemoInfo`].
    pub demo: Option<DemoInfo>,
}

/// The top-level `demo` object the API adds to every response made with the
/// public demo key.
///
/// Demo data is delayed by 15 minutes and capped at 5 rows per list, and the
/// key allows 20 requests per IP per UTC day. `remaining_today` tells you how
/// many are left; the `X-Demo-Remaining` header fills it in if the body lacks it.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DemoInfo {
    #[serde(default)]
    pub notice: Option<String>,
    #[serde(default)]
    pub remaining_today: Option<u64>,
    #[serde(default)]
    pub upgrade: Option<DemoUpgrade>,
}

/// Where to go once the demo is no longer enough.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DemoUpgrade {
    /// Free test key with 1,000 realtime requests per month.
    #[serde(default)]
    pub test_key: Option<String>,
    /// Pay per call with x402, no account needed.
    #[serde(default)]
    pub pay_per_call: Option<String>,
    #[serde(default)]
    pub docs: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct RawEnvelope<T> {
    pub data: T,
    #[serde(default)]
    pub pagination: Option<Pagination>,
    #[serde(default)]
    pub meta: ResponseMeta,
    /// Kept loose: error bodies send `"demo": true`, success bodies an object.
    #[serde(default)]
    pub demo: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct RawError {
    #[serde(default)]
    pub error: crate::error::ApiErrorBody,
    /// Sent alongside `demo_limit_reached`.
    #[serde(default)]
    pub upgrade: Option<serde_json::Value>,
}

// ── shared models ────────────────────────────────────────────────────────────

/// A labeled wallet's public identity.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct WalletProfile {
    #[serde(default)]
    pub wallet_address: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub image_url: Option<String>,
    #[serde(default)]
    pub twitter: Option<String>,
    #[serde(default)]
    pub telegram: Option<String>,
    #[serde(default)]
    pub copytrade_link: Option<String>,
    #[serde(default, rename = "type")]
    pub wallet_type: Option<WalletType>,
    #[serde(default)]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Token block as returned by the token endpoints.
///
/// `market_cap_usd`, `price_usd` and `sol_price_usd` are only populated where the
/// endpoint passes the native price into its market cap builder. `tokens/holders`
/// does; `tokens/stats` and `tokens/transactions` do not, so those come back
/// `None` there even on Solana.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct TokenBlock {
    #[serde(default)]
    pub mint: Option<String>,
    #[serde(default)]
    pub token_name: Option<String>,
    #[serde(default)]
    pub token_supply: Option<f64>,
    #[serde(default)]
    pub token_decimals: Option<i64>,
    #[serde(default)]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub market_cap: Option<f64>,
    #[serde(default)]
    pub market_cap_usd: Option<f64>,
    #[serde(default)]
    pub market_cap_currency: Option<String>,
    #[serde(default)]
    pub price: Option<f64>,
    #[serde(default)]
    pub price_usd: Option<f64>,
    #[serde(default)]
    pub sol_price_usd: Option<f64>,
    #[serde(default)]
    pub pool: Option<String>,
    #[serde(default)]
    pub on_curve: Option<bool>,
    #[serde(default)]
    pub bonding_curve_progress: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

// ── wallets/tracker ──────────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PeriodStats {
    #[serde(default)]
    pub period: Option<String>,
    #[serde(default)]
    pub buy_txn: Option<i64>,
    #[serde(default)]
    pub sell_txn: Option<i64>,
    #[serde(default)]
    pub total_buy: Option<f64>,
    #[serde(default)]
    pub total_buy_usd: Option<f64>,
    #[serde(default)]
    pub total_sell: Option<f64>,
    #[serde(default)]
    pub total_sell_usd: Option<f64>,
    #[serde(default)]
    pub volume: Option<f64>,
    #[serde(default)]
    pub volume_usd: Option<f64>,
    /// `total_sell - total_buy`. See the note at the top of this module.
    #[serde(default)]
    pub realized_pnl: Option<f64>,
    #[serde(default)]
    pub realized_pnl_usd: Option<f64>,
    #[serde(default)]
    pub realized_pnl_percentage: Option<f64>,
    #[serde(default)]
    pub win_count: Option<i64>,
    #[serde(default)]
    pub loss_count: Option<i64>,
    #[serde(default)]
    pub best_trade_pnl: Option<f64>,
    #[serde(default)]
    pub worst_trade_pnl: Option<f64>,
    #[serde(default)]
    pub largest_buy: Option<f64>,
    #[serde(default)]
    pub avg_hold_time_minutes: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct WinRateDistribution {
    #[serde(default)]
    pub below_zero: Option<i64>,
    #[serde(default)]
    pub above_zero_to_100: Option<i64>,
    #[serde(default)]
    pub above_100_to_500: Option<i64>,
    #[serde(default)]
    pub above_500: Option<i64>,
    #[serde(default)]
    pub closed_count: Option<i64>,
    #[serde(default)]
    pub win_count: Option<i64>,
    #[serde(default)]
    pub win_rate_percentage: Option<f64>,
}

/// A summary object, not a list, despite the plural name on the wire.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct ActiveTokensSummary {
    #[serde(default)]
    pub active_tokens_count: Option<i64>,
    #[serde(default)]
    pub still_holding_count: Option<i64>,
    #[serde(default)]
    pub avg_position_size: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct WalletTracker {
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default)]
    pub profile: WalletProfile,
    #[serde(default)]
    pub period_stats: PeriodStats,
    #[serde(default)]
    pub period_active_tokens: ActiveTokensSummary,
    #[serde(default)]
    pub period_win_rate_distribution: WinRateDistribution,
    #[serde(default)]
    pub period_history_tokens: Vec<serde_json::Value>,
    #[serde(default)]
    pub period_realized_pnl_chart: Vec<serde_json::Value>,
    #[serde(default)]
    pub period_trades: Vec<serde_json::Value>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

// ── tokens/stats ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize, Default)]
pub struct TotalHolders {
    #[serde(default)]
    pub kol_count: Option<i64>,
    #[serde(default)]
    pub smart_count: Option<i64>,
    #[serde(default)]
    pub whale_count: Option<i64>,
    #[serde(default)]
    pub still_holding_count: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct TotalHoldings {
    #[serde(default)]
    pub token_amount: Option<f64>,
    #[serde(default)]
    pub token_amount_peak: Option<f64>,
    #[serde(default)]
    pub supply_pct: Option<f64>,
    #[serde(default)]
    pub supply_pct_peak: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct TraderHoldings {
    #[serde(default)]
    pub token_amount: Option<f64>,
    #[serde(default)]
    pub token_amount_peak: Option<f64>,
    #[serde(default)]
    pub supply_pct: Option<f64>,
    #[serde(default)]
    pub supply_pct_peak: Option<f64>,
    #[serde(default)]
    pub bag_pct: Option<f64>,
    #[serde(default)]
    pub still_holding: Option<bool>,
    /// Frozen at the first buy and never recomputed.
    #[serde(default)]
    pub entry_market_cap: Option<f64>,
    #[serde(default)]
    pub entry_market_cap_usd: Option<f64>,
    #[serde(default)]
    pub unrealized_pnl_sol: Option<f64>,
    #[serde(default)]
    pub unrealized_pnl_usd: Option<f64>,
    #[serde(default)]
    pub unrealized_pnl_pct: Option<f64>,
    #[serde(default)]
    pub remaining_sol: Option<f64>,
    #[serde(default)]
    pub remaining_usd: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct TraderStats {
    #[serde(default)]
    pub buy: Option<f64>,
    #[serde(default)]
    pub buy_usd: Option<f64>,
    #[serde(default)]
    pub buy_count: Option<i64>,
    #[serde(default)]
    pub buy_tokens: Option<f64>,
    #[serde(default)]
    pub sell: Option<f64>,
    #[serde(default)]
    pub sell_usd: Option<f64>,
    #[serde(default)]
    pub sell_count: Option<i64>,
    #[serde(default)]
    pub sell_tokens: Option<f64>,
    #[serde(default)]
    pub avg_buy_price: Option<f64>,
    /// `total_sell - total_buy`. See the note at the top of this module.
    #[serde(default)]
    pub realized_pnl: Option<f64>,
    #[serde(default)]
    pub realized_pnl_usd: Option<f64>,
    #[serde(default)]
    pub realized_pnl_percentage: Option<f64>,
    /// `"YYYY-MM-DD HH:MM:SS"`, UTC without a marker.
    #[serde(default)]
    pub first_trade_at: Option<String>,
    #[serde(default)]
    pub last_trade_at: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct TokenTrader {
    #[serde(default)]
    pub profile: WalletProfile,
    #[serde(default)]
    pub trader_holdings: TraderHoldings,
    #[serde(default)]
    pub trader_stats: TraderStats,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct TokenStats {
    #[serde(default)]
    pub token: TokenBlock,
    #[serde(default)]
    pub total_holders: TotalHolders,
    #[serde(default)]
    pub total_holdings: TotalHoldings,
    #[serde(default)]
    pub total_statistics: HashMap<String, serde_json::Value>,
    #[serde(default)]
    pub traders: Vec<TokenTrader>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

// ── signals ──────────────────────────────────────────────────────────────────

/// Token block on the signals endpoint. Carries no market cap at all.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SignalTokenBlock {
    #[serde(default)]
    pub mint: Option<String>,
    #[serde(default)]
    pub token_name: Option<String>,
    #[serde(default)]
    pub token_supply: Option<f64>,
    #[serde(default)]
    pub token_decimals: Option<i64>,
    #[serde(default)]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct SignalWallet {
    #[serde(default)]
    pub profile: WalletProfile,
    #[serde(default)]
    pub bought_at: Option<String>,
    #[serde(default)]
    pub is_active: Option<bool>,
    #[serde(default)]
    pub still_holding: Option<bool>,
    #[serde(default)]
    pub buy_txn: Option<i64>,
    #[serde(default)]
    pub sell_txn: Option<i64>,
    #[serde(default)]
    pub held_tokens: Option<f64>,
    #[serde(default)]
    pub held_tokens_peak: Option<f64>,
    #[serde(default)]
    pub bag_pct: Option<f64>,
    #[serde(default)]
    pub supply_pct: Option<f64>,
    #[serde(default)]
    pub total_buy: Option<f64>,
    #[serde(default)]
    pub total_buy_usd: Option<f64>,
    #[serde(default)]
    pub total_sell: Option<f64>,
    #[serde(default)]
    pub total_sell_usd: Option<f64>,
    /// `total_sell - total_buy`. See the note at the top of this module.
    #[serde(default)]
    pub realized_pnl: Option<f64>,
    #[serde(default)]
    pub realized_pnl_usd: Option<f64>,
    #[serde(default)]
    pub realized_pnl_percentage: Option<f64>,
    #[serde(default)]
    pub window_buy_txn: Option<i64>,
    #[serde(default)]
    pub window_invested: Option<f64>,
    #[serde(default)]
    pub window_invested_usd: Option<f64>,
    #[serde(default)]
    pub window_tokens_bought: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct SignalWindow {
    #[serde(default)]
    pub hours: Option<f64>,
    #[serde(default)]
    pub wallet_count: Option<i64>,
    #[serde(default)]
    pub first_buy_at: Option<String>,
    #[serde(default)]
    pub latest_buy_at: Option<String>,
    #[serde(default)]
    pub time_span_minutes: Option<f64>,
    #[serde(default)]
    pub total_invested: Option<f64>,
    #[serde(default)]
    pub total_invested_usd: Option<f64>,
    #[serde(default)]
    pub avg_invested: Option<f64>,
    #[serde(default)]
    pub avg_invested_usd: Option<f64>,
    #[serde(default)]
    pub total_tokens_bought: Option<f64>,
    #[serde(default)]
    pub supply_pct_bought: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct Signal {
    #[serde(default)]
    pub signal_type: Option<String>,
    #[serde(default)]
    pub signal_strength: Option<String>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub token: SignalTokenBlock,
    #[serde(default)]
    pub token_stats: HashMap<String, serde_json::Value>,
    #[serde(default)]
    pub wallets: Vec<SignalWallet>,
    #[serde(default)]
    pub window: SignalWindow,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct SignalsResponse {
    #[serde(default)]
    pub blockchain: Option<Chain>,
    #[serde(default, rename = "type")]
    pub wallet_type: Option<WalletType>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub signals: Vec<Signal>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

// ── feed ─────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize, Default)]
pub struct HoldingsAfter {
    #[serde(default)]
    pub token_amount: Option<f64>,
    #[serde(default)]
    pub token_amount_peak: Option<f64>,
    #[serde(default)]
    pub supply_pct: Option<f64>,
    #[serde(default)]
    pub supply_pct_peak: Option<f64>,
    #[serde(default)]
    pub bag_pct: Option<f64>,
    #[serde(default)]
    pub still_holding: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct FeedTransaction {
    #[serde(default)]
    pub tx_signature: Option<String>,
    #[serde(default)]
    pub mint: Option<String>,
    #[serde(default)]
    pub token_name: Option<String>,
    #[serde(default)]
    pub transaction_type: Option<String>,
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub value_usd: Option<f64>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub token_amount: Option<f64>,
    #[serde(default)]
    pub price_per_token: Option<f64>,
    #[serde(default)]
    pub price_per_token_usd: Option<f64>,
    /// `trade`. This and the next seven fields are `None` for trades recorded before they were introduced.
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub subcategory: Option<String>,
    /// What was paid with or paid out: SOL, USDC, a token address, or MIXED.
    #[serde(default)]
    pub paid_with: Option<String>,
    #[serde(default)]
    pub paid_amount: Option<f64>,
    /// Fees are in native currency.
    #[serde(default)]
    pub network_fee: Option<f64>,
    #[serde(default)]
    pub tip: Option<f64>,
    #[serde(default)]
    pub platform_fee: Option<f64>,
    #[serde(default)]
    pub value_without_fees: Option<f64>,
    /// `"YYYY-MM-DD HH:MM:SS"`, UTC without a marker.
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub profile: WalletProfile,
    #[serde(default)]
    pub holdings_after: HoldingsAfter,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// A kind of wallet move that is not a trade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveCategory {
    /// One token for another, a stablecoin for the native coin, wrapping.
    Swap,
    /// Coins or tokens received from or sent to another address.
    Transfer,
    /// Liquidity added to or taken from a pool.
    Liquidity,
    /// Claims, burns, NFTs, airdrops, contract calls. Contains a lot of unwanted tokens.
    Other,
}

impl MoveCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            MoveCategory::Swap => "swap",
            MoveCategory::Transfer => "transfer",
            MoveCategory::Liquidity => "liquidity",
            MoveCategory::Other => "other",
        }
    }
}

impl fmt::Display for MoveCategory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One swap, transfer, liquidity move or other move of a tracked wallet.
///
/// For a swap `mint` is the token received and `from_mint` the one given away. For a
/// transfer `counterparty` is the other address. `mint` is `None` for the native coin.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct Movement {
    /// The stream calls this field `signature`.
    #[serde(default, alias = "signature")]
    pub tx_signature: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub category: Option<MoveCategory>,
    #[serde(default)]
    pub subcategory: Option<String>,
    #[serde(default)]
    pub side: Option<String>,
    #[serde(default)]
    pub mint: Option<String>,
    #[serde(default)]
    pub token_symbol: Option<String>,
    #[serde(default)]
    pub token_amount: Option<f64>,
    #[serde(default)]
    pub from_mint: Option<String>,
    #[serde(default)]
    pub from_amount: Option<f64>,
    #[serde(default)]
    pub counterparty: Option<String>,
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub value_usd: Option<f64>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub paid_with: Option<String>,
    #[serde(default)]
    pub paid_amount: Option<f64>,
    #[serde(default)]
    pub network_fee: Option<f64>,
    #[serde(default)]
    pub tip: Option<f64>,
    #[serde(default)]
    pub platform_fee: Option<f64>,
    #[serde(default)]
    pub value_without_fees: Option<f64>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub profile: WalletProfile,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Answer of the `movements` methods, newest first.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct MovementsList {
    #[serde(default)]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub category: Vec<String>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub count: Option<i64>,
    #[serde(default)]
    pub movements: Vec<Movement>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct TransactionsList {
    #[serde(default)]
    pub blockchain: Option<Chain>,
    #[serde(default, rename = "type")]
    pub wallet_type: Option<WalletType>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub count: Option<i64>,
    #[serde(default)]
    pub transactions: Vec<FeedTransaction>,
    #[serde(default)]
    pub time_window_seconds: Option<i64>,
    /// Present when a requested limit or time window was capped.
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct CountResponse {
    #[serde(default)]
    pub blockchain: Option<Chain>,
    #[serde(default, rename = "type")]
    pub wallet_type: Option<WalletType>,
    #[serde(default)]
    pub count: Option<i64>,
    #[serde(default)]
    pub wallet_count: Option<i64>,
    #[serde(default)]
    pub time_window_seconds: Option<i64>,
    #[serde(default)]
    pub mint: Option<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct VolumeResponse {
    #[serde(default)]
    pub blockchain: Option<Chain>,
    #[serde(default, rename = "type")]
    pub wallet_type: Option<WalletType>,
    #[serde(default)]
    pub volume: Option<f64>,
    #[serde(default)]
    pub volume_usd: Option<f64>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub time_window_seconds: Option<i64>,
    #[serde(default)]
    pub mint: Option<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

// ── bundle ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize, Default)]
pub struct BundlePosition {
    #[serde(default)]
    pub held: Option<f64>,
    #[serde(default)]
    pub peak: Option<f64>,
    #[serde(default)]
    pub bag_pct: Option<f64>,
    #[serde(default)]
    pub supply_pct: Option<f64>,
    #[serde(default)]
    pub invested: Option<f64>,
    #[serde(default)]
    pub invested_usd: Option<f64>,
    #[serde(default)]
    pub buy_txn: Option<i64>,
    #[serde(default)]
    pub sell_txn: Option<i64>,
    #[serde(default)]
    pub sold_value: Option<f64>,
    #[serde(default)]
    pub realized_pnl_sol: Option<f64>,
    #[serde(default)]
    pub realized_pnl_usd: Option<f64>,
    #[serde(default)]
    pub unrealized_pnl_sol: Option<f64>,
    #[serde(default)]
    pub unrealized_pnl_usd: Option<f64>,
    #[serde(default)]
    pub unrealized_pnl_pct: Option<f64>,
    #[serde(default)]
    pub remaining_sol: Option<f64>,
    #[serde(default)]
    pub remaining_usd: Option<f64>,
    #[serde(default)]
    pub entry_market_cap: Option<f64>,
    #[serde(default)]
    pub entry_market_cap_usd: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct BundleWallet {
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub is_kol: Option<bool>,
    #[serde(default)]
    pub transaction_type: Option<String>,
    #[serde(default)]
    pub signature: Option<String>,
    #[serde(default)]
    pub entry_source: Option<String>,
    #[serde(default)]
    pub profile: WalletProfile,
    #[serde(default)]
    pub position: BundlePosition,
    /// Side wallet evidence. Absent on the KOL wallet itself.
    #[serde(default)]
    pub fee_lamports: Option<i64>,
    #[serde(default)]
    pub block_index: Option<i64>,
    #[serde(default)]
    pub adjacent_to_kol: Option<bool>,
    #[serde(default)]
    pub same_fee: Option<bool>,
    #[serde(default)]
    pub occurrences: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct BundleEntry {
    #[serde(default)]
    pub bundle_id: Option<String>,
    #[serde(default)]
    pub kol_wallet: Option<String>,
    #[serde(default)]
    pub kol_profile: Option<WalletProfile>,
    /// How sure the detection is: `low`, `medium`, `high` or `verified`. A number
    /// is kept as text.
    #[serde(default, deserialize_with = "text_or_number")]
    pub confidence: Option<String>,
    #[serde(default)]
    pub jito_confirmed: Option<bool>,
    #[serde(default)]
    pub proof_type: Option<String>,
    #[serde(default)]
    pub slot: Option<i64>,
    #[serde(default)]
    pub wallet_count: Option<i64>,
    #[serde(default)]
    pub detected_at: Option<String>,
    #[serde(default)]
    pub bundle_wallets: Vec<BundleWallet>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct BundleResponse {
    #[serde(default)]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub token: TokenBlock,
    #[serde(default)]
    pub bundles: Vec<BundleEntry>,
}

// ── calls ────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize, Default)]
pub struct CallToken {
    #[serde(default)]
    pub mint: String,
    #[serde(default)]
    pub symbol: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub logo: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct CallWallet {
    #[serde(default)]
    pub address: String,
    /// `kol` or `smart`.
    #[serde(default, rename = "type")]
    pub wallet_type: Option<WalletType>,
    /// Profile name, empty when unknown.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub amount_native: Option<f64>,
    #[serde(default)]
    pub bought_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct CallTrigger {
    #[serde(default)]
    pub kol_count: Option<i64>,
    #[serde(default)]
    pub smart_count: Option<i64>,
    #[serde(default)]
    pub native_symbol: Option<String>,
    #[serde(default)]
    pub total_native: Option<f64>,
    /// Empty on Big Token calls, which carry counts only.
    #[serde(default)]
    pub wallets: Vec<CallWallet>,
}

/// How a call did over the 24 hours after it.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct CallPerformance {
    /// `pending` (younger than about two days), `ok`, `no_data` or `not_evaluated`.
    #[serde(default)]
    pub status: Option<String>,
    /// Highest price within 24 h after the call, divided by the price at the call.
    #[serde(default)]
    pub peak_multiple: Option<f64>,
    #[serde(default)]
    pub peak_market_cap: Option<f64>,
    #[serde(default)]
    pub minutes_to_peak: Option<i64>,
    /// Price 24 h after the call, divided by the price at the call.
    #[serde(default)]
    pub close_24h_multiple: Option<f64>,
    #[serde(default)]
    pub evaluated_at: Option<String>,
}

/// One curated call, the same as posted in the CabalSpy Discord.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct Call {
    /// Stable id, the same in REST and on the call stream.
    #[serde(default)]
    pub call_id: String,
    #[serde(default)]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub tier: Option<CallTier>,
    /// As shown in Discord, for example `"Moderate Gamble"`.
    #[serde(default)]
    pub tier_label: Option<String>,
    /// RFC 3339, UTC.
    #[serde(default)]
    pub called_at: Option<String>,
    #[serde(default)]
    pub token: CallToken,
    /// USD.
    #[serde(default)]
    pub market_cap_at_call: Option<f64>,
    #[serde(default)]
    pub trigger: CallTrigger,
    /// Trading and chart links. Solana calls include `terminal`, the CabalSpy Terminal page.
    #[serde(default)]
    pub links: HashMap<String, String>,
    #[serde(default)]
    pub performance: Option<CallPerformance>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// One block of [`CallStatsResponse`]: totals, a chain or a tier.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct CallStatsBlock {
    #[serde(default)]
    pub calls: i64,
    #[serde(default)]
    pub evaluated: i64,
    #[serde(default)]
    pub pending: i64,
    #[serde(default)]
    pub no_data: i64,
    #[serde(default)]
    pub not_evaluated: i64,
    /// Percent of evaluated calls per level (`"2x"`, `"5x"`, `"10x"`), `None` when nothing was evaluated.
    #[serde(default)]
    pub hit_rate: HashMap<String, Option<f64>>,
    #[serde(default)]
    pub median_peak_multiple: Option<f64>,
    #[serde(default)]
    pub median_minutes_to_peak: Option<f64>,
    /// Per tier, only inside `chains`.
    #[serde(default)]
    pub tiers: HashMap<String, CallStatsBlock>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct BestCall {
    #[serde(default)]
    pub call_id: String,
    #[serde(default)]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub tier: Option<CallTier>,
    #[serde(default)]
    pub symbol: Option<String>,
    #[serde(default)]
    pub mint: String,
    #[serde(default)]
    pub called_at: Option<String>,
    #[serde(default)]
    pub market_cap_at_call: Option<f64>,
    #[serde(default)]
    pub peak_multiple: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct CallStatsResponse {
    #[serde(default)]
    pub period: Option<String>,
    #[serde(default)]
    pub window: HashMap<String, String>,
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub totals: CallStatsBlock,
    #[serde(default)]
    pub chains: HashMap<String, CallStatsBlock>,
    #[serde(default)]
    pub best_calls: Vec<BestCall>,
}

// ── deployers ────────────────────────────────────────────────────────────────
//
// Timestamps on the deployer endpoints are ISO 8601 with a `Z`, unlike the rest
// of `data`. [`crate::parse_api_timestamp`] reads both.

/// Reads a value that may be `null`, missing or of a shape this crate does not
/// know (for example a tier added later) as `None` instead of failing.
pub(crate) fn lenient<'de, D, T>(deserializer: D) -> std::result::Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|v| serde_json::from_value(v).ok()))
}

/// Reads a list, leaving out entries this crate does not know.
pub(crate) fn lenient_vec<'de, D, T>(deserializer: D) -> std::result::Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let values = Option::<Vec<serde_json::Value>>::deserialize(deserializer)?.unwrap_or_default();
    Ok(values.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect())
}

/// Reads a text that may also arrive as a number.
fn text_or_number<'de, D>(deserializer: D) -> std::result::Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(match Option::<serde_json::Value>::deserialize(deserializer)? {
        Some(serde_json::Value::String(text)) => Some(text),
        Some(serde_json::Value::Number(number)) => Some(number.to_string()),
        _ => None,
    })
}

/// Reads a count that may arrive as `3`, `3.0` or `null`.
pub(crate) fn lenient_i64<'de, D>(deserializer: D) -> std::result::Result<Option<i64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))))
}

/// A deployer's tier, from the tokens they launched on a launchpad with a
/// bonding curve.
///
/// Ordered best first. `Elite` to `New` come from the bond history and exist on
/// Solana, BNB Chain and Robinhood Chain. On Base and Ethereum a deployer is
/// `Unrated` or `Rugger`. See
/// <https://docs.cabalspy.xyz/deployer-profile#deployer-tiers> for the rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeployerTier {
    /// 5 or more migrated, bond rate and recent bond rate (last 10) both at
    /// least 40%, not a single rug.
    Elite,
    /// 3 or more migrated, both rates at least 20%, at most 25% of all launches
    /// and at most 25% of the migrated tokens rugged.
    Good,
    /// At least 1 migrated out of 3 or more, bond rate at least 5%.
    Moderate,
    /// Migrated, but fewer than 3 launches so far.
    Rising,
    /// 3 or more launches, none of the above.
    Cold,
    /// Fewer than 3 launches, none migrated yet.
    New,
    /// No launches on a launchpad whose curve can be checked on chain. Not
    /// accepted as a `min_tier` filter.
    Unrated,
    /// More than 75% of all launches rugged, whatever the bond rate. Not
    /// accepted as a `min_tier` filter.
    Rugger,
}

impl DeployerTier {
    pub fn as_str(self) -> &'static str {
        match self {
            DeployerTier::Elite => "elite",
            DeployerTier::Good => "good",
            DeployerTier::Moderate => "moderate",
            DeployerTier::Rising => "rising",
            DeployerTier::Cold => "cold",
            DeployerTier::New => "new",
            DeployerTier::Unrated => "unrated",
            DeployerTier::Rugger => "rugger",
        }
    }
}

impl fmt::Display for DeployerTier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Filter for [`crate::Deployers::tokens`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeployerTokenStatus {
    All,
    /// Completed the curve and moved to a DEX pool.
    Migrated,
    /// Still on the launchpad curve.
    Bonding,
    /// The launchpad reported a bond the pool data does not confirm yet.
    Unconfirmed,
    /// The launchpad's curve cannot be checked on chain. Not part of the bond rate.
    Unknown,
    /// The launchpad starts tokens directly in a DEX pool, so there is no bond.
    /// Not part of the bond rate.
    NoCurve,
    /// Created directly on a DEX, there is no curve.
    NoLaunchpad,
}

impl DeployerTokenStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            DeployerTokenStatus::All => "all",
            DeployerTokenStatus::Migrated => "migrated",
            DeployerTokenStatus::Bonding => "bonding",
            DeployerTokenStatus::Unconfirmed => "unconfirmed",
            DeployerTokenStatus::Unknown => "unknown",
            DeployerTokenStatus::NoCurve => "no_curve",
            DeployerTokenStatus::NoLaunchpad => "no_launchpad",
        }
    }
}

impl fmt::Display for DeployerTokenStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An event type on [`crate::Deployers::activity`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeployerActivityType {
    Launch,
    Migration,
    DevBuy,
    DevSell,
    DevTransferIn,
    DevTransferOut,
    FeeClaim,
}

impl DeployerActivityType {
    pub fn as_str(self) -> &'static str {
        match self {
            DeployerActivityType::Launch => "launch",
            DeployerActivityType::Migration => "migration",
            DeployerActivityType::DevBuy => "dev_buy",
            DeployerActivityType::DevSell => "dev_sell",
            DeployerActivityType::DevTransferIn => "dev_transfer_in",
            DeployerActivityType::DevTransferOut => "dev_transfer_out",
            DeployerActivityType::FeeClaim => "fee_claim",
        }
    }
}

impl fmt::Display for DeployerActivityType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Ranking of [`crate::Deployers::leaderboard`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeployerSort {
    /// Tier, then migrations. The server default.
    Tier,
    Migrated,
    BondRate,
    Recent,
}

impl DeployerSort {
    pub fn as_str(self) -> &'static str {
        match self {
            DeployerSort::Tier => "tier",
            DeployerSort::Migrated => "migrated",
            DeployerSort::BondRate => "bond_rate",
            DeployerSort::Recent => "recent",
        }
    }
}

impl fmt::Display for DeployerSort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Window of [`crate::Deployers::leaderboard`] and [`crate::Deployers::best_tokens`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DeployerPeriod {
    #[serde(rename = "7d")]
    D7,
    /// The server default of the leaderboard.
    #[serde(rename = "30d")]
    D30,
    #[serde(rename = "90d")]
    D90,
    #[serde(rename = "all")]
    All,
}

impl DeployerPeriod {
    pub fn as_str(self) -> &'static str {
        match self {
            DeployerPeriod::D7 => "7d",
            DeployerPeriod::D30 => "30d",
            DeployerPeriod::D90 => "90d",
            DeployerPeriod::All => "all",
        }
    }
}

impl fmt::Display for DeployerPeriod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Window of [`crate::Deployers::stats`]: tokens launched within it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DeployerStatsPeriod {
    #[serde(rename = "24h")]
    H24,
    /// The server default.
    #[serde(rename = "7d")]
    D7,
    #[serde(rename = "30d")]
    D30,
    #[serde(rename = "all")]
    All,
}

impl DeployerStatsPeriod {
    pub fn as_str(self) -> &'static str {
        match self {
            DeployerStatsPeriod::H24 => "24h",
            DeployerStatsPeriod::D7 => "7d",
            DeployerStatsPeriod::D30 => "30d",
            DeployerStatsPeriod::All => "all",
        }
    }
}

impl fmt::Display for DeployerStatsPeriod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Ranking of [`crate::Deployers::best_tokens`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BestTokensSort {
    /// Highest market cap. The server default.
    Ath,
    /// All-time high against the start market cap.
    Multiple,
    /// Peak against the market cap at the bond.
    AfterBond,
}

impl BestTokensSort {
    pub fn as_str(self) -> &'static str {
        match self {
            BestTokensSort::Ath => "ath",
            BestTokensSort::Multiple => "multiple",
            BestTokensSort::AfterBond => "after_bond",
        }
    }
}

impl fmt::Display for BestTokensSort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Order of [`crate::Tokens::almost_bonded`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlmostBondedSort {
    /// Closest to the bond first. The server default.
    Progress,
    /// Fastest first.
    Velocity,
    /// Soonest estimated bond first.
    Eta,
    Newest,
}

impl AlmostBondedSort {
    pub fn as_str(self) -> &'static str {
        match self {
            AlmostBondedSort::Progress => "progress",
            AlmostBondedSort::Velocity => "velocity",
            AlmostBondedSort::Eta => "eta",
            AlmostBondedSort::Newest => "newest",
        }
    }
}

impl fmt::Display for AlmostBondedSort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An event of the deployer feed and the deployer stream.
///
/// The feed has launches and migrations. `DevBuy` and `DevSell` exist on the
/// stream only, and are only sent when you list them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeployerEvent {
    /// A new token was created on a launchpad.
    Launch,
    /// A token completed its bonding curve and moved to a DEX pool.
    Migration,
    /// The dev bought their own token. Stream only.
    DevBuy,
    /// The dev sold their own token. Stream only.
    DevSell,
}

impl DeployerEvent {
    pub fn as_str(self) -> &'static str {
        match self {
            DeployerEvent::Launch => "launch",
            DeployerEvent::Migration => "migration",
            DeployerEvent::DevBuy => "dev_buy",
            DeployerEvent::DevSell => "dev_sell",
        }
    }
}

impl fmt::Display for DeployerEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A deployer's public identity. `profile_type` is `"deployer"`, which is why
/// this is not a [`WalletProfile`].
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerIdentity {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub image_url: Option<String>,
    #[serde(default)]
    pub twitter: Option<String>,
    #[serde(default)]
    pub telegram: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default, rename = "type")]
    pub profile_type: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `quality` on the deployer profile.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerQuality {
    #[serde(default, deserialize_with = "lenient")]
    pub tier: Option<DeployerTier>,
    /// `high` from 20 counted launches, `medium` from 5, otherwise `low`.
    #[serde(default)]
    pub confidence: Option<String>,
    /// Plain reasons behind the tier, for example `"16 of 35 launchpad tokens migrated"`.
    #[serde(default, deserialize_with = "null_as_default")]
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct LaunchpadCount {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub count: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerLaunchStats {
    #[serde(default, deserialize_with = "lenient_i64")]
    pub total_launches: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub launches_24h: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub launches_7d: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub launches_30d: Option<i64>,
    #[serde(default)]
    pub first_launch_at: Option<String>,
    #[serde(default)]
    pub last_launch_at: Option<String>,
    #[serde(default)]
    pub avg_days_between_launches: Option<f64>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub launchpads: Vec<LaunchpadCount>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerStreak {
    /// `migrated` or `not_migrated`.
    #[serde(default, rename = "type")]
    pub streak_type: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub count: Option<i64>,
}

/// Bond statistics over launchpad launches. Every bond proven on chain counts,
/// however fast it was; `instant_bond_count` says how many of them came within
/// 60 seconds of the launch.
///
/// The leaderboard fills a subset of these fields.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerBondingStats {
    #[serde(default, deserialize_with = "lenient_i64")]
    pub launchpad_launches: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub migrated_count: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub bonding_count: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub unconfirmed_count: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub instant_bond_count: Option<i64>,
    /// Tokens that lost 90% or more of their rise in one step.
    #[serde(default, deserialize_with = "lenient_i64")]
    pub rug_count: Option<i64>,
    /// Share of all launches.
    #[serde(default)]
    pub rug_rate_pct: Option<f64>,
    #[serde(default)]
    pub bond_rate_pct: Option<f64>,
    /// Over the last 10 launchpad launches.
    #[serde(default)]
    pub recent_bond_rate_pct: Option<f64>,
    /// Newest first, for example `migrated`, `not_migrated`, `bonding`.
    #[serde(default, deserialize_with = "null_as_default")]
    pub recent_outcomes: Vec<String>,
    #[serde(default)]
    pub current_streak: Option<DeployerStreak>,
    /// `improving`, `stable` or `declining`; `None` with too little history.
    #[serde(default)]
    pub trend: Option<String>,
    #[serde(default)]
    pub fastest_bond_minutes: Option<f64>,
    #[serde(default)]
    pub median_time_to_bond_minutes: Option<f64>,
    #[serde(default)]
    pub avg_time_to_bond_minutes: Option<f64>,
    #[serde(default)]
    pub last_bond_at: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerBestToken {
    #[serde(default)]
    pub mint: Option<String>,
    #[serde(default)]
    pub token_symbol: Option<String>,
    #[serde(default)]
    pub ath_market_cap_usd: Option<f64>,
    #[serde(default)]
    pub ath_at: Option<String>,
}

/// All-time-high market caps of a deployer's tokens.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerPerformance {
    #[serde(default, deserialize_with = "lenient_i64")]
    pub tokens_covered: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub reached_100k: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub reached_1m: Option<i64>,
    #[serde(default)]
    pub median_ath_market_cap_usd: Option<f64>,
    #[serde(default)]
    pub avg_ath_market_cap_usd: Option<f64>,
    #[serde(default)]
    pub best_token: Option<DeployerBestToken>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub traded_24h_count: Option<i64>,
    #[serde(default)]
    pub total_volume_24h_usd: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// How the dev trades their own tokens.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerTradingStats {
    #[serde(default, deserialize_with = "lenient_i64")]
    pub tokens_traded: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub buy_txn: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub sell_txn: Option<i64>,
    #[serde(default)]
    pub total_buy: Option<f64>,
    #[serde(default)]
    pub total_buy_usd: Option<f64>,
    #[serde(default)]
    pub total_sell: Option<f64>,
    #[serde(default)]
    pub total_sell_usd: Option<f64>,
    #[serde(default)]
    pub realized_pnl: Option<f64>,
    #[serde(default)]
    pub realized_pnl_usd: Option<f64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub closed_count: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub win_count: Option<i64>,
    #[serde(default)]
    pub win_rate_percentage: Option<f64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub fully_sold_count: Option<i64>,
    #[serde(default)]
    pub median_time_to_full_exit_minutes: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerCreatorFees {
    #[serde(default, deserialize_with = "lenient_i64")]
    pub claims_count: Option<i64>,
    /// In the chain's native currency.
    #[serde(default)]
    pub total_claimed: Option<f64>,
    #[serde(default)]
    pub total_claimed_usd: Option<f64>,
    #[serde(default)]
    pub last_claim_at: Option<String>,
    /// False when the deployer has more tokens than fees were read for.
    #[serde(default)]
    pub complete: Option<bool>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// The first funding transfer into the deployer wallet.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerFunding {
    #[serde(default)]
    pub from: Option<String>,
    /// When known, for example an exchange hot wallet.
    #[serde(default)]
    pub source_name: Option<String>,
    #[serde(default)]
    pub amount: Option<f64>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub funded_at: Option<String>,
    #[serde(default)]
    pub signature: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerTopToken {
    #[serde(default)]
    pub mint: Option<String>,
    #[serde(default)]
    pub token_symbol: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub kol_count: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub smart_count: Option<i64>,
    #[serde(default)]
    pub total_buy_usd: Option<f64>,
}

/// KOL and Smart Money wallets that bought a deployer's tokens.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerTrackedWallets {
    #[serde(default, deserialize_with = "lenient_i64")]
    pub kol_count: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub smart_count: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub tokens_bought: Option<i64>,
    #[serde(default)]
    pub tokens_bought_pct: Option<f64>,
    #[serde(default)]
    pub total_buy: Option<f64>,
    #[serde(default)]
    pub total_buy_usd: Option<f64>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub top_tokens: Vec<DeployerTopToken>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of `GET /v1/deployers/profile`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerProfile {
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default)]
    pub profile: Option<DeployerIdentity>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub labels: Vec<String>,
    #[serde(default)]
    pub trading_platform: Option<String>,
    #[serde(default)]
    pub quality: DeployerQuality,
    #[serde(default)]
    pub launch_stats: Option<DeployerLaunchStats>,
    #[serde(default)]
    pub bonding_stats: Option<DeployerBondingStats>,
    #[serde(default)]
    pub performance: Option<DeployerPerformance>,
    #[serde(default)]
    pub trading_stats: Option<DeployerTradingStats>,
    #[serde(default)]
    pub creator_fees: Option<DeployerCreatorFees>,
    #[serde(default)]
    pub funding: Option<DeployerFunding>,
    #[serde(default)]
    pub tracked_wallets: Option<DeployerTrackedWallets>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Bonding status of a token.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct TokenBonding {
    /// `bonding`, `migrated`, `unconfirmed`, `unknown`, `no_curve` or `no_launchpad`.
    #[serde(default)]
    pub status: Option<String>,
    /// 0 to 100.
    #[serde(default)]
    pub progress: Option<f64>,
    #[serde(default)]
    pub bonded_at: Option<String>,
    #[serde(default)]
    pub time_to_bond_minutes: Option<f64>,
    /// Bonded within 60 seconds of the launch.
    #[serde(default)]
    pub instant: Option<bool>,
    /// `launchpad_milestone` or `pool_migration`.
    #[serde(default)]
    pub method: Option<String>,
    /// The migration was seen as it happened.
    #[serde(default)]
    pub detected_live: Option<bool>,
    #[serde(default)]
    pub pool: Option<String>,
    #[serde(default)]
    pub pool_address: Option<String>,
    /// The bond is proven on chain.
    #[serde(default)]
    pub verified: Option<bool>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct TokenSocials {
    #[serde(default)]
    pub twitter: Option<String>,
    #[serde(default)]
    pub telegram: Option<String>,
    #[serde(default)]
    pub website: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Market data of a deployer's token. Right after a migration the values can
/// be `None` until the first pool trades come in.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerTokenMarket {
    #[serde(default)]
    pub price: Option<f64>,
    #[serde(default)]
    pub price_usd: Option<f64>,
    #[serde(default)]
    pub market_cap: Option<f64>,
    #[serde(default)]
    pub market_cap_usd: Option<f64>,
    #[serde(default)]
    pub market_cap_currency: Option<String>,
    #[serde(default)]
    pub ath_market_cap_usd: Option<f64>,
    #[serde(default)]
    pub ath_at: Option<String>,
    #[serde(default)]
    pub drawdown_from_ath_pct: Option<f64>,
    #[serde(default)]
    pub liquidity_usd: Option<f64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub holders_count: Option<i64>,
    #[serde(default)]
    pub volume_24h_usd: Option<f64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub buy_txn_24h: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub sell_txn_24h: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub traders_24h: Option<i64>,
    #[serde(default)]
    pub price_change_1h_pct: Option<f64>,
    #[serde(default)]
    pub price_change_24h_pct: Option<f64>,
    #[serde(default)]
    pub total_fees_usd: Option<f64>,
    #[serde(default)]
    pub last_trade_at: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Share of the supply held by the top 10, the dev, insiders, bundlers and snipers.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct TokenDistribution {
    #[serde(default)]
    pub top10_pct: Option<f64>,
    #[serde(default)]
    pub dev_pct: Option<f64>,
    #[serde(default)]
    pub insiders_pct: Option<f64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub insiders_count: Option<i64>,
    #[serde(default)]
    pub bundlers_pct: Option<f64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub bundlers_count: Option<i64>,
    #[serde(default)]
    pub snipers_pct: Option<f64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub snipers_count: Option<i64>,
    #[serde(default)]
    pub launch_top10_pct: Option<f64>,
    #[serde(default)]
    pub launch_dev_pct: Option<f64>,
    #[serde(default)]
    pub launch_bundlers_pct: Option<f64>,
    #[serde(default)]
    pub launch_snipers_pct: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Security flags. Fields a chain does not have are `None`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct TokenSecurity {
    #[serde(default)]
    pub mint_authority_revoked: Option<bool>,
    #[serde(default)]
    pub freezable: Option<bool>,
    #[serde(default)]
    pub transfer_pausable: Option<bool>,
    #[serde(default)]
    pub buy_tax_pct: Option<f64>,
    #[serde(default)]
    pub sell_tax_pct: Option<f64>,
    /// Paid DexScreener profile.
    #[serde(default)]
    pub dexscreener_paid: Option<bool>,
    /// How often the token's Twitter handle was used by other tokens.
    #[serde(default, deserialize_with = "lenient_i64")]
    pub twitter_reuse_count: Option<i64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// The dev's own trades in one token.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerPosition {
    #[serde(default)]
    pub invested: Option<f64>,
    #[serde(default)]
    pub invested_usd: Option<f64>,
    #[serde(default)]
    pub sold_value: Option<f64>,
    #[serde(default)]
    pub sold_value_usd: Option<f64>,
    #[serde(default)]
    pub realized_pnl: Option<f64>,
    #[serde(default)]
    pub realized_pnl_usd: Option<f64>,
    #[serde(default)]
    pub unrealized_pnl_usd: Option<f64>,
    #[serde(default)]
    pub bought_tokens: Option<f64>,
    #[serde(default)]
    pub sold_tokens: Option<f64>,
    #[serde(default)]
    pub held: Option<f64>,
    #[serde(default)]
    pub held_usd: Option<f64>,
    #[serde(default)]
    pub bag_pct: Option<f64>,
    #[serde(default)]
    pub supply_pct: Option<f64>,
    #[serde(default)]
    pub sold_all: Option<bool>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub buy_txn: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub sell_txn: Option<i64>,
    #[serde(default)]
    pub first_trade_at: Option<String>,
    #[serde(default)]
    pub last_trade_at: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// The first tracked wallet that bought a token.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct FirstBuyer {
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, rename = "type", deserialize_with = "lenient")]
    pub wallet_type: Option<WalletType>,
}

/// KOL and Smart Money buys and sells on one token.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct TokenTrackedWallets {
    #[serde(default, deserialize_with = "lenient_i64")]
    pub kol_count: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub smart_count: Option<i64>,
    #[serde(default)]
    pub total_buy: Option<f64>,
    #[serde(default)]
    pub total_buy_usd: Option<f64>,
    #[serde(default)]
    pub total_sell: Option<f64>,
    #[serde(default)]
    pub total_sell_usd: Option<f64>,
    #[serde(default)]
    pub first_buy_at: Option<String>,
    #[serde(default)]
    pub first_buyer: Option<FirstBuyer>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// A token created by a deployer.
///
/// The feed and the stream fill fewer blocks than `deployers/tokens`; anything
/// not sent is `None`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerToken {
    #[serde(default)]
    pub mint: Option<String>,
    #[serde(default)]
    pub token_name: Option<String>,
    #[serde(default)]
    pub token_symbol: Option<String>,
    #[serde(default)]
    pub image_url: Option<String>,
    /// For example `pumpfun`, `letsbonk`, `fourmeme`, `meteora-dbc`.
    #[serde(default)]
    pub launchpad: Option<String>,
    #[serde(default)]
    pub launchpad_url: Option<String>,
    #[serde(default)]
    pub launched_at: Option<String>,
    #[serde(default)]
    pub token_supply: Option<f64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub token_decimals: Option<i64>,
    #[serde(default)]
    pub socials: Option<TokenSocials>,
    #[serde(default)]
    pub bonding: Option<TokenBonding>,
    #[serde(default)]
    pub market: Option<DeployerTokenMarket>,
    #[serde(default)]
    pub distribution: Option<TokenDistribution>,
    #[serde(default)]
    pub security: Option<TokenSecurity>,
    #[serde(default)]
    pub deployer_position: Option<DeployerPosition>,
    #[serde(default)]
    pub tracked_wallets: Option<TokenTrackedWallets>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of `GET /v1/deployers/tokens`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerTokensResponse {
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub tokens: Vec<DeployerToken>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// One event on a deployer's timeline.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerActivityEvent {
    /// `None` for an event type this crate does not know yet.
    #[serde(default, rename = "type", deserialize_with = "lenient")]
    pub event_type: Option<DeployerActivityType>,
    #[serde(default)]
    pub timestamp: Option<String>,
    #[serde(default)]
    pub mint: Option<String>,
    #[serde(default)]
    pub token_symbol: Option<String>,
    /// Native value of a trade or fee claim. `None` for transfers.
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub value_usd: Option<f64>,
    #[serde(default)]
    pub token_amount: Option<f64>,
    #[serde(default)]
    pub supply_pct: Option<f64>,
    /// The other wallet of a transfer.
    #[serde(default)]
    pub counterparty: Option<String>,
    #[serde(default)]
    pub protocol: Option<String>,
    #[serde(default)]
    pub signature: Option<String>,
    /// Migrations only: the token bonded within 60 seconds of the launch.
    #[serde(default)]
    pub instant: Option<bool>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Which tokens dev trades, transfers and fee claims were read for.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DevTradesScope {
    #[serde(default, deserialize_with = "null_as_default")]
    pub tokens_read: Vec<String>,
    #[serde(default)]
    pub note: Option<String>,
}

/// `data` of `GET /v1/deployers/activity`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerActivityResponse {
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub dev_trades_scope: Option<DevTradesScope>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub events: Vec<DeployerActivityEvent>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// The short deployer card on the token deployer lookup, the feed and the stream.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerCard {
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default)]
    pub profile: Option<DeployerIdentity>,
    #[serde(default, deserialize_with = "lenient")]
    pub tier: Option<DeployerTier>,
    #[serde(default)]
    pub tier_confidence: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub quality_reasons: Vec<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub total_launches: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub migrated_count: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub instant_bond_count: Option<i64>,
    /// Tokens that lost 90% or more of their rise in one step.
    #[serde(default, deserialize_with = "lenient_i64")]
    pub rug_count: Option<i64>,
    /// Share of all launches.
    #[serde(default)]
    pub rug_rate_pct: Option<f64>,
    #[serde(default)]
    pub bond_rate_pct: Option<f64>,
    #[serde(default)]
    pub recent_bond_rate_pct: Option<f64>,
    #[serde(default)]
    pub last_launch_at: Option<String>,
    #[serde(default)]
    pub last_bond_at: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub labels: Vec<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Another recent token of the same deployer.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerOtherToken {
    #[serde(default)]
    pub mint: Option<String>,
    #[serde(default)]
    pub token_symbol: Option<String>,
    #[serde(default)]
    pub launched_at: Option<String>,
    #[serde(default)]
    pub bonding_status: Option<String>,
    #[serde(default)]
    pub ath_market_cap_usd: Option<f64>,
}

/// `data` of `GET /v1/tokens/deployer`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct TokenDeployerResponse {
    #[serde(default)]
    pub token: DeployerToken,
    #[serde(default)]
    pub deployer: DeployerCard,
    #[serde(default)]
    pub deployer_position: Option<DeployerPosition>,
    #[serde(default)]
    pub tracked_wallets: Option<TokenTrackedWallets>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub other_tokens: Vec<DeployerOtherToken>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Launchpad launches, migrations and bond rate inside the leaderboard period.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerPeriodStats {
    #[serde(default, deserialize_with = "lenient_i64")]
    pub launchpad_launches: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub migrated_count: Option<i64>,
    #[serde(default)]
    pub bond_rate_pct: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerLeaderboardEntry {
    #[serde(default, deserialize_with = "lenient_i64")]
    pub rank: Option<i64>,
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default)]
    pub profile: Option<DeployerIdentity>,
    #[serde(default, deserialize_with = "lenient")]
    pub tier: Option<DeployerTier>,
    #[serde(default)]
    pub tier_confidence: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub total_launches: Option<i64>,
    #[serde(default)]
    pub last_launch_at: Option<String>,
    /// All time.
    #[serde(default)]
    pub bonding_stats: Option<DeployerBondingStats>,
    #[serde(default)]
    pub period_stats: Option<DeployerPeriodStats>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// How many deployers are known on a chain and since when launches are tracked live.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerCoverage {
    #[serde(default, deserialize_with = "lenient_i64")]
    pub deployers_known: Option<i64>,
    #[serde(default)]
    pub tracking_since: Option<String>,
}

/// `data` of `GET /v1/deployers/leaderboard`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerLeaderboardResponse {
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub period: Option<String>,
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub coverage: Option<DeployerCoverage>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub leaderboard: Vec<DeployerLeaderboardEntry>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// The trade of a `dev_buy` or `dev_sell` event on the deployer stream. Value, price
/// and market cap can be `None`, for example when a token was traded against
/// another token without a known price.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DevTrade {
    /// Unique per trade.
    #[serde(default)]
    pub id: Option<String>,
    /// `buy` or `sell`.
    #[serde(default, rename = "type")]
    pub trade_type: Option<String>,
    #[serde(default)]
    pub signature: Option<String>,
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default)]
    pub token_amount: Option<f64>,
    #[serde(default)]
    pub supply_pct: Option<f64>,
    /// In the chain's native currency.
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub value_usd: Option<f64>,
    #[serde(default)]
    pub price_usd: Option<f64>,
    #[serde(default)]
    pub market_cap_usd: Option<f64>,
    #[serde(default)]
    pub pool: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub seconds_since_launch: Option<i64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// What is left of the dev's holding after a trade. Solana only.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DevHolding {
    #[serde(default)]
    pub balance_before: Option<f64>,
    #[serde(default)]
    pub balance_after: Option<f64>,
    #[serde(default)]
    pub supply_pct_after: Option<f64>,
    /// Sells: the share of the balance that was sold.
    #[serde(default)]
    pub sold_pct: Option<f64>,
    #[serde(default)]
    pub sold_all: Option<bool>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// A launch, migration or dev trade with the deployer behind it.
///
/// Used for the entries of `GET /v1/deployers/feed` and for the `data` of a
/// deployer stream message. The feed sends `event` inside each entry; the
/// stream sends it on the message ([`DeployerStreamMessage::event`]) and
/// `blockchain` and `currency` inside `data`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerFeedEvent {
    #[serde(default, deserialize_with = "lenient")]
    pub event: Option<DeployerEvent>,
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    /// Time of the launch, migration or trade, ISO 8601 UTC.
    #[serde(default)]
    pub timestamp: Option<String>,
    #[serde(default)]
    pub token: DeployerToken,
    /// The deployer card at the time of the request or event.
    #[serde(default)]
    pub deployer: DeployerCard,
    /// Migrations: tracked buys on the way to the migration. Usually zero or
    /// `None` for launches.
    #[serde(default)]
    pub tracked_wallets: Option<TokenTrackedWallets>,
    /// `dev_buy` and `dev_sell` on the stream only.
    #[serde(default)]
    pub trade: Option<DevTrade>,
    /// `dev_buy` and `dev_sell` on the stream only.
    #[serde(default)]
    pub holding: Option<DevHolding>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of `GET /v1/deployers/feed`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerFeedResponse {
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub events: Vec<DeployerFeedEvent>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// A launch, migration or dev trade delivered on the `deployer.<chain>` websocket channel.
///
/// The gateway sends other messages on the same connection (subscription
/// replies, other streams); [`DeployerStreamMessage::parse`] returns `None` for
/// those.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerStreamMessage {
    #[serde(default)]
    pub success: Option<bool>,
    /// For example `deployer.solana`.
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub event: Option<DeployerEvent>,
    #[serde(default)]
    pub data: DeployerFeedEvent,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

impl DeployerStreamMessage {
    /// Parses one text frame from the gateway. Returns `None` unless it is a
    /// deployer event (channel `deployer.*` with an `event`).
    ///
    /// ```
    /// use cabalspy::{DeployerEvent, DeployerStreamMessage};
    ///
    /// let frame = r#"{"success": true, "channel": "deployer.solana", "event": "launch",
    ///                 "data": {"token": {"mint": "M"}, "deployer": {"wallet": "W", "tier": "good"}}}"#;
    /// let msg = DeployerStreamMessage::parse(frame).unwrap();
    /// assert_eq!(msg.event, Some(DeployerEvent::Launch));
    /// assert_eq!(msg.data.deployer.wallet.as_deref(), Some("W"));
    ///
    /// assert!(DeployerStreamMessage::parse(r#"{"type": "subscribed", "stream": "deployer"}"#).is_none());
    /// ```
    pub fn parse(text: &str) -> Option<Self> {
        let mut msg: Self = serde_json::from_str(text).ok()?;
        let is_deployer = msg
            .channel
            .as_deref()
            .is_some_and(|c| c.starts_with("deployer."));
        if !is_deployer || msg.event.is_none() {
            return None;
        }
        if msg.data.event.is_none() {
            msg.data.event = msg.event;
        }
        Some(msg)
    }
}

// ── deployer history, linked deployers, best tokens, statistics ─────────────

/// The record of a deployer at the end of one day.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerDayRecord {
    /// Set on the entries of `history`.
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub tier: Option<DeployerTier>,
    #[serde(default)]
    pub tier_confidence: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub total_launches: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub launchpad_launches: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub migrated_count: Option<i64>,
    #[serde(default)]
    pub bond_rate_pct: Option<f64>,
    /// Over the last 10 launchpad launches.
    #[serde(default)]
    pub recent_bond_rate_pct: Option<f64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub rug_count: Option<i64>,
    #[serde(default)]
    pub rug_rate_pct: Option<f64>,
    /// Tokens launched on that day.
    #[serde(default, deserialize_with = "lenient_i64")]
    pub launched: Option<i64>,
    /// Tokens migrated on that day.
    #[serde(default, deserialize_with = "lenient_i64")]
    pub migrated: Option<i64>,
    /// Tokens rugged on that day.
    #[serde(default, deserialize_with = "lenient_i64")]
    pub rugged: Option<i64>,
    /// The reasons behind the tier. Only on `record`.
    #[serde(default, deserialize_with = "null_as_default")]
    pub reasons: Vec<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// A day on which the tier changed.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerTierChange {
    #[serde(default)]
    pub date: Option<String>,
    /// `None` on the day of the first launch.
    #[serde(default, deserialize_with = "lenient")]
    pub from: Option<DeployerTier>,
    #[serde(default, deserialize_with = "lenient")]
    pub to: Option<DeployerTier>,
}

/// `data` of `GET /v1/deployers/history`.
/// 
/// With a `date` the answer has `record`, without it `tier_changes` and `history`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerHistoryResponse {
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub first_launch_at: Option<String>,
    /// False when the dev has older tokens we do not know. Totals are then lower
    /// limits, compare `launches_known` with `launches_total`.
    #[serde(default)]
    pub complete: Option<bool>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub launches_known: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub launches_total: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub days: Option<i64>,
    #[serde(default, deserialize_with = "lenient")]
    pub current_tier: Option<DeployerTier>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub tier_changes: Vec<DeployerTierChange>,
    /// One entry per day: the totals at the end of the day, and what happened that day.
    #[serde(default, deserialize_with = "null_as_default")]
    pub history: Vec<DeployerDayRecord>,
    #[serde(default)]
    pub date: Option<String>,
    /// `None` when the dev had not launched yet.
    #[serde(default)]
    pub record: Option<DeployerDayRecord>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// The first transfer into the wallet, on [`crate::Deployers::linked`].
#[derive(Debug, Clone, Deserialize, Default)]
pub struct LinkedFunding {
    #[serde(default)]
    pub from: Option<String>,
    /// The name of the source, when known.
    #[serde(default)]
    pub tag: Option<String>,
    /// `wallet` or `service` (an exchange, a bridge, or a wallet that funded many
    /// deployers). A service links nobody.
    #[serde(default, rename = "type")]
    pub source_type: Option<String>,
    #[serde(default)]
    pub amount: Option<f64>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub funded_at: Option<String>,
    #[serde(default)]
    pub tx: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// All linked wallets together, without the wallet you asked for.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct LinkedGroup {
    #[serde(default, deserialize_with = "lenient_i64")]
    pub total_launches: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub migrated_count: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub rug_count: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub rugger_count: Option<i64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Another deployer wallet connected by its first funding.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct LinkedDeployer {
    /// `same_funding_source`, `funded_this_deployer` or `funded_by_this_deployer`.
    #[serde(default)]
    pub relation: Option<String>,
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub tier: Option<DeployerTier>,
    #[serde(default)]
    pub tier_confidence: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub total_launches: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub migrated_count: Option<i64>,
    #[serde(default)]
    pub bond_rate_pct: Option<f64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub rug_count: Option<i64>,
    #[serde(default)]
    pub rug_rate_pct: Option<f64>,
    #[serde(default)]
    pub last_launch_at: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of `GET /v1/deployers/linked`.
/// 
/// Shared funding is a strong hint, not proof that one person runs both wallets.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct LinkedDeployersResponse {
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub funding: Option<LinkedFunding>,
    /// All linked wallets, also those beyond `limit`.
    #[serde(default, deserialize_with = "lenient_i64")]
    pub linked_count: Option<i64>,
    /// `None` when nothing is linked.
    #[serde(default)]
    pub group: Option<LinkedGroup>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub linked_deployers: Vec<LinkedDeployer>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// One entry of [`crate::Deployers::best_tokens`].
#[derive(Debug, Clone, Deserialize, Default)]
pub struct BestToken {
    #[serde(default, deserialize_with = "lenient_i64")]
    pub rank: Option<i64>,
    #[serde(default)]
    pub mint: Option<String>,
    #[serde(default)]
    pub token_name: Option<String>,
    #[serde(default)]
    pub token_symbol: Option<String>,
    #[serde(default)]
    pub image_url: Option<String>,
    #[serde(default)]
    pub launchpad: Option<String>,
    #[serde(default)]
    pub launched_at: Option<String>,
    #[serde(default)]
    pub bonded_at: Option<String>,
    #[serde(default)]
    pub ath_market_cap_usd: Option<f64>,
    #[serde(default)]
    pub start_market_cap_usd: Option<f64>,
    /// All-time high divided by the start market cap. `None` for pools that
    /// started near zero.
    #[serde(default)]
    pub ath_multiple: Option<f64>,
    #[serde(default)]
    pub rugged: Option<bool>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub kol_count: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub smart_count: Option<i64>,
    /// What happened after the bond, see
    /// <https://docs.cabalspy.xyz/deployer-tokens#after-the-bond>.
    #[serde(default)]
    pub after_bond: Option<serde_json::Value>,
    /// Wallet and current tier.
    #[serde(default, deserialize_with = "null_as_default")]
    pub deployer: DeployerCard,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of `GET /v1/deployers/best-tokens`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct BestTokensResponse {
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub period: Option<String>,
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub tiers: Vec<DeployerTier>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub tokens: Vec<BestToken>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// How tokens did after the bond, over the bonded tokens that were measured. A
/// value is `None` while no token is old enough for it.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct AfterBondStats {
    #[serde(default, deserialize_with = "lenient_i64")]
    pub tokens_measured: Option<i64>,
    #[serde(default)]
    pub survival_rate_24h_pct: Option<f64>,
    #[serde(default)]
    pub survival_rate_7d_pct: Option<f64>,
    #[serde(default)]
    pub reached_2x_rate_24h_pct: Option<f64>,
    #[serde(default)]
    pub reached_2x_rate_7d_pct: Option<f64>,
    #[serde(default)]
    pub median_change_24h_pct: Option<f64>,
    #[serde(default)]
    pub median_peak_multiple: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// How far the launches of one tier ran from their start market cap. The tier is
/// the one the dev has now: read it as a record, not as a forecast.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct LaunchMultiples {
    #[serde(default, deserialize_with = "lenient_i64")]
    pub launches: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub migrated_count: Option<i64>,
    #[serde(default)]
    pub bond_rate_pct: Option<f64>,
    /// Tokens with a start and a highest market cap.
    #[serde(default, deserialize_with = "lenient_i64")]
    pub measured: Option<i64>,
    #[serde(default)]
    pub reached_2x_pct: Option<f64>,
    #[serde(default)]
    pub reached_5x_pct: Option<f64>,
    #[serde(default)]
    pub reached_10x_pct: Option<f64>,
    #[serde(default)]
    pub reached_50x_pct: Option<f64>,
    #[serde(default)]
    pub median_multiple: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// One launchpad on [`crate::Deployers::stats`]. The name `none` stands for tokens
/// created directly on a DEX.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct LaunchpadStats {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub launches: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub migrated_count: Option<i64>,
    #[serde(default)]
    pub bond_rate_pct: Option<f64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub rug_count: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub deployers: Option<i64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of `GET /v1/deployers/stats`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerStatsResponse {
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub period: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub launches: Option<i64>,
    /// Launches with a bonding curve. The bond rate uses this number.
    #[serde(default, deserialize_with = "lenient_i64")]
    pub launchpad_launches: Option<i64>,
    /// Different wallets that launched in the period.
    #[serde(default, deserialize_with = "lenient_i64")]
    pub active_deployers: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub migrated_count: Option<i64>,
    #[serde(default)]
    pub bond_rate_pct: Option<f64>,
    #[serde(default)]
    pub median_time_to_bond_minutes: Option<f64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub rug_count: Option<i64>,
    /// Share of all launches.
    #[serde(default)]
    pub rug_rate_pct: Option<f64>,
    #[serde(default)]
    pub after_bond: Option<AfterBondStats>,
    /// Every deployer known on the chain by tier now, whatever the period.
    #[serde(default, deserialize_with = "null_as_default")]
    pub deployers_by_tier: HashMap<String, i64>,
    /// By tier: elite, good, moderate and rising.
    #[serde(default, deserialize_with = "null_as_default")]
    pub launch_multiples_by_tier: HashMap<String, LaunchMultiples>,
    /// The 15 launchpads with the most launches.
    #[serde(default, deserialize_with = "null_as_default")]
    pub launchpads: Vec<LaunchpadStats>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// A token close to completing its bonding curve.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct AlmostBondedToken {
    #[serde(default)]
    pub mint: Option<String>,
    #[serde(default)]
    pub token_name: Option<String>,
    #[serde(default)]
    pub token_symbol: Option<String>,
    #[serde(default)]
    pub image_url: Option<String>,
    #[serde(default)]
    pub launchpad: Option<String>,
    #[serde(default)]
    pub launched_at: Option<String>,
    /// Share of the curve that is sold, 0 to 100.
    #[serde(default)]
    pub progress_pct: Option<f64>,
    /// `chain` (read from the curve account) or `market_data`.
    #[serde(default)]
    pub progress_source: Option<String>,
    /// Percentage points per minute over the last 5 minutes, negative when the
    /// curve is being sold. `None` until the token was watched for 30 seconds.
    #[serde(default)]
    pub velocity_pct_per_min: Option<f64>,
    /// Minutes until the bond if the speed stays the same. An estimate, not a promise.
    #[serde(default)]
    pub eta_minutes: Option<f64>,
    /// The curve did not rise over the last 5 minutes.
    #[serde(default)]
    pub stalled: Option<bool>,
    #[serde(default)]
    pub market_cap_usd: Option<f64>,
    #[serde(default)]
    pub volume_24h_usd: Option<f64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub holders_count: Option<i64>,
    #[serde(default)]
    pub deployer: Option<DeployerCard>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of `GET /v1/tokens/almost-bonded`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct AlmostBondedResponse {
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub min_progress: Option<f64>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub count: Option<i64>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub tokens: Vec<AlmostBondedToken>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

// ── system ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize, Default)]
pub struct HealthResponse {
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub components: HashMap<String, serde_json::Value>,
    #[serde(default)]
    pub latency_ms: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct MetaResponse {
    #[serde(default)]
    pub chains: Vec<String>,
    #[serde(default)]
    pub wallet_types: Vec<String>,
    #[serde(default)]
    pub periods: Vec<String>,
    #[serde(default)]
    pub currencies: HashMap<String, String>,
    #[serde(default)]
    pub wallet_counts: HashMap<String, serde_json::Value>,
    #[serde(default)]
    pub limits: HashMap<String, i64>,
}
