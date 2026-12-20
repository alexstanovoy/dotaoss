# dotaoss_bot_sdk

Implement `Bot` for an ascending list of seats on one side. Each turn contains those seats' filtered sessions at one tick and the controller's seeded random stream.

See the [single-seat example](src/lib.rs) or run `cargo doc -p dotaoss_bot_sdk --open`.

Use `memory::Memory` to retain a seat's observations across consecutive turns.
`dotaoss_bot` provides the built-in default bot (`StockBot`) and standalone CLI built on this SDK.
`dotaoss_gym::play_match` runs local matches. The optional `play` feature drives a team on joined transports.
