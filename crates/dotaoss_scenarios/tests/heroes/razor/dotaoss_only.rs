//! What a player sees of Static Link. The expected clock and counts were read off `GetDuration`
//! and `GetStackCount` on Dota 7.42a build 7029.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

/// A rank 4 link that has drained the 24 damage of a second.
fn linked() -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [razor, foe]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR).level(20).learn(Ab::STATIC_LINK, 4),
        Seat::dire(HeroId::AXE).east(300).level(20),
    ])
    .passive()
    .build();
    let bare = s.view(razor).attack_damage_min;
    s.hero(razor)
        .cast_on(Ab::STATIC_LINK, foe)
        .until_effect(razor, Ef::STATIC_LINK_BUFF);
    s.advance(1.s());
    // Control: Razor hits harder by them.
    assert_eq!(s.view(razor).attack_damage_min - bare, 24);
    (s, [razor, foe])
}

#[test]
fn static_link_icons_count_the_damage_drained() {
    // Dota 7029: 24 after a second at 24 a second, on Razor and on its target alike.
    let (s, [razor, foe]) = linked();
    let (thief, victim) = (s.view(razor), s.view_of(razor).seat_hero(foe).unwrap());
    assert_eq!(
        [
            thief.effect_stacks(Ef::STATIC_LINK_BUFF),
            victim.effect_stacks(Ef::STATIC_LINK_DEBUFF),
        ],
        [Some(24), Some(24)]
    );
}

#[test]
fn static_link_icons_run_down_while_it_drains() {
    // Dota 7029 lays both for the whole `drain_duration` (18 s at rank 4) as the link begins.
    let (s, [razor, foe]) = linked();
    let (thief, victim) = (s.view(razor), s.view_of(razor).seat_hero(foe).unwrap());
    assert_eq!(
        [
            thief.effect_duration(Ef::STATIC_LINK_BUFF),
            victim.effect_duration(Ef::STATIC_LINK_DEBUFF),
        ],
        [Some(18.s()), Some(18.s())]
    );
}

#[test]
fn static_link_icons_tick_down_during_drain() {
    let (s, [razor, foe]) = linked();
    let (thief, victim) = (s.view(razor), s.view_of(razor).seat_hero(foe).unwrap());
    let buff_left = thief
        .effect_remaining(Ef::STATIC_LINK_BUFF)
        .expect("Static Link buff remaining");
    let debuff_left = victim
        .effect_remaining(Ef::STATIC_LINK_DEBUFF)
        .expect("Static Link debuff remaining");
    assert!(
        buff_left <= 17.2.s() && buff_left >= 16.5.s(),
        "Static Link buff countdown must tick down after 1s of draining, got {buff_left:?}"
    );
    assert!(
        debuff_left <= 17.2.s() && debuff_left >= 16.5.s(),
        "Static Link debuff countdown must tick down after 1s of draining, got {debuff_left:?}"
    );
}

#[test]
fn eye_of_the_storm_scepter_damages_a_tower_without_shredding_its_armor() {
    use dotaoss_proto::{Fixed, Team, Vec2};

    let (mut s, [razor, foe]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR)
            .level(18)
            .learn(Ab::EYE_OF_THE_STORM, 3)
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(2200).level(18),
    ])
    .immortal_structures(false)
    .passive()
    .build();
    let tower = s.tower(razor, Team::Dire, dotaoss_core::rules::LANE_MID, 1);
    let tpos = s.unit_view(tower).pos;
    s.hero(razor)
        .at(tpos + Vec2::from_ints(-250, 0))
        .invulnerable(true);
    s.hero(foe).at(tpos + Vec2::from_ints(-250, 200));
    s.advance(100.ms());

    let hp0 = s.unit_view(tower).hp;
    let arm_foe0 = s.view(foe).armor;
    assert_eq!(s.unit_view(tower).armor, Fixed::from_int(12));

    s.hero(razor).cast(Ab::EYE_OF_THE_STORM).until_cast();
    s.advance(1.5.s());

    // Control: Scepter Eye damages the tower AND strips armor off the enemy hero.
    assert!(
        s.unit_view(tower).hp < hp0,
        "control: tower took Eye damage"
    );
    assert!(
        s.view(foe).armor < arm_foe0,
        "control: enemy hero lost armor"
    );
    // Live Dota 7029: tower armor stays 12.00 with no modifier_razor_eye_of_the_storm_armor.
    assert_eq!(s.unit_view(tower).armor, Fixed::from_int(12));
}

#[test]
fn razor_effects_tell_their_numbers() {
    use dotaoss_core::{Laying, StatDelta, effect_stat};
    use dotaoss_testkit::effect;

    // Stock `AbilityValues` at max rank:
    //   Storm Surge slow: strike_move_slow_pct = 40 -> -40% MS
    //   Eye of the Storm armor: armor_reduction = 1 -> -1.0 armor/stack
    let expected = [
        (
            "modifier_razor_storm_surge_slow",
            Laying::unbonused(3),
            StatDelta {
                move_speed_bp: -4000,
                ..StatDelta::ZERO
            },
        ),
        (
            "modifier_razor_eye_of_the_storm_armor",
            Laying::unbonused(2).with_stacks(3),
            StatDelta {
                armor_tenths: -30,
                ..StatDelta::ZERO
            },
        ),
    ];
    let told = expected.map(|(key, laying, _)| {
        (
            key,
            effect_stat(effect(key), &laying).map(|stat| stat.delta),
        )
    });
    assert_eq!(told, expected.map(|(key, _, delta)| (key, Some(delta))));
}
