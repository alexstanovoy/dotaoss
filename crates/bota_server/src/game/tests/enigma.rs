//! Enigma (`npc_dota_hero_enigma`) Dota 7.42 end-to-end tests.

use bota_core::{CellGrid, ModifierKind, rules};
use bota_proto::{
    AbilityId, Angle, Cheat, Fixed, HeroId, Inflictor, ItemId, Order, SlotId, TalentSlot, Target,
    Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, push_attack_hit, spawn_creep, stats_of,
};
use crate::game::{Clearance, Entity, Modifier, World, wire_id};
use bota_core::heroes::enigma::data::ENIGMA_EVENT_HORIZON_V;

fn enigma_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::ENIGMA, enemy_offset)
}

fn set_enigma_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::MALEFICE => q,
                    AbilityId::DEMONIC_CONVERSION => w,
                    AbilityId::MIDNIGHT_PULSE => e,
                    AbilityId::BLACK_HOLE => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn grant_talent(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

fn enigma_slot_index(world: &World, hero: Entity, id: AbilityId) -> u8 {
    world
        .abilities
        .get(hero)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("enigma slot") as u8
}

fn is_stunned(world: &World, unit: Entity) -> bool {
    world.modifiers.get(unit).is_some_and(|m| {
        m.active().any(|h| {
            matches!(h.kind, ModifierKind::Stunned)
                || matches!(
                    h.kind,
                    ModifierKind::StatMod { flags, .. } if flags.has(bota_core::ModFlags::STUNNED)
                )
        })
    })
}

#[test]
fn enigma_malefice_procs_dispel_bkb_linkens_lotus_shard_and_l25() {
    let mut f = enigma_arena(450);
    set_enigma_skills(&mut f, 25, 4, 2, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1200)),
    );
    f.world.refresh_stats();

    let q_slot = enigma_slot_index(&f.world, f.hero, AbilityId::MALEFICE);
    // Verify scaling cast range (450/500/550/600).
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::MALEFICE, 1, false),
        450
    );
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::MALEFICE, 4, false),
        600
    );

    // Normal Malefice: 3 procs (t=0, t=2s, t=4s) of 100 raw Magical damage + 0.9s stun.
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    let first = f.step_hits(15, f.foe); // Immediate proc 1.
    assert!(
        is_stunned(&f.world, f.foe),
        "Malefice proc 1 must stun immediately"
    );
    // L4 `damage` 100 Magical; a level-one Pudge resists 27% (25% base, 0.125% for each of his 16
    // intelligence).
    assert_eq!(first, [73], "Malefice proc 1 must deal damage");

    // Advance past proc 2 and proc 3 (~130 ticks = 4.3s).
    assert_eq!(
        f.step_hits(130, f.foe),
        [73, 73],
        "3 Malefice procs of 100 raw Magical"
    );

    // Shard + L25R (+4 instances) + BKB: spawns Eidolons on proc and deals Magical damage through BKB without stunning.
    grant_shard(&mut f.world, f.hero);
    grant_talent(&mut f.world, f.hero, 7); // L25R: +4 Malefice instances (7 total)
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(q_slot)].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = stats_of(&f.world, f.hero).max_mana;
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(300)),
    );
    f.world.refresh_stats();

    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    // Rank-four Malefice deals 100 Magical through 27% resistance and Avatar’s 60%.
    assert_eq!(
        f.step_hits_of(
            15,
            f.foe,
            bota_proto::Inflictor::Ability(AbilityId::MALEFICE)
        ),
        [30]
    );
    assert!(!f.world.held(f.foe), "Malefice stun must NOT pierce BKB");
    assert!(
        !f.world.enigma.eidolons.is_empty(),
        "Shard Malefice must spawn an Eidolon on proc"
    );

    // Linken's Sphere blocks Malefice; Lotus Orb reflects it ONCE onto Enigma.
    // Remove Shard Eidolons from the previous check so their auto-attacks do not touch foe HP.
    let eids: Vec<Entity> = f.world.enigma.eidolons.iter().map(|e| e.entity).collect();
    for eid in eids {
        f.world.despawn(eid);
    }
    f.world.enigma.eidolons.clear();
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Dispelled, |_| true);
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(q_slot)].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = stats_of(&f.world, f.hero).max_mana;
    f.world.refresh_stats();
    let hp_linkens = f.hp(f.foe);
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    f.step(15);
    assert!(
        f.hp(f.foe) >= hp_linkens
            && !is_stunned(&f.world, f.foe)
            && !f.has_effect(f.foe, bota_proto::EffectId::ENIGMA_MALEFICE),
        "Linken's Sphere must block Malefice"
    );

    // Single Lotus reflection check.
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::EchoShell, Some(f.foe), None, Some(180)),
    );
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(q_slot)].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = stats_of(&f.world, f.hero).max_mana;
    f.world.refresh_stats();
    // Level-25 Enigma: intelligence 20 + 3.5 * 24 = 104 -> 25% + 13% = 38% resistance: 100 * 0.62.
    assert_eq!(
        f.cast_hits((0, q_slot, Target::Unit(wire_id(f.foe))), 15, f.hero),
        [62],
        "Lotus Orb must reflect Malefice onto Enigma"
    );
    assert_eq!(
        f.world
            .modifiers
            .get(f.hero)
            .unwrap()
            .active()
            .filter(|held| held.kind.effect_id() == bota_proto::EffectId::ENIGMA_MALEFICE)
            .count(),
        1,
        "Lotus Orb must reflect Malefice exactly ONCE"
    );
}

#[test]
fn enigma_demonic_conversion_summons_split_cap_talents_and_reset() {
    let mut f = enigma_arena(350);
    set_enigma_skills(&mut f, 25, 0, 4, 0, 0);
    grant_talent(&mut f.world, f.hero, 1); // L10R: +10 Eidolon AS
    grant_talent(&mut f.world, f.hero, 4); // L20L: +30 Eidolon damage
    let w_slot = enigma_slot_index(&f.world, f.hero, AbilityId::DEMONIC_CONVERSION);

    let cast_pos = f.world.pos(f.hero).unwrap();
    f.cast(0, w_slot, Target::Pos(cast_pos));
    f.step(15);

    assert_eq!(
        f.world.enigma.eidolons.len(),
        3,
        "Demonic Summoning must spawn 3 Eidolons"
    );
    let first = f.world.enigma.eidolons[0].entity;
    let st = stats_of(&f.world, first);
    assert_eq!(
        st.damage,
        48 + 25,
        "level-four Eidolon min damage (51 - 3 spread) with its talent"
    );
    assert_eq!(st.damage_spread, 6, "Eidolon damage spread is ±3 (6 span)");

    // 6 landed attacks trigger split -> 4 Eidolons total!
    for _ in 0..6 {
        push_attack_hit(&mut f.world, first, f.foe, 15);
        f.step(2);
    }
    assert_eq!(
        f.world.enigma.eidolons.len(),
        4,
        "Eidolon must split into 2 after 6 landed attacks"
    );

    // L25L (+4 spawn count -> 7 Eidolons per cast) + bounded cap + ResetHero teardown.
    grant_talent(&mut f.world, f.hero, 6); // L25L: +4 Eidolons
    for _ in 0..4 {
        f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(w_slot)].cooldown = 0;
        f.world.mana.get_mut(f.hero).unwrap().mana = stats_of(&f.world, f.hero).max_mana;
        f.cast(0, w_slot, Target::Pos(cast_pos));
        f.step(15);
    }
    assert!(
        f.world.enigma.eidolons.len() <= 18,
        "Active Eidolons per owner must stay hard-capped at 18, got {}",
        f.world.enigma.eidolons.len()
    );

    f.world.cheats = true;
    f.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    f.step(2);
    assert!(
        f.world.enigma.eidolons.is_empty(),
        "ResetHero must cleanly tear down all tracked Eidolons"
    );
}

#[test]
fn enigma_midnight_pulse_current_hp_dot_bkb_and_l20_radius() {
    let mut f = enigma_arena(300);
    set_enigma_skills(&mut f, 20, 0, 0, 4, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(300)),
    );
    f.world.refresh_stats();

    let e_slot = enigma_slot_index(&f.world, f.hero, AbilityId::MIDNIGHT_PULSE);
    let foe_pos = f.world.pos(f.foe).unwrap();

    f.cast(0, e_slot, Target::Pos(foe_pos));
    let damage = f.step_hits_of(65, f.foe, Inflictor::Ability(AbilityId::MIDNIGHT_PULSE));
    // The first half-second of 20 + 10% of 700 current HP deals 45 Magical
    // through Pudge’s 27% resistance and Avatar’s 60%.
    assert_eq!(damage.first(), Some(&14));

    // L20R (+200 radius -> 800 total) hits enemy at 720u away (placed 420u behind Enigma, inside 700 cast range).
    grant_talent(&mut f.world, f.hero, 5); // L20R: +200 Midnight Pulse radius
    f.world.owned_effects.records.ground_zones.retain(|_| false);
    let hero_pos = f.world.pos(f.hero).unwrap();
    let far_pos = Vec2 {
        x: hero_pos.x - rules::units(420),
        y: hero_pos.y,
    };
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(e_slot)].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = stats_of(&f.world, f.hero).max_mana;
    let hp_far = f.hp(f.foe);
    f.cast(0, e_slot, Target::Pos(far_pos));
    f.step(35);
    assert!(
        f.hp(f.foe) < hp_far,
        "L20R +200 radius Midnight Pulse (800r) must hit enemy at 720u"
    );
}

#[test]
fn enigma_event_horizon_innate_moving_away_slow_break_and_l15_radius() {
    let mut f = enigma_arena(350);
    set_enigma_skills(&mut f, 15, 0, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let ms_base = stats_of(&f.world, f.foe).move_speed.to_int();
    assert_eq!(ms_base, 280);

    // Face enemy AWAY from Enigma (+X, since foe is at +350 X).
    f.world.transform.get_mut(f.foe).unwrap().facing = Angle { brads: 0 };
    f.step(3);
    let ms_away = stats_of(&f.world, f.foe).move_speed.to_int();
    // KV speed_bonus 5 + 1 per level at level 15 = 20% of 280.
    assert_eq!(
        ms_away, 224,
        "Event Horizon must slow enemy facing away from Enigma ({ms_base} -> {ms_away})"
    );

    // Face enemy TOWARD Enigma (-X = 32768 brads) and wait for 0.5s aura linger to expire.
    f.world.transform.get_mut(f.foe).unwrap().facing = Angle { brads: 32_768 };
    f.step(20);
    let ms_toward = stats_of(&f.world, f.foe).move_speed.to_int();
    assert_eq!(
        ms_toward, ms_base,
        "Event Horizon must NOT slow enemy facing toward Enigma"
    );

    // The +100 radius talent brings a target at 660 units into range.
    let outside_base_radius = f.pos(f.hero) + Vec2::from_ints(660, 0);
    let transform = f.world.transform.get_mut(f.foe).unwrap();
    transform.pos = outside_base_radius;
    transform.facing = Angle { brads: 0 };
    f.world.tick_enigma();
    assert_eq!(stats_of(&f.world, f.foe).move_speed.to_int(), ms_base);
    grant_talent(&mut f.world, f.hero, 2);
    assert_eq!(
        f.world.lv_int(f.hero, &ENIGMA_EVENT_HORIZON_V.radius, 0),
        700,
    );
    f.world.tick_enigma();
    assert_eq!(stats_of(&f.world, f.foe).move_speed.to_int(), 224);

    // Break disables Event Horizon even when facing away.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(60)),
    );
    f.world.transform.get_mut(f.foe).unwrap().facing = Angle { brads: 0 };
    f.world.refresh_stats();
    f.step(20);
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed.to_int(),
        ms_base,
        "Broken Enigma must not apply Event Horizon slow"
    );
}

#[test]
fn enigma_black_hole_channel_bkb_piercing_pull_pure_dot_scepter_l10_and_cancel() {
    let mut f = enigma_arena(220);
    set_enigma_skills(&mut f, 25, 0, 0, 0, 3);
    grant_talent(&mut f.world, f.hero, 0); // L10L: +40 Black Hole DPS
    grant_scepter(&mut f.world, f.hero);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    // Give foe BKB — Black Hole must pierce Debuff Immunity!
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(300)),
    );
    f.world.refresh_stats();

    let r_slot = enigma_slot_index(&f.world, f.hero, AbilityId::BLACK_HOLE);
    let hero_pos = f.world.pos(f.hero).unwrap();
    let bh_center = Vec2 {
        x: hero_pos.x + rules::units(120),
        y: hero_pos.y,
    };
    let hp_before = f.hp(f.foe);
    let dist_before = f.world.pos(f.foe).unwrap().distance_squared(bh_center);

    f.cast(0, r_slot, Target::Pos(bh_center));
    f.step(40); // Past 0.3s cast point + ~1.0s of channel.

    assert!(
        is_stunned(&f.world, f.foe),
        "Black Hole must pierce BKB and stun enemy inside inner radius"
    );
    assert!(
        f.hp(f.foe) < hp_before,
        "Black Hole must deal Pure (+ Scepter max-HP%) damage through BKB"
    );
    let dist_during = f.world.pos(f.foe).unwrap().distance_squared(bh_center);
    assert!(
        dist_during < dist_before,
        "Black Hole must pull enemy inward toward center"
    );

    // Cancelling channel immediately releases Black Hole stun.
    f.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    f.step(2);
    assert!(
        !is_stunned(&f.world, f.foe),
        "Stopping Black Hole channel must immediately release stun"
    );
    assert!(
        f.world.enigma.black_holes.is_empty(),
        "Stopping Black Hole must clear channel state"
    );
}

#[test]
fn enigma_demonic_summoning_spends_flat_health_and_adds_current_health_to_eidolons() {
    for (index, cost) in [75, 100, 125, 150].into_iter().enumerate() {
        let mut f = enigma_arena(900);
        f.world.health.get_mut(f.hero).unwrap().hp = Fixed::from_int(550);
        assert!(
            f.world
                .cast_demonic_conversion(f.hero, index, Target::Pos(f.mid))
        );
        assert_eq!(f.hp(f.hero), Fixed::from_int(550 - cost));

        let expected = Fixed::from_int(180 + index as i32 * 20 + (550 - cost) * 3 / 100);
        assert_eq!(f.world.enigma.eidolons.len(), 3);
        for summon in &f.world.enigma.eidolons {
            assert_eq!(f.max_hp(summon.entity), expected);
            assert_eq!(f.hp(summon.entity), expected);
        }
    }
}

#[test]
fn enigma_malefice_shard_spawns_eidolons_only_on_enemy_heroes() {
    let mut f = enigma_arena(200);
    set_enigma_skills(&mut f, 7, 1, 1, 0, 0);
    grant_shard(&mut f.world, f.hero);
    let creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(150, 50));
    let q = enigma_slot_index(&f.world, f.hero, AbilityId::MALEFICE);
    f.cast(0, q, Target::Unit(wire_id(creep)));
    f.step(15);
    assert!(is_stunned(&f.world, creep));
    assert!(f.world.enigma.eidolons.is_empty());

    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(q)].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = stats_of(&f.world, f.hero).max_mana;
    f.cast(0, q, Target::Unit(wire_id(f.foe)));
    f.step(15);
    assert_eq!(f.world.enigma.eidolons.len(), 1);
}

#[test]
fn enigma_black_hole_lands_inner_and_scepter_outer_victims_on_release() {
    for (offset, has_scepter, gains_immunity) in
        [(220, false, false), (800, true, false), (800, true, true)]
    {
        let mut f = enigma_arena(offset);
        set_enigma_skills(&mut f, 11, 0, 0, 0, 2);
        if has_scepter {
            grant_scepter(&mut f.world, f.hero);
        }
        let before = f.pos(f.foe);
        let target = Target::Pos(f.mid);
        assert!(f.world.black_hole_begins(f.hero, target).is_some());
        let pulled = f.pos(f.foe);
        assert!(pulled.x < before.x);

        let mut cells = CellGrid::open();
        let (x, y) = CellGrid::cell_of(pulled).unwrap();
        cells.close_cell(x, y);
        f.world.clearance = Clearance::from_cells(cells);
        let landing = f.world.resolve_landing_for(f.foe, pulled);
        assert!(landing.cleared && landing.at != pulled);

        if gains_immunity {
            f.world.put_modifier(
                f.foe,
                Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(300)),
            );
            f.world.refresh_stats();
            assert!(f.world.black_hole_during(f.hero, target));
        } else {
            f.world.black_hole_ends(f.hero, target);
        }
        assert_eq!(f.pos(f.foe), landing.at);
        assert!(!is_stunned(&f.world, f.foe));
    }
}

#[test]
fn enigma_black_hole_level_two_deals_all_135_damage_per_second() {
    let mut f = enigma_arena(100);
    set_enigma_skills(&mut f, 11, 0, 0, 0, 2);
    let target = Target::Pos(f.mid);
    assert!(f.world.black_hole_begins(f.hero, target).is_some());
    for _ in 0..rules::TICKS_PER_SECOND {
        assert!(f.world.black_hole_during(f.hero, target));
    }
    assert_eq!(f.world.hits.iter().map(|hit| hit.amount).sum::<i32>(), 135);
}

#[test]
fn enigma_midnight_pulse_overlap_deals_damage_once_per_interval() {
    let mut f = enigma_arena(300);
    let target = Target::Pos(f.mid);
    assert!(f.world.cast_midnight_pulse(f.hero, 0, target));
    f.step(7);
    assert!(f.world.cast_midnight_pulse(f.hero, 0, target));
    f.step(12);
    assert!(f.has_effect(f.foe, bota_proto::EffectId::ENIGMA_MIDNIGHT_PULSE));
    let hp = f.hp(f.foe);
    // The second zone reaches its first pulse, while the first is still in its interval.
    f.step(5);
    assert!(f.hp(f.foe) >= hp);
    f.step(7);
    assert!(f.hp(f.foe) < hp);
}

#[test]
fn enigma_event_horizon_uses_an_85_degree_cone() {
    let mut f = enigma_arena(350);
    for (angle, slowed) in [(86, false), (84, true)] {
        f.world.transform.get_mut(f.foe).unwrap().facing = Angle {
            brads: (angle * 65_536 / 360) as u16,
        };
        f.world.tick_enigma();
        assert_eq!(
            f.has_effect(f.foe, bota_proto::EffectId::ENIGMA_EVENT_HORIZON),
            slowed,
        );
    }
}

#[test]
fn black_hole_damages_roshan_without_pulling_him() {
    let mut f = enigma_arena(1800);
    set_enigma_skills(&mut f, 18, 0, 0, 0, 3);
    let start = f.mid + Vec2::from_ints(300, 0);
    let roshan = f.world.spawn_unit(&bota_core::ROSHAN, Team::Neutral, start);
    f.world.set_order(roshan, crate::game::UnitOrder::Stand);
    f.world.refresh_stats();
    let hp = f.hp(roshan);
    let slot = enigma_slot_index(&f.world, f.hero, AbilityId::BLACK_HOLE);
    f.cast(0, slot, Target::Pos(f.mid));
    f.step(40);
    assert!(f.hp(roshan) < hp);
    assert_eq!(f.world.pos(roshan), Some(start));
}

#[test]
fn eidolons_only_count_landed_attacks_on_eligible_enemies() {
    let mut f = enigma_arena(350);
    set_enigma_skills(&mut f, 7, 0, 1, 0, 0);
    let slot = enigma_slot_index(&f.world, f.hero, AbilityId::DEMONIC_CONVERSION);
    f.cast(0, slot, Target::Pos(f.mid));
    f.step(15);
    let eidolon = f.world.enigma.eidolons[0].entity;
    let invalid = [
        (&bota_core::OBSERVER_WARD, Team::Dire),
        (bota_core::tower_def(1), Team::Dire),
        (&bota_core::COURIER, Team::Dire),
        (&bota_core::ROSHAN, Team::Neutral),
    ];
    for (index, (def, team)) in invalid.into_iter().enumerate() {
        let at = f.mid + Vec2::from_ints(500, index as i32 * 100);
        let target = f.world.spawn_unit(def, team, at);
        f.world.set_order(target, crate::game::UnitOrder::Stand);
        f.world.refresh_stats();
        push_attack_hit(&mut f.world, eidolon, target, 15);
        assert_eq!(
            f.world.enigma.eidolons[0].attacks_done, 0,
            "target kind {:?}",
            def.kind
        );
    }
    push_attack_hit(&mut f.world, eidolon, f.foe, 15);
    assert_eq!(f.world.enigma.eidolons[0].attacks_done, 1);
}

#[test]
fn malefice_stun_landing_under_avatar_takes_hold_when_avatar_ends() {
    let mut f = enigma_arena(450);
    set_enigma_skills(&mut f, 1, 1, 0, 0, 0);
    for unit in [f.hero, f.foe] {
        f.world.put_modifier(
            unit,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(1200)),
        );
    }
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, None),
    );
    f.world.refresh_stats();
    let q_slot = enigma_slot_index(&f.world, f.hero, AbilityId::MALEFICE);
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    let mut pulse = Vec::new();
    for _ in 0..30 {
        pulse = f.step_hits(1, f.foe);
        if !pulse.is_empty() {
            break;
        }
    }
    // Rank-one Malefice deals 55 Magical through 27% MR and Avatar’s 60%.
    assert_eq!(pulse, [17], "the first Malefice pulse deals damage");
    let hp_after_pulse = f.hp(f.foe);
    assert!(!f.world.held(f.foe), "Avatar keeps the pulse stun dormant");

    // Build 6997: Avatar removed two ticks after the pulse; the stun takes
    // hold on the next tick and still ends on its own 0.3 s timer.
    f.step(2);
    f.world
        .take_modifier(f.foe, ModifierKind::SpellImmunity, Some(f.foe));
    f.step(1);
    assert!(f.world.held(f.foe), "the dormant stun resumes after Avatar");
    f.step(7);
    assert!(!f.world.held(f.foe), "the stun keeps its native expiry");
    assert!(
        f.hp(f.foe) >= hp_after_pulse,
        "no repeat of the damage packet"
    );
}
