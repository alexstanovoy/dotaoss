//! Tier 3 and Tier 4 neutral artifacts.

use dotaoss_core::NECRONOMICON_ARCHER_PURGE;
use dotaoss_core::cost_after;
use dotaoss_core::effect_def;
use dotaoss_core::item_by_key;
use dotaoss_core::item_def;
use dotaoss_core::rules;
use dotaoss_proto::AbilityId as Ab;
use dotaoss_proto::AbilityId;
use dotaoss_proto::DamageKind;
use dotaoss_proto::EffectId as Ef;
use dotaoss_proto::EffectId;
use dotaoss_proto::EventKind;
use dotaoss_proto::Fixed;
use dotaoss_proto::HeroId;
use dotaoss_proto::Inflictor;
use dotaoss_proto::ItemId;
use dotaoss_proto::ModifierSpec;
use dotaoss_proto::RulePreset;
use dotaoss_proto::RuneKind;
use dotaoss_proto::SlotId;
use dotaoss_proto::StatusFlags;
use dotaoss_proto::Target;
use dotaoss_proto::Team;
use dotaoss_proto::UnitKind;
use dotaoss_proto::UnitTemplateId;
use dotaoss_proto::Vec2;
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::craft_other_neutral;
use dotaoss_scenarios::helpers::sf_neutral;
use dotaoss_scenarios::helpers::sf_neutral_at;
use dotaoss_scenarios::helpers::sf_neutral_with;
use dotaoss_scenarios::neutral_duel;
use dotaoss_testkit::ARENA_WEST;
use dotaoss_testkit::DurationExt;
use dotaoss_testkit::Interval;
use dotaoss_testkit::Seat;
use dotaoss_testkit::TestServer;
use dotaoss_testkit::arena_east;
use dotaoss_testkit::arena_offset;
use dotaoss_testkit::item;
use std::time::Duration;

const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

fn value(key: &str, name: &str) -> i32 {
    item_def(item(key)).expect("item def").value_int(name)
}

fn mind_breaker_silence_dur(ench: &str, curio: bool) -> Duration {
    let (mut s, [rad, dire]) = sf_neutral_with(4, "item_mind_breaker", Some(ench), curio, 300);
    s.hero(rad).attack(dire);
    s.wait_status(dire, StatusFlags::SILENCED);
    s.hero(rad).stop();
    let t0 = s.game_time();
    s.wait_status_end(dire, StatusFlags::SILENCED);
    s.game_time() - t0
}

#[test]
fn evolved_scales_mind_breaker_silence() {
    let plain = mind_breaker_silence_dur("item_enhancement_fleetfooted", false);
    let evolved = mind_breaker_silence_dur("item_enhancement_evolved", false);
    assert!(
        evolved > plain + 150.ms(),
        "Evolved lengthens Mind Breaker silence: plain={plain:?}, evolved={evolved:?}"
    );
}

#[test]
fn curio_and_evolved_multiply_mind_breaker_silence() {
    let evolved = mind_breaker_silence_dur("item_enhancement_evolved", false);
    let both = mind_breaker_silence_dur("item_enhancement_evolved", true);
    assert!(
        both > evolved + 250.ms(),
        "Dormant Curio multiplies Evolved Mind Breaker silence: evolved={evolved:?}, both={both:?}"
    );
}

#[test]
fn witchbane_cleanse_dispels_ally_debuffs_and_enemy_buffs() {
    let (mut s, [rad, dire]) = sf_neutral_at(4, "item_heavy_blade", 120);
    s.grant_rune(dire, RuneKind::Haste);
    s.hero(dire).item("item_diffusal_blade").stop();
    s.hero(dire)
        .use_item_on("item_diffusal_blade", rad)
        .until_effect(rad, EffectId::DIFFUSAL_BLADE_SLOW);
    s.expect_effect(dire, EffectId::RUNE_HASTE);

    s.hero(rad).use_neutral_on(arena_east(60)).until_cast();
    s.wait_effect_end(rad, EffectId::DIFFUSAL_BLADE_SLOW);
    s.expect_no_effect(dire, EffectId::RUNE_HASTE);
}

#[test]
fn witchbane_cleanse_deals_no_damage() {
    let (mut s, [rad, dire]) = sf_neutral_at(4, "item_heavy_blade", 180);
    let ev = s.measure(rad, |s| {
        s.hero(rad).use_neutral_on(arena_east(180)).until_cast();
        s.advance(200.ms());
    });
    ev.damaged(dire).assert_none();
}

#[test]
fn witchbane_cleanse_takes_a_debuff_immune_enemys_buffs() {
    let (mut s, [rad, dire]) = sf_neutral_at(4, "item_heavy_blade", 180);
    s.grant_rune(dire, RuneKind::Haste);
    s.hero(dire).item("item_black_king_bar").stop();
    s.hero(dire).use_item("item_black_king_bar").until_cast();
    s.expect_effect(dire, EffectId::RUNE_HASTE);
    s.hero(rad).use_neutral_on(arena_east(180)).until_cast();
    s.advance(150.ms());
    assert!(
        s.view(dire)
            .has_status(dotaoss_proto::StatusFlags::DEBUFF_IMMUNE)
    );
    s.expect_no_effect(dire, EffectId::RUNE_HASTE);
}

#[test]
fn witchbane_attacks_deal_a_share_of_the_targets_maximum_mana_as_magic() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).neutral(4, "item_heavy_blade", None),
        Seat::dire(HeroId::SHADOW_FIEND)
            .east(300)
            .items(["item_energy_booster"; 2]),
    ])
    .at_game_time(0)
    .seed(7)
    .build();
    let res = s.hero(rad).attack(dire).until_hit_on(dire);
    res.damaged(dire)
        .by_item("item_heavy_blade")
        .kind(DamageKind::Magical)
        .positive()
        .assert_any();
}

#[test]
fn balmhook_mends_the_friendly_unit_a_spell_targets_at_its_curio_rate() {
    let heal_with_curio = |curio: bool| -> i32 {
        let omni_seat = if curio {
            Seat::rad(HeroId::OMNIKNIGHT).neutral_curio(3, "item_balmhook", None)
        } else {
            Seat::rad(HeroId::OMNIKNIGHT).neutral(3, "item_balmhook", None)
        };
        let (mut s, [omni, ally, _]) = TestServer::arena([
            omni_seat.level(7).learn(AbilityId::PURIFICATION, 1),
            Seat::rad(HeroId::SHADOW_FIEND).east(180).pools(10, 100),
            Seat::dire(HeroId::SHADOW_FIEND).east(2300),
        ])
        .seed(1)
        .passive()
        .build();
        s.hero(omni)
            .cast_on(AbilityId::PURIFICATION, ally)
            .until_cast();
        let hp_post_cast = s.view(ally).hp;
        s.advance(5.s());
        s.view(ally).hp - hp_post_cast
    };
    let (plain, curio) = (heal_with_curio(false), heal_with_curio(true));
    assert!(
        curio > plain + 15,
        "Balmhook scales with Curio: plain={plain}, curio={curio}"
    );
}

#[test]
fn minotaur_horn_lesser_avatar_lasts_longer_with_dormant_curio() {
    let avatar_dur = |curio: bool| -> Duration {
        let (mut s, [rad, _]) = sf_neutral_with(4, "item_minotaur_horn", None, curio, 250);
        s.hero(rad).use_neutral().until_cast();
        let t0 = s.game_time();
        s.wait_status_end(rad, StatusFlags::MAGIC_IMMUNE);
        s.game_time() - t0
    };
    let (plain, curio) = (avatar_dur(false), avatar_dur(true));
    assert!(
        curio > plain + 400.ms(),
        "Minotaur Horn lasts longer with Curio: {plain:?} vs {curio:?}"
    );
}

#[test]
fn book_of_the_dead_summons_two_warriors_and_two_archers_for_sixty_five_seconds() {
    let (mut s, [rad, _]) = sf_neutral_at(4, "item_demonicon", 1800);
    let summon_hps = |s: &TestServer| -> Vec<i32> {
        let mut hps: Vec<i32> = s
            .summons_of(rad)
            .into_iter()
            .map(|u| s.unit_view(u).max_hp)
            .collect();
        hps.sort_unstable();
        hps
    };
    assert!(summon_hps(&s).is_empty());
    s.hero(rad).use_neutral().until_cast();
    assert_eq!(summon_hps(&s), vec![1300, 1300, 1600, 1600]);
    s.advance(60.s());
    assert_eq!(summon_hps(&s).len(), 4, "still alive at 60s");
    s.advance(7.s());
    assert!(summon_hps(&s).is_empty(), "expired after 65s");
}

#[test]
fn demonic_archers_haste_allied_lane_creeps_within_their_aura_without_stacking() {
    let (mut s, [rad, _]) = sf_neutral_at(4, "item_demonicon", 1800);
    let creep = s.spawn_demo_melee_creep(rad, Team::Radiant, arena_east(120));
    let base_ms = s.unit_view(creep).move_speed;
    s.hero(rad).use_neutral().until_cast();
    s.wait_until(2.s(), "Archer aura hastes lane creep", |s| {
        s.unit_view(creep).move_speed > base_ms
    });
    let hasted_ms = s.unit_view(creep).move_speed;
    let ratio_pct = (hasted_ms.raw as i64 * 100) / (base_ms.raw as i64);
    // One +9% aura: 109% of the base, to a fixed-point step.
    assert_eq!(hasted_ms, base_ms.scale_pct(109));
    assert!(
        ratio_pct == 109,
        "two Archers' haste aura does not stack (single +9%): ratio={ratio_pct}%"
    );
}

#[test]
fn curio_scales_helm_of_the_hiveminds_carried_cast_range() {
    let cast_dist = |curio: bool| -> i64 {
        let lina_seat = if curio {
            Seat::rad(HeroId::LINA).neutral_curio(
                4,
                "item_helm_of_the_hivemind",
                Some(item("item_enhancement_fleetfooted")),
            )
        } else {
            Seat::rad(HeroId::LINA).neutral(
                4,
                "item_helm_of_the_hivemind",
                Some(item("item_enhancement_fleetfooted")),
            )
        };
        let (mut s, [lina, dire]) = TestServer::arena([
            lina_seat.level(6).learn(AbilityId::LAGUNA_BLADE, 1),
            Seat::dire(HeroId::SHADOW_FIEND).east(1200),
        ])
        .at_game_time(0)
        .seed(7)
        .build();
        s.hero(lina)
            .cast_on(AbilityId::LAGUNA_BLADE, dire)
            .until_cast_within(4.s());
        s.view(lina).pos.distance_squared(s.view(dire).pos)
    };
    let (plain, curio) = (cast_dist(false), cast_dist(true));
    assert!(
        curio > plain,
        "Curio widens Hivemind cast range: plain_d2={plain}, curio_d2={curio}"
    );
}

#[test]
fn prophets_pendulum_lethal_delayed_debt_kills_carrier() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).neutral(3, "item_prophets_pendulum", None),
        Seat::dire(HeroId::SHADOW_FIEND).east(1200),
    ])
    .immortal_heroes(false)
    .seed(1)
    .build();
    let max_hp = s.view(rad).max_hp;
    s.hero(dire)
        .damage_on(rad, (max_hp + 200) as u16, DamageKind::Pure);
    assert!(
        s.try_view(rad).is_some(),
        "Pendulum delays lethal damage so carrier survives initially"
    );
    s.wait_for_death(rad, 12.s());
}

#[test]
fn prophets_pendulum_repayment_ignores_incoming_amp_and_attacker_combo_breaker() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .neutral(3, "item_prophets_pendulum", None)
            .item("item_aeon_disk"),
        Seat::dire(HeroId::SHADOW_FIEND).east(1200),
    ])
    .immortal_heroes(true)
    .seed(1)
    .build();
    s.hero(dire).damage_on(rad, 300, DamageKind::Pure);
    let ev = s.measure(rad, |s| s.advance(4.5.s()));
    ev.damaged(rad)
        .by_item("item_prophets_pendulum")
        .assert_any();
}

#[test]
fn prophets_pendulum_stops_repaying_when_the_artifact_is_replaced() {
    let (mut s, [rad, dire]) = sf_neutral_at(3, "item_prophets_pendulum", 1500);
    s.hero(dire).damage_on(rad, 300, DamageKind::Pure);
    craft_other_neutral(&mut s, rad, 3000, 14, "item_prophets_pendulum");
    let ev = s.measure(rad, |s| s.advance(4.5.s()));
    ev.damaged(rad)
        .by_item("item_prophets_pendulum")
        .assert_none();
}

#[test]
fn flicker_draws_a_fresh_forward_offset_on_each_cast() {
    let (mut s, [rad, _]) = sf_neutral_at(4, "item_flicker", 1800);
    let mut offsets = Vec::new();
    for _ in 0..3 {
        s.hero(rad).at(ARENA_WEST).refresh_hero(true, true).stop();
        let home = s.view(rad).pos;
        s.hero(rad).use_neutral().until_cast();
        offsets.push(s.view(rad).pos - home);
    }
    assert_ne!(
        offsets[0], offsets[1],
        "fresh offset each cast: {offsets:?}"
    );
    assert_ne!(
        offsets[1], offsets[2],
        "fresh offset each cast: {offsets:?}"
    );
}

#[test]
fn flicker_blinks_in_place_within_three_seconds_of_player_damage() {
    let (mut s, [rad, dire]) = sf_neutral_at(4, "item_flicker", 300);
    s.hero(dire).attack(rad).until_hit().stop();
    let p_hurt = s.view(rad).pos;
    s.hero(rad).use_neutral().until_cast();
    assert_eq!(
        s.view(rad).pos,
        p_hurt,
        "Flicker blinks in place within 3s of player damage"
    );

    s.advance(3.3.s());
    s.hero(rad).refresh_hero(true, true);
    let p_calm = s.view(rad).pos;
    s.hero(rad).use_neutral().until_cast();
    assert_ne!(
        s.view(rad).pos,
        p_calm,
        "3s after player damage, Flicker blinks forward"
    );
}

#[test]
fn rattlecage_fires_reflected_physical_bolts_at_heroes_first_slowing_attacks() {
    let (mut s, [rad, dire]) = sf_neutral_at(3, "item_rattlecage", 250);
    let base_as = s.view(dire).attack_speed;
    let mark = s.checkpoint();
    s.hero(dire).damage_on(rad, 230, DamageKind::Pure);
    s.wait_until(
        2.s(),
        "Rattlecage reflected physical bolt hits enemy hero",
        |s| {
            s.events_for(rad)
                .since(mark)
                .damaged(dire)
                .by_item("item_rattlecage")
                .kind(DamageKind::Physical)
                .any()
        },
    );
    assert!(
        s.view(dire).attack_speed < base_as,
        "Rattlecage bolt slows enemy attack speed: {base_as} -> {}",
        s.view(dire).attack_speed
    );
}

#[test]
fn vile_phial_publishes_counter_before_poison() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .neutral(3, "item_vile_phial", Some(item("item_enhancement_brawny")))
            .item("item_hyperstone"),
        Seat::dire(HeroId::SHADOW_FIEND).east(300),
    ])
    .at_game_time(0)
    .seed(7)
    .build();
    s.hero(rad).attack(dire);
    s.wait_effect(dire, EffectId::VILE_PHIAL_COUNTER);
    s.expect_no_effect(dire, EffectId::VILE_PHIAL_POISON);
    s.wait_effect(dire, EffectId::VILE_PHIAL_POISON);
    s.expect_no_effect(dire, EffectId::VILE_PHIAL_COUNTER);
}

#[test]
fn vile_phial_poison_beats_on_the_tick_its_debuff_expires() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .neutral(3, "item_vile_phial", Some(item("item_enhancement_brawny")))
            .item("item_hyperstone"),
        Seat::dire(HeroId::SHADOW_FIEND)
            .east(300)
            .item("item_heart"),
    ])
    .at_game_time(0)
    .seed(7)
    .build();
    let ev = s.measure(rad, |s| {
        s.hero(rad).attack(dire);
        s.wait_effect(dire, EffectId::VILE_PHIAL_POISON);
        s.hero(rad).stop();
        s.advance(8.s());
    });
    assert_eq!(
        ev.damaged(dire).by_item("item_vile_phial").count() as i32,
        value("item_vile_phial", "poison_duration"),
        "Vile Phial poison beats once per second including expiry tick"
    );
}

#[test]
fn fallen_sky_strikes_a_unit_whose_hull_reaches_into_its_impact() {
    let aim = arena_east(400);
    let edge = aim + Vec2::from_ints(value("item_fallen_sky", "impact_radius") + 10, 0);
    let (mut s, [rad, dire]) = sf_neutral(4, "item_fallen_sky");
    s.hero(dire).at(edge).stop();
    let mark = s.checkpoint();
    s.hero(rad).use_neutral_on(aim).until_cast();
    s.wait_until(
        2.5.s(),
        "Fallen Sky strikes unit whose hull reaches impact",
        |s| {
            s.events_for(rad)
                .since(mark)
                .damaged(dire)
                .by_item("item_fallen_sky")
                .any()
        },
    );
}

#[test]
fn fallen_sky_landing_relocates_through_the_movement_system() {
    let (mut s, [rad, _]) = sf_neutral_at(4, "item_fallen_sky", 1800);
    let rad_id = s.view(rad).id;
    let aim = arena_east(200);
    let ev = s.measure(rad, |s| {
        s.hero(rad).use_neutral_on(aim).until_cast();
        s.advance(1.5.s());
    });
    assert!(
        ev.all().any(|e| matches!(e.kind, EventKind::PositionDiscontinuity { entity, .. } if entity == rad_id)),
        "Fallen Sky landing emits PositionDiscontinuity"
    );
    s.observe(rad).pos.assert_eq(aim);
}

#[test]
fn stormcrafter_stays_quiet_while_its_carrier_is_out_of_the_world() {
    let zaps = |banish: bool| -> usize {
        let (mut s, [od, dire]) = TestServer::arena([
            Seat::rad(HeroId::OBSIDIAN_DESTROYER)
                .level(7)
                .learn(AbilityId::ASTRAL_IMPRISONMENT, 4)
                .neutral(3, "item_stormcrafter", None),
            Seat::dire(HeroId::SHADOW_FIEND).east(250),
        ])
        .immortal_heroes(true)
        .seed(1)
        .build();
        let sc = item("item_stormcrafter");
        let init_mark = s.checkpoint();
        s.wait_until(7.s(), "initial Stormcrafter zap", |s| {
            s.events_for(od)
                .since(init_mark)
                .damaged(dire)
                .by_item(sc)
                .any()
        });
        s.advance(4.5.s());
        if banish {
            s.hero(od)
                .cast_on(AbilityId::ASTRAL_IMPRISONMENT, od)
                .until_cast();
        }
        s.measure(od, |s| s.advance(3.5.s()))
            .damaged(dire)
            .by_item(sc)
            .count()
    };
    assert!(zaps(false) >= 1, "Stormcrafter zaps normally every 6s");
    assert_eq!(zaps(true), 0, "Stormcrafter stays quiet while banished");
}

#[test]
fn conjurers_catalyst_does_not_pool_spell_damage_across_enemies() {
    let (mut s, [zeus, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::ZEUS)
            .learn(AbilityId::LIGHTNING_BOLT, 1)
            .neutral(4, "item_conjurers_catalyst", None),
        Seat::dire(HeroId::AXE).east(200),
        Seat::dire(HeroId::SVEN).east(400),
    ])
    .build();
    let ev = s.measure(zeus, |s| {
        s.hero(zeus)
            .cast_on(AbilityId::LIGHTNING_BOLT, axe)
            .until_hit();
        s.advance(600.ms());
        s.hero(zeus).refresh_hero(true, true);
        s.hero(zeus)
            .cast_on(AbilityId::LIGHTNING_BOLT, sven)
            .until_hit();
        s.advance(600.ms());
    });
    let bolts = ev
        .damaged_any()
        .by_ability(AbilityId::LIGHTNING_BOLT)
        .amounts();
    assert!(
        matches!(bolts.as_slice(), [a, b] if *a < 150 && *b < 150 && a + b >= 150),
        "each bolt is sub-threshold individually: {bolts:?}"
    );
    ev.damaged_any()
        .by_item("item_conjurers_catalyst")
        .assert_none();
}

#[test]
fn conjurers_catalyst_uses_creep_tier_damage_on_lane_creep_overload() {
    let (mut s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item(ItemId::DAGON)
            .neutral(4, "item_conjurers_catalyst", None),
        Seat::dire(HeroId::AXE).east(200),
    ])
    .build();
    let creeps = s.spawn_wave_creeps_at(lina, true, ARENA_WEST + Vec2::from_ints(250, 110));
    let melee = creeps
        .into_iter()
        .find(|&c| s.unit_view(c).kind == UnitKind::CreepMelee)
        .expect("Dire melee creep");
    let ev = s.measure(axe, |s| {
        s.hero(lina).use_item_on(ItemId::DAGON, melee).until_cast();
        s.advance(400.ms());
    });
    let dmg = ev.damaged(axe).by_item("item_conjurers_catalyst").total();
    assert!(
        dmg > 0 && dmg <= 40,
        "creep overload uses 20 base dmg per trigger (got {dmg})"
    );
}

#[test]
fn balmhook_procs_on_marci_vector_rebound_anchor() {
    let balmhook = item("item_balmhook");
    let (mut s, [marci, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .skills(&[
                (AbilityId::MARCI_REBOUND, 1),
                (AbilityId::MARCI_BODYGUARD, 1),
            ])
            .neutral(3, balmhook, None),
        Seat::rad(HeroId::AXE).east(200),
        Seat::dire(HeroId::SVEN).east(1200),
    ])
    .build();
    assert_eq!(
        s.view(marci).neutral.expect("neutral").artifact,
        Some(balmhook)
    );
    let ally_id = s.seen_hero(marci, ally).id;
    let end = s.view(ally).pos + Vec2::from_ints(300, 0);
    s.hero(marci)
        .cast_on(
            AbilityId::MARCI_REBOUND,
            Target::VectorUnit { unit: ally_id, end },
        )
        .until_effect(ally, EffectId::MARCI_REBOUND_SPEED);
    let rebound_balm = s.view(ally).has_effect(EffectId::BALMHOOK_PROTECTION);
    s.wait_forced_move_end(marci);
    s.hero(marci).at(ARENA_WEST).stop();
    s.hero(marci)
        .cast_on(AbilityId::MARCI_BODYGUARD, ally)
        .until_effect(ally, EffectId::MARCI_BODYGUARD_BARRIER);
    s.expect_effect(ally, EffectId::BALMHOOK_PROTECTION);
    assert!(
        rebound_balm,
        "vector Rebound procs Balmhook on allied anchor"
    );
}

#[test]
fn helm_of_the_hivemind_counts_spirit_bear_copy() {
    let helm = item("item_helm_of_the_hivemind");
    let (mut s, [ld, _]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).neutral(4, helm, None),
        Seat::dire(HeroId::AXE).east(400),
    ])
    .build();
    let hp_one = s.view(ld).max_hp;
    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    s.wait_spawn(ld, "Spirit Bear spawns with copied Helm", |u| {
        u.kind == UnitKind::CreepHero
            && u.owner == Some(SlotId::of::<0>())
            && u.neutral.is_some_and(|n| n.artifact == Some(helm))
    });
    s.advance(0.6.s());
    assert_eq!(s.view(ld).max_hp, (hp_one * 84 * 2 + 92) / (92 * 2));
}

#[test]
fn harmonizer_mana_discount_shrinks_when_ability_goes_on_cooldown() {
    let (mut s, [luna, _]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(4)
            .skills(&[(AbilityId::LUCENT_BEAM, 1), (AbilityId::LUNAR_ORBIT, 1)])
            .neutral(3, "item_harmonizer", None),
        Seat::dire(HeroId::AXE).east(400),
    ])
    .at_game_time(0)
    .build();
    let before = s.view(luna).ability_mana_cost(AbilityId::LUCENT_BEAM);
    s.hero(luna).cast(AbilityId::LUNAR_ORBIT).until_cast();
    s.expect_cooldown(luna, AbilityId::LUNAR_ORBIT);
    let after = s.view(luna).ability_mana_cost(AbilityId::LUCENT_BEAM);
    let cost = |ready| cost_after(90, rules::NOMINAL_BP - 700 * ready);
    assert_eq!((before, after), (cost(2), cost(1)));
}

#[test]
fn serrated_shiv_procs_with_true_strike_through_tinker_laser_blind() {
    let shiv = item("item_serrated_shiv");
    let (mut s, [axe, tinker]) = TestServer::arena([
        Seat::rad(HeroId::AXE).neutral(3, shiv, None),
        Seat::dire(HeroId::TINKER)
            .east(120)
            .level(18)
            .max_abilities()
            .refresh(),
    ])
    .seed(7)
    .build();
    s.hero(axe).apply_modifier(
        axe,
        ModifierSpec {
            attack_speed: 500,
            ..ModifierSpec::NOMINAL
        },
        50.s(),
    );
    let ev = s.measure(axe, |s| {
        for _ in 0..6 {
            s.hero(tinker)
                .refresh()
                .cast_on(AbilityId::LASER, axe)
                .until_cast();
            s.hero(axe).attack(tinker);
            s.advance(2.2.s());
            s.hero(axe).stop().refresh();
        }
    });
    let misses = ev.misses().by(axe).on(tinker).count();
    assert!(
        misses >= 10,
        "expected >=10 misses under Laser, got {misses}"
    );
    // The proc is part of the attack: its damage names no item (Dota 7.42a, build 7029).
    ev.item_procs().item(shiv).target(tinker).assert_any();
    ev.damaged(tinker).by_item(shiv).assert_none();
}

#[test]
fn sampled_swings_tell_a_serrated_shivs_share_from_a_pierce() {
    // Both are the attack's own and name no item; only the pierce is magical.
    for (extra, pierces) in [(None, false), (Some("item_monkey_king_bar"), true)] {
        let mut attacker = Seat::rad(HeroId::AXE).neutral(3, "item_serrated_shiv", None);
        if let Some(item) = extra {
            attacker = attacker.item(item);
        }
        let (mut s, [axe, foe]) = TestServer::arena([
            attacker,
            Seat::dire(HeroId::AXE)
                .east(120)
                .items(["item_heart", "item_heart"]),
        ])
        .passive()
        .seed(7)
        .build();
        let mark = s.checkpoint();
        let swings = s.sample_hero_swings(axe, foe, 20);
        s.events_for(axe)
            .since(mark)
            .item_procs()
            .item("item_serrated_shiv")
            .assert_any();
        assert_eq!(
            swings.iter().any(|swing| !swing.pierces.is_empty()),
            pierces,
            "{swings:?}"
        );
    }
}

#[test]
fn vile_phial_four_hits_from_two_allies_trigger_poison_on_the_shared_target() {
    let (mut s, [sven, luna, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral(3, "item_vile_phial", None),
        Seat::rad(HeroId::LUNA)
            .offset(20, 100)
            .neutral(3, "item_vile_phial", None),
        Seat::dire(HeroId::AXE).east(130).level(21).refresh(),
    ])
    .seed(7)
    .build();
    let ev = s.measure(axe, |s| {
        for attacker in [sven, luna, sven, luna] {
            s.hero(attacker).attack(axe).until_hit().stop();
        }
        s.advance(1.1.s());
    });
    ev.damaged(axe)
        .by_item("item_vile_phial")
        .positive()
        .assert_any();
}

#[test]
fn vile_phial_first_attack_projects_the_timed_counter_to_the_victim() {
    let phial = item("item_vile_phial");
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral(3, phial, None).held(),
        Seat::dire(HeroId::AXE).east(130).held(),
    ])
    .seed(7)
    .build();
    s.hero(sven).attack(axe).until_hit().stop();
    let counter = s
        .view(axe)
        .effects
        .iter()
        .find(|e| e.inflictor == Some(Inflictor::Item(phial)))
        .copied()
        .expect("Toxic Tincture counter visible");
    assert_eq!(counter.stacks, Some(1));
    assert_eq!(s.view(axe).effect_duration(counter.id), Some(10.s()));
}

#[test]
fn vile_phial_with_dormant_curio_reduces_cheese_healing_by_forty_five_point_five_percent() {
    let phial = item("item_vile_phial");
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral_curio(3, phial, Some(item("item_enhancement_quickened"))),
        Seat::dire(HeroId::AXE)
            .east(130)
            .level(30)
            .items(["item_heart", "item_cheese"])
            .refresh(),
    ])
    .seed(7)
    .build();
    for _ in 0..4 {
        s.hero(sven).attack(axe).until_hit().stop();
    }
    assert!(s.view(axe).has_effect_from(Inflictor::Item(phial)));
    s.hero(axe).set_pools(20, 100);
    assert!(s.view(axe).max_hp - s.view(axe).hp >= 2500);
    let ev = s.measure(axe, |s| {
        s.hero(axe).use_item("item_cheese").until_cast();
    });
    assert_eq!(ev.heals().on(axe).by(item("item_cheese")).total(), 1362);
}

#[test]
fn rattlecage_does_not_fire_at_invisible_enemies() {
    let (mut s, [axe, lina, pudge]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .neutral(3, "item_rattlecage", None)
            .passive(),
        Seat::dire(HeroId::LINA)
            .east(550)
            .level(6)
            .learn(AbilityId::LAGUNA_BLADE, 1)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(220)
            .item("item_invis_sword")
            .passive(),
    ])
    .with_fog()
    .seed(0)
    .build();
    s.hero(pudge).use_item("item_invis_sword").until_cast();
    s.wait_status(pudge, StatusFlags::INVISIBLE);
    assert!(!s.can_see(axe, pudge));

    let hp0 = s.view(pudge).hp;
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, axe)
        .until_cast();
    s.advance(1.s());
    assert_eq!(s.view(pudge).hp, hp0);
}

#[test]
fn helm_of_the_hivemind_does_not_count_tempest_double() {
    let helm = item("item_helm_of_the_hivemind");
    let (mut s, [aw, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(AbilityId::TEMPEST_DOUBLE, 1)
            .neutral(4, helm, None),
        Seat::dire(HeroId::AXE).east(400),
    ])
    .seed(7)
    .build();
    let before = s.view(aw).max_hp;
    let aw_id = s.view(aw).id;
    s.hero(aw)
        .cast_on(AbilityId::TEMPEST_DOUBLE, arena_east(120));
    s.wait_spawn(aw, "Tempest Double spawns with Hivemind", |u| {
        u.id != aw_id
            && u.kind == UnitKind::Hero
            && u.owner == Some(SlotId::new(aw.index() as u8).expect("slot"))
            && u.neutral.is_some_and(|n| n.artifact == Some(helm))
    });
    assert_eq!(s.view(aw).max_hp, before);
}

#[test]
fn item_demonicon_summons_lack_mana_break_last_will_and_purge() {
    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(6).item("item_demonicon"),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(10)
            .item(ItemId::DAGON_5)
            .passive(),
    ])
    .build();
    s.hero(sven).use_item("item_demonicon").until_cast();
    let summons = s.summons_on_team(sven, Team::Radiant);
    assert_eq!(summons.len(), 4);
    let archer = *summons
        .iter()
        .find(|&&u| s.unit_view(u).attack_range.to_int() > 300)
        .unwrap();
    let warrior = *summons
        .iter()
        .find(|&&u| s.unit_view(u).attack_range.to_int() <= 200)
        .unwrap();
    assert_eq!(
        s.unit_view(warrior).true_sight_radius().map(Fixed::to_int),
        Some(1000)
    );

    // Warrior Mana Break.
    let mana0 = s.view(lion).mana;
    s.unit(warrior).attack(lion).until_hit().stop();
    assert!(
        mana0 - s.view(lion).mana >= 40,
        "Warrior Mana Break burns >= 40 mana"
    );

    // Archer Purge slows Lion.
    let ms0 = s.view(lion).move_speed;
    s.unit(archer)
        .cast_on(NECRONOMICON_ARCHER_PURGE, lion)
        .until_cast();
    s.wait_until(2.s(), "Archer Purge slows Lion", |s| {
        s.view(lion).move_speed < ms0
    });

    // Lion kills Warrior with Dagon 5 -> Warrior Last Will deals >= 400 Magical damage to Lion.
    while s.unit_view(warrior).hp > 400 {
        s.hero(sven).damage_on(warrior, 350, DamageKind::Pure);
    }
    let ev = s.measure(lion, |s| {
        s.hero(lion)
            .use_item_on(ItemId::DAGON_5, warrior)
            .until_death_of(warrior);
        s.advance(100.ms());
    });
    let lw_dmg = ev.damaged(lion).kind(DamageKind::Magical).total();
    assert!(
        lw_dmg >= 400,
        "Warrior Last Will deals >= 400 Magical dmg (got {lw_dmg})"
    );
}

#[test]
#[allow(clippy::float_arithmetic)]
fn witchbane_dormant_curio_preserves_5_2_percent_max_mana_damage() {
    let witchbane = item("item_heavy_blade");
    let (mut s, [axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .neutral_curio(4, witchbane, None)
            .held(),
        Seat::dire(HeroId::LION)
            .east(120)
            .items(["item_energy_booster"; 6])
            .passive(),
    ])
    .seed(1)
    .build();
    let (max_mana, magic_resist) = (s.view(lion).max_mana, s.view(lion).magic_resist);
    assert!(max_mana >= 1800, "Lion max_mana={max_mana}");

    let res = s.hero(axe).attack(lion).until_hit_on(lion);
    let actual = res.damaged(lion).by_item(witchbane).amounts()[0];
    let mr = f64::from(magic_resist.raw) / f64::from(Fixed::ONE.raw);
    let expected = (f64::from(max_mana) * 0.052 * (1.0 - mr)).ceil() as i32;
    let truncated = (f64::from(max_mana) * 0.05 * (1.0 - mr)).ceil() as i32;
    assert!(expected > truncated);
    assert!(
        (expected - 1..=expected).contains(&actual),
        "Witchbane + Curio must deal 5.2% max mana ({expected}, vs 5%={truncated}), got {actual}"
    );
}

#[test]
fn harmonizer_spell_lifesteal_scales_per_ability_on_cooldown() {
    let (mut s, [lich, axe]) = TestServer::arena([
        Seat::rad(HeroId::LICH)
            .level(4)
            .skills(&[
                (AbilityId::FROST_BLAST, 1),
                (AbilityId::FROST_SHIELD, 1),
                (AbilityId::SINISTER_GAZE, 1),
            ])
            .item("item_dagon")
            .neutral(3, "item_harmonizer", None)
            .pools(40, 100),
        Seat::dire(HeroId::AXE).east(350),
    ])
    .seed(1)
    .passive()
    .build();

    // 0 abilities on CD (refresh fills Lich's starts-empty Death Charge) -> 0% spell lifesteal.
    s.hero(lich).refresh().set_pools(40, 100);
    let hp0 = s.view(lich).hp;
    s.hero(lich)
        .face_toward(axe)
        .use_item_on("item_dagon", axe)
        .until_hit();
    let gain_zero = s.view(lich).hp - hp0;

    // 2 abilities on CD -> 18% spell lifesteal (~54 HP on 300 post-MR).
    s.hero(lich).refresh().set_pools(40, 100);
    s.hero(lich)
        .cast_on(AbilityId::FROST_SHIELD, lich)
        .until_cast();
    s.hero(lich)
        .cast_on(AbilityId::FROST_BLAST, axe)
        .until_cast();
    s.expect_cooldown(lich, AbilityId::FROST_SHIELD);
    s.expect_cooldown(lich, AbilityId::FROST_BLAST);
    s.hero(lich).set_pools(40, 100);
    let hp1 = s.view(lich).hp;
    s.hero(lich).use_item_on("item_dagon", axe).until_hit();
    let gain_two = s.view(lich).hp - hp1;
    // Lich has two more abilities on cooldown. 18% of a 400 magical
    // Dagon against 27.25% resistance, with fractional HP before each hit.
    let extra = Fixed::from_int(400).mul_ratio(7275, 10000).scale_pct(18);
    assert!((extra.to_int()..=-(-extra).to_int()).contains(&(gain_two - gain_zero)));
}

#[test]
fn dotaoss_bug_harmonizer_counts_dagon_when_its_damage_lands() {
    let (mut s, [lich, axe]) = TestServer::arena([
        Seat::rad(HeroId::LICH)
            .level(4)
            .item("item_dagon")
            .neutral(3, "item_harmonizer", None)
            .pools(40, 100),
        Seat::dire(HeroId::AXE).east(350),
    ])
    .passive()
    .facing_each_other()
    .build();
    let hp0 = s.observe(lich).hp;
    s.hero(lich).use_item_on("item_dagon", axe).until_hit();
    // Lich's innate Death Charge begins at 0/3 charges recharging, which Harmonizer counts as 1
    // cooling ability -> 9% spell lifesteal on 291 magical Dagon damage (verified on Dota 7.42a).
    (s.observe(lich).hp - hp0).assert_in(Interval::data(
        "Lich Death Charge starts 0/3 recharging -> 1 cooling ability -> 9% of 291 magical damage",
        26..=27,
    ));
}

#[test]
fn harmonizer_mana_cost_reduction_ignores_zero_cooldown_abilities() {
    let (mut s, [wd, _]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(3)
            .learn(AbilityId::PARALYZING_CASK, 1)
            .neutral(3, "item_harmonizer", None),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .seed(1)
    .passive()
    .build();
    let cost_before = s.view(wd).ability_mana_cost(AbilityId::PARALYZING_CASK);
    s.hero(wd).learn(AbilityId::VOODOO_RESTORATION, 1);
    assert_eq!(
        s.view(wd).ability_mana_cost(AbilityId::PARALYZING_CASK),
        cost_before
    );
}

#[test]
fn vile_phial_toxic_tincture_scales_heal_reduction_by_illusion_potency() {
    let phial = item("item_vile_phial");
    let (mut s, [tb, axe]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .learn(AbilityId::CONJURE_IMAGE, 1)
            .item("item_moon_shard")
            .neutral(3, phial, Some(item("item_enhancement_brawny"))),
        Seat::dire(HeroId::AXE)
            .east(150)
            .items(["item_mekansm", "item_heart"])
            .no_auto_attack(),
    ])
    .seed(7)
    .build();
    s.hero(tb).cast(AbilityId::CONJURE_IMAGE).until_cast();
    let ill = s.require_unit(tb, |u| u.is_illusion);
    assert_eq!(
        s.unit_view(ill).neutral.and_then(|n| n.artifact),
        Some(phial)
    );
    s.hero(tb).at(arena_east(-1500)).stop();
    s.unit(ill).attack(axe);
    s.wait_effect(axe, EffectId::VILE_PHIAL_POISON);
    s.unit(ill).move_to(arena_east(-1500));
    s.hero(axe).set_pools(40, 100);
    let healed = s
        .measure(axe, |s| {
            s.hero(axe).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(axe)
        .total();
    assert_eq!(
        healed, 232,
        "20%-potency illusion scales Vile Phial heal reduction to 7%"
    );
}

#[test]
fn stormcrafter_bottled_lightning_emits_stormcrafter_item_proc() {
    let sc = item("item_stormcrafter");
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).neutral(3, sc, None),
        Seat::dire(HeroId::SVEN).east(300),
    ])
    .seed(7)
    .build();
    let m0 = s.checkpoint();
    s.wait_until(7.s(), "Stormcrafter emits ItemProc", |s| {
        s.events_for(axe).since(m0).item_procs().item(sc).any()
    });
}

#[test]
fn balmhook_triggers_on_healing_salve_and_stacks_without_overwriting() {
    let (mut s, [lina, axe, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .neutral(3, "item_balmhook", None)
            .item(ItemId::HEALING_SALVE),
        Seat::rad(HeroId::AXE).east(-180).pools(40, 100),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();
    s.hero(lina)
        .face_toward(axe)
        .use_item_on(ItemId::HEALING_SALVE, axe)
        .until_effect(axe, EffectId::MENDING);
    assert!(
        s.view(axe)
            .has_effect_from(Inflictor::Item(item("item_balmhook")))
    );
}

#[test]
fn dezun_bloodrite_charges_health_cost_on_active_item_casts() {
    let (mut s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(15)
            .max_abilities()
            .neutral(4, "item_dezun_bloodrite", None)
            .item(ItemId::DAGON),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .passive()
    .build();
    let hp0 = s.view(lina).hp;
    s.hero(lina).use_item_on(ItemId::DAGON, axe).until_cast();
    assert_eq!(hp0 - s.view(lina).hp, 30, "25% of Dagon L1 mana cost (120)");
}

#[test]
fn ceremonial_robe_aura_reduces_magic_resistance_on_enemy_creeps() {
    let (mut s, [lina, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA).neutral(3, "item_ceremonial_robe", None),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(lina, Team::Dire, s.view(lina).pos);
    s.hero(lina).at(arena_offset(1500, 0)).stop();
    s.wait_until(2.s(), "Ceremonial Robe aura fades out of range", |s| {
        !s.unit_view(creep)
            .has_effect_from(Inflictor::Item(item("item_ceremonial_robe")))
    });
    let mr_without = s.unit_view(creep).magic_resist;
    let creep_pos = s.unit_view(creep).pos;
    s.hero(lina).at(creep_pos).stop();
    s.wait_until(2.s(), "Ceremonial Robe aura reduces enemy creep MR", |s| {
        s.unit_view(creep).magic_resist < mr_without
    });
    let mr_with = s.unit_view(creep).magic_resist;
    assert!(
        mr_without - mr_with > Fixed::from_ratio(5, 100),
        "without={mr_without:?}, with={mr_with:?}"
    );
}

#[test]
fn dezun_bloodrite_aoe_pct_widens_dust_of_appearance_radius() {
    // Keep the 1120 separation outside ordinary Dust's 1050 radius. Dota
    // displaces a hero 500 west of the arena, so use its clear eastward line.
    let (mut s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .at(ARENA_WEST)
            .neutral(4, "item_dezun_bloodrite", None)
            .item(ItemId::DUST_OF_APPEARANCE),
        Seat::dire(HeroId::AXE).east(1120),
    ])
    .passive()
    .build();
    s.hero(lina)
        .use_item(ItemId::DUST_OF_APPEARANCE)
        .until_effect(axe, EffectId::DUST_OF_APPEARANCE);
    s.expect_effect(axe, EffectId::DUST_OF_APPEARANCE);
}

#[test]
fn conjurers_catalyst_triggers_multiple_times_and_does_not_damage_overheated_target() {
    let (mut s, [lina, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::LINA).level(18).max_abilities().neutral(
            4,
            "item_conjurers_catalyst",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::AXE).east(250).level(18).max_abilities(),
        Seat::dire(HeroId::SVEN).east(350).level(18).max_abilities(),
    ])
    .passive()
    .build();
    let ev = s.measure(sven, |s| {
        s.hero(lina)
            .cast_on(AbilityId::LAGUNA_BLADE, axe)
            .until_damage_on(sven);
        s.advance(0.5.s());
    });
    ev.damaged(axe)
        .by_item("item_conjurers_catalyst")
        .assert_none();
    assert_eq!(
        ev.damaged(sven)
            .by_item("item_conjurers_catalyst")
            .amounts(),
        [56; 3]
    );
}

#[test]
fn enchanters_bauble_first_tier3_craft_starts_at_10_pct_not_20_pct() {
    let brawny = Some(item("item_enhancement_brawny"));
    let (with_bauble, [axe_bauble, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).neutral(3, "item_enchanters_bauble", brawny),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();
    let (baseline, [axe_base, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).neutral(3, "item_stormcrafter", brawny),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();
    let ench_level = with_bauble
        .view(axe_bauble)
        .neutral
        .unwrap()
        .enchantment
        .unwrap()
        .level;
    let base_hp = [110, 170, 230][usize::from(ench_level - 1)];
    assert_eq!(
        with_bauble.view(axe_bauble).max_hp - baseline.view(axe_base).max_hp,
        base_hp / 10
    );
}

#[test]
fn demonicon_recast_kills_previous_summons() {
    let (mut s, [lina, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA).neutral(4, "item_demonicon", None),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();
    s.hero(lina).use_neutral().until_cast();
    assert_eq!(s.summons_of(lina).len(), 4);
    s.hero(lina).refresh().use_neutral().until_cast();
    assert_eq!(s.summons_of(lina).len(), 4);
}

#[test]
fn idol_of_screeauk_grants_phased_movement() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral(3, "item_idol_of_screeauk", None),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();
    s.hero(sven).use_neutral().until_cast();
    s.expect_status(sven, StatusFlags::PHASED);
}

#[test]
fn vile_phial_illusions_apply_toxic_tincture() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item(ItemId::MANTA)
            .neutral(3, "item_vile_phial", None),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(150, 0))
            .level(26)
            .item(ItemId::HEART),
    ])
    .preset(RulePreset::SoloMid)
    .seed(7)
    .build();
    let illus = s.spawn_manta_illusions(sven);
    s.hero(sven).at(RIVER + Vec2::from_ints(-1500, 0)).stop();
    for &illu in &illus {
        s.unit(illu).attack(axe);
    }
    let vp_id = item("item_vile_phial");
    s.wait_until(4.s(), "Vile Phial illusions apply Toxic Tincture", |s| {
        s.view(axe).has_effect_from(Inflictor::Item(vp_id))
    });
    assert!(s.view(axe).hp < s.view(axe).max_hp);
}

#[test]
fn stormcrafter_does_not_zap_invisible_enemy() {
    let (mut s, [axe, bh]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(RIVER)
            .level(15)
            .neutral(3, "item_stormcrafter", None),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .at(RIVER + Vec2::from_ints(1200, 0))
            .level(15)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .with_fog()
    .seed(7)
    .build();
    s.hero(bh).cast(AbilityId::SHADOW_WALK).until_cast();
    s.wait_status(bh, StatusFlags::INVISIBLE);
    s.hero(bh).at(RIVER + Vec2::from_ints(300, 0)).stop();
    s.hero(axe).stop();
    s.expect_status(bh, StatusFlags::INVISIBLE);
    s.measure(bh, |s| s.advance(7.s()))
        .damaged(bh)
        .by_item("item_stormcrafter")
        .assert_none();
}

#[test]
fn riftshadow_prism_spawns_full_hp_strong_illusion_surviving_hex() {
    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(15)
            .neutral(4, "item_riftshadow_prism", None)
            .pools(50, 100),
        Seat::dire(HeroId::LION)
            .at(RIVER + Vec2::from_ints(300, 0))
            .level(15)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(7)
    .passive()
    .build();
    s.hero(sven).use_neutral().until_cast();
    let illu = s.wait_spawn(sven, "Riftshadow Prism illusion", |u| {
        u.team == Team::Radiant && u.is_illusion
    });
    assert_eq!(s.unit_view(illu).hp, s.unit_view(illu).max_hp);
    s.hero(lion).cast_on(AbilityId::HEX, illu).until_cast();
    assert!(
        s.try_unit_view(illu).is_some_and(|u| u.hp > 0),
        "Strong Illusion survives Hex"
    );
}

#[test]
fn harmonizer_counts_recharging_shrapnel_charges_for_lifesteal_and_mana_cost() {
    let (mut s, [sniper, axe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(6)
            .skills(&[(AbilityId::SHRAPNEL, 1), (AbilityId::ASSASSINATE, 1)])
            .items(["item_dagon", "item_energy_booster"])
            .neutral(3, "item_harmonizer", None)
            .pools(40, 100),
        Seat::dire(HeroId::AXE).east(350),
    ])
    .passive()
    .facing_each_other()
    .build();

    // 1. Shrapnel at 3/3 full charges -> 0 abilities cooling -> 0% spell lifesteal on Dagon.
    let hp0 = s.observe(sniper).hp;
    s.hero(sniper).use_item_on("item_dagon", axe).until_hit();
    (s.observe(sniper).hp - hp0).assert_in(Interval::data(
        "0 abilities cooling -> 0% Harmonizer spell lifesteal (<=2 HP natural regen)",
        0..=2,
    ));

    // 2. Spend 1 Shrapnel charge (now 2/3 recharging, cast CD clears after 1s) -> 1 cooling (+9% LS).
    s.hero(sniper).refresh();
    s.hero(sniper)
        .cast_on(AbilityId::SHRAPNEL, arena_east(-300))
        .until_cast();
    s.advance(1.5.s());
    s.hero(sniper).set_pools(40, 100);
    let hp1 = s.observe(sniper).hp;
    s.hero(sniper).use_item_on("item_dagon", axe).until_hit();
    (s.observe(sniper).hp - hp1).assert_in(Interval::data(
        "recharging 2/3 Shrapnel counts as 1 cooling ability -> 9% of 291 magical damage",
        25..=29,
    ));
}

#[test]
fn harmonizer_ignores_active_items_on_cooldown_without_cooling_abilities() {
    let (mut s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(4)
            .items(["item_dagon", "item_blink"])
            .neutral(3, "item_harmonizer", None)
            .pools(40, 100),
        Seat::dire(HeroId::AXE).east(350),
    ])
    .passive()
    .facing_each_other()
    .build();

    // Put Blink on cooldown, then cast Dagon: with 0 hero abilities cooling, Harmonizer grants 0% LS.
    s.hero(lina)
        .use_item_on("item_blink", arena_east(20))
        .until_cast();
    s.advance(100.ms());
    s.hero(lina).set_pools(40, 100);
    let hp0 = s.observe(lina).hp;
    s.hero(lina).use_item_on("item_dagon", axe).until_hit();
    (s.observe(lina).hp - hp0).assert_in(Interval::data(
        "0 hero abilities cooling -> 0% Harmonizer spell lifesteal despite Blink & Dagon on CD",
        0..=2,
    ));
}

/// Vile Phial Toxic Tincture scales heal reduction by illusion `ItemPotency` (20% of -35% = -7%),
/// matching live Dota 7029 (verified: Mekansm 250 heal -> 232..234 on illusion vs 163 on hero).
#[test]
fn vile_phial_scales_heal_reduction_by_illusion_potency() {
    let phial = item("item_vile_phial");
    let (mut s, [tb, axe]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .learn(Ab::CONJURE_IMAGE, 1)
            .item("item_moon_shard")
            .neutral(3, phial, Some(item("item_enhancement_brawny"))),
        Seat::dire(HeroId::AXE)
            .east(150)
            .items(["item_mekansm", "item_heart"])
            .no_auto_attack(),
    ])
    .seed(7)
    .build();
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    let ill = s.illusion(tb, 0);
    s.hero(tb).at(arena_east(1500)).stop();
    s.unit(ill).attack(axe);
    s.wait_effect(axe, Ef::VILE_PHIAL_POISON);
    s.unit(ill).move_to(arena_east(1500));
    s.hero(axe).set_pools(40, 100);
    let healed = s
        .measure(axe, |s| {
            s.hero(axe).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(axe)
        .total();
    assert_eq!(
        healed, 232,
        "20%-potency illusion scales Vile Phial heal reduction to 7%"
    );
}

/// Fallen Sky's descent stuns the caster and makes them invulnerable (not ethereal; `R4-036`
/// pins `ethereal == false` separately).
#[test]
fn fallen_sky_stuns_and_makes_caster_invulnerable_during_descent() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_fallen_sky").passive(),
        Seat::dire(HeroId::SVEN).east(160).passive(),
    ])
    .build();
    s.hero(axe)
        .use_item_on("item_fallen_sky", arena_east(350))
        .until_cast();
    s.advance(166.ms());
    s.observe(axe).stunned.assert_true();
    s.observe(axe).invulnerable.assert_true();
}

/// Book of the Dead (rank three) summons two rank-three archers (1300 HP) and two rank-three
/// warriors (1600 HP), as Dota 7.42a does.
#[test]
fn book_of_the_dead_publishes_the_rank_three_unit_templates() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(6)
            .item("item_demonicon")
            .disarmed()
            .held(),
        Seat::dire(HeroId::PUDGE)
            .level(25)
            .east(300)
            .disarmed()
            .held(),
    ])
    .build();
    s.hero(sven).use_item("item_demonicon").until_cast();
    s.advance(100.ms());
    let mut units: Vec<_> = s
        .summons_of(sven)
        .into_iter()
        .map(|body| {
            let u = s.unit_view(body);
            (u.template.and_then(UnitTemplateId::key), u.max_hp)
        })
        .collect();
    units.sort_unstable();
    let archer = (Some("npc_dota_necronomicon_archer_3"), 1300);
    let warrior = (Some("npc_dota_necronomicon_warrior_3"), 1600);
    assert_eq!(units, [archer, archer, warrior, warrior]);
}

#[test]
fn hivemind_publishes_assimilated_with_its_own_modifier_identity() {
    let (s, [medusa, _]) = neutral_duel(
        HeroId::MEDUSA,
        HeroId::AXE,
        4,
        "item_helm_of_the_hivemind",
        Some(item_by_key("item_enhancement_timeless").unwrap()),
        false,
    );
    let artifact = item_by_key("item_helm_of_the_hivemind").unwrap();
    let keys: Vec<_> = s
        .view(medusa)
        .effects
        .iter()
        .filter(|e| e.inflictor == Some(Inflictor::Item(artifact)))
        .map(|e| effect_def(e.id).unwrap().key)
        .collect();
    assert!(
        !keys.is_empty()
            && keys
                .iter()
                .all(|&k| k == "modifier_item_helm_of_the_hivemind")
    );
}

#[test]
fn idol_of_screeauk_projects_its_own_false_flight_modifier() {
    let (mut s, [axe, _]) = neutral_duel(
        HeroId::AXE,
        HeroId::SVEN,
        3,
        "item_idol_of_screeauk",
        None,
        false,
    );
    let idol = item_by_key("item_idol_of_screeauk").unwrap();
    s.hero(axe).use_neutral().until_cast_within(1.s());
    let eff = s.view(axe).effect_from(Inflictor::Item(idol)).unwrap();
    assert_eq!(effect_def(eff.id).unwrap().key, "modifier_idol_of_screeauk");
}

/// Parity contract (code audit): Manta illusions inherit Dormant Curio's `+30%` artifact potency bonus
/// (`item_runtime/neutral.rs:500` explicitly returns `0` for illusions).
#[test]
#[ignore = "pv3 RED: R4-034 Dormant Curio +30% artifact potency is zeroed out on illusions (item_runtime/neutral.rs:500)"]
fn dormant_curio_bonus_potency_applies_to_manta_illusions() {
    let measure_ill_vp_dmg = |curio: bool| -> i32 {
        let mut seat = Seat::rad(HeroId::ANTIMAGE)
            .level(18)
            .item(ItemId::MANTA)
            .item("item_moon_shard");
        seat = if curio {
            seat.neutral_curio(3, "item_vile_phial", None)
        } else {
            seat.neutral(3, "item_vile_phial", None)
        };
        let (mut s, [am, foe]) = TestServer::arena([
            seat,
            Seat::dire(HeroId::PUDGE)
                .east(200)
                .level(18)
                .item(ItemId::HEART),
        ])
        .passive()
        .build();
        s.hero(am).use_item(ItemId::MANTA).until_cast();
        s.advance(200.ms());
        let ill = s.illusion(am, 0);
        s.unit(ill).at(arena_east(120)).hold();
        s.advance(100.ms());
        let m = s.checkpoint();
        // Vile Phial triggers its poison DoT after `required_hits` attacks, not on a single swing.
        s.unit(ill).attack(foe);
        s.wait_effect(foe, Ef::VILE_PHIAL_POISON);
        s.unit(ill).move_to(arena_east(-600));
        s.advance(4.5.s());
        s.events_for(am)
            .since(m)
            .damaged(foe)
            .by_item("item_vile_phial")
            .total()
    };

    let base_dot = measure_ill_vp_dmg(false);
    let curio_dot = measure_ill_vp_dmg(true);
    // Dormant Curio scales Manta illusion Vile Phial DoT by ~1.29x (+30% potency).
    assert!(
        base_dot >= 45,
        "control: base Vile Phial illusion DoT={base_dot}"
    );
    assert!(
        curio_dot * 100 >= base_dot * 120,
        "Dormant Curio +30% must apply to Manta illusion Vile Phial DoT (base={base_dot}, curio={curio_dot})"
    );
}
