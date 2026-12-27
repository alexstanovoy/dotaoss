//! Non-VScript-exportable legacy tests for Viper (`npc_dota_hero_viper`):
//! 1. Poison Attack Shard building targeting & allied tower rejection (structures unsupported in VScript).
//! 2. Predator does not add damage against wounded neutral creep (`spawn_camp_neutral` unsupported in VScript).
//! 3. Manual Poison Attack matches normal attack windup & cadence (`game_time` delta unsupported in VScript).
//! 4. Eul's Cyclone interrupts Mirana Leap (carried over from legacy `viper.rs` combined test).

use dotaoss_core::NeutralKind;
use dotaoss_proto::{Order, RejectReason};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;

fn me() -> Seat {
    Seat::rad(Hero::VIPER)
}

#[test]
fn poison_attack_shard_building_targeting_and_allied_tower_rejection() {
    let (mut sb, [vb, _foeb]) =
        arena_facing([me().level(15).learn(Ab::POISON_ATTACK, 4), pudge_at(1500)]);
    let (enemy_id, enemy_pos) = sb
        .view_of(vb)
        .units()
        .find(|u| {
            u.team == Team::Dire
                && u.kind == UnitKind::Tower
                && (u.statuses.bits & Sf::INVULNERABLE) == 0
        })
        .map(|u| (u.id, u.pos))
        .expect("vulnerable Dire tower");
    let allied_id = sb
        .view_of(vb)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Tower)
        .expect("Radiant tower")
        .id;
    let (enemy_tower, allied_tower) = (sb.unit_handle(vb, enemy_id), sb.unit_handle(vb, allied_id));
    sb.hero(vb).at(east(enemy_pos, -400));

    sb.hero(vb)
        .try_cast_on(Ab::POISON_ATTACK, enemy_tower)
        .expect_rejected(RejectReason::WrongTargetKind);
    sb.hero(vb)
        .shard()
        .try_cast_on(Ab::POISON_ATTACK, allied_tower)
        .expect_rejected(RejectReason::WrongTargetKind);
    sb.hero(vb)
        .cast_on(Ab::POISON_ATTACK, enemy_tower)
        .until_hit();
    sb.expect_effect(enemy_tower, Ef::VIPER_POISON_ATTACK_SLOW);
}

#[test]
fn predator_does_not_add_damage_against_a_wounded_neutral_creep() {
    let (mut s, [viper, _axe]) = TestServer::arena([me().level(18).max_abilities(), axe_at(1500)])
        .with_spectator()
        .build();
    let (_cent_h, cent_pos) = s.spawn_camp_neutral(viper, NeutralKind::CentaurKhan);
    s.hero(viper).at(east(cent_pos, -120)).stop();
    let cid = s
        .view_of(viper)
        .units()
        .filter(|u| u.neutral_creep == Some(NeutralKind::CentaurKhan.id()))
        .min_by_key(|u| u.pos.distance_squared(cent_pos))
        .expect("Centaur visible")
        .id;
    s.hero(viper).damage_on(cid, 500, Dk::Pure);
    let log = s.measure(viper, |s| {
        let mark = s.checkpoint();
        s.hero(viper).order(Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(cid),
        });
        s.wait_until(1.5.s(), "Viper hits Centaur", |s| {
            s.events_for(viper)
                .since(mark)
                .damaged_unit(cid)
                .by_attack()
                .any()
        });
    });
    log.damaged_unit(cid)
        .by(Ab::PREDATOR)
        .positive()
        .assert_none();
}

#[test]
fn manual_poison_attack_matches_attack_windup_and_cadence() {
    let measure = |manual_orb: bool| {
        let (mut s, [v, foe]) =
            arena_facing([me().level(10).learn(Ab::POISON_ATTACK, 4), pudge_at(400)]);
        let t0 = s.game_time();
        if manual_orb {
            s.hero(v)
                .cast_on(Ab::POISON_ATTACK, foe)
                .until_damage_on(foe);
        } else {
            s.hero(v).attack(foe).until_damage_on(foe);
        }
        s.game_time() - t0
    };
    assert_eq!(measure(false), measure(true));
}

#[test]
fn cyclone_interrupts_mirana_leap() {
    let (mut s, [hero, axe]) = arena_of([Seat::rad(Hero::MIRANA), axe_at(350).item(Item::CYCLONE)]);
    s.hero(hero)
        .learn(Ab::LEAP, 4)
        .cast(Ab::LEAP)
        .until_effect(hero, Ef::MIRANA_LEAP);
    s.hero(axe).use_item_on(Item::CYCLONE, hero);
    s.wait_status(hero, Sf::INVULNERABLE);
    let at_cyc = s.view(hero).pos;
    s.advance(0.5.s());
    assert_eq!(s.view(hero).pos, at_cyc);
}
