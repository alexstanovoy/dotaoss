//! What a player sees of Spirit Breaker's effects, as `FindAllModifiers` lists it on Dota 7.42a build 7029.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, Ticks};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn planar_pocket_icons_sit_on_the_heroes_their_tooltips_speak_of() {
    // Dota 7029: `modifier_spirit_breaker_planar_pocket_aura` ("Redirecting enemy spells from the
    // Target towards Spirit Breaker") on Spirit Breaker, `modifier_spirit_breaker_planar_pocket`
    // ("Redirecting enemy spells towards Spirit Breaker") on the hero it was cast on.
    let (mut s, [breaker, ally]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER).level(20).shard(),
        Seat::rad(HeroId::SVEN).east(200).level(20),
    ])
    .passive()
    .build();
    s.hero(breaker)
        .cast_on(Ab::PLANAR_POCKET, ally)
        .until_cast();
    let icons = [Ef::PLANAR_POCKET_AURA, Ef::PLANAR_POCKET];
    let worn = |seat| icons.map(|icon| s.view(seat).has_effect(icon));
    // Control: each of the two heroes wears one of them.
    assert_eq!(
        [breaker, ally].map(|seat| worn(seat).into_iter().filter(|&on| on).count()),
        [1, 1]
    );
    assert_eq!([worn(breaker), worn(ally)], [[true, false], [false, true]]);
}

#[test]
fn bulldoze_shows_one_icon() {
    // Dota 7029: `modifier_spirit_breaker_bulldoze` holds the speed, the status resistance and the
    // barrier.
    let (mut s, [breaker, _]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(20)
            .learn(Ab::BULLDOZE, 4),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    s.hero(breaker)
        .talent("special_bonus_unique_spirit_breaker_shield");
    let before: Vec<_> = s.view(breaker).effects.iter().map(|e| e.id).collect();
    s.hero(breaker).cast(Ab::BULLDOZE).until_cast();
    s.advance(100.ms());
    // Control: the barrier is there.
    assert_eq!(s.view(breaker).barriers.len(), 1);
    let shown: Vec<_> = s
        .view(breaker)
        .effects
        .iter()
        .map(|e| e.id)
        .filter(|id| !before.contains(id))
        .collect();
    assert_eq!(shown, [Ef::BULLDOZE]);
}

#[test]
fn empowering_haste_icon_counts_its_speed() {
    // Dota 7029: `modifier_spirit_breaker_bull_rush_intrinsic` counts 8 after one hero is stunned.
    let (mut s, [breaker, foe]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(20)
            .skills(&[(Ab::NETHER_STRIKE, 3), (Ab::GREATER_BASH, 4)]),
        Seat::dire(HeroId::AXE).east(400).level(20),
    ])
    .passive()
    .build();
    let before = s.view(breaker).move_speed;
    s.hero(breaker)
        .cast_on(Ab::NETHER_STRIKE, foe)
        .until_effect(foe, Ef::GREATER_BASH_KNOCKBACK);
    s.advance(100.ms());
    // Control: he is 8% faster.
    assert_eq!(
        s.view(breaker).move_speed.to_int(),
        before.to_int() * 108 / 100
    );
    assert_eq!(s.view(breaker).effect_stacks(Ef::BULL_RUSH), Some(8));
}

/// Live Dota 7029: while Charge of Darkness pauses Empowering Haste (`modifier_spirit_breaker_bull_rush`),
/// its total duration stays fixed at `<= 2.00 s` (`60` ticks) rather than growing each tick.
#[test]
fn empowering_haste_duration_does_not_grow_during_charge_of_darkness() {
    let (mut s, [breaker, near_foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(18)
            .learn(Ab::CHARGE_OF_DARKNESS, 4)
            .item("item_abyssal_blade"),
        Seat::dire(HeroId::AXE).east(120).level(15),
        Seat::dire(HeroId::LION).east(3000).level(15),
    ])
    .passive()
    .build();

    s.hero(breaker)
        .use_item_on("item_abyssal_blade", near_foe)
        .until_effect(breaker, Ef::BULL_RUSH);
    // Control: before Charge, BULL_RUSH has a 2.0 s (60-tick) total duration.
    assert_eq!(
        s.view(breaker)
            .effect(Ef::BULL_RUSH)
            .unwrap()
            .time
            .map(|t| t.total),
        Some(Ticks::new(60))
    );

    s.hero(breaker)
        .cast_on(Ab::CHARGE_OF_DARKNESS, far_foe)
        .until_effect(breaker, Ef::CHARGE_OF_DARKNESS);
    s.advance(1.5.s());
    s.observe(breaker)
        .has_effect(Ef::CHARGE_OF_DARKNESS)
        .assert_true();
    let row = s.view(breaker).effect(Ef::BULL_RUSH).unwrap();
    assert_eq!(row.time.map(|t| t.total), Some(Ticks::new(60)));
}

#[test]
fn empowering_haste_survives_charge_starting_on_last_tick() {
    let (mut s, [breaker, near_foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(18)
            .learn(Ab::CHARGE_OF_DARKNESS, 4)
            .item("item_abyssal_blade"),
        Seat::dire(HeroId::AXE).east(120).level(15),
        Seat::dire(HeroId::LION).east(3000).level(15),
    ])
    .passive()
    .build();

    s.hero(breaker)
        .use_item_on("item_abyssal_blade", near_foe)
        .until_effect(breaker, Ef::BULL_RUSH);

    // Wait until BULL_RUSH has 5 ticks left: 4 ticks of cast order + 0.1s cast point bring
    // `tick_modifiers` down to `left == 1` on the exact tick `cast_charge_of_darkness` fires.
    // The guard bumps `1 -> 2` so `tick_modifiers` on the next tick does not expire it before
    // `update_charge_speed` pauses it.
    s.wait_until(2.s(), "BULL_RUSH reaches 5 ticks left before Charge", |s| {
        s.view(breaker)
            .effect(Ef::BULL_RUSH)
            .and_then(|e| e.time)
            .is_some_and(|t| t.left <= Ticks::new(5))
    });
    s.hero(breaker)
        .cast_on(Ab::CHARGE_OF_DARKNESS, far_foe)
        .until_effect(breaker, Ef::CHARGE_OF_DARKNESS);
    let on_start = s
        .view(breaker)
        .effect(Ef::BULL_RUSH)
        .expect("Empowering Haste must survive Charge starting on its final tick");
    assert_eq!(on_start.time.map(|t| t.left), Some(Ticks::new(2)));
    s.advance(1.s());

    s.observe(breaker)
        .has_effect(Ef::CHARGE_OF_DARKNESS)
        .assert_true();
    let row = s
        .view(breaker)
        .effect(Ef::BULL_RUSH)
        .expect("Empowering Haste must stay paused during Charge");
    assert_eq!(row.time.map(|t| t.total), Some(Ticks::new(60)));
    assert_eq!(row.time.map(|t| t.left), Some(Ticks::new(2)));
}
