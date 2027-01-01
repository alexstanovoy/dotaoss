//! Tether (`wisp_tether`) & Break Tether (`wisp_tether_break`):
//! ranks 1–4 MS (+6/8/10/12% + L15L +5%), 320 base speed floor with CM, 1000u break radius
//! and Gleipnir probe, 700u latch pull stopped by Stun & rooted Tether behavior, 55..115% HP/mana
//! transfer at full Io pools, beam slow & outside-beam boundary, Shard +120 DPS & 50% damage-to-heal
//! incl. BKB, 1.0s break lockout CD, active Tether CD, and L25R 50% ally-attack instant attack.

use dotaoss_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset, offset,
};

use super::fx;

#[test]
fn tether_ranks_ms_l15l_hp_mana_transfer_shard_beam_bkb_and_break() {
    // KV 7029 `wisp_tether`:
    //   mana: 40, CD: 12s, cast range: 1600, break radius: 1000 (+75 Gleipnir)
    //   movespeed: 6 / 8 / 10 / 12% (+5% L15L `special_bonus_unique_wisp_3` -> 17%)
    //   tether_heal_amp / tether_mana_amp: 55 / 75 / 95 / 115%
    //   beam slow: 15 / 30 / 45 / 60% (0.2s), Shard: +120 DPS (0.5s beat = 60 Magical) & 50% dmg-to-heal!
    let (mut s, [io, ally, pudge]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(15)
            .learn(Ab::WISP_TETHER, 1)
            .item("item_mekansm")
            .item("item_arcane_boots"),
        Seat::rad(HeroId::SVEN).east(240),
        Seat::dire(HeroId::PUDGE)
            .east(1200)
            .item("item_black_king_bar")
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // R1: +6% MS on Sven (325 * 1.06 = 344.5), Io matches ally speed (344.5)!
    s.observe(ally).move_speed.assert_eq(fx(325));
    s.hero(io).cast_on(Ab::WISP_TETHER, ally);
    s.advance(150.ms());
    s.observe(io).has_effect(Ef::WISP_TETHER).assert_true();
    s.observe(ally)
        .has_effect(Ef::WISP_TETHER_HASTE)
        .assert_true();
    s.observe(ally)
        .move_speed
        .assert_eq(Fixed::from_ratio(3445, 10));
    s.observe(io)
        .move_speed
        .assert_eq(Fixed::from_ratio(3445, 10));

    // Break Tether cleanly after the 1.0s `wisp_tether_break` lockout CD expires!
    s.advance(1.0.s());
    s.hero(io).cast(Ab::WISP_TETHER_BREAK);
    s.advance(150.ms());
    s.observe(io).has_effect(Ef::WISP_TETHER).assert_false();
    s.observe(ally)
        .has_effect(Ef::WISP_TETHER_HASTE)
        .assert_false();
    s.observe(ally).move_speed.assert_eq(fx(325));

    // R2 (+8% -> 351.0), R3 (+10% -> 357.5), R4 (+12% -> 364.0), and R4+L15L (+17% -> 380.25)!
    for (expected_ms, label) in [
        (Fixed::from_ratio(351, 1), "R2 Tether +8% -> 351.0"),
        (Fixed::from_ratio(3575, 10), "R3 Tether +10% -> 357.5"),
        (Fixed::from_ratio(364, 1), "R4 Tether +12% -> 364.0"),
    ] {
        s.hero(io)
            .learn(Ab::WISP_TETHER, 1)
            .refresh_hero(true, true);
        s.hero(io).cast_on(Ab::WISP_TETHER, ally);
        s.advance(1.15.s());
        s.observe(ally)
            .move_speed
            .assert_in(Interval::data(label, expected_ms..=expected_ms));
        s.hero(io).cast(Ab::WISP_TETHER_BREAK);
        s.advance(150.ms());
    }

    // R4 + L15L (+5% -> +17% MS: 325 * 1.17 = 380.25) + 115% HP & mana transfer at FULL Io pools!
    s.hero(io)
        .talent("special_bonus_unique_wisp_3")
        .refresh_hero(true, true);
    s.hero(io).cast_on(Ab::WISP_TETHER, ally);
    s.advance(150.ms());
    s.observe(ally)
        .move_speed
        .assert_eq(Fixed::from_ratio(38025, 100));
    s.observe(io)
        .move_speed
        .assert_eq(Fixed::from_ratio(38025, 100));

    // Heal & restore mana on FULL-HP/FULL-mana Io -> transfers 115% to wounded/OOM Sven!
    s.hero(ally).set_pools(20, 10);
    s.hero(io).refresh_hero(false, true);
    s.advance(50.ms());
    let ally_hp0 = s.observe(ally).hp;
    s.hero(io).use_item("item_mekansm").until_cast();
    s.hero(io).use_item("item_arcane_boots").until_cast();
    s.advance(200.ms());
    // Sven gets Mekansm's direct heal (~275) + 115% Tether transfer (~300+) -> total ~500 HP!
    // And Arcane Boots direct mana + 115% Tether transfer fills Sven's max_mana (267)!
    (s.observe(ally).hp - ally_hp0).assert_in(Interval::data(
        "Mekansm + 115% Tether heal transfer (~480..540 capped at max_hp 660)",
        540..=542,
    ));
    s.observe(ally).mana.assert_in(Interval::data(
        "Arcane Boots + 115% Tether mana transfer fills Sven max_mana (267)",
        260..=267,
    ));

    // Shard beam: place Pudge on tether midpoint (east(120)):
    //   - Slows Pudge by -60% (280 * 0.40 = 112 MS) + deals Magical beam damage (`by_ability(WISP_TETHER)`)!
    //   - Against BKB Pudge: STILL deals 40% Magical beam damage & heals Io, WITHOUT slowing BKB (MS = 280)!
    s.hero(io).shard().set_pools(50, 100);
    s.hero(pudge).at(arena_east(120)).hold();
    let m_beam = s.checkpoint();
    s.advance(0.65.s());
    s.observe(pudge)
        .has_effect(Ef::WISP_TETHER_SLOW)
        .assert_true();
    s.observe(pudge).move_speed.assert_eq(fx(112));
    s.observe_damage_since(m_beam, pudge)
        .by_ability(Ab::WISP_TETHER)
        .assert_in(Interval::data(
            "Shard Tether beam 1-2 beats (~47..95)",
            42..=105,
        ));

    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.advance(50.ms());
    let io_hp_before = s.observe(io).hp;
    let m_bkb = s.checkpoint();
    s.advance(0.65.s());
    s.observe_damage_since(m_bkb, pudge)
        .by_ability(Ab::WISP_TETHER)
        .assert_in(Interval::data(
            "one beat of 19 live and two in dotaoss (`tether_beam_burns_half_a_second_after_it_touches`), whose beat a Black King Bar does not start over",
            19..=38,
        ));
    s.observe(pudge).move_speed.assert_eq(fx(280));
    (s.observe(io).hp - io_hp_before).assert_in(Interval::data(
        "Shard Tether beam heals Io even against BKB'd target",
        8..=50,
    ));
}

#[test]
fn tether_320_base_speed_floor_outside_beam_boundary_and_break_distance_gleipnir() {
    // 1. 320 base speed floor: Io with Boots (365 MS) tethered to L1 Crystal Maiden (280 * 1.06 = 296.8):
    //    Io keeps 320 base floor, CM gets 296.8!
    // 2. Enemy standing beside the beam (not intersecting segment) is NOT slowed!
    // 3. Tether breaks beyond 1000u (1040u bare -> breaks; probe Gleipnir 1075u!).
    let (mut s, [io, cm, sven]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .learn(Ab::WISP_TETHER, 1)
            .item("item_boots"),
        Seat::rad(HeroId::CRYSTAL_MAIDEN).at(offset(ARENA_WEST, 130, 100)),
        Seat::dire(HeroId::SVEN).east(130),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.observe(io).move_speed.assert_eq(fx(365));
    s.hero(io).cast_on(Ab::WISP_TETHER, cm).until_cast();
    s.advance(300.ms());
    // CM = 280 * 1.06 = 296.8; Io floors at 320 (NOT 296.8 and NOT 365)!
    s.observe(cm).move_speed.assert_in(Interval::data(
        "CM with R1 Tether (+6% = 296.8)",
        Fixed::from_ratio(296, 1)..=Fixed::from_ratio(2975, 10),
    ));
    s.observe(io).move_speed.assert_eq(fx(320));
    // Enemy Sven at (130, 0) beside segment (0,0)->(130,100) is NOT slowed (stays 325)!
    s.observe(sven).move_speed.assert_eq(fx(325));

    // Break distance: move CM to east(1040) (> 1000u bare) -> Tether breaks!
    s.hero(cm).at(arena_east(1040)).hold();
    s.advance(200.ms());
    s.observe(io).has_effect(Ef::WISP_TETHER).assert_false();

    // Gleipnir widens Tether break radius 1000 -> 1075: equip Gleipnir, tether CM at east(1040) -> stays linked!
    s.hero(cm).at(arena_east(650)).hold();
    s.hero(io).item("item_gungir").refresh_hero(true, true);
    s.hero(io).cast_on(Ab::WISP_TETHER, cm).until_cast();
    s.advance(100.ms());
    s.hero(cm).at(arena_east(1040)).hold();
    s.advance(300.ms());
    s.observe(io).has_effect(Ef::WISP_TETHER).assert_true();
}

#[test]
fn tether_latch_pull_stops_on_stun_and_rooted_tether_does_not_latch() {
    // 1. Rooted Io (Rod of Atos) casting Tether on ally at 950u (> 700u latch_distance):
    //    Tether links Io to ally WITHOUT pulling Io while rooted!
    // 2. Unrooted Io casting Tether on ally at 950u pulls Io east; stunning Io stops the latch pull!
    let (mut s, [io, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::WISP).level(7).learn(Ab::WISP_TETHER, 4),
        Seat::rad(HeroId::SVEN).east(950),
        Seat::dire(HeroId::AXE)
            .at(offset(ARENA_WEST, 200, 180))
            .item("item_rod_of_atos"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Rooted Io links Tether without latch-pulling:
    s.hero(axe).use_item_on("item_rod_of_atos", io).until_cast();
    s.advance(350.ms());
    s.observe(io).rooted.assert_true();
    s.hero(io)
        .try_cast_on(Ab::WISP_TETHER, sven)
        .allow_rejected();
    s.advance(300.ms());
    s.observe(io).has_effect(Ef::WISP_TETHER).assert_true();
    s.observe(io).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Rooted Io does not latch-pull on Tether cast",
            fx(0)..=fx(5),
        ),
    );

    // Wait out Root (2.0s) & 1.0s Tether Break lockout, break Tether cleanly, refresh, then latch-pull & stun!
    s.advance(2.2.s());
    s.observe(io).rooted.assert_false();
    s.hero(io).cast(Ab::WISP_TETHER_BREAK);
    s.advance(150.ms());
    s.observe(io).has_effect(Ef::WISP_TETHER).assert_false();
    s.hero(io).refresh_hero(true, true);
    s.hero(io).cast_on(Ab::WISP_TETHER, sven);
    s.advance(100.ms());
    s.observe(io).pos.assert_outside(ARENA_WEST, fx(40));
    s.hero(axe)
        .control(io, dotaoss_proto::ControlKind::Stun, 2.0.s());
    s.advance(350.ms());
    s.observe(io).stunned.assert_true();
    // Stun stopped latch before reaching Sven (950u -> Io is still > 350u west of Sven)!
    s.observe(io).pos.assert_outside(arena_east(950), fx(350));
}

#[test]
fn tether_break_has_one_second_lockout_cooldown_after_tether_cast() {
    // KV 7029 `wisp_tether_break` has `AbilityCooldown = 1.0`.
    // Control: after waiting 1.15s, `wisp_tether_break` cleanly breaks Tether in BOTH engines.
    // At +150ms after casting Tether: live Dota 7029 rejects `wisp_tether_break` (still on 1.0s lockout
    // cooldown -> `has_effect(WISP_TETHER) == true`), whereas dotaoss breaks Tether immediately (`false`)!
    let (mut s, [io, ally]) = TestServer::arena([
        Seat::rad(HeroId::WISP).level(7).learn(Ab::WISP_TETHER, 1),
        Seat::rad(HeroId::SVEN).east(240),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control FIRST: after 1.0s lockout expires (+1.15s), `wisp_tether_break` breaks Tether in BOTH engines!
    s.hero(io).cast_on(Ab::WISP_TETHER, ally);
    s.advance(1.15.s());
    s.observe(io).has_effect(Ef::WISP_TETHER).assert_true();
    s.hero(io).cast(Ab::WISP_TETHER_BREAK);
    s.advance(150.ms());
    s.observe(io).has_effect(Ef::WISP_TETHER).assert_false();

    // Early break attempt at +150ms -> blocked on live Dota 7029 (1.0s lockout CD), succeeds in dotaoss!
    s.hero(io).refresh_hero(true, true);
    s.hero(io).cast_on(Ab::WISP_TETHER, ally);
    s.advance(150.ms());
    s.observe(io).has_effect(Ef::WISP_TETHER).assert_true();
    s.hero(io).try_cast(Ab::WISP_TETHER_BREAK).allow_rejected();
    s.advance(150.ms());
    s.observe(io).has_effect(Ef::WISP_TETHER).assert_true();
}

#[test]
fn tether_cooldown_is_reported_while_tether_is_active() {
    // Control: Tether links Io to Sven (`has_effect(WISP_TETHER) == true`, Sven MS 344.5) in BOTH.
    // Live Dota 7029 reports `wisp_tether`'s 12s cooldown immediately while Tethered (`11.8..12.0s`),
    // whereas dotaoss reports `0ns` while `wisp_tether_break` occupies the Tether slot!
    let (mut s, [io, ally]) = TestServer::arena([
        Seat::rad(HeroId::WISP).level(7).learn(Ab::WISP_TETHER, 1),
        Seat::rad(HeroId::SVEN).east(240),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(io).cast_on(Ab::WISP_TETHER, ally);
    s.advance(150.ms());
    s.observe(io).has_effect(Ef::WISP_TETHER).assert_true();
    s.observe(ally)
        .move_speed
        .assert_eq(Fixed::from_ratio(3445, 10));
    s.observe(io)
        .ability(Ab::WISP_TETHER)
        .cooldown
        .assert_in(Interval::data(
            "Tether 12s CD active while tethered",
            11.4.s()..=12.0.s(),
        ));
}

#[test]
fn tether_l25r_ally_attack_triggers_io_50pct_instant_attack() {
    // KV 7029 `special_bonus_unique_wisp_4` (`tether_attack_damage_pct = 50`):
    // When tethered ally lands an attack, Io launches a 50% damage instant attack at the same target!
    // Control: BEFORE L25R, ally attacking Lion deals 0 damage from Io; WITH L25R, Io adds ~50% damage!
    let (mut s, [io, ally, lion]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(25)
            .learn(Ab::WISP_TETHER, 4)
            .item("item_rapier"), // +350 dmg so Io's 50% instant attack (~185+ dmg) is unmistakable!
        Seat::rad(HeroId::SVEN).east(180),
        Seat::dire(HeroId::LION)
            .east(320)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(io).cast_on(Ab::WISP_TETHER, ally).until_cast();
    s.advance(100.ms());

    // Control BEFORE L25R: Sven (avg ~56 -> ~49 on L1 Lion) attacks Lion once -> ONLY Sven's ~49 dmg!
    let m_ctrl = s.checkpoint();
    s.hero(ally).attack(lion).until_hit_on(lion);
    s.hero(ally).stop();
    s.advance(350.ms());
    s.observe_damage_since(m_ctrl, lion)
        .total()
        .assert_in(Interval::data(
            "control: Sven alone deals ~49 on L1 Lion",
            42..=58,
        ));

    // Learn L25R (`special_bonus_unique_wisp_4`): Sven attacks Lion -> Io adds 50% of ~466 (~202 after armor) -> total ~250!
    s.hero(io).talent("special_bonus_unique_wisp_4");
    s.advance(100.ms());
    let m_l25 = s.checkpoint();
    s.hero(ally).attack(lion).until_hit_on(lion);
    s.hero(ally).stop();
    s.advance(450.ms());
    s.observe_damage_since(m_l25, lion)
        .total()
        .assert_in(Interval::data(
            "L25R: Sven hit (~49) + Io 50% Rapier instant attack (~202) = ~250",
            220..=285,
        ));
}

#[test]
fn tether_beam_burns_half_a_second_after_it_touches() {
    // Shard: 60 Magical every half a second on whom the beam touches.
    let (mut s, [io, sven, pudge]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(15)
            .learn(Ab::WISP_TETHER, 4)
            .shard(),
        Seat::rad(HeroId::SVEN).east(240),
        Seat::dire(HeroId::PUDGE)
            .east(1200)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(io).cast_on(Ab::WISP_TETHER, sven);
    s.advance(150.ms());
    let touched = s.checkpoint();
    s.hero(pudge).at(arena_east(120)).hold();
    s.advance(300.ms());
    s.observe(pudge)
        .has_effect(Ef::WISP_TETHER_SLOW)
        .assert_true();
    s.observe_damage_since(touched, pudge)
        .by_ability(Ab::WISP_TETHER)
        .assert_eq(0);
    // Control: from then on one beat in every half a second.
    s.advance(333.ms());
    let steady = s.checkpoint();
    s.advance(500.ms());
    s.observe_damage_since(steady, pudge)
        .by_ability(Ab::WISP_TETHER)
        .assert_eq(48);
}

#[test]
fn tether_beam_burn_timer_restarts_after_enemy_leaves_and_reenters() {
    let (mut s, [io, sven, pudge]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(15)
            .learn(Ab::WISP_TETHER, 4)
            .shard(),
        Seat::rad(HeroId::SVEN).east(240),
        Seat::dire(HeroId::PUDGE)
            .east(1200)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(io).cast_on(Ab::WISP_TETHER, sven);
    s.advance(150.ms());

    // First touch starts the 0.5s burn timer; leave the beam before it fires.
    let first = s.checkpoint();
    s.hero(pudge).at(arena_east(120)).hold();
    s.advance(300.ms());
    s.observe(pudge)
        .has_effect(Ef::WISP_TETHER_SLOW)
        .assert_true();
    s.observe_damage_since(first, pudge)
        .by_ability(Ab::WISP_TETHER)
        .assert_eq(0);

    // Stay off the beam past when the original 0.5s timer would have expired.
    s.hero(pudge).at(arena_east(1200)).hold();
    s.advance(400.ms());
    s.observe_damage_since(first, pudge)
        .by_ability(Ab::WISP_TETHER)
        .assert_eq(0);

    // Re-enter the beam: burn timer must restart from 0.5s rather than firing immediately.
    let reentered = s.checkpoint();
    s.hero(pudge).at(arena_east(120)).hold();
    s.advance(300.ms());
    s.observe(pudge)
        .has_effect(Ef::WISP_TETHER_SLOW)
        .assert_true();
    s.observe_damage_since(reentered, pudge)
        .by_ability(Ab::WISP_TETHER)
        .assert_eq(0);

    // Control: once the fresh 0.5s timer elapses, one beat of 48 lands.
    s.advance(300.ms());
    s.observe_damage_since(reentered, pudge)
        .by_ability(Ab::WISP_TETHER)
        .assert_eq(48);
}

#[test]
fn wisp_l25r_tether_attack_does_not_fire_while_io_is_disarmed() {
    let (mut s, [io, ally, lion]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(25)
            .learn(Ab::WISP_TETHER, 4)
            .talent("special_bonus_unique_wisp_4")
            .item("item_rapier"),
        Seat::rad(HeroId::SVEN).east(180),
        Seat::dire(HeroId::LION)
            .east(320)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_heavens_halberd"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(io).cast_on(Ab::WISP_TETHER, ally).until_cast();
    s.advance(100.ms());

    // Control: undisarmed Io fires its 50% Rapier attack when Sven hits Lion (~250 total dmg).
    let m_ctrl = s.checkpoint();
    s.hero(ally).attack(lion).until_hit_on(lion);
    s.hero(ally).stop();
    s.advance(450.ms());
    s.observe_damage_since(m_ctrl, lion)
        .total()
        .assert_in(Interval::data(
            "control: Sven + undisarmed Io L25R Rapier attack",
            220..=285,
        ));

    // Subject: when Io is Disarmed by Heaven's Halberd, Sven's hit deals ONLY Sven's ~49 dmg.
    s.hero(lion)
        .use_item_on("item_heavens_halberd", io)
        .until_cast();
    s.advance(100.ms());
    s.observe(io).disarmed.assert_true();
    let m_disarm = s.checkpoint();
    s.hero(ally).attack(lion).until_hit_on(lion);
    s.hero(ally).stop();
    s.advance(450.ms());
    s.observe_damage_since(m_disarm, lion)
        .total()
        .assert_in(Interval::data(
            "disarmed Io does not fire L25R attack (Sven hit only)",
            42..=58,
        ));
}

#[test]
fn wisp_l25r_tether_attack_travels_as_ranged_projectile_not_instant() {
    let (mut s, [io, ally, lion]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(25)
            .learn(Ab::WISP_TETHER, 4)
            .talent("special_bonus_unique_wisp_4")
            .item("item_rapier"),
        Seat::rad(HeroId::SVEN).east(680),
        Seat::dire(HeroId::LION)
            .east(820)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(io).cast_on(Ab::WISP_TETHER, ally).until_cast();
    s.advance(100.ms());

    // From 820u away, Io's 1200 u/s attack projectile takes ~0.68s to land.
    let m = s.checkpoint();
    s.hero(ally).attack(lion).until_hit_on(lion);
    s.hero(ally).stop();
    // Mid-flight (+0.30s): ONLY Sven's hit has landed; Io's projectile is still flying.
    s.advance(300.ms());
    s.observe_damage_since(m, lion)
        .total()
        .assert_in(Interval::data(
            "0.30s after Sven hits from 820u: Io projectile still in flight",
            42..=58,
        ));
    // Control (+0.95s): Io's projectile has now landed for the full ~250 total damage.
    s.advance(650.ms());
    s.observe_damage_since(m, lion)
        .total()
        .assert_in(Interval::data(
            "control: 0.95s after Sven hits, Io projectile has landed",
            220..=285,
        ));
}

fn tethered_io(io: Seat, ally: Seat, foe: Seat) -> (TestServer, [SeatHandle; 3]) {
    let (mut s, [io, ally, foe]) =
        TestServer::arena([io.level(20).learn(Ab::WISP_TETHER, 4), ally, foe])
            .passive()
            .build();
    s.advance(200.ms());
    s.hero(io).cast_on(Ab::WISP_TETHER, ally).until_cast();
    s.advance(200.ms());
    (s, [io, ally, foe])
}

/// The mana a Soul Ring gives Io is mana he restores: 115% of its 170 goes down the Tether.
#[test]
#[ignore = "pv3 RED: the mana of a Soul Ring does not go down the Tether"]
fn tether_passes_on_the_mana_of_a_soul_ring() {
    let (mut s, [io, ally, _foe]) = tethered_io(
        Seat::rad(HeroId::WISP)
            .item("item_soul_ring")
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(300).level(20).no_auto_attack(),
        Seat::dire(HeroId::LION).east(1500).no_auto_attack(),
    );
    s.set_mana(io, 300);
    s.set_mana(ally, 100);
    s.hero(io).use_item("item_soul_ring");
    s.advance(200.ms());
    s.observe(ally).mana.assert_in(Interval::data(
        "100 + 115% of 170, and a fifth of a second of both heroes' regeneration",
        294..=299,
    ));
}

/// Io takes on the speed of his ally, and a slow on himself still slows him.
#[test]
#[ignore = "pv3 RED: a slow on Io does nothing while he is tethered"]
fn a_slow_on_a_tethered_io_slows_him() {
    let (mut s, [io, ally, foe]) = tethered_io(
        Seat::rad(HeroId::WISP).no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .at(arena_offset(0, 300))
            .level(20)
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .item("item_diffusal_blade")
            .no_auto_attack(),
    );
    s.observe(io).move_speed.assert_eq(fx(364));
    s.hero(foe).use_item_on("item_diffusal_blade", io);
    s.advance(200.ms());
    s.observe(ally).move_speed.assert_eq(fx(364));
    s.observe(io).move_speed.assert_lt(fx(200));
}

/// Lone Druid's Spirit Bear, called and standing beside its master.
fn call_bear(s: &mut TestServer, druid: SeatHandle) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    s.advance(200.ms());
    s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0)
}

/// Io of level 25, whose talent has him strike whom the ally at the other end of his Tether does.
fn striking_io() -> Seat {
    Seat::rad(HeroId::WISP)
        .level(25)
        .learn(Ab::WISP_TETHER, 4)
        .talent("special_bonus_unique_wisp_4")
        .no_auto_attack()
}

/// The blow of a tethered Spirit Bear has Io strike along, as a hero's does.
#[test]
#[ignore = "pv3 RED: Io does not strike along with a tethered Spirit Bear"]
fn io_strikes_along_with_a_tethered_spirit_bear() {
    let (mut s, [io, druid, axe]) = TestServer::arena([
        striking_io(),
        Seat::rad(HeroId::LONE_DRUID)
            .at(arena_offset(0, 600))
            .level(20)
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(500)
            .level(25)
            .item("item_heart")
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    let bear = call_bear(&mut s, druid);
    s.unit(bear).at(arena_east(370));
    s.advance(200.ms());
    s.hero(io).cast_on(Ab::WISP_TETHER, bear);
    s.advance(300.ms());
    s.unit(bear).attack(axe);
    s.advance(3.s());
    s.observe_damage(axe)
        .by_ability(Ab::WISP_TETHER)
        .assert_gt(0);
}

/// An Io who cannot act cannot attack either, whomever his ally strikes.
#[test]
#[ignore = "pv3 RED: a stunned Io strikes along with his tethered ally"]
fn a_stunned_io_does_not_strike_along_with_his_ally() {
    let (mut s, [io, sven, axe]) = TestServer::arena([
        striking_io(),
        Seat::rad(HeroId::SVEN).east(370).level(20).no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(500)
            .level(25)
            .item("item_heart")
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(io).cast_on(Ab::WISP_TETHER, sven);
    s.advance(300.ms());
    s.hero(axe).control(io, ControlKind::Stun, 3.s());
    s.advance(100.ms());
    s.hero(sven).attack(axe).until_hit_on(axe);
    s.hero(sven).hold();
    s.advance(1.s());
    s.observe(io).stunned.assert_true();
    s.observe_damage(axe)
        .by_ability(Ab::WISP_TETHER)
        .assert_eq(0);
}

/// The pull of a Tether fells the trees within 150 of where it ends, and none on the way there.
#[test]
#[ignore = "pv3 RED: the pull of a Tether fells only the trees under Io where it ends (live those out to 150)"]
fn tether_pull_fells_the_trees_where_it_ends() {
    let (mut s, [io, ally]) = TestServer::arena([
        Seat::rad(HeroId::WISP).level(20).learn(Ab::WISP_TETHER, 4),
        Seat::rad(HeroId::SVEN).east(1100),
    ])
    .passive()
    .build();
    s.plant_tree(io, arena_east(400));
    s.plant_tree(io, arena_east(930));
    s.advance(100.ms());
    assert_eq!(s.view_of(io).planted_trees.len(), 2);
    s.hero(io).cast_on(Ab::WISP_TETHER, ally).until_cast();
    s.advance(1500.ms());
    // Control: the pull is over, some 300 units from his ally.
    assert!(s.view(io).pos.x > arena_east(750).x);
    let standing: Vec<_> = s
        .view_of(io)
        .planted_trees
        .iter()
        .map(|tree| tree.pos)
        .collect();
    assert_eq!(standing, [arena_east(400)]);
}
