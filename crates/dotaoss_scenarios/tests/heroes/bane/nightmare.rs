//! Section D: E — Nightmare (`bane_nightmare`) & Nightmare End (`bane_nightmare_end`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{bane_passive_vs_sven, bane_vs_sven, fx};
use dotaoss_testkit::SeatHandle;

#[test]
fn nightmare_rank_sweep_mana_cd_range_invuln_flags_and_duration() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 120 / 130 / 140 / 150, CD = 25 / 22 / 19 / 16s, cast_point = 0.4s,
    // cast_range = 550 / 600 / 650 / 700, duration = 3 / 4 / 5 / 6s, invuln = 1.0s.
    // Flags: stunned, rooted, disarmed, phased!
    for (rank, mana_cost, cd_s, range, dur_s) in [
        (1u8, 120, 25u64, 550, 3u64),
        (2, 130, 22, 600, 4),
        (3, 140, 19, 650, 5),
        (4, 150, 16, 700, 6),
    ] {
        let (mut s, [bane, sven]) = bane_passive_vs_sven(7, &[(Ab::NIGHTMARE, rank)], range);
        s.hero(bane).set_vitals(None, Some(300));
        s.advance(100.ms());

        s.hero(bane).cast_on(Ab::NIGHTMARE, sven).until_cast();
        s.observe(bane).pos.assert_eq(ARENA_WEST);
        s.observe(bane).mana.assert_in(Interval::data(
            "300 - mana_cost + 0.4s regen",
            (300 - mana_cost)..=(300 - mana_cost + 2),
        ));
        s.observe(bane)
            .ability(Ab::NIGHTMARE)
            .cooldown
            .assert_in(Interval::data(
                "Nightmare CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        s.advance(0.3.s());
        let obs = s.observe(sven);
        obs.has_effect(Ef::BANE_NIGHTMARE).assert_true();
        obs.has_effect(Ef::BANE_NIGHTMARE_INVULN).assert_true();
        obs.invulnerable.assert_true();
        obs.stunned.assert_true();
        obs.rooted.assert_true();
        obs.disarmed.assert_true();
        obs.phased.assert_true();

        s.advance(0.9.s());
        s.observe(sven)
            .has_effect(Ef::BANE_NIGHTMARE_INVULN)
            .assert_false();
        s.observe(sven).invulnerable.assert_false();
        s.observe(sven).has_effect(Ef::BANE_NIGHTMARE).assert_true();

        s.advance(Duration::from_millis(dur_s * 1000 - 1500));
        s.observe(sven).has_effect(Ef::BANE_NIGHTMARE).assert_true();
        s.advance(0.6.s());
        s.observe(sven)
            .has_effect(Ef::BANE_NIGHTMARE)
            .assert_false();
    }
}

#[test]
fn nightmare_vector_sleepwalk_l20r_cooldown_and_damage_wake() {
    // 1. Vector cast south -> victim sleepwalks south at 110 u/s (over 2.0s -> ~220u south).
    //    L20R TalentSlot::of::<5>() reduces CD by 3s (16 -> 13s).
    let (mut s, [bane, sven, ally]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .level(20)
            .skills(&[(Ab::NIGHTMARE, 4), (Ab::BRAIN_SAP, 4)]),
        Seat::dire(HeroId::SVEN).east(350).item(ItemId::HEART),
        Seat::rad(HeroId::PUDGE)
            .offset(300, 150)
            .item(ItemId::DAGON),
    ])
    .passive()
    .build();
    s.hero(bane).talent(TalentSlot::of::<5>());
    s.advance(100.ms());

    let start = arena_east(350);
    s.hero(bane)
        .cast_vector(Ab::NIGHTMARE, sven, offset(start, 0, -250))
        .until_cast();
    s.observe(bane)
        .ability(Ab::NIGHTMARE)
        .cooldown
        .assert_in(Interval::data("L20R Nightmare CD = 13s", 12.s()..=13.s()));
    s.advance(2.0.s());
    s.observe(sven).has_effect(Ef::BANE_NIGHTMARE).assert_true();
    s.observe(sven).pos.assert_outside(start, fx(150));

    // Ally Dagon spell damage wakes Sven without transferring Nightmare to ally!
    s.hero(ally).use_item_on(ItemId::DAGON, sven).until_cast();
    s.advance(100.ms());
    s.observe(sven)
        .has_effect(Ef::BANE_NIGHTMARE)
        .assert_false();
    s.observe(ally)
        .has_effect(Ef::BANE_NIGHTMARE)
        .assert_false();

    // 2. Self-cast Nightmare applies invulnerability & sleep cleanly, expiring after 6.0s.
    s.hero(bane).refresh_hero(true, true);
    s.hero(bane).cast_on(Ab::NIGHTMARE, bane).until_cast();
    s.advance(0.4.s());
    s.observe(bane).has_effect(Ef::BANE_NIGHTMARE).assert_true();
    s.observe(bane).invulnerable.assert_true();
    s.advance(0.9.s());
    s.observe(bane).invulnerable.assert_false();
    s.observe(bane).has_effect(Ef::BANE_NIGHTMARE).assert_true();
}

#[test]
fn nightmare_bane_attack_does_not_wake_and_ally_attack_transfers_duration() {
    // R2 Nightmare (4.0s) on 0%-SR Pudge:
    // 1. After 1.0s invuln, Bane attacks Pudge -> Pudge stays Nightmared, Bane does NOT sleep!
    // 2. Ally Sven attacks Pudge -> Nightmare transfers to Sven with fresh 4.0s duration!
    let (mut s, [bane, pudge, ally]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .level(7)
            .learn(Ab::NIGHTMARE, 2)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(220)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(120).held().no_auto_attack(),
    ])
    .build();
    // Vector-cast west toward Bane/Sven so Pudge stays in immediate melee/attack reach.
    s.hero(bane)
        .cast_vector(Ab::NIGHTMARE, pudge, ARENA_WEST)
        .until_cast();
    s.wait_effect_end(pudge, Ef::BANE_NIGHTMARE_INVULN);
    s.observe(pudge)
        .has_effect(Ef::BANE_NIGHTMARE)
        .assert_true();

    // Bane attacks Pudge -> Pudge stays Nightmared, Bane is not Nightmared.
    s.hero(bane).attack(pudge).until_hit_on(pudge);
    s.hero(bane).stop();
    s.observe(pudge)
        .has_effect(Ef::BANE_NIGHTMARE)
        .assert_true();
    s.observe(bane)
        .has_effect(Ef::BANE_NIGHTMARE)
        .assert_false();

    // Ally Sven attacks Pudge -> Nightmare transfers to Sven for full 4.0s (awake at 4.3s)!
    s.hero(ally)
        .attack(pudge)
        .until_effect(ally, Ef::BANE_NIGHTMARE);
    s.hero(ally).stop();
    s.observe(pudge)
        .has_effect(Ef::BANE_NIGHTMARE)
        .assert_false();
    s.observe(ally).has_effect(Ef::BANE_NIGHTMARE).assert_true();
    s.advance(3.2.s());
    s.observe(ally).has_effect(Ef::BANE_NIGHTMARE).assert_true();
    s.advance(1.1.s());
    s.observe(ally)
        .has_effect(Ef::BANE_NIGHTMARE)
        .assert_false();
}

#[test]
fn nightmare_transfer_from_status_resist_victim_keeps_resisted_duration() {
    // R2 Nightmare (4.0s base) on Enraged Ursa (50% SR -> 2.0s duration): In-test control: transfer
    // happens cleanly to ally Sven and holds at +1.4s. At +2.5s (> 2.0s resisted duration, < 4.0s
    // base): live Dota 7029 wakes Sven (`false`)!
    let (mut s, [bane, ursa, ally]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .level(7)
            .learn(Ab::NIGHTMARE, 2)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::URSA)
            .east(220)
            .level(6)
            .learn(Ab::URSA_ENRAGE, 1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(120).held().no_auto_attack(),
    ])
    .build();
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.hero(bane)
        .cast_vector(Ab::NIGHTMARE, ursa, ARENA_WEST)
        .until_cast();
    s.wait_effect_end(ursa, Ef::BANE_NIGHTMARE_INVULN);
    s.observe(ursa).has_effect(Ef::BANE_NIGHTMARE).assert_true();

    s.hero(ally)
        .attack(ursa)
        .until_effect(ally, Ef::BANE_NIGHTMARE);
    s.hero(ally).stop();
    s.observe(ursa)
        .has_effect(Ef::BANE_NIGHTMARE)
        .assert_false();
    s.observe(ally).has_effect(Ef::BANE_NIGHTMARE).assert_true();
    // Control at +1.4s: Sven is still sleeping.
    s.advance(1.4.s());
    s.observe(ally).has_effect(Ef::BANE_NIGHTMARE).assert_true();
    // At +2.5s: live Dota 7029 woke Sven at 2.0s!
    s.advance(1.1.s());
    s.observe(ally)
        .has_effect(Ef::BANE_NIGHTMARE)
        .assert_false();
}

#[test]
fn nightmare_lotus_reflection_dispel_death_persistence_and_tp_interrupt() {
    let (mut s, [bane, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::BANE).level(7).learn(Ab::NIGHTMARE, 4),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .item("item_lotus_orb")
            .item("item_tpscroll"),
        Seat::rad(HeroId::PUDGE)
            .offset(0, 150)
            .item("item_lotus_orb"),
    ])
    .passive()
    .build();
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(bane)
        .cast_vector(Ab::NIGHTMARE, foe, offset(arena_east(300), 0, 200))
        .until_cast();
    s.advance(1.5.s());
    s.observe(bane).has_effect(Ef::BANE_NIGHTMARE).assert_true();
    s.observe(foe).has_effect(Ef::BANE_NIGHTMARE).assert_true();
    s.observe(bane).pos.assert_outside(ARENA_WEST, fx(100));

    // Ally casts Lotus Orb on Bane (after invuln ended): basic dispel removes Nightmare!
    s.hero(ally)
        .use_item_on("item_lotus_orb", bane)
        .until_cast();
    s.advance(100.ms());
    s.observe(bane)
        .has_effect(Ef::BANE_NIGHTMARE)
        .assert_false();
    s.observe(bane)
        .has_effect(Ef::BANE_NIGHTMARE_INVULN)
        .assert_false();

    // Nightmare interrupts enemy TP Scroll AND survives Bane's own death!
    s.advance(5.0.s());
    s.hero(bane).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(foe).at(arena_east(300)).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item_on(
        "item_tpscroll",
        dotaoss_scenarios::helpers::fountain(Team::Dire),
    );
    s.advance(0.6.s());
    s.hero(bane).cast_on(Ab::NIGHTMARE, foe).until_cast();
    s.observe(foe).has_effect(Ef::BANE_NIGHTMARE).assert_true();

    s.hero(bane).suicide();
    s.wait_death(bane);
    s.advance(0.5.s());
    s.observe(foe).has_effect(Ef::BANE_NIGHTMARE).assert_true();
    s.advance(2.5.s());
    s.observe(foe).pos.assert_within(
        arena_east(300),
        Interval::data("TP interrupted by Nightmare", fx(0)..=fx(700)),
    );
}

#[test]
fn nightmare_self_cast_under_bkb_applies_nightmare_and_starts_cd() {
    let (mut s, [bane, _foe]) = bane_vs_sven(7, &[(Ab::NIGHTMARE, 4)], 350);
    s.hero(bane).item("item_black_king_bar");
    s.hero(bane).use_item("item_black_king_bar").until_cast();
    // In-test control: BKB Debuff Immunity is active in both engines.
    s.observe(bane).debuff_immune.assert_true();

    // Live Dota 7029 allows Bane to self-cast Nightmare under BKB (becomes invulnerable +
    // Nightmared, CD starts at 16s).
    s.hero(bane)
        .try_cast_on(Ab::NIGHTMARE, bane)
        .allow_rejected();
    s.advance(0.6.s());
    s.observe(bane).has_effect(Ef::BANE_NIGHTMARE).assert_true();
    s.observe(bane)
        .ability(Ab::NIGHTMARE)
        .cooldown
        .assert_in(Interval::data(
            "Nightmare R4 CD after self-cast under BKB: live 15.8s in 2 runs, +-1 0.1s CD read step",
            15.7.s()..=15.9.s(),
        ));
}

#[test]
fn nightmare_bane_own_spell_damage_does_not_wake_nightmared_enemy() {
    let (mut s, [bane, sven]) =
        bane_passive_vs_sven(7, &[(Ab::NIGHTMARE, 4), (Ab::BRAIN_SAP, 4)], 350);
    s.hero(sven).item(ItemId::HEART);
    s.advance(100.ms());

    // Control: Bane's own right-click attack after 1s invulnerability does NOT wake Nightmare.
    s.hero(bane).cast_on(Ab::NIGHTMARE, sven).until_cast();
    s.advance(1.2.s());
    s.observe(sven).has_effect(Ef::BANE_NIGHTMARE).assert_true();
    s.hero(bane).attack(sven).until_hit_on(sven);
    s.hero(bane).hold();
    s.observe(sven).has_effect(Ef::BANE_NIGHTMARE).assert_true();

    // Test: Bane casts Brain Sap on his own Nightmared enemy -> Nightmare stays active (Bane's
    // own damage does not wake his own Nightmare in Dota 7.42a)!
    let m = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, sven).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m, sven)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(300);
    s.observe(sven).has_effect(Ef::BANE_NIGHTMARE).assert_true();
}

#[test]
fn nightmare_transfer_grants_initial_invulnerability() {
    let (mut s, [bane, sven, attacker]) = TestServer::arena([
        Seat::rad(HeroId::BANE).level(7).learn(Ab::NIGHTMARE, 4),
        Seat::dire(HeroId::SVEN).east(350),
        Seat::rad(HeroId::AXE).east(220),
    ])
    .passive()
    .build();

    // Bane casts vector-targeted Nightmare on Sven aimed south (+Y).
    let start_sven = arena_east(350);
    s.hero(bane)
        .cast_vector(Ab::NIGHTMARE, sven, offset(start_sven, 0, 400))
        .until_cast();
    s.advance(1.2.s());
    s.observe(sven).has_effect(Ef::BANE_NIGHTMARE).assert_true();

    // Radiant Axe attacks Nightmared Dire Sven -> Nightmare transfers to Axe and grants initial
    // 1.0s Nightmare invulnerability in live Dota 7029 (dotaoss leaves invulnerable = false)!
    s.hero(attacker)
        .attack(sven)
        .until_effect(attacker, Ef::BANE_NIGHTMARE);
    s.observe(sven)
        .has_effect(Ef::BANE_NIGHTMARE)
        .assert_false();

    s.advance(200.ms());
    s.observe(attacker).invulnerable.assert_true();
    s.advance(1.2.s());
    s.observe(attacker)
        .has_effect(Ef::BANE_NIGHTMARE)
        .assert_true();
    s.observe(attacker).invulnerable.assert_false();
}

#[test]
fn nightmare_barrier_absorbed_spell_damage_does_not_wake() {
    let (mut s, [bane, sven, aba]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .level(7)
            .learn(Ab::NIGHTMARE, 4)
            .item(ItemId::DAGON),
        Seat::dire(HeroId::SVEN).east(350),
        Seat::dire(HeroId::ABADDON)
            .east(450)
            .level(7)
            .learn(Ab::APHOTIC_SHIELD, 4),
    ])
    .passive()
    .build();

    s.hero(aba)
        .cast_on(Ab::APHOTIC_SHIELD, sven)
        .until_effect(sven, Ef::APHOTIC_SHIELD);
    s.hero(bane).cast_on(Ab::NIGHTMARE, sven).until_cast();
    s.advance(1.2.s());
    s.observe(sven).has_effect(Ef::BANE_NIGHTMARE).assert_true();
    s.observe(sven).invulnerable.assert_false();

    // 100 Magical damage from an enemy (fully absorbed by 200 Aphotic Shield barrier).
    s.hero(bane)
        .hit(sven, 100, dotaoss_proto::DamageKind::Magical);
    s.advance(200.ms());
    s.observe(sven).has_effect(Ef::APHOTIC_SHIELD).assert_true();
    s.observe(sven).has_effect(Ef::BANE_NIGHTMARE).assert_true();
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

/// Live: a Dagon that the barrier of Pipe took whole woke Axe on the tick it struck.
#[test]
#[ignore = "pv3 RED: damage a barrier absorbs whole does not wake a Nightmared unit"]
fn nightmare_ends_on_damage_that_a_barrier_absorbs() {
    let (mut s, [bane, ally, foe]) = arena([
        Seat::rad(HeroId::BANE).level(20).learn(Ab::NIGHTMARE, 4),
        Seat::rad(HeroId::LINA)
            .offset(0, 200)
            .level(20)
            .item("item_dagon"),
        Seat::dire(HeroId::AXE)
            .east(400)
            .level(20)
            .item("item_pipe"),
    ]);
    s.hero(foe).use_item("item_pipe").until_cast();
    s.hero(bane)
        .cast_on(Ab::NIGHTMARE, foe)
        .until_effect(foe, Ef::BANE_NIGHTMARE);
    s.advance(1.3.s());
    let before = s.checkpoint();
    s.observe(foe).has_effect(Ef::BANE_NIGHTMARE).assert_true();
    s.hero(ally).use_item_on("item_dagon", foe).until_cast();
    s.advance(100.ms());
    // Control: the barrier took it all.
    s.observe_damage_since(before, foe).assert_eq(0);
    s.observe(foe).has_effect(Ef::BANE_NIGHTMARE).assert_false();
}

/// Live: Sven and Sniper fell asleep as their attacks began, 5 ticks after the order, and Axe took
/// nothing from either: the sleep cuts the swing short.
#[test]
#[ignore = "pv3 RED: an ally's attack lands before Nightmare passes to the attacker"]
fn nightmare_passes_to_an_attacker_before_its_blow_lands() {
    let (mut s, [bane, foe, ally]) = arena([
        Seat::rad(HeroId::BANE).level(7).learn(Ab::NIGHTMARE, 4),
        Seat::dire(HeroId::PUDGE).east(400),
        Seat::rad(HeroId::SVEN).east(700),
    ]);
    s.hero(bane).cast_on(Ab::NIGHTMARE, foe).until_cast();
    s.wait_effect_end(foe, Ef::BANE_NIGHTMARE_INVULN);
    let mark = s.checkpoint();
    s.hero(ally)
        .attack(foe)
        .until_effect(ally, Ef::BANE_NIGHTMARE);
    s.advance(500.ms());
    s.observe(ally).has_effect(Ef::BANE_NIGHTMARE).assert_true();
    s.observe(foe).has_effect(Ef::BANE_NIGHTMARE).assert_false();
    s.observe_damage_since(mark, foe).assert_eq(0);
}

/// Live: an illusion of Bane struck the sleeping Axe twice, for 74 and 84, and he slept on.
#[test]
#[ignore = "pv3 RED: an illusion of Bane wakes the unit he put to sleep and falls asleep itself"]
fn nightmare_holds_under_the_attacks_of_an_illusion_of_bane() {
    let (mut s, [bane, foe]) = arena([
        Seat::rad(HeroId::BANE)
            .level(7)
            .learn(Ab::NIGHTMARE, 4)
            .item("item_manta"),
        Seat::dire(HeroId::PUDGE).east(350).item("item_heart"),
    ]);
    let image = s.spawn_manta_illusions(bane)[0];
    s.hero(bane).cast_on(Ab::NIGHTMARE, foe).until_cast();
    s.wait_effect_end(foe, Ef::BANE_NIGHTMARE_INVULN);
    let mark = s.checkpoint();
    s.unit(image).attack(foe).until_hit_on(foe);
    s.advance(100.ms());
    s.observe_damage_since(mark, foe).by_attack().assert_gt(0);
    s.observe(foe).has_effect(Ef::BANE_NIGHTMARE).assert_true();
}

/// How far from due east a hero faces, in whole degrees.
fn degrees_from_east(s: &TestServer, seat: SeatHandle) -> u32 {
    let brads = u32::from(s.view(seat).facing.brads);
    (brads.min(65_536 - brads) * 360 + 32_768) / 65_536
}

/// Live: Axe, asleep facing Bane, came round to the way he was sent at 23.3 degrees a tick, eight
/// ticks for the half turn, and walked that way from the first.
#[test]
#[ignore = "pv3 RED: a Nightmared unit turns to its walk in a single tick"]
fn nightmare_turns_its_victim_to_the_walk_over_eight_ticks() {
    let (mut s, [bane, foe]) = arena([
        Seat::rad(HeroId::BANE).level(7).learn(Ab::NIGHTMARE, 4),
        Seat::dire(HeroId::AXE).east(400),
    ]);
    s.hero(foe).face_toward(ARENA_WEST);
    s.advance(500.ms());
    assert_eq!(degrees_from_east(&s, foe), 180);
    s.hero(bane)
        .cast_on(Ab::NIGHTMARE, foe)
        .until_effect(foe, Ef::BANE_NIGHTMARE);
    s.advance(133.ms());
    let left = degrees_from_east(&s, foe);
    assert!(
        (60..=120).contains(&left),
        "4 ticks into the half turn 60 to 120 degrees are left of it, got {left}"
    );
}

/// Dota: an attacker under Black King Bar takes the Nightmare over as well. It does nothing to him
/// until the immunity ends, and then he sleeps for what is left of it.
#[test]
#[ignore = "pv3 RED: Nightmare does not pass to an attacker under Black King Bar (live he wears it and sleeps once the immunity ends)"]
fn nightmare_passes_to_an_attacker_under_black_king_bar() {
    let (mut s, [bane, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::BANE).level(7).learn(Ab::NIGHTMARE, 4),
        Seat::dire(HeroId::PUDGE).east(400),
        Seat::rad(HeroId::SVEN)
            .east(540)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    s.hero(bane).cast_on(Ab::NIGHTMARE, foe).until_cast();
    s.wait_effect_end(foe, Ef::BANE_NIGHTMARE_INVULN);
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.hero(ally).attack(foe);
    s.advance(600.ms());
    s.observe(foe).has_effect(Ef::BANE_NIGHTMARE).assert_false();
    s.observe(ally).has_effect(Ef::BANE_NIGHTMARE).assert_true();
}
