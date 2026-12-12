//! On-attack orbs: Orb of Blight, Orb of Venom, and Orb of Frost (verified against Dota 2 7.42a).

use std::time::Duration;

use bota_proto::{DamageKind, EffectId, Fixed, HeroId, ItemId, Team};
use bota_testkit::{
    DurationExt, IntoActor, IntoTarget, Seat, TestServer, arena_east, arena_offset, offset,
};

fn hit_once(s: &mut TestServer, actor: impl IntoActor, target: impl IntoTarget) {
    s.actor(actor).attack(target).until_hit().stop();
}

#[test]
fn orb_of_blight_corruption_dispel_non_stacking_spell_immunity_and_tower() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(10).item(ItemId::BLIGHT_STONE),
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .level(10)
            .item("item_lotus_orb"),
    ])
    .facing_each_other()
    .build();

    let arm0 = s.view(foe).armor;
    hit_once(&mut s, hero, foe);
    assert_eq!(s.view(foe).armor - arm0, Fixed::from_int(-2));
    s.expect_effect(foe, EffectId::CORRUPTION);

    // Basic dispel (Lotus Orb self-cast) removes Corruption.
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.wait_effect_end(foe, EffectId::CORRUPTION);
    assert_eq!(s.view(foe).armor, arm0);

    // Two Orbs of Blight still apply -2 and pierce Spell Immunity.
    s.hero(foe).spell_immune(5.s());
    s.hero(hero).item(ItemId::BLIGHT_STONE);
    hit_once(&mut s, hero, foe);
    assert_eq!(
        s.view(foe).armor - arm0,
        Fixed::from_int(-2),
        "two Orbs of Blight corrupt as -2 and pierce Spell Immunity"
    );

    // Applies to enemy Tower.
    let dire_t1 = s.tower(hero, Team::Dire, 1, 1);
    let t1_arm0 = s.unit_view(dire_t1).armor;
    let t1_pos = s.unit_view(dire_t1).pos;
    s.hero(hero).at(offset(t1_pos, -150, 0));
    hit_once(&mut s, hero, dire_t1);
    assert_eq!(
        s.unit_view(dire_t1).armor - t1_arm0,
        Fixed::from_int(-2),
        "Orb of Blight reduces Tower armor by 2"
    );
}

#[test]
fn orb_of_blight_illusion_potency_and_742a_duration_refresh() {
    // Dota 7.42a build 6997:
    // - Illusion Rune illusion applies 40% potency (-0.8 armor)
    // - Illusion-then-hero upgrades to -2.0; hero-then-illusion keeps -2.0 AND refreshes full 3.0s duration.
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(10).item(ItemId::BLIGHT_STONE),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .build();

    let ill = s.spawn_rune_illusions(hero)[0];
    let c_ill_first = s.spawn_demo_melee_creep(hero, Team::Dire, arena_east(120));
    let c_hero_first = s.spawn_demo_melee_creep(hero, Team::Dire, arena_offset(0, 120));
    let c_arm0 = s.unit_view(c_ill_first).armor;

    s.unit(ill).at(arena_east(60));
    hit_once(&mut s, ill, c_ill_first);
    let ill_cut = (c_arm0 - s.unit_view(c_ill_first).armor).raw;
    // 40% of the 2 armor cut is 0.8, which falls between two fixed-point steps (52428.8 raw).
    let expected_08 = Fixed::from_ratio(4, 5).raw;
    assert!(
        (ill_cut - expected_08).abs() <= 1,
        "Illusion Rune applies 40% (-0.8) Orb of Blight armor cut (got raw={ill_cut} vs {expected_08})"
    );
    hit_once(&mut s, hero, c_ill_first);
    assert_eq!(s.unit_view(c_ill_first).armor - c_arm0, Fixed::from_int(-2));

    // Hero hits (-2.0 for 3.0s), wait 1.8s, illusion refreshes duration while keeping -2.0.
    hit_once(&mut s, hero, c_hero_first);
    s.advance(1.8.s());
    s.unit(ill).at(arena_offset(60, 120));
    hit_once(&mut s, ill, c_hero_first);
    assert_eq!(
        s.unit_view(c_hero_first).armor - c_arm0,
        Fixed::from_int(-2),
        "weaker illusion hit must preserve hero's stronger -2.0 armor cut"
    );
    // 1.6s later (3.4s since hero hit, 1.6s since illusion hit): must still be active at -2.0.
    s.advance(1.6.s());
    s.expect_effect(c_hero_first, EffectId::CORRUPTION);
    assert_eq!(
        s.unit_view(c_hero_first).armor - c_arm0,
        Fixed::from_int(-2)
    );
}

#[test]
fn orb_of_venom_creep_skip_hp_removal_salve_kaya_and_evaded_cd() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).level(10).items([
            ItemId::ORB_OF_VENOM,
            ItemId::KAYA,
            ItemId::VOODOO_MASK,
        ]),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .level(10)
            .item(ItemId::HEALING_SALVE),
    ])
    .facing_each_other()
    .build();

    // Attacking enemy lane creep does NOT trigger OOV or spend its 9s cooldown.
    let creep = s.spawn_demo_melee_creep(hero, Team::Dire, arena_offset(200, 120));
    hit_once(&mut s, hero, creep);
    assert_eq!(
        s.view(hero).item_cooldown(ItemId::ORB_OF_VENOM),
        Duration::ZERO,
        "creeps must not spend Orb of Venom cooldown"
    );
    s.expect_no_effect(creep, EffectId::POISON_ATTACK);

    // Enemy hero starts 9s CD and takes 3 beats of Magical HP Removal (unamplified by Kaya, preserves Salve).
    s.hero(hero).set_pools(50, 100);
    let mark = s.checkpoint();
    hit_once(&mut s, hero, foe);
    assert!(
        s.view(hero).item_cooldown(ItemId::ORB_OF_VENOM) > 6.5.s(),
        "enemy hero spends 9s OOV cooldown"
    );
    s.hero(foe)
        .use_item_on(ItemId::HEALING_SALVE, foe)
        .until_cast();
    s.wait_effect_end(foe, EffectId::POISON_ATTACK);
    let beats = s
        .events_for(hero)
        .since(mark)
        .damaged(foe)
        .by_item(ItemId::ORB_OF_VENOM)
        .kind(DamageKind::Magical)
        .removal(true)
        .amounts();
    assert_eq!(
        beats.len(),
        3,
        "OOV deals exactly 3 beats of Magical HP Removal"
    );
    assert!(
        beats.iter().all(|&b| b <= 10),
        "Kaya must not amplify 12-dmg HP removal (vs ~25% MR -> 9 dmg/beat, got {beats:?})"
    );
    s.expect_effect(foe, EffectId::MENDING);

    // Evaded attack still spends OOV cooldown without laying poison.
    s.hero(foe)
        .respawn()
        .at(arena_east(200))
        .items(&[ItemId::BUTTERFLY; 6]);
    s.hero(hero).refresh_hero(true, true).attack(foe);
    s.wait_until(8.s(), "OOV attack is evaded while spending CD", |s| {
        s.view(hero).item_cooldown(ItemId::ORB_OF_VENOM) > Duration::ZERO
            && !s.view(foe).has_effect(EffectId::POISON_ATTACK)
    });
}

#[test]
fn orb_of_venom_hp_removal_is_lethal_and_credits_killer() {
    // Dota 7.42a build 6997: OOV HP Removal IS lethal at 1 HP and credits killer.
    let (mut s, [hero, fragile]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item(ItemId::ORB_OF_VENOM),
        Seat::dire(HeroId::LINA).east(200),
    ])
    .facing_each_other()
    .build();

    hit_once(&mut s, hero, fragile);
    s.set_hp(fragile, 3);
    let log = s.measure(hero, |s| s.wait_for_death(fragile, 3.5.s()));
    log.deaths().of_seat(fragile).assert_any();
}

#[test]
fn orb_of_frost_ranged_vs_melee_slow_dispel_status_resist_illusions_and_targets() {
    let (mut s, [attacker, ranged_foe, melee_foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(10).item(ItemId::ORB_OF_FROST),
        Seat::dire(HeroId::LINA)
            .east(120)
            .level(10)
            .item("item_lotus_orb"),
        Seat::dire(HeroId::AXE).offset(0, 120).level(20),
    ])
    .build();

    // Dota 7.42a: ranged victim slowed 13%, melee victim slowed 6%.
    let (lina_ms0, axe_ms0) = (s.view(ranged_foe).move_speed, s.view(melee_foe).move_speed);
    hit_once(&mut s, attacker, ranged_foe);
    let lina_ms1 = s.view(ranged_foe).move_speed;
    // Speed is the flat pace times one plus the summed percentages: 87% of it, to one
    // fixed-point step.
    assert!(
        (lina_ms1.raw - lina_ms0.mul_ratio(87, 100).raw).abs() <= 1,
        "Orb of Frost slows ranged target 13% ({lina_ms0} -> {lina_ms1})"
    );
    s.hero(ranged_foe)
        .use_item_on("item_lotus_orb", ranged_foe)
        .until_cast();
    s.wait_effect_end(ranged_foe, EffectId::FROST);

    hit_once(&mut s, attacker, melee_foe);
    let axe_ms1 = s.view(melee_foe).move_speed;
    assert!(
        (axe_ms1.raw - axe_ms0.mul_ratio(94, 100).raw).abs() <= 1,
        "Orb of Frost slows melee target 6% ({axe_ms0} -> {axe_ms1})"
    );

    // 50% status resistance halves 3.0s Frost duration (~1.5s) without weakening slow strength.
    s.set_status_resist(ranged_foe, 5_000, 10.s());
    hit_once(&mut s, attacker, ranged_foe);
    let t_frost = s.game_time();
    assert_eq!(
        s.view(ranged_foe).move_speed,
        lina_ms1,
        "status resistance must not weaken Frost slow strength"
    );
    s.wait_for_effect_end(ranged_foe, EffectId::FROST, 2.5.s());
    let dur = s.game_time() - t_frost;
    assert!(
        (1.2.s()..=1.8.s()).contains(&dur),
        "50% status resistance halves 3.0s Frost duration to ~1.5s (got {dur:?})"
    );
    s.hero(ranged_foe).clear_modifiers(ranged_foe);

    // Pierces Spell Immunity and applies fractional slow from Manta illusion.
    s.hero(ranged_foe).spell_immune(5.s());
    let ill = s.spawn_manta_illusions(attacker)[0];
    s.unit(ill).at(arena_east(60));
    hit_once(&mut s, ill, ranged_foe);
    s.expect_effect(ranged_foe, EffectId::FROST);
    let ill_ms = s.view(ranged_foe).move_speed;
    assert!(
        ill_ms < lina_ms0 && ill_ms > lina_ms1,
        "Manta illusion applies fractional Frost slow ({lina_ms1} < {ill_ms} < {lina_ms0})"
    );

    // Enemy lane creep takes Frost; enemy Tower does NOT.
    let creep = s.spawn_demo_melee_creep(attacker, Team::Dire, arena_offset(120, -100));
    hit_once(&mut s, attacker, creep);
    s.expect_effect(creep, EffectId::FROST);

    let dire_t1 = s.tower(attacker, Team::Dire, 1, 1);
    let t1_pos = s.unit_view(dire_t1).pos;
    s.hero(attacker).at(offset(t1_pos, -150, 0));
    hit_once(&mut s, attacker, dire_t1);
    s.expect_no_effect(dire_t1, EffectId::FROST);
}

#[test]
fn orb_of_frost_heal_reduction_counteracted_by_sange() {
    // Heal reduction (-15%) and Sange (+16%) stack additively to +1% net.
    let measure_heal = |with_sange: bool| {
        let mut axe = Seat::dire(HeroId::AXE)
            .east(120)
            .level(20)
            .item("item_mekansm")
            .pools(40, 100);
        if with_sange {
            axe = axe.item(ItemId::SANGE);
        }
        let (mut s, [att, foe]) = TestServer::arena([
            Seat::rad(HeroId::SVEN).level(10).item(ItemId::ORB_OF_FROST),
            axe,
        ])
        .facing_each_other()
        .build();
        hit_once(&mut s, att, foe);
        let hp0 = s.view(foe).hp;
        s.hero(foe).use_item("item_mekansm").until_cast();
        s.view(foe).hp - hp0
    };

    let heal_frost = measure_heal(false);
    let heal_sange_frost = measure_heal(true);
    assert!(
        heal_sange_frost > heal_frost + 30,
        "Sange (+16%) counteracts Orb of Frost (-15%) restoration cut ({heal_frost} -> {heal_sange_frost})"
    );
}
