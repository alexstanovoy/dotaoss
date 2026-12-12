# bota_bot

Implement `Bot` for an ascending list of seats on one side. Each turn contains those seats' filtered sessions at one tick and the controller's seeded random stream.

```rust
use bota_bot::{Bot, BotError, Commands, Turn};
use bota_client_core::IssuedOrder;
use bota_proto::{Order, SlotId, Target};

struct Advance([SlotId; 1]);

impl Bot for Advance {
    fn seats(&self) -> &[SlotId] {
        &self.0
    }

    fn think(&mut self, turn: Turn<'_>, out: &mut Commands) -> Result<(), BotError> {
        let session = turn.validate(self.seats(), out)?;
        let target = bota_core::fountain_pos(session.map(), session.enemy());
        let order = Order::Attack { target: Target::Pos(target) };
        out.push(self.0[0], IssuedOrder::hero(order)).map_err(BotError::new)
    }
}
```

Use `memory::Memory` to retain a seat's observations across consecutive turns.
`stock::StockBot` runs the same defaults that Workshop scripts can delegate to.
`bota_gym::play_match` runs local matches. The optional `play` feature drives a team on joined transports.
