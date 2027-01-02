//! Skywrath Mage Mystic Flare ranks, timeline, split, Scepter, Gleipnir, illusions, and BKB probe (build 7029).

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{quiet, sturdy};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, item};

#[test]
fn mystic_flare_ranks_mana_cd_timeline_split_l25l_gleipnir_scepter_and_illusions() {
    let (mut s, [sky, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(25)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .level(25)
            .items([ItemId::HEART, ItemId::HEART, ItemId::HEART, ItemId::MANTA])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(900)
            .level(25)
            .items([ItemId::HEART; 3])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // R1..R3 mana (300/550/800) and CD (55/35/15s).
    for (mana, cd_lo, cd_hi) in [(300, 54.3, 55.1), (550, 34.3, 35.1), (800, 14.3, 15.1)] {
        s.hero(sky)
            .learn(Ab::MYSTIC_FLARE, 1)
            .refresh_hero(true, true);
        s.set_mana(sky, 1000);
        s.hero(sky)
            .cast_on(Ab::MYSTIC_FLARE, arena_east(-250))
            .until_cast();
        s.observe(sky).mana.assert_in(Interval::data(
            "Mystic Flare rank mana",
            (1000 - mana - 4)..=(1000 - mana + 6),
        ));
        s.observe(sky)
            .ability(Ab::MYSTIC_FLARE)
            .cooldown
            .assert_in(Interval::data(
                "Mystic Flare rank CD",
                cd_lo.s()..=cd_hi.s(),
            ));
    }

    // R3 solo timeline on L25 Pudge (~29.6% MR -> 1450 * 0.704 = ~1020 total over 20 pulses of 0.1s):
    // Read at 0.55s (~5 pulses -> ~255), 1.15s (~11 pulses -> ~560), 2.35s (20 pulses -> ~1020).
    s.hero(sky).refresh_hero(true, true);
    let m_solo = s.checkpoint();
    s.hero(sky)
        .cast_on(Ab::MYSTIC_FLARE, arena_east(450))
        .until_cast();
    s.advance(550.ms());
    s.observe_damage_since(m_solo, foe1)
        .by(Ab::MYSTIC_FLARE)
        .assert_in(Interval::data(
            "Mystic Flare solo at 0.55s (~5 pulses)",
            220..=320,
        ));
    s.advance(600.ms());
    s.observe_damage_since(m_solo, foe1)
        .by(Ab::MYSTIC_FLARE)
        .assert_in(Interval::data(
            "Mystic Flare solo at 1.15s (~11 pulses)",
            500..=640,
        ));
    s.advance(1.2.s());
    s.observe_damage_since(m_solo, foe1)
        .by(Ab::MYSTIC_FLARE)
        .assert_in(Interval::data(
            "Mystic Flare solo full 2.0s (19..20 pulses)",
            920..=1040,
        ));

    // Even split across 2 heroes inside 170u radius (~500 each)!
    s.hero(foe1).set_pools(100, 100);
    s.hero(foe2).at(arena_east(530)).set_pools(100, 100).hold(); // 80u from center
    s.hero(sky).refresh_hero(true, true);
    let m_split = s.checkpoint();
    s.hero(sky)
        .cast_on(Ab::MYSTIC_FLARE, arena_east(450))
        .until_cast();
    s.advance(2.35.s());
    s.observe_damage_since(m_split, foe1)
        .by(Ab::MYSTIC_FLARE)
        .assert_in(Interval::data(
            "Mystic Flare 2-hero split foe1 (~500)",
            470..=540,
        ));
    s.observe_damage_since(m_split, foe2)
        .by(Ab::MYSTIC_FLARE)
        .assert_in(Interval::data(
            "Mystic Flare 2-hero split foe2 (~500)",
            470..=540,
        ));

    // Scepter on solo enemy NEVER double-hits (move foe2 > 500u away -> still ~1000, NOT ~2000!).
    s.hero(foe1).set_pools(100, 100);
    s.hero(foe2).at(arena_east(1200)).set_pools(100, 100).hold(); // 750u away (> 500u)
    s.hero(sky).scepter().refresh_hero(true, true);
    s.advance(100.ms());
    let m_sc1 = s.checkpoint();
    s.hero(sky)
        .cast_on(Ab::MYSTIC_FLARE, arena_east(450))
        .until_cast();
    s.advance(2.35.s());
    s.observe_damage_since(m_sc1, foe1)
        .by(Ab::MYSTIC_FLARE)
        .assert_in(Interval::data(
            "Scepter solo Mystic Flare never double-hits (19..20 pulses)",
            920..=1040,
        ));
    s.observe_damage_since(m_sc1, foe2)
        .by(Ab::MYSTIC_FLARE)
        .assert_eq(0);

    // Scepter + L25L (+350 dmg -> 1800) with foe2 at 350u from center -> spawns 2nd flare on foe2!
    s.hero(foe1).set_pools(100, 100);
    s.hero(foe2).at(arena_east(800)).set_pools(100, 100).hold(); // 350u from east(450)
    s.hero(sky)
        .talent("special_bonus_unique_skywrath_5")
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m_sc2 = s.checkpoint();
    s.hero(sky)
        .cast_on(Ab::MYSTIC_FLARE, arena_east(450))
        .until_cast();
    s.advance(2.35.s());
    s.observe_damage_since(m_sc2, foe1)
        .by(Ab::MYSTIC_FLARE)
        .assert_in(Interval::data(
            "L25L Mystic Flare 1800 on foe1 (19..20 pulses)",
            1120..=1310,
        ));
    s.observe_damage_since(m_sc2, foe2)
        .by(Ab::MYSTIC_FLARE)
        .assert_in(Interval::data(
            "Scepter 2nd Mystic Flare 1800 on foe2 (19..20 pulses)",
            1120..=1310,
        ));

    // Gleipnir (+75 AoE) widens Mystic Flare radius 170 -> 245u (hits foe1 at 215u from aim)!
    s.hero(foe1).at(arena_east(665)).set_pools(100, 100).hold(); // 215u from east(450)
    s.hero(foe2).at(arena_east(1400)).hold(); // far away so no Scepter 2nd flare confounds
    s.hero(sky)
        .item(item("item_gungir"))
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m_gl = s.checkpoint();
    s.hero(sky)
        .cast_on(Ab::MYSTIC_FLARE, arena_east(450))
        .until_cast();
    s.advance(2.35.s());
    s.observe_damage_since(m_gl, foe1)
        .by(Ab::MYSTIC_FLARE)
        .assert_in(Interval::data(
            "Gleipnir Mystic Flare reaches 215u (19..20 pulses)",
            1120..=1310,
        ));

    // Destroys Manta illusions even beside a real hero!
    s.hero(foe1).at(arena_east(450)).set_pools(100, 100).hold();
    s.hero(foe1).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(foe1, 0);
    let ill1 = s.illusion(foe1, 1);
    s.unit(ill0).hold();
    s.unit(ill1).hold();
    s.hero(sky).refresh_hero(true, true);
    s.hero(sky)
        .cast_on(Ab::MYSTIC_FLARE, arena_east(450))
        .until_cast();
    s.advance(500.ms());
    s.observe(ill0).alive.assert_false();
    s.observe(ill1).alive.assert_false();
}

#[test]
fn mystic_flare_and_concussive_shot_vs_bkb_probe() {
    // Probes Dota 7.42a BKB (60% MR, debuff immunity) vs Mystic Flare ground AoE and Concussive Shot!
    let (mut s, [sky, foe_bkb, foe_splash]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(18)
            .skills(&[(Ab::CONCUSSIVE_SHOT, 4), (Ab::MYSTIC_FLARE, 3)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(25)
            .items([ItemId::HEART, ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(500) // 100u from foe_bkb -> Concussive Shot primary targets Lion, splashes foe_bkb!
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(foe_bkb)
        .use_item(item("item_black_king_bar"))
        .until_cast();

    // 1. Mystic Flare cast on BKB foe_bkb (move foe_splash away first so solo!):
    s.hero(foe_splash).at(arena_east(1200)).hold();
    let m_mf = s.checkpoint();
    s.hero(sky)
        .cast_on(Ab::MYSTIC_FLARE, arena_east(400))
        .until_cast();
    s.advance(2.35.s());
    // Dota 7.42a BKB grants 60% MR (not immunity to AoE ground damage): ~400 dmg in both engines!
    s.observe_damage_since(m_mf, foe_bkb)
        .by(Ab::MYSTIC_FLARE)
        .assert_in(Interval::data(
            "Mystic Flare deals 40% Magical through BKB (~400)",
            360..=440,
        ));

    // 2. Concussive Shot hits visible Lion next to BKB Pudge (100u): splash deals 40% Magical (~82) to BKB Pudge!
    s.hero(foe_splash).at(arena_east(500)).hold();
    let m_cs = s.checkpoint();
    s.hero(sky).cast(Ab::CONCUSSIVE_SHOT).until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m_cs, foe_splash)
        .by(Ab::CONCUSSIVE_SHOT)
        .assert_in(Interval::data(
            "Control: Concussive Shot hits non-BKB Lion",
            200..=240,
        ));
    s.observe_damage_since(m_cs, foe_bkb)
        .by(Ab::CONCUSSIVE_SHOT)
        .assert_in(Interval::data(
            "Concussive Shot splash deals 40% Magical through BKB (~82)",
            74..=92,
        ));
}

#[test]
#[ignore = "pv3 RED: the Scepter's second Mystic Flare is cast at a hero inside the first (live twice the blows; dotaoss once)"]
fn mystic_flare_of_the_scepter_strikes_two_heroes_standing_in_the_first_flare_twice() {
    // Live: heroes 100 apart both stand in both flares and take 40 half pulses each, as much as
    // one hero alone takes from a whole flare.
    let (mut s, [mage, axe, pudge]) = TestServer::arena([
        quiet(
            Seat::rad(HeroId::SKYWRATH_MAGE)
                .level(20)
                .learn(Ab::MYSTIC_FLARE, 3)
                .scepter(),
        ),
        sturdy(HeroId::AXE, 500).item(ItemId::HEART),
        sturdy(HeroId::PUDGE, 1500).item(ItemId::HEART),
    ])
    .build();
    let alone = s.checkpoint();
    s.hero(mage)
        .cast_on(Ab::MYSTIC_FLARE, arena_east(500))
        .until_cast();
    s.advance(2.5.s());
    let whole = s
        .observe_damage_since(alone, axe)
        .by(Ab::MYSTIC_FLARE)
        .total()
        .value();

    s.hero(pudge).at(arena_east(600)).hold();
    s.hero(axe).set_pools(100, 100);
    s.hero(mage).refresh_hero(true, true);
    s.advance(100.ms());
    let together = s.checkpoint();
    s.hero(mage)
        .cast_on(Ab::MYSTIC_FLARE, arena_east(500))
        .until_cast();
    s.advance(2.5.s());
    // Half a point of rounding on each of 40 blows.
    s.observe_damage_since(together, axe)
        .by(Ab::MYSTIC_FLARE)
        .assert_in(Interval::data(
            "two flares, each split between two heroes",
            whole - 20..=whole + 20,
        ));
}

#[test]
fn mystic_flare_does_not_hurt_a_creep_hero() {
    // Live, and by the tooltip: a lone Golem, Spirit Bear or Familiar takes nothing.
    let (mut s, [mage, warlock]) = TestServer::arena([
        quiet(
            Seat::rad(HeroId::SKYWRATH_MAGE)
                .level(20)
                .learn(Ab::MYSTIC_FLARE, 3),
        ),
        quiet(
            Seat::dire(HeroId::WARLOCK)
                .east(1500)
                .level(20)
                .learn(Ab::CHAOTIC_OFFERING, 1),
        ),
    ])
    .build();
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(1100))
        .until_cast();
    s.advance(1500.ms());
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.unit(golem).at(arena_east(500)).hold();
    s.advance(100.ms());

    let cast = s.checkpoint();
    s.hero(mage)
        .cast_on(Ab::MYSTIC_FLARE, arena_east(500))
        .until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(cast, golem)
        .by(Ab::MYSTIC_FLARE)
        .assert_eq(0);

    // Control: a real enemy hero standing in the same flare takes full damage while the golem still takes none.
    s.hero(warlock).at(arena_east(500)).hold();
    s.hero(mage).refresh_hero(true, true);
    s.advance(100.ms());
    let second = s.checkpoint();
    s.hero(mage)
        .cast_on(Ab::MYSTIC_FLARE, arena_east(500))
        .until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(second, warlock)
        .by(Ab::MYSTIC_FLARE)
        .assert_gt(0);
    s.observe_damage_since(second, golem)
        .by(Ab::MYSTIC_FLARE)
        .assert_eq(0);
}
