//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Echo Sabre
//! (`item_echo_sabre`).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::Team;
use dotaoss_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::offset;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

/// Echo Sabre (`item_echo_sabre`, 2700g = Ogre Axe 1000 + Broadsword 1000 + Void Stone 700, 0 recipe):
/// +15 STR (+300 HP, +1.5 HP/s, +15 base dmg on STR hero), +20 raw dmg, +1.75 mana/s.
/// Melee-only Echo Strike: 5s CD (`shared_cd = echo_sabre`), instant follow-up attack + 100% MS slow
/// (`modifier_echo_sabre_debuff`) for 0.8s (MS floored at 100).
#[test]
fn echo_sabre_auto_combine_stats_melee_double_strike_slow_and_ranged_noop() {
    let (mut s, [axe, lion_ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(1).at(ARENA_WEST),
        Seat::rad(HeroId::LION)
            .level(1)
            .at(arena_offset(0, 120))
            .item("item_echo_sabre"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(140))
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Auto-combine from Ogre Axe + Broadsword + Void Stone -> Echo Sabre.
    // Note: Lion ally at 120u disables Axe's One Man Army -> base Axe: HP 700, avg dmg 58.
    s.observe(axe).max_hp.assert_eq(700);
    s.observe(axe).attack_damage.assert_eq(58);
    s.hero(axe)
        .item("item_ogre_axe")
        .item("item_broadsword")
        .item("item_void_stone");
    s.advance(100.ms());
    s.observe(axe).item("item_echo_sabre").has.assert_true();
    // +15 STR (+300 HP -> 1000, +15 dmg) + 20 raw dmg = +35 dmg (58 -> 93).
    s.observe(axe).max_hp.assert_eq(1000);
    s.observe(axe).attack_damage.assert_eq(93);

    // 1. Ranged hero negative control: Lion with Echo Sabre does NOT proc double strike or slow!
    s.hero(lion_ally).attack(foe).until_hit_on(foe);
    s.hero(lion_ally).stop();
    s.observe(foe)
        .has_effect(Ef::ECHO_SABRE_SLOW)
        .assert_false();
    s.observe(lion_ally)
        .item("item_echo_sabre")
        .cooldown
        .assert_eq(0.s());

    // 2. Melee hero positive case: Axe 1st hit puts Echo Sabre on 5.0s CD, slows foe to 100 MS
    // (100% slow floored at 100), and lands a rapid 2nd hit within 0.65s (vs normal ~1.44s BAT/AS).
    // Hit damage: 91..95 * 0.84746 = 77..81 per hit -> 2 hits = 154..162.
    let m1 = s.checkpoint();
    s.hero(axe).attack(foe).until_hit_on(foe);
    s.observe(foe).has_effect(Ef::ECHO_SABRE_SLOW).assert_true();
    s.observe(foe).move_speed.assert_eq(Fixed::from_int(100));
    s.observe(axe)
        .item("item_echo_sabre")
        .cooldown
        .assert_in(Interval::data(
            "Echo Sabre 5.0s CD right after 1st hit",
            4.7.s()..=5.0.s(),
        ));
    s.advance(600.ms());
    s.hero(axe).stop();
    s.observe_damage_since(m1, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Melee Echo Strike delivers 2 hits in 0.6s (2 * 77..81)",
            154..=162,
        ));
    // 2nd hit does NOT refresh 0.8s slow: at 0.9s after 1st hit, slow has expired!
    s.advance(350.ms());
    s.observe(foe)
        .has_effect(Ef::ECHO_SABRE_SLOW)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(Fixed::from_int(290));

    // 3. Backpack CD tick rate (0.5x): Echo Sabre has ~4.05s left; hold in backpack for 4.0s ->
    // only 2.0s ticks off (~2.05s remaining, NOT ready!).
    s.hero(axe)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(4.s());
    s.observe(axe)
        .item("item_echo_sabre")
        .cooldown
        .assert_in(Interval::data(
            "Backpack 0.5x CD tick rate (4.05s - 2.0s = ~2.05s)",
            1.7.s()..=2.4.s(),
        ));
}

/// Echo Sabre interactions:
/// - Basic dispel removes `modifier_echo_sabre_debuff`.
/// - BKB blocks the slow while the double strike still fires.
/// - Missed attack (Tinker Laser 100% blind) does NOT apply `modifier_echo_sabre_debuff`.
/// - Shared 5s CD across 2x Echo Sabre / Harpoon; Manta illusions do NOT proc Echo Strike.
/// - Break does NOT disable Echo Strike passive.
#[test]
fn echo_sabre_dispel_bkb_blind_shared_cd_break_and_illusion_exclusion() {
    let (mut s, [axe, foe, tinker]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_echo_sabre")
            .item("item_manta"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(140))
            .item("item_black_king_bar")
            .item("item_heart")
            .item("item_heart"),
        Seat::dire(HeroId::TINKER)
            .level(1)
            .at(arena_offset(0, 260))
            .skills(&[(Ab::LASER, 1)]),
    ])
    .passive()
    .build();

    // 1. Basic dispel cleanses Echo Sabre slow immediately; wait 1.6s so Echo haste expires cleanly.
    s.hero(axe).attack(foe).until_hit_on(foe);
    s.hero(axe).stop();
    s.observe(foe).has_effect(Ef::ECHO_SABRE_SLOW).assert_true();
    s.dispel(foe, false, false);
    s.advance(1.6.s());
    s.observe(foe)
        .has_effect(Ef::ECHO_SABRE_SLOW)
        .assert_false();

    // 2. Break does NOT disable Echo Strike passive proc.
    s.hero(axe).refresh_hero(true, true);
    s.hero(tinker).control(axe, ControlKind::Break, 3.s());
    s.advance(100.ms());
    s.hero(axe).attack(foe).until_hit_on(foe);
    s.hero(axe).stop();
    s.observe(foe).has_effect(Ef::ECHO_SABRE_SLOW).assert_true();
    s.advance(3.2.s());

    // 3. Under BKB (Debuff Immunity), Echo Sabre slow modifier is placed dormant (or applied) and
    // BKB keeps foe's MS un-slowed at 290 while Echo Sabre enters 5.0s CD.
    s.hero(axe).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.hero(axe).attack(foe).until_hit_on(foe);
    s.hero(axe).stop();
    s.observe(foe).has_effect(Ef::ECHO_SABRE_SLOW).assert_true();
    s.observe(foe).move_speed.assert_eq(Fixed::from_int(290));
    s.observe(axe)
        .item("item_echo_sabre")
        .cooldown
        .assert_in(Interval::data(
            "Echo Sabre still procs CD against BKB target",
            4.6.s()..=5.0.s(),
        ));
    s.advance(6.5.s());

    // 4. Missed attack under Tinker Laser 100% blind does NOT apply Echo Sabre slow.
    s.hero(axe).refresh_hero(true, true);
    s.hero(tinker).cast_on(Ab::LASER, axe).until_cast();
    s.advance(100.ms());
    s.hero(axe).attack(foe);
    s.advance(700.ms());
    s.hero(axe).stop();
    s.observe(foe)
        .has_effect(Ef::ECHO_SABRE_SLOW)
        .assert_false();
    s.advance(3.5.s());

    // 5. Manta illusions do NOT proc Echo Sabre slow (and inherit +15 STR = +300 HP -> 1200, NOT +20 raw dmg).
    s.hero(axe).refresh_hero(true, true);
    s.hero(axe).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(axe, 0);
    s.unit(ill).stop();
    s.observe(ill).max_hp.assert_eq(1200);
    s.unit(ill).attack(foe).until_hit_on(foe);
    s.unit(ill).stop();
    s.observe(foe)
        .has_effect(Ef::ECHO_SABRE_SLOW)
        .assert_false();
    s.observe(axe)
        .item("item_echo_sabre")
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn echo_sabre_haste_persists_past_1500ms_until_next_attack() {
    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_echo_sabre"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(130))
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Land 1st hit and immediately stop so Axe never swings the follow-up attack.
    s.hero(axe).attack(foe).until_hit_on(foe);
    s.hero(axe).stop();
    // Control: haste is active right after the 1st swing.
    s.observe(axe)
        .has_effect(Ef::ECHO_SABRE_HASTE)
        .assert_true();

    // Wait 2.3s (past dotaoss's hardcoded 1.5s / 45-tick timer): live 7029 still holds ECHO_SABRE_HASTE!
    s.advance(2.3.s());
    s.observe(axe)
        .has_effect(Ef::ECHO_SABRE_HASTE)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: Echo Sabre strikes a tower once"]
fn echo_sabre_strikes_a_tower_twice() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(20).item("item_echo_sabre"),
        Seat::dire(HeroId::AXE).level(20).east(1500),
    ])
    .passive()
    .build();
    let tower = s.tower(sven, Team::Dire, 1, 1);
    let beside = offset(s.unit_view(tower).pos, -250, 0);
    s.hero(sven).at(beside);
    s.hero(sven).attack(tower).until_hit_on(tower);
    s.observe(sven)
        .item("item_echo_sabre")
        .cooldown
        .assert_gt(4.s());
}
