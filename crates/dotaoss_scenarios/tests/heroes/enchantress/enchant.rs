//! Enchantress W — Enchant (`enchantress_enchant`, build 7029) + HotD/Overlord creep contract.

use dotaoss_core::NeutralKind;
use dotaoss_proto::{
    AbilityId as Ab, CreepTier, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team, TickRate,
    UnitKind,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, IntoItem, Seat, SeatHandle, TestServer, arena_east,
    arena_offset, offset,
};

use super::{ench_passive_vs, ench_vs, fx};

#[test]
fn enchantress_enchant_hero_rank_sweep_mana_cd_range_slow_duration_and_dispel() {
    let (mut s, [e, foe]) = ench_passive_vs(HeroId::SVEN, 450, 10, &[]);
    s.hero(foe).item("item_ghost");
    s.observe(e).max_mana.assert_eq(771);

    let ranks: [(u64, i32, i32, u64); 4] = [
        (30_000, 455, 2, 3_500),
        (24_000, 195, 1, 4_000),
        (18_000, 325, 2, 4_500),
        (12_000, 130, 1, 5_000),
    ];
    for (cd_ms, ms_num, ms_den, dur_ms) in ranks {
        s.hero(e).learn(Ab::ENCHANT, 1).refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.hero(foe).use_item("item_ghost").until_cast();
        s.observe(foe).ethereal.assert_true();

        s.hero(e).cast_on(Ab::ENCHANT, foe).until_cast();
        s.observe(e).mana.assert_eq(771 - 70);
        s.observe(e)
            .ability(Ab::ENCHANT)
            .cooldown
            .assert_tick_deadline(
                std::time::Duration::from_millis(cd_ms),
                TickRate::DOTA,
                "Enchant rank cooldown",
            );
        s.observe(foe).ethereal.assert_false();
        s.observe(foe).has_effect(Ef::ENCHANT_SLOW).assert_true();
        s.observe(foe)
            .move_speed
            .assert_ratio(ms_num, ms_den, "Enchant slow move speed");

        s.advance(std::time::Duration::from_millis(dur_ms - 300));
        s.observe(foe).has_effect(Ef::ENCHANT_SLOW).assert_true();
        s.advance(600.ms());
        s.observe(foe).has_effect(Ef::ENCHANT_SLOW).assert_false();
    }

    s.hero(e).refresh_hero(true, true);
    s.hero(foe).at(arena_east(780)).hold();
    s.hero(e).cast_on(Ab::ENCHANT, foe).until_cast();
    s.observe(foe).has_effect(Ef::ENCHANT_SLOW).assert_true();
}

#[test]
fn enchantress_enchant_bonus_attack_range_on_enchanted_ranged_creep() {
    // Probe whether R4 Enchant (+200 attack_range_bonus) allows an Enchanted Dire ranged creep
    // (base 500 attack range -> 700 vs Enchant-slowed hero) to attack Lion at 630u without moving!
    let (mut s, [e, foe]) = ench_vs(HeroId::LION, 630, 10, &[(Ab::ENCHANT, 4)]);
    s.hero(foe).item(ItemId::HEART);
    let ranged = s.spawn_demo_lane_creep(
        e,
        Team::Dire,
        UnitKind::CreepRanged,
        CreepTier::Normal,
        offset(ARENA_WEST, 0, 120),
    );
    s.unit(ranged).hold();
    s.hero(e).cast_on(Ab::ENCHANT, ranged).until_cast();
    s.unit(ranged).at(offset(ARENA_WEST, 0, 120)).hold();
    s.hero(e).refresh_hero(true, true);

    s.hero(e).cast_on(Ab::ENCHANT, foe).until_cast();
    s.observe(foe).has_effect(Ef::ENCHANT_SLOW).assert_true();
    let m1 = s.checkpoint();
    s.unit(ranged).attack(foe).until_hit_on(foe);
    s.unit(ranged).stop();
    s.observe_damage_since(m1, foe)
        .by_attack()
        .assert_in(Interval::data(
            "one hit of 81..=85, creep against hero, through 3 armor",
            47..=53,
        ));
    // If +200 range applies, ranged creep stayed at ARENA_WEST+(0,120) (dist 641u < 700u) without walking!
    s.observe(ranged).pos.assert_eq(offset(ARENA_WEST, 0, 120));
}

#[test]
fn enchantress_enchant_hero_interactions_dispel_status_resist_bkb_linkens_and_lotus() {
    let (mut s, [e, foe]) = ench_passive_vs(HeroId::SVEN, 450, 10, &[(Ab::ENCHANT, 4)]);
    s.hero(e).item("item_ghost");
    s.hero(foe)
        .item(ItemId::LINKENS_SPHERE)
        .item(ItemId::LOTUS_ORB)
        .item("item_black_king_bar")
        .item(ItemId::SANGE_AND_YASHA);

    // 1. Linken's Sphere blocks Enchant (no slow, Linken's goes on CD).
    s.hero(e).cast_on(Ab::ENCHANT, foe).until_cast();
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::ENCHANT_SLOW).assert_false();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "14 s less the 0.1 s since",
            13.8.s()..=14.s(),
        ));

    // 2. Status Resistance (Sange & Yasha 20%): 5.0s R4 slow -> 4.0s (active at 3.7s, gone at 4.3s).
    s.hero(e).refresh_hero(true, true);
    s.hero(e).cast_on(Ab::ENCHANT, foe).until_cast();
    s.observe(foe).has_effect(Ef::ENCHANT_SLOW).assert_true();
    s.advance(3700.ms());
    s.observe(foe).has_effect(Ef::ENCHANT_SLOW).assert_true();
    s.advance(600.ms());
    s.observe(foe).has_effect(Ef::ENCHANT_SLOW).assert_false();

    // 3. Basic Dispel (Lotus Orb self-cast) removes ENCHANT_SLOW immediately.
    s.hero(e).refresh_hero(true, true);
    s.hero(e).cast_on(Ab::ENCHANT, foe).until_cast();
    s.observe(foe).has_effect(Ef::ENCHANT_SLOW).assert_true();
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.observe(foe).has_effect(Ef::ENCHANT_SLOW).assert_false();

    // 4. Lotus Orb Echo Shell reflects Enchant onto Enchantress (slows & dispels Ghost Scepter).
    s.hero(e).refresh_hero(true, true);
    s.hero(e).use_item("item_ghost").until_cast();
    s.observe(e).ethereal.assert_true();
    s.hero(e).cast_on(Ab::ENCHANT, foe).until_cast();
    s.advance(100.ms());
    s.observe(e).has_effect(Ef::ENCHANT_SLOW).assert_true();
    s.observe(e).ethereal.assert_false();
    s.advance(5.2.s());

    // 5. BKB suppresses ENCHANT_SLOW effect (Sven keeps unslowed 325 * 1.1 = 357.5 MS).
    s.hero(e).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(e).try_cast_on(Ab::ENCHANT, foe).allow_rejected();
    s.advance(400.ms());
    s.observe(foe).move_speed.assert_ratio(
        715,
        2,
        "BKB suppresses Enchant slow on Sven (325 * 1.1 = 357.5)",
    );
}

#[test]
fn enchantress_enchant_creep_rank_sweep_stats_across_ranks() {
    let (mut s, [e, _]) = ench_passive_vs(HeroId::LION, 1200, 7, &[]);
    for (idx, (hp, dmg)) in [(455, 18), (530, 38), (605, 58), (680, 78)]
        .into_iter()
        .enumerate()
    {
        let k = s.spawn_demo_neutral_at(e, NeutralKind::Kobold, arena_east(200 + idx as i32 * 60));
        s.unit(k).hold();
        s.hero(e)
            .learn(Ab::ENCHANT, 1)
            .refresh_hero(true, true)
            .cast_on(Ab::ENCHANT, k)
            .until_cast();
        s.observe(k).max_hp.assert_eq(hp);
        s.observe(k).attack_damage.assert_eq(dmg);
    }
}

#[test]
fn enchantress_enchant_r1_xp_and_dominate_duration_45s() {
    let (mut s, [e, _]) = ench_passive_vs(HeroId::LION, 1200, 1, &[(Ab::ENCHANT, 1)]);
    let k = s.spawn_demo_neutral_at(e, NeutralKind::Kobold, arena_east(250));
    s.unit(k).hold();
    s.observe(e).xp.assert_eq(0);
    s.hero(e).cast_on(Ab::ENCHANT, k).until_cast();
    s.observe(e).xp.assert_eq(7);
    s.advance(44.s());
    s.observe(k).alive.assert_true();
    s.advance(1.5.s());
    s.observe(k).alive.assert_false();
}

#[test]
fn enchantress_enchant_cannot_recast_on_own_allied_creep() {
    // Control: R1 Enchant dominates enemy/neutral Kobold & grants 7 XP.
    // Live Dota 7029: re-casting Enchant on own allied Enchanted creep is rejected (cd stays 0).
    // DotaOSS accepts the recast and puts Enchant on 30s CD.
    let (mut s, [e, _]) = ench_passive_vs(HeroId::LION, 1200, 1, &[(Ab::ENCHANT, 1)]);
    let k = s.spawn_demo_neutral_at(e, NeutralKind::Kobold, arena_east(250));
    s.unit(k).hold();
    s.hero(e).cast_on(Ab::ENCHANT, k).until_cast();
    s.observe(e).xp.assert_eq(7);

    s.hero(e).refresh_hero(true, true);
    s.hero(e).try_cast_on(Ab::ENCHANT, k).allow_rejected();
    s.advance(500.ms());
    s.observe(e).ability(Ab::ENCHANT).cooldown.assert_eq(0.s());
    s.observe(e).xp.assert_eq(7);
}

#[test]
fn enchantress_enchant_level_requirements_ancient_siege_and_creep_hero() {
    // Lone Druid starts with Spirit Bear learned at level 1.
    let (mut s, [e, ld]) = ench_passive_vs(HeroId::LONE_DRUID, 450, 10, &[(Ab::ENCHANT, 1)]);

    let hellcaller = s.spawn_demo_neutral_at(e, NeutralKind::SatyrHellcaller, arena_east(250));
    s.unit(hellcaller).hold();
    s.hero(e)
        .try_cast_on(Ab::ENCHANT, hellcaller)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(hellcaller).max_hp.assert_eq(1100);
    s.observe(e).ability(Ab::ENCHANT).cooldown.assert_eq(0.s());

    let soul = s.spawn_demo_neutral_at(e, NeutralKind::SatyrSoulstealer, arena_east(-200));
    s.unit(soul).hold();
    s.hero(e).cast_on(Ab::ENCHANT, soul).until_cast();
    s.observe(soul).max_hp.assert_eq(775);

    s.hero(e)
        .learn(Ab::ENCHANT, 2)
        .refresh_hero(true, true)
        .cast_on(Ab::ENCHANT, hellcaller)
        .until_cast();
    s.observe(hellcaller).max_hp.assert_eq(1425);

    s.hero(e).learn(Ab::ENCHANT, 1).refresh_hero(true, true);
    let dragon = s.spawn_demo_neutral_at(e, NeutralKind::BlackDragon, arena_east(-300));
    s.unit(dragon).hold();
    s.hero(e).try_cast_on(Ab::ENCHANT, dragon).allow_rejected();
    s.advance(400.ms());
    s.observe(dragon).max_hp.assert_eq(2000);
    s.observe(e).ability(Ab::ENCHANT).cooldown.assert_eq(0.s());

    let siege = s.spawn_demo_lane_creep(
        e,
        Team::Dire,
        UnitKind::CreepSiege,
        CreepTier::Normal,
        offset(arena_east(250), 0, -140),
    );
    s.unit(siege).hold();
    s.hero(e).try_cast_on(Ab::ENCHANT, siege).allow_rejected();
    s.advance(400.ms());
    s.observe(e).ability(Ab::ENCHANT).cooldown.assert_eq(0.s());

    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned_by_template(ld, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(offset(arena_east(350), 0, 120)).hold();
    s.hero(e)
        .refresh_hero(true, true)
        .cast_on(Ab::ENCHANT, bear)
        .until_cast();
    s.observe(bear).has_effect(Ef::ENCHANT_SLOW).assert_true();
}

#[test]
fn enchantress_enchant_max_creeps_scepter_cap_eviction_and_owner_death() {
    let (mut s, [e, _]) = ench_passive_vs(HeroId::LION, 1200, 10, &[(Ab::ENCHANT, 4)]);
    let c1 = s.spawn_demo_neutral_at(e, NeutralKind::Kobold, arena_east(200));
    let c2 = s.spawn_demo_neutral_at(e, NeutralKind::Kobold, arena_east(300));
    let c3 = s.spawn_demo_neutral_at(e, NeutralKind::Kobold, arena_east(400));
    for c in [c1, c2, c3] {
        s.unit(c).hold();
    }

    s.hero(e).cast_on(Ab::ENCHANT, c1).until_cast();
    s.observe(c1).alive.assert_true();

    s.hero(e)
        .refresh_hero(true, true)
        .cast_on(Ab::ENCHANT, c2)
        .until_cast();
    s.advance(100.ms());
    s.observe(c1).alive.assert_false();
    s.observe(c2).alive.assert_true();

    s.hero(e).scepter().refresh_hero(true, true);
    s.hero(e).cast_on(Ab::ENCHANT, c3).until_cast();
    s.advance(100.ms());
    s.observe(c2).alive.assert_true();
    s.observe(c3).alive.assert_true();

    let c4 = s.spawn_demo_neutral_at(e, NeutralKind::Kobold, arena_east(500));
    s.unit(c4).hold();
    s.hero(e)
        .refresh_hero(true, true)
        .cast_on(Ab::ENCHANT, c4)
        .until_cast();
    s.advance(100.ms());
    s.observe(c2).alive.assert_false();
    s.observe(c3).alive.assert_true();
    s.observe(c4).alive.assert_true();

    s.hero(e).suicide();
    s.wait_death(e);
    s.advance(200.ms());
    s.observe(c3).alive.assert_true();
    s.observe(c4).alive.assert_true();
}

#[test]
fn enchantress_enchant_talents_buff_enchanted_creep_and_not_hero_at_level_zero() {
    // L10R (+5 armor), L15R (+30 AS), L20L (+200 HP & +30 dmg) buff Enchanted Kobold (880 HP,
    // 5 armor, 108 dmg) and do NOT buff Enchantress at Enchant level 0.
    let (mut s, [e, _]) = ench_passive_vs(HeroId::LION, 1200, 21, &[]);
    s.observe(e).ability(Ab::ENCHANT).level.assert_eq(0);
    s.observe(e).max_hp.assert_eq(1340);
    s.observe(e).attack_damage.assert_eq(128);
    s.hero(e)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<4>());
    s.advance(100.ms());
    s.observe(e).max_hp.assert_eq(1340);
    s.observe(e).attack_damage.assert_eq(128);

    s.hero(e).learn(Ab::ENCHANT, 4);
    let kobold = s.spawn_demo_neutral_at(e, NeutralKind::Kobold, arena_east(250));
    s.unit(kobold).hold();
    s.hero(e).cast_on(Ab::ENCHANT, kobold).until_cast();
    s.observe(kobold).max_hp.assert_eq(880);
    s.observe(kobold).armor.assert_eq(fx(5));
    s.observe(kobold).attack_damage.assert_eq(108);
}

#[test]
fn enchantress_enchant_talents_do_not_buff_enchantress_at_enchant_level_4() {
    // Live Dota 7029 keeps Enchantress at 1340 HP / 128 dmg / 11.17 armor after her Enchant talents,
    // which are for her creeps, in the natural order
    // (Enchant R4 learned first) as well as with the talents learned before Enchant.
    let (mut s, [e, _]) = ench_passive_vs(HeroId::LION, 1200, 21, &[(Ab::ENCHANT, 4)]);
    s.advance(100.ms());
    // Control (both engines): L21 Enchantress before the talents.
    s.observe(e).max_hp.assert_eq(1340);
    s.observe(e).attack_damage.assert_eq(128);

    s.hero(e)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<4>());
    s.advance(100.ms());
    s.observe(e).max_hp.assert_eq(1340);
    s.observe(e).attack_damage.assert_eq(128);
}

#[test]
fn enchantress_enchant_dominates_enemy_illusion() {
    // Conjure Image spawns strictly 1 illusion so cross-team targeting has zero ordinal ambiguity.
    let (mut s, [e, tb]) = ench_passive_vs(HeroId::TERRORBLADE, 450, 10, &[(Ab::ENCHANT, 4)]);
    s.hero(tb).learn(Ab::CONJURE_IMAGE, 1);
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(tb, 0);
    s.unit(ill).at(offset(arena_east(300), 0, 150)).hold();
    s.hero(e).cast_on(Ab::ENCHANT, ill).until_cast();
    s.observe(ill).has_effect(Ef::ENCHANT_SLOW).assert_false();
    s.observe(ill).alive.assert_true();
}

#[test]
fn enchantress_hotd_and_overlord_creep_hero_siege_lock_and_drop() {
    let (mut s, [e, ld, foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .items([ItemId::HELM_OF_THE_DOMINATOR, ItemId::HELM_OF_THE_OVERLORD])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LONE_DRUID)
            .east(400)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(offset(arena_east(400), 0, 140))
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned_by_template(ld, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(offset(arena_east(260), 0, 140)).hold();
    let siege = s.spawn_demo_lane_creep(
        e,
        Team::Dire,
        UnitKind::CreepSiege,
        CreepTier::Normal,
        arena_east(200),
    );
    s.unit(siege).hold();

    s.hero(e)
        .try_use_item_on(ItemId::HELM_OF_THE_OVERLORD, bear)
        .allow_rejected();
    s.hero(e)
        .try_use_item_on(ItemId::HELM_OF_THE_OVERLORD, siege)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(e)
        .item(ItemId::HELM_OF_THE_OVERLORD)
        .cooldown
        .assert_eq(0.s());

    let creep = s.spawn_demo_melee_creep(e, Team::Dire, offset(arena_east(250), 0, -140));
    s.unit(creep).hold();
    s.observe(e).xp.assert_eq(0);
    s.hero(e)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, creep)
        .until_cast();
    s.advance(100.ms());
    s.observe(e).xp.assert_in(Interval::data(
        "a melee creep's bounty, a point of rounding",
        27..=30,
    ));

    s.hero(e).refresh_hero(true, true);
    s.hero(foe).attack(creep).until_hit_on(creep);
    s.hero(foe).stop();
    s.advance(100.ms());
    s.observe(e)
        .item(ItemId::HELM_OF_THE_DOMINATOR)
        .cooldown
        .assert_in(Interval::data("3 s less the 0.1 s since", 2.8.s()..=3.s()));
    s.observe(e)
        .item(ItemId::HELM_OF_THE_OVERLORD)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn enchantress_hotd_drop_keeps_dominated_creep_alive() {
    // Control: HotD dominates Dire melee creep (alive == true, HotD dropped -> has == false).
    // Live Dota 7029 keeps the dominated creep alive when HotD is dropped on the ground.
    let (mut s, [e, _]) = ench_passive_vs(HeroId::LION, 1200, 1, &[]);
    s.hero(e).item(ItemId::HELM_OF_THE_DOMINATOR);
    let creep = s.spawn_demo_melee_creep(e, Team::Dire, arena_east(200));
    s.unit(creep).hold();
    s.hero(e)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, creep)
        .until_cast();
    s.advance(100.ms());
    s.observe(creep).alive.assert_true();

    s.hero(e)
        .drop_item(ItemId::HELM_OF_THE_DOMINATOR, ARENA_WEST);
    s.advance(1.s());
    s.observe(e)
        .item(ItemId::HELM_OF_THE_DOMINATOR)
        .has
        .assert_false();
    s.observe(creep).alive.assert_true();
}

/// Enchants `foe` from beside the west mark, 700 units away.
fn enchanted_foe(s: &mut TestServer, enchantress: SeatHandle, foe: SeatHandle) {
    s.hero(enchantress)
        .at(arena_offset(0, 150))
        .cast_on(Ab::ENCHANT, foe)
        .until_cast();
    s.observe(foe).has_effect(Ef::ENCHANT_SLOW).assert_true();
    s.advance(100.ms());
}

fn enchantress_and_pudge(item: impl IntoItem) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(20)
            .learn(Ab::ENCHANT, 4)
            .item(item),
        Seat::dire(HeroId::PUDGE)
            .east(700)
            .level(20)
            .item(ItemId::HEART),
    ])
    .passive()
    .build()
}

/// Enchantress and her units gain 200 attack range against the enchanted at rank 4.
#[test]
#[ignore = "pv3 RED: Enchantress's illusion has Enchant's attack range too (live it strikes from 700; dotaoss it walks)"]
fn enchant_bonus_range_reaches_an_illusion_of_enchantress() {
    let (mut s, [enchantress, foe]) = enchantress_and_pudge(ItemId::MANTA);
    s.hero(enchantress).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let image = s.illusion(enchantress, 0);
    s.unit(image).at(arena_east(0)).hold();
    enchanted_foe(&mut s, enchantress, foe);
    s.unit(image).attack(foe);
    s.advance(700.ms());
    s.observe(image).pos.assert_eq(arena_east(0));
}

#[test]
#[ignore = "pv3 RED: a creep Enchantress took with a Helm has Enchant's attack range too (live it strikes from 700; dotaoss it walks)"]
fn enchant_bonus_range_reaches_a_creep_taken_with_a_helm() {
    let (mut s, [enchantress, foe]) = enchantress_and_pudge("item_helm_of_the_dominator");
    let priest = s.spawn_demo_neutral_at(
        enchantress,
        NeutralKind::ForestTrollHighPriest,
        arena_east(150),
    );
    s.advance(100.ms());
    s.hero(enchantress)
        .use_item_on("item_helm_of_the_dominator", priest)
        .until_cast();
    s.advance(200.ms());
    s.unit(priest).at(arena_east(0)).hold();
    enchanted_foe(&mut s, enchantress, foe);
    s.unit(priest).attack(foe);
    s.advance(700.ms());
    s.observe(priest).pos.assert_eq(arena_east(0));
}

/// Takes the level 10, 15 and 20 talents of Enchant.
fn take_enchant_talents(s: &mut TestServer, enchantress: SeatHandle) {
    s.hero(enchantress)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<4>());
    s.advance(100.ms());
}

fn enchantress_before_her_talents() -> (TestServer, SeatHandle) {
    let (mut s, [enchantress, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(21)
            .learn(Ab::ENCHANT, 4),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    (s, enchantress)
}

/// The texts of the three Enchant talents end with "for Enchantress and her units".
#[test]
#[ignore = "pv3 RED: Enchant's talents give Enchantress herself armor and damage (live 158 damage; dotaoss 128)"]
fn enchant_talents_give_enchantress_armor_and_damage() {
    let (mut s, enchantress) = enchantress_before_her_talents();
    s.observe(enchantress).attack_damage.assert_eq(128);
    s.observe(enchantress).armor.assert_lt(Fixed::from_int(12));
    take_enchant_talents(&mut s, enchantress);
    s.observe(enchantress).attack_damage.assert_eq(128 + 30);
    s.observe(enchantress).armor.assert_ge(Fixed::from_int(16));
}

#[test]
#[ignore = "pv3 RED: Enchant's talent gives Enchantress herself 200 health (by its text; live errs too, 1340 health)"]
fn enchant_talent_gives_enchantress_its_health() {
    let (mut s, enchantress) = enchantress_before_her_talents();
    s.observe(enchantress).max_hp.assert_eq(1340);
    take_enchant_talents(&mut s, enchantress);
    s.observe(enchantress).max_hp.assert_eq(1340 + 200);
}
