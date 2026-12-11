//! Protocol-only causal E2E tests for Skywrath Mage (`npc_dota_hero_skywrath_mage`, Dota 7.42a).

use crate::common::*;
use bota_core::NeutralKind;
use bota_proto::RulePreset;
use bota_testkit::arena_offset;

fn me() -> Seat {
    Seat::rad(Hero::SKYWRATH_MAGE)
}

fn mystic_flare_arena<const N: usize>(
    sky: Seat,
    foes: [Seat; N],
) -> (TestServer, SeatHandle, [SeatHandle; N]) {
    let mut seats = Vec::with_capacity(N + 1);
    seats.push(sky);
    seats.extend(foes);
    let (mut s, handles) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .passive()
        .seats_vec(seats)
        .build();
    let hero = handles[0];
    let foe_arr: [SeatHandle; N] = handles[1..].try_into().unwrap();
    for f in foe_arr {
        s.hero(hero).control(f, ControlKind::Root, 5.s());
    }
    (s, hero, foe_arr)
}

#[test]
fn arcane_bolt_int_scaling_vision_linkens_shard_scepter_and_talents() {
    let (mut s, [hero, foe]) =
        TestServer::arena([me().level(10).learn(Ab::ARCANE_BOLT, 4), pudge_at(400)])
            .with_fog()
            .facing_each_other()
            .passive()
            .build();

    assert_eq!(s.view(hero).ability(Ab::ARCANE_BOLT).range, Some(875));

    // 150 + 1.5 * (25 + 9 * 4.1) = 242.85 through Pudge's 27% MR -> 178.
    let dmg = s
        .hero(hero)
        .cast_on(Ab::ARCANE_BOLT, foe)
        .until_hit_on(foe)
        .damage_on(foe);
    assert_eq!(dmg, 178);

    // Linken's Sphere blocks Arcane Bolt on impact.
    s.hero(foe).item(Item::LINKENS_SPHERE);
    s.hero(hero).refresh();
    let hp_blocked = s.view(foe).hp;
    s.hero(hero).cast_on(Ab::ARCANE_BOLT, foe).until_launched();
    s.wait_for_no_projectiles(hero, 3.s());
    assert!(s.view(foe).hp >= hp_blocked);

    // L10L (+125 cast range -> 1000 & pierces BKB) + L25R (+1.5x INT multiplier).
    let drop_at = s.view(foe).pos;
    s.hero(foe).drop_item(Item::LINKENS_SPHERE, drop_at);
    s.hero(hero)
        .level(25)
        .talent("special_bonus_unique_skywrath_6")
        .talent("special_bonus_unique_skywrath_2")
        .refresh();
    let saved_foe_pos = s.view(foe).pos;
    s.hero(foe)
        .level(20)
        .set_pools(100, 100)
        .at(arena_east(960));
    // Allied spotter near foe so fog/trees don't block the 960u sightline.
    let spotter = s.spawn_created_hero(hero, Hero::AXE, false, arena_east(860));
    s.hero(foe).control(hero, ControlKind::Root, 2.s());
    s.hero(hero).cast_on(Ab::ARCANE_BOLT, foe).until_launched();
    s.wait_for_no_projectiles(hero, 3.s());
    s.unit(spotter).remove_hero();
    s.hero(foe).set_pools(100, 100).at(saved_foe_pos);
    s.hero(hero).refresh();

    // L10L Arcane Bolt targets and damages BKB foe.
    s.activate_bkb(foe);
    let bkb_dmg = s
        .hero(hero)
        .cast_on(Ab::ARCANE_BOLT, foe)
        .until_hit_on(foe)
        .damage_on(foe);
    assert!(
        bkb_dmg > 100,
        "L10L Arcane Bolt damages BKB target, got {bkb_dmg}"
    );

    // Without BKB, Shard (+2) + Scepter (+1) fire extra bolts hitting nearby hero and creep.
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    let foe2 = s.spawn_created_hero(hero, Hero::SVEN, true, arena_offset(450, 100));
    let creep = s.spawn_demo_melee_creep(hero, Team::Dire, arena_offset(450, 50));
    s.hero(hero).shard().scepter().refresh();
    let (foe2_hp, creep_hp) = (s.unit_view(foe2).hp, s.unit_view(creep).hp);
    let multi_dmg = s
        .measure(hero, |s| {
            s.hero(hero)
                .cast_on(Ab::ARCANE_BOLT, foe)
                .until_damage_on(foe);
            s.wait_for_no_projectiles(hero, 1.5.s());
        })
        .damaged(foe)
        .by(Ab::ARCANE_BOLT)
        .total();
    assert!(multi_dmg > 250);
    assert!(s.unit_view(foe2).hp < foe2_hp);
    assert!(s.try_unit_view(creep).is_none_or(|u| u.hp < creep_hp));
}

#[test]
fn concussive_shot_hero_priority_aoe_slow_scepter_and_talents() {
    let (mut s, [hero, foe, foe2]) = arena_passive([
        me().level(20).learn(Ab::CONCUSSIVE_SHOT, 4),
        pudge_at(700),
        sven_at(2650),
    ]);
    let near_creep = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(300));
    let creep_near_foe = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(750));
    let (near_hp, creep_near_hp) = (s.unit_view(near_creep).hp, s.unit_view(creep_near_foe).hp);
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(280));

    let dmg = s
        .measure(hero, |s| {
            s.hero(hero)
                .cast(Ab::CONCUSSIVE_SHOT)
                .until_effect(foe, Ef::CONCUSSIVE_SHOT_SLOW);
        })
        .damaged(foe)
        .by(Ab::CONCUSSIVE_SHOT)
        .total();
    assert_eq!(
        s.unit_view(near_creep).hp,
        near_hp,
        "Concussive Shot must prioritize enemy hero over closer creep"
    );
    assert_eq!(dmg, 219);
    assert_eq!(creep_near_hp - s.unit_view(creep_near_foe).hp, 300);
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(168));

    // Basic dispel removes Concussive Shot slow.
    s.dispel(foe, false, false);
    s.expect_no_effect(foe, Ef::CONCUSSIVE_SHOT_SLOW);

    // L15L (+25% slow -> 65%, hits 100 floor) + L20R (global range) + Scepter (2nd shot at foe2).
    s.hero(hero)
        .talent(TalentSlot(2))
        .talent(TalentSlot(5))
        .scepter()
        .refresh();
    s.hero(foe).at(arena_east(2500));
    s.hero(hero)
        .cast(Ab::CONCUSSIVE_SHOT)
        .until_effect(foe, Ef::CONCUSSIVE_SHOT_SLOW);
    s.wait_effect(foe2, Ef::CONCUSSIVE_SHOT_SLOW);
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(100));
}

#[test]
fn ancient_seal_silence_mr_reduction_scepter_and_talents() {
    let (mut s, [hero, foe, foe2]) = arena_passive([
        me().level(20).learn(Ab::ANCIENT_SEAL, 4),
        pudge_at(500),
        sven_at(600),
    ]);
    assert_fixed_near(
        s.view(foe).magic_resist,
        Fixed::from_ratio(27, 100),
        fixed!(0.00012),
        "Pudge base 27% MR",
    );

    s.hero(hero)
        .cast_on(Ab::ANCIENT_SEAL, foe)
        .until_effect(foe, Ef::ANCIENT_SEAL);
    s.expect_status(foe, Sf::SILENCED);
    // L4 -28% MR: 1 - 0.73 * 1.28 = 0.0656.
    assert_fixed_near(
        s.view(foe).magic_resist,
        Fixed::from_ratio(656, 10_000),
        fixed!(0.00024),
        "L4 Ancient Seal MR",
    );

    // L15R (-5s CD: 14s -> 9s) + L20L (-8% MR -> 0.0072) + Scepter (hits foe2 within 500u).
    s.hero(hero)
        .talent(TalentSlot(3))
        .talent(TalentSlot(4))
        .scepter()
        .refresh()
        .cast_on(Ab::ANCIENT_SEAL, foe)
        .until_effect(foe2, Ef::ANCIENT_SEAL);
    assert_eq!(
        s.view(hero).ability_cooldown_remaining(Ab::ANCIENT_SEAL),
        9.s()
    );
    assert_fixed_near(
        s.view(foe).magic_resist,
        Fixed::from_ratio(72, 10_000),
        fixed!(0.00024),
        "L20L Ancient Seal MR",
    );
}

#[test]
fn shield_of_the_scion_innate_barrier_int_stacks_break_and_l10_talent() {
    let (mut s, [hero, foe]) = duel(
        me().level(10).learn(Ab::ARCANE_BOLT, 4).item(Item::DAGON),
        pudge_at(400),
    );
    let int_before = s.view(hero).attributes.intelligence;

    // Dagon item damage does NOT trigger Shield of the Scion.
    let dagon_hit = s.hero(hero).use_item_on(Item::DAGON, foe).until_hit_on(foe);
    dagon_hit.damaged(foe).by_item(Item::DAGON).assert_any();
    s.expect_no_effect(hero, Ef::SHIELD_OF_THE_SCION_BARRIER);
    assert_eq!(
        s.view(hero)
            .barrier_remaining(Ef::SHIELD_OF_THE_SCION_BARRIER),
        0,
        "Dagon must not trigger Shield of the Scion"
    );

    // Arcane Bolt hero damage grants 28 magical barrier and +1 INT stack at L10.
    s.hero(hero)
        .cast_on(Ab::ARCANE_BOLT, foe)
        .until_damage_on(foe);
    assert_eq!(
        s.view(hero)
            .barrier_remaining(Ef::SHIELD_OF_THE_SCION_BARRIER),
        28
    );
    assert_eq!(s.view(hero).effect_count(Ef::SHIELD_OF_THE_SCION_STACK), 1);
    assert_eq!(
        s.view(hero).attributes.intelligence,
        int_before + Fixed::ONE
    );

    // Magical barrier absorbs 20 Magical damage whole.
    s.measure(hero, |s| {
        s.hero(foe).damage_on(hero, 20, Dk::Magical);
    })
    .damaged(hero)
    .positive()
    .assert_none();
    assert!(
        s.view(hero)
            .barrier_remaining(Ef::SHIELD_OF_THE_SCION_BARRIER)
            < 28
    );

    // L10R (+5 barrier per stack -> 33 after dispelling prior barrier).
    s.hero(hero).talent(TalentSlot(1)).refresh();
    s.dispel(hero, false, true);
    s.hero(hero)
        .cast_on(Ab::ARCANE_BOLT, foe)
        .until_damage_on(foe);
    assert_eq!(
        s.view(hero)
            .barrier_remaining(Ef::SHIELD_OF_THE_SCION_BARRIER),
        33
    );
    assert_eq!(s.view(hero).effect_count(Ef::SHIELD_OF_THE_SCION_STACK), 2);

    // Break disables gaining new Shield of the Scion stacks.
    s.break_passives(hero, 5.s());
    s.hero(hero)
        .refresh()
        .cast_on(Ab::ARCANE_BOLT, foe)
        .until_damage_on(foe);
    assert_eq!(s.view(hero).effect_count(Ef::SHIELD_OF_THE_SCION_STACK), 2);
}

#[test]
fn mystic_flare_solo_hero_takes_full_l3_damage() {
    let (mut s, hero, [foe]) = mystic_flare_arena(
        me().at(ARENA_WEST).level(18).learn(Ab::MYSTIC_FLARE, 3),
        [pudge_at(500).level(25)],
    );
    let (foe_pos, hp0) = (s.view(foe).pos, s.view(foe).hp);
    let mark = s.checkpoint();
    let beats = s
        .measure(hero, |s| {
            s.hero(hero).cast_on(Ab::MYSTIC_FLARE, foe_pos).until_cast();
            s.advance(2.35.s());
        })
        .damaged(foe)
        .by(Ab::MYSTIC_FLARE)
        .amounts();
    assert_eq!(beats, [50; 20]);
    // L3 pays 1450 over 20 pulses. Regeneration only starts after the first
    // damage. The final HP snapshot floors, so the net loss from full HP ceils.
    let first = s
        .events_for(hero)
        .since(mark)
        .damaged(foe)
        .by(Ab::MYSTIC_FLARE)
        .first_time()
        .unwrap();
    let frames = bota_e2e::frames(s.game_time() - first);
    let v = s.view(foe);
    let taken = Fixed::from_int(1450).mul_ratio(10000 - v.magic_resist_bp(), 10000);
    let regen = v.hp_regen.mul_ratio(frames, 30);
    assert_eq!(hp0 - v.hp, -(regen - taken).to_int());
}

#[test]
fn mystic_flare_splits_damage_evenly_across_two_heroes() {
    let (mut s, hero, [f1, f2]) = mystic_flare_arena(
        me().at(ARENA_WEST).level(18).learn(Ab::MYSTIC_FLARE, 3),
        [pudge_at(500).level(25), pudge_at(520).level(25)],
    );
    let foe_pos = s.view(f1).pos;
    let log = s.measure(hero, |s| {
        s.hero(hero).cast_on(Ab::MYSTIC_FLARE, foe_pos).until_cast();
        s.advance(2.35.s());
    });
    assert_eq!(log.damaged(f1).by(Ab::MYSTIC_FLARE).amounts(), [25; 20]);
    assert_eq!(log.damaged(f2).by(Ab::MYSTIC_FLARE).amounts(), [25; 20]);
}

#[test]
fn mystic_flare_scepter_spawns_only_one_flare_on_solo_enemy() {
    let (mut s, hero, [foe]) = mystic_flare_arena(
        me().at(ARENA_WEST)
            .level(18)
            .learn(Ab::MYSTIC_FLARE, 3)
            .scepter(),
        [pudge_at(500).level(25)],
    );
    let foe_pos = s.view(foe).pos;
    let beats = s
        .measure(hero, |s| {
            s.hero(hero).cast_on(Ab::MYSTIC_FLARE, foe_pos).until_cast();
            s.advance(300.ms());
            assert_eq!(s.ground_zone_count(hero, Ab::MYSTIC_FLARE), 1);
            s.advance(2.05.s());
        })
        .damaged(foe)
        .by(Ab::MYSTIC_FLARE)
        .amounts();
    assert_eq!(
        beats, [50; 20],
        "Scepter on solo enemy must never double-hit"
    );
}

#[test]
fn mystic_flare_scepter_spawns_second_flare_and_l25_adds_damage() {
    let (mut s, hero, [foe, far]) = mystic_flare_arena(
        me().at(ARENA_WEST)
            .level(25)
            .learn(Ab::MYSTIC_FLARE, 3)
            .talent(TalentSlot(6))
            .scepter(),
        [pudge_at(500).level(25), pudge_at(850).level(25)],
    );
    let (foe_pos, hp_main, hp_second) = (s.view(foe).pos, s.view(foe).hp, s.view(far).hp);
    let log = s.measure(hero, |s| {
        s.hero(hero).cast_on(Ab::MYSTIC_FLARE, foe_pos).until_cast();
        s.advance(2.35.s());
    });
    assert!(log.damaged(foe).by(Ab::MYSTIC_FLARE).total() > 1000);
    assert!(hp_main - s.view(foe).hp > 1120);
    assert!(hp_second - s.view(far).hp > 900);
}

#[test]
fn skywrath_shield_of_the_scion_expires_arcane_bolt_int_independently() {
    let (mut s, [sky, axe]) = arena_of([me().learn(Ab::ARCANE_BOLT, 1), axe_at(200)]);
    let int0 = s.view(sky).attributes.intelligence;

    s.hero(sky).cast_on(Ab::ARCANE_BOLT, axe).until_hit_on(axe);
    let t_hit1 = s.game_time();
    assert_eq!(
        s.view(sky).attributes.intelligence - int0,
        Fixed::from_int(1)
    );

    s.advance(4.s());
    s.hero(sky)
        .refresh_hero(true, true)
        .cast_on(Ab::ARCANE_BOLT, axe)
        .until_hit_on(axe);
    assert_eq!(
        s.view(sky).attributes.intelligence - int0,
        Fixed::from_int(2)
    );

    let remaining = (t_hit1 + 25.1.s()).saturating_sub(s.game_time());
    s.advance(remaining);
    assert_eq!(
        s.view(sky).attributes.intelligence - int0,
        Fixed::from_int(1),
        "first Arcane Bolt INT stack expires while second remains"
    );
}

#[test]
fn skywrath_shield_of_the_scion_keeps_each_arcane_bolt_barrier_on_its_own_timer() {
    let (mut s, [sky, axe]) = arena_of([me().level(18).max_abilities().refresh(), axe_at(250)]);
    s.hero(sky).cast_on(Ab::ARCANE_BOLT, axe).until_hit();
    let one_stack = s.view(sky).barrier_total();
    assert!(one_stack > 0);
    s.advance(2.8.s());
    s.hero(sky)
        .refresh()
        .cast_on(Ab::ARCANE_BOLT, axe)
        .until_hit();
    s.advance(7.2.s());
    assert_eq!(s.view(sky).barrier_total(), one_stack);
}

#[test]
fn skywrath_mystic_flare_destroys_manta_illusions_even_beside_a_real_hero() {
    let (mut s, [sky, axe]) = arena_of([
        me().level(18).max_abilities().passive(),
        axe_at(350).item(Item::MANTA),
    ]);
    s.hero(sky).root_self(10.s());
    let illus = s.spawn_manta_illusions(axe);
    assert_eq!(illus.len(), 2);
    for &ill in &illus {
        s.unit(ill).root_self(10.s()).disarm_self(10.s());
    }
    s.hero(sky)
        .cast_on(Ab::MYSTIC_FLARE, arena_east(350))
        .until_cast();
    s.wait_until(2.5.s(), "Mystic Flare destroys both Manta illusions", |s| {
        illus
            .iter()
            .all(|&ill| s.try_unit_view(ill).is_none_or(|u| u.hp <= 0))
    });
}

#[test]
fn skywrath_ancient_seal_silences_a_centaur_without_amplifying_spell_damage() {
    let (mut s, [sky, _axe]) = TestServer::arena([
        me().level(18).max_abilities().item(Item::DAGON),
        axe_at(1200),
    ])
    .with_spectator()
    .build();
    let (cent, cent_pos) = s.spawn_camp_neutral(sky, NeutralKind::CentaurKhan);
    s.hero(sky)
        .at(cent_pos + Vec2::from_ints(-250, 0))
        .root_self(15.s())
        .disarm_self(15.s());

    let before = s
        .hero(sky)
        .use_item_on(Item::DAGON, cent)
        .until_hit_on(cent)
        .amounts_on(cent)[0];
    s.hero(sky)
        .refresh()
        .cast_on(Ab::ANCIENT_SEAL, cent)
        .until_effect(cent, Ef::ANCIENT_SEAL);
    let after = s
        .hero(sky)
        .use_item_on(Item::DAGON, cent)
        .until_hit_on(cent)
        .amounts_on(cent)[0];
    assert_eq!(after, before);
}

/// Dota 7.42a: `skywrath_mage_arcane_bolt` Aghanim's Scepter no longer fires an extra bolt
/// (extra bolts moved to Aghanim's Shard in 7.36).
#[test]
fn skywrath_mage_scepter_without_shard_fires_only_one_arcane_bolt() {
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
    let (mut s, [sky, axe, sven]) = TestServer::arena([
        me().at(RIVER).level(15).max_abilities().scepter(),
        Seat::dire(Hero::AXE)
            .at(RIVER + Vec2::from_ints(300, 0))
            .level(15),
        Seat::dire(Hero::SVEN)
            .at(RIVER + Vec2::from_ints(300, 150))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(40)
    .passive()
    .build();

    let sec_hp = s.view(sven).hp;
    s.hero(sky).cast_on(Ab::ARCANE_BOLT, axe).until_hit_on(axe);
    s.wait_for_no_projectiles(sky, 1.5.s());
    assert!(s.view(axe).hp < s.view(axe).max_hp, "primary bolt hit Axe");
    assert_eq!(
        s.view(sven).hp,
        sec_hp,
        "Scepter without Shard must NOT fire a second Arcane Bolt"
    );
}
