//! The Sniper API: wallets whose first buy of a token lands within 3 seconds of
//! its first trade (on Ethereum: in the launch block) for at least $1. Every
//! later trade of the wallet in that token is tracked too.
//!
//! Covers Solana, BNB Chain, Base, Ethereum and Robinhood Chain
//! ([`SNIPER_CHAINS`]). Tracking started on 2026-12-29, so longer periods only
//! hold data since then. PnL is proceeds minus invested of the tracked trades;
//! `None` means not known. `confirmed_sniper` means at least 10 snipes at 10
//! different devs within 30 days.
//!
//! ```no_run
//! # async fn run() -> Result<(), cabalspy::Error> {
//! use cabalspy::{CabalSpy, Chain, SniperLeaderboardOpts, SniperPeriod, SniperSort};
//!
//! let client = CabalSpy::from_env()?;
//! let board = client
//!     .snipers()
//!     .leaderboard(Chain::Solana, SniperLeaderboardOpts {
//!         period: Some(SniperPeriod::D7),
//!         sort: Some(SniperSort::WinRate),
//!         min_snipes: Some(20),
//!         exclude_kol: Some(true),
//!         ..Default::default()
//!     })
//!     .await?;
//! for s in &board.data.leaderboard {
//!     println!("{:?} {:?} {:?}%", s.rank, s.wallet, s.win_rate_pct);
//! }
//! # Ok(()) }
//! ```

use std::collections::HashMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::client::{push, push_opt, CabalSpy, Deployers, Query, Tokens, Wallets};
use crate::error::{Error, Result};
use crate::models::{lenient, lenient_i64, null_as_default, Chain, DeployerTier, Envelope};

/// The chains the sniper endpoints, the sniper stream and sniper webhooks cover.
pub const SNIPER_CHAINS: [Chain; 5] = [Chain::Solana, Chain::Bnb, Chain::Base, Chain::Eth, Chain::Rh];
/// Most tokens in one [`Tokens::snipers_batch`] call.
pub const SNIPERS_BATCH_MAX_MINTS: usize = 50;
/// Most wallets in one [`Wallets::classify`] call.
pub const CLASSIFY_MAX_ADDRESSES: usize = 100;
/// Most wallets, most tokens and most deployers in one [`SniperSubscription`].
pub const SNIPER_STREAM_MAX_LIST: usize = 500;

fn invalid(message: impl Into<String>) -> Error {
    Error::InvalidRequest { message: message.into() }
}

pub(crate) fn check_sniper_chain(chain: Chain) -> Result<()> {
    if chain.has_snipers() {
        return Ok(());
    }
    Err(invalid(format!(
        "{chain} has no sniper data; supported: solana, bnb, base, eth, rh"
    )))
}

/// An enum with its wire values, `as_str` and `Display`.
macro_rules! wire_enum {
    ($(#[$meta:meta])* $name:ident { $($(#[$vmeta:meta])* $variant:ident = $wire:literal,)+ }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $($(#[$vmeta])* #[serde(rename = $wire)] $variant,)+
        }

        impl $name {
            pub fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $wire,)+
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

// ── enums ────────────────────────────────────────────────────────────────────

wire_enum! {
    /// Window of the sniper endpoints. Periods longer than the tracking hold less data, see
    /// [`SniperCoverage`].
    SniperPeriod {
        D1 = "1d",
        D7 = "7d",
        D30 = "30d",
        All = "all",
    }
}

wire_enum! {
    /// How early the first buy was.
    SniperClass {
        /// In the same block as the first trade of the token.
        Block0 = "block_0",
        Under1s = "under_1s",
        Under3s = "under_3s",
    }
}

wire_enum! {
    /// What the wallet did with the token since.
    SniperStatus {
        /// Still holds everything.
        Holding = "holding",
        /// Bought again and sold nothing.
        BoughtMore = "bought_more",
        SoldPartial = "sold_partial",
        SoldAll = "sold_all",
        Unknown = "unknown",
    }
}

wire_enum! {
    /// An event of the sniper stream and of sniper webhooks.
    SniperEvent {
        /// The first buy.
        Snipe = "snipe",
        /// Buys the token again.
        SniperBuy = "sniper_buy",
        /// Sells a part.
        SniperSell = "sniper_sell",
        /// Sold everything.
        SniperExit = "sniper_exit",
    }
}

wire_enum! {
    /// Filter of [`Snipers::activity`].
    SniperActivityType {
        /// `Snipe` and `SniperBuy`.
        Buy = "buy",
        /// `SniperSell` and `SniperExit`.
        Sell = "sell",
        Snipe = "snipe",
        SniperBuy = "sniper_buy",
        SniperSell = "sniper_sell",
        SniperExit = "sniper_exit",
    }
}

wire_enum! {
    /// Ranking of [`Snipers::leaderboard`].
    SniperSort {
        /// The server default.
        RealizedPnl = "realized_pnl",
        /// Realized PnL minus fees.
        NetPnl = "net_pnl",
        Roi = "roi",
        WinRate = "win_rate",
        Snipes = "snipes",
        Volume = "volume",
    }
}

wire_enum! {
    /// Order of [`Snipers::snipes`].
    SnipesSort {
        /// Newest first, the server default.
        Time = "time",
        Pnl = "pnl",
        Roi = "roi",
        Hold = "hold",
    }
}

wire_enum! {
    /// Order of [`crate::Tokens::snipers`].
    TokenSnipersSort {
        /// The order of the first buys, the server default.
        Rank = "rank",
        Pnl = "pnl",
        Roi = "roi",
        Hold = "hold",
    }
}

wire_enum! {
    /// Role of a wallet among the first buyers.
    FirstBuyerRole {
        Deployer = "deployer",
        Sniper = "sniper",
        /// Bought in the same block as others.
        SameBlockGroup = "same_block_group",
        EarlyBuyer = "early_buyer",
    }
}

wire_enum! {
    /// Interval of [`crate::Tokens::sniper_chart`].
    SniperChartInterval {
        S1 = "1s",
        S5 = "5s",
        /// The server default.
        S15 = "15s",
        S30 = "30s",
        M1 = "1m",
        M5 = "5m",
        M15 = "15m",
        H1 = "1h",
        H4 = "4h",
        D1 = "1d",
    }
}

// ── answers ──────────────────────────────────────────────────────────────────

/// Data starts at `tracking_since`: longer periods only hold data since then.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperCoverage {
    #[serde(default)]
    pub tracking_since: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Where the wallet got its first money from. Only `status` is set while it is pending.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperWalletInfo {
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub funded_by: Option<String>,
    #[serde(default)]
    pub funded_by_name: Option<String>,
    #[serde(default)]
    pub funded_by_type: Option<String>,
    #[serde(default)]
    pub funded_by_deployer: Option<bool>,
    #[serde(default)]
    pub funded_at: Option<String>,
    #[serde(default)]
    pub funded_amount: Option<f64>,
    #[serde(default)]
    pub funded_currency: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub wallet_age_days: Option<i64>,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub platform_source: Option<String>,
    #[serde(default)]
    pub checked_at: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// The first buy of a wallet in a token.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SnipeEntry {
    #[serde(rename = "class", default, deserialize_with = "lenient")]
    pub entry_class: Option<SniperClass>,
    #[serde(default)]
    pub seconds_after_launch: Option<f64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub blocks_after_launch: Option<i64>,
    #[serde(default)]
    pub time_source: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub buyer_rank: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub block: Option<i64>,
    #[serde(default)]
    pub signature: Option<String>,
    #[serde(default)]
    pub timestamp: Option<String>,
    #[serde(default)]
    pub amount: Option<f64>,
    #[serde(default)]
    pub invested: Option<f64>,
    #[serde(default)]
    pub invested_usd: Option<f64>,
    #[serde(default)]
    pub price_usd: Option<f64>,
    #[serde(default)]
    pub market_cap_usd: Option<f64>,
    #[serde(default)]
    pub supply_pct: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// All tracked buys and sells of the wallet in the token.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SnipeTotals {
    #[serde(default, deserialize_with = "lenient_i64")]
    pub buys: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub sells: Option<i64>,
    #[serde(default)]
    pub amount_bought: Option<f64>,
    #[serde(default)]
    pub amount_sold: Option<f64>,
    #[serde(default)]
    pub sold_pct: Option<f64>,
    #[serde(default)]
    pub invested: Option<f64>,
    #[serde(default)]
    pub invested_usd: Option<f64>,
    #[serde(default)]
    pub proceeds: Option<f64>,
    #[serde(default)]
    pub proceeds_usd: Option<f64>,
    #[serde(default)]
    pub avg_buy_price_usd: Option<f64>,
    #[serde(default)]
    pub avg_sell_price_usd: Option<f64>,
    #[serde(default)]
    pub net_flow_usd: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// What the wallet still holds.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SnipeHolding {
    #[serde(default, deserialize_with = "lenient")]
    pub status: Option<SniperStatus>,
    #[serde(default)]
    pub balance: Option<f64>,
    #[serde(default)]
    pub balance_source: Option<String>,
    #[serde(default)]
    pub held_by: Option<String>,
    #[serde(default)]
    pub supply_pct: Option<f64>,
    #[serde(default)]
    pub value_usd: Option<f64>,
    #[serde(default)]
    pub price_at: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Proceeds minus invested of the tracked trades. `net_usd` is realized minus fees.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SnipePnl {
    #[serde(default)]
    pub realized: Option<f64>,
    #[serde(default)]
    pub realized_usd: Option<f64>,
    #[serde(default)]
    pub unrealized_usd: Option<f64>,
    #[serde(default)]
    pub total_usd: Option<f64>,
    #[serde(default)]
    pub fees_usd: Option<f64>,
    #[serde(default)]
    pub net_usd: Option<f64>,
    #[serde(default)]
    pub roi_pct: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `hold_seconds` is `None` until everything is sold, `holding_since_seconds` after that.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SnipeTiming {
    #[serde(default)]
    pub first_buy_at: Option<String>,
    #[serde(default)]
    pub last_buy_at: Option<String>,
    #[serde(default)]
    pub first_sell_at: Option<String>,
    #[serde(default)]
    pub last_sell_at: Option<String>,
    #[serde(default)]
    pub first_sell_after_seconds: Option<f64>,
    #[serde(default)]
    pub hold_seconds: Option<f64>,
    #[serde(default)]
    pub holding_since_seconds: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// One trade. `value` is in the currency of the chain, `realized_usd` is there on sells.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperTrade {
    #[serde(rename = "type", default)]
    pub trade_type: Option<String>,
    #[serde(default)]
    pub signature: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub block: Option<i64>,
    #[serde(default)]
    pub timestamp: Option<String>,
    #[serde(default)]
    pub amount: Option<f64>,
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub value_usd: Option<f64>,
    #[serde(default)]
    pub price_usd: Option<f64>,
    #[serde(default)]
    pub fees_usd: Option<f64>,
    #[serde(default)]
    pub seconds_after_launch: Option<f64>,
    #[serde(default)]
    pub realized_usd: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `launchpad` can be `None`, mostly on bnb and eth.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SnipedToken {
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
    pub migrated: Option<bool>,
    #[serde(default)]
    pub rugged: Option<bool>,
    #[serde(default)]
    pub total_supply: Option<f64>,
    #[serde(default)]
    pub market_cap_usd: Option<f64>,
    #[serde(default)]
    pub ath_market_cap_usd: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// The token of an event.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperTokenRef {
    #[serde(default)]
    pub mint: Option<String>,
    #[serde(default)]
    pub token_symbol: Option<String>,
    #[serde(default)]
    pub launchpad: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// The dev of a token. `sniped_launches_of_this_dev` is there on snipes, `launches_total` on
/// [`crate::Deployers::snipers`] instead of `launches`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SnipedDeployer {
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub tier: Option<DeployerTier>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub launches: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub launches_total: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub sniped_launches_of_this_dev: Option<i64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// One snipe in short.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SnipeResult {
    #[serde(default)]
    pub mint: Option<String>,
    #[serde(default)]
    pub token_symbol: Option<String>,
    #[serde(default)]
    pub realized_usd: Option<f64>,
    #[serde(default)]
    pub roi_pct: Option<f64>,
    #[serde(default)]
    pub hold_seconds: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Numbers of one wallet within the period. `first_seen_at`, `open_positions` and `tracked_since`
/// are only there on the profile.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperSummary {
    #[serde(default)]
    pub confirmed_sniper: Option<bool>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub snipes: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub distinct_deployers: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub trades: Option<i64>,
    #[serde(default)]
    pub invested_usd: Option<f64>,
    #[serde(default)]
    pub proceeds_usd: Option<f64>,
    #[serde(default)]
    pub volume_usd: Option<f64>,
    #[serde(default)]
    pub realized_pnl_usd: Option<f64>,
    #[serde(default)]
    pub net_pnl_usd: Option<f64>,
    #[serde(default)]
    pub unsold_value_usd: Option<f64>,
    #[serde(default)]
    pub roi_pct: Option<f64>,
    #[serde(default)]
    pub win_rate_pct: Option<f64>,
    #[serde(default)]
    pub win_rate_incl_unsold_pct: Option<f64>,
    #[serde(default)]
    pub avg_buy_usd: Option<f64>,
    #[serde(default)]
    pub median_hold_seconds: Option<f64>,
    #[serde(default)]
    pub median_entry_seconds: Option<f64>,
    #[serde(default)]
    pub block_0_pct: Option<f64>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub top_snipes: Vec<SnipeResult>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub labels: Vec<String>,
    #[serde(default)]
    pub funded_by_name: Option<String>,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub last_active_at: Option<String>,
    #[serde(default)]
    pub first_seen_at: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub open_positions: Option<i64>,
    #[serde(default)]
    pub tracked_since: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// One ranked sniper.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperLeaderboardEntry {
    #[serde(default, deserialize_with = "lenient_i64")]
    pub rank: Option<i64>,
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default)]
    pub confirmed_sniper: Option<bool>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub snipes: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub distinct_deployers: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub trades: Option<i64>,
    #[serde(default)]
    pub invested_usd: Option<f64>,
    #[serde(default)]
    pub proceeds_usd: Option<f64>,
    #[serde(default)]
    pub volume_usd: Option<f64>,
    #[serde(default)]
    pub realized_pnl_usd: Option<f64>,
    #[serde(default)]
    pub net_pnl_usd: Option<f64>,
    #[serde(default)]
    pub unsold_value_usd: Option<f64>,
    #[serde(default)]
    pub roi_pct: Option<f64>,
    #[serde(default)]
    pub win_rate_pct: Option<f64>,
    #[serde(default)]
    pub win_rate_incl_unsold_pct: Option<f64>,
    #[serde(default)]
    pub avg_buy_usd: Option<f64>,
    #[serde(default)]
    pub median_hold_seconds: Option<f64>,
    #[serde(default)]
    pub median_entry_seconds: Option<f64>,
    #[serde(default)]
    pub block_0_pct: Option<f64>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub top_snipes: Vec<SnipeResult>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub labels: Vec<String>,
    #[serde(default)]
    pub funded_by_name: Option<String>,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub last_active_at: Option<String>,
    #[serde(default)]
    pub first_seen_at: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub open_positions: Option<i64>,
    #[serde(default)]
    pub tracked_since: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of `GET /v1/snipers/leaderboard`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperLeaderboardResponse {
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub period: Option<SniperPeriod>,
    #[serde(default, deserialize_with = "lenient")]
    pub sort: Option<SniperSort>,
    #[serde(default)]
    pub generated_at: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub coverage: SniperCoverage,
    #[serde(default, deserialize_with = "null_as_default")]
    pub leaderboard: Vec<SniperLeaderboardEntry>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of `GET /v1/snipers/profile`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperProfileResponse {
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub period: Option<SniperPeriod>,
    /// When this profile was calculated. For very active wallets up to a few hours old.
    #[serde(default)]
    pub generated_at: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub summary: SniperSummary,
    #[serde(default, deserialize_with = "null_as_default")]
    pub speed: SniperSpeed,
    #[serde(default, deserialize_with = "null_as_default")]
    pub holding: SniperHoldTimes,
    #[serde(default, deserialize_with = "null_as_default")]
    pub size: SniperBuySize,
    #[serde(default, deserialize_with = "null_as_default")]
    pub distribution: SniperDistribution,
    #[serde(default, deserialize_with = "null_as_default")]
    pub performance: SniperPerformance,
    #[serde(default, deserialize_with = "null_as_default")]
    pub highlights: SniperHighlights,
    #[serde(default, deserialize_with = "null_as_default")]
    pub behaviour: SniperBehaviour,
    #[serde(default, deserialize_with = "null_as_default")]
    pub identity: SniperIdentity,
    #[serde(default)]
    pub wallet_info: Option<SniperWalletInfo>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// One token the wallet sniped. `trades` only with `include_trades`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct Snipe {
    #[serde(default, deserialize_with = "null_as_default")]
    pub token: SnipedToken,
    #[serde(default, deserialize_with = "null_as_default")]
    pub deployer: SnipedDeployer,
    #[serde(default, deserialize_with = "null_as_default")]
    pub entry: SnipeEntry,
    #[serde(default, deserialize_with = "null_as_default")]
    pub totals: SnipeTotals,
    #[serde(default, deserialize_with = "null_as_default")]
    pub holding: SnipeHolding,
    #[serde(default, deserialize_with = "null_as_default")]
    pub pnl: SnipePnl,
    #[serde(default, deserialize_with = "null_as_default")]
    pub timing: SnipeTiming,
    #[serde(default)]
    pub data_quality: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub trades: Vec<SniperTrade>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of `GET /v1/snipers/snipes`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SnipesResponse {
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub snipes: Vec<Snipe>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `sold_pct` and `hold_seconds` are there on sells.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperActivityEvent {
    #[serde(rename = "type", default)]
    pub trade_type: Option<String>,
    #[serde(default)]
    pub signature: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub block: Option<i64>,
    #[serde(default)]
    pub timestamp: Option<String>,
    #[serde(default)]
    pub amount: Option<f64>,
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub value_usd: Option<f64>,
    #[serde(default)]
    pub price_usd: Option<f64>,
    #[serde(default)]
    pub fees_usd: Option<f64>,
    #[serde(default)]
    pub seconds_after_launch: Option<f64>,
    #[serde(default)]
    pub realized_usd: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    pub event: Option<SniperEvent>,
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub token: SniperTokenRef,
    #[serde(default)]
    pub market_cap_usd: Option<f64>,
    #[serde(default)]
    pub dex: Option<String>,
    #[serde(default)]
    pub sold_pct: Option<f64>,
    #[serde(default)]
    pub hold_seconds: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of `GET /v1/snipers/activity`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperActivityResponse {
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub events: Vec<SniperActivityEvent>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// The results of one day (UTC).
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperCalendarDay {
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub snipes: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub buys: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub sells: Option<i64>,
    #[serde(default)]
    pub volume_usd: Option<f64>,
    #[serde(default)]
    pub invested_usd: Option<f64>,
    #[serde(default)]
    pub proceeds_usd: Option<f64>,
    #[serde(default)]
    pub realized_pnl_usd: Option<f64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub wins: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub losses: Option<i64>,
    #[serde(default)]
    pub cumulative_pnl_usd: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of `GET /v1/snipers/calendar`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperCalendarResponse {
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub days: Vec<SniperCalendarDay>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// A sniper that probably belongs to the same person. A strong hint, not proof.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct LinkedSniper {
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub link_reasons: Vec<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub shared_tokens: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub same_block_tokens: Option<i64>,
    #[serde(default)]
    pub similarity_pct: Option<f64>,
    #[serde(default)]
    pub same_private_funder: Option<bool>,
    #[serde(default)]
    pub funded_by: Option<String>,
    #[serde(default)]
    pub funded_by_type: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub funder_wallets: Option<i64>,
    #[serde(default)]
    pub funder_high_activity: Option<bool>,
    #[serde(default)]
    pub last_together_at: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of `GET /v1/snipers/linked`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct LinkedSnipersResponse {
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub linked_snipers: Vec<LinkedSniper>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of `GET /v1/snipers/stats`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperStatsResponse {
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub period: Option<SniperPeriod>,
    #[serde(default)]
    pub generated_at: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub coverage: SniperCoverage,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub launches: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub sniped_launches: Option<i64>,
    #[serde(default)]
    pub sniped_pct: Option<f64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub snipes: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub active_snipers: Option<i64>,
    #[serde(default)]
    pub invested_usd: Option<f64>,
    #[serde(default)]
    pub realized_pnl_usd: Option<f64>,
    #[serde(default)]
    pub win_rate_pct: Option<f64>,
    #[serde(default)]
    pub median_hold_seconds: Option<f64>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub by_launchpad: Vec<SniperGroupStats>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub by_deployer_tier: Vec<SniperGroupStats>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// All snipers of one token added up.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct TokenSniperSummary {
    #[serde(default, deserialize_with = "lenient_i64")]
    pub snipers_total: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub confirmed_snipers: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub block_0: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub under_1s: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub under_3s: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub still_holding: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub bought_more: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub sold_partial: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub sold_all: Option<i64>,
    #[serde(default)]
    pub initial_supply_pct: Option<f64>,
    #[serde(default)]
    pub held_supply_pct: Option<f64>,
    #[serde(default)]
    pub peak_supply_pct: Option<f64>,
    #[serde(default)]
    pub peak_at: Option<String>,
    #[serde(default)]
    pub invested_usd: Option<f64>,
    #[serde(default)]
    pub proceeds_usd: Option<f64>,
    #[serde(default)]
    pub realized_pnl_usd: Option<f64>,
    #[serde(default)]
    pub median_entry_seconds: Option<f64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub same_block_buyers: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub funded_by_deployer: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub kols: Option<i64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// One sniper of a token.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct TokenSniper {
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub confirmed_sniper: Option<bool>,
    #[serde(default)]
    pub win_rate_pct: Option<f64>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub labels: Vec<String>,
    #[serde(default)]
    pub wallet_info: Option<SniperWalletInfo>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub entry: SnipeEntry,
    #[serde(default, deserialize_with = "null_as_default")]
    pub totals: SnipeTotals,
    #[serde(default, deserialize_with = "null_as_default")]
    pub holding: SnipeHolding,
    #[serde(default, deserialize_with = "null_as_default")]
    pub pnl: SnipePnl,
    #[serde(default, deserialize_with = "null_as_default")]
    pub timing: SnipeTiming,
    #[serde(default)]
    pub data_quality: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub trades: Vec<SniperTrade>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of `GET /v1/tokens/snipers`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct TokenSnipersResponse {
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub token: SnipedToken,
    #[serde(default, deserialize_with = "null_as_default")]
    pub deployer: SnipedDeployer,
    #[serde(default, deserialize_with = "null_as_default")]
    pub summary: TokenSniperSummary,
    #[serde(default, deserialize_with = "null_as_default")]
    pub snipers: Vec<TokenSniper>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// One of the first 100 buyers of a token.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct TokenFirstBuyer {
    #[serde(default, deserialize_with = "lenient_i64")]
    pub rank: Option<i64>,
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub role: Option<FirstBuyerRole>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub labels: Vec<String>,
    #[serde(default)]
    pub win_rate_pct: Option<f64>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub entry: SnipeEntry,
    #[serde(default, deserialize_with = "null_as_default")]
    pub totals: SnipeTotals,
    #[serde(default, deserialize_with = "null_as_default")]
    pub holding: SnipeHolding,
    #[serde(default, deserialize_with = "null_as_default")]
    pub pnl: SnipePnl,
    #[serde(default, deserialize_with = "null_as_default")]
    pub timing: SnipeTiming,
    #[serde(default)]
    pub data_quality: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// All listed buyers added up.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct FirstBuyersSummary {
    #[serde(default, deserialize_with = "lenient_i64")]
    pub total: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub holding: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub bought_more: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub sold_partial: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub sold_all: Option<i64>,
    #[serde(default)]
    pub held_supply_pct: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of `GET /v1/tokens/first-buyers`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct FirstBuyersResponse {
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub token: SnipedToken,
    #[serde(default, deserialize_with = "null_as_default")]
    pub summary: FirstBuyersSummary,
    #[serde(default, deserialize_with = "null_as_default")]
    pub buyers: Vec<TokenFirstBuyer>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// One interval of the chart.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperChartPoint {
    #[serde(default)]
    pub time: Option<String>,
    #[serde(default)]
    pub held_supply_pct: Option<f64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub holders: Option<i64>,
    #[serde(default)]
    pub buy_volume_usd: Option<f64>,
    #[serde(default)]
    pub sell_volume_usd: Option<f64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub buyers: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub sellers: Option<i64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of `GET /v1/tokens/snipers/chart`. `token` is the token address.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperChartResponse {
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub interval: Option<SniperChartInterval>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub points: Vec<SniperChartPoint>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `found` is false and `summary` `None` for tokens not tracked since their launch.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct TokenSnipersBatchItem {
    #[serde(default)]
    pub mint: Option<String>,
    #[serde(default)]
    pub found: Option<bool>,
    #[serde(default)]
    pub summary: Option<TokenSniperSummary>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of `POST /v1/tokens/snipers/batch`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct TokenSnipersBatchResponse {
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub tokens: Vec<TokenSnipersBatchItem>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// A wallet that snipes this dev again and again.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerSniper {
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub sniped_launches: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub launches_total: Option<i64>,
    #[serde(default)]
    pub share_pct: Option<f64>,
    #[serde(default)]
    pub median_entry_seconds: Option<f64>,
    #[serde(default)]
    pub median_hold_seconds: Option<f64>,
    #[serde(default)]
    pub realized_pnl_usd: Option<f64>,
    #[serde(default)]
    pub only_this_dev: Option<bool>,
    #[serde(default)]
    pub funded_by_deployer: Option<bool>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of `GET /v1/deployers/snipers`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerSnipersResponse {
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub deployer: SnipedDeployer,
    #[serde(default, deserialize_with = "null_as_default")]
    pub snipers: Vec<DeployerSniper>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `observed` is false when the wallet was never seen as a sniper on this chain.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct WalletClassification {
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default)]
    pub observed: Option<bool>,
    #[serde(default)]
    pub is_sniper: Option<bool>,
    #[serde(default)]
    pub confirmed_sniper: Option<bool>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub snipes_30d: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub distinct_deployers_30d: Option<i64>,
    #[serde(default)]
    pub win_rate_pct: Option<f64>,
    #[serde(default)]
    pub realized_pnl_usd: Option<f64>,
    #[serde(default)]
    pub median_hold_seconds: Option<f64>,
    #[serde(default)]
    pub is_kol: Option<bool>,
    #[serde(default)]
    pub is_smart_money: Option<bool>,
    #[serde(default)]
    pub is_deployer: Option<bool>,
    #[serde(default, deserialize_with = "lenient")]
    pub deployer_tier: Option<DeployerTier>,
    #[serde(default)]
    pub wallet_info: Option<SniperWalletInfo>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of `POST /v1/wallets/classify`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct ClassifyWalletsResponse {
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub wallets: Vec<WalletClassification>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// The record of the wallet, sent with a snipe.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperStreamStats {
    #[serde(default)]
    pub confirmed_sniper: Option<bool>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub snipes_30d: Option<i64>,
    #[serde(default)]
    pub win_rate_pct: Option<f64>,
    #[serde(default)]
    pub median_hold_seconds: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// `data` of a stream event and of a sniper webhook.
///
/// `Snipe`: `deployer`, `entry`, `sniper`, `wallet_info`. `SniperBuy`: `trade`, `totals`, `holding`.
/// `SniperSell`: `trade`, `holding`, `sold_pct`, `proceeds_usd`, `realized_usd`, `hold_seconds`,
/// `previous_supply_pct`, `total_sniper_supply_pct`. `SniperExit`: `exit_type`, `trade`, `totals`, `pnl`,
/// `timing`. Blocks that an event does not have are empty.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperStreamData {
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub timestamp: Option<String>,
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default)]
    pub token: Option<SniperTokenRef>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub deployer: SnipedDeployer,
    #[serde(default, deserialize_with = "null_as_default")]
    pub entry: SnipeEntry,
    #[serde(default, deserialize_with = "null_as_default")]
    pub sniper: SniperStreamStats,
    #[serde(default)]
    pub wallet_info: Option<SniperWalletInfo>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub trade: SniperTrade,
    #[serde(default, deserialize_with = "null_as_default")]
    pub totals: SnipeTotals,
    #[serde(default, deserialize_with = "null_as_default")]
    pub holding: SnipeHolding,
    #[serde(default)]
    pub sold_pct: Option<f64>,
    #[serde(default)]
    pub proceeds_usd: Option<f64>,
    #[serde(default)]
    pub realized_usd: Option<f64>,
    #[serde(default)]
    pub hold_seconds: Option<f64>,
    #[serde(default)]
    pub previous_supply_pct: Option<f64>,
    #[serde(default)]
    pub total_sniper_supply_pct: Option<f64>,
    #[serde(default)]
    pub exit_type: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub pnl: SnipePnl,
    #[serde(default, deserialize_with = "null_as_default")]
    pub timing: SnipeTiming,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// An event delivered on the `sniper.<chain>` websocket channel. For other messages
/// [`SniperStreamMessage::parse`] returns `None`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperStreamMessage {
    #[serde(default)]
    pub success: Option<bool>,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub event: Option<SniperEvent>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub data: SniperStreamData,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// How early a sniper buys.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperSpeed {
    #[serde(default)]
    pub median_entry_seconds: Option<f64>,
    #[serde(default)]
    pub block_0_pct: Option<f64>,
    #[serde(default)]
    pub under_1s_pct: Option<f64>,
    #[serde(default)]
    pub under_3s_pct: Option<f64>,
    #[serde(default)]
    pub median_buyer_rank: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// How long a sniper holds.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperHoldTimes {
    #[serde(default)]
    pub median_hold_seconds: Option<f64>,
    #[serde(default)]
    pub avg_hold_seconds: Option<f64>,
    #[serde(default)]
    pub median_first_sell_seconds: Option<f64>,
    #[serde(default)]
    pub sold_under_1m_pct: Option<f64>,
    #[serde(default)]
    pub sold_under_5m_pct: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// How much a sniper spends on a snipe.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperBuySize {
    #[serde(default)]
    pub avg_buy_usd: Option<f64>,
    #[serde(default)]
    pub median_buy_usd: Option<f64>,
    #[serde(default)]
    pub max_buy_usd: Option<f64>,
    #[serde(default)]
    pub fees_usd: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Number of snipes per group, for example `by_roi["50_200"]`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperDistribution {
    #[serde(default, deserialize_with = "null_as_default")]
    pub by_roi: HashMap<String, i64>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub by_market_cap_usd: HashMap<String, i64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// The result of one day (UTC).
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperDayResult {
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub realized_pnl_usd: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Best and worst day, streaks and drawdown.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperPerformance {
    #[serde(default)]
    pub best_day: Option<SniperDayResult>,
    #[serde(default)]
    pub worst_day: Option<SniperDayResult>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub win_streak: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub loss_streak: Option<i64>,
    #[serde(default)]
    pub max_drawdown_usd: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// The most remarkable snipes. The first two have `roi_pct`, the others `hold_seconds`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperHighlights {
    #[serde(default)]
    pub biggest_winner: Option<SnipeResult>,
    #[serde(default)]
    pub biggest_loser: Option<SnipeResult>,
    #[serde(default)]
    pub fastest_flip: Option<SnipeResult>,
    #[serde(default)]
    pub longest_hold: Option<SnipeResult>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Snipes of one wallet on one launchpad.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperLaunchpadSplit {
    #[serde(default)]
    pub launchpad: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub snipes: Option<i64>,
    #[serde(default)]
    pub realized_usd: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Snipes of one wallet at one dev.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperDeployerSplit {
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub tier: Option<DeployerTier>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub snipes: Option<i64>,
    #[serde(default)]
    pub realized_usd: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Where and when a sniper is active.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperBehaviour {
    #[serde(default, deserialize_with = "null_as_default")]
    pub launchpads: Vec<SniperLaunchpadSplit>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub active_hours_utc: Vec<i64>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub top_deployers: Vec<SniperDeployerSplit>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub deployer_tier_split: HashMap<String, i64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// What else is known about the wallet.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperIdentity {
    #[serde(default)]
    pub is_kol: Option<bool>,
    #[serde(default)]
    pub kol_name: Option<String>,
    #[serde(default)]
    pub is_smart_money: Option<bool>,
    #[serde(default)]
    pub is_deployer: Option<bool>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub tokens_created: Option<i64>,
    #[serde(default)]
    pub native_balance: Option<f64>,
    #[serde(default)]
    pub native_balance_at: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Sniped launches of one launchpad or one deployer tier. `tier` is `None` for devs
/// without a known tier.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperGroupStats {
    #[serde(default)]
    pub launchpad: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub tier: Option<DeployerTier>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub launches: Option<i64>,
    #[serde(default)]
    pub sniped_pct: Option<f64>,
    #[serde(default)]
    pub realized_pnl_usd: Option<f64>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

impl SniperStreamMessage {
    /// Parses one text frame from the gateway. Returns `None` unless it is a
    /// sniper event (channel `sniper.*` with a known `event`).
    ///
    /// ```
    /// use cabalspy::{SniperEvent, SniperStreamMessage};
    ///
    /// let frame = r#"{"success": true, "channel": "sniper.solana", "event": "sniper_exit",
    ///                 "data": {"wallet": "W", "token": {"mint": "M"}, "exit_type": "sold_all"}}"#;
    /// let msg = SniperStreamMessage::parse(frame).unwrap();
    /// assert_eq!(msg.event, Some(SniperEvent::SniperExit));
    /// assert_eq!(msg.data.wallet.as_deref(), Some("W"));
    ///
    /// assert!(SniperStreamMessage::parse(r#"{"type": "subscribed", "stream": "sniper"}"#).is_none());
    /// ```
    pub fn parse(text: &str) -> Option<Self> {
        let msg: Self = serde_json::from_str(text).ok()?;
        let is_sniper = msg.channel.as_deref().is_some_and(|c| c.starts_with("sniper."));
        (is_sniper && msg.event.is_some()).then_some(msg)
    }
}

/// The body of a call from a webhook of type `sniper`. Check it with
/// [`crate::verify_webhook_signature`] before you trust it.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SniperWebhookEvent {
    /// The same on every attempt. Use it to skip duplicates.
    #[serde(default, deserialize_with = "null_as_default")]
    pub id: String,
    /// `None` for an event type this crate does not know yet.
    #[serde(default, deserialize_with = "lenient")]
    pub event: Option<SniperEvent>,
    #[serde(default)]
    pub created_at: Option<String>,
    /// True for events sent by [`crate::Webhooks::test`]. A test can show another
    /// wallet, and `data.token` is `None` when there was no recent event.
    #[serde(default, deserialize_with = "null_as_default")]
    pub test: bool,
    #[serde(default, deserialize_with = "null_as_default")]
    pub data: SniperStreamData,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

impl SniperWebhookEvent {
    /// Parses the raw request body.
    pub fn parse(body: &[u8]) -> Result<Self> {
        serde_json::from_slice(body).map_err(|err| Error::Decode(format!("webhook body: {err}")))
    }
}

// ── options ──────────────────────────────────────────────────────────────────

/// Filters for [`Snipers::leaderboard`]. `None` uses the server default.
#[derive(Debug, Clone, Default)]
pub struct SniperLeaderboardOpts {
    /// Server default 30 days.
    pub period: Option<SniperPeriod>,
    pub sort: Option<SniperSort>,
    pub min_snipes: Option<u32>,
    /// In percent.
    pub min_win_rate: Option<f64>,
    pub min_pnl_usd: Option<f64>,
    pub min_volume_usd: Option<f64>,
    pub max_median_hold_seconds: Option<f64>,
    pub launchpad: Option<String>,
    /// Leaves out tracked KOL wallets.
    pub exclude_kol: Option<bool>,
    /// 1 to 100, server default 50.
    pub limit: Option<u32>,
    pub cursor: Option<String>,
}

/// Filters for [`Snipers::snipes`]. `None` uses the server default.
#[derive(Debug, Clone, Default)]
pub struct SnipesOpts {
    /// Server default `All`.
    pub period: Option<SniperPeriod>,
    pub status: Option<SniperStatus>,
    pub entry_class: Option<SniperClass>,
    pub launchpad: Option<String>,
    /// Only tokens of this dev.
    pub deployer: Option<String>,
    pub min_invested_usd: Option<f64>,
    pub sort: Option<SnipesSort>,
    /// Adds every trade of each snipe.
    pub include_trades: bool,
    /// 1 to 100, server default 50.
    pub limit: Option<u32>,
    pub cursor: Option<String>,
}

/// Filters for [`Snipers::activity`]. All empty: every sniper of the chain.
#[derive(Debug, Clone, Default)]
pub struct SniperActivityOpts {
    /// One sniper wallet.
    pub address: Option<String>,
    /// One token.
    pub mint: Option<String>,
    /// The tokens of one dev.
    pub deployer: Option<String>,
    pub event_type: Option<SniperActivityType>,
    pub min_value_usd: Option<f64>,
    /// ISO 8601 (UTC) or Unix milliseconds.
    pub since: Option<String>,
    pub until: Option<String>,
    pub confirmed_only: Option<bool>,
    /// 1 to 100, server default 50.
    pub limit: Option<u32>,
    pub cursor: Option<String>,
}

/// Filters for [`Tokens::snipers`]. `None` uses the server default.
#[derive(Debug, Clone, Default)]
pub struct TokenSnipersOpts {
    pub status: Option<SniperStatus>,
    pub entry_class: Option<SniperClass>,
    pub sort: Option<TokenSnipersSort>,
    pub confirmed_only: Option<bool>,
    /// Adds every trade of each sniper.
    pub include_trades: bool,
    /// 1 to 100, server default 50.
    pub limit: Option<u32>,
    pub cursor: Option<String>,
}

/// Filters for [`Tokens::first_buyers`]. `None` uses the server default.
#[derive(Debug, Clone, Default)]
pub struct FirstBuyersOpts {
    pub role: Option<FirstBuyerRole>,
    pub status: Option<SniperStatus>,
    /// 1 to 100, server default 100.
    pub limit: Option<u32>,
    pub cursor: Option<String>,
}

fn sniper_query(chain: Chain, key: &str, value: &str) -> Result<Query> {
    check_sniper_chain(chain)?;
    let mut query = Query::new();
    push(&mut query, "blockchain", chain);
    push(&mut query, key, value);
    Ok(query)
}

fn check_list(list: &[&str], most: usize, name: &str) -> Result<()> {
    if list.is_empty() || list.len() > most {
        return Err(invalid(format!("{name} takes 1 to {most} entries, received {}", list.len())));
    }
    Ok(())
}

// ── endpoints ────────────────────────────────────────────────────────────────

/// Sniper endpoints on Solana, BNB Chain, Base, Ethereum and Robinhood Chain.
///
/// Per token: [`Tokens::snipers`], [`Tokens::first_buyers`],
/// [`Tokens::sniper_chart`] and [`Tokens::snipers_batch`]. Per dev:
/// [`Deployers::snipers`]. Any wallet: [`Wallets::classify`].
#[derive(Debug)]
pub struct Snipers<'a> {
    pub(crate) client: &'a CabalSpy,
}

impl Snipers<'_> {
    /// `GET /v1/snipers/leaderboard` — the best snipers of a chain.
    pub async fn leaderboard(
        &self,
        chain: Chain,
        opts: SniperLeaderboardOpts,
    ) -> Result<Envelope<SniperLeaderboardResponse>> {
        check_sniper_chain(chain)?;
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push_opt(&mut query, "period", opts.period);
        push_opt(&mut query, "sort", opts.sort);
        push_opt(&mut query, "min_snipes", opts.min_snipes);
        push_opt(&mut query, "min_win_rate", opts.min_win_rate);
        push_opt(&mut query, "min_pnl_usd", opts.min_pnl_usd);
        push_opt(&mut query, "min_volume_usd", opts.min_volume_usd);
        push_opt(&mut query, "max_median_hold_seconds", opts.max_median_hold_seconds);
        push_opt(&mut query, "launchpad", opts.launchpad);
        push_opt(&mut query, "exclude_kol", opts.exclude_kol);
        push_opt(&mut query, "limit", opts.limit);
        push_opt(&mut query, "cursor", opts.cursor);
        self.client.get("/snipers/leaderboard", query).await
    }

    /// `GET /v1/snipers/profile` — speed, holding time, size, results and origin
    /// of a sniper. Server default 30 days. A wallet never seen as a sniper on
    /// the chain is [`Error::NotFound`] (`sniper_not_found`).
    pub async fn profile(
        &self,
        chain: Chain,
        address: &str,
        period: Option<SniperPeriod>,
    ) -> Result<Envelope<SniperProfileResponse>> {
        let mut query = sniper_query(chain, "address", address)?;
        push_opt(&mut query, "period", period);
        self.client.get("/snipers/profile", query).await
    }

    /// `GET /v1/snipers/snipes` — every token the wallet sniped, with entry,
    /// totals, holding and PnL.
    pub async fn snipes(&self, chain: Chain, address: &str, opts: SnipesOpts) -> Result<Envelope<SnipesResponse>> {
        let mut query = sniper_query(chain, "address", address)?;
        push_opt(&mut query, "period", opts.period);
        push_opt(&mut query, "status", opts.status);
        push_opt(&mut query, "class", opts.entry_class);
        push_opt(&mut query, "launchpad", opts.launchpad);
        push_opt(&mut query, "deployer", opts.deployer);
        push_opt(&mut query, "min_invested_usd", opts.min_invested_usd);
        push_opt(&mut query, "sort", opts.sort);
        push_opt(&mut query, "include", opts.include_trades.then_some("trades"));
        push_opt(&mut query, "limit", opts.limit);
        push_opt(&mut query, "cursor", opts.cursor);
        self.client.get("/snipers/snipes", query).await
    }

    /// `GET /v1/snipers/activity` — buys and sells of snipers, newest first.
    pub async fn activity(&self, chain: Chain, opts: SniperActivityOpts) -> Result<Envelope<SniperActivityResponse>> {
        check_sniper_chain(chain)?;
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push_opt(&mut query, "address", opts.address);
        push_opt(&mut query, "mint", opts.mint);
        push_opt(&mut query, "deployer", opts.deployer);
        push_opt(&mut query, "type", opts.event_type);
        push_opt(&mut query, "min_value_usd", opts.min_value_usd);
        push_opt(&mut query, "since", opts.since);
        push_opt(&mut query, "until", opts.until);
        push_opt(&mut query, "confirmed_only", opts.confirmed_only);
        push_opt(&mut query, "limit", opts.limit);
        push_opt(&mut query, "cursor", opts.cursor);
        self.client.get("/snipers/activity", query).await
    }

    /// `GET /v1/snipers/calendar` — results day by day (UTC). `from` and `to`
    /// are days like `2026-12-29`; `None` for the last 30 days.
    pub async fn calendar(
        &self,
        chain: Chain,
        address: &str,
        from: Option<&str>,
        to: Option<&str>,
    ) -> Result<Envelope<SniperCalendarResponse>> {
        let mut query = sniper_query(chain, "address", address)?;
        push_opt(&mut query, "from", from);
        push_opt(&mut query, "to", to);
        self.client.get("/snipers/calendar", query).await
    }

    /// `GET /v1/snipers/linked` — snipers that probably belong together, by the
    /// same private funder or by buying together. A strong hint, not proof.
    pub async fn linked(
        &self,
        chain: Chain,
        address: &str,
        limit: Option<u32>,
        cursor: Option<&str>,
    ) -> Result<Envelope<LinkedSnipersResponse>> {
        let mut query = sniper_query(chain, "address", address)?;
        push_opt(&mut query, "limit", limit);
        push_opt(&mut query, "cursor", cursor);
        self.client.get("/snipers/linked", query).await
    }

    /// `GET /v1/snipers/stats` — how many launches of a chain get sniped, and how
    /// the snipers do. Server default 1 day.
    pub async fn stats(&self, chain: Chain, period: Option<SniperPeriod>) -> Result<Envelope<SniperStatsResponse>> {
        check_sniper_chain(chain)?;
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push_opt(&mut query, "period", period);
        self.client.get("/snipers/stats", query).await
    }
}

impl Tokens<'_> {
    /// `GET /v1/tokens/snipers` — the snipers of one token, and all of them
    /// summed up.
    pub async fn snipers(
        &self,
        chain: Chain,
        mint: &str,
        opts: TokenSnipersOpts,
    ) -> Result<Envelope<TokenSnipersResponse>> {
        let mut query = sniper_query(chain, "mint", mint)?;
        push_opt(&mut query, "status", opts.status);
        push_opt(&mut query, "class", opts.entry_class);
        push_opt(&mut query, "sort", opts.sort);
        push_opt(&mut query, "confirmed_only", opts.confirmed_only);
        push_opt(&mut query, "include", opts.include_trades.then_some("trades"));
        push_opt(&mut query, "limit", opts.limit);
        push_opt(&mut query, "cursor", opts.cursor);
        self.client.get("/tokens/snipers", query).await
    }

    /// `GET /v1/tokens/first-buyers` — the first 100 buyers of a token.
    pub async fn first_buyers(
        &self,
        chain: Chain,
        mint: &str,
        opts: FirstBuyersOpts,
    ) -> Result<Envelope<FirstBuyersResponse>> {
        let mut query = sniper_query(chain, "mint", mint)?;
        push_opt(&mut query, "role", opts.role);
        push_opt(&mut query, "status", opts.status);
        push_opt(&mut query, "limit", opts.limit);
        push_opt(&mut query, "cursor", opts.cursor);
        self.client.get("/tokens/first-buyers", query).await
    }

    /// `GET /v1/tokens/snipers/chart` — supply held and volume traded by the
    /// snipers over time. At most 1000 points, the newest ones.
    pub async fn sniper_chart(
        &self,
        chain: Chain,
        mint: &str,
        interval: Option<SniperChartInterval>,
    ) -> Result<Envelope<SniperChartResponse>> {
        let mut query = sniper_query(chain, "mint", mint)?;
        push_opt(&mut query, "interval", interval);
        self.client.get("/tokens/snipers/chart", query).await
    }

    /// `POST /v1/tokens/snipers/batch` — the sniper summary of up to 50 tokens.
    pub async fn snipers_batch(&self, chain: Chain, mints: &[&str]) -> Result<Envelope<TokenSnipersBatchResponse>> {
        check_sniper_chain(chain)?;
        check_list(mints, SNIPERS_BATCH_MAX_MINTS, "mints")?;
        let body = json!({ "blockchain": chain.as_str(), "mints": mints });
        self.client.post("/tokens/snipers/batch", body).await
    }
}

impl Deployers<'_> {
    /// `GET /v1/deployers/snipers` — wallets that snipe this dev again and again.
    pub async fn snipers(
        &self,
        chain: Chain,
        address: &str,
        limit: Option<u32>,
        cursor: Option<&str>,
    ) -> Result<Envelope<DeployerSnipersResponse>> {
        let mut query = sniper_query(chain, "address", address)?;
        push_opt(&mut query, "limit", limit);
        push_opt(&mut query, "cursor", cursor);
        self.client.get("/deployers/snipers", query).await
    }
}

impl Wallets<'_> {
    /// `POST /v1/wallets/classify` — is each wallet a sniper, KOL, smart money
    /// wallet or deployer? Up to 100 addresses.
    pub async fn classify(&self, chain: Chain, addresses: &[&str]) -> Result<Envelope<ClassifyWalletsResponse>> {
        check_sniper_chain(chain)?;
        check_list(addresses, CLASSIFY_MAX_ADDRESSES, "addresses")?;
        let body = json!({ "blockchain": chain.as_str(), "addresses": addresses });
        self.client.post("/wallets/classify", body).await
    }
}

// ── stream ───────────────────────────────────────────────────────────────────

/// A subscription to the sniper stream.
///
/// One subscription per channel: subscribing to the same channel again replaces
/// its filters. Each delivered event costs 1 credit, and without filters Solana
/// sends about 6 to 10 events per second, so set a filter.
///
/// ```
/// use cabalspy::{Chain, SniperEvent, SniperSubscription};
///
/// let sub = SniperSubscription {
///     chain: Some(Chain::Solana),
///     events: vec![SniperEvent::SniperExit],
///     confirmed_only: Some(true),
///     min_value_usd: Some(100.0),
///     ..Default::default()
/// };
/// let frame = sub.subscribe_message().unwrap().to_string();
/// assert!(frame.contains(r#""channel":"sniper.solana""#));
/// ```
#[derive(Debug, Clone, Default)]
pub struct SniperSubscription {
    /// `None` subscribes to `sniper.*`, every chain.
    pub chain: Option<Chain>,
    /// Empty for all four events.
    pub events: Vec<SniperEvent>,
    /// Only these sniper wallets, at most 500. Empty for every sniper.
    pub wallets: Vec<String>,
    /// Only these tokens, at most 500. Empty for every token.
    pub mints: Vec<String>,
    /// Only tokens of these devs, at most 500. Empty for every dev.
    pub deployers: Vec<String>,
    pub confirmed_only: Option<bool>,
    pub min_value_usd: Option<f64>,
    /// Only snipers whose first buy came within this time after the launch.
    pub max_entry_seconds: Option<f64>,
    /// In percent, 0 to 100.
    pub min_win_rate: Option<f64>,
}

impl SniperSubscription {
    /// `sniper.<chain>`, or `sniper.*` when no chain is set.
    pub fn channel(&self) -> String {
        match self.chain {
            Some(chain) => format!("sniper.{}", chain.as_str()),
            None => "sniper.*".to_string(),
        }
    }

    /// The `subscribe` frame. Fails before anything is sent for a chain without
    /// sniper data, more than 500 entries in a list or a value out of range.
    pub fn subscribe_message(&self) -> Result<Value> {
        if let Some(chain) = self.chain {
            check_sniper_chain(chain)?;
        }
        let mut message = json!({ "op": "subscribe", "channel": self.channel() });
        if !self.events.is_empty() {
            message["events"] = json!(self.events);
        }
        for (name, list) in [("wallets", &self.wallets), ("mints", &self.mints), ("deployers", &self.deployers)] {
            if list.len() > SNIPER_STREAM_MAX_LIST {
                return Err(invalid(format!(
                    "at most {SNIPER_STREAM_MAX_LIST} {name} per subscription, received {}",
                    list.len()
                )));
            }
            if !list.is_empty() {
                message[name] = json!(list);
            }
        }
        if let Some(confirmed_only) = self.confirmed_only {
            message["confirmed_only"] = json!(confirmed_only);
        }
        for (name, value, most) in [
            ("min_value_usd", self.min_value_usd, f64::MAX),
            ("max_entry_seconds", self.max_entry_seconds, f64::MAX),
            ("min_win_rate", self.min_win_rate, 100.0),
        ] {
            if let Some(value) = value {
                if !(0.0..=most).contains(&value) {
                    return Err(invalid(format!("{name} is out of range: {value}")));
                }
                message[name] = json!(value);
            }
        }
        Ok(message)
    }

    /// The `unsubscribe` frame for this subscription's channel.
    pub fn unsubscribe_message(&self) -> Value {
        json!({ "op": "unsubscribe", "channel": self.channel() })
    }

    /// Asks the gateway to list your sniper subscriptions.
    pub fn list_message() -> Value {
        json!({ "op": "subscriptions", "stream": "sniper" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_on_every_chain_is_a_bare_subscribe() {
        let message = SniperSubscription::default().subscribe_message().unwrap();
        assert_eq!(message, json!({ "op": "subscribe", "channel": "sniper.*" }));
        assert_eq!(SniperSubscription::list_message()["stream"], "sniper");
    }

    #[test]
    fn filters_are_sent_as_the_gateway_expects() {
        let sub = SniperSubscription {
            chain: Some(Chain::Bnb),
            events: vec![SniperEvent::Snipe, SniperEvent::SniperExit],
            wallets: vec!["W".into()],
            mints: vec!["M".into()],
            deployers: vec!["D".into()],
            confirmed_only: Some(true),
            min_value_usd: Some(100.0),
            max_entry_seconds: Some(1.0),
            min_win_rate: Some(60.0),
        };
        assert_eq!(
            sub.subscribe_message().unwrap(),
            json!({
                "op": "subscribe", "channel": "sniper.bnb", "events": ["snipe", "sniper_exit"],
                "wallets": ["W"], "mints": ["M"], "deployers": ["D"], "confirmed_only": true,
                "min_value_usd": 100.0, "max_entry_seconds": 1.0, "min_win_rate": 60.0
            })
        );
        assert_eq!(sub.unsubscribe_message(), json!({ "op": "unsubscribe", "channel": "sniper.bnb" }));
    }

    #[test]
    fn impossible_subscriptions_are_rejected_locally() {
        let bad = [
            SniperSubscription { chain: Some(Chain::Elysium), ..Default::default() },
            SniperSubscription { wallets: vec!["w".into(); 501], ..Default::default() },
            SniperSubscription { mints: vec!["m".into(); 501], ..Default::default() },
            SniperSubscription { min_win_rate: Some(101.0), ..Default::default() },
            SniperSubscription { max_entry_seconds: Some(-1.0), ..Default::default() },
        ];
        for sub in bad {
            assert!(matches!(sub.subscribe_message(), Err(Error::InvalidRequest { .. })), "{sub:?}");
        }
    }

    #[test]
    fn token_snipers_are_parsed() {
        let raw = r#"{"blockchain": "solana", "currency": "SOL", "token": {"mint": "M", "launchpad": null},
            "deployer": {"wallet": "D", "tier": "elite", "launches": 3},
            "summary": {"snipers_total": 2, "bought_more": 1, "held_supply_pct": 1.5},
            "snipers": [{"wallet": "W", "role": "sniper", "confirmed_sniper": true, "wallet_info": {"status": "pending"},
                "entry": {"class": "under_1s", "seconds_after_launch": 0.4, "buyer_rank": 3},
                "holding": {"status": "sold_partial", "supply_pct": null}, "pnl": {"net_usd": -2},
                "trades": [{"type": "buy", "value_usd": 10}], "new_field": 1}]}"#;
        let r: TokenSnipersResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(r.deployer.tier, Some(DeployerTier::Elite));
        assert_eq!(r.summary.bought_more, Some(1));
        let s = &r.snipers[0];
        assert_eq!(s.entry.entry_class, Some(SniperClass::Under1s));
        assert_eq!(s.holding.status, Some(SniperStatus::SoldPartial));
        assert_eq!(s.pnl.net_usd, Some(-2.0));
        assert_eq!(s.trades[0].trade_type.as_deref(), Some("buy"));
        assert_eq!(s.wallet_info.as_ref().unwrap().status.as_deref(), Some("pending"));
        assert!(s.extra.contains_key("new_field"));
    }

    #[test]
    fn stream_and_webhook_events_are_parsed() {
        let frame = r#"{"success": true, "channel": "sniper.solana", "event": "sniper_exit",
            "data": {"blockchain": "solana", "wallet": "W", "token": {"mint": "M"}, "exit_type": "sold_all",
                     "pnl": {"realized_usd": 12.5}, "timing": {"hold_seconds": 61}}}"#;
        let msg = SniperStreamMessage::parse(frame).unwrap();
        assert_eq!(msg.data.pnl.realized_usd, Some(12.5));
        assert_eq!(msg.data.timing.hold_seconds, Some(61.0));
        assert!(SniperStreamMessage::parse(r#"{"channel": "deployer.solana", "event": "snipe"}"#).is_none());
        assert!(SniperStreamMessage::parse("not json").is_none());

        let body = br#"{"id": "evt_1", "event": "snipe", "test": true, "data": {"wallet": "W", "token": null}}"#;
        let event = SniperWebhookEvent::parse(body).unwrap();
        assert_eq!(event.event, Some(SniperEvent::Snipe));
        assert!(event.test && event.data.token.is_none());
        assert!(SniperWebhookEvent::parse(b"nope").is_err());
    }
}
