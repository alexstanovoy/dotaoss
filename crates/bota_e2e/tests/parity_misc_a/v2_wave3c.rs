//! Causal, protocol-only migration of `parity_v2_wave3c` (60 tests).

use bota_core::{NeutralAbility, NeutralKind, WATER_BUBBLE_EFFECT, item_by_key};
use bota_proto::{
    AbilityId, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, ModifierSpec,
    RuneKind, StatusFlags, TalentSlot, Target, Team,
};
use bota_testkit::{
    ARENA_WEST, SeatHandle, SeatSpec, TestServer, east, master_key_for_neutral,
    master_key_for_neutrals, ms, offset, secs,
};

// ============================================================================
// Shard 01 (9 tests)
// ============================================================================

#[test]
fn axe_one_man_army_strength_fades_while_allied_hero_is_nearby() {
    let (mut s, [axe, lina, _sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item("item_platemail"),
            SeatSpec::radiant(HeroId::LINA).at(east(ARENA_WEST, -1500)),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 250)),
        ])
        .build();
    s.advance(secs(0.2));
    let alone = s.view(axe).attributes.strength;
    s.hero(lina).at(east(ARENA_WEST, -160));
    s.advance(secs(1.5));
    let halfway = s.view(axe).attributes.strength;
    s.advance(secs(2.0));
    let with_ally = s.view(axe).attributes.strength;
    assert_eq!(with_ally, Fixed::from_int(25));
    assert!(alone > with_ally && with_ally < halfway && halfway < alone);
}

#[test]
fn bane_fiends_grip_first_damage_occurs_on_cast_tick() {
    let (mut s, [bane, lina]) = TestServer::arena_duel_at(HeroId::BANE, HeroId::LINA, 250);
    s.hero(bane).level(18).max_abilities().refresh();
    let mark = s.checkpoint();
    s.hero(bane)
        .cast_on(AbilityId::FIENDS_GRIP, lina)
        .until_effect(lina, EffectId::BANE_FIENDS_GRIP);
    s.events_for(lina)
        .since(mark)
        .damaged(lina)
        .by(Inflictor::Ability(AbilityId::FIENDS_GRIP))
        .assert_any();
}

#[test]
fn ancient_apparition_bone_chill_stacks_expire_independently() {
    let (mut s, [aa, axe]) = TestServer::builder()
        .arena_defaults()
        .wtf(true)
        .seats([
            SeatSpec::radiant(HeroId::ANCIENT_APPARITION)
                .at(ARENA_WEST)
                .learn(AbilityId::CHILLING_TOUCH, 1),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 250)),
        ])
        .build();
    s.hero(aa)
        .cast_on(AbilityId::CHILLING_TOUCH, axe)
        .until_effect(axe, EffectId::BONE_CHILL_DEBUFF);
    s.hero(aa).stop();
    let first_at = s.game_time();
    s.advance(secs(2.0));
    s.hero(aa).cast_on(AbilityId::CHILLING_TOUCH, axe);
    s.wait_until(secs(1.5), "2 Bone Chill stacks", |s| {
        s.view(axe).effect_stacks(EffectId::BONE_CHILL_DEBUFF) == Some(2)
    });
    s.hero(aa).stop();
    let remaining = (first_at + secs(4.15)).saturating_sub(s.game_time());
    s.advance(remaining);
    assert_eq!(
        s.view(axe).effect_stacks(EffectId::BONE_CHILL_DEBUFF),
        Some(1)
    );
}

#[test]
fn arc_warden_runic_infusion_retains_half_attribute_after_rune_pickup() {
    let spot = bota_core::map_of(bota_core::DOTA_ID).rune_spots[0].at;
    let (mut s, [aw, _lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ARC_WARDEN).at(spot),
            SeatSpec::dire(HeroId::LINA).at(east(ARENA_WEST, 250)),
        ])
        .build();
    s.spawn_rune(RuneKind::Haste, spot);
    let rune_id = s
        .view_of(aw)
        .rune_of_kind(RuneKind::Haste)
        .expect("Haste rune")
        .id;
    let str0 = s.view(aw).attributes.strength;
    let mark = s.checkpoint();
    s.hero(aw).take(Target::Unit(rune_id));
    s.wait_until(secs(1.5), "Haste rune activated", |s| {
        s.events_for(aw)
            .since(mark)
            .find(|ev| {
                matches!(
                    ev,
                    EventKind::RuneActivated {
                        kind: RuneKind::Haste,
                        ..
                    }
                )
            })
            .is_some()
    });
    assert_eq!(
        s.view(aw).attributes.strength - str0,
        Fixed::from_ratio(3, 2)
    );
}

#[test]
fn berserkers_sabatons_slow_resistance_decreases_at_low_health() {
    let speed_at = |health: u8| -> Fixed {
        let (mut s, [lina, lich]) = TestServer::arena_duel_at(HeroId::LINA, HeroId::LICH, 250);
        s.hero(lina)
            .item("item_berserkers_sabatons")
            .use_item("item_berserkers_sabatons");
        s.hero(lich).learn(AbilityId::FROST_BLAST, 1);
        assert!(s.view(lina).has_status(StatusFlags::PHASED));
        s.hero(lina).set_pools(health, 100);
        s.hero(lich).cast_on(AbilityId::FROST_BLAST, lina);
        s.wait_until(secs(1.0), "Lina slowed", |s| {
            s.view(lina).has_status(StatusFlags::SLOWED)
        });
        s.view(lina).move_speed
    };
    assert!(speed_at(40) < speed_at(100));
}

#[test]
fn bane_nightmare_keeps_affecting_target_after_caster_death() {
    let (mut s, [bane, lina]) = TestServer::arena_duel_at(HeroId::BANE, HeroId::LINA, 250);
    s.hero(bane)
        .learn(AbilityId::NIGHTMARE, 1)
        .cast_on(AbilityId::NIGHTMARE, lina)
        .until_effect(lina, EffectId::BANE_NIGHTMARE);
    s.hero(bane).suicide();
    assert!(!s.is_alive(bane));
    assert!(s.view(lina).has_effect(EffectId::BANE_NIGHTMARE));
}

#[test]
fn abaddon_withering_mist_tracks_target_current_health_for_healing() {
    let salve_regen = |health: u8| -> Fixed {
        let (mut s, [ab, lina]) = TestServer::arena_duel_at(HeroId::ABADDON, HeroId::LINA, 100);
        s.hero(lina).item("item_flask");
        s.hero(ab)
            .attack(lina)
            .until_effect(lina, EffectId::WITHERING_MIST);
        s.hero(ab).stop();
        s.hero(lina)
            .set_pools(health, 100)
            .use_item_on("item_flask", lina);
        s.advance(ms(70));
        assert!(s.view(lina).has_effect(EffectId::WITHERING_MIST));
        s.view(lina).hp_regen
    };
    assert!(salve_regen(80) > salve_regen(25));
}

#[test]
fn kobold_foreman_prospecting_stops_granting_gold_while_broken() {
    let kobold_kind = bota_core::NEUTRALS
        .iter()
        .find(|n| n.unit == "npc_dota_neutral_kobold")
        .expect("Kobold Foreman")
        .kind;
    let (mut s, [lina, drow]) = TestServer::arena_duel_at(HeroId::LINA, HeroId::DROW_RANGER, 250);
    s.start_game();
    let foreman = s.spawn_demo_neutral_at(lina, kobold_kind, east(ARENA_WEST, 150));
    s.hero(lina)
        .item("item_helm_of_the_dominator")
        .use_item_on("item_helm_of_the_dominator", foreman);
    s.wait_until(secs(0.5), "Helm dominates Kobold", |s| {
        s.unit_view(foreman).team == Team::Radiant
    });
    s.apply_silver_edge_break_unit(drow, foreman);
    let measure_start = s.game_time();
    let before = s.player(lina).gold();
    s.advance(secs(3.0));
    assert!(s.unit_view(foreman).has_status(StatusFlags::BROKEN));
    let broken_gold = s.player(lina).gold() - before;

    // Baseline match with no Kobold, measured over the exact same 3.0s game-time window so passive
    // gold accumulator phase matches identically.
    let (mut sb, [lina_b, _drow_b]) =
        TestServer::arena_duel_at(HeroId::LINA, HeroId::DROW_RANGER, 250);
    sb.start_game();
    sb.wait_until(secs(5.0), "align measurement window", |srv| {
        srv.game_time() >= measure_start
    });
    let before_b = sb.player(lina_b).gold();
    sb.advance(secs(3.0));
    let baseline_gold = sb.player(lina_b).gold() - before_b;

    // Passive gold rate in early game is identical across both 3.0s windows; Prospecting (+20 GPM)
    // would add +1 gold if active.
    assert_eq!(broken_gold, baseline_gold);
}

#[test]
fn berserkers_sabatons_mordiggians_oath_speeds_turning() {
    let turn_angle = |active: bool| -> u16 {
        let (mut s, [sven, _lina]) = TestServer::arena_duel_at(HeroId::SVEN, HeroId::LINA, 900);
        s.hero(sven)
            .item("item_berserkers_sabatons")
            .face_toward(east(ARENA_WEST, 700));
        if active {
            s.hero(sven).use_item("item_berserkers_sabatons");
            assert!(s.view(sven).has_status(StatusFlags::PHASED));
        }
        let start = s.view(sven).facing;
        let behind = east(s.view(sven).pos, -400);
        s.hero(sven).move_to(behind);
        s.advance(ms(40));
        bota_core::facing_gap(start, s.view(sven).facing)
    };
    assert!(turn_angle(true) > turn_angle(false));
}

// ============================================================================
// Shard 02 (3 tests)
// ============================================================================

fn persuade_neutral(
    s: &mut TestServer,
    chen: SeatHandle,
    kind: NeutralKind,
) -> bota_testkit::UnitHandle {
    s.hero(chen).level(6).learn(AbilityId::HOLY_PERSUASION, 1);
    let unit = s.spawn_demo_neutral_at(chen, kind, east(ARENA_WEST, 90));
    s.hero(chen)
        .cast_on(AbilityId::HOLY_PERSUASION, unit)
        .until_cast();
    s.wait_until(secs(1.0), "Holy Persuasion converts neutral", |s| {
        s.unit_view(unit).team == Team::Radiant
    });
    s.unit(unit).stop();
    unit
}

#[test]
fn chen_persuaded_harpy_scout_take_off_grants_flying_movement() {
    let (mut s, [chen, _sven]) = TestServer::arena_duel_at(HeroId::CHEN, HeroId::SVEN, 380);
    let scout = persuade_neutral(&mut s, chen, NeutralKind::HarpyScout);
    let take_off = NeutralAbility::TakeOff.id();
    s.unit(scout).cast(take_off).until_cast();
    s.advance(secs(1.0));
    assert!(s.unit_view(scout).has_status(StatusFlags::FLYING_MOVEMENT));
}

#[test]
fn chen_persuaded_harpy_scout_take_off_spends_mana_over_time() {
    let (mut s, [chen, _sven]) = TestServer::arena_duel_at(HeroId::CHEN, HeroId::SVEN, 380);
    let scout = persuade_neutral(&mut s, chen, NeutralKind::HarpyScout);
    let take_off = NeutralAbility::TakeOff.id();
    s.unit(scout).cast(take_off).until_cast();
    s.advance(secs(1.0));
    let mp0 = s.unit_view(scout).mana;
    s.advance(secs(2.0));
    assert!(s.unit_view(scout).mana < mp0);
}

#[test]
fn brewmaster_late_ignited_cinder_brew_compresses_all_eight_burn_ticks_into_remaining_duration() {
    let (mut s, [brew, _sven]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::SVEN, 1500);
    s.hero(brew)
        .learn(AbilityId::CINDER_BREW, 1)
        .learn(AbilityId::THUNDER_CLAP, 1);
    let at = east(ARENA_WEST, 220);
    let wildkin = s.spawn_demo_neutral_at(brew, NeutralKind::EnragedWildkin, at);
    assert_eq!(s.unit_view(wildkin).magic_resist, Fixed::ZERO);

    s.hero(brew).cast_on(AbilityId::CINDER_BREW, at);
    s.wait_until(secs(1.0), "Wildkin doused by Cinder Brew", |s| {
        s.unit_view(wildkin).has_effect(EffectId::CINDER_BREW)
    });
    s.advance(secs(2.5));
    let mark = s.checkpoint();
    s.hero(brew).cast(AbilityId::THUNDER_CLAP).until_cast();
    s.advance(secs(6.5));
    let q = s
        .events_for(brew)
        .since(mark)
        .damaged_unit(wildkin.id())
        .by(Inflictor::Ability(AbilityId::CINDER_BREW))
        .kind(DamageKind::Magical);
    let amounts = q.amounts();
    let times = q.times();
    assert_eq!(amounts, [10; 8]);
    assert!(
        times.windows(2).all(|w| {
            let dt = w[1].saturating_sub(w[0]);
            dt >= ms(520) && dt <= ms(780)
        }),
        "times={times:?}"
    );
}

// ============================================================================
// Shard 03 (7 tests)
// ============================================================================

#[test]
fn death_prophet_spirit_siphon_resumes_damage_after_self_cyclone() {
    let (mut s, [dp, axe]) = TestServer::arena_duel_at(HeroId::DEATH_PROPHET, HeroId::AXE, 200);
    s.hero(dp).learn(AbilityId::SPIRIT_SIPHON, 1);
    s.hero(axe).item(ItemId::CYCLONE);
    let siphon = Inflictor::Ability(AbilityId::SPIRIT_SIPHON);
    let m1 = s.checkpoint();
    s.hero(dp).cast_on(AbilityId::SPIRIT_SIPHON, axe);
    s.wait_until(secs(1.0), "Spirit Siphon damages Axe before Cyclone", |s| {
        s.events_for(axe).since(m1).damaged(axe).by(siphon).any()
    });
    s.hero(axe).use_item_on(ItemId::CYCLONE, axe);
    s.wait_until(secs(0.5), "Axe cycloned", |s| {
        s.view(axe).has_status(StatusFlags::INVULNERABLE)
    });
    s.wait_until(secs(3.0), "Axe lands from Cyclone", |s| {
        !s.view(axe).has_status(StatusFlags::INVULNERABLE)
    });
    let m2 = s.checkpoint();
    s.advance(secs(0.6));
    s.events_for(axe)
        .since(m2)
        .damaged(axe)
        .by(siphon)
        .assert_any();
}

#[test]
fn dark_willow_terrorize_already_in_flight_survives_caster_death() {
    let (mut s, [dw, axe]) = TestServer::arena_duel_at(HeroId::DARK_WILLOW, HeroId::AXE, 750);
    s.hero(dw).level(6).learn(AbilityId::TERRORIZE, 1);
    let pos = s.view(axe).pos;
    s.hero(dw).cast_on(AbilityId::TERRORIZE, pos).until_cast();
    assert!(!s.view(axe).has_effect(EffectId::DARK_WILLOW_FEAR));
    s.hero(dw).suicide();
    assert!(!s.is_alive(dw));
    s.wait_for_effect(axe, EffectId::DARK_WILLOW_FEAR, secs(1.5));
}

#[test]
fn caduceus_does_not_damage_a_target_that_disjoints_magic_missile() {
    let (mut s, [vs, jugg]) =
        TestServer::arena_duel_at(HeroId::VENGEFUL_SPIRIT, HeroId::JUGGERNAUT, 500);
    s.hero(vs)
        .learn(AbilityId::MAGIC_MISSILE, 1)
        .item(ItemId::CADUCEUS);
    s.hero(jugg).item(ItemId::MANTA);
    let mark = s.checkpoint();
    s.hero(vs)
        .cast_on(AbilityId::MAGIC_MISSILE, jugg)
        .until_launched();
    s.hero(jugg).use_item(ItemId::MANTA);
    s.advance(secs(1.0));
    s.events_for(jugg)
        .since(mark)
        .damaged(jugg)
        .by(Inflictor::Ability(AbilityId::MAGIC_MISSILE))
        .assert_none();
    s.events_for(jugg)
        .since(mark)
        .damaged(jugg)
        .by(Inflictor::Item(ItemId::CADUCEUS))
        .assert_none();
}

#[test]
fn doom_lvl_pain_still_detonates_after_doom_dies() {
    let (mut s, [doom, axe]) = TestServer::arena_duel_at(HeroId::DOOM_BRINGER, HeroId::AXE, 90);
    s.hero(doom)
        .attack(axe)
        .until_effect(axe, EffectId::LVL_PAIN_DEBUFF);
    let mark = s.checkpoint();
    s.hero(doom).suicide();
    s.wait_until(secs(3.5), "Lvl? Pain detonates after Doom dies", |s| {
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by(Inflictor::Ability(AbilityId::LVL_PAIN))
            .any()
    });
}

#[test]
fn crippling_crossbow_slow_fades_before_the_debuff_expires() {
    let key = master_key_for_neutral(0, HeroId::AXE, 7, 2, "item_crippling_crossbow", None, false);
    let (mut s, [axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seed(7)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 200)),
        ])
        .build();
    let crossbow = item_by_key("item_crippling_crossbow").expect("crossbow");
    s.hero(axe)
        .craft_neutral_item(2, "item_crippling_crossbow", None, false);
    let has_hobble = |s: &TestServer| {
        s.view(sven)
            .effects
            .iter()
            .any(|e| e.inflictor == Some(Inflictor::Item(crossbow)))
    };
    let normal = s.view(sven).move_speed;
    s.hero(axe).use_neutral_on(sven);
    s.wait_until(secs(0.6), "Hobble lands on Sven", has_hobble);
    let early = s.view(sven).move_speed;
    assert!(early < normal);
    s.advance(secs(2.2));
    assert!(has_hobble(&s));
    assert!(s.view(sven).move_speed > early);
}

#[test]
fn crellas_crozier_accumulates_movement_speed_stolen_from_sven() {
    let (mut s, [axe, _sven]) = TestServer::arena_duel_at(HeroId::AXE, HeroId::SVEN, 200);
    s.hero(axe).item("item_crellas_crozier");
    assert_eq!(s.view(axe).move_speed, Fixed::from_int(315));
    s.hero(axe).use_item("item_crellas_crozier");
    s.advance(ms(170));
    let first = s.view(axe).move_speed;
    assert!((first - Fixed::from_ratio(3339, 10)).abs() < Fixed::from_ratio(1, 1000));
    s.advance(secs(1.0));
    let second = s.view(axe).move_speed;
    assert!((second - Fixed::from_ratio(3528, 10)).abs() < Fixed::from_ratio(1, 1000));
}

#[test]
fn crimson_guard_block_tracks_the_casters_max_health_after_activation() {
    let opening_hit = |gain_health: bool| -> i32 {
        let (mut s, [lina, axe, sven]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::LINA)
                    .at(ARENA_WEST)
                    .item("item_crimson_guard"),
                SeatSpec::radiant(HeroId::AXE).at(east(ARENA_WEST, 200)),
                SeatSpec::dire(HeroId::SVEN)
                    .at(offset(ARENA_WEST, 200, 75))
                    .item(ItemId::RAPIER),
            ])
            .build();
        let crimson = item_by_key("item_crimson_guard").expect("crimson");
        s.hero(lina).use_item("item_crimson_guard");
        s.wait_until(secs(0.3), "Axe receives Guard", |s| {
            s.view(axe)
                .effects
                .iter()
                .any(|e| e.inflictor == Some(Inflictor::Item(crimson)))
        });
        let hp0 = s.view(lina).max_hp;
        if gain_health {
            s.hero(lina).item(ItemId::HEART);
            assert!(s.view(lina).max_hp > hp0);
        }
        let mark = s.checkpoint();
        s.hero(sven).attack(axe).until_hit();
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by_source_seat(sven)
            .kind(DamageKind::Physical)
            .amounts()[0]
    };
    assert!(opening_hit(true) < opening_hit(false));
}

// ============================================================================
// Shard 04 (1 test)
// ============================================================================

#[test]
fn enigma_malefice_shard_summons_an_eidolon_when_afflicted_hero_dies() {
    let (mut s, [enigma, axe]) = TestServer::arena_duel_at(HeroId::ENIGMA, HeroId::AXE, 250);
    s.hero(enigma)
        .learn(AbilityId::MALEFICE, 1)
        .shard()
        .cast_on(AbilityId::MALEFICE, axe);
    s.wait_until(secs(1.0), "first Shard Eidolon spawns", |s| {
        !s.summons_of(enigma).is_empty()
    });
    assert!(s.view(axe).has_effect(EffectId::ENIGMA_MALEFICE));
    let before = s.summons_of(enigma).len();
    s.hero(enigma).destroy(axe);
    s.advance(ms(70));
    assert_eq!(s.summons_of(enigma).len(), before + 1);
}

// ============================================================================
// Shard 05 (4 tests)
// ============================================================================

#[test]
fn mystical_reduces_diffusal_blade_mana_burn() {
    let mystical = item_by_key("item_enhancement_mystical").expect("mystical");
    let measure_burn = |artifact: &str, ench: Option<ItemId>| -> i32 {
        // Dazzle (Universal) can roll both Mystical and Alert enchantments at Tier 3.
        let key = master_key_for_neutral(1, HeroId::DAZZLE, 7, 3, artifact, ench, false);
        let (mut s, [sven, dazzle]) = TestServer::builder()
            .arena_defaults()
            .seed(7)
            .master_key(key)
            .seats([
                SeatSpec::radiant(HeroId::SVEN)
                    .at(ARENA_WEST)
                    .item("item_diffusal_blade")
                    .item("item_hyperstone")
                    .item("item_hyperstone"),
                SeatSpec::dire(HeroId::DAZZLE).at(east(ARENA_WEST, 100)),
            ])
            .build();
        s.hero(sven).hold();
        s.hero(dazzle)
            .hold()
            .craft_neutral_item(3, artifact, ench, false)
            .refresh();
        let before = s.view(dazzle).mana;
        assert_eq!(before, s.view(dazzle).max_mana);
        // Land 3 quick attacks (Diffusal burns 40 raw/hit -> 120 raw vs 102 with 15% vs 100.2 with 16.5% Bauble).
        for _ in 0..3 {
            s.hero(sven).attack(dazzle).until_hit();
        }
        s.hero(sven).stop();
        before - s.view(dazzle).mana
    };
    let alert = item_by_key("item_enhancement_alert").expect("alert");
    let bauble_mystical = measure_burn("item_enchanters_bauble", Some(mystical));
    let plain_mystical = measure_burn("item_vile_phial", Some(mystical));
    let no_mystical = measure_burn("item_vile_phial", Some(alert));
    assert!(
        bauble_mystical < plain_mystical && plain_mystical < no_mystical,
        "bauble+mystical={bauble_mystical}, plain+mystical={plain_mystical}, none={no_mystical}"
    );
}

#[test]
fn jakiro_ice_path_releases_late_arrivals_when_the_path_expires() {
    let (mut s, [jakiro, axe]) = TestServer::arena_duel_at(HeroId::JAKIRO, HeroId::AXE, 3000);
    s.hero(jakiro)
        .learn(AbilityId::ICE_PATH, 1)
        .face_toward(east(ARENA_WEST, 800))
        .cast_on(AbilityId::ICE_PATH, east(ARENA_WEST, 800))
        .until_cast();
    // Rank-1 Ice Path has 0.5s delay + 3.0s duration; teleport Axe in at 3.0s (0.5s left).
    s.advance(secs(3.0));
    s.hero(axe).at(east(ARENA_WEST, 240));
    s.wait_for_effect(axe, EffectId::ICE_PATH_STUN, secs(0.3));
    // Path expires ~0.5s later; stun must terminate with the path instead of lasting full 1.6s.
    s.advance(secs(0.6));
    assert!(!s.view(axe).has_effect(EffectId::ICE_PATH_STUN));
}

#[test]
fn hoodwink_decoy_does_not_counter_trigger_on_shivas_guard_area_damage() {
    let (mut s, [hw, lina]) = TestServer::arena_duel_at(HeroId::HOODWINK, HeroId::LINA, 450);
    s.hero(hw)
        .level(18)
        .max_abilities()
        .refresh()
        .item("item_ultimate_scepter")
        .item("item_heavens_halberd");
    s.hero(lina).item("item_shivas_guard");
    s.hero(hw)
        .use_item_on("item_heavens_halberd", lina)
        .until_completed();
    assert!(s.view(lina).has_status(StatusFlags::DISARMED));
    s.hero(hw).cast(AbilityId::HOODWINK_DECOY);
    s.wait_until(secs(1.0), "Decoy illusion spawns", |s| {
        !s.illusions_of(hw).is_empty()
    });
    let decoy = s.illusions_of(hw)[0];
    let hp0 = s.unit_view(decoy).hp;
    let shivas = item_by_key("item_shivas_guard").expect("shivas");
    let mark = s.checkpoint();
    s.hero(lina).use_item("item_shivas_guard");
    s.wait_until(secs(2.0), "Shiva's damages Decoy", |s| {
        s.events_for(hw)
            .since(mark)
            .damaged_unit(decoy.id())
            .by(Inflictor::Item(shivas))
            .positive()
            .any()
    });
    let dmg = s
        .events_for(hw)
        .since(mark)
        .damaged_unit(decoy.id())
        .by(Inflictor::Item(shivas))
        .amounts()[0];
    assert!(dmg < hp0);
    assert!(
        s.try_unit_view(decoy).is_some(),
        "Shiva's AoE damage must leave Decoy alive without counter-Bushwhack"
    );
}

#[test]
fn juggernaut_healing_ward_adds_percentage_health_regeneration_to_allied_heroes() {
    let (mut s, [jugg, sven, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::JUGGERNAUT)
                .at(ARENA_WEST)
                .learn(AbilityId::HEALING_WARD, 1),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, 220)),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 900)),
        ])
        .build();
    let regen0 = s.view(sven).hp_regen;
    let ward_regen = Fixed::from_ratio(s.view(sven).max_hp * 2, 100);
    let __v1 = s.view(sven).pos;
    s.hero(jugg)
        .cast_on(AbilityId::HEALING_WARD, __v1)
        .until_effect(sven, EffectId::HEALING_WARD_HEAL);
    let gained = s.view(sven).hp_regen - regen0;
    assert!((gained - ward_regen).abs() < Fixed::from_ratio(1, 1000));
}

// ============================================================================
// Shard 08 (2 tests)
// ============================================================================

#[test]
fn naga_song_of_the_siren_keeps_in_range_enemies_asleep_during_aura_linger() {
    let (mut s, [naga, axe]) = TestServer::arena_duel_at(HeroId::NAGA_SIREN, HeroId::AXE, 320);
    s.hero(naga)
        .level(18)
        .max_abilities()
        .refresh()
        .cast(AbilityId::SONG_OF_THE_SIREN)
        .until_effect(axe, EffectId::SONG_OF_THE_SIREN);
    assert!(s.view(naga).has_effect(EffectId::SONG_OF_THE_SIREN_AURA));
    s.wait_for_effect_end(naga, EffectId::SONG_OF_THE_SIREN_AURA, secs(8.0));
    assert!(s.view(axe).has_effect(EffectId::SONG_OF_THE_SIREN));
    s.advance(secs(0.45));
    assert!(!s.view(axe).has_effect(EffectId::SONG_OF_THE_SIREN));
}

#[test]
fn muerta_supernatural_loses_half_its_stacks_on_death() {
    let (mut s, [muerta, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MUERTA).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 225)),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 325)),
        ])
        .build();
    s.hero(axe).suicide();
    s.hero(sven).suicide();
    assert_eq!(
        s.view(muerta).effect_stacks(EffectId::SUPERNATURAL_STACKS),
        Some(2)
    );
    s.hero(muerta).suicide().respawn();
    assert_eq!(
        s.view(muerta).effect_stacks(EffectId::SUPERNATURAL_STACKS),
        Some(1)
    );
}

// ============================================================================
// Shard 09 (1 test)
// ============================================================================

#[test]
fn oracle_false_promise_settles_damage_after_astral_imprisonment_ends() {
    let (mut s, [oracle, od]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ORACLE)
                .at(ARENA_WEST)
                .level(13)
                .max_abilities()
                .refresh(),
            SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                .at(east(ARENA_WEST, 170))
                .level(13)
                .max_abilities()
                .refresh(),
        ])
        .build();
    s.hero(oracle)
        .cast_on(AbilityId::FALSE_PROMISE, od)
        .until_effect(od, EffectId::ORACLE_FALSE_PROMISE);
    let hp = s.view(od).hp;
    s.hero(od).damage(300, DamageKind::Pure);
    assert_eq!(s.view(od).hp, hp);
    let left = s
        .view(od)
        .effect_remaining(EffectId::ORACLE_FALSE_PROMISE)
        .expect("False Promise remaining");
    s.advance(left.saturating_sub(secs(0.9)));
    s.hero(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, od)
        .until_effect(od, EffectId::ASTRAL_IMPRISONMENT_PRISON);
    s.wait_for_effect_end(od, EffectId::ORACLE_FALSE_PROMISE, secs(1.5));
    let hp_banished = s.view(od).hp;
    s.wait_for_effect_end(od, EffectId::ASTRAL_IMPRISONMENT_PRISON, secs(5.0));
    s.advance(ms(100));
    let hp_released = s.view(od).hp;
    assert!(hp_banished == hp && hp_released <= hp - 100);
}

// ============================================================================
// Shard 10 (4 tests)
// ============================================================================

#[test]
fn pugna_scepter_life_drain_keeps_both_enemy_links_active() {
    let (mut s, [pugna, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .item("item_ultimate_scepter")
                .learn(AbilityId::LIFE_DRAIN, 1),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 310)),
            SeatSpec::dire(HeroId::SVEN).at(offset(ARENA_WEST, 310, 150)),
        ])
        .build();
    let drain = Inflictor::Ability(AbilityId::LIFE_DRAIN);
    s.hero(pugna).cast_on(AbilityId::LIFE_DRAIN, axe);
    s.wait_until(secs(1.0), "first Life Drain ticks on Axe", |s| {
        s.events_for(axe).damaged(axe).by(drain).positive().any()
    });
    let mark = s.checkpoint();
    s.hero(pugna).cast_on(AbilityId::LIFE_DRAIN, sven);
    s.advance(secs(1.0));
    let axe_hits = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(drain)
        .positive()
        .count();
    let sven_hits = s
        .events_for(sven)
        .since(mark)
        .damaged(sven)
        .by(drain)
        .positive()
        .count();
    assert!(sven_hits >= 2 && axe_hits >= 2 && s.view(axe).has_effect(EffectId::PUGNA_LIFE_DRAIN));
}

#[test]
fn phase_boots_increase_melee_turn_rate_while_active() {
    let measure = |active: bool| -> u16 {
        let (mut s, [pudge, _axe]) = TestServer::arena_duel_at(HeroId::PUDGE, HeroId::AXE, 1600);
        s.hero(pudge)
            .item("item_phase_boots")
            .face_toward(east(ARENA_WEST, 600));
        if active {
            s.hero(pudge).use_item("item_phase_boots");
            assert!(s.view(pudge).has_effect(EffectId::PHASED));
        }
        let old = s.view(pudge).facing;
        let behind = east(s.view(pudge).pos, -600);
        s.hero(pudge).move_to(behind);
        s.advance(ms(70));
        bota_core::facing_gap(s.view(pudge).facing, old)
    };
    let normal = measure(false);
    let active = measure(true);
    assert!(normal > 0 && normal < 32_768 && active > normal);
}

#[test]
fn dormant_curio_partisans_brand_preserves_fractional_spell_amplification() {
    let vital = item_by_key("item_enhancement_vital").expect("vital");
    let key = master_key_for_neutral(
        0,
        HeroId::BANE,
        7,
        2,
        "item_partisans_brand",
        Some(vital),
        true,
    );
    let (mut s, [bane, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(7)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::BANE)
                .at(ARENA_WEST)
                .level(25)
                .max_abilities()
                .talent(TalentSlot(7)),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 450)),
        ])
        .build();
    s.hero(bane)
        .craft_neutral_item(2, "item_partisans_brand", Some(vital), true);
    let mark = s.checkpoint();
    s.hero(bane).cast_on(AbilityId::BRAIN_SAP, axe).until_hit();
    let dmg = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::BRAIN_SAP))
        .amounts()[0];
    assert_eq!(dmg, 628);
}

#[test]
fn lotus_orb_reflects_life_drain_as_a_sustained_link() {
    let (mut s, [pugna, axe]) = TestServer::arena_duel_at(HeroId::PUGNA, HeroId::AXE, 330);
    s.hero(pugna).learn(AbilityId::LIFE_DRAIN, 1);
    s.hero(axe)
        .item("item_lotus_orb")
        .use_item_on("item_lotus_orb", axe);
    let drain = Inflictor::Ability(AbilityId::LIFE_DRAIN);
    s.hero(pugna).cast_on(AbilityId::LIFE_DRAIN, axe);
    s.advance(secs(1.0));
    assert!(s.events_for(axe).damaged(axe).by(drain).positive().count() >= 2);
    let mark = s.checkpoint();
    s.hero(pugna).stop();
    s.advance(secs(0.6));
    let axe_for_pugna = s.entity_of(pugna, axe).expect("Pugna sees Axe");
    let reflected = s
        .view(pugna)
        .effects
        .iter()
        .any(|e| e.id == EffectId::PUGNA_LIFE_DRAIN && e.caster == Some(axe_for_pugna));
    let extra = s
        .events_for(pugna)
        .since(mark)
        .damaged(pugna)
        .by(drain)
        .positive()
        .count();
    assert!(reflected && extra >= 1);
}

// ============================================================================
// Shard 11 (4 tests)
// ============================================================================

#[test]
fn water_bubble_still_heals_allies_when_dispelled_early() {
    let (mut s, [axe, sd]) = TestServer::arena_duel_at(HeroId::AXE, HeroId::SHADOW_DEMON, 400);
    s.hero(sd).level(6).learn(AbilityId::DEMONIC_PURGE, 1);
    let frog = s.spawn_demo_neutral_at(axe, NeutralKind::GrownFrogMage, east(ARENA_WEST, 120));
    s.hero(axe)
        .item("item_helm_of_the_dominator")
        .use_item_on("item_helm_of_the_dominator", frog);
    s.wait_until(secs(0.5), "Helm dominates Marshmage", |s| {
        s.unit_view(frog).team == Team::Radiant
    });
    s.hero(axe).set_pools(40, 100);
    let bubble = NeutralAbility::WaterBubbleMedium.entry().def.id;
    s.unit(frog)
        .cast_on(bubble, axe)
        .until_effect(axe, WATER_BUBBLE_EFFECT);
    let hp_before = s.view(axe).hp;
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, axe)
        .until_cast();
    s.wait_for_effect_end(axe, WATER_BUBBLE_EFFECT, secs(0.8));
    assert!(s.view(axe).hp >= hp_before + 50);
}

#[test]
fn rubick_telekinesis_still_lands_and_stuns_when_shortened_by_status_resistance() {
    let (mut s, [rubick, axe, pudge]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::RUBICK)
                .at(ARENA_WEST)
                .learn(AbilityId::TELEKINESIS, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(east(ARENA_WEST, 300))
                .item("item_sange_and_yasha"),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 380)),
        ])
        .build();
    s.hero(axe).hold();
    s.hero(pudge).hold();
    let axe_start = s.view(axe).pos;
    s.hero(rubick)
        .cast_on(AbilityId::TELEKINESIS, axe)
        .until_effect(axe, EffectId::TELEKINESIS);
    s.wait_until(secs(0.5), "Telekinesis Land ready on bar", |s| {
        s.view(rubick)
            .try_ability(AbilityId::TELEKINESIS_LAND)
            .is_some()
    });
    s.hero(rubick)
        .cast_on(AbilityId::TELEKINESIS_LAND, east(axe_start, 120));
    s.wait_for_effect(pudge, EffectId::TELEKINESIS_STUN, secs(3.0));
    assert_ne!(s.view(axe).pos, axe_start);
}

#[test]
fn shadow_demon_disseminate_duration_pauses_during_disruption() {
    let (mut s, [sd, axe]) = TestServer::arena_duel_at(HeroId::SHADOW_DEMON, HeroId::AXE, 300);
    s.hero(sd)
        .learn(AbilityId::DISRUPTION, 1)
        .learn(AbilityId::DISSEMINATE, 1)
        .cast_on(AbilityId::DISSEMINATE, axe)
        .until_effect(axe, EffectId::SHADOW_DEMON_DISSEMINATE);
    s.hero(sd).cast_on(AbilityId::DISRUPTION, axe);
    s.advance(secs(6.5));
    assert!(s.view(axe).has_effect(EffectId::SHADOW_DEMON_DISSEMINATE));
}

#[test]
fn wraith_king_wraith_delay_reduces_respawn_timer_by_wraith_duration() {
    let measure_respawn = |hero: HeroId| -> std::time::Duration {
        let (mut s, [victim, lina]) = TestServer::arena_duel_at(hero, HeroId::LINA, 300);
        s.hero(victim).level(10).set_pools(1, 100);
        s.hero(lina)
            .level(6)
            .learn(AbilityId::LAGUNA_BLADE, 1)
            .cast_on(AbilityId::LAGUNA_BLADE, victim);
        s.wait_until(secs(6.0), "victim enters respawn", |s| {
            s.player(victim).respawn_remaining() > secs(0.0)
        });
        s.player(victim).respawn_remaining()
    };
    let plain = measure_respawn(HeroId::AXE);
    let wk = measure_respawn(HeroId::WRAITH_KING);
    assert!(wk + secs(3.0) <= plain, "plain={plain:?}, wk={wk:?}");
}

// ============================================================================
// Shard 12 (7 tests)
// ============================================================================

#[test]
fn slardar_guardian_sprint_slow_resistance_fades_after_the_initial_burst() {
    let (mut s, [slardar, sniper]) =
        TestServer::arena_duel_at(HeroId::SLARDAR, HeroId::SNIPER, 250);
    s.hero(slardar).level(18).max_abilities().refresh().hold();
    s.hero(sniper)
        .level(7)
        .learn(AbilityId::SHRAPNEL, 4)
        .hold()
        .cast_on(AbilityId::SHRAPNEL, ARENA_WEST)
        .until_cast();
    s.wait_for_effect(slardar, EffectId::SHRAPNEL_SLOW, secs(2.0));
    s.hero(slardar).cast(AbilityId::GUARDIAN_SPRINT);
    s.advance(secs(1.7));
    let unslowed = s.view(slardar).move_speed;
    s.advance(secs(1.3));
    assert!(s.view(slardar).has_effect(EffectId::SLARDAR_SPRINT));
    let midway = s.view(slardar).move_speed;
    s.advance(secs(1.7));
    assert!(s.view(slardar).has_effect(EffectId::SLARDAR_SPRINT));
    let later = s.view(slardar).move_speed;
    assert!(midway > later && midway < unslowed);
}

#[test]
fn sniper_assassinate_refreshes_after_dagon_kills_a_different_enemy_hero() {
    let (mut s, [sniper, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh()
                .item("item_dagon"),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 550)),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 280)),
        ])
        .build();
    s.hero(sniper)
        .cast_on(AbilityId::ASSASSINATE, axe)
        .until_hit();
    assert!(s.is_alive(axe));
    assert!(
        s.view(sniper)
            .ability_cooldown_remaining(AbilityId::ASSASSINATE)
            > secs(0.0)
    );
    s.hero(sven).set_pools(10, 100);
    s.hero(sniper)
        .use_item_on("item_dagon", sven)
        .until_death_of(sven);
    assert_eq!(
        s.view(sniper)
            .ability_cooldown_remaining(AbilityId::ASSASSINATE),
        secs(0.0)
    );
}

#[test]
fn skywrath_shield_of_the_scion_keeps_each_arcane_bolt_barrier_on_its_own_timer() {
    let (mut s, [sky, axe]) = TestServer::arena_duel_at(HeroId::SKYWRATH_MAGE, HeroId::AXE, 250);
    s.hero(sky).level(18).max_abilities().refresh();
    let barrier =
        |s: &TestServer| -> u32 { s.view(sky).barriers.iter().map(|b| b.remaining).sum() };
    s.hero(sky).cast_on(AbilityId::ARCANE_BOLT, axe).until_hit();
    let one_stack = barrier(&s);
    assert!(one_stack > 0);
    s.advance(secs(2.8));
    s.hero(sky)
        .refresh()
        .cast_on(AbilityId::ARCANE_BOLT, axe)
        .until_hit();
    s.advance(secs(7.2));
    assert_eq!(barrier(&s), one_stack);
}

#[test]
fn spirit_breaker_empowering_haste_gains_a_stack_from_abyssal_blade_stun() {
    let (mut s, [sb, axe]) = TestServer::arena_duel_at(HeroId::SPIRIT_BREAKER, HeroId::AXE, 105);
    s.hero(sb)
        .item("item_abyssal_blade")
        .use_item_on("item_abyssal_blade", axe);
    s.wait_until(secs(0.4), "Abyssal stuns Axe", |s| {
        s.view(axe).has_status(StatusFlags::STUNNED)
    });
    assert!(s.view(sb).has_effect(EffectId::BULL_RUSH));
}

#[test]
fn snapfire_mortimer_kisses_waits_half_a_second_before_its_first_burn_tick() {
    let (mut s, [snap, axe]) = TestServer::arena_duel_at(HeroId::SNAPFIRE, HeroId::AXE, 850);
    s.hero(snap).level(18).max_abilities().refresh();
    s.hero(axe).level(18).refresh();
    let kiss = Inflictor::Ability(AbilityId::MORTIMER_KISSES);
    let mark = s.checkpoint();
    let __v1 = s.view(axe).pos;
    s.hero(snap).cast_on(AbilityId::MORTIMER_KISSES, __v1);
    s.wait_until(secs(3.2), "first Mortimer glob impacts Axe", |s| {
        s.events_for(snap).since(mark).damaged(axe).by(kiss).any()
    });
    let first = s
        .events_for(snap)
        .since(mark)
        .damaged(axe)
        .by(kiss)
        .amounts();
    s.hero(snap).stop();
    s.advance(ms(330));
    let after = s
        .events_for(snap)
        .since(mark)
        .damaged(axe)
        .by(kiss)
        .amounts();
    assert_eq!(after, [*first.iter().max().expect("impact")]);
}

#[test]
fn storm_spirit_galvanized_keeps_earned_mana_regen_when_silver_edge_breaks_him() {
    let (mut s, [storm, _axe]) = TestServer::arena_duel_at(HeroId::STORM_SPIRIT, HeroId::AXE, 110);
    let baseline = s.view(storm).mana_regen;
    s.hero(storm).level(3);
    let earned = s.view(storm).mana_regen;
    assert!(earned > baseline);
    s.apply_silver_edge_break(storm);
    assert_eq!(s.view(storm).mana_regen, earned);
}

#[test]
fn storm_spirit_galvanized_adds_exactly_point_three_five_mana_regen_for_one_kill() {
    let (mut s, [storm, axe]) = TestServer::arena_duel_at(HeroId::STORM_SPIRIT, HeroId::AXE, 250);
    s.hero(storm).item("item_dagon");
    s.hero(axe).set_pools(10, 100);
    let level0 = s.view(storm).level;
    let baseline = s.view(storm).mana_regen;
    s.hero(storm)
        .use_item_on("item_dagon", axe)
        .until_death_of(axe);
    assert_eq!(s.view(storm).level, level0);
    let delta = s.view(storm).mana_regen - baseline;
    assert!((delta - Fixed::from_ratio(35, 100)).abs() < Fixed::from_ratio(1, 1000));
}

// ============================================================================
// Shard 13 (2 tests)
// ============================================================================

#[test]
fn skypiercer_riposte_stops_accelerating_next_to_an_invisible_clinkz() {
    let (mut s, [sven, clinkz]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .item("item_skypiercer"),
            SeatSpec::dire(HeroId::CLINKZ)
                .at(east(ARENA_WEST, 250))
                .item("item_invis_sword"),
        ])
        .build();
    s.hero(sven)
        .use_item_on("item_skypiercer", clinkz)
        .until_cast();
    let cd0 = s.view(sven).item_cooldown("item_skypiercer");
    assert!(cd0 > secs(3.0));
    s.advance(secs(0.6));
    let vis_drop = cd0.saturating_sub(s.view(sven).item_cooldown("item_skypiercer"));
    // 2.25x acceleration: 0.6s wall-time drops cooldown by ~1.35s.
    assert!(vis_drop >= secs(1.2), "vis_drop={vis_drop:?}");

    s.hero(clinkz).use_item("item_invis_sword");
    s.wait_until(secs(1.0), "Clinkz invisible & undetected", |s| {
        s.view(clinkz).has_status(StatusFlags::INVISIBLE) && s.entity_of(sven, clinkz).is_none()
    });
    let cd1 = s.view(sven).item_cooldown("item_skypiercer");
    s.advance(secs(1.0));
    let invis_drop = cd1.saturating_sub(s.view(sven).item_cooldown("item_skypiercer"));
    assert!(
        invis_drop >= ms(950) && invis_drop <= ms(1100),
        "invis_drop={invis_drop:?}"
    );
}

#[test]
fn skypiercer_can_disarm_again_after_its_accelerated_cooldown() {
    let (mut s, [sven, axe]) = TestServer::arena_duel_at(HeroId::SVEN, HeroId::AXE, 250);
    s.hero(sven)
        .item("item_skypiercer")
        .use_item_on("item_skypiercer", axe)
        .until_cast();
    assert!(s.view(axe).has_status(StatusFlags::DISARMED));
    s.advance(secs(7.0));
    assert_eq!(s.view(sven).item_cooldown("item_skypiercer"), secs(0.0));
    s.hero(sven)
        .use_item_on("item_skypiercer", axe)
        .until_cast();
    assert!(s.view(axe).has_status(StatusFlags::DISARMED));
}

// ============================================================================
// Shard 14 (7 tests)
// ============================================================================

#[test]
fn noxious_plague_slows_the_host_without_slowing_nearby_enemies() {
    let (mut s, [veno, axe, pudge]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VENOMANCER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 200)),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 420)),
        ])
        .build();
    let host_ms = s.view(axe).move_speed;
    let peer_ms = s.view(pudge).move_speed;
    s.hero(veno)
        .cast_on(AbilityId::NOXIOUS_PLAGUE, axe)
        .until_effect(axe, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY);
    assert!(s.view(axe).move_speed < host_ms);
    assert_eq!(s.view(pudge).move_speed, peer_ms);
}

#[test]
fn noxious_plague_basic_dispel_triggers_spread_without_ending_the_original_damage() {
    let (mut s, [veno, axe, pudge]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VENOMANCER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE)
                .at(east(ARENA_WEST, 200))
                .item("item_lotus_orb"),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 420)),
        ])
        .build();
    s.hero(veno)
        .cast_on(AbilityId::NOXIOUS_PLAGUE, axe)
        .until_effect(axe, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY);
    let mark = s.checkpoint();
    s.hero(axe).use_item_on("item_lotus_orb", axe);
    s.advance(secs(1.3));
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::NOXIOUS_PLAGUE))
        .assert_any();
    assert!(
        s.view(pudge)
            .has_effect(EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS)
    );
}

#[test]
fn noxious_plague_spreads_the_casters_snakebite_on_natural_expiration() {
    let (mut s, [veno, axe, pudge]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VENOMANCER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE)
                .at(east(ARENA_WEST, 200))
                .level(18),
            SeatSpec::dire(HeroId::PUDGE)
                .at(east(ARENA_WEST, 420))
                .level(18),
        ])
        .build();
    s.hero(veno)
        .cast_on(AbilityId::NOXIOUS_PLAGUE, axe)
        .until_effect(axe, EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY);
    s.hero(veno).cast_on(AbilityId::SNAKEBITE, axe).until_cast();
    s.wait_for_effect(
        pudge,
        EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS,
        secs(5.5),
    );
    s.events_for(axe)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::SNAKEBITE))
        .assert_any();
    s.advance(secs(1.2));
    s.events_for(pudge)
        .damaged(pudge)
        .by(Inflictor::Ability(AbilityId::SNAKEBITE))
        .assert_any();
}

#[test]
fn spread_noxious_plague_has_fixed_duration_through_status_resistance() {
    let (mut s, [veno, axe, pudge, sk]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VENOMANCER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE)
                .at(east(ARENA_WEST, 200))
                .level(18),
            SeatSpec::dire(HeroId::PUDGE)
                .at(east(ARENA_WEST, 430))
                .level(18),
            SeatSpec::dire(HeroId::SAND_KING)
                .at(east(ARENA_WEST, 630))
                .level(18),
        ])
        .build();
    s.hero(sk).apply_modifier(
        sk,
        ModifierSpec {
            status_resist: 5_000,
            ..ModifierSpec::NOMINAL
        },
        secs(10.0),
    );
    assert!(s.view(sk).status_resist > s.view(pudge).status_resist);
    s.hero(veno).cast_on(AbilityId::NOXIOUS_PLAGUE, axe);
    s.wait_for_effect(
        pudge,
        EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS,
        secs(6.0),
    );
    let dur = |seat: SeatHandle| {
        s.view(seat)
            .effect_duration(EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS)
            .expect("spread duration")
    };
    assert_eq!(dur(sk), dur(pudge));
}

#[test]
fn plague_ward_poison_sting_stacks_with_venomancers_poison_sting() {
    let (mut s, [veno, axe]) = TestServer::arena_duel_at(HeroId::VENOMANCER, HeroId::AXE, 200);
    s.hero(veno)
        .level(18)
        .max_abilities()
        .refresh()
        .attack(axe)
        .until_effect(axe, EffectId::VENOMANCER_POISON_STING);
    s.hero(veno)
        .cast_on(AbilityId::PLAGUE_WARD, east(ARENA_WEST, 360));
    s.wait_for_effect(axe, EffectId::VENOMANCER_POISON_STING_WARD, secs(2.0));
    assert!(s.view(axe).has_effect(EffectId::VENOMANCER_POISON_STING));
}

#[test]
fn noxious_plague_deals_its_first_health_based_tick_at_impact() {
    let (mut s, [veno, axe]) = TestServer::arena_duel_at(HeroId::VENOMANCER, HeroId::AXE, 200);
    s.hero(veno).level(18).max_abilities().refresh();
    s.hero(axe).level(18);
    let np = Inflictor::Ability(AbilityId::NOXIOUS_PLAGUE);
    let mark = s.checkpoint();
    s.hero(veno).cast_on(AbilityId::NOXIOUS_PLAGUE, axe);
    s.wait_until(secs(1.5), "Noxious Plague impacts Axe", |s| {
        s.events_for(veno).since(mark).damaged(axe).by(np).any()
    });
    let first_t = s
        .events_for(veno)
        .since(mark)
        .damaged(axe)
        .by(np)
        .first_time()
        .expect("impact time");
    let same_instant = s
        .events_for(veno)
        .since(mark)
        .damaged(axe)
        .by(np)
        .times()
        .into_iter()
        .filter(|&t| t == first_t)
        .count();
    assert_eq!(same_instant, 2);
}

#[test]
fn starforge_burn_starts_when_its_owners_hex_ends_during_an_allied_shackle() {
    let (mut s, [lion, ss, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .item("item_starforge")
                .item("item_sheepstick")
                .facing(east(ARENA_WEST, 160)),
            SeatSpec::radiant(HeroId::SHADOW_SHAMAN)
                .at(east(ARENA_WEST, -100))
                .level(18)
                .max_abilities()
                .refresh()
                .facing(east(ARENA_WEST, 160)),
            SeatSpec::dire(HeroId::AXE)
                .at(east(ARENA_WEST, 160))
                .level(18),
        ])
        .build();
    s.hero(lion)
        .use_item_on("item_sheepstick", axe)
        .until_cast();
    assert!(s.view(axe).has_status(StatusFlags::HEXED));
    s.advance(secs(1.2));
    s.hero(ss).cast_on(AbilityId::SHACKLES, axe);
    s.advance(secs(1.85));
    let v = s.view(axe);
    assert!(!v.has_status(StatusFlags::HEXED) && v.has_status(StatusFlags::STUNNED));
    assert!(v.has_effect(EffectId::STARFORGE_FROSTFIRE_BURN));
}

// ============================================================================
// Shard 15 (9 tests)
// ============================================================================

#[test]
fn shadow_word_applies_its_first_damage_tick_in_half_a_second() {
    let (mut s, [warlock, axe]) = TestServer::arena_duel_at(HeroId::WARLOCK, HeroId::AXE, 250);
    s.hero(warlock).level(6).max_abilities().refresh();
    let mark = s.checkpoint();
    s.hero(warlock)
        .cast_on(AbilityId::SHADOW_WORD, axe)
        .until_effect(axe, EffectId::SHADOW_WORD);
    s.advance(ms(550));
    s.events_for(warlock)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::SHADOW_WORD))
        .assert_any();
}

#[test]
fn tailwind_fades_before_its_stack_expires() {
    let (mut s, [wr, axe]) = TestServer::arena_duel_at(HeroId::WINDRUNNER, HeroId::AXE, 250);
    s.hero(wr).level(6).max_abilities().refresh();
    let base = s.view(wr).move_speed;
    s.hero(wr)
        .cast_on(AbilityId::SHACKLESHOT, axe)
        .until_effect(wr, EffectId::TAILWIND);
    let peak = s.view(wr).move_speed;
    assert!(peak > base);
    s.advance(secs(1.5));
    assert!(s.view(wr).has_effect(EffectId::TAILWIND));
    let fading = s.view(wr).move_speed;
    assert!(fading < peak && fading > base);
}

#[test]
fn tailwind_raises_windrangers_movement_cap_even_without_a_stack() {
    let (mut s, [wr, axe, _sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WINDRUNNER)
                .at(ARENA_WEST)
                .item("item_travel_boots_2")
                .item("item_wind_lace")
                .item("item_wind_waker")
                .item("item_sange_and_yasha")
                .item("item_silver_edge")
                .item("item_mask_of_madness"),
            SeatSpec::radiant(HeroId::AXE)
                .at(east(ARENA_WEST, -180))
                .item("item_boots_of_bearing"),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 250)),
        ])
        .build();
    s.hero(wr).use_item("item_mask_of_madness");
    s.hero(wr).use_item("item_silver_edge");
    s.hero(axe).use_item("item_boots_of_bearing");
    s.advance(secs(0.4));
    assert!(!s.view(wr).has_effect(EffectId::TAILWIND));
    assert_eq!(s.view(wr).move_speed.to_int(), 600);
}

#[test]
fn threads_of_fate_lingers_when_an_enemy_dies_during_setup() {
    let (mut s, [weaver, axe]) = TestServer::arena_duel_at(HeroId::WEAVER, HeroId::AXE, 140);
    s.hero(weaver)
        .level(6)
        .max_abilities()
        .refresh()
        .item("item_dagon");
    s.hero(axe).set_pools(35, 100);
    let base = s.view(weaver).attack_damage;
    let mark = s.checkpoint();
    s.hero(weaver).cast(AbilityId::SHUKUCHI);
    s.wait_until(secs(0.5), "Shukuchi damages Axe", |s| {
        s.events_for(weaver)
            .since(mark)
            .damaged(axe)
            .by(Inflictor::Ability(AbilityId::SHUKUCHI))
            .any()
    });
    assert!(
        !s.view(axe)
            .has_effect(EffectId::THREADS_OF_FATE_ESTABLISHED)
    );
    s.hero(weaver)
        .use_item_on("item_dagon", axe)
        .until_death_of(axe);
    assert!(s.view(weaver).attack_damage > base);
}

#[test]
fn shadow_word_follows_its_carrier_to_a_new_nearby_enemy() {
    let (mut s, [warlock, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WARLOCK)
                .at(ARENA_WEST)
                .level(6)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 250)),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 650)),
        ])
        .build();
    s.hero(warlock)
        .cast_on(AbilityId::SHADOW_WORD, axe)
        .until_effect(axe, EffectId::SHADOW_WORD);
    assert!(!s.view(sven).has_effect(EffectId::SHADOW_WORD));
    let mark = s.checkpoint();
    s.hero(axe).at(east(ARENA_WEST, 520));
    s.wait_until(secs(1.5), "Shadow Word damages nearby Sven", |s| {
        s.events_for(warlock)
            .since(mark)
            .damaged(sven)
            .by(Inflictor::Ability(AbilityId::SHADOW_WORD))
            .any()
    });
}

#[test]
fn fatal_bonds_casts_before_and_after_refresher_keep_separate_link_groups() {
    let (mut s, [warlock, axe, lina, sven, am]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WARLOCK)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh()
                .item("item_refresher"),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, -450)),
            SeatSpec::dire(HeroId::LINA).at(east(ARENA_WEST, -560)),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 450)),
            SeatSpec::dire(HeroId::ANTIMAGE).at(east(ARENA_WEST, 560)),
        ])
        .build();
    s.hero(warlock)
        .cast_on(AbilityId::FATAL_BONDS, axe)
        .until_effect(axe, EffectId::FATAL_BONDS);
    assert!(s.view(lina).has_effect(EffectId::FATAL_BONDS));
    assert!(!s.view(sven).has_effect(EffectId::FATAL_BONDS));
    s.hero(warlock).use_item("item_refresher").until_cast();
    s.hero(warlock)
        .cast_on(AbilityId::FATAL_BONDS, sven)
        .until_effect(sven, EffectId::FATAL_BONDS);
    assert!(s.view(am).has_effect(EffectId::FATAL_BONDS));

    let mark = s.checkpoint();
    s.hero(warlock).damage_on(axe, 300, DamageKind::Pure);
    s.advance(ms(70));
    let bonds = Inflictor::Ability(AbilityId::FATAL_BONDS);
    s.events_for(warlock)
        .since(mark)
        .damaged(lina)
        .by(bonds)
        .assert_any();
    s.events_for(warlock)
        .since(mark)
        .damaged(sven)
        .by(bonds)
        .assert_none();
    s.events_for(warlock)
        .since(mark)
        .damaged(am)
        .by(bonds)
        .assert_none();
}

#[test]
fn vile_phial_four_hits_from_two_allies_trigger_poison_on_the_shared_target() {
    let key = master_key_for_neutrals(
        &[(0, HeroId::SVEN), (1, HeroId::LUNA)],
        7,
        3,
        "item_vile_phial",
        None,
        false,
    );
    let (mut s, [sven, luna, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(7)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::LUNA).at(offset(ARENA_WEST, 20, 100)),
            SeatSpec::dire(HeroId::AXE)
                .at(east(ARENA_WEST, 130))
                .level(21)
                .refresh(),
        ])
        .build();
    s.hero(sven)
        .craft_neutral_item(3, "item_vile_phial", None, false);
    s.hero(luna)
        .craft_neutral_item(3, "item_vile_phial", None, false);
    let phial = item_by_key("item_vile_phial").expect("vile phial");
    let mark = s.checkpoint();
    for attacker in [sven, luna, sven, luna] {
        s.hero(attacker).attack(axe).until_hit();
        s.hero(attacker).stop();
    }
    s.advance(secs(1.1));
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Item(phial))
        .positive()
        .assert_any();
}

#[test]
fn vile_phial_first_attack_projects_the_timed_counter_to_the_victim() {
    let key = master_key_for_neutral(0, HeroId::SVEN, 7, 3, "item_vile_phial", None, false);
    let (mut s, [sven, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(7)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 130)),
        ])
        .build();
    s.hero(sven).hold();
    s.hero(axe).hold();
    s.hero(sven)
        .craft_neutral_item(3, "item_vile_phial", None, false);
    s.hero(sven).attack(axe).until_hit();
    s.hero(sven).stop();
    let phial = item_by_key("item_vile_phial").expect("vile phial");
    let counter = s
        .view(axe)
        .effects
        .iter()
        .find(|e| e.inflictor == Some(Inflictor::Item(phial)))
        .copied()
        .expect("Toxic Tincture counter visible");
    assert_eq!(counter.stacks, Some(1));
    let total = s
        .view(axe)
        .effect_duration(counter.id)
        .expect("counter duration");
    assert_eq!(total, secs(10.0));
}

#[test]
fn vile_phial_with_dormant_curio_reduces_cheese_healing_by_forty_five_point_five_percent() {
    let quick = item_by_key("item_enhancement_quickened").expect("quickened");
    let key = master_key_for_neutral(0, HeroId::SVEN, 7, 3, "item_vile_phial", Some(quick), true);
    let (mut s, [sven, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(7)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE)
                .at(east(ARENA_WEST, 130))
                .level(30)
                .item("item_heart")
                .item("item_cheese")
                .refresh(),
        ])
        .build();
    s.hero(sven)
        .craft_neutral_item(3, "item_vile_phial", Some(quick), true);
    let phial = item_by_key("item_vile_phial").expect("vile phial");
    for _ in 0..4 {
        s.hero(sven).attack(axe).until_hit();
        s.hero(sven).stop();
    }
    assert!(
        s.view(axe)
            .effects
            .iter()
            .any(|e| e.inflictor == Some(Inflictor::Item(phial)))
    );
    s.hero(axe).set_pools(20, 100);
    assert!(s.view(axe).max_hp - s.view(axe).hp >= 2500);
    let mark = s.checkpoint();
    s.hero(axe).use_item("item_cheese").until_cast();
    let cheese = item_by_key("item_cheese").expect("cheese");
    assert_eq!(
        s.healed_on_by(axe, axe, Inflictor::Item(cheese), mark),
        1362
    );
}
