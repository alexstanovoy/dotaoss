//! Same-tick glyph cooldown and order queue capacity checks through `LocalMatch`.

use bota_proto::{Order, OutgoingOrder, RejectReason, ServerMsg, Target, Team, Vec2};
use bota_server::{game::OrderDelay, local::LocalMatch};

fn game() -> LocalMatch {
    let cfg = crate::common::solo_mid_config(&[Team::Radiant]);
    LocalMatch::new(&cfg, &[OrderDelay::NONE])
        .expect("a real match")
        .0
}

fn step(game: &mut LocalMatch, orders: &[Order]) -> Vec<ServerMsg> {
    let tick = game.tick();
    let given: Vec<_> = orders
        .iter()
        .enumerate()
        .map(|(index, order)| OutgoingOrder {
            seq: tick * 32 + index as u32,
            unit: None,
            order: *order,
            seen: tick,
            queue: false,
        })
        .collect();
    game.step(&[&given]).expect("one server tick").remove(0)
}

fn queue_moves(game: &mut LocalMatch, count: usize) -> Vec<ServerMsg> {
    let tick = game.tick();
    let orders: Vec<_> = (0..count)
        .map(|index| OutgoingOrder {
            seq: tick * 128 + index as u32,
            unit: None,
            order: Order::Move {
                target: Target::Pos(Vec2::from_ints(8000, 8000)),
            },
            seen: tick,
            queue: true,
        })
        .collect();
    game.step(&[&orders]).expect("one server tick").remove(0)
}

#[test]
fn a_second_glyph_in_one_tick_is_refused_against_the_first_glyphs_cooldown() {
    // Dota 7.42: "Now has 2 charges with a 6 minute replenish time and a 7s cooldown between
    // uses": with both charges held, a second request in the same tick waits out the seven
    // seconds the first started.
    let mut game = game();
    let tick = game.tick();
    let glyph = &mut game.world_mut().glyphs[0];
    glyph.charges = 2;
    glyph.next_charge = None;
    glyph.usable_at = tick;
    let messages = step(&mut game, &[Order::Glyph, Order::Glyph]);
    let refused: Vec<_> = messages
        .iter()
        .filter_map(|message| match message {
            ServerMsg::OrderRejected { seq, reason } => Some((*seq, *reason)),
            _ => None,
        })
        .collect();
    assert_eq!(refused, vec![(tick * 32 + 1, RejectReason::OnCooldown)]);
    let glyph = game.world().glyphs[0];
    assert_eq!(
        glyph.usable_at,
        tick + 7 * 30,
        "a seven second cooldown between uses"
    );
    assert_eq!(
        glyph.charges, 1,
        "the first spent one charge, the second none"
    );
}

#[test]
fn same_tick_queued_orders_fill_the_remaining_space_then_report_queue_full() {
    // Valve explicitly added full-queue and invalid-at-execution errors:
    // https://liquipedia.net/dota2/2011-10-27_Patch
    let mut game = game();
    step(
        &mut game,
        &[Order::Attack {
            target: Target::None,
        }],
    );
    let mut remaining = bota_core::rules::MAX_QUEUED_ORDERS - 1;
    while remaining > 0 {
        let count = remaining.min(bota_core::rules::MAX_ORDERS_PER_TICK);
        let messages = queue_moves(&mut game, count);
        assert!(
            !messages
                .iter()
                .any(|m| matches!(m, ServerMsg::OrderRejected { .. }))
        );
        remaining -= count;
    }
    let tick = game.tick();
    let messages = queue_moves(&mut game, 2);
    let refused: Vec<_> = messages
        .iter()
        .filter_map(|message| match message {
            ServerMsg::OrderRejected { seq, reason } => Some((*seq, *reason)),
            _ => None,
        })
        .collect();
    assert_eq!(refused, vec![(tick * 128 + 1, RejectReason::QueueFull)]);
    let hero = game.hero_of(0).expect("hero");
    assert_eq!(
        game.world()
            .queue
            .get(hero)
            .expect("queued moves")
            .iter()
            .count(),
        bota_core::rules::MAX_QUEUED_ORDERS
    );
}
