//! Bedlam (D) and Terrorize (R) ranks, tick timelines, travel speed, multi-target, invis, cancel, exclusivity (build 7029).

use dotaoss_core::NeutralKind;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, Team, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, item};

use super::fx;

#[test]
fn bedlam_rank_sweep_mana_cd_duration_l10r_l15r_and_bkb_damage() {
    // Build 7029: mana 100/150/200, CD 30s, duration 5.5s (+1.0s L10R -> 6.5s),
    // attack_damage 70/110/150 (+30 L15R -> 180). BKB grants +60% MR (reduces Bedlam Magical damage, does not block).
    let (mut s, [d, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(18)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(80) // max distance from 200u orbit is 280u < 300u attack_radius (always in range!)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Rank 1: 100 mana, 30s CD, 5.5s duration (active at 5.2s, ended at 5.8s).
    s.hero(d).learn(Ab::TERRORIZE, 1).refresh_hero(true, true);
    s.set_mana(d, 300);
    s.hero(d).cast(Ab::BEDLAM).until_cast();
    s.observe(d)
        .mana
        .assert_in(Interval::data("Bedlam R1 100 mana", 199..=202));
    s.observe(d)
        .ability(Ab::BEDLAM)
        .cooldown
        .assert_in(Interval::data("Bedlam 30s CD", 29.5.s()..=30.s()));
    s.advance(5.2.s());
    s.observe(d)
        .has_effect(Ef::DARK_WILLOW_BEDLAM)
        .assert_true();
    s.advance(700.ms());
    s.observe(d)
        .has_effect(Ef::DARK_WILLOW_BEDLAM)
        .assert_false();

    // Rank 2: 150 mana.
    s.hero(d).learn(Ab::TERRORIZE, 1).refresh_hero(true, true);
    s.set_mana(d, 300);
    s.hero(d).cast(Ab::BEDLAM).until_cast();
    s.observe(d)
        .mana
        .assert_in(Interval::data("Bedlam R2 150 mana", 149..=152));
    s.wait_effect_end(d, Ef::DARK_WILLOW_BEDLAM);

    // Rank 3 + L10R (+1.0s -> 6.5s) + L15R (+30 -> 180 raw): 200 mana, still active at 6.1s, ended at 6.9s;
    // BKB active -> deals reduced Magical damage (60% MR: 180 * 0.732 * 0.40 = 52.7/hit over 6.5s -> ~1200..=1450).
    s.hero(d)
        .learn(Ab::TERRORIZE, 1)
        .talent("special_bonus_unique_dark_willow_6")
        .talent("special_bonus_unique_dark_willow_4")
        .refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.set_mana(d, 300);
    let m_bkb = s.checkpoint();
    s.hero(d).cast(Ab::BEDLAM).until_cast();
    s.observe(d)
        .mana
        .assert_in(Interval::data("Bedlam R3 200 mana", 99..=103));
    s.advance(6.1.s());
    s.observe(d)
        .has_effect(Ef::DARK_WILLOW_BEDLAM)
        .assert_true();
    s.advance(900.ms());
    s.observe(d)
        .has_effect(Ef::DARK_WILLOW_BEDLAM)
        .assert_false();
    s.observe_damage_since(m_bkb, foe)
        .by(Ab::BEDLAM)
        .assert_eq(1325);
}

#[test]
fn bedlam_full_duration_hit_count_at_0_25s_interval() {
    // The 0.25s interval lies between ticks; the target at east(80) is always inside 300u of the 200u orbit.
    // R1 1.0s = 204 (4 hits), R1 full 5.5s = 1071 (21 hits), R3+L15R+L10R full 6.5s = 3275 (25 hits).
    let (mut s, [d, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(18)
            .skills(&[(Ab::TERRORIZE, 1)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(80)
            .level(1)
            .items([ItemId::HEART; 3])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let m1 = s.checkpoint();
    s.hero(d).cast(Ab::BEDLAM).until_cast();
    s.advance(1.s());
    s.observe_damage_since(m1, foe)
        .by(Ab::BEDLAM)
        .assert_in(Interval::data(
            "Bedlam R1 1.0s damage: 4 hits x 51",
            204..=204,
        ));
    // Control: Bedlam duration is 5.5s (active at 5.2s, ended at 6.0s).
    s.advance(4.2.s());
    s.observe(d)
        .has_effect(Ef::DARK_WILLOW_BEDLAM)
        .assert_true();
    s.advance(800.ms());
    s.observe(d)
        .has_effect(Ef::DARK_WILLOW_BEDLAM)
        .assert_false();
    s.observe_damage_since(m1, foe)
        .by(Ab::BEDLAM)
        .assert_in(Interval::data(
            "Bedlam R1 full 5.5s cumulative damage: 21 hits x 51",
            1071..=1071,
        ));

    s.hero(d)
        .learn(Ab::TERRORIZE, 2)
        .talent("special_bonus_unique_dark_willow_4")
        .talent("special_bonus_unique_dark_willow_6")
        .refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    let m3 = s.checkpoint();
    s.hero(d).cast(Ab::BEDLAM).until_cast();
    s.advance(7.s());
    s.observe_damage_since(m3, foe)
        .by(Ab::BEDLAM)
        .assert_in(Interval::data(
            "Bedlam R3+L15R+L10R full 6.5s cumulative damage: 25 hits x 131",
            3275..=3275,
        ));
}

#[test]
fn bedlam_l25r_three_targets_dispel_stun_and_death() {
    let (mut s, [d, f1, f2, f3]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(25)
            .skills(&[(Ab::TERRORIZE, 3)])
            .talent("special_bonus_unique_dark_willow_bedlam_targets")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(80)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(0, 80))
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(0, -80))
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. L25R (+2 -> 3 targets): all 3 targets take multiple hits despite stun + Basic dispel!
    let m1 = s.checkpoint();
    s.hero(d).cast(Ab::BEDLAM).until_cast();
    s.advance(200.ms());
    s.hero(d).stun_self(1.s());
    s.basic_dispel_buffs_on(f1, d);
    s.advance(1.2.s());
    s.observe_damage_since(m1, f1)
        .by(Ab::BEDLAM)
        .assert_in(Interval::data(
            "Bedlam L25R target 1 damage in 1.4s",
            430..=700,
        ));
    s.observe_damage_since(m1, f2)
        .by(Ab::BEDLAM)
        .assert_in(Interval::data(
            "Bedlam L25R target 2 damage in 1.4s",
            430..=700,
        ));
    s.observe_damage_since(m1, f3)
        .by(Ab::BEDLAM)
        .assert_in(Interval::data(
            "Bedlam L25R target 3 damage in 1.4s",
            430..=700,
        ));

    // 2. Dark Willow dying ends Bedlam (wait 250ms for any in-flight projectile to land, then 0 further damage!).
    s.hero(d).suicide();
    s.wait_death(d);
    s.advance(250.ms());
    let m_dead = s.checkpoint();
    s.advance(1.s());
    s.observe_damage_since(m_dead, f1)
        .by(Ab::BEDLAM)
        .assert_eq(0);
}

#[test]
fn bedlam_ignores_invisible_enemies() {
    // Live Dota 7029: Bedlam does not target invisible enemies (0 damage to Shadow Blade Lion),
    // while visible control at matching distance takes heavy Bedlam damage.
    let (mut s, [d, vis_foe, invis_foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(25)
            .skills(&[(Ab::TERRORIZE, 3)])
            .talent("special_bonus_unique_dark_willow_bedlam_targets")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(80)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(0, 80))
            .items([ItemId::HEART, ItemId::SHADOW_BLADE])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(invis_foe)
        .use_item(ItemId::SHADOW_BLADE)
        .until_cast();
    s.advance(400.ms());
    s.observe(invis_foe).invisible.assert_true();

    let m0 = s.checkpoint();
    s.hero(d).cast(Ab::BEDLAM).until_cast();
    s.advance(1.2.s());
    // Control: visible enemy takes heavy Bedlam damage.
    s.observe_damage_since(m0, vis_foe)
        .by(Ab::BEDLAM)
        .assert_in(Interval::data(
            "Bedlam visible enemy control: 545",
            436..=545,
        ));
    // The invisible enemy takes 0 Bedlam damage.
    s.observe_damage_since(m0, invis_foe)
        .by(Ab::BEDLAM)
        .assert_eq(0);
}

#[test]
fn terrorize_rank_sweep_cd_duration_l15l_l25l_damage_fountain_and_gleipnir() {
    // Build 7029: mana 150, CD 100/90/80s (-20s L15L -> 60s), cast point 1.0s,
    // radius 450/500/550 (+75 Gleipnir), fear duration 2.8/3.0/3.2s,
    // L25L +500 Magical impact damage (364 on L1 Lion with 26.8% MR).
    let (mut s, [d, foe, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(25)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(890) // 590u from cast point (300u): outside 550u bare R3, inside 625u Gleipnir!
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Sweep R1/R2/R3: CD 100/90/80s, fear duration 2.8/3.0/3.2s.
    let ranks: [(u64, u64); 3] = [(100, 2800), (90, 3000), (80, 3200)];
    for (cd_secs, fear_ms) in ranks {
        s.hero(d).learn(Ab::TERRORIZE, 1).refresh_hero(true, true);
        s.hero(foe).at(arena_east(300)).hold();
        s.set_mana(d, 300);
        let m0 = s.checkpoint();
        s.hero(d)
            .cast_on(Ab::TERRORIZE, arena_east(300))
            .until_cast();
        s.observe(d).mana.assert_in(Interval::data(
            "Terrorize 150 mana + 1s cast regen",
            149..=160,
        ));
        s.observe(d)
            .ability(Ab::TERRORIZE)
            .cooldown
            .assert_in(Interval::data(
                "Terrorize CD by rank",
                ((cd_secs * 1000) - 400).ms()..=(cd_secs * 1000).ms(),
            ));
        s.wait_effect(foe, Ef::DARK_WILLOW_FEAR);
        s.observe(foe).silenced.assert_true();
        s.observe(foe).muted.assert_true();
        s.observe(foe).disarmed.assert_true();
        s.observe(edge_foe)
            .has_effect(Ef::DARK_WILLOW_FEAR)
            .assert_false();
        s.observe_damage_since(m0, foe)
            .by(Ab::TERRORIZE)
            .assert_eq(0);

        // Still feared 250ms before end, fled > 150u toward Dire fountain, unfeared 250ms after end.
        s.advance((fear_ms - 250).ms());
        s.observe(foe)
            .has_effect(Ef::DARK_WILLOW_FEAR)
            .assert_true();
        s.observe(foe).pos.assert_outside(arena_east(300), fx(150));
        s.advance(500.ms());
        s.observe(foe)
            .has_effect(Ef::DARK_WILLOW_FEAR)
            .assert_false();
    }

    // L15L (-20s CD -> 60s) + L25L (+500 Magical -> 364 on L1 Lion) + Gleipnir (hits edge_foe at 590u)!
    s.hero(foe).at(arena_east(300)).hold();
    s.hero(edge_foe).at(arena_east(890)).hold();
    s.hero(d)
        .talent("special_bonus_unique_dark_willow_7")
        .talent("special_bonus_unique_dark_willow_2")
        .item("item_gungir")
        .refresh_hero(true, true);
    let m1 = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::TERRORIZE, arena_east(300))
        .until_cast();
    s.observe(d)
        .ability(Ab::TERRORIZE)
        .cooldown
        .assert_in(Interval::data(
            "Terrorize R3 + L15L 60s CD",
            59.5.s()..=60.s(),
        ));
    s.wait_effect(foe, Ef::DARK_WILLOW_FEAR);
    s.observe(edge_foe)
        .has_effect(Ef::DARK_WILLOW_FEAR)
        .assert_true();
    s.observe_damage_since(m1, foe)
        .by(Ab::TERRORIZE)
        .assert_eq(364);
}

#[test]
fn terrorize_cast_cancel_dispel_bkb_caster_death_and_bedlam_exclusivity() {
    let (mut s, [d, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(25)
            .skills(&[(Ab::TERRORIZE, 3)])
            .talent("special_bonus_unique_dark_willow_2")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(800)
            .items([ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Holding during Terrorize's 1.0s cast point cancels it with 0 CD and 0 mana spent!
    s.set_mana(d, 300);
    s.hero(d).cast_on(Ab::TERRORIZE, arena_east(800));
    s.advance(400.ms());
    s.hero(d).hold();
    s.advance(800.ms());
    s.observe(d)
        .ability(Ab::TERRORIZE)
        .cooldown
        .assert_eq(0.s());
    s.observe(d).mana.assert_in(Interval::data(
        "Cancelled Terrorize keeps >= 300 mana",
        300..=320,
    ));
    s.observe(foe)
        .has_effect(Ef::DARK_WILLOW_FEAR)
        .assert_false();

    // 2. Terrorize wisp in flight locks out Bedlam; BKB suppresses Fear (modifier applies dormantly,
    //    hero not silenced/disarmed and does not flee) & reduces L25L +500 Magical damage by 60% MR (146 dmg);
    //    Bedlam unlocks once Jex returns!
    s.hero(d).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::TERRORIZE, arena_east(800))
        .until_cast();
    s.hero(d).try_cast(Ab::BEDLAM).allow_rejected();
    s.advance(100.ms());
    s.observe(d)
        .has_effect(Ef::DARK_WILLOW_BEDLAM)
        .assert_false();
    s.advance(450.ms()); // 800u / 2000 = 0.4s outbound
    s.observe(foe)
        .has_effect(Ef::DARK_WILLOW_FEAR)
        .assert_true();
    s.observe(foe).silenced.assert_false();
    s.observe(foe).disarmed.assert_false();
    s.observe(foe).pos.assert_eq(arena_east(800));
    s.observe_damage_since(m_bkb, foe)
        .by(Ab::TERRORIZE)
        .assert_eq(146);
    // Jex returns 800u / 800 speed = 1.0s -> Bedlam unlocked!
    s.advance(1.3.s());
    s.hero(d).refresh_hero(true, true);
    s.hero(d).cast(Ab::BEDLAM).until_cast();
    s.observe(d)
        .has_effect(Ef::DARK_WILLOW_BEDLAM)
        .assert_true();
    s.wait_effect_end(d, Ef::DARK_WILLOW_BEDLAM);

    // 3. Terrorize already in flight survives Dark Willow's death and fears target, and Basic Dispel clears it!
    s.advance(7.s()); // wait BKB off
    s.hero(d).refresh_hero(true, true);
    s.hero(d)
        .cast_on(Ab::TERRORIZE, arena_east(800))
        .until_cast();
    s.hero(d).suicide();
    s.wait_death(d);
    s.wait_effect(foe, Ef::DARK_WILLOW_FEAR);
    s.basic_dispel_debuffs(foe);
    s.observe(foe)
        .has_effect(Ef::DARK_WILLOW_FEAR)
        .assert_false();
}

#[test]
fn terrorize_order_is_rejected_upfront_while_bedlam_is_active() {
    let (mut s, [d, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(18)
            .skills(&[(Ab::TERRORIZE, 3)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(800).held().no_auto_attack(),
    ])
    .build();

    // Control: without Bedlam the same Terrorize order is taken and fears the target.
    s.set_mana(d, 300);
    s.hero(d)
        .cast_on(Ab::TERRORIZE, arena_east(800))
        .until_cast();
    s.wait_effect(foe, Ef::DARK_WILLOW_FEAR);
    s.observe(foe)
        .has_effect(Ef::DARK_WILLOW_FEAR)
        .assert_true();
    // The wisp flies back 800u at 800 u/s, well before the 3.2s fear ends; Bedlam waits for it.
    s.wait_effect_end(foe, Ef::DARK_WILLOW_FEAR);

    s.hero(d).refresh_hero(true, true);
    s.hero(d).cast(Ab::BEDLAM).until_cast();
    s.observe(d)
        .has_effect(Ef::DARK_WILLOW_BEDLAM)
        .assert_true();
    // Last: a taken order fails this check with a hard stop in dotaoss.
    s.hero(d)
        .try_cast_on(Ab::TERRORIZE, arena_east(800))
        .expect_any_rejected();
}

#[test]
fn bedlam_order_is_rejected_upfront_while_terrorize_wisp_flies() {
    let (mut s, [d, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(18)
            .skills(&[(Ab::TERRORIZE, 3)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(800).held().no_auto_attack(),
    ])
    .build();

    // Control: without a Terrorize wisp the same Bedlam order is taken.
    s.hero(d).cast(Ab::BEDLAM).until_cast();
    s.observe(d)
        .has_effect(Ef::DARK_WILLOW_BEDLAM)
        .assert_true();
    s.wait_effect_end(d, Ef::DARK_WILLOW_BEDLAM);

    s.hero(d).refresh_hero(true, true);
    s.hero(d)
        .cast_on(Ab::TERRORIZE, arena_east(800))
        .until_cast();
    // Last: a taken order fails this check with a hard stop in dotaoss.
    s.hero(d).try_cast(Ab::BEDLAM).expect_any_rejected();
}

#[test]
fn bedlams_wisp_circles_clockwise_from_the_west() {
    // Dota 7029: whichever way she faces, the wisp is at 138 degrees by the first look after the
    // cast, then at 90, 50 and -30: 8 degrees a tick, clockwise. An enemy 200 units to the east is
    // within its 300 for the 4 hits it makes on its way over the north. Here it leaves him at once
    // and is only back for a second hit after a whole round.
    let (mut s, [willow, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(20)
            .learn(Ab::TERRORIZE, 1),
        Seat::dire(HeroId::AXE).east(80).level(20),
    ])
    .passive()
    .build();
    // Control: 80 units away he is within its reach all the way round, whoever goes which way.
    let near = s.checkpoint();
    s.hero(willow).cast(Ab::BEDLAM).until_cast();
    s.advance(1300.ms());
    s.observe_damage_since(near, foe)
        .by(Ab::BEDLAM)
        .assert_in(Interval::data("5 hits of 70 * 0.6895", 241..=245));
    s.wait_effect_end(willow, Ef::DARK_WILLOW_BEDLAM);

    s.hero(willow).refresh();
    s.hero(foe).at(arena_east(200));
    s.advance(200.ms());
    let far = s.checkpoint();
    s.hero(willow).cast(Ab::BEDLAM).until_cast();
    s.advance(1300.ms());
    s.observe_damage_since(far, foe)
        .by(Ab::BEDLAM)
        .assert_in(Interval::data("4 hits of 70 * 0.6895", 193..=196));
}

#[test]
fn bedlams_first_strike_comes_with_the_cast() {
    // Dota 7029: the wisp shoots as it sets out, and the bolt has hit by 0.2 s. Here an
    // `attack_interval` of 0.25 s runs out first.
    let (mut s, [willow, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(20)
            .learn(Ab::TERRORIZE, 1),
        Seat::dire(HeroId::AXE).east(80).level(20),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let start = s.checkpoint();
    s.hero(willow).cast(Ab::BEDLAM).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(start, foe)
        .by(Ab::BEDLAM)
        .assert_in(Interval::data("1 hit of 70 * 0.6895", 48..=49));
}

/// Jex strikes any enemy hero or creep in reach. Heroes do not come first: with both always in
/// reach, live Dota spent 12 of 21 strikes on the creep.
#[test]
#[ignore = "pv3 RED: Bedlam strikes creeps and heroes alike (live 12 of 21 strikes on the creep; dotaoss all on the hero)"]
fn bedlam_strikes_a_creep_beside_a_hero_too() {
    let (mut s, [d, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(6)
            .learn(Ab::TERRORIZE, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .offset(0, 90)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    // Jex circles 200 out and reaches 300, so neither is ever out of reach.
    let creep = s.spawn_demo_melee_creep(d, Team::Dire, arena_offset(0, -60));
    s.unit(creep).hold();

    let mark = s.checkpoint();
    s.hero(d).cast(Ab::BEDLAM).until_cast();
    s.wait_effect_end(d, Ef::DARK_WILLOW_BEDLAM);
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::BEDLAM)
        .assert_gt(0);
    s.observe_damage_since(mark, creep)
        .by_ability(Ab::BEDLAM)
        .assert_gt(0);
}

/// The feared "run toward their home fountain", and a neutral creep has none: it stands where the
/// fear caught it.
#[test]
#[ignore = "pv3 RED: a neutral creep feared by Terrorize stands still (live; dotaoss runs it away from Dark Willow)"]
fn terrorize_leaves_a_neutral_creep_standing() {
    let (mut s, [d, _axe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_WILLOW)
            .level(18)
            .learn(Ab::TERRORIZE, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(3000).held().no_auto_attack(),
    ])
    .with_spectator()
    .at_game_time(0)
    .build();
    let (khan, camp) = s.spawn_isolated_camp_neutral(d, NeutralKind::CentaurKhan);
    s.hero(d).at(camp + Vec2::from_ints(-450, 0)).hold();
    s.hero(d).cast_on(Ab::TERRORIZE, camp).until_cast();
    s.wait_for_unit_effect(khan, Ef::DARK_WILLOW_FEAR, 2.s());
    s.advance(100.ms());
    let caught_at = s.unit_view(khan).pos;
    s.advance(2.s());
    // Control: still feared.
    s.observe(khan)
        .has_effect(Ef::DARK_WILLOW_FEAR)
        .assert_true();
    s.observe(khan).pos.assert_eq(caught_at);
}
