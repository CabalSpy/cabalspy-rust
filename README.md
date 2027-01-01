# CabalSpy Rust SDK: KOL, Smart Money, Deployer, Sniper & Insider API

**The official Rust SDK for [CabalSpy](https://www.cabalspy.xyz/), the labeled wallet API.** See who is behind a trade: KOLs, smart money, whales, token deployers (devs), snipers and insiders, in real time on **Solana, BNB Chain, Base, Ethereum, Robinhood Chain and Elysium**.

```bash
cargo add cabalspy
cargo add tokio --features macros,rt-multi-thread
```

Async client for 40+ REST endpoints, plus webhooks. It does not open WebSocket streams itself, see [Status](#status). Free plan, no credit card. [Website](https://www.cabalspy.xyz/) · [Docs](https://docs.cabalspy.xyz/) · [Free API key](https://apidashboard.cabalspy.xyz/register) · [Pricing](https://www.cabalspy.xyz/pricing/)

## What you get

| Data | What you get | Chains |
|---|---|---|
| **[KOL API](https://www.cabalspy.xyz/kol-api/)** | 3,400+ KOL wallets with name, picture and X profile: live trades, holdings, PnL, win rate, leaderboards | all 6 |
| **[Smart Money API](https://www.cabalspy.xyz/smart-money-api/)** | 3,200+ smart money wallets, picked by their on-chain track record, with the same data | all 6 |
| **Whale wallets** | 25+ whales with trades, holdings and PnL | Solana |
| **[Token Deployer API](https://www.cabalspy.xyz/deployer-api/)** | The dev behind any token: 546,000+ deployer wallets and 3.3M+ launches with tier, bond rate, rug ratio, linked wallets, dev sells and almost bonded tokens | all except Elysium |
| **[Sniper API](https://www.cabalspy.xyz/sniper-api/)** | 37,000+ sniper wallets that buy within 3 seconds of a token's first trade: PnL, win rate, entry speed, hold time, and the first buyers of any token | all except Elysium |
| **[Insider API](https://www.cabalspy.xyz/insider-api/)** | How many insiders hold a token and how much of the supply they own | all 6 (supply share: not Elysium) |
| **Token data** | Holders, trades, buy pressure, price and market cap of any token that tracked wallets trade | all 6 |
| **[Signals](https://www.cabalspy.xyz/use-cases/kol-signals/)** | Cluster buys, entries and exits of KOL and smart money wallets | all 6 |
| **[Bundle detection](https://www.cabalspy.xyz/use-cases/kol-bundle-detection/)** | KOLs that buy together with hidden side wallets | Solana |
| **[Crypto Calls API](https://www.cabalspy.xyz/calls-api/)** | Curated token calls with measured 24-hour performance | Solana, BNB Chain, Ethereum, Robinhood Chain |
| **Webhooks** | Signed calls for launches, bonds, rugs and the trades of a sniper wallet | all except Elysium |

Tier and bond rate exist on Solana, BNB Chain and Robinhood Chain, almost bonded tokens too. Snipers are tracked since December 29, 2026.

## What you can build

- **[Copy trading bots](https://www.cabalspy.xyz/use-cases/kol-signals/)** that react when several KOL or smart money wallets buy the same token
- **[Dev checks](https://www.cabalspy.xyz/use-cases/dev-check/)** and **[sniper checks](https://www.cabalspy.xyz/use-cases/sniper-check/)** for token pages: who launched it, who sniped it, who still holds
- **[Launch and rug alerts](https://www.cabalspy.xyz/use-cases/launch-alerts/)** for Telegram, Discord or your own app
- **[Wallet trackers](https://www.cabalspy.xyz/use-cases/kol-wallet-tracking/)** and **[leaderboards](https://www.cabalspy.xyz/use-cases/kol-leaderboard/)** with PnL and win rate
- **[Holder tables](https://www.cabalspy.xyz/use-cases/kol-holders-table/)** and **[chart markers](https://www.cabalspy.xyz/use-cases/kol-chart-events/)** for trading terminals

CabalSpy data runs in production at Axiom, Genius Terminal, Trojan and o1.exchange.

## Quick start

```rust
use cabalspy::{CabalSpy, Chain, LeaderboardOpts, Period, SignalMode, SignalOpts, WalletType};

#[tokio::main]
async fn main() -> Result<(), cabalspy::Error> {
    let client = CabalSpy::from_env()?;   // reads CABALSPY_API_KEY

    let wallet = client.wallets().lookup("As7HjL7dzzvbRbaD3WCun47robib2kmAKRXMvjHkSMB5").await?;
    println!("{:?}", wallet.data);

    let board = client.wallets().leaderboard(Chain::Solana, LeaderboardOpts {
        wallet_type: Some(WalletType::Kol),
        period: Some(Period::D7),
        limit: Some(25),
        ..Default::default()
    }).await?;

    let signals = client.signals().list(
        Chain::Solana, WalletType::Kol, SignalMode::Cluster,
        SignalOpts { min_wallets: Some(5), hours: Some(1), ..Default::default() },
    ).await?;

    for signal in &signals.data.signals {
        println!("{:?} {:?}", signal.token.token_name, signal.window.wallet_count);
    }
    Ok(())
}
```

## Try it without signing up

The public demo key needs no account. `CabalSpy::demo()` uses it against the normal API:

```rust
let client = cabalspy::CabalSpy::demo()?;   // api key "demo"
let kols = client.wallets().list(Chain::Solana, WalletType::Kol, None, None).await?;
println!("{:?} requests left today", kols.demo.and_then(|d| d.remaining_today));
```

Or with no key at all:

```bash
curl "https://demo-api.cabalspy.xyz/v1/wallets?blockchain=solana&type=kol"
```

- 20 requests per IP per UTC day, shared between REST and websocket (each connection counts as one)
- Data delayed by 15 minutes, at most 5 rows per list, no pagination
- Websocket: one connection per IP, up to 3 subscriptions, closed after 30 minutes
- Every response carries a `demo` block (`Envelope::demo`) with `remaining_today` and upgrade links
- Once the budget is spent, requests fail with `Error::DemoLimit { resets_in_seconds, .. }`

For realtime data, get a free test key (1,000 requests per month) at
[apidashboard.cabalspy.xyz](https://apidashboard.cabalspy.xyz/), or pay per call with
[x402](https://www.cabalspy.xyz/x402/).

## Chain coverage

| Chain | Variant | Currency | Wallet types |
|---|---|---|---|
| Solana | `Chain::Solana` | SOL | Kol, Smart, Whale |
| BNB Chain | `Chain::Bnb` | BNB | Kol, Smart |
| Base | `Chain::Base` | ETH | Kol, Smart |
| Ethereum | `Chain::Eth` | ETH | Kol, Smart |
| Robinhood Chain | `Chain::Rh` | ETH | Kol, Smart |
| Elysium | `Chain::Elysium` | HYPE | Kol, Smart |

Impossible combinations are rejected before a request goes out, so a mistake costs no credits:

```rust
let result = client.wallets().list(Chain::Eth, WalletType::Whale, None, None).await;
// Err(Error::InvalidRequest { message: "eth has no whale wallets; it supports: kol, smart" })
```

### KOL tracking API for Solana

The deepest coverage of the six. Solana is the only chain with `WalletType::Whale`, unrealized PnL
on REST, and the bundle endpoint that detects KOL wallets buying through Jito
bundles alongside side wallets they control.

```rust
let bundles = client.bundle().get("MINT_ADDRESS").await?;
for entry in &bundles.data.bundles {
    println!("{:?} confidence {:?}", entry.kol_wallet, entry.confidence);
}
```

### KOL tracking API for BNB Chain

`Kol` and `Smart` wallets, denominated in BNB.

```rust
let board = client.wallets()
    .leaderboard(Chain::Bnb, LeaderboardOpts { period: Some(Period::D7), ..Default::default() })
    .await?;
```

### KOL tracking API for Base

Base carries both `Kol` and `Smart` wallets. Addresses are EVM format, values are denominated in ETH.

```rust
let feed = client.transactions()
    .latest(Chain::Base, WalletType::Smart, FeedOpts { limit: Some(50), ..Default::default() })
    .await?;
```

### KOL and smart money tracking API for Ethereum

Ethereum mainnet carries `Kol` and `Smart` wallets, denominated in ETH.

### KOL tracking API for Robinhood Chain

Robinhood Chain is Robinhood's Ethereum L2 on the Arbitrum Orbit stack, with ETH as the gas token.
Both `Kol` and `Smart` wallets are tracked.

```rust
let volume = client.transactions()
    .volume(Chain::Rh, WalletType::Kol, FeedOpts { hours: Some(24), ..Default::default() })
    .await?;
```

### KOL tracking API for Elysium

Elysium, the Hyperliquid L2, carries `Kol` and `Smart` wallets, denominated in HYPE. Calls,
deployers and snipers do not cover it.

> **Market cap and unrealized PnL**
>
> On REST, market cap and price are filled on every chain; `unrealized_pnl_*` and `remaining_*`
> only on Solana, elsewhere they are `None`. Realized PnL, invested amounts, holdings and counters
> work on every chain. See `Chain::has_rest_unrealized_pnl()`.
>
> The websocket gateway sends the unrealized values on every chain, and unlike REST it does not
> zero them once a position is fully sold.

## Calls

The curated CabalSpy calls, the same ones posted in Discord, with the wallets behind each call and
how it performed over the 24 hours after it. Chains `Solana`, `Bnb`, `Eth` and `Rh`
(Base and Elysium have none);
tiers `Gamble`, `Moderate`, `Good`, `Big` and `Whale` (the last two on Solana only).

```rust
use cabalspy::{CallStatsPeriod, CallTier, CallsOpts, Chain};

let calls = client.calls().list(CallsOpts {
    chains: vec![Chain::Solana],
    tiers: vec![CallTier::Good, CallTier::Moderate],
    ..Default::default()
}).await?;
for call in &calls.data {
    let peak = call.performance.as_ref().and_then(|p| p.peak_multiple);
    println!("{:?} {:?} peak {:?}", call.tier_label, call.token.symbol, peak);
}

let stats = client.calls().stats(Some(CallStatsPeriod::D30), &[], &[]).await?;
println!("{:?} % reached 2x", stats.data.totals.hit_rate.get("2x"));
```

`performance.status` is `"pending"` for about two days, until the call has been measured. Older
calls are on the next page, via `pagination.next_cursor`. For calls as they happen, subscribe to
`{"op":"subscribe","stream":"call"}` on the websocket gateway.

## Deployers

Token deployers are the wallets that create tokens. Every deployer gets a tier (`Elite`, `Good`,
`Moderate`, `Rising`, `Cold`, `New`, `Unrated`, `Rugger`) from how often their launchpad tokens
migrate and how often they rug. Covers `Solana`, `Bnb`, `Base`, `Eth` and `Rh`; Elysium is rejected
before a request goes out.

The tiers from `Elite` to `New` need a bonding curve that can be checked on chain, so they exist on
Solana, BNB Chain and Robinhood Chain. On Base and Ethereum a deployer is `Unrated` or `Rugger`.
`Rugger` means more than 75% of all launches rugged.

```rust
use cabalspy::{Chain, DeployerActivityOpts, DeployerActivityType, DeployerFeedOpts, DeployerEvent,
               DeployerLeaderboardOpts, DeployerPeriod, DeployerTier, DeployerTokensOpts, DeployerTokenStatus};

// Who created this token, and is the dev any good?
let dev = client.tokens().deployer(Chain::Solana, "TOKEN_MINT").await?;
println!("{:?} {:?} bond rate {:?}%", dev.data.deployer.wallet, dev.data.deployer.tier, dev.data.deployer.bond_rate_pct);

// The full record: launches, bonding, ATHs, dev trading, creator fees, funding, KOL buys.
let profile = client.deployers().profile(Chain::Solana, "DEPLOYER_WALLET").await?;
println!("{:?} {:?}", profile.data.quality.tier, profile.data.creator_fees.and_then(|f| f.total_claimed_usd));

// Their migrated tokens, and whether they sold into the first buyers.
let tokens = client.deployers().tokens(Chain::Solana, "DEPLOYER_WALLET", DeployerTokensOpts {
    status: Some(DeployerTokenStatus::Migrated),
    ..Default::default()
}).await?;
let sells = client.deployers().activity(Chain::Solana, "DEPLOYER_WALLET", DeployerActivityOpts {
    types: vec![DeployerActivityType::DevSell, DeployerActivityType::DevTransferOut],
    ..Default::default()
}).await?;

// Best devs this week, and the latest migrations by good devs.
let board = client.deployers().leaderboard(Chain::Solana, DeployerLeaderboardOpts {
    period: Some(DeployerPeriod::D7),
    tiers: vec![DeployerTier::Elite, DeployerTier::Good],
    ..Default::default()
}).await?;
let feed = client.deployers().feed(Chain::Solana, DeployerFeedOpts {
    event: Some(DeployerEvent::Migration),
    min_tier: Some(DeployerTier::Good),
    ..Default::default()
}).await?;
```

`tokens`, `activity`, `leaderboard` and `feed` are paginated through `pagination.next_cursor`. The
feed also filters by `launchpad`, `min_kols`, `min_ath_usd`, `from` and `to`.

```rust
use cabalspy::{AlmostBondedOpts, AlmostBondedSort, BestTokensOpts, DeployerHistoryOpts, DeployerStatsPeriod};

// How the rating developed, with every tier change. Set `date` for the record of one past day.
let history = client.deployers().history(Chain::Solana, "DEPLOYER_WALLET", DeployerHistoryOpts {
    days: Some(90),
    ..Default::default()
}).await?;
println!("{:?} tier changes", history.data.tier_changes.len());

// Other dev wallets connected by their first funding. A strong hint, not proof.
let linked = client.deployers().linked(Chain::Solana, "DEPLOYER_WALLET", None).await?;
println!("{:?} linked wallets", linked.data.linked_count);

// The best bonded tokens of good devs, and the numbers for a whole chain.
let best = client.deployers().best_tokens(Chain::Solana, BestTokensOpts::default()).await?;
let stats = client.deployers().stats(Chain::Solana, Some(DeployerStatsPeriod::D7)).await?;
println!("{} tokens, chain bond rate {:?}%", best.data.tokens.len(), stats.data.bond_rate_pct);

// Tokens about to complete their curve: Solana, BNB Chain and Robinhood Chain.
let close = client.tokens().almost_bonded(Chain::Solana, AlmostBondedOpts {
    min_progress: Some(90.0),
    sort: Some(AlmostBondedSort::Eta),
    ..Default::default()
}).await?;
```

For launches, migrations and dev trades as they happen, build the frame with `DeployerSubscription`, send it on
`client.websocket_url()` and read events with `DeployerStreamMessage::parse`:

```rust
use cabalspy::{DeployerSubscription, DeployerStreamMessage};

let subscribe = DeployerSubscription {
    chain: Some(Chain::Solana),            // None for deployer.*, every chain
    events: vec![DeployerEvent::Migration],
    min_tier: Some(DeployerTier::Good),
    ..Default::default()
}.subscribe_message()?;
// ws.send(subscribe.to_string()) ... then for every text frame:
if let Some(msg) = DeployerStreamMessage::parse(&frame) {
    println!("{:?} {:?} by {:?}", msg.event, msg.data.token.token_symbol, msg.data.deployer.tier);
}
```

Dev trades are only sent when you list `DeployerEvent::DevBuy` or `DevSell`; `min_value_usd` leaves
out small ones. Each delivered stream event costs 1 credit, so filter with `events`, `min_tier`,
`deployers` or `mints` (watch lists of up to 500 entries each).

## Snipers

A sniper is a wallet whose first buy of a token lands within 3 seconds of the token's first trade (on
Ethereum: in the launch block) and is worth at least $1. Every later trade of the wallet in that token
is tracked too. Covers `Solana`, `Bnb`, `Base`, `Eth` and `Rh`. Tracking started on 2026-12-29, so longer
periods only hold data since then.

```rust
use cabalspy::{Chain, FirstBuyersOpts, SniperActivityOpts, SniperActivityType, SniperChartInterval,
               SniperLeaderboardOpts, SniperPeriod, SnipesOpts, SniperStatus, TokenSnipersOpts};

// The best snipers this week, without KOL wallets.
let board = client.snipers().leaderboard(Chain::Solana, SniperLeaderboardOpts {
    period: Some(SniperPeriod::D7),
    min_snipes: Some(20),
    exclude_kol: Some(true),
    ..Default::default()
}).await?;

// How does one of them work, and what is it still holding?
let profile = client.snipers().profile(Chain::Solana, "SNIPER_WALLET", None).await?;
println!("{:?}s after launch", profile.data.speed.median_entry_seconds);
let open = client.snipers().snipes(Chain::Solana, "SNIPER_WALLET", SnipesOpts {
    status: Some(SniperStatus::Holding),
    ..Default::default()
}).await?;
let days = client.snipers().calendar(Chain::Solana, "SNIPER_WALLET", None, None).await?;
let linked = client.snipers().linked(Chain::Solana, "SNIPER_WALLET", None, None).await?;

// Who sniped this token, and how much do they still hold?
let token = client.tokens().snipers(Chain::Solana, "TOKEN_MINT", TokenSnipersOpts::default()).await?;
println!("{:?} snipers hold {:?}%", token.data.summary.snipers_total, token.data.summary.held_supply_pct);
let buyers = client.tokens().first_buyers(Chain::Solana, "TOKEN_MINT", FirstBuyersOpts::default()).await?;
let chart = client.tokens().sniper_chart(Chain::Solana, "TOKEN_MINT", Some(SniperChartInterval::M1)).await?;

// Exits above $100, many tokens or wallets at once, and the wallets that follow one dev.
let exits = client.snipers().activity(Chain::Solana, SniperActivityOpts {
    event_type: Some(SniperActivityType::SniperExit),
    min_value_usd: Some(100.0),
    ..Default::default()
}).await?;
let summaries = client.tokens().snipers_batch(Chain::Solana, &["MINT_1", "MINT_2"]).await?;
let kinds = client.wallets().classify(Chain::Solana, &["WALLET_1", "WALLET_2"]).await?;
let fans = client.deployers().snipers(Chain::Solana, "DEPLOYER_WALLET", None, None).await?;
```

There is also `snipers().stats` for a whole chain. `confirmed_sniper` means at least 10 snipes at 10
different devs within 30 days. PnL is proceeds minus invested of the tracked trades; `None` means not known.

For events as they happen, build the frame with `SniperSubscription` and read events with
`SniperStreamMessage::parse`. The events are `Snipe`, `SniperBuy`, `SniperSell` and `SniperExit`:

```rust
use cabalspy::{SniperEvent, SniperSubscription};

let subscribe = SniperSubscription {
    chain: Some(Chain::Solana),            // None for sniper.*, every chain
    events: vec![SniperEvent::SniperExit],
    confirmed_only: Some(true),
    min_value_usd: Some(100.0),
    ..Default::default()
}.subscribe_message()?;
```

More filters: `wallets`, `mints`, `deployers` (up to 500 each), `max_entry_seconds` and `min_win_rate`. Each
delivered event costs 1 credit, and without filters Solana sends about 6 to 10 events per second.

## Webhooks

Get a signed HTTPS call when a dev launches a token, a token bonds, gets close to its bond or rugs,
without an open connection. A delivered event costs 1 credit, managing webhooks is free. Needs your
own API key; the demo key cannot use webhooks.

```rust
use cabalspy::{Chain, DeployerTier, WebhookCreate, WebhookEvent, WebhookStatus, WebhookUpdate};

let hook = client.webhooks().create(WebhookCreate {
    url: "https://yourapp.com/hooks/cabalspy".into(),
    events: vec![WebhookEvent::Migration, WebhookEvent::Rug],
    chains: vec![Chain::Solana],
    min_tier: Some(DeployerTier::Good.into()),
    ..Default::default()
}).await?;
let secret = hook.data.secret;   // shown only once, store it

client.webhooks().test(&hook.data.id).await?;
client.webhooks().update(&hook.data.id, WebhookUpdate {
    status: Some(WebhookStatus::Paused),
    ..Default::default()
}).await?;
```

To follow the trades of one sniper wallet, create a webhook of type `Sniper`. The type cannot be changed
later. Read its calls with `SniperWebhookEvent::parse`.

```rust
use cabalspy::WebhookType;

client.webhooks().create(WebhookCreate {
    url: "https://yourapp.com/hooks/cabalspy".into(),
    webhook_type: WebhookType::Sniper,
    address: Some("SNIPER_WALLET".into()),
    events: vec![WebhookEvent::Snipe, WebhookEvent::SniperExit],   // empty for all four
    ..Default::default()
}).await?;
```

There are also `list`, `get` (with the last 50 deliveries), `delete` and `rotate_secret`. `create`,
`delete` and `test` are not repeated after a timeout or a server error, because the first request may
have worked.

Check every call before you trust it. Pass the raw body, exactly as received:

```rust
use cabalspy::{verify_webhook_signature, DeployerWebhookEvent, WEBHOOK_TOLERANCE};

// timestamp: X-CabalSpy-Timestamp header, signature: X-CabalSpy-Signature header
verify_webhook_signature(body, timestamp, signature, &secret, WEBHOOK_TOLERANCE)?;
let event = DeployerWebhookEvent::parse(body)?;
println!("{:?} {:?}", event.event, event.data.token.mint);   // event.id stays the same on a retry
```

## Polling a token's trades

`transactions_with` takes a `since` time and returns only the trades from then on. A poll that
finds no new trade costs 0 credits. The bound is inclusive, so deduplicate by `tx_signature`.
`transactions_with` and `holders_with` also take `cursor` for paging.

```rust
use cabalspy::{Chain, TokenOpts};

let page = client.tokens()
    .transactions_with(Chain::Solana, mint, TokenOpts {
        since: Some(last_created_at.clone()),
        ..Default::default()
    })
    .await?;
```

Market cap and price are filled on every chain; `market_cap_source` says whether the value is
live or taken from the last tracked trade.

## Swaps, transfers and fees

```rust
use cabalspy::{Chain, MoveCategory, MovementOpts};

let page = client.wallets()
    .movements(Chain::Solana, "WALLET", MovementOpts {
        categories: vec![MoveCategory::Swap, MoveCategory::Transfer],
        ..Default::default()
    })
    .await?;
```

Trades carry `paid_with`, `network_fee`, `tip`, `platform_fee` and `value_without_fees`; they are `None` for older trades.

## Errors

```rust
match client.wallets().tracker(Chain::Solana, addr, None).await {
    Ok(env) => println!("{:?}", env.data.period_stats.realized_pnl),
    Err(cabalspy::Error::NotFound { .. }) => println!("not tracked"),
    Err(cabalspy::Error::InsufficientCredits { .. }) => println!("top up"),
    Err(cabalspy::Error::RateLimited { retry_after, .. }) => println!("{retry_after:?}"),
    Err(cabalspy::Error::DemoLimit { resets_in_seconds, .. }) => println!("demo resets in {resets_in_seconds:?}s"),
    Err(err) => return Err(err),
}
```

Every API error carries `.code()`, `.request_id()`, `.parameter()`, `.allowed()` and `.rate_limit()`.
`429` (except `DemoLimit`), `5xx` and network failures are retried with exponential backoff and jitter; a server-sent
`Retry-After` wins over the SDK's own timing. Rate limits are per second.

## Timestamps

Timestamps inside `data` arrive as `"YYYY-MM-DD HH:MM:SS"` with no offset and are UTC.
Only `meta.timestamp` carries a `Z`. Treating them as local time shifts every value.

```rust
use cabalspy::parse_api_timestamp;
assert_eq!(parse_api_timestamp("2026-07-25 21:33:14"), Some(1785015194)); // Unix seconds, UTC
```

Dependency free on purpose. Feed the result into `chrono` or `time` if you need a full date type.

## A note on `realized_pnl`

It is `total_sell - total_buy`. A wallet that bought and has not sold reports its whole investment
as a loss, with `-100` percent. Check `still_holding` before showing that number to a user.

## Unknown fields are kept

Every response struct has an `extra: HashMap<String, serde_json::Value>` catch-all and every field
is optional, so a server-side addition never breaks deserialization and nothing is silently dropped.

For endpoints not yet modelled, or when you want the raw JSON:

```rust
let env = client.get::<serde_json::Value>("/wallets/leaderboard",
    vec![("blockchain".into(), "bnb".into()), ("period".into(), "30d".into())]).await?;
println!("{} {:?}", env.status, env.rate_limit.remaining);
```

## Status

Every documented endpoint of the CabalSpy v1 REST API and the webhooks are wrapped.

Not in the crate: the CabalSpy ID endpoints and the websocket streams. For the streams, connect to
`client.websocket_url()` with `tokio-tungstenite` and send
`{"op":"subscribe","stream":"tx","blockchain":"solana","type":"kol"}`. For the deployer stream,
`DeployerSubscription` and `DeployerStreamMessage` build and parse the messages for you, for the sniper
stream `SniperSubscription` and `SniperStreamMessage`, and for the activity stream (swaps, transfers, liquidity)
`ActivitySubscription` and `ActivityStreamMessage`.

## FAQ

### What is a KOL wallet?

KOL stands for Key Opinion Leader: a trader or crypto personality whose token calls move markets.
CabalSpy tracks their onchain wallets with a public identity attached — name, avatar, Twitter and
Telegram handle — so you can verify whether they actually bought what they promoted.

### How is smart money different from a KOL?

A KOL is identified by influence, a smart money wallet by track record. KOL trades carry social
signal, smart money trades carry statistical signal. Both are wallet types on the same endpoints, so
you can query either or merge them.

### What does bundle detection do?

On Solana, KOL wallets often buy through Jito bundles together with side wallets they control, which
hides the true size of a position. The bundle endpoint groups those wallets, says how sure the
detection is (`low`, `medium`, `high` or `verified`) and exposes the evidence: fee match, block index, adjacency to the KOL transaction.

### What is a token deployer tier?

A grade for the wallet that created a token, from how many of its launchpad tokens migrated (bonded)
overall and over the last 10, and from how many rugged. Every bond proven on chain counts, however
fast it was. `Elite` needs 5 or more migrations with both rates at 40% or more and a record without a
single rug; `Rugger` rugged more than 75% of all launches. Full rules at
[docs.cabalspy.xyz/deployer-profile](https://docs.cabalspy.xyz/deployer-profile#deployer-tiers).

### Which async runtime does this need?

Tokio. `reqwest` and the retry backoff both build on it. TLS is `rustls`, so there is no OpenSSL
dependency and cross compilation stays simple.

## Docs and support

[docs.cabalspy.xyz](https://docs.cabalspy.xyz) · free API key at [apidashboard.cabalspy.xyz](https://apidashboard.cabalspy.xyz/)

## Related

- [SDK overview](https://www.cabalspy.xyz/sdks/) on cabalspy.xyz · [KOL API](https://www.cabalspy.xyz/kol-api/) · [Smart Money API](https://www.cabalspy.xyz/smart-money-api/) · [use cases](https://www.cabalspy.xyz/use-cases/)
- [Deployer API](https://docs.cabalspy.xyz/deployer-profile) · [CabalSpy ID](https://docs.cabalspy.xyz/cabalspy-id)
- SDKs: [TypeScript](https://www.npmjs.com/package/cabalspy) · [Python](https://pypi.org/project/cabalspy/) · [Rust](https://crates.io/crates/cabalspy)
- x402 clients (pay per request, no API key): [TypeScript](https://www.npmjs.com/package/cabalspy-x402) · [Python](https://pypi.org/project/cabalspy-x402/)
- [MCP server](https://www.cabalspy.xyz/mcp/) — for Claude, Cursor and VS Code
- [CabalSpy Terminal](https://app.cabalspy.xyz/) — trade with the same wallet data

## License

MIT
