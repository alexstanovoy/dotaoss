//! Puck Waning Rift (W) ranks, talents, Aether Lens, Gleipnir, Root in-place, BKB, dispel,
//! and non-disjoint behavior (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn puck_waning_rift_ranks_blink_silence_talents_aether_root_bkb_and_dispel() {
    // Build 7029 Waning Rift:
    //   damage = 60 / 120 / 180 / 240 (+60 L15L -> 300) Magical,
    //   silence = 2.0 / 2.5 / 3.0 / 3.5s (+1.25s L10L -> 4.75s), Basic dispellable,
    //   CD = 15 / 14 / 13 / 12s (-2s L20R -> 10s), mana = 100/110/120/130,
    //   max_distance = 350 (+225 Aether Lens = 575, +350 L25L = 700), radius = 400 (+350 L25L = 750).
    //   Root allows casting Waning Rift in-place (no blink, still deals dmg + silence)!
    let (mut s, [puck, foe, bkb_foe, cm]) = TestServer::arena([
        Seat::rad(HeroId::PUCK).level(25).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(500, 180)
            .level(1)
            .items(["item_black_king_bar", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .offset(0, 220)
            .level(6)
            .learn(Ab::FROSTBITE, 2)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Rank sweep R1..R4 exact damage (44/87/131/175 vs L1 Lion 27.2% MR) and CD (15/14/13/12s).
    for (exp_dmg, cd_s) in [(44, 15), (87, 14), (131, 13), (175, 12)] {
        s.hero(puck)
            .learn(Ab::WANING_RIFT, 1)
            .at(ARENA_WEST)
            .stop()
            .refresh_hero(true, true);
        s.hero(foe).dispel(false, false);
        let m = s.checkpoint();
        s.hero(puck)
            .cast_on(Ab::WANING_RIFT, arena_east(250))
            .until_cast();
        s.observe(puck).pos.assert_eq(arena_east(250));
        s.observe(puck)
            .ability(Ab::WANING_RIFT)
            .cooldown
            .assert_in(Interval::data(
                "Waning Rift CD",
                ((cd_s - 1) as u64).s()..=(cd_s as u64).s(),
            ));
        s.observe_damage_since(m, foe)
            .by_ability(Ab::WANING_RIFT)
            .assert_in(Interval::data(
                "Waning Rift Magical dmg vs L1 Lion",
                (exp_dmg - 3)..=(exp_dmg + 3),
            ));
        s.observe(foe).silenced.assert_true();
    }

    // Basic dispel removes Waning Rift silence immediately.
    s.hero(foe).dispel(false, false);
    s.observe(foe).silenced.assert_false();

    // 2. Aether Lens (+225 -> 575 max blink distance) + all 4 Waning Rift talents:
    //    L10L (+1.25s silence -> 4.75s), L15L (+60 dmg -> 300 -> 218), L20R (-2s CD -> 10s), L25L (+350 radius/dist).
    s.hero(puck)
        .at(ARENA_WEST)
        .stop()
        .item(ItemId::AETHER_LENS)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m_t = s.checkpoint();
    s.hero(puck)
        .cast_on(Ab::WANING_RIFT, arena_east(500))
        .until_cast();
    s.observe(puck).pos.assert_eq(arena_east(500));
    s.observe(puck)
        .ability(Ab::WANING_RIFT)
        .cooldown
        .assert_in(Interval::data(
            "L20R Waning Rift 10s CD",
            9.5.s()..=10.0.s(),
        ));
    s.observe_damage_since(m_t, foe)
        .by_ability(Ab::WANING_RIFT)
        .assert_in(Interval::data(
            "L15L 300 Magical dmg vs L1 Lion (~218)",
            214..=224,
        ));
    // BKB'd enemy takes reduced Magical damage (~87) and is NOT silenced (dormant silence modifier).
    s.observe_damage_since(m_t, bkb_foe)
        .by_ability(Ab::WANING_RIFT)
        .assert_in(Interval::data(
            "Waning Rift reduced Magical dmg through BKB",
            80..=96,
        ));
    s.observe(bkb_foe).silenced.assert_false();
    s.observe(bkb_foe).has_effect(Ef::SILENCED).assert_true();

    // L10L silence duration timeline: 4.75s (still silenced at 4.3s, gone by 5.0s).
    s.advance(4.3.s());
    s.observe(foe).silenced.assert_true();
    s.advance(0.7.s());
    s.observe(foe).silenced.assert_false();

    // 3. While Rooted: Waning Rift casts in-place (pos stays ARENA_WEST), still damages & silences!
    s.hero(puck).at(ARENA_WEST).stop().refresh_hero(true, true);
    s.hero(cm).cast_on(Ab::FROSTBITE, puck).until_cast();
    s.observe(puck).rooted.assert_true();
    let m_rt = s.checkpoint();
    s.hero(puck)
        .cast_on(Ab::WANING_RIFT, arena_east(300))
        .until_cast();
    s.observe(puck).pos.assert_eq(ARENA_WEST);
    s.observe(cm).silenced.assert_true();
    s.observe_damage_since(m_rt, cm)
        .by_ability(Ab::WANING_RIFT)
        .assert_in(Interval::data(
            "Rooted in-place Waning Rift still damages CM",
            195..=230,
        ));
}

#[test]
fn puck_waning_rift_blink_does_not_disjoint_magic_missile() {
    // Live Dota 7029: Waning Rift short blink does NOT disjoint incoming projectiles!
    let (mut s, [puck, vs]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .level(15)
            .learn(Ab::WANING_RIFT, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(520)
            .level(6)
            .learn(Ab::MAGIC_MISSILE, 1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    let m = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, puck).until_cast();
    s.advance(120.ms());
    s.hero(puck)
        .cast_on(Ab::WANING_RIFT, arena_east(-300))
        .until_cast();
    s.observe(puck).pos.assert_eq(arena_east(-300));
    s.advance(900.ms());
    s.observe_damage_since(m, puck)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_in(Interval::data(
            "Magic Missile still hits after Waning Rift",
            55..=80,
        ));
    s.observe(puck).stunned.assert_true();
}
