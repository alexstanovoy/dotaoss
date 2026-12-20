# dotaoss_bot_sdk

Implement `Bot` for an ascending list of seats on one side. Each turn contains those seats' filtered sessions at one tick and the controller's seeded random stream.

See the [single-seat example](src/lib.rs) or run `cargo doc -p dotaoss_bot_sdk --open`.

Use `memory::Memory` to retain a seat's observations across consecutive turns.
`stock::StockBot` runs the same defaults that Workshop scripts can delegate to.
`dotaoss_gym::play_match` runs local matches. The optional `play` feature drives a team on joined transports.
