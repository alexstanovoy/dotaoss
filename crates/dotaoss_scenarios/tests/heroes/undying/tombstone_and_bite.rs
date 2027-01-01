//! Tombstone (E) and Shard Undying Bite (D) scenarios for Undying.

use dotaoss_core::NeutralKind;
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, SeatSpec, TestServer, UnitHandle,
    arena_east,
};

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
fn undying_bite_ignores_linkens_sphere() {
    // Control: Soul Rip triggers Linken's Sphere (14s CD, 0 Soul Rip dmg).
    // Shard Undying Bite (UNIT_TARGET | ATTACK) goes straight through it.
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
            "250 and an attack of 81 to 89 through Drow Ranger's armor of 7.6: 227.5 to 233",
            227..=234,
        ));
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

#[test]
fn undying_zombies_do_not_push_a_target_that_holds_its_ground() {
    let (mut s, [und, foe]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING)
            .level(10)
            .learn(Ab::TOMBSTONE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(20)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    let m = s.checkpoint();
    s.hero(und)
        .cast_on(Ab::TOMBSTONE, arena_east(-200))
        .until_cast();
    s.advance(6.s());
    // Control: zombies have been at him.
    s.observe_damage_since(m, foe)
        .total()
        .assert_in(Interval::data("hit at least once", 1..=1500));
    s.observe(foe).pos.assert_eq(arena_east(300));
}

#[test]
fn undying_bite_misses_when_target_blinks_past_miss_distance() {
    // Live Dota 7029: Undying Bite has `miss_distance = 150`. If the target Blinks away during the
    // 0.2s lunge, the Bite misses completely (0 damage, no silence, no heal for Undying).
    let (mut s, [und, foe]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING)
            .level(12)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(250)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, ItemId::BLINK_DAGGER])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: stationary target is hit, silenced, and damages/heals Undying.
    let m_ctrl = s.checkpoint();
    s.hero(und).cast_on(Ab::UNDYING_BITE, foe).until_cast();
    s.advance(400.ms());
    s.observe(foe).silenced.assert_true();
    s.observe_damage_since(m_ctrl, foe)
        .total()
        .assert_in(Interval::data(
            "Control: stationary Bite hits (~270)",
            230..=320,
        ));

    // Wait past live Dota's 3.0s initial Blink Dagger floor + 3.0s hero-damage lockout,
    // then Blink 900u away 66ms into the 200ms lunge -> Bite must MISS!
    s.advance(3.5.s());
    s.hero(foe)
        .dispel(true, false)
        .refresh_hero(true, true)
        .set_pools(100, 100);
    s.hero(und).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.advance(100.ms());
    let m_miss = s.checkpoint();
    s.hero(und).cast_on(Ab::UNDYING_BITE, foe).until_cast();
    s.advance(66.ms());
    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(1150))
        .until_cast();
    s.advance(400.ms());
    s.observe(foe).pos.assert_outside(arena_east(250), fx(400));
    s.observe(foe).silenced.assert_false();
    s.observe_damage_since(m_miss, foe).total().assert_eq(0);
}

#[test]
fn undying_bite_reduces_monkey_king_melee_attack_range_to_150() {
    // Live Dota 7029: Monkey King has 300 melee attack range; while bitten by Undying Bite his
    // attack range drops to 150, so a Rooted Monkey King 250u away cannot attack Undying.
    let (mut s, [und, mk]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING)
            .level(12)
            .shard()
            .items([
                ItemId::HEART,
                ItemId::HEART,
                dotaoss_testkit::item("item_rod_of_atos"),
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::MONKEY_KING)
            .east(250)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: unbitten Rooted Monkey King at 250u (<= 300 range) still attacks Undying.
    s.hero(und)
        .use_item_on(dotaoss_testkit::item("item_rod_of_atos"), mk)
        .until_cast();
    s.wait_for_status(mk, dotaoss_proto::StatusFlags::ROOTED, 1.s());
    let m_ctrl = s.checkpoint();
    s.hero(mk).attack(und).until_hit_on(und);
    s.hero(mk).hold();
    s.observe_damage_since(m_ctrl, und)
        .by_attack()
        .assert_in(Interval::data(
            "Control: unbitten Rooted MK attacks from 250u",
            25..=70,
        ));

    // Wait out Root, Bite MK, step Undying back to ARENA_WEST (250u away), Root MK again:
    // on live 7029 MK's range dropped to 150 so he deals 0 attack damage from 250u while Rooted!
    s.advance(2.2.s());
    s.hero(und).refresh_hero(true, true);
    s.hero(und).cast_on(Ab::UNDYING_BITE, mk).until_cast();
    s.advance(350.ms());
    s.observe(mk).silenced.assert_true();
    s.hero(und).at(ARENA_WEST).hold();
    s.hero(mk).at(arena_east(250)).hold();
    s.hero(und)
        .use_item_on(dotaoss_testkit::item("item_rod_of_atos"), mk)
        .until_cast();
    s.wait_for_status(mk, dotaoss_proto::StatusFlags::ROOTED, 1.s());
    let m_bitten = s.checkpoint();
    s.hero(mk).attack(und);
    s.advance(1.5.s());
    s.hero(mk).hold();
    s.observe_damage_since(m_bitten, und)
        .by_attack()
        .assert_eq(0);
}

#[test]
fn undying_bite_cast_range_is_not_extended_by_aether_lens() {
    // Live Dota 7029: Undying Bite's cast range is 400 (150 melee + 250 bonus_attack_range) and
    // is NOT extended by Aether Lens (+200). Ordered at a foe 500u away, Undying walks ~100u first.
    let (mut s, [und, foe]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING)
            .level(12)
            .shard()
            .item("item_aether_lens")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(500)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: at 380u (< 400u), Bite casts without walking (CD > 0 after 350ms).
    s.hero(foe).at(arena_east(380)).hold();
    s.hero(und).cast_on(Ab::UNDYING_BITE, foe);
    s.advance(350.ms());
    s.observe(und)
        .ability(Ab::UNDYING_BITE)
        .cooldown
        .assert_in(Interval::data(
            "Control: Bite at 380u casts immediately",
            17.0.s()..=18.0.s(),
        ));

    // Reset and place foe at 500u (> 400u bare, < 600u with Aether Lens): at +350ms Undying is
    // still walking (cooldown == 0, NOT cast immediately from 500u!).
    s.advance(300.ms());
    s.hero(foe).dispel(true, false).at(arena_east(500)).hold();
    s.hero(und).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(und).cast_on(Ab::UNDYING_BITE, foe);
    s.advance(350.ms());
    s.observe(und)
        .ability(Ab::UNDYING_BITE)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn undying_bite_damages_and_heals_through_bkb() {
    // Live Dota 7029: Undying Bite (`target_flags: MAGIC_IMMUNE_ENEMIES`) can be cast on a BKB'd
    // enemy hero, deals full Physical damage, and heals Undying, while BKB blocks the zombie debuff.
    let (mut s, [und, drow]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING)
            .level(12)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::DROW_RANGER)
            .east(250)
            .level(1)
            .items([
                ItemId::HEART,
                ItemId::HEART,
                dotaoss_testkit::item("item_black_king_bar"),
            ])
            .held()
            .no_auto_attack(),
    ])
    .build();

    use_bkb(&mut s, drow);
    s.set_hp(und, 400);
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.hero(und).cast_on(Ab::UNDYING_BITE, drow).until_cast();
    s.advance(400.ms());
    // Control: BKB blocks the zombie silence debuff.
    s.observe(drow).silenced.assert_false();
    // Live Dota 7029: Physical bite still lands (~264) and heals Undying (400 -> ~664).
    s.observe_damage_since(m_bkb, drow)
        .total()
        .assert_in(Interval::data(
            "Bite Physical damage through BKB (~264)",
            240..=290,
        ));
    s.observe(und).hp.assert_in(Interval::data(
        "Undying healed by Bite on BKB'd hero (~664)",
        620..=710,
    ));
}

#[test]
fn undying_bite_is_not_reflected_by_lotus_orb() {
    // Live Dota 7029: Lotus Orb does NOT reflect Undying Bite (`UNIT_TARGET | ATTACK`).
    let (mut s, [und, foe]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING)
            .level(12)
            .learn(Ab::SOUL_RIP, 1)
            .shard()
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(250)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, ItemId::LOTUS_ORB])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: Lotus Orb DOES reflect Soul Rip back onto Undying.
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    let m_ctrl = s.checkpoint();
    s.hero(und).cast_on(Ab::SOUL_RIP, foe).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_ctrl, und)
        .by_ability(Ab::SOUL_RIP)
        .assert_in(Interval::data("Control: Lotus reflects Soul Rip", 1..=200));

    // Undying Bite onto active Lotus Orb silences Sven and does NOT silence Undying.
    s.hero(und).cast_on(Ab::UNDYING_BITE, foe).until_cast();
    s.advance(400.ms());
    s.observe(foe).silenced.assert_true();
    s.observe(und).silenced.assert_false();
}

#[test]
fn undying_bite_hits_walking_target_from_300_and_380_units() {
    // Live Dota 7.42a: a 325 MS hero walking away from 300u or 380u moves ~87u over the 8 ticks
    // (6-tick lunge + 2-tick bite settle), well within `miss_distance = 150`, so Bite still hits.
    for start_east in [300, 380] {
        let (mut s, [und, sven]) = TestServer::arena([
            Seat::rad(HeroId::UNDYING)
                .level(12)
                .shard()
                .held()
                .no_auto_attack(),
            Seat::dire(HeroId::SVEN)
                .east(start_east)
                .level(1)
                .items([ItemId::HEART; 2])
                .held()
                .no_auto_attack(),
        ])
        .build();
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(und).cast_on(Ab::UNDYING_BITE, sven);
        s.hero(sven).move_to(arena_east(2000));
        s.advance(600.ms());
        s.observe(sven).silenced.assert_true();
        s.observe_damage_since(mark, sven)
            .total()
            .assert_in(Interval::data(
                "Bite hits 325 MS target walking away from 300..380u",
                220..=320,
            ));
    }
}

#[test]
fn undying_bite_resolves_two_ticks_after_lunge_finishes() {
    // Live Dota 7.42a trace (r0 = first tick on which Undying moves):
    //   - r0..=r5 (6 ticks): Undying lunges to the target; body finishes the lunge on r5.
    //   - r6 (1 tick after lunge): Bite has not landed yet; Blink ordered at r6 dodges cleanly.
    //   - r7 (2 ticks after lunge): Bite damage and silence land; Blink ordered at r7 is hit.
    for (blink_at_rel, expect_hit) in [(6usize, false), (7usize, true)] {
        let (mut s, [und, foe]) = TestServer::arena([
            Seat::rad(HeroId::UNDYING)
                .level(12)
                .shard()
                .held()
                .no_auto_attack(),
            Seat::dire(HeroId::LION)
                .east(250)
                .facing(arena_east(1150))
                .level(1)
                .items([ItemId::HEART, ItemId::HEART, ItemId::BLINK_DAGGER])
                .held()
                .no_auto_attack(),
        ])
        .build();
        s.advance(3.5.s());
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());

        let start_pos = s.view(und).pos;
        let mark = s.checkpoint();
        s.hero(und).cast_on(Ab::UNDYING_BITE, foe);
        // Step tick-by-tick until r0 (the first tick on which Undying moves).
        for _ in 0..20 {
            s.advance(33.ms());
            if s.view(und).pos != start_pos {
                break;
            }
        }
        assert_ne!(
            s.view(und).pos,
            start_pos,
            "Undying must start lunging on r0"
        );

        // r1..=r5: body finishes the 6-tick lunge on r5 with no damage or silence yet.
        for _ in 1..=5 {
            s.advance(33.ms());
        }
        let landed_pos = s.view(und).pos;
        s.observe(foe).silenced.assert_false();
        s.observe_damage_since(mark, foe).total().assert_eq(0);

        // r6: body stays settled, still no damage or silence yet.
        s.advance(33.ms());
        s.observe(und).pos.assert_eq(landed_pos);
        s.observe(foe).silenced.assert_false();
        s.observe_damage_since(mark, foe).total().assert_eq(0);

        if blink_at_rel == 6 {
            s.hero(foe)
                .use_item_on(ItemId::BLINK_DAGGER, arena_east(1150));
            s.advance(400.ms());
        } else {
            // r7: damage and silence land right on r7; ordering Blink at r7 is too late.
            s.advance(33.ms());
            s.observe(foe).silenced.assert_true();
            s.observe_damage_since(mark, foe)
                .total()
                .assert_in(Interval::data("Bite lands on r7", 230..=320));
            s.hero(foe)
                .try_use_item_on(ItemId::BLINK_DAGGER, arena_east(1150))
                .allow_rejected();
            s.advance(400.ms());
        }

        if expect_hit {
            s.observe(foe).silenced.assert_true();
            s.observe(foe).pos.assert_eq(arena_east(250));
            s.observe_damage_since(mark, foe)
                .total()
                .assert_in(Interval::data("Blink at r7 is hit", 230..=320));
        } else {
            s.observe(foe).silenced.assert_false();
            s.observe(foe).pos.assert_outside(arena_east(250), fx(400));
            s.observe_damage_since(mark, foe).total().assert_eq(0);
        }
    }
}

#[test]
fn undying_bite_miss_distance_tracks_target_displacement_150u() {
    // Live Dota 7.42a: `miss_distance = 150` measures how far the target moved from its cast-time
    // position during the 0.2s lunge (regardless of distance to Undying):
    //   - 140u sideways Blink -> HIT (displacement 140 <= 150).
    //   - 160u sideways Blink -> MISS (displacement 160 > 150).
    //   - 180u Blink back toward Undying (ending < 100u from Undying) -> MISS (displacement 180 > 150).
    for (blink_to, should_hit) in [
        (dotaoss_testkit::arena_offset(380, 140), true),
        (dotaoss_testkit::arena_offset(380, 160), false),
        (arena_east(200), false),
    ] {
        let (mut s, [und, foe]) = TestServer::arena([
            Seat::rad(HeroId::UNDYING)
                .level(12)
                .shard()
                .held()
                .no_auto_attack(),
            Seat::dire(HeroId::LION)
                .east(380)
                .level(1)
                .items([ItemId::HEART, ItemId::HEART, ItemId::BLINK_DAGGER])
                .held()
                .no_auto_attack(),
        ])
        .build();
        s.advance(3.5.s());
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(und).cast_on(Ab::UNDYING_BITE, foe).until_cast();
        s.advance(66.ms());
        s.hero(foe)
            .use_item_on(ItemId::BLINK_DAGGER, blink_to)
            .until_cast();
        s.advance(400.ms());
        if should_hit {
            s.observe(foe).silenced.assert_true();
            s.observe_damage_since(mark, foe)
                .total()
                .assert_in(Interval::data("140u displacement hits", 220..=320));
        } else {
            s.observe(foe).silenced.assert_false();
            s.observe_damage_since(mark, foe).total().assert_eq(0);
        }
    }
}

fn undying() -> dotaoss_testkit::SeatSpec {
    Seat::rad(HeroId::UNDYING)
        .level(12)
        .shard()
        .held()
        .no_auto_attack()
}

/// The bite heals for the damage of the attack it deals, whether a hero or a creep is bitten.
#[test]
#[ignore = "pv3 RED: a Zombie Bite on a creep heals for its blow (live 336; dotaoss 0)"]
fn zombie_bite_heals_undying_for_the_blow_on_a_creep() {
    let (mut s, [und, _foe]) = TestServer::arena([
        undying(),
        Seat::dire(HeroId::LION).east(1500).held().no_auto_attack(),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(und, Team::Dire, arena_east(200));
    s.unit(creep).hold();
    s.set_hp(und, 300);
    s.advance(100.ms());
    let before = s.observe(und).hp;
    s.hero(und).cast_on(Ab::UNDYING_BITE, creep).until_cast();
    s.advance(500.ms());
    assert!(s.try_unit_view(creep).is_none_or(|unit| unit.hp == 0));
    (s.observe(und).hp - before).assert_in(Interval::data(
        "250 and an attack through 2 armor",
        250..=340,
    ));
}

/// Undying against a Lone Druid whose Spirit Bear stands `dx` east of him.
fn against_a_spirit_bear(
    undying: dotaoss_testkit::SeatSpec,
    dx: i32,
) -> (TestServer, [SeatHandle; 2], UnitHandle) {
    let (mut s, [undying, druid]) = TestServer::arena([
        undying,
        Seat::dire(HeroId::LONE_DRUID)
            .level(7)
            .east(1100)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(dx)).hold();
    s.advance(100.ms());
    (s, [undying, druid], bear)
}

/// A Spirit Bear is turned into a zombie as a hero is.
#[test]
#[ignore = "pv3 RED: a bitten Spirit Bear wears the zombie debuff for 3 s (dotaoss: heroes only)"]
fn zombie_bite_turns_a_spirit_bear_into_a_zombie() {
    let (mut s, [und, _druid], bear) = against_a_spirit_bear(undying(), 200);
    let mark = s.checkpoint();
    s.hero(und).cast_on(Ab::UNDYING_BITE, bear).until_cast();
    s.advance(500.ms());
    s.observe_damage_since(mark, bear).total().assert_gt(200);
    s.observe(bear).has_effect(Ef::UNDYING_BITE).assert_true();
}

/// An ancient creep is bitten, not killed, and turned into a zombie.
#[test]
#[ignore = "pv3 RED: a bitten ancient creep wears the zombie debuff for 3 s (dotaoss: heroes only)"]
fn zombie_bite_turns_an_ancient_creep_into_a_zombie() {
    let (mut s, [und, _foe]) = TestServer::arena([
        undying(),
        Seat::dire(HeroId::LION).east(1500).held().no_auto_attack(),
    ])
    .build();
    let golem = s.spawn_demo_neutral_at(und, NeutralKind::GraniteGolem, arena_east(200));
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(und).cast_on(Ab::UNDYING_BITE, golem).until_cast();
    s.advance(500.ms());
    s.observe_damage_since(mark, golem).total().assert_gt(150);
    s.observe(golem).has_effect(Ef::UNDYING_BITE).assert_true();
}

/// The bite is an attack: a disarmed Undying cannot use it.
#[test]
#[ignore = "pv3 RED: a disarmed Undying cannot bite (dotaoss bites for 281)"]
fn zombie_bite_waits_while_undying_is_disarmed() {
    let (mut s, [und, foe]) = TestServer::arena([
        undying(),
        Seat::dire(HeroId::LION).east(250).held().no_auto_attack(),
    ])
    .build();
    s.hero(und).disarm_self(3.s());
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(und)
        .try_cast_on(Ab::UNDYING_BITE, foe)
        .allow_rejected();
    s.advance(700.ms());
    s.observe_damage_since(mark, foe).total().assert_eq(0);
    s.observe(und)
        .ability(Ab::UNDYING_BITE)
        .cooldown
        .assert_eq(0.ms());
    // Control: free to attack again, he bites.
    s.advance(3.s());
    s.hero(und).cast_on(Ab::UNDYING_BITE, foe).until_cast();
    s.advance(700.ms());
    s.observe_damage_since(mark, foe).total().assert_gt(0);
}

/// The bite is an attack: whoever is ethereal cannot be bitten.
#[test]
#[ignore = "pv3 RED: Zombie Bite cannot be cast on an ethereal hero (dotaoss spends its cooldown)"]
fn zombie_bite_does_not_reach_an_ethereal_hero() {
    let (mut s, [und, foe]) = TestServer::arena([
        undying(),
        Seat::dire(HeroId::LION)
            .east(250)
            .item("item_ghost")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(foe).use_item("item_ghost").until_cast();
    s.advance(100.ms());
    s.hero(und)
        .try_cast_on(Ab::UNDYING_BITE, foe)
        .allow_rejected();
    s.advance(700.ms());
    s.observe(und)
        .ability(Ab::UNDYING_BITE)
        .cooldown
        .assert_eq(0.ms());
    // Control: once the Ghost Form is over, he bites.
    s.advance(4.s());
    let mark = s.checkpoint();
    s.hero(und).cast_on(Ab::UNDYING_BITE, foe).until_cast();
    s.advance(700.ms());
    s.observe_damage_since(mark, foe).total().assert_gt(0);
}

/// A hero of the Dire that does only what it is ordered to.
fn dire(hero: HeroId) -> SeatSpec {
    Seat::dire(hero).held().no_auto_attack()
}

/// A bitten creep comes back as a zombie that obeys Undying.
#[test]
#[ignore = "pv3 RED: the zombie of a bitten creep takes orders (dotaoss refuses them)"]
fn zombie_bite_leaves_a_zombie_that_obeys_undying() {
    let (mut s, [und, _foe]) =
        TestServer::arena([undying(), dire(HeroId::LION).east(1500)]).build();
    let creep = s.spawn_demo_melee_creep(und, Team::Dire, arena_east(200));
    s.unit(creep).hold();
    s.advance(100.ms());
    s.hero(und).cast_on(Ab::UNDYING_BITE, creep).until_cast();
    s.advance(1.s());
    let zombies = s.summons_of(und);
    assert_eq!(zombies.len(), 1);
    s.unit(zombies[0]).move_to(arena_east(700));
    s.advance(2.s());
    s.observe(zombies[0]).pos.assert_within(
        arena_east(700),
        Interval::data(
            "walked there",
            dotaoss_proto::Fixed::ZERO..=dotaoss_proto::Fixed::from_int(60),
        ),
    );
}

/// A hero of the Radiant that does only what it is ordered to.
fn rad(hero: HeroId) -> SeatSpec {
    Seat::rad(hero).held().no_auto_attack()
}

/// The zombies of a Tombstone fall when their target can no longer be seen.
#[test]
#[ignore = "pv3 RED: zombies fall within half a second of losing sight of their target (dotaoss keeps them)"]
fn tombstone_zombies_fall_when_their_target_turns_invisible() {
    let (mut s, [und, hunter]) = TestServer::arena([
        rad(HeroId::UNDYING).level(18).learn(Ab::TOMBSTONE, 4),
        dire(HeroId::BOUNTY_HUNTER)
            .level(18)
            .east(700)
            .learn(Ab::SHADOW_WALK, 4),
    ])
    .build();
    s.hero(und)
        .cast_on(Ab::TOMBSTONE, arena_east(300))
        .until_cast();
    s.advance(1.s());
    let zombies = |s: &TestServer| {
        s.summons_of(und)
            .into_iter()
            .filter(|&unit| s.unit_view(unit).kind != dotaoss_proto::UnitKind::Ward)
            .count()
    };
    assert_eq!(zombies(&s), 1);
    s.hero(hunter).cast(Ab::SHADOW_WALK).until_cast();
    s.advance(1.5.s());
    s.observe(hunter).invisible.assert_true();
    assert_eq!(zombies(&s), 0);
}
