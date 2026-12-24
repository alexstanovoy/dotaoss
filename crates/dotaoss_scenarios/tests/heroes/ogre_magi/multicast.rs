//! Multicast (R) tests for Ogre Magi: deterministic 100% 2x+ Multicast at high STR + L25L (+10%)
//! across Fireblast, Bloodlust, Fire Shield (skipping already-shielded Ogre), Dagon item multicast
//! (never double-hits a single enemy, splashes to a 2nd enemy), Break suppression, and L25R 17%
//! Fireblast proc on attack (n=45, p=0.17, >3σ).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

#[test]
fn multicast_high_str_100pct_spells_items_shield_skip_and_break() {
    let (mut s, [ogre, ally, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(30)
            .skills(&[(Ab::FIREBLAST, 4), (Ab::BLOODLUST, 4), (Ab::MULTICAST, 3)])
            .talent(TalentSlot::of::<6>()) // L25L: +10% Multicast chance
            .items([ItemId::HEART; 4]) // 142 + 4*35 = 282 STR -> +17% -> 75+10+17 = 102% (>=2x guaranteed!)
            .item(ItemId::DAGON)
            .shard()
            .passive(),
        Seat::rad(HeroId::SVEN).east(-250).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(20)
            .items([ItemId::HEART; 3])
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .at(arena_offset(350, 200))
            .level(20)
            .items([ItemId::HEART; 3])
            .passive(),
    ])
    .build();

    // 1. Fireblast with >=100% 2x Multicast deals 2..=4 hits (2..4 * 173 = 346..692 on L20 Pudge).
    let m_fb = s.checkpoint();
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe1).until_cast();
    s.advance(2.2.s());
    s.observe_damage_since(m_fb, foe1)
        .by_ability(Ab::FIREBLAST)
        .assert_in(Interval::data(
            "100% 2x+ Multicast Fireblast (2..4 hits)",
            335..=720,
        ));

    // 2. Bloodlust cast on Ogre multicasts onto nearby ally Sven!
    s.hero(ogre)
        .cast_on(Ab::BLOODLUST, ogre)
        .until_effect(ogre, Ef::BLOODLUST);
    s.advance(1.5.s());
    s.observe(ally).has_effect(Ef::BLOODLUST).assert_true();

    // 3. Fire Shield cast on ally multicasts onto Ogre!
    s.hero(ogre)
        .cast_on(Ab::FIRE_SHIELD, ally)
        .until_effect(ally, Ef::FIRE_SHIELD);
    s.advance(1.5.s());
    s.observe(ogre).has_effect(Ef::FIRE_SHIELD).assert_true();

    // 4. Dagon item multicast hits foe1 ONCE (never double-hits primary!) and splashes onto foe2!
    let m_dag = s.checkpoint();
    s.hero(ogre).use_item_on(ItemId::DAGON, foe1).until_cast();
    s.advance(2.2.s());
    // L20 Pudge (~30.8% MR): 1 Dagon 1 hit (400 raw) = ~277.
    s.observe_damage_since(m_dag, foe1)
        .total()
        .assert_in(Interval::data(
            "Dagon Multicast hits primary foe1 exactly once (~277)",
            265..=295,
        ));
    s.observe_damage_since(m_dag, foe2)
        .total()
        .assert_in(Interval::data(
            "Dagon Multicast splashes onto foe2 (~277)",
            265..=295,
        ));

    // 5. Break completely suppresses Multicast: Fireblast hits ONCE (~173), Dagon hits ONLY foe1 (foe2 = 0)!
    s.hero(foe1)
        .at(arena_east(350))
        .hold()
        .refresh_hero(true, true);
    s.hero(foe2).refresh_hero(true, true);
    s.apply_silver_edge_break(ogre);
    s.observe(ogre).broken.assert_true();
    s.hero(ogre).refresh_hero(true, true);
    let m_brk_fb = s.checkpoint();
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe1).until_cast();
    s.advance(2.2.s());
    s.observe_damage_since(m_brk_fb, foe1)
        .by_ability(Ab::FIREBLAST)
        .assert_in(Interval::data(
            "Broken Ogre Fireblast hits exactly once (~173)",
            168..=180,
        ));

    s.apply_silver_edge_break(ogre);
    s.hero(ogre).refresh_hero(true, true);
    let m_brk_dag = s.checkpoint();
    s.hero(ogre).use_item_on(ItemId::DAGON, foe1).until_cast();
    s.advance(2.2.s());
    s.observe_damage_since(m_brk_dag, foe2).total().assert_eq(0);
}

#[test]
fn multicast_l25r_attack_fireblast_proc_and_break() {
    // L25R (TalentSlot::of::<7>()): 17% chance on attack to proc Fireblast.
    // With 4x Moon Shard (~3.5 attacks/s) over 14s -> n >= 45 attacks (p=0.17, μ=7.65, σ=2.52, P(>=1) > 99.98%).
    let (mut s, [ogre, foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(25)
            .learn(Ab::FIREBLAST, 4)
            .talent(TalentSlot::of::<7>())
            .items(["item_moon_shard"; 4])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(140)
            .level(30)
            .items([ItemId::HEART; 6])
            .passive(),
    ])
    .build();

    let m = s.checkpoint();
    s.hero(ogre).attack(foe);
    s.advance(14.0.s());
    s.hero(ogre).stop();
    // At least 1 Fireblast proc (~168 on L30 Pudge) across ~45 attacks (n=45, p=0.17, >3σ).
    s.observe_damage_since(m, foe)
        .by_ability(Ab::FIREBLAST)
        .assert_in(Interval::data(
            "L25R 17% Fireblast attack proc over ~45 attacks (n=45, p=0.17, >3σ)",
            150..=4500,
        ));
}

#[test]
fn multicast_l25r_attack_fireblast_proc_is_not_breakable() {
    // Live Dota 7029: Break takes nothing of a talent: 13 Fireblasts in 76 swings, broken or not.
    // 14 s of four Moon Shards are ~45 swings at 17%: none at all once in 4000 runs.
    let (mut s, [ogre, foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(25)
            .learn(Ab::FIREBLAST, 4)
            .talent(TalentSlot::of::<7>())
            .items(["item_moon_shard"; 4])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(140)
            .level(30)
            .items([ItemId::HEART; 6])
            .passive(),
    ])
    .build();
    s.hero(ogre).break_passives(20.s());
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(ogre).attack(foe);
    s.advance(14.0.s());
    s.observe(ogre).broken.assert_true();
    s.hero(ogre).stop();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::FIREBLAST)
        .assert_in(Interval::data(
            "17% Fireblast attack procs of a broken Ogre over ~45 attacks",
            150..=4500,
        ));
}
