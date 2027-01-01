//! Vacuum (Q) and Surge (E) tests for Dark Seer: all ranks, pull timeline, damage timing,
//! tree destruction, BKB, strong dispel, AoE + Gleipnir, L15L/L15R/L25L talents, Shard trail +
//! alt-cast toggle + overlapping non-stacking, and TP Scroll / backpack checks.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, ItemSlot, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::{ds_passive_vs, ds_vs};
use dotaoss_scenarios::helpers::fx;

#[test]
fn vacuum_ranks_1_to_4_damage_mana_cd_pull_duration_and_l15r_talent() {
    // Pudge stays out of every radius: a lone pulled creep lands exactly on the center in both
    // engines, while two pulled units collide there (live leaves Pudge 0-87u off).
    let (mut s, [d, _]) = ds_passive_vs(HeroId::PUDGE, 1500, 15, &[]);
    let center = arena_east(200);

    // L15 Dark Seer INT = 23 + 14*2.7 = 60.8 -> 60 INT -> max_mana = 75 + 60*12 = 795.
    let ranks: [(u8, i32, i32, u64, u64); 4] = [
        // (rank, raw_dmg, mana, cd_secs, dur_ms)
        (1, 70, 60, 50, 300),
        (2, 130, 90, 42, 400),
        (3, 190, 120, 34, 500),
        (4, 250, 150, 26, 600),
    ];

    for (_, raw_dmg, mana, cd_secs, dur_ms) in ranks {
        s.hero(d).learn(Ab::VACUUM, 1).refresh_hero(true, true);
        let creep = s.spawn_demo_melee_creep(d, Team::Dire, arena_offset(420, 80));
        s.unit(creep).hold();

        let m = s.checkpoint();
        s.hero(d).cast_on(Ab::VACUUM, center).until_cast();
        s.observe(d).mana.assert_in(Interval::data(
            "795 max_mana - Vacuum mana cost (+ up to 0.5s regen)",
            (795 - mana)..=(795 - mana + 3),
        ));
        s.observe(d)
            .ability(Ab::VACUUM)
            .cooldown
            .assert_in(Interval::data(
                "Vacuum rank CD",
                (cd_secs * 1000 - 250).ms()..=(cd_secs * 1000).ms(),
            ));
        // Mid-pull check: victim stunned and pulling toward center.
        s.advance((dur_ms / 2).ms());
        s.observe(creep)
            .has_effect(Ef::DARK_SEER_VACUUM)
            .assert_true();
        s.observe(creep).stunned.assert_true();
        // End of pull: landed on the center and took exact rank raw_dmg on 0% MR creep.
        s.advance((dur_ms / 2 + 250).ms());
        s.observe(creep)
            .has_effect(Ef::DARK_SEER_VACUUM)
            .assert_false();
        s.observe(creep).pos.assert_within(
            center,
            Interval::data("Vacuum pulls a lone creep onto the center", fx(0)..=fx(1)),
        );
        s.observe_damage_since(m, creep)
            .by_ability(Ab::VACUUM)
            .assert_eq(raw_dmg);
        s.hero(d).destroy(creep);
    }

    // L15R (TalentSlot::of::<3>()): -4s Vacuum CD (26s -> 22s).
    s.hero(d)
        .talent(TalentSlot::of::<3>())
        .refresh_hero(true, true)
        .cast_on(Ab::VACUUM, center)
        .until_cast();
    s.observe(d)
        .ability(Ab::VACUUM)
        .cooldown
        .assert_in(Interval::data("L15R Vacuum R4 CD 22s", 21.7.s()..=22.s()));
}

#[test]
fn vacuum_radius_gleipnir_bkb_strong_dispel_and_kaya() {
    let origin = arena_east(-250);
    let center = arena_east(-200);
    let (mut s, [d, foe, ab]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .at(origin)
            .level(15)
            .learn(Ab::VACUUM, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .at(arena_east(50))
            .level(10)
            .item("item_black_king_bar")
            .passive(),
        Seat::dire(HeroId::ABADDON)
            .at(arena_offset(460, 0))
            .facing(arena_east(150))
            .level(7)
            .learn(Ab::APHOTIC_SHIELD, 4)
            .passive(),
    ])
    .build();

    // 1. Bare R4 radius = 550u (+24 hull = 574u) around (-200, 0):
    // c_in at (+300, +120 -> 514u) hit; c_out at (+380, -120 -> 592u, x=13628 clear) missed.
    // BKB'd enemy Pudge at 250u is NOT pulled/stunned, still takes mitigated Magical damage (~72..75).
    let c_in = s.spawn_demo_melee_creep(d, Team::Dire, arena_offset(300, 120));
    let c_out = s.spawn_demo_melee_creep(d, Team::Dire, arena_offset(380, -120));
    s.unit(c_in).hold();
    s.unit(c_out).hold();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();

    let m1 = s.checkpoint();
    s.hero(d).cast_on(Ab::VACUUM, center).until_cast();
    s.advance(800.ms());
    s.observe(foe).pos.assert_eq(arena_east(50));
    s.observe(foe)
        .has_effect(Ef::DARK_SEER_VACUUM)
        .assert_false();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::VACUUM)
        .assert_in(Interval::data(
            "R4 Vacuum 250 Magical vs BKB L10 Pudge (~70..75)",
            69..=76,
        ));
    s.observe_damage_since(m1, c_in)
        .by_ability(Ab::VACUUM)
        .assert_eq(250);
    s.observe_damage_since(m1, c_out)
        .by_ability(Ab::VACUUM)
        .assert_eq(0);

    // 2. Gleipnir (+75 AoE -> 625u) + Kaya (+6% spell amp -> 250 * 1.06 = 265):
    // c_out at 592u IS now pulled and takes 265!
    s.hero(d).destroy(c_in);
    s.hero(d)
        .item("item_gungir")
        .item("item_kaya")
        .refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(d).cast_on(Ab::VACUUM, center).until_cast();
    s.advance(800.ms());
    s.observe_damage_since(m2, c_out)
        .by_ability(Ab::VACUUM)
        .assert_eq(265);
    s.hero(d).destroy(c_out);

    // 3. Instant strong dispel (Abaddon Borrowed Time or Cheat strong dispel) mid-pull:
    // apply strong dispel at t=100ms into the 0.6s pull and check if Vacuum stops!
    let _ = ab;
    s.advance(9.2.s());
    s.observe(foe).debuff_immune.assert_false();
    s.hero(foe).at(arena_east(150)).hold();
    s.hero(d).refresh_hero(true, true);
    s.hero(d)
        .cast_on(Ab::VACUUM, center)
        .until_effect(foe, Ef::DARK_SEER_VACUUM);
    s.advance(100.ms());
    s.dispel(foe, true, false);
    s.advance(700.ms());
    s.observe(foe).pos.assert_outside(center, fx(80));
}

#[test]
fn surge_ranks_1_to_4_haste_phased_unslowable_bkb_dispel_l15l_and_l25l_aoe() {
    let (mut s, [d, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(25)
            .item("item_black_king_bar")
            .passive(),
        Seat::rad(HeroId::LION)
            .east(300)
            .level(10)
            .item("item_black_king_bar")
            .passive(),
        Seat::dire(HeroId::ABADDON)
            .east(450)
            .level(10)
            .learn(Ab::MIST_COIL, 4)
            .item("item_nullifier")
            .passive(),
    ])
    .build();

    let ranks: [(u8, u64, u64); 4] = [
        // (rank, cd_secs, dur_ms)
        (1, 24, 3000),
        (2, 19, 4000),
        (3, 14, 5000),
        (4, 9, 6000),
    ];

    for (_, cd_secs, dur_ms) in ranks {
        s.hero(d).learn(Ab::SURGE, 1).refresh_hero(true, true);
        s.hero(d)
            .cast_on(Ab::SURGE, d)
            .until_effect(d, Ef::DARK_SEER_SURGE);
        s.observe(d).move_speed.assert_eq(fx(550));
        s.observe(d).phased.assert_true();
        s.observe(d)
            .ability(Ab::SURGE)
            .cooldown
            .assert_in(Interval::data(
                "Surge rank CD",
                (cd_secs * 1000 - 250).ms()..=(cd_secs * 1000).ms(),
            ));
        s.advance((dur_ms - 300).ms());
        s.observe(d).has_effect(Ef::DARK_SEER_SURGE).assert_true();
        s.advance(600.ms());
        s.observe(d).has_effect(Ef::DARK_SEER_SURGE).assert_false();
        s.observe(d).move_speed.assert_eq(fx(295));
    }

    // Unslowable: Mist Coil -60% slow cannot slow Surged Dark Seer below 550 MS.
    s.hero(d)
        .refresh_hero(true, true)
        .cast_on(Ab::SURGE, d)
        .until_effect(d, Ef::DARK_SEER_SURGE);
    s.hero(foe)
        .cast_on(Ab::MIST_COIL, d)
        .until_effect(d, Ef::MIST_COIL_EFFECT);
    s.observe(d).move_speed.assert_eq(fx(550));

    // Basic dispellable: enemy Nullifier removes Surge.
    s.hero(foe).use_item_on("item_nullifier", d).until_cast();
    s.wait_effect_end(d, Ef::DARK_SEER_SURGE);
    s.observe(d).has_effect(Ef::DARK_SEER_SURGE).assert_false();

    // Pierces BKB ally (SPELL_IMMUNITY_ALLIES_YES).
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.observe(ally).debuff_immune.assert_true();
    s.hero(d)
        .refresh_hero(true, true)
        .cast_on(Ab::SURGE, ally)
        .until_effect(ally, Ef::DARK_SEER_SURGE);
    s.observe(ally).move_speed.assert_eq(fx(550));
    s.dispel(ally, true, true);

    // L15L (TalentSlot::of::<2>()): -1.5s Surge CD (9.0s -> 7.5s), + L25L (TalentSlot::of::<6>()): 350 AoE point cast!
    // Cast at ally (east 300): ally (0u away) gets Surge; Dark Seer moved to east(-200) (500u away) does NOT!
    s.hero(d)
        .at(arena_east(-200))
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(d).cast_on(Ab::SURGE, arena_east(300)).until_cast();
    s.observe(d)
        .ability(Ab::SURGE)
        .cooldown
        .assert_in(Interval::data("L15L Surge R4 CD 7.5s", 7.2.s()..=7.5.s()));
    s.observe(ally)
        .has_effect(Ef::DARK_SEER_SURGE)
        .assert_true();
    s.observe(d).has_effect(Ef::DARK_SEER_SURGE).assert_false();
}

#[test]
fn surge_friendly_only_rejects_enemy() {
    let (mut s, [d, foe]) = ds_passive_vs(HeroId::PUDGE, 300, 7, &[(Ab::SURGE, 4)]);
    // In-test control: casting on self succeeds.
    s.hero(d)
        .cast_on(Ab::SURGE, d)
        .until_effect(d, Ef::DARK_SEER_SURGE);
    s.hero(d).refresh_hero(true, true);
    // Friendly-only: enemy target rejected.
    s.hero(d).try_cast_on(Ab::SURGE, foe).expect_any_rejected();
    s.observe(foe)
        .has_effect(Ef::DARK_SEER_SURGE)
        .assert_false();
}

#[test]
fn surge_shard_trail_damage_slow_and_non_stacking() {
    let (mut s, [d, axe]) = ds_vs(HeroId::AXE, 180, 10, &[(Ab::SURGE, 4)]);
    s.hero(d).shard();
    let creep = s.spawn_demo_melee_creep(d, Team::Dire, arena_offset(180, 100));
    s.unit(creep).hold();

    // Default Shard Surge leaves burning/slowing trail (40 DPS = 20 per 0.5s beat on 0% MR creep, -35% slow on Axe).
    // Moving across both targets drops multiple overlapping zones; DPS must NOT stack (> 20 per 0.5s).
    // (Alt-cast toggle disabling the trail lives in `legacy_non_vscript.rs` until dotaoss_testkit
    // lowers `CAST_TOGGLE_ALT` separately from `CAST_TOGGLE_AUTO`.)
    let m1 = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::SURGE, d)
        .until_effect(d, Ef::DARK_SEER_SURGE)
        .move_to(arena_east(500));
    s.advance(1.8.s());
    // Axe base MS 315; -35% trail slow = 315 * 0.65 = 204.75.
    s.observe(axe)
        .has_effect(Ef::DARK_SEER_SURGE_TRAIL)
        .assert_true();
    s.observe(axe).move_speed.assert_ratio(
        819,
        4,
        "Axe 315 * (1 - 0.35) = 204.75 under Surge trail",
    );
    // Overlapping zones must not stack: stacked beats would deal 120+ by now.
    s.observe_damage_since(m1, creep)
        .by_ability(Ab::SURGE)
        .assert_in(Interval::data(
            "Non-stacking Shard Surge trail: 4 beats of 20 by 1.8s",
            80..=80,
        ));
}

#[test]
fn dark_seer_backpack_octarine_and_vacuum_interrupts_enemy_tp_scroll() {
    let (mut s, [d, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(15)
            .skills(&[(Ab::VACUUM, 4), (Ab::SURGE, 4)])
            .item(ItemId::OCTARINE_CORE)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .item("item_tpscroll")
            .passive(),
    ])
    .build();

    // 1. Octarine in active inventory: Vacuum R4 CD 26s * 0.8 = 20.8s; moved to backpack -> full 26s.
    s.hero(d).refresh_hero(true, true);
    s.hero(d).cast_on(Ab::VACUUM, arena_east(200)).until_cast();
    s.observe(d)
        .ability(Ab::VACUUM)
        .cooldown
        .assert_in(Interval::data(
            "Octarine 20% CDR on 26s Vacuum = 20.8s",
            20.5.s()..=20.9.s(),
        ));

    s.hero(d)
        .refresh_hero(true, true)
        .move_item_to(ItemId::OCTARINE_CORE, ItemSlot::of::<6>());
    s.advance(100.ms());
    s.hero(d).cast_on(Ab::VACUUM, arena_east(200)).until_cast();
    s.observe(d)
        .ability(Ab::VACUUM)
        .cooldown
        .assert_in(Interval::data(
            "Octarine in backpack -> full 26s Vacuum CD",
            25.7.s()..=26.s(),
        ));

    // 2. Vacuum interrupts an enemy channeling TP Scroll (foe stays near center, does NOT reach Dire fountain).
    s.advance(800.ms()); // wait for step-1 Vacuum pull on foe to finish
    s.hero(d).refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(300))
        .refresh_hero(true, true)
        .hold();
    let dire_fnt = s.fountain_pos(Team::Dire);
    s.hero(foe).use_item_on("item_tpscroll", dire_fnt);
    s.advance(600.ms());
    s.hero(d).cast_on(Ab::VACUUM, arena_east(150)).until_cast();
    s.advance(3.5.s());
    s.observe(foe).pos.assert_within(
        arena_east(150),
        Interval::data(
            "Vacuum cancels enemy TP Scroll so Pudge stays in arena",
            fx(0)..=fx(120),
        ),
    );
}

#[test]
fn surge_shard_trail_total_beats_on_crossed_creep() {
    let (mut s, [d, _]) = ds_vs(HeroId::AXE, 1500, 10, &[(Ab::SURGE, 4)]);
    s.hero(d).shard();
    let creep = s.spawn_demo_melee_creep(d, Team::Dire, arena_offset(180, 100));
    s.unit(creep).hold();
    let m = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::SURGE, d)
        .until_effect(d, Ef::DARK_SEER_SURGE)
        .move_to(arena_east(500));
    s.advance(500.ms());
    // Control: the creep stands in the trail.
    s.observe(creep)
        .has_effect(Ef::DARK_SEER_SURGE_TRAIL)
        .assert_true();
    s.advance(8.5.s());
    s.observe(creep)
        .has_effect(Ef::DARK_SEER_SURGE_TRAIL)
        .assert_false();
    s.observe_damage_since(m, creep)
        .by_ability(Ab::SURGE)
        .assert_eq(340);
}

/// Live Dota 7029: Surge's 550 unslowable haste persists through Lion Hex (120 base hex speed).
#[test]
fn surge_haste_speed_survives_lion_hex() {
    let (mut s, [d, lion]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER).level(7).learn(Ab::SURGE, 4),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(7)
            .learn(Ab::HEX, 4),
    ])
    .passive()
    .build();

    s.hero(d)
        .cast_on(Ab::SURGE, d)
        .until_effect(d, Ef::DARK_SEER_SURGE);
    s.observe(d).move_speed.assert_eq(fx(550));
    s.hero(lion).cast_on(Ab::HEX, d).until_cast();
    s.advance(100.ms());
    s.observe(d).hexed.assert_true();
    s.observe(d).move_speed.assert_eq(fx(550));
}

/// Debuff immunity holds off the slow of the trail that a surged unit leaves with the Shard: the
/// immune hero in it keeps his pace, the one beside him does not.
#[test]
#[ignore = "pv3 RED: the trail of Surge slows a debuff-immune hero"]
fn surge_trail_does_not_slow_a_debuff_immune_hero() {
    let (mut s, [seer, immune, plain]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(10)
            .learn(Ab::SURGE, 4)
            .shard(),
        Seat::dire(HeroId::AXE)
            .offset(200, 60)
            .level(10)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::AXE).offset(350, -60).level(10),
    ])
    .no_auto_attack()
    .build();
    s.hero(immune).use_item("item_black_king_bar").until_cast();
    let pace = s.view(immune).move_speed;
    s.hero(seer)
        .cast_on(Ab::SURGE, seer)
        .until_effect(seer, Ef::DARK_SEER_SURGE)
        .move_to(arena_east(600));
    s.advance(2.s());
    s.observe(plain)
        .has_effect(Ef::DARK_SEER_SURGE_TRAIL)
        .assert_true();
    s.observe(plain)
        .move_speed
        .assert_in(Interval::data("slowed by 35%", fx(200)..=fx(210)));
    s.observe(immune).debuff_immune.assert_true();
    s.observe(immune).move_speed.assert_eq(pace);
}
