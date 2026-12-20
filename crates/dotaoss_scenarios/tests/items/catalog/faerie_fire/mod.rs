//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Faerie Fire (`item_faerie_fire`).
//!
//! Covers: +2 bonus (green) damage while carried (removed on consume, backpack, drop; not dealt
//! by Manta illusions), active instant 85 HP restore (clamped at max_hp), 5.0 s cooldown shared
//! across a second carried Faerie Fire (`pv3 RED` for the second Faerie Fire's shorter shared
//! cooldown), Silence/Root allowed vs Mute blocked, Break invariance, Tempest Double does not
//! clone it, and non-VScript shop cost / non-stackable / player-order mid-TP Scroll rules.

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, HeroId, ItemId, ItemSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

#[test]
fn faerie_fire_passive_damage_consume_heal_85_and_shared_five_second_cd() {
    // L1 Lina (base max_hp 620, dmg 53, hp_regen 0.25 + 2.1 = 2.35/s):
    // 2x Faerie Fire -> +4 bonus damage (57).
    // Consume 1st at 200 HP -> +85 HP (285), loses +2 dmg (55), 2nd Faerie Fire enters 5.0s CD!
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_faerie_fire")
            .item("item_faerie_fire"),
        Seat::dire(HeroId::EARTHSHAKER).east(600),
    ])
    .passive()
    .build();

    s.observe(lina).attack_damage.assert_eq(57);
    s.hero(lina).set_vitals(Some(200), None);
    s.advance(100.ms());

    let hp_before = s.observe(lina).hp;
    s.hero(lina).use_item("item_faerie_fire").until_cast();
    s.advance(100.ms());

    // Exact +85 HP restore (+ ~0.2 HP regen over 0.1s -> 85..=86 delta), dmg drops to 55,
    // 2nd Faerie Fire still in bag on ~4.9s CD.
    (s.observe(lina).hp - hp_before).assert_in(Interval::data(
        "Faerie Fire 85 HP restore + 0.1s regen",
        85..=86,
    ));
    s.observe(lina).attack_damage.assert_eq(55);
    s.observe(lina).item("item_faerie_fire").has.assert_true();
    s.observe(lina)
        .item("item_faerie_fire")
        .cooldown
        .assert_in(Interval::data(
            "5.0s CD after 0.1s: live 4.71 vs dotaoss 4.9, gap pinned by \
             faerie_fire_second_faerie_fire_shared_cooldown_ends_190ms_early",
            4.7.s()..=5.s(),
        ));

    // Wait 5.0s -> 2nd Faerie Fire comes off cooldown and restores another 85 HP, clamped at max_hp.
    s.advance(5.0.s());
    s.observe(lina)
        .item("item_faerie_fire")
        .cooldown
        .assert_eq(0.s());
    s.hero(lina).set_vitals(Some(580), None);
    s.hero(lina).use_item("item_faerie_fire").until_cast();
    s.advance(100.ms());
    s.observe(lina).hp.assert_eq(620);
    s.observe(lina).item("item_faerie_fire").has.assert_false();
    s.observe(lina).attack_damage.assert_eq(53);
}

#[test]
fn faerie_fire_allowed_while_silenced_and_rooted_blocked_while_muted() {
    let (mut s, [lina_ok, lina_muted, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_faerie_fire"),
        Seat::rad(HeroId::LINA)
            .offset(0, 150)
            .item("item_faerie_fire"),
        Seat::dire(HeroId::EARTHSHAKER).east(600),
    ])
    .passive()
    .build();

    s.hero(lina_ok)
        .set_vitals(Some(200), None)
        .control(lina_ok, ControlKind::Silence, 3.s())
        .root_self(3.s())
        .break_passives(3.s());
    s.hero(lina_muted).set_vitals(Some(200), None).mute(3.s());
    s.advance(100.ms());

    // Silence + Root + Break do NOT block Faerie Fire passive (+2 dmg -> 55) or active (+85 HP).
    s.observe(lina_ok).attack_damage.assert_eq(55);
    let hp0 = s.observe(lina_ok).hp;
    s.hero(lina_ok).use_item("item_faerie_fire").until_cast();
    s.advance(100.ms());
    (s.observe(lina_ok).hp - hp0).assert_in(Interval::data(
        "Faerie Fire 85 HP under Silence+Root+Break",
        85..=86,
    ));
    s.observe(lina_ok)
        .item("item_faerie_fire")
        .has
        .assert_false();

    // Mute blocks active consumption (keep reject last).
    s.hero(lina_muted)
        .try_use_item("item_faerie_fire")
        .expect_any_rejected();
    s.observe(lina_muted)
        .item("item_faerie_fire")
        .has
        .assert_true();
}

#[test]
fn faerie_fire_bonus_damage_is_not_dealt_by_manta_illusion() {
    let (mut s, [sniper, lina]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(10)
            .item(ItemId::MANTA)
            .item("item_faerie_fire")
            .item("item_faerie_fire")
            .item("item_faerie_fire")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(900)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // L10 Sniper + Manta base dmg = 97; +3x Faerie Fire (+6 green) = 103.
    s.observe(sniper).attack_damage.assert_eq(103);

    s.hero(sniper).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(sniper, 0);
    let ill1 = s.illusion(sniper, 1);
    s.unit(ill1).hold();
    s.unit(ill0).at(arena_east(500));
    s.advance(100.ms());

    // Ranged illusion deals 28% of base 94..100 vs L1 Lina (3.5 armor) = 21..24.
    let mark = s.checkpoint();
    s.unit(ill0).attack(lina).until_hit_on(lina);
    s.unit(ill0).stop();
    s.observe_damage_since(mark, lina)
        .by_attack()
        .assert_in(Interval::data(
            "Manta ranged illusion ignores Faerie Fire +6 green dmg",
            21..=24,
        ));
}

#[test]
fn faerie_fire_backpack_drop_and_ally_mute() {
    let (mut s, [lina, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_faerie_fire"),
        Seat::rad(HeroId::EARTHSHAKER).offset(0, 120),
        Seat::dire(HeroId::SNIPER).east(600),
    ])
    .passive()
    .build();

    s.observe(lina).attack_damage.assert_eq(55);

    // Backpack removes +2 dmg; wait > 5s then return for 6s mute.
    s.hero(lina).move_item(ItemSlot(0), ItemSlot(6));
    s.advance(5.5.s());
    s.observe(lina).attack_damage.assert_eq(53);

    s.hero(lina).move_item(ItemSlot(6), ItemSlot(0));
    s.advance(2.s());
    s.observe(lina).attack_damage.assert_eq(53);
    s.advance(4.5.s());
    s.observe(lina).attack_damage.assert_eq(55);

    // Non-shareable on ally Earthshaker (stays base 56 dmg).
    s.hero(lina).put_item("item_faerie_fire", ally);
    s.advance(600.ms());
    s.observe(lina).attack_damage.assert_eq(53);
    s.observe(ally).item("item_faerie_fire").has.assert_true();
    s.observe(ally).attack_damage.assert_eq(56);

    s.hero(ally)
        .drop_item("item_faerie_fire", offset(ARENA_WEST, 0, 120));
    s.advance(600.ms());
    s.observe(ally).item("item_faerie_fire").has.assert_false();
}

#[test]
#[ignore = "pv3 RED: after consuming one of two carried Faerie Fires, the second one's shared cooldown reads 4.71 s at +0.1 s and 0.21 s at +4.6 s on live 7029 (it ends ~0.19 s before the consumed one's 5.0 s), whereas dotaoss gives it the full 5.0 s (4.9 s at +0.1 s, 0.4 s at +4.6 s)"]
fn faerie_fire_second_faerie_fire_shared_cooldown_ends_190ms_early() {
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_faerie_fire")
            .item("item_faerie_fire"),
        Seat::dire(HeroId::EARTHSHAKER).east(600),
    ])
    .passive()
    .build();

    s.hero(lina).set_vitals(Some(200), None);
    s.advance(100.ms());
    let hp0 = s.observe(lina).hp;
    s.hero(lina).use_item("item_faerie_fire").until_cast();
    s.advance(100.ms());

    // Control: the first Faerie Fire restored 85 HP (+0.1 s regen) and the second one remains.
    (s.observe(lina).hp - hp0).assert_in(Interval::data(
        "Faerie Fire 85 HP restore + 0.1 s regen",
        85..=86,
    ));
    s.observe(lina).item("item_faerie_fire").has.assert_true();

    // Live 7029 logged 4.71 s at +0.1 s and 0.21 s at +4.6 s in every run.
    s.observe(lina)
        .item("item_faerie_fire")
        .cooldown
        .assert_in(Interval::data(
            "second Faerie Fire shared CD 4.81 s - 0.1 s (live 4.71)",
            4.65.s()..=4.75.s(),
        ));
    s.advance(4.5.s());
    s.observe(lina)
        .item("item_faerie_fire")
        .cooldown
        .assert_in(Interval::data(
            "second Faerie Fire shared CD 4.81 s - 4.6 s (live 0.21)",
            0.15.s()..=0.25.s(),
        ));
}

#[test]
fn faerie_fire_is_not_cloned_onto_tempest_double() {
    let (mut s, [arc, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(Ab::TEMPEST_DOUBLE, 1)
            .item("item_quarterstaff")
            .item("item_faerie_fire"),
        Seat::dire(HeroId::EARTHSHAKER).east(600),
    ])
    .passive()
    .build();

    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(120))
        .until_cast();
    s.advance(200.ms());
    let dbl = s.summoned(arc, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    // Control: the double clones an ordinary item (Quarterstaff) but not Faerie Fire.
    s.observe(dbl).item("item_quarterstaff").has.assert_true();
    s.observe(dbl).item("item_faerie_fire").has.assert_false();
}
