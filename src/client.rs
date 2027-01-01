//! The HTTP client and its resource groups.

use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde_json::json;

use crate::error::{error_from_body, error_from_status, ApiErrorBody, Error, RateLimit, Result};
use crate::models::*;
use crate::snipers::Snipers;
use crate::webhooks::Webhooks;

pub const DEFAULT_BASE_URL: &str = "https://api.cabalspy.xyz/v1";
pub const DEFAULT_WS_URL: &str = "wss://stream.cabalspy.xyz";
pub const BATCH_MAX_MINTS: usize = 100;
/// The public demo key. Works as a normal key on REST and the websocket gateway,
/// limited to 20 requests per IP per UTC day with 15 minute delayed data and at
/// most 5 rows per list. See [`CabalSpy::demo`].
pub const DEMO_API_KEY: &str = "demo";
pub const BATCH_MAX_ADDRESSES: usize = 100;

const SDK_USER_AGENT: &str = concat!("cabalspy-rust/", env!("CARGO_PKG_VERSION"));

/// A list of query parameters, built as owned strings.
pub(crate) type Query = Vec<(String, String)>;

/// Adds a parameter when the value is present.
pub(crate) fn push_opt<T: ToString>(query: &mut Query, key: &str, value: Option<T>) {
    if let Some(value) = value {
        query.push((key.to_string(), value.to_string()));
    }
}

pub(crate) fn push<T: ToString>(query: &mut Query, key: &str, value: T) {
    query.push((key.to_string(), value.to_string()));
}

fn header_u64(headers: &reqwest::header::HeaderMap, name: &str) -> Option<u64> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .and_then(|text| text.parse::<u64>().ok())
}

/// Cheap jitter without pulling in a random number generator.
fn jitter_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| (d.subsec_nanos() / 1_000_000) as u64 % 250)
        .unwrap_or(0)
}

fn backoff(attempt: u32, last: Option<&Error>) -> Duration {
    if let Some(Error::RateLimited {
        retry_after: Some(seconds),
        ..
    }) = last
    {
        return Duration::from_secs((*seconds).min(60));
    }
    let base = 500u64.saturating_mul(1u64 << attempt.saturating_sub(1).min(4));
    Duration::from_millis(base.min(8_000) + jitter_ms())
}

/// Reads the top-level `demo` object, falling back to the `X-Demo-Remaining`
/// header for the remaining budget.
fn demo_info(raw: Option<serde_json::Value>, remaining: Option<u64>) -> Option<DemoInfo> {
    let parsed = raw.and_then(|value| serde_json::from_value::<DemoInfo>(value).ok());
    match (parsed, remaining) {
        (Some(mut info), remaining) => {
            info.remaining_today = info.remaining_today.or(remaining);
            Some(info)
        }
        (None, Some(remaining)) => Some(DemoInfo {
            remaining_today: Some(remaining),
            ..Default::default()
        }),
        (None, None) => None,
    }
}

/// Rejects a chain and wallet type combination the API does not have.
fn check_type(chain: Chain, wallet_type: WalletType) -> Result<()> {
    if chain.supports(wallet_type) {
        return Ok(());
    }
    let allowed: Vec<&str> = chain.wallet_types().iter().map(|t| t.as_str()).collect();
    Err(Error::InvalidRequest {
        message: format!(
            "{chain} has no {wallet_type} wallets; it supports: {}",
            allowed.join(", ")
        ),
    })
}

// ═══════════════════════════════════════════════════════════════════════════
//  CLIENT
// ═══════════════════════════════════════════════════════════════════════════

/// Builder for [`CabalSpy`].
#[derive(Debug, Clone, Default)]
pub struct CabalSpyBuilder {
    api_key: Option<String>,
    base_url: Option<String>,
    ws_url: Option<String>,
    timeout: Option<Duration>,
    max_retries: Option<u32>,
}

impl CabalSpyBuilder {
    /// The API key. Falls back to the `CABALSPY_API_KEY` environment variable.
    pub fn api_key(mut self, key: impl Into<String>) -> Self {
        self.api_key = Some(key.into());
        self
    }

    /// Uses the public demo key, [`DEMO_API_KEY`], instead of your own.
    ///
    /// Meant for trying the API without signing up: 20 requests per IP per UTC
    /// day shared between REST and websocket, data delayed by 15 minutes, at most
    /// 5 rows per list. When the budget is spent requests fail with
    /// [`Error::DemoLimit`].
    pub fn demo(self) -> Self {
        self.api_key(DEMO_API_KEY)
    }

    /// REST base URL including `/v1`.
    pub fn base_url(mut self, url: impl Into<String>) -> Self {
        self.base_url = Some(url.into());
        self
    }

    /// Websocket gateway URL.
    pub fn ws_url(mut self, url: impl Into<String>) -> Self {
        self.ws_url = Some(url.into());
        self
    }

    /// Per-request timeout. Default 30 seconds.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Retries on 429, 5xx and network errors. Default 2.
    pub fn max_retries(mut self, retries: u32) -> Self {
        self.max_retries = Some(retries);
        self
    }

    pub fn build(self) -> Result<CabalSpy> {
        let api_key = self
            .api_key
            .or_else(|| std::env::var("CABALSPY_API_KEY").ok())
            .ok_or(Error::MissingApiKey)?;

        let timeout = self.timeout.unwrap_or(Duration::from_secs(30));
        let http = reqwest::Client::builder().timeout(timeout).build()?;

        Ok(CabalSpy {
            http,
            api_key,
            base_url: self
                .base_url
                .or_else(|| std::env::var("CABALSPY_BASE_URL").ok())
                .unwrap_or_else(|| DEFAULT_BASE_URL.to_string())
                .trim_end_matches('/')
                .to_string(),
            ws_url: self
                .ws_url
                .or_else(|| std::env::var("CABALSPY_WS_URL").ok())
                .unwrap_or_else(|| DEFAULT_WS_URL.to_string())
                .trim_end_matches('/')
                .to_string(),
            max_retries: self.max_retries.unwrap_or(2),
        })
    }
}

/// Asynchronous client for the CabalSpy API.
///
/// ```no_run
/// # async fn run() -> Result<(), cabalspy::Error> {
/// use cabalspy::{CabalSpy, Chain, Period, WalletType};
///
/// let client = CabalSpy::from_env()?;
/// let wallet = client.wallets().lookup("As7HjL7...").await?;
/// println!("{:?}", wallet.data);
/// # Ok(()) }
/// ```
#[derive(Debug, Clone)]
pub struct CabalSpy {
    http: reqwest::Client,
    api_key: String,
    base_url: String,
    ws_url: String,
    max_retries: u32,
}

impl CabalSpy {
    pub fn builder() -> CabalSpyBuilder {
        CabalSpyBuilder::default()
    }

    /// Builds a client with an explicit API key and all other defaults.
    pub fn new(api_key: impl Into<String>) -> Result<Self> {
        CabalSpyBuilder::default().api_key(api_key).build()
    }

    /// Builds a client on the public demo key. No signup needed.
    ///
    /// ```no_run
    /// # async fn run() -> Result<(), cabalspy::Error> {
    /// use cabalspy::{CabalSpy, Chain, WalletType};
    ///
    /// let client = CabalSpy::demo()?;
    /// let kols = client.wallets().list(Chain::Solana, WalletType::Kol, None, None).await?;
    /// println!("{:?}", kols.demo.and_then(|d| d.remaining_today));
    /// # Ok(()) }
    /// ```
    ///
    /// Limits: 20 requests per IP per UTC day, data delayed by 15 minutes, at
    /// most 5 rows per list. For realtime data get a free test key at
    /// <https://apidashboard.cabalspy.xyz/>, or pay per call with x402.
    pub fn demo() -> Result<Self> {
        CabalSpyBuilder::default().demo().build()
    }

    /// True when the client is using the public demo key.
    pub fn is_demo(&self) -> bool {
        self.api_key == DEMO_API_KEY
    }

    /// Builds a client, reading the key from `CABALSPY_API_KEY`.
    pub fn from_env() -> Result<Self> {
        CabalSpyBuilder::default().build()
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn ws_url(&self) -> &str {
        &self.ws_url
    }

    /// The gateway URL including the auth query parameter.
    pub fn websocket_url(&self) -> String {
        format!("{}/?apiKey={}", self.ws_url, self.api_key)
    }

    // ── resources ────────────────────────────────────────────────────────

    pub fn system(&self) -> System<'_> {
        System { client: self }
    }
    pub fn wallets(&self) -> Wallets<'_> {
        Wallets { client: self }
    }
    pub fn tokens(&self) -> Tokens<'_> {
        Tokens { client: self }
    }
    pub fn transactions(&self) -> Transactions<'_> {
        Transactions { client: self }
    }
    pub fn signals(&self) -> Signals<'_> {
        Signals { client: self }
    }
    pub fn analytics(&self) -> Analytics<'_> {
        Analytics { client: self }
    }
    pub fn calls(&self) -> Calls<'_> {
        Calls { client: self }
    }
    pub fn bundle(&self) -> Bundle<'_> {
        Bundle { client: self }
    }
    pub fn deployers(&self) -> Deployers<'_> {
        Deployers { client: self }
    }
    pub fn snipers(&self) -> Snipers<'_> {
        Snipers { client: self }
    }
    pub fn webhooks(&self) -> Webhooks<'_> {
        Webhooks { client: self }
    }

    // ── plumbing ─────────────────────────────────────────────────────────

    /// Any GET, deserialized into `T`. Use this for endpoints not yet wrapped.
    pub async fn get<T: DeserializeOwned>(&self, path: &str, query: Query) -> Result<Envelope<T>> {
        self.send(reqwest::Method::GET, path, query, None, true).await
    }

    /// Any POST, deserialized into `T`.
    pub async fn post<T: DeserializeOwned>(
        &self,
        path: &str,
        body: serde_json::Value,
    ) -> Result<Envelope<T>> {
        self.send(reqwest::Method::POST, path, Vec::new(), Some(body), true)
            .await
    }

    /// `repeatable` is false for requests that must not run twice, such as
    /// creating a webhook. Those are only repeated when the server cannot have
    /// acted on them: after a rate limit, or when no connection was made.
    pub(crate) async fn send<T: DeserializeOwned>(
        &self,
        method: reqwest::Method,
        path: &str,
        query: Query,
        body: Option<serde_json::Value>,
        repeatable: bool,
    ) -> Result<Envelope<T>> {
        let may_retry = |error: &Error| {
            error.is_retryable()
                && (repeatable
                    || match error {
                        Error::RateLimited { .. } => true,
                        Error::Transport(err) => err.is_connect(),
                        _ => false,
                    })
        };
        let url = format!("{}{}", self.base_url, path);
        let mut last: Option<Error> = None;

        for attempt in 0..=self.max_retries {
            if attempt > 0 {
                tokio::time::sleep(backoff(attempt, last.as_ref())).await;
            }

            let mut request = self
                .http
                .request(method.clone(), &url)
                .bearer_auth(&self.api_key)
                .header(reqwest::header::USER_AGENT, SDK_USER_AGENT)
                .header(reqwest::header::ACCEPT, "application/json")
                .query(&query);
            if let Some(ref payload) = body {
                request = request.json(payload);
            }

            let response = match request.send().await {
                Ok(response) => response,
                Err(err) => {
                    let error = Error::Transport(err);
                    if may_retry(&error) && attempt < self.max_retries {
                        last = Some(error);
                        continue;
                    }
                    return Err(error);
                }
            };

            let status = response.status().as_u16();
            let rate_limit = RateLimit {
                limit: header_u64(response.headers(), "x-ratelimit-limit"),
                remaining: header_u64(response.headers(), "x-ratelimit-remaining"),
                reset: header_u64(response.headers(), "x-ratelimit-reset"),
            };
            let retry_after = header_u64(response.headers(), "retry-after");

            let demo_remaining = header_u64(response.headers(), "x-demo-remaining");
            let text = response.text().await.unwrap_or_default();

            if status >= 400 {
                let error = error_from_body(
                    status,
                    &text,
                    format!("HTTP {status} on {method} {path}"),
                    rate_limit,
                    retry_after,
                );
                if may_retry(&error) && attempt < self.max_retries {
                    last = Some(error);
                    continue;
                }
                return Err(error);
            }

            let raw: RawEnvelope<T> = serde_json::from_str(&text).map_err(|err| {
                Error::Decode(format!("{method} {path}: {err}"))
            })?;

            return Ok(Envelope {
                data: raw.data,
                pagination: raw.pagination,
                meta: raw.meta,
                rate_limit,
                status,
                demo: demo_info(raw.demo, demo_remaining),
            });
        }

        Err(last.unwrap_or(Error::Decode(format!("request failed: {method} {path}"))))
    }

    /// For `/health` and `/meta`, which answer without the success/data envelope.
    async fn get_plain<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let url = format!("{}{}", self.base_url, path);
        let response = self
            .http
            .get(&url)
            .header(reqwest::header::USER_AGENT, SDK_USER_AGENT)
            .send()
            .await?;
        let status = response.status().as_u16();
        let text = response.text().await.unwrap_or_default();
        if status >= 400 {
            return Err(error_from_status(
                status,
                ApiErrorBody {
                    code: format!("http_{status}"),
                    message: format!("HTTP {status} on GET {path}"),
                    ..Default::default()
                },
                RateLimit::default(),
                None,
            ));
        }
        serde_json::from_str(&text).map_err(|err| Error::Decode(format!("GET {path}: {err}")))
    }
}

// ═══════════════════════════════════════════════════════════════════════════
//  OPTIONAL PARAMETERS
// ═══════════════════════════════════════════════════════════════════════════

/// Optional parameters for [`Wallets::leaderboard`].
#[derive(Debug, Clone, Default)]
pub struct LeaderboardOpts {
    /// Defaults to `kol` server side.
    pub wallet_type: Option<WalletType>,
    /// Defaults to `1d` server side.
    pub period: Option<Period>,
    /// Omitting this returns every entry.
    pub limit: Option<u32>,
    pub cursor: Option<String>,
}

/// Optional parameters for [`Wallets::history_with`].
#[derive(Debug, Clone, Default)]
pub struct HistoryOpts {
    /// The wallet's category, sent as `type`.
    pub wallet_type: Option<WalletType>,
    /// Server default 500, maximum 1000.
    pub limit: Option<u32>,
    /// `data["pagination"]["next_cursor"]` of the previous page.
    pub cursor: Option<String>,
}

/// Optional parameters for the feed endpoints.
///
/// `seconds`, `minutes` and `hours` are alternatives; the server clamps anything
/// beyond 60 minutes for `timerange` and 24 hours for `count` and `volume`, and
/// reports the clamp in `warnings`.
#[derive(Debug, Clone, Default)]
pub struct FeedOpts {
    pub seconds: Option<u64>,
    pub minutes: Option<u64>,
    pub hours: Option<u64>,
    pub limit: Option<u32>,
    /// Restrict to one token.
    pub mint: Option<String>,
}

/// Parameters for the `movements` methods of [`Wallets`], [`Tokens`] and [`Transactions`].
#[derive(Debug, Clone, Default)]
pub struct MovementOpts {
    /// At least one category.
    pub categories: Vec<MoveCategory>,
    /// Maximum 200.
    pub limit: Option<u32>,
    /// `pagination.next_cursor` of the previous page.
    pub cursor: Option<String>,
    /// [`Transactions::movements`] only: restrict to one token.
    pub mint: Option<String>,
    /// [`Transactions::movements`] only: the last N seconds, up to 60 minutes.
    pub seconds: Option<u64>,
    /// [`Transactions::movements`] only: the last N minutes, up to 60.
    pub minutes: Option<u64>,
}

/// The query of a `movements` call. Whale wallets have no movements.
fn movement_query(chain: Chain, wallet_type: Option<WalletType>, opts: &MovementOpts) -> Result<Query> {
    if opts.categories.is_empty() {
        return Err(Error::InvalidRequest { message: "categories must not be empty".to_string() });
    }
    if wallet_type == Some(WalletType::Whale) {
        return Err(Error::InvalidRequest { message: "movements exist for kol and smart wallets only".to_string() });
    }
    let categories: Vec<&str> = opts.categories.iter().map(|c| c.as_str()).collect();
    let mut query = Query::new();
    push(&mut query, "blockchain", chain);
    push_opt(&mut query, "type", wallet_type);
    push(&mut query, "category", categories.join(","));
    push_opt(&mut query, "limit", opts.limit);
    push_opt(&mut query, "cursor", opts.cursor.clone());
    Ok(query)
}

/// Optional parameters for [`Signals::list`].
///
/// Setting any of the gated filters switches the server into gated mode, which
/// applies an AND gate across wallet types.
#[derive(Debug, Clone, Default)]
pub struct SignalOpts {
    pub limit: Option<u32>,
    /// Minimum number of buying wallets for a cluster. Server default 3.
    pub min_wallets: Option<u32>,
    /// Minimum trade value in the chain's native currency. Entry and exit mode.
    pub min_value: Option<f64>,
    /// Observation window in hours. Server default 1, maximum 48.
    pub hours: Option<u32>,
    /// Entry thresholds for kol as CSV, for example `"3,5,10"`.
    pub kol: Option<String>,
    pub smart: Option<String>,
    pub kol_min_buy: Option<f64>,
    pub kol_max_buy: Option<f64>,
    /// Exit thresholds as remaining holders, CSV in descending order.
    pub kol_exit: Option<String>,
    pub smart_min_buy: Option<f64>,
    pub smart_max_buy: Option<f64>,
    pub smart_exit: Option<String>,
    /// Comma separated wallet addresses.
    pub include_wallets: Option<String>,
    pub exclude_wallets: Option<String>,
    /// Between 0 and 100.
    pub min_win_rate: Option<f64>,
    /// Token age in hours.
    pub min_token_age: Option<f64>,
    pub max_token_age: Option<f64>,
}

impl SignalOpts {
    fn apply(self, query: &mut Query) {
        push_opt(query, "limit", self.limit);
        push_opt(query, "min_wallets", self.min_wallets);
        push_opt(query, "min_value", self.min_value);
        push_opt(query, "hours", self.hours);
        push_opt(query, "kol", self.kol);
        push_opt(query, "smart", self.smart);
        push_opt(query, "kol_min_buy", self.kol_min_buy);
        push_opt(query, "kol_max_buy", self.kol_max_buy);
        push_opt(query, "kol_exit", self.kol_exit);
        push_opt(query, "smart_min_buy", self.smart_min_buy);
        push_opt(query, "smart_max_buy", self.smart_max_buy);
        push_opt(query, "smart_exit", self.smart_exit);
        push_opt(query, "include_wallets", self.include_wallets);
        push_opt(query, "exclude_wallets", self.exclude_wallets);
        push_opt(query, "min_win_rate", self.min_win_rate);
        push_opt(query, "min_token_age", self.min_token_age);
        push_opt(query, "max_token_age", self.max_token_age);
    }
}

/// Optional parameters for [`Signals::history_with`].
///
/// Everything from `kol` on is a gated filter, with the same meaning as in
/// [`SignalOpts`]. `min_wallets` and the token age filters do not exist here:
/// the history lists tokens that at least 2 wallets bought on the same day. Use
/// `kol` or `smart` to ask for more wallets.
#[derive(Debug, Clone, Default)]
pub struct SignalHistoryOpts {
    /// `"7"`, `"30"`, `"90"` or `"all"`. Server default `"30"`.
    pub days: Option<String>,
    pub limit: Option<u32>,
    /// Entry thresholds for kol as CSV, for example `"3,5,10"`.
    pub kol: Option<String>,
    pub smart: Option<String>,
    pub kol_min_buy: Option<f64>,
    pub kol_max_buy: Option<f64>,
    /// Exit thresholds as remaining holders, CSV in descending order.
    pub kol_exit: Option<String>,
    pub smart_min_buy: Option<f64>,
    pub smart_max_buy: Option<f64>,
    pub smart_exit: Option<String>,
    /// Comma separated wallet addresses.
    pub include_wallets: Option<String>,
    pub exclude_wallets: Option<String>,
    /// Between 0 and 100.
    pub min_win_rate: Option<f64>,
}

impl SignalHistoryOpts {
    fn apply(self, query: &mut Query) {
        push_opt(query, "days", self.days);
        push_opt(query, "limit", self.limit);
        push_opt(query, "kol", self.kol);
        push_opt(query, "smart", self.smart);
        push_opt(query, "kol_min_buy", self.kol_min_buy);
        push_opt(query, "kol_max_buy", self.kol_max_buy);
        push_opt(query, "kol_exit", self.kol_exit);
        push_opt(query, "smart_min_buy", self.smart_min_buy);
        push_opt(query, "smart_max_buy", self.smart_max_buy);
        push_opt(query, "smart_exit", self.smart_exit);
        push_opt(query, "include_wallets", self.include_wallets);
        push_opt(query, "exclude_wallets", self.exclude_wallets);
        push_opt(query, "min_win_rate", self.min_win_rate);
    }
}

/// Optional parameters for [`Tokens::transactions_with`] and [`Tokens::holders_with`].
#[derive(Debug, Clone, Default)]
pub struct TokenOpts {
    /// Restrict to one wallet type. `None` merges every type of the chain.
    pub wallet_type: Option<WalletType>,
    pub limit: Option<u32>,
    /// `pagination.next_cursor` of the previous page, sent with the same limit.
    pub cursor: Option<String>,
    /// Transactions only: trades at or after this time (Unix seconds, Unix
    /// milliseconds or ISO 8601 in UTC). Usually the `created_at` of the newest
    /// trade you already have. A poll that finds nothing new costs 0 credits.
    /// The bound is inclusive, so deduplicate by `tx_signature`. Ignored by
    /// `holders_with`.
    pub since: Option<String>,
}

/// Optional parameters for [`Calls::list`].
#[derive(Debug, Clone, Default)]
pub struct CallsOpts {
    /// Empty for every chain. Base and Elysium have no calls.
    pub chains: Vec<Chain>,
    /// Empty for every tier.
    pub tiers: Vec<CallTier>,
    /// ISO 8601 or Unix seconds.
    pub since: Option<String>,
    pub until: Option<String>,
    /// 1 to 200. Server default 50.
    pub limit: Option<u32>,
    pub cursor: Option<String>,
}

fn check_call_chains(chains: &[Chain]) -> Result<()> {
    if let Some(chain) = chains.iter().find(|c| !c.has_calls()) {
        return Err(Error::InvalidRequest {
            message: format!("{chain} has no calls; calls cover solana, bnb, eth and rh"),
        });
    }
    Ok(())
}

fn push_list<T: ToString>(query: &mut Query, key: &str, values: &[T]) {
    if !values.is_empty() {
        let joined: Vec<String> = values.iter().map(|v| v.to_string()).collect();
        push(query, key, joined.join(","));
    }
}

/// Optional parameters for [`Deployers::tokens`].
#[derive(Debug, Clone, Default)]
pub struct DeployerTokensOpts {
    /// Server default `all`.
    pub status: Option<DeployerTokenStatus>,
    /// 1 to 100. Server default 20.
    pub limit: Option<u32>,
    /// `pagination.next_cursor` of the previous page.
    pub cursor: Option<String>,
}

/// Optional parameters for [`Deployers::activity`].
#[derive(Debug, Clone, Default)]
pub struct DeployerActivityOpts {
    /// Empty for every event type.
    pub types: Vec<DeployerActivityType>,
    /// Only events for this token. Dev trades are then read for it in full.
    pub mint: Option<String>,
    /// 1 to 200. Server default 50.
    pub limit: Option<u32>,
    pub cursor: Option<String>,
}

/// Optional parameters for [`Deployers::leaderboard`].
#[derive(Debug, Clone, Default)]
pub struct DeployerLeaderboardOpts {
    /// Server default `tier` (tier, then migrations).
    pub sort: Option<DeployerSort>,
    /// Server default `30d`. Only deployers who launched in the period are ranked.
    pub period: Option<DeployerPeriod>,
    /// Empty for every tier.
    pub tiers: Vec<DeployerTier>,
    /// 1 to 100. Server default 50.
    pub limit: Option<u32>,
    /// `pagination.next_cursor` of the previous page. Valid for 30 minutes.
    pub cursor: Option<String>,
}

/// Optional parameters for [`Deployers::feed`].
#[derive(Debug, Clone, Default)]
pub struct DeployerFeedOpts {
    /// `None` for launches and migrations. Dev trades are on the stream only,
    /// so [`DeployerEvent::DevBuy`] and [`DeployerEvent::DevSell`] are rejected.
    pub event: Option<DeployerEvent>,
    /// Only deployers at this tier or better. `None` for everyone.
    /// [`DeployerTier::Unrated`] and [`DeployerTier::Rugger`] are rejected.
    pub min_tier: Option<DeployerTier>,
    /// Only tokens of this launchpad, for example `pumpfun`.
    pub launchpad: Option<String>,
    /// Only tokens that at least this many tracked KOL wallets bought.
    pub min_kols: Option<u32>,
    /// Only tokens whose highest market cap reached this many USD.
    pub min_ath_usd: Option<f64>,
    /// Only events from this date (`2026-12-20`) or time
    /// (`2026-12-20T10:00:00Z`), UTC.
    pub from: Option<String>,
    /// Only events up to this date (the whole day) or time, UTC.
    pub to: Option<String>,
    /// Kept for compatibility: every bond proven on chain is listed, however
    /// fast it was. Server default true.
    pub include_instant: Option<bool>,
    /// 1 to 100. Server default 20.
    pub limit: Option<u32>,
    /// With rare filters a page can hold few or no events while
    /// `pagination.has_more` is true. Go on with the cursor to search further back.
    pub cursor: Option<String>,
}

/// Optional parameters for [`Deployers::history`].
#[derive(Debug, Clone, Default)]
pub struct DeployerHistoryOpts {
    /// How many days back, 1 to 365. Server default 30.
    pub days: Option<u32>,
    /// A day like `2026-12-01`. Returns only the record at the end of that day (UTC).
    pub date: Option<String>,
}

/// Optional parameters for [`Deployers::best_tokens`].
#[derive(Debug, Clone, Default)]
pub struct BestTokensOpts {
    /// Bonded within this period. Server default `7d`.
    pub period: Option<DeployerPeriod>,
    /// Elite, good, moderate or rising. Empty for the server default, elite and good.
    pub tiers: Vec<DeployerTier>,
    /// Server default `ath`.
    pub sort: Option<BestTokensSort>,
    /// Also list tokens that rugged. Server default false.
    pub include_rugged: Option<bool>,
    /// 1 to 100. Server default 20.
    pub limit: Option<u32>,
}

/// Optional parameters for [`Tokens::almost_bonded`].
#[derive(Debug, Clone, Default)]
pub struct AlmostBondedOpts {
    /// Lowest curve progress in percent, 60 to 99. Server default 80.
    pub min_progress: Option<f64>,
    /// Highest curve progress in percent.
    pub max_progress: Option<f64>,
    /// Only tokens of deployers at this tier or better. `None` for everyone.
    /// [`DeployerTier::Unrated`] and [`DeployerTier::Rugger`] are rejected.
    pub min_tier: Option<DeployerTier>,
    /// Server default `progress`.
    pub sort: Option<AlmostBondedSort>,
    /// `Some(false)` leaves out tokens whose curve has not moved for 5 minutes.
    /// Server default true.
    pub include_stalled: Option<bool>,
    /// Lowest speed in percentage points per minute.
    pub min_velocity: Option<f64>,
    /// Only tokens launched within this many minutes.
    pub max_age_minutes: Option<f64>,
    /// For example `pumpfun`. Empty for every launchpad.
    pub launchpads: Vec<String>,
    /// 1 to 100. Server default 25.
    pub limit: Option<u32>,
}

/// Rejects a chain the deployer endpoints do not cover.
pub(crate) fn check_deployer_chain(chain: Chain) -> Result<()> {
    if chain.has_deployers() {
        return Ok(());
    }
    Err(Error::InvalidRequest {
        message: format!("{chain} has no deployer data; deployers cover solana, bnb, base, eth and rh"),
    })
}

/// Rejects [`DeployerTier::Unrated`] and [`DeployerTier::Rugger`] as a minimum tier.
pub(crate) fn check_min_tier(min_tier: Option<DeployerTier>) -> Result<()> {
    if matches!(min_tier, Some(DeployerTier::Unrated | DeployerTier::Rugger)) {
        return Err(Error::InvalidRequest {
            message: "min_tier accepts elite, good, moderate, rising, cold or new; leave it None for everyone"
                .to_string(),
        });
    }
    Ok(())
}

fn deployer_query(chain: Chain, address: &str) -> Result<Query> {
    check_deployer_chain(chain)?;
    if address.trim().is_empty() {
        return Err(Error::InvalidRequest {
            message: "address must not be empty".to_string(),
        });
    }
    let mut query = Query::new();
    push(&mut query, "blockchain", chain);
    push(&mut query, "address", address);
    Ok(query)
}

impl FeedOpts {
    fn apply(self, query: &mut Query) {
        push_opt(query, "seconds", self.seconds);
        push_opt(query, "minutes", self.minutes);
        push_opt(query, "hours", self.hours);
        push_opt(query, "limit", self.limit);
        push_opt(query, "mint", self.mint);
    }
}

// ═══════════════════════════════════════════════════════════════════════════
//  RESOURCES
// ═══════════════════════════════════════════════════════════════════════════

/// `/v1/health` and `/v1/meta`.
#[derive(Debug)]
pub struct System<'a> {
    client: &'a CabalSpy,
}

impl System<'_> {
    /// Redis, MySQL and websocket status per chain and wallet type.
    pub async fn health(&self) -> Result<HealthResponse> {
        self.client.get_plain("/health").await
    }

    /// Available chains, wallet types, periods, limits and wallet counts.
    pub async fn meta(&self) -> Result<MetaResponse> {
        self.client.get_plain("/meta").await
    }
}

/// Wallet endpoints.
#[derive(Debug)]
pub struct Wallets<'a> {
    pub(crate) client: &'a CabalSpy,
}

impl Wallets<'_> {
    /// `GET /v1/wallets` — every tracked wallet for one chain and wallet type.
    ///
    /// Omitting `limit` returns every wallet.
    pub async fn list(
        &self,
        chain: Chain,
        wallet_type: WalletType,
        limit: Option<u32>,
        cursor: Option<String>,
    ) -> Result<Envelope<serde_json::Value>> {
        check_type(chain, wallet_type)?;
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push(&mut query, "type", wallet_type);
        push_opt(&mut query, "limit", limit);
        push_opt(&mut query, "cursor", cursor);
        self.client.get("/wallets", query).await
    }

    /// `GET /v1/wallets/history` — trade history. Server default 500, maximum 1000.
    ///
    /// This endpoint nests its pagination inside `data` rather than putting it on
    /// the envelope, so `Envelope::pagination` is `None` here. Read
    /// `data["pagination"]["next_cursor"]` instead.
    pub async fn history(
        &self,
        chain: Chain,
        address: &str,
        limit: Option<u32>,
        cursor: Option<String>,
    ) -> Result<Envelope<serde_json::Value>> {
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push(&mut query, "address", address);
        push_opt(&mut query, "limit", limit);
        push_opt(&mut query, "cursor", cursor);
        self.client.get("/wallets/history", query).await
    }

    /// `GET /v1/wallets/history` with the wallet type: see [`HistoryOpts`] and
    /// [`Wallets::history`].
    pub async fn history_with(
        &self,
        chain: Chain,
        address: &str,
        opts: HistoryOpts,
    ) -> Result<Envelope<serde_json::Value>> {
        if let Some(wallet_type) = opts.wallet_type {
            check_type(chain, wallet_type)?;
        }
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push(&mut query, "address", address);
        push_opt(&mut query, "type", opts.wallet_type);
        push_opt(&mut query, "limit", opts.limit);
        push_opt(&mut query, "cursor", opts.cursor);
        self.client.get("/wallets/history", query).await
    }

    /// `GET /v1/wallets/history` with `category`: swaps, transfers, liquidity and other
    /// moves of one wallet instead of its trades.
    pub async fn movements(&self, chain: Chain, address: &str, opts: MovementOpts) -> Result<Envelope<MovementsList>> {
        let mut query = movement_query(chain, None, &opts)?;
        push(&mut query, "address", address);
        self.client.get("/wallets/history", query).await
    }

    /// `GET /v1/wallets/lookup` — searches an address across all chains and types.
    ///
    /// Takes no chain argument by design. For EVM chains the same address can be
    /// tracked on several of them, and the endpoint returns the first match in the
    /// server's registry order, which may not be the chain you meant.
    pub async fn lookup(&self, address: &str) -> Result<Envelope<serde_json::Value>> {
        let mut query = Query::new();
        push(&mut query, "address", address);
        self.client.get("/wallets/lookup", query).await
    }

    /// `GET /v1/wallets/leaderboard` — ranking for the given period.
    pub async fn leaderboard(
        &self,
        chain: Chain,
        opts: LeaderboardOpts,
    ) -> Result<Envelope<serde_json::Value>> {
        if let Some(wallet_type) = opts.wallet_type {
            check_type(chain, wallet_type)?;
        }
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push_opt(&mut query, "type", opts.wallet_type);
        push_opt(&mut query, "period", opts.period);
        push_opt(&mut query, "limit", opts.limit);
        push_opt(&mut query, "cursor", opts.cursor);
        self.client.get("/wallets/leaderboard", query).await
    }

    /// `GET /v1/wallets/tracker` — period stats and open positions for one wallet.
    pub async fn tracker(
        &self,
        chain: Chain,
        address: &str,
        period: Option<Period>,
    ) -> Result<Envelope<WalletTracker>> {
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push(&mut query, "address", address);
        push_opt(&mut query, "period", period);
        self.client.get("/wallets/tracker", query).await
    }

    /// `GET /v1/wallets/holdings` — current onchain holdings, period independent.
    pub async fn holdings(
        &self,
        chain: Chain,
        address: &str,
    ) -> Result<Envelope<serde_json::Value>> {
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push(&mut query, "address", address);
        self.client.get("/wallets/holdings", query).await
    }

    /// `GET /v1/wallet/pnl_calendar` — daily PNL calendar.
    ///
    /// This endpoint only exists under `/wallet/`, singular.
    pub async fn pnl_calendar(
        &self,
        chain: Chain,
        address: &str,
    ) -> Result<Envelope<serde_json::Value>> {
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push(&mut query, "address", address);
        self.client.get("/wallet/pnl_calendar", query).await
    }

    /// `GET /v1/wallets/connections` — wallets whose traded tokens overlap, 30 days.
    pub async fn connections(
        &self,
        chain: Chain,
        address: &str,
        limit: Option<u32>,
    ) -> Result<Envelope<serde_json::Value>> {
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push(&mut query, "address", address);
        push_opt(&mut query, "limit", limit);
        self.client.get("/wallets/connections", query).await
    }

    /// `POST /v1/wallets/batch` — up to 100 addresses in one request.
    pub async fn batch(
        &self,
        chain: Chain,
        wallet_type: WalletType,
        addresses: &[String],
        fields: Option<&[String]>,
        period: Option<Period>,
    ) -> Result<Envelope<serde_json::Value>> {
        check_type(chain, wallet_type)?;
        if addresses.is_empty() {
            return Err(Error::InvalidRequest {
                message: "addresses must not be empty".to_string(),
            });
        }
        if addresses.len() > BATCH_MAX_ADDRESSES {
            return Err(Error::InvalidRequest {
                message: format!(
                    "at most {BATCH_MAX_ADDRESSES} addresses per request, received {}",
                    addresses.len()
                ),
            });
        }
        let mut body = json!({
            "blockchain": chain.as_str(),
            "type": wallet_type.as_str(),
            "addresses": addresses,
        });
        if let Some(period) = period {
            body["period"] = json!(period.as_str());
        }
        if let Some(fields) = fields {
            body["fields"] = json!(fields);
        }
        self.client.post("/wallets/batch", body).await
    }
}

fn token_query(chain: Chain, mint: &str, opts: &TokenOpts) -> Result<Query> {
    if let Some(wallet_type) = opts.wallet_type {
        check_type(chain, wallet_type)?;
    }
    let mut query = Query::new();
    push(&mut query, "blockchain", chain);
    push(&mut query, "mint", mint);
    push_opt(&mut query, "type", opts.wallet_type);
    push_opt(&mut query, "limit", opts.limit);
    push_opt(&mut query, "cursor", opts.cursor.clone());
    Ok(query)
}

/// Token endpoints.
#[derive(Debug)]
pub struct Tokens<'a> {
    pub(crate) client: &'a CabalSpy,
}

impl Tokens<'_> {
    /// `GET /v1/tokens/transactions` — trades by tracked wallets in this token.
    pub async fn transactions(
        &self,
        chain: Chain,
        mint: &str,
        wallet_type: Option<WalletType>,
        limit: Option<u32>,
    ) -> Result<Envelope<serde_json::Value>> {
        if let Some(wallet_type) = wallet_type {
            check_type(chain, wallet_type)?;
        }
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push(&mut query, "mint", mint);
        push_opt(&mut query, "type", wallet_type);
        push_opt(&mut query, "limit", limit);
        self.client.get("/tokens/transactions", query).await
    }

    /// `GET /v1/tokens/transactions` with paging and polling: see [`TokenOpts`].
    ///
    /// Poll with `since` to get only new trades, then follow
    /// `pagination.next_cursor` with `cursor`.
    pub async fn transactions_with(
        &self,
        chain: Chain,
        mint: &str,
        opts: TokenOpts,
    ) -> Result<Envelope<serde_json::Value>> {
        let mut query = token_query(chain, mint, &opts)?;
        push_opt(&mut query, "since", opts.since);
        self.client.get("/tokens/transactions", query).await
    }

    /// `GET /v1/tokens/transactions` with `category`: moves of one token instead of trades.
    /// `None` as wallet type covers kol and smart.
    pub async fn movements(
        &self,
        chain: Chain,
        mint: &str,
        wallet_type: Option<WalletType>,
        opts: MovementOpts,
    ) -> Result<Envelope<MovementsList>> {
        let mut query = movement_query(chain, wallet_type, &opts)?;
        push(&mut query, "mint", mint);
        self.client.get("/tokens/transactions", query).await
    }

    /// `GET /v1/tokens/holders` with paging: see [`TokenOpts`] (`since` is ignored).
    pub async fn holders_with(
        &self,
        chain: Chain,
        mint: &str,
        opts: TokenOpts,
    ) -> Result<Envelope<serde_json::Value>> {
        let query = token_query(chain, mint, &opts)?;
        self.client.get("/tokens/holders", query).await
    }

    /// `GET /v1/tokens/stats` — aggregated token statistics.
    ///
    /// Passing `None` for the wallet type merges every type of that chain.
    /// Market cap and price are filled on every chain; `market_cap_source` says
    /// whether the value is live or taken from the last tracked trade.
    /// Unrealized PnL and remaining value are filled on Solana only.
    pub async fn stats(
        &self,
        chain: Chain,
        mint: &str,
        wallet_type: Option<WalletType>,
    ) -> Result<Envelope<TokenStats>> {
        if let Some(wallet_type) = wallet_type {
            check_type(chain, wallet_type)?;
        }
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push(&mut query, "mint", mint);
        push_opt(&mut query, "type", wallet_type);
        self.client.get("/tokens/stats", query).await
    }

    /// `GET /v1/tokens/holders` — tracked holders, sorted by balance.
    pub async fn holders(
        &self,
        chain: Chain,
        mint: &str,
        wallet_type: Option<WalletType>,
        limit: Option<u32>,
    ) -> Result<Envelope<serde_json::Value>> {
        if let Some(wallet_type) = wallet_type {
            check_type(chain, wallet_type)?;
        }
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push(&mut query, "mint", mint);
        push_opt(&mut query, "type", wallet_type);
        push_opt(&mut query, "limit", limit);
        self.client.get("/tokens/holders", query).await
    }

    /// `POST /v1/tokens/batch` — up to 100 mints in one request.
    pub async fn batch(
        &self,
        chain: Chain,
        wallet_type: WalletType,
        mints: &[String],
        fields: Option<&[String]>,
    ) -> Result<Envelope<serde_json::Value>> {
        check_type(chain, wallet_type)?;
        if mints.is_empty() {
            return Err(Error::InvalidRequest {
                message: "mints must not be empty".to_string(),
            });
        }
        if mints.len() > BATCH_MAX_MINTS {
            return Err(Error::InvalidRequest {
                message: format!(
                    "at most {BATCH_MAX_MINTS} mints per request, received {}",
                    mints.len()
                ),
            });
        }
        let mut body = json!({
            "blockchain": chain.as_str(),
            "type": wallet_type.as_str(),
            "mints": mints,
        });
        if let Some(fields) = fields {
            body["fields"] = json!(fields);
        }
        self.client.post("/tokens/batch", body).await
    }

    /// `GET /v1/tokens/deployer` — who created this token: the deployer card
    /// with tier and bond rate, the dev's position in the token, tracked buys
    /// and the deployer's other recent tokens.
    pub async fn deployer(&self, chain: Chain, mint: &str) -> Result<Envelope<TokenDeployerResponse>> {
        check_deployer_chain(chain)?;
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push(&mut query, "mint", mint);
        self.client.get("/tokens/deployer", query).await
    }

    /// `GET /v1/tokens/almost-bonded` — tokens close to completing their bonding
    /// curve, with progress, speed, estimated minutes left and the deployer's
    /// record. Solana, BNB Chain and Robinhood Chain.
    pub async fn almost_bonded(
        &self,
        chain: Chain,
        opts: AlmostBondedOpts,
    ) -> Result<Envelope<AlmostBondedResponse>> {
        if !chain.has_almost_bonded() {
            return Err(Error::InvalidRequest {
                message: format!("{chain} has no almost bonded tokens; they cover solana, bnb and rh"),
            });
        }
        check_min_tier(opts.min_tier)?;
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push_opt(&mut query, "min_progress", opts.min_progress);
        push_opt(&mut query, "max_progress", opts.max_progress);
        push_opt(&mut query, "min_tier", opts.min_tier);
        push_opt(&mut query, "sort", opts.sort);
        push_opt(&mut query, "include_stalled", opts.include_stalled);
        push_opt(&mut query, "min_velocity", opts.min_velocity);
        push_opt(&mut query, "max_age_minutes", opts.max_age_minutes);
        push_list(&mut query, "launchpad", &opts.launchpads);
        push_opt(&mut query, "limit", opts.limit);
        self.client.get("/tokens/almost-bonded", query).await
    }
}

/// The transaction feed.
#[derive(Debug)]
pub struct Transactions<'a> {
    client: &'a CabalSpy,
}

impl Transactions<'_> {
    /// `GET /v1/transactions/latest` — most recent trades by tracked wallets.
    pub async fn latest(
        &self,
        chain: Chain,
        wallet_type: WalletType,
        opts: FeedOpts,
    ) -> Result<Envelope<TransactionsList>> {
        check_type(chain, wallet_type)?;
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push(&mut query, "type", wallet_type);
        opts.apply(&mut query);
        self.client.get("/transactions/latest", query).await
    }

    /// `GET /v1/transactions/timerange` — trades in the last N, capped at 60 minutes.
    pub async fn timerange(
        &self,
        chain: Chain,
        wallet_type: WalletType,
        opts: FeedOpts,
    ) -> Result<Envelope<TransactionsList>> {
        check_type(chain, wallet_type)?;
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push(&mut query, "type", wallet_type);
        opts.apply(&mut query);
        self.client.get("/transactions/timerange", query).await
    }

    /// `GET /v1/transactions/latest`, or `/timerange` when `seconds` or `minutes` is set, with
    /// `category`: moves of all kol or smart wallets of a chain instead of trades.
    pub async fn movements(
        &self,
        chain: Chain,
        wallet_type: WalletType,
        opts: MovementOpts,
    ) -> Result<Envelope<MovementsList>> {
        let mut query = movement_query(chain, Some(wallet_type), &opts)?;
        push_opt(&mut query, "mint", opts.mint);
        let window = opts.seconds.is_some() || opts.minutes.is_some();
        push_opt(&mut query, "seconds", opts.seconds);
        push_opt(&mut query, "minutes", opts.minutes);
        self.client.get(if window { "/transactions/timerange" } else { "/transactions/latest" }, query).await
    }

    /// `GET /v1/transactions/count` — trade count and unique wallets, up to 24 hours.
    pub async fn count(
        &self,
        chain: Chain,
        wallet_type: WalletType,
        opts: FeedOpts,
    ) -> Result<Envelope<CountResponse>> {
        check_type(chain, wallet_type)?;
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push(&mut query, "type", wallet_type);
        opts.apply(&mut query);
        self.client.get("/transactions/count", query).await
    }

    /// `GET /v1/transactions/volume` — volume in native currency and USD, up to 24 hours.
    pub async fn volume(
        &self,
        chain: Chain,
        wallet_type: WalletType,
        opts: FeedOpts,
    ) -> Result<Envelope<VolumeResponse>> {
        check_type(chain, wallet_type)?;
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push(&mut query, "type", wallet_type);
        opts.apply(&mut query);
        self.client.get("/transactions/volume", query).await
    }
}

/// Cluster, entry and exit signals.
#[derive(Debug)]
pub struct Signals<'a> {
    client: &'a CabalSpy,
}

impl Signals<'_> {
    /// `GET /v1/signals` — live clusters, entries and exits.
    pub async fn list(
        &self,
        chain: Chain,
        wallet_type: WalletType,
        mode: SignalMode,
        opts: SignalOpts,
    ) -> Result<Envelope<SignalsResponse>> {
        check_type(chain, wallet_type)?;
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push(&mut query, "type", wallet_type);
        push(&mut query, "mode", mode.as_str());
        opts.apply(&mut query);
        self.client.get("/signals", query).await
    }

    /// `GET /v1/signals/history` — backtest over 7, 30 or 90 days, or `"all"`.
    pub async fn history(
        &self,
        chain: Chain,
        wallet_type: WalletType,
        days: Option<&str>,
        limit: Option<u32>,
        mode: Option<SignalMode>,
    ) -> Result<Envelope<serde_json::Value>> {
        check_type(chain, wallet_type)?;
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push(&mut query, "type", wallet_type);
        push_opt(&mut query, "days", days);
        push_opt(&mut query, "limit", limit);
        push_opt(&mut query, "mode", mode.map(|m| m.as_str()));
        self.client.get("/signals/history", query).await
    }

    /// `GET /v1/signals/history` with the gated filters: see [`SignalHistoryOpts`].
    pub async fn history_with(
        &self,
        chain: Chain,
        wallet_type: WalletType,
        opts: SignalHistoryOpts,
    ) -> Result<Envelope<serde_json::Value>> {
        check_type(chain, wallet_type)?;
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push(&mut query, "type", wallet_type);
        opts.apply(&mut query);
        self.client.get("/signals/history", query).await
    }
}

/// Aggregate analytics.
#[derive(Debug)]
pub struct Analytics<'a> {
    client: &'a CabalSpy,
}

impl Analytics<'_> {
    /// `GET /v1/analytics` — volume trend, most traded, win rate or top performers.
    pub async fn get(
        &self,
        chain: Chain,
        wallet_type: WalletType,
        mode: AnalyticsMode,
        period: Option<Period>,
        limit: Option<u32>,
    ) -> Result<Envelope<serde_json::Value>> {
        check_type(chain, wallet_type)?;
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push(&mut query, "type", wallet_type);
        push(&mut query, "mode", mode.as_str());
        push_opt(&mut query, "period", period);
        push_opt(&mut query, "limit", limit);
        self.client.get("/analytics", query).await
    }
}

/// KOL bundle detection. Solana only.
#[derive(Debug)]
pub struct Bundle<'a> {
    client: &'a CabalSpy,
}

impl Bundle<'_> {
    /// `GET /v1/bundle` — snapshot of the bundle stream.
    pub async fn get(&self, mint: &str) -> Result<Envelope<BundleResponse>> {
        let mut query = Query::new();
        push(&mut query, "blockchain", Chain::Solana);
        push(&mut query, "mint", mint);
        self.client.get("/bundle", query).await
    }
}

/// The curated CabalSpy calls, the same ones posted in Discord.
#[derive(Debug)]
pub struct Calls<'a> {
    client: &'a CabalSpy,
}

impl Calls<'_> {
    /// `GET /v1/calls` — newest first, each with its 24 h performance.
    ///
    /// `performance.status` is `pending` for about two days, until the call has
    /// been measured. Follow `pagination.next_cursor` for older calls.
    pub async fn list(&self, opts: CallsOpts) -> Result<Envelope<Vec<Call>>> {
        check_call_chains(&opts.chains)?;
        let mut query = Query::new();
        push_list(&mut query, "blockchain", &opts.chains);
        push_list(&mut query, "tier", &opts.tiers);
        push_opt(&mut query, "since", opts.since);
        push_opt(&mut query, "until", opts.until);
        push_opt(&mut query, "limit", opts.limit);
        push_opt(&mut query, "cursor", opts.cursor);
        self.client.get("/calls", query).await
    }

    /// `GET /v1/calls/stats` — hit rates (2x, 5x, 10x within 24 h) per chain and tier.
    pub async fn stats(
        &self,
        period: Option<CallStatsPeriod>,
        chains: &[Chain],
        tiers: &[CallTier],
    ) -> Result<Envelope<CallStatsResponse>> {
        check_call_chains(chains)?;
        let mut query = Query::new();
        push_opt(&mut query, "period", period);
        push_list(&mut query, "blockchain", chains);
        push_list(&mut query, "tier", tiers);
        self.client.get("/calls/stats", query).await
    }
}

/// Token deployers: the wallets that create tokens, their tier, bond rate,
/// launches, dev trading and creator fees. Solana, BNB Chain, Base, Ethereum
/// and Robinhood Chain.
///
/// To look up the deployer of one token, use [`Tokens::deployer`].
#[derive(Debug)]
pub struct Deployers<'a> {
    pub(crate) client: &'a CabalSpy,
}

impl Deployers<'_> {
    /// `GET /v1/deployers/profile` — tier, launch and bonding stats, token
    /// performance, the dev's own trading, creator fees, funding source and the
    /// tracked wallets that bought their tokens.
    ///
    /// A deployer never seen before is loaded on the first request, which can
    /// take a second longer.
    pub async fn profile(&self, chain: Chain, address: &str) -> Result<Envelope<DeployerProfile>> {
        let query = deployer_query(chain, address)?;
        self.client.get("/deployers/profile", query).await
    }

    /// `GET /v1/deployers/tokens` — every token the deployer created, newest
    /// first. Follow `pagination.next_cursor` with `cursor`.
    pub async fn tokens(
        &self,
        chain: Chain,
        address: &str,
        opts: DeployerTokensOpts,
    ) -> Result<Envelope<DeployerTokensResponse>> {
        let mut query = deployer_query(chain, address)?;
        push_opt(&mut query, "status", opts.status);
        push_opt(&mut query, "limit", opts.limit);
        push_opt(&mut query, "cursor", opts.cursor);
        self.client.get("/deployers/tokens", query).await
    }

    /// `GET /v1/deployers/activity` — launches, migrations, dev buys and sells,
    /// transfers and fee claims, newest first.
    ///
    /// Without `mint`, dev trades, transfers and fee claims are read for the
    /// deployer's newest tokens only; `data.dev_trades_scope` says which.
    pub async fn activity(
        &self,
        chain: Chain,
        address: &str,
        opts: DeployerActivityOpts,
    ) -> Result<Envelope<DeployerActivityResponse>> {
        let mut query = deployer_query(chain, address)?;
        push_list(&mut query, "types", &opts.types);
        push_opt(&mut query, "mint", opts.mint);
        push_opt(&mut query, "limit", opts.limit);
        push_opt(&mut query, "cursor", opts.cursor);
        self.client.get("/deployers/activity", query).await
    }

    /// `GET /v1/deployers/leaderboard` — the best deployers on a chain.
    /// Refreshed about every 10 minutes. Follow `pagination.next_cursor` with
    /// `cursor`; the first 1000 deployers can be paged.
    pub async fn leaderboard(
        &self,
        chain: Chain,
        opts: DeployerLeaderboardOpts,
    ) -> Result<Envelope<DeployerLeaderboardResponse>> {
        check_deployer_chain(chain)?;
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push_opt(&mut query, "sort", opts.sort);
        push_opt(&mut query, "period", opts.period);
        push_list(&mut query, "tier", &opts.tiers);
        push_opt(&mut query, "limit", opts.limit);
        push_opt(&mut query, "cursor", opts.cursor);
        self.client.get("/deployers/leaderboard", query).await
    }

    /// `GET /v1/deployers/feed` — recent launches and migrations on a chain,
    /// newest first, each with the deployer card. For events as they happen,
    /// subscribe with [`crate::DeployerSubscription`].
    pub async fn feed(&self, chain: Chain, opts: DeployerFeedOpts) -> Result<Envelope<DeployerFeedResponse>> {
        check_deployer_chain(chain)?;
        check_min_tier(opts.min_tier)?;
        if matches!(opts.event, Some(DeployerEvent::DevBuy | DeployerEvent::DevSell)) {
            return Err(Error::InvalidRequest {
                message: "the feed has launch and migration events; for dev trades use activity or the stream"
                    .to_string(),
            });
        }
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push_opt(&mut query, "event", opts.event);
        push_opt(&mut query, "min_tier", opts.min_tier);
        push_opt(&mut query, "launchpad", opts.launchpad);
        push_opt(&mut query, "min_kols", opts.min_kols);
        push_opt(&mut query, "min_ath_usd", opts.min_ath_usd);
        push_opt(&mut query, "from", opts.from);
        push_opt(&mut query, "to", opts.to);
        push_opt(&mut query, "include_instant", opts.include_instant);
        push_opt(&mut query, "limit", opts.limit);
        push_opt(&mut query, "cursor", opts.cursor);
        self.client.get("/deployers/feed", query).await
    }

    /// `GET /v1/deployers/history` — tier, bond rate and rug ratio day by day
    /// with every tier change, or the full record of one past day.
    pub async fn history(
        &self,
        chain: Chain,
        address: &str,
        opts: DeployerHistoryOpts,
    ) -> Result<Envelope<DeployerHistoryResponse>> {
        let mut query = deployer_query(chain, address)?;
        push_opt(&mut query, "days", opts.days);
        push_opt(&mut query, "date", opts.date);
        self.client.get("/deployers/history", query).await
    }

    /// `GET /v1/deployers/linked` — other deployer wallets connected by their
    /// first funding, with the combined record of the group. `limit` is 1 to 50,
    /// server default 25.
    ///
    /// Shared funding is a strong hint, not proof that one person runs both wallets.
    pub async fn linked(
        &self,
        chain: Chain,
        address: &str,
        limit: Option<u32>,
    ) -> Result<Envelope<LinkedDeployersResponse>> {
        let mut query = deployer_query(chain, address)?;
        push_opt(&mut query, "limit", limit);
        self.client.get("/deployers/linked", query).await
    }

    /// `GET /v1/deployers/best-tokens` — the best bonded tokens of highly rated
    /// deployers. Tokens that rugged later are left out unless you ask for them.
    pub async fn best_tokens(&self, chain: Chain, opts: BestTokensOpts) -> Result<Envelope<BestTokensResponse>> {
        check_deployer_chain(chain)?;
        if let Some(tier) = opts.tiers.iter().find(|t| **t > DeployerTier::Rising) {
            return Err(Error::InvalidRequest {
                message: format!("best tokens accept the tiers elite, good, moderate and rising, not {tier}"),
            });
        }
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push_opt(&mut query, "period", opts.period);
        push_list(&mut query, "tier", &opts.tiers);
        push_opt(&mut query, "sort", opts.sort);
        push_opt(&mut query, "include_rugged", opts.include_rugged);
        push_opt(&mut query, "limit", opts.limit);
        self.client.get("/deployers/best-tokens", query).await
    }

    /// `GET /v1/deployers/stats` — launches, bond rate, rugs and development
    /// after the bond for a whole chain, with deployers per tier and a comparison
    /// of launchpads. Server default for `period` is `7d`.
    pub async fn stats(
        &self,
        chain: Chain,
        period: Option<DeployerStatsPeriod>,
    ) -> Result<Envelope<DeployerStatsResponse>> {
        check_deployer_chain(chain)?;
        let mut query = Query::new();
        push(&mut query, "blockchain", chain);
        push_opt(&mut query, "period", period);
        self.client.get("/deployers/stats", query).await
    }
}

/// Kept out of the public surface, but used by the type checker in tests.
#[allow(dead_code)]
fn _assert_send_sync() {
    fn assert<T: Send + Sync>() {}
    assert::<CabalSpy>();
    assert::<HashMap<String, serde_json::Value>>();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_constructor_uses_the_demo_key_and_normal_hosts() {
        let client = CabalSpy::builder()
            .demo()
            .base_url(DEFAULT_BASE_URL)
            .ws_url(DEFAULT_WS_URL)
            .build()
            .unwrap();
        assert!(client.is_demo());
        assert_eq!(client.base_url(), "https://api.cabalspy.xyz/v1");
        assert_eq!(
            client.websocket_url(),
            "wss://stream.cabalspy.xyz/?apiKey=demo"
        );
    }

    #[test]
    fn token_query_carries_cursor_and_type() {
        let opts = TokenOpts {
            wallet_type: Some(WalletType::Kol),
            limit: Some(50),
            cursor: Some("c1".to_string()),
            since: Some("2026-11-04T00:00:00Z".to_string()),
        };
        let query = token_query(Chain::Solana, "m", &opts).unwrap();
        let get = |k: &str| query.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone());
        assert_eq!(get("cursor").as_deref(), Some("c1"));
        assert_eq!(get("limit").as_deref(), Some("50"));
        assert_eq!(get("type").as_deref(), Some("kol"));
        assert_eq!(get("since"), None, "since is added by transactions_with only");
    }

    #[test]
    fn deployer_queries_check_chain_and_address() {
        let query = deployer_query(Chain::Base, "0xabc").unwrap();
        assert_eq!(query, vec![
            ("blockchain".to_string(), "base".to_string()),
            ("address".to_string(), "0xabc".to_string()),
        ]);
        assert!(matches!(deployer_query(Chain::Elysium, "0xabc"), Err(Error::InvalidRequest { .. })));
        assert!(deployer_query(Chain::Solana, " ").is_err());
        assert!(check_min_tier(Some(DeployerTier::Unrated)).is_err());
        assert!(check_min_tier(Some(DeployerTier::Rugger)).is_err());
        assert!(check_min_tier(Some(DeployerTier::New)).is_ok());

        let mut query = Query::new();
        push_list(&mut query, "types", &[DeployerActivityType::DevSell, DeployerActivityType::FeeClaim]);
        assert_eq!(query[0].1, "dev_sell,fee_claim");
    }

    #[test]
    fn calls_reject_chains_without_calls() {
        assert!(check_call_chains(&[Chain::Solana, Chain::Bnb, Chain::Eth, Chain::Rh]).is_ok());
        assert!(check_call_chains(&[]).is_ok());
        assert!(check_call_chains(&[Chain::Base]).is_err());
        assert!(check_call_chains(&[Chain::Solana, Chain::Elysium]).is_err());
    }

    #[test]
    fn demo_shortcut_is_a_demo_client() {
        assert!(CabalSpy::demo().unwrap().is_demo());
        assert!(!CabalSpy::new("sk_live_x").unwrap().is_demo());
        assert_eq!(DEMO_API_KEY, "demo");
    }

    #[test]
    fn demo_envelope_is_parsed() {
        let raw = r#"{
            "success": true,
            "data": [{"wallet_address": "abc"}],
            "pagination": {"limit": 5, "has_more": false, "next_cursor": null},
            "meta": {"request_id": "r1"},
            "demo": {
                "notice": "Demo data, delayed 15 minutes.",
                "remaining_today": 17,
                "upgrade": {
                    "test_key": "https://apidashboard.cabalspy.xyz/",
                    "pay_per_call": "https://www.cabalspy.xyz/x402/",
                    "docs": "https://docs.cabalspy.xyz"
                }
            }
        }"#;
        let env: RawEnvelope<serde_json::Value> = serde_json::from_str(raw).unwrap();
        let pagination = env.pagination.unwrap();
        assert_eq!(pagination.limit, 5);
        assert!(!pagination.has_more);
        let info = demo_info(env.demo, Some(3)).unwrap();
        // The body wins over the header.
        assert_eq!(info.remaining_today, Some(17));
        assert_eq!(
            info.upgrade.unwrap().docs.as_deref(),
            Some("https://docs.cabalspy.xyz")
        );
    }

    #[test]
    fn demo_info_falls_back_to_the_header() {
        assert_eq!(demo_info(None, Some(4)).unwrap().remaining_today, Some(4));
        assert!(demo_info(None, None).is_none());
        // A non-object `demo` value does not break anything.
        assert!(demo_info(Some(serde_json::json!(true)), None).is_none());
    }

    /// A local server that gives one canned answer per connection and returns
    /// the request lines and bodies it saw.
    async fn mock(answers: Vec<(u16, &'static str)>) -> (CabalSpy, tokio::task::JoinHandle<Vec<(String, String)>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = CabalSpy::builder()
            .api_key("test")
            .base_url(format!("http://{}/v1", listener.local_addr().unwrap()))
            .max_retries(answers.len() as u32 - 1)
            .build()
            .unwrap();
        let server = tokio::spawn(async move {
            let mut seen = Vec::new();
            for (status, body) in answers {
                let next = tokio::time::timeout(Duration::from_secs(5), listener.accept()).await;
                let Ok(Ok((mut socket, _))) = next else { break };
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];
                let (head, sent) = loop {
                    let n = socket.read(&mut buf).await.unwrap();
                    raw.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&raw).to_string();
                    if let Some((head, rest)) = text.split_once("\r\n\r\n") {
                        let length = head
                            .lines()
                            .filter_map(|l| l.split_once(':'))
                            .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                            .map_or(0, |(_, value)| value.trim().parse::<usize>().unwrap());
                        if rest.len() >= length {
                            break (head.to_string(), rest.to_string());
                        }
                    }
                    assert!(n > 0, "the request ended early");
                };
                let line = head.lines().next().unwrap().trim_end_matches(" HTTP/1.1").to_string();
                seen.push((line, sent));
                let answer = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(answer.as_bytes()).await.unwrap();
            }
            seen
        });
        (client, server)
    }

    const EMPTY: &str = r#"{"success":true,"data":{}}"#;

    #[tokio::test]
    async fn new_deployer_routes_send_the_documented_parameters() {
        let (client, server) = mock(vec![(200, EMPTY); 7]).await;
        let deployers = client.deployers();
        deployers
            .history(Chain::Solana, "W", DeployerHistoryOpts { days: Some(90), ..Default::default() })
            .await
            .unwrap();
        deployers.linked(Chain::Base, "W", Some(5)).await.unwrap();
        deployers
            .best_tokens(
                Chain::Bnb,
                BestTokensOpts {
                    period: Some(DeployerPeriod::D30),
                    tiers: vec![DeployerTier::Elite, DeployerTier::Rising],
                    sort: Some(BestTokensSort::AfterBond),
                    include_rugged: Some(true),
                    limit: Some(3),
                },
            )
            .await
            .unwrap();
        deployers.stats(Chain::Eth, Some(DeployerStatsPeriod::H24)).await.unwrap();
        client
            .tokens()
            .almost_bonded(
                Chain::Rh,
                AlmostBondedOpts {
                    min_progress: Some(90.0),
                    min_tier: Some(DeployerTier::Good),
                    sort: Some(AlmostBondedSort::Eta),
                    include_stalled: Some(false),
                    launchpads: vec!["a".into(), "b".into()],
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        deployers
            .feed(
                Chain::Solana,
                DeployerFeedOpts {
                    launchpad: Some("pumpfun".into()),
                    min_kols: Some(2),
                    min_ath_usd: Some(50000.0),
                    from: Some("2026-12-01".into()),
                    to: Some("2026-12-02".into()),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        deployers
            .leaderboard(Chain::Solana, DeployerLeaderboardOpts { cursor: Some("c1".into()), ..Default::default() })
            .await
            .unwrap();
        let lines: Vec<String> = server.await.unwrap().into_iter().map(|(line, _)| line).collect();
        assert_eq!(
            lines,
            [
                "GET /v1/deployers/history?blockchain=solana&address=W&days=90",
                "GET /v1/deployers/linked?blockchain=base&address=W&limit=5",
                "GET /v1/deployers/best-tokens?blockchain=bnb&period=30d&tier=elite%2Crising&sort=after_bond&include_rugged=true&limit=3",
                "GET /v1/deployers/stats?blockchain=eth&period=24h",
                "GET /v1/tokens/almost-bonded?blockchain=rh&min_progress=90&min_tier=good&sort=eta&include_stalled=false&launchpad=a%2Cb",
                "GET /v1/deployers/feed?blockchain=solana&launchpad=pumpfun&min_kols=2&min_ath_usd=50000&from=2026-12-01&to=2026-12-02",
                "GET /v1/deployers/leaderboard?blockchain=solana&cursor=c1",
            ]
        );
    }

    #[tokio::test]
    async fn movements_send_the_category() {
        const MOVES: &str = r#"{"success":true,"data":{"blockchain":"solana","category":["swap"],"currency":"SOL","count":1,
            "movements":[{"tx_signature":"S","category":"swap","subcategory":"token_token","mint":"A","from_mint":"B","from_amount":2.5,"value":null}]},
            "pagination":{"limit":5,"total":null,"has_more":true,"next_cursor":"N"}}"#;
        let (client, server) = mock(vec![(200, MOVES); 4]).await;
        let opts = MovementOpts { categories: vec![MoveCategory::Swap, MoveCategory::Transfer], limit: Some(5), ..Default::default() };
        let page = client.wallets().movements(Chain::Solana, "W", opts.clone()).await.unwrap();
        assert_eq!(page.data.movements[0].category, Some(MoveCategory::Swap));
        assert_eq!(page.data.movements[0].from_amount, Some(2.5));
        assert_eq!(page.pagination.unwrap().next_cursor.as_deref(), Some("N"));
        client.tokens().movements(Chain::Bnb, "M", None, opts.clone()).await.unwrap();
        client.transactions().movements(Chain::Base, WalletType::Smart, opts.clone()).await.unwrap();
        client.transactions().movements(Chain::Eth, WalletType::Kol, MovementOpts { minutes: Some(5), ..opts.clone() }).await.unwrap();
        assert!(client.transactions().movements(Chain::Solana, WalletType::Whale, opts).await.is_err());
        assert!(client.wallets().movements(Chain::Solana, "W", MovementOpts::default()).await.is_err());
        let seen = format!("{:?}", server.await.unwrap());
        for part in ["/v1/wallets/history?", "/v1/tokens/transactions?", "/v1/transactions/latest?", "/v1/transactions/timerange?", "category=swap%2Ctransfer", "minutes=5"] {
            assert!(seen.contains(part), "{part} missing in {seen}");
        }
    }

    #[tokio::test]
    async fn sniper_routes_send_the_documented_parameters() {
        use crate::snipers::*;
        let (client, server) = mock(vec![(200, EMPTY); 13]).await;
        let snipers = client.snipers();
        let opts = SniperLeaderboardOpts {
            period: Some(SniperPeriod::D7),
            sort: Some(SniperSort::WinRate),
            min_snipes: Some(20),
            exclude_kol: Some(true),
            limit: Some(5),
            ..Default::default()
        };
        snipers.leaderboard(Chain::Solana, opts).await.unwrap();
        snipers.profile(Chain::Bnb, "W", Some(SniperPeriod::All)).await.unwrap();
        let opts = SnipesOpts {
            status: Some(SniperStatus::SoldAll),
            entry_class: Some(SniperClass::Block0),
            sort: Some(SnipesSort::Pnl),
            include_trades: true,
            ..Default::default()
        };
        snipers.snipes(Chain::Solana, "W", opts).await.unwrap();
        let opts = SniperActivityOpts {
            mint: Some("M".into()),
            event_type: Some(SniperActivityType::SniperExit),
            min_value_usd: Some(100.0),
            confirmed_only: Some(true),
            ..Default::default()
        };
        snipers.activity(Chain::Rh, opts).await.unwrap();
        snipers.calendar(Chain::Eth, "W", Some("2026-12-29"), None).await.unwrap();
        snipers.linked(Chain::Base, "W", Some(5), None).await.unwrap();
        snipers.stats(Chain::Solana, Some(SniperPeriod::D1)).await.unwrap();
        let tokens = client.tokens();
        let opts = TokenSnipersOpts { sort: Some(TokenSnipersSort::Hold), cursor: Some("c".into()), ..Default::default() };
        tokens.snipers(Chain::Solana, "M", opts).await.unwrap();
        let opts = FirstBuyersOpts { role: Some(FirstBuyerRole::SameBlockGroup), ..Default::default() };
        tokens.first_buyers(Chain::Solana, "M", opts).await.unwrap();
        tokens.sniper_chart(Chain::Solana, "M", Some(SniperChartInterval::M1)).await.unwrap();
        tokens.snipers_batch(Chain::Solana, &["M1", "M2"]).await.unwrap();
        client.deployers().snipers(Chain::Solana, "D", None, Some("c")).await.unwrap();
        client.wallets().classify(Chain::Bnb, &["W"]).await.unwrap();
        let seen = server.await.unwrap();
        let lines: Vec<&str> = seen.iter().map(|(line, _)| line.as_str()).collect();
        assert_eq!(
            lines,
            [
                "GET /v1/snipers/leaderboard?blockchain=solana&period=7d&sort=win_rate&min_snipes=20&exclude_kol=true&limit=5",
                "GET /v1/snipers/profile?blockchain=bnb&address=W&period=all",
                "GET /v1/snipers/snipes?blockchain=solana&address=W&status=sold_all&class=block_0&sort=pnl&include=trades",
                "GET /v1/snipers/activity?blockchain=rh&mint=M&type=sniper_exit&min_value_usd=100&confirmed_only=true",
                "GET /v1/snipers/calendar?blockchain=eth&address=W&from=2026-12-29",
                "GET /v1/snipers/linked?blockchain=base&address=W&limit=5",
                "GET /v1/snipers/stats?blockchain=solana&period=1d",
                "GET /v1/tokens/snipers?blockchain=solana&mint=M&sort=hold&cursor=c",
                "GET /v1/tokens/first-buyers?blockchain=solana&mint=M&role=same_block_group",
                "GET /v1/tokens/snipers/chart?blockchain=solana&mint=M&interval=1m",
                "POST /v1/tokens/snipers/batch",
                "GET /v1/deployers/snipers?blockchain=solana&address=D&cursor=c",
                "POST /v1/wallets/classify",
            ]
        );
        assert_eq!(seen[10].1, r#"{"blockchain":"solana","mints":["M1","M2"]}"#);
        assert_eq!(seen[12].1, r#"{"addresses":["W"],"blockchain":"bnb"}"#);
    }

    #[tokio::test]
    async fn impossible_sniper_requests_never_leave() {
        let client = CabalSpy::builder().api_key("test").base_url("http://127.0.0.1:9").max_retries(0).build().unwrap();
        fn local<T>(result: Result<T>) -> bool {
            matches!(result, Err(Error::InvalidRequest { .. }))
        }
        assert!(local(client.snipers().stats(Chain::Elysium, None).await));
        assert!(local(client.snipers().profile(Chain::Elysium, "W", None).await));
        assert!(local(client.tokens().snipers_batch(Chain::Solana, &[]).await));
        assert!(local(client.tokens().snipers_batch(Chain::Solana, &["M"; 51]).await));
        assert!(local(client.wallets().classify(Chain::Solana, &["W"; 101]).await));
    }

    #[tokio::test]
    async fn history_calls_send_type_and_filters() {
        let (client, server) = mock(vec![(200, EMPTY); 2]).await;
        let opts = HistoryOpts { wallet_type: Some(WalletType::Smart), limit: Some(10), ..Default::default() };
        client.wallets().history_with(Chain::Solana, "W", opts).await.unwrap();
        let opts = SignalHistoryOpts {
            days: Some("7".into()),
            kol: Some("3,5".into()),
            min_win_rate: Some(60.0),
            ..Default::default()
        };
        client.signals().history_with(Chain::Solana, WalletType::Kol, opts).await.unwrap();
        let seen = server.await.unwrap();
        assert_eq!(seen[0].0, "GET /v1/wallets/history?blockchain=solana&address=W&type=smart&limit=10");
        assert_eq!(
            seen[1].0,
            "GET /v1/signals/history?blockchain=solana&type=kol&days=7&kol=3%2C5&min_win_rate=60"
        );
    }

    #[tokio::test]
    async fn webhook_operations_use_the_documented_routes() {
        use crate::webhooks::{WebhookCreate, WebhookStatus, WebhookUpdate};
        let hook = r#"{"success":true,"data":{"id":"wh_1","secret":"s","status":"active"}}"#;
        let list = r#"{"success":true,"data":{"webhooks":[{"id":"wh_1"}],"limit":10}}"#;
        let deleted = r#"{"success":true,"data":{"id":"wh_1","deleted":true}}"#;
        let test = r#"{"success":true,"data":{"delivered":true,"ok":true,"status":200}}"#;
        let (client, server) = mock(vec![
            (201, hook),
            (200, list),
            (200, hook),
            (200, hook),
            (200, test),
            (200, hook),
            (200, deleted),
        ])
        .await;
        let hooks = client.webhooks();
        let create = WebhookCreate { url: "https://a.example/h".into(), ..Default::default() };
        assert_eq!(hooks.create(create).await.unwrap().data.secret.as_deref(), Some("s"));
        assert_eq!(hooks.list().await.unwrap().data.webhooks.len(), 1);
        hooks.get("wh_1").await.unwrap();
        let pause = WebhookUpdate { status: Some(WebhookStatus::Paused), ..Default::default() };
        hooks.update("wh_1", pause).await.unwrap();
        assert_eq!(hooks.test("wh_1").await.unwrap().data.status, Some(200));
        hooks.rotate_secret("wh_1").await.unwrap();
        assert_eq!(hooks.delete("wh_1").await.unwrap().data.deleted, Some(true));

        let seen = server.await.unwrap();
        let lines: Vec<&str> = seen.iter().map(|(line, _)| line.as_str()).collect();
        assert_eq!(
            lines,
            [
                "POST /v1/webhooks",
                "GET /v1/webhooks",
                "GET /v1/webhooks/wh_1",
                "PATCH /v1/webhooks/wh_1",
                "POST /v1/webhooks/wh_1/test",
                "POST /v1/webhooks/wh_1/rotate-secret",
                "DELETE /v1/webhooks/wh_1",
            ]
        );
        assert_eq!(seen[0].1, r#"{"url":"https://a.example/h"}"#);
        assert_eq!(seen[3].1, r#"{"status":"paused"}"#);
    }

    #[tokio::test]
    async fn creating_a_webhook_is_not_repeated_after_a_server_error() {
        use crate::webhooks::WebhookCreate;
        const FAIL: &str = r#"{"success":false,"error":{"code":"internal_error","message":"x"}}"#;
        let create = || WebhookCreate { url: "https://a.example/h".into(), ..Default::default() };

        let (client, server) = mock(vec![(500, FAIL), (200, EMPTY)]).await;
        assert!(client.webhooks().create(create()).await.is_err());
        // The next request gets the second answer, so there was exactly one POST.
        client.webhooks().list().await.unwrap();
        let seen = server.await.unwrap();
        assert_eq!(seen[1].0, "GET /v1/webhooks");

        // A rate limit means nothing was created, and reads are always repeated.
        let (client, server) = mock(vec![(429, FAIL), (200, EMPTY)]).await;
        client.webhooks().create(create()).await.unwrap();
        assert_eq!(server.await.unwrap().len(), 2);
        let (client, server) = mock(vec![(500, FAIL), (200, EMPTY)]).await;
        client.webhooks().list().await.unwrap();
        assert_eq!(server.await.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn impossible_deployer_requests_never_leave() {
        let client = CabalSpy::builder().api_key("test").base_url("http://127.0.0.1:9").max_retries(0).build().unwrap();
        fn local<T>(result: Result<T>) -> bool {
            matches!(result, Err(Error::InvalidRequest { .. }))
        }
        let deployers = client.deployers();
        assert!(local(deployers.stats(Chain::Elysium, None).await));
        assert!(local(deployers.linked(Chain::Elysium, "W", None).await));
        assert!(local(client.tokens().almost_bonded(Chain::Base, Default::default()).await));
        let cold = BestTokensOpts { tiers: vec![DeployerTier::Cold], ..Default::default() };
        assert!(local(deployers.best_tokens(Chain::Solana, cold).await));
        let trades = DeployerFeedOpts { event: Some(DeployerEvent::DevSell), ..Default::default() };
        assert!(local(deployers.feed(Chain::Solana, trades).await));
        let rugger = DeployerFeedOpts { min_tier: Some(DeployerTier::Rugger), ..Default::default() };
        assert!(local(deployers.feed(Chain::Solana, rugger).await));
    }
}
