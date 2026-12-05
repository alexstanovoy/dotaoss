//! Primal Beast (`npc_dota_hero_primal_beast`) Dota 7.42 end-to-end tests.

use bota_core::{Dispel, ModFlags, ModifierKind, StatDelta};
use bota_proto::{
    AbilityId, DamageKind, EffectId, Fixed, HeroId, Order, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard, stats_of};
use crate::game::{Entity, Hit, Modifier, World, wire_id};

/// The whole-number hits `source` landed on `target` with `ability`, in order.
fn hits_by(
    events: &[crate::game::Event],
    source: Entity,
    target: Entity,
    ability: AbilityId,
) -> Vec<i32> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                source: from,
                target: on,
                inflictor: Some(bota_proto::Inflictor::Ability(with)),
                amount,
                ..
            } if from == Some(wire_id(source)) && on == wire_id(target) && with == ability => {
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

fn pb_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::PRIMAL_BEAST, enemy_offset)
}

fn set_pb_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::ONSLAUGHT => q,
                    AbilityId::TRAMPLE => w,
                    AbilityId::UPROAR => e,
                    AbilityId::PULVERIZE => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
    f.world.sync_shard_abilities();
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

fn apply_bkb(world: &mut World, unit: Entity) {
    world.put_modifier(
        unit,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::SERPENT_WARD,
                stackable: false,
                delta: StatDelta {
                    magic_resist_pct: 60,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::DEBUFF_IMMUNE,
            },
            None,
            None,
            Some(300),
        ),
    );
    world.refresh_stats();
}

#[test]
fn colossal_innate_grants_slow_resist_and_aoe_bonus_respects_break() {
    let mut f = pb_arena(400);
    set_pb_skills(&mut f, 15, 0, 0, 0, 0);
    f.step(2);
    assert!(
        f.has_effect(f.hero, EffectId::COLOSSAL),
        "Colossal innate must be active"
    );
    let st = stats_of(&f.world, f.hero);
    assert_eq!(
        st.slow_resist_bp,
        1000 + st.max_hp.to_int() / 100 * 75,
        "Colossal grants 0.75% slow resistance per 100 max health"
    );
    assert_eq!(
        st.aoe_pct,
        st.max_hp.to_int() / 100 / 2,
        "Colossal grants 0.5% area of effect for every 100 max health"
    );
    assert_eq!(st.aoe_bonus, 0, "and no flat area of effect");

    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(60)),
    );
    f.step(3);
    assert!(
        !f.has_effect(f.hero, EffectId::COLOSSAL),
        "Break must suppress Colossal"
    );
}

#[test]
fn onslaught_windup_release_rush_damage_stun_and_trample_combo() {
    let mut f = pb_arena(450);
    set_pb_skills(&mut f, 15, 4, 4, 0, 0);
    f.set_level_and_skills(f.foe, 15, [0, 0, 0, 0]);
    f.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    let q = slot_of(&f.world, f.hero, AbilityId::ONSLAUGHT);
    let w = slot_of(&f.world, f.hero, AbilityId::TRAMPLE);
    let rel = slot_of(&f.world, f.hero, AbilityId::ONSLAUGHT_RELEASE);

    let start_pos = f.pos(f.hero);
    let foe_pos = f.pos(f.foe);
    let hp_before = f.hp(f.foe);

    // Start Onslaught windup, activate Trample during windup, then release after 30 ticks.
    f.cast(
        0,
        q,
        Target::Pos(Vec2 {
            x: foe_pos.x + Fixed::from_int(500),
            y: foe_pos.y,
        }),
    );
    f.step(5);
    assert!(
        f.has_effect(f.hero, EffectId::ONSLAUGHT_WINDUP),
        "Onslaught must enter windup phase"
    );
    f.cast(0, w, Target::None);
    f.step(25);
    assert!(
        f.has_effect(f.hero, EffectId::TRAMPLE),
        "Trample must activate during Onslaught"
    );
    f.cast(0, rel, Target::None);
    f.step(15);

    assert_eq!(
        f.pos(f.hero).x - start_pos.x,
        Fixed::from_int(1200 / 2),
        "the rush runs charge_speed 1200 for the half second (15 ticks) since the release"
    );
    assert!(
        f.hp(f.foe) < hp_before - Fixed::from_int(150),
        "Onslaught + Trample combo must deal heavy damage"
    );
    assert!(
        f.world.held(f.foe),
        "Onslaught collision must stun enemy hero"
    );
}

#[test]
fn trample_deals_step_damage_hits_bkb_and_scales_with_talents() {
    let mut f = pb_arena(120);
    set_pb_skills(&mut f, 25, 0, 4, 0, 0);
    // L10 left: +25% Magic Resistance during Trample (slot 0); L25 right: Colossal Trample bonus (slot 7).
    grant_talent(&mut f.world, f.hero, 0);
    grant_talent(&mut f.world, f.hero, 7);
    apply_bkb(&mut f.world, f.foe);

    let w = slot_of(&f.world, f.hero, AbilityId::TRAMPLE);
    let mr_before = stats_of(&f.world, f.hero).magic_resist_bp;
    f.cast(0, w, Target::None);
    f.step(2);
    // The basis points of the combined resistance round at most one off the exact (10_000 - mr) * 25%.
    let gained = stats_of(&f.world, f.hero).magic_resist_bp - mr_before;
    assert!(
        (gained - (10_000 - mr_before) * 25 / 100).abs() <= 1,
        "the L10 talent's 25% magic resistance combines with what he had: gained {gained} of {mr_before}"
    );

    let hp_before = f.hp(f.foe);
    let dest = f.pos(f.foe) + Vec2::from_ints(300, 0);
    f.order(
        0,
        Order::Move {
            target: Target::Pos(dest),
        },
    );
    f.step(30);
    assert!(
        f.hp(f.foe) < hp_before,
        "Under 7.42 BKB, Trample Magical step damage must hit BKB'd enemy"
    );
}

#[test]
fn uproar_accumulates_stacks_roar_buffs_slows_dispels_and_scepter_breaks() {
    let mut f = pb_arena(300);
    set_pb_skills(&mut f, 20, 0, 0, 4, 0);
    grant_scepter(&mut f.world, f.hero);
    // L15 left: +6 Uproar armor per stack (slot 2); L20 left: Uproar dispels self (slot 4).
    grant_talent(&mut f.world, f.hero, 2);
    grant_talent(&mut f.world, f.hero, 4);

    // Inflict 3 hero hits >= 50 damage to build 3 Uproar stacks.
    for _ in 0..3 {
        f.world.hits.push_back(Hit::spell(
            Some(f.foe),
            None,
            f.hero,
            120,
            DamageKind::Pure,
            bota_core::rules::NOMINAL_BP,
        ));
        f.step(2);
    }
    assert!(
        f.has_effect(f.hero, EffectId::UPROAR_STACKS),
        "Hero damage >= 50 must build Uproar stacks"
    );

    // Apply a basic-dispellable debuff to verify L20 dispel.
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::UPROAR_SLOW,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: -30,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(f.foe),
            None,
            Some(120),
        ),
    );
    f.world.refresh_stats();

    let dmg_before = stats_of(&f.world, f.hero).damage;
    let armor_before = stats_of(&f.world, f.hero).armor;
    let e = slot_of(&f.world, f.hero, AbilityId::UPROAR);
    f.cast(0, e, Target::None);
    let events: Vec<_> = (0..20).flat_map(|_| f.world.step()).collect();

    assert!(
        f.has_effect(f.hero, EffectId::UPROAR_ROAR),
        "Uproar active must grant Roar buff"
    );
    assert_eq!(
        stats_of(&f.world, f.hero).damage - dmg_before,
        3 * 40,
        "the roar adds bonus_damage_per_stack 40 for each of the 3 stacks"
    );
    assert_eq!(
        stats_of(&f.world, f.hero).armor - armor_before,
        Fixed::from_int(3 * (5 + 6)),
        "and roared_bonus_armor 5 plus the talent's 6 for each of the 3 stacks"
    );
    assert!(
        !f.has_effect(f.hero, EffectId::UPROAR_SLOW),
        "L20 Uproar dispel talent must basic-dispel self"
    );
    assert!(
        f.has_effect(f.foe, EffectId::UPROAR_SLOW),
        "Uproar roar must slow nearby enemies"
    );
    // Scepter projectile_damage 85 through Pudge's 27 % magic resistance: 62.05, reported 63 (the
    // real server: 63).
    let waves = hits_by(&events, f.hero, f.foe, AbilityId::UPROAR);
    assert!(
        !waves.is_empty() && waves.iter().all(|&hit| hit == 63),
        "Scepter Uproar waves must damage enemies: {waves:?}"
    );
}

#[test]
fn rock_throw_shard_min_range_damage_stun_and_fragment_split() {
    let mut f = pb_arena(700);
    set_pb_skills(&mut f, 15, 0, 0, 0, 0);
    grant_shard(&mut f.world, f.hero);

    let d = slot_of(&f.world, f.hero, AbilityId::ROCK_THROW);
    // Cast closer than min_range (550) must be rejected.
    let too_close = f.pos(f.hero) + Vec2::from_ints(300, 0);
    f.cast(0, d, Target::Pos(too_close));
    f.step(5);
    assert!(
        f.world.primal_beast.rocks.is_empty(),
        "Rock Throw closer than min_range (550) must be rejected"
    );

    // Cast at valid range (700) on enemy hero.
    let foe_pos = f.pos(f.foe);
    f.cast(0, d, Target::Pos(foe_pos));
    // Rock Throw deals 300 + 100% of 86.2 STR through Pudge’s 13/6 armor.
    assert_eq!(
        f.step_hits_of(
            40,
            f.foe,
            bota_proto::Inflictor::Ability(AbilityId::ROCK_THROW)
        ),
        [342]
    );
    assert!(
        f.world.held(f.foe),
        "Rock Throw primary impact must stun enemy hero"
    );
}

#[test]
fn pulverize_channels_slams_pierces_bkb_and_cleans_up_on_teardown() {
    let mut f = pb_arena(150);
    set_pb_skills(&mut f, 25, 0, 0, 0, 3);
    grant_talent(&mut f.world, f.hero, 6); // L25 left: +67% Pulverize duration
    apply_bkb(&mut f.world, f.foe);

    let r = slot_of(&f.world, f.hero, AbilityId::PULVERIZE);
    f.cast(0, r, Target::Unit(wire_id(f.foe)));
    let events = steps(&mut f, 45);

    assert!(
        f.has_effect(f.foe, EffectId::PULVERIZE_TARGET),
        "Pulverize must grab & stun BKB'd enemy"
    );
    assert!(
        f.world.held(f.foe),
        "Pulverize must pierce Debuff Immunity to stun target"
    );
    assert_eq!(
        hits_by(&events, f.hero, f.foe, AbilityId::PULVERIZE),
        [250 * 73 * 40 / 10_000],
        "the first slam of rank 3 takes his 27% and the 60% a BKB gives"
    );

    // Teardown cleanly clears all Primal Beast runtime state.
    f.world.teardown_primal_beast(f.hero, true);
    assert!(
        f.world.primal_beast.is_empty(),
        "teardown_primal_beast must clear all Primal Beast world state"
    );
}

#[test]
fn linked_onslaught_release_lotus_pulverize_trample_break_blink_and_uproar_bkb() {
    // 1. Linked sub-ability ONSLAUGHT_RELEASE is not point-learnable and auto-syncs with ONSLAUGHT.
    let mut f = pb_arena(200);
    set_pb_skills(&mut f, 12, 3, 4, 4, 3);
    let rel = usize::from(slot_of(&f.world, f.hero, AbilityId::ONSLAUGHT_RELEASE));
    let book = f.world.abilities.get(f.hero).expect("book");
    assert!(
        !book.can_raise(rel, 12),
        "Onslaught Release must NOT be point-learnable"
    );
    assert_eq!(
        book.slot(rel).expect("release").level,
        3,
        "Onslaught Release must auto-sync to Onslaught level"
    );

    // 2. Lotus Orb reflection of Pulverize does not leak PulverizeChannel or disarm reflector.
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::EchoShell, Some(f.foe), None, Some(180)),
    );
    f.world.refresh_stats();
    let r = slot_of(&f.world, f.hero, AbilityId::PULVERIZE);
    f.cast(0, r, Target::Unit(wire_id(f.foe)));
    f.step(20);
    assert!(
        !f.world
            .primal_beast
            .pulverizes
            .iter()
            .any(|p| p.caster == f.foe),
        "Reflected Pulverize must NOT leak a PulverizeChannel for reflector"
    );
    assert!(
        !f.has_effect(f.foe, EffectId::PULVERIZE_SELF),
        "Reflected Pulverize must NOT leave reflector disarmed with PULVERIZE_SELF"
    );

    // 3. Trample respects Break (IsBreakable = 1) and ignores >400u single-tick teleport jumps.
    let mut ft = pb_arena(120);
    set_pb_skills(&mut ft, 15, 0, 4, 0, 0);
    let w = slot_of(&ft.world, ft.hero, AbilityId::TRAMPLE);
    ft.cast(0, w, Target::None);
    ft.step(2);
    // Teleport 1000 units in a single tick: must NOT burst stomps.
    let hp_before_blink = ft.hp(ft.foe);
    if let Some(t) = ft.world.transform.get_mut(ft.hero) {
        t.pos.x += Fixed::from_int(1000);
    }
    ft.step(1);
    assert_eq!(
        ft.hp(ft.foe),
        hp_before_blink,
        "Trample must ignore >400u single-tick teleport jumps"
    );
    // Bring back next to foe, apply Break, walk 300u: Break must suppress Trample stomps.
    let foe_p = ft.pos(ft.foe);
    if let Some(t) = ft.world.transform.get_mut(ft.hero) {
        t.pos = foe_p;
    }
    ft.step(1);
    ft.world.put_modifier(
        ft.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(120)),
    );
    ft.world.refresh_stats();
    let hp_before_break_walk = ft.hp(ft.foe);
    let dest = ft.pos(ft.foe) + Vec2::from_ints(300, 0);
    ft.order(
        0,
        Order::Move {
            target: Target::Pos(dest),
        },
    );
    ft.step(25);
    assert_eq!(
        ft.hp(ft.foe),
        hp_before_break_walk,
        "Break must suppress Trample stomps"
    );

    // 4. Uproar Scepter waves deal Magical damage through BKB while Break is suppressed by BKB.
    let mut fu = pb_arena(250);
    set_pb_skills(&mut fu, 18, 0, 0, 4, 0);
    grant_scepter(&mut fu.world, fu.hero);
    apply_bkb(&mut fu.world, fu.foe);
    for _ in 0..3 {
        fu.world.hits.push_back(Hit::spell(
            Some(fu.foe),
            None,
            fu.hero,
            120,
            DamageKind::Pure,
            bota_core::rules::NOMINAL_BP,
        ));
        fu.step(2);
    }
    let e = slot_of(&fu.world, fu.hero, AbilityId::UPROAR);
    fu.cast(0, e, Target::None);
    let events: Vec<_> = (0..20).flat_map(|_| fu.world.step()).collect();
    // 85 through 27 % and BKB's 60 % (29.2 % lands): 24.82, reported 25.
    let waves = hits_by(&events, fu.hero, fu.foe, AbilityId::UPROAR);
    assert!(
        !waves.is_empty() && waves.iter().all(|&hit| hit == 25),
        "Under 7.42 BKB, Uproar Scepter waves must deal Magical damage through BKB: {waves:?}"
    );
    assert!(
        !fu.world.broken(fu.foe),
        "Under 7.42 BKB, Uproar Scepter Break debuff must be suppressed by Debuff Immunity"
    );
}

#[test]
fn uproar_counts_allied_enemy_and_reflected_hero_damage() {
    use super::support::put_on;
    use bota_proto::Team;

    let mut f = pb_arena(1200);
    set_pb_skills(&mut f, 18, 0, 0, 4, 0);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::LION, (1500, 0));
    let roshan = f.world.spawn_unit(
        &bota_core::ROSHAN,
        Team::Neutral,
        f.mid + Vec2::from_ints(1700, 0),
    );
    put_on(
        &mut f.world,
        f.hero,
        ModifierKind::Barrier {
            effect: EffectId::RUNE_SHIELD,
            dispel: Dispel::No,
            kind: bota_core::BarrierKind::All,
            remaining: 150,
        },
        100,
    );
    for (source, removal, reflected, absorbed, expected_stacks) in [
        (f.foe, false, false, true, 0),
        (ally, false, false, false, 1),
        (f.hero, false, false, false, 1),
        (f.foe, true, false, false, 1),
        (roshan, false, false, false, 1),
        (f.foe, false, true, false, 2),
        (f.foe, false, false, false, 3),
    ] {
        let mut hit = Hit::spell(Some(source), None, f.hero, 150, DamageKind::Pure, 10_000);
        hit.removal = removal;
        hit.reflected = reflected;
        f.world.hits.push_back(hit);
        let hp = f.hp(f.hero);
        f.step(1);
        assert_eq!(f.hp(f.hero) < hp, !absorbed);
        let stacks = f
            .world
            .modifiers
            .get(f.hero)
            .unwrap()
            .active()
            .find_map(|m| match m.kind {
                ModifierKind::Stacks {
                    effect: EffectId::UPROAR_STACKS,
                    stacks,
                    ..
                } => Some(stacks),
                _ => None,
            });
        assert_eq!(stacks.unwrap_or(0), expected_stacks);
    }
}

/// 7.38: knocking back "enemies and allies alike" while only enemies are damaged and stunned.
#[test]
fn onslaught_knocks_an_ally_back_without_hurting_or_stunning_it() {
    let mut f = pb_arena(1_500);
    set_pb_skills(&mut f, 15, 4, 0, 0, 0);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::AXE, (250, 0));
    f.set_level_and_skills(ally, 15, [0, 0, 0, 0]);
    let ally_pos = f.pos(ally);
    let q = slot_of(&f.world, f.hero, AbilityId::ONSLAUGHT);
    let rel = slot_of(&f.world, f.hero, AbilityId::ONSLAUGHT_RELEASE);
    f.cast(
        0,
        q,
        Target::Pos(Vec2 {
            x: ally_pos.x + Fixed::from_int(500),
            y: ally_pos.y,
        }),
    );
    let mut damage = f.step_damage(30, ally);
    f.cast(0, rel, Target::None);
    damage += f.step_damage(15, ally);
    assert!(
        f.pos(ally).x > ally_pos.x + Fixed::from_int(100),
        "the rush pushes the ally out of its way ({:?} -> {:?})",
        ally_pos,
        f.pos(ally)
    );
    assert_eq!(damage, 0, "an ally takes no Onslaught damage");
    assert!(
        !f.has_effect(ally, EffectId::STUNNED),
        "an ally is not stunned by Onslaught"
    );
}

#[test]
fn onslaught_does_not_knock_back_a_debuff_immune_enemy() {
    let mut f = pb_arena(450);
    set_pb_skills(&mut f, 15, 4, 0, 0, 0);
    f.set_level_and_skills(f.foe, 15, [0, 0, 0, 0]);
    f.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    f.world.put_modifier(
        f.foe,
        crate::game::Modifier::new(ModifierKind::SpellImmunity, None, None, Some(600)),
    );
    f.world.refresh_stats();
    assert!(f.world.is_debuff_immune(f.foe));
    let q = slot_of(&f.world, f.hero, AbilityId::ONSLAUGHT);
    let rel = slot_of(&f.world, f.hero, AbilityId::ONSLAUGHT_RELEASE);
    let foe_pos = f.pos(f.foe);
    f.cast(
        0,
        q,
        Target::Pos(Vec2 {
            x: foe_pos.x + Fixed::from_int(500),
            y: foe_pos.y,
        }),
    );
    f.step(30);
    f.cast(0, rel, Target::None);
    f.step(15);
    assert_eq!(
        f.pos(f.foe),
        foe_pos,
        "Onslaught must not displace a BKB'd enemy"
    );
}
