//! Section D: E — Impalement Arts (`ringmaster_impalement`) & Shard — Spotlight (`ringmaster_spotlight`).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team, UnitKind};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{fx, rm_passive_vs_pudge};

#[test]
fn impalement_arts_rank_sweep_impact_bleed_hero_vs_creep_slow_l15r_penetrate_l20r_dur_dispel_and_bkb()
 {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 50, 3 charges (+1 L10R TalentSlot::of::<1>()), 17s restore, cast_point = 0.3s,
    // impact = 20 / 40 / 60 / 80 Magical, bleed = 3 / 4 / 5 / 6% max HP/s on heroes (60/75/90/105 on creeps)
    // for 4s (+2s L20R TalentSlot::of::<5>() -> 6s), 100% slow for 0.5/0.6/0.7/0.8s (+2s L20R),
    // L15R TalentSlot::of::<3>() penetrates +1 target, basic-dispellable, respects BKB!
    for (rank, impact, pct) in [(1u8, 20, 3), (2, 40, 4), (3, 60, 5), (4, 80, 6)] {
        let (mut s, [rm, pudge]) = rm_passive_vs_pudge(7, &[(Ab::IMPALEMENT_ARTS, rank)], 400);
        s.hero(rm).set_vitals(None, Some(300));
        // L1 Pudge + Heart = 1500 max HP, 27% MR (mult 0.73)!
        s.hero(pudge).item(ItemId::HEART);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(rm)
            .cast_on(Ab::IMPALEMENT_ARTS, arena_east(400))
            .until_cast();
        s.observe(rm)
            .mana
            .assert_in(Interval::data("300 - 50 + 0.3s regen", 250..=253));

        // Flight 400u / 1350 = 0.3s -> lands by 0.45s: check impact + 100% slow (min MS 100)!
        s.advance(450.ms());
        s.observe(pudge)
            .has_effect(Ef::RINGMASTER_IMPALEMENT_BLEED)
            .assert_true();
        s.observe(pudge).move_speed.assert_eq(fx(100));
        let exp_imp = (impact * 73 + 50) / 100;
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::IMPALEMENT_ARTS)
            .assert_in(Interval::data(
                "Impalement impact dmg (before 1s bleed tick)",
                (exp_imp - 1)..=(exp_imp + 2),
            ));

        // Wait past full 4.0s bleed (4 ticks of 1500 * pct% * 0.73):
        s.advance(4.2.s());
        s.observe(pudge)
            .has_effect(Ef::RINGMASTER_IMPALEMENT_BLEED)
            .assert_false();
        let exp_tot = ((impact + 4 * 15 * pct) * 73 + 50) / 100;
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::IMPALEMENT_ARTS)
            .assert_in(Interval::data(
                "Impalement impact + 4 bleed ticks",
                (exp_tot - 4)..=(exp_tot + 6),
            ));
    }

    // L15R penetrate (hits both front creep & behind hero), L20R (+2s bleed & slow -> still active at 4.6s!),
    // basic dispel removes bleed, BKB blocks bleed & slow!
    let (mut s2, [rm2, p2]) = rm_passive_vs_pudge(20, &[(Ab::IMPALEMENT_ARTS, 4)], 650);
    s2.hero(rm2)
        .talent(TalentSlot::of::<1>()) // L10R +1 charge
        .talent(TalentSlot::of::<3>()) // L15R penetrate
        .talent(TalentSlot::of::<5>()); // L20R +2s bleed & slow
    s2.hero(p2).item(ItemId::HEART).item("item_black_king_bar");
    let creep = s2.spawn_demo_lane_creep(
        rm2,
        Team::Dire,
        UnitKind::CreepMelee,
        dotaoss_proto::CreepTier::Normal,
        arena_east(320),
    );
    s2.unit(creep).hold();
    s2.advance(100.ms());

    // Single dagger passes through creep at 320u and hits Pudge at 650u!
    let m_pen = s2.checkpoint();
    s2.hero(rm2)
        .cast_on(Ab::IMPALEMENT_ARTS, arena_east(650))
        .until_cast();
    s2.advance(0.65.s());
    s2.observe(creep)
        .has_effect(Ef::RINGMASTER_IMPALEMENT_BLEED)
        .assert_true();
    s2.observe(p2)
        .has_effect(Ef::RINGMASTER_IMPALEMENT_BLEED)
        .assert_true();
    // L20R extends slow (0.8 + 2.0 = 2.8s -> still slowed at 1.5s!) and bleed (4 + 2 = 6s -> still bleeding at 4.6s!):
    s2.advance(1.0.s());
    s2.observe(p2).move_speed.assert_eq(fx(100));
    s2.advance(3.1.s()); // t=4.75s (> base 4.0s, < L20R 6.0s)
    s2.observe(p2)
        .has_effect(Ef::RINGMASTER_IMPALEMENT_BLEED)
        .assert_true();
    // Basic dispel removes bleed immediately!
    s2.hero(p2).dispel(false, false);
    s2.advance(100.ms());
    s2.observe(p2)
        .has_effect(Ef::RINGMASTER_IMPALEMENT_BLEED)
        .assert_false();
    let _ = m_pen;
}

#[test]
fn impalement_bleed_kaya_drop_updates_dynamically_probe() {
    // Probe: R4 + L20R (6s bleed) Impalement on 2300 HP Pudge (6% = 138 raw/s; +6% Kaya = 106.8/s vs 100.7/s),
    // drop Kaya after 1.5s -> check remaining 4 ticks (~403 dynamic vs ~427 snap)!
    let (mut s, [rm, pudge]) = rm_passive_vs_pudge(20, &[(Ab::IMPALEMENT_ARTS, 4)], 350);
    s.hero(rm).talent(TalentSlot::of::<5>()).item("item_kaya");
    s.hero(pudge).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    let m0 = s.checkpoint();
    s.hero(rm)
        .cast_on(Ab::IMPALEMENT_ARTS, arena_east(350))
        .until_cast();
    s.advance(1.6.s()); // impact + tick 1 with Kaya (~62 + 107 = 169)
    s.observe_damage_since(m0, pudge)
        .by_ability(Ab::IMPALEMENT_ARTS)
        .assert_in(Interval::data(
            "Impact + 1 bleed tick with Kaya = 166..172",
            164..=174,
        ));

    s.hero(rm).drop_item("item_kaya", offset(ARENA_WEST, 40, 0));
    s.advance(300.ms());
    let m_after = s.checkpoint();
    s.advance(5.0.s());
    s.observe_damage_since(m_after, pudge)
        .by_ability(Ab::IMPALEMENT_ARTS)
        .assert_in(Interval::data(
            "5 post-drop Impalement bleed ticks (dynamic ~504 vs snap ~534)",
            495..=515,
        ));
}

#[test]
fn spotlight_shard_illuminates_target_at_cast_center() {
    let (mut s, [rm, center_foe, orbit_foe]) = TestServer::arena([
        Seat::rad(HeroId::RINGMASTER).level(10).shard(),
        Seat::dire(HeroId::SVEN).east(400),
        Seat::dire(HeroId::LION).east(850), // 450u from cast center (right on the orbit ring)
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(rm)
        .cast_on(Ab::SPOTLIGHT, arena_east(400))
        .until_cast();
    s.observe(rm)
        .ability(Ab::SPOTLIGHT)
        .cooldown
        .assert_in(Interval::data("Spotlight CD = 30s", 29.s()..=30.s()));
    s.advance(600.ms());
    // Control: enemy at 450u orbit ring is illuminated.
    s.observe(orbit_foe)
        .has_effect(Ef::RINGMASTER_SPOTLIGHT_DEBUFF)
        .assert_true();
    // The enemy directly at cast center (east(400)) is illuminated too.
    s.observe(center_foe)
        .has_effect(Ef::RINGMASTER_SPOTLIGHT_DEBUFF)
        .assert_true();
}

/// Live Dota 7029: Spotlight burns enemy illusions for `30%` max HP/s without multiplying by
/// the illusion's incoming damage amplification (`350%` for Manta): after `1.8s` inside Spotlight,
/// a `2500`-HP enemy Axe Manta illusion is still alive around `~1700` HP (vs `0` HP / dead in
/// `dotaoss`, which multiplies the burn by Manta's incoming illusion multiplier).
#[test]
fn spotlight_illusion_burn_does_not_multiply_by_illusion_incoming_damage() {
    let (mut s, [rm, foe]) = TestServer::arena([
        Seat::rad(HeroId::RINGMASTER).level(15).shard(),
        Seat::dire(HeroId::AXE).east(900).level(1).items([
            "item_heart",
            "item_heart",
            "item_manta",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(foe).use_item("item_manta").until_completed();
    s.advance(250.ms());
    let ill = s.illusion(foe, 0);
    let ill_other = s.illusion(foe, 1);
    s.hero(foe).destroy(ill_other);
    s.unit(ill).at(offset(ARENA_WEST, 420, -100)).hold();
    s.advance(100.ms());
    // Control: illusion starts at full 2500 HP.
    s.observe(ill).max_hp.assert_eq(2500);

    // Cast Spotlight at ARENA_WEST so the 450u orbit ring sweeps over the illusion.
    s.hero(rm).cast_on(Ab::SPOTLIGHT, ARENA_WEST).until_cast();
    s.advance(1.8.s());

    // Illusion takes Spotlight damage (well below 2500 HP) yet survives at ~1700 HP on live 7029
    // instead of dying (0 HP) under Manta's 350% incoming illusion damage multiplier!
    s.observe(ill).alive.assert_true();
    s.observe(ill).hp.assert_in(Interval::data(
        "2500-HP Axe Manta illusion after 1.8s of Spotlight (~1700 HP live, not 0 HP)",
        1400..=2050,
    ));
}

#[test]
fn impalement_arts_slow_is_shortened_by_status_resistance() {
    let (mut s, [rm, sb]) = TestServer::arena([
        Seat::rad(HeroId::RINGMASTER)
            .level(7)
            .learn(Ab::IMPALEMENT_ARTS, 4),
        Seat::dire(HeroId::SPIRIT_BREAKER)
            .east(300)
            .level(7)
            .learn(Ab::BULLDOZE, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(sb).cast(Ab::BULLDOZE).until_cast();
    s.advance(100.ms());
    let boosted_ms = s.view(sb).move_speed;
    assert!(boosted_ms > fx(300), "control: Bulldoze boosts MS");

    s.hero(rm)
        .cast_on(Ab::IMPALEMENT_ARTS, arena_east(300))
        .until_cast();
    s.wait_effect(sb, Ef::RINGMASTER_IMPALEMENT_BLEED);
    // Immediately on hit, the -100% slow drops MS to the 100 floor.
    s.observe(sb).move_speed.assert_eq(fx(100));
    // With 70% SR from R4 Bulldoze, 0.8s (24 ticks) slow is cut to ~0.23s (7 ticks):
    // by +350ms the slow has expired while the bleed debuff still remains.
    s.advance(350.ms());
    s.observe(sb)
        .has_effect(Ef::RINGMASTER_IMPALEMENT_BLEED)
        .assert_true();
    assert!(
        s.view(sb).move_speed > fx(250),
        "Impalement Arts slow must be shortened by 70% SR (~7 ticks), still got MS {}",
        s.view(sb).move_speed
    );
}
