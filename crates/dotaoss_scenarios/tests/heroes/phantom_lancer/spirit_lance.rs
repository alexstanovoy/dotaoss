//! Spirit Lance (Q) scenarios for Phantom Lancer.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{fx, pl_passive_vs_axe, use_bkb};

#[test]
fn pl_spirit_lance_all_ranks_dmg_cd_mana_range_slow_dispel_and_talents() {
    // Spirit Lance R1..R4:
    // damage: 100/160/220/280 (+80 L15R TalentSlot::of::<3>() -> 360) Magical,
    // mana: 120, cd: 10/9/8/7, range: 600/650/700/750,
    // slow: -14/-21/-28/-35% for 3.0s (+1.0s L10R TalentSlot::of::<1>() -> 4.0s), Basic Dispel removes slow.
    // L1 Axe: 18 INT -> 27.25% MR (0.7275), MS 315:
    //   R1: 73 dmg, 270.9 MS; R2: 116 dmg, 248.85 MS; R3: 160 dmg, 226.8 MS; R4: 204 dmg, 204.75 MS;
    //   L15R: 360 * 0.7275 = 262 dmg!
    let (mut s, [pl, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER).level(15),
        Seat::dire(HeroId::AXE)
            .east(580)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    for (cd_s, exp_dmg, ms_lo, ms_hi) in [
        (10u64, 73i32, 270i32, 272i32),
        (9, 116, 248, 250),
        (8, 160, 226, 228),
        (7, 204, 204, 206),
    ] {
        s.hero(pl)
            .learn(Ab::SPIRIT_LANCE, 1)
            .refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_cast();
        s.observe(pl).pos.assert_eq(ARENA_WEST);
        s.observe(pl)
            .ability(Ab::SPIRIT_LANCE)
            .cooldown
            .assert_in(Interval::data(
                "Spirit Lance rank CD",
                (cd_s * 1000 - 200).ms()..=(cd_s * 1000).ms(),
            ));
        s.wait_for_effect(foe, Ef::SPIRIT_LANCE_SLOW, 1.5.s());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::SPIRIT_LANCE)
            .assert_in(Interval::data(
                "Spirit Lance rank Magical dmg",
                (exp_dmg - 3)..=(exp_dmg + 3),
            ));
        s.observe(foe).move_speed.assert_in(Interval::data(
            "Spirit Lance rank MS slow",
            fx(ms_lo)..=fx(ms_hi),
        ));
        // Basic Dispel removes Spirit Lance slow!
        s.hero(foe).dispel(false, false);
        s.advance(100.ms());
        s.observe(foe)
            .has_effect(Ef::SPIRIT_LANCE_SLOW)
            .assert_false();
        s.observe(foe).move_speed.assert_eq(fx(315));
    }

    // L10R (+1s slow dur -> 4.0s) + L15R (+80 dmg -> 360 * 0.7275 = 262) + R4 750u cast range (720u without walking)!
    s.hero(pl)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<3>())
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(720)).hold().set_pools(100, 100);
    s.advance(100.ms());
    let m_tal = s.checkpoint();
    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_cast();
    s.observe(pl).pos.assert_eq(ARENA_WEST);
    s.wait_for_effect(foe, Ef::SPIRIT_LANCE_SLOW, 1.5.s());
    s.observe_damage_since(m_tal, foe)
        .by_ability(Ab::SPIRIT_LANCE)
        .assert_in(Interval::data(
            "L15R +80 Spirit Lance dmg (~262)",
            258..=266,
        ));
    // At t=3.3s (> 3.0s bare, < 4.0s L10R): slow still active; at t=4.4s: expired!
    s.advance(3.3.s());
    s.observe(foe)
        .has_effect(Ef::SPIRIT_LANCE_SLOW)
        .assert_true();
    s.advance(1.1.s());
    s.observe(foe)
        .has_effect(Ef::SPIRIT_LANCE_SLOW)
        .assert_false();
}

#[test]
fn pl_spirit_lance_bkb_linkens_lotus_counterspell_and_disjoint() {
    // 1. Linken's Sphere blocks damage and slow!
    // 2. Lotus Orb reflects Spirit Lance (both slowed, target gets reflected lance)!
    // 3. Anti-Mage Counterspell blocks & reflects (0 dmg/slow on AM, PL slowed)!
    // 4. BKB: takes 60% mitigated Magical dmg (280 * 0.7275 * 0.40 = ~81), dormant slow (MS unchanged)!
    // 5. Blink Dagger disjoint mid-flight -> 0 dmg, no slow!
    let (mut s, [pl, axe, am]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER)
            .level(10)
            .learn(Ab::SPIRIT_LANCE, 4),
        Seat::dire(HeroId::AXE)
            .east(600)
            .level(1)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::LOTUS_ORB)
            .item("item_black_king_bar")
            .item("item_blink")
            .item(ItemId::HEART),
        Seat::dire(HeroId::ANTIMAGE)
            .offset(500, 220)
            .level(7)
            .learn(Ab::COUNTERSPELL, 4),
    ])
    .passive()
    .build();

    // 1. Linken's blocks Spirit Lance!
    let m_lnk = s.checkpoint();
    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, axe).until_cast();
    s.advance(1.0.s());
    s.observe_damage_since(m_lnk, axe)
        .by_ability(Ab::SPIRIT_LANCE)
        .assert_eq(0);
    s.observe(axe)
        .has_effect(Ef::SPIRIT_LANCE_SLOW)
        .assert_false();
    s.observe(axe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("Linken's CD (~14s)", 11.5.s()..=14.0.s()));

    // 2. BKB on Axe (tested BEFORE Lotus Orb so Axe's reflected illusion never disguises Axe!):
    s.hero(axe)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(660));
    s.advance(0.5.s());
    s.hero(pl).refresh_hero(true, true);
    s.hero(axe).set_pools(100, 100);
    use_bkb(&mut s, axe);
    let m_bkb = s.checkpoint();
    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, axe).until_cast();
    s.advance(1.0.s());
    // Axe L1 (18 INT -> 27.25% MR -> 0.7275) + BKB 60% MR (0.40) -> 280 * 0.7275 * 0.40 = ~81!
    s.observe_damage_since(m_bkb, axe)
        .by_ability(Ab::SPIRIT_LANCE)
        .assert_in(Interval::data(
            "Spirit Lance R4 vs BKB (~81 Magical)",
            77..=85,
        ));
    s.observe(axe)
        .has_effect(Ef::SPIRIT_LANCE_SLOW)
        .assert_true();
    s.observe(axe).move_speed.assert_eq(fx(315));

    // 3. Anti-Mage Counterspell blocks & reflects!
    s.advance(9.5.s());
    s.hero(pl).refresh_hero(true, true);
    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    let m_am = s.checkpoint();
    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, am).until_cast();
    s.wait_for_effect(pl, Ef::SPIRIT_LANCE_SLOW, 2.0.s());
    s.observe_damage_since(m_am, am)
        .by_ability(Ab::SPIRIT_LANCE)
        .assert_eq(0);
    s.observe(am)
        .has_effect(Ef::SPIRIT_LANCE_SLOW)
        .assert_false();
    s.observe(pl)
        .has_effect(Ef::SPIRIT_LANCE_SLOW)
        .assert_true();

    // 4. Blink Dagger disjoint mid-flight -> 0 dmg, no slow!
    s.advance(3.5.s());
    s.hero(pl).refresh_hero(true, true);
    s.hero(axe).set_pools(100, 100);
    s.advance(100.ms());
    let m_disj = s.checkpoint();
    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, axe).until_cast();
    s.advance(200.ms());
    s.hero(axe)
        .use_item_on("item_blink", arena_east(1050))
        .until_cast();
    s.advance(1.0.s());
    s.observe_damage_since(m_disj, axe)
        .by_ability(Ab::SPIRIT_LANCE)
        .assert_eq(0);
    s.observe(axe)
        .has_effect(Ef::SPIRIT_LANCE_SLOW)
        .assert_false();

    // 5. Lotus Orb reflects Spirit Lance (both slowed, target spawns reflected illusion)!
    s.hero(axe).at(arena_east(600)).hold().set_pools(100, 100);
    s.hero(pl).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, axe).until_cast();
    s.wait_for_effect(pl, Ef::SPIRIT_LANCE_SLOW, 2.0.s());
    s.observe(axe)
        .has_effect(Ef::SPIRIT_LANCE_SLOW)
        .assert_true();
    s.observe(pl)
        .has_effect(Ef::SPIRIT_LANCE_SLOW)
        .assert_true();
}

#[test]
fn pl_spirit_lance_kaya_drop_mid_flight_is_dynamic() {
    // Control: R4 Spirit Lance with Kaya (+6% amp -> 280 * 1.06 * 0.7275 = ~216) vs dropping Kaya mid-flight (~204)!
    let (mut s, [pl, foe]) = pl_passive_vs_axe(10, &[(Ab::SPIRIT_LANCE, 4)], 720);
    s.hero(pl).item(ItemId::KAYA);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    // Control: with Kaya held through impact (~216).
    let m_ctrl = s.checkpoint();
    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_cast();
    s.advance(1.0.s());
    let ill0 = s.illusion(pl, 0);
    s.unit(ill0).stop();
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::SPIRIT_LANCE)
        .assert_in(Interval::data(
            "Control: Spirit Lance R4 with Kaya (~216)",
            212..=220,
        ));

    // Drop Kaya mid-flight (720u / 1000 = 0.72s flight): test dynamic vs snapshotted amp!
    s.hero(pl).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    let m_drop = s.checkpoint();
    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_cast();
    s.hero(pl)
        .drop_item(ItemId::KAYA, offset(ARENA_WEST, -60, 0));
    s.advance(1.0.s());
    let ill1 = s.illusion(pl, 1);
    s.unit(ill1).stop();
    s.observe_damage_since(m_drop, foe)
        .by_ability(Ab::SPIRIT_LANCE)
        .assert_in(Interval::data(
            "Spirit Lance R4 after dropping Kaya mid-flight (~204)",
            200..=208,
        ));
}

#[test]
fn pl_spirit_lance_l20r_illusion_lances_use_illusory_armaments_floor() {
    // L20R TalentSlot::of::<5>(): illusions within 675u throw Spirit Lances dealing 40% * effective outgoing_pct!
    // Control without L20R: R4 Spirit Lance deals ~204.
    // With L20R + 2 fresh Doppelganger illusions (both inside 3.0s Illusory Armaments L20 outgoing_floor = 27%):
    //   204 + 2 * (280 * 0.40 * 0.27 * 0.7275) = 204 + 44 = 248 (221 without the floor).
    let (mut s, [pl, foe]) =
        pl_passive_vs_axe(20, &[(Ab::SPIRIT_LANCE, 4), (Ab::DOPPELGANGER, 4)], 500);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    // Control without L20R: ~204!
    let m_ctrl = s.checkpoint();
    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_cast();
    s.advance(0.9.s());
    let ill_q = s.illusion(pl, 0);
    s.unit(ill_q).stop();
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::SPIRIT_LANCE)
        .assert_in(Interval::data(
            "Control: R4 Spirit Lance without L20R (~204)",
            200..=208,
        ));
    s.advance(8.5.s());

    // Learn L20R, cast Doppelganger at ARENA_WEST to spawn 2 fresh illusions, then cast Spirit Lance!
    s.hero(pl)
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true)
        .cast_on(Ab::DOPPELGANGER, ARENA_WEST)
        .until_cast();
    s.advance(1.3.s());
    let ill_d0 = s.illusion(pl, 0);
    let ill_d1 = s.illusion(pl, 1);
    s.unit(ill_d0).stop();
    s.unit(ill_d1).stop();
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());

    let m_l20 = s.checkpoint();
    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_l20, foe)
        .by_ability(Ab::SPIRIT_LANCE)
        .assert_in(Interval::data(
            "L20R Spirit Lance + 2 Doppel illusions with 27% Illusory Armaments floor (live 248)",
            244..=252,
        ));
}

#[test]
fn pl_spirit_lance_l20r_measures_675u_radius_from_caster_not_target() {
    // Live Dota 7.42a build 7029: L20R illusion Spirit Lance (`fake_lance_distance = 675`)
    // measures distance from Phantom Lancer (the caster), NOT from the target:
    // 1. Inside 675u from PL: illusion at (500, 120) (514u from PL) fires an extra fake lance (~231).
    // 2. Beyond 675u from PL (even right beside target): illusion at (720, 120) (730u > 675u from
    //    PL, 124u from Axe) does NOT fire a fake lance -> bare R4 Spirit Lance only (~204).
    let (mut s, [pl, foe]) = pl_passive_vs_axe(20, &[(Ab::SPIRIT_LANCE, 4)], 750);
    s.hero(pl)
        .talent(TalentSlot::of::<5>()) // L20R illusion lances
        .item(ItemId::MANTA);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    // Spawn Manta illusions, reset PL to ARENA_WEST (removing Manta +-72u shuffle), and destroy ill1.
    s.hero(pl).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(pl, 0);
    let ill1 = s.illusion(pl, 1);
    s.hero(pl).destroy(ill1);
    s.hero(pl).at(ARENA_WEST).hold();

    // 1. Inside 675u from PL: ill0 at (500, 120) (514u from PL) fires fake lance (~231).
    s.unit(ill0).at(offset(ARENA_WEST, 500, 120)).hold();
    s.advance(100.ms());
    let m_in = s.checkpoint();
    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_cast();
    s.advance(1.3.s());
    s.observe_damage_since(m_in, foe)
        .by_ability(Ab::SPIRIT_LANCE)
        .assert_in(Interval::data(
            "Inside 675u from PL (514u): R4 Spirit Lance (~204) + 1 fake lance (~23..44)",
            222..=260,
        ));
    let ill_q = s.illusion(pl, 1);
    s.hero(pl).destroy(ill_q);

    // 2. Beyond 675u from PL (730u), even only 124u from Axe: does NOT fire a fake lance (~204).
    s.unit(ill0).at(offset(ARENA_WEST, 720, 120)).hold();
    s.hero(pl).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    let m_out = s.checkpoint();
    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_cast();
    s.advance(1.3.s());
    s.observe_damage_since(m_out, foe)
        .by_ability(Ab::SPIRIT_LANCE)
        .assert_in(Interval::data(
            "Beyond 675u from PL (730u, 124u from Axe): bare R4 Spirit Lance only (~204)",
            200..=208,
        ));
}

/// The lance in flight summons its phantom even if Phantom Lancer has fallen since.
#[test]
#[ignore = "pv3 RED: a dead Phantom Lancer's lance summons nothing"]
fn spirit_lance_summons_its_illusion_after_phantom_lancer_died() {
    let (mut s, [lancer, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_LANCER)
            .level(20)
            .learn(Ab::SPIRIT_LANCE, 4),
        Seat::dire(HeroId::PUDGE).east(650).level(20),
    ])
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(lancer).cast_on(Ab::SPIRIT_LANCE, foe).until_cast();
    s.advance(66.ms());
    s.hero(lancer).suicide();
    s.advance(4.s());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::SPIRIT_LANCE)
        .assert_gt(0);
    s.observe_damage_since(mark, foe).by_attack().assert_gt(0);
}
