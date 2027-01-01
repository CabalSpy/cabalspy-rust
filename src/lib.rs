//! # CabalSpy
//!
//! Official Rust client for the [CabalSpy API](https://docs.cabalspy.xyz): a realtime
//! multichain data layer for labeled wallets, covering Solana, BNB Chain, Base,
//! Ethereum, Robinhood Chain and Elysium.
//!
//! Track what Key Opinion Leaders, smart money wallets and whales are actually
//! buying, with PnL, holder data, cluster signals and bundle detection, and
//! check the token deployer behind a launch: tier, bond rate, rugs, dev sells
//! and creator fees.
//!
//! It also follows the snipers that buy a token within 3 seconds of its first
//! trade, see [`snipers`].
//!
//! The crate wraps the REST API and the webhooks. It does not open
//! websocket streams, see [`stream`].
//!
//! ```no_run
//! use cabalspy::{CabalSpy, Chain, Period, SignalMode, SignalOpts, WalletType, LeaderboardOpts};
//!
//! #[tokio::main]
//! async fn main() -> Result<(), cabalspy::Error> {
//!     let client = CabalSpy::from_env()?;
//!
//!     // Who is this wallet? Searches every chain and wallet type.
//!     let wallet = client.wallets().lookup("As7HjL7dzzvbRbaD3WCun47robib2kmAKRXMvjHkSMB5").await?;
//!     println!("{:?}", wallet.data);
//!
//!     // Best KOL wallets on Solana over 7 days.
//!     let board = client
//!         .wallets()
//!         .leaderboard(Chain::Solana, LeaderboardOpts {
//!             wallet_type: Some(WalletType::Kol),
//!             period: Some(Period::D7),
//!             limit: Some(25),
//!             ..Default::default()
//!         })
//!         .await?;
//!     println!("{}", board.pagination.map(|p| p.total).unwrap_or(0));
//!
//!     // Live cluster signals: five or more KOLs buying the same token within an hour.
//!     let signals = client
//!         .signals()
//!         .list(Chain::Solana, WalletType::Kol, SignalMode::Cluster, SignalOpts {
//!             min_wallets: Some(5),
//!             hours: Some(1),
//!             ..Default::default()
//!         })
//!         .await?;
//!     for signal in &signals.data.signals {
//!         println!("{:?} {:?}", signal.token.token_name, signal.window.wallet_count);
//!     }
//!     Ok(())
//! }
//! ```
//!
//! ## Try it without signing up
//!
//! [`CabalSpy::demo`] uses the public demo key, [`DEMO_API_KEY`]. Every response
//! then carries [`Envelope::demo`] with the remaining daily budget.
//!
//! ```no_run
//! # async fn run() -> Result<(), cabalspy::Error> {
//! use cabalspy::{CabalSpy, Chain, WalletType};
//!
//! let client = CabalSpy::demo()?;
//! let kols = client.wallets().list(Chain::Solana, WalletType::Kol, None, None).await?;
//! println!("{} left today", kols.demo.and_then(|d| d.remaining_today).unwrap_or(0));
//! # Ok(()) }
//! ```
//!
//! 20 requests per IP per UTC day shared with the websocket, data delayed by
//! 15 minutes, at most 5 rows per list. Once spent, requests fail with
//! [`Error::DemoLimit`]. A free test key with 1,000 realtime requests per month
//! is at <https://apidashboard.cabalspy.xyz/>.
//!
//! ## Chain coverage
//!
//! | Chain | Identifier | Currency | Wallet types |
//! |---|---|---|---|
//! | Solana | `Chain::Solana` | SOL | Kol, Smart, Whale |
//! | BNB Chain | `Chain::Bnb` | BNB | Kol, Smart |
//! | Base | `Chain::Base` | ETH | Kol, Smart |
//! | Ethereum | `Chain::Eth` | ETH | Kol, Smart |
//! | Robinhood Chain | `Chain::Rh` | ETH | Kol, Smart |
//! | Elysium | `Chain::Elysium` | HYPE | Kol, Smart |
//!
//! Impossible combinations are rejected before a request goes out, so a mistake
//! costs no credits:
//!
//! ```no_run
//! # use cabalspy::{CabalSpy, Chain, WalletType, Error};
//! # async fn run() -> Result<(), Error> {
//! # let client = CabalSpy::from_env()?;
//! let result = client.wallets().list(Chain::Eth, WalletType::Whale, None, None).await;
//! assert!(matches!(result, Err(Error::InvalidRequest { .. })));
//! # Ok(()) }
//! ```
//!
//! ## Token deployers
//!
//! [`CabalSpy::deployers`] covers the wallets that create tokens on Solana, BNB
//! Chain, Base, Ethereum and Robinhood Chain ([`DEPLOYER_CHAINS`]); Elysium is
//! rejected locally. [`Tokens::deployer`] starts from a token instead, and
//! [`Tokens::almost_bonded`] lists tokens close to completing their curve on
//! Solana, BNB Chain and Robinhood Chain ([`ALMOST_BONDED_CHAINS`]).
//!
//! The tiers from [`DeployerTier::Elite`] to [`DeployerTier::New`] come from the
//! bond history and exist on Solana, BNB Chain and Robinhood Chain. On Base and
//! Ethereum a deployer is `Unrated` or `Rugger`.
//!
//! ```no_run
//! # async fn run() -> Result<(), cabalspy::Error> {
//! use cabalspy::{CabalSpy, Chain, DeployerFeedOpts, DeployerEvent, DeployerTier};
//!
//! let client = CabalSpy::from_env()?;
//! let dev = client.tokens().deployer(Chain::Solana, "TOKEN_MINT").await?;
//! println!("{:?} {:?}%", dev.data.deployer.tier, dev.data.deployer.bond_rate_pct);
//!
//! let feed = client
//!     .deployers()
//!     .feed(Chain::Solana, DeployerFeedOpts {
//!         event: Some(DeployerEvent::Migration),
//!         min_tier: Some(DeployerTier::Good),
//!         ..Default::default()
//!     })
//!     .await?;
//! for e in &feed.data.events {
//!     println!("{:?} by {:?}", e.token.token_symbol, e.deployer.wallet);
//! }
//! # Ok(()) }
//! ```
//!
//! For live launches, migrations and dev trades build the subscribe frame with
//! [`DeployerSubscription`] and parse events with [`DeployerStreamMessage::parse`].
//! To get events without an open connection, use [`CabalSpy::webhooks`] and check
//! every call with [`verify_webhook_signature`].
//!
//! ## Market cap availability
//!
//! On REST, [`Tokens::stats`] and [`Tokens::holders`] return market cap and price
//! on every chain; `market_cap_source` says whether the value is live or taken from
//! the last tracked trade. `unrealized_pnl_*`, `remaining_*` and the entry market
//! cap are filled on Solana only, see [`Chain::has_rest_unrealized_pnl`]. Realized
//! PnL, invested amounts, holdings and counters work everywhere.
//!
//! The websocket gateway sends the unrealized values on every chain, and unlike
//! REST it does not zero them once a position is fully sold.
//!
//! ## Timestamps
//!
//! Timestamps inside `data` arrive as `"YYYY-MM-DD HH:MM:SS"` with no offset and
//! are UTC. Only `meta.timestamp` carries a `Z`. Use [`parse_api_timestamp`] rather
//! than assuming a format, and note that treating them as local time shifts every
//! value by the machine's offset.

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod client;
pub mod error;
pub mod models;
pub mod snipers;
pub mod stream;
pub mod webhooks;

pub use client::{
    AlmostBondedOpts, Analytics, BestTokensOpts, Bundle, CabalSpy, CabalSpyBuilder, Calls, CallsOpts,
    DeployerActivityOpts, DeployerFeedOpts, DeployerHistoryOpts, DeployerLeaderboardOpts, DeployerTokensOpts,
    Deployers, FeedOpts, HistoryOpts, LeaderboardOpts, MovementOpts, SignalHistoryOpts, Signals, SignalOpts,
    System, TokenOpts, Tokens, Transactions, Wallets, BATCH_MAX_ADDRESSES, BATCH_MAX_MINTS, DEFAULT_BASE_URL,
    DEFAULT_WS_URL, DEMO_API_KEY,
};
pub use error::{ApiErrorBody, Error, RateLimit, Result};
pub use models::{
    ActiveTokensSummary, AnalyticsMode, BestCall, BundleEntry, BundlePosition, BundleResponse, BundleWallet,
    Call, CallPerformance, CallStatsBlock, CallStatsPeriod, CallStatsResponse, CallTier, CallToken,
    CallTrigger, CallWallet, Chain, CountResponse, DemoInfo, DemoUpgrade, Envelope, FeedTransaction, HealthResponse, HoldingsAfter, MetaResponse,
    MoveCategory, Movement, MovementsList,
    Pagination, Period, PeriodStats, ResponseMeta, Signal, SignalMode, SignalTokenBlock,
    SignalWallet, SignalWindow, SignalsResponse, TokenBlock, TokenStats, TokenTrader, TotalHolders,
    TotalHoldings, TraderHoldings, TraderStats, TransactionsList, VolumeResponse, WalletProfile,
    WalletTracker, WalletType, WinRateDistribution, CHAINS,
};
pub use models::{
    DeployerActivityEvent, DeployerActivityResponse, DeployerActivityType, DeployerBestToken,
    DeployerBondingStats, DeployerCard, DeployerCoverage, DeployerCreatorFees, DeployerEvent, DeployerFeedEvent,
    DeployerFeedResponse, DeployerFunding, DeployerIdentity, DeployerLaunchStats, DeployerLeaderboardEntry,
    DeployerLeaderboardResponse, DeployerOtherToken, DeployerPerformance, DeployerPeriod, DeployerPeriodStats,
    DeployerPosition, DeployerProfile, DeployerQuality, DeployerSort, DeployerStreak, DeployerStreamMessage,
    DeployerTier, DeployerToken, DeployerTokenMarket, DeployerTokenStatus, DeployerTokensResponse,
    DeployerTopToken, DeployerTrackedWallets, DeployerTradingStats, DevTradesScope, FirstBuyer, LaunchpadCount,
    TokenBonding, TokenDeployerResponse, TokenDistribution, TokenSecurity, TokenSocials, TokenTrackedWallets,
    DEPLOYER_CHAINS,
};
pub use models::{
    AfterBondStats, AlmostBondedResponse, AlmostBondedSort, AlmostBondedToken, BestToken, BestTokensResponse,
    BestTokensSort, DeployerDayRecord, DeployerHistoryResponse, DeployerStatsPeriod, DeployerStatsResponse,
    DeployerTierChange, DevHolding, DevTrade, LaunchMultiples, LaunchpadStats, LinkedDeployer,
    LinkedDeployersResponse, LinkedFunding, LinkedGroup, ALMOST_BONDED_CHAINS, CALL_CHAINS,
};
pub use snipers::{
    CLASSIFY_MAX_ADDRESSES, ClassifyWalletsResponse, DeployerSniper, DeployerSnipersResponse, FirstBuyerRole,
    FirstBuyersOpts, FirstBuyersResponse, FirstBuyersSummary, LinkedSniper, LinkedSnipersResponse,
    SNIPERS_BATCH_MAX_MINTS, SNIPER_CHAINS, SNIPER_STREAM_MAX_LIST, Snipe, SnipeEntry, SnipeHolding, SnipePnl,
    SnipeResult, SnipeTiming, SnipeTotals, SnipedDeployer, SnipedToken, SniperActivityEvent,
    SniperActivityOpts, SniperActivityResponse, SniperActivityType, SniperBehaviour, SniperBuySize,
    SniperCalendarDay, SniperCalendarResponse, SniperChartInterval, SniperChartPoint, SniperChartResponse,
    SniperClass, SniperCoverage, SniperDayResult, SniperDeployerSplit, SniperDistribution, SniperEvent,
    SniperGroupStats, SniperHighlights, SniperHoldTimes, SniperIdentity, SniperLaunchpadSplit,
    SniperLeaderboardEntry, SniperLeaderboardOpts, SniperLeaderboardResponse, SniperPerformance, SniperPeriod,
    SniperProfileResponse, SniperSort, SniperSpeed, SniperStatsResponse, SniperStatus, SniperStreamData,
    SniperStreamMessage, SniperStreamStats, SniperSubscription, SniperSummary, SniperTokenRef, SniperTrade,
    SniperWalletInfo, SniperWebhookEvent, Snipers, SnipesOpts, SnipesResponse, SnipesSort, TokenFirstBuyer,
    TokenSniper, TokenSniperSummary, TokenSnipersBatchItem, TokenSnipersBatchResponse, TokenSnipersOpts,
    TokenSnipersResponse, TokenSnipersSort, WalletClassification,
};
pub use stream::{
    ActivityStreamMessage, ActivitySubscription, DeployerSubscription, WalletActivityData, DEPLOYER_STREAM_MAX_MINTS,
    DEPLOYER_STREAM_MAX_WALLETS,
};
pub use webhooks::{
    verify_webhook_signature, DeployerWebhookData, DeployerWebhookEvent, Webhook, WebhookCreate, WebhookDeleted,
    WebhookDelivery, WebhookEvent, WebhookList, WebhookMinTier, WebhookSignatureError, WebhookStatus,
    WebhookType, WebhookUpdate, Webhooks, WEBHOOK_MAX_DEPLOYERS, WEBHOOK_TOLERANCE,
};

/// Parses a timestamp from a response body into Unix seconds, always as UTC.
///
/// Accepts both forms the API uses:
///
/// * `"2026-07-25 21:33:14"` — what appears inside `data`. No offset, UTC.
/// * `"2026-07-25T21:33:14Z"` — what appears in `meta.timestamp`.
///
/// Returns `None` for anything it cannot read, rather than guessing. Kept
/// dependency free on purpose; feed the result into `chrono` or `time` if you
/// need a full date type.
///
/// ```
/// # use cabalspy::parse_api_timestamp;
/// assert_eq!(parse_api_timestamp("2026-07-25 21:33:14"), Some(1785015194));
/// assert_eq!(parse_api_timestamp("2026-07-25T21:33:14Z"), Some(1785015194));
/// assert_eq!(parse_api_timestamp("nonsense"), None);
/// ```
pub fn parse_api_timestamp(value: &str) -> Option<i64> {
    let text = value.trim();
    let bytes = text.as_bytes();
    if bytes.len() < 19 {
        return None;
    }
    // Both forms share the same layout, differing only in the separator.
    if !matches!(bytes[10], b' ' | b'T') {
        return None;
    }

    let num = |from: usize, to: usize| -> Option<i64> { text.get(from..to)?.parse::<i64>().ok() };

    let year = num(0, 4)?;
    let month = num(5, 7)?;
    let day = num(8, 10)?;
    let hour = num(11, 13)?;
    let minute = num(14, 16)?;
    let second = num(17, 19)?;

    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }

    Some(days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// Days since the Unix epoch. Howard Hinnant's civil calendar algorithm.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_are_read_as_utc() {
        assert_eq!(parse_api_timestamp("2026-07-25 21:33:14"), Some(1785015194));
        assert_eq!(parse_api_timestamp("2026-07-25T21:33:14Z"), Some(1785015194));
        assert_eq!(parse_api_timestamp("1970-01-01 00:00:00"), Some(0));
        assert_eq!(parse_api_timestamp("2000-02-29 12:00:00"), Some(951825600));
    }

    #[test]
    fn bad_timestamps_return_none() {
        assert_eq!(parse_api_timestamp(""), None);
        assert_eq!(parse_api_timestamp("nonsense"), None);
        assert_eq!(parse_api_timestamp("2026-13-01 00:00:00"), None);
        assert_eq!(parse_api_timestamp("2026-07-25"), None);
    }

    #[test]
    fn chains_know_their_wallet_types() {
        assert!(Chain::Solana.supports(WalletType::Whale));
        assert!(!Chain::Eth.supports(WalletType::Whale));
        assert!(!Chain::Base.supports(WalletType::Whale));
        assert!(Chain::Rh.supports(WalletType::Smart));
        assert_eq!(Chain::Eth.wallet_types().len(), 2);
        assert_eq!(Chain::Solana.currency(), "SOL");
        assert_eq!(Chain::Rh.currency(), "ETH");
        assert!(Chain::Solana.has_rest_marketcap());
        assert!(Chain::Base.has_rest_marketcap());
        assert!(Chain::Solana.has_rest_unrealized_pnl());
        assert!(!Chain::Base.has_rest_unrealized_pnl());
    }

    #[test]
    fn enums_serialize_to_the_wire_format() {
        assert_eq!(Chain::Rh.as_str(), "rh");
        assert_eq!(Chain::Elysium.as_str(), "elysium");
        assert_eq!(Chain::Elysium.currency(), "HYPE");
        assert!(Chain::Elysium.supports(WalletType::Smart));
        assert_eq!(Period::D30.as_str(), "30d");
        assert_eq!(AnalyticsMode::TopPerformers.as_str(), "top_performers");
        assert_eq!(SignalMode::Cluster.as_str(), "cluster");
        assert_eq!(serde_json::to_string(&Chain::Bnb).unwrap(), "\"bnb\"");
        assert_eq!(serde_json::to_string(&Period::H6).unwrap(), "\"6h\"");
        assert_eq!(
            serde_json::to_string(&AnalyticsMode::WinRate).unwrap(),
            "\"win_rate\""
        );
    }

    #[test]
    fn responses_survive_missing_and_unknown_fields() {
        // Nulls everywhere, which is what the non-Solana chains actually return.
        let raw = r#"{
            "token": {"mint": "abc", "market_cap": null, "price_usd": null},
            "total_holders": {"kol_count": 2},
            "some_field_added_later": {"nested": true}
        }"#;
        let stats: TokenStats = serde_json::from_str(raw).unwrap();
        assert_eq!(stats.token.mint.as_deref(), Some("abc"));
        assert_eq!(stats.token.market_cap, None);
        assert_eq!(stats.total_holders.kol_count, Some(2));
        assert!(stats.traders.is_empty());
        // Unknown fields are kept rather than dropped.
        assert!(stats.extra.contains_key("some_field_added_later"));
    }

    #[test]
    fn calls_are_parsed() {
        let raw = r#"[{
            "call_id": "c_0123456789ab", "blockchain": "solana", "tier": "moderate",
            "tier_label": "Moderate Gamble", "called_at": "2026-10-01T12:00:00Z",
            "token": {"mint": "Mint1", "symbol": "EX", "name": "Example", "logo": null},
            "market_cap_at_call": 25000.0,
            "trigger": {"kol_count": 2, "smart_count": 1, "native_symbol": "SOL", "total_native": 9.5,
                        "wallets": [{"address": "W1", "type": "kol", "name": "", "amount_native": 6.0, "bought_at": null}]},
            "performance": {"status": "pending", "peak_multiple": null},
            "links": {"terminal": "https://app.cabalspy.xyz/token/Mint1"},
            "timestamp": "2026-10-01T12:00:00Z"
        }]"#;
        let calls: Vec<Call> = serde_json::from_str(raw).unwrap();
        assert_eq!(calls[0].tier, Some(CallTier::Moderate));
        assert_eq!(calls[0].trigger.wallets[0].wallet_type, Some(WalletType::Kol));
        assert_eq!(calls[0].performance.as_ref().unwrap().status.as_deref(), Some("pending"));
        assert!(calls[0].extra.contains_key("timestamp"));
        assert_eq!(CallTier::Whale.as_str(), "whale");
        assert_eq!(CallStatsPeriod::D90.as_str(), "90d");
    }

    #[test]
    fn a_null_total_does_not_break_pagination() {
        let p: Pagination = serde_json::from_str(r#"{"limit": 50, "total": null, "has_more": true, "next_cursor": "x"}"#).unwrap();
        assert_eq!(p.total, 0);
        assert!(p.has_more);
    }

    #[test]
    fn call_stats_are_parsed() {
        let raw = r#"{"period": "7d", "totals": {"calls": 120, "evaluated": 112,
                      "hit_rate": {"2x": 45.5, "5x": null}, "median_peak_multiple": 1.9},
                      "chains": {"solana": {"calls": 120, "tiers": {"gamble": {"calls": 80}}}},
                      "best_calls": [{"call_id": "c_1", "mint": "M", "peak_multiple": 12.0}]}"#;
        let s: CallStatsResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(s.totals.hit_rate["2x"], Some(45.5));
        assert_eq!(s.totals.hit_rate["5x"], None);
        assert_eq!(s.chains["solana"].tiers["gamble"].calls, 80);
        assert_eq!(s.best_calls[0].peak_multiple, Some(12.0));
    }

    #[test]
    fn deployer_enums_serialize_to_the_wire_format() {
        assert_eq!(DeployerTier::Elite.as_str(), "elite");
        assert!(DeployerTier::Elite < DeployerTier::Cold);
        assert!(DeployerTier::Unrated < DeployerTier::Rugger);
        assert_eq!(serde_json::to_string(&DeployerTier::Rugger).unwrap(), "\"rugger\"");
        assert_eq!(DeployerTokenStatus::NoLaunchpad.as_str(), "no_launchpad");
        assert_eq!(DeployerTokenStatus::Unknown.as_str(), "unknown");
        assert_eq!(serde_json::to_string(&DeployerTokenStatus::NoCurve).unwrap(), "\"no_curve\"");
        assert_eq!(DeployerEvent::DevBuy.as_str(), "dev_buy");
        assert_eq!(serde_json::to_string(&DeployerEvent::DevSell).unwrap(), "\"dev_sell\"");
        assert_eq!(DeployerStatsPeriod::H24.as_str(), "24h");
        assert_eq!(serde_json::to_string(&DeployerStatsPeriod::H24).unwrap(), "\"24h\"");
        assert_eq!(BestTokensSort::AfterBond.as_str(), "after_bond");
        assert_eq!(AlmostBondedSort::Eta.as_str(), "eta");
        assert_eq!(DeployerActivityType::DevTransferOut.as_str(), "dev_transfer_out");
        assert_eq!(DeployerSort::BondRate.as_str(), "bond_rate");
        assert_eq!(DeployerPeriod::All.as_str(), "all");
        assert_eq!(serde_json::to_string(&DeployerPeriod::D90).unwrap(), "\"90d\"");
        assert_eq!(DeployerEvent::Migration.to_string(), "migration");
        assert!(Chain::Rh.has_deployers());
        assert!(!Chain::Elysium.has_deployers());
    }

    #[test]
    fn deployer_profile_is_parsed() {
        let raw = r#"{
            "wallet": "AFzqFn", "labels": ["proTrader"], "trading_platform": "Phantom",
            "profile": {"name": "", "blockchain": "solana", "currency": "SOL", "type": "deployer"},
            "quality": {"tier": "elite", "confidence": "high", "reasons": ["16 of 35 launchpad tokens migrated"]},
            "launch_stats": {"total_launches": 36, "launches_24h": 0, "first_launch_at": "2026-08-01T15:12:44Z",
                             "avg_days_between_launches": 3.85, "launchpads": [{"name": "pumpfun", "count": 36}]},
            "bonding_stats": {"launchpad_launches": 35, "migrated_count": 16, "instant_bond_count": 1,
                              "bond_rate_pct": 45.71, "recent_bond_rate_pct": 50.0,
                              "recent_outcomes": ["migrated", "not_migrated"],
                              "current_streak": {"type": "migrated", "count": 2}, "trend": "stable",
                              "fastest_bond_minutes": 9.9},
            "performance": {"tokens_covered": 36, "reached_100k": 5, "reached_1m": 1,
                            "best_token": {"mint": "BVEaDT", "token_symbol": "GTA", "ath_market_cap_usd": 2107219.12}},
            "trading_stats": {"tokens_traded": 36, "buy_txn": 512, "realized_pnl_usd": 664.11, "win_rate_percentage": 64.71},
            "creator_fees": {"claims_count": 95, "total_claimed_usd": 15336.35, "complete": false},
            "funding": {"from": "Biw4ee", "source_name": "Hot Wallet", "amount": 0.666918, "currency": "SOL"},
            "tracked_wallets": {"kol_count": 19, "smart_count": 16, "tokens_bought": 7,
                                "top_tokens": [{"mint": "7no4DN", "token_symbol": "DCTY", "kol_count": 7}]}
        }"#;
        let p: DeployerProfile = serde_json::from_str(raw).unwrap();
        assert_eq!(p.quality.tier, Some(DeployerTier::Elite));
        assert_eq!(p.profile.as_ref().unwrap().profile_type.as_deref(), Some("deployer"));
        let bonding = p.bonding_stats.unwrap();
        assert_eq!(bonding.bond_rate_pct, Some(45.71));
        assert_eq!(bonding.current_streak.unwrap().count, Some(2));
        assert_eq!(p.launch_stats.unwrap().launchpads[0].count, Some(36));
        assert_eq!(p.performance.unwrap().best_token.unwrap().token_symbol.as_deref(), Some("GTA"));
        assert_eq!(p.creator_fees.unwrap().complete, Some(false));
        assert_eq!(p.funding.unwrap().source_name.as_deref(), Some("Hot Wallet"));
        assert_eq!(p.tracked_wallets.unwrap().top_tokens[0].kol_count, Some(7));
    }

    #[test]
    fn deployer_tokens_survive_null_blocks() {
        // A token seconds after launch: most blocks are still null.
        let raw = r#"{
            "wallet": "W", "blockchain": "solana", "currency": "SOL",
            "tokens": [
                {"mint": "M1", "token_symbol": "$PANC", "token_decimals": 6, "token_supply": 2000000000.0,
                 "bonding": {"status": "bonding", "progress": 0.0, "bonded_at": null, "instant": null, "method": null},
                 "deployer_position": null, "distribution": null, "market": null, "security": null,
                 "socials": {"twitter": "", "telegram": "", "website": ""},
                 "tracked_wallets": {"kol_count": 0, "first_buyer": null}},
                {"mint": "M2",
                 "bonding": {"status": "migrated", "progress": 100, "time_to_bond_minutes": 989.7, "detected_live": false},
                 "market": {"market_cap_usd": 13340.13, "holders_count": 193, "buy_txn_24h": 2155.0},
                 "distribution": {"top10_pct": 36.56, "bundlers_count": 0, "launch_dev_pct": null},
                 "security": {"mint_authority_revoked": true, "buy_tax_pct": null},
                 "deployer_position": {"invested_usd": 57.17, "sold_all": true, "buy_txn": 1},
                 "tracked_wallets": {"kol_count": 2, "smart_count": 3,
                                     "first_buyer": {"wallet": "72NWWb", "name": "smart273", "type": "smart"}}}
            ]
        }"#;
        let r: DeployerTokensResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(r.blockchain, Some(Chain::Solana));
        assert!(r.tokens[0].market.is_none());
        assert!(r.tokens[0].deployer_position.is_none());
        assert_eq!(r.tokens[0].bonding.as_ref().unwrap().status.as_deref(), Some("bonding"));
        let t = &r.tokens[1];
        assert_eq!(t.bonding.as_ref().unwrap().progress, Some(100.0));
        // A count sent as a float still reads.
        assert_eq!(t.market.as_ref().unwrap().buy_txn_24h, Some(2155));
        assert_eq!(t.deployer_position.as_ref().unwrap().sold_all, Some(true));
        let buyer = t.tracked_wallets.as_ref().unwrap().first_buyer.as_ref().unwrap();
        assert_eq!(buyer.wallet_type, Some(WalletType::Smart));
    }

    #[test]
    fn deployer_activity_is_parsed() {
        let raw = r#"{
            "wallet": "W", "blockchain": "solana", "currency": "SOL",
            "dev_trades_scope": {"tokens_read": ["M1"], "note": "pass mint= for one token"},
            "events": [
                {"type": "dev_sell", "timestamp": "2026-12-14T11:33:00Z", "mint": "M1", "value": 4.40872,
                 "value_usd": 252.75, "token_amount": 34199203.15, "supply_pct": 3.6046, "counterparty": null,
                 "protocol": "pumpfun", "signature": "3xQ"},
                {"type": "migration", "instant": false, "mint": "M1", "value": null},
                {"type": "something_new", "mint": "M1"}
            ]
        }"#;
        let a: DeployerActivityResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(a.dev_trades_scope.unwrap().tokens_read, vec!["M1"]);
        assert_eq!(a.events[0].event_type, Some(DeployerActivityType::DevSell));
        assert_eq!(a.events[0].supply_pct, Some(3.6046));
        assert_eq!(a.events[1].instant, Some(false));
        // An event type added later does not break the page.
        assert_eq!(a.events[2].event_type, None);
    }

    #[test]
    fn token_deployer_is_parsed() {
        let raw = r#"{
            "token": {"mint": "J3YGuc", "token_symbol": "Lucy", "launchpad": "pumpfun",
                      "bonding": {"status": "migrated", "method": "pool_migration", "pool": "pumpswap"},
                      "market": {"market_cap_usd": 7242.21, "ath_market_cap_usd": 173501.06}},
            "deployer": {"wallet": "AFzqFn", "tier": "elite", "tier_confidence": "high",
                         "quality_reasons": ["16 of 35 launchpad tokens migrated"], "total_launches": 36,
                         "bond_rate_pct": 45.71, "labels": ["proTrader"],
                         "profile": {"type": "deployer", "blockchain": "solana"}},
            "deployer_position": {"invested_usd": 3165.27, "realized_pnl_usd": -137.7, "sold_all": true},
            "tracked_wallets": {"kol_count": 4, "first_buyer": {"wallet": "2me9wC", "name": "Yakuza Daddy", "type": "kol"}},
            "other_tokens": [{"mint": "CcTWkm", "bonding_status": "migrated", "ath_market_cap_usd": null}]
        }"#;
        let t: TokenDeployerResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(t.deployer.tier, Some(DeployerTier::Elite));
        assert_eq!(t.deployer.labels, vec!["proTrader"]);
        assert_eq!(t.deployer_position.unwrap().realized_pnl_usd, Some(-137.7));
        assert_eq!(t.other_tokens[0].ath_market_cap_usd, None);
        assert_eq!(t.token.market.unwrap().market_cap_usd, Some(7242.21));
    }

    #[test]
    fn deployer_leaderboard_is_parsed() {
        let raw = r#"{
            "blockchain": "solana", "currency": "SOL", "period": "30d", "sort": "tier",
            "coverage": {"deployers_known": 298, "tracking_since": "2026-12-15T12:32:35Z"},
            "leaderboard": [{"rank": 1, "wallet": "6icUds", "tier": "elite", "tier_confidence": "medium",
                             "total_launches": 8, "profile": {"type": "deployer"},
                             "bonding_stats": {"launchpad_launches": 8, "migrated_count": 7, "bond_rate_pct": 87.5, "trend": null},
                             "period_stats": {"launchpad_launches": 8, "migrated_count": 7, "bond_rate_pct": 87.5}}]
        }"#;
        let l: DeployerLeaderboardResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(l.coverage.unwrap().deployers_known, Some(298));
        let e = &l.leaderboard[0];
        assert_eq!(e.rank, Some(1));
        assert_eq!(e.tier, Some(DeployerTier::Elite));
        assert_eq!(e.bonding_stats.as_ref().unwrap().trend, None);
        assert_eq!(e.period_stats.as_ref().unwrap().migrated_count, Some(7));
    }

    #[test]
    fn deployer_feed_and_stream_are_parsed() {
        let raw = r#"{
            "blockchain": "solana", "currency": "SOL",
            "events": [{"event": "migration", "timestamp": "2026-12-15T12:46:23Z",
                        "token": {"mint": "2AwnLo", "token_symbol": "FOUR", "image_url": null, "launchpad": "meteora-dbc",
                                  "bonding": {"status": "migrated", "detected_live": true}},
                        "deployer": {"wallet": "EeFYLE", "tier": "rising", "bond_rate_pct": 100.0},
                        "tracked_wallets": {"kol_count": 0, "first_buy_at": null, "first_buyer": null}}]
        }"#;
        let f: DeployerFeedResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(f.events[0].event, Some(DeployerEvent::Migration));
        assert_eq!(f.events[0].deployer.tier, Some(DeployerTier::Rising));
        assert!(f.events[0].tracked_wallets.as_ref().unwrap().first_buyer.is_none());

        let frame = r#"{
            "success": true, "channel": "deployer.solana", "event": "migration",
            "data": {"blockchain": "solana", "currency": "SOL", "timestamp": "2026-12-15T12:43:42Z",
                     "token": {"mint": "E5Tz7Y", "token_supply": 2000000000, "token_decimals": 6,
                               "market": {"price_usd": null, "market_cap_usd": null, "holders_count": 6},
                               "distribution": {"top10_pct": 18.1, "insiders_pct": 0, "bundlers_count": 1}},
                     "deployer": {"wallet": "5MRhKN", "tier": "cold", "bond_rate_pct": 3, "total_launches": 100},
                     "tracked_wallets": null}
        }"#;
        let msg = DeployerStreamMessage::parse(frame).unwrap();
        assert_eq!(msg.event, Some(DeployerEvent::Migration));
        assert_eq!(msg.data.event, Some(DeployerEvent::Migration));
        assert_eq!(msg.data.blockchain, Some(Chain::Solana));
        assert_eq!(msg.data.deployer.bond_rate_pct, Some(3.0));
        assert_eq!(msg.data.token.market.as_ref().unwrap().market_cap_usd, None);
        assert!(msg.data.tracked_wallets.is_none());

        // The token of a dev trade has `rug` as a boolean, unlike the REST token.
        let frame = r#"{
            "success": true, "channel": "deployer.solana", "event": "dev_sell",
            "data": {"blockchain": "solana", "currency": "SOL", "timestamp": "2026-12-23T21:38:13.113Z",
                     "trade": {"id": "4C7Z:0", "type": "sell", "value": 3.3051289, "value_usd": 194.0675,
                               "paid_in": {"address": "So1", "amount": 3.3, "native": true},
                               "market_cap_usd": 6939.11, "seconds_since_launch": 17},
                     "holding": {"balance_after": 251704949.936, "sold_pct": 10, "sold_all": false},
                     "token": {"mint": "B6Q", "token_symbol": "GHOST", "rug": false, "rug_at": null,
                               "bonding": {"status": "bonding", "bonded_at": null, "instant": null}},
                     "deployer": {"wallet": "CJb", "tier": "rugger", "bond_rate_pct": 0}}
        }"#;
        let msg = DeployerStreamMessage::parse(frame).unwrap();
        assert_eq!(msg.event, Some(DeployerEvent::DevSell));
        assert_eq!(msg.data.deployer.tier, Some(DeployerTier::Rugger));
        let trade = msg.data.trade.unwrap();
        assert_eq!(trade.trade_type.as_deref(), Some("sell"));
        assert_eq!(trade.seconds_since_launch, Some(17));
        assert!(trade.extra.contains_key("paid_in"));
        assert_eq!(msg.data.holding.unwrap().sold_pct, Some(10.0));

        // Replies and other streams are not deployer events.
        let reply = r#"{"success": true, "type": "subscribed", "stream": "deployer", "channel": "deployer.solana"}"#;
        assert!(DeployerStreamMessage::parse(reply).is_none());
        assert!(DeployerStreamMessage::parse(r#"{"channel": "tx.solana", "event": "launch"}"#).is_none());
        assert!(DeployerStreamMessage::parse("not json").is_none());
    }

    #[test]
    fn bundle_confidence_reads_as_text_or_number() {
        let raw = r#"{"blockchain": "solana", "bundles": [
            {"confidence": "verified", "proof_type": "jito_bundle"}, {"confidence": 0.92}, {"confidence": null}]}"#;
        let b: BundleResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(b.bundles[0].confidence.as_deref(), Some("verified"));
        assert_eq!(b.bundles[1].confidence.as_deref(), Some("0.92"));
        assert_eq!(b.bundles[2].confidence, None);
    }

    #[test]
    fn unknown_tiers_do_not_break_deployer_cards() {
        let card: DeployerCard = serde_json::from_str(r#"{"wallet": "W", "tier": "legendary", "labels": null}"#).unwrap();
        assert_eq!(card.tier, None);
        assert!(card.labels.is_empty());
    }

    #[test]
    fn new_deployer_responses_are_parsed() {
        let raw = r#"{"wallet": "W", "blockchain": "solana", "complete": false, "launches_known": 7, "launches_total": 9,
            "days": 30, "current_tier": "rugger", "tier_changes": [{"date": "2026-12-01", "from": null, "to": "new"}],
            "history": [{"date": "2026-12-01", "tier": "new", "total_launches": 1, "rug_rate_pct": null, "launched": 1}]}"#;
        let h: DeployerHistoryResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(h.current_tier, Some(DeployerTier::Rugger));
        assert_eq!((h.tier_changes[0].from, h.tier_changes[0].to), (None, Some(DeployerTier::New)));
        assert_eq!(h.history[0].launched, Some(1));
        let h: DeployerHistoryResponse =
            serde_json::from_str(r#"{"date": "2026-01-01", "record": null}"#).unwrap();
        assert!(h.record.is_none());

        let raw = r#"{"wallet": "W", "funding": {"from": "F", "tag": null, "type": "wallet", "amount": 1.5}, "linked_count": 1,
            "group": null, "linked_deployers": [{"relation": "same_funding_source", "wallet": "X", "tier": "cold"}]}"#;
        let l: LinkedDeployersResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(l.funding.unwrap().source_type.as_deref(), Some("wallet"));
        assert_eq!(l.linked_deployers[0].tier, Some(DeployerTier::Cold));

        let raw = r#"{"tiers": ["elite", "good"], "tokens": [{"rank": 1, "mint": "M", "ath_multiple": null,
            "after_bond": {"peak_multiple": 3}, "deployer": {"wallet": "W", "tier": "elite"}}]}"#;
        let b: BestTokensResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(b.tiers, vec![DeployerTier::Elite, DeployerTier::Good]);
        assert_eq!(b.tokens[0].deployer.tier, Some(DeployerTier::Elite));

        let raw = r#"{"period": "7d", "launches": 100, "bond_rate_pct": 1.2, "after_bond": {"tokens_measured": 4},
            "deployers_by_tier": {"rugger": 12}, "launch_multiples_by_tier": {"elite": {"reached_2x_pct": 40.5}},
            "launchpads": [{"name": "none", "launches": 3, "bond_rate_pct": null}]}"#;
        let s: DeployerStatsResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(s.deployers_by_tier["rugger"], 12);
        assert_eq!(s.launch_multiples_by_tier["elite"].reached_2x_pct, Some(40.5));

        let raw = r#"{"min_progress": 80, "count": 1, "tokens": [{"mint": "M", "progress_pct": 93.4,
            "velocity_pct_per_min": null, "deployer": {"wallet": "W", "tier": null}}, {"mint": "N", "deployer": null}]}"#;
        let a: AlmostBondedResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(a.tokens[0].progress_pct, Some(93.4));
        assert!(a.tokens[1].deployer.is_none());
    }
}
