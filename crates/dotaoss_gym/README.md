# dotaoss_gym

Run deterministic matches with Rust or Workshop bots. Each bot receives the filtered sessions of its own seats.

```sh
cargo run --release -p dotaoss_gym --example dotaoss_arena -- --radiant-scripts DIR --dire-scripts DIR --seed 42
cargo run --release -p dotaoss_gym --example random_duel
cargo run --release -p dotaoss_gym --example privileged_read
```

Use `play_match` for a complete bot match or `Seated::step_with` for one decision at a time.
`Seated<Privileged>` can fork a match and read its hash. Fork the external bots separately.
`SeatEpisode` adapts seated games to the worker pool. `Lockstep` steps a batch of episodes together.

The arena example accepts `--parallel-teams` for concurrent decisions and `--summary-json FILE` for match and performance data.
