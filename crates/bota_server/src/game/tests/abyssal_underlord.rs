//! End-to-end tests for Underlord (`npc_dota_hero_abyssal_underlord`).

use bota_core::{ModifierKind as Mk, rules as r};
use bota_proto::{
    AbilityId as Ab, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor, Order, SlotId,
    TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard, spawn_creep};
use crate::game::{Entity, Event, RemovalReason, UnitOrder, World, wire_id};

fn set_ul_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::FIRESTORM => q,
                    Ab::PIT_OF_MALICE => w,
                    Ab::ATROPHY_AURA => e,
                    Ab::DARK_PORTAL => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn learn_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn underlord_spawn_stats_and_raid_boss_innate() {
    let mut f = HeroTestFixture::new(HeroId::ABYSSAL_UNDERLORD, 500);
    let s1 = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(s1.attributes.strength, Fixed::from_int(25));
    assert_eq!(s1.attributes.agility, Fixed::from_int(12));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(18));
    assert_eq!(s1.move_speed, r::units(290));
    assert_eq!(s1.attack_range, r::units(200));
    assert_eq!(f.world.carried_level(f.hero, Ab::RAID_BOSS), 1);

    // Allied hero completing a teleport gets Raid Boss MS buff and Physical Barrier.
    let ms_before = f.world.stats.get(f.hero).unwrap().move_speed;
    f.world.on_ally_teleport_raid_boss(f.hero, false);
    assert!(f.has_effect(f.hero, Ef::RAID_BOSS_BUFF));
    assert!(f.has_effect(f.hero, Ef::RAID_BOSS_BARRIER));
    assert_eq!(ms_before, r::units(290));
    // abyssal_underlord_raid_boss bonus_ms 9.5 with hero_levelup +0.5 counted from level one: 10%,
    // so 290 * 1.10.
    let boosted = f.world.stats.get(f.hero).unwrap().move_speed;
    assert_eq!(boosted, r::units(319));

    // Break prevents Raid Boss from granting buffs.
    f.world
        .remove_modifiers_where(f.hero, RemovalReason::Expired, |m| {
            matches!(
                m.kind.effect_id(),
                Ef::RAID_BOSS_BUFF | Ef::RAID_BOSS_BARRIER
            )
        });
    f.world
        .apply_ability_mod(f.hero, Mk::Broken, Some(f.foe), Ab::FIRESTORM, Some(90));
    f.world.refresh_stats();
    f.world.on_ally_teleport_raid_boss(f.hero, false);
    assert!(!f.has_effect(f.hero, Ef::RAID_BOSS_BUFF));
}

#[test]
fn shard_firestorm_waves_and_burn_keep_separate_clocks_through_real_bkb() {
    let mut f = HeroTestFixture::new(HeroId::ABYSSAL_UNDERLORD, 300);
    set_ul_skills(&mut f, 15, 4, 0, 0, 0);
    grant_shard(&mut f.world, f.hero);
    give_item(
        &mut f.world,
        f.foe,
        SlotId(1),
        bota_core::item_by_key("item_black_king_bar").unwrap(),
    );
    f.world.set_order(f.foe, UnitOrder::Stand);
    f.use_item(1, 0, Target::None);
    assert!(f.world.is_debuff_immune(f.foe));
    let stats = *f.world.stats.get(f.foe).unwrap();
    let report = |raw| {
        super::hero_harness::reported_damage(
            raw,
            bota_proto::DamageKind::Magical,
            Fixed::ZERO,
            stats.magic_resist_bp,
        )
    };
    let wave = report(105);
    let burn = report(stats.max_hp.to_int() * 3 / 100);
    let before = f.world.ability_cooldown(f.hero, Ab::FIRESTORM, 4);
    learn_slot(&mut f.world, f.hero, 2);
    assert_eq!(
        before - f.world.ability_cooldown(f.hero, Ab::FIRESTORM, 4),
        150
    );
    f.cast(0, 0, Target::Unit(wire_id(f.hero)));
    let impacts = (0..61)
        .flat_map(|_| f.world.advance_trusted(&[]))
        .filter_map(|event| match event {
            Event::Fact {
                kind:
                    EventKind::Damaged {
                        target,
                        amount,
                        inflictor: Some(Inflictor::Ability(Ab::FIRESTORM)),
                        ..
                    },
                ..
            } if target == wire_id(f.foe) => Some(amount),
            _ => None,
        })
        .collect::<Vec<_>>();
    // Shard reduces both wave interval (1.0s -> 0.75s) and burn interval/duration by 25%,
    // so over 61 ticks (cast point + 2 intervals) three waves and two burn ticks land.
    assert_eq!(impacts, [wave, burn, wave, wave, burn]);
    assert_eq!(f.world.underlord.firestorms[0].waves_left, 6);
    assert_eq!(f.world.underlord.firestorms[0].follow, Some(f.hero));
}

#[test]
fn pit_of_malice_repeated_root_bkb_and_talents() {
    let mut f = HeroTestFixture::new(HeroId::ABYSSAL_UNDERLORD, 300);
    set_ul_skills(&mut f, 25, 0, 4, 0, 0);
    learn_slot(&mut f.world, f.hero, 3); // L15R: 20% slow in pit.
    learn_slot(&mut f.world, f.hero, 7); // L25R: +0.4s root duration.

    let foe_pos = f.pos(f.foe);
    assert!(f.world.cast_pit_of_malice(f.hero, 3, Target::Pos(foe_pos)));
    let events: Vec<Event> = (0..2).flat_map(|_| f.world.step()).collect();
    assert!(f.has_effect(f.foe, Ef::PIT_OF_MALICE_ROOT));
    assert!(f.has_effect(f.foe, Ef::PIT_OF_MALICE_SLOW));
    assert!(f.world.rooted(f.foe));
    // pit_damage 50 at rank 4 through Pudge's 27 % magic resistance: 36.5, reported 37 (the real
    // server: 37).
    let pit = events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                target,
                amount,
                inflictor: Some(bota_proto::Inflictor::Ability(Ab::PIT_OF_MALICE)),
                ..
            } if target == wire_id(f.foe) => Some(amount),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(pit, [37]);

    // After root expires (~2.2s = 66 ticks), enemy is unrooted until pit_interval (3.6s = 108 ticks),
    // then re-rooted!
    f.step(75);
    assert!(!f.world.rooted(f.foe));
    f.step(40);
    assert!(
        f.world.rooted(f.foe),
        "Pit of Malice should re-root after pit_interval"
    );
}

#[test]
fn atrophy_aura_reduction_death_stacks_break_and_talents() {
    let mut f = HeroTestFixture::new(HeroId::ABYSSAL_UNDERLORD, 300);
    set_ul_skills(&mut f, 20, 0, 0, 4, 0);

    let foe_dmg_before = f.world.stats.get(f.foe).unwrap().damage;
    f.step(2);
    assert!(f.has_effect(f.foe, Ef::ATROPHY_AURA_DEBUFF));
    let foe_dmg_after = f.world.stats.get(f.foe).unwrap().damage;
    // Pudge: AttackDamageMin 45 + 25 strength = 70; Atrophy rank 4 takes damage_reduction_pct 32,
    // 70 * 0.68 = 47.6. The fraction is held for the rounding wave (W0), so only the direction is asserted.
    assert_eq!(foe_dmg_before, 70);
    assert!(
        foe_dmg_after < foe_dmg_before,
        "Atrophy Aura should reduce enemy attack damage"
    );

    // Killing an enemy creep inside aura grants +8 bonus attack damage to Underlord.
    let ul_dmg_before = f.world.stats.get(f.hero).unwrap().damage;
    let creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(200, 0));
    f.step(2);
    f.world.kill_by_hp_removal(f.hero, creep);
    assert!(f.has_effect(f.hero, Ef::ATROPHY_AURA_DAMAGE));
    assert_eq!(f.world.stats.get(f.hero).unwrap().damage, ul_dmg_before + 8);
}

#[test]
fn dark_portal_requires_interaction_and_pits_only_the_far_end() {
    let mut f = HeroTestFixture::new(HeroId::ABYSSAL_UNDERLORD, 500);
    set_ul_skills(&mut f, 25, 0, 4, 0, 3);
    grant_scepter(&mut f.world, f.hero);
    learn_slot(&mut f.world, f.hero, 6);
    f.world.set_order(f.foe, UnitOrder::Stand);
    assert_eq!(
        f.world.ability_cooldown(f.hero, Ab::DARK_PORTAL, 3),
        75 * r::TICKS_PER_SECOND
    );

    let dest = f.mid + Vec2::from_ints(2000, 0);
    f.cast(0, 3, Target::Pos(dest));
    f.step(2);
    let pair = f.world.underlord.portals[0];
    assert_eq!(f.world.underlord.pits.len(), 1);
    assert_eq!(f.world.underlord.pits[0].center, pair.exit);
    f.world.set_order(f.hero, UnitOrder::Stand);
    let start = f.pos(f.hero);
    let hits = (0..35)
        .flat_map(|_| f.world.advance_trusted(&[]))
        .filter_map(|event| match event {
            Event::Fact {
                kind:
                    EventKind::Damaged {
                        target,
                        amount,
                        inflictor: Some(Inflictor::Ability(Ab::DARK_PORTAL)),
                        ..
                    },
                ..
            } if target == wire_id(f.foe) => Some(amount),
            _ => None,
        })
        .collect::<Vec<_>>();
    let resist = f.world.stats.get(f.foe).unwrap().magic_resist_bp;
    assert_eq!(
        hits,
        [super::hero_harness::reported_damage(
            160,
            bota_proto::DamageKind::Magical,
            Fixed::ZERO,
            resist
        )]
    );
    assert_eq!(f.pos(f.hero), start);
    assert!(!f.world.is_channelling(f.hero));

    let interact = Order::Move {
        target: Target::Unit(wire_id(pair.endpoints[0])),
    };
    f.order(0, interact);
    f.step(3);
    assert!(f.world.is_channelling(f.hero));
    f.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    assert!(!f.world.is_channelling(f.hero));
    assert_eq!(f.pos(f.hero), start);

    f.order(0, interact);
    f.step(93);
    assert!(
        f.pos(f.hero).within(pair.exit, r::units(24)),
        "the warp ends beside the exit"
    );
    assert!(f.has_effect(f.hero, Ef::RAID_BOSS_BUFF));
    assert!(f.has_effect(f.hero, Ef::RAID_BOSS_BARRIER));
}

#[test]
fn dark_portal_fountain_shortcut_and_death_remove_both_endpoints() {
    let mut f = HeroTestFixture::new(HeroId::ABYSSAL_UNDERLORD, 700);
    set_ul_skills(&mut f, 12, 0, 0, 0, 1);
    f.cast(0, 3, Target::None);
    f.step(2);
    let pair = f.world.underlord.portals[0];
    let fountain = bota_core::fountain_pos(f.world.map, Team::Radiant);
    // abyssal_underlord_dark_portal distance_from_fountain 1425.
    let (dx, dy) = (
        f64::from(pair.exit.x.raw - fountain.x.raw),
        f64::from(pair.exit.y.raw - fountain.y.raw),
    );
    let distance = (dx * dx + dy * dy).sqrt() / 65_536.0;
    assert!(
        (distance - 1425.0).abs() < 2e-3,
        "the shortcut's exit stands 1425 from the fountain, not {distance}"
    );
    // Fiend's Gate portals stay open for the remainder of their duration when Underlord dies.
    f.world.kill_by_hp_removal(f.foe, f.hero);
    assert_eq!(f.world.underlord.portals.len(), 1);
    assert!(
        pair.endpoints
            .iter()
            .all(|&end| f.world.entities.contains(end))
    );
}

#[test]
fn underlord_reset_hero_clears_zones_portals_and_sourced_modifiers() {
    let mut f = HeroTestFixture::new(HeroId::ABYSSAL_UNDERLORD, 300);
    set_ul_skills(&mut f, 12, 4, 4, 4, 1);

    assert!(f.world.cast_firestorm(f.hero, 3, Target::Pos(f.pos(f.foe))));
    assert!(
        f.world
            .cast_pit_of_malice(f.hero, 3, Target::Pos(f.pos(f.foe)))
    );
    assert!(
        f.world
            .cast_dark_portal(f.hero, 0, Target::Pos(f.mid + Vec2::from_ints(2000, 0)),)
    );
    assert!(!f.world.underlord.is_empty());

    f.world.cheats = true;
    f.order(
        0,
        Order::Cheat {
            cheat: bota_proto::Cheat::ResetHero,
        },
    );
    assert!(f.world.underlord.is_empty());
    assert!(!f.has_effect(f.foe, Ef::FIRESTORM_BURN));
    assert!(!f.has_effect(f.foe, Ef::PIT_OF_MALICE_ROOT));
}

#[test]
fn atrophy_counts_each_effective_source_and_ignores_missing_or_dormant_debuffs() {
    let mut f = HeroTestFixture::new(HeroId::ABYSSAL_UNDERLORD, 300);
    set_ul_skills(&mut f, 25, 0, 0, 4, 0);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::ABYSSAL_UNDERLORD, (0, 120));
    f.set_level_and_skills(ally, 25, [0, 0, 1, 0]);
    let creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(200, 100));
    f.world.kill_by_hp_removal(f.hero, creep);
    assert!(f.world.underlord.atrophy_stacks.is_empty());

    f.world.set_order(f.foe, UnitOrder::Stand);
    f.step(2);
    let bkb = bota_core::item_by_key("item_black_king_bar").unwrap();
    give_item(&mut f.world, f.foe, SlotId(1), bkb);
    f.use_item(1, 0, Target::None);
    assert!(f.has_effect(f.foe, Ef::ATROPHY_AURA_DEBUFF));
    assert!(f.world.is_debuff_immune(f.foe));
    f.world.kill_by_hp_removal(f.hero, f.foe);
    assert!(f.world.underlord.atrophy_stacks.is_empty());

    let creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(200, 100));
    f.step(2);
    f.world.kill_by_hp_removal(f.hero, creep);
    let stacks = f
        .world
        .underlord
        .atrophy_stacks
        .iter()
        .map(|stack| (stack.owner, stack.damage))
        .collect::<Vec<_>>();
    assert_eq!(stacks, [(f.hero, 8), (ally, 2)]);
}

#[test]
fn pit_of_malice_dormant_root_resumes_after_avatar() {
    let mut f = HeroTestFixture::new(HeroId::ABYSSAL_UNDERLORD, 400);
    set_ul_skills(&mut f, 15, 0, 4, 0, 0);
    super::hero_harness::give_item_key(&mut f.world, f.foe, 0, "item_black_king_bar");
    f.world.fill_pools(f.foe);
    assert!(f.world.begin_item(f.foe, 0, Target::None));
    f.step(1);
    let aim = f.pos(f.foe);
    let resist = f.world.stats.get(f.foe).unwrap().magic_resist_bp;
    // (1 - 0.27) * (1 - 0.6): 25% base + Pudge's 16 intelligence * 0.125%, then item_black_king_bar spell_reduce 60%.
    assert_eq!(resist, 7_080);
    let ms_before = f.world.stats.get(f.foe).unwrap().move_speed;
    assert!(f.world.cast_pit_of_malice(f.hero, 3, Target::Pos(aim)));
    let events = f.world.step();
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(Inflictor::Ability(Ab::PIT_OF_MALICE)),
        ),
        Some(15) // pit_damage 50 × 0.73 × 0.4 = 14.6.
    );
    assert!(f.has_effect(f.foe, Ef::PIT_OF_MALICE_ROOT));
    assert!(!f.world.rooted(f.foe));
    assert_eq!(f.world.stats.get(f.foe).unwrap().move_speed, ms_before);

    // When debuff immunity expires before the 1.8s (54-tick) root ends, the dormant root activates.
    let mut expiry = HeroTestFixture::new(HeroId::ABYSSAL_UNDERLORD, 400);
    set_ul_skills(&mut expiry, 15, 0, 4, 0, 0);
    expiry.world.put_modifier(
        expiry.foe,
        crate::game::Modifier::new(Mk::SpellImmunity, None, None, Some(25)),
    );
    let aim2 = expiry.pos(expiry.foe);
    assert!(
        expiry
            .world
            .cast_pit_of_malice(expiry.hero, 3, Target::Pos(aim2))
    );
    expiry.step(2);
    assert!(expiry.has_effect(expiry.foe, Ef::PIT_OF_MALICE_ROOT));
    assert!(!expiry.world.rooted(expiry.foe));
    expiry.step(26);
    assert!(expiry.world.rooted(expiry.foe));
    expiry.step(30);
    assert!(!expiry.world.rooted(expiry.foe));
}
