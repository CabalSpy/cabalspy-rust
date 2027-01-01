//! Websocket subscription messages.
//!
//! The crate does not open the socket itself; connect to
//! [`crate::CabalSpy::websocket_url`] with the client of your choice (for
//! example `tokio-tungstenite`), send the JSON built here as a text frame, and
//! read events with [`crate::DeployerStreamMessage::parse`].

use serde_json::{json, Value};

use crate::client::{check_deployer_chain, check_min_tier};
use crate::error::{Error, Result};
use crate::models::{Chain, DeployerEvent, DeployerTier, MoveCategory, Movement, WalletProfile, WalletType};

/// Most deployer wallets one subscription can watch.
pub const DEPLOYER_STREAM_MAX_WALLETS: usize = 500;

/// Most tokens one subscription can watch.
pub const DEPLOYER_STREAM_MAX_MINTS: usize = 500;

/// A subscription to the deployer stream: token launches, migrations and the
/// dev's own trades, with the deployer's tier and record, live.
///
/// One subscription per channel: subscribing to the same channel again
/// replaces its filters. Each delivered event costs 1 credit, so filter to what
/// you use.
///
/// ```
/// use cabalspy::{Chain, DeployerEvent, DeployerSubscription, DeployerTier};
///
/// let sub = DeployerSubscription {
///     chain: Some(Chain::Solana),
///     events: vec![DeployerEvent::Migration],
///     min_tier: Some(DeployerTier::Good),
///     ..Default::default()
/// };
/// let frame = sub.subscribe_message().unwrap().to_string();
/// assert!(frame.contains(r#""channel":"deployer.solana""#));
/// ```
#[derive(Debug, Clone, Default)]
pub struct DeployerSubscription {
    /// `None` subscribes to `deployer.*`, every chain.
    pub chain: Option<Chain>,
    /// Empty for launches and migrations. Dev trades are only sent when you list
    /// [`DeployerEvent::DevBuy`] or [`DeployerEvent::DevSell`].
    pub events: Vec<DeployerEvent>,
    /// Only deployers at this tier or better. `None` for everyone.
    pub min_tier: Option<DeployerTier>,
    /// A watch list of deployer wallets, at most 500. Empty for every deployer.
    pub deployers: Vec<String>,
    /// Only these tokens, at most 500. Empty for every token.
    pub mints: Vec<String>,
    /// Dev trades only: leave out trades below this value in USD, and trades
    /// whose value is unknown.
    pub min_value_usd: Option<f64>,
    /// `Some(false)` leaves out tokens that bonded within 60 seconds of launch.
    /// Server default true.
    pub include_instant: Option<bool>,
}

impl DeployerSubscription {
    /// `deployer.<chain>`, or `deployer.*` when no chain is set.
    pub fn channel(&self) -> String {
        match self.chain {
            Some(chain) => format!("deployer.{}", chain.as_str()),
            None => "deployer.*".to_string(),
        }
    }

    /// The `subscribe` frame. Fails before anything is sent for a chain without
    /// deployer data, more than 500 wallets or tokens, or `Unrated` or `Rugger`
    /// as the minimum tier.
    pub fn subscribe_message(&self) -> Result<Value> {
        if let Some(chain) = self.chain {
            check_deployer_chain(chain)?;
        }
        check_min_tier(self.min_tier)?;
        if self.deployers.len() > DEPLOYER_STREAM_MAX_WALLETS {
            return Err(Error::InvalidRequest {
                message: format!(
                    "at most {DEPLOYER_STREAM_MAX_WALLETS} deployers per subscription, received {}",
                    self.deployers.len()
                ),
            });
        }

        if self.mints.len() > DEPLOYER_STREAM_MAX_MINTS {
            return Err(Error::InvalidRequest {
                message: format!(
                    "at most {DEPLOYER_STREAM_MAX_MINTS} mints per subscription, received {}",
                    self.mints.len()
                ),
            });
        }

        let mut message = json!({ "op": "subscribe", "channel": self.channel() });
        if !self.events.is_empty() {
            let events: Vec<&str> = self.events.iter().map(|e| e.as_str()).collect();
            message["events"] = json!(events);
        }
        if let Some(tier) = self.min_tier {
            message["min_tier"] = json!(tier.as_str());
        }
        if !self.deployers.is_empty() {
            message["deployers"] = json!(self.deployers);
        }
        if !self.mints.is_empty() {
            message["mints"] = json!(self.mints);
        }
        if let Some(min_value_usd) = self.min_value_usd {
            message["min_value_usd"] = json!(min_value_usd);
        }
        if let Some(include_instant) = self.include_instant {
            message["include_instant"] = json!(include_instant);
        }
        Ok(message)
    }

    /// The `unsubscribe` frame for this subscription's channel.
    pub fn unsubscribe_message(&self) -> Value {
        json!({ "op": "unsubscribe", "channel": self.channel() })
    }

    /// Asks the gateway to list your deployer subscriptions.
    pub fn list_message() -> Value {
        json!({ "op": "subscriptions", "stream": "deployer" })
    }
}

/// A subscription to the activity stream: swaps, transfers, liquidity and other moves of
/// kol or smart wallets. Each event costs 1 credit. [`MoveCategory::Other`] and incoming
/// transfers contain a lot of unwanted tokens, so pick the category you need.
///
/// ```
/// use cabalspy::{ActivitySubscription, Chain, MoveCategory, WalletType};
///
/// let sub = ActivitySubscription::new(Chain::Solana, WalletType::Kol, Some(MoveCategory::Swap));
/// assert_eq!(sub.subscribe_message().unwrap()["category"], "swap");
/// ```
#[derive(Debug, Clone)]
pub struct ActivitySubscription {
    pub chain: Chain,
    /// Kol or Smart.
    pub wallet_type: WalletType,
    /// `None` for every category.
    pub category: Option<MoveCategory>,
    /// `None` for every token.
    pub token: Option<String>,
}

impl ActivitySubscription {
    pub fn new(chain: Chain, wallet_type: WalletType, category: Option<MoveCategory>) -> Self {
        Self { chain, wallet_type, category, token: None }
    }

    fn message(&self, op: &str) -> Value {
        json!({
            "op": op,
            "stream": "activity",
            "blockchain": self.chain.as_str(),
            "type": self.wallet_type.as_str(),
            "category": self.category.map_or("*", |c| c.as_str()),
            "token": self.token.as_deref().unwrap_or("*"),
        })
    }

    /// The `subscribe` frame. Fails for whale wallets, which have no activity.
    pub fn subscribe_message(&self) -> Result<Value> {
        if self.wallet_type == WalletType::Whale {
            return Err(Error::InvalidRequest {
                message: "the activity stream has kol and smart wallets only".to_string(),
            });
        }
        Ok(self.message("subscribe"))
    }

    /// The `unsubscribe` frame.
    pub fn unsubscribe_message(&self) -> Value {
        self.message("unsubscribe")
    }
}

/// The `data` of a `wallet_activity` event.
#[derive(Debug, Clone, serde::Deserialize, Default)]
pub struct WalletActivityData {
    #[serde(default)]
    pub wallet: Option<String>,
    #[serde(default)]
    pub profile: WalletProfile,
    /// `tx_signature` holds the signature; `slot` is in `extra`.
    #[serde(default)]
    pub activity: Movement,
}

/// A `wallet_activity` event of the activity stream.
#[derive(Debug, Clone, serde::Deserialize, Default)]
pub struct ActivityStreamMessage {
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub event: Option<String>,
    #[serde(default)]
    pub data: WalletActivityData,
}

impl ActivityStreamMessage {
    /// Parses one text frame. `None` unless it is a `wallet_activity` event.
    pub fn parse(text: &str) -> Option<Self> {
        let msg: Self = serde_json::from_str(text).ok()?;
        (msg.event.as_deref() == Some("wallet_activity")).then_some(msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_is_built_and_parsed() {
        let mut sub = ActivitySubscription::new(Chain::Bnb, WalletType::Smart, None);
        assert_eq!(
            sub.subscribe_message().unwrap(),
            json!({ "op": "subscribe", "stream": "activity", "blockchain": "bnb", "type": "smart", "category": "*", "token": "*" })
        );
        sub.wallet_type = WalletType::Whale;
        assert!(sub.subscribe_message().is_err());
        let msg = ActivityStreamMessage::parse(
            r#"{"success":true,"channel":"activity.bnb.smart.swap","event":"wallet_activity","data":{"wallet":"W","profile":{"name":"N"},
                "activity":{"signature":"S","slot":1,"category":"swap","subcategory":"token_token","mint":"A","token_amount":3.5,"value":null}}}"#,
        )
        .unwrap();
        assert_eq!(msg.data.activity.tx_signature.as_deref(), Some("S"));
        assert_eq!(msg.data.activity.category, Some(MoveCategory::Swap));
        assert!(ActivityStreamMessage::parse(r#"{"type":"subscribed","stream":"activity"}"#).is_none());
    }

    #[test]
    fn everything_on_every_chain_is_a_bare_subscribe() {
        let message = DeployerSubscription::default().subscribe_message().unwrap();
        assert_eq!(message, json!({ "op": "subscribe", "channel": "deployer.*" }));
    }

    #[test]
    fn filters_are_sent_as_the_gateway_expects() {
        let sub = DeployerSubscription {
            chain: Some(Chain::Bnb),
            events: vec![DeployerEvent::Launch, DeployerEvent::Migration],
            min_tier: Some(DeployerTier::Elite),
            deployers: vec!["0xfdcad9c77dea8361a4a4c4f0e394c98fabe30a93".to_string()],
            include_instant: Some(true),
            ..Default::default()
        };
        assert_eq!(
            sub.subscribe_message().unwrap(),
            json!({
                "op": "subscribe",
                "channel": "deployer.bnb",
                "events": ["launch", "migration"],
                "min_tier": "elite",
                "deployers": ["0xfdcad9c77dea8361a4a4c4f0e394c98fabe30a93"],
                "include_instant": true
            })
        );
        assert_eq!(
            sub.unsubscribe_message(),
            json!({ "op": "unsubscribe", "channel": "deployer.bnb" })
        );
        assert_eq!(DeployerSubscription::list_message()["stream"], "deployer");
    }

    #[test]
    fn dev_trades_can_be_filtered_by_token_and_value() {
        let sub = DeployerSubscription {
            chain: Some(Chain::Solana),
            events: vec![DeployerEvent::DevBuy, DeployerEvent::DevSell],
            mints: vec!["M1".to_string()],
            min_value_usd: Some(100.0),
            ..Default::default()
        };
        assert_eq!(
            sub.subscribe_message().unwrap(),
            json!({
                "op": "subscribe",
                "channel": "deployer.solana",
                "events": ["dev_buy", "dev_sell"],
                "mints": ["M1"],
                "min_value_usd": 100.0
            })
        );
    }

    #[test]
    fn impossible_subscriptions_are_rejected_locally() {
        let elysium = DeployerSubscription {
            chain: Some(Chain::Elysium),
            ..Default::default()
        };
        assert!(matches!(elysium.subscribe_message(), Err(Error::InvalidRequest { .. })));

        let unrated = DeployerSubscription {
            min_tier: Some(DeployerTier::Unrated),
            ..Default::default()
        };
        assert!(unrated.subscribe_message().is_err());

        let rugger = DeployerSubscription {
            min_tier: Some(DeployerTier::Rugger),
            ..Default::default()
        };
        assert!(rugger.subscribe_message().is_err());

        let too_many = DeployerSubscription {
            deployers: vec!["w".to_string(); DEPLOYER_STREAM_MAX_WALLETS + 1],
            ..Default::default()
        };
        assert!(too_many.subscribe_message().is_err());

        let too_many = DeployerSubscription {
            mints: vec!["m".to_string(); DEPLOYER_STREAM_MAX_MINTS + 1],
            ..Default::default()
        };
        assert!(too_many.subscribe_message().is_err());
    }
}
