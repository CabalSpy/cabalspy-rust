# Changelog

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
