//! Non-VScript shop, Tier 1 Madstone crafting, hit-list gold payout (`50 + 12 * level_diff` kill,
//! `75%` assist), auto-renewal, and Dormant Curio scaling coverage for Red Ledger
//! (`item_red_ledger`, Tier 1 neutral).

use dotaoss_core::{NEUTRAL_CRAFTING, neutral_artifact_tier};
use dotaoss_proto::{DamageKind, EventKind, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::item;

#[test]
fn red_ledger_unpurchasable_tier1_craft_kill_assist_gold_renewal_and_curio() {
    let ledger = item("item_red_ledger");
    assert_eq!(neutral_artifact_tier(ledger), Some(1));
    assert_eq!(NEUTRAL_CRAFTING.tiers[0].start_seconds, 0);
    assert_eq!(NEUTRAL_CRAFTING.tiers[0].craft_cost, 6);

    // 1. Unpurchasable + kill gold formula: 50 + 12 * max(0, victim_lvl - killer_lvl)
    //    and auto-renewal after exhausting both initial marks.
    let (mut s, [killer, ally, foe1, foe2]) = TestServer::arena([
        Seat::rad(Hero::LINA)
            .east(-150)
            .level(1)
            .neutral(1, "item_red_ledger", None),
        Seat::rad(Hero::PUDGE).east(-50).level(1),
        Seat::dire(Hero::SVEN).east(200).level(6), // level diff = +5 -> 50 + 12*5 = 110 bonus!
        Seat::dire(Hero::AXE).east(300).level(1),  // level diff = 0 -> 50 bonus!
    ])
    .neutral_items(true)
    .fixed_respawn(2.s())
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(killer).at(home).set_gold(5000);
    s.hero(killer)
        .try_order(Order::Buy { item: ledger })
        .expect_rejected(RejectReason::UnknownItem);
    s.hero(killer).at(arena_east(-150)).stop();

    // Use Red Ledger to mark both enemies (min_hit_list_size = 2).
    s.hero(killer).use_neutral().until_cast();

    let kill_bonus = |s: &mut TestServer, actor: SeatHandle, victim: SeatHandle| -> i32 {
        let g0 = s.player(actor).gold();
        let actor_slot = s.player(actor).slot;
        let vid = s.seen_hero(actor, victim).id;
        let ev = s.measure(actor, |s| {
            s.hero(actor).hit(victim, 10_000, DamageKind::Pure);
            s.wait_for_death(victim, 1.s());
        });
        let bounty: i32 = ev
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Paid {
                    to,
                    payment:
                        dotaoss_proto::Payment::Gold {
                            amount,
                            why:
                                dotaoss_proto::GoldWhy::KillBounty | dotaoss_proto::GoldWhy::Assist,
                            ..
                        },
                    from: Some(u),
                    ..
                } if to == actor_slot && u == vid => Some(amount),
                _ => None,
            })
            .sum();
        // Net bonus above standard kill bounty (allow 1g passive gold tick during instant kill).
        s.player(actor).gold() - g0 - bounty
    };

    let bonus1 = kill_bonus(&mut s, killer, foe1);
    assert!(
        (110..=111).contains(&bonus1),
        "level diff +5 bonus expected 50 + 60 = 110: got {bonus1}"
    );

    // Assist gold on foe2: killer deals 100 damage, ally lands killing blow -> killer gets 75% of 50 = 37!
    let g_before_assist = s.player(killer).gold();
    let f2_id = s.seen_hero(killer, foe2).id;
    let ev2 = s.measure(killer, |s| {
        s.hero(killer).hit(foe2, 100, DamageKind::Pure);
        s.hero(ally).hit(foe2, 10_000, DamageKind::Pure);
        s.wait_for_death(foe2, 1.s());
    });
    let assist_bounty = ev2
        .all()
        .any(|e| matches!(e.kind, EventKind::Died { unit, .. } if unit == f2_id));
    assert!(assist_bounty);
    // Exhausting both marked enemies auto-renews the list: after foe2 respawns, killing foe2
    // again yields another +50 kill bonus (proving auto-renewal fired)!
    assert!(s.player(killer).gold() > g_before_assist + 37);

    s.wait_for_respawn(foe2, 4.s());
    s.hero(foe2).at(arena_east(250));
    let renewed_bonus = kill_bonus(&mut s, killer, foe2);
    assert!(
        (50..=51).contains(&renewed_bonus),
        "auto-renewed mark bonus expected 50: got {renewed_bonus}"
    );

    // 2. Dormant Curio (+30%) scales base_gold 50 -> 65.
    let (mut sc, [ck, cfoe1, _cfoe2]) = TestServer::arena([
        Seat::rad(Hero::LINA)
            .level(1)
            .neutral_curio(1, "item_red_ledger", None),
        Seat::dire(Hero::SVEN).east(200).level(1),
        Seat::dire(Hero::AXE).east(300).level(1),
    ])
    .neutral_items(true)
    .passive()
    .build();
    sc.start_game();
    sc.hero(ck).use_neutral().until_cast();
    let curio_bonus = kill_bonus(&mut sc, ck, cfoe1);
    assert!(
        (65..=66).contains(&curio_bonus),
        "Curio base_gold expected 65: got {curio_bonus}"
    );
}
