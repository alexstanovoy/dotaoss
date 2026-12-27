//! Genuinely non-VScript-oracle-replayable legacy tests for Crystal Maiden:
//! - Fog / flying vision (`.all_vision(false)`) for Crystal Nova and Frostbite True Sight
//! - Ability Draft + Eldwurm's Edda
//! - Crystal Clone statue Midas / Dominator / Overlord gold refusal

use dotaoss_proto::{AbilityId as Ab, DraftedKit, EffectId as Ef, HeroId, ItemId, SlotId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatSpec, TestServer, arena_east, dist_units, offset,
};

use dotaoss_scenarios::helpers::vs_pudge;

#[test]
fn crystal_nova_flying_vision_persists_when_cm_leaves() {
    let (mut s, [c, foe]) = vs_pudge(HeroId::CRYSTAL_MAIDEN, 500, 15, &[(Ab::CRYSTAL_NOVA, 4)]);
    s.all_vision(false);
    let fpos = s.view(foe).pos;
    s.hero(c).cast_on(Ab::CRYSTAL_NOVA, fpos).until_cast();
    s.hero(c).at(arena_east(-2500)).hold();
    s.advance(100.ms());
    assert!(s.view_of(c).seat_hero(foe).is_some());
}

#[test]
fn frostbite_true_sight_reveals_shadow_blade() {
    let (mut s, [c, foe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(15)
            .learn(Ab::FROSTBITE, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item(ItemId::SHADOW_BLADE)
            .held(),
    ])
    .build();
    s.all_vision(false);
    s.hero(c).cast_on(Ab::FROSTBITE, foe).until_cast();
    s.expect_effect(foe, Ef::FROSTBITE);
    s.hero(foe).use_item(ItemId::SHADOW_BLADE);
    s.advance(0.6.s());
    assert!(s.view_of(c).seat_hero(foe).is_some());
}

#[test]
fn crystal_clone_statue_rejects_midas_dominator_overlord_and_shatters_on_own_frostbite() {
    let items = [
        ItemId::HAND_OF_MIDAS,
        ItemId::HELM_OF_THE_DOMINATOR,
        ItemId::HELM_OF_THE_OVERLORD,
    ];
    let (mut s, [c, foe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(12)
            .skills(&[(Ab::CRYSTAL_NOVA, 4), (Ab::FROSTBITE, 4)])
            .shard()
            .held(),
        Seat::dire(HeroId::PUDGE).east(250).items(items).passive(),
    ])
    .build();
    s.hero(c)
        .cast_on(Ab::CRYSTAL_CLONE, offset(ARENA_WEST, 0, 500))
        .until_cast();
    let cid = s.view(c).id;
    let clone = s
        .find_units(c, |u| u.id != cid && u.max_hp == 150 && u.hp > 0)
        .into_iter()
        .next()
        .expect("Crystal Clone");
    let cpos = s.unit_view(clone).pos;
    let fid = s
        .view_of(foe)
        .units()
        .find(|u| u.team == Team::Radiant && dist_units(u.pos, cpos) <= 10)
        .unwrap()
        .id;
    let g0 = s.player(foe).gold();
    for it in items {
        s.hero(foe).use_item_on(it, fid);
        s.advance(0.3.s());
    }
    assert!(
        s.try_unit_view(clone).is_some()
            && s.unit_view(clone).team == Team::Radiant
            && s.player(foe).gold() == g0
    );
    // Shattering own clone with Frostbite Frostbites nearby foe.
    s.hero(c).stop().cast_on(Ab::FROSTBITE, clone).until_cast();
    s.wait_gone(clone);
    s.expect_effect(foe, Ef::FROSTBITE);
}

#[test]
fn drafted_scepter_freezing_field_requires_learned_frostbite_and_edda_nova() {
    for (first, rank) in [(Ab::WARCRY, 0), (Ab::FROSTBITE, 0), (Ab::FROSTBITE, 4)] {
        let (mut s, [sven, foe]) = TestServer::builder()
            .arena_defaults()
            .ability_draft(vec![
                DraftedKit::new(
                    SlotId::of::<0>(),
                    vec![
                        first,
                        Ab::CRYSTAL_NOVA,
                        Ab::BRILLIANCE_AURA,
                        Ab::FREEZING_FIELD,
                    ],
                ),
                DraftedKit::new(
                    SlotId::of::<1>(),
                    vec![Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD, Ab::DISMEMBER],
                ),
            ])
            .seats([
                SeatSpec::radiant(HeroId::SVEN)
                    .at(ARENA_WEST)
                    .level(18)
                    .learn(Ab::FREEZING_FIELD, 1)
                    .scepter(),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(arena_east(350))
                    .level(25)
                    .item(ItemId::HEART),
            ])
            .build();
        s.hero(sven).hold();
        s.hero(foe).hold();
        if rank > 0 {
            s.hero(sven).learn(Ab::FROSTBITE, rank);
        }
        s.hero(sven).cast(Ab::FREEZING_FIELD).until_cast();
        s.advance(2.4.s());
        s.expect_effect(foe, Ef::FREEZING_FIELD_SLOW);
        assert_eq!(s.view(foe).has_effect(Ef::FROSTBITE), rank > 0);
    }

    let (mut s, [c, foe]) = vs_pudge(HeroId::CRYSTAL_MAIDEN, 500, 15, &[(Ab::CRYSTAL_NOVA, 4)]);
    let fpos = s.view(foe).pos;
    s.hero(c)
        .item("item_eldwurms_edda")
        .consume_edda(Ab::CRYSTAL_NOVA)
        .cast_on(Ab::CRYSTAL_NOVA, fpos)
        .until_cast();
    s.expect_effect(foe, Ef::CRYSTAL_NOVA);
}
