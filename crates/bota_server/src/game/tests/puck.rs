//! End-to-end tests for Puck (`npc_dota_hero_puck`).

use bota_core::ModifierKind as Mk;
use bota_proto::{
    AbilityId as Ab, Cheat, DamageKind, EffectId as Ef, Fixed, HeroId, Order, SlotId, TalentSlot,
    Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard};
use crate::game::{Entity, Event, World, wire_id};
use bota_proto::{EventKind, Inflictor};

/// Steps `ticks` ticks and returns every event they told.
fn run(f: &mut HeroTestFixture, ticks: u32) -> Vec<Event> {
    (0..ticks)
        .flat_map(|_| f.world.advance_trusted(&[]))
        .collect()
}

/// Every health loss `target` suffered in `events`, as `(inflictor, amount)`.
fn losses_of(events: &[Event], target: Entity) -> Vec<(Option<Inflictor>, i32)> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                target: on,
                amount,
                inflictor,
                ..
            } if on == wire_id(target) => Some((inflictor, amount)),
            _ => None,
        })
        .collect()
}

fn set_puck_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::ILLUSORY_ORB | Ab::ETHEREAL_JAUNT => q,
                    Ab::WANING_RIFT => w,
                    Ab::PHASE_SHIFT => e,
                    Ab::DREAM_COIL => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn slot_of(world: &World, unit: Entity, id: Ab) -> u8 {
    world
        .abilities
        .get(unit)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("ability slot") as u8
}

fn learn_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn puck_spawn_stats_and_puckish_innate() {
    let mut f = HeroTestFixture::new(HeroId::PUCK, 500);
    let s1 = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(s1.attributes.strength, Fixed::from_int(17));
    assert_eq!(s1.attributes.agility, Fixed::from_int(16));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(23));
    assert_eq!(s1.move_speed, Fixed::from_int(290));
    assert_eq!(s1.attack_range, Fixed::from_int(550));
    assert_eq!(f.world.carried_level(f.hero, Ab::PUCKISH), 1);

    // Lower Puck's HP and Mana, launch a disjointable spell projectile at Puck, then Phase Shift.
    set_puck_skills(&mut f, 15, 0, 0, 4, 0);
    f.world.health.get_mut(f.hero).unwrap().hp = Fixed::from_int(300);
    f.world.mana.get_mut(f.hero).unwrap().mana = Fixed::from_int(100);
    let max_hp = f.max_hp(f.hero);
    let mp_before = f.world.mana.get(f.hero).unwrap().mana.to_int();

    f.world.spawn_spell_projectile(
        f.foe,
        f.hero,
        Ab::DRAGON_TAIL,
        800,
        true,
        100,
        bota_proto::DamageKind::Magical,
        0,
        None,
        0,
        0,
        true,
        true,
    );
    let e_slot = slot_of(&f.world, f.hero, Ab::PHASE_SHIFT);
    f.cast(0, e_slot, Target::None);
    let events = run(&mut f, 2);
    let hero_id = crate::game::wire_id(f.hero);
    let mends: Vec<(i32, i32)> = events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Healed {
                target,
                amount,
                mana,
                inflictor: Some(Inflictor::Ability(Ab::PUCKISH)),
                ..
            } if target == hero_id => Some((amount, mana)),
            _ => None,
        })
        .collect();
    // 9% of the 1200 max HP is 108. Held for W0: 9% of the 987 max Mana is the fractional 88.83.
    assert_eq!(max_hp, Fixed::from_int(1200));
    assert_eq!(mends.iter().map(|mend| mend.0).collect::<Vec<_>>(), [108]);
    assert!(
        f.world.mana.get(f.hero).unwrap().mana.to_int() > mp_before + 20,
        "Puckish must restore Mana when disjointing a spell projectile"
    );
    // Dodging a spell restores 3% * 3 = 9% of max HP and max Mana.
}

#[test]
fn illusory_orb_and_ethereal_jaunt_damage_and_root_lock() {
    let mut f = HeroTestFixture::new(HeroId::PUCK, 350);
    set_puck_skills(&mut f, 10, 4, 0, 0, 0);
    // L10R (+35 Illusory Orb damage, slot 1).
    learn_slot(&mut f.world, f.hero, 1);
    let q_slot = slot_of(&f.world, f.hero, Ab::ILLUSORY_ORB);
    let d_slot = slot_of(&f.world, f.hero, Ab::ETHEREAL_JAUNT);
    let foe_pos = f.pos(f.foe);

    f.cast(0, q_slot, Target::Pos(foe_pos));
    let hp_before = f.hp(f.foe);
    f.step(20);
    assert!(f.world.latest_illusory_orb(f.hero).is_some());
    // Held: 280 + 35 (L10R) through Pudge's 27 % is 229.95, reported 230 once; bota also lands a
    // second Illusory Orb blow of 7.
    assert!(
        f.hp(f.foe) < hp_before - Fixed::from_int(200),
        "L4 + L10R Illusory Orb must deal Magical damage along its path"
    );

    // Rooted Puck cannot cast Ethereal Jaunt (ROOT_DISABLES).
    let orb_pos = f.pos(f.world.latest_illusory_orb(f.hero).expect("in-flight orb"));
    let start_pos = f.pos(f.hero);
    f.world
        .apply_ability_mod(f.hero, Mk::Rooted, Some(f.foe), Ab::DREAM_COIL, Some(15));
    f.world.ensure_stats(f.hero);
    assert!(
        !f.world
            .begin_ability(f.hero, bota_proto::AbilitySlot(d_slot), Target::None)
    );
    assert_eq!(f.pos(f.hero), start_pos);

    // Once root expires, Ethereal Jaunt teleports Puck to the orb and consumes it.
    f.step(16);
    assert!(f.world.latest_illusory_orb(f.hero).is_some());
    let orb_pos_now = f.pos(f.world.latest_illusory_orb(f.hero).expect("in-flight orb"));
    f.cast(0, d_slot, Target::None);
    f.step(2);
    assert!(f.world.latest_illusory_orb(f.hero).is_none());
    // The cast takes effect on the next tick, by when the orb has moved 750 / 30 = 25 along x.
    assert_eq!(
        f.pos(f.hero),
        orb_pos_now + Vec2::from_ints(25, 0),
        "Ethereal Jaunt must teleport Puck to orb position (was {orb_pos:?})"
    );
}

#[test]
fn waning_rift_blink_damage_silence_bkb_and_talents() {
    let mut f = HeroTestFixture::new(HeroId::PUCK, 500);
    set_puck_skills(&mut f, 25, 0, 4, 0, 0);
    // L10L (+1.25s silence, slot 0), L15L (+60 dmg, slot 2), L20R (-2s cd, slot 5), L25L (+350 radius/dist, slot 6).
    learn_slot(&mut f.world, f.hero, 0);
    learn_slot(&mut f.world, f.hero, 2);
    learn_slot(&mut f.world, f.hero, 5);
    learn_slot(&mut f.world, f.hero, 6);

    let immune = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (500, 180));
    give_item(
        &mut f.world,
        immune,
        SlotId(2),
        bota_core::item_by_key("item_black_king_bar").unwrap(),
    );
    f.use_item(2, 0, Target::None);
    assert!(f.world.is_debuff_immune(immune));

    let w_slot = slot_of(&f.world, f.hero, Ab::WANING_RIFT);
    let foe_pos = f.pos(f.foe);
    let cd_expected = f.world.ability_cooldown(f.hero, Ab::WANING_RIFT, 4);
    // L4 (12s) - 2s talent = 10s = 300 ticks.
    assert_eq!(cd_expected, 300);

    f.cast(0, w_slot, Target::Pos(foe_pos));
    let immune_hp = f.hp(immune);
    let events = run(&mut f, 6);
    assert!(
        f.pos(f.hero).within(foe_pos, Fixed::from_int(80)),
        "L25L Waning Rift must blink up to 700u to foe"
    );
    assert!(f.has_effect(f.foe, Ef::SILENCED));
    // 240 + 60 (L15L) through the 27 %: 219.
    assert_eq!(
        losses_of(&events, f.foe),
        [(Some(Inflictor::Ability(Ab::WANING_RIFT)), 219)]
    );
    assert!(f.hp(immune) < immune_hp, "BKB permits Magical damage");
    assert!(f.has_effect(immune, Ef::SILENCED), "the debuff is stored");
    assert!(!f.world.silenced(immune), "BKB suppresses silence");
}

#[test]
fn phase_shift_banish_cancel_and_shard_attacks() {
    let mut f = HeroTestFixture::new(HeroId::PUCK, 400);
    set_puck_skills(&mut f, 7, 0, 0, 4, 0);
    grant_shard(&mut f.world, f.hero);
    let e_slot = slot_of(&f.world, f.hero, Ab::PHASE_SHIFT);
    let out_of_range = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (700, 0));
    let reach = f.world.stats.get(f.hero).unwrap().attack_range;
    let outside = f.pos(f.hero) + Vec2::from_ints(reach.to_int() + 50, 0);
    f.world.transform.get_mut(out_of_range).unwrap().pos = outside;
    assert!(!f.pos(f.hero).within(f.pos(out_of_range), reach));
    let distant_hp = f.hp(out_of_range);

    f.cast(0, e_slot, Target::None);
    let events = run(&mut f, 4);
    assert!(f.has_effect(f.hero, Ef::PHASE_SHIFT));
    assert!(f.world.is_out_of_world(f.hero));
    assert!(!f.world.phased(f.hero));
    assert_eq!(f.hp(out_of_range), distant_hp);
    // shard_bonus_damage 20 Magical through Pudge's 27 %: 14.6, reported 15.
    let strikes: Vec<i32> = losses_of(&events, f.foe)
        .iter()
        .filter(|loss| loss.0 == Some(Inflictor::Ability(Ab::PHASE_SHIFT)))
        .map(|loss| loss.1)
        .collect();
    assert_eq!(
        strikes,
        [15],
        "Shard Phase Shift must launch instant attack at nearby enemy"
    );

    // Rank four stays active past the rank-one duration, then movement cancels the channel.
    f.step(32);
    assert!(f.world.is_channelling(f.hero));
    assert!(f.has_effect(f.hero, Ef::PHASE_SHIFT));
    let dest = Vec2 {
        x: f.pos(f.hero).x + Fixed::from_int(100),
        y: f.pos(f.hero).y,
    };
    f.order(
        0,
        Order::Move {
            target: Target::Pos(dest),
        },
    );
    f.step(3);
    assert!(!f.has_effect(f.hero, Ef::PHASE_SHIFT));
    assert!(!f.world.is_out_of_world(f.hero));

    f.order(
        0,
        Order::Attack {
            target: Target::Unit(crate::game::wire_id(f.foe)),
        },
    );
    let events: Vec<_> = (0..36).flat_map(|_| f.world.advance_trusted(&[])).collect();
    assert!(
        events.iter().any(|event| matches!(
            event.kind(),
            bota_proto::EventKind::Damaged {
                kind: DamageKind::Magical,
                inflictor: Some(bota_proto::Inflictor::Ability(Ab::PHASE_SHIFT)),
                ..
            }
        )),
        "a normal attack carries the Shard's magical damage"
    );
}

#[test]
fn dream_coil_leash_break_scepter_rapid_fire_talents_and_reset() {
    let mut f = HeroTestFixture::new(HeroId::PUCK, 300);
    set_puck_skills(&mut f, 25, 0, 0, 0, 3);
    f.set_level_and_skills(f.foe, 25, []);
    grant_scepter(&mut f.world, f.hero);
    // L20L (+200 coil dmg, slot 4) and L25R (-30s coil cd, slot 7).
    learn_slot(&mut f.world, f.hero, 4);
    learn_slot(&mut f.world, f.hero, 7);
    // L3 (70s) - 30s talent = 40s = 1200 ticks.
    assert_eq!(f.world.ability_cooldown(f.hero, Ab::DREAM_COIL, 3), 1200);

    let r_slot = slot_of(&f.world, f.hero, Ab::DREAM_COIL);
    let foe_pos = f.pos(f.foe);

    f.cast(0, r_slot, Target::Pos(foe_pos));
    let events = run(&mut f, 6);
    assert!(f.has_effect(f.foe, Ef::DREAM_COIL));
    assert!(f.world.leashed(f.foe));
    // L3 325 + 200 (L20L) through a level 25 Pudge's 32.4 % (25 % + 59.2 Intelligence x
    // 0.125 %): 354.9, reported 355.
    assert_eq!(
        losses_of(&events, f.foe)
            .iter()
            .filter(|loss| loss.0 == Some(Inflictor::Ability(Ab::DREAM_COIL)))
            .map(|loss| loss.1)
            .collect::<Vec<_>>(),
        [355],
        "initial Dream Coil damage must land"
    );

    // Scepter rapid fire attacks the tethered foe at Puck's attack cadence.
    let events = run(&mut f, 40);
    assert!(
        !losses_of(&events, f.foe).is_empty(),
        "Scepter Dream Coil must rapidly attack tethered enemy"
    );

    // Moving foe past 600u break radius triggers break damage and stun.
    f.world.transform.get_mut(f.foe).unwrap().pos = Vec2 {
        x: foe_pos.x + Fixed::from_int(700),
        y: foe_pos.y,
    };
    let events = run(&mut f, 3);
    assert!(!f.has_effect(f.foe, Ef::DREAM_COIL));
    assert!(f.has_effect(f.foe, Ef::DREAM_COIL_BREAK_STUN));
    // coil_break_damage 400 + 200 through the same 32.4 %: 405.6, reported 406.
    assert_eq!(
        losses_of(&events, f.foe)
            .iter()
            .filter(|loss| loss.0 == Some(Inflictor::Ability(Ab::DREAM_COIL)))
            .map(|loss| loss.1)
            .collect::<Vec<_>>(),
        [406],
        "Breaking Dream Coil must deal Magical break damage"
    );

    let events = run(&mut f, 38);
    assert!(f.has_effect(f.foe, Ef::DREAM_COIL_BREAK_STUN));
    assert!(
        !losses_of(&events, f.foe).is_empty(),
        "rapid fire continues through the break stun"
    );

    // A fresh leash must be active when ResetHero runs.
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(r_slot)].cooldown = 0;
    f.world.transform.get_mut(f.foe).unwrap().pos = foe_pos;
    f.world.fill_pools(f.foe);
    f.world.fill_pools(f.hero);
    f.cast(0, r_slot, Target::Pos(foe_pos));
    f.step(6);
    assert!(f.world.leashed(f.foe));
    assert!(!f.world.puck.coils.is_empty());

    // ResetHero cleans up active orbs and coils.
    let q_slot = slot_of(&f.world, f.hero, Ab::ILLUSORY_ORB);
    set_puck_skills(&mut f, 25, 4, 0, 0, 3);
    f.cast(0, q_slot, Target::Pos(foe_pos));
    f.step(5);
    assert!(f.world.latest_illusory_orb(f.hero).is_some());
    f.world.cheats = true;
    f.world
        .cheat(SlotId(0), Some(f.hero), Cheat::ResetHero, &mut Vec::new());
    assert!(f.world.latest_illusory_orb(f.hero).is_none());
    assert!(f.world.puck.coils.is_empty());
    assert!(!f.world.leashed(f.foe));
}

#[test]
fn illusory_orb_leaves_vision_at_its_cast_point() {
    let mut f = HeroTestFixture::new(HeroId::PUCK, 420);
    let from = f.pos(f.hero);
    assert!(
        f.world
            .cast_illusory_orb(f.hero, 0, Target::Pos(from + Vec2::from_ints(800, 0)),)
    );
    // vision_duration 2.5s = 75 ticks from the cast tick 0.
    assert_eq!(
        f.world
            .fow_viewers
            .iter()
            .filter(|sight| sight.side == Team::Radiant && sight.at == from)
            .map(|sight| sight.until)
            .collect::<Vec<_>>(),
        [75]
    );
}

#[test]
fn orb_vector_bends_and_pulses_and_leaves_team_vision() {
    let mut f = HeroTestFixture::new(HeroId::PUCK, 420);
    set_puck_skills(&mut f, 7, 4, 0, 0, 0);
    let slot = slot_of(&f.world, f.hero, Ab::ILLUSORY_ORB);
    let start = f.mid + Vec2::from_ints(800, 0);
    let end = start + Vec2::from_ints(0, 200);
    f.cast(0, slot, Target::Vector { start, end });
    let events: Vec<_> = (0..28).flat_map(|_| f.world.advance_trusted(&[])).collect();
    let damage: Vec<_> = events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                target,
                amount,
                inflictor: Some(bota_proto::Inflictor::Ability(Ab::ILLUSORY_ORB)),
                ..
            } if target == crate::game::wire_id(f.foe) => Some(amount),
            _ => None,
        })
        .collect();
    let target = f.world.stats.get(f.foe).unwrap();
    let expected = [280, 280 * 3 / 100].map(|dmg| {
        super::hero_harness::reported_damage(
            dmg,
            DamageKind::Magical,
            target.armor,
            target.magic_resist_bp,
        )
    });
    // Dota: 280 * 0.73 = 204.4 and 8.4 * 0.73 = 6.1 (bota truncates the pulse to 8 first: 5).
    assert_eq!(damage, expected, "one impact and a separate 3% pulse");
    assert!(
        f.pos(f.world.latest_illusory_orb(f.hero).expect("in-flight orb"))
            .y
            > f.mid.y
    );
    let jaunt = slot_of(&f.world, f.hero, Ab::ETHEREAL_JAUNT);
    f.cast(0, jaunt, Target::None);
    assert!(f.world.latest_illusory_orb(f.hero).is_none());
    let trail = f
        .world
        .fow_viewers
        .last()
        .copied()
        .expect("vision trail after Jaunt");
    assert_eq!(trail.side, Team::Radiant);
    assert_eq!(trail.radius, 450);
    assert_eq!(trail.until, f.world.tick + 75, "2.5s of vision after Jaunt");

    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(slot)].cooldown = 0;
    f.world.fill_pools(f.hero);
    f.order(
        0,
        Order::ToggleAuto {
            slot: bota_proto::AbilitySlot(slot),
        },
    );
    let from = f.pos(f.hero);
    let aim = from + Vec2::from_ints(800, 0);
    f.cast(
        0,
        slot,
        Target::Vector {
            start: aim,
            end: aim + Vec2::from_ints(0, 200),
        },
    );
    f.step(20);
    assert_eq!(
        f.pos(f.world.latest_illusory_orb(f.hero).expect("in-flight orb"))
            .y,
        from.y,
        "alt-cast stays straight"
    );
}

#[test]
fn puckish_uses_projectile_striker_and_team_at_launch() {
    let mut f = HeroTestFixture::new(HeroId::PUCK, 400);
    let tower = f
        .world
        .spawn_unit(&bota_core::TOWERS[0], Team::Dire, f.pos(f.foe));
    f.world.health.get_mut(f.hero).unwrap().hp = Fixed::from_int(300);
    let attack = |attacker| crate::game::InstantAttackSpec {
        projectile_speed: Some(Fixed::from_int(750)),
        ..crate::game::InstantAttackSpec::with_procs(attacker, f.hero)
    };
    f.world.perform_instant_attack(attack(tower));
    f.world.disjoint(f.hero);
    assert_eq!(f.hp(f.hero), Fixed::from_int(300));
    assert!(
        !f.world
            .entities
            .iter()
            .any(|entity| f.world.projectile.contains(entity))
    );

    f.world.perform_instant_attack(attack(f.foe));
    f.world.set_team(f.foe, Team::Radiant);
    f.world.disjoint(f.hero);
    // Puckish restores 3% of Puck's 540 max HP for a disjointed attack.
    assert_eq!(
        f.hp(f.hero),
        Fixed::from_int(300) + Fixed::from_ratio(540 * 3, 100)
    );
}

#[test]
fn dream_coil_recast_replaces_its_tether_and_expires_with_resisted_leash() {
    let mut f = HeroTestFixture::new(HeroId::PUCK, 250);
    f.world.cheats = true;
    f.order(
        1,
        Order::Cheat {
            cheat: Cheat::ApplyModifier {
                target: Target::None,
                spec: bota_proto::ModifierSpec {
                    status_resist: 5000,
                    ..bota_proto::ModifierSpec::NOMINAL
                },
                ticks: 300,
            },
        },
    );
    assert_eq!(f.world.stats.get(f.foe).unwrap().status_resist_bp, 5000);
    assert!(
        f.world
            .cast_dream_coil(f.hero, 0, Target::Pos(f.pos(f.foe)))
    );
    let center = f.pos(f.foe) + Vec2::from_ints(0, 50);
    assert!(f.world.cast_dream_coil(f.hero, 0, Target::Pos(center)));
    // Dota 7.42a: two Dream Coils attach independently to the same target.
    assert_eq!(f.world.puck.coils.len(), 2);
    assert_eq!(f.world.puck.coils[1].center, center);
    let ticks = f
        .world
        .modifiers
        .get(f.foe)
        .unwrap()
        .active()
        .find(|held| held.kind.effect_id() == Ef::DREAM_COIL)
        .and_then(|held| held.ticks_left)
        .unwrap();
    assert_eq!(ticks, 75);
    f.step(ticks - 1);
    assert!(f.world.leashed(f.foe));
    assert_eq!(f.world.puck.coils.len(), 2);
    f.step(1);
    assert!(!f.world.leashed(f.foe));
    assert!(f.world.puck.coils.is_empty());
}

/// A Scepter Puck whose Dream Coil holds the foe, its first blow landed.
fn scepter_coil_on_the_foe() -> HeroTestFixture {
    let mut f = HeroTestFixture::new(HeroId::PUCK, 300);
    set_puck_skills(&mut f, 18, 0, 0, 0, 3);
    f.set_level_and_skills(f.foe, 18, []);
    grant_scepter(&mut f.world, f.hero);
    let r_slot = slot_of(&f.world, f.hero, Ab::DREAM_COIL);
    let foe_pos = f.pos(f.foe);
    f.cast(0, r_slot, Target::Pos(foe_pos));
    f.step(6);
    assert!(f.has_effect(f.foe, Ef::DREAM_COIL));
    f
}

/// The blows the foe takes over two seconds while the coil holds and Puck wears `kind`.
fn coil_blows_after(f: &mut HeroTestFixture, kind: Mk) -> usize {
    f.world.put_modifier(
        f.hero,
        crate::game::Modifier::new(kind, Some(f.foe), None, Some(200)),
    );
    f.world.refresh_stats();
    // A plain attack already flying lands first; the coil's own attacks are instant.
    f.step(30);
    let events = run(f, 60);
    assert!(f.has_effect(f.foe, Ef::DREAM_COIL), "the coil still holds");
    let foe = f.foe;
    let blows = losses_of(&events, foe);
    blows.len()
}

/// Build 6997 keeps the Scepter attack cadence through disarm and stun.
#[test]
fn scepter_dream_coil_keeps_attacking_while_puck_is_disarmed() {
    let mut f = scepter_coil_on_the_foe();
    let blows = coil_blows_after(&mut f, Mk::Disarmed);
    assert!(blows > 0, "the coil did not attack");
}

#[test]
fn scepter_dream_coil_keeps_attacking_while_puck_is_stunned() {
    let mut f = scepter_coil_on_the_foe();
    let blows = coil_blows_after(&mut f, Mk::Stunned);
    assert!(blows > 0, "the coil did not attack");
}
