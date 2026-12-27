//! The shortest bot: it attack-moves at the enemy fountain every tick.
//!
//! ```text
//! cargo run --release -p dotaoss_server -- --map dota --rules solo_mid --mode lockstep --dummy-seat
//! cargo run --release -p dotaoss_bot_sdk --features play --example attack_move [ADDRESS]
//! ```

use dotaoss_bot_sdk::{PlayError, play_link};
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_core::fountain_pos;
use dotaoss_proto::{AttackTarget, HeroId, Order};

fn main() -> Result<(), PlayError> {
    let address = std::env::args().nth(1).unwrap_or("127.0.0.1:4455".into());
    let outcome = play_link(&address, "attack-move", HeroId::SHADOW_FIEND, |session| {
        let enemy = fountain_pos(session.map(), session.enemy());
        Some(IssuedOrder::hero(Order::Attack {
            target: AttackTarget::Pos(enemy),
        }))
    })?;
    println!("{outcome:?}");
    Ok(())
}
