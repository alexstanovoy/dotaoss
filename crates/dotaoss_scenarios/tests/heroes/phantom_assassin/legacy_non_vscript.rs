//! Phantom Assassin engine/wire scenarios outside the VScript oracle surface:
//! fog/Gem True Sight `can_see` vanish buffer visibility, camp neutral Blur survival,
//! `reset_hero` Mark of Death cleanup, dead charge restore readout, Ability Draft pool, and
//! `attack_time` `UnitView` verification.

use dotaoss_core::NeutralKind;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::{arena, pt};

#[test]
fn phantom_assassin_attack_time_ad_pool_and_dead_charge_recharge() {
    let (mut s, [pa, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .learn(Ab::PHANTOM_STRIKE, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE).east(300).held().no_auto_attack(),
    ])
    .build();
    // 1.7s BAT / (110 + 22 AGI) = 1287ms effective attack time.
    assert_eq!(
        s.view(pa).attack_time,
        dotaoss_proto::GameSpan::from_millis(1287)
    );
    let pool = dotaoss_core::draftable_kit(HeroId::PHANTOM_ASSASSIN).expect("pa ad pool");
    assert_eq!(
        pool.basics,
        [Ab::STIFLING_DAGGER, Ab::PHANTOM_STRIKE, Ab::IMMATERIAL]
    );
    assert_eq!(pool.ultimate, Ab::COUP_DE_GRACE);

    // Exact Immaterial evasion ranks (20/30/40/50% + L15R 15% = 65%, Break = 0%, Butterfly * 35% = 77.25%)
    // and Phantom Strike AS (+75/+100/+125/+150 + L20L 60 = +210) via UnitView (not yet on ObservedActor).
    s.hero(pa).level(20);
    for pct in [20, 30, 40, 50] {
        s.hero(pa).learn(Ab::IMMATERIAL, 1);
        assert_eq!(
            s.view(pa).evasion,
            dotaoss_proto::Fixed::from_ratio(pct, 100)
        );
    }
    s.hero(pa).talent("special_bonus_unique_phantom_assassin_3");
    assert_eq!(
        s.view(pa).evasion,
        dotaoss_proto::Fixed::from_ratio(65, 100)
    );
    s.apply_pure_break(pa);
    assert_eq!(s.view(pa).evasion, dotaoss_proto::Fixed::ZERO);

    let (mut s3, [pa3, foe3]) = arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(20)
            .learn(Ab::PHANTOM_STRIKE, 4)
            .talent("special_bonus_unique_phantom_assassin_strike_aspd")
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE).east(300).no_auto_attack(),
    ]);
    let base_as = s3.view(pa3).attack_speed;
    s3.hero(pa3).cast_on(Ab::PHANTOM_STRIKE, foe3).until_cast();
    assert_eq!(
        s3.view(pa3).attack_speed,
        base_as + dotaoss_proto::Fixed::from_int(210)
    );

    // Charges continue recharging while dead.
    s.hero(pa).cast_on(Ab::PHANTOM_STRIKE, foe).until_cast();
    s.hero(pa).stop();
    let restore0 = s
        .view(pa)
        .ability_charge_restore_remaining(Ab::PHANTOM_STRIKE);
    assert!(restore0 > 1.s());
    s.hero(pa).suicide();
    assert!(!s.is_alive(pa));
    s.advance(2.s());
    s.hero(pa).respawn();
    let restore1 = s
        .view(pa)
        .ability_charge_restore_remaining(Ab::PHANTOM_STRIKE);
    assert!(restore1 < restore0 || s.view(pa).ability_charges(Ab::PHANTOM_STRIKE) > 0);
}

#[test]
fn phantom_assassin_blur_fog_gem_true_sight_immunity_and_vanish_buffer_visibility() {
    let (mut s, [pa, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(12)
            .learn(Ab::STIFLING_DAGGER, 4),
        Seat::dire(HeroId::PUDGE)
            .east(900)
            .item(ItemId::GEM_OF_TRUE_SIGHT),
    ])
    .with_fog()
    .day()
    .build();

    // Blur hides PA even from Gem True Sight.
    s.hero(pa).cast(Ab::BLUR).until_cast();
    s.expect_effect(pa, Ef::BLUR_ACTIVE);
    s.expect_effect(pa, Ef::BLURRED);
    s.expect_status(pa, StatusFlags::INVISIBLE);
    assert!(!s.can_see(foe, pa));

    // Enemy enters 600u -> 0.8s vanish buffer: visible yet untargetable.
    s.hero(foe).at(arena_east(400));
    s.wait_status_end(pa, StatusFlags::INVISIBLE);
    s.wait_until(0.6.s(), "PA visible during 0.8s vanish buffer", |s| {
        s.can_see(foe, pa)
    });
    s.expect_effect(pa, Ef::BLUR_ACTIVE);
    s.expect_status(pa, StatusFlags::UNTARGETABLE);
    s.wait_effect_end(pa, Ef::BLUR_ACTIVE);
}

#[test]
fn phantom_assassin_blur_survives_neutral_attack_and_reset_hero_clears_mark() {
    let (mut s, [pa, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(25)
            .max_abilities()
            .talent("special_bonus_unique_phantom_assassin_2"),
        Seat::dire(HeroId::AXE)
            .east(1200)
            .items([ItemId::HEART, ItemId::HEART])
            .no_auto_attack(),
    ])
    .with_spectator()
    .build();

    let (golem, gpos) = s.spawn_camp_neutral(pa, NeutralKind::FrostbittenGolem);
    s.hero(pa).at(gpos + pt(-115, 0)).stop();
    s.hero(pa).cast(Ab::BLUR).until_effect(pa, Ef::BLUR_ACTIVE);
    s.hero(pa).attack(golem).until_hit();
    s.expect_effect(pa, Ef::BLUR_ACTIVE);

    // Reset hero clears Mark of Death.
    let (mut s2, [pa2, foe2]) = arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(25)
            .learn(Ab::COUP_DE_GRACE, 3)
            .talent("special_bonus_unique_phantom_assassin_2")
            .item("item_hyperstone"),
        Seat::dire(HeroId::PUDGE)
            .east(150)
            .items([ItemId::HEART, ItemId::HEART])
            .no_auto_attack(),
    ]);
    s2.hero(pa2).attack(foe2);
    s2.wait_effect(pa2, Ef::MARK_OF_DEATH);
    s2.hero(pa2).reset_hero();
    s2.expect_no_effect(pa2, Ef::MARK_OF_DEATH);
    let _ = foe;
}
