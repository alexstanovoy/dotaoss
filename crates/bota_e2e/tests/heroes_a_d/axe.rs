//! End-to-end causal tests for Axe.

use bota_core::{Talent, rules};
use bota_proto::{
    AbilityId as Ab, CreepTier, DamageKind, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId,
    RejectReason, StatusFlags, Team, UnitKind,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, east, ms, offset, secs};

#[test]
fn axe_base_stats_one_man_army_solo_linger_illusions_break_and_armor_feed() {
    let (mut s, [axe, _foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 1200)),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, 1400)),
        ])
        .build();

    let s1 = s.view(axe);
    let expected_armor = bota_core::agility_armor(s1.attributes);
    let expected_str = Fixed::from_int(25) + bota_core::one_man_army_strength(expected_armor);
    assert_eq!(s1.armor, expected_armor);
    assert_eq!(s1.attributes.strength, expected_str);

    // Allied illusions within 700u do NOT cancel One Man Army while the real ally is far away.
    s.hero(ally)
        .at(east(ARENA_WEST, 200))
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA);
    s.wait_until(secs(1.0), "Sven Manta illusions spawn", |s| {
        !s.illusions_of(ally).is_empty()
    });
    s.hero(ally).at(east(ARENA_WEST, 1400)).stop();
    for illu in s.illusions_of(ally) {
        s.unit(illu).at(east(ARENA_WEST, 200)).hold();
    }
    s.advance(secs(3.5));
    assert_eq!(
        s.view(axe).attributes.strength,
        expected_str,
        "allied illusion must not cancel One Man Army"
    );

    // Real allied hero within 700u: lingers 3.0s (half bonus at 1.5s, 0 after 3.0s).
    s.hero(ally).at(east(ARENA_WEST, 200)).hold();
    s.advance(secs(1.5));
    let half_expected =
        Fixed::from_int(25) + (expected_str - Fixed::from_int(25)) * Fixed::from_ratio(1, 2);
    assert!(
        (s.view(axe).attributes.strength - half_expected).abs() <= Fixed::from_ratio(1, 8),
        "half bonus expected around 1.5s, got {}",
        s.view(axe).attributes.strength
    );
    s.advance(secs(1.7));
    assert_eq!(
        s.view(axe).attributes.strength,
        Fixed::from_int(25),
        "dropped after 3.0s linger"
    );

    // Ally leaves 700u range -> refreshes immediately.
    s.hero(ally).at(east(ARENA_WEST, 900)).hold();
    s.advance(ms(100));
    assert_eq!(
        s.view(axe).attributes.strength,
        expected_str,
        "refreshed immediately when ally left 700u"
    );

    // Berserker's Call bonus armor (+15 at L4) feeds into One Man Army (+7.5 STR) + HP regen.
    s.hero(axe).level(7).learn(Ab::BERSERKERS_CALL, 4);
    let base_l7 = s.view(axe);
    let (base_armor, base_str, base_regen) =
        (base_l7.armor, base_l7.attributes.strength, base_l7.hp_regen);
    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    let called = s.view(axe);
    assert_eq!(called.armor, base_armor + Fixed::from_int(15));
    assert_eq!(
        called.attributes.strength,
        base_str + Fixed::from_ratio(15, 2)
    );
    let expected_regen_delta = (rules::HP_REGEN_PER_STRENGTH * called.attributes.strength
        - rules::HP_REGEN_PER_STRENGTH * base_str)
        * Fixed::from_int(rules::TICKS_PER_SECOND as i32);
    assert!(
        (called.hp_regen - base_regen - expected_regen_delta).abs() <= Fixed::from_ratio(1, 50),
        "regen_delta={}, expected={expected_regen_delta}",
        called.hp_regen - base_regen
    );

    // Wait for Call to expire, then Break disables One Man Army.
    s.wait_until(secs(4.0), "Call armor ends", |s| {
        s.view(axe).armor == base_armor
    });
    let pre_break = s.view(axe);
    let (pre_armor, pre_str) = (pre_break.armor, pre_break.attributes.strength);
    s.apply_silver_edge_break(axe);
    assert_eq!(
        s.view(axe).attributes.strength,
        pre_str - bota_core::one_man_army_strength(pre_armor)
    );

    // L20R +15 STR talent adds +15 STR cleanly.
    s.hero(axe).level(20);
    let before_talent = s.view(axe).attributes.strength;
    s.hero(axe).talent(Talent::Strength15);
    assert_eq!(
        s.view(axe).attributes.strength,
        before_talent + Fixed::from_int(15)
    );
}

#[test]
fn berserkers_call_taunt_blocks_orders_pierces_immunity_ends_on_death_and_shard() {
    let (mut s, [axe, foe]) = TestServer::arena_duel_at(HeroId::AXE, HeroId::PUDGE, 250);
    s.hero(axe)
        .level(15)
        .learn(Ab::BERSERKERS_CALL, 4)
        .talent(Talent::BerserkersCallArmor)
        .shard();
    s.hero(foe)
        .level(7)
        .learn(Ab::MEAT_HOOK, 4)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    assert!(s.view(foe).is_debuff_immune());

    let armor_before = s.view(axe).armor;
    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();

    assert!(
        s.view(foe).is_taunted(),
        "Call taunts through debuff immunity"
    );
    assert_eq!(s.view(axe).armor, armor_before + Fixed::from_int(25));
    assert!(
        !s.view(foe).has_effect(Ef::BATTLE_HUNGER),
        "Shard must not apply Battle Hunger when unlearned"
    );

    // Manual orders and casts are rejected while taunted.
    s.hero(foe)
        .try_move_to(east(ARENA_WEST, 1500))
        .expect_rejected(RejectReason::Disabled);
    s.hero(foe)
        .try_cast_on(Ab::MEAT_HOOK, ARENA_WEST)
        .expect_rejected(RejectReason::Disabled);

    // Taunted foe walks in and attacks Axe.
    let mark = s.checkpoint();
    s.wait_until(secs(2.0), "taunted foe attacks Axe", |s| {
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by_source_seat(foe)
            .total()
            > 0
    });

    // Taunt ends immediately if Axe dies.
    s.hero(axe).suicide();
    s.wait_for_death(axe, secs(1.0));
    assert!(!s.view(foe).is_taunted(), "taunt ends when Axe dies");
}

#[test]
fn berserkers_call_radius_talent_aoe_bonus_and_shard_battle_hunger() {
    let (mut s, [axe, foe]) = TestServer::arena_duel_at(HeroId::AXE, HeroId::PUDGE, 360);
    s.hero(axe)
        .level(25)
        .learn(Ab::BERSERKERS_CALL, 4)
        .learn(Ab::BATTLE_HUNGER, 2)
        .shard();
    s.hero(foe).hold();

    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    assert!(
        !s.view(foe).is_taunted(),
        "360u is outside base 315u radius"
    );

    s.hero(axe)
        .refresh_hero(true, false)
        .talent(Talent::BerserkersCallRadius)
        .cast(Ab::BERSERKERS_CALL)
        .until_cast();
    assert!(s.view(foe).is_taunted(), "L25 +70 radius hits at 360u");
    assert!(
        s.view(foe).has_effect(Ef::BATTLE_HUNGER),
        "Shard applied L2 Battle Hunger to taunted enemy"
    );
    let mark = s.checkpoint();
    s.advance(secs(0.65));
    assert_eq!(
        s.events_for(axe)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::BATTLE_HUNGER))
            .amounts(),
        [8],
        "L2 Shard Battle Hunger deals 8 pure per 0.5s tick"
    );
}

#[test]
fn battle_hunger_tick_timing_pure_dps_facing_slow_kill_removal_dispel_l10_and_shard() {
    let (mut s, [axe, foe]) = TestServer::arena_duel_at(HeroId::AXE, HeroId::PUDGE, 500);
    s.hero(axe).level(15).learn(Ab::BATTLE_HUNGER, 1);
    s.hero(foe).hold();

    // Face foe toward Axe: no slow!
    s.hero(foe).move_to(east(ARENA_WEST, 460));
    s.advance(ms(150));
    s.hero(foe).hold();
    let ms_normal = s.view(foe).move_speed;

    let mark = s.checkpoint();
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, foe).until_cast();
    s.wait_for_effect(foe, Ef::BATTLE_HUNGER, secs(1.0));
    assert_eq!(
        s.view(foe).move_speed,
        ms_normal,
        "no slow while facing toward Axe"
    );

    // First pure tick fires at +0.5s for 6 pure damage (L1 12 DPS / 2).
    s.wait_until(secs(1.0), "first Battle Hunger tick", |s| {
        !s.events_for(axe)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::BATTLE_HUNGER))
            .amounts()
            .is_empty()
    });
    assert_eq!(
        s.events_for(axe)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::BATTLE_HUNGER))
            .amounts()[0],
        6
    );

    // Turn foe away from Axe: 16% slow applies!
    s.hero(foe).move_to(east(ARENA_WEST, 1100));
    s.advance(ms(300));
    s.hero(foe).hold();
    assert!(
        s.view(foe).move_speed < ms_normal,
        "16% slow must apply when facing away from Axe"
    );

    // L10L +8% MS per active affected unit.
    let axe_ms_base = s.view(axe).move_speed;
    s.hero(axe).talent(Talent::BattleHungerMoveSpeed);
    s.advance(ms(100));
    assert!(s.view(axe).move_speed > axe_ms_base);

    // Killing ANY unit immediately removes Battle Hunger and drops Axe's L10 MS buff.
    let creep = s.spawn_demo_lane_creep(
        axe,
        Team::Radiant,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(s.view(foe).pos, 80),
    );
    s.unit(creep).damage(500, DamageKind::Pure);
    s.hero(foe).attack(creep);
    s.wait_for_effect_end(foe, Ef::BATTLE_HUNGER, secs(2.0));
    assert_eq!(s.view(axe).move_speed, axe_ms_base);

    // Non-Shard recasting refreshes (1 instance); Shard stacks independently (2 instances); basic dispellable.
    s.wtf(true);
    s.hero(axe)
        .learn(Ab::BATTLE_HUNGER, 3)
        .talent(Talent::BattleHungerDps);
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, foe).until_cast();
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, foe).until_cast();
    let m1 = s.checkpoint();
    s.advance(secs(0.6));
    let single_ticks = s
        .events_for(axe)
        .since(m1)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::BATTLE_HUNGER))
        .amounts();
    assert_eq!(single_ticks.len(), 1, "without Shard, recast refreshes");

    s.hero(axe).shard();
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, foe).until_cast();
    let m2 = s.checkpoint();
    s.advance(secs(0.6));
    let stacked_ticks = s
        .events_for(axe)
        .since(m2)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::BATTLE_HUNGER))
        .amounts();
    assert!(
        stacked_ticks.len() >= 2,
        "with Shard, Battle Hunger stacks independently: {stacked_ticks:?}"
    );

    // Basic dispel removes Battle Hunger.
    s.hero(foe)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe);
    s.wait_for_effect_end(foe, Ef::BATTLE_HUNGER, secs(1.0));
}

#[test]
fn counter_helix_counts_an_attack_that_misses_axe_and_spins_on_it() {
    let (mut s, [axe, foe, tinker]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 130)),
            SeatSpec::radiant(HeroId::TINKER).at(offset(ARENA_WEST, 0, 350)),
        ])
        .build();
    s.hero(axe).level(20).learn(Ab::COUNTER_HELIX, 4).hold();
    s.hero(tinker).level(7).learn(Ab::LASER, 4).hold();
    s.hero(foe)
        .item(ItemId::HEART)
        .item("item_hyperstone")
        .attack(axe);

    // Wait for exactly 3 attacks to increment Counter Helix to 3.
    s.wait_until(secs(6.0), "Counter Helix reaches 3 stacks", |s| {
        s.view(axe).effect_stacks(Ef::COUNTER_HELIX) == Some(3)
    });
    s.hero(foe).hold();

    // 100% blind foe with Tinker Laser, then let foe throw its 4th attack (misses Axe, still spins 160 pure!).
    s.hero(tinker).cast_on(Ab::LASER, foe).until_cast();
    s.hero(tinker).hold();
    s.wait_for_effect(foe, Ef::TINKER_LASER_BLIND, secs(1.0));
    let mark = s.checkpoint();
    s.hero(foe).attack(axe);
    s.wait_until(secs(3.0), "missed 4th attack spins Counter Helix", |s| {
        !s.events_for(axe)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::COUNTER_HELIX))
            .amounts()
            .is_empty()
    });
    assert_eq!(
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by_source_seat(foe)
            .total(),
        0,
        "4th attack missed Axe"
    );
    assert_eq!(
        s.events_for(axe)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::COUNTER_HELIX))
            .amounts(),
        [160]
    );
    assert_eq!(s.view(axe).effect_stacks(Ef::COUNTER_HELIX).unwrap_or(0), 0);
}

#[test]
fn axes_own_missed_attacks_count_nothing_even_with_scepter() {
    let (mut s, [axe, foe, tinker]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 400)),
            SeatSpec::dire(HeroId::TINKER).at(offset(ARENA_WEST, 0, 350)),
        ])
        .build();
    s.hero(axe).hold();
    s.hero(foe).hold();
    s.hero(tinker).hold();
    s.hero(axe)
        .control(foe, bota_proto::ControlKind::Disarm, secs(20.0));
    s.hero(axe)
        .control(tinker, bota_proto::ControlKind::Disarm, secs(20.0));
    s.hero(axe)
        .level(20)
        .learn(Ab::COUNTER_HELIX, 4)
        .scepter()
        .item("item_hyperstone")
        .item("item_hyperstone")
        .hold();
    s.hero(tinker)
        .level(7)
        .learn(Ab::LASER, 4)
        .cast_on(Ab::LASER, axe)
        .until_cast();
    s.hero(tinker).hold();
    s.wait_for_effect(axe, Ef::TINKER_LASER_BLIND, secs(1.0));
    s.hero(foe).at(east(ARENA_WEST, 130)).hold();

    let mark = s.checkpoint();
    s.hero(axe).attack(foe);
    s.advance(secs(2.5));
    assert!(s.view(axe).has_effect(Ef::TINKER_LASER_BLIND));
    assert_eq!(s.view(axe).effect_stacks(Ef::COUNTER_HELIX).unwrap_or(0), 0);
    assert_eq!(
        s.events_for(axe)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::COUNTER_HELIX))
            .total(),
        0,
        "Scepter counts Axe's landed attacks only"
    );
}

#[test]
fn counter_helix_deterministic_counter_vanguard_block_cd_break_and_scepter() {
    let (mut s, [axe, foe, _breaker]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 130)),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 1000)),
        ])
        .build();
    s.hero(axe)
        .level(20)
        .learn(Ab::COUNTER_HELIX, 4)
        .talent(Talent::CounterHelixDamage)
        .item(ItemId::VANGUARD)
        .hold();
    s.hero(foe)
        .item("item_black_king_bar")
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item("item_hyperstone")
        .use_item("item_black_king_bar");

    // 3 attacks do not trigger; 4th triggers 200 Pure through Spell Immunity even with Vanguard block.
    let mark = s.checkpoint();
    s.hero(foe).attack(axe);
    s.wait_until(secs(5.0), "3rd attack hits Axe", |s| {
        s.view(axe).effect_stacks(Ef::COUNTER_HELIX) == Some(3)
    });
    assert_eq!(
        s.events_for(axe)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::COUNTER_HELIX))
            .total(),
        0
    );
    s.wait_until(secs(3.0), "4th attack spins 200 Pure", |s| {
        !s.events_for(axe)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::COUNTER_HELIX))
            .amounts()
            .is_empty()
    });
    assert_eq!(
        s.events_for(axe)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::COUNTER_HELIX))
            .amounts(),
        [200]
    );
    s.hero(foe).hold();

    // Break disables Counter Helix.
    s.apply_silver_edge_break(axe);
    let break_mark = s.checkpoint();
    s.hero(foe).attack(axe);
    s.advance(secs(3.2));
    assert_eq!(
        s.events_for(axe)
            .since(break_mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::COUNTER_HELIX))
            .total(),
        0,
        "Break disables Counter Helix"
    );
    s.hero(foe).hold();
    s.wait_for_status_end(axe, StatusFlags::BROKEN, secs(4.0));

    // Scepter removes internal CD and Axe's own attacks advance the counter; debuff caps at 5 stacks
    // without lowering displayed attack_damage.
    let foe_dmg_before = s.view(foe).attack_damage;
    s.hero(axe)
        .scepter()
        .item("item_moon_shard")
        .item("item_hyperstone")
        .item("item_hyperstone")
        .attack(foe);
    s.wait_until(secs(10.0), "Scepter debuff reaches 5 stacks", |s| {
        s.view(foe)
            .effect_stacks(Ef::COUNTER_HELIX_DAMAGE_REDUCTION)
            == Some(5)
    });
    s.advance(secs(2.0));
    assert_eq!(
        s.view(foe)
            .effect_stacks(Ef::COUNTER_HELIX_DAMAGE_REDUCTION),
        Some(5),
        "Scepter debuff caps at 5 stacks"
    );
    assert_eq!(s.view(foe).attack_damage, foe_dmg_before);
}

#[test]
fn counter_helix_scepter_reduces_only_physical_damage_to_axe_after_block() {
    let (mut s, [axe, bb, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::BRISTLEBACK).at(east(ARENA_WEST, 130)),
            SeatSpec::radiant(HeroId::LION).at(east(ARENA_WEST, 260)),
        ])
        .build();
    s.hero(axe)
        .level(20)
        .learn(Ab::COUNTER_HELIX, 4)
        .scepter()
        .item(ItemId::VANGUARD)
        .item("item_moon_shard")
        .item("item_hyperstone");
    s.hero(bb)
        .level(15)
        .learn(Ab::QUILL_SPRAY, 4)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::DAGON)
        .item("item_relic")
        .hold();
    s.hero(ally)
        .level(20)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .hold();

    // Baseline physical auto-attack, physical spell (Quill Spray), and magical item (Dagon) on Axe.
    // Face Bristleback toward Axe before each Quill Spray so Bristleback's Prickly rear amp is consistently off.
    s.hero(bb).face_toward(axe);
    let m0 = s.checkpoint();
    s.hero(bb).cast(Ab::QUILL_SPRAY).until_cast();
    let quill_base = s
        .events_for(axe)
        .since(m0)
        .damaged(axe)
        .by(Inflictor::Ability(Ab::QUILL_SPRAY))
        .total();
    let m1 = s.checkpoint();
    s.hero(bb).use_item_on(ItemId::DAGON, axe);
    s.wait_until(secs(1.0), "baseline Dagon hits Axe", |s| {
        s.events_for(axe)
            .since(m1)
            .damaged(axe)
            .by(Inflictor::Item(ItemId::DAGON))
            .total()
            > 0
    });
    let dagon_base = s
        .events_for(axe)
        .since(m1)
        .damaged(axe)
        .by(Inflictor::Item(ItemId::DAGON))
        .total();
    let m2 = s.checkpoint();
    s.hero(bb).attack(axe);
    s.wait_until(secs(2.0), "baseline attack hits Axe", |s| {
        s.events_for(axe)
            .since(m2)
            .damaged(axe)
            .by_source_seat(bb)
            .by_attack()
            .total()
            > 0
    });
    let atk_axe_base = s
        .events_for(axe)
        .since(m2)
        .damaged(axe)
        .by_source_seat(bb)
        .by_attack()
        .amounts()[0];
    let m3 = s.checkpoint();
    s.hero(bb).attack(ally);
    s.wait_until(secs(2.0), "baseline attack hits ally", |s| {
        s.events_for(ally)
            .since(m3)
            .damaged(ally)
            .by_source_seat(bb)
            .by_attack()
            .total()
            > 0
    });
    let atk_ally_base = s
        .events_for(ally)
        .since(m3)
        .damaged(ally)
        .by_source_seat(bb)
        .by_attack()
        .amounts()[0];
    s.hero(bb).hold();

    // Wait for Quill stacks on Axe to wear off, then build 5 Scepter Counter Helix stacks on Bristleback.
    // Park ally out of Quill Spray range while stacking so Lion stays healthy.
    s.hero(ally).at(east(ARENA_WEST, 900)).hold();
    s.wait_for_effect_end(axe, Ef::BRISTLEBACK_QUILL_SPRAY, secs(16.0));
    s.hero(axe).set_pools(100, 100).attack(bb);
    s.wait_until(
        secs(10.0),
        "5 Scepter Counter Helix stacks on Bristleback",
        |s| s.view(bb).effect_stacks(Ef::COUNTER_HELIX_DAMAGE_REDUCTION) == Some(5),
    );
    s.hero(axe).hold();
    s.hero(bb).refresh_hero(true, true);

    // 1. Auto-attack against Axe is reduced heavily (5 * 12% = 60% after block).
    let ma = s.checkpoint();
    s.hero(bb).attack(axe);
    s.wait_until(secs(2.0), "reduced attack hits Axe", |s| {
        s.events_for(axe)
            .since(ma)
            .damaged(axe)
            .by_source_seat(bb)
            .by_attack()
            .total()
            > 0
    });
    let atk_axe_debuffed = s
        .events_for(axe)
        .since(ma)
        .damaged(axe)
        .by_source_seat(bb)
        .by_attack()
        .amounts()[0];
    assert!(
        atk_axe_debuffed * 2 < atk_axe_base,
        "Scepter debuff must strongly reduce physical attack on Axe: base={atk_axe_base}, debuffed={atk_axe_debuffed}"
    );
    s.hero(bb).hold();

    // 2. Physical SPELL (Quill Spray) against Axe is NOT reduced.
    s.hero(bb).face_toward(axe);
    let mq = s.checkpoint();
    s.hero(bb).cast(Ab::QUILL_SPRAY).until_cast();
    assert_eq!(
        s.events_for(axe)
            .since(mq)
            .damaged(axe)
            .by(Inflictor::Ability(Ab::QUILL_SPRAY))
            .total(),
        quill_base,
        "Scepter Counter Helix does not reduce physical spell damage"
    );

    // 3. Magical damage (Dagon) against Axe is NOT reduced.
    let md = s.checkpoint();
    s.hero(bb).use_item_on(ItemId::DAGON, axe);
    s.wait_until(secs(1.0), "Dagon hits Axe", |s| {
        s.events_for(axe)
            .since(md)
            .damaged(axe)
            .by(Inflictor::Item(ItemId::DAGON))
            .total()
            > 0
    });
    assert_eq!(
        s.events_for(axe)
            .since(md)
            .damaged(axe)
            .by(Inflictor::Item(ItemId::DAGON))
            .total(),
        dagon_base
    );

    // 4. Physical attack against ally Lion is NOT reduced.
    s.hero(ally)
        .at(east(ARENA_WEST, 260))
        .set_pools(100, 100)
        .hold();
    let ml = s.checkpoint();
    s.hero(bb).attack(ally);
    s.wait_until(secs(2.0), "attack hits ally", |s| {
        s.events_for(ally)
            .since(ml)
            .damaged(ally)
            .by_source_seat(bb)
            .by_attack()
            .total()
            > 0
    });
    let atk_ally_debuffed = s
        .events_for(ally)
        .since(ml)
        .damaged(ally)
        .by_source_seat(bb)
        .by_attack()
        .amounts()[0];
    assert!(
        (atk_ally_debuffed - atk_ally_base).abs() <= 15,
        "ally damage unreduced: base={atk_ally_base}, debuffed={atk_ally_debuffed}"
    );
}

#[test]
fn culling_blade_threshold_kill_reset_boost_permanent_armor_and_non_hero_cases() {
    let (mut s, [axe, foe, ally, dazzle]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 120)),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, 400)),
            SeatSpec::dire(HeroId::DAZZLE).at(offset(ARENA_WEST, 120, 300)),
        ])
        .build();

    s.hero(axe)
        .level(10)
        .learn(Ab::CULLING_BLADE, 1)
        .talent(Talent::CullingBladeBoostDuration);
    s.hero(dazzle).level(7).learn(Ab::SHALLOW_GRAVE, 4);

    // Above threshold (400 > 275): deals 275 Pure, NO kill, NO reset, NO boost.
    s.set_hp(foe, 400);
    s.hero(axe).cast_on(Ab::CULLING_BLADE, foe).until_cast();
    assert!(s.is_alive(foe));
    assert!(!s.view(axe).ability_ready(Ab::CULLING_BLADE));
    assert!(!s.view(ally).has_effect(Ef::CULLING_BLADE_BOOST));

    // Exact threshold (275 HP) WITH Shallow Grave active: pierces lethal prevention, resets CD, grants boost + permanent armor!
    s.hero(axe).refresh_hero(true, true);
    s.set_hp(foe, 275);
    s.hero(dazzle).cast_on(Ab::SHALLOW_GRAVE, foe).until_cast();
    let ally_armor_before = s.view(ally).armor;
    let axe_armor_before = s.view(axe).armor;
    s.hero(axe).cast_on(Ab::CULLING_BLADE, foe).until_cast();
    assert!(
        !s.is_alive(foe),
        "HP <= threshold executes through Shallow Grave"
    );
    assert!(
        s.view(axe).ability_ready(Ab::CULLING_BLADE),
        "enemy hero kill resets Culling Blade cooldown"
    );
    assert!(s.view(ally).has_effect(Ef::CULLING_BLADE_BOOST));
    assert_eq!(s.view(ally).armor, ally_armor_before + Fixed::from_int(10));
    let boost_dur = s.ticks_to_dur(
        s.view(ally)
            .effect(Ef::CULLING_BLADE_BOOST)
            .expect("boost")
            .ticks_total
            .expect("timed"),
    );
    assert!(
        boost_dur >= secs(8.9) && boost_dur <= secs(9.1),
        "L10R extends boost to 9s, got {boost_dur:?}"
    );

    // Basic dispel removes Culling Blade boost on ally and Axe (via enemy Eul/Oracle or self Lotus? Boost is a buff, so enemy Nullifier/Eul's dispels it; let's check Axe permanent armor after boost expires or via enemy Oracle Fortune's End!).
    s.hero(dazzle)
        .item(ItemId::CYCLONE)
        .use_item_on(ItemId::CYCLONE, ally);
    s.wait_for_effect_end(ally, Ef::CULLING_BLADE_BOOST, secs(1.0));
    s.hero(dazzle)
        .refresh_hero(true, false)
        .use_item_on(ItemId::CYCLONE, axe);
    s.wait_for_effect_end(axe, Ef::CULLING_BLADE_BOOST, secs(1.0));
    s.wait_for_effect_end(axe, Ef::CYCLONE, secs(3.5));

    // Permanent armor stack: +1 at L1, retroactively updates to +2 at L3.
    assert_eq!(s.view(axe).armor, axe_armor_before + Fixed::from_int(1));
    s.hero(axe).level(18).learn(Ab::CULLING_BLADE, 2);
    assert_eq!(
        s.view(axe).effect_stacks(Ef::CULLING_BLADE_PERMANENT),
        Some(1)
    );
    assert_eq!(
        bota_core::culling_blade_armor_bonus(1, 2),
        Fixed::from_int(2)
    );

    // Creep kill does NOT reset CD or grant permanent stack.
    let creep = s.spawn_demo_lane_creep(
        axe,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 120),
    );
    s.unit(creep).damage(460, DamageKind::Pure);
    s.hero(axe).cast_on(Ab::CULLING_BLADE, creep).until_cast();
    assert!(s.try_unit_view(creep).is_none());
    assert!(!s.view(axe).ability_ready(Ab::CULLING_BLADE));
    assert_eq!(
        s.view(axe).effect_stacks(Ef::CULLING_BLADE_PERMANENT),
        Some(1)
    );

    // Effect persistence rules through death.
    assert!(
        !bota_core::effect_def(Ef::ONE_MAN_ARMY)
            .unwrap()
            .kept_through_death
    );
    assert!(
        bota_core::effect_def(Ef::BATTLE_HUNGER_SELF_MOVESPEED)
            .unwrap()
            .kept_through_death
    );

    // L25L +150 threshold (475 + 150 = 625) executes a 600 HP enemy hero.
    s.hero(axe)
        .level(25)
        .talent(Talent::CullingBladeDamage)
        .refresh_hero(true, true);
    s.hero(dazzle).at(east(ARENA_WEST, 120));
    s.set_hp(dazzle, 600);
    s.hero(axe).cast_on(Ab::CULLING_BLADE, dazzle).until_cast();
    assert!(
        !s.is_alive(dazzle),
        "L25 +150 threshold executes 600 HP hero"
    );
}

#[test]
fn culling_blade_against_aegis_reincarnation_does_not_reset_or_grant_stack() {
    let (mut s, [axe, foe]) = TestServer::arena_duel_at(HeroId::AXE, HeroId::PUDGE, 120);
    s.hero(axe).level(6).learn(Ab::CULLING_BLADE, 1);
    s.hero(foe).item(ItemId::AEGIS);
    s.set_hp(foe, 200);

    s.hero(axe).cast_on(Ab::CULLING_BLADE, foe).until_cast();
    assert!(s.player(foe).is_reincarnating());
    assert!(!s.view(axe).ability_ready(Ab::CULLING_BLADE));
    assert!(!s.view(axe).has_effect(Ef::CULLING_BLADE_BOOST));
    assert_eq!(
        s.view(axe)
            .effect_stacks(Ef::CULLING_BLADE_PERMANENT)
            .unwrap_or(0),
        0
    );
}

#[test]
fn culling_blade_starts_full_cooldown_at_cast_commit() {
    let (mut s, [axe, foe]) = TestServer::arena_duel_at(HeroId::AXE, HeroId::PUDGE, 150);
    s.hero(axe).level(6).learn(Ab::CULLING_BLADE, 1);
    s.hero(axe).cast_on(Ab::CULLING_BLADE, foe).until_cast();
    let cd = s.ticks_to_dur(s.view(axe).ability(Ab::CULLING_BLADE).cooldown_left);
    assert!(
        cd >= secs(79.5) && cd <= secs(80.0),
        "rank-1 Culling Blade starts full 80s cooldown at commit, got {cd:?}"
    );
}

#[test]
fn axe_counter_helix_scepter_keeps_enemy_attacks_against_other_heroes_intact() {
    use bota_proto::DamageKind;
    use bota_proto::EventKind;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let debuff = bota_core::EFFECTS
        .iter()
        .find(|e| e.key == "modifier_axe_counter_helix_damage_reduction")
        .unwrap()
        .id;
    let (mut s, [axe, tiny, lina]) = TestServer::builder()
        .arena_defaults()
        .seed(7)
        .master_key([7; 32])
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(Vec2::from_ints(8130, 5000))
                .level(18)
                .max_abilities()
                .scepter()
                .refresh(),
            SeatSpec::radiant(HeroId::TINY).at(Vec2::from_ints(8250, 5150)),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();
    s.hero(axe)
        .attack(lina)
        .until_effect_within(lina, debuff, secs(6.5));
    s.hero(axe).stop();
    let hit_damage = |srv: &mut TestServer, defender: SeatHandle| -> i32 {
        let m = srv.checkpoint();
        srv.hero(lina).attack(defender).until_hit_within(secs(2.0));
        srv.hero(lina).stop();
        assert!(srv.view(lina).has_effect(debuff));
        let lina_id = srv.entity_of(axe, lina).unwrap();
        let def_id = srv.entity_of(axe, defender).unwrap();
        srv.events_for(axe)
            .since(m)
            .all()
            .find_map(|e| match e.kind {
                EventKind::Damaged {
                    source: Some(by),
                    target: on,
                    inflictor: None,
                    amount,
                    ..
                } if by == lina_id && on == def_id => Some(amount),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(s.view(tiny).armor, Fixed::ZERO);
    // Tiny has 0 armor and 16 innate melee block; Lina's attack damage against Tiny is unreduced by Helix.
    let tiny_dmg = hit_damage(&mut s, tiny);
    let min_unreduced_tiny = s.view(lina).attack_damage_min - 16;
    assert!(
        tiny_dmg >= min_unreduced_tiny,
        "Helix debuff must not reduce Lina's attacks vs Tiny: {tiny_dmg} >= {min_unreduced_tiny}"
    );
    s.hero(lina).item("item_rapier");
    let floor = bota_core::mitigate(
        s.view(lina).attack_damage_min - 16,
        DamageKind::Physical,
        s.view(axe).armor,
        0,
    );
    let axe_dmg = hit_damage(&mut s, axe);
    assert!(
        axe_dmg < floor,
        "Helix reduces Lina's attacks vs Axe: {axe_dmg} < {floor}"
    );
}

#[test]
fn axe_one_man_army_strength_fades_while_allied_hero_is_nearby() {
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [axe, lina, _sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item("item_platemail"),
            SeatSpec::radiant(HeroId::LINA).at(east(ARENA_WEST, -1500)),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 250)),
        ])
        .build();
    s.advance(secs(0.2));
    let alone = s.view(axe).attributes.strength;
    s.hero(lina).at(east(ARENA_WEST, -160));
    s.advance(secs(1.5));
    let halfway = s.view(axe).attributes.strength;
    s.advance(secs(2.0));
    let with_ally = s.view(axe).attributes.strength;
    assert_eq!(with_ally, Fixed::from_int(25));
    assert!(alone > with_ally && with_ally < halfway && halfway < alone);
}

#[test]
fn axe_culling_blade_kill_on_spirit_bear_resets_cooldown_and_grants_buff() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::UnitKind;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [axe, ld]) = TestServer::arena_duel_at(HeroId::AXE, HeroId::LONE_DRUID, 200);
    s.hero(axe)
        .level(6)
        .skills(&[(AbilityId::CULLING_BLADE, 1)]);
    s.hero(ld)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(200));
    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    s.wait_until(secs(1.5), "Spirit Bear spawned", |s| {
        s.find_unit(ld, |u| u.kind == UnitKind::CreepHero).is_some()
    });
    let bear_ld = s.require_unit(ld, |u| u.kind == UnitKind::CreepHero);
    s.unit(bear_ld)
        .at(arena_east(120))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .set_pools(5, 100);
    let bear_axe = s
        .view_of(axe)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepHero)
        .unwrap()
        .id;
    s.hero(axe)
        .cast_on(AbilityId::CULLING_BLADE, bear_axe)
        .until_cast();
    s.wait_until(secs(1.0), "Spirit Bear culled", |s| {
        s.view_of(axe).unit(bear_axe).is_none()
    });
    assert_eq!(
        s.view(axe).ability(AbilityId::CULLING_BLADE).cooldown_left,
        0
    );
    assert!(s.view(axe).has_effect(EffectId::CULLING_BLADE_BOOST));
}
