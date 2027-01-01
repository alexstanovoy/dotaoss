//! Catchy Lick (`largo_catchy_lick`), Frogstomp (`largo_frogstomp`), and
//! Croak of Genius (`largo_croak_of_genius`) tests (7.42a build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{fx, largo_passive_vs};

#[test]
fn catchy_lick_all_four_ranks_pull_dispel_and_bkb() {
    // Ranks 1..=4: damage [85, 170, 255, 340], pull enemy [235, 265, 295, 325], pull ally 375,
    // CD [15, 12, 9, 6]s, dispel/kill regen [2.5, 5, 7.5, 10] for 8s.
    let (mut s, [largo, ally, foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO).level(20).learn(Ab::CATCHY_LICK, 1),
        Seat::rad(HeroId::LION).offset(0, 220),
        Seat::dire(HeroId::LION)
            .east(450)
            .item(ItemId::GHOST_SCEPTER)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(450, 140)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Ranks 1..=4 damage & CD on 0% MR melee creep!
    for (rank, dmg, cd_s) in [(1u8, 85, 15u64), (2, 170, 12), (3, 255, 9), (4, 340, 6)] {
        if rank > 1 {
            s.hero(largo).learn(Ab::CATCHY_LICK, 1);
        }
        s.hero(largo).refresh();
        let creep = s.spawn_demo_melee_creep(largo, Team::Dire, arena_east(300));
        s.unit(creep).hold();
        let m = s.checkpoint();
        s.hero(largo).cast_on(Ab::CATCHY_LICK, creep).until_cast();
        s.observe(largo)
            .ability(Ab::CATCHY_LICK)
            .cooldown
            .assert_eq(DurationExt::s(cd_s));
        s.advance(150.ms());
        s.observe_damage_since(m, creep)
            .by_ability(Ab::CATCHY_LICK)
            .assert_eq(dmg);
        s.hero(largo).destroy(creep);
    }

    // 2. Ally with NO debuff: pulled toward Largo, NO regen buff!
    s.hero(largo).refresh();
    s.hero(largo).cast_on(Ab::CATCHY_LICK, ally).until_cast();
    s.advance(500.ms());
    s.observe(largo)
        .has_effect(Ef::LARGO_CATCHY_LICK_BUFF)
        .assert_false();

    // 3. Enemy with NO buff that survives: pulled 325u (450 -> ~125u, outside Largo's hull!), NO regen buff!
    s.hero(largo).refresh();
    s.hero(largo).cast_on(Ab::CATCHY_LICK, foe).until_cast();
    s.advance(500.ms());
    s.observe(foe).pos.assert_outside(ARENA_WEST, fx(24));
    s.observe(foe).pos.assert_within(
        arena_east(125),
        Interval::data(
            "R4 Catchy Lick pulls enemy 325u from 450 -> ~125u",
            fx(0)..=fx(70),
        ),
    );
    s.observe(largo)
        .has_effect(Ef::LARGO_CATCHY_LICK_BUFF)
        .assert_false();

    // 4. Enemy WITH dispellable buff (Ghost Scepter): basic dispel clears Ghost Form & grants regen buff!
    s.hero(largo).refresh();
    s.hero(foe).at(arena_east(450)).hold();
    s.hero(foe).use_item(ItemId::GHOST_SCEPTER).until_cast();
    s.observe(foe).ethereal.assert_true();
    s.hero(largo).cast_on(Ab::CATCHY_LICK, foe).until_cast();
    s.advance(200.ms());
    s.observe(foe).ethereal.assert_false();
    s.observe(largo)
        .has_effect(Ef::LARGO_CATCHY_LICK_BUFF)
        .assert_true();

    // 5. BKB enemy takes Magical damage (340 * 0.2905 = 99) without being pulled!
    s.hero(largo).refresh();
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(largo).cast_on(Ab::CATCHY_LICK, bkb_foe).until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m_bkb, bkb_foe)
        .by_ability(Ab::CATCHY_LICK)
        .assert_in(Interval::data(
            "R4 Catchy Lick hits BKB Lion (340 * 0.2905 = 99)",
            94..=104,
        ));
    s.observe(bkb_foe).pos.assert_within(
        dotaoss_testkit::arena_offset(450, 140),
        Interval::data("BKB blocks Catchy Lick pull", fx(0)..=fx(15)),
    );
}

#[test]
fn catchy_lick_does_not_dispel_phase_boots_active() {
    // Phase Boots active (`modifier_item_phase_boots_active`) is NOT dispellable in Dota 7.42a!
    // Control: Ghost Scepter on second enemy IS dispelled by Catchy Lick and grants LARGO_CATCHY_LICK_BUFF.
    let (mut s, [largo, foe_phase, foe_ghost]) = TestServer::arena([
        Seat::rad(HeroId::LARGO).level(10).learn(Ab::CATCHY_LICK, 4),
        Seat::dire(HeroId::LION)
            .east(400)
            .item(ItemId::PHASE_BOOTS)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(400, 140)
            .item(ItemId::GHOST_SCEPTER)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Phase Boots is undispellable -> Catchy Lick must NOT grant LARGO_CATCHY_LICK_BUFF!
    s.hero(foe_phase).use_item(ItemId::PHASE_BOOTS).until_cast();
    s.hero(largo)
        .cast_on(Ab::CATCHY_LICK, foe_phase)
        .until_cast();
    s.advance(200.ms());
    s.observe(largo)
        .has_effect(Ef::LARGO_CATCHY_LICK_BUFF)
        .assert_false();

    // Positive control: Ghost Scepter IS dispellable -> grants LARGO_CATCHY_LICK_BUFF!
    s.hero(largo).refresh();
    s.hero(foe_ghost)
        .use_item(ItemId::GHOST_SCEPTER)
        .until_cast();
    s.hero(largo)
        .cast_on(Ab::CATCHY_LICK, foe_ghost)
        .until_cast();
    s.advance(200.ms());
    s.observe(largo)
        .has_effect(Ef::LARGO_CATCHY_LICK_BUFF)
        .assert_true();
}

#[test]
fn catchy_lick_l10l_regen_x2_5_and_l15l_range_and_pull() {
    // L10L (TalentSlot::of::<0>()): x2.5 Catchy Lick regen (10 -> 25 HP/s for 8s; over 2s +50 HP above base ~11/s!).
    // L15L (TalentSlot::of::<2>()): +100 cast range (700 -> 800) & +50 pull (325 -> 375).
    let (mut s, [largo, foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(15)
            .learn(Ab::CATCHY_LICK, 4)
            .talent(TalentSlot::of::<0>())
            .talent(TalentSlot::of::<2>()),
        Seat::dire(HeroId::LION)
            .east(780)
            .item(ItemId::GHOST_SCEPTER)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Target at 780u (outside bare 700, inside L15L 800): pulled 375u -> ~405u!
    s.hero(foe).use_item(ItemId::GHOST_SCEPTER).until_cast();
    s.set_hp(largo, 800);
    s.hero(largo).cast_on(Ab::CATCHY_LICK, foe).until_cast();
    s.advance(500.ms());
    s.observe(foe).pos.assert_within(
        arena_east(405),
        Interval::data(
            "L15L Catchy Lick casts at 780u and pulls 375u -> ~405u",
            fx(0)..=fx(70),
        ),
    );
    s.observe(largo)
        .has_effect(Ef::LARGO_CATCHY_LICK_BUFF)
        .assert_true();
    // Measure 2.0s HP regen with L10L x2.5 (+25 HP/s -> +50 + ~16 base regen = ~66 HP, vs ~36 without L10L)!
    let hp0 = s.observe(largo).hp;
    s.advance(2.s());
    (s.observe(largo).hp - hp0).assert_in(Interval::data(
        "L10L x2.5 Catchy Lick regen (25 + ~8 base = ~33 HP/s over 2s -> ~66 HP)",
        56..=76,
    ));
}

#[test]
fn catchy_lick_l20_charges_linkens_lotus_and_kill_regen() {
    // L20R (TalentSlot::of::<5>()): 2 charges. Linken's + Lotus reflect: Linken's blocks, Lotus reflects onto Largo!
    // Killing a low-HP enemy grants LARGO_CATCHY_LICK_BUFF!
    let (mut s, [largo, foe_link, foe_kill]) = TestServer::arena([
        Seat::rad(HeroId::LARGO).level(20).learn(Ab::CATCHY_LICK, 4),
        Seat::dire(HeroId::LION)
            .east(400)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::LOTUS_ORB)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION).offset(400, 180),
    ])
    .passive()
    .build();

    // Train L10 -> L15 -> L20R (2 charges) via normal talent upgrade so live Dota initializes 2 charges!
    s.hero(largo)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .refresh();

    // 1. Linken's + Lotus on foe_link: foe_link takes 0 damage, Largo takes reflected Catchy Lick (340 * ~0.66 = ~225)!
    s.hero(foe_link)
        .use_item_on(ItemId::LOTUS_ORB, foe_link)
        .until_cast();
    let m = s.checkpoint();
    s.hero(largo)
        .cast_on(Ab::CATCHY_LICK, foe_link)
        .until_cast();
    s.advance(300.ms());
    s.observe_damage_since(m, foe_link)
        .by_ability(Ab::CATCHY_LICK)
        .assert_eq(0);
    s.observe_damage_since(m, largo)
        .by_ability(Ab::CATCHY_LICK)
        .assert_in(Interval::data(
            "Lotus reflects Catchy Lick onto Largo",
            205..=255,
        ));

    // 2. Second charge fires immediately without refresh and kills low-HP foe_kill -> grants regen buff!
    s.set_hp(foe_kill, 50);
    s.hero(largo)
        .cast_on(Ab::CATCHY_LICK, foe_kill)
        .until_cast();
    s.advance(200.ms());
    s.observe(foe_kill).alive.assert_false();
    s.observe(largo)
        .has_effect(Ef::LARGO_CATCHY_LICK_BUFF)
        .assert_true();
}

#[test]
fn frogstomp_timeline_bkb_and_l10_l25_talents() {
    // R4 Frogstomp: 72 dmg/stomp * 7 ticks = 504 raw (~366 on Lion), 0.5s delay, 1.0s interval,
    // 0.1s ministun, -30% slow, radius 350, CD 14s.
    // L10R (Slot 1): +15 dmg/stomp (72 -> 87). L25L (Slot 6): x2 ticks (14) & x0.5 interval (0.5s) -> 1218 raw!
    let (mut s, [largo, foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO).level(25).learn(Ab::FROGSTOMP, 4),
        Seat::dire(HeroId::LION)
            .east(300)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(300, 120)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Bare R4 timeline: 0 dmg at 0.3s (delay 0.5s), 2 ticks at 1.8s, all 7 ticks by 7.2s (~366)!
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m0 = s.checkpoint();
    s.hero(largo)
        .cast_on(Ab::FROGSTOMP, arena_east(300))
        .until_cast();
    s.observe(largo)
        .ability(Ab::FROGSTOMP)
        .cooldown
        .assert_in(Interval::data("R4 Frogstomp 14s CD", 12.s()..=14.s()));
    s.advance(300.ms());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::FROGSTOMP)
        .assert_eq(0);

    s.advance(1.5.s()); // 1.8s (ticks at 0.5s, 1.5s -> 2 ticks * ~52 = ~104)
    s.observe(foe)
        .has_effect(Ef::LARGO_FROGSTOMP_SLOW)
        .assert_true();
    s.observe(bkb_foe).stunned.assert_false();
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::FROGSTOMP)
        .assert_in(Interval::data("R4 Frogstomp at 1.8s (2 ticks)", 95..=118));

    s.advance(5.4.s()); // 7.2s: all 7 ticks done (504 * 0.72625 = 366)!
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::FROGSTOMP)
        .assert_in(Interval::data(
            "R4 Frogstomp full 7 ticks (504 raw vs Lion MR)",
            356..=378,
        ));
    // BKB Lion took 7 ticks * (72 * 0.2905 = 21) = ~146!
    s.observe_damage_since(m0, bkb_foe)
        .by_ability(Ab::FROGSTOMP)
        .assert_in(Interval::data(
            "R4 Frogstomp 7 ticks through BKB (504 * 0.2905 = 146)",
            135..=160,
        ));

    // 2. Train L10R (+15 dmg -> 87) + prereqs + L25L (x2 ticks=14, x0.5 interval=0.5s) -> 1218 * 0.72625 = ~885!
    s.hero(largo)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<6>())
        .refresh();
    let m1 = s.checkpoint();
    s.hero(largo)
        .cast_on(Ab::FROGSTOMP, arena_east(300))
        .until_cast();
    s.advance(7.8.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::FROGSTOMP)
        .assert_in(Interval::data(
            "R4 + L10R + L25L Frogstomp 14x87 = 1218 raw (~885 vs Lion MR)",
            855..=915,
        ));
}

#[test]
fn frogstomp_gleipnir_widens_radius_350_to_410() {
    // Gleipnir (+60 AoE in 7.42a) widens Frogstomp radius 350 -> 410 (+24 hull = 434; target at 405u).
    // Wait for first Frogstomp (7s) to finish before casting the Gleipnir Frogstomp so the 2nd window
    // measures exactly 1 stomp (52 dmg) cleanly!
    let (mut s, [largo, foe]) = largo_passive_vs(HeroId::LION, 405, 10, &[(Ab::FROGSTOMP, 4)]);
    s.hero(foe).item(ItemId::HEART);

    let m0 = s.checkpoint();
    s.hero(largo)
        .cast_on(Ab::FROGSTOMP, arena_east(0))
        .until_cast();
    s.advance(7.2.s());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::FROGSTOMP)
        .assert_eq(0);

    s.hero(largo).item("item_gungir").refresh();
    let m1 = s.checkpoint();
    s.hero(largo)
        .cast_on(Ab::FROGSTOMP, arena_east(0))
        .until_cast();
    s.advance(1.0.s()); // 1 stomp at 0.5s -> 72 * 0.72625 = ~52!
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::FROGSTOMP)
        .assert_in(Interval::data(
            "Gleipnir widens Frogstomp 350 -> 410 to hit 405u (1 stomp ~52)",
            48..=58,
        ));
}

#[test]
fn frogstomp_kaya_backpack_mid_zone_reads_spell_amp_dynamically() {
    // Frogstomp checks spell amp dynamically on each stomp!
    // Control: Kaya carried for all 7 ticks -> 504 * 1.10 * 0.72625 = ~403.
    // Test: backpack Kaya after 0.8s (1 tick amplified ~58 + 6 ticks unamplified ~314 = ~372).
    let (mut s, [largo, foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(10)
            .learn(Ab::FROGSTOMP, 4)
            .item(ItemId::KAYA),
        Seat::dire(HeroId::LION)
            .east(300)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: Kaya (+8% spell amp in 7.42a) carried full duration (7 * 56 = 392).
    let m_ctrl = s.checkpoint();
    s.hero(largo)
        .cast_on(Ab::FROGSTOMP, arena_east(300))
        .until_cast();
    s.advance(7.2.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::FROGSTOMP)
        .assert_in(Interval::data(
            "R4 Frogstomp with carried Kaya +8% (7 * 56 = 392)",
            386..=399,
        ));

    // Backpack Kaya at 0.8s (after 1st stomp at 0.5s) -> drops remaining 6 stomps to unamped (~371)!
    s.hero(largo).refresh();
    let m_bp = s.checkpoint();
    s.hero(largo)
        .cast_on(Ab::FROGSTOMP, arena_east(300))
        .until_cast();
    s.advance(800.ms());
    s.hero(largo).backpack(ItemId::KAYA, 0);
    s.advance(6.4.s());
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::FROGSTOMP)
        .assert_in(Interval::data(
            "Frogstomp with Kaya backpacked after tick 1 (~58 + 6*52 = ~371)",
            362..=382,
        ));
}

#[test]
fn croak_of_genius_mana_discount_reverb_no_double_mr_l15r_and_dispel() {
    // R4 Croak of Genius: 15% mana cost reduction (R4 Catchy Lick 95 -> ~81),
    // 40% of post-MR spell damage reverberated over 5s (no double MR!), basic dispellable by Lotus Orb,
    // L15R (Slot 3): +1% target max HP per second!
    let (mut s, [largo, foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(15)
            .learn(Ab::CATCHY_LICK, 4)
            .learn(Ab::CROAK_OF_GENIUS, 4),
        Seat::dire(HeroId::LION)
            .east(350)
            .item(ItemId::CLOAK)
            .item(ItemId::CLOAK)
            .item(ItemId::HEART)
            .item(ItemId::LOTUS_ORB),
    ])
    .passive()
    .build();

    // 1. Cast Croak on self, cast Catchy Lick -> 15% mana discount & 5s reverb (~40% of post-MR hit)!
    // L15 Largo INT = 57 -> max mana = 759. Croak (40) + Catchy Lick (95 * 0.85 = 80.75) -> ~638 mana.
    s.hero(largo)
        .cast_on(Ab::CROAK_OF_GENIUS, largo)
        .until_effect(largo, Ef::LARGO_CROAK_OF_GENIUS_BUFF);
    let m_hit = s.checkpoint();
    s.hero(largo)
        .cast_on(Ab::CATCHY_LICK, foe)
        .until_damage_on(foe);
    s.observe(largo).mana.assert_in(Interval::data(
        "Croak 15% mana reduction: 759 - 40 - ~81 = ~638",
        635..=643,
    ));
    // Lion + 2 Cloaks (18% each): MR = 1 - 0.72625 * 0.82 * 0.82 = 51.17% (mult 0.4883).
    // Catchy Lick 340 * 0.4883 = ~167 post-MR; 40% reverb over 5s (NO double MR!) = ~67 total!
    s.advance(5.5.s());
    s.observe_damage_since(m_hit, foe)
        .by_ability(Ab::CATCHY_LICK)
        .assert_in(Interval::data(
            "Catchy Lick vs double-Cloak (18%) Lion (~167)",
            162..=172,
        ));
    s.observe_damage_since(m_hit, foe)
        .by_ability(Ab::CROAK_OF_GENIUS)
        .assert_in(Interval::data(
            "Croak 40% reverb without double MR (~67 vs ~33 if double MR)",
            60..=74,
        ));

    // 2. Basic dispel (Lotus Orb) clears Croak reverb debuff mid-DoT (wait 400ms past Catchy Lick 0.3s pull stun)!
    s.hero(largo).refresh();
    s.hero(largo)
        .cast_on(Ab::CATCHY_LICK, foe)
        .until_effect(foe, Ef::LARGO_CROAK_OF_GENIUS_DEBUFF);
    s.advance(450.ms());
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::LARGO_CROAK_OF_GENIUS_DEBUFF)
        .assert_false();

    // 3. L15R (Slot 3) adds +1% target max HP/s Magical over 5s (68 * 0.4883 = 33 -> 67 + 33 = 100)!
    s.hero(largo)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<3>())
        .refresh();
    s.advance(5.2.s()); // let Lotus Orb expire on foe
    let m_tal = s.checkpoint();
    s.hero(largo)
        .cast_on(Ab::CATCHY_LICK, foe)
        .until_damage_on(foe);
    s.advance(5.5.s());
    s.observe_damage_since(m_tal, foe)
        .by_ability(Ab::CROAK_OF_GENIUS)
        .assert_in(Interval::data(
            "Croak + L15R +1% max HP/s Magical reverb (~67 + ~33 = ~100)",
            94..=108,
        ));
}

#[test]
fn croak_of_genius_ally_mana_spend_shortens_duration_but_self_cast_does_not() {
    // R1 Croak of Genius base duration = 15s (L10 Encore +25% -> 18.75s).
    // Each mana-spending spell cast by a Croak-buffed ALLY trims 0.5s (4 Hexes -> 16.75s),
    // while Largo's own spells under self-Croak do NOT (4 Catchy Licks -> still 18.75s).
    // Reads are taken after the casts (dotaoss 0.3s / 1.1s of casting, live ~1.2s each),
    // so each one sits >= 0.35s away from both the 16.75s and the 18.75s expiry in both engines.
    let (mut s, [largo, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(10)
            .learn(Ab::CROAK_OF_GENIUS, 1)
            .learn(Ab::CATCHY_LICK, 1),
        Seat::rad(HeroId::LION)
            .east(150)
            .level(10)
            .learn(Ab::HEX, 1),
        Seat::dire(HeroId::LION).east(450).item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Croak on ally, ally casts Hex 4 times (-2.0s -> 16.75s).
    s.hero(largo)
        .cast_on(Ab::CROAK_OF_GENIUS, ally)
        .until_effect(ally, Ef::LARGO_CROAK_OF_GENIUS_BUFF);
    for _ in 0..4 {
        s.hero(ally).cast_on(Ab::HEX, foe).until_cast();
        s.hero(ally).refresh();
    }
    // Control at casts + 14.0s (14.3..=15.4s into the buff): still active.
    s.advance(14.s());
    s.observe(ally)
        .has_effect(Ef::LARGO_CROAK_OF_GENIUS_BUFF)
        .assert_true();
    // At casts + 17.0s (17.3..=18.4s): the shortened 16.75s Croak has expired; an unshortened one would not have.
    s.advance(3.s());
    s.observe(ally)
        .has_effect(Ef::LARGO_CROAK_OF_GENIUS_BUFF)
        .assert_false();

    // 2. Self-Croak, Largo casts Catchy Lick 4 times: duration stays 18.75s.
    s.hero(largo).refresh();
    s.hero(largo)
        .cast_on(Ab::CROAK_OF_GENIUS, largo)
        .until_effect(largo, Ef::LARGO_CROAK_OF_GENIUS_BUFF);
    for _ in 0..4 {
        s.hero(largo).cast_on(Ab::CATCHY_LICK, foe).until_cast();
        s.hero(largo).refresh();
    }
    // At casts + 16.5s (17.6..=17.8s into the buff): a 16.75s Croak would be gone, the full 18.75s one is not.
    s.advance(16.5.s());
    s.observe(largo)
        .has_effect(Ef::LARGO_CROAK_OF_GENIUS_BUFF)
        .assert_true();
    // Control at casts + 18.1s (19.2..=19.4s): the full-length self-Croak has expired.
    s.advance(1.6.s());
    s.observe(largo)
        .has_effect(Ef::LARGO_CROAK_OF_GENIUS_BUFF)
        .assert_false();
}

#[test]
fn catchy_lick_does_not_shove_largo() {
    let (mut s, [largo, far, near]) = TestServer::arena([
        Seat::rad(HeroId::LARGO).level(7).learn(Ab::CATCHY_LICK, 4),
        Seat::dire(HeroId::PUDGE).east(600),
        Seat::dire(HeroId::PUDGE).offset(0, 300),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    // Control: a target that lands clear of him leaves him where he stands.
    s.hero(largo).cast_on(Ab::CATCHY_LICK, far).until_cast();
    s.advance(1.s());
    s.observe(largo).pos.assert_eq(ARENA_WEST);

    s.hero(largo).refresh_hero(true, true);
    s.hero(largo).cast_on(Ab::CATCHY_LICK, near).until_cast();
    s.advance(1.s());
    s.observe(largo).pos.assert_eq(ARENA_WEST);
}

/// Frogstomp's slow lingers for 0.5s after a victim leaves the zone and after the final stomp.
/// Control: inside the zone at +0.8s both engines slow Lion to 203 MS; 0.8s after leaving both
/// engines clear the slow back to 290 MS.
#[test]
fn largo_frogstomp_slow_lingers_after_leaving_and_after_final_stomp() {
    let (mut s, [largo, leaver, stayer]) = TestServer::arena([
        Seat::rad(HeroId::LARGO).level(10).learn(Ab::FROGSTOMP, 4),
        Seat::dire(HeroId::LION).east(300).item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(300, 100)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(largo)
        .cast_on(Ab::FROGSTOMP, arena_east(300))
        .until_cast();
    s.advance(0.8.s());
    // Control: both enemies are slowed inside Frogstomp.
    s.observe(leaver)
        .has_effect(Ef::LARGO_FROGSTOMP_SLOW)
        .assert_true();
    s.observe(leaver).move_speed.assert_eq(fx(203));

    // Move leaver out of the zone: 0.25s later slow still lingers at 203 MS; by 0.8s it clears.
    s.hero(leaver).at(arena_east(1200)).hold();
    s.advance(0.25.s());
    s.observe(leaver)
        .has_effect(Ef::LARGO_FROGSTOMP_SLOW)
        .assert_true();
    s.observe(leaver).move_speed.assert_eq(fx(203));
    s.advance(0.55.s());
    s.observe(leaver)
        .has_effect(Ef::LARGO_FROGSTOMP_SLOW)
        .assert_false();
    s.observe(leaver).move_speed.assert_eq(fx(290));

    // 0.3s after the 7th (final) stomp at t=6.5s: slow still lingers on stayer at 203 MS.
    s.advance(5.2.s());
    s.observe(stayer)
        .has_effect(Ef::LARGO_FROGSTOMP_SLOW)
        .assert_true();
    s.observe(stayer).move_speed.assert_eq(fx(203));
}

/// Catchy Lick's pull does not cancel a channeling TP Scroll on either an allied or an enemy hero.
/// Both the enemy Lion (who still takes Catchy Lick damage) and the allied Lion complete their
/// Town Portal Scroll to their respective fountains.
#[test]
fn largo_catchy_lick_preserves_tp_scroll_channel_on_allies_and_enemies() {
    let (mut s, [largo, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO).level(10).learn(Ab::CATCHY_LICK, 4),
        Seat::rad(HeroId::LION)
            .east(300)
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::dire(HeroId::LION)
            .offset(300, 200)
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let rad_fountain = s.fountain_pos(Team::Radiant);
    let dire_fountain = s.fountain_pos(Team::Dire);

    // 1. Enemy hero: takes Catchy Lick damage AND completes TP Scroll to Dire fountain.
    let m_foe = s.checkpoint();
    s.hero(foe)
        .refresh_hero(true, false)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, dire_fountain);
    s.advance(0.6.s());
    s.hero(largo).cast_on(Ab::CATCHY_LICK, foe).until_cast();
    s.advance(2.8.s());
    s.observe_damage_since(m_foe, foe)
        .by_ability(Ab::CATCHY_LICK)
        .assert_in(Interval::data(
            "Control: Catchy Lick lands on channeling enemy Lion (~247 dmg)",
            235..=260,
        ));
    s.observe(foe).pos.assert_within(
        dire_fountain,
        Interval::data(
            "Enemy TP Scroll completes to Dire fountain after Catchy Lick",
            fx(0)..=fx(900),
        ),
    );

    // 2. Allied hero: Catchy Lick keeps TP Scroll alive so ally arrives at Radiant fountain.
    s.hero(largo).refresh_hero(true, true);
    s.hero(ally)
        .refresh_hero(true, false)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, rad_fountain);
    s.advance(0.6.s());
    s.hero(largo).cast_on(Ab::CATCHY_LICK, ally).until_cast();
    s.advance(2.8.s());
    s.observe(ally).pos.assert_within(
        rad_fountain,
        Interval::data(
            "Ally TP Scroll completes to Radiant fountain after Catchy Lick",
            fx(0)..=fx(900),
        ),
    );
}

/// Croak of Genius reverb on an ally is not amplified by Largo's own Kaya & Sange.
/// Control: without Kaya & Sange on Largo, ally Lina's Dagon 1 triggers ~80 Croak reverb in both
/// engines; equipping Kaya & Sange on Largo must keep that ally reverb at ~80 (not ~90).
#[test]
fn largo_croak_of_genius_ally_reverb_ignores_largos_spell_amp() {
    let (mut s, [largo, ally_lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(15)
            .learn(Ab::CROAK_OF_GENIUS, 4),
        Seat::rad(HeroId::LINA)
            .offset(0, 150)
            .level(10)
            .item(ItemId::DAGON),
        Seat::dire(HeroId::LION)
            .east(350)
            .item(ItemId::CLOAK)
            .item(ItemId::CLOAK)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: Largo has no Kaya & Sange -> ally Dagon 1 reverberates ~80.
    s.hero(largo)
        .cast_on(Ab::CROAK_OF_GENIUS, ally_lina)
        .until_effect(ally_lina, Ef::LARGO_CROAK_OF_GENIUS_BUFF);
    let m_ctrl = s.checkpoint();
    s.hero(ally_lina)
        .use_item_on(ItemId::DAGON, foe)
        .until_cast();
    s.advance(5.5.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::CROAK_OF_GENIUS)
        .assert_in(Interval::data(
            "Control: ally Dagon 1 Croak reverb without Kaya on Largo (~80)",
            77..=83,
        ));

    // Equip Kaya & Sange (+10% spell amp) on Largo: ally Dagon 1 reverb stays ~80 (not ~90).
    s.hero(largo)
        .item(ItemId::KAYA_AND_SANGE)
        .refresh_hero(true, true);
    s.hero(ally_lina).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(largo)
        .cast_on(Ab::CROAK_OF_GENIUS, ally_lina)
        .until_effect(ally_lina, Ef::LARGO_CROAK_OF_GENIUS_BUFF);
    let m_kaya = s.checkpoint();
    s.hero(ally_lina)
        .use_item_on(ItemId::DAGON, foe)
        .until_cast();
    s.advance(5.5.s());
    s.observe_damage_since(m_kaya, foe)
        .by_ability(Ab::CROAK_OF_GENIUS)
        .assert_in(Interval::data(
            "Ally Dagon 1 Croak reverb ignores Largo's Kaya & Sange (~80)",
            77..=83,
        ));
}

/// Live 7029: Largo Croak of Genius reverb debuff (`5.0s`) ignores Status Resistance
/// (`largo/definition.rs` omits `.with_fixed_duration()`).
#[test]
fn croak_of_genius_debuff_ignores_status_resistance() {
    let (mut s, [largo, ally_lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(10)
            .learn(Ab::CROAK_OF_GENIUS, 4),
        Seat::rad(HeroId::LINA)
            .east(150)
            .level(10)
            .item(ItemId::DAGON),
        Seat::dire(HeroId::AXE)
            .east(450)
            .level(10)
            .item("item_sange_and_yasha")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(largo)
        .cast_on(Ab::CROAK_OF_GENIUS, ally_lina)
        .until_effect(ally_lina, Ef::LARGO_CROAK_OF_GENIUS_BUFF);
    s.hero(ally_lina)
        .use_item_on(ItemId::DAGON, foe)
        .until_effect(foe, Ef::LARGO_CROAK_OF_GENIUS_DEBUFF);
    // 5.0s fixed duration: at +4.55s (> 4.20s SR-cut), Croak reverb debuff must still be active!
    s.advance(4.55.s());
    s.observe(foe)
        .has_effect(Ef::LARGO_CROAK_OF_GENIUS_DEBUFF)
        .assert_true();
}

/// "Only applies to damage sources affected by spell amplification." The burn of Lina's Slow Burn
/// is a share of damage already amplified and is not amplified again, so it does not reverberate:
/// live 40% of the 157 of Light Strike Array and nothing of the 100 the burn adds.
#[test]
#[ignore = "pv3 RED: Croak of Genius reverberates damage that takes no spell amplification"]
fn croak_of_genius_does_not_reverberate_slow_burn() {
    let (mut s, [largo, lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(12)
            .learn(Ab::CROAK_OF_GENIUS, 4),
        Seat::rad(HeroId::LINA)
            .offset(0, 150)
            .level(10)
            .learn(Ab::LIGHT_STRIKE_ARRAY, 4),
        Seat::dire(HeroId::LION)
            .east(350)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();
    s.hero(largo)
        .cast_on(Ab::CROAK_OF_GENIUS, lina)
        .until_effect(lina, Ef::LARGO_CROAK_OF_GENIUS_BUFF);
    let mark = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(350))
        .until_damage_on(foe);
    s.advance(12.s());
    // Controls: the blast, and the burn it left.
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::LIGHT_STRIKE_ARRAY)
        .assert_in(Interval::data("the blast", 155..=159));
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::SLOW_BURN)
        .assert_in(Interval::data("the burn", 97..=103));
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::CROAK_OF_GENIUS)
        .assert_in(Interval::data("40% of the blast alone", 60..=68));
}

/// Leshrac with Croak of Genius from an ally on him and Pulse Nova running since a moment ago.
fn croaked_pulse_nova() -> (TestServer, dotaoss_testkit::SeatHandle) {
    let (mut s, [largo, leshrac, _]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(12)
            .learn(Ab::CROAK_OF_GENIUS, 1),
        Seat::rad(HeroId::LESHRAC)
            .offset(200, 0)
            .level(12)
            .learn(Ab::PULSE_NOVA, 1),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    s.hero(largo)
        .cast_on(Ab::CROAK_OF_GENIUS, leshrac)
        .until_effect(leshrac, Ef::LARGO_CROAK_OF_GENIUS_BUFF);
    s.hero(leshrac)
        .cast(Ab::PULSE_NOVA)
        .until_effect(leshrac, Ef::LESHRAC_PULSE_NOVA);
    (s, leshrac)
}

/// "When an affected hero spends mana, the remaining buff duration is reduced by 0.5s." The mana
/// Pulse Nova takes every second is spent like any other, so the buff runs out half as fast again.
#[test]
#[ignore = "pv3 RED: the upkeep of Pulse Nova takes nothing off Croak of Genius"]
fn croak_of_genius_is_shortened_by_the_upkeep_of_pulse_nova() {
    let (mut s, leshrac) = croaked_pulse_nova();
    s.advance(8.s());
    // Controls: the buff outlives eight seconds, and Pulse Nova has run through them.
    s.observe(leshrac)
        .has_effect(Ef::LARGO_CROAK_OF_GENIUS_BUFF)
        .assert_true();
    s.advance(5.s());
    s.observe(leshrac)
        .has_effect(Ef::LESHRAC_PULSE_NOVA)
        .assert_true();
    s.observe(leshrac)
        .has_effect(Ef::LARGO_CROAK_OF_GENIUS_BUFF)
        .assert_false();
}

/// The buff cheapens what is cast. Live the mana Pulse Nova takes every second stays what it is,
/// 60 at rank 3, for a Leshrac with the buff as for one without.
#[test]
#[ignore = "pv3 RED: Croak of Genius takes 15% off the upkeep of Pulse Nova"]
fn croak_of_genius_leaves_the_upkeep_of_pulse_nova_whole() {
    let (mut s, [largo, croaked, plain, _]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(12)
            .learn(Ab::CROAK_OF_GENIUS, 4),
        Seat::rad(HeroId::LESHRAC)
            .offset(200, 0)
            .level(12)
            .learn(Ab::PULSE_NOVA, 3),
        Seat::rad(HeroId::LESHRAC)
            .offset(0, 300)
            .level(12)
            .learn(Ab::PULSE_NOVA, 3),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    s.hero(largo)
        .cast_on(Ab::CROAK_OF_GENIUS, croaked)
        .until_effect(croaked, Ef::LARGO_CROAK_OF_GENIUS_BUFF);
    s.hero(croaked)
        .cast(Ab::PULSE_NOVA)
        .until_effect(croaked, Ef::LESHRAC_PULSE_NOVA);
    s.hero(plain)
        .cast(Ab::PULSE_NOVA)
        .until_effect(plain, Ef::LESHRAC_PULSE_NOVA);
    s.set_mana(croaked, 600);
    s.set_mana(plain, 600);
    s.advance(4.5.s());
    s.observe(croaked)
        .has_effect(Ef::LARGO_CROAK_OF_GENIUS_BUFF)
        .assert_true();
    let left = || Interval::data("four times 60 less the regeneration", 366..=380);
    // Control: the Leshrac without the buff.
    s.observe(plain).mana.assert_in(left());
    s.observe(croaked).mana.assert_in(left());
}
