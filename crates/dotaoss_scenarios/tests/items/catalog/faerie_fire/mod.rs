//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Faerie Fire (`item_faerie_fire`).
//!
//! Covers: +2 bonus (green) damage while carried (removed on consume, backpack, drop; not dealt
//! by Manta illusions), active instant 85 HP restore (clamped at max_hp), 5.0 s cooldown shared
//! across a second carried Faerie Fire (verified with 10 Hz clock-aware readiness reads on live),
//! Silence/Root allowed vs Mute blocked, Break invariance, Tempest Double does not
//! clone it, and non-VScript shop cost / non-stackable / player-order mid-TP Scroll rules.

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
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
    // Advance 200 ms (6 ticks): past live's 4-tick shared-CD propagation window.
    s.advance(200.ms());

    // Exact +85 HP restore (+ ~0.47 HP regen over 0.2s -> 85..=86 delta), dmg drops to 55,
    // 2nd Faerie Fire still in bag on exact 4.8s remaining CD (live 4.81s under 10 Hz clock).
    (s.observe(lina).hp - hp_before).assert_in(Interval::data(
        "Faerie Fire 85 HP restore + 0.2s regen",
        85..=86,
    ));
    s.observe(lina).attack_damage.assert_eq(55);
    s.observe(lina).item("item_faerie_fire").has.assert_true();
    s.observe(lina)
        .item("item_faerie_fire")
        .cooldown
        .assert_eq_10hz(4_800.ms());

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
    s.hero(lina)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(5.5.s());
    s.observe(lina).attack_damage.assert_eq(53);

    s.hero(lina)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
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

/// Live Dota 7029 verified (probe P-06): consuming one of two carried Faerie Fires removes that
/// item immediately (`dt = 0`), propagates the shared 5.0 s cooldown to the sibling Faerie Fire
/// by `dt = 4` (`+0.133 s`), reads `4.81 s` at `+0.2 s`, and flips `IsCooldownReady()` to `true`
/// at `dt = 151` (`+5.033 s`, i.e. `+1` tick lag on live's 10 Hz cooldown clock).
#[test]
fn faerie_fire_second_faerie_fire_shares_5s_cooldown() {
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
    // Advance 200 ms (6 ticks): past live's 4-tick shared-CD propagation window.
    s.advance(200.ms());

    // Control: the first Faerie Fire restored 85 HP (+0.2 s regen -> 85..=86) and the second stays.
    (s.observe(lina).hp - hp0).assert_in(Interval::data(
        "Faerie Fire 85 HP restore + 0.2 s regen",
        85..=86,
    ));
    s.observe(lina).item("item_faerie_fire").has.assert_true();

    // Remaining shared CD after 0.2 s: exact 4.8 s in dotaoss; live 4.81 s (+0.01 s lag-only).
    s.observe(lina)
        .item("item_faerie_fire")
        .cooldown
        .assert_eq_10hz(4_800.ms());

    // Poll tick-by-tick until the second Faerie Fire is ready: exact 4.8 s more in dotaoss
    // (5.0 s total), 4.833 s (+1 tick lag) on live Dota 7029.
    s.cooldown_ready_at(lina, "item_faerie_fire", 6.s())
        .assert_eq_10hz(4_800.ms());

    // Consuming the second Faerie Fire once ready succeeds and restores another 85 HP.
    let hp1 = s.observe(lina).hp;
    s.hero(lina).use_item("item_faerie_fire").until_cast();
    s.advance(100.ms());
    (s.observe(lina).hp - hp1).assert_in(Interval::data(
        "second Faerie Fire 85 HP restore + 0.1 s regen",
        85..=86,
    ));
    s.observe(lina).item("item_faerie_fire").has.assert_false();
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
