//! Legacy non-VScript Dragon Knight coverage preserved intact:
//! Enemy tower Corrosive Breath (no Frost Breath) and Ability Draft DK kit on a non-DK body.

use dotaoss_proto::{
    AbilityId as Ab, DraftedKit, EffectId as Ef, HeroId, SlotId, StatusFlags, Team, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, Seat, TestServer};

#[test]
fn dragon_knight_legacy_tower_corrosive_and_ability_draft() {
    // 1. Elder Dragon Form applies Corrosive Breath DoT to enemy towers without Frost Breath slow.
    let (mut s, [dk, _]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .learn(Ab::ELDER_DRAGON_FORM, 3)
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(450).passive(),
    ])
    .build();
    s.hero(dk).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    let tower = s.nearest_tower(dk, Team::Dire, ARENA_WEST);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(dk)
        .at(tower_pos - Vec2::from_ints(350, 0))
        .attack(tower)
        .until_hit()
        .stop();
    s.expect_effect(tower, Ef::CORROSIVE_BREATH_DOT);
    s.expect_no_effect(tower, Ef::FROST_BREATH_SLOW);

    // 2. Dragon Knight abilities (including Shard Fireball) work on a non-DK body in Ability Draft.
    let kits = vec![
        DraftedKit::from_picks(
            SlotId::of::<0>(),
            [Ab::BREATHE_FIRE, Ab::DRAGON_TAIL, Ab::WYRMS_WRATH],
            Ab::ELDER_DRAGON_FORM,
        ),
        DraftedKit::from_picks(
            SlotId::of::<1>(),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
            Ab::DISMEMBER,
        ),
    ];
    let (mut ad, [lion, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            Seat::rad(HeroId::LION).at(ARENA_WEST).level(18).skills(&[
                (Ab::BREATHE_FIRE, 4),
                (Ab::DRAGON_TAIL, 4),
                (Ab::WYRMS_WRATH, 4),
                (Ab::ELDER_DRAGON_FORM, 3),
            ]),
            Seat::dire(HeroId::PUDGE).east(450),
        ])
        .build();

    ad.hero(lion).shard();
    assert_eq!(ad.view(lion).ability_level(Ab::FIREBALL), Some(1));
    ad.hero(lion).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    ad.expect_effect(lion, Ef::ELDER_DRAGON_FORM);
    assert!(
        ad.hero(lion)
            .cast_on(Ab::DRAGON_TAIL, foe)
            .until_hit_on(foe)
            .damage_on(foe)
            > 0
    );
    ad.expect_status(foe, StatusFlags::STUNNED);
}
