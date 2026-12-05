//! Io (`npc_dota_hero_wisp`) Dota 7.42 end-to-end tests.

use bota_core::rules;
use bota_proto::{
    AbilityId, Cheat, EffectId, Fixed, HeroId, Inflictor, Order, TalentSlot, Target, Team, Vec2,
};

use crate::game::wire_id;

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard, stats_of};

fn wisp_fixture(enemy_offset: i32) -> HeroTestFixture {
    let mut fx = HeroTestFixture::new(HeroId::WISP, enemy_offset);
    fx.world.cheats = true;
    fx
}

#[test]
fn wisp_l1_stats_and_equilibrium_innate_scales_with_hp_fraction() {
    let mut fx = wisp_fixture(400);
    fx.step(2);
    let st_full = stats_of(&fx.world, fx.hero);
    assert_eq!(st_full.move_speed, Fixed::from_int(320));
    assert_eq!(st_full.attack_range, Fixed::from_int(500));
    assert_eq!(st_full.attributes.strength.to_int(), 19);
    assert_eq!(st_full.attributes.agility.to_int(), 14);
    assert_eq!(st_full.attributes.intelligence.to_int(), 21);
    // Equilibrium is 4 + 0.3 per hero level percent: 4.3% at level 1 (confirmed on the real
    // 7.42a server, where 100 Pure becomes 104.3 at full health).
    assert_eq!(
        st_full.magic_amp_bp,
        rules::NOMINAL_BP + 430,
        "at full HP, Equilibrium grants its whole outgoing damage amp"
    );
    assert_eq!(st_full.restoration_bp, rules::NOMINAL_BP);
    assert_eq!(st_full.outgoing_ally_heal_amp_bp, 0);

    let low_hp = st_full.max_hp.mul_ratio(1, 10);
    fx.world.health.get_mut(fx.hero).unwrap().hp = low_hp;
    fx.world.ensure_stats(fx.hero);
    let st_low = stats_of(&fx.world, fx.hero);
    // At 10% health the damage amp is 10% of 4.3%, the healing amps the other 90%.
    assert_eq!(st_low.magic_amp_bp, rules::NOMINAL_BP + 43);
    assert_eq!(st_low.restoration_bp, rules::NOMINAL_BP + 387);
    assert_eq!(st_low.outgoing_ally_heal_amp_bp, 387);
}

#[test]
fn equilibrium_amplifies_self_healing_once() {
    let mut fx = wisp_fixture(400);
    fx.set_level_and_skills(fx.hero, 30, []);
    let half_hp = stats_of(&fx.world, fx.hero).max_hp * Fixed::from_ratio(1, 2);
    fx.world.health.get_mut(fx.hero).expect("health").hp = half_hp;
    fx.world.ensure_stats(fx.hero);

    fx.world.heal_from_ability(
        fx.hero,
        fx.hero,
        AbilityId::WISP_TETHER,
        Fixed::from_int(100),
    );

    assert_eq!(fx.hp(fx.hero) - half_hp, Fixed::from_ratio(213, 2));
}

#[test]
fn tether_links_matches_speed_transfers_hp_mana_slows_beam_and_breaks() {
    let mut fx = wisp_fixture(250);
    fx.set_level_and_skills(fx.hero, 10, [4, 0, 0, 0, 0, 0, 4, 1]);

    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (500, 0));
    let ally_ms_before = stats_of(&fx.world, ally).move_speed;
    fx.world.health.get_mut(ally).unwrap().hp = Fixed::from_int(200);
    fx.world.mana.get_mut(ally).unwrap().mana = Fixed::from_int(50);

    let v_before = fx.world.view_full();
    let io_view_before = v_before
        .units
        .iter()
        .find(|u| u.id == wire_id(fx.hero))
        .expect("io view");
    assert!(io_view_before.abilities.len() <= bota_proto::game_limits::MAX_ABILITY_SLOTS);
    assert!(
        io_view_before
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::WISP_TETHER)
    );
    assert!(
        !io_view_before
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::WISP_TETHER_BREAK)
    );

    fx.cast_hero_projected(AbilityId::WISP_TETHER, Target::Unit(wire_id(ally)));
    fx.step(5);

    assert!(fx.world.is_wisp_tethered(fx.hero));
    assert!(fx.has_effect(fx.hero, EffectId::WISP_TETHER));
    assert!(fx.has_effect(ally, EffectId::WISP_TETHER_HASTE));
    // The ally runs at Io's speed, 364 (real 7.42a server: 325 -> 364 for both).
    assert_eq!(stats_of(&fx.world, ally).move_speed, Fixed::from_int(364));
    assert_eq!(
        stats_of(&fx.world, ally).move_speed,
        stats_of(&fx.world, fx.hero).move_speed
    );
    assert_eq!(ally_ms_before, Fixed::from_int(325));

    let v_during = fx.world.view_full();
    let io_view_during = v_during
        .units
        .iter()
        .find(|u| u.id == wire_id(fx.hero))
        .expect("io view");
    assert!(io_view_during.abilities.len() <= bota_proto::game_limits::MAX_ABILITY_SLOTS);
    assert!(
        !io_view_during
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::WISP_TETHER)
    );
    assert!(
        io_view_during
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::WISP_TETHER_BREAK)
    );

    // Heal Io (even at full HP!) -> transfers 115% HP to tethered ally!
    let mut control = fx.world.clone();
    let initial_mana = Fixed::from_int(50);
    fx.world.mana.get_mut(fx.hero).unwrap().mana = initial_mana;
    control.mana.get_mut(fx.hero).unwrap().mana = initial_mana;
    crate::game::systems::restoration::heal_from(
        None,
        fx.hero,
        Fixed::from_int(200),
        None,
        &fx.world.stats,
        &mut fx.world.health,
        &mut fx.world.modifiers,
    );
    fx.world.restore_mana(fx.hero, Fixed::from_int(100), None);
    fx.step(2);
    super::hero_harness::step_ticks(&mut control, 2);
    // Rank-four Tether shares 115% of the 200 heal and the 100 mana restore.
    assert_eq!(
        fx.hp(ally) - super::hero_harness::hp_of(&control, ally),
        Fixed::from_int(230)
    );
    assert_eq!(
        fx.world.mana.get(ally).unwrap().mana - control.mana.get(ally).unwrap().mana,
        Fixed::from_int(115)
    );

    // Enemy crossing tether beam gets slowed (+ Shard deals DPS).
    grant_shard(&mut fx.world, fx.hero);
    let mid = Vec2 {
        x: Fixed {
            raw: (fx.pos(fx.hero).x.raw + fx.pos(ally).x.raw) / 2,
        },
        y: fx.pos(fx.hero).y,
    };
    fx.world.transform.get_mut(fx.foe).unwrap().pos = mid;
    let damage = fx.step_hits_of(20, fx.foe, Inflictor::Ability(AbilityId::WISP_TETHER));
    assert!(fx.has_effect(fx.foe, EffectId::WISP_TETHER_SLOW));
    // Shard deals 120 Magical per second in half-second beats. Full-health
    // level-ten Equilibrium adds 7%, then Pudge resists 27%.
    assert_eq!(damage, [47]);

    fx.cast_hero_projected(AbilityId::WISP_TETHER_BREAK, Target::None);
    fx.step(2);
    assert!(!fx.world.is_wisp_tethered(fx.hero));
    assert!(!fx.has_effect(fx.hero, EffectId::WISP_TETHER));
    assert!(!fx.has_effect(ally, EffectId::WISP_TETHER_HASTE));
}

#[test]
fn spirits_orbit_in_out_explode_on_hero_and_scepter_passive_spawn() {
    let mut fx = wisp_fixture(425);
    fx.set_level_and_skills(fx.hero, 15, [0, 4, 0, 4, 4, 0, 0, 1]);

    fx.cast_hero_projected(AbilityId::WISP_SPIRITS, Target::None);
    fx.step(3);
    assert!(fx.has_effect(fx.hero, EffectId::WISP_SPIRITS));
    let r_start = fx
        .world
        .wisp_spirits_radius(fx.hero)
        .expect("spirits active");

    fx.cast_hero_projected(AbilityId::WISP_SPIRITS_IN, Target::None);
    fx.step(20);
    let r_in = fx
        .world
        .wisp_spirits_radius(fx.hero)
        .expect("spirits active");
    assert!(
        r_in < r_start,
        "Spirits In must decrease orbit radius ({r_in} < {r_start})"
    );

    fx.cast_hero_projected(AbilityId::WISP_SPIRITS_OUT, Target::None);
    fx.step(30);
    let r_out = fx
        .world
        .wisp_spirits_radius(fx.hero)
        .expect("spirits active");
    assert!(
        r_out > r_in,
        "Spirits Out must increase orbit radius ({r_out} > {r_in})"
    );

    grant_scepter(&mut fx.world, fx.hero);
    fx.world.fill_pools(fx.hero);
    let io_pos = fx.pos(fx.hero);
    // Put a stationary target on a live particle’s path. The preceding
    // direction checks already exercise radius changes through player orders.
    fx.world.set_order(fx.hero, crate::game::UnitOrder::Stand);
    fx.world.set_order(fx.foe, crate::game::UnitOrder::Stand);
    let orbit = &mut fx.world.wisp.spirits[0];
    let particle = orbit.wisps.iter().flatten().next().unwrap();
    orbit.angle_mdeg = -particle.offset_mdeg;
    let radius = orbit.radius;
    fx.world.transform.get_mut(fx.foe).unwrap().pos = Vec2 {
        x: io_pos.x + radius,
        y: io_pos.y,
    };
    // Rank-four Spirits deal 90 Magical to a hero. Full-health level-15
    // Equilibrium adds 8.5%, then Pudge resists 27%.
    let damage = fx.step_hits_of(60, fx.foe, Inflictor::Ability(AbilityId::WISP_SPIRITS));
    assert!(!damage.is_empty());
    assert!(damage.iter().all(|&amount| amount == 72), "{damage:?}");
}

#[test]
fn overcharge_buffs_io_and_tethered_ally_with_as_spell_amp_and_pct_regen() {
    let mut fx = wisp_fixture(500);
    fx.set_level_and_skills(fx.hero, 20, [4, 0, 4, 0, 0, 0, 4, 1]);
    fx.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(1),
        },
    ); // L10R: +1s Overcharge duration
    fx.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(5),
        },
    ); // L20R: +0.2% max HP regen

    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    let io_as_before = stats_of(&fx.world, fx.hero).attack_speed;
    let ally_as_before = stats_of(&fx.world, ally).attack_speed;
    let ally_regen_before = stats_of(&fx.world, ally).hp_regen;

    fx.cast_hero_projected(AbilityId::WISP_TETHER, Target::Unit(wire_id(ally)));
    fx.step(3);
    fx.cast_hero_projected(AbilityId::WISP_OVERCHARGE, Target::None);
    fx.step(3);

    assert!(fx.has_effect(fx.hero, EffectId::WISP_OVERCHARGE));
    assert!(fx.has_effect(ally, EffectId::WISP_OVERCHARGE));
    // Overcharge L4 grants 110 attack speed to both.
    assert_eq!(
        stats_of(&fx.world, fx.hero).attack_speed,
        io_as_before + Fixed::from_int(110)
    );
    assert_eq!(
        stats_of(&fx.world, ally).attack_speed,
        ally_as_before + Fixed::from_int(110)
    );
    assert!(stats_of(&fx.world, ally).hp_regen > ally_regen_before);
}

#[test]
fn relocate_teleports_io_and_tethered_ally_globally_and_returns_after_12s() {
    let mut fx = wisp_fixture(500);
    fx.set_level_and_skills(fx.hero, 25, [4, 0, 0, 0, 0, 3, 4, 1]);
    fx.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(7),
        },
    ); // L25R: -2s Relocate cast delay

    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    let origin = fx.pos(fx.hero);
    let dest = Vec2 {
        x: origin.x + Fixed::from_int(1500),
        y: origin.y + Fixed::from_int(500),
    };

    fx.cast_hero_projected(AbilityId::WISP_TETHER, Target::Unit(wire_id(ally)));
    fx.step(3);
    fx.cast_hero_projected(AbilityId::WISP_RELOCATE, Target::Pos(dest));
    fx.step(35);

    let io_after = fx.pos(fx.hero);
    let ally_after = fx.pos(ally);
    assert!(io_after.distance_squared(dest) < origin.distance_squared(dest) / 4);
    assert!(ally_after.distance_squared(dest) < origin.distance_squared(dest) / 4);
    assert!(fx.has_effect(fx.hero, EffectId::WISP_RELOCATE_RETURN));

    fx.step(365);
    let io_ret = fx.pos(fx.hero);
    let ally_ret = fx.pos(ally);
    assert!(io_ret.distance_squared(origin) < dest.distance_squared(origin) / 4);
    assert!(ally_ret.distance_squared(origin) < dest.distance_squared(origin) / 4);
}

#[test]
fn wisp_reset_hero_clears_runtime_state() {
    let mut fx = wisp_fixture(400);
    fx.set_level_and_skills(fx.hero, 12, [4, 4, 0, 4, 4, 2, 4, 1]);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    fx.cast_hero_projected(AbilityId::WISP_TETHER, Target::Unit(wire_id(ally)));
    fx.cast_hero_projected(AbilityId::WISP_SPIRITS, Target::None);
    fx.step(5);
    assert!(!fx.world.wisp.tethers.is_empty());
    assert!(!fx.world.wisp.spirits.is_empty());

    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    fx.step(2);
    assert!(fx.world.wisp.tethers.is_empty());
    assert!(fx.world.wisp.spirits.is_empty());
    assert!(fx.world.wisp.relocates.is_empty());
}

#[test]
fn crowded_draft_keeps_tether_and_both_spirit_directions_castable() {
    let mut ad = HeroTestFixture::drafted(
        [
            AbilityId::WISP_TETHER,
            AbilityId::WISP_SPIRITS,
            AbilityId::RAZE_NEAR,
        ],
        AbilityId::FALSE_PROMISE,
    );
    ad.order(
        0,
        Order::Cheat {
            cheat: Cheat::Levels { count: 29 },
        },
    );
    for id in [
        AbilityId::WISP_TETHER,
        AbilityId::WISP_SPIRITS,
        AbilityId::FALSE_PROMISE,
        AbilityId::RAZE_NEAR,
    ] {
        let slot = ad.projected_slot(id);
        ad.order(0, Order::Learn { slot });
        assert_eq!(ad.world.carried_level(ad.hero, id), 1);
    }
    grant_shard(&mut ad.world, ad.hero);
    grant_scepter(&mut ad.world, ad.hero);
    assert_eq!(ad.world.carried_level(ad.hero, AbilityId::DIVINERS_DECK), 1);
    let ally = ad.spawn_seated(2, Team::Radiant, HeroId::SVEN, (175, 0));
    let tether_slot = ad.projected_slot(AbilityId::WISP_TETHER);
    let rain_slot = ad.projected_slot(AbilityId::RAIN_OF_DESTINY);
    ad.cast_hero_projected(AbilityId::WISP_TETHER, Target::Unit(wire_id(ally)));
    ad.step(12);
    assert_eq!(ad.projected_slot(AbilityId::WISP_TETHER_BREAK), tether_slot);
    assert_eq!(ad.projected_slot(AbilityId::RAIN_OF_DESTINY), rain_slot);
    ad.cast_hero_projected(AbilityId::WISP_TETHER_BREAK, Target::None);
    ad.step(2);
    assert!(!ad.world.is_wisp_tethered(ad.hero));
    assert_eq!(ad.projected_slot(AbilityId::WISP_TETHER), tether_slot);

    let radius_slot = ad.projected_slot(AbilityId::WISP_SPIRITS_IN);
    let radius = ad.world.wisp_spirits_radius(ad.hero).unwrap();
    ad.cast_hero_projected(AbilityId::WISP_SPIRITS_IN, Target::None);
    ad.step(5);
    assert!(ad.world.wisp_spirits_radius(ad.hero).unwrap() < radius);
    assert_eq!(ad.projected_slot(AbilityId::WISP_SPIRITS_OUT), radius_slot);
    ad.cast_hero_projected(AbilityId::WISP_SPIRITS_OUT, Target::None);
    ad.step(16);
    assert!(ad.world.wisp_spirits_radius(ad.hero).unwrap() > radius);
    let at = ad.pos(ad.hero);
    ad.cast_hero_projected(AbilityId::RAIN_OF_DESTINY, Target::Pos(at));
    ad.step(15);
    assert!(!ad.world.owned_effects.records.rain_zones.is_empty());
}

#[test]
fn spirits_detonate_at_natural_expiry_without_a_hero_collision() {
    let mut fx = wisp_fixture(2000);
    fx.set_level_and_skills(fx.hero, 10, [0, 4, 0, 4, 4, 0, 0, 1]);
    fx.cast_hero_projected(AbilityId::WISP_SPIRITS, Target::None);
    fx.step(5);
    let orbit = &mut fx.world.wisp.spirits[0];
    orbit.angle_mdeg = 0;
    orbit.remaining_ticks = 1;
    fx.world.transform.get_mut(fx.foe).unwrap().pos = fx.pos(fx.hero) + Vec2::from_ints(625, 0);
    let before = fx.hp(fx.foe);
    fx.step(1);
    assert!(fx.hp(fx.foe) < before);
    assert_eq!(fx.world.wisp_spirits_count(fx.hero), 0);
}

#[test]
fn scepter_detonation_restarts_only_the_passive_spawn_timer() {
    let mut fx = wisp_fixture(2000);
    fx.set_level_and_skills(fx.hero, 10, [0, 4, 0, 4, 4, 0, 0, 1]);
    grant_scepter(&mut fx.world, fx.hero);
    fx.step(155);
    assert_eq!(fx.world.wisp_spirits_count(fx.hero), 5);
    fx.cast_hero_projected(AbilityId::WISP_SPIRITS, Target::None);
    fx.step(10);
    assert_eq!(fx.world.wisp_spirits_count(fx.hero), 0);
    fx.step(30);
    assert_eq!(fx.world.wisp_spirits_count(fx.hero), 1);
    assert_eq!(fx.world.wisp.spirits.len(), 1);
}

#[test]
fn spirits_do_not_collide_with_banished_heroes() {
    let mut fx = wisp_fixture(400);
    fx.set_level_and_skills(fx.hero, 10, [0, 4, 0, 4, 4, 0, 0, 1]);
    fx.world.apply_ability_mod(
        fx.foe,
        bota_core::ModifierKind::MantaPhase,
        Some(fx.foe),
        AbilityId::WISP_SPIRITS,
        Some(20),
    );
    fx.world.ensure_stats(fx.foe);
    fx.cast_hero_projected(AbilityId::WISP_SPIRITS, Target::None);
    fx.step(2);
    assert_eq!(fx.world.wisp_spirits_count(fx.hero), 1);
}

#[test]
fn tether_shares_mana_restored_without_a_heal_event_and_unlinks_on_team_change() {
    let mut fx = wisp_fixture(2000);
    fx.set_level_and_skills(fx.hero, 10, [4, 0, 0, 0, 0, 0, 4, 1]);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    fx.cast_hero_projected(AbilityId::WISP_TETHER, Target::Unit(wire_id(ally)));
    fx.step(6);
    fx.world.mana.get_mut(ally).unwrap().mana = Fixed::ZERO;
    let maximum = stats_of(&fx.world, fx.hero).max_mana;
    let pool = fx.world.mana.get_mut(fx.hero).unwrap();
    pool.mana = maximum;
    assert_eq!(pool.restore(Fixed::from_int(100), maximum), Fixed::ZERO);
    fx.step(1);
    assert!(fx.world.mana.get(ally).unwrap().mana >= Fixed::from_int(115));
    fx.world.set_team(ally, Team::Dire);
    fx.step(1);
    assert!(!fx.world.is_wisp_tethered(fx.hero));
    assert!(!fx.has_effect(ally, EffectId::WISP_TETHER_HASTE));
    assert!(!fx.has_effect(fx.hero, EffectId::WISP_TETHER));
}

#[test]
fn relocate_self_cast_warns_enemies_at_the_fountain_without_revealing_origin() {
    let mut fx = wisp_fixture(3500);
    fx.set_level_and_skills(fx.hero, 6, [0, 0, 0, 0, 0, 1, 0, 1]);
    fx.world.all_vision = false;
    fx.world.refresh_sight();
    let origin = fx.pos(fx.hero);
    let destination = bota_core::fountain_landing_aim(fx.world.map, Team::Radiant);
    fx.cast_hero_projected(AbilityId::WISP_RELOCATE, Target::Unit(wire_id(fx.hero)));
    fx.step(5);
    let dire = fx.world.view(Team::Dire);
    assert!(!dire.units.iter().any(|unit| unit.id == wire_id(fx.hero)));
    assert_eq!(dire.relocate_warnings.len(), 1);
    assert_eq!(dire.relocate_warnings[0].destination, destination);
    assert_eq!(fx.pos(fx.hero), origin);
}

#[test]
fn relocate_leash_interrupts_the_outbound_delay_and_banish_prevents_return() {
    let mut fx = wisp_fixture(3500);
    fx.set_level_and_skills(fx.hero, 6, [0, 0, 0, 0, 0, 1, 0, 1]);
    let origin = fx.pos(fx.hero);
    let destination = origin + Vec2::from_ints(1200, 800);
    let target = Target::Pos(destination);
    fx.cast_hero_projected(AbilityId::WISP_RELOCATE, target);
    fx.step(5);
    fx.world.apply_ability_mod(
        fx.hero,
        bota_core::ModifierKind::StatMod {
            effect: EffectId::POUNCE_LEASH,
            delta: bota_core::StatDelta::ZERO,
            flags: bota_core::ModFlags::LEASHED,
            stackable: false,
        },
        Some(fx.foe),
        AbilityId::POUNCE,
        Some(150),
    );
    fx.step(115);
    assert!(fx.world.view(Team::Dire).relocate_warnings.is_empty());
    assert_eq!(fx.pos(fx.hero), origin);
    fx.world
        .remove_modifiers_where(fx.hero, crate::game::RemovalReason::Teardown, |_| true);
    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::Refresh,
        },
    );
    fx.cast_hero_projected(AbilityId::WISP_RELOCATE, target);
    fx.step(110);
    let relocated = fx.pos(fx.hero);
    assert_ne!(relocated, origin);
    let remaining = fx.world.wisp.relocates[0].ticks_left;
    fx.step(remaining - 5);
    fx.world.apply_ability_mod(
        fx.hero,
        bota_core::ModifierKind::MantaPhase,
        Some(fx.hero),
        AbilityId::WISP_RELOCATE,
        Some(10),
    );
    fx.step(5);
    assert_eq!(fx.pos(fx.hero), relocated);
    assert!(fx.world.wisp.relocates.is_empty());
}

#[test]
fn tether_shard_heals_from_resolved_beam_damage_without_slowing_bkb() {
    use super::hero_harness::give_item;
    use bota_proto::{EventKind, Inflictor, SlotId};

    let mut fx = wisp_fixture(600);
    fx.set_level_and_skills(fx.hero, 10, [4, 0, 0, 0, 0, 0, 4, 0]);
    grant_shard(&mut fx.world, fx.hero);
    let bkb = bota_core::item_by_key("item_black_king_bar").unwrap();
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb);
    fx.use_item(1, 0, Target::None);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (300, 0));
    fx.cast_hero_projected(AbilityId::WISP_TETHER, Target::Unit(wire_id(ally)));
    fx.step(4);
    fx.world.transform.get_mut(fx.foe).unwrap().pos = fx.mid + Vec2::from_ints(150, 0);
    fx.world.health.get_mut(fx.hero).unwrap().hp = Fixed::from_int(300);
    let before_speed = stats_of(&fx.world, fx.foe).move_speed;
    let beam = Some(Inflictor::Ability(AbilityId::WISP_TETHER));
    let mut damage = 0;
    let mut healing = 0;
    for _ in 0..16 {
        for event in fx.world.step() {
            match event.kind() {
                EventKind::Damaged {
                    amount,
                    inflictor,
                    target,
                    ..
                } if target == wire_id(fx.foe) && inflictor == beam => damage += amount,
                EventKind::Healed {
                    amount,
                    inflictor,
                    target,
                    ..
                } if target == wire_id(fx.hero) && inflictor == beam => healing += amount,
                _ => {}
            }
        }
    }
    assert!(stats_of(&fx.world, fx.foe).spell_immune);
    assert_eq!(stats_of(&fx.world, fx.foe).move_speed, before_speed);
    // Shard deals 120 DPS in half-second beats and returns half the paid damage.
    let resistance = stats_of(&fx.world, fx.foe).magic_resist_bp;
    let paid = bota_core::Damage::whole(60).basis_points(10_000 - resistance);
    assert_eq!(damage, paid.ceil());
    assert_eq!(healing, paid.percent(50).floor());
}

#[test]
fn a_spirit_tracks_each_creep_touch_cooldown_independently() {
    use super::hero_harness::spawn_creep;
    use bota_proto::EventKind;

    let mut fx = wisp_fixture(2000);
    fx.set_level_and_skills(fx.hero, 10, [0, 4, 0, 4, 4, 0, 0, 1]);
    fx.cast_hero_projected(AbilityId::WISP_SPIRITS, Target::None);
    let first = spawn_creep(&mut fx.world, Team::Dire, fx.mid + Vec2::from_ints(425, 0));
    let second = spawn_creep(&mut fx.world, Team::Dire, fx.mid + Vec2::from_ints(425, 35));
    let count_hits = |events: Vec<crate::game::Event>| {
        events.iter().filter(|event| matches!(event.kind(),
            EventKind::Damaged { target, .. } if [wire_id(first), wire_id(second)].contains(&target)
        )).count()
    };
    fx.world.wisp.spirits[0].angle_mdeg = 0;
    assert_eq!(count_hits(fx.world.step()), 2);
    fx.world.wisp.spirits[0].angle_mdeg = 0;
    assert_eq!(count_hits(fx.world.step()), 0);
}

#[test]
fn relocate_leaves_a_tethered_lane_creep_and_refuses_duelists() {
    use super::hero_harness::spawn_creep;

    let mut fx = wisp_fixture(3000);
    fx.set_level_and_skills(fx.hero, 25, [4, 0, 0, 0, 0, 3, 4, 1]);
    fx.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(7),
        },
    ); // L25R: -2s Relocate cast delay

    let origin = fx.pos(fx.hero);
    let dest = origin + Vec2::from_ints(1500, 600);
    let creep = spawn_creep(
        &mut fx.world,
        Team::Radiant,
        origin + Vec2::from_ints(150, 0),
    );
    fx.world.set_order(creep, crate::game::UnitOrder::Stand);

    fx.cast_hero_projected(AbilityId::WISP_TETHER, Target::Unit(wire_id(creep)));
    fx.step(3);
    assert!(fx.world.is_wisp_tethered(fx.hero));
    let creep_pos = fx.pos(creep);
    fx.cast_hero_projected(AbilityId::WISP_RELOCATE, Target::Pos(dest));
    fx.step(35);

    assert_eq!(fx.pos(fx.hero), dest, "Io must relocate to destination");
    assert_eq!(
        fx.pos(creep),
        creep_pos,
        "the tethered lane creep stays behind"
    );

    fx.step(365);
    assert_eq!(
        fx.pos(fx.hero),
        origin,
        "Io must return to origin after 12s"
    );
    assert_eq!(
        fx.pos(creep),
        creep_pos,
        "Io's return leaves the creep in place"
    );

    assert!(
        !fx.world.is_wisp_tethered(fx.hero),
        "Relocate moved Io beyond the lane creep's tether range"
    );

    // Duel-locked tethered ally must NOT be extracted by Relocate.
    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::Refresh,
        },
    );
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    let enemy_lc = fx.spawn_seated(3, Team::Dire, HeroId::LEGION_COMMANDER, (320, 0));
    fx.set_level_and_skills(enemy_lc, 6, [0, 0, 0, 1, 1]);
    fx.cast_hero_projected(AbilityId::WISP_TETHER, Target::Unit(wire_id(ally)));
    fx.step(3);
    fx.cast_hero_projected(AbilityId::WISP_RELOCATE, Target::Pos(dest));
    fx.step(5);
    fx.cast(3, 3, Target::Unit(wire_id(ally)));
    fx.step(35);

    assert!(fx.world.in_duel(ally), "ally must remain locked in Duel");
    assert_eq!(fx.pos(fx.hero), dest, "Io still relocates");
    assert!(
        fx.pos(ally).distance_squared(origin) < dest.distance_squared(origin) / 4,
        "Duel-locked ally must not be relocated out of Duel"
    );
}

fn setup_mutual_tether_double() -> (HeroTestFixture, crate::game::Entity) {
    use crate::game::Command;
    use bota_proto::SlotId;
    let mut ad = HeroTestFixture::draft(
        HeroId::WISP,
        [
            AbilityId::WISP_TETHER,
            AbilityId::FIREBLAST,
            AbilityId::FADE_BOLT,
        ],
        AbilityId::TEMPEST_DOUBLE,
    );
    ad.world.transform.get_mut(ad.foe).unwrap().pos = ad.mid + Vec2::from_ints(350, 0);
    for seat in [0, 1] {
        ad.order(
            seat,
            Order::Cheat {
                cheat: Cheat::Levels { count: 29 },
            },
        );
    }
    for id in [AbilityId::WISP_TETHER, AbilityId::TEMPEST_DOUBLE] {
        let slot = ad.projected_slot(id);
        ad.order(0, Order::Learn { slot });
    }
    ad.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(6),
        },
    );
    ad.cast_hero_projected(
        AbilityId::TEMPEST_DOUBLE,
        Target::Pos(ad.mid + Vec2::from_ints(150, 0)),
    );
    ad.step(10);
    let double = ad
        .world
        .arc_warden
        .doubles
        .iter()
        .find(|d| d.main == ad.hero)
        .expect("Tempest Double spawned")
        .body;
    ad.world.set_order(double, crate::game::UnitOrder::Stand);
    ad.cast_hero_projected(AbilityId::WISP_TETHER, Target::Unit(wire_id(double)));
    ad.step(10);
    let slot = super::hero_harness::projected_slot(&ad.world, double, AbilityId::WISP_TETHER);
    ad.world.advance_checked(&[Command {
        slot: SlotId(0),
        unit: Some(wire_id(double)),
        order: Order::Cast {
            slot,
            target: Target::Unit(wire_id(ad.hero)),
        },
        queue: false,
        seq: 0,
    }]);
    ad.step(10);
    (ad, double)
}

#[test]
fn mutual_tether_with_tempest_double_does_not_loop_damage_waves() {
    let (mut ad, double) = setup_mutual_tether_double();
    assert_eq!(ad.world.wisp_tether_ally(ad.hero), Some(double));
    assert_eq!(ad.world.wisp_tether_ally(double), Some(ad.hero));

    ad.world.transform.get_mut(ad.foe).unwrap().pos = ad.pos(ad.hero) + Vec2::from_ints(250, 0);
    ad.world.refresh_sight();
    ad.draft_order(Order::Attack {
        target: Target::Unit(wire_id(ad.foe)),
    });
    let mut hits = Vec::new();
    for _ in 0..30 {
        for event in ad.world.step() {
            if let bota_proto::EventKind::Damaged {
                source: Some(src),
                target,
                amount,
                ..
            } = event.kind()
                && target == wire_id(ad.foe)
                && amount > 0
            {
                hits.push(src);
            }
        }
    }
    assert!(hits.contains(&wire_id(ad.hero)), "Io attack must land");
    assert!(
        hits.contains(&wire_id(double)),
        "tethered Double follow-up attack must land once without looping"
    );
}

#[test]
fn tether_relays_multiple_genuine_same_tick_attacks() {
    let mut fx = HeroTestFixture::new(HeroId::WISP, 400);
    fx.set_level_and_skills(fx.hero, 25, [4, 0, 0, 0, 0]);
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(6)));
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (150, 0));
    fx.world.transform.get_mut(fx.foe).unwrap().pos = fx.pos(fx.hero) + Vec2::from_ints(250, 0);
    fx.world.refresh_stats();
    fx.world.refresh_sight();
    assert!(fx.world.begin_ability(
        fx.hero,
        bota_proto::AbilitySlot(0),
        Target::Unit(wire_id(ally))
    ));
    fx.step(3);
    assert_eq!(fx.world.wisp_tether_ally(fx.hero), Some(ally));

    let mut attack = crate::game::Hit::spell(
        Some(ally),
        None,
        fx.foe,
        80,
        bota_proto::DamageKind::Physical,
        rules::NOMINAL_BP,
    );
    attack.attack = true;
    attack.spell = false;
    fx.world.hits.push_back(attack);
    fx.world.hits.push_back(attack);
    let io_followups = fx
        .world
        .step()
        .into_iter()
        .filter(|event| {
            matches!(
                event.kind(),
                bota_proto::EventKind::Damaged {
                    source: Some(src),
                    target,
                    inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::WISP_TETHER)),
                    ..
                } if src == wire_id(fx.hero) && target == wire_id(fx.foe)
            )
        })
        .count();
    assert_eq!(
        io_followups, 2,
        "two genuine same-tick ally attacks must each trigger an Io Tether follow-up"
    );
}
