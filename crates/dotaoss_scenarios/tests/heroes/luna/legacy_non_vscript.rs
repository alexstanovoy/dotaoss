//! Preserved DotaOSS-only legacy Luna tests exercising non-VScript features or oracle harness gaps:
//! - Fog of War invisibility skip during Eclipse (`.with_fog()`)
//! - `reset_hero()` cleanup of ally-targeted Scepter Eclipse
//! - Lunar Blessing day/night/Gleipnir/L25R/Break & `vision_radius` (in `vscript_oracle.py`,
//!   `CreateUnitByName` heroes lack `SetControllableByPlayer` so `modifier_luna_lunar_blessing`
//!   only applies `modifier_luna_lunar_blessing_aura` to player-controllable units such as Manta
//!   illusions, leaving `rad_0`/`rad_1` with `+0` bonus damage)
//! - Daedalus crit non-inheritance on Moon Glaives bounces (uses event `critical` flag)

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor, ItemId,
    StatusFlags as Sf, TalentSlot,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::{dire, rad, wait_ab_hit};

#[test]
fn luna_eclipse_skips_invisible_bounty_hunter() {
    let (mut s, [luna, bh]) = TestServer::arena([
        Seat::rad(HeroId::LUNA).level(18).max_abilities(),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .east(250)
            .level(18)
            .max_abilities(),
    ])
    .with_fog()
    .passive()
    .build();
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.wait_status(bh, Sf::INVISIBLE);
    assert!(s.entity_of(luna, bh).is_none());
    let mark = s.checkpoint();
    s.hero(luna).cast(Ab::ECLIPSE).until_cast();
    s.advance(2.6.s());
    assert_eq!(s.ability_damage_since(bh, mark, Ab::LUCENT_BEAM, bh), 0);
}

#[test]
fn eclipse_reset_hero_cleans_up_ally_targeted_scepter_eclipse() {
    let (mut s, [luna, foe, ally]) = TestServer::arena([
        rad(HeroId::LUNA, 18, &[(Ab::LUCENT_BEAM, 4), (Ab::ECLIPSE, 2)]).scepter(),
        dire(HeroId::PUDGE, 400, 25, &[]),
        Seat::rad(HeroId::SVEN).east(350),
    ])
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(luna)
        .cast_on(Ab::ECLIPSE, ally)
        .until_effect(ally, Ef::ECLIPSE);
    wait_ab_hit(&mut s, luna, mark, foe, Ab::LUCENT_BEAM, 1.s());
    s.hero(luna).reset_hero();
    s.expect_no_effect(ally, Ef::ECLIPSE);
    s.measure(luna, |s| s.advance(1.5.s()))
        .damaged(foe)
        .by_ability(Ab::LUCENT_BEAM)
        .assert_none();
}

#[test]
fn luna_lunar_blessing_day_vs_night_gleipnir_l25r_night_vision_and_break() {
    let (mut s, [luna, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA).level(10).passive(),
        Seat::rad(HeroId::SVEN).east(1300).level(1).passive(),
        Seat::dire(HeroId::PUDGE).east(-300).passive(),
    ])
    .day()
    .build();

    // Outside 1200u daytime aura -> Sven has no Lunar Blessing (65 avg dmg).
    s.advance(600.ms());
    s.observe(ally)
        .has_effect(Ef::LUNAR_BLESSING)
        .assert_false();
    s.observe(ally).attack_damage.assert_eq(65);

    // Inside 1200u daytime -> +10 ally dmg (75).
    s.hero(ally).at(arena_east(1150)).hold();
    s.advance(600.ms());
    s.observe(ally).has_effect(Ef::LUNAR_BLESSING).assert_true();
    s.observe(ally).attack_damage.assert_eq(75);

    // 1240u missed bare, reached with Gleipnir (+75 -> 1275u).
    s.hero(ally).at(arena_east(1240)).hold();
    s.advance(700.ms());
    s.observe(ally)
        .has_effect(Ef::LUNAR_BLESSING)
        .assert_false();
    s.hero(luna).item("item_gungir");
    s.advance(600.ms());
    s.observe(ally).has_effect(Ef::LUNAR_BLESSING).assert_true();

    // 1350u missed during daytime, reached globally at night + 1275 night vision on Luna.
    s.hero(ally).at(arena_east(1350)).hold();
    s.advance(700.ms());
    s.observe(ally)
        .has_effect(Ef::LUNAR_BLESSING)
        .assert_false();
    s.time_of_day(true);
    s.advance(600.ms());
    s.observe(ally).has_effect(Ef::LUNAR_BLESSING).assert_true();
    s.observe(ally).attack_damage.assert_eq(75);
    assert_eq!(s.view(luna).vision_radius(), Some(Fixed::from_int(1275)));

    // L25 (+25 ally -> 90, +50 self -> 179) + L25R (+50 ally -> 115, +100 self -> 229).
    s.hero(luna).level(25);
    s.advance(300.ms());
    s.observe(ally).attack_damage.assert_eq(90);
    s.observe(luna).attack_damage.assert_eq(179);
    s.hero(luna).talent(TalentSlot::of::<7>());
    s.advance(300.ms());
    s.observe(ally).attack_damage.assert_eq(115);
    s.observe(luna).attack_damage.assert_eq(229);

    // Break strips damage and night vision bonuses.
    s.apply_silver_edge_break(luna);
    s.advance(700.ms());
    s.observe(luna).attack_damage.assert_eq(129);
    s.observe(ally).attack_damage.assert_eq(65);
    assert_eq!(s.view(luna).vision_radius(), Some(Fixed::from_int(800)));
}

#[test]
fn luna_lunar_blessing_aura_on_ally_survives_breaking_the_ally() {
    let (mut s, [luna, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA).level(10).passive(),
        Seat::rad(HeroId::SVEN).east(300).level(1).passive(),
        Seat::dire(HeroId::PUDGE).east(-300).passive(),
    ])
    .day()
    .build();

    s.advance(600.ms());
    // Control: Sven receives +10 Lunar Blessing damage (65 -> 75), and breaking Luna strips it.
    s.observe(ally).attack_damage.assert_eq(75);
    s.apply_silver_edge_break(luna);
    s.advance(700.ms());
    s.observe(ally).attack_damage.assert_eq(65);
    s.wait_status_end(luna, Sf::BROKEN);
    s.advance(600.ms());
    s.observe(ally).attack_damage.assert_eq(75);

    // Breaking Sven (the ally recipient, not Luna) must NOT disable Luna's incoming aura on Sven.
    s.apply_silver_edge_break(ally);
    s.observe(ally).broken.assert_true();
    s.advance(300.ms());
    s.observe(ally).attack_damage.assert_eq(75);
}

#[test]
fn moon_glaives_bounces_do_not_inherit_primary_target_critical_strike() {
    let (mut s, [luna, axe, sven]) = TestServer::arena([
        rad(HeroId::LUNA, 18, &[(Ab::MOON_GLAIVE, 4)]).item(ItemId::DAEDALUS),
        dire(HeroId::AXE, 250, 18, &[])
            .items([ItemId::HEART; 4])
            .passive(),
        dire(HeroId::SVEN, 400, 18, &[])
            .items([ItemId::HEART; 4])
            .passive(),
    ])
    .build();
    for seat in [axe, sven] {
        s.hero(seat).root_self(20.s());
    }
    let (axe_id, sven_id) = (
        s.entity_of(luna, axe).unwrap(),
        s.entity_of(luna, sven).unwrap(),
    );
    let mark = s.checkpoint();
    s.hero(luna).attack(axe);
    let scan_bounces = |s: &TestServer| {
        let (mut noncrit, mut crit, mut last_crit) = (None, None, None);
        for e in s.events_for(luna).since(mark).all() {
            if let EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Physical,
                critical,
                inflictor,
                ..
            } = e.kind
            {
                if target == axe_id && inflictor.is_none() {
                    last_crit = Some(critical);
                } else if target == sven_id
                    && inflictor == Some(Inflictor::Ability(Ab::MOON_GLAIVE))
                    && let Some(was_crit) = last_crit
                {
                    if was_crit {
                        crit.get_or_insert(amount);
                    } else {
                        noncrit.get_or_insert(amount);
                    }
                }
            }
        }
        (noncrit, crit)
    };
    s.wait_until(10.s(), "both noncrit and crit bounces", |s| {
        let (n, c) = scan_bounces(s);
        n.is_some() && c.is_some()
    });
    let (Some(n), Some(c)) = scan_bounces(&s) else {
        unreachable!()
    };
    Interval::attack_difference(&s.view(luna))
        .assert_contains(c - n, "Moon Glaives with and without crit");
}
