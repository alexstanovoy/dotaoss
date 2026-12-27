//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Buckler (`item_buckler`) and Recipe: Buckler (`item_recipe_buckler`).
//!
//! Build 7029 KV:
//! - `item_buckler`: cost `425`, `DOTA_ABILITY_BEHAVIOR_PASSIVE`, `armor = 2`,
//!   `bonus_aoe_armor = 1`, `bonus_aoe_radius = 1200` (`affected_by_aoe_increase = 1`).
//! - `item_recipe_buckler`: cost `250`, requires `item_ring_of_protection` (`175`; total `425`).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{EffectId as Ef, Fixed, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset, fixed,
};

/// Ring of Protection + Recipe: Buckler auto-combines into Buckler; holder gains `+2` passive
/// armor plus `+1` aura armor (`+3` total), nearby allied heroes gain `+1` aura armor, and
/// enemies gain `0`.
#[test]
fn buckler_recipe_auto_combines_and_grants_passive_plus_aura_armor() {
    let (mut s, [holder, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN),
        Seat::rad(HeroId::LINA).east(300),
        Seat::dire(HeroId::LINA).east(450),
    ])
    .passive()
    .build();

    // Standalone recipe grants 0 armor and no aura.
    s.hero(holder).item("item_recipe_buckler");
    s.advance(100.ms());
    s.observe(holder)
        .item("item_recipe_buckler")
        .has
        .assert_true();
    s.observe(holder).armor.assert_eq(fixed!(3));
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(7, 2));
    s.observe(ally)
        .has_effect(Ef::BUCKLER_EFFECT)
        .assert_false();

    // Adding Ring of Protection auto-combines with Recipe: Buckler into Buckler.
    s.hero(holder).item("item_ring_of_protection");
    s.advance(100.ms());
    s.observe(holder).item("item_buckler").has.assert_true();
    s.observe(holder)
        .item("item_recipe_buckler")
        .has
        .assert_false();
    s.observe(holder)
        .item("item_ring_of_protection")
        .has
        .assert_false();

    // Holder gets +2 passive + 1 aura = +3 armor (6.0), ally gets +1 (4.5), enemy gets 0 (3.5).
    s.observe(holder)
        .has_effect(Ef::BUCKLER_EFFECT)
        .assert_true();
    s.observe(holder).armor.assert_eq(fixed!(6));
    s.observe(ally).has_effect(Ef::BUCKLER_EFFECT).assert_true();
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(9, 2));
    s.observe(foe).has_effect(Ef::BUCKLER_EFFECT).assert_false();
    s.observe(foe).armor.assert_eq(Fixed::from_ratio(7, 2));
}

/// Buckler aura enforces the `1200u` radius boundary, lingers for `0.5s` on leaving, and
/// deduplicates across duplicate copies and multiple allied holders while stacking the
/// holder's `+2` passive armor.
#[test]
fn buckler_aura_radius_linger_and_dedup() {
    let (mut s, [h1, h2, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_buckler"),
        Seat::rad(HeroId::SVEN).east(2500),
        Seat::rad(HeroId::LINA).east(1150),
        Seat::dire(HeroId::PUDGE).east(3000),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // Inside 1200u (1150u): ally has Buckler aura (+1 armor -> 4.5).
    s.observe(ally).has_effect(Ef::BUCKLER_EFFECT).assert_true();
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(9, 2));

    // Move outside 1200u (1250u): aura lingers at 0.2s, gone by 0.7s (> 0.5s linger).
    s.hero(ally).at(arena_east(1250));
    s.advance(200.ms());
    s.observe(ally).has_effect(Ef::BUCKLER_EFFECT).assert_true();
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(9, 2));
    s.advance(500.ms());
    s.observe(ally)
        .has_effect(Ef::BUCKLER_EFFECT)
        .assert_false();
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(7, 2));

    // Dedup: second Buckler on holder stacks +2 passive armor (not aura); second allied holder
    // does not double-stack the +1 aura on ally.
    s.hero(h1).item("item_buckler");
    s.hero(h2).at(arena_east(200)).item("item_buckler");
    s.hero(ally).at(arena_east(300));
    s.advance(200.ms());

    // h1 has 3.0 base + 2 + 2 passive + 1 single aura = 8.0 armor.
    s.observe(h1).armor.assert_eq(fixed!(8));
    // ally still gets only +1 aura armor = 4.5 (not +2).
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(9, 2));
}

/// Gleipnir (`item_gungir`, `bonus_aoe = 60` -> `1260u`) widens Buckler's `bonus_aoe_radius`
/// (`1200u`, `affected_by_aoe_increase = 1`): ally at `1240u` receives the aura, while ally at
/// `1290u` does not.
#[test]
fn buckler_aura_radius_widens_with_gleipnir_aoe_bonus() {
    let (mut s, [_h1, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item("item_gungir")
            .item("item_buckler"),
        Seat::rad(HeroId::LINA).east(1150),
        Seat::dire(HeroId::PUDGE).east(3000),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // Control: inside base 1200u (1150u) -> receives Buckler aura (+1 armor -> 4.5).
    s.observe(ally).has_effect(Ef::BUCKLER_EFFECT).assert_true();
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(9, 2));

    // At 1240u (beyond base 1200u, inside widened 1260u): still receives Buckler aura (+1 -> 4.5).
    s.hero(ally).at(arena_east(1240));
    s.advance(700.ms());
    s.observe(ally).has_effect(Ef::BUCKLER_EFFECT).assert_true();
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(9, 2));

    // At 1290u (beyond widened 1260u): loses Buckler aura after 0.5s linger (armor -> 3.5).
    s.hero(ally).at(arena_east(1290));
    s.advance(700.ms());
    s.observe(ally)
        .has_effect(Ef::BUCKLER_EFFECT)
        .assert_false();
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(7, 2));
}

/// Buckler aura affects allied illusions (and illusions carrying Buckler emit the aura),
/// does NOT affect allied lane creeps, and is superseded by Assault Cuirass (`+5` aura).
#[test]
fn buckler_aura_illusions_creeps_and_assault_cuirass_supersession() {
    let (mut s, [holder, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item(ItemId::MANTA)
            .item("item_buckler"),
        Seat::rad(HeroId::LINA).east(300),
        Seat::dire(HeroId::PUDGE).east(2000),
    ])
    .passive()
    .build();

    let creep = s.spawn_demo_melee_creep(holder, Team::Radiant, arena_east(150));
    s.advance(100.ms());
    s.unit(creep).root_self(10.s()).disarm_self(10.s());
    s.hero(holder).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(holder, 0);
    s.advance(300.ms());

    // Allied lane creep does NOT receive Buckler aura; Manta illusion DOES.
    s.observe(creep)
        .has_effect(Ef::BUCKLER_EFFECT)
        .assert_false();
    s.observe(ill).has_effect(Ef::BUCKLER_EFFECT).assert_true();

    // Move hero far away while illusion stays near ally: illusion still emits Buckler aura.
    s.hero(holder).at(arena_east(-2500));
    s.advance(800.ms());
    s.observe(ally).has_effect(Ef::BUCKLER_EFFECT).assert_true();
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(9, 2));

    // Assault Cuirass (+5 aura) supersedes Buckler (+1 aura): ally gets 3.5 + 5 = 8.5 (17/2).
    // Sven returns north of the illusion left standing on his old spot, which blocks it on live.
    s.hero(holder).at(arena_offset(0, 400)).item("item_assault");
    s.advance(800.ms());
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(17, 2));
}

/// Live Dota 7029: Vladmir's Offering takes the place of the Buckler's aura (`+1` armor each), but
/// an aura it outranks runs out its half second first. The two add up until then: an allied L1 Lina
/// (`3.5` base armor) has `5.5` armor right after her ally gets a Vladmir's, and `4.5` from then on.
#[test]
fn buckler_aura_stacks_with_vladmirs_offering_aura() {
    let (mut s, [holder, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_buckler"),
        Seat::rad(HeroId::LINA).east(300),
        Seat::dire(HeroId::PUDGE).east(2000),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // Control (passes in both engines): Buckler alone gives ally 3.5 + 1 = 4.5 armor.
    s.observe(ally).has_effect(Ef::BUCKLER_EFFECT).assert_true();
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(9, 2));

    // Adding Vladmir's Offering (+1 armor aura): both are on until the Buckler's runs out.
    s.hero(holder).item("item_vladmir");
    s.advance(200.ms());
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(11, 2));
    s.advance(800.ms());
    s.observe(ally)
        .has_effect(Ef::BUCKLER_EFFECT)
        .assert_false();
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(9, 2));
}

/// Two allies with these items, and an L1 Lina (`3.5` base armor) who has just come into the reach of
/// both.
fn lina_comes_to_the_holders_of(bags: [&[&'static str]; 2]) -> (TestServer, SeatHandle) {
    let [first, second] = bags.map(|items| Seat::rad(HeroId::SVEN).items(items.iter().copied()));
    let (mut s, [_first, _second, lina, _foe]) = TestServer::arena([
        first,
        second.east(100),
        Seat::rad(HeroId::LINA).east(3500),
        Seat::dire(HeroId::PUDGE).east(5000),
    ])
    .passive()
    .build();
    s.advance(1.s());
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(7, 2));
    s.hero(lina).at(arena_east(300));
    (s, lina)
}

/// Whoever comes into the reach of Buckler and Vladmir's Offering at once has the armor of
/// Vladmir's alone from the start (live Dota 7.42a, `build 7029`).
#[test]
fn buckler_gives_way_to_vladmirs_in_a_later_slot_from_the_start() {
    let (mut s, lina) = lina_comes_to_the_holders_of([&["item_buckler", "item_vladmir"], &[]]);
    for _ in 0..8 {
        s.advance(100.ms());
        s.observe(lina).armor.assert_eq(Fixed::from_ratio(9, 2));
    }
}

#[test]
fn buckler_gives_way_to_vladmirs_of_a_later_holder_from_the_start() {
    let (mut s, lina) = lina_comes_to_the_holders_of([&["item_buckler"], &["item_vladmir"]]);
    for _ in 0..8 {
        s.advance(100.ms());
        s.observe(lina).armor.assert_eq(Fixed::from_ratio(9, 2));
    }
}

/// Dota's behaviour is wrong here: with Vladmir's in the earlier slot, or on the earlier hero, the
/// two auras add up for half a second. In dotaoss the order makes no difference.
#[test]
fn buckler_gives_way_to_vladmirs_in_an_earlier_slot_from_the_start() {
    let (mut s, lina) = lina_comes_to_the_holders_of([&["item_vladmir", "item_buckler"], &[]]);
    for _ in 0..8 {
        s.advance(100.ms());
        s.observe(lina)
            .armor
            .expect_dota_bug(
                "dota-742a-7029-buckler-stacks-with-an-earlier-vladmirs",
                "the auras add up for 0.5 s where Vladmir's comes before the Buckler",
            )
            .assert_eq(Fixed::from_ratio(9, 2));
    }
}

/// Dota's behaviour is wrong here too, as with the slots of one holder.
#[test]
fn buckler_gives_way_to_vladmirs_of_an_earlier_holder_from_the_start() {
    let (mut s, lina) = lina_comes_to_the_holders_of([&["item_vladmir"], &["item_buckler"]]);
    for _ in 0..8 {
        s.advance(100.ms());
        s.observe(lina)
            .armor
            .expect_dota_bug(
                "dota-742a-7029-buckler-stacks-with-an-earlier-vladmirs",
                "the auras add up for 0.5 s where Vladmir's comes before the Buckler",
            )
            .assert_eq(Fixed::from_ratio(9, 2));
    }
}

/// Buckler passive armor and aura ignore Mute and Break, drop on backpack/ground-drop/death
/// (aura after 0.5s linger), and obey the 6s backpack mute on unbackpack outside fountain.
#[test]
fn buckler_mute_break_backpack_drop_and_holder_death() {
    let (mut s, [holder, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_buckler"),
        Seat::rad(HeroId::LINA).east(300),
        Seat::dire(HeroId::PUDGE).east(2000),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // Mute and Break do not disable Buckler passive armor or aura.
    s.hero(holder).mute(2.s()).break_passives(2.s());
    s.advance(200.ms());
    s.observe(holder).muted.assert_true();
    s.observe(holder).broken.assert_true();
    s.observe(holder).armor.assert_eq(fixed!(6));
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(9, 2));

    // Backpack -> holder immediately loses +2 passive armor, aura expires after 0.5s linger.
    s.advance(2.s());
    s.hero(holder).backpack("item_buckler", 0);
    s.advance(100.ms());
    s.observe(holder).armor.assert_eq(fixed!(4));
    s.advance(600.ms());
    s.observe(holder).armor.assert_eq(fixed!(3));
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(7, 2));
    s.observe(ally)
        .has_effect(Ef::BUCKLER_EFFECT)
        .assert_false();

    // Wait >5s in backpack, then unbackpack -> muted 6s (still off at 2s), restored after 6.5s.
    s.advance(5.s());
    s.hero(holder).unbackpack("item_buckler", 0);
    s.advance(2.s());
    s.observe(holder).armor.assert_eq(fixed!(3));
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(7, 2));
    s.advance(4.5.s());
    s.observe(holder).armor.assert_eq(fixed!(6));
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(9, 2));

    // Drop adjacent -> holder loses passive immediately, aura gone after linger.
    s.hero(holder).drop_item("item_buckler", ARENA_WEST);
    s.advance(800.ms());
    s.observe(holder).item("item_buckler").has.assert_false();
    s.observe(holder).armor.assert_eq(fixed!(3));
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(7, 2));

    // Re-equip and kill holder -> aura expires from ally after 0.5s linger.
    s.hero(holder).item("item_buckler");
    s.advance(200.ms());
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(9, 2));
    s.hero(holder).suicide();
    s.advance(800.ms());
    s.observe(holder).alive.assert_false();
    s.observe(ally)
        .has_effect(Ef::BUCKLER_EFFECT)
        .assert_false();
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(7, 2));
}

/// Buckler aura affects allied Spirit Bear and Chen-persuaded creeps, and coexists with
/// Mekansm and Guardian Greaves (neither grants a competing armor aura in 7.42a, so Lina stays
/// at 3.5 + 1.0 = 4.5 armor with `modifier_item_buckler_effect` active).
#[test]
fn buckler_aura_on_spirit_bear_persuaded_creep_and_with_mekansm_and_greaves() {
    use dotaoss_proto::AbilityId as Ab;
    let (mut s, [holder, ld, chen, ally]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_buckler"),
        Seat::rad(HeroId::LONE_DRUID).east(200).level(7),
        Seat::rad(HeroId::CHEN)
            .offset(200, 200)
            .level(7)
            .learn(Ab::HOLY_PERSUASION, 4),
        Seat::rad(HeroId::LINA).east(300),
    ])
    .passive()
    .build();

    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(ld, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    let kobold = s.spawn_demo_neutral_at(
        chen,
        dotaoss_core::NeutralKind::Kobold,
        arena_offset(200, 120),
    );
    s.advance(100.ms());
    s.hero(chen)
        .cast_on(Ab::HOLY_PERSUASION, kobold)
        .until_cast();
    s.advance(400.ms());

    s.observe(bear).has_effect(Ef::BUCKLER_EFFECT).assert_true();
    s.observe(kobold)
        .has_effect(Ef::BUCKLER_EFFECT)
        .assert_true();

    // Equipping Mekansm or Guardian Greaves leaves Buckler's +1 armor aura intact (3.5 + 1 = 4.5).
    s.hero(holder).item("item_mekansm");
    s.advance(800.ms());
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(9, 2));
    s.observe(ally).has_effect(Ef::BUCKLER_EFFECT).assert_true();

    s.hero(holder).backpack("item_mekansm", 0);
    s.advance(300.ms());
    s.hero(holder).item("item_guardian_greaves");
    s.advance(800.ms());
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(9, 2));
    s.observe(ally).has_effect(Ef::BUCKLER_EFFECT).assert_true();
}
