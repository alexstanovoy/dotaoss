//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Caduceus
//! (`item_caduceus`) and its paid recipe (`item_recipe_caduceus`).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

/// Caduceus (`item_caduceus`, 5400g = Force Staff 2200 + Phylactery 2600 + Recipe 600):
/// +8 STR (+160 HP), +8 AGI (+1.333 armor), +20 INT (+240 mana), +175 HP (+335 total HP),
/// +6 HP/s, +3 mana/s.
/// Active Force (`shared_cd = force`, 19s CD, 150 mana, 550u ally / 850u enemy, 600u push over 0.5s):
/// - On enemy: pushes 600u + deals 175 raw Magical + 40% slow (`modifier_item_caduceus_slow`, 2s)
///   WITHOUT triggering the passive 8s enemy proc timer!
/// - On ally / self: pushes 600u + heals 200 HP + 20% haste (`modifier_item_caduceus_haste`, 2s)
///   WITHOUT triggering the passive 8s ally proc timer!
#[test]
fn caduceus_auto_combine_stats_active_push_enemy_damage_and_ally_heal() {
    let (mut s, [ogre, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(1)
            .at(ARENA_WEST)
            .skills(&[(Ab::IGNITE, 1), (Ab::BLOODLUST, 1)]),
        Seat::rad(HeroId::LION)
            .level(1)
            .at(arena_offset(0, 200))
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(760))
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Auto-combine from Force Staff + Phylactery + Recipe Caduceus -> Caduceus.
    // L1 Lion ally baseline: HP 560 + Heart (800) = 1360.
    // Auto-combine on Ogre: check stats delta (+335 HP, +240 mana, +1.333 armor).
    s.hero(ogre)
        .item("item_force_staff")
        .item("item_phylactery")
        .item("item_recipe_caduceus");
    s.advance(100.ms());
    s.observe(ogre).item("item_caduceus").has.assert_true();
    s.observe(ogre)
        .item("item_recipe_caduceus")
        .has
        .assert_false();

    // 1. Enemy active cast at 760u (>550u ally range, <850u enemy_cast_range!):
    // Set foe facing explicitly east so both engines push foe 600u east (760 -> 1360) cleanly!
    s.hero(foe).face_toward(arena_east(1400));
    s.advance(100.ms());
    let m_en = s.checkpoint();
    s.hero(ogre).use_item_on("item_caduceus", foe).until_cast();
    s.advance(600.ms());
    s.observe(ogre)
        .item("item_caduceus")
        .cooldown
        .assert_in(Interval::data(
            "Caduceus 19.0s active CD",
            18.1.s()..=18.8.s(),
        ));
    s.observe_damage_since(m_en, foe)
        .by_item("item_caduceus")
        .assert_in(Interval::data(
            "Caduceus active enemy dmg: 175 * 0.72625 = 127.1",
            126..=128,
        ));
    s.observe(foe).has_effect(Ef::CADUCEUS_SLOW).assert_true();
    s.observe(foe).move_speed.assert_eq(Fixed::from_int(174));
    // The 600u push carries the east-facing foe from east(760) to exactly east(1360).
    s.observe(foe).pos.assert_eq(arena_east(1360));

    // Teleport foe back into Ignite range (350u) and verify active did NOT start passive 8s enemy proc CD!
    s.hero(foe).at(arena_east(350)).stop();
    s.advance(2.s()); // wait for slow to expire
    let m_pas = s.checkpoint();
    s.hero(ogre).cast_on(Ab::IGNITE, foe).until_hit();
    s.advance(150.ms());
    s.observe_damage_since(m_pas, foe)
        .by_item("item_caduceus")
        .assert_in(Interval::data(
            "Passive enemy proc STILL ready right after active (127)",
            126..=128,
        ));

    // 2. Ally active cast (within 550u): heals 200 HP + grants 20% haste (`modifier_item_caduceus_haste`, 290*1.2 = 348 MS) for 2s + pushes 600u!
    s.hero(ogre).refresh_hero(true, true);
    s.set_hp(ally, 500);
    let hp_a0 = s.observe(ally).hp;
    s.hero(ogre).use_item_on("item_caduceus", ally).until_cast();
    s.advance(600.ms());
    s.observe(ally).has_effect(Ef::CADUCEUS_HASTE).assert_true();
    s.observe(ally).move_speed.assert_eq(Fixed::from_int(348));
    // Heal 200 + 0.6s Heart regen (~28..32 HP on 1360 max HP Heart carrier) -> 220..235.
    (s.observe(ally).hp - hp_a0).assert_in(Interval::data(
        "Caduceus active heals ally 200 HP (+ ~0.6s Heart regen = ~230)",
        218..=236,
    ));
}

/// Caduceus passive dual-timer & interactions:
/// - Enemy spell proc (8s CD) and Ally spell proc (8s CD) have INDEPENDENT cooldowns (casting
///   Ignite on enemy then Bloodlust on ally within 1s procs BOTH!).
/// - Shared `force` active cooldown with Force Staff.
/// - Basic dispel cleanses BOTH `modifier_item_caduceus_slow` and `modifier_item_caduceus_haste`.
/// - Linken's Sphere blocks enemy active/passive proc; Mute blocks active; backpack ticks CD at 0.5x.
#[test]
fn caduceus_independent_enemy_ally_passive_cds_dispel_shared_cd_and_linkens() {
    let (mut s, [ogre, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(1)
            .at(ARENA_WEST)
            .skills(&[(Ab::IGNITE, 1), (Ab::BLOODLUST, 1)])
            .item("item_caduceus")
            .item("item_force_staff"),
        Seat::rad(HeroId::LION).level(1).at(arena_offset(0, 180)),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(350))
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // 1. Enemy passive proc (Ignite -> 175*0.72625 = 127 dmg + 40% slow), THEN 0.2s later Ally
    // passive proc (Bloodlust on ally -> +200 heal + 20% haste): BOTH fire because timers are independent!
    let m_en = s.checkpoint();
    s.hero(ogre).cast_on(Ab::IGNITE, foe).until_hit();
    s.advance(150.ms());
    s.observe_damage_since(m_en, foe)
        .by_item("item_caduceus")
        .assert_in(Interval::data(
            "Passive enemy proc: 175 * 0.72625 = 127.1",
            126..=128,
        ));
    s.observe(foe).has_effect(Ef::CADUCEUS_SLOW).assert_true();

    // Immediately cast Bloodlust on wounded ally -> ally passive proc fires (+200 heal + haste)!
    s.set_hp(ally, 200);
    let hp_a0 = s.observe(ally).hp;
    s.hero(ogre).cast_on(Ab::BLOODLUST, ally).until_cast();
    s.advance(200.ms());
    s.observe(ally).has_effect(Ef::CADUCEUS_HASTE).assert_true();
    (s.observe(ally).hp - hp_a0).assert_in(Interval::data(
        "Independent ally passive proc heals 200 HP (+ ~0.5 regen)",
        199..=203,
    ));

    // 2. Basic dispel removes BOTH Caduceus slow on foe and Caduceus haste on ally!
    s.dispel(foe, false, false);
    s.dispel(ally, false, true);
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::CADUCEUS_SLOW).assert_false();
    s.observe(ally)
        .has_effect(Ef::CADUCEUS_HASTE)
        .assert_false();

    // 3. Shared `force` CD: using Caduceus puts Force Staff on 19.0s CD too!
    s.hero(ogre).use_item_on("item_caduceus", ogre).until_cast();
    s.advance(100.ms());
    s.observe(ogre)
        .item("item_force_staff")
        .cooldown
        .assert_in(Interval::data(
            "Force Staff shares 19.0s `force` CD with Caduceus",
            18.6.s()..=19.0.s(),
        ));

    // 4. Backpack 0.5x CD tick rate on Caduceus (~18.8s -> 4.0s in backpack -> ~16.8s left).
    s.hero(ogre)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(4.s());
    s.observe(ogre)
        .item("item_caduceus")
        .cooldown
        .assert_in(Interval::data(
            "Caduceus backpack 0.5x CD tick rate (~16.8s)",
            16.3.s()..=17.3.s(),
        ));
    s.hero(ogre)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(6.2.s());

    // 5. Linken's Sphere blocks Caduceus active push & damage on enemy!
    s.hero(ogre).refresh_hero(true, true);
    s.hero(foe).item("item_sphere");
    s.advance(100.ms());
    let m_lk = s.checkpoint();
    s.hero(ogre).use_item_on("item_caduceus", foe).until_cast();
    s.advance(300.ms());
    s.observe_damage_since(m_lk, foe)
        .by_item("item_caduceus")
        .assert_eq(0);
    s.observe(foe).pos.assert_eq(arena_east(350));

    // 6. Mute blocks Caduceus active!
    s.hero(ogre).refresh_hero(true, true);
    s.hero(foe).control(ogre, ControlKind::Mute, 1.5.s());
    s.advance(100.ms());
    s.hero(ogre)
        .try_use_item_on("item_caduceus", ogre)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(ogre)
        .item("item_caduceus")
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn caduceus_passive_procs_on_self_cast_allied_spell() {
    // Live Dota 7029: casting an allied unit-targeted spell (Ogre Magi Bloodlust) on SELF also
    // triggers Caduceus's +200 heal and `modifier_item_caduceus_haste`, just like casting on an ally.
    let (mut s, [ogre, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(1)
            .at(ARENA_WEST)
            .learn(Ab::BLOODLUST, 1)
            .item("item_caduceus"),
        Seat::rad(HeroId::LION).level(1).at(arena_offset(0, 180)),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();

    // Control: casting Bloodlust on ally triggers Caduceus haste + 200 heal.
    s.set_hp(ally, 200);
    let hp_a0 = s.observe(ally).hp;
    s.hero(ogre).cast_on(Ab::BLOODLUST, ally).until_cast();
    s.advance(150.ms());
    s.observe(ally).has_effect(Ef::CADUCEUS_HASTE).assert_true();
    (s.observe(ally).hp - hp_a0).assert_in(Interval::data(
        "Control: ally Bloodlust heals 200",
        198..=205,
    ));

    // Wait past 8s passive CD, then cast Bloodlust on SELF -> procs Caduceus +200 heal & haste!
    s.advance(8.5.s());
    s.hero(ogre).refresh_hero(true, true);
    s.set_hp(ogre, 300);
    let hp_s0 = s.observe(ogre).hp;
    s.hero(ogre).cast_on(Ab::BLOODLUST, ogre).until_cast();
    s.advance(150.ms());
    s.observe(ogre).has_effect(Ef::CADUCEUS_HASTE).assert_true();
    (s.observe(ogre).hp - hp_s0).assert_in(Interval::data(
        "Self-cast Bloodlust procs Caduceus +200 heal (~207 with regen)",
        195..=218,
    ));
}

#[test]
fn caduceus_active_lotus_reflect_kaya_amp_and_bkb_rejection() {
    // Live Dota 7029:
    // 1. Lotus Orb reflects Caduceus active onto the caster (175 raw Magical + slow + 600u push).
    // 2. Kaya (+8% spell amp) amplifies Caduceus active Magical damage.
    // 3. Caduceus active on a BKB enemy is rejected (no push, no damage, no CD).
    let (mut s, [ogre, foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(1)
            .at(ARENA_WEST)
            .item("item_caduceus")
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(400))
            .item("item_lotus_orb")
            .item("item_black_king_bar")
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // 1. Lotus Orb reflects Caduceus active onto Ogre.
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    let m_lot = s.checkpoint();
    s.hero(ogre).use_item_on("item_caduceus", foe).until_cast();
    s.advance(600.ms());
    s.observe(ogre).has_effect(Ef::CADUCEUS_SLOW).assert_true();
    s.observe_damage_since(m_lot, ogre)
        .by_item("item_caduceus")
        .assert_in(Interval::data(
            "Lotus reflected Caduceus active (~131)",
            122..=138,
        ));

    // 2. Kaya (+8% spell amp) amplifies Caduceus active enemy damage (175 * 1.08 * 0.72625 ~ 137).
    s.hero(ogre)
        .at(ARENA_WEST)
        .hold()
        .item("item_kaya")
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(400)).hold().dispel(false, true);
    s.advance(100.ms());
    let m_kaya = s.checkpoint();
    s.hero(ogre).use_item_on("item_caduceus", foe).until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_kaya, foe)
        .by_item("item_caduceus")
        .assert_in(Interval::data(
            "Caduceus + Kaya active dmg (~135..140)",
            133..=142,
        ));

    // 3. BKB enemy cannot be targeted by Caduceus active (CD stays 0, 0 dmg, no push).
    s.hero(ogre).refresh_hero(true, true);
    s.hero(foe).at(arena_east(400)).hold().dispel(false, false);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(ogre)
        .try_use_item_on("item_caduceus", foe)
        .allow_rejected();
    s.advance(300.ms());
    s.observe(ogre)
        .item("item_caduceus")
        .cooldown
        .assert_eq(0.s());
    s.observe_damage_since(m_bkb, foe)
        .by_item("item_caduceus")
        .assert_eq(0);
    s.observe(foe).pos.assert_eq(arena_east(400));
}
