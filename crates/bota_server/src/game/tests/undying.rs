//! End-to-end tests for Undying (`npc_dota_hero_undying`).

use bota_core::{ModifierKind as Mk, QUARTERS_A_PIP};
use bota_proto::{
    AbilityId as Ab, AbilitySlot, DamageKind as Dk, EffectId as Ef, Fixed, HeroId, Inflictor,
    ItemId, Order, RejectReason, SlotId, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard, spawn_creep};
use crate::game::{Entity, World, wire_id};

fn set_undying_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, d: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::DECAY => q,
                    Ab::SOUL_RIP => w,
                    Ab::TOMBSTONE => e,
                    Ab::UNDYING_BITE => d,
                    Ab::FLESH_GOLEM => r,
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
fn undying_spawn_stats_and_ceaseless_dirge_innate_respawn() {
    let mut f = HeroTestFixture::new(HeroId::UNDYING, 400);
    let s1 = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(s1.attributes.strength, Fixed::from_int(22));
    assert_eq!(s1.attributes.agility, Fixed::from_int(13));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(27));
    assert_eq!(f.world.carried_level(f.hero, Ab::CEASELESS_DIRGE), 1);

    // Raise Undying to L15 so normal respawn wait is much longer than 2.0s (60 ticks).
    // Also apply Break before death to verify P2 #4: Ceaseless Dirge is not breakable in VPK 6989.
    set_undying_skills(&mut f, 15, 0, 0, 0, 0, 0);
    let u = f.hero;
    f.world
        .apply_ability_mod(u, Mk::Broken, Some(f.foe), Ab::DECAY, Some(120));
    f.world.ensure_stats(u);
    f.world.push_hit(
        Some(f.foe),
        u,
        50_000,
        Dk::Pure,
        Some(Inflictor::Ability(Ab::DECAY)),
    );
    f.step(1);

    // Ceaseless Dirge sets respawn_left to 60 ticks (2.0s) and goes on cooldown (480s = 14400 ticks).
    assert!(f.world.seats[0].respawn_left <= 60);
    let cd = f
        .world
        .abilities
        .get(u)
        .unwrap()
        .slots
        .iter()
        .find(|s| s.id == Ab::CEASELESS_DIRGE)
        .unwrap()
        .cooldown;
    assert_eq!(cd, 14_400);

    // After 60 ticks, Undying stands alive again wearing CEASELESS_DIRGE_BUFF for 2.0s (60 ticks).
    f.step(60);
    assert!(f.world.alive(u));
    assert!(f.has_effect(u, Ef::CEASELESS_DIRGE_BUFF));
    f.step(61);
    assert!(!f.has_effect(u, Ef::CEASELESS_DIRGE_BUFF));

    // P2 #4 regression: dying a second time while Ceaseless Dirge is on cooldown does NOT trigger
    // rapid respawn and does NOT grant CEASELESS_DIRGE_BUFF when respawning later.
    f.world.push_hit(
        Some(f.foe),
        u,
        50_000,
        Dk::Pure,
        Some(Inflictor::Ability(Ab::DECAY)),
    );
    f.step(1);
    assert!(f.world.seats[0].respawn_left > 120);
    f.world.seats[0].respawn_left = 2;
    f.step(3);
    assert!(f.world.alive(u));
    assert!(!f.has_effect(u, Ef::CEASELESS_DIRGE_BUFF));
}

#[test]
fn decay_hero_str_steal_creep_double_damage_scepter_and_str_floor_clamp() {
    let mut f = HeroTestFixture::new(HeroId::UNDYING, 300);
    set_undying_skills(&mut f, 7, 4, 0, 0, 0, 0);
    let foe_pos = f.pos(f.foe);
    let creep = spawn_creep(&mut f.world, Team::Dire, foe_pos);

    let u_str_before = f.world.stats.get(f.hero).unwrap().attributes.strength;
    let foe_str_before = f.world.stats.get(f.foe).unwrap().attributes.strength;
    let foe_hp_before = f.hp(f.foe);
    let creep_hp_before = f.hp(creep);

    assert!(f.world.cast_decay(f.hero, 3, Target::Pos(foe_pos)));
    f.step(1);

    // Steals 4 STR from enemy hero and grants 4 STR to Undying.
    assert!(f.has_effect(f.foe, Ef::DECAY_DEBUFF));
    assert!(f.has_effect(f.hero, Ef::DECAY_BUFF));
    assert_eq!(
        f.world.stats.get(f.hero).unwrap().attributes.strength,
        u_str_before + Fixed::from_int(4)
    );
    assert_eq!(
        f.world.stats.get(f.foe).unwrap().attributes.strength,
        foe_str_before - Fixed::from_int(4)
    );
    // Creep takes 2x base Decay damage (280 vs 140 base before MR).
    let creep_loss = creep_hp_before - f.hp(creep);
    let hero_loss = foe_hp_before - f.hp(f.foe);
    assert!(creep_loss > hero_loss);

    // With Aghanim's Scepter, Decay steals 8 STR per hero hit (total 4 + 8 = 12).
    grant_scepter(&mut f.world, f.hero);
    assert!(f.world.cast_decay(f.hero, 3, Target::Pos(foe_pos)));
    assert_eq!(
        f.world.stats.get(f.hero).unwrap().attributes.strength,
        u_str_before + Fixed::from_int(12)
    );
    assert_eq!(
        f.world.stats.get(f.foe).unwrap().attributes.strength,
        foe_str_before - Fixed::from_int(12)
    );

    // P1 #3 regression: repeated Scepter Decays (stealing 44 total STR from a 25-STR hero)
    // clamp victim Strength at >= 1.0 and keep max_hp >= 222 (never <= 0), while Undying
    // gains the full stolen Strength.
    for _ in 0..4 {
        f.world.health.get_mut(f.foe).unwrap().hp = f.max_hp(f.foe);
        assert!(f.world.cast_decay(f.hero, 3, Target::Pos(foe_pos)));
    }
    let foe_stats = f.world.stats.get(f.foe).copied().unwrap();
    assert_eq!(foe_stats.attributes.strength, Fixed::ONE);
    assert!(foe_stats.max_hp >= Fixed::from_int(200));
    assert_eq!(
        f.world.stats.get(f.hero).unwrap().attributes.strength,
        u_str_before + Fixed::from_int(44)
    );
}

#[test]
fn soul_rip_enemy_nuke_bkb_ally_heal_and_tombstone_pip_heal() {
    let mut f = HeroTestFixture::new(HeroId::UNDYING, 300);
    set_undying_skills(&mut f, 7, 0, 4, 4, 0, 0);

    // Spawn 4 creeps near the target (at +950u from Undying, outside 1300u from Undying if placed
    // further, verifying P2 #6: search radius is centered around uc.to).
    let mut creeps = Vec::new();
    for i in 0..4 {
        let c = spawn_creep(
            &mut f.world,
            Team::Dire,
            f.mid + Vec2::from_ints(100 + i * 20, 80),
        );
        f.world.health.get_mut(c).unwrap().hp = Fixed::from_int(10);
        creeps.push(c);
    }

    // Cast Soul Rip on enemy hero: counts 4 creeps (excluding caster and target), deals 4 * 50 = 200 Magical damage.
    let foe_hp_before = f.hp(f.foe);
    assert!(
        f.world
            .cast_soul_rip(f.hero, 3, Target::Unit(wire_id(f.foe)))
    );
    f.step(1);
    assert!(f.hp(f.foe) < foe_hp_before - Fixed::from_int(100));
    // Non-lethal HP removal spares all 4 low-HP creeps at 1 HP.
    for &c in &creeps {
        assert!(f.world.alive(c));
        assert_eq!(f.hp(c).to_int(), 1);
    }

    // P1 #2 regression: Soul Rip cast on a BKB'd enemy hero deals Magical damage through BKB.
    f.world.apply_ability_mod(
        f.foe,
        Mk::SpellImmunity,
        Some(f.foe),
        Ab::SOUL_RIP,
        Some(300),
    );
    f.world.ensure_stats(f.foe);
    let bkb_hp_before = f.hp(f.foe);
    assert!(
        f.world
            .cast_soul_rip(f.hero, 3, Target::Unit(wire_id(f.foe)))
    );
    f.step(1);
    assert!(f.hp(f.foe) < bkb_hp_before);

    // Cast Soul Rip on wounded allied hero to heal them.
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (-120, 0));
    f.world.health.get_mut(ally).unwrap().hp = Fixed::from_int(100);
    assert!(
        f.world
            .cast_soul_rip(f.hero, 3, Target::Unit(wire_id(ally)))
    );
    f.step(1);
    assert!(f.hp(ally) > Fixed::from_int(100));

    // Cast Soul Rip on damaged allied Tombstone to heal it by 4 pips (16 pip quarters).
    let tomb = f
        .world
        .spawn_tombstone_at(f.hero, 3, f.mid + Vec2::from_ints(50, -50));
    f.world.health.get_mut(tomb).unwrap().hp = Fixed::from_int(QUARTERS_A_PIP);
    assert!(
        f.world
            .cast_soul_rip(f.hero, 3, Target::Unit(wire_id(tomb)))
    );
    assert_eq!(f.hp(tomb), Fixed::from_int(5 * QUARTERS_A_PIP));
}

#[test]
fn tombstone_summon_periodic_deathlust_zombies_shard_bunker_expiry_and_talents() {
    let mut f = HeroTestFixture::new(HeroId::UNDYING, 250);
    // Put enemy below 40% HP (with 0 attack damage so it doesn't kill the 1-pip zombie, and BKB
    // on f.foe to verify P2 #3: Deathlust slow pierces BKB).
    set_undying_skills(&mut f, 7, 0, 0, 4, 0, 0);
    f.world.health.get_mut(f.foe).unwrap().hp = Fixed::from_int(200);
    f.world.stat_bonus.insert(
        f.foe,
        crate::game::StatBonus {
            max_hp: 0,
            damage: -1000,
        },
    );
    f.world
        .apply_ability_mod(f.hero, Mk::Disarmed, Some(f.hero), Ab::TOMBSTONE, Some(300));
    f.world.apply_ability_mod(
        f.foe,
        Mk::SpellImmunity,
        Some(f.foe),
        Ab::TOMBSTONE,
        Some(300),
    );
    f.world.ensure_stats(f.foe);
    let foe_ms_bkb = f.world.stats.get(f.foe).unwrap().move_speed;

    let ally = f.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (120, 0));
    grant_shard(&mut f.world, f.hero);

    // Cast Tombstone directly on allied hero with Shard to summon Tombstone and bunker the ally.
    assert!(
        f.world
            .cast_tombstone(f.hero, 3, Target::Unit(wire_id(ally)))
    );
    assert!(f.has_effect(ally, Ef::TOMBSTONE_BUNKER));
    assert!(f.world.is_out_of_world(ally));
    assert!(f.world.stats.get(ally).unwrap().invulnerable);

    // Initial Zombie spawns next to f.foe and attacks, applying BKB-piercing -5% Deathlust slow and gaining L4 frenzy (+50% MS, +80 AS).
    let zombies: Vec<_> = f
        .world
        .entities
        .iter()
        .filter(|&e| f.world.is_tombstone_zombie(e))
        .collect();
    assert_eq!(zombies.len(), 1);
    f.step(20);
    assert!(f.has_effect(f.foe, Ef::TOMBSTONE_ZOMBIE_DEATHLUST));
    assert!(f.world.stats.get(f.foe).unwrap().move_speed < foe_ms_bkb);
    assert!(f.has_effect(zombies[0], Ef::TOMBSTONE_ZOMBIE_DEATHLUST));
    assert_eq!(
        f.world.stats.get(zombies[0]).unwrap().attack_speed,
        Fixed::from_int(180)
    );

    // After 84 ticks (2.8s at L4), Tombstone spawns a second Zombie wave.
    f.step(70);
    let zombies_after: Vec<_> = f
        .world
        .entities
        .iter()
        .filter(|&e| f.world.is_tombstone_zombie(e))
        .collect();
    assert!(zombies_after.len() >= 2);

    // Bunkered ally issuing a move order after 2.0s exits the Tombstone and gets bunker cooldown.
    f.world
        .set_order(ally, crate::game::UnitOrder::Move { pos: Vec2::ZERO });
    f.step(2);
    assert!(!f.has_effect(ally, Ef::TOMBSTONE_BUNKER));
    assert!(f.has_effect(ally, Ef::TOMBSTONE_BUNKER_CD));
    assert!(!f.world.is_out_of_world(ally));

    // P2 #1 regression: natural Tombstone expiry ejects a bunkered ally cleanly without stun
    // and applies TOMBSTONE_BUNKER_CD.
    let ally2 = f.spawn_seated(3, Team::Radiant, HeroId::SVEN, (-100, 0));
    let short_tomb = f.world.spawn_timed_summon(
        f.hero,
        Ab::TOMBSTONE,
        &bota_core::heroes::undying::TOMBSTONE_UNIT,
        f.mid + Vec2::from_ints(-100, 0),
        10,
        Some(5),
        4,
    );
    f.world.bunker_ally_in_tombstone(short_tomb, ally2);
    assert!(f.has_effect(ally2, Ef::TOMBSTONE_BUNKER));
    f.step(12);
    assert!(!f.world.alive(short_tomb));
    assert!(!f.has_effect(ally2, Ef::TOMBSTONE_BUNKER));
    assert!(f.has_effect(ally2, Ef::TOMBSTONE_BUNKER_CD));
    assert!(!f.world.held(ally2));

    // L25 Left Talent ("Tombstone on Death", special_bonus_unique_undying_3, slot 6) spawns a Tombstone when Undying dies.
    set_undying_skills(&mut f, 25, 0, 0, 4, 0, 0);
    learn_slot(&mut f.world, f.hero, 6);
    let tombs_before = f
        .world
        .entities
        .iter()
        .filter(|&e| f.world.is_tombstone_unit(e) && f.world.alive(e))
        .count();
    f.world.push_hit(
        Some(f.foe),
        f.hero,
        50_000,
        Dk::Pure,
        Some(Inflictor::Ability(Ab::DECAY)),
    );
    f.step(1);
    let tombs_after = f
        .world
        .entities
        .iter()
        .filter(|&e| f.world.is_tombstone_unit(e) && f.world.alive(e))
        .count();
    assert_eq!(tombs_after, tombs_before + 1);
}

#[test]
fn undying_bite_shard_unlock_lunge_physical_damage_zombie_spawn_and_linkens() {
    let mut f = HeroTestFixture::new(HeroId::UNDYING, 300);
    set_undying_skills(&mut f, 7, 0, 0, 0, 0, 0);

    // P0 #2 regression: UNDYING_BITE is Shard-granted, non-hidden in slot 3, cannot be learned
    // with skill points, and refuses cast before Shard is granted.
    let bite_def = bota_core::ability_def(Ab::UNDYING_BITE).unwrap();
    assert!(bite_def.granted_by_shard);
    assert!(!bite_def.hidden);
    assert!(!f.world.learn(f.hero, 3));
    assert!(
        !f.world
            .cast_undying_bite(f.hero, 0, Target::Unit(wire_id(f.foe)))
    );
    assert_eq!(
        f.world.validate_order(
            SlotId(0),
            None,
            &Order::Cast {
                slot: AbilitySlot(3),
                target: Target::Unit(wire_id(f.foe)),
            },
        ),
        Err(RejectReason::NotLearned)
    );

    grant_shard(&mut f.world, f.hero);
    assert_eq!(f.world.carried_level(f.hero, Ab::UNDYING_BITE), 1);

    let pos_before = f.pos(f.hero);
    let hp_before = f.hp(f.foe);
    let foe_dmg_before = f.world.stats.get(f.foe).unwrap().damage;
    let foe_ms_before = f.world.stats.get(f.foe).unwrap().move_speed;

    f.cast(0, 3, Target::Unit(wire_id(f.foe)));
    f.step(2);

    let pos_after = f.pos(f.hero);
    assert!(pos_after.x > pos_before.x);
    assert!(f.hp(f.foe) < hp_before);
    // P2 #2: applies -25% move speed slow and -40% attack damage reduction, and spawns a 3-pip Zombie (12 quarter-pips).
    assert!(f.world.stats.get(f.foe).unwrap().move_speed < foe_ms_before);
    assert!(f.world.stats.get(f.foe).unwrap().damage < foe_dmg_before);
    let bite_zombie = f
        .world
        .entities
        .iter()
        .find(|&e| f.world.is_tombstone_zombie(e))
        .expect("bite zombie spawned");
    assert_eq!(f.max_hp(bite_zombie), Fixed::from_int(3 * QUARTERS_A_PIP));

    // Linken's Sphere blocks Undying Bite at cast time.
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    f.step(1);
    f.world.abilities.get_mut(f.hero).unwrap().slots[3].cooldown = 0;
    let hp_linkens = f.hp(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(3), Target::Unit(wire_id(f.foe)))
    );
    f.step(1);
    assert!(f.hp(f.foe) >= hp_linkens);
}

#[test]
fn flesh_golem_percentage_strength_plague_zombie_on_attack_and_l25_talent() {
    let mut f = HeroTestFixture::new(HeroId::UNDYING, 130);
    set_undying_skills(&mut f, 18, 0, 0, 0, 0, 3);
    let str_before = f.world.stats.get(f.hero).unwrap().attributes.strength;
    let ms_before = f.world.stats.get(f.hero).unwrap().move_speed;

    f.cast(0, 5, Target::None);
    f.step(1);
    assert!(f.has_effect(f.hero, Ef::FLESH_GOLEM));
    let s_golem = f.world.stats.get(f.hero).copied().unwrap();
    // +60% Strength at L3 and +25 flat movement speed.
    assert_eq!(
        s_golem.attributes.strength,
        str_before * Fixed::from_ratio(160, 100)
    );
    assert_eq!(s_golem.move_speed, ms_before + Fixed::from_int(25));

    // L25 Right Talent (+50% Flesh Golem Strength Bonus -> +110% total -> 2.1x STR, slot 7).
    set_undying_skills(&mut f, 25, 0, 0, 0, 0, 3);
    let str_base_25 =
        f.world.stats.get(f.hero).unwrap().attributes.strength * Fixed::from_ratio(100, 160);
    learn_slot(&mut f.world, f.hero, 7);
    let str_talented = f.world.stats.get(f.hero).unwrap().attributes.strength;
    assert!(str_talented > str_base_25 * Fixed::from_int(2));

    // Attacking in Flesh Golem applies FLESH_GOLEM_PLAGUE (40% slow + 30% damage amp) and spawns a Zombie.
    let foe_ms_before = f.world.stats.get(f.foe).unwrap().move_speed;
    f.world.set_target(f.hero, f.foe);
    f.step(20);
    assert!(f.has_effect(f.foe, Ef::FLESH_GOLEM_PLAGUE));
    assert!(f.world.stats.get(f.foe).unwrap().move_speed < foe_ms_before);
    assert_eq!(f.world.stats.get(f.foe).unwrap().damage_taken_bp, 13_000);
    assert!(
        f.world
            .entities
            .iter()
            .any(|e| f.world.is_tombstone_zombie(e))
    );
}

#[test]
fn undying_abilities_work_on_non_undying_body_in_ability_draft() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 300);
    f.world.drafted_kits.enabled = true;
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[0] = crate::game::AbilityState {
            id: Ab::DECAY,
            level: 4,
            cooldown: 0,
            auto_cast: false,
        };
        book.slots[1] = crate::game::AbilityState {
            id: Ab::SOUL_RIP,
            level: 4,
            cooldown: 0,
            auto_cast: false,
        };
        book.slots[2] = crate::game::AbilityState {
            id: Ab::TOMBSTONE,
            level: 4,
            cooldown: 0,
            auto_cast: false,
        };
        book.slots[3] = crate::game::AbilityState {
            id: Ab::FLESH_GOLEM,
            level: 3,
            cooldown: 0,
            auto_cast: false,
        };
    }
    f.world.refresh_stats();

    // Granting Shard to a non-Undying hero who drafted Flesh Golem / Tombstone grants Undying Bite.
    grant_shard(&mut f.world, f.hero);
    assert_eq!(f.world.carried_level(f.hero, Ab::UNDYING_BITE), 1);

    let str_before = f.world.stats.get(f.hero).unwrap().attributes.strength;
    let foe_pos = f.pos(f.foe);
    assert!(f.world.cast_decay(f.hero, 3, Target::Pos(foe_pos)));
    assert_eq!(
        f.world.stats.get(f.hero).unwrap().attributes.strength,
        str_before + Fixed::from_int(4)
    );
    assert!(
        f.world
            .cast_undying_bite(f.hero, 0, Target::Unit(wire_id(f.foe)))
    );
    assert!(
        f.world
            .entities
            .iter()
            .any(|e| f.world.is_tombstone_zombie(e))
    );
}

#[test]
fn basic_dispel_removes_flesh_golem_plague() {
    let mut f = HeroTestFixture::new(HeroId::UNDYING, 130);
    set_undying_skills(&mut f, 18, 0, 0, 0, 0, 3);
    f.cast(0, 5, Target::None);
    f.world.set_target(f.hero, f.foe);
    f.step(20);
    assert!(f.has_effect(f.foe, Ef::FLESH_GOLEM_PLAGUE));
    f.world.dispel(
        f.foe,
        crate::game::Dispel::Debuffs,
        crate::game::DispelPower::Basic,
    );
    assert!(!f.has_effect(f.foe, Ef::FLESH_GOLEM_PLAGUE));
}

/// Each Decay's Strength steal runs out on its own clock (`decay_duration`, 35 s): a second
/// Decay 20 s after the first does not hold the first one's 4 Strength past its 35 s.
#[test]
fn each_decay_steal_expires_on_its_own_clock() {
    let mut f = HeroTestFixture::new(HeroId::UNDYING, 300);
    set_undying_skills(&mut f, 7, 4, 0, 0, 0, 0);
    for unit in [f.hero, f.foe] {
        for kind in [Mk::Disarmed, Mk::Rooted] {
            let held = crate::game::Modifier::new(kind, None, None, Some(60 * 30));
            f.world.put_modifier(unit, held);
        }
    }
    let strength = |f: &HeroTestFixture, unit| f.world.stats.get(unit).unwrap().attributes.strength;
    let (undying_before, foe_before) = (strength(&f, f.hero), strength(&f, f.foe));

    assert!(f.world.cast_decay(f.hero, 3, Target::Pos(f.pos(f.foe))));
    f.step(20 * 30);
    assert!(f.world.cast_decay(f.hero, 3, Target::Pos(f.pos(f.foe))));
    f.step(1);
    assert_eq!(strength(&f, f.hero), undying_before + Fixed::from_int(8));
    assert_eq!(strength(&f, f.foe), foe_before - Fixed::from_int(8));
    let check_counter = |f: &HeroTestFixture, unit, id, stacks| {
        let view = f.world.view_full();
        let shown = view.unit(crate::game::wire_id(unit)).expect("unit in view");
        let counters: Vec<_> = shown.effects.iter().filter(|held| held.id == id).collect();
        assert_eq!(counters.len(), 1, "one visible Decay counter");
        assert_eq!(
            counters[0].stacks,
            Some(stacks),
            "Strength shown on counter"
        );
        assert!(counters[0].ticks_left.unwrap() > 30 * 30 || stacks == 4);
    };
    check_counter(&f, f.hero, Ef::DECAY_BUFF, 8);
    check_counter(&f, f.foe, Ef::DECAY_DEBUFF, 8);

    f.step(16 * 30);
    assert_eq!(
        strength(&f, f.hero),
        undying_before + Fixed::from_int(4),
        "the first Decay's Strength is gone at its 35 s"
    );
    assert_eq!(strength(&f, f.foe), foe_before - Fixed::from_int(4));
    check_counter(&f, f.hero, Ef::DECAY_BUFF, 4);
    check_counter(&f, f.foe, Ef::DECAY_DEBUFF, 4);

    f.step(20 * 30);
    assert_eq!(strength(&f, f.hero), undying_before);
    assert_eq!(strength(&f, f.foe), foe_before);
    assert!(!f.has_effect(f.hero, Ef::DECAY_BUFF));
    assert!(!f.has_effect(f.foe, Ef::DECAY_DEBUFF));
}

#[test]
fn ceaseless_dirge_waits_its_whole_cooldown_through_cooldown_reduction_and_refreshes() {
    let mut f = HeroTestFixture::new(HeroId::UNDYING, 400);
    set_undying_skills(&mut f, 15, 0, 0, 0, 0, 0);
    let u = f.hero;
    give_item(&mut f.world, u, SlotId(0), ItemId::OCTARINE_CORE);
    assert!(f.world.stats.get(u).unwrap().cooldown_rate_bp < bota_core::rules::NOMINAL_BP);
    f.world.push_hit(
        Some(f.foe),
        u,
        50_000,
        Dk::Pure,
        Some(Inflictor::Ability(Ab::DECAY)),
    );
    f.step(1);
    let dirge = |world: &World| {
        world
            .abilities
            .get(u)
            .unwrap()
            .slots
            .iter()
            .find(|s| s.id == Ab::CEASELESS_DIRGE)
            .unwrap()
            .cooldown
    };
    assert_eq!(dirge(&f.world), 14_400, "no cooldown reduction");
    f.world.refresh_cooldowns(u, true);
    assert_eq!(dirge(&f.world), 14_400, "no refresh");
}
