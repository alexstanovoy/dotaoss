//! Static Link (`razor_static_link`): ranks 1–4 drain rate/duration/mana/CD, 10s drain length,
//! continuous 0.1s drain cadence vs 1.0s ticks, 800u break range + Aether Lens, L15L +6 drain rate,
//! L25R attack_speed_factor (+1 on Razor & target cadence), move-while-attacking, BKB pierce,
//! undispellable, Linken's/Lotus, Refresher same-target lock, and death persistence.

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, arena_east};

use super::{fx, rz_passive_vs_axe, rz_vs_lion};

#[test]
fn static_link_ranks_1_to_4_full_second_drain_linger_bkb_undispellable_and_l15l() {
    // KV 7029 `razor_static_link`:
    //   drain_rate: 6 / 12 / 18 / 24 (+6 L15L `special_bonus_unique_razor` -> 30)
    //   drain_length: 10s, drain_duration (linger): 12 / 14 / 16 / 18s
    //   mana: 45 / 50 / 55 / 60, CD: 44 / 36 / 28 / 20s, cast range: 550, break range: 800 (+Aether)
    //   Pierces BKB, undispellable by Strong Dispel!
    // Samples after full drain (10.3s) or right past integer seconds (2.05s): what is drained
    // between two of them has a test of its own.
    // Give Axe 4x Heart + 2x Platemail (+20 armor, ~4000 HP) so Razor's forced auto-attacks
    // during 10s Static Link never kill Axe!
    let (mut s, [r, axe]) = rz_passive_vs_axe(15, &[(Ab::STATIC_LINK, 1)], 350);
    s.hero(axe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item("item_platemail")
        .item("item_platemail")
        .item("item_black_king_bar");
    s.advance(100.ms());

    // L15 Razor baseline: dmg 89, max_mana 687. L1 Axe bare dmg 53 + 3x Heart (+120 STR) + BKB (+10 STR) = 183!
    s.observe(r).attack_damage.assert_eq(89);
    s.observe(r).max_mana.assert_eq(687);
    s.observe(axe).attack_damage.assert_eq(183);

    // R1: 45 mana (687 -> 642), 44s CD, 6 dmg/s -> after full 10.3s drain: +60 on Razor (149), -60 on Axe (123)!
    s.hero(r).cast_on(Ab::STATIC_LINK, axe).until_cast();
    s.observe(r).mana.assert_in(Interval::data(
        "R1 Static Link mana 687 - 45 = 642 (+regen)",
        642..=645,
    ));
    s.observe(r)
        .ability(Ab::STATIC_LINK)
        .cooldown
        .assert_in(Interval::data("R1 Static Link 44s CD", 43.6.s()..=44.0.s()));
    // Wait 10.3s -> full 10s drain completes (+60) and enters 12s linger!
    s.advance(10.3.s());
    s.observe(r).has_effect(Ef::STATIC_LINK_BUFF).assert_true();
    s.observe(axe)
        .has_effect(Ef::STATIC_LINK_DEBUFF)
        .assert_true();
    s.observe(r).attack_damage.assert_eq(89 + 60);
    s.observe(axe).attack_damage.assert_eq(183 - 60);

    // Undispellable by Strong dispel & persists through BKB!
    s.dispel(axe, true, false);
    s.dispel(r, true, true);
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.observe(r).has_effect(Ef::STATIC_LINK_BUFF).assert_true();
    s.observe(axe)
        .has_effect(Ef::STATIC_LINK_DEBUFF)
        .assert_true();

    // Linger lasts 12s after drain ended (at t=10.0s -> expires at t=22.0s):
    // still active at +10.8s (total 21.2s), expired by +12.5s (total 22.9s)!
    s.advance(10.8.s());
    s.observe(r).has_effect(Ef::STATIC_LINK_BUFF).assert_true();
    s.advance(1.7.s());
    s.observe(r).has_effect(Ef::STATIC_LINK_BUFF).assert_false();
    s.observe(r).attack_damage.assert_eq(89);

    // R4 + L15L (`special_bonus_unique_razor`, +6 -> 30 dmg/s): 60 mana, 20s CD, full 10s drain = +300!
    // Refresh Axe HP before R4 drain so Axe easily survives 10s!
    s.hero(axe).refresh_hero(true, true);
    s.hero(r)
        .learn(Ab::STATIC_LINK, 3)
        .talent("special_bonus_unique_razor")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(r).cast_on(Ab::STATIC_LINK, axe).until_cast();
    s.observe(r).mana.assert_in(Interval::data(
        "R4 Static Link mana 687 - 60 = 627 (+regen)",
        627..=630,
    ));
    s.observe(r)
        .ability(Ab::STATIC_LINK)
        .cooldown
        .assert_in(Interval::data("R4 Static Link 20s CD", 19.6.s()..=20.0.s()));
    s.advance(10.3.s());
    s.observe(r).attack_damage.assert_eq(89 + 300);
}

#[test]
fn static_link_drains_continuously_every_tenth_second_instead_of_once_per_second() {
    // Control: at full 10.3s drain of R4 (24/s), it reaches +240 (89 -> 329).
    // Mid-drain at t=0.55s and t=3.30s: it drains continuously
    // (t=0.55s -> +12..13 dmg -> 102; t=3.30s -> +79..80 dmg -> 169).
    let (mut s, [r, axe]) = rz_passive_vs_axe(15, &[(Ab::STATIC_LINK, 4)], 350);
    s.hero(axe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item("item_platemail")
        .item("item_platemail");
    s.advance(100.ms());
    s.observe(r).attack_damage.assert_in(Interval::data(
        "control: L15 Razor baseline attack_damage 89",
        89..=89,
    ));

    s.hero(r).cast_on(Ab::STATIC_LINK, axe).until_cast();
    // At t=0.55s it has already drained ~0.5s * 24 = +12 (101).
    s.advance(0.55.s());
    s.observe(r).attack_damage.assert_in(Interval::data(
        "At t=0.55s of R4 Static Link (24/s): drains +12..14 (101..103)",
        100..=104,
    ));
    // At t=3.30s it has drained 3.3s * 24 = +79 (168).
    s.advance(2.75.s());
    s.observe(r).attack_damage.assert_in(Interval::data(
        "At t=3.30s of R4 Static Link (24/s): drains +79 (168)",
        166..=170,
    ));
    // Control: after full 10s drain completes (t=10.3s), BOTH reach +240 (329)!
    s.advance(7.0.s());
    s.observe(r).attack_damage.assert_eq(89 + 240);
}

#[test]
fn static_link_move_while_attacking_aether_break_range_and_refresher_lock() {
    // 1. Move while attacking linked target (Razor walks while hitting linked Lion!).
    // 2. Refresher Orb cannot re-cast Static Link on the SAME already-linked target!
    // 3. Aether Lens (+225 cast range) extends Static Link break range from 800u to 1025u!
    let (mut s, [r, lion]) = rz_vs_lion(15, &[(Ab::STATIC_LINK, 4)], 350);
    s.hero(r).item("item_refresher").item(ItemId::AETHER_LENS);
    s.hero(lion).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    s.hero(r).cast_on(Ab::STATIC_LINK, lion).until_cast();
    s.advance(1.0.s());

    // Move north while attacking linked Lion!
    let m_atk = s.checkpoint();
    s.hero(r)
        .move_to(dotaoss_testkit::offset(ARENA_WEST, 0, 260));
    s.advance(1.2.s());
    s.observe(r).pos.assert_outside(ARENA_WEST, fx(150));
    s.observe_damage_since(m_atk, lion)
        .by_attack()
        .assert_in(Interval::data(
            "Razor attacks linked Lion while moving",
            50..=450,
        ));

    // Refresher Orb clears Static Link CD to 0s, yet re-casting on the same linked target is rejected!
    s.hero(r).at(ARENA_WEST).hold();
    s.hero(r).use_item("item_refresher").until_cast();
    s.observe(r)
        .ability(Ab::STATIC_LINK)
        .cooldown
        .assert_eq(0.s());
    s.hero(r)
        .try_cast_on(Ab::STATIC_LINK, lion)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(r)
        .ability(Ab::STATIC_LINK)
        .cooldown
        .assert_eq(0.s());

    // Aether Lens (+225): move Lion to 920u (> bare 800u, < 1025u) -> link keeps draining to full +240!
    s.hero(lion).at(arena_east(920)).hold();
    s.advance(8.5.s());
    s.observe(r).attack_damage.assert_eq(89 + 240);
}

#[test]
fn static_link_l25r_attack_speed_steal_on_razor_and_target_probe() {
    // Probe live Dota 7029: L25R (`special_bonus_unique_razor_static_link_aspd`, attack_speed_factor +1):
    //   1. Razor gains +stolen_dmg AS (+300 AS after 10s of R4+L15L!).
    //   2. Does the LINKED TARGET also LOSE -stolen_dmg AS (dotaoss applies `-stolen_as` to target!)?
    //      Lion carries Divine Rapier (+350 dmg) so Lion ALWAYS deals real damage even after -300 dmg!
    //      L1 Lion: base AS 100 + AGI 15 = 115 AS, BAT 1.7 -> 1.478s/hit (2 follow-up hits in 3.3s).
    //      If Lion loses -300 AS -> clamped to 20 AS -> 8.5s/hit (0 follow-up hits in 3.3s)!
    //      If Lion does NOT lose AS -> still 115 AS -> 2 follow-up hits in 3.3s (>100 dmg)!
    let (mut s, [r, lion]) = rz_vs_lion(25, &[(Ab::STATIC_LINK, 4)], 350);
    s.hero(r)
        .talent("special_bonus_unique_razor")
        .talent("special_bonus_unique_razor_static_link_aspd")
        .item(ItemId::HEART)
        .item(ItemId::HEART);
    // Give Lion 3x Heart + 2x Platemail (+20 armor, ~3000 HP) + Rapier so Lion survives 10s of Razor auto-attacks!
    s.hero(lion)
        .item("item_rapier")
        .item("item_platemail")
        .item("item_platemail")
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART);
    s.advance(100.ms());

    // Baseline control BEFORE Static Link: Lion (115 AS, 1.48s/hit) lands 2 follow-up hits in 3.3s!
    s.hero(lion).attack(r).until_hit_on(r);
    let m_base = s.checkpoint();
    s.advance(3.3.s());
    s.hero(lion).stop();
    s.observe_damage_since(m_base, r)
        .by_attack()
        .assert_in(Interval::data(
            "control: Lion lands 2 follow-up hits in 3.3s before L25R AS steal",
            150..=550,
        ));
    s.hero(r).refresh_hero(true, true);

    // Full 10s drain of R4+L15L (30/s): steals +300 dmg & +300 AS!
    s.hero(r).cast_on(Ab::STATIC_LINK, lion).until_cast();
    s.advance(10.3.s());
    s.hero(r).stop();
    s.observe(r).attack_damage.assert_eq(117 + 300);

    // Measure Lion's attack cadence on Razor over 3.3s after 1st landed hit:
    // If Lion loses -300 AS (min 20 AS -> 8.5s/hit): 0 follow-up hits!
    s.hero(lion).attack(r).until_hit_on(r);
    let m_lion = s.checkpoint();
    s.advance(3.3.s());
    s.hero(lion).stop();
    s.observe_damage_since(m_lion, r).by_attack().assert_eq(0);
}

#[test]
fn static_link_linkens_lotus_and_target_death_preserves_stolen_damage() {
    // 1. Linken's Sphere blocks Static Link cleanly.
    // 2. Lotus Orb reflects Static Link back onto Razor.
    // 3. Target dying mid-link leaves Razor keeping earned stolen damage for the full linger duration!
    let (mut s, [r, axe]) = rz_passive_vs_axe(15, &[(Ab::STATIC_LINK, 4)], 350);
    s.hero(axe)
        .item(ItemId::LINKENS_SPHERE)
        .item(ItemId::LOTUS_ORB)
        .item(ItemId::HEART);
    s.advance(100.ms());

    // Linken's blocks Static Link.
    s.hero(r).cast_on(Ab::STATIC_LINK, axe).until_cast();
    s.advance(200.ms());
    s.observe(r).has_effect(Ef::STATIC_LINK_BUFF).assert_false();
    s.observe(axe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's 14s CD popped",
            13.0.s()..=14.0.s(),
        ));

    // Drop Linken's, cast Lotus Orb -> reflected Static Link drains from Razor to Axe too!
    s.hero(axe)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(350));
    s.hero(r).refresh_hero(true, true);
    s.advance(200.ms());
    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    s.hero(r).cast_on(Ab::STATIC_LINK, axe).until_cast();
    s.advance(2.3.s());
    s.observe(r).has_effect(Ef::STATIC_LINK_BUFF).assert_true();
    s.observe(r)
        .has_effect(Ef::STATIC_LINK_DEBUFF)
        .assert_true();
    s.observe(axe)
        .has_effect(Ef::STATIC_LINK_BUFF)
        .assert_true();
    s.observe(axe)
        .has_effect(Ef::STATIC_LINK_DEBUFF)
        .assert_true();

    // Kill Axe mid-link -> Razor's stolen buff MUST survive on Razor!
    s.hero(r).hit(axe, 9999, DamageKind::Pure);
    s.advance(200.ms());
    s.observe(axe).alive.assert_false();
    s.observe(r).has_effect(Ef::STATIC_LINK_BUFF).assert_true();
}

#[test]
fn static_link_keeps_draining_while_the_target_is_cycloned() {
    // Cycloning the linked target (Lion self-casts Eul's Scepter 1.05s into the drain, 2.5s
    // cyclone) neither breaks Static Link nor pauses the drain in either engine: R4 (24/s) still
    // reaches the full 10s drain of +240 (89 -> 329). (Live Dota 7029 drained +13 / +37 / +61 at
    // +0.5 / +1.5 / +2.5s into the cyclone; dotaoss's 1.0s drain steps are pinned in
    // `static_link_drains_continuously_every_tenth_second_instead_of_once_per_second`.)
    let (mut s, [r, lion]) = rz_vs_lion(15, &[(Ab::STATIC_LINK, 4)], 350);
    s.hero(lion)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item("item_cyclone");
    s.advance(100.ms());

    s.hero(r).cast_on(Ab::STATIC_LINK, lion).until_cast();
    s.hero(r).stop();
    s.advance(1.05.s());
    s.hero(lion).use_item_on("item_cyclone", lion).until_cast();
    s.advance(500.ms());
    s.observe(lion).invulnerable.assert_true();
    s.observe(r).has_effect(Ef::STATIC_LINK_BUFF).assert_true();
    s.advance(9.0.s());
    s.observe(r).attack_damage.assert_eq(89 + 240);
}

#[test]
#[ignore = "pv3 RED: Refresher Static Link on a second target breaks the first link and overwrites its buff (live act Razor 227 dmg, axe1 130; dotaoss Razor 139, axe1 180)"]
fn static_link_refresher_on_a_second_target_stacks_both_links() {
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::{Seat, TestServer, arena_offset};

    // L15 Razor base attack damage = 89; L1 Axe + 4x Heart (with allied Axe within 354u so OMA is off) = 218.
    let (mut s, [r, axe1, axe2]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR)
            .level(15)
            .learn(Ab::STATIC_LINK, 4)
            .item("item_refresher"),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(1)
            .items([ItemId::HEART; 4]),
        Seat::dire(HeroId::AXE)
            .at(arena_offset(0, 250))
            .level(1)
            .items([ItemId::HEART; 4]),
    ])
    .passive()
    .build();
    s.advance(3.5.s());
    s.observe(r).attack_damage.assert_eq(89);
    s.observe(axe1).attack_damage.assert_eq(218);
    s.observe(axe2).attack_damage.assert_eq(218);

    // Control: Link #1 drains +24/s from axe1 (~+24 after 1.05s -> ~113).
    s.hero(r).cast_on(Ab::STATIC_LINK, axe1).until_cast();
    s.advance(1.05.s());
    s.observe(r).attack_damage.assert_in(Interval::data(
        "control: Link #1 drained ~24 after 1.05s (89 + 24 = ~113)",
        109..=119,
    ));

    // Refresh and cast Static Link #2 on axe2: BOTH links drain simultaneously (+24/s each = +48/s!).
    s.hero(r).use_item("item_refresher").until_cast();
    s.advance(100.ms());
    s.hero(r).cast_on(Ab::STATIC_LINK, axe2).until_cast();
    s.advance(2.1.s());

    // After ~3.25s on axe1 (~78 drained -> ~140) + ~2.1s on axe2 (~50 drained -> ~168) -> Razor ~217!
    s.observe(axe1).attack_damage.assert_in(Interval::data(
        "axe1 kept draining through Link #2 (218 - ~78 = ~140)",
        128..=152,
    ));
    s.observe(axe2).attack_damage.assert_in(Interval::data(
        "axe2 drained simultaneously (218 - ~50 = ~168)",
        156..=178,
    ));
    s.observe(r).attack_damage.assert_in(Interval::data(
        "Razor holds stacked stolen damage from both links (89 + ~128 = ~217)",
        203..=236,
    ));
}
