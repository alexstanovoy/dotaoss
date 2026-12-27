//! What the client is told about Tinker: ability reach with cast range bonuses, effect stat
//! rows, and uncontrollable Deployed Turret authority. Every expected value below was read off
//! live Dota 7029 (`GetEffectiveCastRange`, `FindAllModifiers`).

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, Order, RejectReason, UnitKind,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

#[test]
#[ignore = "pv3 RED: Laser's told reach leaves out the holder's cast range bonuses: live 800 \
            with an Aether Lens, Rust 600"]
fn tinker_laser_reach_includes_an_aether_lens() {
    let (mut s, [tinker]) =
        TestServer::arena([Seat::rad(HeroId::TINKER).level(7).learn(Ab::LASER, 1)]).build();
    let reach = |s: &TestServer| s.view(tinker).ability(Ab::LASER).range();
    // Control: bare Laser reach is 600.
    assert_eq!(reach(&s), Some(600));
    s.hero(tinker).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(800));
}

#[test]
#[ignore = "pv3 RED: Scepter Repair Bots has no effect_stat row for its health regeneration: \
            live 45 HP/s, Rust None"]
fn tinker_repair_bots_has_a_stat_row_for_its_health_regeneration() {
    let laying = Laying::unbonused(0);
    let regen = effect_stat(Ef::TINKER_REPAIR_BOTS, &laying)
        .map(|stat| Fixed::from_ratio(stat.delta.hp_regen_hundredths, 100) + stat.hp_regen);
    assert_eq!(regen, Some(Fixed::from_int(45)));
}

#[test]
#[ignore = "pv3 RED: Scepter Shrink Ray has no effect_stat row for its max HP reduction: \
            live -9% max HP, Rust None"]
fn tinker_shrink_ray_has_a_stat_row_for_its_health_reduction() {
    let laying = Laying::unbonused(0);
    let stat = effect_stat(Ef::TINKER_SHRINK_RAY, &laying);
    assert!(
        stat.is_some_and(|s| s != dotaoss_core::EffectStat::ZERO),
        "expected a non-zero effect_stat row for Scepter Shrink Ray (-9% max HP), got {stat:?}"
    );
}

#[test]
#[ignore = "pv3 RED: Deployed Turrets accept player orders instead of rejecting as uncontrollable \
            summons: Order::Move returns Ok instead of RejectReason::NotYourUnit"]
fn tinker_deployed_turret_rejects_player_orders() {
    let (mut s, [tinker, _foe]) = TestServer::arena([
        Seat::rad(HeroId::TINKER)
            .level(7)
            .learn(Ab::DEPLOY_TURRETS, 1),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();
    s.hero(tinker)
        .cast_on(Ab::DEPLOY_TURRETS, arena_east(100))
        .until_cast();
    let turret = s.wait_spawn(tinker, "deployed turret", |u| {
        u.kind == UnitKind::WardCombat
    });
    // Deployed Turrets are uncontrollable ward summons and must reject player orders.
    s.unit(turret)
        .try_order(Order::Move {
            target: dotaoss_proto::NavTarget::None,
        })
        .expect_rejected(RejectReason::NotYourUnit);
}
