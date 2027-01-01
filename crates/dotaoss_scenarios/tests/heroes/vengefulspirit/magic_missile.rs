//! Magic Missile (Q) tests for Vengeful Spirit:
//! - Ranks 1..=4 damage (100/180/260/340 `by_ability(Ab::MAGIC_MISSILE)`), CD (14/13/12/11s),
//!   mana (90/95/100/105), stun (1.2/1.4/1.6/1.8s), strong dispellable,
//! - L10L (+100 range 650->750 while rooted), L15L (+0.3s stun -> 2.1s), L20L (-2s CD -> 9s),
//! - BKB (60% reduced Magical dmg + dormant stun activating on BKB expiry),
//! - Lotus Orb reflect, Manta disjoint (0 dmg, not stunned; Caduceus also does not trigger),
//! - Shard bounce (full 340 dmg, hero priority over nearer creep, Aether Lens 75% cast-range scaling),
//! - Shard bounce still fires when Linken's blocks primary,
//! - Kaya drop mid-flight uses current spell amp, silenced cast reject.

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, StatusFlags, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

#[test]
fn magic_missile_ranks_1_to_4_talents_dispel_bkb_dormant_lotus_and_manta_caduceus() {
    let (mut s, [vs, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(20)
            .item(ItemId::CADUCEUS)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .level(15)
            .items([ItemId::HEART; 2])
            .item("item_manta")
            .item("item_black_king_bar")
            .item("item_lotus_orb")
            .passive(),
    ])
    .build();

    // L15 Pudge + Manta (+10 INT) -> MR ~31.15% (0.6885x).
    // Ranks 1..=4: 100/180/260/340 * 0.6885 -> ~69/124/179/234, CD 14/13/12/11s, strong dispellable.
    for (cd_secs, dmg_lo, dmg_hi) in [
        (14u64, 64, 74),
        (13, 118, 130),
        (12, 172, 186),
        (11, 226, 242),
    ] {
        s.hero(vs)
            .learn(Ab::MAGIC_MISSILE, 1)
            .refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
        s.observe(vs)
            .ability(Ab::MAGIC_MISSILE)
            .cooldown
            .assert_in(Interval::data(
                "Magic Missile rank CD",
                (cd_secs * 1000 - 300).ms()..=(cd_secs * 1000).ms(),
            ));
        s.advance(550.ms());
        s.observe(foe).stunned.assert_true();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::MAGIC_MISSILE)
            .assert_in(Interval::data("Magic Missile rank damage", dmg_lo..=dmg_hi));
        s.dispel(foe, true, false);
        s.observe(foe).stunned.assert_false();
    }

    // L10L (+100 range: 650->750) reaches 730u while rooted; L15L (+0.3s stun -> 2.1s); L20L (-2s CD -> 9s).
    s.hero(foe).at(arena_east(730)).hold();
    s.advance(100.ms());
    s.hero(vs)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true)
        .root_self(3.s());
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
    s.observe(vs)
        .ability(Ab::MAGIC_MISSILE)
        .cooldown
        .assert_in(Interval::data(
            "L20L Magic Missile 9s CD",
            8.7.s()..=9.0.s(),
        ));
    s.advance(650.ms());
    s.observe(foe).stunned.assert_true();
    s.advance(1.85.s());
    s.observe(foe).stunned.assert_true();
    s.advance(450.ms());
    s.observe(foe).stunned.assert_false();
    s.wait_status_end(vs, StatusFlags::ROOTED);

    // BKB (first use 9s): cast at 7.6s -> 60% reduced Magical dmg (~94), NOT stunned while BKB active,
    // dormant stun activates as soon as BKB expires!
    s.hero(foe)
        .at(arena_east(400))
        .hold()
        .refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(7.6.s());
    s.hero(vs).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
    s.advance(450.ms());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_in(Interval::data("R4 Magic Missile vs BKB (~94)", 88..=102));
    s.observe(foe).stunned.assert_false();
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    s.advance(100.ms());
    s.observe(foe).stunned.assert_true();
    s.dispel(foe, true, false);

    // Lotus Orb reflects Magic Missile back onto Vengeful Spirit!
    s.hero(foe)
        .refresh_hero(true, true)
        .use_item_on("item_lotus_orb", foe)
        .until_cast();
    s.hero(vs).refresh_hero(true, true);
    let m_lot = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m_lot, vs)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_in(Interval::data(
            "Lotus reflected Magic Missile hits VS",
            215..=255,
        ));
    s.observe(vs).stunned.assert_true();
    s.dispel(vs, true, false);
    s.dispel(foe, true, false);
    s.advance(6.0.s());

    // Manta disjoints Magic Missile (0 Magic Missile damage, 0 total damage incl. Caduceus, not stunned)!
    s.hero(foe)
        .at(arena_east(550))
        .hold()
        .refresh_hero(true, true);
    s.hero(vs).refresh_hero(true, true);
    let m_disj = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
    s.advance(120.ms());
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m_disj, foe)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_eq(0);
    s.observe_damage_since(m_disj, foe).total().assert_eq(0);
    s.observe(foe).stunned.assert_false();
}

#[test]
fn magic_missile_shard_bounce_hero_priority_and_aether_lens_range() {
    let (mut s, [vs, foe, foe2]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(15)
            .learn(Ab::MAGIC_MISSILE, 4)
            .shard()
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(620)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    // 1. Hero priority: Dire melee creep at 140u from foe, enemy hero foe2 at 320u from foe ->
    //    Shard Magic Missile bounces to foe2 (hero) instead of nearer creep!
    let creep = s.spawn_demo_melee_creep(vs, Team::Dire, arena_offset(300, -140));
    s.advance(100.ms());
    let m_prio = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_prio, foe2)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_in(Interval::data(
            "Shard Magic Missile prioritizes hero foe2 (~238)",
            228..=248,
        ));
    s.observe_damage_since(m_prio, creep)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_eq(0);
    s.dispel(foe, true, false);
    s.dispel(foe2, true, false);

    // 2. Aether Lens widens cast range (650 + 225 = 875 -> 75% bounce = 656u vs bare 487u):
    //    foe2 at 575u from foe (875u east) misses bare, hits with Aether Lens!
    s.hero(foe2).at(arena_east(875)).hold();
    s.hero(vs).refresh_hero(true, true);
    let m_bare = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_bare, foe2)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_eq(0);
    s.dispel(foe, true, false);

    s.hero(vs).item("item_aether_lens").refresh_hero(true, true);
    let m_aeth = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
    s.advance(1.4.s());
    s.observe_damage_since(m_aeth, foe2)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_in(Interval::data(
            "Shard + Aether Lens Magic Missile bounces 575u to hero foe2 (~238)",
            228..=248,
        ));
}

#[test]
fn magic_missile_shard_bounces_even_when_linkens_blocks_primary() {
    let (mut s, [vs, foe, foe2]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(10)
            .learn(Ab::MAGIC_MISSILE, 4)
            .shard()
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(15)
            .item("item_sphere")
            .passive(),
        Seat::dire(HeroId::PUDGE).east(600).level(15).passive(),
    ])
    .build();

    // Linken's blocks primary (foe: 0 dmg, not stunned, Linken's on CD) in both engines,
    // AND Shard Magic Missile STILL bounces to nearby foe2 on live 7029 (act=238 vs dotaoss 0)!
    let m = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
    s.advance(1.2.s());
    s.observe(foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Control: Linken's blocks primary Magic Missile",
            10.0.s()..=14.0.s(),
        ));
    s.observe_damage_since(m, foe)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_eq(0);
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m, foe2)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_in(Interval::data(
            "Shard Magic Missile still bounces to foe2 (~238) when Linken's blocks primary",
            228..=248,
        ));
}

#[test]
fn magic_missile_kaya_drop_mid_flight_uses_current_spell_amp() {
    let (mut s, [vs, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(10)
            .learn(Ab::MAGIC_MISSILE, 4)
            .item(ItemId::KAYA)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(630)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    // Control WITH Kaya held: max_mana=651, dmg ~252 in both engines.
    s.observe(vs).max_mana.assert_eq(651);
    let m_held = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
    s.advance(750.ms());
    s.observe_damage_since(m_held, foe)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_in(Interval::data(
            "R4 Magic Missile with Kaya held (~252)",
            246..=258,
        ));
    s.dispel(foe, true, false);

    // Drop Kaya mid-flight: max_mana drops 651 -> 459 BEFORE impact; live deals 238.
    s.hero(vs).at(ARENA_WEST).hold().refresh_hero(true, true);
    let m_drop = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
    s.hero(vs).drop_item(ItemId::KAYA, arena_offset(0, 60));
    s.advance(200.ms());
    s.observe(vs).max_mana.assert_eq(459);
    s.advance(550.ms());
    s.observe_damage_since(m_drop, foe)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_in(Interval::data(
            "R4 Magic Missile after dropping Kaya mid-flight (~238)",
            232..=244,
        ));
}

#[test]
fn magic_missile_silenced_cast_rejected() {
    let (mut s, [vs, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(7)
            .learn(Ab::MAGIC_MISSILE, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item("item_orchid")
            .passive(),
    ])
    .build();

    // Control: unsilenced, the same order is taken in both engines.
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
    s.advance(800.ms());
    s.dispel(foe, true, true);
    s.hero(vs).refresh_hero(true, true);
    s.observe(vs)
        .ability(Ab::MAGIC_MISSILE)
        .cooldown
        .assert_eq(0.s());
    s.hero(foe).use_item_on("item_orchid", vs).until_cast();
    s.observe(vs).silenced.assert_true();
    s.hero(vs)
        .try_cast_on(Ab::MAGIC_MISSILE, foe)
        .expect_any_rejected();
}

#[test]
#[ignore = "pv3 RED: a Shard's Magic Missile stops at a target that dies before it lands"]
fn magic_missile_shard_bounces_from_a_target_that_died_in_flight() {
    let (mut s, [vengeful, first, second]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(10)
            .learn(Ab::MAGIC_MISSILE, 4)
            .shard()
            .passive(),
        Seat::dire(HeroId::AXE).level(10).east(600).passive(),
        Seat::dire(HeroId::LION)
            .level(10)
            .item(ItemId::HEART)
            .offset(700, 250)
            .passive(),
    ])
    .build();
    let mark = s.checkpoint();
    s.hero(vengeful)
        .cast_on(Ab::MAGIC_MISSILE, first)
        .until_cast();
    s.advance(100.ms());
    s.kill_credited(vengeful, first);
    s.advance(1.2.s());
    s.observe_damage_since(mark, second)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_gt(0);
}
