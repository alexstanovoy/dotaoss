//! Static Remnant (Q) and Electric Vortex (W) tests for Storm Spirit:
//! - Static Remnant: ranks 1..=4 mana (70/80/90/100), CD (3.5s -> 2.25s L20L), dmg (100/160/220/280 + L15L +60),
//!   0.75s arming delay, point-targeted walking remnant (`is_point_targeted`), BKB Magical damage,
//!   Gleipnir trigger/damage radius, Kaya drop before detonation, Static Remnant during TP Scroll.
//! - Electric Vortex: ranks 1..=4 mana (60/70/80/90), CD (20/18/16/14s), pull + stun + phased duration
//!   (1.1/1.4/1.7/2.0s + L20R +0.2s), BKB dormant pull/stun activating on expiry, strong dispel,
//!   Linken's & Lotus single-target, Scepter 475u AoE ignoring Linken's & Lotus, Gleipnir Scepter radius,
//!   silenced cast reject.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

#[test]
fn static_remnant_ranks_1_to_4_arming_point_walk_l15l_l20l_and_bkb() {
    let (mut s, [storm, foe]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT).level(20).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(150)
            .level(15)
            .items([ItemId::HEART; 2])
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();

    // L15 Pudge MR ~30.15% (0.6985 mult).
    // Ranks 1..=4: mana 70/80/90/100, CD 3.5s, dmg 100/160/220/280 -> ~70/112/154/196.
    for (dmg_lo, dmg_hi) in [(67, 74), (108, 117), (150, 160), (192, 203)] {
        s.hero(storm)
            .learn(Ab::STATIC_REMNANT, 1)
            .refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(storm)
            .cast_on(Ab::STATIC_REMNANT, ARENA_WEST)
            .until_cast();
        s.observe(storm)
            .ability(Ab::STATIC_REMNANT)
            .cooldown
            .assert_in(Interval::data("Static Remnant 3.5s CD", 3.2.s()..=3.6.s()));
        // During 0.75s arming phase (at 0.50s), remnant has NOT yet detonated.
        s.advance(500.ms());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::STATIC_REMNANT)
            .assert_eq(0);
        s.advance(450.ms());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::STATIC_REMNANT)
            .assert_in(Interval::data(
                "Static Remnant rank damage",
                dmg_lo..=dmg_hi,
            ));
    }

    // L15L (+60 dmg -> 340 raw -> ~238) + L20L (-1.25s CD -> 2.25s) + point-targeted walking remnant to 650u.
    s.hero(foe).at(arena_east(650)).hold();
    s.hero(storm)
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true);
    let m_walk = s.checkpoint();
    s.hero(storm)
        .cast_on(Ab::STATIC_REMNANT, arena_east(650))
        .until_cast();
    s.observe(storm)
        .ability(Ab::STATIC_REMNANT)
        .cooldown
        .assert_in(Interval::data(
            "L20L Static Remnant 2.25s CD",
            2.0.s()..=2.35.s(),
        ));
    // At 0.6s (arming) still 0 dmg; walks at 300 speed ~400u -> triggers by ~2.5s.
    s.advance(600.ms());
    s.observe_damage_since(m_walk, foe)
        .by_ability(Ab::STATIC_REMNANT)
        .assert_eq(0);
    s.advance(2.1.s());
    s.observe_damage_since(m_walk, foe)
        .by_ability(Ab::STATIC_REMNANT)
        .assert_in(Interval::data(
            "Point-cast walking R4 + L15L Static Remnant (~238)",
            234..=245,
        ));

    // BKB reduces Static Remnant Magical damage by 60% (340 * 0.6985 * 0.40 = ~95).
    s.hero(foe)
        .at(arena_east(150))
        .hold()
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(storm).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(storm)
        .cast_on(Ab::STATIC_REMNANT, ARENA_WEST)
        .until_cast();
    s.advance(950.ms());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::STATIC_REMNANT)
        .assert_in(Interval::data(
            "R4+L15L Static Remnant vs BKB (~95)",
            90..=102,
        ));
}

#[test]
fn static_remnant_kaya_drop_before_detonation_uses_current_spell_amp() {
    let (mut s, [storm, foe]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .level(10)
            .learn(Ab::STATIC_REMNANT, 4)
            .item(ItemId::KAYA)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(150)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    // Control WITH Kaya held: 280 * 1.06 * 0.6985 = ~208 in both engines; max_mana=951.
    s.observe(storm).max_mana.assert_eq(951);
    let m_held = s.checkpoint();
    s.hero(storm)
        .cast_on(Ab::STATIC_REMNANT, ARENA_WEST)
        .until_cast();
    s.advance(950.ms());
    s.observe_damage_since(m_held, foe)
        .by_ability(Ab::STATIC_REMNANT)
        .assert_in(Interval::data(
            "Static Remnant with Kaya held (~208)",
            204..=214,
        ));

    // Drop Kaya during 0.75s arming delay: max_mana drops 951 -> 759 BEFORE detonation,
    // so live Dota uses current 0% spell amp (act=196).
    s.hero(storm).refresh_hero(true, true);
    let m_drop = s.checkpoint();
    s.hero(storm)
        .cast_on(Ab::STATIC_REMNANT, ARENA_WEST)
        .until_cast();
    s.hero(storm).drop_item(ItemId::KAYA, arena_offset(0, 60));
    s.advance(250.ms());
    s.observe(storm).max_mana.assert_eq(759);
    s.advance(750.ms());
    s.observe_damage_since(m_drop, foe)
        .by_ability(Ab::STATIC_REMNANT)
        .assert_in(Interval::data(
            "Static Remnant after dropping Kaya before detonation (~196)",
            193..=201,
        ));
}

#[test]
fn static_remnant_gleipnir_radius_widens_trigger() {
    let (mut s, [storm, foe]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .level(7)
            .learn(Ab::STATIC_REMNANT, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(290).level(10).passive(),
    ])
    .build();

    // Bare trigger radius = 235 (+24 hull = 259 < 290): does NOT trigger at 290u.
    let m0 = s.checkpoint();
    s.hero(storm)
        .cast_on(Ab::STATIC_REMNANT, ARENA_WEST)
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::STATIC_REMNANT)
        .assert_eq(0);

    // With Gleipnir (+75 AoE -> 310 trigger radius): triggers at 290u.
    s.hero(storm).item("item_gungir").refresh_hero(true, true);
    let m1 = s.checkpoint();
    s.hero(storm)
        .cast_on(Ab::STATIC_REMNANT, ARENA_WEST)
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::STATIC_REMNANT)
        .assert_in(Interval::data(
            "Gleipnir Static Remnant triggers at 290u",
            180..=220,
        ));
}

#[test]
fn electric_vortex_ranks_1_to_4_pull_stun_phased_l20r_dispel_bkb_scepter_linkens_and_lotus() {
    let (mut s, [storm, foe, foe2]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT).level(20).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(260)
            .level(15)
            .item("item_black_king_bar")
            .item("item_sphere")
            .item("item_lotus_orb")
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(arena_offset(0, 350))
            .level(15)
            .passive(),
    ])
    .build();

    // 1. Single-target Electric Vortex blocked by Linken's Sphere!
    s.hero(storm)
        .learn(Ab::ELECTRIC_VORTEX, 1)
        .refresh_hero(true, true);
    s.hero(storm).cast_on(Ab::ELECTRIC_VORTEX, foe).until_cast();
    s.observe(foe)
        .has_effect(Ef::ELECTRIC_VORTEX_PULL)
        .assert_false();
    s.observe(foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's triggered by single-target Vortex",
            10.0.s()..=14.0.s(),
        ));

    // 2. Ranks 1..=4 CD (20/18/16/14s), stun + phased + pull toward Storm Spirit, strong dispellable!
    for (rank_up, cd_secs) in [(false, 20u64), (true, 18), (true, 16), (true, 14)] {
        if rank_up {
            s.hero(storm).learn(Ab::ELECTRIC_VORTEX, 1);
        }
        s.hero(foe).at(arena_east(260)).hold();
        s.hero(storm).at(ARENA_WEST).hold().refresh_hero(true, true);
        s.hero(storm)
            .cast_on(Ab::ELECTRIC_VORTEX, foe)
            .until_effect(foe, Ef::ELECTRIC_VORTEX_PULL);
        s.observe(storm)
            .ability(Ab::ELECTRIC_VORTEX)
            .cooldown
            .assert_in(Interval::data(
                "Electric Vortex rank CD",
                (cd_secs * 1000 - 300).ms()..=(cd_secs * 1000).ms(),
            ));
        s.advance(250.ms());
        s.observe(foe).stunned.assert_true();
        s.observe(foe).phased.assert_true();
        // Strong dispel clears Electric Vortex.
        s.dispel(foe, true, false);
        s.observe(foe)
            .has_effect(Ef::ELECTRIC_VORTEX_PULL)
            .assert_false();
        s.observe(foe).stunned.assert_false();
    }

    // 3. L20R (+0.2s duration -> 2.2s at R4): still stunned at 2.05s, ended by 2.45s.
    s.hero(foe).at(arena_east(260)).hold();
    s.hero(storm)
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true)
        .cast_on(Ab::ELECTRIC_VORTEX, foe)
        .until_effect(foe, Ef::ELECTRIC_VORTEX_PULL);
    s.advance(2.05.s());
    s.observe(foe).stunned.assert_true();
    s.advance(450.ms());
    s.observe(foe).stunned.assert_false();

    // 4. Lotus reflects single-target Electric Vortex back onto Storm Spirit (run before Scepter!).
    s.hero(foe)
        .at(arena_east(260))
        .hold()
        .use_item_on("item_lotus_orb", foe)
        .until_cast();
    s.hero(storm).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(storm)
        .cast_on(Ab::ELECTRIC_VORTEX, foe)
        .until_effect(foe, Ef::ELECTRIC_VORTEX_PULL);
    s.observe(storm)
        .has_effect(Ef::ELECTRIC_VORTEX_PULL)
        .assert_true();
    s.dispel(foe, true, false);
    s.dispel(storm, true, false);
    s.advance(6.2.s());

    // 5. Scepter AoE Electric Vortex (475u no-target): pulls BOTH foe and foe2, ignores Linken's & Lotus!
    s.hero(foe)
        .at(arena_east(260))
        .hold()
        .refresh_hero(true, true)
        .use_item_on("item_lotus_orb", foe)
        .until_cast();
    s.hero(foe2).at(arena_offset(0, 350)).hold();
    s.hero(storm)
        .scepter()
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true)
        .cast(Ab::ELECTRIC_VORTEX)
        .until_effect(foe, Ef::ELECTRIC_VORTEX_PULL);
    s.observe(foe2)
        .has_effect(Ef::ELECTRIC_VORTEX_PULL)
        .assert_true();
    s.observe(storm)
        .has_effect(Ef::ELECTRIC_VORTEX_PULL)
        .assert_false();
    s.observe(foe)
        .item("item_sphere")
        .cooldown
        .assert_eq(0.ms());
    s.dispel(foe, true, false);
    s.dispel(foe2, true, false);

    // 6. Scepter Vortex with Gleipnir (+75 AoE -> 550u) hits foe2 at 535u east (outside bare 475+24+24=523).
    s.hero(foe2).at(arena_east(535)).hold();
    s.hero(storm)
        .refresh_hero(true, true)
        .cast(Ab::ELECTRIC_VORTEX)
        .until_cast();
    s.observe(foe2)
        .has_effect(Ef::ELECTRIC_VORTEX_PULL)
        .assert_false();
    s.hero(storm)
        .item("item_gungir")
        .refresh_hero(true, true)
        .cast(Ab::ELECTRIC_VORTEX)
        .until_cast();
    s.observe(foe2)
        .has_effect(Ef::ELECTRIC_VORTEX_PULL)
        .assert_true();
    s.dispel(foe, true, false);
    s.dispel(foe2, true, false);

    // 7. BKB (9s first use) blocks Vortex stun while active; cast at 7.8s -> activates on BKB expiry!
    s.hero(foe)
        .at(arena_east(260))
        .hold()
        .use_item("item_black_king_bar")
        .until_cast();
    s.advance(7.8.s());
    s.hero(storm)
        .refresh_hero(true, true)
        .cast(Ab::ELECTRIC_VORTEX)
        .until_cast();
    s.observe(foe).stunned.assert_false();
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    s.advance(100.ms());
    s.observe(foe).stunned.assert_true();
}

#[test]
fn electric_vortex_silenced_cast_rejected() {
    let (mut s, [storm, foe]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .level(7)
            .learn(Ab::ELECTRIC_VORTEX, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(260)
            .item("item_orchid")
            .passive(),
    ])
    .build();

    // Control: unsilenced, the same order is taken in both engines.
    s.hero(storm).cast_on(Ab::ELECTRIC_VORTEX, foe).until_cast();
    s.dispel(foe, true, true);
    s.hero(storm).refresh_hero(true, true);
    s.observe(storm)
        .ability(Ab::ELECTRIC_VORTEX)
        .cooldown
        .assert_eq(0.s());
    s.hero(foe).use_item_on("item_orchid", storm).until_cast();
    s.observe(storm).silenced.assert_true();
    s.hero(storm)
        .try_cast_on(Ab::ELECTRIC_VORTEX, foe)
        .expect_any_rejected();
}

/// Whom the Vortex pulls all the way in is set down beside Storm Spirit, who stays where he stood.
#[test]
fn electric_vortex_does_not_shove_storm_spirit() {
    let (mut s, [storm, pudge]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .level(20)
            .learn(Ab::ELECTRIC_VORTEX, 4),
        Seat::dire(HeroId::PUDGE).east(280).level(20),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(storm)
        .cast_on(Ab::ELECTRIC_VORTEX, pudge)
        .until_cast();
    s.advance(1.8.s());
    // Control: pulled in, still held.
    s.observe(pudge).stunned.assert_true();
    s.observe(storm).pos.assert_eq(ARENA_WEST);
    s.advance(1.s());
    s.observe(storm).pos.assert_eq(ARENA_WEST);
}

#[test]
fn static_remnant_walks_immediately_while_arming() {
    // Live Dota 7029: a point-targeted Static Remnant starts walking immediately on cast rather
    // than waiting out its 0.75 s arming delay before moving: aimed at a foe 546 u away
    // (`(350, -420)`), it detonates at ~0.83 s (25 ticks), well before 1.15 s!
    let (mut s, [storm, close_foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .level(25)
            .learn(Ab::STATIC_REMNANT, 4),
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .level(15)
            .items([ItemId::HEART; 2]),
        Seat::dire(HeroId::PUDGE)
            .at(arena_offset(350, -420))
            .level(15)
            .items([ItemId::HEART; 2]),
    ])
    .passive()
    .build();

    // Control: cast directly at caster's feet beside close_foe (120 u < 235 u trigger):
    // detonates right after the 0.75 s arming delay (by 1.0 s) in both engines.
    let m_ctrl = s.checkpoint();
    s.hero(storm)
        .cast_on(Ab::STATIC_REMNANT, ARENA_WEST)
        .until_cast();
    s.advance(1.0.s());
    s.observe_damage_since(m_ctrl, close_foe)
        .by_ability(Ab::STATIC_REMNANT)
        .assert_in(Interval::data(
            "Control: feet remnant detonates by 1.0 s",
            190..=205,
        ));

    // Move close_foe out of the way, cast Static Remnant at far_foe (546 u away):
    // Live walks immediately and detonates at ~0.83 s (well before 1.15 s)!
    s.hero(close_foe).at(arena_east(1200)).hold();
    s.hero(storm).refresh_hero(true, true);
    s.advance(100.ms());
    let m_far = s.checkpoint();
    s.hero(storm)
        .cast_on(Ab::STATIC_REMNANT, arena_offset(350, -420))
        .until_cast();
    s.advance(1.15.s());
    s.observe_damage_since(m_far, far_foe)
        .by_ability(Ab::STATIC_REMNANT)
        .assert_in(Interval::data(
            "Point-targeted Static Remnant walks while arming and detonates at 546 u by 1.15 s",
            190..=205,
        ));
}

#[test]
#[ignore = "pv3 RED: a Static Remnant that runs out harms nobody (live 0; dotaoss 193)"]
fn static_remnant_that_runs_out_harms_nobody() {
    // Live: Lion stands 285 units off, past the 235 that set it off and inside the 300 of its
    // blast, and is not hurt as its 12 s end.
    let (mut s, [storm, lion]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .level(18)
            .learn(Ab::STATIC_REMNANT, 4),
        Seat::dire(HeroId::LION).east(290).level(10),
    ])
    .passive()
    .build();
    let cast = s.checkpoint();
    s.hero(storm)
        .cast_on(Ab::STATIC_REMNANT, arena_east(5))
        .until_cast();
    s.advance(13.s());
    s.observe_damage_since(cast, lion)
        .by_ability(Ab::STATIC_REMNANT)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: a Scepter's Electric Vortex passes an invisible hero by (live not pulled; dotaoss pulled)"]
fn electric_vortex_of_a_scepter_passes_an_invisible_hero_by() {
    // Live: of two heroes in reach, Lina is pulled and Lion under his Shadow Blade is not.
    let (mut s, [storm, lion, lina]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .level(18)
            .learn(Ab::ELECTRIC_VORTEX, 4)
            .scepter(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(10)
            .item("item_invis_sword"),
        Seat::dire(HeroId::LINA).offset(0, 350).level(10),
    ])
    .passive()
    .build();
    s.hero(lion).use_item("item_invis_sword").until_cast();
    s.advance(500.ms());
    s.observe(lion).invisible.assert_true();
    s.hero(storm).cast(Ab::ELECTRIC_VORTEX).until_cast();
    s.advance(100.ms());
    s.observe(lina).stunned.assert_true();
    s.observe(lion).stunned.assert_false();
}
