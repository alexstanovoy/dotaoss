//! Counterspell (`antimage_counterspell`) and Mana Void (`antimage_mana_void`) tests for
//! Anti-Mage (`npc_dota_hero_antimage`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, CreepTier, EffectId as Ef, HeroId, ItemId, StatusFlags,
    TalentSlot, Team, UnitKind,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn counterspell_passive_mr_ranks_1_to_4_l15l_and_break() {
    // Counterspell passive MR: 14 / 21 / 28 / 35% (+10% L15L TalentSlot::of::<2>() -> 45%), stacks
    // multiplicatively with base 25% + INT MR (L15 AM base MR = 29.65% -> keep 0.7035),
    // and is suppressed by Break.
    // Dagon R1 (400 raw Magical):
    //   R0 / Broken:    400 * 0.7035        = 281.4 -> 282
    //   R1 (14%):       400 * 0.7035 * 0.86 = 242.0 -> 242..243
    //   R4 (35%):       400 * 0.7035 * 0.65 = 182.9 -> 183
    //   R4 + L15L (45%):400 * 0.7035 * 0.55 = 154.8 -> 155!
    let (mut s, [am, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE).level(15).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(400)
            .item("item_dagon"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control (R0 Counterspell): 282 dmg.
    let m0 = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", am).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m0, am)
        .by_item("item_dagon")
        .assert_in(Interval::data("R0 Counterspell Dagon dmg 282", 280..=284));

    // R1 (14% MR): 242..243 dmg.
    s.hero(am).learn(Ab::COUNTERSPELL, 1);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", am).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, am)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "R1 Counterspell 14% MR Dagon dmg 242",
            240..=245,
        ));

    // R4 (35% MR): 183 dmg.
    s.hero(am).learn(Ab::COUNTERSPELL, 3);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    let m4 = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", am).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m4, am)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "R4 Counterspell 35% MR Dagon dmg 183",
            181..=185,
        ));

    // R4 + L15L (+10% -> 45% MR): 155 dmg.
    s.hero(am)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>());
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    let mt = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", am).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(mt, am)
        .by_item("item_dagon")
        .assert_in(Interval::data("R4 + L15L 45% MR Dagon dmg 155", 153..=157));

    // Under Break: passive MR suppressed -> reverts to 282 dmg!
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).control(am, ControlKind::Break, 3.s());
    s.advance(100.ms());
    let mb = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", am).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(mb, am)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Broken Counterspell reverts to 282",
            280..=284,
        ));
}

#[test]
fn counterspell_active_cd_ranks_duration_dispellable_linkens_priority_and_l10r_reflect() {
    // Counterspell active: 0s cast point, mana 50, CD 15/11/7/3s, duration 1.3s, Basic-dispellable.
    // Takes priority over Linken's Sphere (Linken's stays ready!), reflects Lion R4 Hex (3.2s)
    // with L10R (+25% reflected duration -> 4.0s!), and still reflects while Broken!
    let (mut s, [am, lion]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .skills(&[(Ab::COUNTERSPELL, 1)])
            .item("item_sphere"),
        Seat::dire(HeroId::LION)
            .level(10)
            .east(350)
            .skills(&[(Ab::HEX, 4)]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    s.observe(am).has_effect(Ef::COUNTERSPELL).assert_true();
    s.observe(am)
        .ability(Ab::COUNTERSPELL)
        .cooldown
        .assert_in(Interval::data(
            "R1 Counterspell CD 15s",
            14.5.s()..=15.0.s(),
        ));
    s.dispel(am, false, true);
    s.observe(am).has_effect(Ef::COUNTERSPELL).assert_false();

    s.hero(am)
        .learn(Ab::COUNTERSPELL, 3)
        .refresh_hero(true, true);
    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    s.observe(am)
        .ability(Ab::COUNTERSPELL)
        .cooldown
        .assert_in(Interval::data("R4 Counterspell CD 3s", 2.6.s()..=3.0.s()));
    s.advance(1.0.s());
    s.observe(am).has_effect(Ef::COUNTERSPELL).assert_true();
    s.advance(500.ms());
    s.observe(am).has_effect(Ef::COUNTERSPELL).assert_false();

    s.hero(am)
        .talent(TalentSlot::of::<1>())
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    s.hero(lion).cast_on(Ab::HEX, am).until_cast();
    s.observe(am).hexed.assert_false();
    s.observe(am)
        .item("item_sphere")
        .cooldown
        .assert_eq(Duration::ZERO);
    s.observe(lion).hexed.assert_true();
    s.advance(3.5.s());
    s.observe(lion).hexed.assert_true();
    s.advance(800.ms());
    s.observe(lion).hexed.assert_false();

    s.hero(am).refresh_hero(true, true);
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion).control(am, ControlKind::Break, 3.s());
    s.advance(100.ms());
    s.observe(am).broken.assert_true();
    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    s.hero(lion).cast_on(Ab::HEX, am).until_cast();
    s.observe(am).hexed.assert_false();
    s.observe(lion).hexed.assert_true();
}

#[test]
fn counterspell_shard_illusion_attacks_and_expires_after_4s() {
    // Counterspell Shard: reflecting a unit-targeted spell spawns an illusion adjacent to the caster
    // that attacks for 4.0s and expires after 4.0s.
    let (mut s, [am, ogre]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .learn(Ab::COUNTERSPELL, 4)
            .shard(),
        Seat::dire(HeroId::OGRE_MAGI)
            .level(6)
            .east(300)
            .learn(Ab::FIREBLAST, 1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    s.hero(ogre).cast_on(Ab::FIREBLAST, am).until_cast();
    s.observe(am).stunned.assert_false();
    s.observe(ogre).stunned.assert_true();

    let m_live = s.checkpoint();
    s.advance(2.5.s());
    s.observe_damage_since(m_live, ogre)
        .by_attack()
        .assert_in(Interval::data(
            "Shard illusion attacks Ogre over 2.5s",
            50..=350,
        ));

    s.advance(2.0.s());
    let m_expired = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(m_expired, ogre)
        .by_attack()
        .assert_eq(0);
}

#[test]
fn counterspell_does_not_block_ground_targeted_aoe_spells() {
    // Ground-targeted AoE spells (Lina Light Strike Array) are NOT blocked or reflected by Counterspell.
    let (mut s, [am, lina]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .learn(Ab::COUNTERSPELL, 4),
        Seat::dire(HeroId::LINA)
            .level(6)
            .east(350)
            .learn(Ab::LIGHT_STRIKE_ARRAY, 4),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let mk = s.checkpoint();
    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(0))
        .until_cast();
    s.advance(800.ms());
    s.observe(am).stunned.assert_true();
    s.observe(lina).stunned.assert_false();
    s.observe_damage_since(mk, am)
        .by_ability(Ab::LIGHT_STRIKE_ARRAY)
        .assert_in(Interval::data("LSA hits through Counterspell", 100..=160));
}

#[test]
fn counterspell_blocks_and_reflects_bkb_piercing_doom() {
    // Counterspell blocks and reflects BKB-piercing Doom back onto Doom himself!
    let (mut s, [am, doom]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .learn(Ab::COUNTERSPELL, 4),
        Seat::dire(HeroId::DOOM_BRINGER)
            .level(6)
            .east(400)
            .learn(Ab::DOOM, 1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let mk = s.checkpoint();
    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    s.hero(doom).cast_on(Ab::DOOM, am).until_cast();
    s.advance(1.5.s());
    s.observe(am).silenced.assert_false();
    s.observe(doom).silenced.assert_true();
    s.observe(doom).muted.assert_false();
    s.observe_damage_since(mk, doom)
        .by_ability(Ab::DOOM)
        .assert_in(Interval::data(
            "Reflected Doom R1 deals Pure DPS to Doom",
            30..=90,
        ));
}

#[test]
fn counterspell_blocks_phantom_strike_without_blinking_antimage() {
    // Live Dota 7029: when PA casts Phantom Strike on Counterspell-active Anti-Mage, PA is blocked
    // (stays at east(500)) AND Anti-Mage stays at ARENA_WEST (does NOT blink onto PA).
    let (mut s, [am, pa]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .learn(Ab::COUNTERSPELL, 4),
        Seat::dire(HeroId::PHANTOM_ASSASSIN)
            .level(6)
            .east(500)
            .learn(Ab::PHANTOM_STRIKE, 1),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    s.hero(pa).cast_on(Ab::PHANTOM_STRIKE, am).until_cast();
    s.advance(200.ms());
    // In-test control passing in both engines: PA was blocked and did not blink onto AM.
    s.observe(pa).pos.assert_within(
        arena_east(500),
        Interval::data("Counterspell blocks PA Phantom Strike", fx(0)..=fx(24)),
    );
    // Live Dota 7029 leaves Anti-Mage at ARENA_WEST.
    s.observe(am).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "AM stays at ARENA_WEST (does not blink to PA)",
            fx(0)..=fx(24),
        ),
    );
}

#[test]
fn mana_void_ranks_1_to_3_damage_mana_cd_aoe_gleipnir_and_talents() {
    // Mana Void: mana 100/150/200, CD 100/85/70s (-50s L25L -> 20s), cast point 0.3s, cast range 600,
    // damage_per_mana = 1.0 (all ranks), ministun 0.3s (+0.8s L20L -> 1.1s) to ALL enemies in AoE,
    // AoE radius 400/450/500 (+75 Gleipnir -> 575).
    let (mut s, [am, primary, in_500, in_gleip, outside]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(25)
            .skills(&[(Ab::MANA_VOID, 1)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(300)
            .items(["item_soul_booster", "item_heart"]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(750)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(850)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(950)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(primary).max_mana.assert_eq(692);

    s.set_mana(primary, 0);
    let m1 = s.checkpoint();
    s.hero(am).cast_on(Ab::MANA_VOID, primary).until_cast();
    s.observe(am)
        .ability(Ab::MANA_VOID)
        .cooldown
        .assert_in(Interval::data("R1 Mana Void CD 100s", 99.5.s()..=100.0.s()));
    s.observe(primary).stunned.assert_true();
    s.observe(in_500).stunned.assert_false();
    s.observe_damage_since(m1, primary)
        .by_ability(Ab::MANA_VOID)
        .assert_in(Interval::data("R1 Mana Void 692 * 0.73 = 505", 500..=510));
    s.observe_damage_since(m1, in_500).assert_eq(0);
    s.advance(500.ms());
    s.observe(primary).stunned.assert_false();

    s.hero(am)
        .learn(Ab::MANA_VOID, 2)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<6>())
        .item("item_gungir")
        .refresh_hero(true, true);
    s.hero(primary).refresh_hero(false, true);
    s.hero(in_500).refresh_hero(false, true);
    s.hero(in_gleip).refresh_hero(false, true);
    s.advance(100.ms());
    s.set_mana(primary, 0);

    let m3 = s.checkpoint();
    s.hero(am).cast_on(Ab::MANA_VOID, primary).until_cast();
    s.observe(am)
        .ability(Ab::MANA_VOID)
        .cooldown
        .assert_in(Interval::data(
            "R3 + L25L Mana Void CD 20s",
            19.5.s()..=20.0.s(),
        ));
    s.observe(primary).stunned.assert_true();
    s.observe(in_500).stunned.assert_true();
    s.observe(in_gleip).stunned.assert_true();
    s.observe(outside).stunned.assert_false();
    s.observe_damage_since(m3, in_gleip)
        .by_ability(Ab::MANA_VOID)
        .assert_in(Interval::data(
            "Gleipnir widened R3 Mana Void hits at 550u",
            500..=510,
        ));
    s.observe_damage_since(m3, outside).assert_eq(0);

    s.advance(800.ms());
    s.observe(primary).stunned.assert_true();
    s.observe(in_500).stunned.assert_true();
    s.advance(500.ms());
    s.observe(primary).stunned.assert_false();
    s.observe(in_500).stunned.assert_false();
}

#[test]
fn mana_void_linkens_secondary_bkb_full_mana_creep_and_tp_interrupt() {
    // 1. Linken's Sphere blocks Mana Void on cast (0 dmg, no stun).
    // 2. Full-mana target: 0 damage, still applies 0.3s ministun.
    // 3. TP Scroll interrupted by Mana Void ministun.
    // 4. Secondary BKB enemy takes 40% Magical damage (~151) and is NOT stunned.
    // 5. Can target an enemy ranged creep (`T::BASIC`).
    let (mut s, [am, linkens_foe, target, bkb_ally]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(18)
            .skills(&[(Ab::MANA_VOID, 3)])
            .items(["item_soul_booster", "item_heart"]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(200)
            .items(["item_sphere", "item_heart"]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(350)
            .items(["item_lotus_orb", "item_heart"]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(550)
            .items(["item_black_king_bar", "item_heart"]),
    ])
    .passive()
    .build();
    s.hero(target).refresh_hero(true, true);
    s.advance(100.ms());

    // 1. Linken's blocks Mana Void completely.
    s.set_mana(linkens_foe, 0);
    let m_link = s.checkpoint();
    s.hero(am).cast_on(Ab::MANA_VOID, linkens_foe).until_cast();
    s.observe(linkens_foe).stunned.assert_false();
    s.observe_damage_since(m_link, linkens_foe)
        .by_ability(Ab::MANA_VOID)
        .assert_eq(0);

    // 2. Full-mana target: 0 damage, still ministunned!
    s.hero(am).refresh_hero(true, true);
    let m_full = s.checkpoint();
    s.hero(am).cast_on(Ab::MANA_VOID, target).until_cast();
    s.observe(target).stunned.assert_true();
    s.observe_damage_since(m_full, target)
        .by_ability(Ab::MANA_VOID)
        .assert_eq(0);
    s.wait_status_end(target, StatusFlags::STUNNED);

    // 3. TP Scroll interrupted by Mana Void ministun!
    s.hero(am).refresh_hero(true, true);
    s.hero(target).use_item_on(
        "item_tpscroll",
        dotaoss_proto::Vec2::from_ints(15_000, 15_000),
    );
    s.advance(100.ms());
    s.hero(am).cast_on(Ab::MANA_VOID, target).until_cast();
    s.observe(target).stunned.assert_true();
    s.advance(3.5.s());
    s.observe(target).pos.assert_within(
        arena_east(350),
        Interval::data("Mana Void ministun cancelled TP Scroll", fx(0)..=fx(24)),
    );

    // 4. Secondary BKB ally takes 40% Magical Mana Void damage (~151) and is NOT stunned.
    s.hero(am).refresh_hero(true, true);
    s.hero(target).refresh_hero(true, true);
    s.set_mana(target, 0);
    s.hero(bkb_ally)
        .use_item("item_black_king_bar")
        .until_cast();
    let m_bkb = s.checkpoint();
    s.hero(am).cast_on(Ab::MANA_VOID, target).until_cast();
    s.advance(200.ms());
    s.observe(bkb_ally).stunned.assert_false();
    // Target missing 517 mana (267 + 250 Lotus Orb) -> 517 * 0.73 * 0.40 (BKB) = ~151 dmg!
    s.observe_damage_since(m_bkb, bkb_ally)
        .by_ability(Ab::MANA_VOID)
        .assert_in(Interval::data(
            "Secondary BKB ally takes 40% Mana Void damage (~151)",
            140..=165,
        ));

    // 5. Can target enemy ranged creep cleanly.
    let rcreep = s.spawn_demo_lane_creep(
        am,
        Team::Dire,
        UnitKind::CreepRanged,
        CreepTier::Normal,
        arena_east(150),
    );
    s.advance(100.ms());
    s.hero(am).refresh_hero(true, true);
    s.hero(am).cast_on(Ab::MANA_VOID, rcreep).until_cast();
    s.observe(rcreep).stunned.assert_true();
}

#[test]
fn mana_void_lotus_reflect_counts_cast_mana_cost() {
    // L18 AM + Soul Booster + Heart: max_mana = 1004, MR = 30.32% (keep 0.6968).
    // Set AM mana to 300 and cast R3 Mana Void (200 mana cost) onto Lotus-active Sven:
    // - Live Dota 7029: AM spends 200 mana first (300 -> 100, missing 904), then Lotus reflects
    //   Mana Void onto AM -> 904 * 0.6968 = 630 damage!
    let (mut s, [am, target]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(18)
            .skills(&[(Ab::MANA_VOID, 3)])
            .items(["item_soul_booster", "item_heart"]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(350)
            .items(["item_lotus_orb", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(am).max_mana.assert_eq(1004);

    s.hero(target)
        .use_item_on(ItemId::LOTUS_ORB, target)
        .until_effect(target, Ef::LOTUS_ORB_ACTIVE);
    s.set_mana(am, 300);
    s.set_mana(target, 0);
    let m_lotus = s.checkpoint();
    s.hero(am).cast_on(Ab::MANA_VOID, target).until_cast();
    // In-test control passing in both engines: Lotus reflects Mana Void (stuns AM) and primary hits
    // Sven. Missing mana depends on the frame regen lands in, so live Dota 7029 logged both 376 and
    // 377 across runs; the reflected copy gets the same +-1.
    s.observe(am).stunned.assert_true();
    s.observe_damage_since(m_lotus, target)
        .by_ability(Ab::MANA_VOID)
        .assert_in(Interval::data(
            "Primary Mana Void hits Sven (517 * 0.73 = 377, +-1 regen frame)",
            376..=377,
        ));
    // Live Dota 7029 deals 630 dmg (904 missing mana).
    s.observe_damage_since(m_lotus, am)
        .by_ability(Ab::MANA_VOID)
        .assert_in(Interval::data(
            "Reflected Mana Void counts 200 cast mana cost (904 * 0.697 = 630, +-1 regen frame)",
            629..=631,
        ));
}

#[test]
fn mana_void_kaya_spell_amp_and_primary_bkb_target() {
    // 1. Kaya (+8% spell amp) amplifies Mana Void Magical damage (~536 on L1 Sven + Soul Booster).
    // 2. Direct cast on Debuff Immune (BKB) enemy deals 40% Magical damage (~215) and does NOT stun.
    let (mut s, [am, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(18)
            .skills(&[(Ab::MANA_VOID, 3)])
            .item("item_kaya"),
        Seat::dire(HeroId::SVEN).level(1).east(300).items([
            "item_soul_booster",
            "item_black_king_bar",
            "item_heart",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.set_mana(foe, 0);
    let m1 = s.checkpoint();
    s.hero(am).cast_on(Ab::MANA_VOID, foe).until_cast();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::MANA_VOID)
        .assert_in(Interval::data("Mana Void + Kaya 8% = 536", 530..=542));
    s.wait_status_end(foe, StatusFlags::STUNNED);

    s.hero(am).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.set_mana(foe, 0);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(am).cast_on(Ab::MANA_VOID, foe).until_cast();
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::MANA_VOID)
        .assert_in(Interval::data(
            "Mana Void on BKB primary deals 40% dmg (~215)",
            208..=222,
        ));
}

#[test]
fn counterspell_passive_magic_resistance_is_not_inherited_by_manta_illusion() {
    // Live Dota 7029: Anti-Mage Manta illusions do NOT inherit Counterspell's passive magic
    // resistance. Control: real L15 AM + Manta + Counterspell R4 takes 111 from Lina Dragon Slave R4;
    // Manta illusion (300% incoming, base 25% MR only) takes 508 (not ~333).
    let (mut s, [am, lina]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(15)
            .learn(Ab::COUNTERSPELL, 4)
            .item("item_manta")
            .item(ItemId::HEART),
        Seat::dire(HeroId::LINA)
            .level(10)
            .east(400)
            .learn(Ab::DRAGON_SLAVE, 4),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: real AM takes ~111 from Dragon Slave R4.
    let m_real = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, ARENA_WEST)
        .until_cast();
    s.advance(700.ms());
    s.observe_damage_since(m_real, am)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "Control real AM with Manta + R4 Counterspell (~111)",
            105..=118,
        ));

    // Subject: Manta illusion hit by Dragon Slave R4 takes ~508 (no Counterspell passive MR).
    s.hero(lina).refresh_hero(true, true);
    s.hero(am).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(am, 0);
    let ill1 = s.illusion(am, 1);
    s.hero(am).destroy(ill1);
    s.unit(ill).at(arena_east(220)).hold();
    s.advance(100.ms());
    let m_ill = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(220))
        .until_cast();
    s.advance(700.ms());
    s.observe_damage_since(m_ill, ill)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "AM Manta illusion Dragon Slave R4 damage without Counterspell MR (~508)",
            490..=525,
        ));
}

#[test]
fn counterspell_and_lotus_orb_reflect_single_target_item_once() {
    // When both Counterspell and Lotus Orb are active on Anti-Mage, an enemy Dagon 1 is blocked
    // on Anti-Mage and reflected onto the caster ONCE (~291 dmg), not twice (~582).
    let (mut s, [am, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .learn(Ab::COUNTERSPELL, 4)
            .item("item_lotus_orb"),
        Seat::dire(HeroId::AXE)
            .level(1)
            .east(350)
            .item("item_dagon")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(am)
        .use_item_on("item_lotus_orb", am)
        .until_effect(am, Ef::LOTUS_ORB_ACTIVE);
    s.hero(am)
        .cast(Ab::COUNTERSPELL)
        .until_effect(am, Ef::COUNTERSPELL);
    let m_am = s.checkpoint();
    let m_foe = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", am).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_am, am).assert_eq(0);
    s.observe_damage_since(m_foe, foe)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Single reflected Dagon 1 on Axe (~280..295)",
            275..=300,
        ));
}

#[test]
fn counterspell_shard_reflecting_dagon_item_check() {
    // Control: Counterspell + Shard reflecting a hero spell (Ogre Fireblast) spawns an illusion
    // that attacks Ogre. Check whether reflecting an item (Dagon 1) also spawns an illusion or not.
    let (mut s, [am, ogre]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .learn(Ab::COUNTERSPELL, 4)
            .shard(),
        Seat::dire(HeroId::OGRE_MAGI)
            .level(6)
            .east(300)
            .learn(Ab::FIREBLAST, 1)
            .item("item_dagon")
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Subject: Counterspell + Shard reflecting Dagon 1.
    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    let m_dag = s.checkpoint();
    s.hero(ogre).use_item_on("item_dagon", am).until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m_dag, ogre)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Control: Dagon 1 reflected onto Ogre",
            260..=300,
        ));
    s.observe_damage_since(m_dag, ogre)
        .by_attack()
        .assert_in(Interval::data(
            "Shard illusion attacks after reflected Dagon",
            30..=350,
        ));
}

#[test]
#[ignore = "pv3 RED: Counterspell L10R +25% reflected debuff duration is dropped when the reflected projectile lands after the Counterspell buff expires (live: stunned=true at +1.95s; dotaoss: false)"]
fn counterspell_l10r_reflect_duration_persists_when_projectile_lands_after_buff_ends() {
    // Anti-Mage with L10R (+25% reflected spell duration) reflects Sven's R4 Storm Bolt (1.8s -> 2.25s)
    // near the end of Counterspell so the reflected projectile lands on Sven AFTER Counterspell expires.
    let (mut s, [am, sven]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .learn(Ab::COUNTERSPELL, 4)
            .talent(TalentSlot::of::<1>()),
        Seat::dire(HeroId::SVEN)
            .level(10)
            .east(580)
            .learn(Ab::STORM_BOLT, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    s.advance(300.ms());
    s.hero(sven).cast_on(Ab::STORM_BOLT, am).until_cast();
    // Wait until reflected Storm Bolt stuns Sven (Counterspell has expired during return flight).
    s.wait_for_status(sven, StatusFlags::STUNNED, 2.5.s());
    s.observe(am).has_effect(Ef::COUNTERSPELL).assert_false();
    // Stun lasts 2.25s (base 1.8s * 1.25): still stunned at +1.95s, free by +2.50s.
    s.advance(1.95.s());
    s.observe(sven).stunned.assert_true();
    s.advance(550.ms());
    s.observe(sven).stunned.assert_false();
}

#[test]
fn counterspell_ordered_mid_tp_scroll_waits_for_teleport_to_land() {
    // Counterspell (`IMMEDIATE`, no `IGNORE_CHANNEL`) ordered mid-TP Scroll waits until TP lands.
    let (mut s, [am, _]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .learn(Ab::COUNTERSPELL, 4)
            .item("item_tpscroll"),
        Seat::dire(HeroId::SVEN).level(1).east(1200),
    ])
    .passive()
    .build();
    s.hero(am).refresh_hero(true, true);
    s.advance(100.ms());

    let fpos = s.fountain_stand_pos(Team::Radiant);
    s.hero(am).use_item_on("item_tpscroll", fpos);
    s.advance(500.ms());
    s.hero(am).try_cast(Ab::COUNTERSPELL).allow_rejected();
    s.advance(300.ms());
    s.observe(am).has_effect(Ef::COUNTERSPELL).assert_false();
    s.advance(3.0.s());
    s.observe(am).pos.assert_outside(ARENA_WEST, fx(1000));
    s.observe(am).has_effect(Ef::COUNTERSPELL).assert_true();
}
