//! Dota 7.42a (`build 7029`) parity tests for Pipe of Insight (`item_pipe`) and its recipe
//! (`item_recipe_pipe`).

use dotaoss_proto::{
    ControlKind, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, ItemSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

mod dotaoss_only;
mod legacy_non_vscript;

#[test]
fn pipe_combine_self_and_aura_mr_radius_linger_barrier_absorption_dispel_and_nostack_lockout() {
    // Pipe of Insight = Ring of Tarrasque (1700) + Cloak (900) + Shawl (450) + Recipe (675) = 3725g:
    // - Passive: +14 HP regen, +20% self MR (multiplicative), +8% MR Aura (1200 radius + AoE bonus, 0.5s linger).
    // - Active Barrier: 150 mana, 50.0s CD, 1200 radius (+AoE), 8.0s duration, 425 Magical post-MR barrier
    //   on allied heroes & creeps, Basic-dispellable (`SPELL_DISPELLABLE_YES`), Physical & Pure bypass!
    // - No-stack debuff (`modifier_item_pipe_debuff`): 2nd allied Pipe cannot refresh/re-apply Barrier!
    let (mut s, [lion, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).item(ItemId::HEART),
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .east(300)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION).level(1).east(1550),
    ])
    .passive()
    .build();

    // Auto-combine from Ring of Tarrasque + Cloak + Shawl + Recipe!
    s.hero(lion)
        .item("item_ring_of_tarrasque")
        .item("item_cloak")
        .item("item_shawl")
        .item("item_recipe_pipe");
    s.advance(200.ms());
    s.observe(lion).item("item_pipe").has.assert_true();
    s.observe(lion)
        .item("item_ring_of_tarrasque")
        .has
        .assert_false();
    s.observe(lion).item("item_cloak").has.assert_false();
    s.observe(lion).item("item_shawl").has.assert_false();
    s.observe(lion).item("item_recipe_pipe").has.assert_false();

    // 1. Self MR (Lion base 27.375% + 20% self + 8% aura = 1 - 0.72625*0.80*0.92 = 46.548% -> 1000 Magic = 534.5)
    //    and Ally MR (ES base 27.25% + 8% aura = 1 - 0.7275*0.92 = 33.07% -> 1000 Magic = 669.3)!
    s.observe(ally).has_effect(Ef::PIPE_AURA).assert_true();
    let m_self = s.checkpoint();
    s.hero(foe).hit(lion, 1000, DamageKind::Magical);
    s.observe_damage_since(m_self, lion)
        .total()
        .assert_in(Interval::data(
            "Lion Pipe self+aura MR: 1000 Magic = 534.5",
            534..=535,
        ));
    let m_ally = s.checkpoint();
    s.hero(foe).hit(ally, 1000, DamageKind::Magical);
    s.observe_damage_since(m_ally, ally)
        .total()
        .assert_in(Interval::data(
            "Ally ES Pipe 8% aura MR: 1000 Magic = 669.3",
            669..=670,
        ));
    s.hero(lion).refresh_hero(false, true);
    s.hero(ally).refresh_hero(false, true);

    // 2. Aura radius boundary (1200u) + 0.5s linger: move ally to 1300u -> still has aura at +200ms, gone at +700ms!
    s.hero(ally).at(arena_east(1300)).hold();
    s.advance(200.ms());
    s.observe(ally).has_effect(Ef::PIPE_AURA).assert_true();
    s.advance(550.ms());
    s.observe(ally).has_effect(Ef::PIPE_AURA).assert_false();
    // Move back inside 1150u -> regains aura!
    s.hero(ally).at(arena_east(300)).hold();
    s.advance(200.ms());
    s.observe(ally).has_effect(Ef::PIPE_AURA).assert_true();

    // 3. Active Barrier: 150 mana (303 -> 153), 50.0s CD, 425 Magical post-MR shield on self, ally & allied creep!
    let ally_creep = s.spawn_demo_melee_creep(lion, Team::Radiant, arena_east(150));
    s.advance(100.ms());
    s.hero(lion).use_item("item_pipe").until_cast();
    s.observe(lion).mana.assert_in(Interval::data(
        "Pipe Barrier costs 150 mana (303 -> 153)",
        153..=155,
    ));
    s.observe(lion)
        .item("item_pipe")
        .cooldown
        .assert_in(Interval::data("Pipe CD = 50.0s", 49700.ms()..=50050.ms()));
    s.observe(lion).has_effect(Ef::PIPE_BARRIER).assert_true();
    s.observe(ally).has_effect(Ef::PIPE_BARRIER).assert_true();
    s.observe(ally).has_effect(Ef::PIPE_DEBUFF).assert_true();
    s.observe(ally_creep)
        .has_effect(Ef::PIPE_BARRIER)
        .assert_true();

    // Physical & Pure bypass Pipe Barrier completely (do NOT deplete it); 1000 Magic (669.3 post-MR)
    // has 425 absorbed by Barrier -> 669.3 - 425 = 244.3 HP damage!
    let m_pure = s.checkpoint();
    s.hero(foe).hit(ally, 100, DamageKind::Pure);
    s.observe_damage_since(m_pure, ally).total().assert_eq(100);
    s.observe(ally).has_effect(Ef::PIPE_BARRIER).assert_true();

    let m_mag = s.checkpoint();
    s.hero(foe).hit(ally, 1000, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m_mag, ally)
        .total()
        .assert_in(Interval::data(
            "Pipe 425 Magical post-MR barrier: 669.3 - 425 = 244.3",
            244..=246,
        ));
    s.observe(ally).has_effect(Ef::PIPE_BARRIER).assert_false();

    // 4. No-stack lockout (`modifier_item_pipe_debuff`): 2nd Pipe cast by ally does NOT re-grant Barrier!
    s.hero(ally).item("item_pipe");
    s.hero(ally).use_item("item_pipe").until_cast();
    s.observe(ally).has_effect(Ef::PIPE_BARRIER).assert_false();

    // 5. Basic dispel (`SPELL_DISPELLABLE_YES`) removes Pipe Barrier immediately on Lion!
    s.observe(lion).has_effect(Ef::PIPE_BARRIER).assert_true();
    s.dispel(lion, false, true);
    s.observe(lion).has_effect(Ef::PIPE_BARRIER).assert_false();
    s.hero(lion).destroy(ally_creep);
}

#[test]
fn pipe_stacking_aura_non_stacking_controls_backpack_cd_and_manta_illusion() {
    // 1. 2x Pipe: self +20% MR stacks multiplicatively, while +8% aura does NOT double-stack!
    // 2. Manta illusion inherits the +8% Pipe Aura (`modifier_item_pipe_aura`), NOT the +20% self MR!
    // 3. Silenced CAN cast Pipe; backpack ticks 50s CD at 0.5x; Muted CANNOT cast Pipe; Break preserves MR!
    let (mut s, [lion, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item("item_pipe")
            .item(ItemId::MANTA)
            .item(ItemId::HEART),
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .east(300)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION).level(1).east(1400),
    ])
    .passive()
    .build();

    // 1. Silenced CAN cast Pipe; backpack ticks 50s CD at 0.5x (tested with 1 Pipe first -> ~48s left);
    //    Muted CANNOT cast!
    s.hero(lion)
        .refresh_hero(true, true)
        .control(lion, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(lion).use_item("item_pipe").until_cast();
    s.observe(lion).has_effect(Ef::PIPE_BARRIER).assert_true();
    s.hero(lion).backpack("item_pipe", 0);
    s.advance(4.s());
    s.observe(lion)
        .item("item_pipe")
        .cooldown
        .assert_in(Interval::data(
            "Backpack ticks Pipe 50s CD at 0.5x (4s -> ~48s left)",
            47600.ms()..=48200.ms(),
        ));
    // Move Pipe back out of backpack and wait out the full 6s backpack mute before 2x Pipe check!
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(6.5.s());
    s.hero(lion).refresh_hero(true, true).mute(2.s());
    s.advance(100.ms());
    s.hero(lion).try_use_item("item_pipe").expect_any_rejected();
    // Clear Pipe Barrier before testing raw MR stacking below!
    s.dispel(lion, false, true);
    s.dispel(ally, false, true);
    s.advance(2.s());

    // 2. Manta illusion carries the Pipe aura icon (`modifier_item_pipe_aura`) but does NOT gain MR
    //    from either Pipe's +20% self MR or +8% aura (ranged 300% incoming: 100 * 3 * 0.71375 = 214.1 -> 214..=215)!
    s.hero(lion).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill1 = s.illusion(lion, 0);
    let ill2 = s.illusion(lion, 1);
    s.observe(ill1).has_effect(Ef::PIPE_AURA).assert_true();
    let m_ill = s.checkpoint();
    s.hero(lion).damage_on(ill1, 100, DamageKind::Magical);
    s.observe_damage_since(m_ill, ill1)
        .total()
        .assert_in(Interval::data(
            "Manta illusion does not receive Pipe MR (100*3*0.71375 = 214.1)",
            214..=215,
        ));
    s.hero(lion).destroy(ill1);
    s.hero(lion).destroy(ill2);

    // 3. 2nd Pipe on Lion: ally ES STILL has only 1x 8% aura (1000 Magic = 669..670),
    //    while Lion's self MR stacks: Lion+Manta INT MR = 28.625% -> 1 - 0.71375*0.80*0.80*0.92 = 57.974% -> 1000 Magic = 420.3!
    s.hero(lion).item("item_pipe");
    s.advance(100.ms());
    let m_ally = s.checkpoint();
    s.hero(foe).hit(ally, 1000, DamageKind::Magical);
    s.observe_damage_since(m_ally, ally)
        .total()
        .assert_in(Interval::data(
            "2x Pipe does not double-stack 8% aura (669.3)",
            669..=670,
        ));
    let m_lion = s.checkpoint();
    s.hero(foe).hit(lion, 1000, DamageKind::Magical);
    s.observe_damage_since(m_lion, lion)
        .total()
        .assert_in(Interval::data(
            "Lion+Manta + 2x Pipe 20% self MR + 1x 8% aura: 1000 Magic = 420.3",
            420..=421,
        ));
}

#[test]
fn pipe_aura_reaches_ally_at_bare_radius_plus_hero_hull() {
    // Live Dota 7.42a (`build 7029`): Pipe's 1200u aura reaches a hero whose 24u hull touches it.
    // Controls (equal in both engines): 1190u inside the bare radius has the aura, 1235u
    // (outside 1200 + 24) does not. Each read waits 1.0s, past the 0.5s aura linger.
    let (mut s, [_lion, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).item("item_pipe"),
        Seat::rad(HeroId::EARTHSHAKER).level(1).east(300),
        Seat::dire(HeroId::LION).level(1).east(1900),
    ])
    .passive()
    .build();

    s.hero(ally).at(arena_east(1190)).hold();
    s.advance(1.s());
    s.observe(ally).has_effect(Ef::PIPE_AURA).assert_true();
    s.hero(ally).at(arena_east(1235)).hold();
    s.advance(1.s());
    s.observe(ally).has_effect(Ef::PIPE_AURA).assert_false();

    // Subject: 1215u = 1200 + 15 <= 1200 + 24 hull.
    s.hero(ally).at(arena_east(1215)).hold();
    s.advance(1.s());
    s.observe(ally).has_effect(Ef::PIPE_AURA).assert_true();
}

#[test]
fn pipe_barrier_reaches_ally_at_bare_radius_plus_hero_hull() {
    // Live Dota 7.42a (`build 7029`): the 1200u Barrier reaches a hero whose 24u hull touches it.
    // Control (equal in both engines): the ally 1190u away inside the bare radius is shielded.
    let (mut s, [lion, inner, edge, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).item("item_pipe"),
        Seat::rad(HeroId::EARTHSHAKER).level(1).east(1190),
        Seat::rad(HeroId::EARTHSHAKER).level(1).east(-1212),
        Seat::dire(HeroId::LION).level(1).east(2400),
    ])
    .passive()
    .build();

    s.advance(1.s());
    s.hero(lion).use_item("item_pipe").until_cast();
    s.observe(inner).has_effect(Ef::PIPE_BARRIER).assert_true();
    s.observe(edge).has_effect(Ef::PIPE_BARRIER).assert_true();
}

#[test]
fn pipe_used_mid_tp_scroll_waits_for_the_teleport_to_land() {
    // Live Dota 7.42a (`build 7029`): an immediate item without IGNORE_CHANNEL ordered during a
    // TP Scroll channel neither breaks the channel nor goes off; it is cast once the TP lands.
    // Control (same trigger, equal in both engines): Phase Boots (IGNORE_CHANNEL) pressed
    // mid-TP activates at once (phased).
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .east(-250)
            .item("item_phase_boots")
            .item("item_pipe")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).east(1600),
    ])
    .passive()
    .build();

    s.hero(lion).refresh_hero(true, true);
    s.hero(lion).use_item_on("item_tpscroll", arena_east(1000));
    s.advance(600.ms());
    s.hero(lion).use_item("item_phase_boots").until_cast();
    s.observe(lion).phased.assert_true();

    // Subject: TP costs 75 (303 -> 228); Pipe's 150 is not spent while the TP channels.
    s.hero(lion).use_item("item_pipe");
    s.advance(300.ms());
    s.observe(lion).mana.assert_eq(228);
    s.observe(lion).has_effect(Ef::PIPE_BARRIER).assert_false();
    s.advance(3.s());
    s.observe(lion)
        .pos
        .assert_outside(arena_east(-250), Fixed::from_int(400));
    s.observe(lion).has_effect(Ef::PIPE_BARRIER).assert_true();
}

#[test]
fn pipe_gleipnir_widens_barrier_radius_without_widening_aura_radius() {
    // Live Dota 7029: Gleipnir (+75 AoE) widens Pipe's active Barrier radius (1200 -> 1275,
    // reaching an ally at 1250u), without widening passive Insight Aura (remains 1200).
    let (mut s, [lion, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).item("item_pipe"),
        Seat::rad(HeroId::EARTHSHAKER).level(1).east(1250),
        Seat::dire(HeroId::LION).level(1).east(2400),
    ])
    .passive()
    .build();
    s.advance(1.0.s());
    // Control: without Gleipnir, ally at 1250u is outside 1200 + 24 hull.
    s.observe(ally).has_effect(Ef::PIPE_AURA).assert_false();

    s.hero(lion).item("item_gungir");
    s.advance(300.ms());
    s.observe(ally).has_effect(Ef::PIPE_AURA).assert_false();
    s.hero(lion).use_item("item_pipe").until_cast();
    s.observe(ally).has_effect(Ef::PIPE_BARRIER).assert_true();
}

#[test]
fn pipe_barrier_absorbs_magical_damage_before_safety_bubble() {
    // When an ally wears both Safety Bubble (125 All-damage) and Pipe Barrier (425 Magical),
    // incoming Magical damage (400 raw -> ~268 post-MR) is absorbed by Pipe Barrier first,
    // leaving Safety Bubble intact to absorb a subsequent 200 Pure hit (200 - 125 = 75 HP dmg).
    let (mut s, [lion, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).item("item_pipe"),
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .east(200)
            .item(ItemId::HEART)
            .neutral(2, "item_safety_bubble", None),
        Seat::dire(HeroId::LION).level(1).east(500),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(lion).use_item("item_pipe").until_cast();
    s.observe(ally).has_effect(Ef::PIPE_BARRIER).assert_true();

    // 400 raw Magical (~268 post-MR < 425 Pipe Barrier): 0 HP lost, Pipe Barrier absorbs it.
    let m_mag = s.checkpoint();
    s.hero(foe).hit(ally, 400, DamageKind::Magical);
    s.observe_damage_since(m_mag, ally).total().assert_eq(0);
    s.observe(ally).has_effect(Ef::PIPE_BARRIER).assert_true();

    // Follow up with 200 Pure (bypasses Pipe Barrier, hits Safety Bubble): takes 75 HP (200 - 125).
    let m_pure = s.checkpoint();
    s.hero(foe).hit(ally, 200, DamageKind::Pure);
    s.observe_damage_since(m_pure, ally).total().assert_eq(75);
}
