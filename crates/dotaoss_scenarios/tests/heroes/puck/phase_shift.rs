//! Puck Phase Shift (E) & Shard instant attacks + bonus magic damage scenarios (build 7029).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn puck_phase_shift_ranks_cd_on_cast_banish_cancel_and_shard_instant_attacks() {
    // Build 7029 Phase Shift:
    //   duration = 1.0 / 1.75 / 2.5 / 3.25s, CD = 8.0 / 7.5 / 7.0 / 6.5s (starts on cast!), mana = 0.
    //   Sets invulnerable=true, debuff_immune=false, invisible=false; Move cancels early.
    //   Shard: casting Phase Shift launches an instant attack (+20 magic bonus) at enemies within
    //   attack range (550u, not 800u), and normal attacks carry +20 bonus Magical damage (~14.5 vs L1 Lion).
    //   (L10 Puck base dmg 79..87 vs L1 Lion 3.0 armor -> 67..74 phys without Shard; 81..89 total with Shard.)
    let (mut s, [puck, near_foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .level(10)
            .learn(Ab::PHASE_SHIFT, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(800)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Baseline WITHOUT Shard: normal attack deals purely physical damage (~67..74 vs L1 Lion).
    let m_base = s.checkpoint();
    s.hero(puck).attack(near_foe).until_hit_on(near_foe);
    s.hero(puck).stop();
    s.observe_damage_since(m_base, near_foe)
        .assert_in(Interval::data(
            "L10 Puck normal attack without Shard (~67..=74 phys vs L1 Lion)",
            65..=76,
        ));

    // 2. Grant Shard -> Cast Phase Shift R4: invulnerable, NOT debuff_immune/invisible,
    //    6.5s CD starts on cast, instant attack (+20 magic) hits near_foe (400u) and misses far_foe (800u).
    s.hero(puck).shard();
    s.advance(100.ms());
    let m_ps = s.checkpoint();
    s.hero(puck)
        .cast(Ab::PHASE_SHIFT)
        .until_effect(puck, Ef::PHASE_SHIFT);
    s.advance(400.ms());
    let obs = s.observe(puck);
    obs.invulnerable.assert_true();
    obs.debuff_immune.assert_false();
    obs.invisible.assert_false();
    obs.ability(Ab::PHASE_SHIFT)
        .cooldown
        .assert_in(Interval::data(
            "Phase Shift R4 6.5s CD running during channel (~6.1s)",
            5.8.s()..=6.35.s(),
        ));
    s.advance(400.ms());
    s.observe_damage_since(m_ps, near_foe)
        .assert_in(Interval::data(
            "Shard Phase Shift instant attack +20 Magic bonus (~81..=89 total vs L1 Lion)",
            79..=92,
        ));
    s.observe_damage_since(m_ps, far_foe).assert_eq(0);

    // Still channeling past 1.5s; Move cancels Phase Shift early!
    s.advance(800.ms());
    s.observe(puck).has_effect(Ef::PHASE_SHIFT).assert_true();
    let _ = s.hero(puck).move_to(arena_east(100));
    s.wait_effect_end(puck, Ef::PHASE_SHIFT);
    s.observe(puck).invulnerable.assert_false();
    s.hero(puck).stop();

    // 3. Normal attack WITH Shard also carries +20 bonus Magical damage (~81..=89 total, +14.5 over baseline).
    let m_atk = s.checkpoint();
    s.hero(puck).attack(near_foe).until_hit_on(near_foe);
    s.hero(puck).stop();
    s.observe_damage_since(m_atk, near_foe)
        .assert_in(Interval::data(
            "Shard normal attack carries +20 Magic bonus (~81..=89 total vs L1 Lion)",
            79..=92,
        ));
}

#[test]
fn puck_phase_shift_shard_attack_bonus_persists_under_break() {
    // Live Dota 7029: Puck's Phase Shift Shard (`modifier_puck_shard_attack_bonus`, +20 bonus
    // Magical damage) is NOT disabled by Break on either normal attacks or Phase Shift cast!
    // L15 Puck base dmg 98..106 vs L1 Lion (3.0 armor -> 83..90 phys; +14.5 magic -> 97..105 total).
    let (mut s, [puck, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .level(15)
            .learn(Ab::PHASE_SHIFT, 4)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Unbroken attack: ~97..105 total (phys + 20 magic).
    let m_ok = s.checkpoint();
    s.hero(puck).attack(foe).until_hit_on(foe);
    s.hero(puck).stop();
    s.observe_damage_since(m_ok, foe).assert_in(Interval::data(
        "Unbroken Shard attack (~97..=105 total vs L1 Lion)",
        95..=108,
    ));

    // 2. Broken attack: still carries +20 Magic bonus (~97..105 total, well above bare 83..90 phys).
    s.break_passives(puck, 4.s());
    s.observe(puck).broken.assert_true();
    let m_brk = s.checkpoint();
    s.hero(puck).attack(foe).until_hit_on(foe);
    s.hero(puck).stop();
    s.observe_damage_since(m_brk, foe).assert_in(Interval::data(
        "Broken Shard normal attack retains +20 Magic bonus (~97..=105)",
        95..=108,
    ));

    // 3. Broken Phase Shift cast: still fires Shard instant attack with +20 Magic bonus!
    let m_ps = s.checkpoint();
    s.hero(puck)
        .cast(Ab::PHASE_SHIFT)
        .until_effect(puck, Ef::PHASE_SHIFT);
    s.advance(600.ms());
    s.observe_damage_since(m_ps, foe).assert_in(Interval::data(
        "Broken Phase Shift cast still fires Shard instant attack (~97..=105)",
        95..=108,
    ));
}

/// The Shard's attack leaves Puck as a projectile. Live 7029 lands it on a foe 300 units away
/// 0.27..0.30 s after the cast.
#[test]
fn puck_phase_shift_shard_attack_flies_to_its_target() {
    let (mut s, [puck, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .level(10)
            .learn(Ab::PHASE_SHIFT, 4)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();
    let volley = |s: &mut TestServer, wait: Duration| {
        s.hero(puck).refresh_hero(true, true);
        let mark = s.checkpoint();
        s.hero(puck).cast(Ab::PHASE_SHIFT).until_cast();
        s.advance(wait);
        s.observe_damage_since(mark, foe).total()
    };
    volley(&mut s, 700.ms()).assert_in(Interval::data(
        "79..87 at 3 armor and 20 magical at Lion's resistance",
        81..=89,
    ));
    s.advance(3.s());
    volley(&mut s, 100.ms()).assert_eq(0);
}

#[test]
fn puck_phase_shift_shard_attack_counts_as_phase_shift() {
    // Live Dota 7029 attributes Phase Shift Shard's attack damage to `puck_phase_shift` rather
    // than plain `__attack__`.
    let (mut s, [puck, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .level(10)
            .learn(Ab::PHASE_SHIFT, 4)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    let mark = s.checkpoint();
    s.hero(puck).cast(Ab::PHASE_SHIFT).until_cast();
    s.advance(700.ms());
    // Positive control: total Shard Phase Shift attack damage lands (~81..=89).
    s.observe_damage_since(mark, foe)
        .assert_in(Interval::data("Shard Phase Shift attack lands", 78..=95));
    // All of that damage is attributed to `puck_phase_shift`, zero to plain `__attack__`.
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::PHASE_SHIFT)
        .assert_in(Interval::data(
            "full Shard Phase Shift strike attributed to puck_phase_shift",
            78..=95,
        ));
    s.observe_damage_since(mark, foe).by_attack().assert_eq(0);
}

/// The 550 of his attack range go to the edge of his target, 24 units nearer than its middle: live
/// strikes one at 573 and none at 576.
#[test]
#[ignore = "pv3 RED: Phase Shift's volley reaches the edge of its target (live 573 from 550 of range; dotaoss 550)"]
fn phase_shift_by_shard_strikes_a_hero_whose_edge_is_in_attack_range() {
    let (mut s, [puck, near, far]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .level(10)
            .learn(Ab::PHASE_SHIFT, 4)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(565)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(700)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(puck).cast(Ab::PHASE_SHIFT).until_cast();
    s.advance(1.s());
    s.observe_damage(far).assert_eq(0);
    s.observe_damage(near).assert_gt(0);
}
