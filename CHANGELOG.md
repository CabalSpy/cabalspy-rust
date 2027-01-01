# Changelog

## 0.9.0 — 2027-01-01

Swaps, transfers, liquidity moves and trading fees. Nothing is renamed or removed.

New

- `Wallets::movements`, `Tokens::movements` and `Transactions::movements`: swaps, transfers, liquidity and other moves of KOL and smart money wallets
- `ActivitySubscription` and `ActivityStreamMessage` for the stream `activity`
- `FeedTransaction` has `category`, `subcategory`, `paid_with`, `paid_amount`, `network_fee`, `tip`, `platform_fee` and `value_without_fees`. They are `None` for older trades

## 0.8.1 — 2027-01-01

New README and crate description with every data product and current numbers. No code changes.

## 0.8.0 — 2027-01-01

The Sniper API: wallets whose first buy of a token lands within 3 seconds of its first trade, on Solana,
BNB Chain, Base, Ethereum and Robinhood Chain. Tracking started on 2026-12-29.

New:

- `client.snipers()`: `leaderboard`, `profile`, `snipes`, `activity`, `calendar`, `linked` and `stats`
- `Tokens::snipers`, `first_buyers`, `sniper_chart` and `snipers_batch`
- `Deployers::snipers`: wallets that snipe a dev again and again
- `Wallets::classify`: is a wallet a sniper, KOL, smart money wallet or deployer, up to 100 per request
- Sniper stream: `SniperSubscription` builds the frames, `SniperStreamMessage::parse` reads the events
- Webhooks of type `WebhookType::Sniper` follow one wallet: set `webhook_type` and `address` in `WebhookCreate`,
  and read the calls with `SniperWebhookEvent::parse`
- `Chain::has_snipers` and `SNIPER_CHAINS`

Changed:

- `WebhookEvent` has four more variants, and `WebhookCreate`, `WebhookUpdate` and `Webhook` have new fields.
  Code that matches every variant or sets every field needs an update

## 0.7.0 — 2026-12-29

Everything the deployer API offers today, webhooks, and corrected texts.

New:

- `client.deployers()`: `history` (rating day by day, or the record of one past day), `linked` (dev
  wallets connected by funding), `best_tokens` and `stats`
- `Tokens::almost_bonded`: tokens close to completing their curve, on Solana, BNB Chain and Robinhood Chain
- `client.webhooks()`: `create`, `list`, `get`, `update`, `delete`, `test` and `rotate_secret`, plus
  `verify_webhook_signature` and `DeployerWebhookEvent::parse` for the receiving side
- `DeployerTier::Rugger`, `DeployerTokenStatus::Unknown` and `NoCurve`, `DeployerEvent::DevBuy` and `DevSell`
- Feed filters `launchpad`, `min_kols`, `min_ath_usd`, `from` and `to`; `cursor` on the deployer leaderboard
- `Wallets::history_with` (wallet type) and `Signals::history_with` (gated filters)
- Deployer stream: `mints` and `min_value_usd` on `DeployerSubscription`; dev trades with `trade` and `holding`
- `rug_count` and `rug_rate_pct` on deployer cards and bonding stats
- `Chain::has_rest_unrealized_pnl`, `has_calls` and `has_almost_bonded`

Fixed:

- `BundleEntry::confidence` is now text (`low`, `medium`, `high`, `verified`). It was a number, so a
  text answer could not be read
- `Chain::has_rest_marketcap` is true on every chain: REST fills market cap and price everywhere, only
  unrealized PnL and remaining value are limited to Solana
- Calls on Elysium and `Rugger` as a minimum tier are rejected before a request goes out
- Comments and README: rate limits are per second, tiers and rugs as they are counted today, Elysium section

Upgrading: the enums above have new variants and the option structs have new fields. A `match` without a
`_` arm, or a struct literal without `..Default::default()`, needs a small change.

## 0.6.0 — 2026-12-15

Token deployers: the wallets that create tokens, on Solana, BNB Chain, Base, Ethereum and Robinhood Chain.

- `client.deployers()` with `profile`, `tokens`, `activity`, `leaderboard` and `feed`
  (`GET /v1/deployers/profile`, `/tokens`, `/activity`, `/leaderboard`, `/feed`)
- `Tokens::deployer(chain, mint)` for `GET /v1/tokens/deployer`: who created a token
- Typed models for every response (`DeployerProfile`, `DeployerTokensResponse`,
  `DeployerActivityResponse`, `TokenDeployerResponse`, `DeployerLeaderboardResponse`,
  `DeployerFeedResponse` and their parts). Unknown tiers or event types read as `None`
  instead of failing, counts accept `3` and `3.0`
- Option structs `DeployerTokensOpts`, `DeployerActivityOpts`, `DeployerLeaderboardOpts`,
  `DeployerFeedOpts` and enums `DeployerTier`, `DeployerTokenStatus`, `DeployerActivityType`,
  `DeployerSort`, `DeployerPeriod`, `DeployerEvent`
- Deployer stream: `DeployerSubscription` builds the subscribe, unsubscribe and list frames for
  `deployer.<chain>` / `deployer.*`; `DeployerStreamMessage::parse` reads launch and migration events
- `Chain::has_deployers()` and `DEPLOYER_CHAINS`. Elysium, more than 500 watched wallets and
  `Unrated` as a minimum tier are rejected before a request goes out

## 0.5.0 — 2026-12-03

- `Chain::Elysium` (Hyperliquid L2, currency HYPE) with Kol and Smart wallets

## 0.4.1 — 2026-12-03

- `Chain::Eth` supports `WalletType::Smart` and smart money signals

## 0.4.0 — 2026-11-15

- `Tokens::transactions_with` with `since` (poll for new trades only; empty polls cost 0 credits) and `cursor`
- `Tokens::holders_with` with `cursor`

## 0.3.0 — 2026-10-26

- Curated calls: `calls().list` and `calls().stats`

## 0.2.0 — 2026-10-07

- Public demo access: `CabalSpy::demo()`, `CabalSpyBuilder::demo()`, `CabalSpy::is_demo()`
- `Error::DemoLimit` for `demo_limit_reached`, `Envelope::demo`

## 0.1.1 — 2026-10-02

- Correct repository URL and homepage
