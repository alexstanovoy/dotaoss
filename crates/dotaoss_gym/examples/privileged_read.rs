//! A policy that sees only its [`SeatView`], beside a critic that sees [`CriticView`].
//!
//! ```text
//! cargo run --release -p dotaoss_gym --example privileged_read
//! ```
//!
//! A critic may learn from [`CriticView`] (the enemy's health behind the fog, say) while the
//! policy it trains acts only on [`SeatView`]. Swap `Privileged` for `Player` and `game.critic()`
//! no longer compiles, while `policy(seat)` still does.

use dotaoss_bot_sdk::{BotOrder, SeatView, attack};
use dotaoss_core::{DOTA_ID, map_of, rules_for};
use dotaoss_gym::{CriticView, GameId, Match, MatchSpec, Privileged, Start};
use dotaoss_proto::{AttackTarget, HeroId, Pick, RulePreset, SlotId, Team, Vec2};

fn main() {
    let picks = vec![
        Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::SHADOW_FIEND,
        },
        Pick {
            slot: SlotId::of::<1>(),
            team: Team::Dire,
            hero: HeroId::PUDGE,
        },
    ];
    let two_minutes = rules_for(DOTA_ID, RulePreset::SoloMid)
        .pregame_ticks
        .count()
        + 2 * 60 * 30;
    let seed = GameId { slot: 0, game: 0 }
        .seed(7, u64::from_le_bytes(*b"privread"))
        .expect("a slot");
    let spec = MatchSpec::solo_mid(picks, seed, two_minutes);
    let mut game = Match::<Privileged>::start(&spec, Start::Fresh).expect("a game");

    let (mut decisions, mut hidden, mut hidden_health) = (0u64, 0u64, 0i64);
    loop {
        let mut cmds = game.commands();
        for seat in game.seats() {
            if let Some(order) = policy(seat) {
                cmds.push(seat.slot(), order).expect("stage order");
            }
        }
        // The critic signal: seat 0's enemy hero's health from CriticView::omniscient.
        let enemy_health = critic_enemy_hp(game.critic(), SlotId::of::<1>());
        let seen_by_policy = game
            .seat(SlotId::of::<0>())
            .expect("seat 0")
            .units()
            .enemies()
            .heroes()
            .into_iter()
            .next()
            .is_some();
        decisions += 1;
        if !seen_by_policy {
            hidden += 1;
            hidden_health += i64::from(enemy_health);
        }
        game.give(&cmds).expect("give orders");
        let progress = game.advance(3).expect("a step");
        if progress.done() {
            let report = game.report().expect("done match has report");
            println!(
                "game over at tick {}: {decisions} decisions, the enemy hero hidden from seat 0 \
                 in {hidden} of them; the critic knew its health all along (mean {} hp while \
                 hidden)",
                report.ticks,
                hidden_health / i64::try_from(hidden.max(1)).expect("a count")
            );
            return;
        }
    }
}

/// The actor policy: reads only `SeatView`. Walk to the middle every ten seconds.
fn policy(seat: SeatView<'_>) -> Option<BotOrder> {
    seat.hero()?;
    let [radiant, dire] = map_of(DOTA_ID).fountains;
    let middle = Vec2::from_ints(
        (radiant.x.to_int() + dire.x.to_int()) / 2,
        (radiant.y.to_int() + dire.y.to_int()) / 2,
    );
    (seat.tick().index() % 300 < 3).then_some(attack(AttackTarget::Pos(middle)))
}

/// The critic signal: reads `CriticView::omniscient` (cannot be passed to `policy`).
fn critic_enemy_hp(critic: CriticView<'_>, slot: SlotId) -> i32 {
    let omni = critic.omniscient();
    omni.player(slot)
        .and_then(|player| player.unit)
        .and_then(|unit| omni.unit(unit))
        .map_or(0, |hero| hero.hp)
}
