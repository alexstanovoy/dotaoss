//! Hoof Stomp (`centaur_hoof_stomp`): ranks 1–4 damage/stun/mana/CD, 0.5s movable non-disarmed
//! windup & deferred mana payment, radius & Gleipnir widening, Stop/Stun/death cancels,
//! Silence non-cancel, Root castability, BKB dormant stun, Strong vs Basic dispel,
//! status resist, L25R +1.0s talent, and dynamic Kaya drop mid-windup.

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, EventKind, HeroId, Inflictor, ItemId,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east,
};

use super::{axe_l1_bkb_magic, axe_l1_magic, cw_passive_vs_axe, fx};

#[test]
fn hoof_stomp_ranks_1_to_4_windup_deferred_mana_movement_and_l25r() {
    // KV 7029 `centaur_hoof_stomp`:
    //   damage 70 / 140 / 210 / 280 Magical (on L1 Axe 72.75%: 51 / 102 / 153 / 204)
    //   stun_duration 1.6 / 1.8 / 2.0 / 2.2s (+1.0s L25R `special_bonus_unique_centaur_2` -> 3.2s)
    //   mana 100 / 110 / 120 / 130 (spent when stomp LANDS after 0.5s windup, NOT at cast!)
    //   CD 18 / 16 / 14 / 12s (starts at windup!)
    //   windup_time 0.5s: Centaur is NOT disarmed and CAN walk into range during windup!
    let (mut s, [c, axe]) = cw_passive_vs_axe(25, &[(Ab::HOOF_STOMP, 1)], 200);
    s.hero(axe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART);
    s.advance(100.ms());

    // R1: mid-windup (166ms): mana NOT spent yet (711), CD already ticking, not disarmed, 0 dmg.
    s.observe(c).max_mana.assert_eq(711);
    let m1 = s.checkpoint();
    s.hero(c).cast(Ab::HOOF_STOMP);
    s.advance(166.ms());
    s.observe(c).has_effect(Ef::HOOF_STOMP_WINDUP).assert_true();
    s.observe(c).disarmed.assert_false();
    s.observe(c).mana.assert_eq(711);
    s.observe(c)
        .ability(Ab::HOOF_STOMP)
        .cooldown
        .assert_in(Interval::data(
            "R1 Hoof Stomp 18s CD started at windup",
            17.5.s()..=18.0.s(),
        ));
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::HOOF_STOMP)
        .assert_eq(0);

    // Wait past 0.5s landing -> R1 deals 51, spends 100 mana (711 -> 611), stuns 1.6s!
    s.advance(450.ms());
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::HOOF_STOMP)
        .assert_eq(axe_l1_magic(70));
    s.observe(c).mana.assert_in(Interval::data(
        "R1 mana 711 - 100 = 611 (+regen)",
        611..=615,
    ));
    s.observe(axe).stunned.assert_true();
    s.advance(1.2.s());
    s.observe(axe).stunned.assert_true();
    s.advance(0.6.s());
    s.observe(axe).stunned.assert_false();

    // R2: 140 dmg (102), 110 mana, 16s CD, 1.8s stun.
    s.hero(c).learn(Ab::HOOF_STOMP, 1).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(c).cast(Ab::HOOF_STOMP);
    s.advance(600.ms());
    s.observe_damage_since(m2, axe)
        .by_ability(Ab::HOOF_STOMP)
        .assert_eq(axe_l1_magic(140));
    s.observe(c).mana.assert_in(Interval::data(
        "R2 mana 711 - 110 = 601 (+regen)",
        601..=605,
    ));
    s.observe(c)
        .ability(Ab::HOOF_STOMP)
        .cooldown
        .assert_in(Interval::data("R2 CD 16s - 0.6s", 15.1.s()..=15.6.s()));
    s.advance(2.0.s());

    // R3: 210 dmg (153), 120 mana, 14s CD.
    s.hero(c).learn(Ab::HOOF_STOMP, 1).refresh_hero(true, true);
    let m3 = s.checkpoint();
    s.hero(c).cast(Ab::HOOF_STOMP);
    s.advance(600.ms());
    s.observe_damage_since(m3, axe)
        .by_ability(Ab::HOOF_STOMP)
        .assert_eq(axe_l1_magic(210));
    s.observe(c).mana.assert_in(Interval::data(
        "R3 mana 711 - 120 = 591 (+regen)",
        591..=595,
    ));
    s.observe(c)
        .ability(Ab::HOOF_STOMP)
        .cooldown
        .assert_in(Interval::data("R3 CD 14s - 0.6s", 13.1.s()..=13.6.s()));
    s.advance(2.2.s());

    // R4 + L25R (+1.0s stun -> 3.2s) + movable windup: start at 420u (outside 325+24=349u),
    // walk east during windup so Centaur lands in range!
    s.hero(c)
        .learn(Ab::HOOF_STOMP, 1)
        .talent("special_bonus_unique_centaur_2")
        .refresh_hero(true, true);
    s.hero(axe).at(arena_east(420)).hold();
    s.advance(100.ms());
    let m4 = s.checkpoint();
    s.hero(c)
        .cast(Ab::HOOF_STOMP)
        .until_effect(c, Ef::HOOF_STOMP_WINDUP);
    s.hero(c).move_to(arena_east(420));
    s.advance(600.ms());
    s.observe(c).pos.assert_outside(ARENA_WEST, fx(80));
    s.observe_damage_since(m4, axe)
        .by_ability(Ab::HOOF_STOMP)
        .assert_eq(axe_l1_magic(280));
    s.observe(c).mana.assert_in(Interval::data(
        "R4 mana 711 - 130 = 581 (+regen)",
        581..=585,
    ));
    s.observe(c)
        .ability(Ab::HOOF_STOMP)
        .cooldown
        .assert_in(Interval::data("R4 CD 12s - 0.6s", 11.1.s()..=11.6.s()));
    // Stun timeline with L25R (3.2s): active at +2.7s, expired by +3.5s.
    s.advance(2.7.s());
    s.observe(axe).stunned.assert_true();
    s.advance(0.8.s());
    s.observe(axe).stunned.assert_false();
}

#[test]
fn hoof_stomp_radius_boundary_and_gleipnir_widening() {
    // Bare radius 325 + hero hull 24 = 349u: hits 335u, misses 365u (placed at offset(365, 90) -> dist 376u so hulls don't overlap!).
    // Gleipnir (+75 -> 400 + 24 = 424u): hits 405u, misses 450u (placed at offset(450, 90) -> dist 459u).
    let (mut s, [c, inside, outside]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR).level(7).learn(Ab::HOOF_STOMP, 4),
        Seat::dire(HeroId::AXE).east(335).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(365, 90)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m1 = s.checkpoint();
    s.hero(c).cast(Ab::HOOF_STOMP);
    s.advance(600.ms());
    s.observe_damage_since(m1, inside)
        .by_ability(Ab::HOOF_STOMP)
        .assert_eq(axe_l1_magic(280));
    s.observe_damage_since(m1, outside)
        .by_ability(Ab::HOOF_STOMP)
        .assert_eq(0);

    // Equip Gleipnir: 405u hit, 459u missed.
    s.advance(2.5.s());
    s.hero(inside).at(arena_east(405)).hold();
    s.hero(outside)
        .at(dotaoss_testkit::offset(ARENA_WEST, 450, 90))
        .hold();
    s.hero(c).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());

    let m2 = s.checkpoint();
    s.hero(c).cast(Ab::HOOF_STOMP);
    s.advance(600.ms());
    s.observe_damage_since(m2, inside)
        .by_ability(Ab::HOOF_STOMP)
        .assert_eq(axe_l1_magic(280));
    s.observe_damage_since(m2, outside)
        .by_ability(Ab::HOOF_STOMP)
        .assert_eq(0);
}

#[test]
fn hoof_stomp_cancel_by_stop_stun_silence_and_root_castable() {
    // Stop, Stun, and Silence during 0.5s windup all cancel Hoof Stomp (0 dmg, 0 mana spent).
    // Root does NOT block casting or detonating Hoof Stomp.
    // (Death during windup is pinned in `hoof_stomp_windup_still_detonates_when_centaur_dies_mid_windup`.)
    let (mut s, [c, axe]) = cw_passive_vs_axe(7, &[(Ab::HOOF_STOMP, 4)], 200);
    s.hero(axe).item(ItemId::HEART);
    s.advance(100.ms());

    // 1. Stop during windup cancels stomp; mana stays at full 363.
    s.observe(c).max_mana.assert_eq(363);
    let m1 = s.checkpoint();
    s.hero(c)
        .cast(Ab::HOOF_STOMP)
        .until_effect(c, Ef::HOOF_STOMP_WINDUP);
    s.advance(150.ms());
    s.hero(c).stop();
    s.advance(600.ms());
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::HOOF_STOMP)
        .assert_eq(0);
    s.observe(axe).stunned.assert_false();
    s.observe(c).mana.assert_eq(363);

    // 2. Stun during windup cancels stomp.
    s.hero(c).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(c)
        .cast(Ab::HOOF_STOMP)
        .until_effect(c, Ef::HOOF_STOMP_WINDUP);
    s.advance(150.ms());
    s.hero(axe).control(c, ControlKind::Stun, 1.0.s());
    s.advance(600.ms());
    s.observe_damage_since(m2, axe)
        .by_ability(Ab::HOOF_STOMP)
        .assert_eq(0);
    s.observe(c).mana.assert_eq(363);

    // 3. Silence during windup also cancels stomp in both engines.
    s.advance(0.6.s());
    s.hero(c).refresh_hero(true, true);
    let m3 = s.checkpoint();
    s.hero(c)
        .cast(Ab::HOOF_STOMP)
        .until_effect(c, Ef::HOOF_STOMP_WINDUP);
    s.advance(150.ms());
    s.hero(axe).control(c, ControlKind::Silence, 1.0.s());
    s.advance(600.ms());
    s.observe_damage_since(m3, axe)
        .by_ability(Ab::HOOF_STOMP)
        .assert_eq(0);
    s.observe(c).mana.assert_eq(363);

    // 4. Root does NOT block casting or detonating Hoof Stomp!
    s.advance(0.6.s());
    s.hero(c).refresh_hero(true, true);
    s.hero(axe).control(c, ControlKind::Root, 2.0.s());
    s.advance(100.ms());
    s.observe(c).rooted.assert_true();
    let m4 = s.checkpoint();
    s.hero(c).cast(Ab::HOOF_STOMP);
    s.advance(600.ms());
    s.observe_damage_since(m4, axe)
        .by_ability(Ab::HOOF_STOMP)
        .assert_eq(axe_l1_magic(280));
    s.observe(axe).stunned.assert_true();
}

#[test]
fn hoof_stomp_windup_still_detonates_when_centaur_dies_mid_windup() {
    // Control: Stun during 0.5s windup cancels Hoof Stomp (0 damage).
    // Killing Centaur 150ms into the 0.5s windup does NOT prevent detonation
    // (Axe takes 204 damage and is stunned).
    let (mut s, [c, axe]) = cw_passive_vs_axe(7, &[(Ab::HOOF_STOMP, 4)], 200);
    s.hero(axe).item(ItemId::HEART);
    s.advance(100.ms());

    // Control: Stun cancels windup.
    let m_ctrl = s.checkpoint();
    s.hero(c)
        .cast(Ab::HOOF_STOMP)
        .until_effect(c, Ef::HOOF_STOMP_WINDUP);
    s.advance(150.ms());
    s.hero(axe).control(c, ControlKind::Stun, 1.0.s());
    s.advance(600.ms());
    s.observe_damage_since(m_ctrl, axe)
        .by_ability(Ab::HOOF_STOMP)
        .assert_eq(0);

    // Lethal damage 150ms into windup: live Dota 7029 still detonates Hoof Stomp (204 dmg & stuns)!
    s.advance(0.6.s());
    s.hero(c).refresh_hero(true, true);
    let m_die = s.checkpoint();
    s.hero(c)
        .cast(Ab::HOOF_STOMP)
        .until_effect(c, Ef::HOOF_STOMP_WINDUP);
    s.advance(150.ms());
    s.hero(axe).hit(c, 5000, DamageKind::Pure);
    s.advance(600.ms());
    s.observe(c).alive.assert_false();
    s.observe_damage_since(m_die, axe)
        .by_ability(Ab::HOOF_STOMP)
        .assert_eq(axe_l1_magic(280));
    s.observe(axe).stunned.assert_true();
}

#[test]
fn hoof_stomp_bkb_dormant_stun_dispel_polarity_and_status_resist() {
    // 1. BKB: R4 deals 40% Magical dmg (280 * 0.291 = 82 on L1 Axe), stun stays dormant until BKB ends.
    // 2. Basic dispel does NOT remove Hoof Stomp stun; Strong dispel DOES remove it.
    // 3. Ursa Enrage (50% status resist) halves R4 2.2s stun to 1.1s.
    let (mut s, [c, axe, ursa]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR).level(7).learn(Ab::HOOF_STOMP, 4),
        Seat::dire(HeroId::AXE)
            .east(200)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
        Seat::dire(HeroId::URSA)
            .east(600) // Parked outside Hoof Stomp 325u during Axe's BKB check!
            .level(6)
            .learn(Ab::URSA_ENRAGE, 1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // BKB dormant stun check (9s BKB, cast stomp at 7.8s -> lands at 8.3s while BKB has 0.7s left).
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.advance(7.8.s());
    let m1 = s.checkpoint();
    s.hero(c).cast(Ab::HOOF_STOMP);
    s.advance(600.ms());
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::HOOF_STOMP)
        .assert_eq(axe_l1_bkb_magic(280));
    s.observe(axe).debuff_immune.assert_true();
    s.observe(axe).stunned.assert_false();
    s.advance(0.8.s());
    s.observe(axe).debuff_immune.assert_false();
    s.observe(axe).stunned.assert_true();

    // Basic dispel does NOT remove stun; Strong dispel DOES.
    s.dispel(axe, false, false);
    s.advance(100.ms());
    s.observe(axe).stunned.assert_true();
    s.dispel(axe, true, false);
    s.advance(100.ms());
    s.observe(axe).stunned.assert_false();

    // Ursa Enrage 50% status resist: 2.2s -> 1.1s (active at +0.6s after landing, gone by +1.4s).
    s.hero(ursa).at(arena_east(-200)).hold();
    s.advance(100.ms());
    s.hero(c).refresh_hero(true, true);
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.hero(c).cast(Ab::HOOF_STOMP);
    s.advance(600.ms());
    s.observe(ursa).stunned.assert_true();
    s.advance(0.6.s());
    s.observe(ursa).stunned.assert_true();
    s.advance(0.8.s());
    s.observe(ursa).stunned.assert_false();
}

#[test]
fn hoof_stomp_kaya_spell_amp_is_evaluated_dynamically_on_landing() {
    // R4 Hoof Stomp on L1 Axe (72.75% keep):
    //   Control (Kaya & Sange kept, +10% spell amp): 225 in both engines.
    //   Drop Kaya & Sange during 0.5s windup (max_mana drops 555 -> 363 before impact):
    //   live Dota 7029 deals bare 204.
    let (mut s, [c, axe]) = cw_passive_vs_axe(7, &[(Ab::HOOF_STOMP, 4)], 200);
    s.hero(c).item("item_kaya_and_sange");
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(c).max_mana.assert_eq(555);

    // Control: Kaya & Sange kept -> 225 damage.
    let m1 = s.checkpoint();
    s.hero(c).cast(Ab::HOOF_STOMP);
    s.advance(650.ms());
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::HOOF_STOMP)
        .assert_eq(225);

    // Drop Kaya & Sange during 0.5s windup: max_mana drops 555 -> 363 before landing.
    s.advance(2.5.s());
    s.hero(c).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(c)
        .cast(Ab::HOOF_STOMP)
        .until_effect(c, Ef::HOOF_STOMP_WINDUP);
    s.hero(c).drop_item("item_kaya_and_sange", ARENA_WEST);
    s.advance(150.ms());
    s.observe(c).max_mana.assert_eq(363);
    s.advance(500.ms());
    s.observe_damage_since(m2, axe)
        .by_ability(Ab::HOOF_STOMP)
        .assert_eq(204);
}

#[test]
fn hoof_stomp_against_ready_aeon_disk() {
    // Ready Aeon Disk (after 6.5s) on Sven (2250 max HP, 70% = 1575; set to 1600):
    // R4 Hoof Stomp drops Sven below 70% HP -> checks whether Aeon Disk strong-dispels the stun
    // or stun applies after Aeon Disk triggers.
    let (mut s, [c, foe]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(7)
            .learn(Ab::HOOF_STOMP, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(200)
            .level(20)
            .item("item_aeon_disk")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(6.5.s());
    s.set_hp(foe, 1600);
    s.hero(c).cast(Ab::HOOF_STOMP);
    s.advance(650.ms());
    s.observe(foe).has_effect(Ef::AEON_DISK_BUFF).assert_true();
    s.observe(foe).stunned.assert_false();
}

/// How often `viewer` was told since `start` that `ability` landed somewhere.
fn landings(
    s: &TestServer,
    viewer: SeatHandle,
    start: dotaoss_testkit::Checkpoint,
    ability: Ab,
) -> usize {
    s.events_for(viewer)
        .since(start)
        .raw()
        .iter()
        .filter(|told| {
            matches!(told.kind, EventKind::Landed { inflictor, .. }
                if inflictor == Inflictor::Ability(ability))
        })
        .count()
}

/// A stomp that strikes nobody still shakes the ground.
#[test]
#[ignore = "pv3 RED: no client is told where a Hoof Stomp lands"]
fn hoof_stomp_tells_where_it_lands() {
    let (mut s, [centaur, _]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(10)
            .learn(Ab::HOOF_STOMP, 4),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    let start = s.checkpoint();
    s.hero(centaur).cast(Ab::HOOF_STOMP);
    s.advance(1500.ms());
    assert_eq!(landings(&s, centaur, start, Ab::HOOF_STOMP), 1);
}
