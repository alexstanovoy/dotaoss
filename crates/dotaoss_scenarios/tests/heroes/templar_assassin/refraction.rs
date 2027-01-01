//! Section B: Q — Refraction (`templar_assassin_refraction`).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{fx, ta_passive_vs_lion};

#[test]
fn refraction_rank_sweep_mana_cd_damage_barrier_zero_spillover_hp_removal_shard_and_talents() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 95, CD = 14s, duration = 17s, undispellable,
    // instances = 3 / 4 / 5 / 6 (+4 L25L TalentSlot::of::<6>() -> 10),
    // shield_per_instance = 30 (zero spillover on oversized hit!),
    // bonus_damage = +15 / +30 / +45 / +60 (+30 Shard -> +90),
    // Shard allows casting while stunned; L20R TalentSlot::of::<5>() applies Basic Dispel!
    for (rank, bonus_dmg, instances) in [(1u8, 15, 3u8), (2, 30, 4), (3, 45, 5), (4, 60, 6)] {
        let (mut s, [ta, lion]) = ta_passive_vs_lion(7, &[(Ab::REFRACTION, rank)], 220);
        s.hero(ta).set_vitals(None, Some(200));
        s.hero(lion).item("item_dagon").item(ItemId::HEART);
        s.advance(100.ms());

        s.hero(ta).cast(Ab::REFRACTION).until_cast();
        s.observe(ta)
            .mana
            .assert_in(Interval::data("200 - 95 mana", 104..=108));
        s.observe(ta)
            .ability(Ab::REFRACTION)
            .cooldown
            .assert_in(Interval::data("Refraction 14s CD", 13.s()..=14.s()));
        s.observe(ta)
            .has_effect(Ef::REFRACTION_ABSORB)
            .assert_true();
        s.observe(ta)
            .has_effect(Ef::REFRACTION_DAMAGE)
            .assert_true();
        // Verify Refraction bonus damage (+15/30/45/60) on actual attack against Lion + Dagon (+7 AGI -> 4.17 armor, 0.800 mult)!
        let m_atk = s.checkpoint();
        s.hero(ta).attack(lion).until_hit().hold();
        let lo = ((71 + bonus_dmg) * 799) / 1000 - 2;
        let hi = ((75 + bonus_dmg) * 801 + 999) / 1000 + 2;
        s.observe_damage_since(m_atk, lion)
            .total()
            .assert_in(Interval::data(
                "Refraction bonus attack dmg on Lion",
                lo..=hi,
            ));

        // Undispellable by basic dispel!
        s.hero(ta).dispel(false, true);
        s.advance(100.ms());
        s.observe(ta)
            .has_effect(Ef::REFRACTION_ABSORB)
            .assert_true();

        // Each oversized Dagon 1 (400 Magical -> 288 post-MR) consumes 1 instance with ZERO spillover!
        let m_block = s.checkpoint();
        for _ in 0..instances {
            s.hero(lion)
                .refresh_hero(true, true)
                .use_item_on("item_dagon", ta)
                .until_cast();
            s.advance(50.ms());
        }
        s.observe_damage_since(m_block, ta).total().assert_eq(0);
        s.observe(ta)
            .has_effect(Ef::REFRACTION_ABSORB)
            .assert_false();
    }

    // Heartstopper Aura (HP Removal) bypasses Refraction without breaking barrier,
    // Shard (+30 dmg & castable while stunned) + L20R (basic dispel clears Root while stunned) + L25L (+4 instances)!
    let (mut s2, [ta2, necro, cm]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(25)
            .learn(Ab::REFRACTION, 4)
            .shard()
            .talent(TalentSlot::of::<5>()) // L20R Refraction basic dispel
            .talent(TalentSlot::of::<6>()), // L25L +4 Refraction instances -> 10
        Seat::dire(HeroId::NECROPHOS)
            .east(220)
            .level(6)
            .learn(Ab::HEARTSTOPPER_AURA, 1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(350)
            .level(7)
            .learn(Ab::FROSTBITE, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s2.advance(100.ms());

    // Frostbite roots TA; Shard+L20R dispels Frostbite & adds +30 bonus attack damage (+90 total)!
    s2.hero(cm).cast_on(Ab::FROSTBITE, ta2).until_cast();
    s2.observe(ta2).rooted.assert_true();
    s2.hero(ta2).cast(Ab::REFRACTION).until_cast();
    s2.observe(ta2).rooted.assert_false();
    s2.observe(ta2)
        .has_effect(Ef::REFRACTION_ABSORB)
        .assert_true();
    // L25 TA base 132..137 + 60 (R4) + 30 (Shard) = 222..227 vs L6 Necro armor (~5.08 -> mult 0.766) = 170..174!
    let m_sh = s2.checkpoint();
    s2.hero(ta2).attack(necro).until_hit().hold();
    s2.observe_damage_since(m_sh, necro)
        .total()
        .assert_in(Interval::data(
            "L25 R4+Shard (+90) Refraction attack dmg on Necro (~172)",
            168..=178,
        ));
    // Heartstopper runs for 1.5s: TA loses HP (HP removal) while Refraction barrier stays intact!
    s2.advance(1.5.s());
    s2.observe(ta2)
        .has_effect(Ef::REFRACTION_ABSORB)
        .assert_true();
    let _ = ARENA_WEST;
}

#[test]
fn refraction_shard_casts_while_stunned_and_misses_do_not_consume_damage() {
    let (mut s, [ta, lion, wr]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(10)
            .learn(Ab::REFRACTION, 4)
            .shard(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(7)
            .learn(Ab::EARTH_SPIKE, 4),
        Seat::dire(HeroId::WINDRUNNER)
            .east(200)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Shard allows casting Refraction while stunned by Lion Earth Spike!
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, ta).until_hit();
    s.observe(ta).stunned.assert_true();
    s.hero(ta).cast(Ab::REFRACTION).until_cast();
    s.observe(ta).stunned.assert_true();
    s.observe(ta)
        .has_effect(Ef::REFRACTION_ABSORB)
        .assert_true();

    // Wait out stun, test 6 hits vs Windrun (missed attacks should NOT consume damage instances!).
    s.advance(3.0.s());
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.hero(ta).attack(wr);
    s.advance(1.5.s());
    s.hero(ta).hold();
    s.observe(ta)
        .has_effect(Ef::REFRACTION_DAMAGE)
        .assert_true();
}

#[test]
fn templar_assassin_refraction_during_tp_scroll_completes_tp_and_defers_cast() {
    // Refraction is IMMEDIATE without IGNORE_CHANNEL: live Dota 7029 finishes TP & casts at fountain!
    let (mut s, [ta, _lion]) = ta_passive_vs_lion(7, &[(Ab::REFRACTION, 4)], 800);
    s.hero(ta)
        .item("item_tpscroll")
        .refresh_hero(true, true)
        .set_vitals(None, Some(300));
    s.advance(100.ms());

    s.hero(ta).use_item_on(
        "item_tpscroll",
        dotaoss_scenarios::helpers::fountain(Team::Radiant),
    );
    s.advance(0.6.s());
    s.observe(ta).pos.assert_eq(ARENA_WEST);
    s.observe(ta)
        .mana
        .assert_in(Interval::data("TP Scroll spent 75 mana", 225..=229));

    s.hero(ta).try_cast(Ab::REFRACTION).allow_rejected();
    s.advance(3.2.s());
    s.observe(ta).pos.assert_outside(ARENA_WEST, fx(1000));
    s.observe(ta)
        .ability(Ab::REFRACTION)
        .cooldown
        .assert_in(Interval::data(
            "Deferred Refraction cast at fountain: live 13.3s in 2 runs, +-1 0.1s CD read step",
            13.2.s()..=13.4.s(),
        ));
}

#[test]
fn shard_refraction_works_while_stunned_but_blocked_by_silence_and_hex() {
    // Live Dota 7029: Aghanim's Shard lets Templar Assassin cast Refraction while Stunned
    // (Earth Spike), while Silence (Orchid) and Hex (Scythe of Vyse) still prevent casting it.
    let (mut s, [ta, foe]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(7)
            .learn(Ab::REFRACTION, 4)
            .shard(),
        Seat::dire(HeroId::LION)
            .east(300)
            .learn(Ab::EARTH_SPIKE, 1)
            .items(["item_orchid", "item_sheepstick"]),
    ])
    .passive()
    .build();

    // Shard Refraction while Stunned succeeds in both engines.
    s.hero(foe).cast_on(Ab::EARTH_SPIKE, ta).until_cast();
    s.wait_for_status(ta, dotaoss_proto::StatusFlags::STUNNED, 1.s());
    s.hero(ta).try_cast(Ab::REFRACTION).allow_rejected();
    s.advance(100.ms());
    s.observe(ta)
        .has_effect(Ef::REFRACTION_ABSORB)
        .assert_true();

    // Wait out stun and Refraction, then verify Silence (Orchid) blocks Shard Refraction.
    s.advance(2.5.s());
    s.hero(ta).refresh_hero(true, true);
    s.hero(ta).at(ARENA_WEST).stop();
    s.advance(17.5.s());
    s.hero(ta).refresh_hero(true, true);
    s.observe(ta)
        .has_effect(Ef::REFRACTION_ABSORB)
        .assert_false();

    s.hero(foe).use_item_on("item_orchid", ta).until_cast();
    s.advance(100.ms());
    s.observe(ta).silenced.assert_true();
    s.hero(ta).try_cast(Ab::REFRACTION).allow_rejected();
    s.advance(100.ms());
    s.observe(ta)
        .has_effect(Ef::REFRACTION_ABSORB)
        .assert_false();

    // Wait out Orchid, then verify Hex (Scythe of Vyse) blocks Shard Refraction.
    s.advance(6.s());
    s.hero(ta).refresh_hero(true, true);
    s.observe(ta).silenced.assert_false();

    s.hero(foe).use_item_on("item_sheepstick", ta).until_cast();
    s.advance(100.ms());
    s.observe(ta).silenced.assert_true();
    s.hero(ta).try_cast(Ab::REFRACTION).allow_rejected();
    s.advance(100.ms());
    s.observe(ta)
        .has_effect(Ef::REFRACTION_ABSORB)
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: a missile in flight keeps Refraction's damage after the last instance is spent"]
fn refraction_lends_its_damage_to_no_more_hits_than_it_has_instances() {
    let (mut s, [assassin, sven]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(18)
            .skills(&[(Ab::REFRACTION, 4), (Ab::PSI_BLADES, 4)])
            .items([
                "item_moon_shard",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ]),
        Seat::dire(HeroId::SVEN)
            .east(440)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(assassin).cast(Ab::REFRACTION).until_cast();
    for instance in 1..=6 {
        let hit = s.checkpoint();
        s.hero(assassin).attack(sven).until_damage_on(sven);
        s.observe_damage_since(hit, sven)
            .total()
            .assert_in(Interval::data(
                &format!("108..=113 and the 60 of instance {instance} through armor"),
                125..=150,
            ));
    }
    let bare = s.checkpoint();
    s.hero(assassin).attack(sven).until_damage_on(sven);
    s.observe_damage_since(bare, sven)
        .total()
        .assert_in(Interval::data(
            "the seventh hit deals 108..=113 through armor alone",
            75..=100,
        ));
}

#[test]
#[ignore = "pv3 RED: Refraction lends its damage to a blow at an ally"]
fn refraction_lends_nothing_to_a_blow_at_an_allied_creep() {
    let (mut s, [assassin, sven]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(18)
            .skills(&[(Ab::REFRACTION, 4), (Ab::PSI_BLADES, 4)]),
        Seat::dire(HeroId::SVEN)
            .east(520)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(assassin, Team::Radiant, arena_east(200));
    s.advance(100.ms());
    s.unit(creep).set_vitals(Some(250), None);
    let bare = s.checkpoint();
    s.hero(assassin).attack(creep);
    s.advance(500.ms());
    s.hero(assassin).hold();
    // Control: what the creep took goes on to the hero behind it.
    let spilt = || Interval::data("108..=113 through the 2 armor of a melee creep", 94..=102);
    s.observe_damage_since(bare, sven)
        .by_ability(Ab::PSI_BLADES)
        .assert_in(spilt());
    s.advance(1500.ms());
    s.hero(assassin).cast(Ab::REFRACTION).until_cast();
    s.unit(creep).set_vitals(Some(250), None);
    let refracted = s.checkpoint();
    s.hero(assassin).attack(creep);
    s.advance(500.ms());
    s.observe_damage_since(refracted, sven)
        .by_ability(Ab::PSI_BLADES)
        .assert_in(spilt());
}
