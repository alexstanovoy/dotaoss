//! End-to-end tests for Void Spirit (`npc_dota_hero_void_spirit`).

use bota_core::ModifierKind as Mk;
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind, EffectId as Ef, Fixed, HeroId, Order, TalentSlot, Target,
    Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard, spawn_creep};
use crate::game::{Entity, Hit, World};

/// The whole-number hits `source` landed on `target` with `ability`, in order.
fn hits_by(events: &[crate::game::Event], source: Entity, target: Entity, ability: Ab) -> Vec<i32> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                source: from,
                target: on,
                inflictor: Some(bota_proto::Inflictor::Ability(with)),
                amount,
                ..
            } if from == Some(crate::game::wire_id(source))
                && on == crate::game::wire_id(target)
                && with == ability =>
            {
                Some(amount)
            }
            _ => None,
        })
        .collect()
}

/// The events of the next `ticks` ticks.
fn steps(f: &mut HeroTestFixture, ticks: u32) -> Vec<crate::game::Event> {
    (0..ticks).flat_map(|_| f.world.step()).collect()
}

fn set_void_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::AETHER_REMNANT => q,
                    Ab::DISSIMILATE => w,
                    Ab::RESONANT_PULSE => e,
                    Ab::ASTRAL_STEP => r,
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
fn void_spirit_spawn_stats_and_intrinsic_edge_innate() {
    let mut f = HeroTestFixture::new(HeroId::VOID_SPIRIT, 500);
    let s1 = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(s1.attributes.strength, Fixed::from_int(22));
    assert_eq!(s1.attributes.agility, Fixed::from_int(22));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(24));
    assert_eq!(s1.move_speed, Fixed::from_int(290));
    assert_eq!(f.world.carried_level(f.hero, Ab::INTRINSIC_EDGE), 1);

    // Hidden innate must sit at the tail of ABILITY_IDS (after ASTRAL_STEP).
    let slots = &f.world.abilities.get(f.hero).unwrap().slots;
    assert_eq!(slots.last().unwrap().id, Ab::INTRINSIC_EDGE);

    f.world.apply_ability_mod(
        f.hero,
        Mk::Broken,
        Some(f.foe),
        Ab::AETHER_REMNANT,
        Some(90),
    );
    f.world.ensure_stats(f.hero);
    let broken = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(s1.armor, broken.armor);
    assert_eq!(s1.magic_resist_bp, broken.magic_resist_bp);
    assert_eq!(
        s1.attack_speed - broken.attack_speed,
        Fixed::from_ratio(66, 10)
    );
    assert_eq!(s1.hp_regen.raw - broken.hp_regen.raw, 1438);
    assert_eq!(s1.mana_regen.raw - broken.mana_regen.raw, 784);
    assert_eq!(s1.damage - broken.damage, 5);
}

fn eastward(origin: Vec2) -> Target {
    Target::Vector {
        start: origin,
        end: origin + Vec2::from_ints(100, 0),
    }
}

#[test]
fn aether_remnant_requires_cast_range_at_release() {
    use super::hero_harness::HeroTestFixture;
    use bota_proto::{AbilityId, AbilitySlot, HeroId, Target, Vec2};

    let mut f = HeroTestFixture::new(HeroId::VOID_SPIRIT, 1600);
    let book = f.world.abilities.get_mut(f.hero).unwrap();
    let slot = book
        .slots
        .iter()
        .position(|held| held.id == AbilityId::AETHER_REMNANT)
        .unwrap();
    book.slots[slot].level = 1;
    let slot = AbilitySlot(slot as u8);
    let mana = f.world.mana.get(f.hero).unwrap().mana;
    let aim = |distance| Target::Vector {
        start: f.mid + Vec2::from_ints(distance, 0),
        end: f.mid + Vec2::from_ints(distance + 1350, 0),
    };
    assert!(!f.world.begin_ability(f.hero, slot, aim(4000)));
    assert_eq!(f.world.mana.get(f.hero).unwrap().mana, mana);
    assert_eq!(f.world.ability_state(f.hero, slot).unwrap().cooldown, 0);
    assert!(f.world.begin_ability(f.hero, slot, aim(300)));
}

#[test]
fn aether_remnant_pulls_damages_and_shard_pierces_creeps() {
    let mut f = HeroTestFixture::new(HeroId::VOID_SPIRIT, 400);
    set_void_skills(&mut f, 15, 4, 0, 0, 0);
    learn_slot(&mut f.world, f.hero, 2); // L15L +65 impact damage
    let foe_start = f.mid + Vec2::from_ints(400, -200);
    f.world.transform.get_mut(f.foe).unwrap().pos = foe_start;
    let rem_pos = f.mid + Vec2::from_ints(0, -200);
    f.cast(0, 0, eastward(rem_pos));
    let events = steps(&mut f, 40);

    // impact_damage 240 at rank 4, +65 with the talent: 305 through Pudge's 27 % magic
    // resistance, 222.65, reported 223.
    assert_eq!(
        hits_by(&events, f.hero, f.foe, Ab::AETHER_REMNANT),
        [223],
        "Aether Remnant must deal impact damage"
    );
    assert!(
        f.has_effect(f.foe, Ef::AETHER_REMNANT_PULL),
        "Aether Remnant must apply pull disable"
    );
    assert!(
        f.world.void_spirit.remnants.is_empty(),
        "Remnant is consumed on hero trigger"
    );
    assert!(
        f.pos(f.foe).distance_squared(rem_pos) < foe_start.distance_squared(rem_pos),
        "Aether Remnant must pull enemy toward the remnant"
    );

    // Shard: remnant passes through creeps dealing periodic damage without consuming itself.
    let mut f2 = HeroTestFixture::new(HeroId::VOID_SPIRIT, 1200);
    set_void_skills(&mut f2, 10, 4, 0, 0, 0);
    grant_shard(&mut f2.world, f2.hero);
    let creep = spawn_creep(&mut f2.world, Team::Dire, f2.mid + Vec2::from_ints(350, 0));
    f2.cast(0, 0, eastward(f2.mid + Vec2::from_ints(200, 0)));
    let events = steps(&mut f2, 55);
    // creep_damage_pct 50% of impact_damage 240 per second = 120 DPS -> 60 per 0.5s tick, twice in 55 ticks.
    assert_eq!(
        hits_by(&events, f2.hero, creep, Ab::AETHER_REMNANT),
        [240 * 50 / 100 / 2; 2],
        "the shard remnant deals 50% of its impact per second (60 per 0.5s tick) to a creep in its gaze"
    );
    assert_eq!(
        f2.world.void_spirit.remnants.len(),
        1,
        "Shard Aether Remnant must NOT be consumed by creeps"
    );
}

#[test]
fn dissimilate_banishes_steers_portals_outer_ring_and_l25l_root() {
    let mut f = HeroTestFixture::new(HeroId::VOID_SPIRIT, 520);
    set_void_skills(&mut f, 25, 0, 4, 0, 0);
    learn_slot(&mut f.world, f.hero, 5); // L20R outer ring (13 portals)
    learn_slot(&mut f.world, f.hero, 6); // L25L 2.0s root
    f.world.transform.get_mut(f.hero).unwrap().facing = Angle { brads: 0 };
    // The foe stands inside the damage_radius 275 but off the emerging portal, so Void Spirit lands on it exactly.
    f.world.transform.get_mut(f.foe).unwrap().pos = f.mid + Vec2::from_ints(520, 150);

    f.cast(0, 1, Target::None);
    f.step(12); // past 0.3s cast point
    assert!(f.has_effect(f.hero, Ef::DISSIMILATE_PHASE));
    assert!(f.world.is_out_of_world(f.hero));
    let portals = &f.world.void_spirit.dissimilates[0].portals;
    // Dota lays the portals on hexagonal rings of 520 and 1040 around the first one.
    assert_eq!(portals.len(), 13);
    for (index, &pos) in portals.iter().enumerate() {
        let (ring, step) = (
            if index <= 6 { 520.0 } else { 1040.0 },
            (index.max(1) - 1) % 6,
        );
        let angle = (60.0 * step as f64).to_radians();
        let (exact_x, exact_y) = if index == 0 {
            (0.0, 0.0)
        } else {
            (ring * angle.cos(), ring * angle.sin())
        };
        let offset = pos - portals[0];
        // The fixed-point sine table rounds to about 4e-5 of the ring.
        let rounding = ring * 1e-4;
        assert!(
            (f64::from(offset.x.to_f32()) - exact_x).abs() < rounding
                && (f64::from(offset.y.to_f32()) - exact_y).abs() < rounding,
            "portal {index} at {pos:?}"
        );
    }

    // Steer exit portal to the east ring portal nearest foe (520, 0).
    let east_portal = portals[1];
    f.order(
        0,
        Order::Move {
            target: Target::Pos(east_portal),
        },
    );
    let events = steps(&mut f, 40);

    assert!(!f.has_effect(f.hero, Ef::DISSIMILATE_PHASE));
    assert!(!f.world.is_out_of_world(f.hero));
    assert_eq!(
        f.pos(f.hero),
        east_portal,
        "Void Spirit must emerge at the steered east portal"
    );
    // AbilityDamage 345 at rank 4 through 27 %: 251.85, reported 252 (the real server: 252).
    assert_eq!(
        hits_by(&events, f.hero, f.foe, Ab::DISSIMILATE),
        [252],
        "Dissimilate emerge must deal AoE Magical damage"
    );
    assert!(
        f.has_effect(f.foe, Ef::DISSIMILATE_ROOT) && f.world.rooted(f.foe),
        "L25L Dissimilate must root enemies hit on emerge"
    );
}

#[test]
fn resonant_pulse_barrier_scaling_scepter_charges_and_silence() {
    let mut f = HeroTestFixture::new(HeroId::VOID_SPIRIT, 250);
    set_void_skills(&mut f, 15, 0, 0, 4, 0);
    learn_slot(&mut f.world, f.hero, 0); // L10L +40 damage
    learn_slot(&mut f.world, f.hero, 3); // L15R +20% barrier
    grant_scepter(&mut f.world, f.hero);

    assert_eq!(
        f.world
            .remaining_charges(f.hero, Ab::RESONANT_PULSE)
            .unwrap_or(0),
        2
    );
    f.cast(0, 2, Target::None);
    let events = steps(&mut f, 15);

    assert_eq!(
        f.world
            .remaining_charges(f.hero, Ab::RESONANT_PULSE)
            .unwrap_or(0),
        1
    );
    // damage 210 at rank 4, +40 with the talent: 250 through 27 %, 182.5, reported 183 (the real
    // server: 183).
    assert_eq!(
        hits_by(&events, f.hero, f.foe, Ab::RESONANT_PULSE),
        [183],
        "Resonant Pulse must deal AoE Magical damage"
    );
    assert!(
        f.has_effect(f.hero, Ef::RESONANT_PULSE_BARRIER),
        "Resonant Pulse must grant Physical barrier"
    );
    assert!(
        f.has_effect(f.foe, Ef::RESONANT_PULSE_SILENCE) && f.world.silenced(f.foe),
        "Scepter Resonant Pulse must silence enemies hit"
    );

    // Physical damage is absorbed by Resonant Pulse barrier.
    let vs_hp = f.hp(f.hero);
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        150,
        DamageKind::Physical,
        10_000,
    ));
    f.step(1);
    assert_eq!(
        f.hp(f.hero),
        vs_hp,
        "Resonant Pulse barrier must absorb Physical damage"
    );
}

#[test]
fn astral_step_charges_dash_slow_delayed_pop_and_teardown() {
    let mut f = HeroTestFixture::new(HeroId::VOID_SPIRIT, 400);
    set_void_skills(&mut f, 25, 0, 0, 0, 3);
    learn_slot(&mut f.world, f.hero, 4); // L20L -3s restore
    learn_slot(&mut f.world, f.hero, 7); // L25R 140% crit
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, Ab::ASTRAL_STEP, 3, false),
        1000
    );
    assert_eq!(
        f.world
            .remaining_charges(f.hero, Ab::ASTRAL_STEP)
            .unwrap_or(0),
        2
    );

    let dest = f.mid + Vec2::from_ints(800, 0);
    let hp_before = f.hp(f.foe);
    let ms_before = f.world.stats.get(f.foe).unwrap().move_speed;

    f.cast(0, 3, Target::Pos(dest));
    f.step(10); // past 0.2s cast point
    assert_eq!(
        f.world
            .remaining_charges(f.hero, Ab::ASTRAL_STEP)
            .unwrap_or(0),
        1
    );
    assert_eq!(f.pos(f.hero), dest, "Astral Step must dash to destination");
    let hp_after_slash = f.hp(f.foe);
    assert!(
        hp_after_slash < hp_before,
        "Astral Step must instantly attack enemies along path"
    );
    assert!(f.has_effect(f.foe, Ef::ASTRAL_STEP_DEBUFF));
    assert_eq!(ms_before, Fixed::from_int(280), "Pudge walks at 280");
    assert_eq!(
        f.world.stats.get(f.foe).unwrap().move_speed,
        Fixed::from_int(100),
        "the 80% slow of rank 3 would leave 56, and no slow takes a unit under 100"
    );

    // Wait for pop_damage_delay (1.25s = 38 ticks) to detonate for Magical damage: pop_damage 330
    // at rank 3 through 27 %, 240.9, reported 241 (the real server: 241).
    let events = steps(&mut f, 40);
    assert_eq!(
        hits_by(&events, f.hero, f.foe, Ab::ASTRAL_STEP),
        [241],
        "Astral Step Void Mark must detonate for delayed Magical damage"
    );

    // Teardown cleans all Void Spirit state.
    f.world
        .teardown_unit_combat_state(f.hero, crate::game::TeardownReason::Reset);
    assert!(
        f.world
            .remaining_charges(f.hero, Ab::ASTRAL_STEP)
            .unwrap_or(0)
            == 2
    );
    assert!(f.world.void_spirit.astral_marks.is_empty());
}

#[test]
fn remnant_watch_paths_reveal_units_and_exclude_wards_from_true_sight() {
    let mut f = HeroTestFixture::new(HeroId::VOID_SPIRIT, 1850);
    set_void_skills(&mut f, 10, 1, 0, 0, 0);
    grant_shard(&mut f.world, f.hero);
    f.world.all_vision = false;
    let origin = f.mid + Vec2::from_ints(700, 0);
    let hidden_at = origin + Vec2::from_ints(200, 125);
    f.world.transform.get_mut(f.foe).unwrap().pos = hidden_at;
    f.world.put_modifier(
        f.foe,
        crate::game::Modifier::new(
            Mk::ItemInvis {
                effect: Ef::SHADOW_BLADE_INVIS,
                fade_left: 0,
                move_pct: 0,
                backstab_damage: 0,
                break_ticks: 0,
                magic_barrier_left: 0,
                phased: false,
            },
            Some(f.foe),
            None,
            Some(200),
        ),
    );
    let ward = f.world.spawn_ward(
        &bota_core::OBSERVER_WARD,
        (Team::Dire, hidden_at),
        300,
        (None, None),
    );
    assert!(f.world.cast_aether_remnant(f.hero, 0, eastward(origin)));
    f.world.transform.get_mut(f.hero).unwrap().pos = f.mid + Vec2::from_ints(-3000, 0);
    f.step(24);
    assert!(f.world.sees_now(Team::Radiant, f.foe));
    assert!(!f.world.sees_now(Team::Radiant, ward));
    let first = f.world.aether_remnant_sights().collect::<Vec<_>>();
    assert_eq!(first.len(), 2);
    assert_eq!(first[0].4, 475);
    assert_eq!(first[0].3, 200);
    assert!(
        f.world
            .can_see_point(Team::Radiant, origin + Vec2::from_ints(625, 0))
    );
    f.step(1);
    let next = f.world.aether_remnant_sights().collect::<Vec<_>>();
    assert_eq!(next[0].2, first[0].2);
    assert_ne!(next[1].2, first[1].2);
}

#[test]
fn reset_removes_live_aether_pull_and_its_stun() {
    let mut f = HeroTestFixture::new(HeroId::VOID_SPIRIT, 400);
    set_void_skills(&mut f, 10, 4, 0, 0, 0);
    f.cast(0, 0, eastward(f.mid + Vec2::from_ints(200, 0)));
    f.step(28);
    assert!(f.has_effect(f.foe, Ef::AETHER_REMNANT_PULL));
    f.world
        .teardown_unit_combat_state(f.hero, crate::game::TeardownReason::Reset);
    assert!(f.world.void_spirit.pulls.is_empty());
    assert!(!f.has_effect(f.foe, Ef::AETHER_REMNANT_PULL));
    assert!(f.world.landing_clear(f.foe, f.pos(f.foe)));
}

#[test]
fn astral_marks_pop_on_purge_and_reset_removes_a_live_mark() {
    let mut f = HeroTestFixture::new(HeroId::VOID_SPIRIT, 400);
    set_void_skills(&mut f, 18, 0, 0, 0, 3);
    let dest = f.mid + Vec2::from_ints(800, 0);
    f.cast(0, 3, Target::Pos(dest));
    f.step(20);
    assert!(f.has_effect(f.foe, Ef::ASTRAL_STEP_DEBUFF));
    f.world.dispel(
        f.foe,
        crate::game::Dispel::Debuffs,
        crate::game::DispelPower::Basic,
    );
    assert!(!f.has_effect(f.foe, Ef::ASTRAL_STEP_DEBUFF));
    assert!(f.world.void_spirit.astral_marks.is_empty());
    let events = f.world.step();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(
                e.kind(),
                bota_proto::EventKind::Damaged {
                    inflictor: Some(bota_proto::Inflictor::Ability(Ab::ASTRAL_STEP)),
                    kind: DamageKind::Magical,
                    ..
                }
            ))
            .count(),
        1
    );
    for _ in 0..38 {
        assert!(!f.world.step().iter().any(|e| matches!(
            e.kind(),
            bota_proto::EventKind::Damaged {
                inflictor: Some(bota_proto::Inflictor::Ability(Ab::ASTRAL_STEP)),
                ..
            }
        )));
    }
    f.cast(0, 3, Target::Pos(f.mid));
    f.step(20);
    assert!(f.has_effect(f.foe, Ef::ASTRAL_STEP_DEBUFF));
    f.world
        .teardown_unit_combat_state(f.hero, crate::game::TeardownReason::Reset);
    assert!(!f.has_effect(f.foe, Ef::ASTRAL_STEP_DEBUFF));
    assert!(f.world.void_spirit.astral_marks.is_empty());
}

#[test]
fn old_resonant_pulse_keeps_its_origin_and_cannot_credit_the_new_barrier() {
    let mut f = HeroTestFixture::new(HeroId::VOID_SPIRIT, 420);
    set_void_skills(&mut f, 12, 0, 0, 1, 0);
    grant_scepter(&mut f.world, f.hero);
    assert!(f.world.cast_resonant_pulse(f.hero, 0).is_some());
    f.world.transform.get_mut(f.hero).unwrap().pos = f.mid + Vec2::from_ints(-1500, 0);
    assert!(f.world.cast_resonant_pulse(f.hero, 0).is_some());
    let events = steps(&mut f, 90);

    // Only the first pulse reaches: damage 60 at rank 1 through 27 %, 43.8, reported 44.
    assert_eq!(hits_by(&events, f.hero, f.foe, Ab::RESONANT_PULSE), [44]);
    let capacity = f
        .world
        .modifiers
        .get(f.hero)
        .unwrap()
        .active()
        .find_map(|held| match held.kind {
            Mk::Barrier {
                effect: Ef::RESONANT_PULSE_BARRIER,
                remaining,
                ..
            } => Some(remaining),
            _ => None,
        });
    assert_eq!(capacity, Some(40));
}

#[test]
fn astral_step_rolls_a_critical_attack_with_item_potency_and_no_cleave() {
    use bota_proto::{Inflictor, ItemId, SlotId};
    let mut f = HeroTestFixture::new(HeroId::VOID_SPIRIT, 450);
    set_void_skills(&mut f, 25, 0, 0, 0, 3);
    learn_slot(&mut f.world, f.hero, 7);
    let secondary = f.spawn_seated(2, Team::Dire, HeroId::AXE, (450, 350));
    let bag = f.world.inventory.get_mut(f.hero).unwrap();
    bag.put_in(
        0,
        crate::game::ItemStack::bought(ItemId::DESOLATOR, SlotId(0), 0).unwrap(),
    );
    bag.put_in(
        1,
        crate::game::ItemStack::bought(ItemId::BATTLE_FURY, SlotId(0), 0).unwrap(),
    );
    f.world.ensure_stats(f.hero);
    let stats = f.world.stats.get_mut(f.hero).unwrap();
    stats.damage = 100;
    stats.damage_spread = 0;
    let dest = f.mid + Vec2::from_ints(900, 0);
    assert!(
        f.world
            .cast_astral_step(f.hero, 2, Target::Pos(dest))
            .is_some()
    );
    let strike = f.world.hits.front().unwrap();
    assert!(strike.attack && !strike.spell);
    assert_eq!(strike.inflictor, Some(Inflictor::Ability(Ab::ASTRAL_STEP)));
    assert_eq!(strike.amount, 140);
    assert_eq!(strike.category, crate::game::Category::Critical);
    assert_eq!(strike.laid.potency.basis_points(), 12_500);
    assert!(strike.laid.items().any(|item| item == ItemId::DESOLATOR));
    let hp = f.hp(secondary);
    f.step(1);
    assert_eq!(f.hp(secondary), hp);
}

#[test]
fn resisted_aether_pull_ends_at_clear_ground_when_its_modifier_expires() {
    use crate::game::{AppliedModifier, AppliedModifiers, AppliedOrigin};
    let mut f = HeroTestFixture::new(HeroId::VOID_SPIRIT, 400);
    set_void_skills(&mut f, 10, 4, 0, 0, 0);
    let mut applied = AppliedModifiers::default();
    applied.push(AppliedModifier {
        spec: bota_proto::ModifierSpec {
            status_resist: 5000,
            ..bota_proto::ModifierSpec::NOMINAL
        },
        ticks_left: None,
        origin: AppliedOrigin::Setup,
    });
    f.world.applied.insert(f.foe, applied);
    f.world.set_order(f.foe, crate::game::UnitOrder::Hold);
    f.world.ensure_stats(f.foe);
    let point = f.mid + Vec2::from_ints(200, 0);
    assert!(f.world.cast_aether_remnant(f.hero, 3, eastward(point)));
    for _ in 0..30 {
        f.step(1);
        if !f.world.void_spirit.pulls.is_empty() {
            break;
        }
    }
    let held = f
        .world
        .modifiers
        .get(f.foe)
        .unwrap()
        .active()
        .find(|held| held.kind.effect_id() == Ef::AETHER_REMNANT_PULL)
        .unwrap();
    assert_eq!(held.ticks_left, Some(24));
    let final_point = f.world.void_spirit.pulls[0].dest;
    super::support::stand_a_wall(&mut f.world, final_point, Fixed::from_int(32));
    assert!(!f.world.landing_clear(f.foe, final_point));
    f.step(23);
    assert!(f.has_effect(f.foe, Ef::AETHER_REMNANT_PULL));
    assert!(f.world.landing_clear(f.foe, f.pos(f.foe)));
    f.step(1);
    assert!(!f.has_effect(f.foe, Ef::AETHER_REMNANT_PULL));
    assert!(f.world.void_spirit.pulls.is_empty());
    assert!(f.world.landing_clear(f.foe, f.pos(f.foe)));
}

#[test]
fn dissimilate_disjoints_storm_hammer() {
    let mut f = HeroTestFixture::new(HeroId::VOID_SPIRIT, 520);
    set_void_skills(&mut f, 1, 0, 1, 0, 0);
    let sven = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (440, 0));
    let target = Target::Unit(crate::game::wire_id(f.hero));
    assert!(f.world.cast_storm_bolt(sven, 0, target));
    assert!(
        f.world
            .entities
            .iter()
            .any(|unit| f.world.tracking.contains(unit))
    );
    assert!(
        f.world
            .begin_ability(f.hero, bota_proto::AbilitySlot(1), Target::None)
    );
    assert!(
        !f.world
            .entities
            .iter()
            .any(|unit| f.world.tracking.contains(unit))
    );
}

#[test]
fn astral_step_aimed_at_an_unseen_unit_does_not_dash() {
    let mut f = HeroTestFixture::new(HeroId::VOID_SPIRIT, 400);
    set_void_skills(&mut f, 25, 0, 0, 0, 3);
    f.world.all_vision = false;
    let invis = Mk::StatMod {
        effect: Ef::SHADOW_BLADE_INVIS,
        stackable: false,
        delta: bota_core::StatDelta::ZERO,
        flags: bota_core::ModFlags::INVISIBLE,
    };
    f.world.put_modifier(
        f.foe,
        crate::game::Modifier::new(invis, None, None, Some(60)),
    );
    f.world.refresh_stats();
    f.world.refresh_sight();
    let start = f.pos(f.hero);
    let at_foe = Target::Unit(crate::game::wire_id(f.foe));
    assert!(
        f.world.cast_astral_step(f.hero, 2, at_foe).is_none(),
        "Astral Step must not aim at a unit the caster cannot see"
    );
    assert_eq!(f.pos(f.hero), start);
    assert_eq!(
        f.world
            .remaining_charges(f.hero, Ab::ASTRAL_STEP)
            .unwrap_or(0),
        2,
        "a refused aim spends no charge"
    );

    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Expired, |held| {
            held.kind.effect_id() == Ef::SHADOW_BLADE_INVIS
        });
    f.world.refresh_stats();
    f.world.refresh_sight();
    assert!(f.world.cast_astral_step(f.hero, 2, at_foe).is_some());
    assert_ne!(f.pos(f.hero), start, "a seen unit can be aimed at");
}
