//! Astral Imprisonment (W) scenarios for Outworld Destroyer.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, offset,
};

use super::{fx, od_passive_vs_axe, od_vs_axe, use_bkb};

#[test]
fn od_astral_imprisonment_all_ranks_status_ms100_mana_steal_and_talents() {
    // Astral Imprisonment R1..R4:
    // mana: 150, cd: 18/16/14/12, cast_range: 650 (+100 L10R TalentSlot::of::<1>() -> 750),
    // prison_duration: 1.75/2.5/3.25/4.0s, damage: 90/180/270/360 Magical on expiry,
    // mana_capacity_steal: 16/19/22/25% (+12% L20L TalentSlot::of::<4>() -> 37%), duration: 30/40/50/60s,
    // target statuses: invulnerable=true, invisible=false, move_speed=100, undispellable, preserves victim cur mana!
    // L20 OD INT = 109 -> max_mana = 1383.
    // L1 Lion (19 INT -> max_mana 303, MR 27.375% -> 0.72625):
    //   R1 90 -> 65, R2 180 -> 131, R3 270 -> 196, R4 360 -> 261!
    let (mut s, [od, foe]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER).level(20),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.observe(od).max_mana.assert_eq(1383);
    s.observe(foe).max_mana.assert_eq(303);

    for (rank_i, (cd_s, dur_ms, exp_dmg)) in [
        (18u64, 1750u64, 65i32),
        (16, 2500, 131),
        (14, 3250, 196),
        (12, 4000, 261),
    ]
    .into_iter()
    .enumerate()
    {
        s.hero(od)
            .learn(Ab::ASTRAL_IMPRISONMENT, 1)
            .refresh_hero(true, true);
        s.hero(foe).set_pools(100, 50);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(od)
            .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
            .until_cast();
        s.observe(od)
            .ability(Ab::ASTRAL_IMPRISONMENT)
            .cooldown
            .assert_in(Interval::data(
                "Astral Imprisonment rank CD",
                (cd_s * 1000 - 200).ms()..=(cd_s * 1000).ms(),
            ));

        // Mid-banishment: invulnerable=true, invisible=false, move_speed=100, 0 damage yet, survives Strong Dispel!
        s.advance(400.ms());
        s.observe(foe).invulnerable.assert_true();
        s.observe(foe).invisible.assert_false();
        s.observe(foe).move_speed.assert_eq(fx(100));
        if rank_i == 0 {
            s.observe(foe).mana.assert_in(Interval::data(
                "Victim cur mana preserved on R1 steal (~151)",
                150..=156,
            ));
        }
        s.observe_damage_since(m, foe)
            .by_ability(Ab::ASTRAL_IMPRISONMENT)
            .assert_eq(0);
        s.hero(foe).dispel(true, false);
        s.advance(100.ms());
        s.observe(foe).invulnerable.assert_true();

        // Post-expiry: unbanished and exact Magical damage dealt!
        s.advance((dur_ms - 250).ms());
        s.observe(foe).invulnerable.assert_false();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::ASTRAL_IMPRISONMENT)
            .assert_in(Interval::data(
                "Astral Imprisonment rank Magical dmg",
                (exp_dmg - 3)..=(exp_dmg + 3),
            ));
    }

    // L10R (+100 cast range: 650 -> 750) casts at 710u without walking, AND L20L (+12% -> 37% mana steal)!
    s.hero(od)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(710)).hold().set_pools(100, 100);
    s.advance(100.ms());
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    s.observe(od).pos.assert_eq(ARENA_WEST);
    s.observe(od)
        .has_effect(Ef::ASTRAL_MANA_STEAL_BUFF)
        .assert_true();
    s.observe(foe)
        .has_effect(Ef::ASTRAL_MANA_STEAL_DEBUFF)
        .assert_true();
}

#[test]
fn od_astral_imprisonment_shard_ally_movement_and_aoe_gleipnir() {
    // Shard:
    // 1. Self/ally Astral allows moving while banished (stunned=false, invulnerable=true, invisible=false,
    //    move_speed = 315 * 0.70 = 220.5!).
    // 2. Deals 360 AoE Magical damage in 300u radius (widened to 360u by Gleipnir!) around exiting target!
    let (mut s, [od, foe]) = od_passive_vs_axe(10, &[(Ab::ASTRAL_IMPRISONMENT, 4)], 340);
    s.hero(od).shard();
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    // 1. Bare Shard 300u AoE (+24 hull = 324u): misses Axe at 340u while OD stays at ARENA_WEST,
    // AND verify Shard ally movement speed 220.5 and actual displacement!
    let m0 = s.checkpoint();
    s.hero(od).cast_on(Ab::ASTRAL_IMPRISONMENT, od).until_cast();
    s.advance(200.ms());
    s.observe(od).invulnerable.assert_true();
    s.observe(od).invisible.assert_false();
    s.observe(od).stunned.assert_false();
    s.observe(od).move_speed.assert_in(Interval::data(
        "Shard ally Astral 70% MS (315 * 0.70 = 220.5)",
        fx(220)..=fx(221),
    ));

    // Move north 150u while banished (stay >324u from Axe at (340, 0)), verify moved, then exit -> 0 dmg to Axe!
    s.hero(od).move_to(offset(ARENA_WEST, 0, 150));
    s.advance(0.8.s());
    s.observe(od).pos.assert_outside(ARENA_WEST, fx(80));
    s.advance(3.4.s());
    s.observe(od).invulnerable.assert_false();
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::ASTRAL_IMPRISONMENT)
        .assert_eq(0);

    // 2. With Gleipnir (+60 -> 360u + 24 hull = 384u): self-Astral at ARENA_WEST hits Axe at 340u (~262)!
    s.hero(od).stop();
    s.advance(100.ms());
    s.hero(od)
        .at(ARENA_WEST)
        .hold()
        .item("item_gungir")
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(od).cast_on(Ab::ASTRAL_IMPRISONMENT, od).until_cast();
    s.advance(4.2.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::ASTRAL_IMPRISONMENT)
        .assert_in(Interval::data(
            "Gleipnir 360u Shard Astral AoE hits at 340u (~262)",
            258..=266,
        ));
}

#[test]
fn od_astral_imprisonment_linkens_lotus_and_kaya_drop_dynamic() {
    // 1. Linken's Sphere blocks Astral Imprisonment!
    // 2. Lotus Orb reflects Astral Imprisonment even past reflector's base cast range (OD L10R 720u)!
    // 3. Kaya dropped mid-4.0s banishment: expiry damage evaluates Kaya dynamically (~262 bare vs ~278 Kaya)!
    let (mut s, [od, foe]) = od_vs_axe(10, &[(Ab::ASTRAL_IMPRISONMENT, 4)], 720);
    s.hero(od).talent(TalentSlot::of::<1>()).item(ItemId::KAYA);
    s.hero(foe)
        .item(ItemId::LINKENS_SPHERE)
        .item(ItemId::LOTUS_ORB)
        .item(ItemId::HEART);
    s.advance(100.ms());

    // 1. Linken's blocks Astral!
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    s.advance(200.ms());
    s.observe(foe).invulnerable.assert_false();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's triggered (~14s CD)",
            12.0.s()..=14.0.s(),
        ));

    // 2. Lotus Orb reflects Astral from 720u (past Axe's base 650u range)!
    s.hero(od).refresh_hero(true, true);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    s.advance(200.ms());
    s.observe(foe).invulnerable.assert_true();
    s.observe(od).invulnerable.assert_true();
    s.advance(4.2.s());

    // 3. Kaya drop during 4.0s banishment (Axe drops Linken's -> 18 INT -> 27.25% MR -> 0.7275):
    // 360 * 0.7275 = ~262 bare vs ~278 Kaya!
    s.hero(foe)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(760));
    s.advance(0.4.s());
    s.hero(od).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    let m_kaya = s.checkpoint();
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    s.hero(od)
        .drop_item(ItemId::KAYA, offset(ARENA_WEST, -60, 0));
    s.advance(4.2.s());
    s.observe_damage_since(m_kaya, foe)
        .by_ability(Ab::ASTRAL_IMPRISONMENT)
        .assert_in(Interval::data(
            "Astral expiry after dropping Kaya mid-banish (dynamic ~262)",
            258..=266,
        ));
}

#[test]
fn od_astral_imprisonment_cast_on_bkb_enemy_commits_without_banishing() {
    // Positive control: R4 Astral on non-BKB Axe commits (12s CD) and banishes (invulnerable=true).
    // Under BKB (Debuff Immunity), live Dota 7029 still allows targeting & casting Astral on
    // enemies (spending mana & putting Astral on 12s CD ~11.7s while not banishing)!
    let (mut s, [od, foe]) = od_vs_axe(10, &[(Ab::ASTRAL_IMPRISONMENT, 4)], 450);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    // Control: normal cast commits and banishes!
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    s.advance(200.ms());
    s.observe(foe).invulnerable.assert_true();
    s.observe(od)
        .ability(Ab::ASTRAL_IMPRISONMENT)
        .cooldown
        .assert_in(Interval::data(
            "Control: R4 Astral CD (~11.8s)",
            11.4.s()..=12.0.s(),
        ));
    s.advance(4.0.s());

    // Under BKB: cast commits (~11.7s CD) without banishing!
    s.hero(od).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    use_bkb(&mut s, foe);
    s.hero(od)
        .try_cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
        .allow_rejected();
    s.advance(0.6.s());
    s.observe(foe).invulnerable.assert_false();
    s.observe(od)
        .ability(Ab::ASTRAL_IMPRISONMENT)
        .cooldown
        .assert_in(Interval::data(
            "Astral cast on BKB enemy commits the R4 12s CD, read 0.6s after the order (live act 11.7s)",
            11.5.s()..=11.9.s(),
        ));
}

#[test]
fn od_astral_mana_steal_rounds_to_nearest_whole_max_mana() {
    // Positive controls: pre-cast max_mana OD 735 (L7, 55 INT) / Axe 591 (43 INT with Mystic
    // Staff). R1 steals 16% of 591 = 94.56 -> 95 (OD 830, Axe 496). (R4's 25% of 291 = 72.75 shows
    // the same rounding: 218 left.)
    let (mut s, [od, foe]) = od_passive_vs_axe(7, &[(Ab::ASTRAL_IMPRISONMENT, 1)], 400);
    s.hero(foe).item("item_mystic_staff");
    s.advance(100.ms());
    s.observe(od).max_mana.assert_eq(735);
    s.observe(foe).max_mana.assert_eq(591);
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    s.advance(2.2.s());
    s.observe(od).max_mana.assert_in(Interval::data(
        "OD 735 + round(0.16 x 591 = 94.56) = 830",
        830..=830,
    ));
    s.observe(foe).max_mana.assert_in(Interval::data(
        "Axe 591 - round(0.16 x 591 = 94.56) = 496",
        496..=496,
    ));
}

#[test]
fn od_astral_mana_steal_debuff_suppressed_by_bkb() {
    // Positive control: R4 Astral Imprisonment steals 25% of L1 Axe's 291 max_mana (291 -> 218).
    // Activating BKB on Axe suppresses the mana-capacity drain debuff on live Dota 7029 (restoring
    // 291 max_mana)!
    let (mut s, [od, foe]) = od_vs_axe(10, &[(Ab::ASTRAL_IMPRISONMENT, 4)], 450);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(foe).max_mana.assert_eq(291);

    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    s.advance(4.2.s());
    s.observe(foe).max_mana.assert_in(Interval::data(
        "Control: Axe 291 - round(0.25 x 291 = 72.75) = 218",
        218..=218,
    ));

    use_bkb(&mut s, foe);
    s.advance(100.ms());
    s.observe(foe).max_mana.assert_eq(291);
}

#[test]
fn od_astral_mana_steal_clears_on_death_and_respawn() {
    // Control: R1 Astral Imprisonment steals 16% of L1 Axe's 591 max_mana (735 -> 830, 591 ->
    // 496). On live Dota 7029, death clears the Astral mana-capacity steal buffs/debuffs
    // (max_mana returns to 735 / 591)!
    let (mut s, [od, foe]) = od_passive_vs_axe(7, &[(Ab::ASTRAL_IMPRISONMENT, 1)], 400);
    s.hero(foe).item("item_mystic_staff");
    s.advance(100.ms());
    // L7 OD INT = 30 + 6*4.2 = 55.2 (55) -> max_mana 735.
    // L1 Axe (18 + 25 Mystic Staff = 43 INT -> max_mana 591). R1 16% steal = ~94.56 (591 -> 496, 735 -> 830)!
    s.observe(od).max_mana.assert_eq(735);
    s.observe(foe).max_mana.assert_eq(591);

    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    s.advance(2.2.s());
    s.observe(od).max_mana.assert_in(Interval::data(
        "Control: OD 735 + round(0.16 x 591 = 94.56) = 830",
        830..=830,
    ));
    s.observe(foe).max_mana.assert_in(Interval::data(
        "Control: Axe 591 - round(0.16 x 591 = 94.56) = 496",
        496..=496,
    ));

    // Kill foe FIRST (while OD is alive), then self-hit OD, and immediately respawn BOTH heroes!
    s.set_hp(foe, 10);
    s.hit(od, foe, 500, DamageKind::Pure);
    s.wait_death(foe);
    s.set_hp(od, 10);
    s.hit(od, od, 500, DamageKind::Pure);
    s.wait_death(od);
    s.hero(od).respawn();
    s.hero(foe).respawn();
    s.advance(200.ms());

    s.observe(od)
        .has_effect(Ef::ASTRAL_MANA_STEAL_BUFF)
        .assert_false();
    s.observe(foe)
        .has_effect(Ef::ASTRAL_MANA_STEAL_DEBUFF)
        .assert_false();
    s.observe(od).max_mana.assert_eq(735);
    s.observe(foe).max_mana.assert_eq(591);
    let _ = Vec2::ZERO;
}

#[test]
fn od_astral_imprisonment_banishes_debuff_immune_ally() {
    let (mut s, [od, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(12)
            .learn(Ab::ASTRAL_IMPRISONMENT, 4),
        Seat::rad(HeroId::SVEN)
            .east(250)
            .level(10)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::AXE)
            .east(450)
            .level(10)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control 1: Astral Imprisonment banishes an ordinary ally.
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, ally)
        .until_cast();
    s.advance(150.ms());
    s.observe(ally).invulnerable.assert_true();
    s.advance(4.2.s());
    s.observe(ally).invulnerable.assert_false();

    // Control 2: Astral Imprisonment does NOT banish a BKB'd enemy.
    s.hero(od).refresh_hero(true, true);
    use_bkb(&mut s, foe);
    s.hero(od).cast_on(Ab::ASTRAL_IMPRISONMENT, foe);
    s.advance(400.ms());
    s.observe(foe).invulnerable.assert_false();

    // Subject: Astral Imprisonment DOES banish a BKB'd ally.
    s.hero(od).refresh_hero(true, true);
    use_bkb(&mut s, ally);
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, ally)
        .until_cast();
    s.advance(150.ms());
    s.observe(ally).invulnerable.assert_true();
}

fn astral_on_a_resistant_lina(rank: u8) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [od, lina]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(20)
            .learn(Ab::ASTRAL_IMPRISONMENT, rank)
            .passive(),
        // 16% Status Resistance.
        Seat::dire(HeroId::LINA)
            .east(300)
            .level(20)
            .item("item_sange_and_yasha")
            .passive(),
    ])
    .build();
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, lina)
        .until_cast();
    s.advance(100.ms());
    s.observe(lina).invulnerable.assert_true();
    (s, [od, lina])
}

/// Status Resistance shortens the prison of an enemy: 4 s at 16% are 3.36 s.
#[test]
#[ignore = "pv3 RED: Status Resistance shortens Astral Imprisonment (live 101 ticks of 120 at 16%)"]
fn astral_imprisonment_is_shortened_by_status_resistance() {
    let (mut s, [_od, lina]) = astral_on_a_resistant_lina(4);
    s.advance(3.s());
    s.observe(lina).invulnerable.assert_true();
    s.advance(500.ms());
    s.observe(lina).invulnerable.assert_false();
}

/// Status Resistance shortens how long the victim goes without the stolen mana, 30 s to 25.2 s,
/// and leaves the thief his full time.
#[test]
#[ignore = "pv3 RED: Status Resistance shortens the loss of max mana to Astral Imprisonment (live 756 ticks of 900 at 16%)"]
fn astral_mana_loss_is_shortened_by_status_resistance() {
    let (mut s, [od, lina]) = astral_on_a_resistant_lina(1);
    // 16% of Lina's 1323 is 212.
    s.observe(lina).max_mana.assert_eq(1323 - 212);
    s.advance(24.s());
    s.observe(lina).max_mana.assert_eq(1323 - 212);
    s.advance(3.s());
    s.observe(od)
        .has_effect(Ef::ASTRAL_MANA_STEAL_BUFF)
        .assert_true();
    s.observe(lina).max_mana.assert_eq(1323);
}
