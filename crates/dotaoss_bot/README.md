# dotaoss_bot

Built-in deterministic default bot (`StockBot`) and standalone CLI built on [`dotaoss_bot_sdk`](../dotaoss_bot_sdk).

`StockBot` implements `dotaoss_bot_sdk::Bot` and shares its default modes, courier, economy, and laning logic with `dotaoss_lua`'s Workshop fallback hooks.

## Building and running

```sh
# Build the standalone bot CLI
cargo build --release -p dotaoss_bot --features cli

# Start a Solo Mid server with an idle opponent
cargo run --release -p dotaoss_server -- --map dota --rules solo_mid --mode lockstep --dummy-seat

# Connect the standalone default bot
cargo run --release -p dotaoss_bot --features cli -- --address 127.0.0.1:4455 --hero npc_dota_hero_nevermore
```

Run `cargo run --release -p dotaoss_bot --features cli -- --help` for all CLI options, multi-seat (`--seats` / `DOTAOSS_SEATS`), replay recording (`--replay`), and summary output (`--summary`).
