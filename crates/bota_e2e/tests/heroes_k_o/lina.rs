//! Lina (`npc_dota_hero_lina`, Dota 7.42a) black-box causal E2E tests.

use bota_proto::{
    AbilityId, ControlKind, EffectId, HeroId, Inflictor, ItemId, StatusFlags, TalentSlot, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_duration_approx, ms, secs};

#[test]
fn lina_l1_stats_match_742a() {
    let (mut s, [lina, foe]) =
        TestServer::arena_duel_held(HeroId::LINA, bota_proto::HeroId::PUDGE, 400);
    let v = s.view(lina);
    assert_eq!(v.attributes.strength.to_int(), 21);
    assert_eq!(v.attributes.agility.to_int(), 21);
    assert_eq!(v.attributes.intelligence.to_int(), 28);
    assert_eq!(v.move_speed.to_int(), 290);
    assert_eq!(v.max_hp, 620);
    assert_eq!(v.max_mana, 411);
    assert_eq!(v.attack_range.to_int(), 670);
    // Slow Burn innate is active at L1: casting L1 Dragon Slave applies Slow Burn.
    s.hero(lina).learn(AbilityId::DRAGON_SLAVE, 1);
    let foe_pos = s.view(foe).pos;
    s.hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, foe_pos)
        .until_effect(foe, EffectId::LINA_SLOW_BURN);
}

#[test]
fn dragon_slave_hits_bkb_triggers_fiery_soul_slow_burn_and_l10l_cd() {
    let (mut s, [lina, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::DRAGON_SLAVE, 4)
                .learn(AbilityId::FIERY_SOUL, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[lina, foe], secs(20.0));
    s.hero(foe).spell_immune(secs(10.0));

    let hp0 = s.view(foe).hp;
    let foe_pos = s.view(foe).pos;
    s.hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, foe_pos)
        .until_damage_on(foe);
    assert!(s.view(foe).hp < hp0);
    assert!(s.view(lina).has_effect(EffectId::LINA_FIERY_SOUL));
    assert!(s.view(foe).has_effect(EffectId::LINA_SLOW_BURN));
    assert_duration_approx(
        s.view(lina)
            .ability_cooldown_remaining(AbilityId::DRAGON_SLAVE),
        secs(8.0),
        ms(300),
        "base L4 Dragon Slave CD is 8s",
    );

    // L10L (-3s Dragon Slave CD -> 5s).
    s.hero(lina).talent("special_bonus_unique_lina_1").refresh();
    s.hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, foe_pos)
        .until_cast();
    assert_duration_approx(
        s.view(lina)
            .ability_cooldown_remaining(AbilityId::DRAGON_SLAVE),
        secs(5.0),
        ms(100),
        "L10L Dragon Slave CD is 5s",
    );
}

#[test]
fn light_strike_array_delay_bkb_stun_and_talents() {
    let (mut s, [lina, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::LIGHT_STRIKE_ARRAY, 4)
                .learn(AbilityId::FIERY_SOUL, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[lina, foe], secs(20.0));

    // Without L10R (+100 cast range), casting at 760u forces Lina to walk closer; with L10R she casts in place.
    s.hero(lina).hold().at(ARENA_WEST);
    let far_pos = ARENA_WEST + Vec2::from_ints(760, 0);
    s.hero(lina).cast_on(AbilityId::LIGHT_STRIKE_ARRAY, far_pos);
    s.advance(ms(150));
    assert!(
        s.view(lina).pos.x > ARENA_WEST.x,
        "base 700 range requires walking to reach 760u"
    );
    s.hero(lina)
        .hold()
        .at(ARENA_WEST)
        .talent("special_bonus_unique_lina_4");
    s.hero(lina)
        .cast_on(AbilityId::LIGHT_STRIKE_ARRAY, far_pos)
        .until_cast();
    assert_eq!(
        s.view(lina).pos,
        ARENA_WEST,
        "L10R +100 range casts in place at 760u"
    );
    s.hero(lina).refresh();

    let foe_pos = s.view(foe).pos;
    let hp0 = s.view(foe).hp;
    s.hero(lina)
        .cast_on(AbilityId::LIGHT_STRIKE_ARRAY, foe_pos)
        .until_cast();
    // 0.5s delay after cast: not damaged yet after 150ms.
    s.advance(ms(150));
    assert_eq!(s.view(foe).hp, hp0);
    s.wait_for_damage_on(lina, foe, secs(1.0));
    assert!(s.view(foe).is_stunned());

    // BKB'd enemy takes Magical damage (with L15L +110 damage) without stun.
    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(3.0));
    s.hero(lina).talent(TalentSlot(2)).refresh();
    s.hero(foe).spell_immune(secs(10.0));
    let hp_bkb = s.view(foe).hp;
    s.hero(lina)
        .cast_on(AbilityId::LIGHT_STRIKE_ARRAY, foe_pos)
        .until_damage_on(foe);
    assert!(s.view(foe).hp < hp_bkb);
    assert!(!s.view(foe).is_stunned());
}

#[test]
fn fiery_soul_fractional_ms_break_and_l20l_talent() {
    let (mut s, [lina, foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .wtf(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::DRAGON_SLAVE, 4)
                .learn(AbilityId::FIERY_SOUL, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .level(25),
        ])
        .build();
    s.hold_and_disarm_all(&[lina, foe], secs(30.0));
    let base_as = s.view(lina).attack_speed;
    let base_ms = s.view(lina).move_speed.to_int();
    let foe_pos = s.view(foe).pos;

    // Build 7 max Fiery Soul stacks via Dragon Slave hits (L4: 28 AS * 7 = 196, 17.5% MS).
    for _ in 0..8 {
        s.hero(lina)
            .cast_on(AbilityId::DRAGON_SLAVE, foe_pos)
            .until_cast();
    }
    s.wait_until(secs(2.0), "7 Fiery Soul stacks", |s| {
        s.view(lina).effect_stacks(EffectId::LINA_FIERY_SOUL) == Some(7)
    });
    assert_eq!(s.view(lina).attack_speed, base_as + 196);
    assert!(s.view(lina).move_speed.to_int() >= base_ms + 50);

    // Break suppresses Fiery Soul bonuses (Silver Edge also caps MS at 200).
    s.apply_silver_edge_break(lina);
    assert_eq!(s.view(lina).attack_speed, base_as);
    assert!(s.view(lina).move_speed.to_int() <= base_ms);
    s.wait_for_status_end(lina, StatusFlags::BROKEN, secs(5.0));

    // L20L (+10 AS / +1% MS per stack -> 38 * 7 = 266 AS).
    s.hero(lina).talent("special_bonus_unique_lina_2");
    s.hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, foe_pos)
        .until_cast();
    assert_eq!(s.view(lina).attack_speed, base_as + 38 * 7);
}

#[test]
fn flame_cloak_scepter_grants_unobstructed_mr_spell_amp_and_no_fiery_soul() {
    let (mut s, [lina, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST)
                .level(12)
                .learn(AbilityId::DRAGON_SLAVE, 1)
                .learn(AbilityId::FIERY_SOUL, 4)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .level(15),
        ])
        .build();
    s.hold_and_disarm_all(&[lina, foe], secs(15.0));

    let mr0 = s.view(lina).magic_resist_bp();
    let m0 = s.checkpoint();
    let foe_pos = s.view(foe).pos;
    s.hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, foe_pos)
        .until_damage_on(foe);
    let base_dmg = s
        .events_for(lina)
        .since(m0)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::DRAGON_SLAVE))
        .total();

    s.wait_for_effect_end(lina, EffectId::LINA_FIERY_SOUL, secs(20.0));
    s.hero(lina).refresh();
    s.hero(lina)
        .cast(AbilityId::FLAME_CLOAK)
        .until_effect(lina, EffectId::LINA_FLAME_CLOAK);

    assert_duration_approx(
        s.view(lina)
            .effect_duration(EffectId::LINA_FLAME_CLOAK)
            .unwrap(),
        secs(8.0),
        ms(50),
        "Flame Cloak lasts 8s",
    );
    assert_eq!(
        s.view(lina).magic_resist_bp(),
        10_000 - (10_000 - mr0) * 60 / 100
    );
    assert!(
        !s.view(lina).has_effect(EffectId::LINA_FIERY_SOUL),
        "7.42a Flame Cloak must NOT grant Fiery Soul stacks"
    );
    // +30% spell amp increases Dragon Slave damage significantly.
    let m1 = s.checkpoint();
    let foe_pos = s.view(foe).pos;
    s.hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, foe_pos)
        .until_cast();
    s.wait_until(secs(2.0), "Flame Cloak Dragon Slave hits foe", |s| {
        s.events_for(lina)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::DRAGON_SLAVE))
            .any()
    });
    let amped_dmg = s
        .events_for(lina)
        .since(m1)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::DRAGON_SLAVE))
        .total();
    assert!(
        amped_dmg >= base_dmg * 125 / 100,
        "Flame Cloak +30% spell amp ({base_dmg} -> {amped_dmg})"
    );
}

#[test]
fn laguna_blade_delay_linkens_shard_supercharged_and_l20r_cd() {
    let (mut s, [lina, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::FIERY_SOUL, 4)
                .learn(AbilityId::LAGUNA_BLADE, 3)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(20),
        ])
        .build();
    s.hold_and_disarm_all(&[lina, foe], secs(20.0));

    // Cast once to observe base 50s CD, then L20R (-20s -> 30s) + Shard Supercharged (12 stacks).
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, foe)
        .until_cast();
    assert_duration_approx(
        s.view(lina)
            .ability_cooldown_remaining(AbilityId::LAGUNA_BLADE),
        secs(50.0),
        ms(150),
        "base L3 Laguna CD is 50s",
    );
    assert!(s.view(foe).has_effect(EffectId::LINA_LAGUNA_BLADE));
    assert!(s.view(lina).has_effect(EffectId::LINA_SUPER_CHARGED));
    assert_eq!(
        s.view(lina).effect_stacks(EffectId::LINA_FIERY_SOUL),
        Some(12)
    );
    let hp_before = s.view(foe).hp;
    s.wait_for_damage_on(lina, foe, secs(1.0));
    assert!(hp_before - s.view(foe).hp >= 400);

    // L20R cooldown reduction + Linken's Sphere blocks Laguna Blade.
    s.hero(lina).talent("special_bonus_unique_lina_6").refresh();
    s.hero(foe).refresh().item(ItemId::LINKENS_SPHERE);
    let hp_linkens = s.view(foe).hp;
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, foe)
        .until_cast();
    assert_duration_approx(
        s.view(lina)
            .ability_cooldown_remaining(AbilityId::LAGUNA_BLADE),
        secs(30.0),
        ms(150),
        "L20R Laguna CD is 30s",
    );
    s.advance(secs(0.5));
    assert_eq!(s.view(foe).hp, hp_linkens);
}

#[test]
fn slow_burn_dot_l25r_upgrade_and_l25l_crit_and_reset_hero() {
    let (mut s, [lina, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST)
                .level(30)
                .learn(AbilityId::DRAGON_SLAVE, 4)
                .learn(AbilityId::LIGHT_STRIKE_ARRAY, 4)
                .talent(TalentSlot(6))
                .talent(TalentSlot(7)),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .level(25),
        ])
        .build();
    s.hold_all(&[lina, foe]);
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));

    // Measure plain hit damage before Slow Burn.
    let m_plain = s.checkpoint();
    s.hero(lina).attack(foe).until_hit();
    s.hero(lina).stop();
    let plain_atk = s
        .events_for(lina)
        .since(m_plain)
        .damaged(foe)
        .by_attack()
        .total();

    // Dragon Slave applies L25R Slow Burn (5s burn) + enables L25L guaranteed 150% crit.
    let foe_pos = s.view(foe).pos;
    s.hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, foe_pos)
        .until_effect(foe, EffectId::LINA_SLOW_BURN);
    let m_crit = s.checkpoint();
    s.hero(lina).attack(foe).until_hit();
    s.hero(lina).stop();
    let crit_atk = s
        .events_for(lina)
        .since(m_crit)
        .damaged(foe)
        .by_attack()
        .total();
    assert!(
        crit_atk >= plain_atk * 140 / 100,
        "L25L 150% crit against Slow Burned target ({plain_atk} -> {crit_atk})"
    );

    let burn_mark = s.checkpoint();
    s.wait_for_effect_end(foe, EffectId::LINA_SLOW_BURN, secs(6.0));
    assert!(
        s.events_for(lina)
            .since(burn_mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::SLOW_BURN))
            .total()
            >= 80
    );

    // ResetHero cancels pending Light Strike Array delay cleanly.
    s.hero(lina)
        .cast_on(AbilityId::LIGHT_STRIKE_ARRAY, foe_pos)
        .until_cast();
    s.hero(lina).reset_hero();
    let after_reset = s.checkpoint();
    s.advance(secs(1.0));
    s.events_for(lina)
        .since(after_reset)
        .damaged(foe)
        .assert_none();
}

#[test]
fn lina_projected_view_slot_indices_learn_and_cast_laguna_blade() {
    let (mut s, [lina, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST).level(6),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(450, 0)),
        ])
        .build();
    s.hero(lina).learn_ability_order(AbilityId::LAGUNA_BLADE);
    assert_eq!(s.view(lina).ability_level(AbilityId::LAGUNA_BLADE), Some(1));
    let hp0 = s.view(foe).hp;
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, foe)
        .until_damage_on(foe);
    assert!(s.view(foe).hp < hp0);
}

#[test]
fn laguna_blade_lotus_orb_reflects_once_and_supercharged_trims_on_expiry() {
    let (mut s, [lina, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::FIERY_SOUL, 4)
                .learn(AbilityId::LAGUNA_BLADE, 1)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(450, 0))
                .level(18)
                .item(ItemId::LOTUS_ORB),
        ])
        .build();
    s.hold_and_disarm_all(&[lina, foe], secs(20.0));
    s.hero(foe)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_completed();

    let mark = s.checkpoint();
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, foe)
        .until_cast();
    s.wait_for_damage_on(lina, lina, secs(1.0));
    let reflected = s.events_for(lina).since(mark).damaged(lina).total();
    assert!(
        (200..=350).contains(&reflected),
        "Lotus Orb reflects L1 Laguna Blade once (~270), got {reflected}"
    );

    // Supercharged expires after 5s; Fiery Soul stacks trim from 12 back down to 7.
    s.wait_for_effect_end(lina, EffectId::LINA_SUPER_CHARGED, secs(6.0));
    assert_eq!(
        s.view(lina).effect_stacks(EffectId::LINA_FIERY_SOUL),
        Some(7)
    );
}

#[test]
fn slow_burn_stacks_independently_unbreakable_and_barrier_triggers_fiery_soul() {
    let (mut s, [lina, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::DRAGON_SLAVE, 4)
                .learn(AbilityId::FIERY_SOUL, 4)
                .learn(AbilityId::LAGUNA_BLADE, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .level(25)
                .item("item_pipe"),
        ])
        .build();
    s.hold_and_disarm_all(&[lina, foe], secs(20.0));

    // 1. Break Lina: Slow Burn is unbreakable and still applies on Laguna Blade.
    s.apply_silver_edge_break(lina);
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, foe)
        .until_effect(foe, EffectId::LINA_SLOW_BURN);
    s.wait_for_status_end(lina, StatusFlags::BROKEN, secs(5.0));
    s.wait_for_effect_end(foe, EffectId::LINA_SLOW_BURN, secs(4.0));
    s.hero(lina).refresh();

    // 2. Two distinct spells stack Slow Burn independently, and Pipe barrier still triggers Fiery Soul!
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, foe)
        .until_effect(foe, EffectId::LINA_SLOW_BURN);
    let fs_before = s
        .view(lina)
        .effect_stacks(EffectId::LINA_FIERY_SOUL)
        .unwrap_or(0);
    s.hero(foe).use_item("item_pipe").until_completed();
    let foe_pos = s.view(foe).pos;
    s.hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, foe_pos)
        .until_cast();
    s.wait_until(
        secs(2.0),
        "Dragon Slave through Pipe adds 2nd Slow Burn + Fiery Soul stack",
        |s| s.view(foe).effect_count(EffectId::LINA_SLOW_BURN) == 2,
    );
    assert!(
        s.view(lina)
            .effect_stacks(EffectId::LINA_FIERY_SOUL)
            .unwrap_or(0)
            > fs_before
    );
}
