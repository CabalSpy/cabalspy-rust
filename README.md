# CabalSpy Rust SDK — KOL and smart money wallet tracking API

Official Rust client for the **CabalSpy API**: a realtime multichain data layer for 6,000+ labeled wallets, covering **Solana, Base, BNB Chain, Ethereum, Robinhood Chain and Elysium**.

Track what Key Opinion Leaders, smart money wallets and whales are actually buying — with PnL, holder data, cluster signals, bundle detection and our curated calls — and check the token deployer behind any launch: tier, bond rate, dev sells and creator fees.

**What you can build with it:** copy-trading bots, dev checkers and new-launch snipers, KOL leaderboards, memecoin alert systems, wallet analytics dashboards, bundle and sniper detection, portfolio and PnL trackers.

```toml
[dependencies]
cabalspy = { git = "https://github.com/CabalSpy/cabalspy-rust" }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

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

The deepest coverage of the six. Solana is the only chain with `WalletType::Whale`, live market cap,
pump.fun bonding curve progress, and the bundle endpoint that detects KOL wallets buying through Jito
bundles alongside side wallets they control.

```rust
let bundles = client.bundle().get("MINT_ADDRESS").await?;
for entry in &bundles.data.bundles {
    println!("{:?} confidence {:?}", entry.kol_wallet, entry.confidence);
}
```

### KOL tracking API for Base

Base carries both `Kol` and `Smart` wallets. Addresses are EVM format, values are denominated in ETH.

```rust
let feed = client.transactions()
    .latest(Chain::Base, WalletType::Smart, FeedOpts { limit: Some(50), ..Default::default() })
    .await?;
```

### KOL tracking API for BNB Chain

`Kol` and `Smart` wallets, denominated in BNB.

```rust
let board = client.wallets()
    .leaderboard(Chain::Bnb, LeaderboardOpts { period: Some(Period::D7), ..Default::default() })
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

> **Market cap availability differs between REST and websocket.**
>
> On REST, `market_cap`, `price`, `unrealized_pnl_*` and `remaining_*` are populated for Solana
> only; elsewhere they are `None`. Realized PnL, invested amounts, holdings and counters work on
> every chain. See `Chain::has_rest_marketcap()`.
>
> The gateway populates them on every chain, and unlike REST it does not zero the unrealized
> values once a position is fully sold.

## Calls

The curated CabalSpy calls, the same ones posted in Discord, with the wallets behind each call and
how it performed over the 24 hours after it. Chains `Solana`, `Bnb`, `Eth` and `Rh` (Base has none);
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
`Moderate`, `Rising`, `Cold`, `New`, `Unrated`) from how often their launchpad tokens migrate.
Covers `Solana`, `Bnb`, `Base`, `Eth` and `Rh`; Elysium is rejected before a request goes out.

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

`tokens`, `activity` and `feed` are paginated through `pagination.next_cursor`.

For launches and migrations as they happen, build the frame with `DeployerSubscription`, send it on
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

Each delivered stream event costs 1 credit, so filter with `events`, `min_tier` or `deployers`
(a watch list of up to 500 wallets).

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
`Retry-After` wins over the SDK's own timing.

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

REST is complete. The websocket gateway is not wrapped yet; until it is, connect to
`client.websocket_url()` with `tokio-tungstenite` and send
`{"op":"subscribe","stream":"tx","blockchain":"solana","type":"kol"}`. For the deployer stream,
`DeployerSubscription` and `DeployerStreamMessage` build and parse the messages for you.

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
hides the true size of a position. The bundle endpoint groups those wallets, reports a confidence
score and exposes the evidence: fee match, block index, adjacency to the KOL transaction.

### What is a token deployer tier?

A grade for the wallet that created a token, from how many of its launchpad tokens migrated (bonded)
overall and over the last 10. `Elite` needs 5 or more migrations with both rates at 40% or more;
`Cold` launched 3 or more times without meeting any bar. Tokens bonded the moment they launch do not
count, so they cannot inflate the rate. Full rules at
[docs.cabalspy.xyz/deployer-profile](https://docs.cabalspy.xyz/deployer-profile#deployer-tiers).

### Which async runtime does this need?

Tokio. `reqwest` and the retry backoff both build on it. TLS is `rustls`, so there is no OpenSSL
dependency and cross compilation stays simple.

## Docs and support

[docs.cabalspy.xyz](https://docs.cabalspy.xyz) · free API key at [apidashboard.cabalspy.xyz](https://apidashboard.cabalspy.xyz/)

## Related

- [SDK overview](https://www.cabalspy.xyz/sdks/) on cabalspy.xyz · [KOL API](https://www.cabalspy.xyz/kol-api/) · [Smart Money API](https://www.cabalspy.xyz/smart-money-api/) · [use cases](https://www.cabalspy.xyz/use-cases/)
- SDKs: [TypeScript](https://www.npmjs.com/package/cabalspy) · [Python](https://pypi.org/project/cabalspy/) · [Rust](https://crates.io/crates/cabalspy)
- x402 clients (pay per request, no API key): [TypeScript](https://www.npmjs.com/package/cabalspy-x402) · [Python](https://pypi.org/project/cabalspy-x402/)
- [MCP server](https://www.cabalspy.xyz/mcp/) — for Claude, Cursor and VS Code
- [CabalSpy Terminal](https://app.cabalspy.xyz/) — trade with the same wallet data

## License

MIT
