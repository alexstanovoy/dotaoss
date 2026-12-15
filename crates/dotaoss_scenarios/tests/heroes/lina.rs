//! Lina (`npc_dota_hero_lina`, Dota 7.42a) black-box causal E2E tests.

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags as Sf, TalentSlot,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east};

use dotaoss_scenarios::helpers::{arena_facing, dire, hit_dmg, passive_vs_pudge, rad};

fn lina_p(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    passive_vs_pudge(HeroId::LINA, lvl, skills, dx)
}

#[test]
fn lina_l1_stats_match_742a() {
    let (mut s, [lina, foe]) = TestServer::arena_duel_held(HeroId::LINA, HeroId::PUDGE, 400);
    let v = s.view(lina);
    assert_eq!(
        (
            v.attributes.strength.to_int(),
            v.attributes.agility.to_int(),
            v.attributes.intelligence.to_int(),
            v.move_speed.to_int(),
            v.max_hp,
            v.max_mana,
            v.attack_range.to_int()
        ),
        (21, 21, 28, 290, 620, 411, 670)
    );
    // Slow Burn innate is active at L1: casting L1 Dragon Slave applies Slow Burn.
    let foe_pos = s.view(foe).pos;
    s.hero(lina)
        .learn(Ab::DRAGON_SLAVE, 1)
        .cast_on(Ab::DRAGON_SLAVE, foe_pos)
        .until_effect(foe, Ef::LINA_SLOW_BURN);
}

#[test]
fn dragon_slave_hits_bkb_triggers_fiery_soul_slow_burn_and_l10l_cd() {
    let (mut s, [lina, foe]) = lina_p(10, &[(Ab::DRAGON_SLAVE, 4), (Ab::FIERY_SOUL, 1)], 400);
    s.hero(foe).spell_immune(10.s());

    let (hp0, foe_pos) = (s.view(foe).hp, s.view(foe).pos);
    s.hero(lina).cast_on(Ab::DRAGON_SLAVE, foe_pos).until_cast();
    // The projectile travels after the cooldown starts.
    assert_eq!(
        s.view(lina).ability_cooldown_remaining(Ab::DRAGON_SLAVE),
        8.s()
    );
    s.wait_for_damage_on(lina, foe, 1.s());
    assert!(s.view(foe).hp < hp0);
    s.expect_effect(lina, Ef::LINA_FIERY_SOUL);
    s.expect_effect(foe, Ef::LINA_SLOW_BURN);
    // L10L (-3s Dragon Slave CD -> 5s).
    s.hero(lina)
        .talent("special_bonus_unique_lina_1")
        .refresh()
        .cast_on(Ab::DRAGON_SLAVE, foe_pos)
        .until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(lina).ability_cooldown_remaining(Ab::DRAGON_SLAVE),
        5.s(),
        "L10L Dragon Slave CD is 5s"
    );
}

#[test]
fn light_strike_array_delay_bkb_stun_and_talents() {
    let (mut s, [lina, foe]) = lina_p(15, &[(Ab::LIGHT_STRIKE_ARRAY, 4), (Ab::FIERY_SOUL, 1)], 350);

    // Without L10R (+100 cast range), casting at 760u forces Lina to walk closer; with L10R she casts in place.
    let far_pos = arena_east(760);
    s.hero(lina).cast_on(Ab::LIGHT_STRIKE_ARRAY, far_pos);
    s.advance(150.ms());
    assert!(s.view(lina).pos.x > ARENA_WEST.x);
    s.hero(lina)
        .hold()
        .at(ARENA_WEST)
        .talent("special_bonus_unique_lina_4")
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, far_pos)
        .until_cast();
    assert_eq!(s.view(lina).pos, ARENA_WEST);
    s.hero(lina).refresh();

    let (foe_pos, hp0) = (s.view(foe).pos, s.view(foe).hp);
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, foe_pos)
        .until_cast();
    // 0.5s delay after cast: not damaged yet after 150ms.
    s.advance(150.ms());
    assert_eq!(s.view(foe).hp, hp0);
    s.wait_for_damage_on(lina, foe, 1.s());
    s.expect_status(foe, Sf::STUNNED);

    // BKB'd enemy takes Magical damage (with L15L +110 damage) without stun.
    s.wait_status_end(foe, Sf::STUNNED);
    s.hero(lina).talent(TalentSlot(2)).refresh();
    s.hero(foe).spell_immune(10.s());
    let hp_bkb = s.view(foe).hp;
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, foe_pos)
        .until_damage_on(foe);
    assert!(s.view(foe).hp < hp_bkb);
    s.expect_no_status(foe, Sf::STUNNED);
}

#[test]
fn fiery_soul_fractional_ms_break_and_l20l_talent() {
    let (mut s, [lina, foe]) = TestServer::arena([
        rad(
            HeroId::LINA,
            20,
            &[(Ab::DRAGON_SLAVE, 4), (Ab::FIERY_SOUL, 4)],
        ),
        dire(HeroId::PUDGE, 400, 25, &[]),
    ])
    .immortal_heroes(true)
    .wtf(true)
    .facing_each_other()
    .passive()
    .build();
    let (base_as, base_ms, foe_pos) = (
        s.view(lina).attack_speed,
        s.view(lina).move_speed.to_int(),
        s.view(foe).pos,
    );

    // Build 7 max Fiery Soul stacks via Dragon Slave hits (L4: 28 AS * 7 = 196, 17.5% MS).
    for _ in 0..8 {
        s.hero(lina).cast_on(Ab::DRAGON_SLAVE, foe_pos).until_cast();
    }
    s.wait_stacks(lina, Ef::LINA_FIERY_SOUL, 7);
    assert!(
        s.view(lina).attack_speed == base_as + 196
            && s.view(lina).move_speed.to_int() >= base_ms + 50
    );

    // Break suppresses Fiery Soul bonuses.
    s.break_passives(lina, 4.s());
    assert!(s.view(lina).attack_speed == base_as && s.view(lina).move_speed.to_int() <= base_ms);
    s.wait_status_end(lina, Sf::BROKEN);

    // L20L (+10 AS / +1% MS per stack -> 38 * 7 = 266 AS).
    s.hero(lina)
        .talent("special_bonus_unique_lina_2")
        .cast_on(Ab::DRAGON_SLAVE, foe_pos)
        .until_cast();
    assert_eq!(s.view(lina).attack_speed, base_as + 38 * 7);
}

#[test]
fn flame_cloak_scepter_grants_unobstructed_mr_spell_amp_and_no_fiery_soul() {
    let (mut s, [lina, foe]) = lina_p(12, &[(Ab::DRAGON_SLAVE, 1), (Ab::FIERY_SOUL, 4)], 400);
    s.hero(lina).scepter();
    s.hero(foe).level(15);

    let (mr0, foe_pos) = (s.view(lina).magic_resist_bp(), s.view(foe).pos);
    let base_dmg = s
        .hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, foe_pos)
        .until_hit_on(foe)
        .damage_on(foe);

    s.wait_for_effect_end(lina, Ef::LINA_FIERY_SOUL, 20.s());
    s.hero(lina)
        .refresh()
        .cast(Ab::FLAME_CLOAK)
        .until_effect(lina, Ef::LINA_FLAME_CLOAK);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(lina).effect_duration(Ef::LINA_FLAME_CLOAK).unwrap(),
        8.s(),
        "Flame Cloak lasts 8s"
    );
    assert_eq!(
        s.view(lina).magic_resist_bp(),
        10_000 - (10_000 - mr0) * 60 / 100
    );
    s.expect_no_effect(lina, Ef::LINA_FIERY_SOUL);

    // +30% spell amp increases Dragon Slave damage significantly.
    let amped_dmg = s
        .hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, foe_pos)
        .until_hit_on(foe)
        .damaged(foe)
        .by_ability(Ab::DRAGON_SLAVE)
        .total();
    assert!(amped_dmg >= base_dmg * 125 / 100);
}

#[test]
fn laguna_blade_delay_linkens_shard_supercharged_and_l20r_cd() {
    let (mut s, [lina, foe]) = lina_p(20, &[(Ab::FIERY_SOUL, 4), (Ab::LAGUNA_BLADE, 3)], 500);
    s.hero(lina).shard();
    s.hero(foe).level(20);

    // Cast once to observe base 50s CD, then L20R (-20s -> 30s) + Shard Supercharged (12 stacks).
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(lina).ability_cooldown_remaining(Ab::LAGUNA_BLADE),
        50.s(),
        "base L3 Laguna CD is 50s"
    );
    s.expect_effect(foe, Ef::LINA_LAGUNA_BLADE);
    s.expect_effect(lina, Ef::LINA_SUPER_CHARGED);
    assert_eq!(s.view(lina).effect_stacks(Ef::LINA_FIERY_SOUL), Some(12));
    let hp_before = s.view(foe).hp;
    s.wait_for_damage_on(lina, foe, 1.s());
    assert!(hp_before - s.view(foe).hp >= 400);

    // L20R cooldown reduction + Linken's Sphere blocks Laguna Blade.
    s.hero(lina).talent("special_bonus_unique_lina_6").refresh();
    s.hero(foe).refresh().item(ItemId::LINKENS_SPHERE);
    let hp_linkens = s.view(foe).hp;
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(lina).ability_cooldown_remaining(Ab::LAGUNA_BLADE),
        30.s(),
        "L20R Laguna CD is 30s"
    );
    s.advance(0.5.s());
    assert_eq!(s.view(foe).hp, hp_linkens);
}

#[test]
fn slow_burn_dot_l25r_upgrade_and_l25l_crit_and_reset_hero() {
    let (mut s, [lina, foe]) = arena_facing([
        rad(
            HeroId::LINA,
            30,
            &[(Ab::DRAGON_SLAVE, 4), (Ab::LIGHT_STRIKE_ARRAY, 4)],
        )
        .talent(TalentSlot(6))
        .talent(TalentSlot(7))
        .held(),
        dire(HeroId::PUDGE, 400, 25, &[]).passive(),
    ]);

    let plain_atk = hit_dmg(&mut s, lina, lina, foe);

    // Dragon Slave applies L25R Slow Burn (5s burn) + enables L25L guaranteed 150% crit.
    let foe_pos = s.view(foe).pos;
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, foe_pos)
        .until_effect(foe, Ef::LINA_SLOW_BURN);
    assert!(hit_dmg(&mut s, lina, lina, foe) >= plain_atk * 140 / 100);

    let burn_dmg = s
        .measure(lina, |s| s.wait_effect_end(foe, Ef::LINA_SLOW_BURN))
        .damaged(foe)
        .by_ability(Ab::SLOW_BURN)
        .total();
    assert!(burn_dmg >= 80);

    // ResetHero cancels pending Light Strike Array delay cleanly.
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, foe_pos)
        .until_cast()
        .reset_hero();
    s.measure(lina, |s| s.advance(1.s()))
        .damaged(foe)
        .assert_none();
}

#[test]
fn lina_projected_view_slot_indices_learn_and_cast_laguna_blade() {
    let (mut s, [lina, foe]) = arena_facing([
        Seat::rad(HeroId::LINA).level(6),
        Seat::dire(HeroId::PUDGE).east(450),
    ]);
    s.hero(lina).learn_ability_order(Ab::LAGUNA_BLADE);
    assert_eq!(s.view(lina).ability_level(Ab::LAGUNA_BLADE), Some(1));
    let hp0 = s.view(foe).hp;
    s.hero(lina)
        .cast_on(Ab::LAGUNA_BLADE, foe)
        .until_damage_on(foe);
    assert!(s.view(foe).hp < hp0);
}

#[test]
fn laguna_blade_lotus_orb_reflects_once_and_supercharged_trims_on_expiry() {
    let (mut s, [lina, foe]) = lina_p(18, &[(Ab::FIERY_SOUL, 4), (Ab::LAGUNA_BLADE, 1)], 450);
    s.hero(lina).shard();
    s.hero(foe).level(18).item(ItemId::LOTUS_ORB);
    s.activate_lotus(foe);

    let reflected = s
        .hero(lina)
        .cast_on(Ab::LAGUNA_BLADE, foe)
        .until_hit_on(lina)
        .damage_on(lina);
    // Level 1 Laguna Blade is 360 magical, once through Lina’s resistance.
    assert_eq!(
        reflected,
        (360 * (10000 - s.view(lina).magic_resist_bp()) + 9999) / 10000
    );

    // Supercharged expires after 5s; Fiery Soul stacks trim from 12 back down to 7.
    s.wait_effect_end(lina, Ef::LINA_SUPER_CHARGED);
    assert_eq!(s.view(lina).effect_stacks(Ef::LINA_FIERY_SOUL), Some(7));
}

#[test]
fn slow_burn_stacks_independently_unbreakable_and_barrier_triggers_fiery_soul() {
    let (mut s, [lina, foe]) = lina_p(
        18,
        &[
            (Ab::DRAGON_SLAVE, 4),
            (Ab::FIERY_SOUL, 4),
            (Ab::LAGUNA_BLADE, 3),
        ],
        400,
    );
    s.hero(foe).level(25).item("item_pipe");

    // 1. Break Lina: Slow Burn is unbreakable and still applies on Laguna Blade.
    s.break_passives(lina, 4.s());
    s.hero(lina)
        .cast_on(Ab::LAGUNA_BLADE, foe)
        .until_effect(foe, Ef::LINA_SLOW_BURN);
    s.wait_status_end(lina, Sf::BROKEN);
    s.wait_effect_end(foe, Ef::LINA_SLOW_BURN);
    s.hero(lina).refresh();

    // 2. Two distinct spells stack Slow Burn independently, and Pipe barrier still triggers Fiery Soul.
    s.hero(lina)
        .cast_on(Ab::LAGUNA_BLADE, foe)
        .until_effect(foe, Ef::LINA_SLOW_BURN);
    let fs_before = s.view(lina).effect_stacks(Ef::LINA_FIERY_SOUL).unwrap_or(0);
    s.hero(foe).use_item("item_pipe").until_completed();
    let foe_pos = s.view(foe).pos;
    s.hero(lina).cast_on(Ab::DRAGON_SLAVE, foe_pos).until_cast();
    s.wait_until(2.s(), "2nd Slow Burn through Pipe", |s| {
        s.view(foe).effect_count(Ef::LINA_SLOW_BURN) == 2
    });
    assert!(s.view(lina).effect_stacks(Ef::LINA_FIERY_SOUL).unwrap_or(0) > fs_before);
}

#[test]
fn lina_slow_burn_survives_manta_style_basic_dispel() {
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::EffectId;
    use dotaoss_proto::HeroId;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [lina, axe]) = arena_all([
        Seat::rad(HeroId::LINA)
            .at(ARENA)
            .level(18)
            .max_abilities()
            .refresh(),
        Seat::dire(HeroId::AXE)
            .at(east(300))
            .level(18)
            .item("item_manta"),
    ]);
    let axe_pos = s.view(axe).pos;
    s.hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, axe_pos)
        .until_effect(axe, EffectId::LINA_SLOW_BURN);
    s.hero(axe).use_item("item_manta").until_cast_within(1.s());
    s.advance(250.ms());
    s.expect_effect(axe, EffectId::LINA_SLOW_BURN);
}
