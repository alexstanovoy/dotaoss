//! Primal Beast Pulverize (R) ranks, ramping slam timeline, BKB pierce, L25L, Linken's,
//! Lotus, Strong dispel, and SnY status resistance scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn primal_beast_pulverize_ranks_timeline_pull_no_disarm_bkb_and_l25l() {
    // Build 7029 Pulverize:
    //   mana = 100, CD = 45 / 40 / 35s, cast_range = 200, channel_time = 2.3s (+67% L25L -> 3.84s),
    //   interval = 0.75s -> 3 slams (5 slams with L25L):
    //   R1: 100 + 120 + 140 = 360 raw (~262 vs L1 Lion 27.2% MR)
    //   R2: 175 + 215 + 255 = 645 raw (~469 vs L1 Lion)
    //   R3: 250 + 310 + 370 = 930 raw (~677 vs L1 Lion)
    //   R3 + L25L (5 slams): 250 + 310 + 370 + 430 + 490 = 1850 raw (~1346 vs L1 Lion)
    //   Pulls victim onto PB, does NOT disarm PB, pierces BKB on primary + splash bystander!
    let (mut s, [pb, victim, bystander]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(25)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(160)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(300, 120)
            .level(1)
            .items(["item_black_king_bar", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    for (exp_total, cd_s) in [(262, 45), (469, 40), (677, 35)] {
        s.hero(victim)
            .at(arena_east(160))
            .stop()
            .refresh_hero(true, true);
        s.hero(pb)
            .learn(Ab::PULVERIZE, 1)
            .at(ARENA_WEST)
            .stop()
            .refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(pb).cast_on(Ab::PULVERIZE, victim).until_cast();
        s.advance(400.ms());
        // Victim pulled onto PB & stunned; PB is NOT disarmed; CD started on cast.
        s.observe(victim).stunned.assert_true();
        s.observe(victim).pos.assert_within(
            ARENA_WEST,
            Interval::data(
                "Pulverize pulls victim onto PB",
                super::fx(0)..=super::fx(24),
            ),
        );
        s.observe(pb).disarmed.assert_false();
        s.observe(pb)
            .ability(Ab::PULVERIZE)
            .cooldown
            .assert_in(Interval::data(
                "Pulverize CD",
                ((cd_s - 2) as u64).s()..=(cd_s as u64).s(),
            ));
        // Wait for full 2.3s channel (3 slams).
        s.advance(2.3.s());
        s.observe(victim).stunned.assert_false();
        s.observe_damage_since(m, victim)
            .by_ability(Ab::PULVERIZE)
            .assert_in(Interval::data(
                "Pulverize 3-slam total Magical dmg vs L1 Lion",
                (exp_total - 14)..=(exp_total + 14),
            ));
    }

    // L25L (+67% Pulverize duration -> 3.84s = 5 slams -> ~1346 dmg) + BKB bystander splash!
    s.hero(pb)
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(victim)
        .at(arena_east(160))
        .stop()
        .refresh_hero(true, true);
    s.hero(bystander)
        .use_item("item_black_king_bar")
        .until_cast();
    let m25 = s.checkpoint();
    s.hero(pb).cast_on(Ab::PULVERIZE, victim).until_cast();
    s.advance(4.2.s());
    s.observe_damage_since(m25, victim)
        .by_ability(Ab::PULVERIZE)
        .assert_in(Interval::data(
            "L25L 5-slam Pulverize Magical dmg vs L1 Lion = 1346",
            1315..=1380,
        ));
    // BKB'd bystander took reduced Magical splash damage through BKB across slams!
    s.observe_damage_since(m25, bystander)
        .by_ability(Ab::PULVERIZE)
        .assert_in(Interval::data(
            "Pulverize splash pierces BKB on bystander",
            400..=620,
        ));
}

#[test]
fn primal_beast_pulverize_bkb_primary_linkens_lotus_and_strong_dispel() {
    // - Pierces BKB on primary victim (grabs, pulls, stuns, slams for reduced Magical dmg).
    // - Linken's Sphere blocks Pulverize on cast (victim not stunned, no damage).
    // - Lotus Orb reflects Pulverize without leaving reflector with PULVERIZE_SELF.
    // - Strong dispel on grabbed victim frees them and ends Pulverize channel.
    let (mut s, [pb, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(18)
            .learn(Ab::PULVERIZE, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(150)
            .level(1)
            .items([
                "item_black_king_bar",
                "item_lotus_orb",
                "item_heart",
                "item_heart",
            ])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. BKB primary grab + Strong dispel frees victim early.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(pb).cast_on(Ab::PULVERIZE, foe).until_cast();
    s.advance(900.ms());
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::PULVERIZE)
        .assert_in(Interval::data(
            "Pulverize slam 1 pierces BKB (~73 dmg)",
            65..=85,
        ));
    // Strong dispel ends grab immediately.
    s.hero(foe).dispel(true, false);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::PULVERIZE_TARGET)
        .assert_false();
    s.observe(foe).stunned.assert_false();

    // 2. Linken's Sphere blocks Pulverize.
    s.hero(pb).at(ARENA_WEST).stop().refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(150))
        .stop()
        .dispel(false, true)
        .item(ItemId::LINKENS_SPHERE);
    let m_lk = s.checkpoint();
    s.hero(pb).cast_on(Ab::PULVERIZE, foe).until_cast();
    s.advance(400.ms());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m_lk, foe).assert_eq(0);

    // 3. Lotus Orb reflects Pulverize (Linken's is on CD) without leaving foe with PULVERIZE_SELF.
    s.hero(pb).refresh_hero(true, true);
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(pb).cast_on(Ab::PULVERIZE, foe).until_cast();
    s.advance(500.ms());
    s.observe(foe).has_effect(Ef::PULVERIZE_SELF).assert_false();
}

#[test]
fn primal_beast_pulverize_channel_not_shortened_by_status_resistance() {
    // Live Dota 7029: Pulverize channel runs the full 2.3s even against a target with SnY (20% SR),
    // dealing all 3 slams (250 + 310 + 370 = 930 raw -> ~677 dmg vs L1 Lion; ~408 without the 3rd).
    let (mut s, [pb, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(18)
            .learn(Ab::PULVERIZE, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(150)
            .level(1)
            .items([ItemId::SANGE_AND_YASHA, ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let m = s.checkpoint();
    s.hero(pb).cast_on(Ab::PULVERIZE, foe).until_cast();
    s.advance(1.6.s());
    // Positive control: first 2 slams landed (~408 dmg).
    s.observe_damage_since(m, foe)
        .by_ability(Ab::PULVERIZE)
        .assert_in(Interval::data(
            "First 2 Pulverize slams land (~408 dmg)",
            390..=430,
        ));
    s.advance(1.2.s());
    // The full 3rd slam ALSO lands (~677 total).
    s.observe_damage_since(m, foe)
        .by_ability(Ab::PULVERIZE)
        .assert_in(Interval::data(
            "All 3 Pulverize slams land through SnY 20% SR (~677 dmg)",
            655..=700,
        ));
}

#[test]
fn primal_beast_pulverize_cut_short_sets_its_victim_down_200_units_in_front() {
    let (mut s, [pb, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(18)
            .learn(Ab::PULVERIZE, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(150)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(pb)
        .cast_on(Ab::PULVERIZE, foe)
        .until_effect(foe, Ef::PULVERIZE_TARGET);
    s.advance(300.ms());
    // Control: the victim is held where Primal Beast stands.
    s.observe(foe).pos.assert_eq(ARENA_WEST);
    s.hero(pb).stop();
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::PULVERIZE_TARGET)
        .assert_false();
    s.observe(foe).pos.assert_eq(arena_east(200));
}

#[test]
fn primal_beast_completed_pulverize_releases_victim_in_place() {
    let (mut s, [pb, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(18)
            .learn(Ab::PULVERIZE, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(150)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(pb)
        .cast_on(Ab::PULVERIZE, foe)
        .until_effect(foe, Ef::PULVERIZE_TARGET);
    s.advance(2.6.s());
    s.observe(foe)
        .has_effect(Ef::PULVERIZE_TARGET)
        .assert_false();
    s.observe(foe).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "completed Pulverize releases victim where held (not 200u ahead)",
            super::fx(0)..=super::fx(60),
        ),
    );
}
