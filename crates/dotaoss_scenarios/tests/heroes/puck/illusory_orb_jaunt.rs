//! Puck Illusory Orb (Q) & Ethereal Jaunt (D) scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, StatusFlags, TalentSlot};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::fx;

#[test]
fn puck_illusory_orb_ranks_damage_mana_cd_l10r_kaya_and_gleipnir_aoe() {
    // Build 7029 Illusory Orb:
    //   damage = 70 / 140 / 210 / 280 (+35 L10R -> 315) Magical,
    //   mana = 90 / 100 / 110 / 120, CD = 12 / 11 / 10 / 9s, speed = 750, radius = 225 (+60 Gleipnir = 285).
    //   Target L1 Lion (27.2% MR -> 0.728 mult): R1=51, R2=102, R3=153, R4=204, R4+L10R=229, +Kaya=243.
    let (mut s, [puck, foe, side_foe]) = TestServer::arena([
        Seat::rad(HeroId::PUCK).level(10).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(-265, 0)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    for (exp_dmg, cd_s) in [(51, 12), (102, 11), (153, 10), (204, 9)] {
        s.hero(puck)
            .learn(Ab::ILLUSORY_ORB, 1)
            .refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(puck)
            .cast_on(Ab::ILLUSORY_ORB, arena_east(850))
            .until_cast();
        s.observe(puck)
            .ability(Ab::ILLUSORY_ORB)
            .cooldown
            .assert_in(Interval::data(
                "Illusory Orb CD",
                ((cd_s - 1) as u64).s()..=(cd_s as u64).s(),
            ));
        s.advance(1.2.s());
        // Impact + possible 3% pulse (up to +7 dmg).
        s.observe_damage_since(m, foe)
            .by_ability(Ab::ILLUSORY_ORB)
            .assert_in(Interval::data(
                "Illusory Orb impact (+ optional 3% pulse) vs L1 Lion",
                (exp_dmg - 3)..=(exp_dmg + 12),
            ));
        // Bare radius 225 + 24 hull = 249 < 275 -> side_foe missed!
        s.observe_damage_since(m, side_foe).assert_eq(0);
    }

    // L10R (+35 dmg -> 315) + Kaya (+6% -> 334 raw -> ~243) + Gleipnir (+60 AoE -> 285+24=309 > 275 -> hits side_foe!).
    s.hero(puck)
        .talent(TalentSlot::of::<1>())
        .item(ItemId::KAYA)
        .item("item_gungir")
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(puck)
        .cast_on(Ab::ILLUSORY_ORB, arena_east(850))
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::ILLUSORY_ORB)
        .assert_in(Interval::data(
            "R4 + L10R + Kaya Illusory Orb (~243..=255)",
            236..=265,
        ));
    s.observe_damage_since(m2, side_foe)
        .by_ability(Ab::ILLUSORY_ORB)
        .assert_in(Interval::data(
            "Gleipnir +60 AoE hits side_foe at dy=275",
            236..=265,
        ));
}

#[test]
#[ignore = "pv3 RED: dotaoss snapshots Illusory Orb's spell amp at cast, so dropping Kaya while the orb flies still deals the amplified 223, while live Dota 7029 amplifies on impact (211)"]
fn puck_illusory_orb_applies_spell_amp_on_impact() {
    // R4 Illusory Orb from L10 Puck vs L1 Lion 350u away: 211 bare, 211 * 1.06 = 223 with Kaya.
    // Dropping Kaya right after launch removes its amp before the orb lands on live Dota 7029.
    let (mut s, [puck, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .level(10)
            .learn(Ab::ILLUSORY_ORB, 4)
            .item(ItemId::KAYA)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: with Kaya kept the orb deals the amplified 223 in both engines.
    let m_kept = s.checkpoint();
    s.hero(puck)
        .cast_on(Ab::ILLUSORY_ORB, arena_east(850))
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_kept, foe)
        .by_ability(Ab::ILLUSORY_ORB)
        .assert_in(Interval::data("R4 orb 211 * 1.06 Kaya amp", 222..=225));

    s.hero(puck).refresh_hero(true, true);
    let m_dropped = s.checkpoint();
    s.hero(puck)
        .cast_on(Ab::ILLUSORY_ORB, arena_east(850))
        .until_cast();
    s.hero(puck).drop_item(ItemId::KAYA, arena_east(-30));
    s.advance(1.2.s());
    // Control: Kaya (+16 INT -> +192 max mana) left the inventory in both engines.
    s.observe(puck).max_mana.assert_eq(759);
    s.observe_damage_since(m_dropped, foe)
        .by_ability(Ab::ILLUSORY_ORB)
        .assert_in(Interval::data(
            "Live Dota 7029 amplifies the orb on impact: bare 211 once Kaya is gone",
            210..=212,
        ));
}

#[test]
fn puck_ethereal_jaunt_root_lock_disjoint_and_orb_persists_after_puck_death() {
    // - Root disables Ethereal Jaunt; once Root ends, Jaunt teleports onto the flying orb.
    // - Ethereal Jaunt disjoints incoming Magic Missile (0 dmg, no stun).
    // - If Puck dies while Illusory Orb is in flight, the orb continues flying and damages enemies!
    let (mut s, [puck, vs, cm]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .level(10)
            .learn(Ab::ILLUSORY_ORB, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(600)
            .level(7)
            .learn(Ab::MAGIC_MISSILE, 1)
            .items(["item_dagon_5", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .offset(0, 220)
            .level(6)
            .learn(Ab::FROSTBITE, 1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Cast Orb eastward, Root Puck -> Jaunt blocked while rooted; once Root ends, Jaunt
    //    teleports east onto orb AND disjoints incoming Magic Missile!
    s.hero(puck)
        .cast_on(Ab::ILLUSORY_ORB, arena_east(1050))
        .until_cast();
    s.hero(cm).cast_on(Ab::FROSTBITE, puck).until_cast();
    s.observe(puck).rooted.assert_true();
    s.hero(puck).try_cast(Ab::ETHEREAL_JAUNT).allow_rejected();
    s.observe(puck).pos.assert_eq(ARENA_WEST);
    s.wait_status_end(puck, StatusFlags::ROOTED);

    let m_mm = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, puck).until_cast();
    s.advance(100.ms());
    // 0-CD, 0-mana sub-ability: never use `.until_cast()`.
    s.hero(puck).cast(Ab::ETHEREAL_JAUNT);
    s.advance(100.ms());
    s.observe(puck).pos.assert_within(
        arena_east(1200),
        Interval::data(
            "Jaunt teleports onto flying orb (> 400u east)",
            fx(0)..=fx(780),
        ),
    );
    s.advance(800.ms());
    s.observe_damage_since(m_mm, puck)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_eq(0);
    s.observe(puck).stunned.assert_false();

    // 2. Cast Orb at vs (east(600)) from ARENA_WEST, then kill Puck immediately -> flying orb still hits vs!
    s.hero(puck).at(ARENA_WEST).stop().refresh_hero(true, true);
    s.hero(vs).at(arena_offset(550, 0)).stop();
    let m_dead = s.checkpoint();
    s.hero(puck)
        .cast_on(Ab::ILLUSORY_ORB, arena_east(900))
        .until_cast();
    s.hero(puck).set_vitals(Some(10), None);
    s.hero(vs).use_item_on("item_dagon_5", puck).until_cast();
    s.advance(100.ms());
    s.observe(puck).alive.assert_false();
    s.advance(1.0.s());
    s.observe_damage_since(m_dead, vs)
        .by_ability(Ab::ILLUSORY_ORB)
        .assert_in(Interval::data(
            "In-flight Illusory Orb still hits vs after Puck dies (~204 dmg)",
            195..=225,
        ));
}
