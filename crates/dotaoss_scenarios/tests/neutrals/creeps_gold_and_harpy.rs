//! Parity tests for Mud Golem (`mud_golem_hurl_big_boulder`, shared by
//! `npc_dota_neutral_mud_golem_gold` and `npc_dota_neutral_mud_golem`) and Harpy Scout
//! (`npc_dota_neutral_harpy_scout`) against live Dota 7.42a (`build 7029`).

use dotaoss_core::{NeutralAbility, NeutralKind};
use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, fixed};

#[test]
fn mud_golem_hurl_big_boulder_damage_radius_and_stun_duration() {
    // Hurl Big Boulder (Ability1 of both `npc_dota_neutral_mud_golem_gold` and `npc_dota_neutral_mud_golem`):
    // 75 Physical damage, 175 radius, 2.0s stun, 15s CD, 1.0s cast point.
    // Use ranged L1 Lina (3.5 armor -> 0.82645x -> 75 * 0.82645 = 61.98 -> 62) to avoid melee
    // innate damage block randomness.
    let (mut s, [hero, foe_in, foe_out]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::LINA)
            .east(400)
            .items(["item_vitality_booster", "item_vitality_booster"]),
        Seat::dire(HeroId::LINA)
            .offset(400, 320)
            .items(["item_vitality_booster", "item_vitality_booster"]),
    ])
    .passive()
    .build();

    let mg = s.spawn_demo_neutral_at(hero, NeutralKind::MudGolem, arena_east(100));
    s.advance(100.ms());
    s.hero(hero)
        .use_item_on("item_helm_of_the_dominator", mg)
        .until_cast();
    s.advance(200.ms());

    let mark = s.checkpoint();
    s.unit(mg)
        .cast_on(NeutralAbility::HurlBigBoulder.id(), arena_east(400))
        .until_damage_on(foe_in);
    s.observe(foe_in).stunned.assert_true();
    s.observe(foe_out).stunned.assert_false();
    s.observe_damage_since(mark, foe_in)
        .by_ability(NeutralAbility::HurlBigBoulder.id())
        .assert_in(Interval::data("75 Physical * 0.82645 = 62.0", 61..=63));
    s.observe_damage_since(mark, foe_out)
        .by_ability(NeutralAbility::HurlBigBoulder.id())
        .assert_eq(0);
    s.advance(1.5.s());
    s.observe(foe_in).stunned.assert_true();
    s.advance(800.ms());
    s.observe(foe_in).stunned.assert_false();
}

#[test]
fn mud_golem_hurl_big_boulder_vs_bkb() {
    // Ranged L1 Lina (3.5 armor -> 0.82645x -> 62 Physical): BKB blocks the stun while letting
    // the Physical damage through.
    let (mut s, [hero, foe_plain, foe_bkb]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::LINA)
            .offset(400, -40)
            .items(["item_vitality_booster", "item_vitality_booster"]),
        Seat::dire(HeroId::LINA).offset(400, 40).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_black_king_bar",
        ]),
    ])
    .passive()
    .build();

    let mg = s.spawn_demo_neutral_at(hero, NeutralKind::MudGolem, arena_east(100));
    s.advance(100.ms());
    s.hero(hero)
        .use_item_on("item_helm_of_the_dominator", mg)
        .until_cast();
    s.advance(200.ms());
    s.hero(foe_bkb).use_item("item_black_king_bar").until_cast();

    let mark = s.checkpoint();
    s.unit(mg)
        .cast_on(NeutralAbility::HurlBigBoulder.id(), arena_east(400))
        .until_damage_on(foe_plain);
    // Control: non-BKB Lina is stunned and takes 75 Physical * 0.82645 = 62.
    s.observe(foe_plain).stunned.assert_true();
    s.observe_damage_since(mark, foe_plain)
        .by_ability(NeutralAbility::HurlBigBoulder.id())
        .assert_in(Interval::data("75 Physical * 0.82645 = 62.0", 61..=63));
    // BKB blocks the stun while Physical damage still lands.
    s.observe(foe_bkb).stunned.assert_false();
    s.observe_damage_since(mark, foe_bkb)
        .by_ability(NeutralAbility::HurlBigBoulder.id())
        .assert_in(Interval::data("Physical damage on BKB Lina: 62.0", 61..=63));
}

#[test]
fn harpy_scout_base_stats_and_piercing_damage_against_hero_and_creep() {
    // Harpy Scout: 400 HP, 200 mana, 1 armor, 280 MS, 28..34 dmg (avg 31),
    // creep_piercing: 50% vs Hero armor, 150% vs Basic creep armor.
    // Dominated with Helm of the Dominator (+25 bonus dmg -> 53..59 dmg):
    //   - vs L1 Lina (3.5 armor -> 0.82645x * 0.50 piercing) = 21.9..24.4 -> 21..=26.
    //   - vs Dire melee creep (2 armor -> 0.89286x * 1.50 piercing) = 71.0..79.0 -> 70..=81.
    let (mut s, [hero, foe_hero]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::LINA)
            .east(320)
            .items(["item_vitality_booster", "item_vitality_booster"]),
    ])
    .passive()
    .build();

    let hs = s.spawn_demo_neutral_at(hero, NeutralKind::HarpyScout, arena_east(120));
    let dire_creep = s.spawn_demo_melee_creep(foe_hero, Team::Dire, arena_offset(120, 200));
    s.advance(100.ms());

    s.observe(hs).max_hp.assert_eq(400);
    s.observe(hs).max_mana.assert_eq(200);
    s.observe(hs).armor.assert_eq(fixed!(1));
    s.observe(hs).move_speed.assert_eq(fixed!(280));
    s.observe(hs)
        .attack_damage
        .assert_in(Interval::data("Harpy Scout 28..34 avg 31", 28..=34));

    s.hero(hero)
        .use_item_on("item_helm_of_the_dominator", hs)
        .until_cast();
    s.advance(200.ms());

    let mh = s.checkpoint();
    s.unit(hs).attack(foe_hero).until_damage_on(foe_hero);
    s.observe_damage_since(mh, foe_hero)
        .by_attack()
        .assert_in(Interval::data(
            "Dominated Harpy Scout Piercing 50% vs Hero: (53..59) * 0.82645 * 0.50",
            21..=26,
        ));

    let mc = s.checkpoint();
    s.unit(hs).attack(dire_creep).until_damage_on(dire_creep);
    s.observe_damage_since(mc, dire_creep)
        .by_attack()
        .assert_in(Interval::data(
            "Dominated Harpy Scout Piercing 150% vs Creep: (53..59) * 0.89286 * 1.50",
            70..=81,
        ));
}

#[test]
#[ignore = "pv3 RED: Harpy Scout Take Off starts its 10s cooldown on toggle ON instead of toggle OFF (live 7029 ability_cd=0 at +0.3s, dotaoss ability_cd=9.70s)"]
fn harpy_scout_take_off_activates_immediately_without_cooldown() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();

    let hs = s.spawn_demo_neutral_at(hero, NeutralKind::HarpyScout, arena_east(120));
    s.advance(100.ms());
    s.hero(hero)
        .use_item_on("item_helm_of_the_dominator", hs)
        .until_cast();
    s.advance(200.ms());

    // Control: before toggling Take Off, Harpy Scout is not disarmed and has 0s cooldown.
    s.observe(hs).disarmed.assert_false();
    s.observe(hs)
        .ability(NeutralAbility::TakeOff.id())
        .cooldown
        .assert_eq(0.s());

    // Subject: toggling Take Off ON activates immediately with 0s cooldown on live 7029.
    s.unit(hs).cast(NeutralAbility::TakeOff.id());
    s.advance(300.ms());
    s.observe(hs).disarmed.assert_true();
    s.observe(hs)
        .ability(NeutralAbility::TakeOff.id())
        .cooldown
        .assert_eq(0.s());
}

#[test]
#[ignore = "pv3 RED: Harpy Scout Take Off toggle OFF is blocked by the toggle-on cooldown (live 7029 disarmed=false and ability_cd=9.70s after toggle OFF, dotaoss disarmed=true and ability_cd=7.87s)"]
fn harpy_scout_take_off_lands_and_starts_ten_second_cooldown_on_toggle_off() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();

    let hs = s.spawn_demo_neutral_at(hero, NeutralKind::HarpyScout, arena_east(120));
    s.advance(100.ms());
    s.hero(hero)
        .use_item_on("item_helm_of_the_dominator", hs)
        .until_cast();
    s.advance(200.ms());

    s.unit(hs).cast(NeutralAbility::TakeOff.id());
    s.advance(1.8.s());
    // Control: Harpy Scout is flying (disarmed) in both engines by 1.8s.
    s.observe(hs).disarmed.assert_true();

    // Subject: toggling Take Off OFF immediately lands (not blocked by a toggle-on CD)
    // and starts the 10s cooldown on toggle OFF.
    s.unit(hs)
        .try_cast(NeutralAbility::TakeOff.id())
        .allow_rejected();
    s.advance(300.ms());
    s.observe(hs).disarmed.assert_false();
    s.observe(hs)
        .ability(NeutralAbility::TakeOff.id())
        .cooldown
        .assert_in(Interval::data(
            "10s CD starts on toggle OFF",
            9.4.s()..=10.s(),
        ));
}

#[test]
fn harpy_scout_take_off_survives_stun_and_cancels_at_zero_mana() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();

    let hs = s.spawn_demo_neutral_at(hero, NeutralKind::HarpyScout, arena_east(120));
    s.advance(100.ms());
    s.hero(hero)
        .use_item_on("item_helm_of_the_dominator", hs)
        .until_cast();
    s.advance(200.ms());

    s.unit(hs).cast(NeutralAbility::TakeOff.id());
    s.advance(1.8.s());
    s.observe(hs).disarmed.assert_true();

    // Stun does not cancel Take Off.
    s.hero(foe)
        .control(hs, dotaoss_proto::ControlKind::Stun, 500.ms());
    s.advance(300.ms());
    s.observe(hs).disarmed.assert_true();
    s.advance(400.ms());

    // Draining mana to 0 automatically turns Take Off off.
    s.unit(hs).set_vitals(None, Some(1));
    s.advance(1.2.s());
    s.observe(hs).disarmed.assert_false();
}
