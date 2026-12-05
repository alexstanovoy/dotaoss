//! Shadow Shaman (`npc_dota_hero_shadow_shaman`) Dota 7.42 end-to-end tests.

use bota_core::ModifierKind;
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, HeroId, TalentSlot, Target, Team, Vec2};

use super::hero_harness::{
    HeroTestFixture, give_spell_block, grant_scepter, grant_shard, spawn_creep, stats_of,
};
use crate::game::{Dispel, DispelPower, Entity, Modifier, World, wire_id};

/// The damage the events say `unit` took.
fn damage_taken(events: &[crate::game::Event], unit: Entity) -> i32 {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged { target, amount, .. } if target == wire_id(unit) => {
                Some(amount)
            }
            _ => None,
        })
        .sum()
}

/// The blows `unit` took from `ability` in `events`, in order.
fn hits_of(events: &[crate::game::Event], unit: Entity, ability: AbilityId) -> Vec<i32> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                target,
                amount,
                inflictor: Some(bota_proto::Inflictor::Ability(with)),
                ..
            } if target == wire_id(unit) && with == ability => Some(amount),
            _ => None,
        })
        .collect()
}

/// The events of the next `ticks` ticks.
fn steps(f: &mut HeroTestFixture, ticks: u32) -> Vec<crate::game::Event> {
    (0..ticks).flat_map(|_| f.world.step()).collect()
}

fn ss_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::SHADOW_SHAMAN, enemy_offset)
}

fn set_ss_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::ETHER_SHOCK => q,
                    AbilityId::SHADOW_SHAMAN_VOODOO => w,
                    AbilityId::SHACKLES => e,
                    AbilityId::MASS_SERPENT_WARD => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn slot_of(world: &World, unit: Entity, id: AbilityId) -> u8 {
    world
        .abilities
        .get(unit)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("ability slot") as u8
}

fn grant_talent(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn ether_shock_cone_multi_target_bkb_linkens_and_l25_talent() {
    let mut f = ss_arena(400);
    set_ss_skills(&mut f, 10, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let hero_pos = f.pos(f.hero);
    let c1 = spawn_creep(
        &mut f.world,
        Team::Dire,
        Vec2 {
            x: hero_pos.x + Fixed::from_int(450),
            y: hero_pos.y + Fixed::from_int(60),
        },
    );
    let c2 = spawn_creep(
        &mut f.world,
        Team::Dire,
        Vec2 {
            x: hero_pos.x - Fixed::from_int(300),
            y: hero_pos.y,
        },
    );
    let q_slot = slot_of(&f.world, f.hero, AbilityId::ETHER_SHOCK);
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    let events = steps(&mut f, 15);

    // damage 320 at rank 4 through Pudge's 27 % magic resistance: 233.6, reported 234.
    assert_eq!(
        hits_of(&events, f.foe, AbilityId::ETHER_SHOCK),
        [234],
        "Ether Shock must damage primary target"
    );
    assert_eq!(
        damage_taken(&events, c1),
        320,
        "Ether Shock must hit secondary enemy in cone"
    );
    assert_eq!(
        damage_taken(&events, c2),
        0,
        "Ether Shock must not hit enemy behind caster"
    );

    // 7.42 BKB: magical damage hits BKB'd enemies in cone (mitigated by BKB +60% MR).
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::SERPENT_WARD,
                stackable: false,
                delta: bota_core::StatDelta {
                    magic_resist_pct: 60,
                    ..bota_core::StatDelta::ZERO
                },
                flags: bota_core::ModFlags::DEBUFF_IMMUNE,
            },
            None,
            None,
            Some(300),
        ),
    );
    f.world.refresh_stats();
    // Cast on c1 so primary is not BKB-blocked, cone hits BKB'd foe. The creep is whole again, so
    // the whole 320 lands on it.
    f.world.health.get_mut(c1).expect("creep has health").hp = Fixed::from_int(550);
    f.cast(0, q_slot, Target::Unit(wire_id(c1)));
    let events = steps(&mut f, 15);
    // 320 through 27 % and the 60 % (29.2 % lands): 93.44, reported 94.
    assert_eq!(
        hits_of(&events, f.foe, AbilityId::ETHER_SHOCK),
        [94],
        "7.42 Ether Shock cone magical damage must hit BKB'd secondary enemy"
    );
    assert_eq!(
        damage_taken(&events, c1),
        320,
        "Ether Shock must damage the primary"
    );
    assert!(f.world.alive(c1), "and 230 of its 550 are left");

    // Linken's Sphere blocks primary target cast.
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |h| {
            h.kind.effect_id() == EffectId::SERPENT_WARD
        });
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    give_spell_block(&mut f.world, f.foe);
    f.world.refresh_stats();
    let hp_before_block = f.hp(f.foe);
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    f.step(15);
    assert_eq!(
        f.hp(f.foe),
        hp_before_block,
        "Linken's Sphere must block Ether Shock"
    );

    // L25 Right talent (+250 Ether Shock damage).
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    grant_talent(&mut f.world, f.hero, 7);
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    let events = steps(&mut f, 15);
    // 320 + 250 = 570 through 27 %: 416.1, reported 417.
    assert_eq!(
        hits_of(&events, f.foe, AbilityId::ETHER_SHOCK),
        [417],
        "L25 +250 Ether Shock talent"
    );
}

#[test]
fn hex_disables_strong_dispellable_and_instantly_destroys_illusions() {
    let mut f = ss_arena(350);
    set_ss_skills(&mut f, 10, 0, 4, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let w_slot = slot_of(&f.world, f.hero, AbilityId::SHADOW_SHAMAN_VOODOO);
    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    f.step(3);

    assert!(f.world.hexed(f.foe), "Hex must hex target");
    assert!(f.world.silenced(f.foe), "Hex must silence target");
    assert!(f.world.disarmed(f.foe), "Hex must disarm target");
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed.to_int(),
        100,
        "Hex must set movement speed to 100"
    );

    // Basic dispel does NOT remove Hex; Strong dispel DOES.
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Basic);
    f.world.refresh_stats();
    assert!(f.world.hexed(f.foe), "Basic dispel must not remove Hex");
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Strong);
    f.world.refresh_stats();
    assert!(!f.world.hexed(f.foe), "Strong dispel must remove Hex");

    // Instant-kills illusions.
    let foe_pos = f.pos(f.foe);
    let illu = f.world.spawn_hero(
        Team::Dire,
        Vec2 {
            x: foe_pos.x,
            y: foe_pos.y + Fixed::from_int(100),
        },
        bota_proto::SlotId(2),
        HeroId::PUDGE,
    );
    f.world.put_modifier(
        illu,
        Modifier::new(ModifierKind::Illusion, Some(f.foe), None, Some(300)),
    );
    f.world.refresh_stats();
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.cast(0, w_slot, Target::Unit(wire_id(illu)));
    f.step(3);
    assert!(
        !f.world.alive(illu),
        "Shadow Shaman Hex must instantly destroy illusions"
    );
}

#[test]
fn shackles_channels_damage_self_heal_scepter_shock_and_talents() {
    let mut f = ss_arena(350);
    set_ss_skills(&mut f, 15, 4, 0, 4, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    // Hurt Shadow Shaman so we can observe Shackles self-heal.
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(300);
    f.world.refresh_stats();

    let e_slot = slot_of(&f.world, f.hero, AbilityId::SHACKLES);
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::SHACKLES, 4, false),
        450
    );
    let foe_hp_before = f.hp(f.foe);
    let ss_hp_before = f.hp(f.hero);
    f.cast(0, e_slot, Target::Unit(wire_id(f.foe)));
    f.step(30);

    assert!(
        f.world.held(f.foe),
        "Shackles must stun target while channeling"
    );
    assert!(
        f.hp(f.foe) < foe_hp_before,
        "Shackles must deal periodic magical damage"
    );
    assert!(
        f.hp(f.hero) > ss_hp_before,
        "Shackles must heal Shadow Shaman for damage dealt"
    );

    // Scepter increases Shackles cast range by +150 (to 600) and periodically zaps nearby enemies.
    f.world.cancel_action(f.hero);
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    grant_scepter(&mut f.world, f.hero);
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::SHACKLES, 4, false),
        600
    );
    let foe_p = f.pos(f.foe);
    let near_creep = spawn_creep(
        &mut f.world,
        Team::Dire,
        Vec2 {
            x: foe_p.x + Fixed::from_int(120),
            y: foe_p.y,
        },
    );
    f.cast(0, e_slot, Target::Unit(wire_id(f.foe)));
    let events = steps(&mut f, 45);
    // scepter_shock_pct 100: the shock every 0.9 s deals Ether Shock's 320 of rank 4 in full; a creep
    // has no magic resistance.
    assert_eq!(
        damage_taken(&events, near_creep),
        320,
        "Scepter Shackles fires one Ether Shock at the nearby creep within 1.5 s"
    );

    // L20 Right talent (+1.5s Shackles channel_time).
    let base_dur = f.world.ability_duration(f.hero, AbilityId::SHACKLES, 4);
    grant_talent(&mut f.world, f.hero, 5);
    let tal_dur = f.world.ability_duration(f.hero, AbilityId::SHACKLES, 4);
    assert_eq!(
        tal_dur - base_dur,
        45,
        "L20 +1.5s Shackles talent must add 45 ticks"
    );
}

#[test]
fn fowl_play_innate_prevents_lethal_damage_dispels_hexes_and_respects_break_and_cooldown() {
    let mut f = ss_arena(350);
    set_ss_skills(&mut f, 6, 1, 1, 1, 1);
    f.world.refresh_stats();

    // Put Shadow Shaman at 50 HP with a basic debuff, then deal 500 magical damage.
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(50);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Stunned, Some(f.foe), None, Some(300)),
    );
    f.world.push_spell_hit(
        Some(f.foe),
        AbilityId::ETHER_SHOCK,
        f.hero,
        500,
        DamageKind::Magical,
        10_000,
    );
    f.step(1);

    assert!(
        f.world.alive(f.hero),
        "Fowl Play must prevent lethal damage"
    );
    assert_eq!(
        f.hp(f.hero).to_int(),
        1,
        "Fowl Play must leave hero at 1 HP"
    );
    assert!(
        !f.world.held(f.hero),
        "Fowl Play must apply a Strong Dispel removing stuns"
    );
    assert!(
        f.world.hexed(f.hero),
        "Fowl Play must transform hero into chicken"
    );
    assert!(
        f.has_effect(f.hero, EffectId::FOWL_PLAY_DAMAGE_REDUCTION),
        "Fowl Play must grant 1.0s 100% damage reduction"
    );
    let fp_slot = slot_of(&f.world, f.hero, AbilityId::FOWL_PLAY);
    let cd = f.world.abilities.get(f.hero).expect("book").slots[usize::from(fp_slot)].cooldown;
    assert_eq!(
        f.world.ability_cooldown(f.hero, AbilityId::FOWL_PLAY, 1),
        3600
    );
    assert_eq!(cd, 120 * 30, "Fowl Play goes on its 120 s cooldown");

    // While on cooldown, lethal damage kills normally (after DR expires), and respawn resets CD.
    f.step(40);
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(50);
    f.world.push_spell_hit(
        Some(f.foe),
        AbilityId::ETHER_SHOCK,
        f.hero,
        500,
        DamageKind::Magical,
        10_000,
    );
    f.step(1);
    assert!(
        !f.world.alive(f.hero),
        "Lethal damage while Fowl Play is on cooldown must kill"
    );
    f.world.raise_fallen_hero(0, f.pos(f.foe));
    let cd_after_respawn =
        f.world.abilities.get(f.hero).expect("book").slots[usize::from(fp_slot)].cooldown;
    assert_eq!(
        cd_after_respawn, 0,
        "Fowl Play cooldown must reset to 0 on hero respawn"
    );
}

#[test]
fn mass_serpent_ward_ring_hit_count_cap_talents_split_shot_and_reset_teardown() {
    let mut f = ss_arena(350);
    set_ss_skills(&mut f, 18, 4, 4, 4, 3);
    f.world.refresh_stats();

    let r_slot = slot_of(&f.world, f.hero, AbilityId::MASS_SERPENT_WARD);
    let aim = f.pos(f.foe);
    f.cast(0, r_slot, Target::Pos(aim));
    f.step(15);

    let wards: Vec<Entity> = f
        .world
        .timed_summons
        .iter()
        .filter(|s| {
            s.owner == f.hero
                && s.ability == AbilityId::MASS_SERPENT_WARD
                && f.world.alive(s.entity)
        })
        .map(|s| s.entity)
        .collect();
    assert_eq!(wards.len(), 10, "Mass Serpent Ward must spawn 10 wards");
    let first = wards[0];
    assert_eq!(
        stats_of(&f.world, first).damage,
        120,
        "L3 Serpent Ward damage must be 120"
    );
    assert_eq!(
        stats_of(&f.world, first).max_hp.to_int(),
        2 * bota_core::QUARTERS_A_PIP,
        "Base Serpent Ward HP must be 2 hero hits"
    );

    // L15 Right (+160 range), L20 Left (+1 ward health), L25 Left (+1 attack target split-shot).
    grant_talent(&mut f.world, f.hero, 3);
    grant_talent(&mut f.world, f.hero, 4);
    grant_talent(&mut f.world, f.hero, 6);
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.cast(0, r_slot, Target::Pos(aim));
    f.step(15);
    // Cast a 3rd time to verify 24-ward owner cap.
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.cast(0, r_slot, Target::Pos(aim));
    f.step(15);

    let wards_after: Vec<Entity> = f
        .world
        .timed_summons
        .iter()
        .filter(|s| s.owner == f.hero && f.world.alive(s.entity))
        .map(|s| s.entity)
        .collect();
    assert!(
        wards_after.len() <= crate::game::MAX_SERPENT_WARDS_PER_OWNER,
        "Active Serpent Wards must stay bounded by owner cap, got {}",
        wards_after.len()
    );
    let newest = *wards_after.last().expect("newest ward");
    assert_eq!(
        stats_of(&f.world, newest).max_hp.to_int(),
        3 * bota_core::QUARTERS_A_PIP,
        "L20 talent must raise ward HP to 3 hero hits"
    );
    assert_eq!(
        stats_of(&f.world, newest).attack_time,
        1600,
        "VPK 6989 Serpent Ward BAT must be 1.6s (1600ms)"
    );
    assert_eq!(
        f.world.class_pct_of(newest, f.foe),
        50,
        "Serpent Ward must use AttackClass::Piercing (50% vs heroes)"
    );
    assert_eq!(
        stats_of(&f.world, newest).attack_range.to_int(),
        810,
        "L15 talent must raise ward attack range from 650 to 810"
    );

    // L25 split-shot must hit a secondary enemy structure (tower) when attacking a hero.
    let wpos = f.pos(newest);
    let tower = f.world.spawn_unit(
        bota_core::tower_def(1),
        Team::Dire,
        Vec2 {
            x: wpos.x + Fixed::from_int(300),
            y: wpos.y,
        },
    );
    f.world.settle();
    f.world.fill_pools(tower);
    let tower_hp_before = f.hp(tower);
    f.world
        .perform_instant_attack(crate::game::InstantAttackSpec {
            projectile_speed: Some(Fixed::from_int(900)),
            ..crate::game::InstantAttackSpec::plain(newest, f.foe)
        });
    f.step(25);
    assert!(
        f.hp(tower) < tower_hp_before,
        "L25 Serpent Ward split-shot must hit a secondary enemy tower"
    );

    // Reset teardown cleans up all owned Serpent Wards.
    f.world
        .teardown_unit_combat_state(f.hero, crate::game::TeardownReason::Reset);
    let remaining = f
        .world
        .timed_summons
        .iter()
        .filter(|s| s.owner == f.hero && f.world.alive(s.entity))
        .count();
    assert_eq!(
        remaining, 0,
        "Reset teardown must clean up all Serpent Wards"
    );
}

#[test]
fn urnaconda_shard_aoe_damage_and_mega_serpent_ward() {
    let mut f = ss_arena(350);
    set_ss_skills(&mut f, 12, 4, 4, 4, 2);
    grant_shard(&mut f.world, f.hero);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let u_slot = slot_of(&f.world, f.hero, AbilityId::URNACONDA);
    let aim = f.pos(f.foe);
    f.cast(0, u_slot, Target::Pos(aim));
    let events = steps(&mut f, 25);

    // impact_damage 275 through 27 %: 200.75, reported 201.
    assert_eq!(
        hits_of(&events, f.foe, AbilityId::URNACONDA),
        [201],
        "Urnaconda impact must deal Magical AoE damage"
    );
    let mega: Vec<Entity> = f
        .world
        .timed_summons
        .iter()
        .filter(|s| {
            s.owner == f.hero && s.ability == AbilityId::URNACONDA && f.world.alive(s.entity)
        })
        .map(|s| s.entity)
        .collect();
    assert_eq!(mega.len(), 1, "Urnaconda must spawn 1 Mega Serpent Ward");
    // L2 Serpent Ward = 85 dmg * 4 = 340, HP = 2 * 4 = 8.
    assert_eq!(
        stats_of(&f.world, mega[0]).damage,
        340,
        "Mega Serpent Ward damage must be 4x"
    );
    assert_eq!(
        stats_of(&f.world, mega[0]).max_hp.to_int(),
        8 * bota_core::QUARTERS_A_PIP,
        "Mega Serpent Ward HP must be 4x (8 hero hits)"
    );
}

#[test]
fn shadow_shaman_ability_draft_on_non_shaman_body() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 350);
    // Replace Sven's slot 0 with Ether Shock and slot 1 with Fowl Play to verify zero HeroId gating.
    {
        let book = f.world.abilities.get_mut(f.hero).expect("book");
        book.slots[0].id = AbilityId::ETHER_SHOCK;
        book.slots[0].level = 4;
        book.slots[1].id = AbilityId::FOWL_PLAY;
        book.slots[1].level = 1;
        book.slots[1].cooldown = 0;
    }
    f.world.fill_pools(f.hero);
    f.world.refresh_stats();

    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    let events = steps(&mut f, 15);
    assert_eq!(
        hits_of(&events, f.foe, AbilityId::ETHER_SHOCK),
        [234],
        "Drafted Ether Shock must work on a non-Shadow Shaman hero body"
    );

    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(30);
    f.world.push_spell_hit(
        Some(f.foe),
        AbilityId::ETHER_SHOCK,
        f.hero,
        500,
        DamageKind::Magical,
        10_000,
    );
    f.step(1);
    assert!(
        f.world.alive(f.hero) && f.world.hexed(f.hero),
        "Drafted Fowl Play must work on a non-Shadow Shaman hero body"
    );
}

#[test]
fn level_fifteen_hex_talent_breaks_until_strong_dispel() {
    let mut f = HeroTestFixture::new(HeroId::SHADOW_SHAMAN, 400);
    set_ss_skills(&mut f, 15, 0, 4, 0, 0);
    let target = Target::Unit(wire_id(f.foe));
    assert!(f.world.cast_shadow_shaman_voodoo(f.hero, 3, target));
    assert!(f.world.hexed(f.foe));
    assert!(!f.world.broken(f.foe));
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Strong);

    assert!(f.world.learn_talent(f.hero, TalentSlot(2)));
    assert!(f.world.cast_shadow_shaman_voodoo(f.hero, 3, target));
    assert!(f.world.broken(f.foe));
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Basic);
    assert!(f.world.broken(f.foe));
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Strong);
    assert!(!f.world.broken(f.foe));
}

#[test]
fn flagged_break_prevents_fowl_play() {
    use bota_core::{ModFlags, StatDelta};
    let mut f = HeroTestFixture::new(HeroId::SHADOW_SHAMAN, 400);
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::BROKEN,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::BROKEN,
            },
            Some(f.foe),
            None,
            Some(90),
        ),
    );
    assert!(f.world.broken(f.hero));
    f.world
        .push_hit(Some(f.foe), f.hero, 3000, DamageKind::Pure, None);
    f.step(1);
    assert!(!f.world.alive(f.hero));
}

fn shackles_damage_on_a_creep(f: &mut HeroTestFixture) -> (Fixed, Vec<i32>) {
    let at = f.pos(f.hero) + Vec2::from_ints(200, 0);
    let creep = spawn_creep(&mut f.world, Team::Dire, at);
    f.world.set_order(creep, crate::game::UnitOrder::Hold);
    f.world.stats.get_mut(creep).expect("creep").magic_resist_bp = 0;
    let e_slot = slot_of(&f.world, f.hero, AbilityId::SHACKLES);
    f.cast(0, e_slot, Target::Unit(wire_id(creep)));
    let shackles = Some(bota_proto::Inflictor::Ability(AbilityId::SHACKLES));
    let full = f.hp(creep);
    let mut loss = Fixed::ZERO;
    let mut reports = Vec::new();
    for _ in 0..240 {
        f.world.health.get_mut(creep).expect("creep").hp = full;
        for event in f.world.step() {
            if let bota_proto::EventKind::Damaged {
                amount,
                target,
                inflictor,
                ..
            } = event.kind()
                && target == wire_id(creep)
                && inflictor == shackles
            {
                loss += full - f.hp(creep);
                reports.push(amount);
            }
        }
    }
    (loss, reports)
}

#[test]
fn shackles_deals_its_whole_total_damage_over_a_full_channel() {
    // Shackles pays 100 over 24 beats at rank one and 280 over 42 beats at rank four.
    for (rank, total, beats, report) in [(1, 100, 24, 5), (4, 280, 42, 7)] {
        let mut f = ss_arena(1500);
        set_ss_skills(&mut f, 15, 0, 0, rank, 0);
        f.world.put_modifier(
            f.hero,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
        );
        let (loss, reports) = shackles_damage_on_a_creep(&mut f);
        assert_eq!(loss, Fixed::from_int(total), "rank {rank}");
        assert_eq!(reports, vec![report; beats], "rank {rank}");
    }
}

#[test]
fn fowl_play_raises_two_chicken_images_beside_shadow_shaman() {
    let mut f = ss_arena(1500);
    set_ss_skills(&mut f, 6, 1, 1, 1, 1);
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(50);
    f.world.push_spell_hit(
        Some(f.foe),
        AbilityId::ETHER_SHOCK,
        f.hero,
        500,
        DamageKind::Magical,
        10_000,
    );
    f.step(1);
    let images: Vec<Entity> = f
        .world
        .entities
        .iter()
        .filter(|&e| f.world.illusion.get(e).is_some_and(|i| i.owner() == f.hero))
        .collect();
    assert_eq!(images.len(), 2, "three chickens in all");
    for &image in &images {
        assert!(f.world.hexed(image), "each image is a chicken");
    }
    f.step(3 * 30 + 1);
    assert!(
        images.iter().all(|&image| !f.world.alive(image)),
        "the images last as long as the hex"
    );
}

/// The ticks, counted from the cast, on which each of Mass Serpent Ward's ten wards launched an
/// attack at a hero standing 221 east and 36 north of the caster, wards in the order they appear.
fn serpent_ward_launches(ticks: u32) -> Vec<Vec<u32>> {
    let mut f = ss_arena(221);
    set_ss_skills(&mut f, 6, 1, 1, 1, 1);
    f.world.transform.get_mut(f.foe).expect("foe").pos = f.mid + Vec2::from_ints(221, 36);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(2000)),
    );
    f.world.refresh_stats();
    f.world.fill_pools(f.hero);
    let r_slot = slot_of(&f.world, f.hero, AbilityId::MASS_SERPENT_WARD);
    let aim = f.pos(f.foe);
    // The caster already faces the spot, so that the cast point starts with the order.
    f.world.transform.get_mut(f.hero).expect("hero").facing =
        bota_core::facing_towards(f.pos(f.hero), aim);
    let mut events = f.cast_events((0, r_slot, Target::Pos(aim)), 0);
    let mut wards: Vec<(u32, Vec<u32>)> = Vec::new();
    for tick in 0..ticks {
        for event in events.drain(..) {
            if let crate::game::Event::AttackLaunched { attacker, .. } = event
                && let Some((_, launches)) =
                    wards.iter_mut().find(|(ward, _)| *ward == attacker.idx)
            {
                launches.push(tick);
            }
        }
        // The foe outlasts every volley, so that the wards never run out of a target.
        f.world.fill_pools(f.foe);
        for summon in f.world.timed_summons.iter() {
            let ward = wire_id(summon.entity).idx;
            if summon.ability == AbilityId::MASS_SERPENT_WARD
                && !wards.iter().any(|(id, _)| *id == ward)
            {
                wards.push((ward, Vec::new()));
            }
        }
        events = f.world.advance_trusted(&[]);
    }
    wards.into_iter().map(|(_, launches)| launches).collect()
}

#[test]
fn mass_serpent_wards_all_launch_their_first_attack_on_one_tick_whichever_way_each_faces() {
    let launches = serpent_ward_launches(30);

    // Dota 7.42a, measured on the server: the wards spawn 0.3 s into the cast, take their target
    // the tick after, and every one launches 0.3 s (the attack point) later, though the ring
    // leaves each facing a different way; they turn on while the attack winds up.
    assert_eq!(launches, vec![vec![19]; 10]);
}

#[test]
fn mass_serpent_wards_launch_again_every_1600_ms() {
    let launches = serpent_ward_launches(80);

    assert_eq!(launches, vec![vec![19, 67]; 10]);
}

/// Where Mass Serpent Ward's wards stand, as the angle each lies from the spot cast on, after a
/// cast `toward` from the caster, with the ward's facing and the caster's.
fn serpent_ring_after_a_cast(toward: Vec2) -> (Vec<u16>, Vec<u16>, u16) {
    let mut f = ss_arena(900);
    set_ss_skills(&mut f, 6, 1, 1, 1, 1);
    f.world.fill_pools(f.hero);
    let r_slot = slot_of(&f.world, f.hero, AbilityId::MASS_SERPENT_WARD);
    let aim = f.pos(f.hero) + toward;
    f.world.transform.get_mut(f.hero).expect("hero").facing =
        bota_core::facing_towards(f.pos(f.hero), aim);
    f.cast(0, r_slot, Target::Pos(aim));
    while !f
        .world
        .timed_summons
        .iter()
        .any(|s| s.ability == AbilityId::MASS_SERPENT_WARD)
    {
        f.step(1);
    }
    let wards: Vec<Entity> = f
        .world
        .timed_summons
        .iter()
        .filter(|s| s.owner == f.hero && s.ability == AbilityId::MASS_SERPENT_WARD)
        .map(|s| s.entity)
        .collect();
    assert_eq!(wards.len(), 10, "the ring has ten wards");
    let angles = wards
        .iter()
        .map(|&ward| bota_core::facing_towards(aim, f.pos(ward)).brads)
        .collect();
    let facings = wards
        .iter()
        .map(|&ward| f.world.transform.get(ward).expect("ward").facing.brads)
        .collect();
    let casters = f.world.transform.get(f.hero).expect("hero").facing.brads;
    (angles, facings, casters)
}

#[test]
fn mass_serpent_ward_ring_starts_in_the_direction_of_the_cast_and_its_wards_face_as_the_caster() {
    // Dota 7.42a, `wsb_ring1` on the server: casts 300 units east, north, west and south put the
    // ten wards 150 from the spot at 36 degrees apart, one of them straight on the way of the
    // cast (0, 90, 180 and -90 degrees from the spot), every ward facing the way the caster did.
    for toward in [
        Vec2::from_ints(300, 0),
        Vec2::from_ints(0, 300),
        Vec2::from_ints(-300, 0),
        Vec2::from_ints(0, -300),
    ] {
        let (angles, facings, caster) = serpent_ring_after_a_cast(toward);
        let direction = bota_core::facing_towards(Vec2::ZERO, toward).brads;
        for angle in angles {
            let from_direction = i32::from(angle.wrapping_sub(direction)) % 6554;
            assert!(
                from_direction <= 8 || 6554 - from_direction <= 8,
                "a ward stands {from_direction} brads off the ring of the cast {toward:?}"
            );
        }
        assert!(
            facings.iter().all(|&facing| facing == caster),
            "every ward faces the way the caster does, {caster}: {facings:?}"
        );
    }
}
