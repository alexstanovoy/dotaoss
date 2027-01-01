//! Section D: E — Midnight Pulse (`enigma_midnight_pulse`) & R — Black Hole (`enigma_black_hole`).

use dotaoss_core::NeutralKind;
use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, offset,
};

use super::{enigma_passive_vs_pudge, fx};

#[test]
fn midnight_pulse_rank_sweep_mana_cd_current_hp_dot_l20r_radius_gleipnir_and_bkb() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 65 / 90 / 115 / 140, CD = 40 / 35 / 30 / 25s, cast_point = 0.1s, range = 700,
    // radius = 600 (+200 L20R TalentSlot::of::<5>() -> 800, +60 Gleipnir -> 860),
    // Magical DPS = base (5/10/15/20) + (4/6/8/10)% current HP, ticked every 0.5s,
    // duration = 9/10/11/12s, pierces BKB (mitigated by 60% BKB MR)!
    for (rank, mana_cost, cd_s, base_dps, hp_pct) in [
        (1u8, 65, 40u64, 5, 4),
        (2, 90, 35, 10, 6),
        (3, 115, 30, 15, 8),
        (4, 140, 25, 20, 10),
    ] {
        let (mut s, [enigma, pudge]) =
            enigma_passive_vs_pudge(7, &[(Ab::MIDNIGHT_PULSE, rank)], 500);
        s.hero(enigma).set_vitals(None, Some(300));
        // L1 Pudge + Heart = 1500 HP, 27% MR (mult 0.73).
        s.hero(pudge).item(ItemId::HEART);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(enigma)
            .cast_on(Ab::MIDNIGHT_PULSE, arena_east(500))
            .until_cast();
        s.observe(enigma).pos.assert_eq(ARENA_WEST);
        s.observe(enigma).mana.assert_in(Interval::data(
            "300 - mana_cost + 0.1s regen",
            (300 - mana_cost)..=(300 - mana_cost + 2),
        ));
        s.observe(enigma)
            .ability(Ab::MIDNIGHT_PULSE)
            .cooldown
            .assert_in(Interval::data(
                "Midnight Pulse CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        // 1st pulse fires at t=0.5s -> check at 0.7s:
        // raw pulse = (base_dps + 1500 * hp_pct / 100) / 2, post-MR (27%) = raw * 0.73!
        s.advance(700.ms());
        let raw_p = (base_dps + 15 * hp_pct) / 2;
        let exp = (raw_p * 73 + 50) / 100;
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::MIDNIGHT_PULSE)
            .assert_in(Interval::data(
                "1st Midnight Pulse tick (0.5s)",
                (exp - 2)..=(exp + 2),
            ));
    }

    // L20R TalentSlot::of::<5>() (+200 radius -> 800) + Gleipnir (+60 -> 860) + BKB (pierces with 60% MR):
    let (mut s2, [e2, f2]) = enigma_passive_vs_pudge(20, &[(Ab::MIDNIGHT_PULSE, 4)], 830);
    s2.hero(f2).item(ItemId::HEART).item("item_black_king_bar");
    s2.advance(100.ms());

    // Bare 600 + 24 = 624 misses f2 at 830u!
    let m1 = s2.checkpoint();
    s2.hero(e2)
        .cast_on(Ab::MIDNIGHT_PULSE, ARENA_WEST)
        .until_cast();
    s2.advance(0.7.s());
    s2.observe_damage_since(m1, f2)
        .by_ability(Ab::MIDNIGHT_PULSE)
        .assert_eq(0);

    // L20R (800 + 24 = 824) + Gleipnir (+60 -> 884) hits 830u through BKB!
    s2.hero(e2)
        .talent(TalentSlot::of::<5>())
        .item("item_gungir")
        .refresh_hero(true, true);
    s2.hero(f2).use_item("item_black_king_bar").until_cast();
    s2.advance(100.ms());
    let m2 = s2.checkpoint();
    s2.hero(e2)
        .cast_on(Ab::MIDNIGHT_PULSE, ARENA_WEST)
        .until_cast();
    s2.advance(0.7.s());
    // L1 Pudge + Heart + BKB (+10 STR -> 1700 HP): raw = (20 + 170)/2 = 95;
    // BKB post-MR = 95 * 0.73 * 0.40 = 27.74 -> 28!
    s2.observe_damage_since(m2, f2)
        .by_ability(Ab::MIDNIGHT_PULSE)
        .assert_in(Interval::data(
            "L20R + Gleipnir Midnight Pulse through BKB = 28",
            27..=29,
        ));
}

#[test]
fn midnight_pulse_kaya_drop_updates_dynamically() {
    let (mut s, [enigma, pudge]) = enigma_passive_vs_pudge(7, &[(Ab::MIDNIGHT_PULSE, 4)], 300);
    s.hero(enigma).item("item_kaya");
    s.hero(pudge).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    // In-test control: 1st pulse with Kaya active deals 96..98 in both engines.
    let m0 = s.checkpoint();
    s.hero(enigma)
        .cast_on(Ab::MIDNIGHT_PULSE, arena_east(300))
        .until_cast();
    s.advance(700.ms());
    s.observe_damage_since(m0, pudge)
        .by_ability(Ab::MIDNIGHT_PULSE)
        .assert_in(Interval::data(
            "1st Midnight Pulse tick with Kaya = 97 (live 97 in 2 runs)",
            97..=97,
        ));

    // Drop Kaya adjacent, wait 0.5s, measure 4 pulses over 2.0s:
    // Live Dota 7029 updates dynamically (336).
    s.hero(enigma)
        .drop_item("item_kaya", offset(ARENA_WEST, 40, 0));
    s.advance(500.ms());
    let m_after = s.checkpoint();
    s.advance(2.0.s());
    s.observe_damage_since(m_after, pudge)
        .by_ability(Ab::MIDNIGHT_PULSE)
        .assert_in(Interval::data(
            "4 post-drop unamped Midnight Pulse ticks = 336 (live 336 in 2 runs; snapshotted Kaya gives 353)",
            336..=336,
        ));
}

#[test]
fn midnight_pulse_double_cast_refresher_does_not_stack() {
    // Double R4 Midnight Pulse via Refresher on 1500 HP Pudge deals single-pool burn (~62), not stacked (~124).
    let (mut s, [enigma, pudge]) = enigma_passive_vs_pudge(18, &[(Ab::MIDNIGHT_PULSE, 4)], 300);
    s.hero(enigma).item("item_refresher");
    s.hero(pudge).item(ItemId::HEART);
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(enigma)
        .cast_on(Ab::MIDNIGHT_PULSE, arena_east(300))
        .until_cast();
    s.hero(enigma).use_item("item_refresher").until_cast();
    s.hero(enigma)
        .cast_on(Ab::MIDNIGHT_PULSE, arena_east(300))
        .until_cast();
    s.advance(0.65.s());
    // Single pool -> ~62; double stack -> ~124!
    s.observe_damage_since(m, pudge)
        .by_ability(Ab::MIDNIGHT_PULSE)
        .assert_in(Interval::data(
            "Double Midnight Pulse single-burn probe = 60..64",
            60..=64,
        ));
}

#[test]
fn black_hole_rank_sweep_mana_cd_1s_pulses_statuses_pull_l10l_bkb_scepter_gleipnir_and_interrupts()
{
    // Ranks 1..3 (Dota 7.42a build 7029):
    // Mana = 300 / 400 / 500, CD = 180 / 170 / 160s, cast_point = 0.3s, range = 275,
    // radius = 420 (+60 Gleipnir -> 480), channel = 4.0s, 1.0s pulse interval,
    // Pure DPS = 90 / 135 / 180 (+40 L10L), pierces BKB, stunned + silenced + phased, pulls inward!
    for (rank, mana_cost, cd_s, dps) in [
        (1u8, 300, 180u64, 90),
        (2, 400, 170, 135),
        (3, 500, 160, 180),
    ] {
        let (mut s, [enigma, pudge]) = enigma_passive_vs_pudge(18, &[(Ab::BLACK_HOLE, rank)], 220);
        s.hero(enigma).set_vitals(None, Some(600));
        s.hero(pudge)
            .item(ItemId::HEART)
            .item("item_black_king_bar");
        s.hero(pudge).use_item("item_black_king_bar").until_cast();
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(enigma)
            .cast_on(Ab::BLACK_HOLE, ARENA_WEST)
            .until_cast();
        s.observe(enigma).mana.assert_in(Interval::data(
            "600 - mana_cost + 0.3s regen",
            (600 - mana_cost)..=(600 - mana_cost + 3),
        ));
        s.observe(enigma)
            .ability(Ab::BLACK_HOLE)
            .cooldown
            .assert_in(Interval::data(
                "Black Hole CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        // 0.5s into channel (< 1.0s): stunned, silenced, phased, pulled closer, 0 damage yet!
        s.advance(500.ms());
        let obs = s.observe(pudge);
        obs.stunned.assert_true();
        obs.silenced.assert_true();
        obs.phased.assert_true();
        obs.pos.assert_within(
            ARENA_WEST,
            Interval::data("Pulled closer than initial 220u", fx(0)..=fx(212)),
        );
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::BLACK_HOLE)
            .assert_eq(0);

        // 1.2s into channel: exactly 1 pulse of `dps` Pure damage through BKB!
        s.advance(700.ms());
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::BLACK_HOLE)
            .assert_eq(dps);

        // Stopping Enigma ends Black Hole immediately!
        s.hero(enigma).stop();
        s.advance(150.ms());
        s.observe(pudge).stunned.assert_false();
    }

    // Scepter (+4% max-HP Pure DPS + 1000u outer pull ring) + L10L (+40 DPS) + Gleipnir (+60 radius -> 480) + Global Silence interrupt!
    let (mut s2, [e2, inner, outer, sil]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .level(18)
            .learn(Ab::BLACK_HOLE, 3)
            .talent(TalentSlot::of::<0>())
            .scepter()
            .item("item_gungir"),
        Seat::dire(HeroId::PUDGE)
            .east(460) // > 420 + 24 = 444 bare, < 480 + 24 = 504 with Gleipnir!
            .item(ItemId::HEART)
            .item(ItemId::HEART), // 2300 max HP -> 4% = 92/s; + 180 + 40 = 312 Pure/pulse!
        Seat::dire(HeroId::SVEN).east(800).item(ItemId::HEART),
        Seat::dire(HeroId::SILENCER)
            .east(1200)
            .level(6)
            .learn(Ab::GLOBAL_SILENCE, 1),
    ])
    .passive()
    .build();
    s2.advance(100.ms());
    let m_sc = s2.checkpoint();
    s2.hero(e2).cast_on(Ab::BLACK_HOLE, ARENA_WEST).until_cast();
    s2.advance(1.2.s());
    // Inner (at 460u caught by Gleipnir 480u): 180 + 40 + 4% of 2300 (92) = 312 Pure dmg on pulse 1!
    s2.observe(inner).stunned.assert_true();
    s2.observe_damage_since(m_sc, inner)
        .by_ability(Ab::BLACK_HOLE)
        .assert_in(Interval::data(
            "Scepter + L10L + Gleipnir R3 Black Hole pulse 1 = 312",
            310..=314,
        ));
    // Outer (800u < 1000u Scepter ring): pulled closer than 700u, NOT stunned!
    s2.observe(outer).stunned.assert_false();
    s2.observe(outer).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Scepter outer pull moves Sven inward from 800u",
            fx(0)..=fx(700),
        ),
    );

    // Global Silence interrupts Black Hole channel immediately!
    s2.hero(sil).cast(Ab::GLOBAL_SILENCE).until_cast();
    s2.advance(200.ms());
    s2.observe(inner).stunned.assert_false();
}

#[test]
fn black_hole_scepter_outer_pull_pierces_bkb() {
    let (mut s, [enigma, sven]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .level(18)
            .learn(Ab::BLACK_HOLE, 3)
            .scepter(),
        Seat::dire(HeroId::SVEN)
            .east(800)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // In-test control: without BKB, Scepter outer pull drags Sven inward from 800u in both engines.
    s.hero(enigma)
        .cast_on(Ab::BLACK_HOLE, ARENA_WEST)
        .until_cast();
    s.advance(0.6.s());
    s.observe(sven).stunned.assert_false();
    // Live 705/710 in 2 runs: +-1 frame of the ~5u/frame pull -> 700 < dist <= 715.
    s.observe(sven).pos.assert_outside(ARENA_WEST, fx(700));
    s.observe(sven).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Control: non-BKB Sven pulled from 800u for 0.6s (live 705/710 in 2 runs, +-1 frame of ~5u/frame pull)",
            fx(0)..=fx(715),
        ),
    );

    // Activate BKB while remaining in the outer ring (reset to 800u first):
    // Live Dota 7029 continues pulling (5u a frame -> < 700u in 0.6s).
    s.hero(sven)
        .at(arena_east(800))
        .hold()
        .use_item("item_black_king_bar")
        .until_cast();
    s.advance(0.6.s());
    s.observe(sven).debuff_immune.assert_true();
    // Live 695 in 2 runs: +-1 frame of the 5u/frame pull -> 690 <= dist <= 700.
    s.observe(sven).pos.assert_outside(ARENA_WEST, fx(689));
    s.observe(sven).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "BKB Sven still pulled inward by Scepter Black Hole for 0.6s (live 695 in 2 runs, +-1 frame of ~5u/frame pull)",
            fx(0)..=fx(701),
        ),
    );
}

#[test]
fn midnight_pulse_keeps_pulsing_after_enigma_dies() {
    // R4 Midnight Pulse on a 2360 max-HP Pudge: Enigma dies 0.45s after the cast and the field keeps
    // ticking every 0.5s in both engines (live 352 = 4 * 88 post-death, dotaoss 352).
    let (mut s, [enigma, pudge, lion]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .level(7)
            .learn(Ab::MIDNIGHT_PULSE, 4),
        Seat::dire(HeroId::PUDGE)
            .east(600)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(0, 300)
            .item(ItemId::HEART)
            .item("item_dagon_5"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(enigma)
        .cast_on(Ab::MIDNIGHT_PULSE, arena_east(600))
        .until_cast();
    s.advance(250.ms());
    s.set_hp(enigma, 100);
    s.hero(lion)
        .use_item_on("item_dagon_5", enigma)
        .until_cast();
    s.advance(200.ms());
    s.observe(enigma).alive.assert_false();
    let m_dead = s.checkpoint();
    s.advance(2.0.s());
    s.observe_damage_since(m_dead, pudge)
        .by_ability(Ab::MIDNIGHT_PULSE)
        .assert_in(Interval::data(
            "4 Midnight Pulse ticks after Enigma's death = 4 * 88",
            352..=352,
        ));
}

#[test]
fn black_hole_swirls_its_victims_around_its_centre() {
    // KV: `pull_speed` 30, `pull_rotate_speed` 0.25.
    let (mut s, [enigma, lina]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA).level(12).learn(Ab::BLACK_HOLE, 2),
        Seat::dire(HeroId::LINA).east(450),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(enigma)
        .cast_on(Ab::BLACK_HOLE, arena_east(275))
        .until_cast();
    s.advance(2.s());
    s.observe(lina).stunned.assert_true();
    // Control: the pull towards the centre.
    s.observe(lina).pos.assert_outside(arena_east(275), fx(108));
    s.observe(lina).pos.assert_within(
        arena_east(275),
        Interval::data("175 - 30 a second", fx(0)..=fx(118)),
    );
    s.observe(lina).pos.assert_within(
        arena_offset(375, 55),
        Interval::data("the swirl", fx(0)..=fx(6)),
    );
}

#[test]
fn black_hole_interrupts_slark_pounce_mid_leap() {
    // Control: Slark at (400, -100) facing north Pounces 700u to ~(400, +600).
    // With Enigma channeling Black Hole at (400, +480) (radius 420), Slark's Pounce enters the
    // southern rim and is immediately interrupted and held inside Black Hole (well short of +600).
    let (mut s, [enigma, slark]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA).level(18).learn(Ab::BLACK_HOLE, 3),
        Seat::dire(HeroId::SLARK)
            .offset(400, -160)
            .level(7)
            .learn(Ab::POUNCE, 4),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: walk briefly north so Slark faces north near (400, -100), then Pounce north to ~(400, +600).
    s.hero(slark).move_to(arena_offset(400, 100));
    s.advance(200.ms());
    s.hero(slark).stop();
    s.advance(100.ms());
    s.hero(slark).cast(Ab::POUNCE).until_cast();
    s.advance(900.ms());
    s.observe(slark).pos.assert_within(
        arena_offset(400, 600),
        Interval::data("700u Pounce north", fx(0)..=fx(160)),
    );

    // Reset Slark south of Black Hole (530u south > 420u radius + hull), walk briefly north to
    // face north, start Black Hole at (400, 480), then Pounce north into the Black Hole!
    s.hero(slark)
        .at(arena_offset(400, -160))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(slark).move_to(arena_offset(400, 100));
    s.advance(200.ms());
    s.hero(slark).stop();
    s.advance(100.ms());
    s.hero(enigma)
        .cast_on(Ab::BLACK_HOLE, arena_offset(400, 480))
        .until_cast();
    s.advance(200.ms());
    s.hero(slark).cast(Ab::POUNCE).until_cast();
    s.advance(900.ms());
    s.observe(slark).stunned.assert_true();
    s.observe(slark).pos.assert_within(
        arena_offset(400, 480),
        Interval::data("caught inside 420u Black Hole", fx(0)..=fx(415)),
    );
    s.observe(slark)
        .pos
        .assert_outside(arena_offset(400, 600), fx(350));
}

#[test]
fn black_hole_releases_roshan_immediately_when_channel_ends() {
    use dotaoss_core::ROSHAN_DAY_PIT;
    use dotaoss_proto::{EffectId as Ef, ObjectiveKind, ObjectiveSet};

    let (mut s, [enigma, _foe]) = TestServer::builder()
        .all_vision(true)
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Roshan))
        .seats([
            Seat::rad(HeroId::ENIGMA)
                .at(offset(ROSHAN_DAY_PIT, 0, 180))
                .level(18)
                .learn(Ab::BLACK_HOLE, 3),
            Seat::dire(HeroId::AXE).at(ARENA_WEST),
        ])
        .build();
    s.advance(100.ms());
    let (roshan, rosh_pos) = s.find_roshan(enigma).expect("Roshan in day pit");

    // Cast Black Hole onto Roshan: Roshan is forced-move immune, yet still held by stun/silence.
    s.hero(enigma)
        .cast_on(Ab::BLACK_HOLE, rosh_pos)
        .until_cast();
    s.advance(400.ms());
    let during = s.observe(roshan);
    during.has_effect(Ef::ENIGMA_BLACK_HOLE).assert_true();
    during.stunned.assert_true();
    during.silenced.assert_true();
    assert!(
        s.unit_view(roshan).forced.is_none(),
        "Roshan is forced-move immune and must not enter ForcedView"
    );

    // Stopping the channel must strip Black Hole from Roshan immediately (not linger 15 ticks).
    s.hero(enigma).stop();
    s.advance(70.ms());
    let after = s.observe(roshan);
    after.has_effect(Ef::ENIGMA_BLACK_HOLE).assert_false();
    after.stunned.assert_false();
    after.silenced.assert_false();
}

/// Casts `spell` on a neutral of `kind` and tells the damage it dealt by the end of `wait`.
fn cast_on_neutral(caster: Seat, spell: Ab, kind: NeutralKind, wait: u64) -> TestServer {
    let (mut s, [hero, _foe]) = TestServer::arena([caster, Seat::dire(HeroId::PUDGE).east(1900)])
        .passive()
        .build();
    let creep = s.spawn_demo_neutral_at(hero, kind, arena_east(320));
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(hero).cast_on(spell, arena_east(320)).until_cast();
    s.advance(wait.ms());
    let struck = s.observe_damage_since(mark, creep).by_ability(spell);
    if kind.def().ancient {
        struck.assert_eq(0);
    } else {
        struck.assert_gt(0);
    }
    s
}

#[test]
#[ignore = "pv3 RED: Midnight Pulse leaves ancient creeps alone (live 0; dotaoss 152 in two pulses)"]
fn midnight_pulse_leaves_an_ancient_creep_alone() {
    let enigma = || {
        Seat::rad(HeroId::ENIGMA)
            .level(20)
            .learn(Ab::MIDNIGHT_PULSE, 4)
    };
    cast_on_neutral(enigma(), Ab::MIDNIGHT_PULSE, NeutralKind::CentaurKhan, 1100);
    cast_on_neutral(enigma(), Ab::MIDNIGHT_PULSE, NeutralKind::BlackDragon, 1100);
}
