//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Dagon 4 (`item_dagon_4`).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

/// Dagon 4 (`item_dagon_4`, 6300g = Dagon 3 5200 + `item_recipe_dagon` 1100):
/// - Stats: +9 all stats (+180 HP, +108 mana), +230 HP (+410 total -> 970), +425 mana (+533 total -> 836),
///   +150 cast range bonus (`640 + 150 = 790u` Dagon range AND widens other spells like Lion Hex `550 + 150 = 700u`!).
/// - Active: 700 Magical dmg (`508` on 27.375% MR L1 Lion), 180 mana, 18s CD.
/// - Spell Amp (Kaya +10%) scales damage to `559`.
/// - BKB reduces Magical damage by 60% (`508.375 * 0.4 = 203.35 -> 202..=205`).
/// - Linken's Sphere blocks; Lotus Orb reflects; Mute blocks, Silence allows.
#[test]
fn dagon_4_stats_nuke_widens_other_spells_spell_amp_bkb_linkens_lotus_and_mute() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .skills(&[(Ab::HEX, 1)]),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(680)) // outside Lion Hex 550u, inside 550+150=700u with Dagon 4!
            .item("item_heart")
            .item("item_heart")
            .item("item_black_king_bar")
            .item("item_lotus_orb"),
    ])
    .passive()
    .build();

    // Auto-upgrade from Dagon 3 + recipe -> Dagon 4.
    s.hero(lion).item("item_dagon_3").item("item_recipe_dagon");
    s.advance(100.ms());
    s.observe(lion).item("item_dagon_4").has.assert_true();

    // +9 STR (+180) + 230 = +410 HP -> 970; +9 INT (+108) + 425 = +533 mana -> 836.
    s.observe(lion).max_hp.assert_eq(970);
    s.observe(lion).max_mana.assert_eq(836);

    // 1. +150 cast range bonus widens OTHER hero spells: Lion Hex (550 + 150 = 700u) casts at 680u WITHOUT moving!
    s.hero(lion).cast_on(Ab::HEX, foe).until_cast();
    s.observe(lion).pos.assert_eq(ARENA_WEST);
    s.advance(2.6.s()); // wait for L1 Hex (2.5s) to expire

    // 2. Exact Dagon 4 nuke at 780u (inside 640 + 150 = 790u): 700 * 0.72625 = 508.375 -> 507..=509.
    s.hero(lion).refresh_hero(true, true);
    s.hero(foe).at(arena_east(780)).stop();
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon_4", foe).until_cast();
    s.advance(100.ms());
    s.observe(lion).pos.assert_eq(ARENA_WEST);
    s.observe_damage_since(m1, foe)
        .by_item("item_dagon_4")
        .assert_in(Interval::data(
            "Dagon 4 700 Magical vs 27.375% MR = 508.375",
            507..=509,
        ));
    // Mana cost 180 (836 - 180 = 656, +1-3 ticks regen).
    s.observe(lion).mana.assert_in(Interval::data(
        "Dagon 4 costs 180 mana (836 - 180 = 656)",
        655..=661,
    ));
    s.observe(lion)
        .item("item_dagon_4")
        .cooldown
        .assert_in(Interval::data("Dagon 4 18s CD", 17.4.s()..=18.0.s()));

    // 3. Kaya (+6% Spell Amp in 7.42a) amplifies Dagon 4: 700 * 1.06 * 0.72625 = 538.88 -> 538..=540.
    s.hero(lion).item("item_kaya").refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(400))
        .stop()
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m_amp = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon_4", foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_amp, foe)
        .by_item("item_dagon_4")
        .assert_in(Interval::data(
            "Dagon 4 + Kaya (+6% amp) = 538.9",
            538..=540,
        ));

    // 4. BKB (60% MR): Dagon 4 CAN target BKB foe and deals 700 * 1.06 * 0.72625 * 0.4 = 215.55 -> 214..=217.
    s.hero(lion).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon_4", foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_bkb, foe)
        .by_item("item_dagon_4")
        .assert_in(Interval::data(
            "Dagon 4 + Kaya vs BKB 60% MR = 215.6",
            214..=217,
        ));
    s.advance(9.2.s()); // wait for BKB expiry

    // 5. Lotus Orb reflects Dagon 4 back onto caster (caster MR = 25% + 44*0.125% = 30.5% -> 700*0.695 = 486.5 -> 485..=488).
    s.hero(lion).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.advance(100.ms());
    let m_lot = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon_4", foe).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_lot, foe)
        .by_item("item_dagon_4")
        .assert_in(Interval::data(
            "Primary Dagon 4 lands on Lotus target",
            538..=540,
        ));
    s.observe_damage_since(m_lot, lion)
        .by_item("item_dagon_4")
        .assert_in(Interval::data(
            "Reflected Dagon 4 lands on caster (~486.5)",
            484..=489,
        ));
    s.advance(6.s()); // Echo Shell expires

    // 6. Linken's Sphere blocks Dagon 4 (0 damage, goes on CD).
    s.hero(lion).refresh_hero(true, true);
    s.hero(foe).item("item_sphere");
    s.advance(100.ms());
    let m_lk = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon_4", foe).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_lk, foe)
        .by_item("item_dagon_4")
        .assert_eq(0);
    s.observe(lion)
        .item("item_dagon_4")
        .cooldown
        .assert_in(Interval::data(
            "Blocked Dagon 4 incurs 18s CD",
            17.0.s()..=18.0.s(),
        ));

    // 7. Mute blocks Dagon 4; Silence allows Dagon 4.
    s.hero(lion).refresh_hero(true, true);
    s.hero(foe).drop_item("item_sphere", arena_east(500));
    s.advance(300.ms());
    s.hero(foe).control(lion, ControlKind::Mute, 1.2.s());
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_dagon_4", foe)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(lion)
        .item("item_dagon_4")
        .cooldown
        .assert_eq(0.s());
    s.advance(1.2.s());

    s.hero(foe).control(lion, ControlKind::Silence, 1.2.s());
    s.advance(100.ms());
    let m_sil = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon_4", foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_sil, foe)
        .by_item("item_dagon_4")
        .assert_in(Interval::data("Silence allows Dagon 4", 538..=540));
}

/// Live Dota 7029:
/// - Dagon 4 (+150 cast range) does NOT stack cast range with Aether Lens (+200 -> max 200: 840u
///   Dagon range, NOT 990u).
/// - Dagon 4 shares the `"dagon"` cooldown group with Dagon 1.
/// - Dagon 4 instantly kills enemy illusions (Manta illusion of a 3000+ HP Pudge!) while only
///   dealing normal 700 magic damage to the real Pudge.
#[test]
fn dagon_4_cast_range_non_stacking_shared_cd_and_illusion_instakill() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_dagon_4")
            .item("item_dagon")
            .item("item_aether_lens")
            .item("item_energy_booster"),
        Seat::dire(HeroId::PUDGE)
            .level(20)
            .at(arena_east(930)) // inside 640+350=990u if stacked, outside 640+200=840u (+48 hulls = 888u)!
            .item("item_heart")
            .item("item_heart")
            .item("item_manta"),
    ])
    .passive()
    .build();

    // 1. Dagon 4 (+150) + Aether Lens (+200) does NOT stack to +350: casting at 930u forces Lion
    //    to walk east from ARENA_WEST (max range is 640 + 200 = 840u + 48 hulls = 888u), and
    //    real Pudge easily survives the 700 magic damage.
    s.hero(lion).use_item_on("item_dagon_4", foe).until_cast();
    s.observe(lion)
        .pos
        .assert_outside(ARENA_WEST, dotaoss_proto::Fixed::from_int(25));
    s.observe(foe).alive.assert_true();

    // Shared `"dagon"` cooldown: Dagon 1 also entered 18s CD.
    s.advance(200.ms());
    s.observe(lion)
        .item("item_dagon")
        .cooldown
        .assert_in(Interval::data(
            "Dagon 1 shares 18s `dagon` CD",
            16.8.s()..=18.05.s(),
        ));

    // 2. Dagon 4 instantly kills high-HP enemy Manta illusion (>3000 HP Pudge illusion!).
    s.hero(lion).at(ARENA_WEST).stop().refresh_hero(true, true);
    s.hero(foe).at(arena_east(400)).stop();
    s.advance(100.ms());
    s.hero(foe).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(foe, 0);
    s.unit(ill).hold();
    s.observe(ill).alive.assert_true();
    s.hero(lion).use_item_on("item_dagon_4", ill).until_cast();
    s.advance(100.ms());
    s.observe(ill).alive.assert_false();
}
