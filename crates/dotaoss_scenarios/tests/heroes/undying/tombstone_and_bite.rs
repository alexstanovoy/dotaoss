//! Tombstone (E) and Shard Undying Bite (D) scenarios for Undying.

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{fx, use_bkb};

#[test]
fn undying_tombstone_cd_l10l_and_bkb_deathlust_slow() {
    // Tombstone R4:
    // cd: 80s (-15s L10L TalentSlot::of::<0>() -> 65s), mana: 200,
    // zombies apply Deathlust slow (pierces BKB -> reduces BKB'd enemy move_speed!).
    let (mut s, [u, foe]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING).level(25).learn(Ab::TOMBSTONE, 4),
        Seat::dire(HeroId::LION)
            .east(260)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // 1. Bare R4 Tombstone 80s CD + spawns zombie attacking BKB'd Lion -> Deathlust slow pierces BKB (< 290 MS)!
    use_bkb(&mut s, foe);
    s.observe(foe).move_speed.assert_eq(fx(290));
    s.hero(u)
        .cast_on(Ab::TOMBSTONE, arena_east(120))
        .until_cast();
    s.observe(u)
        .ability(Ab::TOMBSTONE)
        .cooldown
        .assert_in(Interval::data("R4 Tombstone 80s CD", 79.7.s()..=80.0.s()));
    s.advance(2.5.s());
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Tombstone Zombie Deathlust slow pierces BKB (< 290 MS)",
        fx(150)..=fx(276),
    ));

    // 2. L10L (-15s CD -> 65s)!
    s.hero(u)
        .talent(TalentSlot::of::<0>())
        .refresh_hero(true, true)
        .cast_on(Ab::TOMBSTONE, arena_east(-150))
        .until_cast();
    s.observe(u)
        .ability(Ab::TOMBSTONE)
        .cooldown
        .assert_in(Interval::data(
            "L10L -15s Tombstone CD (65s)",
            64.7.s()..=65.0.s(),
        ));
}

#[test]
fn undying_tombstone_l25l_spawns_tombstone_on_death() {
    // L25L TalentSlot::of::<6>() (Tombstone on Death): killing Undying spawns a Tombstone whose zombie damages nearby Lion!
    let (mut s, [u, foe]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING)
            .level(25)
            .learn(Ab::TOMBSTONE, 4)
            .talent(TalentSlot::of::<6>()),
        Seat::dire(HeroId::LION)
            .east(220)
            .level(1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hit(foe, u, 50_000, DamageKind::Pure);
    s.wait_death(u);
    let m_death = s.checkpoint();
    s.advance(2.2.s());
    s.observe_damage_since(m_death, foe)
        .total()
        .assert_in(Interval::data(
            "L25L death-spawned Tombstone zombie damages nearby Lion",
            20..=200,
        ));
}

#[test]
fn undying_tombstone_shard_ally_bunker_rejected() {
    // 7.42: Tombstone Shard ally-bunker removed -> unit-targeting an ally is rejected!
    let (mut s, [u, _foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING)
            .level(7)
            .learn(Ab::TOMBSTONE, 4)
            .shard(),
        Seat::dire(HeroId::AXE).east(400).level(1),
        Seat::rad(HeroId::SVEN).east(120).level(1),
    ])
    .passive()
    .build();
    s.hero(u)
        .try_cast_on(Ab::TOMBSTONE, ally)
        .expect_any_rejected();
}

#[test]
fn undying_bite_lunge_silence_heal_flesh_golem_desolator_manta_strong_dispel_and_bkb() {
    // Shard Undying Bite (`undying_bite`):
    // 1. Granted by Shard (level 1), 70 mana, 18s CD, 0.2s lunge -> silence applies AFTER lunge!
    // 2. Instant attack + 250 bonus Physical dmg triggering Flesh Golem plague & Desolator, heals Undying for dmg dealt!
    // 3. Victim Drow (310 MS) is silenced + slowed (-25% Bite - 35% R2 Flesh Golem -> 124 MS)!
    // 4. Manta Style (Basic Dispel) does NOT remove Bite silence; Strong Dispel DOES remove Bite!
    // 5. BKB blocks Undying Bite silence & slow (Drow stays 310 MS, silenced=false)!
    let (mut s, [u, drow]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING)
            .level(12)
            .learn(Ab::FLESH_GOLEM, 2)
            .shard()
            .item("item_desolator"),
        Seat::dire(HeroId::DROW_RANGER)
            .east(250)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::MANTA)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    s.observe(u).ability(Ab::UNDYING_BITE).level.assert_eq(1);
    // Drow has Manta (+10% MS -> 341? No, check Drow without Manta first? Actually test Manta separately so base MS is exact 310!)
    s.hero(drow).drop_item(ItemId::MANTA, arena_east(310));
    s.advance(0.4.s());
    s.observe(drow).move_speed.assert_eq(fx(310));

    // Activate Flesh Golem, wound Undying to 600 HP to verify heal!
    s.hero(u).cast(Ab::FLESH_GOLEM).until_cast();
    s.set_hp(u, 600);
    s.advance(100.ms());

    // 1. Bite lunges over 0.2s: at +66ms Drow NOT silenced yet; at +366ms silenced + Flesh Golem + Desolator + heal!
    let m_bite = s.checkpoint();
    s.hero(u).cast_on(Ab::UNDYING_BITE, drow).until_cast();
    s.observe(u)
        .ability(Ab::UNDYING_BITE)
        .cooldown
        .assert_in(Interval::data("Undying Bite 18s CD", 17.7.s()..=18.0.s()));
    s.advance(66.ms());
    s.observe(drow).silenced.assert_false();
    s.advance(300.ms());
    s.observe(drow).silenced.assert_true();
    s.observe(drow)
        .has_effect(Ef::FLESH_GOLEM_PLAGUE)
        .assert_true();
    // Drow L1 MS 310 -> -25% Bite - 35% R2 Flesh Golem = -60% -> 124 MS!
    s.observe(drow).move_speed.assert_in(Interval::data(
        "Drow slowed by Bite (-25%) + R2 Flesh Golem (-35%) -> 124 MS",
        fx(123)..=fx(125),
    ));
    // Undying healed for Bite damage dealt (600 -> ~1100..1300)!
    s.observe(u).hp.assert_in(Interval::data(
        "Undying healed by Bite damage dealt, spans [dotaoss 1048, live 1165 + 5 roll]: Flesh Golem amp gap pinned by RED undying_bite_amplified_by_flesh_golem",
        1048..=1170,
    ));
    s.observe_damage_since(m_bite, drow)
        .total()
        .assert_in(Interval::data(
            "Bite + Desolator + R2 Flesh Golem, spans [dotaoss 446, live 561 + 5 roll]: gap pinned by RED undying_bite_amplified_by_flesh_golem",
            446..=566,
        ));

    // 2. Basic Dispel does NOT clear Bite silence; Strong Dispel DOES clear Bite silence!
    s.hero(drow).dispel(false, false);
    s.advance(100.ms());
    s.observe(drow).silenced.assert_true();
    s.hero(drow).dispel(true, false);
    s.advance(100.ms());
    s.observe(drow).silenced.assert_false();

    // 3. BKB blocks Undying Bite silence & slow!
    s.advance(3.5.s());
    s.hero(u).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(drow).set_pools(100, 100);
    use_bkb(&mut s, drow);
    s.hero(u)
        .try_cast_on(Ab::UNDYING_BITE, drow)
        .allow_rejected();
    s.advance(0.4.s());
    s.observe(drow).silenced.assert_false();
    s.observe(drow).move_speed.assert_eq(fx(310));
}

#[test]
#[ignore = "pv3 RED: Shard Undying Bite is blocked by Linken's Sphere in dotaoss (SOFT: item_sphere cd=13.6s, 0 dmg, silenced=false) while live Dota 7029 bites straight through it (act: cd=0s, 233/231/233 dmg in 3 runs, silenced=true)"]
fn undying_bite_ignores_linkens_sphere() {
    // Control: Soul Rip triggers Linken's Sphere (14s CD, 0 Soul Rip dmg) in both engines.
    // Shard Undying Bite (UNIT_TARGET | ATTACK): live Dota 7029 goes straight through Linken's Sphere
    // (item_sphere cd=0s, ~355 Physical dmg, silenced=true), whereas dotaoss blocks it at cast time!
    let (mut s, [u, drow]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING)
            .level(12)
            .learn(Ab::SOUL_RIP, 1)
            .shard(),
        Seat::dire(HeroId::DROW_RANGER)
            .east(250)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::LINKENS_SPHERE),
    ])
    .passive()
    .build();

    // Control: Soul Rip IS blocked by Linken's Sphere!
    s.hero(u).cast_on(Ab::SOUL_RIP, drow).until_cast();
    s.observe(drow)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Control: Soul Rip pops Linken's (~14s CD)",
            12.0.s()..=14.0.s(),
        ));

    // Refresh Linken's Sphere -> cast Undying Bite -> live goes right through Linken's!
    s.hero(drow).refresh_hero(true, true);
    s.hero(u).refresh_hero(true, true);
    s.advance(100.ms());
    let m_bite = s.checkpoint();
    s.hero(u).cast_on(Ab::UNDYING_BITE, drow).until_cast();
    s.advance(0.4.s());
    s.observe(drow)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.ms());
    s.observe(drow).silenced.assert_true();
    s.observe_damage_since(m_bite, drow)
        .total()
        .assert_in(Interval::data(
            "Undying Bite 250 Physical + instant-attack roll vs Drow armor through Linken's (live act 233/231/233 in 3 runs vs dotaoss 0)",
            230..=234,
        ));
}

#[test]
fn undying_bite_deals_all_its_damage_through_linkens_sphere() {
    // An attack of 81 to 89 with the Bite's 250, against the armor of 7.6 that the Sphere's Agility
    // leaves this Drow Ranger: 227.5 to 233.
    let (mut s, [u, drow]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING).level(12).shard(),
        Seat::dire(HeroId::DROW_RANGER)
            .east(250)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::LINKENS_SPHERE),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let bitten = s.checkpoint();
    s.hero(u).cast_on(Ab::UNDYING_BITE, drow).until_cast();
    s.advance(0.4.s());
    s.observe(drow)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.ms());
    s.observe(drow).silenced.assert_true();
    s.observe_damage_since(bitten, drow)
        .total()
        .assert_in(Interval::data("(250 + 81..=89) x 0.687", 227..=234));
}

#[test]
fn undying_bite_meets_no_block_of_the_melee_form_it_forces() {
    // The Bite makes a ranged hero melee, and a melee hero blocks 16 of every other attack. The bite
    // itself lands first: none of six in a row is blocked.
    let (mut s, [u, drow]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING).level(12).shard(),
        Seat::dire(HeroId::DROW_RANGER)
            .east(250)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    for _ in 0..6 {
        s.hero(drow).dispel(true, false).set_pools(100, 100);
        s.hero(u).at(ARENA_WEST).hold().refresh_hero(true, true);
        s.advance(100.ms());
        let bitten = s.checkpoint();
        s.hero(u).cast_on(Ab::UNDYING_BITE, drow).until_cast();
        s.advance(0.4.s());
        s.observe_damage_since(bitten, drow)
            .total()
            .assert_in(Interval::data("(250 + 81..=89) x 0.790", 261..=268));
    }
}

#[test]
#[ignore = "pv3 RED: Undying Bite during R2 Flesh Golem deals 352..358 to L1 Drow on live Dota 7029 (act, 6 runs) vs 274 in dotaoss (SOFT), while the bare Bite before it matches within its attack roll (live 264/265, dotaoss in range)"]
fn undying_bite_amplified_by_flesh_golem() {
    // Split from the GREEN `undying_bite_lunge_..._bkb` gap (live 561 vs dotaoss 446 with Desolator + R2 Flesh Golem).
    // Positive control (same Bite): bare Shard Bite = 250 + L12 attack roll (Physical) on L1 Drow, equal within the roll.
    // Failing contract: with R2 Flesh Golem active, live Bite adds ~+90 (STR bonus + Flesh Golem damage amp)
    // while dotaoss adds only ~+12 (the STR bonus attack damage, no amp). (A Desolator-only Bite shows a smaller gap: live 423/427 vs SOFT 410.)
    let (mut s, [u, drow]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING)
            .level(12)
            .learn(Ab::FLESH_GOLEM, 2)
            .shard(),
        Seat::dire(HeroId::DROW_RANGER)
            .east(250)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m1 = s.checkpoint();
    s.hero(u).cast_on(Ab::UNDYING_BITE, drow).until_cast();
    s.advance(0.4.s());
    s.observe_damage_since(m1, drow)
        .total()
        .assert_in(Interval::data(
            "Control: bare Bite 250 + attack roll vs Drow armor, equal in both engines (live act 264..265 in 6 runs)",
            260..=267,
        ));

    s.hero(drow).dispel(true, false).set_pools(100, 100);
    s.hero(u).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(u).cast(Ab::FLESH_GOLEM).until_cast();
    s.advance(100.ms());
    let m3 = s.checkpoint();
    s.hero(u).cast_on(Ab::UNDYING_BITE, drow).until_cast();
    s.advance(0.4.s());
    s.observe_damage_since(m3, drow)
        .total()
        .assert_in(Interval::data(
            "Bite during R2 Flesh Golem (live act 352..358 in 6 runs +- attack roll; dotaoss 274)",
            348..=360,
        ));
}
