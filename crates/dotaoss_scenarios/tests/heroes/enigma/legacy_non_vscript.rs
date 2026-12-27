//! Genuinely non-VScript-oracle-replayable legacy tests for Enigma:
//! - Roshan Black Hole (spectator/Roshan map unit)
//! - Tower non-splitting for Eidolons (tower entity)
//! - Eidolon split / cap / child target inheritance / split-while-dead / Shard Malefice death-spawn (`summons_of`, `wait_spawn`, `destroy`, `apply_modifier`)

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EventKind, Fixed, HeroId, Inflictor, ItemId, ModifierSpec,
    StatusFlags, TalentSlot, Team, UnitKind, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, arena_offset};

fn enigma_duel(
    lvl: u8,
    skills: &[(Ab, u8)],
    foe: HeroId,
    dx: i32,
) -> (TestServer, [dotaoss_testkit::SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::ENIGMA).level(lvl).skills(skills),
        Seat::dire(foe).east(dx),
    ])
    .facing_each_other()
    .passive()
    .build()
}

#[test]
fn enigma_demonic_conversion_summons_split_cap_talents_and_reset() {
    let (mut s, [enigma, foe]) =
        enigma_duel(25, &[(Ab::DEMONIC_CONVERSION, 4)], HeroId::PUDGE, 350);
    s.hero(enigma)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<4>());
    s.hero(foe).level(25);

    s.hero(enigma)
        .cast_on(Ab::DEMONIC_CONVERSION, ARENA_WEST)
        .until_cast();
    let eidolons = s.summons_of(enigma);
    assert_eq!(eidolons.len(), 3);
    let first = eidolons[0];
    assert_eq!(
        (
            s.unit_view(first).attack_damage_min,
            s.unit_view(first).attack_damage_max
        ),
        (48 + 25, 54 + 25)
    );

    for &e in &eidolons[1..] {
        s.unit(e).at(arena_east(-600)).disarm_self(20.s());
    }
    s.unit(first).attack(foe);
    s.wait_until(12.s(), "Eidolon splits after 6 attacks", |s| {
        s.summons_of(enigma).len() == 4
    });

    s.hero(enigma).talent(TalentSlot::of::<6>());
    for _ in 0..4 {
        s.hero(enigma)
            .refresh()
            .cast_on(Ab::DEMONIC_CONVERSION, ARENA_WEST)
            .until_cast();
    }
    assert!(s.summons_of(enigma).len() <= 18);

    s.hero(enigma).reset_hero();
    s.wait_until(1.s(), "ResetHero clears Eidolons", |s| {
        s.summons_of(enigma).is_empty()
    });
}

#[test]
fn enigma_malefice_shard_spawns_eidolons_only_on_enemy_heroes_and_on_death() {
    let (mut s, [enigma, foe]) = enigma_duel(
        7,
        &[(Ab::MALEFICE, 1), (Ab::DEMONIC_CONVERSION, 1)],
        HeroId::PUDGE,
        200,
    );
    s.hero(enigma).shard();
    let creep = s.spawn_demo_melee_creep(enigma, Team::Dire, arena_offset(150, 50));

    s.hero(enigma).cast_on(Ab::MALEFICE, creep).until_cast();
    s.wait_status(creep, StatusFlags::STUNNED);
    assert!(s.summons_of(enigma).is_empty());

    s.hero(enigma)
        .refresh()
        .cast_on(Ab::MALEFICE, foe)
        .until_cast();
    s.wait_until(1.s(), "Shard Eidolon spawns", |s| {
        s.summons_of(enigma).len() == 1
    });
    let before = s.summons_of(enigma).len();
    s.hero(enigma).destroy(foe);
    s.wait_until(1.s(), "death Shard Eidolon spawns", |s| {
        s.summons_of(enigma).len() == before + 1
    });
}

#[test]
fn black_hole_damages_roshan_without_pulling_him() {
    let (mut s, [enigma, _]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .level(18)
            .learn(Ab::BLACK_HOLE, 3)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(2500),
    ])
    .with_spectator()
    .build();

    let roshan = s
        .spectator()
        .current()
        .unwrap()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan present")
        .clone();
    let center = roshan.pos - Vec2::from_ints(150, 0);
    s.hero(enigma).at(center).cast_on(Ab::BLACK_HOLE, center);
    s.advance(1.4.s());
    let after = s.spectator().current().unwrap().unit(roshan.id).unwrap();
    assert!(after.hp < roshan.hp && after.pos == roshan.pos);
}

#[test]
fn eidolons_only_count_landed_attacks_on_eligible_enemies() {
    let (mut s, [enigma, _]) = enigma_duel(7, &[(Ab::DEMONIC_CONVERSION, 1)], HeroId::PUDGE, 2500);
    let tower = s.nearest_tower(enigma, Team::Dire, ARENA_WEST);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(enigma)
        .at(tower_pos - Vec2::from_ints(450, 0))
        .cast_on(Ab::DEMONIC_CONVERSION, tower_pos - Vec2::from_ints(450, 0))
        .until_cast();
    let eidolons = s.summons_of(enigma);
    assert_eq!(eidolons.len(), 3);
    let first = eidolons[0];
    for &e in &eidolons[1..] {
        s.unit(e).at(ARENA_WEST).disarm_self(30.s());
    }
    let mark = s.checkpoint();
    s.hero(enigma).control(tower, ControlKind::Disarm, 20.s());
    s.unit(first)
        .at(tower_pos - Vec2::from_ints(380, 0))
        .attack(tower);
    s.wait_until(12.s(), "Eidolon lands 7 attacks on Dire tower", |s| {
        s.events_for(enigma)
            .since(mark)
            .damaged_unit(tower.id())
            .by_source(first.id())
            .count()
            >= 7
    });
    assert_eq!(
        s.summons_of(enigma).len(),
        3,
        "tower hits must not split Eidolons"
    );
}

#[test]
fn enigma_eidolon_child_inherits_its_parents_ordered_attack_target() {
    let (mut s, [enigma, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA).learn(Ab::DEMONIC_CONVERSION, 1),
        Seat::dire(HeroId::AXE).east(2000),
        Seat::dire(HeroId::SVEN).east(2200),
    ])
    .passive()
    .build();
    s.hero(enigma)
        .cast_on(Ab::DEMONIC_CONVERSION, arena_east(110))
        .until_cast();
    let originals = s.wait_summons(enigma, Ab::DEMONIC_CONVERSION, 3);
    for &idle in &originals[1..] {
        s.unit(idle).disarm_self(10.s());
    }
    let parent = originals[0];
    s.hero(enigma).apply_modifier(
        parent,
        ModifierSpec {
            attack_speed: 500,
            ..ModifierSpec::NOMINAL
        },
        10.s(),
    );
    let at = s.unit_view(parent).pos;
    s.hero(axe).at(at + Vec2::from_ints(100, 130));
    s.hero(sven).at(at + Vec2::from_ints(290, 75));
    s.unit(parent).attack(sven);
    let orig_ids: Vec<_> = originals.iter().map(|u| u.id()).collect();
    let child = s.wait_spawn(enigma, "parent Eidolon splits", |u| {
        u.team == Team::Radiant
            && u.kind == UnitKind::Summon
            && !orig_ids.contains(&u.id)
            && u.effects
                .iter()
                .any(|e| e.inflictor == Some(Inflictor::Ability(Ab::DEMONIC_CONVERSION)))
    });
    let mark = s.checkpoint();
    s.wait_until(3.s(), "child Eidolon attacks", |s| {
        s.events_for(enigma)
            .since(mark)
            .damaged_any()
            .by_source(child.id())
            .by_attack()
            .any()
    });
    let victim = s
        .events_for(enigma)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Damaged {
                source: Some(src),
                target,
                inflictor: None,
                ..
            } if src == child.id() => Some(target),
            _ => None,
        });
    assert_eq!(victim, s.entity_of(enigma, sven));
}

#[test]
fn enigma_eidolon_l4_stats_and_splits_while_enigma_dead() {
    let (mut s, [enigma, axe]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .level(15)
            .learn(Ab::DEMONIC_CONVERSION, 4),
        Seat::dire(HeroId::AXE).east(250).items([ItemId::HEART; 2]),
    ])
    .build();
    s.hero(enigma)
        .cast_on(Ab::DEMONIC_CONVERSION, arena_east(120))
        .until_cast();
    let eidolons = s.wait_summons(enigma, Ab::DEMONIC_CONVERSION, 3);
    let e0 = s.unit_view(eidolons[0]);
    assert!(e0.magic_resist_bp() == 6000 && e0.armor == Fixed::from_int(5));
    assert_eq!(
        e0.hp_regen,
        Fixed {
            raw: dotaoss_core::per_tick_of(dotaoss_core::Dec(4000)).raw * 30
        }
    );
    assert_eq!(
        (e0.attack_damage_min, e0.attack_damage_max, e0.attack_point),
        (48, 54, dotaoss_proto::GameSpan::from_millis(200))
    );

    for &other in &eidolons[1..] {
        s.unit(other).move_to(arena_east(-1200));
    }
    s.hero(enigma).suicide();
    s.wait_death(enigma);
    s.unit(eidolons[0]).attack(axe);
    s.wait_until(12.s(), "Eidolon splits while Enigma is dead", |s| {
        !s.is_alive(enigma) && s.summons_of(enigma).len() == 4
    });
}
