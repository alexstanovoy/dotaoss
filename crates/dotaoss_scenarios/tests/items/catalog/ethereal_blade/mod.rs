//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Ethereal Blade
//! (`item_ethereal_blade`) and its paid recipe (`item_recipe_ethereal_blade`).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{ControlKind, EffectId, Fixed, HeroId, Target};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn ethereal_blade_recipe_combine_stats_enemy_blast_scaling_slow_and_duration() {
    // Ethereal Blade (`item_ethereal_blade`, cost 5200):
    //   Recipe: item_ultimate_orb (2800) + item_ghost* (1500) + item_recipe_ethereal_blade (900) = 5200.
    //   Passive: +25 STR (+500 HP), +25 AGI (+4.167 armor), +25 INT (+300 mana).
    //   Active (`CD 20s`, `mana 100`, `cast_range 800`, `proj_speed 1400`, `shared_cd "ethereal"`):
    //     Enemy: applies Ethereal (-30% MR) + -80% MS slow for 4.0s + 50 + 1.0*(caster STR+AGI+INT)
    //     magical damage (amplified by the -30% ethereal MR debuff!).
    // Lion L1 (18/18/19, total 55) + E-Blade (+25/+25/+25 -> 43/43/44, total 130):
    //   max_hp = 560 + 500 = 1060, max_mana = 303 + 300 = 603, armor = 43/6 = 7.167.
    //   Blast raw = 50 + 130 = 180 magical.
    //   Foe Lion L1 + Heart (27.375% MR): ethereal amp -> 180 * 0.72625 * 1.30 = 169.94 (169..171).
    //   Slow -80%: 290 * 0.20 = 58 -> clamped to 100 min MS!
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Standalone recipe grants zero stats.
    s.hero(lion).item("item_recipe_ethereal_blade");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_recipe_ethereal_blade")
        .has
        .assert_true();
    s.observe(lion).max_hp.assert_eq(560);

    // Combine Ultimate Orb + Ghost Scepter + Recipe -> Ethereal Blade.
    s.hero(lion).item("item_ultimate_orb").item("item_ghost");
    s.advance(200.ms());
    s.observe(lion)
        .item("item_ethereal_blade")
        .has
        .assert_true();
    s.observe(lion)
        .item("item_recipe_ethereal_blade")
        .has
        .assert_false();
    s.observe(lion).max_hp.assert_eq(1060);
    s.observe(lion).max_mana.assert_eq(603);
    s.observe(lion).armor.assert_in(Interval::data(
        "Lion L1 (18 AGI) + E-Blade (+25 AGI) = 43/6 = 7.167 armor",
        Fixed::from_ratio(714, 100)..=Fixed::from_ratio(719, 100),
    ));

    // Cast on enemy: 100 mana, 20s CD, 180 raw * 0.72625 * 1.30 = 169.94 dmg, ethereal + -80% slow (clamped 100 MS).
    let m1 = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_ethereal_blade", foe)
        .until_hit_on(foe);
    s.advance(100.ms());
    s.observe(lion).mana.assert_in(Interval::data(
        "E-Blade 100 mana cost: 603 - 100 = 503",
        502..=505,
    ));
    s.observe(lion)
        .item("item_ethereal_blade")
        .cooldown
        .assert_in(Interval::data("E-Blade 20s CD", 19.3.s()..=20.0.s()));
    s.observe_damage_since(m1, foe)
        .by_item("item_ethereal_blade")
        .assert_in(Interval::data(
            "E-Blade blast: (50 + 130) * 0.72625 * 1.30 = 169.94",
            169..=171,
        ));
    s.observe(foe).ethereal.assert_true();
    s.observe(foe)
        .has_effect(EffectId::ETHEREAL_BLADE_SLOW)
        .assert_true();
    s.observe(foe).move_speed.assert_eq(fx(100));

    // Follow-up magic damage (Dagon 1 = 400) benefits from -30% ethereal MR: 400 * 0.72625 * 1.30 = 377.65.
    s.hero(lion).item("item_dagon");
    s.advance(100.ms());
    let m_mag = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon", foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_mag, foe)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Dagon 1 on ethereal target: 400 * 0.72625 * 1.30 = 377.65",
            377..=379,
        ));

    // Duration 4.0s: still active at +3.0s from hit, expired by +4.3s.
    s.advance(2.8.s());
    s.observe(foe).ethereal.assert_true();
    s.advance(1.3.s());
    s.observe(foe).ethereal.assert_false();
    s.observe(foe)
        .has_effect(EffectId::ETHEREAL_BLADE_SLOW)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fx(290));

    // Verify scaling uses CASTER attributes (Lion now holds Dagon 1 (+18 attrs) + Ultimate Orb (+45 attrs)
    // -> 130 + 63 = 193 attrs -> blast raw = 50 + 193 = 243 -> 243 * 0.72625 * 1.30 = 229.42 (228..231)).
    s.hero(lion).item("item_ultimate_orb").refresh();
    s.set_hp(foe, 1360);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_ethereal_blade", foe)
        .until_hit_on(foe);
    s.advance(100.ms());
    s.observe_damage_since(m2, foe)
        .by_item("item_ethereal_blade")
        .assert_in(Interval::data(
            "E-Blade scales with caster all attributes (193 -> 243 * 0.72625 * 1.30 = 229.42)",
            228..=231,
        ));
}

#[test]
fn ethereal_blade_ally_save_dispel_nullifier_disjoint_and_shared_cd() {
    // 1. Casting E-Blade on an ally applies 4.0s Ethereal with 0 damage and NO slow (290 MS).
    // 2. Basic dispel strips enemy E-Blade; Nullifier continuously dispels ally E-Blade.
    // 3. Blink Dagger disjoints in-flight E-Blade projectile (1400 speed over 700u = 0.5s flight).
    // 4. Upgrading Ghost Scepter (on 22s CD) into E-Blade inherits CD (`item_ghost*`, shared `"ethereal"`).
    let (mut s, [lion, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_ethereal_blade"),
        Seat::rad(HeroId::LION).level(1).east(200),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(700)
            .item("item_blink")
            .item("item_nullifier"),
    ])
    .passive()
    .build();

    // 1. Cast on ally: ethereal true, 0 dmg, MS stays 290 (no slow!).
    //    Ally E-Blade deals 0 damage so synchronize by cast + 300ms flight (200u / 1400 = 0.14s).
    let m_ally = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_ethereal_blade", ally)
        .until_cast();
    s.advance(300.ms());
    s.observe_damage_since(m_ally, ally).assert_eq(0);
    s.observe(ally).ethereal.assert_true();
    s.observe(ally)
        .has_effect(EffectId::ETHEREAL_BLADE_SLOW)
        .assert_false();
    s.observe(ally).move_speed.assert_eq(fx(290));

    // Nullifier strips ally Ethereal (Nullifier also deals 0 dmg on hit; 500u / 1100 = 0.45s flight).
    s.hero(foe).use_item_on("item_nullifier", ally).until_cast();
    s.advance(600.ms());
    s.observe(ally).ethereal.assert_false();

    // 2. Disjoint: cast E-Blade at foe (700u away, ~0.50s flight), Blink at 0.15s -> disjointed!
    s.hero(lion).refresh();
    s.advance(3.5.s());
    let m_disj = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_ethereal_blade", foe)
        .until_cast();
    s.advance(150.ms());
    s.hero(foe)
        .use_item_on("item_blink", dotaoss_testkit::arena_east(1200))
        .until_cast();
    s.advance(600.ms());
    s.observe(foe).ethereal.assert_false();
    s.observe_damage_since(m_disj, foe).assert_eq(0);

    // 3. Upgrade Ghost Scepter mid-CD (`item_ghost*` + Ultimate Orb + Recipe -> E-Blade) inherits CD!
    s.hero(ally).item("item_ghost");
    s.advance(100.ms());
    s.hero(ally).use_item("item_ghost").until_cast();
    s.advance(100.ms());
    s.hero(ally)
        .item("item_ultimate_orb")
        .item("item_recipe_ethereal_blade");
    s.advance(100.ms());
    s.observe(ally)
        .item("item_ethereal_blade")
        .has
        .assert_true();
    s.observe(ally)
        .item("item_ethereal_blade")
        .cooldown
        .assert_in(Interval::data(
            "Upgrading Ghost Scepter mid-CD (22s) into E-Blade inherits CD (~21.8s)",
            20.5.s()..=22.0.s(),
        ));
}

#[test]
fn ethereal_blade_linkens_lotus_bkb_dispel_silence_mute_and_illusion() {
    let (mut s, [lion, linkens_foe, lotus_foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_ethereal_blade"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(300)
            .item("item_sphere"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(400)
            .item("item_lotus_orb"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(500)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // 1. Linken's Sphere blocks E-Blade (no damage, no ethereal, Linken's on CD).
    let m1 = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_ethereal_blade", linkens_foe)
        .until_cast();
    s.advance(400.ms());
    s.observe(linkens_foe).ethereal.assert_false();
    s.observe_damage_since(m1, linkens_foe).assert_eq(0);
    s.observe(linkens_foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's popped by E-Blade",
            13.0.s()..=14.0.s(),
        ));

    // 2. Lotus Orb reflects E-Blade back onto Lion; basic dispel removes enemy E-Blade debuff!
    s.hero(lion).refresh();
    s.hero(lotus_foe)
        .use_item_on("item_lotus_orb", lotus_foe)
        .until_cast();
    s.hero(lion)
        .use_item_on("item_ethereal_blade", lotus_foe)
        .until_hit_on(lotus_foe);
    s.advance(400.ms());
    s.observe(lotus_foe).ethereal.assert_true();
    s.observe(lion).ethereal.assert_true();
    s.dispel(lotus_foe, false, false);
    s.dispel(lion, false, false);
    s.advance(100.ms());
    s.observe(lotus_foe).ethereal.assert_false();
    s.observe(lotus_foe)
        .has_effect(EffectId::ETHEREAL_BLADE_SLOW)
        .assert_false();
    s.observe(lion).ethereal.assert_false();

    // 3. BKB (+60% MR in 7.42a): blocks Ethereal & Slow debuffs, while blast still deals
    //    reduced magic damage: (50 + 130) * 0.72625 * 0.40 = 52.29 (52..=54)!
    s.hero(lion).refresh();
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m3 = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_ethereal_blade", bkb_foe)
        .until_cast();
    s.advance(500.ms());
    s.observe(bkb_foe).ethereal.assert_false();
    s.observe_damage_since(m3, bkb_foe)
        .by_item("item_ethereal_blade")
        .assert_in(Interval::data(
            "E-Blade through BKB (+60% MR, no ethereal amp): 180 * 0.72625 * 0.40 = 52.29",
            52..=54,
        ));

    // 4. Manta illusion inherits +25 STR/AGI/INT: Lion (560/303) + E-Blade (500/300) + Manta (200/120) = 1260 / 723.
    s.hero(lion).item("item_manta").refresh();
    s.advance(100.ms());
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.observe(ill).max_hp.assert_eq(1260);
    s.observe(ill).max_mana.assert_eq(723);

    // 5. Silence allows E-Blade; Mute blocks E-Blade (hard-stopping check last).
    s.hero(lion)
        .refresh()
        .control(Target::None, ControlKind::Silence, 2.s());
    s.hero(lion)
        .use_item_on("item_ethereal_blade", lotus_foe)
        .until_hit_on(lotus_foe);
    s.observe(lotus_foe).ethereal.assert_true();

    s.hero(lion).refresh().mute(2.s());
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_ethereal_blade", lotus_foe)
        .expect_any_rejected();
}

#[test]
fn ethereal_blade_recipe_non_activatable() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_recipe_ethereal_blade"),
        Seat::dire(HeroId::LION).level(1).east(300),
    ])
    .passive()
    .build();

    s.observe(lion)
        .item("item_recipe_ethereal_blade")
        .has
        .assert_true();
    s.hero(lion)
        .try_use_item("item_recipe_ethereal_blade")
        .expect_any_rejected();
}

#[test]
fn ethereal_blade_ordered_mid_tp_scroll_waits_for_the_teleport_to_land() {
    // Live Dota 7.42a (`7029`): an item order given while a TP Scroll channels is queued until the
    // teleport lands (`UNIT_TARGET`): the item stays unused mid-channel and the caster teleports,
    // then the order runs.
    // Control: the same order outside a channel uses the item at once in both engines.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_ethereal_blade")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();

    s.hero(lion)
        .use_item_on("item_ethereal_blade", lion)
        .until_cast();
    s.observe(lion)
        .item("item_ethereal_blade")
        .cooldown
        .assert_in(Interval::data(
            "Ethereal Blade 20s cooldown starts at once outside a channel",
            19.9.s()..=20.s(),
        ));
    s.hero(lion).stop();
    s.advance(100.ms());
    s.hero(lion).at(ARENA_WEST).refresh();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_tpscroll", arena_east(1200))
        .until_cast();
    s.advance(200.ms());
    s.hero(lion).use_item_on("item_ethereal_blade", lion);
    s.advance(800.ms());
    s.observe(lion)
        .item("item_ethereal_blade")
        .cooldown
        .assert_eq(Duration::ZERO);
    s.advance(2.3.s());
    s.observe(lion).pos.assert_outside(ARENA_WEST, fx(1000));
}

#[test]
fn ethereal_blade_enemy_ethereal_duration_is_shortened_by_status_resistance() {
    // Positive control: against Spirit Breaker with Bulldoze (70% SR), Ethereal Blade's slow
    // (`modifier_item_ethereal_blade_slow`) is cut from 4.0s to 1.20s (gone by +2.0s).
    // Failing contract: Ethereal itself (`modifier_item_ethereal_blade_ethereal`) is also cut to
    // 1.20s on live Dota 7029 (gone by +2.0s), whereas dotaoss marks `GHOST_FORM` non-harmful so
    // it ignores Status Resistance and lasts the full 4.0s.
    let (mut s, [lion, sb]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_ethereal_blade"),
        Seat::dire(HeroId::SPIRIT_BREAKER)
            .level(7)
            .east(350)
            .learn(dotaoss_proto::AbilityId::BULLDOZE, 4)
            .item("item_heart"),
    ])
    .passive()
    .build();

    s.hero(sb)
        .cast(dotaoss_proto::AbilityId::BULLDOZE)
        .until_cast();
    s.hero(lion)
        .use_item_on("item_ethereal_blade", sb)
        .until_hit_on(sb);
    // Control: both ethereal and slow land on impact.
    s.observe(sb).ethereal.assert_true();
    s.observe(sb)
        .has_effect(EffectId::ETHEREAL_BLADE_SLOW)
        .assert_true();
    s.advance(2.0.s());
    s.observe(sb)
        .has_effect(EffectId::ETHEREAL_BLADE_SLOW)
        .assert_false();
    s.observe(sb).ethereal.assert_false();
}

#[test]
fn ethereal_blade_self_ethereal_is_suppressed_while_black_king_bar_is_active() {
    // Positive control: self-casting Ethereal Blade makes Lion Ethereal (`ethereal == true`).
    // Failing contract: activating Black King Bar while self-Ethereal suppresses Ethereal attack
    // immunity on live Dota 7029 (`ethereal == false` while `debuff_immune == true`), whereas
    // dotaoss keeps `GHOST_FORM` active during BKB (`ethereal == true`).
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_ethereal_blade")
            .item("item_black_king_bar"),
        Seat::dire(HeroId::AXE).level(1).east(500),
    ])
    .passive()
    .build();

    s.hero(lion)
        .use_item_on("item_ethereal_blade", lion)
        .until_cast();
    s.advance(100.ms());
    // Control: Lion is Ethereal before BKB.
    s.observe(lion).ethereal.assert_true();

    s.hero(lion).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.observe(lion).debuff_immune.assert_true();
    s.observe(lion).ethereal.assert_false();
}
