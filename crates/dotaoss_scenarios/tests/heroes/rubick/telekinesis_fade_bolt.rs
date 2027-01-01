//! Telekinesis (`rubick_telekinesis`) and Fade Bolt (`rubick_fade_bolt`) tests for Rubick.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, TalentSlot};
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset, fixed,
};

use super::fx;

#[test]
fn telekinesis_ranks_lift_land_aoe_stun_l10r_l20l_strong_dispel_tp_cancel_linkens_and_lotus() {
    // Telekinesis: mana 110, CD 22/19/16/13s (-2s L10R TalentSlot::of::<1>() -> 11s),
    // lift_duration 0.95/1.2/1.45/1.7s, stun_duration 0.9/1.1/1.3/1.5s,
    // max_land_distance 375, L20L (TalentSlot::of::<4>()): +300 Magical landing damage!
    // Strong dispellable (Basic dispel does NOT end lift), cancels TP Scroll, blocked by Linken's,
    // reflected by Lotus Orb!
    let (mut s, [r, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(20)
            .item("item_energy_booster"),
        Seat::dire(HeroId::LINA).level(1).east(300).items([
            "item_sphere",
            "item_lotus_orb",
            "item_vitality_booster",
            "item_tpscroll",
        ]),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(600)
            .item("item_vitality_booster"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Linken's Sphere blocks R1 Telekinesis (0 lift).
    s.hero(r).learn(Ab::TELEKINESIS, 1);
    s.advance(100.ms());
    s.hero(r).cast_on(Ab::TELEKINESIS, foe1).until_cast();
    s.advance(150.ms());
    s.observe(foe1).stunned.assert_false();

    // 2. Ranks 1..4 CD (22/19/16/13s checked after Strong dispel restores slot 0) & mana (1453-110).
    s.hero(foe1).backpack("item_sphere", 0);
    for (idx, exp_cd_ms) in [22_000u64, 19_000, 16_000, 13_000].into_iter().enumerate() {
        if idx > 0 {
            s.hero(r).learn(Ab::TELEKINESIS, 1);
        }
        s.hero(r).refresh_hero(true, true);
        s.hero(foe1)
            .at(arena_east(300))
            .hold()
            .refresh_hero(true, true);
        s.advance(100.ms());
        s.hero(r).cast_on(Ab::TELEKINESIS, foe1).until_cast();
        s.advance(100.ms());
        s.observe(r).mana.assert_in(Interval::data(
            "Telekinesis remaining mana (1453-110)",
            1338..=1348,
        ));
        s.observe(foe1).stunned.assert_true();
        s.observe(foe1).phased.assert_true();
        // Basic dispel does NOT free foe1; Strong dispel DOES!
        s.dispel(foe1, false, false);
        s.advance(100.ms());
        s.observe(foe1).stunned.assert_true();
        s.dispel(foe1, true, false);
        s.advance(150.ms());
        s.observe(foe1).stunned.assert_false();
        s.observe(r)
            .ability(Ab::TELEKINESIS)
            .cooldown
            .assert_in(Interval::data(
                "Telekinesis rank CD after landing",
                Duration::from_millis(exp_cd_ms - 800)..=Duration::from_millis(exp_cd_ms + 100),
            ));
    }

    // 3. TP cancel + Telekinesis Land throws foe1 onto foe2 (300u <= 375u) + L10R (-2s -> 11s)
    //    + L20L (+300 Magical landing damage -> 215 on foe2)!
    s.hero(r)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true);
    s.hero(foe1)
        .at(arena_east(300))
        .hold()
        .refresh_hero(true, true);
    s.hero(foe2)
        .at(arena_east(600))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe1).use_item_on("item_tpscroll", arena_east(1200));
    s.advance(0.4.s());
    let mk_foe2 = s.checkpoint();
    s.hero(r).cast_on(Ab::TELEKINESIS, foe1).until_cast();
    s.advance(150.ms());
    s.hero(r).cast_on(Ab::TELEKINESIS_LAND, arena_east(600));
    s.advance(2.4.s());
    s.observe(foe1).pos.assert_within(
        arena_east(600),
        Interval::data("Telekinesis Land threw foe1 onto east(600)", fx(0)..=fx(80)),
    );
    s.observe(foe2).stunned.assert_true();
    s.observe_damage_since(mk_foe2, foe2)
        .assert_in(Interval::data(
            "L20L +300 Telekinesis landing damage on nearby foe2 (~215)",
            208..=222,
        ));
    s.observe(r)
        .ability(Ab::TELEKINESIS)
        .cooldown
        .assert_in(Interval::data(
            "L10R Telekinesis CD remaining (~8.5s)",
            7500.ms()..=9200.ms(),
        ));

    // 4. Lotus Orb reflects Telekinesis back onto Rubick (stunning Rubick)!
    s.advance(2.5.s());
    s.hero(r).refresh_hero(true, true);
    s.hero(foe1)
        .at(arena_east(300))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe1)
        .use_item_on("item_lotus_orb", foe1)
        .until_cast();
    s.hero(r).cast_on(Ab::TELEKINESIS, foe1).until_cast();
    s.advance(200.ms());
    s.observe(r).stunned.assert_true();
}

#[test]
fn telekinesis_l20l_landing_damage_hits_thrown_target_itself() {
    // Live Dota 7029: L20L (+300 Telekinesis Landing Damage) damages BOTH nearby enemies (215 dmg)
    // AND the thrown enemy itself (215 dmg, while NOT re-stunning the thrown enemy).
    let (mut s, [r, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(20)
            .learn(Ab::TELEKINESIS, 1)
            .talent(TalentSlot::of::<0>())
            .talent(TalentSlot::of::<2>())
            .talent(TalentSlot::of::<4>()),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(300)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(550)
            .item("item_vitality_booster"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let mk_thrown = s.checkpoint();
    let mk_nearby = s.checkpoint();
    s.hero(r).cast_on(Ab::TELEKINESIS, foe1).until_cast();
    s.advance(100.ms());
    s.hero(r).cast_on(Ab::TELEKINESIS_LAND, arena_east(550));
    s.advance(1.5.s());

    // Control: nearby foe2 is stunned and takes 215 L20L dmg!
    s.observe(foe2).stunned.assert_true();
    s.observe_damage_since(mk_nearby, foe2)
        .assert_in(Interval::data(
            "Control: L20L hits nearby foe2 (215)",
            215..=215,
        ));
    // It also deals 215 L20L dmg to thrown foe1 (without re-stunning).
    s.observe(foe1).stunned.assert_false();
    s.observe_damage_since(mk_thrown, foe1)
        .assert_in(Interval::data(
            "L20L landing damage also hits thrown target (215)",
            215..=215,
        ));
}

#[test]
fn telekinesis_shard_self_throw_reaches_half_again_as_far_as_an_enemy_throw() {
    let (mut s, [r, foe]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(10)
            .learn(Ab::TELEKINESIS, 4)
            .shard()
            .item("item_energy_booster"),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(650)
            .item("item_vitality_booster"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(r).cast_on(Ab::TELEKINESIS, r).until_cast();
    s.advance(100.ms());
    s.hero(r)
        .cast_on(Ab::TELEKINESIS_LAND_SELF, arena_east(1000));
    s.advance(1.2.s());

    // Control: landing stuns foe at east(650).
    s.observe(foe).stunned.assert_true();
    s.observe(r)
        .pos
        .expect_dota_bug(
            "dota-742a-7029-telekinesis-throw-drops-one-step-short",
            "live Dota 7029 moves a thrown ally for 8 of the 9 ticks of its fall and lands it at 800u",
        )
        .assert_within(
            arena_east(900),
            Interval::data(
                "600u, and 50% more for Rubick himself (KV shard_max_land_distance_bonus_pct)",
                fx(0)..=fx(10),
            ),
        );
}

#[test]
fn telekinesis_shard_ally_lift_stuns_ally() {
    // Live Dota 7029: Shard Telekinesis lifting an ally sets `stunned=true, phased=true` during the
    // 0.5s throw delay, then lands them at the target position.
    let (mut s, [r, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(10)
            .learn(Ab::TELEKINESIS, 4)
            .shard()
            .item("item_energy_booster"),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .offset(0, 180)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LINA).level(1).east(800),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(r).cast_on(Ab::TELEKINESIS, ally).until_cast();
    s.advance(100.ms());
    // Control: ally is phased while lifted!
    s.observe(ally).phased.assert_true();
    // The ally is stunned while aloft.
    s.observe(ally).stunned.assert_true();
    s.hero(r)
        .cast_on(Ab::TELEKINESIS_LAND, arena_offset(500, 180));
    s.advance(1.2.s());
    // In-test control: ally lands near offset(500, 180) and is unstunned.
    s.observe(ally).stunned.assert_false();
    s.observe(ally).pos.assert_within(
        arena_offset(500, 180),
        Interval::data("Shard ally-throw lands at offset(500, 180)", fx(0)..=fx(60)),
    );
}

#[test]
fn fade_bolt_ranks_bounce_decay_delay_dispel_l15l_and_lotus() {
    // Fade Bolt: 85/165/245/325 Magical, 6% bounce decay per jump, 0.25s jump_delay, 440 radius,
    // mana 110/125/140/155, CD 16/14/12/10s (-4s L15L TalentSlot::of::<2>() -> 6s), Basic dispellable,
    // Lotus Orb reflects!
    // L1 Lina (0.285 MR -> 0.715 mult): R1 61, R2 118, R3 175, R4 232; 2nd bounce (94%) = 218.
    let (mut s, [r, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(20)
            .item("item_energy_booster"),
        Seat::dire(HeroId::LINA).level(1).east(350).items([
            "item_lotus_orb",
            "item_vitality_booster",
            "item_energy_booster",
        ]),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(650)
            .item("item_vitality_booster"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Ranks 1..4 damage, mana (1453 - 110/125/140/155), CD (16/14/12/10s), bounce decay & delay!
    for (idx, (exp_dmg, exp_mana_left, exp_cd_ms)) in [
        (61, 1453 - 110, 16_000u64),
        (118, 1453 - 125, 14_000),
        (175, 1453 - 140, 12_000),
        (232, 1453 - 155, 10_000),
    ]
    .into_iter()
    .enumerate()
    {
        s.hero(r).learn(Ab::FADE_BOLT, 1).refresh_hero(true, true);
        s.hero(foe1).refresh_hero(true, true);
        s.hero(foe2).refresh_hero(true, true);
        s.advance(100.ms());
        let mk1 = s.checkpoint();
        let mk2 = s.checkpoint();
        s.hero(r).cast_on(Ab::FADE_BOLT, foe1).until_cast();
        s.observe_damage_since(mk1, foe1).assert_in(Interval::data(
            "Fade Bolt primary rank damage",
            (exp_dmg - 3)..=(exp_dmg + 3),
        ));
        s.observe(r).mana.assert_in(Interval::data(
            "Fade Bolt rank remaining mana",
            (exp_mana_left - 4)..=(exp_mana_left + 4),
        ));
        s.observe(r)
            .ability(Ab::FADE_BOLT)
            .cooldown
            .assert_in(Interval::data(
                "Fade Bolt rank CD",
                Duration::from_millis(exp_cd_ms - 400)..=Duration::from_millis(exp_cd_ms + 100),
            ));
        if idx == 3 {
            s.advance(100.ms());
            s.observe_damage_since(mk2, foe2).assert_eq(0);
            s.advance(300.ms());
            s.observe_damage_since(mk2, foe2).assert_in(Interval::data(
                "R4 Fade Bolt 2nd bounce (94% = ~218)",
                213..=224,
            ));
        } else {
            s.advance(400.ms());
        }
    }

    // 2. Basic dispel removes Fade Bolt debuff!
    s.observe(foe1)
        .has_effect(Ef::FADE_BOLT_DEBUFF)
        .assert_true();
    s.dispel(foe1, false, false);
    s.advance(100.ms());
    s.observe(foe1)
        .has_effect(Ef::FADE_BOLT_DEBUFF)
        .assert_false();

    // 3. L15L (-4s CD -> 6s) + Lotus Orb reflects Fade Bolt back onto Rubick!
    s.hero(r)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .refresh_hero(true, true);
    s.hero(foe1).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe1)
        .use_item_on("item_lotus_orb", foe1)
        .until_cast();
    let mk_ref = s.checkpoint();
    s.hero(r).cast_on(Ab::FADE_BOLT, foe1).until_cast();
    s.advance(150.ms());
    s.observe(r)
        .ability(Ab::FADE_BOLT)
        .cooldown
        .assert_in(Interval::data(
            "L15L Fade Bolt CD = 6s",
            5400.ms()..=6100.ms(),
        ));
    s.observe_damage_since(mk_ref, r).assert_in(Interval::data(
        "Reflected R4 Fade Bolt dmg on Rubick (~206)",
        196..=224,
    ));
    s.observe(r).has_effect(Ef::FADE_BOLT_DEBUFF).assert_true();
}

#[test]
fn fade_bolt_blocked_by_linkens_still_bounces_to_secondary_enemies() {
    // Live Dota 7029: Linken's Sphere blocks R1 Fade Bolt's primary damage on foe1 (0 dmg),
    // yet Fade Bolt STILL bounces after 0.25s to secondary foe2 (300u away <= 440u) for 57 dmg!
    // dotaoss (`rubick.rs:193`) returns early on Linken's block -> 0 dmg on foe2!
    let (mut s, [r, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK).level(10).learn(Ab::FADE_BOLT, 1),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(350)
            .items(["item_sphere", "item_vitality_booster"]),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(650)
            .item("item_vitality_booster"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let mk1 = s.checkpoint();
    let mk2 = s.checkpoint();
    s.hero(r).cast_on(Ab::FADE_BOLT, foe1).until_cast();
    s.advance(0.45.s());

    // In-test control passing in both engines: Linken's blocks primary damage on foe1 (0 dmg).
    s.observe_damage_since(mk1, foe1).assert_eq(0);
    // Live Dota 7029 bounces Fade Bolt to foe2 for 57 dmg (85 * 0.94 * 0.715 = 57); dotaoss deals 0!
    s.observe_damage_since(mk2, foe2).assert_in(Interval::data(
        "Linken's-blocked R1 Fade Bolt still bounces to foe2 (57 vs dotaoss 0)",
        57..=57,
    ));
}

/// Live Dota 7029: the bolt a Lotus Orb sends back meets its caster's own Linken's Sphere, and
/// jumps on past him to his ally.
#[test]
fn fade_bolt_sent_back_by_a_lotus_orb_jumps_past_its_casters_linkens_to_an_ally() {
    let (mut s, [r, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(10)
            .learn(Ab::FADE_BOLT, 1)
            .item("item_sphere"),
        Seat::rad(HeroId::LINA)
            .level(1)
            .offset(0, 200)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(350)
            .items(["item_lotus_orb", "item_vitality_booster"]),
    ])
    .passive()
    .build();
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.advance(100.ms());

    let mark = s.checkpoint();
    s.hero(r).cast_on(Ab::FADE_BOLT, foe).until_cast();
    s.advance(0.45.s());

    s.observe_damage_since(mark, r).assert_eq(0);
    // The original has weakened the wearer by 6% by the time his copy jumps, which live counts.
    s.observe_damage_since(mark, ally).assert_in(Interval::data(
        "Rank 1 Fade Bolt past a blocked copy: 85 * 0.94 * 0.715 = 57, or 54 from a weakened caster",
        54..=57,
    ));
}

/// Live Dota 7029: a bolt that Planar Pocket draws off an ally onto a Linken's Sphere jumps on
/// from there, though Spirit Breaker stands 1200 from its caster, out of its reach of 800.
#[test]
fn fade_bolt_a_planar_pocket_draws_onto_a_linkens_jumps_on_out_of_its_casters_reach() {
    let (mut s, [r, ally, sb, beside]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK).level(10).learn(Ab::FADE_BOLT, 1),
        Seat::dire(HeroId::CRYSTAL_MAIDEN).level(1).east(500),
        Seat::dire(HeroId::SPIRIT_BREAKER)
            .level(12)
            .east(1200)
            .shard()
            .item("item_sphere"),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(1400)
            .item("item_vitality_booster"),
    ])
    .passive()
    .build();
    s.hero(sb).cast_on(Ab::PLANAR_POCKET, ally).until_cast();
    s.advance(100.ms());

    let mark = s.checkpoint();
    s.hero(r).cast_on(Ab::FADE_BOLT, ally).until_cast();
    s.advance(0.45.s());

    s.observe_damage_since(mark, ally).assert_eq(0);
    s.observe_damage_since(mark, sb).assert_eq(0);
    s.observe_damage_since(mark, beside)
        .assert_in(Interval::data(
            "Rank 1 Fade Bolt past a pocketed block: 85 * 0.94 * 0.715 = 57",
            57..=57,
        ));
}

#[test]
fn fade_bolt_debuff_attack_and_spell_damage_reduction_with_l20r() {
    // Fade Bolt debuff reduces BOTH attack damage and spell damage by 24% at R4 (+12% L20R -> 36%).
    // Verified on L1 Lina Dagon 1 (400 Magical) against L20 Rubick (0.368 MR):
    //   Baseline Dagon 1: ~253; under R4 Fade Bolt (-24%): ~193; under R4+L20R (-36%): ~162!
    let (mut s, [r, foe]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(20)
            .learn(Ab::FADE_BOLT, 4)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LINA).level(1).east(400).items([
            "item_dagon",
            "item_energy_booster",
            "item_vitality_booster",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let mk_base = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", r).until_hit();
    s.observe_damage_since(mk_base, r).assert_in(Interval::data(
        "Control: Dagon 1 baseline on L20 Rubick (~253)",
        246..=265,
    ));

    // R4 Fade Bolt (-24% spell & attack reduction): Dagon 1 drops ~253 -> ~193!
    s.hero(foe).refresh_hero(true, true);
    s.hero(r).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(r).cast_on(Ab::FADE_BOLT, foe).until_cast();
    s.advance(100.ms());
    let mk_fb = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", r).until_hit();
    s.observe_damage_since(mk_fb, r).assert_in(Interval::data(
        "R4 Fade Bolt (-24%) reduces Dagon 1 (~193)",
        186..=205,
    ));

    // L20R (+12% -> -36% spell & attack reduction): dispel previous debuff first so fresh cast applies L20R!
    s.dispel(foe, false, false);
    s.hero(r)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(r).cast_on(Ab::FADE_BOLT, foe).until_cast();
    s.advance(100.ms());
    let mk_l20r = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", r).until_hit();
    s.observe_damage_since(mk_l20r, r).assert_in(Interval::data(
        "R4 + L20R Fade Bolt (-36%) reduces Dagon 1 (~162)",
        154..=174,
    ));
}

/// The thrown body flies: over the last 0.3 s of the lift it crosses to where it lands.
#[test]
fn telekinesis_carries_its_victim_to_the_landing_spot() {
    let (mut s, [rubick, sven]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(10)
            .learn(Ab::TELEKINESIS, 4),
        Seat::dire(HeroId::SVEN).east(300),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(rubick).cast_on(Ab::TELEKINESIS, sven).until_cast();
    s.advance(300.ms());
    s.hero(rubick)
        .cast_on(Ab::TELEKINESIS_LAND, arena_offset(300, 240));
    s.advance(900.ms());
    // Control: still over his own spot before the fall.
    s.observe(sven).pos.assert_eq(arena_east(300));
    s.advance(363.ms());
    s.observe(sven).pos.assert_within(
        arena_offset(300, 120),
        Interval::data("half way, three ticks of 27 either way", fx(0)..=fx(81)),
    );
}

#[test]
fn rubick_telekinesis_landing_destroys_trees() {
    let (mut s, [rubick, lina]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(18)
            .learn(Ab::TELEKINESIS, 4),
        Seat::dire(HeroId::LINA).east(300),
    ])
    .passive()
    .build();

    let tree = arena_east(450);
    s.plant_tree(rubick, tree);
    s.advance(100.ms());

    // Lift Lina and aim Telekinesis Land onto the planted tree.
    s.hero(rubick).cast_on(Ab::TELEKINESIS, lina).until_cast();
    s.advance(250.ms());
    s.hero(rubick).cast_on(Ab::TELEKINESIS_LAND, tree);
    s.advance(2.2.s());

    // Move Lina out of the way, then walk Rubick onto the tree's spot.
    // Control: Rubick is alive and moved east from origin; if the tree was destroyed, Rubick reaches `tree`.
    s.hero(lina).at(arena_east(1200));
    s.hero(rubick).at(arena_east(250)).move_to(tree);
    s.advance(1.5.s());
    s.observe(rubick).pos.assert_within(
        tree,
        Interval::data(
            "tree felled by Telekinesis lets Rubick stand on it",
            fx(0)..=fx(20),
        ),
    );
}

#[test]
fn rubick_fade_bolt_reduces_enemy_kaya_spell_amp_additively() {
    // R4 Fade Bolt reduces enemy spell amp by 24% additively:
    // L7 Lion with Kaya (+6% spell amp) -> -18% spell amp.
    // Target L1 Sven (base 25% + 16*0.1% = 26.6% MR -> mult 0.734):
    //   R4 Earth Spike 300 raw:
    //     Control (Kaya +6%): 300 * 1.06 * 0.734 = 233
    //     Under Fade Bolt (-18%): 300 * 0.82 * 0.734 = 180.
    let (mut s, [rubick, lion, sven]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK).level(18).learn(Ab::FADE_BOLT, 4),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(7)
            .learn(Ab::EARTH_SPIKE, 4)
            .item("item_kaya"),
        Seat::rad(HeroId::SVEN)
            .east(800)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();

    let m0 = s.checkpoint();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, sven).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m0, sven)
        .by_ability(Ab::EARTH_SPIKE)
        .assert_in(Interval::data(
            "Control Kaya +6% Earth Spike (233)",
            230..=236,
        ));

    s.hero(lion).refresh_hero(true, true);
    s.hero(sven).set_pools(100, 100);
    s.hero(rubick)
        .cast_on(Ab::FADE_BOLT, lion)
        .until_effect(lion, Ef::FADE_BOLT_DEBUFF);
    let m1 = s.checkpoint();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, sven).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m1, sven)
        .by_ability(Ab::EARTH_SPIKE)
        .assert_in(Interval::data(
            "Fade Bolt -24% + Kaya +6% = -18% Earth Spike (180)",
            177..=183,
        ));
}

/// Rank 4 Telekinesis lifts Sven; Axe stands 142 from him, within the landing's 375.
fn sven_in_the_air_beside_axe() -> (TestServer, [SeatHandle; 3]) {
    let (mut s, seats) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(20)
            .learn(Ab::TELEKINESIS, 4),
        Seat::dire(HeroId::SVEN).east(400),
        Seat::dire(HeroId::AXE).offset(500, 100),
    ])
    .passive()
    .build();
    let [rubick, sven, axe] = seats;
    s.hero(rubick).cast_on(Ab::TELEKINESIS, sven).until_cast();
    s.advance(500.ms());
    s.observe(sven).stunned.assert_true();
    s.observe(axe).stunned.assert_false();
    (s, seats)
}

/// A strong dispel brings the lifted enemy down at once, and the ground shakes all the same.
#[test]
#[ignore = "pv3 RED: Telekinesis stuns around a victim dispelled in the air (live the full landing stun; dotaoss none)"]
fn telekinesis_stuns_around_a_victim_dispelled_in_the_air() {
    let (mut s, [_, sven, axe]) = sven_in_the_air_beside_axe();
    s.dispel(sven, true, false);
    s.advance(200.ms());
    s.observe(sven).stunned.assert_false();
    s.observe(axe).stunned.assert_true();
}

/// So does the body of one slain in the air.
#[test]
#[ignore = "pv3 RED: Telekinesis stuns around a victim slain in the air (live the full landing stun; dotaoss none)"]
fn telekinesis_stuns_around_a_victim_slain_in_the_air() {
    let (mut s, [_, sven, axe]) = sven_in_the_air_beside_axe();
    s.hero(sven).suicide();
    s.advance(200.ms());
    s.observe(sven).alive.assert_false();
    s.observe(axe).stunned.assert_true();
}

/// The ground shakes wide, but only what stands where the victim lands is felled.
#[test]
#[ignore = "pv3 RED: the landing of Telekinesis fells only what stands where it lands (live a tree at 39, none at 72; dotaoss all within 375)"]
fn telekinesis_leaves_a_tree_standing_200_from_its_landing() {
    let (mut s, [rubick, sven]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(20)
            .learn(Ab::TELEKINESIS, 4),
        Seat::dire(HeroId::SVEN).east(400),
    ])
    .passive()
    .build();
    let tree = arena_east(600);
    s.plant_tree(rubick, tree);
    s.advance(100.ms());
    s.hero(rubick).cast_on(Ab::TELEKINESIS, sven).until_cast();
    s.advance(2.5.s());
    s.observe(sven).stunned.assert_false();
    s.hero(sven).at(arena_east(1200));
    s.hero(rubick).at(arena_east(400)).move_to(tree);
    s.advance(2.s());
    s.observe(rubick).pos.assert_outside(tree, fixed!(40));
}
