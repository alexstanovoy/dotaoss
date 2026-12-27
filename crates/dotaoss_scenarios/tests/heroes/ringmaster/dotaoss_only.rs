//! What the client is told of Ringmaster beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east, effect};

/// Visible buttons on the hero's ability bar, left to right.
fn bar(s: &TestServer, hero: SeatHandle) -> Vec<&'static str> {
    let view = s.view(hero).as_view();
    view.abilities
        .iter()
        .filter(|button| button.visible())
        .filter_map(|button| button.id.key())
        .collect()
}

/// Kills a sacrificial Dire hero beside Ringmaster using deterministic seeds until `want` appears
/// in his souvenir slot (slot 3) so the test can exercise that specific souvenir cleanly.
fn arena_with_souvenir(want: Ab, foe_seat: Seat) -> (TestServer, [SeatHandle; 2]) {
    for seed in 1u8..=64 {
        let (mut s, [rm, foe, sacrifice]) = TestServer::arena([
            Seat::rad(HeroId::RINGMASTER).level(15),
            foe_seat.clone(),
            Seat::dire(HeroId::LION).offset(0, 300),
        ])
        .master_key([seed; 32])
        .passive()
        .build();
        s.hero(sacrifice).suicide();
        s.wait_death(sacrifice);
        s.advance(100.ms());
        if s.view(rm)
            .as_view()
            .abilities
            .get(3)
            .is_some_and(|a| a.id == want)
        {
            return (s, [rm, foe]);
        }
    }
    panic!("no deterministic seed in 1..=64 granted souvenir {want:?}");
}

#[test]
#[ignore = "pv3 RED: whom the Wheel of Wonder draws in is still told as merely looking at it: live Dota 7029 shows modifier_ringmaster_wheel_mesmerize_pull, dotaoss modifier_ringmaster_wheel_mesmerize_facing"]
fn whom_the_wheel_draws_in_is_told_as_drawn_and_not_as_looking() {
    let (mut s, [rm, lina]) = TestServer::arena([
        Seat::rad(HeroId::RINGMASTER)
            .level(12)
            .learn(Ab::WHEEL_OF_WONDER, 2)
            .passive(),
        Seat::dire(HeroId::LINA)
            .offset(700, 350)
            .facing(arena_east(700))
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.hero(rm)
        .cast_on(Ab::WHEEL_OF_WONDER, arena_east(700))
        .until_cast();
    s.advance(2.s());
    s.observe(lina).silenced.assert_true();
    let spells: Vec<_> = s
        .view(lina)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .filter(|key| key.contains("mesmerize"))
        .collect();
    assert_eq!(spells, ["modifier_ringmaster_wheel_mesmerize_pull"]);
}

/// Live Dota 7029: at spawn without Shard, Ringmaster shows only his 5 base buttons; Spotlight,
/// Tame the Beasts Crack, and unheld souvenirs are hidden.
#[test]
fn ringmaster_ability_bar_hides_souvenirs_and_crack_at_spawn() {
    let (s, [rm, _]) = TestServer::arena([
        Seat::rad(HeroId::RINGMASTER),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();
    assert_eq!(
        bar(&s, rm),
        [
            "ringmaster_tame_the_beasts",
            "ringmaster_the_box",
            "ringmaster_impalement",
            "ringmaster_empty_souvenir",
            "ringmaster_wheel",
        ]
    );
}

/// Live Dota 7029: Impalement Arts places only `modifier_ringmaster_impalement_bleed` on its
/// victim (no second `modifier_ringmaster_impalement_slow` modifier), and its tooltip reads the
/// `-100%` slow from that single effect.
#[test]
#[ignore = "pv3 RED: Impalement Arts adds an invented modifier_ringmaster_impalement_slow beside modifier_ringmaster_impalement_bleed: live places only modifier_ringmaster_impalement_bleed (with -100% slow)"]
fn impalement_arts_applies_only_its_bleed_modifier_and_tells_its_slow() {
    let (mut s, [rm, lion]) = TestServer::arena([
        Seat::rad(HeroId::RINGMASTER)
            .level(7)
            .learn(Ab::IMPALEMENT_ARTS, 4),
        Seat::dire(HeroId::LION).east(400).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(rm)
        .cast_on(Ab::IMPALEMENT_ARTS, arena_east(400))
        .until_cast();
    s.advance(450.ms());
    let keys: Vec<_> = s
        .view(lion)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .filter(|key| key.contains("impalement"))
        .collect();
    assert_eq!(keys, ["modifier_ringmaster_impalement_bleed"]);
    let stat = effect_stat(
        effect("modifier_ringmaster_impalement_bleed"),
        &Laying::unbonused(3),
    );
    assert_eq!(stat.map(|st| st.delta.move_speed_bp), Some(-10_000));
}

/// Stock Dota 7029 `modifier_ringmaster_the_box_buff` tooltip prints
/// `%dMODIFIER_PROPERTY_SLOW_RESISTANCE_STACKING%%%` (`100%`), matching live `slow_resist = 100`.
#[test]
#[ignore = "pv3 RED: modifier_ringmaster_the_box_buff omits slow_resist_bp from its effect_stat row: stock 100% (10000 bp), dotaoss 0"]
fn escape_act_buff_tells_its_100_percent_slow_resistance() {
    let stat = effect_stat(
        effect("modifier_ringmaster_the_box_buff"),
        &Laying::unbonused(3),
    )
    .expect("Escape Act buff has an effect_stat row");
    assert_eq!(stat.slow_resist_bp, 10_000);
}

/// Live Dota 7029 (`GetEffectiveCastRange`): Wheel of Wonder tells `1400` base and `1550` with
/// the L25R radius/range talent (`special_bonus_unique_ringmaster_wheel_radius`).
#[test]
#[ignore = "pv3 RED: Wheel of Wonder told cast range omits the L25R talent bonus: live 1550, dotaoss 1400"]
fn wheel_of_wonder_told_reach_grows_with_l25r_talent() {
    let reach = |talented: bool| {
        let mut rm = Seat::rad(HeroId::RINGMASTER)
            .level(25)
            .learn(Ab::WHEEL_OF_WONDER, 3);
        if talented {
            rm = rm.talent(TalentSlot::of::<7>());
        }
        let (s, [rm, _]) = TestServer::arena([rm, Seat::dire(HeroId::LION).east(800)])
            .passive()
            .build();
        s.view(rm).ability_range(Ab::WHEEL_OF_WONDER)
    };
    assert_eq!(reach(false), 1400);
    assert_eq!(reach(true), 1550);
}

/// Live Dota 7029: Whoopee Cushion leaps forward in a vertical arc over ~0.35s (`d=86.7, z=80.3,
/// hmot=true, vmot=true` at 2 ticks; `d=216.7, z=117.5` at 5 ticks) rather than an instant blink.
#[test]
#[ignore = "pv3 RED: Whoopee Cushion teleports instantly (RelocationCause::Blink) instead of leaping in an arc: at t=0.067s live is mid-air at 86.7u (z=80.3), dotaoss is already landed at 388.0u (height=None)"]
fn whoopee_cushion_leaps_in_arc_rather_than_instant_blink() {
    let (mut s, [rm, _foe]) =
        arena_with_souvenir(Ab::WHOOPEE_CUSHION, Seat::dire(HeroId::LION).east(400));
    let start = s.view(rm).pos;
    s.hero(rm).face_toward(arena_east(500));
    s.hero(rm).cast(Ab::WHOOPEE_CUSHION).until_cast();
    s.advance(67.ms());
    let moved = s.view(rm).dist_to(start);
    let height = s.view(rm).forced.map(|flight| flight.height.to_int());
    assert!(
        moved < 200.0,
        "at t=0.067s Whoopee Cushion should still be mid-leap (~87u live), not already landed ({moved:.1}u)"
    );
    assert!(
        height > Some(0),
        "at t=0.067s Whoopee Cushion should be airborne (~80u live), got height={height:?}"
    );
}

/// Live Dota 7029: Summon Unicycle knocks back an enemy hero (~116u live) on collision.
#[test]
#[ignore = "pv3 RED: Summon Unicycle dismounts on collision without knocking the enemy hero back: live pushes enemy Axe ~116u, dotaoss 0.0u"]
fn summon_unicycle_collision_knocks_enemy_hero_back() {
    let (mut s, [rm, foe]) = arena_with_souvenir(
        Ab::SUMMON_UNICYCLE,
        Seat::dire(HeroId::AXE).east(500).item(ItemId::HEART),
    );
    s.hero(foe).at(arena_east(500)).hold();
    s.advance(100.ms());
    let base_ms = s.view(rm).move_speed;
    let foe_start = s.view(foe).pos;

    s.hero(rm).cast(Ab::SUMMON_UNICYCLE).until_cast();
    s.hero(rm).move_to(arena_east(700));
    s.advance(1.0.s());
    // Must accelerate above 310 base speed while mounted!
    assert!(
        s.view(rm).move_speed > base_ms + Fixed::from_int(50),
        "Summon Unicycle must accelerate above base speed {base_ms}, got {}",
        s.view(rm).move_speed
    );
    s.advance(2.0.s());
    // Colliding with enemy Axe must knock him back (~116u live).
    let pushed = s.view(foe).dist_to(foe_start);
    assert!(
        pushed >= 50.0,
        "Summon Unicycle collision must knock enemy hero back (~116u live), got {pushed:.1}u"
    );
}
