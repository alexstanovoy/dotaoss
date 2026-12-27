//! Section C: W — Frostbite (`crystal_maiden_frostbite`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, offset,
};

use super::{cm_passive_vs_sven, fx};

#[test]
fn frostbite_rank_sweep_mana_cd_range_root_disarm_and_025s_timeline() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 125 / 135 / 145 / 155, CD = 9 / 8 / 7 / 6s, cast_point = 0.3s, range = 600,
    // DPS = 100 Magical every 0.25s (25 raw / tick -> 25 * 0.738 = 18.45 on L1 Sven),
    // duration = 1.5 / 2.0 / 2.5 / 3.0s -> 6 / 8 / 10 / 12 ticks!
    for (rank, mana_cost, cd_s, dur_ms, ticks) in [
        (1u8, 125, 9u64, 1500u64, 6i32),
        (2, 135, 8, 2000, 8),
        (3, 145, 7, 2500, 10),
        (4, 155, 6, 3000, 12),
    ] {
        let (mut s, [cm, sven]) = cm_passive_vs_sven(7, &[(Ab::FROSTBITE, rank)], 600);
        s.hero(cm).set_vitals(None, Some(300));
        s.hero(sven).item(ItemId::HEART);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(cm).cast_on(Ab::FROSTBITE, sven).until_cast();
        s.observe(cm).pos.assert_eq(ARENA_WEST);
        s.observe(cm).mana.assert_in(Interval::data(
            "300 - mana_cost + 0.3s regen",
            (300 - mana_cost)..=(300 - mana_cost + 2),
        ));
        s.observe(cm)
            .ability(Ab::FROSTBITE)
            .cooldown
            .assert_in(Interval::data(
                "Frostbite CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        // Mid-beat 1 (0.12s): no t=0 tick (0 dmg yet), rooted & disarmed!
        s.advance(120.ms());
        let obs = s.observe(sven);
        obs.has_effect(Ef::FROSTBITE).assert_true();
        obs.rooted.assert_true();
        obs.disarmed.assert_true();
        s.observe_damage_since(m, sven)
            .by_ability(Ab::FROSTBITE)
            .assert_eq(0);

        // Mid-beat 2 (0.62s): 2 ticks (t=0.25, 0.50 -> 2 * 19 = 38)!
        s.advance(500.ms());
        s.observe_damage_since(m, sven)
            .by_ability(Ab::FROSTBITE)
            .assert_eq(38);

        // Wait past full duration (dur_ms + 300ms): expired, exact total = ticks * 19!
        s.advance(Duration::from_millis(dur_ms - 320));
        s.observe(sven).has_effect(Ef::FROSTBITE).assert_false();
        s.observe(sven).rooted.assert_false();
        s.observe_damage_since(m, sven)
            .by_ability(Ab::FROSTBITE)
            .assert_eq(ticks * 19);
    }
}

#[test]
fn frostbite_creep_4x_talents_l15r_l25r_dispel_linkens_lotus_sr_and_tp_interrupt() {
    let (mut s, [cm, sven]) = cm_passive_vs_sven(25, &[(Ab::FROSTBITE, 4)], 650);
    s.hero(sven)
        .item(ItemId::HEART)
        .item(ItemId::LINKENS_SPHERE)
        .item("item_lotus_orb")
        .item("item_sange_and_yasha");
    let creep = s.spawn_demo_melee_creep(cm, Team::Dire, arena_east(300));
    s.advance(100.ms());

    // 1. Lane creep takes 4x Frostbite damage (100/tick vs 0% MR -> 100 after t=0.25s tick at 0.37s)!
    let mc = s.checkpoint();
    s.hero(cm).cast_on(Ab::FROSTBITE, creep).until_cast();
    s.advance(370.ms());
    s.observe_damage_since(mc, creep)
        .by_ability(Ab::FROSTBITE)
        .assert_eq(100);

    // 2. Without L15R, Sven at 650u (> 600 range) forces CM to walk east; Linken's blocks!
    s.hero(cm).refresh_hero(true, true);
    s.hero(cm).cast_on(Ab::FROSTBITE, sven).until_cast();
    s.observe(cm).pos.assert_outside(ARENA_WEST, fx(20));
    s.observe(sven).has_effect(Ef::FROSTBITE).assert_false();
    s.observe(sven)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's blocked Frostbite",
            12.s()..=14.s(),
        ));

    // 3. L15R TalentSlot::of::<3>() (+100 range -> 700) + L25R TalentSlot::of::<7>() (+1.0s -> 4.0s):
    //    Casts from ARENA_WEST onto 650u without walking; Lotus reflects onto CM (basic dispel clears CM)!
    //    SnY (16% SR) on Sven shortens 4.0s to 3.36s (active at 3.0s, gone at 3.7s)!
    s.hero(cm)
        .at(ARENA_WEST)
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true)
        .hold();
    s.hero(sven)
        .use_item_on("item_lotus_orb", sven)
        .until_cast();
    s.advance(100.ms());
    s.hero(cm).cast_on(Ab::FROSTBITE, sven).until_cast();
    s.observe(cm).pos.assert_eq(ARENA_WEST);
    s.observe(sven).has_effect(Ef::FROSTBITE).assert_true();
    s.observe(cm).has_effect(Ef::FROSTBITE).assert_true();

    // Basic dispel removes Frostbite cleanly from CM.
    s.hero(cm).dispel(false, false);
    s.advance(100.ms());
    s.observe(cm).has_effect(Ef::FROSTBITE).assert_false();

    // SnY 16% SR: 4.0 * 0.84 = 3.36s -> active at 2.9s, gone at 3.7s!
    s.advance(2.8.s());
    s.observe(sven).has_effect(Ef::FROSTBITE).assert_true();
    s.advance(0.8.s());
    s.observe(sven).has_effect(Ef::FROSTBITE).assert_false();

    // 4. Frostbite Root interrupts enemy TP Scroll (separate TestServer without Linken's)!
    let (mut s2, [cm2, foe2]) = cm_passive_vs_sven(7, &[(Ab::FROSTBITE, 4)], 450);
    s2.hero(foe2).item("item_tpscroll").refresh_hero(true, true);
    s2.advance(100.ms());
    s2.hero(foe2).use_item_on(
        "item_tpscroll",
        dotaoss_scenarios::helpers::fountain(Team::Dire),
    );
    s2.advance(0.6.s());
    s2.hero(cm2).cast_on(Ab::FROSTBITE, foe2).until_cast();
    s2.observe(foe2).rooted.assert_true();
    s2.advance(3.2.s());
    s2.observe(foe2).pos.assert_eq(arena_east(450));
}

#[test]
fn frostbite_kaya_spell_amp_updates_dynamically_on_drop() {
    // L25R (4.0s = 16 ticks at 0.25s) on L1 Sven (27% MR):
    // With Kaya (+6%): 20/tick; without Kaya: 19/tick.
    let (mut s, [cm, sven]) = cm_passive_vs_sven(25, &[(Ab::FROSTBITE, 4)], 400);
    s.hero(cm).talent(TalentSlot::of::<7>()).item("item_kaya");
    s.hero(sven).item(ItemId::HEART);
    s.advance(100.ms());

    // In-test control: first 2 Kaya-amped ticks (t=0.25s, 0.50s) deal 40 in both engines!
    let m0 = s.checkpoint();
    s.hero(cm).cast_on(Ab::FROSTBITE, sven).until_cast();
    s.advance(620.ms());
    s.observe_damage_since(m0, sven)
        .by_ability(Ab::FROSTBITE)
        .assert_eq(40);

    // Drop Kaya adjacent, wait 0.5s for drop (proving max_mana dropped 1455 -> 1263),
    // then measure the remaining 12 ticks (t=1.25..4.00):
    // Live Dota 7029 updates dynamically -> 12 * 19 = 228.
    s.hero(cm).drop_item("item_kaya", offset(ARENA_WEST, 40, 0));
    s.advance(500.ms());
    s.observe(cm).max_mana.assert_eq(1263);
    let m_after = s.checkpoint();
    s.advance(3.2.s());
    s.observe(sven).has_effect(Ef::FROSTBITE).assert_false();
    s.observe_damage_since(m_after, sven)
        .by_ability(Ab::FROSTBITE)
        .assert_in(Interval::data(
            "12 unamped Frostbite ticks after Kaya drop = 12 * 19 = 228",
            228..=228,
        ));
}

#[test]
fn frostbite_on_bkb_target_applies_dormant_and_roots_after_bkb() {
    // Casting Frostbite onto a BKB target (1.5s left on 9.0s BKB) applies dormant Frostbite
    // (not rooted during BKB), then roots and deals full Frostbite damage once BKB expires!
    let (mut s, [cm, sven]) = cm_passive_vs_sven(7, &[(Ab::FROSTBITE, 4)], 400);
    s.hero(sven).item(ItemId::HEART).item("item_black_king_bar");
    s.hero(sven).use_item("item_black_king_bar").until_cast();
    // Advance 7.5s into 9.0s BKB -> 1.5s BKB left.
    s.advance(7.5.s());
    s.observe(sven).debuff_immune.assert_true();

    let m = s.checkpoint();
    s.hero(cm).cast_on(Ab::FROSTBITE, sven).until_cast();
    s.advance(300.ms());
    s.observe(sven).has_effect(Ef::FROSTBITE).assert_true();
    s.observe(sven).rooted.assert_false();

    // Advance 1.6s -> BKB expired while Frostbite still has ~1.1s left -> rooted becomes true!
    s.advance(1.6.s());
    s.observe(sven).debuff_immune.assert_false();
    s.observe(sven).has_effect(Ef::FROSTBITE).assert_true();
    s.observe(sven).rooted.assert_true();
    s.observe_damage_since(m, sven)
        .by_ability(Ab::FROSTBITE)
        .assert_in(Interval::data("Frostbite dmg through/after BKB", 20..=200));
}

#[test]
fn frostbite_uses_hero_duration_not_creep_multiplier_on_spirit_bear() {
    // R1 Frostbite: 1.5s on heroes, x4 (6.0s) on creeps; Spirit Bear takes the hero duration in both engines.
    let (mut s, [cm, ld]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(7)
            .learn(Ab::FROSTBITE, 1),
        Seat::dire(HeroId::LONE_DRUID).east(1200),
    ])
    .passive()
    .build();
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(ld, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(400)).hold();
    s.advance(200.ms());
    s.hero(cm).cast_on(Ab::FROSTBITE, bear).until_cast();
    s.advance(1.0.s());
    s.observe(bear).rooted.assert_true();
    s.advance(1.5.s());
    s.observe(bear).rooted.assert_false();
}

#[test]
#[ignore = "pv3 RED: Frostbite on a Spirit Bear deals the damage of a creep, four times a hero's (live: 114; dotaoss: 450)"]
fn frostbite_deals_hero_damage_to_a_spirit_bear() {
    // Build 7029, rank 1: 100 magical damage a second for 1.5 s, six ticks of 25, and four times
    // as long on creeps. A Spirit Bear is held as long as a hero and hurt as much.
    let (mut s, [cm, ld]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(7)
            .learn(Ab::FROSTBITE, 1),
        Seat::dire(HeroId::LONE_DRUID).east(400),
    ])
    .passive()
    .build();
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(ld, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_offset(500, 300)).hold();
    s.advance(200.ms());

    // Control: on his druid, six ticks of 25 through 25 % and more of magic resistance.
    let on_druid = s.checkpoint();
    s.hero(cm).cast_on(Ab::FROSTBITE, ld).until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(on_druid, ld)
        .by_ability(Ab::FROSTBITE)
        .assert_eq(114);

    // Live: 19 a tick, 114 in all. dotaoss: 75 a tick, 450 in all.
    s.hero(cm).refresh_hero(true, true);
    let on_bear = s.checkpoint();
    s.hero(cm).cast_on(Ab::FROSTBITE, bear).until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(on_bear, bear)
        .by_ability(Ab::FROSTBITE)
        .assert_eq(114);
}

/// Frostbite on a regular lane creep (4x creep damage = 600 over 1.5s) vs Ancient Black Dragon
/// (1x hero tier = 150 raw * 0.70 Black Dragon 30% MR -> 108 over 1.5s).
#[test]
fn frostbite_lane_creep_duration_and_ancient_creep_multiplier() {
    let (mut s, [cm, _sven]) = cm_passive_vs_sven(7, &[(Ab::FROSTBITE, 1)], 1200);
    let dragon =
        s.spawn_demo_neutral_at(cm, dotaoss_core::NeutralKind::BlackDragon, arena_east(450));
    s.unit(dragon).hold();
    s.advance(100.ms());

    // Ancient Black Dragon (30% MR) takes 1x hero tier: 6 ticks * 25 * 0.70 (rounded 18/tick) = 108.
    let m_drag = s.checkpoint();
    s.hero(cm).cast_on(Ab::FROSTBITE, dragon).until_cast();
    s.advance(1.8.s());
    s.observe(dragon).has_effect(Ef::FROSTBITE).assert_false();
    s.observe_damage_since(m_drag, dragon)
        .by_ability(Ab::FROSTBITE)
        .assert_eq(108);

    // Super Melee Creep (0% MR) takes 4x creep tier: 6 ticks * 100 = 600 over 1.5s.
    s.hero(cm).refresh_hero(true, true);
    let super_c = s.spawn_demo_lane_creep(
        cm,
        Team::Dire,
        dotaoss_proto::UnitKind::CreepMelee,
        dotaoss_proto::CreepTier::Super,
        arena_offset(250, 150),
    );
    s.unit(super_c).hold();
    s.advance(100.ms());
    let m_sup = s.checkpoint();
    s.hero(cm).cast_on(Ab::FROSTBITE, super_c).until_cast();
    s.advance(1.8.s());
    s.observe(super_c).has_effect(Ef::FROSTBITE).assert_false();
    s.observe_damage_since(m_sup, super_c)
        .by_ability(Ab::FROSTBITE)
        .assert_eq(600);
}

/// Frostbite under Status Resistance (S&Y 16% -> 3.0s * 0.84 = 2.52s) keeps the fixed 0.25s beat
/// cadence and drops 2 ticks (10 ticks * 19 = 190 damage instead of 12 ticks = 228).
#[test]
fn frostbite_status_resistance_reduces_total_ticks() {
    let (mut s, [cm, sven]) = cm_passive_vs_sven(7, &[(Ab::FROSTBITE, 4)], 400);
    s.hero(sven)
        .item(ItemId::HEART)
        .item("item_sange_and_yasha");
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(cm).cast_on(Ab::FROSTBITE, sven).until_cast();
    s.advance(3.2.s());
    s.observe(sven).has_effect(Ef::FROSTBITE).assert_false();
    s.observe_damage_since(m, sven)
        .by_ability(Ab::FROSTBITE)
        .assert_eq(190);
}
