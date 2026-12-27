//! Preserved DotaOSS-only legacy Ogre Magi tests exercising non-VScript features:
//! - Ability Draft Dumb Luck (`draft_arena`)
//! - Seeded Multicast determinism and `reset_hero()` pending-wave cleanup
//! - Scepter `bonus_cast_speed` cast point timing (`capture_cast().elapsed`)
//! - Fire Shield multicast skipping an already-shielded Ogre (`effect_remaining` frame math)

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags, TalentSlot,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::{arena, assert_no_dmg_by, draft_arena};

#[test]
fn ogre_magi_ad_body_retains_dumb_luck() {
    let (s_ad, [ad_ogre, _]) = draft_arena(
        [
            (
                [Ab::STORM_BOLT, Ab::GREAT_CLEAVE, Ab::WARCRY],
                Ab::GODS_STRENGTH,
            ),
            (
                [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
                Ab::FINGER_OF_DEATH,
            ),
        ],
        [
            Seat::rad(HeroId::OGRE_MAGI).east(0),
            Seat::dire(HeroId::LION).east(300),
        ],
    );
    assert_eq!(
        (
            s_ad.view(ad_ogre).attributes.intelligence,
            s_ad.view(ad_ogre).max_mana
        ),
        (Fixed::ZERO, 276)
    );
}

#[test]
fn ogre_magi_multicast_determinism_and_reset_hero_clears_pending_waves() {
    let run_once = || {
        let (mut s, [ogre, foe]) = TestServer::arena([
            Seat::rad(HeroId::OGRE_MAGI)
                .level(25)
                .max_abilities()
                .talent("special_bonus_unique_ogre_magi_multicast_chance")
                .item(ItemId::HEART),
            Seat::dire(HeroId::PUDGE)
                .east(350)
                .level(25)
                .no_auto_attack(),
        ])
        .immortal_heroes(true)
        .seed(42)
        .build();

        let cast_hits = |s: &mut TestServer| {
            s.measure(ogre, |s| {
                s.hero(ogre)
                    .refresh()
                    .cast_on(Ab::FIREBLAST, foe)
                    .until_cast();
                s.advance(2.s());
            })
            .damaged(foe)
            .by(Ab::FIREBLAST)
            .count()
        };
        let multi_hits = (0..8)
            .map(|_| cast_hits(&mut s))
            .find(|&h| h > 1)
            .expect("L3 Multicast with high STR must proc");
        let hp_after = s.view(foe).hp;

        s.hero(foe).refresh();
        s.apply_pure_break(ogre);
        s.expect_status(ogre, StatusFlags::BROKEN);
        assert_eq!(cast_hits(&mut s), 1, "Broken Ogre must not proc Multicast");

        s.wait_status_end(ogre, StatusFlags::BROKEN);
        s.hero(ogre)
            .refresh()
            .cast_on(Ab::FIREBLAST, foe)
            .until_cast();
        s.hero(ogre).reset_hero();
        assert_no_dmg_by(&mut s, foe, foe, Ab::FIREBLAST, |s| s.advance(2.s()));

        (multi_hits, hp_after)
    };
    assert_eq!(run_once(), run_once());
}

#[test]
fn ogre_magi_scepter_bonus_cast_speed_shortens_fireblast_cast_point() {
    let (mut s, [ogre, foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI).level(6),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(25)
            .no_auto_attack(),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .build();

    s.hero(ogre).learn_ability_order(Ab::MULTICAST);
    assert_eq!(s.view(ogre).ability_level(Ab::MULTICAST), Some(1));

    s.hero(ogre).learn(Ab::FIREBLAST, 1);
    let cp_base = s
        .hero(ogre)
        .cast_on(Ab::FIREBLAST, foe)
        .capture_cast()
        .elapsed;

    s.hero(ogre).scepter().level(25).max_abilities().refresh();
    let cp_scepter = s
        .hero(ogre)
        .cast_on(Ab::FIREBLAST, foe)
        .capture_cast()
        .elapsed;
    assert!(cp_scepter < cp_base, "{cp_scepter:?} < {cp_base:?}");
}

#[test]
fn ogre_magi_fire_shield_multicast_skips_an_already_shielded_ogre() {
    let (mut s, [ogre, axe, _]) = arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(30)
            .learn(Ab::MULTICAST, 1)
            .talent(TalentSlot::of::<6>())
            .items([ItemId::HEART; 3])
            .item("item_refresher")
            .shard()
            .refresh(),
        Seat::rad(HeroId::AXE).east(-800),
        Seat::dire(HeroId::SVEN),
    ]);
    assert!(s.view(ogre).attributes.strength.to_int() >= 240);
    s.hero(ogre)
        .cast_on(Ab::FIRE_SHIELD, ogre)
        .until_effect(ogre, Ef::FIRE_SHIELD);
    s.advance(2.s());
    s.hero(ogre).use_item("item_refresher").until_cast();
    s.hero(axe).at(arena_east(220));
    let t0 = s.game_time();
    let rem0 = s.view(ogre).effect_remaining(Ef::FIRE_SHIELD).unwrap();
    s.hero(ogre)
        .cast_on(Ab::FIRE_SHIELD, axe)
        .until_effect(axe, Ef::FIRE_SHIELD);
    s.advance(0.8.s());
    let rem1 = s.view(ogre).effect_remaining(Ef::FIRE_SHIELD).unwrap();
    let elapsed = s.game_time() - t0;
    assert_eq!(
        dotaoss_scenarios::frames(rem1) + dotaoss_scenarios::frames(elapsed),
        dotaoss_scenarios::frames(rem0)
    );
}
