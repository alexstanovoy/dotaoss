//! Section E: E — Chaos Strike (`chaos_knight_chaos_strike`).

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::ck_vs_pudge;
use dotaoss_proto::Inflictor;

#[test]
fn chaos_strike_crit_lifesteal_vs_bkb_and_break_suppression() {
    // 1. R4 Chaos Strike (33.33% PRD chance, 120%..270% crit, 60% lifesteal):
    //    Pierces BKB (`pierces_immunity = true`)!
    //    Give CK Moon Shard + Hyperstone for fast hits over 4.0s (~10+ attacks -> guaranteed multiple crits
    //    & large HP gain vs Broken control which heals only base HP regen ~28 HP!).
    let (mut s, [ck, pudge]) = ck_vs_pudge(15, &[(Ab::CHAOS_STRIKE, 4)], 120);
    s.hero(ck)
        .item("item_moon_shard")
        .item("item_hyperstone")
        .set_vitals(Some(300), None);
    s.hero(pudge)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item("item_black_king_bar");
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());

    let hp0 = s.observe(ck).hp;
    let m = s.checkpoint();
    s.hero(ck).attack(pudge);
    s.advance(4.s());
    s.hero(ck).stop();
    // 10+ hits with 33% crit (avg ~195%) -> ~1300..2200 dmg, lifesteal ~250..700 HP (vs ~28 regen!).
    s.observe_damage_since(m, pudge).assert_in(Interval::data(
        "R4 Chaos Strike 4s attack dmg vs BKB",
        800..=2600,
    ));
    (s.observe(ck).hp - hp0).assert_in(Interval::data(
        "R4 Chaos Strike 4s lifesteal + regen vs BKB",
        180..=900,
    ));

    // 2. Break completely suppresses Chaos Strike crit AND lifesteal!
    let (mut s2, [ck2, pudge2]) = ck_vs_pudge(15, &[(Ab::CHAOS_STRIKE, 4)], 120);
    s2.hero(ck2)
        .item("item_moon_shard")
        .item("item_hyperstone")
        .break_passives(5.s())
        .set_vitals(Some(300), None);
    s2.hero(pudge2).item(ItemId::HEART).item(ItemId::HEART);
    s2.advance(100.ms());

    let hp_b = s2.observe(ck2).hp;
    s2.hero(ck2).attack(pudge2);
    s2.advance(3.5.s());
    s2.hero(ck2).stop();
    // Under Break: 0 lifesteal, only L15 CK base regen (~7.0/s * 3.5s = ~24 HP)!
    (s2.observe(ck2).hp - hp_b).assert_in(Interval::data(
        "Broken CK gets 0 Chaos Strike lifesteal (regen only)",
        18..=36,
    ));
}

#[test]
fn chaos_strike_l10r_lifesteal_l25r_chance_creep_penalty_and_skadi_anti_heal() {
    // 1. L10R TalentSlot::of::<1>() (+30% -> 90% lifesteal) + L25R TalentSlot::of::<7>() (+10% -> 43.33% chance)
    //    vs Skadi (-50% restoration reduction) & Holy Locket (ignored by lifesteal)!
    let (mut s, [ck, pudge, sven]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(25)
            .learn(Ab::CHAOS_STRIKE, 4)
            .item("item_moon_shard")
            .item("item_hyperstone")
            .item("item_holy_locket")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .item("item_skadi")
            .held()
            .no_auto_attack(),
    ])
    .facing_each_other()
    .build();
    s.hero(ck)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<7>());
    s.hero(ck).set_vitals(Some(200), None);
    s.advance(100.ms());

    // Without Skadi: 8 s of 90% lifesteal. At least 14 attacks at 43.33% all miss their crit 1 time
    // in 2800; one crit of 120% gives 130 HP and the regeneration 92, his 2300 max HP is the top.
    let hp0 = s.observe(ck).hp;
    s.hero(ck).attack(pudge);
    s.advance(8.s());
    s.hero(ck).stop();
    (s.observe(ck).hp - hp0).assert_in(Interval::data(
        "L10R+L25R 90% lifesteal over 8 s, one crit at least",
        200..=2300,
    ));

    // With Eye of Skadi (-50% restoration reduction) applied by Sven: still heals, clearly reduced!
    s.hero(sven).at(offset(ARENA_WEST, 0, 120));
    s.hero(ck).set_vitals(Some(200), None);
    s.advance(100.ms());
    s.hero(sven).attack(ck).until_hit_on(ck);
    s.hero(sven).stop();
    let hp_sk = s.observe(ck).hp;
    s.hero(ck).attack(pudge);
    s.advance(8.s());
    s.hero(ck).stop();
    // Half of the regeneration (46 HP) and of one crit at least (65 HP).
    (s.observe(ck).hp - hp_sk).assert_in(Interval::data(
        "Skadi -50% reduces Chaos Strike lifesteal",
        100..=2300,
    ));

    // 2. Chaos Strike lifesteals on enemy lane creeps (at 60% creep efficacy -> still heals > regen)!
    let (mut s2, [ck2, _pudge2]) = ck_vs_pudge(15, &[(Ab::CHAOS_STRIKE, 4)], 900);
    s2.hero(ck2)
        .item("item_moon_shard")
        .item("item_hyperstone")
        .set_vitals(Some(300), None);
    let creep = s2.spawn_demo_melee_creep(ck2, Team::Dire, arena_east(120));
    s2.unit(creep).hold();
    s2.advance(100.ms());
    let hp_c = s2.observe(ck2).hp;
    s2.hero(ck2).attack(creep);
    s2.wait_death(creep);
    s2.advance(100.ms());
    // 550 HP creep: on a crit, 36% of ~200+ dmg = ~70..220 heal (+ ~15 regen) vs ~15 regen if 0!
    (s2.observe(ck2).hp - hp_c).assert_in(Interval::data(
        "Chaos Strike creep kill lifesteal",
        45..=320,
    ));
}

#[test]
fn chaos_strike_illusions_inherit_crit_and_lifesteal() {
    // Phantasm illusion inherits Chaos Strike crit & lifesteal!
    let (mut s, [ck, pudge]) = ck_vs_pudge(18, &[(Ab::CHAOS_STRIKE, 4), (Ab::PHANTASM, 3)], 600);
    s.hero(ck).item("item_moon_shard");
    s.hero(pudge)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART);
    s.hero(ck).cast(Ab::PHANTASM).until_cast();
    s.advance(0.7.s());
    let ill0 = s.illusion(ck, 0);
    let ill1 = s.illusion(ck, 1);
    let ill2 = s.illusion(ck, 2);
    s.unit(ill0).hold();
    s.unit(ill1).hold();
    s.unit(ill2).hold();
    s.unit(ill0).at(arena_east(480)).set_vitals(Some(400), None);
    s.advance(100.ms());

    let hp0 = s.observe(ill0).hp;
    s.unit(ill0).attack(pudge);
    s.advance(4.s());
    s.unit(ill0).hold();
    // Illusion base regen over 4s is ~30 HP; with R4 Chaos Strike (60% lifesteal) heals ~200..900 HP!
    (s.observe(ill0).hp - hp0).assert_in(Interval::data(
        "Phantasm illusion Chaos Strike lifesteal over 4s",
        140..=1100,
    ));
}

/// A creep-hero counts as a hero for lifesteal: the critical strike heals 60% of its damage, not
/// the 36% of a creep.
#[test]
#[ignore = "pv3 RED: Chaos Strike steals off a Spirit Bear at the rate of a creep"]
fn chaos_strike_steals_its_full_share_off_a_spirit_bear() {
    let (mut s, [knight, druid]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(7)
            .skills(&[(Ab::CHAOS_STRIKE, 4)])
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LONE_DRUID)
            .east(700)
            .level(18)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(130)).hold();
    s.unit(bear).disarm_self(120.s());

    let stolen = (0..40).find_map(|_| {
        s.set_hp(knight, 300);
        s.set_hp(bear, 1_500);
        let mark = s.checkpoint();
        s.hero(knight).attack(bear).until_hit_on(bear);
        s.hero(knight).stop();
        let healed = s.healed_on_by(knight, knight, Inflictor::Ability(Ab::CHAOS_STRIKE), mark);
        let dealt = s
            .observe_damage_since(mark, bear)
            .by_attack()
            .total()
            .value();
        (healed > 0).then_some((healed, dealt))
    });
    let (healed, dealt) = stolen.expect("a critical strike in 40 blows");
    let share = healed * 100 / dealt;
    assert!(
        (58..=61).contains(&share),
        "Chaos Strike healed {healed} of {dealt} dealt to a Spirit Bear: {share}%, not 60%"
    );
}
