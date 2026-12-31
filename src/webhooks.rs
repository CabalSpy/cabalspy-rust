//! Webhooks: manage them, and check that an incoming call is genuine.
//!
//! A webhook is a signed HTTPS call to your own address when a dev launches a
//! token, a token bonds, gets close to its bond or rugs. Each delivered event
//! costs 1 credit; managing webhooks and tests are free.
//!
//! A webhook of type [`WebhookType::Sniper`] follows the trades of one sniper
//! wallet instead. Read its calls with [`crate::SniperWebhookEvent::parse`].
//!
//! ```
//! use cabalspy::{verify_webhook_signature, DeployerWebhookEvent, WebhookEvent, WEBHOOK_TOLERANCE};
//!
//! /// `timestamp` and `signature` are the headers `X-CabalSpy-Timestamp` and
//! /// `X-CabalSpy-Signature`, `body` is the raw request body.
//! fn handle(body: &[u8], timestamp: &str, signature: &str, secret: &str) -> u16 {
//!     if verify_webhook_signature(body, timestamp, signature, secret, WEBHOOK_TOLERANCE).is_err() {
//!         return 401;
//!     }
//!     match DeployerWebhookEvent::parse(body) {
//!         Ok(event) if event.event == Some(WebhookEvent::Rug) => println!("rug: {:?}", event.data.token),
//!         Ok(event) => println!("{:?} {}", event.event, event.id),
//!         Err(_) => return 400,
//!     }
//!     200
//! }
//! # assert_eq!(handle(b"{}", "1", "sha256=00", "s"), 401);
//! ```

use std::collections::HashMap;
use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::Sha256;
use thiserror::Error as ThisError;

use crate::client::{check_deployer_chain, check_min_tier, CabalSpy};
use crate::error::{Error, Result};
use crate::snipers::check_sniper_chain;
use crate::models::{
    lenient, lenient_i64, lenient_vec, null_as_default, Chain, DeployerCard, DeployerTier, DeployerToken, Envelope,
};

/// Most deployer wallets one webhook can watch.
pub const WEBHOOK_MAX_DEPLOYERS: usize = 500;

/// The recommended age limit for [`verify_webhook_signature`]: 5 minutes.
pub const WEBHOOK_TOLERANCE: Duration = Duration::from_secs(300);

/// What a webhook follows. It cannot be changed later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WebhookType {
    /// Launches, bonds and rugs of token deployers.
    #[default]
    Deployer,
    /// Every trade of one sniper wallet.
    Sniper,
}

impl WebhookType {
    pub fn as_str(self) -> &'static str {
        match self {
            WebhookType::Deployer => "deployer",
            WebhookType::Sniper => "sniper",
        }
    }
}

impl fmt::Display for WebhookType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An event a webhook can send. The first four are for deployer webhooks, the
/// others for sniper webhooks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebhookEvent {
    /// A deployer created a token.
    Launch,
    /// A token completed its curve and the migration is proven on chain.
    Migration,
    /// A token reached 90% of its curve, once per token. Solana, BNB Chain and
    /// Robinhood Chain.
    AlmostBonded,
    /// 90% or more of a token's rise is gone in one step.
    Rug,
    /// The first buy of a sniper in a token.
    Snipe,
    /// A sniper buys the token again.
    SniperBuy,
    /// A sniper sells a part.
    SniperSell,
    /// A sniper sold everything.
    SniperExit,
}

impl WebhookEvent {
    /// The webhook type that sends this event.
    pub fn webhook_type(self) -> WebhookType {
        match self {
            WebhookEvent::Launch | WebhookEvent::Migration | WebhookEvent::AlmostBonded | WebhookEvent::Rug => {
                WebhookType::Deployer
            }
            _ => WebhookType::Sniper,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            WebhookEvent::Launch => "launch",
            WebhookEvent::Migration => "migration",
            WebhookEvent::AlmostBonded => "almost_bonded",
            WebhookEvent::Rug => "rug",
            WebhookEvent::Snipe => "snipe",
            WebhookEvent::SniperBuy => "sniper_buy",
            WebhookEvent::SniperSell => "sniper_sell",
            WebhookEvent::SniperExit => "sniper_exit",
        }
    }
}

impl fmt::Display for WebhookEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The state of a webhook. You can set `Active` and `Paused`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WebhookStatus {
    Active,
    Paused,
    /// Switched off by CabalSpy because your address kept failing. Fix it, send
    /// a test and set the status back to `Active`.
    Disabled,
}

impl WebhookStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            WebhookStatus::Active => "active",
            WebhookStatus::Paused => "paused",
            WebhookStatus::Disabled => "disabled",
        }
    }
}

impl fmt::Display for WebhookStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The minimum tier of a webhook.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WebhookMinTier {
    /// Every deployer.
    All,
    /// Deployers at this tier or better. `Unrated` and `Rugger` are rejected.
    AtLeast(DeployerTier),
}

impl From<DeployerTier> for WebhookMinTier {
    fn from(tier: DeployerTier) -> Self {
        WebhookMinTier::AtLeast(tier)
    }
}

/// A new webhook, for [`Webhooks::create`].
#[derive(Debug, Clone, Default)]
pub struct WebhookCreate {
    /// Your address: https on the standard port, with a public domain name.
    pub url: String,
    /// Default `Deployer`.
    pub webhook_type: WebhookType,
    /// The wallet a `Sniper` webhook follows, exactly one. Only for that type.
    pub address: Option<String>,
    /// Empty for the server default: migrations, or all four events of a
    /// `Sniper` webhook.
    pub events: Vec<WebhookEvent>,
    /// Empty for the server default: Solana, or every EVM chain with sniper data
    /// when `address` is a 0x address.
    pub chains: Vec<Chain>,
    /// `None` for every deployer.
    pub min_tier: Option<WebhookMinTier>,
    /// Only these deployer wallets, at most 500. Empty for every deployer.
    pub deployers: Vec<String>,
    /// A name for your own overview.
    pub label: Option<String>,
}

/// Changes to a webhook, for [`Webhooks::update`]. `None` leaves a field as it is.
#[derive(Debug, Clone, Default)]
pub struct WebhookUpdate {
    pub url: Option<String>,
    /// Another wallet for a `Sniper` webhook.
    pub address: Option<String>,
    pub events: Option<Vec<WebhookEvent>>,
    pub chains: Option<Vec<Chain>>,
    pub min_tier: Option<WebhookMinTier>,
    pub deployers: Option<Vec<String>>,
    pub label: Option<String>,
    /// `Active` or `Paused`.
    pub status: Option<WebhookStatus>,
}

fn invalid(message: impl Into<String>) -> Error {
    Error::InvalidRequest { message: message.into() }
}

impl WebhookUpdate {
    fn into_body(self) -> Result<Value> {
        let mut body = Map::new();
        if let Some(url) = self.url {
            if url.trim().is_empty() {
                return Err(invalid("url must not be empty"));
            }
            body.insert("url".into(), json!(url));
        }
        if let Some(address) = self.address {
            if address.trim().is_empty() {
                return Err(invalid("address must not be empty"));
            }
            body.insert("address".into(), json!(address));
        }
        if let Some(events) = self.events {
            body.insert("events".into(), json!(events));
        }
        if let Some(chains) = self.chains {
            for chain in &chains {
                check_deployer_chain(*chain)?;
            }
            body.insert("chains".into(), json!(chains));
        }
        match self.min_tier {
            Some(WebhookMinTier::All) => {
                body.insert("min_tier".into(), json!("all"));
            }
            Some(WebhookMinTier::AtLeast(tier)) => {
                check_min_tier(Some(tier))?;
                body.insert("min_tier".into(), json!(tier));
            }
            None => {}
        }
        if let Some(deployers) = self.deployers {
            if deployers.len() > WEBHOOK_MAX_DEPLOYERS {
                return Err(invalid(format!(
                    "at most {WEBHOOK_MAX_DEPLOYERS} deployers per webhook, received {}",
                    deployers.len()
                )));
            }
            body.insert("deployers".into(), json!(deployers));
        }
        if let Some(label) = self.label {
            body.insert("label".into(), json!(label));
        }
        if let Some(status) = self.status {
            if status == WebhookStatus::Disabled {
                return Err(invalid("status accepts active or paused"));
            }
            body.insert("status".into(), json!(status));
        }
        if body.is_empty() {
            return Err(invalid("nothing to change: set at least one field"));
        }
        Ok(Value::Object(body))
    }
}

impl WebhookCreate {
    fn into_body(self) -> Result<Value> {
        fn some<T>(list: Vec<T>) -> Option<Vec<T>> {
            (!list.is_empty()).then_some(list)
        }
        let kind = self.webhook_type;
        if let Some(event) = self.events.iter().find(|e| e.webhook_type() != kind) {
            return Err(invalid(format!("{event} is not an event of a {kind} webhook")));
        }
        if kind == WebhookType::Sniper {
            if self.address.is_none() {
                return Err(invalid("a sniper webhook needs the address of one wallet"));
            }
            if self.min_tier.is_some() || !self.deployers.is_empty() {
                return Err(invalid("min_tier and deployers are not used by sniper webhooks"));
            }
            for chain in &self.chains {
                check_sniper_chain(*chain)?;
            }
        } else if self.address.is_some() {
            return Err(invalid("address is only used by sniper webhooks"));
        }
        let mut body = WebhookUpdate {
            url: Some(self.url),
            address: self.address,
            events: some(self.events),
            chains: some(self.chains),
            min_tier: self.min_tier,
            deployers: some(self.deployers),
            label: self.label,
            status: None,
        }
        .into_body()?;
        if kind != WebhookType::Deployer {
            body["type"] = json!(kind);
        }
        Ok(body)
    }
}

/// A webhook on your account.
#[derive(Clone, Deserialize, Default)]
pub struct Webhook {
    #[serde(default, deserialize_with = "null_as_default")]
    pub id: String,
    #[serde(rename = "type", default, deserialize_with = "lenient")]
    pub webhook_type: Option<WebhookType>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub status: Option<WebhookStatus>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub events: Vec<WebhookEvent>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub chains: Vec<Chain>,
    /// `None` when the webhook covers every tier.
    #[serde(default, deserialize_with = "lenient")]
    pub min_tier: Option<DeployerTier>,
    /// Empty for every deployer.
    #[serde(default, deserialize_with = "null_as_default")]
    pub deployers: Vec<String>,
    /// The wallet a `Sniper` webhook follows.
    #[serde(default)]
    pub address: Option<String>,
    /// The signing secret. Only [`Webhooks::create`] and
    /// [`Webhooks::rotate_secret`] return it, so store it. `Debug` hides it.
    #[serde(default)]
    pub secret: Option<String>,
    /// The last deliveries, at most 50. Only [`Webhooks::get`] returns them.
    #[serde(default, deserialize_with = "null_as_default")]
    pub recent_deliveries: Vec<WebhookDelivery>,
    /// Everything else, for example the delivery counters.
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

/// Leaves the signing secret out, so that logging a webhook does not leak it.
impl fmt::Debug for Webhook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Webhook")
            .field("id", &self.id)
            .field("webhook_type", &self.webhook_type)
            .field("label", &self.label)
            .field("url", &self.url)
            .field("status", &self.status)
            .field("events", &self.events)
            .field("chains", &self.chains)
            .field("min_tier", &self.min_tier)
            .field("deployers", &self.deployers)
            .field("address", &self.address)
            .field("secret", &self.secret.as_ref().map(|_| "***"))
            .field("recent_deliveries", &self.recent_deliveries)
            .field("extra", &self.extra)
            .finish()
    }
}

/// `data` of `GET /v1/webhooks`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct WebhookList {
    #[serde(default, deserialize_with = "null_as_default")]
    pub webhooks: Vec<Webhook>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

/// One delivery, or the result of [`Webhooks::test`].
#[derive(Debug, Clone, Deserialize, Default)]
pub struct WebhookDelivery {
    /// The event id, the same on every attempt.
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub event: Option<WebhookEvent>,
    #[serde(default)]
    pub test: Option<bool>,
    #[serde(default)]
    pub ok: Option<bool>,
    /// The HTTP status your address answered with.
    #[serde(default, deserialize_with = "lenient_i64")]
    pub status: Option<i64>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub attempts: Option<i64>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

/// `data` of a webhook call.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerWebhookData {
    #[serde(default, deserialize_with = "lenient")]
    pub blockchain: Option<Chain>,
    #[serde(default)]
    pub timestamp: Option<String>,
    /// A `rug` event adds `rug` with the market cap before and after, an
    /// `almost_bonded` event adds `almost_bonded` with progress, speed and
    /// estimated minutes left. Both are in [`DeployerToken::extra`].
    #[serde(default, deserialize_with = "null_as_default")]
    pub token: DeployerToken,
    #[serde(default, deserialize_with = "null_as_default")]
    pub deployer: DeployerCard,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

/// The body of a deployer webhook call. Check it with [`verify_webhook_signature`]
/// before you trust it.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeployerWebhookEvent {
    /// The same on every attempt. Use it to skip duplicates.
    #[serde(default, deserialize_with = "null_as_default")]
    pub id: String,
    /// `None` for an event type this crate does not know yet.
    #[serde(default, deserialize_with = "lenient")]
    pub event: Option<WebhookEvent>,
    #[serde(default)]
    pub created_at: Option<String>,
    /// True for events sent by [`Webhooks::test`].
    #[serde(default, deserialize_with = "null_as_default")]
    pub test: bool,
    #[serde(default, deserialize_with = "null_as_default")]
    pub data: DeployerWebhookData,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

impl DeployerWebhookEvent {
    /// Parses the raw request body.
    pub fn parse(body: &[u8]) -> Result<Self> {
        serde_json::from_slice(body).map_err(|err| Error::Decode(format!("webhook body: {err}")))
    }
}

/// `data` of `DELETE /v1/webhooks/{id}`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct WebhookDeleted {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub deleted: Option<bool>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

/// Why [`verify_webhook_signature`] refused a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ThisError)]
pub enum WebhookSignatureError {
    #[error("the webhook secret is empty")]
    MissingSecret,
    #[error("the timestamp header is not a Unix time in seconds")]
    InvalidTimestamp,
    #[error("the timestamp is too far from now")]
    TimestampOutOfRange,
    #[error("the signature does not match")]
    InvalidSignature,
}

/// Checks that a webhook call comes from CabalSpy.
///
/// * `body`: the raw request body, exactly as received. Do not parse and
///   serialize it again.
/// * `timestamp`: the `X-CabalSpy-Timestamp` header.
/// * `signature`: the `X-CabalSpy-Signature` header, `sha256=` and 64 hex digits.
/// * `secret`: from [`Webhooks::create`] or [`Webhooks::rotate_secret`].
/// * `tolerance`: how far the timestamp may be from now, usually
///   [`WEBHOOK_TOLERANCE`].
///
/// The comparison takes constant time. See the [module docs](self) for an example.
pub fn verify_webhook_signature(
    body: &[u8],
    timestamp: &str,
    signature: &str,
    secret: &str,
    tolerance: Duration,
) -> std::result::Result<(), WebhookSignatureError> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    verify_at(body, timestamp, signature, secret, tolerance, now)
}

fn verify_at(
    body: &[u8],
    timestamp: &str,
    signature: &str,
    secret: &str,
    tolerance: Duration,
    now: u64,
) -> std::result::Result<(), WebhookSignatureError> {
    if secret.is_empty() {
        return Err(WebhookSignatureError::MissingSecret);
    }
    // `parse` alone would also accept a leading plus sign.
    if !timestamp.bytes().all(|b| b.is_ascii_digit()) {
        return Err(WebhookSignatureError::InvalidTimestamp);
    }
    let sent: u64 = timestamp.parse().map_err(|_| WebhookSignatureError::InvalidTimestamp)?;
    if now.abs_diff(sent) > tolerance.as_secs() {
        return Err(WebhookSignatureError::TimestampOutOfRange);
    }

    let given = signature
        .strip_prefix("sha256=")
        .and_then(decode_hex_32)
        .ok_or(WebhookSignatureError::InvalidSignature)?;
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes())
        .map_err(|_| WebhookSignatureError::InvalidSignature)?;
    mac.update(timestamp.as_bytes());
    mac.update(b".");
    mac.update(body);
    mac.verify_slice(&given)
        .map_err(|_| WebhookSignatureError::InvalidSignature)
}

fn decode_hex_32(text: &str) -> Option<[u8; 32]> {
    let digits = text.as_bytes();
    if digits.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (byte, pair) in out.iter_mut().zip(digits.chunks_exact(2)) {
        let high = (pair[0] as char).to_digit(16)?;
        let low = (pair[1] as char).to_digit(16)?;
        *byte = (high * 16 + low) as u8;
    }
    Some(out)
}

/// Webhooks on your account, at most 10. Solana, BNB Chain, Base,
/// Ethereum and Robinhood Chain. Needs your own API key, the public demo key
/// cannot use them.
///
/// `create`, `delete` and `test` are not repeated after a timeout or a server
/// error, because the first request may have worked.
#[derive(Debug)]
pub struct Webhooks<'a> {
    pub(crate) client: &'a CabalSpy,
}

fn webhook_path(id: &str, action: &str) -> Result<String> {
    // The id becomes part of the path, so nothing that could change the path gets in.
    let valid = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !valid {
        return Err(invalid("the webhook id is empty or has characters that are not allowed"));
    }
    Ok(format!("/webhooks/{id}{action}"))
}

impl Webhooks<'_> {
    /// `POST /v1/webhooks`. The answer contains the signing
    /// [`secret`](Webhook::secret). It is shown only here, so store it.
    ///
    /// ```no_run
    /// # async fn run() -> Result<(), cabalspy::Error> {
    /// use cabalspy::{CabalSpy, Chain, DeployerTier, WebhookCreate, WebhookEvent};
    ///
    /// let client = CabalSpy::from_env()?;
    /// let hook = client.webhooks().create(WebhookCreate {
    ///     url: "https://yourapp.com/hooks/cabalspy".to_string(),
    ///     events: vec![WebhookEvent::Migration, WebhookEvent::Rug],
    ///     chains: vec![Chain::Solana],
    ///     min_tier: Some(DeployerTier::Good.into()),
    ///     ..Default::default()
    /// }).await?;
    /// let secret = hook.data.secret; // store it
    /// # Ok(()) }
    /// ```
    pub async fn create(&self, webhook: WebhookCreate) -> Result<Envelope<Webhook>> {
        let body = webhook.into_body()?;
        self.client
            .send(reqwest::Method::POST, "/webhooks", Vec::new(), Some(body), false)
            .await
    }

    /// `GET /v1/webhooks`: your webhooks with status and counters.
    pub async fn list(&self) -> Result<Envelope<WebhookList>> {
        self.client.get("/webhooks", Vec::new()).await
    }

    /// `GET /v1/webhooks/{id}`: one webhook with its last 50 deliveries.
    pub async fn get(&self, id: &str) -> Result<Envelope<Webhook>> {
        self.client.get(&webhook_path(id, "")?, Vec::new()).await
    }

    /// `PATCH /v1/webhooks/{id}`: change any field, pause it or switch it on again.
    pub async fn update(&self, id: &str, changes: WebhookUpdate) -> Result<Envelope<Webhook>> {
        let path = webhook_path(id, "")?;
        let body = changes.into_body()?;
        self.client
            .send(reqwest::Method::PATCH, &path, Vec::new(), Some(body), true)
            .await
    }

    /// `DELETE /v1/webhooks/{id}`.
    pub async fn delete(&self, id: &str) -> Result<Envelope<WebhookDeleted>> {
        let path = webhook_path(id, "")?;
        self.client
            .send(reqwest::Method::DELETE, &path, Vec::new(), None, false)
            .await
    }

    /// `POST /v1/webhooks/{id}/test`: sends a recent real event, marked `"test": true`. Free.
    pub async fn test(&self, id: &str) -> Result<Envelope<WebhookDelivery>> {
        let path = webhook_path(id, "/test")?;
        self.client
            .send(reqwest::Method::POST, &path, Vec::new(), None, false)
            .await
    }

    /// `POST /v1/webhooks/{id}/rotate-secret`: creates a new
    /// [`secret`](Webhook::secret). The old one stops working at once.
    pub async fn rotate_secret(&self, id: &str) -> Result<Envelope<Webhook>> {
        let path = webhook_path(id, "/rotate-secret")?;
        self.client
            .send(reqwest::Method::POST, &path, Vec::new(), None, true)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Made up for this test. The expected value was computed with Python:
    // hmac.new(b"whsec_test", b"1798000000." + body, hashlib.sha256).hexdigest()
    const SECRET: &str = "whsec_test";
    const TIMESTAMP: &str = "1798000000";
    const NOW: u64 = 1_798_000_000;
    const BODY: &[u8] = br#"{"id":"evt_1","event":"rug","test":false,"data":{"blockchain":"solana"}}"#;
    const SIGNATURE: &str = "sha256=7da197e13afe6deda7d6e6a05ab128ccc6326bf3f2e6c5daafcd1ad1a594454f";

    fn check(body: &[u8], timestamp: &str, signature: &str, secret: &str, now: u64) -> Option<WebhookSignatureError> {
        verify_at(body, timestamp, signature, secret, WEBHOOK_TOLERANCE, now).err()
    }

    #[test]
    fn a_genuine_call_passes_inside_the_tolerance() {
        assert_eq!(check(BODY, TIMESTAMP, SIGNATURE, SECRET, NOW), None);
        assert_eq!(check(BODY, TIMESTAMP, SIGNATURE, SECRET, NOW + 300), None);
        assert_eq!(check(BODY, TIMESTAMP, SIGNATURE, SECRET, NOW - 300), None);
    }

    #[test]
    fn everything_else_is_refused() {
        use WebhookSignatureError::*;
        assert_eq!(check(b"{}", TIMESTAMP, SIGNATURE, SECRET, NOW), Some(InvalidSignature));
        assert_eq!(check(BODY, TIMESTAMP, SIGNATURE, "other", NOW), Some(InvalidSignature));
        assert_eq!(check(BODY, "1798000001", SIGNATURE, SECRET, NOW), Some(InvalidSignature));
        assert_eq!(check(BODY, TIMESTAMP, &SIGNATURE[7..], SECRET, NOW), Some(InvalidSignature));
        assert_eq!(check(BODY, TIMESTAMP, "sha256=zz", SECRET, NOW), Some(InvalidSignature));
        assert_eq!(check(BODY, TIMESTAMP, "", SECRET, NOW), Some(InvalidSignature));
        assert_eq!(check(BODY, TIMESTAMP, SIGNATURE, "", NOW), Some(MissingSecret));
        assert_eq!(check(BODY, TIMESTAMP, SIGNATURE, SECRET, NOW + 301), Some(TimestampOutOfRange));
        assert_eq!(check(BODY, TIMESTAMP, SIGNATURE, SECRET, NOW - 301), Some(TimestampOutOfRange));
        for bad in ["", "abc", "-5", "+1798000000", "99999999999999999999999"] {
            assert_eq!(check(BODY, bad, SIGNATURE, SECRET, NOW), Some(InvalidTimestamp), "{bad}");
        }
        // The public function uses the real clock, so this old call is refused.
        assert_eq!(
            verify_webhook_signature(BODY, "1000000000", SIGNATURE, SECRET, WEBHOOK_TOLERANCE),
            Err(TimestampOutOfRange)
        );
    }

    #[test]
    fn events_are_parsed() {
        let body = br#"{
            "id": "evt_49862e92", "event": "almost_bonded", "created_at": "2026-12-23T10:06:17Z", "test": true,
            "data": {"blockchain": "solana", "timestamp": "2026-12-23T10:06:16Z",
                     "token": {"mint": "M", "launchpad": "pumpfun", "almost_bonded": {"progress_pct": 91.2}},
                     "deployer": {"wallet": "W", "tier": "good", "bond_rate_pct": 45.2, "rug_rate_pct": 9.5}}
        }"#;
        let event = DeployerWebhookEvent::parse(body).unwrap();
        assert_eq!(event.event, Some(WebhookEvent::AlmostBonded));
        assert!(event.test);
        assert_eq!(event.data.blockchain, Some(Chain::Solana));
        assert_eq!(event.data.token.extra["almost_bonded"]["progress_pct"], 91.2);
        assert_eq!(event.data.deployer.rug_rate_pct, Some(9.5));

        // A test without a recent event has no token, and new event types do not fail.
        let empty = br#"{"id": "evt_2", "event": "new_kind", "data": {"token": null, "deployer": null}}"#;
        let event = DeployerWebhookEvent::parse(empty).unwrap();
        assert_eq!(event.event, None);
        assert_eq!(event.data.token.mint, None);
        assert!(DeployerWebhookEvent::parse(b"nope").is_err());
    }

    #[test]
    fn bodies_hold_only_what_was_set() {
        let create = WebhookCreate { url: "https://a.example/h".into(), ..Default::default() };
        assert_eq!(create.into_body().unwrap(), json!({ "url": "https://a.example/h" }));

        let update = WebhookUpdate {
            min_tier: Some(WebhookMinTier::All),
            status: Some(WebhookStatus::Paused),
            ..Default::default()
        };
        assert_eq!(update.into_body().unwrap(), json!({ "min_tier": "all", "status": "paused" }));
    }

    #[test]
    fn impossible_webhooks_are_rejected_locally() {
        let base = || WebhookCreate { url: "https://a.example/h".into(), ..Default::default() };
        assert!(WebhookCreate::default().into_body().is_err());
        assert!(WebhookCreate { chains: vec![Chain::Elysium], ..base() }.into_body().is_err());
        assert!(WebhookCreate { min_tier: Some(DeployerTier::Rugger.into()), ..base() }.into_body().is_err());
        assert!(WebhookCreate { deployers: vec!["w".into(); 501], ..base() }.into_body().is_err());
        assert!(WebhookUpdate::default().into_body().is_err());
        assert!(WebhookUpdate { status: Some(WebhookStatus::Disabled), ..Default::default() }.into_body().is_err());
        for bad in ["", "a/b", "..", "a?b", "a b"] {
            assert!(webhook_path(bad, "").is_err(), "{bad}");
        }
        assert_eq!(webhook_path("wh_1-a", "/test").unwrap(), "/webhooks/wh_1-a/test");
    }

    #[test]
    fn sniper_webhooks_follow_one_wallet() {
        let base = || WebhookCreate {
            url: "https://a.example/h".into(),
            webhook_type: WebhookType::Sniper,
            address: Some("W".into()),
            ..Default::default()
        };
        let create = WebhookCreate { events: vec![WebhookEvent::SniperExit], ..base() };
        assert_eq!(
            create.into_body().unwrap(),
            json!({ "type": "sniper", "url": "https://a.example/h", "address": "W", "events": ["sniper_exit"] })
        );
        assert!(WebhookCreate { address: None, ..base() }.into_body().is_err());
        assert!(WebhookCreate { events: vec![WebhookEvent::Rug], ..base() }.into_body().is_err());
        assert!(WebhookCreate { min_tier: Some(WebhookMinTier::All), ..base() }.into_body().is_err());
        assert!(WebhookCreate { webhook_type: WebhookType::Deployer, ..base() }.into_body().is_err());

        let hook: Webhook =
            serde_json::from_str(r#"{"id": "wh_1", "type": "sniper", "address": "W", "events": ["snipe"]}"#).unwrap();
        assert_eq!(hook.webhook_type, Some(WebhookType::Sniper));
        assert_eq!(hook.address.as_deref(), Some("W"));
        assert_eq!(hook.events, vec![WebhookEvent::Snipe]);
    }

    #[test]
    fn debug_hides_the_secret() {
        let hook: Webhook = serde_json::from_str(
            r#"{"id": "wh_1", "secret": "whsec_abc", "min_tier": "all", "events": ["rug", "later"], "delivered_count": 3}"#,
        )
        .unwrap();
        assert_eq!(hook.secret.as_deref(), Some("whsec_abc"));
        assert_eq!(hook.min_tier, None);
        assert_eq!(hook.events, vec![WebhookEvent::Rug]);
        assert_eq!(hook.extra["delivered_count"], 3);
        assert!(!format!("{hook:?}").contains("whsec_abc"));
    }
}
