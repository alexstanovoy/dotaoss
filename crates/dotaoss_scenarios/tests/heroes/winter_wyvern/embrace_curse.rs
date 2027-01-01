//! Cold Embrace (including Shard) and Winter's Curse tests for Winter Wyvern.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, Inflictor, ItemId, TalentSlot, Team};
use dotaoss_scenarios::helpers::fountain;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::fx;

fn ww() -> Seat {
    Seat::rad(HeroId::WINTER_WYVERN)
}

fn lina_at(x: i32) -> Seat {
    Seat::dire(HeroId::LINA).east(x)
}

#[test]
fn cold_embrace_ranks_heal_l10r_phys_immune_magic_vulnerable_undispellable_tp_and_shard() {
    // Cold Embrace R1..R4: mana 50/60/70/80, CD 24/21/18/15s (Shard -4s -> 11s), duration 4s,
    // heal 32/40/48/56 (+15 L10R TalentSlot::of::<1>() -> 71) + 1.5/2.5/3.5/4.5% max_hp/s over 4s.
    // On L10 WW (max_hp = 200+20*(22+22.5)=1080):
    //   R1 (32 + 1.5%*1080 = 48.2/s -> 4s = 192.8); R4+L10R (71 + 4.5%*1080 = 119.6/s -> 4s = 478.4).
    // Stuns ally (cancels ally TP Scroll), 100% Physical immune, takes full Magical damage (Dagon 1),
    // undispellable even by Strong Dispel, pierces ally BKB, Shard grants +60% base dmg for 6s on end!
    let (mut s, [hero, ally, foe]) = TestServer::arena([
        ww().level(10),
        Seat::rad(HeroId::LINA).east(-150).items([
            "item_tpscroll",
            "item_black_king_bar",
            "item_vitality_booster",
        ]),
        lina_at(300).items(["item_dagon", "item_energy_booster"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // L10 WW: INT = 26 + 9*3.6 = 58.4 -> 58 -> max_mana = 75 + 12*58 = 771.
    for (mana, cd_ms) in [(50, 24_000u64), (60, 21_000), (70, 18_000), (80, 15_000)] {
        s.hero(hero)
            .learn(Ab::COLD_EMBRACE, 1)
            .refresh_hero(true, true);
        s.advance(100.ms());
        s.hero(hero).cast_on(Ab::COLD_EMBRACE, hero).until_cast();
        s.advance(100.ms());
        s.observe(hero)
            .ability(Ab::COLD_EMBRACE)
            .cooldown
            .assert_in(Interval::data(
                "Cold Embrace rank CD",
                Duration::from_millis(cd_ms - 500)..=Duration::from_millis(cd_ms + 100),
            ));
        s.observe(hero).mana.assert_in(Interval::data(
            "Cold Embrace mana spent from 771",
            (771 - mana - 3)..=(771 - mana + 3),
        ));
        s.advance(4.2.s());
    }

    // R4 + L10R (+15 heal/s) + Shard (-4s CD -> 11s, +60% base dmg buff on expiry):
    // L10 WW base dmg = 19.5 + 58 = 77.5 (77); +60% = 77 + 46.5 = 123..124!
    s.hero(hero)
        .talent(TalentSlot::of::<1>())
        .shard()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.set_hp(hero, 400);
    s.advance(50.ms());
    let hp0 = s.observe(hero).hp;
    s.hero(hero).cast_on(Ab::COLD_EMBRACE, hero).until_cast();
    s.advance(100.ms());
    s.observe(hero).stunned.assert_true();
    s.observe(hero)
        .ability(Ab::COLD_EMBRACE)
        .cooldown
        .assert_in(Interval::data(
            "Shard R4 Cold Embrace 11s CD",
            Duration::from_millis(10_500)..=Duration::from_millis(11_100),
        ));

    // Strong dispel does NOT end Cold Embrace.
    s.dispel(hero, true, true);
    s.advance(100.ms());
    s.observe(hero).has_effect(Ef::COLD_EMBRACE).assert_true();
    s.observe(hero).stunned.assert_true();

    // 100% Physical immunity (foe right-clicks during Cold Embrace deal 0 dmg), Magical Dagon 1 still damages (~283)!
    let mk_phys = s.checkpoint();
    s.hero(foe).attack(hero);
    s.advance(1.2.s());
    s.hero(foe).stop();
    s.observe_damage_since(mk_phys, hero).assert_eq(0);

    let mk_mag = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", hero).until_cast();
    s.advance(150.ms());
    // L10 WW MR ~0.293 -> 400 * 0.707 = 282.8.
    s.observe_damage_since(mk_mag, hero)
        .assert_in(Interval::data(
            "Cold Embrace still takes full Magical Dagon 1 (~283)",
            270..=296,
        ));

    // Wait out remaining Cold Embrace (~2.8s left) -> verify net heal + Shard +60% dmg buff!
    s.advance(2.9.s());
    s.observe(hero).has_effect(Ef::COLD_EMBRACE).assert_false();
    (s.observe(hero).hp - hp0).assert_in(Interval::data(
        "R4+L10R Cold Embrace net HP change (~478 heal + regen - ~283 Dagon)",
        175..=235,
    ));
    s.observe(hero).attack_damage.assert_in(Interval::data(
        "Shard Cold Embrace +60% base dmg buff (77 * 1.6 = 123)",
        121..=126,
    ));
    // Wait out 6s Shard buff expiry.
    s.advance(6.2.s());
    s.observe(hero).attack_damage.assert_eq(77);

    // Cold Embrace cancels ally's TP Scroll and pierces ally BKB!
    s.hero(hero).refresh_hero(true, true);
    s.hero(ally).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.hero(ally)
        .use_item_on("item_tpscroll", fountain(Team::Radiant));
    s.advance(400.ms());
    s.hero(hero).cast_on(Ab::COLD_EMBRACE, ally).until_cast();
    s.advance(100.ms());
    s.observe(ally).has_effect(Ef::COLD_EMBRACE).assert_true();
    s.observe(ally).stunned.assert_true();
    s.advance(3.2.s());
    s.observe(ally).pos.assert_within(
        arena_east(-150),
        Interval::data("Cold Embrace cancels BKB ally TP Scroll", fx(0)..=fx(32)),
    );
}

#[test]
fn winters_curse_ranks_mana_cd_bkb_primary_ghost_dispel_and_duration_scaling() {
    // Winter's Curse R1..R3: mana 150/200/250, CD 100/90/80s, radius 525.
    // Duration: base 2.0s + 1.5s/hero (cap 6.0s):
    //   0 nearby allies -> 2.0s (still cursed at 1.6s, ended at 2.3s);
    //   1 nearby enemy hero -> 3.5s (still cursed at 3.1s, ended at 3.8s);
    //   3 nearby enemy heroes -> capped at 6.0s (still cursed at 5.6s, ended at 6.3s)!
    // Pierces BKB on primary, dispels Ghost Scepter on primary, does NOT taunt BKB enemy ally!
    let (mut s, [hero, primary, e1, e2, e3]) = TestServer::arena([
        ww().level(18),
        lina_at(450).items([
            "item_black_king_bar",
            "item_ghost",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
        Seat::dire(HeroId::LINA).at(arena_offset(-350, 0)),
        Seat::dire(HeroId::LINA).at(arena_offset(-350, 150)),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(-350, -150))
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // L18 WW: INT = 26 + 17*3.6 = 87.2 -> 87 -> max_mana = 75 + 12*87 = 1119.
    // 1. R1 solo primary (with Ghost Scepter -> dispelled!): 150 mana, 100s CD, 2.0s duration.
    s.hero(hero)
        .learn(Ab::WINTERS_CURSE, 1)
        .refresh_hero(true, true);
    s.hero(primary).use_item("item_ghost").until_cast();
    s.advance(100.ms());
    s.observe(primary).ethereal.assert_true();

    s.hero(hero)
        .cast_on(Ab::WINTERS_CURSE, primary)
        .until_cast();
    s.advance(100.ms());
    s.observe(primary).ethereal.assert_false();
    s.observe(primary).stunned.assert_true();
    s.observe(hero)
        .ability(Ab::WINTERS_CURSE)
        .cooldown
        .assert_in(Interval::data(
            "R1 Winter's Curse 100s CD",
            Duration::from_millis(99_000)..=Duration::from_millis(100_100),
        ));
    s.observe(hero).mana.assert_in(Interval::data(
        "R1 Winter's Curse 150 mana from 1119",
        966..=972,
    ));
    s.advance(1.5.s());
    s.observe(primary).stunned.assert_true();
    s.advance(700.ms());
    s.observe(primary).stunned.assert_false();

    // 2. R2 + 1 enemy hero (e1 at 120u) + 1 BKB enemy hero (e3 at 120u, NOT taunted, does NOT extend!):
    //    200 mana, 90s CD, 2.0 + 1.5 = 3.5s duration; primary BKB still pierced!
    s.hero(hero)
        .learn(Ab::WINTERS_CURSE, 1)
        .refresh_hero(true, true);
    s.hero(primary).refresh_hero(true, true);
    s.hero(e1).at(arena_offset(570, 0)).stop();
    s.hero(e3).at(arena_offset(450, 140)).stop();
    s.advance(100.ms());
    s.hero(primary).use_item("item_black_king_bar").until_cast();
    s.hero(e3).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());

    s.hero(hero)
        .cast_on(Ab::WINTERS_CURSE, primary)
        .until_cast();
    s.advance(100.ms());
    s.observe(primary).stunned.assert_true();
    s.observe(e1)
        .has_effect(Ef::WINTERS_CURSE_TAUNT)
        .assert_true();
    s.observe(e3)
        .has_effect(Ef::WINTERS_CURSE_TAUNT)
        .assert_false();
    s.observe(hero)
        .ability(Ab::WINTERS_CURSE)
        .cooldown
        .assert_in(Interval::data(
            "R2 Winter's Curse 90s CD",
            Duration::from_millis(89_000)..=Duration::from_millis(90_100),
        ));
    s.observe(hero).mana.assert_in(Interval::data(
        "R2 Winter's Curse 200 mana from 1119",
        916..=922,
    ));
    s.advance(3.0.s());
    s.observe(primary).stunned.assert_true();
    s.advance(700.ms());
    s.observe(primary).stunned.assert_false();

    // 3. Wait out BKB on e3 (6s left), place all 3 non-BKB enemy heroes inside 525u -> capped at 6.0s (not 6.5s!),
    //    R3: 250 mana, 80s CD.
    s.advance(6.2.s());
    s.hero(hero)
        .learn(Ab::WINTERS_CURSE, 1)
        .refresh_hero(true, true);
    s.hero(primary).refresh_hero(true, true);
    s.hero(e2).at(arena_offset(330, 0)).stop();
    s.advance(100.ms());
    s.hero(hero)
        .cast_on(Ab::WINTERS_CURSE, primary)
        .until_cast();
    s.advance(100.ms());
    s.observe(hero)
        .ability(Ab::WINTERS_CURSE)
        .cooldown
        .assert_in(Interval::data(
            "R3 Winter's Curse 80s CD",
            Duration::from_millis(79_000)..=Duration::from_millis(80_100),
        ));
    s.observe(hero).mana.assert_in(Interval::data(
        "R3 Winter's Curse 250 mana from 1119",
        866..=872,
    ));
    s.advance(5.5.s());
    s.observe(primary).stunned.assert_true();
    s.advance(700.ms());
    s.observe(primary).stunned.assert_false();
}

#[test]
fn winters_curse_damage_reduction_2x2_matrix_probe() {
    // Probe the full 2x2 Winter's Curse damage matrix on live Dota 7029:
    //   (a) WW Dagon 1 on cursed PRIMARY -> full dmg (~286 on L1 Lina)
    //   (b) WW ally Dagon 1 on cursed PRIMARY -> 0 dmg (100% damage reduction)
    //   (c) WW Dagon 1 on TAUNTED enemy -> full dmg (~286 on L1 Lina)
    //   (d) WW ally Dagon 1 on TAUNTED enemy -> 0 dmg (100% damage reduction)
    let (mut s, [hero, ww_ally, primary, taunted]) = TestServer::arena([
        ww().level(6)
            .learn(Ab::WINTERS_CURSE, 1)
            .items(["item_dagon", "item_energy_booster"]),
        Seat::rad(HeroId::LINA)
            .at(arena_offset(0, 200))
            .items(["item_dagon", "item_energy_booster"]),
        lina_at(450).items(["item_vitality_booster", "item_vitality_booster"]),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(570, 0))
            .items(["item_vitality_booster", "item_vitality_booster"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(hero)
        .cast_on(Ab::WINTERS_CURSE, primary)
        .until_cast();
    s.advance(100.ms());
    s.observe(primary)
        .has_effect(Ef::WINTERS_CURSE_AURA)
        .assert_true();
    s.observe(taunted)
        .has_effect(Ef::WINTERS_CURSE_TAUNT)
        .assert_true();

    // (a) WW Dagon 1 on cursed primary -> ~286 dmg.
    let mk_a = s.checkpoint();
    s.hero(hero).use_item_on("item_dagon", primary).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(mk_a, primary)
        .assert_in(Interval::data(
            "WW deals full Dagon 1 dmg to cursed primary (~286)",
            278..=294,
        ));

    // (b) WW's ally Dagon 1 on cursed primary -> 0 dmg!
    let mk_b = s.checkpoint();
    s.hero(ww_ally)
        .use_item_on("item_dagon", primary)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(mk_b, primary).assert_eq(0);

    // (c) WW Dagon 1 on taunted enemy -> ~286 dmg.
    s.hero(hero).refresh_hero(true, true);
    let mk_c = s.checkpoint();
    s.hero(hero).use_item_on("item_dagon", taunted).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(mk_c, taunted)
        .assert_in(Interval::data(
            "WW deals full Dagon 1 dmg to taunted enemy (~286)",
            278..=294,
        ));

    // (d) WW's ally Dagon 1 on taunted enemy -> 0 dmg!
    s.hero(ww_ally).refresh_hero(true, true);
    let mk_d = s.checkpoint();
    s.hero(ww_ally)
        .use_item_on("item_dagon", taunted)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(mk_d, taunted).assert_eq(0);
}

#[test]
fn winters_curse_linkens_lotus_tp_cancel_l25r_and_primary_death_ends_taunt() {
    // 1. Linken's Sphere blocks Winter's Curse.
    // 2. Lotus Orb reflects Winter's Curse onto WW (freezing WW and taunting WW's ally!).
    // 3. Winter's Curse cancels TP Scroll on BOTH primary and taunted enemy ally.
    // 4. Primary dying mid-Curse immediately ends taunt on taunted allies!
    let (mut s, [hero, ww_ally, primary, taunted]) = TestServer::arena([
        ww().level(25)
            .learn(Ab::WINTERS_CURSE, 3)
            .talent(TalentSlot::of::<7>())
            .items(["item_dagon_5", "item_energy_booster"]),
        Seat::rad(HeroId::SVEN).at(arena_offset(-150, 0)),
        lina_at(450).items([
            "item_sphere",
            "item_lotus_orb",
            "item_tpscroll",
            "item_vitality_booster",
        ]),
        Seat::dire(HeroId::SVEN)
            .at(arena_offset(570, 0))
            .item("item_tpscroll"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Linken's blocks Winter's Curse.
    s.hero(hero)
        .cast_on(Ab::WINTERS_CURSE, primary)
        .until_cast();
    s.advance(200.ms());
    s.observe(primary)
        .has_effect(Ef::WINTERS_CURSE_AURA)
        .assert_false();

    // 2. Backpack Linken's; Lotus Orb reflects Winter's Curse onto WW (taunting ww_ally!).
    s.hero(primary).backpack("item_sphere", 0);
    s.hero(hero).refresh_hero(true, true);
    s.hero(primary)
        .use_item_on("item_lotus_orb", primary)
        .until_cast();
    s.advance(100.ms());
    s.hero(hero)
        .cast_on(Ab::WINTERS_CURSE, primary)
        .until_cast();
    s.advance(200.ms());
    s.observe(hero)
        .has_effect(Ef::WINTERS_CURSE_AURA)
        .assert_true();
    s.observe(ww_ally)
        .has_effect(Ef::WINTERS_CURSE_TAUNT)
        .assert_true();
    s.advance(6.2.s());

    // 3. TP Scroll cancel on both primary and taunted enemy ally.
    s.hero(hero).refresh_hero(true, true);
    s.hero(primary).refresh_hero(true, true);
    s.hero(taunted).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(primary)
        .use_item_on("item_tpscroll", fountain(Team::Dire));
    s.hero(taunted)
        .use_item_on("item_tpscroll", fountain(Team::Dire));
    s.advance(400.ms());
    s.hero(hero)
        .cast_on(Ab::WINTERS_CURSE, primary)
        .until_cast();
    s.advance(100.ms());
    s.observe(taunted)
        .has_effect(Ef::WINTERS_CURSE_TAUNT)
        .assert_true();

    // 4. Killing primary mid-curse with WW's Dagon 5 immediately ends taunt on `taunted`!
    s.set_hp(primary, 300);
    s.hero(hero)
        .use_item_on("item_dagon_5", primary)
        .until_cast();
    s.advance(200.ms());
    s.observe(primary).alive.assert_false();
    s.observe(taunted)
        .has_effect(Ef::WINTERS_CURSE_TAUNT)
        .assert_false();
    // Wait out 3s to confirm neither primary nor taunted completed TP (Dire fountain is ~11000u away).
    s.advance(3.0.s());
    s.observe(taunted).pos.assert_within(
        arena_east(570),
        Interval::data(
            "Winter's Curse taunt cancelled enemy ally TP Scroll",
            fx(0)..=fx(400),
        ),
    );
}

#[test]
fn winters_curse_duration_is_shortened_by_status_resistance() {
    // L30 Tiny + 2x Reaver = 201 STR -> 20.1% status resistance.
    // Solo R1 Winter's Curse (base 2.0s):
    //   In-test control passing in both engines: still stunned at t=1.2s.
    //   Live Dota 7029 shortens to 2.0 * (1 - 0.201) = 1.60s -> unstunned at t=1.8s!
    //   dotaoss marks WINTERS_CURSE_AURA `with_fixed_duration()` -> still stunned at t=1.8s!
    let (mut s, [hero, tiny]) = TestServer::arena([
        ww().level(6).learn(Ab::WINTERS_CURSE, 1),
        Seat::dire(HeroId::TINY)
            .east(450)
            .level(30)
            .items(["item_reaver", "item_reaver"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(hero).cast_on(Ab::WINTERS_CURSE, tiny).until_cast();
    s.advance(1.2.s());
    s.observe(tiny).stunned.assert_true();
    s.advance(600.ms());
    s.observe(tiny).stunned.assert_false();
}

/// The curse takes a Bulldoze off before it is laid, so of its status resistance only the 16 % of
/// Sange and Yasha counts: 2.0 s * 0.84, and 1.5 s for the ally in full.
#[test]
fn winters_curse_ignores_the_status_resistance_of_a_buff_it_dispels() {
    let (mut s, [hero, breaker, axe]) = TestServer::arena([
        ww().level(18).learn(Ab::WINTERS_CURSE, 3),
        Seat::dire(HeroId::SPIRIT_BREAKER)
            .east(350)
            .level(18)
            .learn(Ab::BULLDOZE, 4)
            .item("item_sange_and_yasha"),
        Seat::dire(HeroId::AXE).east(450).level(18),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(breaker).cast(Ab::BULLDOZE).until_cast();
    s.observe(breaker).has_effect(Ef::BULLDOZE).assert_true();

    s.hero(hero)
        .cast_on(Ab::WINTERS_CURSE, breaker)
        .until_effect(breaker, Ef::WINTERS_CURSE_AURA);
    s.observe(breaker).has_effect(Ef::BULLDOZE).assert_false();
    s.advance(3.0.s());
    s.observe(axe).taunted.assert_true();
    s.advance(400.ms());
    s.observe(axe).taunted.assert_false();
}

#[test]
fn cold_embrace_shard_damage_buff_is_undispellable() {
    // Cold Embrace Shard +60% base damage buff on expiry (77 -> 123 dmg) persists through Basic dispel!
    let (mut s, [hero, oracle]) = TestServer::arena([
        ww().level(10).learn(Ab::COLD_EMBRACE, 4).shard(),
        Seat::dire(HeroId::ORACLE)
            .east(400)
            .level(7)
            .learn(Ab::FORTUNES_END, 4),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(hero).cast_on(Ab::COLD_EMBRACE, hero).until_cast();
    s.advance(4.2.s());
    s.observe(hero).attack_damage.assert_in(Interval::data(
        "Shard Cold Embrace +60% base dmg buff (123)",
        121..=126,
    ));
    s.hero(oracle).cast_on(Ab::FORTUNES_END, hero).until_cast();
    s.advance(800.ms());
    s.observe(hero).attack_damage.assert_in(Interval::data(
        "Shard Cold Embrace +60% buff persists through Basic dispel (123)",
        121..=126,
    ));
}

#[test]
fn winters_curse_taunt_ends_early_when_ally_leaves_radius_or_cursed_dies() {
    let (mut s, [hero, primary, taunted]) = TestServer::arena([
        ww().level(18)
            .learn(Ab::WINTERS_CURSE, 3)
            .items(["item_dagon_5", "item_energy_booster"]),
        lina_at(450).item("item_vitality_booster"),
        Seat::dire(HeroId::SVEN).at(arena_offset(570, 0)),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Moving the taunted ally out of the 525u curse radius ends its taunt early while the
    //    primary curse aura continues running.
    s.hero(hero)
        .cast_on(Ab::WINTERS_CURSE, primary)
        .until_cast();
    s.advance(200.ms());
    s.observe(primary)
        .has_effect(Ef::WINTERS_CURSE_AURA)
        .assert_true();
    s.observe(taunted)
        .has_effect(Ef::WINTERS_CURSE_TAUNT)
        .assert_true();

    s.hero(taunted).at(arena_east(1200));
    s.advance(200.ms());
    s.observe(primary)
        .has_effect(Ef::WINTERS_CURSE_AURA)
        .assert_true();
    s.observe(taunted)
        .has_effect(Ef::WINTERS_CURSE_TAUNT)
        .assert_false();

    // 2. Killing the cursed primary mid-curse ends the taunt immediately on a taunted ally.
    s.advance(4.0.s());
    s.hero(hero).refresh_hero(true, true);
    s.hero(primary).at(arena_east(450)).set_pools(100, 100);
    s.hero(taunted).at(arena_east(570));
    s.advance(100.ms());

    s.hero(hero)
        .cast_on(Ab::WINTERS_CURSE, primary)
        .until_cast();
    s.advance(200.ms());
    s.observe(taunted)
        .has_effect(Ef::WINTERS_CURSE_TAUNT)
        .assert_true();

    s.set_hp(primary, 100);
    s.hero(hero)
        .use_item_on("item_dagon_5", primary)
        .until_cast();
    s.advance(200.ms());
    s.observe(primary).alive.assert_false();
    s.observe(taunted)
        .has_effect(Ef::WINTERS_CURSE_TAUNT)
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: Cold Embrace heals by the health it was cast on"]
fn cold_embrace_heals_by_the_max_health_its_ally_has_at_each_beat() {
    let (mut s, [wyvern, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::WINTER_WYVERN)
            .level(7)
            .learn(Ab::COLD_EMBRACE, 4),
        Seat::rad(HeroId::AXE).level(10).east(300),
        Seat::dire(HeroId::SVEN).east(1500),
    ])
    .passive()
    .build();
    s.set_hp(ally, 100);
    s.hero(wyvern).cast_on(Ab::COLD_EMBRACE, ally).until_cast();
    s.advance(1.0.s());
    s.hero(ally).item(ItemId::HEART);
    s.advance(100.ms());
    let max_hp = s.view(ally).max_hp;
    let armed = s.checkpoint();
    s.advance(1.0.s());
    let beat = f64::from(56) / 4.0 + f64::from(max_hp) * 0.045 / 4.0;
    let healed = s.healed_on(wyvern, ally, armed);
    Interval::data(
        "four beats of a quarter of 56 and 4.5% of the max health with the Heart",
        (4.0 * beat) as i32 - 4..=(4.0 * beat) as i32 + 1,
    )
    .assert_contains(healed, "healed after the Heart");
}

#[test]
#[ignore = "pv3 RED: a Spirit Bear prolongs the curse as a creep"]
fn winters_curse_lasts_a_heros_time_longer_for_a_spirit_bear() {
    let bear_ability = dotaoss_core::ABILITIES
        .iter()
        .find(|ability| ability.key == "lone_druid_spirit_bear")
        .map(|ability| ability.id)
        .unwrap();
    let (mut s, [wyvern, cursed, druid]) = TestServer::arena([
        Seat::rad(HeroId::WINTER_WYVERN)
            .level(6)
            .learn(Ab::WINTERS_CURSE, 1),
        Seat::dire(HeroId::SVEN)
            .east(500)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LONE_DRUID)
            .level(7)
            .max_abilities()
            .offset(900, 900),
    ])
    .passive()
    .build();
    s.hero(druid).cast(bear_ability).until_cast();
    let bear = s.wait_spawn(druid, "Spirit Bear", |unit| {
        unit.summoned_by == Some(Inflictor::Ability(bear_ability))
    });
    s.unit(bear).at(arena_east(700)).hold();
    s.advance(300.ms());
    s.hero(wyvern)
        .cast_on(Ab::WINTERS_CURSE, cursed)
        .until_cast();
    s.advance(100.ms());
    s.observe(bear)
        .has_effect(Ef::WINTERS_CURSE_TAUNT)
        .assert_true();
    assert_eq!(
        s.view(cursed).effect_duration(Ef::WINTERS_CURSE_AURA),
        Some(3.5.s()),
        "two seconds and one and a half for the bear"
    );
}
