//! Numbers Dota 7.42a answered for the bodies of a lane: creeps, towers, the ancient and the courier. The audit read
//! them from a dedicated server at 2:30 of a match; each test names the figure it expects.

use dotaoss_proto::{Team, UnitKind};

use crate::api::guard_tests::{Rig, add_body};

/// A Radiant body of `kind` two hundred units from the hero, which the script reads as `body`.
fn rig_with(kind: UnitKind) -> Rig {
    Rig::new(|snapshot, own| add_body(snapshot, own, 80_001, kind, Team::Radiant, 200))
}

/// Binds `body` to the one unit in view that is not a hero.
const BODY: &str = "local body for _, unit in ipairs(GetUnitList(UNIT_LIST_ALL)) do \
    if not unit:IsHero() then body = unit end end";

fn read(rig: &mut Rig, method: &str) -> f64 {
    rig.number(&format!("{BODY} return body:{method}()"))
}

#[test]
fn melee_lane_creep_reports_dota_damage_regeneration_and_bounty() {
    let mut rig = rig_with(UnitKind::CreepMelee);
    assert_eq!(read(&mut rig, "GetBaseDamage"), 21.0);
    assert_eq!(read(&mut rig, "GetBaseHealthRegen"), 0.5);
    assert_eq!(read(&mut rig, "GetBaseManaRegen"), 0.0);
    assert_eq!(read(&mut rig, "GetBountyGoldMin"), 34.0);
    assert_eq!(read(&mut rig, "GetBountyGoldMax"), 39.0);
    assert_eq!(read(&mut rig, "GetBountyXP"), 57.0);
    assert_eq!(read(&mut rig, "GetAcquisitionRange"), 500.0);
}

#[test]
fn ranged_lane_creep_reports_dota_damage_regeneration_and_bounty() {
    let mut rig = rig_with(UnitKind::CreepRanged);
    assert_eq!(read(&mut rig, "GetBaseDamage"), 23.5);
    assert_eq!(read(&mut rig, "GetBaseHealthRegen"), 2.0);
    assert_eq!(read(&mut rig, "GetBaseManaRegen"), 0.75);
    assert_eq!(read(&mut rig, "GetBountyGoldMin"), 43.0);
    assert_eq!(read(&mut rig, "GetBountyGoldMax"), 52.0);
    assert_eq!(read(&mut rig, "GetBountyXP"), 69.0);
    assert_eq!(read(&mut rig, "GetAcquisitionRange"), 600.0);
}

/// A Radiant tier-four tower standing where the map puts one, which is where its definition is found.
fn tower_rig() -> Rig {
    Rig::new(|snapshot, own| {
        add_body(snapshot, own, 80_001, UnitKind::Tower, Team::Radiant, 200);
        let at = snapshot
            .map
            .radiant_towers
            .iter()
            .find(|&&(_, tier, _)| tier == 4)
            .map(|&(_, _, at)| at)
            .expect("a tier-four tower");
        let tick = snapshot.tick;
        let known = snapshot
            .units
            .iter_mut()
            .find(|known| known.unit.id.index() == 80_001)
            .expect("the tower body");
        known.unit.pos = at;
        known.last_visible = (tick, at);
    })
}

#[test]
fn tower_reports_dota_damage_and_pays_nothing() {
    let mut rig = tower_rig();
    assert_eq!(read(&mut rig, "GetBaseDamage"), 172.0);
    assert_eq!(read(&mut rig, "GetBaseHealthRegen"), 0.0);
    assert_eq!(read(&mut rig, "GetBountyGoldMax"), 0.0);
    assert_eq!(read(&mut rig, "GetBountyXP"), 0.0);
    assert_eq!(read(&mut rig, "GetAcquisitionRange"), 700.0);
}

#[test]
fn ancient_is_a_fort_that_regenerates_twelve_and_does_not_attack() {
    let mut rig = rig_with(UnitKind::Ancient);
    assert_eq!(read(&mut rig, "GetBaseDamage"), 0.0);
    assert_eq!(read(&mut rig, "GetBaseHealthRegen"), 12.0);
    assert_eq!(read(&mut rig, "GetAcquisitionRange"), 0.0);
    assert_eq!(
        rig.number(&format!("{BODY} return body:IsFort() and 1 or 0")),
        1.0
    );
}

#[test]
fn courier_pays_no_experience() {
    let mut rig = rig_with(UnitKind::Courier);
    assert_eq!(read(&mut rig, "GetBountyXP"), 0.0);
}

#[test]
fn units_that_are_not_heroes_answer_minus_one_for_damage_ages_and_disable_durations() {
    // Dota: -1 for every TimeSinceDamagedBy* and for both durations, on creeps, towers, the ancient and couriers.
    let mut rig = rig_with(UnitKind::CreepMelee);
    for method in [
        "TimeSinceDamagedByAnyHero",
        "TimeSinceDamagedByCreep",
        "TimeSinceDamagedByTower",
    ] {
        assert_eq!(read(&mut rig, method), -1.0, "{method}");
    }
    for method in ["GetStunDuration", "GetSlowDuration"] {
        let call = format!("{BODY} return body:{method}(true)");
        assert_eq!(rig.number(&call), -1.0, "{method}");
    }
}
