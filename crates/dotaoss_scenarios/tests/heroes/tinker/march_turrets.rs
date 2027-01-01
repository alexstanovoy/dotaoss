//! Section C: W — March of the Machines (`tinker_march_of_the_machines`) &
//! E — Deploy Turrets (`tinker_deploy_turrets`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{fx, tinker_passive_vs};

#[test]
fn march_of_the_machines_rank_sweep_mana_cd_damage_l10r_duration_and_scepter_repair_bots() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 100 / 120 / 140 / 160, CD = 35 / 33 / 31 / 29s, duration = 6s (+1s L10R TalentSlot::of::<1>()),
    // damage = 13 / 22 / 31 / 40 Magical per bot, Scepter Repair Bots = 45 HP/s for 4s!
    for (rank, mana_cost, cd_s) in [(1u8, 100, 35u64), (2, 120, 33), (3, 140, 31), (4, 160, 29)] {
        let (mut s, [tinker, sven]) =
            tinker_passive_vs(7, &[(Ab::MARCH_OF_THE_MACHINES, rank)], HeroId::SVEN, 220);
        s.hero(tinker).set_vitals(None, Some(300));
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(tinker)
            .cast_on(Ab::MARCH_OF_THE_MACHINES, arena_east(220))
            .until_cast();
        s.observe(tinker).mana.assert_in(Interval::data(
            "March rank mana cost",
            (300 - mana_cost - 2)..=(300 - mana_cost + 4),
        ));
        s.observe(tinker)
            .ability(Ab::MARCH_OF_THE_MACHINES)
            .cooldown
            .assert_in(Interval::data(
                "March rank CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.advance(6.5.s());
        // Enemy standing in the March path takes Magical bot damage across the wave!
        s.observe_damage_since(m, sven)
            .by_ability(Ab::MARCH_OF_THE_MACHINES)
            .assert_in(Interval::data("March bots damage Sven in path", 15..=2200));
    }

    // Scepter Repair Bots (45 HP/s HoT for 4s on Tinker + L10R +1s March duration)!
    let (mut s2, [tinker2, _sven2]) =
        tinker_passive_vs(10, &[(Ab::MARCH_OF_THE_MACHINES, 4)], HeroId::SVEN, 400);
    s2.hero(tinker2)
        .scepter()
        .talent(TalentSlot::of::<1>())
        .item(ItemId::HEART);
    s2.advance(100.ms());
    s2.hero(tinker2).set_vitals(Some(400), None);
    s2.hero(tinker2)
        .cast_on(Ab::MARCH_OF_THE_MACHINES, arena_east(200))
        .until_cast();
    s2.advance(3.5.s());
    s2.observe(tinker2)
        .has_effect(Ef::TINKER_REPAIR_BOTS)
        .assert_true();
    // 45 HP/s * ~3s = ~135+ HP healed on top of base/Heart regen (starts at 400 -> > 550 HP)!
    s2.observe(tinker2).hp.assert_in(Interval::data(
        "Scepter Repair Bots heals Tinker (~45 HP/s + Heart)",
        520..=950,
    ));
}

#[test]
fn deploy_turrets_rank_sweep_mana_cd_drop_dmg_knockback_self_push_talents_and_invis_sight() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 100 / 120 / 140 / 160, CD = 24 / 22 / 20 / 18s, drop_delay = 0.5s,
    // drop_damage = 40 / 80 / 120 / 160 Magical, missile_damage = 20 / 40 / 60 / 80 Magical (+45 L20R TalentSlot::of::<5>()),
    // self-push = 400 (+100 L15R TalentSlot::of::<3>() -> 500), enemy knockback = 100!
    for (rank, mana_cost, cd_s, drop_raw) in [
        (1u8, 100, 24u64, 40),
        (2, 120, 22, 80),
        (3, 140, 20, 120),
        (4, 160, 18, 160),
    ] {
        let (mut s, [tinker, sven]) =
            tinker_passive_vs(7, &[(Ab::DEPLOY_TURRETS, rank)], HeroId::SVEN, 180);
        s.hero(tinker).set_vitals(None, Some(300));
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(tinker)
            .cast_on(Ab::DEPLOY_TURRETS, arena_east(100))
            .until_cast();
        s.observe(tinker).mana.assert_in(Interval::data(
            "Deploy Turrets rank mana cost",
            (300 - mana_cost - 2)..=(300 - mana_cost + 4),
        ));
        s.observe(tinker)
            .ability(Ab::DEPLOY_TURRETS)
            .cooldown
            .assert_in(Interval::data(
                "Deploy Turrets rank CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        // Before 0.5s drop_delay (at 0.25s): 0 damage, Tinker still at ARENA_WEST!
        s.advance(0.25.s());
        s.observe_damage_since(m, sven)
            .by_ability(Ab::DEPLOY_TURRETS)
            .assert_eq(0);
        s.observe(tinker).pos.assert_eq(ARENA_WEST);

        // After 0.5s drop_delay + knockback (at 0.9s): Tinker self-pushed ~400u west, Sven knocked back east + took drop_damage!
        s.advance(0.65.s());
        s.observe(tinker).pos.assert_within(
            arena_east(-400),
            Interval::data(
                "Deploy Turrets self-pushes Tinker 400u west",
                fx(0)..=fx(70),
            ),
        );
        s.observe(sven).pos.assert_outside(arena_east(180), fx(60));
        // All 9 missiles (3 turrets x 3 shots over 4.5s) have landed by 6.5s in both engines; each
        // damage event rounds up on L1 Sven (27% MR): ceil(0.73 * drop) + 9 * ceil(0.73 * missile).
        // When the first missile lands is pinned by `deploy_turrets_first_missile_waits_after_the_drop`.
        s.advance(5.6.s());
        let ceil73 = |raw: i32| (raw * 73 + 99) / 100;
        s.observe_damage_since(m, sven)
            .by_ability(Ab::DEPLOY_TURRETS)
            .assert_eq(ceil73(drop_raw) + 9 * ceil73(drop_raw / 2));
    }

    // 2. L15R TalentSlot::of::<3>() (+100 self-push -> 500u) + L20R TalentSlot::of::<5>() (+45 missile dmg -> 125 raw)
    //    + Scepter (faster interval 1.2s + 20% longer target range)
    //    + turrets ignore invisible Nyx Vendetta until revealed with Dust!
    let (mut s2, [tinker2, nyx]) = TestServer::arena([
        Seat::rad(HeroId::TINKER)
            .level(20)
            .learn(Ab::DEPLOY_TURRETS, 4)
            .scepter()
            .item("item_dust"),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .east(450)
            .level(6)
            .learn(Ab::VENDETTA, 1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s2.hero(tinker2)
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<5>());
    s2.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s2.advance(150.ms());

    // Drop turrets at east(60): Tinker pushed ~500u west (L15R!), invisible Nyx at east(450) takes 0 missile dmg!
    let m_inv = s2.checkpoint();
    s2.hero(tinker2)
        .cast_on(Ab::DEPLOY_TURRETS, arena_east(60))
        .until_cast();
    s2.advance(1.8.s());
    s2.observe(tinker2).pos.assert_within(
        arena_east(-500),
        Interval::data("L15R +100 self-push moves Tinker 500u west", fx(0)..=fx(75)),
    );
    s2.observe_damage_since(m_inv, nyx)
        .by_ability(Ab::DEPLOY_TURRETS)
        .assert_eq(0);
    // What the turrets do once Dust reveals Nyx is pinned by
    // `deploy_turrets_first_volley_on_a_revealed_target_keeps_the_spawn_interval`.
}

#[test]
fn deploy_turrets_first_missile_waits_after_the_drop() {
    // Live Dota 7029: the 0.5s drop deals 160 (117 on L1 Sven) and the turrets' first missile only
    // lands 1.5..2.0s after the cast, i.e. 1.0..1.5s after the drop (timeline at 0.5s steps: 117, 117,
    // 117, 176, 235, ...), so at 0.9s Sven has taken the drop alone. dotaoss shoots on landing
    // (176 = drop + 1 missile by 0.9s).
    let (mut s, [tinker, sven]) =
        tinker_passive_vs(7, &[(Ab::DEPLOY_TURRETS, 4)], HeroId::SVEN, 180);
    s.hero(tinker).set_vitals(None, Some(300));
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(tinker)
        .cast_on(Ab::DEPLOY_TURRETS, arena_east(100))
        .until_cast();
    // Control: nothing lands before the 0.5s drop delay in both engines.
    s.advance(0.25.s());
    s.observe_damage_since(m, sven)
        .by_ability(Ab::DEPLOY_TURRETS)
        .assert_eq(0);
    s.advance(0.65.s());
    s.observe_damage_since(m, sven)
        .by_ability(Ab::DEPLOY_TURRETS)
        .assert_eq(117); // ceil(0.73 * 160): the drop alone
    // Control: all 9 missiles land by 6.5s in both engines: 117 + 9 * ceil(0.73 * 80) = 648.
    s.advance(5.6.s());
    s.observe_damage_since(m, sven)
        .by_ability(Ab::DEPLOY_TURRETS)
        .assert_eq(648);
}

#[test]
fn deploy_turrets_first_volley_on_a_revealed_target_keeps_the_spawn_interval() {
    // Live Dota 7029 (L20R Scepter turrets, 125 raw -> 89 per missile on L6 Nyx): the turrets' timer
    // keeps running while Vendetta hides Nyx, so after Dust the first 3-missile volley lands ~1.0s
    // later and the next ~2.0..2.4s later (live timeline 0 until 0.8s, then 267 until 2.0s; the
    // second volley's arrival jitters by ~0.2s between runs, so the read sits mid-plateau at 1.5s).
    // dotaoss fires all 3 turrets on acquisition (267 by 0.4s) and all 3 again by 1.5s (534).
    let (mut s, [tinker, nyx]) = TestServer::arena([
        Seat::rad(HeroId::TINKER)
            .level(20)
            .learn(Ab::DEPLOY_TURRETS, 4)
            .scepter()
            .item("item_dust"),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .east(450)
            .level(6)
            .learn(Ab::VENDETTA, 1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(tinker)
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<5>());
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.advance(150.ms());
    let m = s.checkpoint();
    s.hero(tinker)
        .cast_on(Ab::DEPLOY_TURRETS, arena_east(60))
        .until_cast();
    s.advance(1.8.s());
    // Control: the turrets ignore invisible Nyx in both engines.
    s.observe_damage_since(m, nyx)
        .by_ability(Ab::DEPLOY_TURRETS)
        .assert_eq(0);
    s.hero(tinker)
        .at(arena_east(400))
        .use_item("item_dust")
        .until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m, nyx)
        .by_ability(Ab::DEPLOY_TURRETS)
        .assert_eq(267);
}

/// The Turrets take a Spirit Bear for a hero.
#[test]
#[ignore = "pv3 RED: the Turrets of Tinker pass a Spirit Bear by (live they fire at it)"]
fn turrets_fire_at_a_spirit_bear() {
    let (mut s, [tinker, druid]) = TestServer::arena([
        Seat::rad(HeroId::TINKER)
            .level(18)
            .learn(Ab::DEPLOY_TURRETS, 4),
        Seat::dire(HeroId::LONE_DRUID).level(7).offset(1200, 2200),
    ])
    .passive()
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(700)).hold();
    s.advance(200.ms());
    s.hero(tinker)
        .cast_on(Ab::DEPLOY_TURRETS, arena_east(250))
        .until_cast();
    s.advance(700.ms());
    let mark = s.checkpoint();
    s.advance(4.s());
    s.observe_damage_since(mark, bear).total().assert_gt(0);
}
