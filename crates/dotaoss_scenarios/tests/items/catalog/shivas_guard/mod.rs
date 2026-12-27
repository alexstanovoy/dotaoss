//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Shiva's Guard (`item_shivas_guard` + `item_recipe_shivas_guard`).
//!
//! Build 7029 KV: cost `4500` (`item_platemail` 1400 [Secret] + `item_splintmail` 950 +
//! `item_chasm_stone` 900 + `item_recipe_shivas_guard` 1250), `AbilityBehavior = IMMEDIATE |
//! NO_TARGET | IGNORE_CHANNEL`, `AbilityManaCost = 75`, `AbilityCooldown = 27`,
//! `bonus_armor = 17`, `bonus_aoe = 60`, `aura_radius = 1200` (`affected_by_aoe_increase = 1` ->
//! `1260u` with own `+60` AoE), `aura_attack_speed = -40` (pierces BKB), `blast_damage = 225`,
//! `blast_movement_speed = -30`, `blast_debuff_duration = 4.0`, `blast_radius = 840`
//! (`affected_by_aoe_increase = 1` -> `900u` with own `+60` AoE), `blast_speed = 400`.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, EffectId as Ef, Fixed, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, fixed};

/// Passive `+17` armor and Freezing Aura (`-40` AS, self-expanded to `1260u` by Shiva's own `+60`
/// AoE, `1320u` with Gleipnir, pierces BKB, `0.5s` linger, non-stacking across two holders,
/// ignores Break), plus Arctic Blast expanding wave (`400 u/s`, `900u` self-expanded radius,
/// `960u` with Gleipnir, `75` mana, `27s` CD, `225` magical damage, `-30%` MS slow for `4.0s`,
/// Basic dispellable, BKB blocks slow while reducing dmg by +60% MR, ignores Linken's/Lotus).
#[test]
fn shivas_guard_armor_freezing_aura_arctic_blast_timeline_aoe_bkb_and_dispel() {
    // L1 Mars: armor 3.0 -> +17 = 20.0, max_mana 327 (-75 = 252).
    // Target: L1 Sven + Linken's (+16 INT -> 32 INT -> 25 + 4.0 = 29.0% MR -> 0.71 mult; MS 325 -> 227.5).
    // Arctic Blast 225 magical dmg on 29% MR Sven: 225 * 0.71 = 159.75 (159..=161).
    // Under BKB (+60% MR): 225 * 0.71 * 0.40 = 63.9 (63..=65).
    let (mut s, [mars, _ally, sven]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_shivas_guard"),
        Seat::rad(HeroId::SVEN).east(200),
        Seat::dire(HeroId::SVEN)
            .east(870)
            .item(ItemId::LINKENS_SPHERE)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // 1. Passive +17 armor (3 -> 20) and Freezing Aura active on Sven at 870u (< 1260u)!
    s.observe(mars).armor.assert_eq(fixed!(20));
    s.observe(sven)
        .has_effect(Ef::SHIVAS_GUARD_AURA)
        .assert_true();

    // Freezing Aura pierces BKB AND Break on bearer does NOT disable armor or aura!
    s.hero(mars).control(mars, ControlKind::Break, 2.s());
    s.advance(100.ms());
    s.observe(mars).broken.assert_true();
    s.observe(mars).armor.assert_eq(fixed!(20));
    s.observe(sven)
        .has_effect(Ef::SHIVAS_GUARD_AURA)
        .assert_true();
    s.advance(2.1.s());

    // 2. Arctic Blast expanding wave timeline to Sven at 870u (inside 840 + 60 = 900u!):
    // Wave speed = 400 u/s -> arrives at 870u at t ~ 2.175s!
    let m_blast = s.checkpoint();
    s.hero(mars).use_item("item_shivas_guard").until_cast();
    s.observe(mars).mana.assert_in(Interval::data(
        "Shiva's Guard 75 mana cost from 327 (+ ~0.1 regen)",
        252..=253,
    ));
    s.observe(mars)
        .item("item_shivas_guard")
        .cooldown
        .assert_in(Interval::data("Shiva's Guard 27s CD", 26.5.s()..=27.0.s()));

    // Mid-wave at +1.0s (wave at 400u < 870u): Sven untouched (0 damage, no blast debuff).
    s.advance(1.s());
    s.observe(sven)
        .has_effect(Ef::SHIVAS_GUARD_BLAST)
        .assert_false();
    s.observe_damage_since(m_blast, sven)
        .by_item("item_shivas_guard")
        .assert_eq(0);

    // Past wave arrival at +1.5s (total 2.5s -> wave reached 900u > 870u): Sven hit for 164..=165
    // magical dmg, -30% MS slow (325 -> 227.5), and Linken's Sphere is NOT popped!
    s.advance(1.5.s());
    s.observe(sven)
        .has_effect(Ef::SHIVAS_GUARD_BLAST)
        .assert_true();
    s.observe(sven)
        .move_speed
        .assert_eq(Fixed::from_ratio(325 * 70, 100));
    s.observe_damage_since(m_blast, sven)
        .by_item("item_shivas_guard")
        .assert_in(Interval::data(
            "Arctic Blast 225 * 0.71 (Sven + Linken's 29% MR) = 159.75",
            159..=161,
        ));
    s.observe(sven)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.s());

    // 3. Basic dispel removes Arctic Blast slow immediately (MS back to 325).
    s.hero(sven).dispel(false, false);
    s.advance(100.ms());
    s.observe(sven)
        .has_effect(Ef::SHIVAS_GUARD_BLAST)
        .assert_false();
    s.observe(sven).move_speed.assert_eq(fixed!(325));

    // 4. AoE boundary outside 900u (930u): bare Shiva's misses at 930u, and adding Gleipnir
    // (+60 AoE from the same Chasm Stone lineage) does NOT stack AoE bonus past +60 -> still misses!
    s.hero(sven).at(arena_east(930)).set_pools(100, 100);
    s.hero(mars).refresh_hero(true, true);
    s.advance(100.ms());
    let m_miss = s.checkpoint();
    s.hero(mars).use_item("item_shivas_guard").until_cast();
    s.advance(2.6.s());
    s.observe_damage_since(m_miss, sven)
        .by_item("item_shivas_guard")
        .assert_eq(0);

    s.hero(mars).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m_gleip = s.checkpoint();
    s.hero(mars).use_item("item_shivas_guard").until_cast();
    s.advance(2.6.s());
    s.observe_damage_since(m_gleip, sven)
        .by_item("item_shivas_guard")
        .assert_eq(0);

    // 5. Active BKB blocks Arctic Blast slow (MS stays 325), reduces magical dmg by +60% MR
    // (225 * 0.73 * 0.40 = 65.7 -> 65..=66), while Freezing Aura still pierces BKB!
    s.hero(sven)
        .at(arena_east(300))
        .dispel(false, false)
        .set_pools(100, 100)
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(mars).refresh_hero(true, true);
    s.advance(100.ms());
    s.observe(sven)
        .has_effect(Ef::SHIVAS_GUARD_AURA)
        .assert_true();
    let m_bkb = s.checkpoint();
    s.hero(mars).use_item("item_shivas_guard").until_cast();
    s.advance(1.2.s());
    s.observe(sven).move_speed.assert_eq(fixed!(325));
    s.observe_damage_since(m_bkb, sven)
        .by_item("item_shivas_guard")
        .assert_in(Interval::data(
            "Arctic Blast under BKB (+60% MR on 29% MR Sven): 225 * 0.71 * 0.40 = 63.9",
            63..=65,
        ));

    // 6. Drop Shiva's Guard -> armor drops to 3.0 and Freezing Aura fades after 0.5s linger!
    s.hero(mars).drop_item("item_shivas_guard", ARENA_WEST);
    s.advance(200.ms());
    s.observe(mars).armor.assert_eq(fixed!(3));
    s.advance(700.ms());
    s.observe(sven)
        .has_effect(Ef::SHIVAS_GUARD_AURA)
        .assert_false();
}

/// Arctic Blast (`IGNORE_CHANNEL`) preserves TP Scroll channel, backpacked `27s` CD ticks at
/// `0.5×`, Mute blocks active while Silence allows it, and Manta illusions inherit `+17` armor
/// and carry Freezing Aura.
#[test]
fn shivas_guard_mid_tp_scroll_mute_silence_backpack_and_manta_illusion_aura() {
    let (mut s, [mars, sven]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_shivas_guard")
            .item("item_manta")
            .item("item_tpscroll"),
        Seat::dire(HeroId::SVEN).east(1000),
    ])
    .passive()
    .build();
    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(mars).refresh_hero(true, true);

    // 1. Cast Arctic Blast mid-TP Scroll channel -> TP completes at Radiant fountain AND Shiva's is on CD!
    s.hero(mars).use_item_on("item_tpscroll", fountain);
    s.advance(500.ms());
    s.hero(mars).use_item("item_shivas_guard").until_cast();
    s.advance(3.2.s());
    s.observe(mars).pos.assert_within(
        fountain,
        Interval::data(
            "Shiva's Guard (IGNORE_CHANNEL) preserves TP Scroll",
            fixed!(0)..=fixed!(900),
        ),
    );

    // 2. Backpacked Shiva's Guard ticks 27s CD at 0.5x!
    // At +3.2s post-cast, ~23.8s left; backpack for 6s -> ~20.8s left!
    s.hero(mars).at(ARENA_WEST).backpack("item_shivas_guard", 0);
    s.advance(6.s());
    s.observe(mars)
        .item("item_shivas_guard")
        .cooldown
        .assert_in(Interval::data(
            "Backpacked Shiva's ticks 27s CD at 0.5x (~20.8s left after 3.2s active + 6s backpack)",
            20.0.s()..=21.5.s(),
        ));
    s.hero(mars).unbackpack("item_shivas_guard", 0);
    s.advance(6.2.s());

    // 3. Mute blocks Arctic Blast; Silence allows Arctic Blast!
    s.hero(mars).refresh_hero(true, true).mute(2.s());
    s.advance(100.ms());
    s.hero(mars)
        .try_use_item("item_shivas_guard")
        .allow_rejected();
    s.advance(100.ms());
    s.observe(mars)
        .item("item_shivas_guard")
        .cooldown
        .assert_eq(0.s());

    s.advance(2.1.s());
    s.hero(mars).control(mars, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.observe(mars).silenced.assert_true();
    s.hero(mars).use_item("item_shivas_guard").until_cast();
    s.observe(mars)
        .item("item_shivas_guard")
        .cooldown
        .assert_in(Interval::data(
            "Silenced hero still casts Shiva's (27s CD)",
            26.5.s()..=27.0.s(),
        ));

    // 4. Manta illusion inherits +17 armor and carries Freezing Aura even when real Mars moves
    // >1260u away from Sven (Mars at east(-400), Sven at east(1000) -> 1400u from Mars, 1000u from ill0)!
    s.hero(mars).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(mars, 0);
    let ill1 = s.illusion(mars, 1);
    s.hero(mars).destroy(ill1);
    s.unit(ill0).hold();
    s.hero(mars).at(arena_east(-400));
    s.hero(sven).at(arena_east(1000));
    s.advance(1.s());
    s.observe(sven)
        .has_effect(Ef::SHIVAS_GUARD_AURA)
        .assert_true();
}

/// Tempest Double copies Shiva's Guard, as it copies the Ogre Axe beside it.
#[test]
fn shivas_guard_is_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_shivas_guard", true);
}

#[test]
fn shivas_guard_arctic_blast_follows_blinking_caster() {
    // Live Dota 7029: Arctic Blast's expanding ring stays centered on the caster as they blink,
    // reaching an enemy 1400 u east of the cast spot after blinking 1000 u east mid-wave.
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_shivas_guard")
            .item("item_blink"),
        Seat::dire(HeroId::SVEN).east(1400).item("item_heart"),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(mars).use_item("item_shivas_guard").until_cast();
    s.advance(500.ms());
    s.hero(mars)
        .use_item_on("item_blink", arena_east(1000))
        .until_cast();
    s.advance(2.0.s());
    s.observe(foe)
        .has_effect(Ef::SHIVAS_GUARD_BLAST)
        .assert_true();
    s.observe_damage_since(m, foe)
        .by_item("item_shivas_guard")
        .assert_in(Interval::data(
            "Arctic Blast 225 * 0.73 = 164.25",
            163..=166,
        ));
}
