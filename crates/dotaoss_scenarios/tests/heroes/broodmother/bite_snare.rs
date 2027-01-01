//! Incapacitating Bite (E) and Spinner's Snare (Scepter) tests for Broodmother.

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags, TalentSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, offset,
};

use super::{brood_passive_vs, brood_vs, land_hits, snare_at, spawn_single_spiderling};
use dotaoss_scenarios::helpers::fx;

// =============================================================================
// Incapacitating Bite (E)
// =============================================================================

#[test]
fn broodmother_incapacitating_bite_rank_sweep_slow_duration_and_talents() {
    let (mut s, [b, foe]) = brood_vs(HeroId::SVEN, 130, 15, &[]);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.observe(foe).move_speed.assert_eq(fx(325));

    let ranks: [(i32, i32); 4] = [
        (1105, 4), // R1: -15% -> 276.25
        (260, 1),  // R2: -20% -> 260
        (975, 4),  // R3: -25% -> 243.75
        (455, 2),  // R4: -30% -> 227.5
    ];
    for (num, den) in ranks {
        s.hero(b).learn(Ab::INCAPACITATING_BITE, 1);
        land_hits(&mut s, b, foe, 1);
        s.observe(foe)
            .has_effect(Ef::INCAPACITATING_BITE)
            .assert_true();
        s.observe(foe)
            .move_speed
            .assert_ratio(num, den, "Incapacitating Bite slow");
        s.advance(1.6.s());
        s.observe(foe)
            .has_effect(Ef::INCAPACITATING_BITE)
            .assert_true();
        s.advance(700.ms());
        s.observe(foe)
            .has_effect(Ef::INCAPACITATING_BITE)
            .assert_false();
        s.observe(foe).move_speed.assert_eq(fx(325));
    }

    // L15R talent (`TalentSlot::of::<2>()`): -30% - 15% = -45% slow -> 178.75 MS.
    s.hero(b).talent(TalentSlot::of::<2>());
    land_hits(&mut s, b, foe, 1);
    s.observe(foe)
        .move_speed
        .assert_ratio(715, 4, "R4 + L15R Incapacitating Bite slow (-45%)");
}

#[test]
fn broodmother_incapacitating_bite_bonus_damage_on_brood_spiderling_and_ally_plus_l15_talent() {
    // Ranged Lion (0 melee block, armor 2.5 -> 0.87x phys).
    // L1 Sven damage = 63..65 -> ~55 on unbitten Lion.
    // R4 Incapacitating Bite + L15L (`TalentSlot::of::<3>()`) = +17 bonus attack damage -> (64+17)*0.87 = ~69..71!
    // Keep Spiderling far (-350) while Sven attacks so Spiderling never auto-attacks Lion!
    let (mut s, [b, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(15)
            .learn(Ab::INCAPACITATING_BITE, 4)
            .learn(Ab::SPAWN_SPIDERLINGS, 1)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .at(arena_offset(130, 120))
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(130)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: L1 Sven attacks unbitten L1 Lion (~54..57 dmg).
    let m_ally_clean = s.checkpoint();
    land_hits(&mut s, ally, foe, 1);
    s.observe_damage_since(m_ally_clean, foe)
        .by_attack()
        .assert_in(Interval::data(
            "unbitten Sven hit on Lion (63..65 * 0.87)",
            54..=58,
        ));

    let sp = spawn_single_spiderling(&mut s, b, arena_offset(-200, 0), 1, 0);
    s.unit(sp).at(arena_offset(-200, 0)).hold();

    s.hero(b).talent(TalentSlot::of::<3>()); // L15L +5 -> +17 bonus damage on bitten target
    land_hits(&mut s, b, foe, 1);
    s.observe(foe)
        .has_effect(Ef::INCAPACITATING_BITE)
        .assert_true();

    // Allied Sven hitting bitten Lion: (63..65 + 17) * 0.87 = 68..71!
    let m_ally_bitten = s.checkpoint();
    land_hits(&mut s, ally, foe, 1);
    s.observe_damage_since(m_ally_bitten, foe)
        .by_attack()
        .assert_in(Interval::data("Sven hit on bitten Lion (+17)", 68..=73));

    // Move R1 Spiderling (17..20 dmg) in range and hit bitten Lion: (17..20 + 17) * 0.87 = 29..33!
    s.unit(sp).at(arena_offset(130, -80)).hold();
    land_hits(&mut s, b, foe, 1); // refresh bite
    let m_sp_bitten = s.checkpoint();
    s.unit(sp).attack(foe).until_hit_on(foe);
    s.unit(sp).stop();
    s.observe_damage_since(m_sp_bitten, foe)
        .by_attack()
        // Live 27..=30: `incapacitating_bites_bonus_damage_is_magical` pins the kind of the bonus.
        .assert_in(Interval::data(
            "R1 Spiderling hit on bitten Lion (+17)",
            27..=33,
        ));
}

#[test]
fn broodmother_incapacitating_bite_dispel_bkb_break_refresh_and_status_resist() {
    let (mut s, [b, foe]) = brood_vs(HeroId::SVEN, 130, 15, &[(Ab::INCAPACITATING_BITE, 4)]);
    s.hero(foe)
        .item(ItemId::HEART)
        .item(ItemId::LOTUS_ORB)
        .item("item_black_king_bar");

    // 1. Refresh duration on re-hit.
    land_hits(&mut s, b, foe, 1);
    s.observe(foe)
        .has_effect(Ef::INCAPACITATING_BITE)
        .assert_true();
    s.advance(1.5.s());
    land_hits(&mut s, b, foe, 1);
    s.advance(1.5.s());
    s.observe(foe)
        .has_effect(Ef::INCAPACITATING_BITE)
        .assert_true();

    // 2. Basic dispel (Lotus) removes Incapacitating Bite immediately.
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.observe(foe)
        .has_effect(Ef::INCAPACITATING_BITE)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fx(325));

    // 3. BKB suppresses existing Bite and blocks re-application.
    land_hits(&mut s, b, foe, 1);
    s.observe(foe)
        .move_speed
        .assert_ratio(455, 2, "R4 Bite slow");
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).move_speed.assert_eq(fx(325));
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    s.wait_effect_end(foe, Ef::INCAPACITATING_BITE);

    // 4. Break prevents Broodmother from applying Incapacitating Bite.
    s.apply_silver_edge_break(b);
    land_hits(&mut s, b, foe, 1);
    s.observe(foe)
        .has_effect(Ef::INCAPACITATING_BITE)
        .assert_false();
    s.wait_status_end(b, StatusFlags::BROKEN);

    // 5. Status Resistance (Sange & Yasha = 20% SR -> 2.0s * 0.8 = 1.6s).
    s.hero(foe).item("item_sange_and_yasha");
    land_hits(&mut s, b, foe, 1);
    s.advance(1.3.s());
    s.observe(foe)
        .has_effect(Ef::INCAPACITATING_BITE)
        .assert_true();
    s.advance(500.ms());
    s.observe(foe)
        .has_effect(Ef::INCAPACITATING_BITE)
        .assert_false();
}

// =============================================================================
// Spinner's Snare (Scepter)
// =============================================================================

#[test]
fn broodmother_sticky_snare_charges_arm_delay_root_and_total_damage() {
    // Scepter grants Sticky Snare: mana 70, charges 2, cast_range 600, formation_delay 2.0s,
    // root_duration 3.0s, dps 100 magical (3 ticks * 73 on L1 Pudge = 219 total).
    let (mut s, [b, foe]) = brood_passive_vs(HeroId::PUDGE, 300, 10, &[(Ab::SPIN_WEB, 1)]);
    s.hero(b).scepter();
    s.advance(100.ms());

    s.observe(b).ability(Ab::STICKY_SNARE).level.assert_eq(1);
    s.observe(b).ability(Ab::STICKY_SNARE).charges.assert_eq(2);

    let (st, en) = snare_at(arena_east(300));
    s.set_mana(b, 200);
    let m = s.checkpoint();
    s.hero(b).cast_vector(Ab::STICKY_SNARE, st, en).until_cast();
    s.observe(b).ability(Ab::STICKY_SNARE).charges.assert_eq(1);
    s.observe(b).mana.assert_in(Interval::data(
        "200 - 70 mana + ~0.2s cast-point regen",
        130..=132,
    ));

    // Formation delay 2.0s: at t=1.5s NOT armed yet (no root, no damage).
    s.advance(1.5.s());
    s.observe(foe).rooted.assert_false();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::STICKY_SNARE)
        .assert_eq(0);

    // At t=2.2s armed -> foe standing on wire is rooted for 3.0s, taking 219 total magical damage.
    s.wait_for_status(foe, StatusFlags::ROOTED, 2.s());
    s.observe(foe).rooted.assert_true();
    s.observe(foe)
        .has_effect(Ef::STICKY_SNARE_ROOT)
        .assert_true();

    s.advance(2.5.s());
    s.observe(foe).rooted.assert_true();

    s.advance(900.ms()); // +3.4s: root expired
    s.observe(foe).rooted.assert_false();
    s.observe(foe)
        .has_effect(Ef::STICKY_SNARE_ROOT)
        .assert_false();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::STICKY_SNARE)
        .assert_eq(219);
}

#[test]
fn broodmother_sticky_snare_first_dot_tick_lands_on_root_apply() {
    let (mut s, [b, foe]) = brood_passive_vs(HeroId::PUDGE, 300, 10, &[(Ab::SPIN_WEB, 1)]);
    s.hero(b).scepter();
    s.advance(100.ms());

    let (st, en) = snare_at(arena_east(300));
    let m = s.checkpoint();
    s.hero(b).cast_vector(Ab::STICKY_SNARE, st, en).until_cast();

    // Control: 0 damage before arming, rooted on arm.
    s.advance(1.5.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::STICKY_SNARE)
        .assert_eq(0);
    s.wait_for_status(foe, StatusFlags::ROOTED, 2.s());
    s.observe(foe).rooted.assert_true();

    // Ticks at t=0s, 1s, 2s -> 146 by +1.2s and 219 by +2.2s.
    s.advance(1.2.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::STICKY_SNARE)
        .assert_eq(146);

    s.advance(1.s()); // +2.2s
    s.observe_damage_since(m, foe)
        .by_ability(Ab::STICKY_SNARE)
        .assert_eq(219);

    // Control: total after root ends is 219.
    s.advance(1.2.s());
    s.observe(foe).rooted.assert_false();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::STICKY_SNARE)
        .assert_eq(219);
}

#[test]
fn broodmother_sticky_snare_global_on_web_multi_hero_window_dispel_and_dead_owner() {
    let (mut s, [b, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(10)
            .learn(Ab::SPIN_WEB, 1)
            .scepter()
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .item(ItemId::LOTUS_ORB)
            .passive(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(500, 400))
            .passive(),
    ])
    .build();

    // Place Spin Web at ARENA_WEST, move Brood 1600u east, cast Sticky Snare globally onto web!
    s.hero(b).cast_on(Ab::SPIN_WEB, ARENA_WEST).until_cast();
    s.hero(b).at(arena_east(1600)).hold();
    let (st, en) = snare_at(arena_east(300));
    s.hero(b).cast_vector(Ab::STICKY_SNARE, st, en).until_cast();
    s.observe(b).ability(Ab::STICKY_SNARE).charges.assert_eq(1);
    s.observe(b).pos.assert_within(
        arena_east(1600),
        Interval::data(
            "Brood stayed at 1600u for global web snare cast",
            fx(0)..=fx(50),
        ),
    );

    // Owner dies before snare arms -> snare STILL arms and roots foe1!
    s.hero(b).suicide();
    s.wait_death(b);
    s.wait_for_status(foe1, StatusFlags::ROOTED, 3.s());
    s.observe(foe1).rooted.assert_true();

    // Basic dispel (Lotus) removes Sticky Snare root & stops remaining DoT ticks.
    s.hero(foe1)
        .use_item_on(ItemId::LOTUS_ORB, foe1)
        .until_cast();
    s.observe(foe1)
        .has_effect(Ef::STICKY_SNARE_ROOT)
        .assert_false();
    s.observe(foe1).rooted.assert_false();
    let m_after_dispel = s.checkpoint();

    // Move foe1 away, then step foe2 onto `start = east(300)` within trigger window -> ALSO rooted!
    s.hero(foe1).at(arena_east(800)).hold();
    s.hero(foe2).at(arena_east(300)).hold();
    s.wait_for_status(foe2, StatusFlags::ROOTED, 1.5.s());
    s.observe(foe2).rooted.assert_true();

    s.advance(1.5.s());
    s.observe_damage_since(m_after_dispel, foe1)
        .by_ability(Ab::STICKY_SNARE)
        .assert_eq(0);
}

#[test]
fn broodmother_sticky_snare_ignores_creeps_and_bkb_heroes() {
    let (mut s, [b, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(10)
            .learn(Ab::SPIN_WEB, 1)
            .scepter()
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(arena_offset(800, 500))
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();

    s.hero(b).cast_on(Ab::SPIN_WEB, ARENA_WEST).until_cast();
    let creep = s.spawn_demo_melee_creep(b, Team::Dire, arena_east(300));
    s.unit(creep).hold();

    // Place snare at east(300), wait to arm -> enemy creep NOT rooted!
    let (st, en) = snare_at(arena_east(300));
    s.hero(b).cast_vector(Ab::STICKY_SNARE, st, en).until_cast();
    s.advance(2.4.s());
    s.observe(creep).rooted.assert_false();
    s.hero(b).destroy(creep);

    // BKB hero stepping onto east(300) is NOT rooted.
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.hero(bkb_foe).at(arena_east(300)).hold();
    s.advance(400.ms());
    s.observe(bkb_foe).rooted.assert_false();
}

#[test]
fn broodmother_sticky_snare_catches_meepo_clone_and_tempest_double() {
    let (mut s, [b, meepo, arc]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(10)
            .learn(Ab::SPIN_WEB, 1)
            .scepter()
            .passive(),
        Seat::dire(HeroId::MEEPO)
            .at(arena_offset(-2000, 1000))
            .level(20)
            .learn(Ab::DIVIDED_WE_STAND, 3)
            .passive(),
        Seat::dire(HeroId::ARC_WARDEN)
            .at(arena_offset(2000, 1000))
            .level(25)
            .learn(Ab::TEMPEST_DOUBLE, 3)
            .passive(),
    ])
    .build();

    s.hero(b).cast_on(Ab::SPIN_WEB, ARENA_WEST).until_cast();
    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_offset(2150, 1000))
        .until_cast();
    let clone = s.summoned(meepo, Ab::DIVIDED_WE_STAND, "npc_dota_hero_meepo", 0);
    let double = s.summoned(arc, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);

    let (st, en) = snare_at(arena_east(300));
    s.hero(b).cast_vector(Ab::STICKY_SNARE, st, en).until_cast();
    s.advance(2.4.s());

    // Meepo clone and Tempest Double stepping near east(300) ARE caught and rooted (main Meepo untouched).
    s.unit(clone).at(arena_offset(300, -35)).hold();
    s.unit(double).at(arena_offset(300, 35)).hold();
    s.wait_for_status(clone, StatusFlags::ROOTED, 1.5.s());
    s.wait_for_status(double, StatusFlags::ROOTED, 1.5.s());
    s.observe(clone).rooted.assert_true();
    s.observe(double).rooted.assert_true();
    s.observe(meepo).rooted.assert_false();
}

#[test]
fn broodmother_sticky_snare_count_cap_evicts_oldest_and_invis_enemy_is_rooted() {
    // count = 5: placing 6th snare evicts 1st snare.
    // Keep all 6 snares inside the clear ARENA_WEST corridor (-300..1200, spaced 300u apart).
    let (mut s, [b, foe]) = brood_passive_vs(HeroId::PUDGE, 1500, 10, &[(Ab::SPIN_WEB, 2)]);
    s.hero(b).scepter().item("item_refresher");
    s.hero(foe).item(ItemId::SHADOW_BLADE);
    s.hero(b).cast_on(Ab::SPIN_WEB, ARENA_WEST).until_cast();
    s.hero(b)
        .cast_on(Ab::SPIN_WEB, arena_east(900))
        .until_cast();

    for i in 0..6 {
        let p = arena_east(-300 + i * 300);
        if i % 2 == 0 && i > 0 {
            s.hero(b).refresh_hero(true, true);
            s.hero(b).use_item("item_refresher").until_cast();
        }
        s.hero(b)
            .cast_vector(Ab::STICKY_SNARE, p, offset(p, 180, 0))
            .until_cast();
    }
    s.advance(2.4.s());

    // Snare #1 at east(-300) was evicted -> moving foe onto east(-300) does NOT root!
    s.hero(foe).at(arena_east(-300)).hold();
    s.advance(400.ms());
    s.observe(foe).rooted.assert_false();

    // Invisible foe walking onto Snare #6 at east(1200) IS rooted.
    s.hero(foe).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.wait_for_status(foe, StatusFlags::INVISIBLE, 1.5.s());
    s.hero(foe).at(arena_east(1200)).hold();
    s.wait_for_status(foe, StatusFlags::ROOTED, 1.5.s());
    s.observe(foe).rooted.assert_true();
}

/// Dota places Sticky Snare on bare ground. The placement check in
/// `crates/dotaoss_server/src/game/systems/broodmother.rs:217` requires a web.
#[test]
fn dotaoss_bug_sticky_snare_can_be_placed_without_a_web() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Vec2;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let origin = ARENA_WEST;
    let (mut s, [broodmother, _]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .at(origin)
            .scepter()
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(origin + Vec2::from_ints(145, 0))
            .passive(),
    ])
    .build();
    s.hero(broodmother)
        .try_cast_vector(
            Ab::STICKY_SNARE,
            origin + Vec2::from_ints(145, 0),
            origin + Vec2::from_ints(410, 0),
        )
        .allow_rejected();
    s.advance(600.ms());
    s.observe(broodmother)
        .ability(Ab::STICKY_SNARE)
        .charges
        .assert_eq(1);
}

/// The bonus is magical: live 7029 adds the same 8.7 at 3 and at 33 armor, 12 through Lion's
/// resistance.
#[test]
fn incapacitating_bites_bonus_damage_is_magical() {
    let (mut s, [b, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(10)
            .learn(Ab::INCAPACITATING_BITE, 4)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .at(arena_offset(130, 120))
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(130)
            .items(["item_heart", "item_heart", "item_heart"])
            .items(["item_platemail"; 3])
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.observe(foe).armor.assert_eq(fx(33));
    let unbitten = s.checkpoint();
    land_hits(&mut s, ally, foe, 1);
    s.observe_damage_since(unbitten, foe)
        .by_attack()
        .assert_in(Interval::data("63..67 at 33 armor", 22..=23));

    land_hits(&mut s, b, foe, 1);
    let bitten = s.checkpoint();
    land_hits(&mut s, ally, foe, 1);
    s.observe_damage_since(bitten, foe)
        .by_attack()
        .assert_in(Interval::data("and 12 at 27.4% resistance", 31..=32));
}

/// Live Dota 7.42a (`build 7029`): a Debuff Immune (BKB) enemy walking through an armed Sticky
/// Snare does NOT trigger or consume the snare; 3 seconds later a non-BKB enemy walking across
/// the same snare is still caught and rooted (`modifier_broodmother_sticky_snare_root`).
#[test]
fn sticky_snare_is_not_consumed_when_a_debuff_immune_hero_walks_across_it() {
    let (mut s, [brood, bkb_foe, plain_foe, ctrl_foe1, ctrl_foe2]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(18)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .at(arena_offset(400, -300))
            .item("item_black_king_bar")
            .item("item_heart")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(400, -400))
            .item("item_heart")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(-400, -300))
            .item("item_heart")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(-400, -400))
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: a non-BKB hero walking through a Sticky Snare at (-400, 0) triggers and consumes it
    // (closing after 2s) so ctrl_foe2 walking across 3.5s later is NOT rooted.
    s.hero(brood)
        .cast_vector(
            Ab::STICKY_SNARE,
            arena_offset(-400, 0),
            arena_offset(-200, 0),
        )
        .until_cast();
    s.hero(brood)
        .cast_vector(Ab::STICKY_SNARE, arena_offset(400, 0), arena_offset(600, 0))
        .until_cast();
    s.advance(2.3.s()); // arm both snares (2.0s formation_delay)

    s.hero(ctrl_foe1).move_to(arena_offset(-400, 300));
    s.advance(1.2.s());
    s.observe(ctrl_foe1).rooted.assert_true();
    s.advance(2.8.s()); // snare consumed & closed
    s.hero(ctrl_foe2).move_to(arena_offset(-400, 300));
    s.advance(2.2.s());
    s.observe(ctrl_foe2).rooted.assert_false();

    // Probe: bkb_foe pops BKB and walks across the armed snare at (400, 0).
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.hero(bkb_foe).move_to(arena_offset(400, 300));
    s.advance(2.0.s());
    s.observe(bkb_foe).rooted.assert_false();

    // Wait 3.0s (past the 2.0s snare close timer): on live Dota 7029 the snare was NOT consumed,
    // so plain_foe walking across (400, 0) is still rooted.
    s.advance(3.0.s());
    s.hero(plain_foe).move_to(arena_offset(400, 300));
    s.advance(1.5.s());
    s.observe(plain_foe).rooted.assert_true();
}

/// Live, the thread roots Lone Druid's Spirit Bear as it does a hero, and no other creep-hero.
#[test]
#[ignore = "pv3 RED: Spinner's Snare lets a Spirit Bear through"]
fn spinners_snare_catches_a_spirit_bear() {
    let (mut s, [brood, druid]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .level(18)
            .skills(&[(Ab::SPIN_WEB, 1)])
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LONE_DRUID)
            .east(700)
            .level(18)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).hold();
    s.hero(brood)
        .cast_vector(Ab::STICKY_SNARE, arena_east(300), arena_offset(300, 180))
        .until_cast();
    s.advance(2300.ms());
    s.unit(bear).at(arena_offset(300, 30)).hold();
    s.advance(200.ms());

    s.observe(bear).rooted.assert_true();
}
