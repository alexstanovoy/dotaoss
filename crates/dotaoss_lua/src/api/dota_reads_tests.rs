//! What Dota 7.42a answers for the unit and ability reads a Workshop pack leans on, over a hand-edited opening view.

use super::guard_tests::{Rig, add_body};
use dotaoss_proto::{
    ActionPhase, Beat, CreepScore, EntityId, Order, SlotId, Team, Tick, UnitActionView, UnitKind,
};

const ENEMY_HERO: u32 = 501;

fn own_slot(snapshot: &crate::state::Snapshot, own: EntityId) -> SlotId {
    snapshot
        .players
        .iter()
        .find(|player| player.unit == Some(own))
        .expect("own player")
        .slot
}

/// An enemy hero told to the seat beside its own, with the scoreboard entry of the other side's seat.
fn add_enemy_hero(snapshot: &mut crate::state::Snapshot, own: EntityId) {
    add_body(snapshot, own, ENEMY_HERO, UnitKind::Hero, Team::Dire, 200);
    snapshot
        .players
        .iter_mut()
        .find(|player| player.team == Team::Dire)
        .expect("a seat of the other side")
        .unit = Some(EntityId::new(ENEMY_HERO, 1));
}

#[test]
fn experience_and_creep_score_of_a_teammate_hero_come_from_its_scoreboard_entry() {
    let mut rig = Rig::new(|snapshot, own| {
        let slot = own_slot(snapshot, own);
        let player = snapshot
            .players
            .iter_mut()
            .find(|player| player.slot == slot)
            .unwrap();
        player.level = 2;
        player.xp = 300;
        player.creep_score = Some(CreepScore {
            last_hits: 12,
            denies: 3,
        });
    });
    rig.run(
        "local bot = GetBot() \
         assert(bot:GetLastHits() == 12 and bot:GetDenies() == 3) \
         assert(bot:GetXPNeededToLevel() == 350, bot:GetXPNeededToLevel())",
    )
    .unwrap();
}

#[test]
fn a_hero_at_the_opening_needs_two_hundred_and_fifty_experience_for_its_second_level() {
    // Dota 7.42a (run probe5): 250 at level 1 before any experience came in.
    let mut rig = Rig::new(|_, _| {});
    rig.run(
        "local bot = GetBot() \
         assert(bot:GetXPNeededToLevel() == 250 and bot:GetLastHits() == 0 and bot:GetDenies() == 0)",
    )
    .unwrap();
}

#[test]
fn a_hero_at_the_last_level_needs_no_experience() {
    let mut rig = Rig::new(|snapshot, own| {
        let slot = own_slot(snapshot, own);
        let player = snapshot
            .players
            .iter_mut()
            .find(|player| player.slot == slot)
            .unwrap();
        player.level = dotaoss_core::rules::HERO_MAX_LEVEL;
        player.xp = dotaoss_core::rules::XP_THRESHOLDS
            [usize::from(dotaoss_core::rules::HERO_MAX_LEVEL) - 1];
    });
    rig.run("assert(GetBot():GetXPNeededToLevel() == 0)")
        .unwrap();
}

#[test]
fn experience_and_creep_score_of_an_enemy_hero_are_not_told_and_counted_as_declined() {
    let mut rig = Rig::new(add_enemy_hero);
    rig.run(
        "local enemy = GetBot():GetNearbyHeroes(400, true, BOT_MODE_NONE)[1] \
         assert(enemy ~= nil) \
         assert(enemy:GetLastHits() == -1 and enemy:GetDenies() == -1 and enemy:GetXPNeededToLevel() == -1)",
    )
    .unwrap();
    let declined = rig.declined();
    for key in [
        "GetLastHits_not_told",
        "GetDenies_not_told",
        "GetXPNeededToLevel_not_told",
    ] {
        assert!(
            declined
                .iter()
                .any(|(name, reads)| name == key && *reads == 1),
            "{key} not counted once: {declined:?}"
        );
    }
}

#[test]
fn creep_score_and_experience_of_a_unit_that_is_no_hero_are_minus_one() {
    // The generated bot API: GetXPNeededToLevel "returns -1 for non-heroes".
    let mut rig = Rig::new(|snapshot, own| {
        add_body(snapshot, own, 502, UnitKind::CreepMelee, Team::Dire, 200);
    });
    rig.run(
        "local creep = GetBot():GetNearbyCreeps(400, true)[1] \
         assert(creep ~= nil) \
         assert(creep:GetLastHits() == -1 and creep:GetDenies() == -1 and creep:GetXPNeededToLevel() == -1)",
    )
    .unwrap();
}

#[test]
fn allied_heroes_listed_around_a_hero_include_it_first_and_its_enemies_do_not() {
    // Dota 7.42a (run probe5): alone a hero listed itself at distance 0; with allies within 500 it listed all of them.
    let mut rig = Rig::new(|snapshot, own| {
        add_body(snapshot, own, 503, UnitKind::Hero, Team::Radiant, 300);
        add_body(snapshot, own, 504, UnitKind::Hero, Team::Dire, 200);
    });
    rig.run(
        "local bot = GetBot() \
         local allies = bot:GetNearbyHeroes(1600, false, BOT_MODE_NONE) \
         assert(#allies == 2, #allies) \
         assert(allies[1] == bot and GetUnitToUnitDistance(bot, allies[2]) == 300) \
         local enemies = bot:GetNearbyHeroes(1600, true, BOT_MODE_NONE) \
         assert(#enemies == 1 and enemies[1] ~= bot)",
    )
    .unwrap();
}

#[test]
fn a_creep_does_not_list_itself_among_the_creeps_around_it() {
    let mut rig = Rig::new(|snapshot, own| {
        add_body(snapshot, own, 505, UnitKind::CreepMelee, Team::Radiant, 100);
        add_body(snapshot, own, 506, UnitKind::CreepMelee, Team::Radiant, 200);
    });
    rig.run(
        "local creeps = GetBot():GetNearbyCreeps(1600, false) \
         assert(#creeps == 2) \
         assert(#creeps[1]:GetNearbyCreeps(1600, false) == 1)",
    )
    .unwrap();
}

#[test]
fn last_attack_time_is_the_second_of_the_latest_attack_and_zero_before_any() {
    let mut rig = Rig::new(|snapshot, own| {
        add_body(snapshot, own, 507, UnitKind::Hero, Team::Radiant, 300);
        snapshot
            .units
            .iter_mut()
            .find(|known| known.unit.id.index() == 507)
            .unwrap()
            .last_attack_at = Some(90);
    });
    rig.run(
        "local bot = GetBot() \
         assert(bot:GetLastAttackTime() == 0) \
         local ally = bot:GetNearbyHeroes(1600, false, BOT_MODE_NONE)[2] \
         assert(ally:GetLastAttackTime() == 3, ally:GetLastAttackTime())",
    )
    .unwrap();
}

#[test]
fn attribute_bonus_is_an_ability_after_the_talents_that_levels_by_name() {
    let mut rig = Rig::new(|snapshot, own| {
        let slot = own_slot(snapshot, own);
        let talent = snapshot
            .talents
            .iter_mut()
            .find(|row| row.slot == slot)
            .expect("talent row of the seat");
        talent.attribute_bonus = 2;
        talent.may_learn_attribute_bonus = Some(true);
    });
    rig.state.borrow_mut().workshop_layout = true;
    rig.run(
        "local bot = GetBot() \
         local bonus = bot:GetAbilityInSlot(15) \
         assert(bonus:GetName() == 'special_bonus_attributes' and bonus:IsTalent()) \
         assert(bonus:GetLevel() == 2 and bonus:CanAbilityBeUpgraded()) \
         assert(bonus:GetMaxLevel() == 7 and bonus:IsHidden()) \
         assert(bot:GetAbilityByName('special_bonus_attributes') == bonus) \
         assert(bot:GetAbilityInSlot(16) == nil) \
         bot:ActionImmediate_LevelAbility('special_bonus_attributes')",
    )
    .unwrap();
    assert!(
        rig.state
            .borrow()
            .orders
            .iter()
            .any(|issued| issued.unit_order() == Some(&Order::LearnAttributeBonus)),
        "leveling the Attribute Bonus by name issues its order"
    );
}

#[test]
fn current_active_ability_is_nil_in_a_workshop_pack_when_the_cast_names_no_ability() {
    // Dota 7.42a answers GetCurrentActiveAbility() without an error also for a cast that names no ability (a town portal channel).
    let mut rig = Rig::new(|snapshot, own| {
        let hero = snapshot
            .units
            .iter_mut()
            .find(|known| known.unit.id == own)
            .unwrap();
        hero.unit.action = Some(UnitActionView {
            began: Tick::new(0),
            phase: ActionPhase::CastPoint,
            phase_zero: Beat::ZERO,
            inflictor: None,
        });
    });
    rig.state.borrow_mut().workshop_layout = true;
    rig.run("assert(GetBot():GetCurrentActiveAbility() == nil)")
        .unwrap();
}

#[test]
fn current_active_ability_raises_in_a_strict_embedding_when_the_cast_names_no_ability() {
    let mut rig = Rig::new(|snapshot, own| {
        let hero = snapshot
            .units
            .iter_mut()
            .find(|known| known.unit.id == own)
            .unwrap();
        hero.unit.action = Some(UnitActionView {
            began: Tick::new(0),
            phase: ActionPhase::CastPoint,
            phase_zero: Beat::ZERO,
            inflictor: None,
        });
    });
    let error = rig.error("return GetBot():GetCurrentActiveAbility()");
    assert!(
        error.contains("active ability is not observed"),
        "the strict embedding keeps its error: {error}"
    );
}

#[test]
fn ability_by_name_of_nil_raises_in_a_strict_embedding() {
    let mut rig = Rig::new(|_, _| {});
    let error = rig.error("return GetBot():GetAbilityByName(nil)");
    assert!(
        error.contains("string expected"),
        "the strict embedding keeps its argument error: {error}"
    );
}
