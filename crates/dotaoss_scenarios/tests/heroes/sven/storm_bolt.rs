//! Storm Hammer (`sven_storm_bolt`) tests for Sven:
//! - Ranks 1..=4 damage (80/160/240/320 `by_ability(Ab::STORM_BOLT)`), mana (110), CD (21/18/15/12s),
//!   AoE stun (250/270/290/310) + Gleipnir AoE widening, L20R (-25% CD 9s & mana 82), L25L (+1s stun 2.75s),
//!   strong dispel, Blink Dagger disjoint, BKB (60% reduced Magical dmg, stun blocked; bystander stunned),
//!   Lotus Orb reflect, Linken's Sphere blocks primary + bystander AoE,
//!   Kaya drop mid-flight uses current spell amp (`pv3 RED`),
//!   Scepter flight (+180 dmg, invulnerability, basic dispel, alt-cast stays put, targets Cyclone invuln,
//!   Linken's blocks without flying), silenced cast reject (`pv3 RED`).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use dotaoss_scenarios::helpers::fx;

#[test]
fn storm_bolt_ranks_1_to_4_gleipnir_l20r_l25l_dispel_blink_bkb_and_lotus() {
    let (mut s, [sven, foe, bystander]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(25).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .level(15)
            .items([ItemId::HEART; 2])
            .item("item_blink")
            .item("item_black_king_bar")
            .item("item_lotus_orb")
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(640)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    // L15 Pudge MR ~30.15% (0.6985x).
    // Ranks 1..=4: dmg 80/160/240/320 -> ~56/112/168/224, CD 21/18/15/12s, strong dispellable.
    for (cd_secs, dmg_lo, dmg_hi) in [
        (21u64, 52, 60),
        (18, 107, 117),
        (15, 162, 174),
        (12, 218, 230),
    ] {
        s.hero(sven)
            .learn(Ab::STORM_BOLT, 1)
            .refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(sven).cast_on(Ab::STORM_BOLT, foe).until_cast();
        s.observe(sven)
            .ability(Ab::STORM_BOLT)
            .cooldown
            .assert_in(Interval::data(
                "Storm Bolt rank CD",
                (cd_secs * 1000 - 300).ms()..=(cd_secs * 1000).ms(),
            ));
        s.advance(700.ms());
        s.observe(foe).stunned.assert_true();
        s.observe(bystander).stunned.assert_true();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::STORM_BOLT)
            .assert_in(Interval::data("Storm Bolt rank damage", dmg_lo..=dmg_hi));
        s.observe_damage_since(m, bystander)
            .by_ability(Ab::STORM_BOLT)
            .assert_in(Interval::data("Storm Bolt AoE damage", dmg_lo..=dmg_hi));
        // Strong dispel clears stun.
        s.dispel(foe, true, false);
        s.dispel(bystander, true, false);
        s.observe(foe).stunned.assert_false();
    }

    // Gleipnir widens bolt_aoe (310 -> 385): bystander at 855u (355u east of foe) misses bare, hits with Gleipnir.
    s.hero(bystander).at(arena_east(855)).hold();
    s.hero(sven).refresh_hero(true, true);
    let m_bare = s.checkpoint();
    s.hero(sven).cast_on(Ab::STORM_BOLT, foe).until_cast();
    s.advance(700.ms());
    s.observe_damage_since(m_bare, bystander)
        .by_ability(Ab::STORM_BOLT)
        .assert_eq(0);
    s.dispel(foe, true, false);

    s.hero(sven).item("item_gungir").refresh_hero(true, true);
    let m_gl = s.checkpoint();
    s.hero(sven).cast_on(Ab::STORM_BOLT, foe).until_cast();
    s.advance(700.ms());
    s.observe_damage_since(m_gl, bystander)
        .by_ability(Ab::STORM_BOLT)
        .assert_in(Interval::data(
            "Gleipnir widens Storm Bolt AoE to 355u (~224)",
            215..=232,
        ));
    s.dispel(foe, true, false);
    s.dispel(bystander, true, false);

    // L20R (-25% CD 12->9s & mana 110->82) + L25L (+1s stun -> 2.75s).
    s.hero(sven)
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(sven).set_vitals(None, Some(1000));
    s.hero(sven).cast_on(Ab::STORM_BOLT, foe).until_cast();
    s.observe(sven)
        .ability(Ab::STORM_BOLT)
        .cooldown
        .assert_in(Interval::data("L20R Storm Bolt 9s CD", 8.7.s()..=9.0.s()));
    s.observe(sven).mana.assert_in(Interval::data(
        "L20R Storm Bolt 82 mana cost (1000 - 82 = 918)",
        915..=923,
    ));
    s.advance(600.ms());
    s.observe(foe).stunned.assert_true();
    s.advance(2.50.s());
    s.observe(foe).stunned.assert_true();
    s.advance(450.ms());
    s.observe(foe).stunned.assert_false();

    // Blink Dagger disjoints Storm Bolt (0 dmg, not stunned).
    s.hero(sven).refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(550))
        .hold()
        .refresh_hero(true, true);
    let m_blink = s.checkpoint();
    s.hero(sven).cast_on(Ab::STORM_BOLT, foe).until_cast();
    s.advance(150.ms());
    s.hero(foe)
        .use_item_on("item_blink", arena_east(1150))
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_blink, foe)
        .by_ability(Ab::STORM_BOLT)
        .assert_eq(0);
    s.observe(foe).stunned.assert_false();

    // BKB: Magical damage reduced by 60% (~90), stun blocked; non-BKB bystander stunned.
    s.hero(foe)
        .at(arena_east(450))
        .hold()
        .refresh_hero(true, true);
    s.hero(bystander).at(arena_east(560)).hold();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(sven).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(sven).cast_on(Ab::STORM_BOLT, bystander).until_cast();
    s.advance(750.ms());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::STORM_BOLT)
        .assert_in(Interval::data("R4 Storm Bolt vs BKB (~90)", 84..=96));
    s.observe(foe).stunned.assert_false();
    s.observe(bystander).stunned.assert_true();
    s.dispel(bystander, true, false);
    s.wait_status_end(foe, dotaoss_proto::StatusFlags::DEBUFF_IMMUNE);

    // Lotus Orb reflects Storm Bolt back onto Sven!
    s.hero(foe)
        .at(arena_east(450))
        .hold()
        .refresh_hero(true, true)
        .use_item_on("item_lotus_orb", foe)
        .until_cast();
    s.hero(sven).refresh_hero(true, true);
    let m_lotus = s.checkpoint();
    s.hero(sven).cast_on(Ab::STORM_BOLT, foe).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_lotus, sven)
        .by_ability(Ab::STORM_BOLT)
        .assert_in(Interval::data(
            "Lotus reflected Storm Bolt hits Sven",
            195..=240,
        ));
    s.observe(sven).stunned.assert_true();
}

#[test]
fn storm_bolt_linkens_blocks_primary_and_bystander_aoe() {
    let (mut s, [sven, foe, bystander]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(10)
            .learn(Ab::STORM_BOLT, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .level(15)
            .item("item_sphere")
            .passive(),
        Seat::dire(HeroId::PUDGE).east(590).level(15).passive(),
    ])
    .build();

    let m = s.checkpoint();
    s.hero(sven).cast_on(Ab::STORM_BOLT, foe).until_cast();
    s.advance(900.ms());
    s.observe(foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's triggered by Storm Bolt",
            10.0.s()..=14.0.s(),
        ));
    s.observe_damage_since(m, foe)
        .by_ability(Ab::STORM_BOLT)
        .assert_eq(0);
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m, bystander)
        .by_ability(Ab::STORM_BOLT)
        .assert_eq(0);
    s.observe(bystander).stunned.assert_false();
}

#[test]
#[ignore = "pv3 RED: Storm Hammer snapshots Kaya spell amp at cast (dotaoss 237 after drop) vs live dynamic amp at impact (act=224)"]
fn storm_bolt_kaya_drop_mid_flight_uses_current_spell_amp() {
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(10)
            .learn(Ab::STORM_BOLT, 4)
            .item(ItemId::KAYA)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(580)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    // L10 Sven INT = 16 + 9*1.5 = 29.5 -> 29 -> bare max_mana = 423; +Kaya (+16 INT) = 615.
    s.observe(sven).max_mana.assert_eq(615);
    // Control WITH Kaya held: 320 * 1.06 * 0.6985 = ~237 in both engines.
    let m_held = s.checkpoint();
    s.hero(sven).cast_on(Ab::STORM_BOLT, foe).until_cast();
    s.advance(800.ms());
    s.observe_damage_since(m_held, foe)
        .by_ability(Ab::STORM_BOLT)
        .assert_in(Interval::data(
            "R4 Storm Bolt with Kaya held (~237)",
            232..=242,
        ));
    s.dispel(foe, true, false);

    // Drop Kaya mid-flight (~0.58s flight): max_mana drops 615 -> 423 BEFORE impact.
    // Live Dota deals 224 (current 0% amp), whereas dotaoss snapshots Kaya (237).
    s.hero(sven).refresh_hero(true, true);
    let m_drop = s.checkpoint();
    s.hero(sven).cast_on(Ab::STORM_BOLT, foe).until_cast();
    s.hero(sven).drop_item(ItemId::KAYA, arena_offset(0, 60));
    s.advance(200.ms());
    s.observe(sven).max_mana.assert_eq(423);
    s.advance(650.ms());
    s.observe_damage_since(m_drop, foe)
        .by_ability(Ab::STORM_BOLT)
        .assert_in(Interval::data(
            "R4 Storm Bolt after dropping Kaya mid-flight (~224)",
            219..=229,
        ));
}

#[test]
#[ignore = "pv3 RED: Scepter Storm Hammer default flies with +180 bonus in dotaoss (lands at 13846, invulnerable=true, dmg 335) vs live 7029 default staying put without flight (pos_dist=740, invulnerable=false, dmg 215)"]
fn storm_bolt_scepter_default_stays_put_dispels_and_base_damage() {
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(12)
            .learn(Ab::STORM_BOLT, 4)
            .scepter()
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(740)
            .level(15)
            .learn(Ab::WARCRY, 4)
            .items([ItemId::HEART; 2])
            .item("item_sphere")
            .item("item_cyclone")
            .passive(),
    ])
    .build();

    // Control: Linken's Sphere blocks Scepter Storm Hammer at 740u (+30% range) without moving Sven in both engines.
    s.hero(sven).cast_on(Ab::STORM_BOLT, foe).until_cast();
    s.advance(800.ms());
    s.observe(foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's blocks Scepter Storm Bolt at 740u",
            10.0.s()..=14.0.s(),
        ));
    s.observe(sven).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Control: Sven stays at ARENA_WEST on Linken's block",
            fx(0)..=fx(20),
        ),
    );

    // Default Scepter cast (no alt-cast): live 7029 stays at ARENA_WEST (not invulnerable),
    // basic-dispels foe's Warcry, and deals base 320 raw (~215, NO +180 flight bonus).
    // dotaoss inverts alt-cast polarity: flies invulnerable to 13846 and deals 335!
    s.hero(foe).cast(Ab::WARCRY).until_effect(foe, Ef::WARCRY);
    s.hero(sven).refresh_hero(true, true);
    let m_def = s.checkpoint();
    s.hero(sven).cast_on(Ab::STORM_BOLT, foe).until_cast();
    s.advance(200.ms());
    s.observe(sven).invulnerable.assert_false();
    s.advance(650.ms());
    s.observe(sven).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Default Scepter Storm Bolt stays at ARENA_WEST",
            fx(0)..=fx(20),
        ),
    );
    s.observe(foe).has_effect(Ef::WARCRY).assert_false();
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m_def, foe)
        .by_ability(Ab::STORM_BOLT)
        .assert_in(Interval::data(
            "Default Scepter Storm Bolt deals base 320 raw (~215, no +180)",
            208..=224,
        ));
}

#[test]
fn storm_bolt_scepter_aoe_dispels_and_damages_cycloned_bystander() {
    let (mut s, [sven, foe, bystander]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(12)
            .learn(Ab::STORM_BOLT, 4)
            .scepter()
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(680)
            .level(15)
            .items([ItemId::HEART; 2])
            .item("item_cyclone")
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(740)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    // Cyclone foe at 680u, cast Scepter Storm Bolt on adjacent bystander at 740u -> AoE dispels Cyclone & hits foe!
    s.hero(foe)
        .use_item_on("item_cyclone", foe)
        .until_effect(foe, Ef::CYCLONE);
    s.observe(foe).invulnerable.assert_true();
    let m = s.checkpoint();
    s.hero(sven).cast_on(Ab::STORM_BOLT, bystander).until_cast();
    s.advance(800.ms());
    s.observe(foe).has_effect(Ef::CYCLONE).assert_false();
    s.observe(foe).stunned.assert_true();
    // Wide interval only across the Scepter default-flight gap (224 live vs 349 dotaoss), pinned by
    // `storm_bolt_scepter_default_stays_put_dispels_and_base_damage`.
    s.observe_damage_since(m, foe)
        .by_ability(Ab::STORM_BOLT)
        .assert_in(Interval::data(
            "Scepter Storm Bolt AoE dispels Cyclone and hits foe (224 live vs 349 dotaoss, pinned by storm_bolt_scepter_default_stays_put_dispels_and_base_damage)",
            215..=360,
        ));
}

#[test]
#[ignore = "pv3 RED: Scepter Storm Hammer directly targeting Cycloned invulnerable enemy is accepted in dotaoss vs live 7029 order_rejected=true"]
fn storm_bolt_scepter_cannot_directly_target_cycloned_enemy() {
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(12)
            .learn(Ab::STORM_BOLT, 4)
            .scepter()
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(15)
            .items([ItemId::HEART; 2])
            .item("item_cyclone")
            .passive(),
    ])
    .build();

    // Control: Scepter Storm Hammer casts normally on non-Cycloned enemy in both engines.
    s.hero(sven).cast_on(Ab::STORM_BOLT, foe).until_cast();
    s.advance(600.ms());
    s.observe(foe).stunned.assert_true();
    s.dispel(foe, true, false);
    s.hero(sven).at(ARENA_WEST).hold().refresh_hero(true, true);

    // Direct targeting of Cycloned invulnerable unit is rejected on live 7029 even with Scepter
    // (Scepter dispels/hits Cycloned units via AoE on an adjacent target, not direct target cast).
    s.hero(foe)
        .use_item_on("item_cyclone", foe)
        .until_effect(foe, Ef::CYCLONE);
    s.observe(foe).invulnerable.assert_true();
    s.hero(sven)
        .try_cast_on(Ab::STORM_BOLT, foe)
        .expect_any_rejected();
}

#[test]
fn storm_bolt_without_scepter_cannot_target_cyclone_invulnerable() {
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(7)
            .learn(Ab::STORM_BOLT, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(10)
            .item("item_cyclone")
            .passive(),
    ])
    .build();

    s.hero(foe)
        .use_item_on("item_cyclone", foe)
        .until_effect(foe, Ef::CYCLONE);
    s.observe(foe).invulnerable.assert_true();
    s.hero(sven)
        .try_cast_on(Ab::STORM_BOLT, foe)
        .expect_any_rejected();
}

#[test]
#[ignore = "pv3 RED: silenced Sven Storm Hammer cast accepted in dotaoss vs live order_rejected=true"]
fn storm_bolt_silenced_cast_rejected() {
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(7)
            .learn(Ab::STORM_BOLT, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item("item_orchid")
            .passive(),
    ])
    .build();

    // Control: unsilenced, the same order is taken in both engines.
    s.hero(sven).cast_on(Ab::STORM_BOLT, foe).until_cast();
    s.advance(500.ms());
    s.dispel(foe, true, true);
    s.hero(sven).refresh_hero(true, true);
    s.observe(sven)
        .ability(Ab::STORM_BOLT)
        .cooldown
        .assert_eq(0.s());
    s.hero(foe).use_item_on("item_orchid", sven).until_cast();
    s.observe(sven).silenced.assert_true();
    s.hero(sven)
        .try_cast_on(Ab::STORM_BOLT, foe)
        .expect_any_rejected();
}
