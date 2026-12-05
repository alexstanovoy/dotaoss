//! End-to-end simulation tests for Outworld Destroyer (`npc_dota_hero_obsidian_destroyer`, Dota 7.42).

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, AbilitySlot, Attribute, DamageKind, EffectId, Fixed, HeroId, TalentSlot, Target,
    Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard, spawn_creep, stats_of};
use crate::game::{Hit, Modifier, RemovalReason, TeardownReason, UnitOrder, wire_id};

#[test]
fn obsidian_destroyer_l1_stats_match_742_vpk_and_replay() {
    let f = HeroTestFixture::new(HeroId::OBSIDIAN_DESTROYER, 400);
    let st = stats_of(&f.world, f.hero);

    // INT primary, STR 21, AGI 17, INT 30; HP 200 + 21*20 = 620; MP 75 + 30*12 = 435;
    // MS 315, Range 450, Projectile speed 900, BAT 1900ms.
    assert_eq!(st.primary, Some(Attribute::Intelligence));
    assert_eq!(st.attributes.strength, Fixed::from_int(21));
    assert_eq!(st.attributes.agility, Fixed::from_int(17));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(30));
    assert_eq!(st.max_hp, Fixed::from_int(620));
    assert_eq!(st.max_mana, Fixed::from_int(435));
    assert_eq!(st.move_speed, Fixed::from_int(315));
    assert_eq!(st.attack_range, Fixed::from_int(450));
    assert_eq!(st.projectile_speed, Some(Fixed::from_int(900)));
    assert_eq!(st.attack_time, 1900);
    assert_eq!(f.world.carried_level(f.hero, AbilityId::EQUILIBRIUM), 1);
}

#[test]
fn arcane_orb_spends_current_mana_deals_pure_damage_obeys_cooldown_and_bkb_and_l25_talent() {
    let mut f = HeroTestFixture::new(HeroId::OBSIDIAN_DESTROYER, 350);
    f.set_level_and_skills(f.hero, 25, [4, 1, 1, 1, 1]);
    // Disable Essence Flux random mana restore by applying Break so mana math is exact.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(300)),
    );
    f.world.refresh_stats();
    f.world.fill_pools(f.hero);

    let mana_before = f.world.mana.get(f.hero).expect("mana").mana.to_int();
    let foe_hp_before = f.hp(f.foe);

    // Manual cast Arcane Orb (slot 0).
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(f.foe)))
    );
    let mana_after = f.world.mana.get(f.hero).expect("mana").mana.to_int();
    assert!(
        mana_after < mana_before,
        "Arcane Orb must spend 20% of current mana"
    );
    // Attack cooldown must refuse an immediate second manual cast on the same tick.
    assert!(
        !f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(f.foe))),
        "Manual Arcane Orb must obey attack_cooldown"
    );

    f.step(20);
    let dmg_base = foe_hp_before - f.hp(f.foe);
    assert!(
        dmg_base > Fixed::from_int(80),
        "Arcane Orb must deal physical + bonus Pure damage on hit (dealt {dmg_base:?})"
    );

    // BKB blocks Arcane Orb's non-piercing Pure spell damage (only physical attack lands).
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    if let Some(act) = f.world.action.get_mut(f.hero) {
        act.attack_cooldown = 0;
    }
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(150)),
    );
    f.world.refresh_stats();
    let hp_bkb_before = f.hp(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(f.foe)))
    );
    f.step(20);
    let dmg_bkb = hp_bkb_before - f.hp(f.foe);
    assert!(
        dmg_bkb < dmg_base,
        "BKB must block Arcane Orb's non-piercing Pure damage ({dmg_bkb} < {dmg_base})"
    );

    // L25 Right talent (+1.5% mana_pool_damage_pct) increases Pure damage.
    f.world
        .remove_modifiers_where(f.foe, RemovalReason::Replaced, |_| true);
    assert!(f.world.learn_talent(f.hero, TalentSlot(7)));
    f.world.refresh_stats();
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    if let Some(act) = f.world.action.get_mut(f.hero) {
        act.attack_cooldown = 0;
    }
    let hp_tal_before = f.hp(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(f.foe)))
    );
    f.step(20);
    let dmg_tal = hp_tal_before - f.hp(f.foe);
    assert!(
        dmg_tal > dmg_base,
        "L25R +1.5% Arcane Orb talent must increase damage ({dmg_tal} > {dmg_base})"
    );
}

#[test]
fn astral_imprisonment_banishes_steals_mana_deals_damage_and_shard_allows_ally_move_and_aoe() {
    let mut f = HeroTestFixture::new(HeroId::OBSIDIAN_DESTROYER, 500);
    f.set_level_and_skills(f.hero, 20, [1, 4, 1, 1, 1]);
    // Disarm so auto-attacks don't interfere with damage checks.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );

    let od_max_mp_before = stats_of(&f.world, f.hero).max_mana.to_int();
    let foe_max_mp_before = stats_of(&f.world, f.foe).max_mana.to_int();

    // L10 Right talent (+100 cast range): 650 -> 750.
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::ASTRAL_IMPRISONMENT, 4, false),
        650
    );
    f.world.learn_talent(f.hero, TalentSlot(1));
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::ASTRAL_IMPRISONMENT, 4, false),
        750
    );

    // Cast L4 Astral Imprisonment (slot 1, 4.0s = 120 ticks, 360 damage, 25% mana steal).
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(f.foe)))
    );
    assert!(f.has_effect(f.foe, EffectId::ASTRAL_IMPRISONMENT_PRISON));
    assert!(stats_of(&f.world, f.foe).out_of_world);
    assert!(stats_of(&f.world, f.foe).invulnerable);
    assert!(stats_of(&f.world, f.hero).max_mana.to_int() > od_max_mp_before);
    assert!(stats_of(&f.world, f.foe).max_mana.to_int() < foe_max_mp_before);

    // Expiry after 120 ticks deals Magical damage.
    let damage = f.step_hits_of(
        125,
        f.foe,
        bota_proto::Inflictor::Ability(AbilityId::ASTRAL_IMPRISONMENT),
    );
    assert!(!f.has_effect(f.foe, EffectId::ASTRAL_IMPRISONMENT_PRISON));
    // Rank-four Astral deals 360 Magical through Pudge’s 27% resistance.
    assert_eq!(damage, [263]);

    // Aghanim's Shard: self-cast Astral allows moving while banished AND deals AoE damage to
    // nearby enemies on expiry.
    grant_shard(&mut f.world, f.hero);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[1].cooldown = 0;
    }
    f.world.fill_pools(f.hero);
    let od_start = f.world.pos(f.hero).expect("od pos");
    let nearby_creep = spawn_creep(&mut f.world, Team::Dire, od_start + Vec2::from_ints(120, 0));

    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(f.hero)))
    );
    assert!(stats_of(&f.world, f.hero).out_of_world);
    assert!(stats_of(&f.world, f.hero).invulnerable);
    assert!(!stats_of(&f.world, f.hero).hides);
    assert!(
        !f.world.held(f.hero),
        "Shard ally Astral must not stun ally"
    );
    f.world.set_order(
        f.hero,
        UnitOrder::Move {
            pos: od_start + Vec2::from_ints(0, 200),
        },
    );
    f.step(15);
    assert_ne!(
        f.world.pos(f.hero).expect("od pos"),
        od_start,
        "Shard Astral must allow banished ally to move"
    );
    assert_eq!(
        f.step_hits_of(
            115,
            nearby_creep,
            bota_proto::Inflictor::Ability(AbilityId::ASTRAL_IMPRISONMENT)
        ),
        [360]
    );
}

#[test]
fn objurgation_passive_mana_active_barrier_scepter_auto_trigger_and_break() {
    let mut f = HeroTestFixture::new(HeroId::OBSIDIAN_DESTROYER, 500);
    f.set_level_and_skills(f.hero, 7, [1, 1, 0, 1, 1]);
    let mp_no_e = stats_of(&f.world, f.hero).max_mana.to_int();

    // Level 4 Objurgation grants +320 passive max mana (respects Break).
    f.set_level_and_skills(f.hero, 25, [1, 1, 4, 1, 1]);
    let mp_with_e = stats_of(&f.world, f.hero).max_mana.to_int();
    assert!(mp_with_e > mp_no_e + 320);

    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(60)),
    );
    f.world.refresh_stats();
    assert_eq!(
        stats_of(&f.world, f.hero).max_mana.to_int(),
        mp_with_e - 320,
        "Break must disable Objurgation passive bonus mana"
    );
    f.world
        .remove_modifiers_where(f.hero, RemovalReason::Replaced, |_| true);
    f.world.refresh_stats();

    // L20 Right talent reduces Objurgation cooldown by 7s (27s -> 20s = 600 ticks).
    assert_eq!(
        f.world.ability_cooldown(f.hero, AbilityId::OBJURGATION, 4),
        27 * 30
    );
    f.world.learn_talent(f.hero, TalentSlot(5));
    assert_eq!(
        f.world.ability_cooldown(f.hero, AbilityId::OBJURGATION, 4),
        20 * 30
    );

    // Active cast grants All-damage barrier (`OBJURGATION_BARRIER`) that absorbs Pure damage.
    f.world.fill_pools(f.hero);
    assert!(f.world.begin_ability(f.hero, AbilitySlot(2), Target::None));
    assert!(f.has_effect(f.hero, EffectId::OBJURGATION_BARRIER));
    let hp_before = f.hp(f.hero);
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        200,
        DamageKind::Pure,
        10_000,
    ));
    f.step(1);
    assert_eq!(
        f.hp(f.hero),
        hp_before,
        "Objurgation All-damage barrier must absorb incoming Pure damage"
    );

    // Aghanim's Scepter automatic trigger: prevents blow bringing OD below 20% HP, strong-dispels,
    // and grants undispellable Objurgation barrier.
    f.world
        .remove_modifiers_where(f.hero, RemovalReason::Replaced, |_| true);
    grant_scepter(&mut f.world, f.hero);
    f.world.refresh_stats();
    let max_hp = stats_of(&f.world, f.hero).max_hp.to_int();
    if let Some(h) = f.world.health.get_mut(f.hero) {
        h.hp = Fixed::from_int(max_hp * 25 / 100);
    }
    let hp_pre_proc = f.hp(f.hero);
    for _ in 0..2 {
        f.world.hits.push_back(Hit::spell(
            Some(f.foe),
            None,
            f.hero,
            200,
            DamageKind::Pure,
            10_000,
        ));
    }
    f.step(1);
    assert!(
        f.hp(f.hero) >= hp_pre_proc,
        "Objurgation Scepter must prevent the threshold-crossing blow"
    );
    assert!(
        f.has_effect(f.hero, EffectId::OBJURGATION_BARRIER),
        "Objurgation Scepter must grant the barrier automatically"
    );
}

#[test]
fn essence_flux_and_sanity_eclipse_scale_with_mana_diff_and_teardown_cleans_state() {
    let mut f = HeroTestFixture::new(HeroId::OBSIDIAN_DESTROYER, 450);
    f.set_level_and_skills(f.hero, 25, [4, 4, 4, 3, 1]);
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);

    // L15 Left talent (`mana_as_ms` = 0.8% current mana as MS).
    let ms_before = stats_of(&f.world, f.hero).move_speed.to_int();
    f.world.learn_talent(f.hero, TalentSlot(2));
    f.world.refresh_stats();
    let ms_after = stats_of(&f.world, f.hero).move_speed.to_int();
    assert!(
        ms_after > ms_before,
        "L15L mana_as_ms talent must grant bonus move speed ({ms_after} > {ms_before})"
    );

    // L25 Left talent (-60s Sanity's Eclipse cooldown: 120s -> 60s = 1800 ticks).
    assert_eq!(
        f.world
            .ability_cooldown(f.hero, AbilityId::SANITY_ECLIPSE, 3),
        120 * 30
    );
    f.world.learn_talent(f.hero, TalentSlot(6));
    assert_eq!(
        f.world
            .ability_cooldown(f.hero, AbilityId::SANITY_ECLIPSE, 3),
        60 * 30
    );

    // Sanity's Eclipse deals base + 0.35 * max_mana_diff Magical damage to enemy hero.
    let foe_pos = f.world.pos(f.foe).expect("foe pos");
    let foe_hp_before = f.hp(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(3), Target::Pos(foe_pos))
    );
    f.step(2);
    assert!(
        f.hp(f.foe) < foe_hp_before - Fixed::from_int(250),
        "Sanity's Eclipse must deal substantial Magical damage to lower-mana enemy hero"
    );

    // Teardown on Reset cleans OD runtime state cleanly.
    f.world
        .teardown_unit_combat_state(f.hero, TeardownReason::Reset);
    assert!(f.world.obsidian_destroyer.prisons.is_empty());
    assert!(f.world.obsidian_destroyer.mana_steals.is_empty());
    assert!(f.world.obsidian_destroyer.scepter_cd.is_empty());
}

#[test]
fn astral_exit_clears_an_obstacle_even_if_the_caster_despawned() {
    let mut f = HeroTestFixture::new(HeroId::OBSIDIAN_DESTROYER, 500);
    f.set_level_and_skills(f.hero, 7, [1, 1, 0, 0, 1]);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(f.foe)))
    );
    let blocked = f.pos(f.foe);
    f.world.trees.plant(blocked, f.world.tick + 180);
    f.world.lay_passability();
    assert!(!f.world.landing_clear(f.foe, blocked));
    f.world.despawn(f.hero);
    f.world
        .remove_modifiers_where(f.foe, RemovalReason::Expired, |m| {
            m.kind.effect_id() == EffectId::ASTRAL_IMPRISONMENT_PRISON
        });
    assert_ne!(f.pos(f.foe), blocked);
    assert!(f.world.landing_clear(f.foe, f.pos(f.foe)));
    assert!(!stats_of(&f.world, f.foe).out_of_world);
    assert!(!stats_of(&f.world, f.foe).invulnerable);
}

#[test]
fn manual_arcane_orb_winds_up_at_lance_range_and_uses_attack_beats() {
    let mut f = HeroTestFixture::new(HeroId::OBSIDIAN_DESTROYER, 565);
    f.set_level_and_skills(f.hero, 7, [4, 0, 0, 0, 1]);
    super::hero_harness::give_item(
        &mut f.world,
        f.hero,
        bota_proto::SlotId(0),
        bota_proto::ItemId::DRAGON_LANCE,
    );
    let stats = stats_of(&f.world, f.hero);
    let start = f.pos(f.hero);
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::ARCANE_ORB, 4, false),
        stats.attack_range.to_int()
    );
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    assert_eq!(f.pos(f.hero), start);
    assert!(f.world.projectile.is_empty());
    f.step(5);
    assert!(f.world.projectile.is_empty());
    for _ in 0..16 {
        f.step(1);
        if !f.world.projectile.is_empty() {
            break;
        }
    }
    assert!(!f.world.projectile.is_empty());
    let cooldown = f.world.action.get(f.hero).expect("action").attack_cooldown;
    assert!(cooldown > 0 && cooldown < bota_core::beats(stats.attack_time));
}

#[test]
fn sanity_eclipse_hits_astral_targets_at_hull_edge_and_respects_barriers() {
    let mut f = HeroTestFixture::new(HeroId::OBSIDIAN_DESTROYER, 510);
    f.set_level_and_skills(f.hero, 18, [1, 4, 0, 3, 1]);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(f.foe)))
    );
    f.world.health.get_mut(f.foe).expect("health").hp = Fixed::from_int(100);
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::Barrier {
                effect: EffectId::OBJURGATION_BARRIER,
                dispel: bota_core::Dispel::No,
                kind: bota_core::BarrierKind::All,
                remaining: 2000,
            },
            Some(f.foe),
            None,
            Some(90),
        ),
    );
    let aim = f.mid - Vec2::from_ints(50, 0);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(3), Target::Pos(aim))
    );
    f.step(1);
    assert!(f.hp(f.foe) >= Fixed::from_int(100));
    assert!(f.has_modifier(f.foe, |modifier| matches!(
        modifier.kind,
        ModifierKind::Barrier { remaining, .. } if remaining < 2000
    )));

    f.world
        .remove_modifiers_where(f.foe, RemovalReason::Replaced, |m| {
            m.kind.effect_id() == EffectId::OBJURGATION_BARRIER
        });
    f.world.abilities.get_mut(f.hero).expect("book").slots[3].cooldown = 0;
    f.world.fill_pools(f.hero);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(3), Target::Pos(aim))
    );
    f.step(1);
    assert!(!f.world.alive(f.foe));
    assert!(f.world.seats[1].dead());
    assert_eq!(f.world.seats[0].kills, 1);
}

#[test]
fn astral_mana_capacity_steal_survives_both_heroes_respawning() {
    let mut f = HeroTestFixture::new(HeroId::OBSIDIAN_DESTROYER, 420);
    f.set_level_and_skills(f.hero, 7, [1, 1, 0, 0, 1]);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(f.foe)))
    );
    f.world
        .remove_modifiers_where(f.foe, RemovalReason::Expired, |m| {
            m.kind.effect_id() == EffectId::ASTRAL_IMPRISONMENT_PRISON
        });
    let caster_capacity = stats_of(&f.world, f.hero).max_mana;
    let victim_capacity = stats_of(&f.world, f.foe).max_mana;
    for hero in [f.hero, f.foe] {
        f.world.push_hit(None, hero, 20_000, DamageKind::Pure, None);
    }
    f.step(1);
    for seat in 0..2 {
        assert!(f.world.seats[seat].dead());
        f.world.seats[seat].respawn_left = 1;
    }
    f.world.tick_respawns();
    let caster = f.world.seats[0].unit.expect("caster respawned");
    let victim = f.world.seats[1].unit.expect("victim respawned");
    assert!(f.has_effect(caster, EffectId::ASTRAL_MANA_STEAL_BUFF));
    assert!(f.has_effect(victim, EffectId::ASTRAL_MANA_STEAL_DEBUFF));
    assert_eq!(stats_of(&f.world, caster).max_mana, caster_capacity);
    assert_eq!(stats_of(&f.world, victim).max_mana, victim_capacity);
}

/// Whether Essence Flux (30%) procs on a cast by `caster` at `tick`.
fn essence_flux_procs(
    world: &crate::game::World,
    caster: crate::engine::Entity,
    tick: u32,
) -> bool {
    world
        .rng
        .for_unit_at_tick(crate::game::Purpose::EssenceFlux, wire_id(caster), tick)
        .below(100)
        < 30
}

#[test]
fn essence_flux_procs_do_not_repeat_every_256_ticks() {
    let f = HeroTestFixture::new(HeroId::OBSIDIAN_DESTROYER, 400);
    let procs: Vec<bool> = (0..2048)
        .map(|tick| essence_flux_procs(&f.world, f.hero, tick))
        .collect();
    let rate = procs.iter().filter(|&&proc| proc).count();
    assert!(
        (480..750).contains(&rate),
        "about 30% of 2048 casts proc, got {rate}"
    );
    let repeated = (0..1792).filter(|&t| procs[t] == procs[t + 256]).count();
    assert!(
        repeated < 1600,
        "casts 256 ticks apart must roll independently ({repeated} of 1792 agree)"
    );
}

#[test]
fn arcane_orb_casts_256_ticks_apart_roll_essence_flux_independently() {
    let mut f = HeroTestFixture::new(HeroId::OBSIDIAN_DESTROYER, 400);
    f.set_level_and_skills(f.hero, 1, [1, 0, 0, 0, 1]);
    let max_mana = stats_of(&f.world, f.hero).max_mana;
    let before = max_mana * Fixed::from_ratio(1, 2);
    let mut procs = 0;
    let casts = 32;
    for k in 0..casts {
        f.world.tick = 1000 + 256 * k;
        f.world.mana.get_mut(f.hero).expect("mana").mana = before;
        f.world.abilities.get_mut(f.hero).expect("book").slots[0].cooldown = 0;
        f.world
            .action
            .get_mut(f.hero)
            .expect("action")
            .attack_cooldown = 0;
        assert!(
            f.world
                .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(f.foe)))
        );
        if f.world.mana.get(f.hero).expect("mana").mana > before {
            procs += 1;
        }
        f.world.fill_pools(f.foe);
    }
    assert!(
        procs > 0 && procs < casts,
        "Essence Flux must not be a function of the tick modulo 256 ({procs} of {casts} procced)"
    );
}

#[test]
fn manual_arcane_orb_rolls_essence_flux_once_and_does_not_charge_stick() {
    use bota_proto::{ItemId, SlotId};

    let mut f = HeroTestFixture::new(HeroId::OBSIDIAN_DESTROYER, 400);
    f.set_level_and_skills(f.hero, 1, [1, 0, 0, 0, 1]);
    super::hero_harness::give_item(&mut f.world, f.foe, SlotId(1), ItemId::MAGIC_STICK);
    f.world.tick = (0..256)
        .find(|&tick| essence_flux_procs(&f.world, f.hero, tick))
        .expect("at least one Essence Flux proc seed");
    let max_mana = stats_of(&f.world, f.hero).max_mana;
    let before = max_mana * Fixed::from_ratio(1, 2);
    f.world.mana.get_mut(f.hero).expect("mana").mana = before;

    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(f.foe)))
    );
    let restored = Fixed {
        raw: max_mana.raw / 4,
    };
    let spent = Fixed {
        raw: before.raw / 5,
    };
    assert_eq!(
        f.world.mana.get(f.hero).expect("mana").mana,
        before - spent + restored
    );
    let stick = f.world.inventory.get(f.foe).expect("inventory").slots[0].expect("stick");
    assert_eq!(stick.charges, 0);
}

#[test]
fn lotus_reflects_astral_past_the_reflectors_cast_range() {
    let mut f = HeroTestFixture::new(HeroId::OBSIDIAN_DESTROYER, 740);
    f.set_level_and_skills(f.hero, 10, [1, 4, 0, 0, 1]);
    assert!(f.world.learn_talent(f.hero, TalentSlot(1)));
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::EchoShell, None, None, Some(180)),
    );
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(f.foe)))
    );
    assert!(f.has_effect(f.foe, EffectId::ASTRAL_IMPRISONMENT_PRISON));
    assert!(f.has_effect(f.hero, EffectId::ASTRAL_IMPRISONMENT_PRISON));
}

#[test]
fn manual_arcane_orb_order_waits_for_attack_cooldown_before_winding_up() {
    use crate::game::{ActionPhase, ActionState, PendingCast};

    let mut f = HeroTestFixture::new(HeroId::OBSIDIAN_DESTROYER, 350);
    f.set_level_and_skills(f.hero, 7, [4, 0, 0, 0, 1]);
    let stats = stats_of(&f.world, f.hero);
    let action = f.world.action.get_mut(f.hero).expect("action");
    action.attack_cooldown = bota_core::beats(stats.attack_time);
    let target = Target::Unit(wire_id(f.foe));
    let pending = PendingCast::Ability {
        slot: AbilitySlot(0),
        target,
    };

    f.cast(0, 0, target);
    f.step(18);
    assert!(f.world.action.get(f.hero).expect("action").attack_cooldown > 0);
    assert_eq!(f.world.pending_cast(f.hero), Some(pending));
    assert!(f.world.projectile.is_empty());

    for _ in 0..60 {
        f.step(1);
        if matches!(
            f.world.action.get(f.hero).expect("action").state,
            ActionState::Attack {
                phase: ActionPhase::Before { .. },
                ..
            }
        ) {
            break;
        }
    }
    let action = f.world.action.get(f.hero).expect("action");
    assert!(matches!(
        action.state,
        ActionState::Attack {
            phase: ActionPhase::Before { .. },
            ..
        }
    ));
    assert_eq!(action.orb, Some(AbilitySlot(0)));
    let windup_cooldown = action.attack_cooldown;
    assert_eq!(f.world.pending_cast(f.hero), None);

    for _ in 0..20 {
        f.step(1);
        if !f.world.projectile.is_empty() {
            break;
        }
    }
    assert!(!f.world.projectile.is_empty());
    let release_cooldown = f.world.action.get(f.hero).expect("action").attack_cooldown;
    assert!(release_cooldown > 0 && release_cooldown < windup_cooldown);
}
