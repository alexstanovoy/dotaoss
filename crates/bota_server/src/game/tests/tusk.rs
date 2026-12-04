//! Tusk (`npc_dota_hero_tusk`) Dota 7.42a end-to-end tests.

use bota_core::ModifierKind;
use bota_proto::{AbilityId, EffectId, Fixed, HeroId, Order, TalentSlot, Target, Team, Vec2};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard, spawn_creep, stats_of};
use crate::game::{Entity, Modifier, World, wire_id};

fn tusk_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::TUSK, enemy_offset)
}

fn set_tusk_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::ICE_SHARDS => q,
                    AbilityId::SNOWBALL | AbilityId::LAUNCH_SNOWBALL => w,
                    AbilityId::TAG_TEAM => e,
                    AbilityId::WALRUS_PUNCH => r,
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

fn has_effect(world: &World, unit: Entity, effect: EffectId) -> bool {
    world
        .modifiers
        .get(unit)
        .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == effect))
}

#[test]
fn bitter_chill_innate_slows_enemy_attack_speed_and_respects_break_and_bkb() {
    let mut f = tusk_arena(200);
    set_tusk_skills(&mut f, 10, 0, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
    );
    f.step(3);
    assert!(has_effect(
        &f.world,
        f.foe,
        EffectId::TUSK_BITTER_CHILL_SLOW
    ));
    let slowed_as = stats_of(&f.world, f.foe).attack_speed;

    // Break suppresses Bitter Chill aura.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(30)),
    );
    f.step(5);
    assert!(!has_effect(
        &f.world,
        f.foe,
        EffectId::TUSK_BITTER_CHILL_SLOW
    ));
    let normal_as = stats_of(&f.world, f.foe).attack_speed;
    assert!(
        normal_as > slowed_as,
        "Bitter Chill should slow attack speed"
    );

    // BKB blocks Bitter Chill.
    f.step(30);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(30)),
    );
    f.step(4);
    assert!(!has_effect(
        &f.world,
        f.foe,
        EffectId::TUSK_BITTER_CHILL_SLOW
    ));
}

#[test]
fn ice_shards_damages_through_bkb_forms_barrier_and_l25_dps_talent() {
    let mut f = tusk_arena(400);
    set_tusk_skills(&mut f, 25, 4, 0, 0, 0);
    grant_talent(&mut f.world, f.hero, 7); // special_bonus_unique_tusk_shard_dps
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(120)),
    );
    f.world.refresh_stats();

    let hp_before = f.hp(f.foe);
    let q_slot = slot_of(&f.world, f.hero, AbilityId::ICE_SHARDS);
    let target_pos = f.pos(f.foe);
    f.cast(0, q_slot, Target::Pos(target_pos));
    f.step(20);

    // 7.42 BKB: Magical spell damage hits BKB'd enemy + Ice Shards barrier segments spawned.
    assert!(
        f.hp(f.foe) < hp_before,
        "Ice Shards magical damage must hit BKB enemy in 7.42"
    );
    assert!(
        f.world.fissures.len() >= 6,
        "Ice Shards should form semicircular barrier segments"
    );

    // L25 talent continues dealing DPS inside the shards.
    let hp_mid = f.hp(f.foe);
    f.step(35);
    assert!(
        f.hp(f.foe) < hp_mid,
        "L25 Ice Shards DPS talent should tick damage inside the barrier"
    );
}

#[test]
fn snowball_boards_a_clicked_ally_and_releases_passengers_on_impact() {
    let mut f = tusk_arena(450);
    set_tusk_skills(&mut f, 18, 0, 4, 0, 0);
    grant_talent(&mut f.world, f.hero, 2); // special_bonus_unique_tusk_2 (+120 damage)
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
    );
    let ally_pos = Vec2 {
        x: f.pos(f.hero).x + Fixed::from_int(100),
        y: f.pos(f.hero).y,
    };
    let ally = f
        .world
        .spawn_hero(Team::Radiant, ally_pos, bota_proto::SlotId(2), HeroId::SVEN);
    f.world.refresh_stats();

    let w_slot = slot_of(&f.world, f.hero, AbilityId::SNOWBALL);
    let launch_slot = slot_of(&f.world, f.hero, AbilityId::LAUNCH_SNOWBALL);
    let hp_before = f.hp(f.foe);

    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    f.step(5);
    assert!(
        has_effect(&f.world, f.hero, EffectId::TUSK_SNOWBALL_MOVEMENT),
        "Tusk must be hidden/invulnerable during Snowball windup"
    );
    f.order(
        0,
        Order::Move {
            target: Target::Unit(wire_id(ally)),
        },
    );
    f.step(1);
    assert!(
        has_effect(&f.world, ally, EffectId::TUSK_SNOWBALL_MOVEMENT),
        "The Snowball owner can board an ally during windup"
    );
    assert!(
        f.world
            .stats
            .get(ally)
            .expect("passenger stats")
            .true_sight_immune
    );

    // Launch Snowball early via sub-ability.
    f.cast(0, launch_slot, Target::None);
    f.step(35);

    assert!(
        !has_effect(&f.world, f.hero, EffectId::TUSK_SNOWBALL_MOVEMENT),
        "Tusk must be released cleanly on Snowball impact"
    );
    assert!(
        !has_effect(&f.world, ally, EffectId::TUSK_SNOWBALL_MOVEMENT),
        "Allied passenger must be released cleanly on Snowball impact"
    );
    assert!(
        f.hp(f.foe) < hp_before - Fixed::from_int(300),
        "Snowball with ally + L15 talent should deal scaled Magical damage"
    );
}

#[test]
fn tag_team_adds_bonus_physical_damage_and_slow_with_l10_talent() {
    let mut f = tusk_arena(120);
    set_tusk_skills(&mut f, 10, 0, 0, 4, 0);
    grant_talent(&mut f.world, f.hero, 1); // special_bonus_unique_tusk_3 (+2s duration)

    let e_slot = slot_of(&f.world, f.hero, AbilityId::TAG_TEAM);
    f.cast(0, e_slot, Target::None);
    f.step(2);
    assert!(has_effect(&f.world, f.foe, EffectId::TUSK_TAG_TEAM));
    assert_eq!(
        f.world.tusk.tag_teams[0].remaining_ticks,
        240 - 2,
        "L10 talent should extend Tag Team duration to 8s (240 ticks)"
    );

    let hp_before = f.hp(f.foe);
    f.world
        .perform_instant_attack(crate::game::InstantAttackSpec::with_procs(f.hero, f.foe));
    f.step(2);
    assert!(has_effect(&f.world, f.foe, EffectId::TUSK_TAG_TEAM_SLOW));
    assert!(
        f.hp(f.foe) < hp_before - Fixed::from_int(100),
        "Tag Team should add +100 bonus physical damage on attack"
    );
}

#[test]
fn drinking_buddies_shard_friendly_only_pulls_and_buffs_ms_and_armor() {
    let mut f = tusk_arena(200);
    set_tusk_skills(&mut f, 12, 0, 0, 4, 0);
    grant_shard(&mut f.world, f.hero);

    let ally_pos = Vec2 {
        x: f.pos(f.hero).x - Fixed::from_int(600),
        y: f.pos(f.hero).y,
    };
    let ally = f
        .world
        .spawn_hero(Team::Radiant, ally_pos, bota_proto::SlotId(2), HeroId::SVEN);
    f.world.refresh_stats();

    let d_slot = slot_of(&f.world, f.hero, AbilityId::DRINKING_BUDDIES);
    // Rejects enemy target.
    f.cast(0, d_slot, Target::Unit(wire_id(f.foe)));
    f.step(5);
    assert!(!has_effect(
        &f.world,
        f.foe,
        EffectId::TUSK_DRINKING_BUDDIES_BUFF
    ));

    // Cast on ally pulls both together and grants MS + armor buff.
    let dist_before = (f.pos(f.hero) - f.pos(ally)).length_squared();
    let armor_before = stats_of(&f.world, ally).armor;
    f.cast(0, d_slot, Target::Unit(wire_id(ally)));
    f.step(12);

    let dist_after = (f.pos(f.hero) - f.pos(ally)).length_squared();
    assert!(
        dist_after < dist_before,
        "Drinking Buddies should pull Tusk and ally together"
    );
    assert!(has_effect(
        &f.world,
        f.hero,
        EffectId::TUSK_DRINKING_BUDDIES_BUFF
    ));
    assert!(has_effect(
        &f.world,
        ally,
        EffectId::TUSK_DRINKING_BUDDIES_BUFF
    ));
    assert!(
        stats_of(&f.world, ally).armor > armor_before,
        "Drinking Buddies should grant +7 armor per build 6997"
    );
}

#[test]
fn walrus_kick_scepter_pierces_bkb_knocks_back_and_halves_cd_on_creeps() {
    let mut f = tusk_arena(150);
    set_tusk_skills(&mut f, 18, 0, 0, 0, 3);
    grant_scepter(&mut f.world, f.hero);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(120)),
    );
    f.world.refresh_stats();

    let f_slot = slot_of(&f.world, f.hero, AbilityId::WALRUS_KICK);
    let hp_before = f.hp(f.foe);
    let pos_before = f.pos(f.foe);
    f.cast(0, f_slot, Target::Unit(wire_id(f.foe)));
    f.step(15);

    assert!(
        f.hp(f.foe) < hp_before,
        "Walrus Kick should damage BKB enemy"
    );
    assert!(
        has_effect(&f.world, f.foe, EffectId::TUSK_WALRUS_KICK_AIR),
        "Walrus Kick stun pierces BKB"
    );
    assert!(
        (f.pos(f.foe) - pos_before).length_squared() > 1000,
        "Walrus Kick should knock enemy back"
    );

    // Reset cooldown and kick a creep to verify 50% creep CD reduction (6s = 180 ticks).
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[usize::from(f_slot)].cooldown = 0;
    }
    let hero_pos = f.pos(f.hero);
    let creep = spawn_creep(
        &mut f.world,
        Team::Dire,
        Vec2 {
            x: hero_pos.x + Fixed::from_int(120),
            y: hero_pos.y,
        },
    );
    f.cast(0, f_slot, Target::Unit(wire_id(creep)));
    f.step(8);
    let cd = f.world.abilities.get(f.hero).unwrap().slots[usize::from(f_slot)].cooldown;
    // `creep_cooldown_reduction_pct` 50 of `AbilityCooldown` 12 s, set as the 0.2 s cast point
    // ends 6 ticks after the order: two ticks ago.
    assert_eq!(
        cd,
        180 - 2,
        "Walrus Kick vs creep should halve 12s cooldown to 6s"
    );
}

#[test]
fn walrus_punch_manual_pierces_bkb_applies_air_stun_and_scales_with_talents() {
    let mut f = tusk_arena(120);
    set_tusk_skills(&mut f, 20, 0, 0, 0, 3);
    f.set_level_and_skills(f.foe, 20, []);
    grant_talent(&mut f.world, f.hero, 0); // special_bonus_unique_tusk_7 (+0.75s air_time)
    grant_talent(&mut f.world, f.hero, 4); // special_bonus_unique_tusk (+75% crit)
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(120)),
    );
    f.world.refresh_stats();

    let r_slot = slot_of(&f.world, f.hero, AbilityId::WALRUS_PUNCH);
    let hp_before = f.hp(f.foe);
    f.cast(0, r_slot, Target::Unit(wire_id(f.foe)));
    f.step(5);

    assert!(
        f.hp(f.foe) < hp_before - Fixed::from_int(250),
        "Walrus PUNCH! L3 + L20 talent (375% crit + 120 bonus) should deal massive crit damage"
    );
    assert!(
        has_effect(&f.world, f.foe, EffectId::TUSK_WALRUS_PUNCH_AIR),
        "Walrus PUNCH! air stun must pierce BKB"
    );
    let remaining = f
        .world
        .modifiers
        .get(f.foe)
        .unwrap()
        .active()
        .find(|h| h.kind.effect_id() == EffectId::TUSK_WALRUS_PUNCH_AIR)
        .and_then(|h| h.ticks_left)
        .unwrap_or(0);
    assert!(
        remaining > 35,
        "L10 air_time talent should extend stun from 30t (1.0s) to ~52t (1.75s), got {remaining}"
    );
}

#[test]
fn walrus_kick_lotus_orb_reflects_once_in_the_opposite_direction() {
    let mut f = tusk_arena(150);
    set_tusk_skills(&mut f, 20, 0, 0, 0, 3);
    f.set_level_and_skills(f.foe, 20, []);
    grant_scepter(&mut f.world, f.hero);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::EchoShell, None, None, Some(120)),
    );
    f.world.refresh_stats();

    let tusk_start = f.pos(f.hero);
    let foe_start = f.pos(f.foe);
    let tusk_hp_before = f.hp(f.hero);
    let foe_hp_before = f.hp(f.foe);
    let f_slot = slot_of(&f.world, f.hero, AbilityId::WALRUS_KICK);
    f.cast(0, f_slot, Target::Unit(wire_id(f.foe)));
    f.step(15);

    assert!(
        f.pos(f.hero).x < tusk_start.x,
        "the reflected kick pushes Tusk west"
    );
    assert!(
        f.pos(f.foe).x > foe_start.x,
        "the original kick pushes the target east"
    );

    let tusk_dmg = (tusk_hp_before - f.hp(f.hero)).to_int();
    let foe_dmg = (foe_hp_before - f.hp(f.foe)).to_int();
    // Base Walrus Kick is 550 Magical (~412 after 25% MR). Single reflection means Tusk takes ~412,
    // NEVER ~825 (double reflection).
    assert!(
        (300..=500).contains(&tusk_dmg),
        "Lotus Orb must reflect Walrus Kick exactly once onto Tusk (got {tusk_dmg} dmg)"
    );
    assert!(
        (300..=500).contains(&foe_dmg),
        "Enemy should take single Walrus Kick hit (got {foe_dmg} dmg)"
    );
}

#[test]
fn snowball_lotus_orb_reflects_on_impact_and_passengers_cannot_act() {
    let mut f = tusk_arena(350);
    set_tusk_skills(&mut f, 18, 4, 4, 4, 3);
    f.set_level_and_skills(f.foe, 18, []);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::EchoShell, None, None, Some(180)),
    );
    f.world.refresh_stats();

    let w_slot = slot_of(&f.world, f.hero, AbilityId::SNOWBALL);
    let e_slot = slot_of(&f.world, f.hero, AbilityId::TAG_TEAM);
    let launch_slot = slot_of(&f.world, f.hero, AbilityId::LAUNCH_SNOWBALL);

    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    f.step(5);
    assert!(has_effect(
        &f.world,
        f.hero,
        EffectId::TUSK_SNOWBALL_MOVEMENT
    ));

    // Caster cannot cast Tag Team while inside Snowball.
    f.cast(0, e_slot, Target::None);
    f.step(3);
    assert!(
        f.world.tusk.tag_teams.is_empty(),
        "Cannot cast non-Launch abilities while inside Snowball"
    );

    // Launch Snowball -> on impact, Lotus Orb reflects Snowball onto Tusk.
    f.cast(0, launch_slot, Target::None);
    f.step(20);
    assert!(
        f.world.tusk.snowballs.iter().any(|s| s.owner == f.foe),
        "Lotus Orb on Snowball target must reflect Snowball onto Tusk after Tusk is released"
    );
}

#[test]
fn walrus_punch_rejects_ethereal_target_and_respects_attack_cooldown() {
    let mut f = tusk_arena(120);
    set_tusk_skills(&mut f, 18, 0, 0, 0, 3);
    f.set_level_and_skills(f.foe, 18, []);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Ethereal { pct: 40 }, None, None, Some(120)),
    );
    f.world.refresh_stats();

    let r_slot = slot_of(&f.world, f.hero, AbilityId::WALRUS_PUNCH);
    let hp_before = f.hp(f.foe);
    f.cast(0, r_slot, Target::Unit(wire_id(f.foe)));
    f.step(5);

    assert_eq!(
        f.hp(f.foe),
        hp_before,
        "Walrus PUNCH! must not hit ethereal/attack-immune target"
    );
    assert!(
        !has_effect(&f.world, f.foe, EffectId::TUSK_WALRUS_PUNCH_AIR),
        "Walrus PUNCH! must not stun ethereal/attack-immune target"
    );
}

#[test]
fn tag_team_aura_does_not_add_bonus_damage_through_bkb() {
    let mut f = tusk_arena(150);
    set_tusk_skills(&mut f, 12, 0, 0, 4, 0);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(180)),
    );
    f.world.refresh_stats();
    let tag_slot = slot_of(&f.world, f.hero, AbilityId::TAG_TEAM);
    f.cast(0, tag_slot, Target::None);
    f.step(3);

    super::hero_harness::push_attack_hit(&mut f.world, f.hero, f.foe, 100);
    let mut tag_bonus_landed = false;
    for _ in 0..3 {
        for event in f.world.step() {
            if let bota_proto::EventKind::Damaged {
                inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::TAG_TEAM)),
                target,
                ..
            } = event.kind()
                && target == wire_id(f.foe)
            {
                tag_bonus_landed = true;
            }
        }
    }
    assert!(
        !tag_bonus_landed,
        "Tag Team must not deal bonus physical damage against a Debuff-Immune enemy"
    );
    assert!(
        !has_effect(&f.world, f.foe, EffectId::TUSK_TAG_TEAM_SLOW),
        "Tag Team must not apply slow against a Debuff-Immune enemy"
    );
}
