//! Dota 7.42a gameplay parity suite (migrated from `parity_v2_wave3d.rs`, 49 tests).

use bota_core::{NeutralKind, hero_def};
use bota_proto::{
    AbilityId, DamageKind, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    ItemSlot, Order, SlotId, StatusFlags, TalentSlot, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, arena_offset,
    master_key_for_neutral, ms, secs,
};

fn effect_by_key(key: &str) -> EffectId {
    bota_core::EFFECTS
        .iter()
        .find(|d| d.key == key)
        .unwrap_or_else(|| panic!("unknown effect key: {key}"))
        .id
}

fn has_ability_damage(
    s: &bota_testkit::TestServer,
    seat: bota_testkit::SeatHandle,
    since: bota_testkit::Checkpoint,
    ability: AbilityId,
    target_id: EntityId,
) -> bool {
    s.events_for(seat).since(since).all().any(|e| {
        matches!(
            e.kind,
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(ab)),
                amount,
                ..
            } if target == target_id && ab == ability && amount > 0
        )
    })
}

fn camp_neutral_id(
    s: &bota_testkit::TestServer,
    viewer: bota_testkit::SeatHandle,
    kind: NeutralKind,
    near: Vec2,
) -> EntityId {
    s.view_of(viewer)
        .units
        .iter()
        .filter(|u| u.neutral_creep == Some(kind.id()))
        .min_by_key(|u| u.pos.distance_squared(near))
        .expect("neutral visible to hero")
        .id
}

// ============================================================================
// Shard 01 (2 tests)
// ============================================================================

#[test]
fn underlord_invading_force_applies_after_natures_prophet_teleportation() {
    let (mut s, [ul, np, lina]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ABYSSAL_UNDERLORD).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::FURION).at(arena_east(200)),
            SeatSpec::dire(HeroId::LINA).at(arena_east(1200)),
        ])
        .build();
    let _ = (ul, lina);
    s.hero(np).level(18).max_abilities();
    let dest = Vec2::from_ints(7600, 5000);
    s.hero(np)
        .cast_on(AbilityId::TELEPORTATION, dest)
        .until_cast();
    s.wait_until(secs(5.0), "NP arrives via Teleportation", |s| {
        s.view(np).pos == dest
    });
    assert!(s.view(np).has_effect(EffectId::RAID_BOSS_BARRIER));
}

#[test]
fn alchemist_chemical_rage_disjoints_magic_missile() {
    let (mut s, [alch, vs]) =
        TestServer::arena_duel_at(HeroId::ALCHEMIST, HeroId::VENGEFUL_SPIRIT, 1200);
    s.hero(alch).level(18).max_abilities().at(ARENA_WEST).stop();
    s.hero(vs)
        .skills(&[(AbilityId::MAGIC_MISSILE, 1)])
        .at(Vec2::from_ints(8550, 5000))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    let mark = s.checkpoint();
    s.hero(vs)
        .cast_on(AbilityId::MAGIC_MISSILE, alch)
        .until_cast();
    let alch_id = s.view(alch).id;
    s.wait_until(secs(1.0), "Magic Missile projectile in flight", |s| {
        s.view_of(alch)
            .projectiles
            .iter()
            .any(|p| p.target == Some(alch_id))
    });
    s.hero(alch).cast(AbilityId::CHEMICAL_RAGE).until_cast();
    s.advance(secs(1.5));
    assert!(s.view(alch).has_effect(EffectId::CHEMICAL_RAGE));
    assert_eq!(
        s.ability_damage_since(alch, mark, AbilityId::MAGIC_MISSILE, alch),
        0
    );
}

// ============================================================================
// Shard 03 (4 tests)
// ============================================================================

#[test]
fn crystal_clone_does_not_apply_unlearned_frostbite_when_enemy_destroys_it() {
    let (mut s, [cm, lina]) = TestServer::arena_duel_at(HeroId::CRYSTAL_MAIDEN, HeroId::LINA, 350);
    s.hero(cm).shard().at(ARENA_WEST).stop();
    assert_eq!(s.view(cm).ability(AbilityId::FROSTBITE).level, Some(0));
    s.hero(lina)
        .item(ItemId::DAGON_2)
        .at(arena_east(250))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(cm)
        .cast_on(
            AbilityId::CRYSTAL_CLONE,
            ARENA_WEST - Vec2::from_ints(240, 0),
        )
        .until_cast();
    s.advance(ms(500));
    let clone_id = s
        .view_of(lina)
        .units
        .iter()
        .find(|u| {
            u.effects
                .iter()
                .any(|e| e.id == EffectId::CRYSTAL_CLONE_STATUE)
        })
        .expect("enemy sees Crystal Clone")
        .id;
    s.hero(lina)
        .use_item_on(ItemId::DAGON_2, clone_id)
        .until_cast();
    s.advance(ms(350));
    assert!(s.view_of(lina).unit(clone_id).is_none_or(|u| u.hp == 0));
    assert!(!s.view(lina).has_effect(EffectId::FROSTBITE));
}

#[test]
fn clinkz_death_pact_rejects_a_level_six_ancient_within_the_rank_cap() {
    let (mut s, [clinkz, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::CLINKZ).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let _ = axe;
    s.hero(clinkz).level(13).max_abilities();
    assert_eq!(s.view(clinkz).ability(AbilityId::DEATH_PACT).level, Some(3));
    let (_dragon_h, dragon_pos) = s.spawn_camp_neutral(clinkz, NeutralKind::BlackDragon);
    s.hero(clinkz)
        .at(dragon_pos + Vec2::from_ints(220, 0))
        .stop();
    let dragon_id = camp_neutral_id(&s, clinkz, NeutralKind::BlackDragon, dragon_pos);
    let _ = s.hero(clinkz).try_cast_on(AbilityId::DEATH_PACT, dragon_id);
    s.advance(ms(700));
    assert!(
        s.view_of(clinkz).unit(dragon_id).is_some_and(|u| u.hp > 0),
        "rank-3 Death Pact must leave Ancient Black Dragon alive"
    );
}

#[test]
fn disruptor_glimpse_destroys_a_manta_illusion() {
    let (mut s, [dis, axe]) = TestServer::arena_duel_at(HeroId::DISRUPTOR, HeroId::AXE, 300);
    s.hero(dis)
        .skills(&[(AbilityId::GLIMPSE, 1)])
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe).item(ItemId::MANTA).at(arena_east(300)).stop();
    s.hero(axe).use_item(ItemId::MANTA).until_cast();
    s.wait_until(secs(1.0), "Axe Manta illusions spawn", |s| {
        s.illusions_on_team(axe, Team::Dire).len() == 2
    });
    let illu_h = s.illusions_on_team(axe, Team::Dire)[0];
    s.unit(illu_h).root_self(secs(10.0)).disarm_self(secs(10.0));
    let illu_pos = s.unit_view(illu_h).pos;
    // Resolve the disguised illusion's wire handle in Disruptor's view by position.
    let illu_for_dis = s
        .view_of(dis)
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && u.hero == Some(HeroId::AXE))
        .min_by_key(|u| u.pos.distance_squared(illu_pos))
        .expect("Manta illusion visible to Disruptor")
        .id;
    s.hero(dis)
        .cast_on(AbilityId::GLIMPSE, illu_for_dis)
        .until_cast();
    s.advance(secs(1.0));
    assert!(s.view(dis).ability(AbilityId::GLIMPSE).cooldown_left > 0);
    assert!(
        s.try_unit_view(illu_h).is_none_or(|u| u.hp == 0),
        "Glimpse must destroy the targeted Manta illusion"
    );
}

#[test]
fn clinkz_death_pact_rejects_a_helm_dominated_harpy_creep_hero() {
    let (mut s, [clinkz, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::CLINKZ).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    s.hero(clinkz).skills(&[(AbilityId::DEATH_PACT, 1)]);
    s.hero(axe).item(ItemId::HELM_OF_THE_DOMINATOR);
    let (_harpy_h, harpy_pos) = s.spawn_camp_neutral(axe, NeutralKind::HarpyStorm);
    s.hero(axe)
        .at(harpy_pos + Vec2::from_ints(180, 0))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(clinkz)
        .at(harpy_pos + Vec2::from_ints(-180, 0))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    let harpy_for_axe = camp_neutral_id(&s, axe, NeutralKind::HarpyStorm, harpy_pos);
    s.hero(axe)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, harpy_for_axe)
        .until_cast();
    s.advance(ms(350));
    let harpy_for_clinkz = s
        .view_of(clinkz)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.neutral_creep == Some(NeutralKind::HarpyStorm.id()))
        .expect("Helm dominated Harpy visible to Clinkz")
        .id;
    let _ = s
        .hero(clinkz)
        .try_cast_on(AbilityId::DEATH_PACT, harpy_for_clinkz);
    s.advance(ms(500));
    assert!(
        s.view_of(clinkz)
            .unit(harpy_for_clinkz)
            .is_some_and(|u| u.hp > 0),
        "Death Pact must reject a Helm-dominated Harpy creep-hero"
    );
}

// ============================================================================
// Shard 04 (2 tests)
// ============================================================================

#[test]
fn echo_slam_counts_manta_illusions_as_one_echo_each() {
    let (mut s, [es, axe]) = TestServer::arena_duel_at(HeroId::EARTHSHAKER, HeroId::AXE, 250);
    s.hero(es)
        .level(6)
        .skills(&[(AbilityId::ECHO_SLAM, 1)])
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe).item(ItemId::MANTA).at(arena_east(250)).stop();
    s.hero(axe).use_item(ItemId::MANTA).until_cast();
    s.wait_until(secs(1.0), "Axe + 2 Manta illusions present", |s| {
        s.view_of(axe)
            .units
            .iter()
            .filter(|u| u.hero == Some(HeroId::AXE))
            .count()
            == 3
    });
    let mark = s.checkpoint();
    s.hero(es).cast(AbilityId::ECHO_SLAM).until_cast();
    s.advance(secs(2.0));
    let instances = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::ECHO_SLAM))
        .count();
    assert_eq!(instances, 3);
}

#[test]
fn elder_titan_shard_echo_stomp_does_not_swap_while_frostbitten() {
    let (mut s, [et, cm]) =
        TestServer::arena_duel_at(HeroId::ELDER_TITAN, HeroId::CRYSTAL_MAIDEN, 250);
    s.hero(et)
        .level(7)
        .shard()
        .skills(&[(AbilityId::ANCESTRAL_SPIRIT, 1), (AbilityId::ECHO_STOMP, 1)])
        .at(ARENA_WEST)
        .disarm_self(secs(10.0))
        .stop();
    s.hero(cm)
        .level(7)
        .skills(&[(AbilityId::FROSTBITE, 4)])
        .at(arena_east(250))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    let stomp_slot = s
        .view(et)
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::ECHO_STOMP)
        .expect("Echo Stomp slot") as u8;
    s.hero(et).order(Order::ToggleAuto {
        slot: bota_proto::AbilitySlot(stomp_slot),
    });
    s.hero(et)
        .cast_on(AbilityId::ANCESTRAL_SPIRIT, arena_east(480))
        .until_cast();
    s.hero(cm).cast_on(AbilityId::FROSTBITE, et).until_cast();
    s.wait_for_status(et, StatusFlags::ROOTED, secs(1.0));
    let origin = s.view(et).pos;
    s.hero(et).cast(AbilityId::ECHO_STOMP).until_cast();
    s.wait_for_effect(cm, EffectId::ECHO_STOMP_SLEEP, secs(2.5));
    assert!(s.view(et).has_status(StatusFlags::ROOTED));
    assert_eq!(s.view(et).pos, origin);
}

// ============================================================================
// Shard 05 (4 tests)
// ============================================================================

#[test]
fn invoker_forged_spirit_does_not_melt_neutral_ogre_armor() {
    let (mut s, [inv, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let _ = axe;
    s.hero(inv).level(18).max_abilities();
    let (_ogre_h, ogre_pos) = s.spawn_camp_neutral(inv, NeutralKind::OgreMauler);
    s.hero(inv)
        .at(ogre_pos + Vec2::from_ints(-250, 0))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    for orb in [AbilityId::EXORT, AbilityId::EXORT, AbilityId::QUAS] {
        s.hero(inv).cast(orb).until_cast();
    }
    s.hero(inv).cast(AbilityId::INVOKE).until_cast();
    s.hero(inv).cast(AbilityId::FORGE_SPIRIT).until_cast();
    s.advance(ms(150));
    let spirit = s.summons_on_team(inv, Team::Radiant)[0];
    let ogre_id = camp_neutral_id(&s, inv, NeutralKind::OgreMauler, ogre_pos);
    let ogre0 = s.view_of(inv).unit(ogre_id).expect("Ogre Mauler");
    let (hp0, armor0) = (ogre0.hp, ogre0.armor);
    s.unit(spirit).order(Order::Attack {
        target: Target::Unit(ogre_id),
    });
    s.wait_until(secs(2.5), "Forged Spirit damages Ogre Mauler", |s| {
        s.view_of(inv).unit(ogre_id).is_some_and(|u| u.hp < hp0)
    });
    let ogre1 = s.view_of(inv).unit(ogre_id).expect("Ogre Mauler alive");
    assert_eq!(ogre1.armor, armor0);
}

#[test]
fn hoodwink_bushwhack_ignores_enemies_invisible_from_shadow_blade() {
    let center = Vec2::from_ints(8250, 5000);
    let (mut s, [hw, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::HOODWINK).at(center + Vec2::from_ints(0, -230)),
            SeatSpec::dire(HeroId::AXE).at(center + Vec2::from_ints(0, -100)),
        ])
        .build();
    s.hero(hw)
        .level(18)
        .max_abilities()
        .at(center + Vec2::from_ints(0, -230))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe)
        .item("item_invis_sword")
        .at(center + Vec2::from_ints(0, -100))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.plant_tree(hw, center);
    s.hero(axe).use_item("item_invis_sword").until_cast();
    s.wait_for_status(axe, StatusFlags::INVISIBLE, secs(1.0));
    s.hero(hw)
        .cast_on(AbilityId::HOODWINK_BUSHWHACK, center)
        .until_cast();
    s.advance(secs(1.0));
    assert!(s.view(axe).has_status(StatusFlags::INVISIBLE));
    assert!(!s.view(axe).has_status(StatusFlags::STUNNED));
}

#[test]
fn huskar_inner_fire_knocks_nearby_enemies_to_four_hundred_units() {
    let (mut s, [huskar, axe]) = TestServer::arena_duel_at(HeroId::HUSKAR, HeroId::AXE, 1200);
    s.hero(huskar)
        .level(18)
        .max_abilities()
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe)
        .at(arena_east(200))
        .disarm_self(secs(10.0))
        .stop();
    let origin = s.view(huskar).pos;
    s.hero(huskar).cast(AbilityId::INNER_FIRE).until_cast();
    s.advance(secs(1.5));
    let enemy = s.view(axe);
    assert!(enemy.has_status(StatusFlags::SILENCED));
    assert!(
        !origin.within(enemy.pos, Fixed::from_int(390))
            && origin.within(enemy.pos, Fixed::from_int(410)),
        "Inner Fire must knock target to ~400u: origin={origin:?}, pos={:?}",
        enemy.pos
    );
}

#[test]
fn keeper_of_the_light_will_o_wisp_damages_enemy_lane_creeps() {
    let (mut s, [kotl, axe]) =
        TestServer::arena_duel_at(HeroId::KEEPER_OF_THE_LIGHT, HeroId::AXE, 1200);
    s.hero(kotl)
        .level(18)
        .max_abilities()
        .scepter()
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe)
        .at(arena_east(250))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    let aim = s.view(axe).pos;
    s.create_creeps(kotl, true, aim);
    let lane_creeps: Vec<EntityId> = s
        .view_of(kotl)
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .map(|u| u.id)
        .collect();
    assert!(!lane_creeps.is_empty());
    let axe_id = s.entity_of(kotl, axe).unwrap();
    let mark = s.checkpoint();
    s.hero(kotl)
        .cast_on(AbilityId::WILL_O_WISP, aim)
        .until_cast();
    s.advance(secs(2.6));
    assert!(has_ability_damage(
        &s,
        kotl,
        mark,
        AbilityId::WILL_O_WISP,
        axe_id
    ));
    assert!(lane_creeps.iter().any(|&c| has_ability_damage(
        &s,
        kotl,
        mark,
        AbilityId::WILL_O_WISP,
        c
    )));
}

// ============================================================================
// Shard 06 (2 tests)
// ============================================================================

#[test]
fn kez_echo_slash_fells_iron_branch_tree_in_its_path() {
    let tree_at = Vec2::from_ints(8032, 5024);
    let (mut s, [kez, axe]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::AXE, 1500);
    let _ = axe;
    s.hero(kez).level(18).max_abilities();
    s.plant_tree(kez, tree_at);
    // Walk briefly east so Kez faces directly toward the planted tree.
    s.hero(kez)
        .at(tree_at + Vec2::from_ints(-550, 0))
        .move_to(tree_at);
    s.advance(ms(400));
    s.hero(kez).stop().at(tree_at + Vec2::from_ints(-550, 0));
    assert_eq!(s.view_of(kez).planted_trees.len(), 1);

    s.hero(kez).cast(AbilityId::ECHO_SLASH).until_cast();
    s.advance(secs(1.0));
    assert!(s.view_of(kez).planted_trees.is_empty());
}

#[test]
fn kez_grappling_claw_destroys_the_targeted_iron_branch_tree() {
    let tree = Vec2::from_ints(8032, 5024);
    let (mut s, [kez, axe]) = TestServer::arena_duel_at(HeroId::KEZ, HeroId::AXE, 1500);
    let _ = axe;
    s.hero(kez).level(18).max_abilities();
    s.plant_tree(kez, tree);
    s.hero(kez).at(tree + Vec2::from_ints(-500, 0)).stop();
    assert!(s.view_of(kez).planted_trees.contains(&tree));

    s.hero(kez)
        .cast_on(AbilityId::GRAPPLING_CLAW, tree)
        .until_cast();
    s.advance(secs(1.5));
    assert!(!s.view_of(kez).planted_trees.contains(&tree));
}

// ============================================================================
// Shard 07 (6 tests)
// ============================================================================

#[test]
fn luna_eclipse_skips_invisible_bounty_hunter() {
    let (mut s, [luna, bh]) = TestServer::arena_duel_at(HeroId::LUNA, HeroId::BOUNTY_HUNTER, 1200);
    s.all_vision(false);
    s.hero(luna)
        .level(18)
        .max_abilities()
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(bh)
        .level(18)
        .max_abilities()
        .at(arena_east(250))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(bh).cast(AbilityId::SHADOW_WALK).until_cast();
    s.wait_for_status(bh, StatusFlags::INVISIBLE, secs(1.5));
    assert!(s.entity_of(luna, bh).is_none());
    let mark = s.checkpoint();
    s.hero(luna).cast(AbilityId::ECLIPSE).until_cast();
    s.advance(secs(2.6));
    assert_eq!(s.ability_damage_since(bh, mark, AbilityId::ECLIPSE, bh), 0);
}

#[test]
fn marci_dispose_fells_the_tree_at_the_thrown_enemy_landing() {
    let landing = Vec2::from_ints(8032, 5024);
    let (mut s, [marci, axe]) = TestServer::arena_duel_at(HeroId::MARCI, HeroId::AXE, 1500);
    s.hero(marci).level(18).max_abilities();
    s.plant_tree(marci, landing);
    let tree = *s.view_of(marci).planted_trees.last().expect("planted tree");
    s.hero(marci).at(tree + Vec2::from_ints(250, 0)).stop();
    s.hero(axe)
        .at(tree + Vec2::from_ints(400, 0))
        .disarm_self(secs(10.0))
        .stop();
    s.hero(marci)
        .cast_on(AbilityId::MARCI_DISPOSE, axe)
        .until_cast();
    s.advance(secs(1.0));
    assert!(s.view(axe).pos.within(tree, Fixed::from_int(128)));
    assert!(!s.view_of(marci).planted_trees.contains(&tree));
}

#[test]
fn meepo_geomancy_slows_enemies_when_attacking_from_the_river() {
    let river = Vec2::from_ints(8768, 9024);
    let (mut s, [meepo, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO).at(river),
            SeatSpec::dire(HeroId::AXE).at(river + Vec2::from_ints(90, 0)),
        ])
        .build();
    s.hero(axe)
        .at(river + Vec2::from_ints(90, 0))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(meepo).at(river).attack(axe).until_hit();
    // meepo_geomancy water_move_slow 2% of Axe's 315 MS = 308.7.
    assert!(
        (s.view(axe).move_speed - Fixed::from_ratio(3087, 10)).abs() < Fixed::from_ratio(1, 1000),
        "Geomancy must slow Axe by 2% from water, got {:?}",
        s.view(axe).move_speed
    );
}

#[test]
fn meepo_ransack_steals_only_sixty_percent_against_a_dark_troll() {
    let (mut s, [meepo, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let _ = axe;
    s.hero(meepo).level(6).skills(&[(AbilityId::RANSACK, 3)]);
    let (_troll_h, troll_pos) = s.spawn_camp_neutral(meepo, NeutralKind::DarkTroll);
    s.hero(meepo)
        .at(troll_pos + Vec2::from_ints(-105, 0))
        .stop();
    let troll_id = camp_neutral_id(&s, meepo, NeutralKind::DarkTroll, troll_pos);
    let mark = s.checkpoint();
    s.hero(meepo).order(Order::Attack {
        target: Target::Unit(troll_id),
    });
    s.wait_until(secs(1.5), "Meepo lands Ransack on Dark Troll", |s| {
        has_ability_damage(s, meepo, mark, AbilityId::RANSACK, troll_id)
    });
    let dmg = s
        .events_for(meepo)
        .since(mark)
        .damaged_unit(troll_id)
        .by(Inflictor::Ability(AbilityId::RANSACK))
        .amounts()[0];
    assert_eq!(dmg, 7);
}

#[test]
fn meepo_earthbind_roots_heroes_and_leaves_roshan_unbound() {
    let (mut s, [meepo, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    s.start_game();
    s.hero(meepo).skills(&[(AbilityId::EARTHBIND, 1)]);
    let rosh_pos = s
        .full_view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan spawned")
        .pos;
    s.hero(meepo).at(rosh_pos + Vec2::from_ints(405, 0)).stop();
    s.hero(axe)
        .at(rosh_pos + Vec2::from_ints(120, 0))
        .disarm_self(secs(10.0))
        .stop();
    s.hero(meepo)
        .cast_on(AbilityId::EARTHBIND, rosh_pos)
        .until_cast();
    s.advance(ms(700));
    assert!(s.view(axe).has_status(StatusFlags::ROOTED));
    let rosh_bits = s
        .full_view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan present")
        .statuses
        .bits;
    assert_eq!(rosh_bits & StatusFlags::ROOTED, 0);
}

#[test]
fn mars_arena_spear_knockback_persists_after_contact() {
    let (mut s, [mars, axe]) = TestServer::arena_duel_at(HeroId::MARS, HeroId::AXE, 1200);
    s.hero(mars)
        .level(6)
        .skills(&[(AbilityId::ARENA_OF_BLOOD, 1)])
        .at(ARENA_WEST)
        .stop();
    let center = s.view(mars).pos;
    s.hero(axe)
        .at(center + Vec2::from_ints(490, 120))
        .disarm_self(secs(10.0))
        .stop();
    let axe_id = s.entity_of(mars, axe).unwrap();
    let mark = s.checkpoint();
    s.hero(mars)
        .cast_on(AbilityId::ARENA_OF_BLOOD, center)
        .until_cast();
    s.wait_until(secs(1.0), "Arena spear hits Axe", |s| {
        has_ability_damage(s, mars, mark, AbilityId::ARENA_OF_BLOOD, axe_id)
    });
    assert!(
        s.view(axe)
            .forced
            .is_some_and(|m| m.ability == AbilityId::ARENA_OF_BLOOD)
    );
}

// ============================================================================
// Shard 08 (1 test)
// ============================================================================

#[test]
fn muerta_pierce_the_veil_prevents_attacks_on_buildings() {
    let (mut s, [muerta, axe]) = TestServer::arena_duel_at(HeroId::MUERTA, HeroId::AXE, 1200);
    let _ = axe;
    s.all_vision(true);
    s.hero(muerta).level(18).max_abilities().invulnerable(true);
    let (tid, tpos) = s
        .view_of(muerta)
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .min_by_key(|u| u.pos.distance_squared(ARENA_WEST))
        .map(|u| (u.id, u.pos))
        .expect("Dire tower");
    s.hero(muerta).at(tpos - Vec2::from_ints(260, 0)).stop();
    s.hero(muerta).cast(AbilityId::PIERCE_THE_VEIL).until_cast();
    s.wait_for_effect(muerta, EffectId::PIERCE_THE_VEIL, secs(1.2));
    let mark = s.checkpoint();
    let _ = s.hero(muerta).try_order(Order::Attack {
        target: Target::Unit(tid),
    });
    s.advance(secs(1.2));
    let muerta_id = s.view(muerta).id;
    let launched = s.events_for(muerta).since(mark).all().any(|e| {
        matches!(
            e.kind,
            EventKind::AttackLaunched { attacker, target: Some(t) }
                if attacker == muerta_id && t == tid
        )
    });
    assert!(!launched, "Pierce the Veil must prevent attacking towers");
}

// ============================================================================
// Shard 09 (2 tests)
// ============================================================================

#[test]
fn madstone_bundle_is_collected_when_a_hero_walks_over_it() {
    let (mut s, [sven, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .neutral_items(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    s.start_game();
    s.spawn_neutrals();
    let pos = s
        .full_view()
        .units
        .iter()
        .find(|u| {
            u.team == Team::Neutral
                && u.neutral_creep.is_some()
                && !matches!(u.kind, UnitKind::Roshan | UnitKind::Tormentor)
        })
        .expect("at least one neutral camp spawned")
        .pos;
    // Plant a Radiant observer ward right on the camp so both creeps and dropped loot stay visible.
    s.hero(sven).item("item_ward_observer").at(pos).stop();
    s.hero(sven).use_item_on("item_ward_observer", pos);
    s.advance(ms(150));
    s.hero(axe)
        .at(pos + Vec2::from_ints(350, 0))
        .root_self(secs(15.0))
        .disarm_self(secs(15.0));
    s.hero(sven).at(pos + Vec2::from_ints(-220, 0)).stop();
    let mark = s.checkpoint();
    let mut killed = 0usize;
    for _ in 0..12 {
        let Some(cid) = s
            .view_of(sven)
            .units
            .iter()
            .find(|u| {
                u.team == Team::Neutral
                    && u.neutral_creep.is_some()
                    && !matches!(u.kind, UnitKind::Roshan | UnitKind::Tormentor)
                    && u.pos.within(pos, Fixed::from_int(550))
            })
            .map(|u| u.id)
        else {
            break;
        };
        s.hero(sven).destroy(cid);
        killed += 1;
    }
    assert!(killed > 0, "must destroy camp creeps");
    s.advance(ms(67));
    let bundle = s
        .view_of(sven)
        .loot
        .iter()
        .find(|l| l.item == ItemId::MADSTONE_BUNDLE)
        .copied()
        .unwrap_or_else(|| {
            panic!(
                "contested camp clear drops a visible Madstone Bundle (killed={killed}, loot={:?}, full_loot={:?})",
                s.view_of(sven).loot,
                s.full_view().loot
            )
        });
    s.hero(sven).move_to(bundle.pos);
    s.advance(secs(2.5));
    assert!(s.view(sven).pos.within(bundle.pos, Fixed::from_int(100)));
    assert!(!s.view_of(sven).loot.iter().any(|l| l.id == bundle.id));
    let madstone = s
        .events_for(sven)
        .since(mark)
        .all()
        .filter_map(|e| match &e.kind {
            EventKind::NeutralCrafting(view) => Some(view.madstone),
            _ => None,
        })
        .last()
        .unwrap_or(0);
    assert!(
        madstone >= 2,
        "walking over Madstone Bundle must award Madstone, got {madstone}"
    );
}

#[test]
fn phantom_assassin_blur_survives_a_regular_attack_on_a_neutral_creep() {
    let (mut s, [pa, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_ASSASSIN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let _ = axe;
    let (_golem_h, golem_pos) = s.spawn_camp_neutral(pa, NeutralKind::FrostbittenGolem);
    s.hero(pa).at(golem_pos + Vec2::from_ints(-115, 0)).stop();
    let golem_id = camp_neutral_id(&s, pa, NeutralKind::FrostbittenGolem, golem_pos);
    s.hero(pa).cast(AbilityId::BLUR).until_cast();
    s.wait_for_effect(pa, EffectId::BLUR_ACTIVE, secs(1.0));
    let mark = s.checkpoint();
    s.hero(pa).order(Order::Attack {
        target: Target::Unit(golem_id),
    });
    s.wait_until(secs(1.5), "PA hits Frostbitten Golem", |s| {
        s.events_for(pa)
            .since(mark)
            .damaged_unit(golem_id)
            .by_attack()
            .count()
            >= 1
    });
    assert!(s.view(pa).has_effect(EffectId::BLUR_ACTIVE));
}

// ============================================================================
// Shard 10 (1 test)
// ============================================================================

#[test]
fn razor_storm_surge_prioritizes_a_second_hero_over_nearer_creeps() {
    let (mut s, [razor, lion, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::RAZOR).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LION).at(arena_east(1200)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(1400)),
        ])
        .build();
    s.hero(razor).skills(&[(AbilityId::STORM_SURGE, 1)]);
    s.hero(lion).skills(&[(AbilityId::HEX, 1)]);
    let (_tad_h, camp_pos) = s.spawn_camp_neutral(razor, NeutralKind::Tadpole);
    // Razor 290u west of Tadpole camp; Lion 525u away; Sven 500u away (farther than Tadpoles).
    let razor_pos = camp_pos + Vec2::from_ints(-290, 0);
    s.hero(razor)
        .at(razor_pos)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(lion)
        .at(razor_pos + Vec2::from_ints(-525, 0))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(sven)
        .at(razor_pos + Vec2::from_ints(-435, -250))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    let mark = s.checkpoint();
    s.hero(lion).cast_on(AbilityId::HEX, razor).until_cast();
    s.advance(secs(1.0));
    assert!(s.ability_damage_since(lion, mark, AbilityId::STORM_SURGE, lion) > 0);
    assert!(s.ability_damage_since(sven, mark, AbilityId::STORM_SURGE, sven) > 0);
}

// ============================================================================
// Shard 11 (9 tests)
// ============================================================================

#[test]
fn polliwog_charm_grants_water_movespeed_inside_slardar_puddle() {
    let brawny = bota_core::item_by_key("item_enhancement_brawny");
    let key = master_key_for_neutral(1, HeroId::AXE, 0, 1, "item_polliwog_charm", brawny, false);
    let (mut s, [slardar, axe, lina]) = ScenarioBuilder::new()
        .arena_defaults()
        .seed(0)
        .neutral_items(true)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::SLARDAR).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::AXE).at(arena_east(80)),
            SeatSpec::dire(HeroId::LINA).at(arena_east(1400)),
        ])
        .build();
    let _ = lina;
    s.hero(slardar)
        .skills(&[(AbilityId::SLITHEREEN_CRUSH, 1)])
        .at(ARENA_WEST)
        .stop();
    s.hero(axe)
        .craft_neutral_item(1, "item_polliwog_charm", brawny, false)
        .at(arena_east(80))
        .stop();
    let axe_self = s.view(axe).id;
    s.hero(axe).order(Order::Use {
        slot: ItemSlot::NEUTRAL,
        target: Target::Unit(axe_self),
    });
    s.advance(ms(150));
    let dry_ms = s.view(axe).move_speed;
    s.hero(slardar)
        .cast(AbilityId::SLITHEREEN_CRUSH)
        .until_cast();
    s.advance(ms(850));
    let puddle_ms = s.view(axe).move_speed;
    assert!(
        (puddle_ms - Fixed::from_ratio(3465, 10)).abs() < Fixed::from_ratio(1, 1000),
        "Polliwog Charm +10% water MS in Slardar puddle: dry={dry_ms:?}, puddle={puddle_ms:?}"
    );
}

#[test]
fn frogmen_riverborn_aura_activates_inside_slardar_puddle() {
    let (mut s, [slardar, lina]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SLARDAR).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LINA).at(arena_east(1400)),
        ])
        .build();
    let _ = lina;
    s.start_game();
    s.set_game_time(35 * 60);
    s.hero(slardar)
        .skills(&[(AbilityId::SLITHEREEN_CRUSH, 1)])
        .item("item_helm_of_the_overlord");
    let (_frog_h, frog_pos) = s.spawn_camp_neutral(slardar, NeutralKind::AncientFrog);
    s.hero(slardar)
        .at(frog_pos + Vec2::from_ints(-120, 0))
        .stop();
    let frog_id = camp_neutral_id(&s, slardar, NeutralKind::AncientFrog, frog_pos);
    s.hero(slardar)
        .use_item_on("item_helm_of_the_overlord", frog_id)
        .until_cast();
    s.advance(ms(150));
    let dom_frog = s.controlled_unit(slardar, |u| {
        u.team == Team::Radiant && u.neutral_creep == Some(NeutralKind::AncientFrog.id())
    });
    // Teleport Slardar and the dominated frog to dry land at ARENA_WEST and let water aura linger expire.
    s.hero(slardar).at(ARENA_WEST).stop();
    s.unit(dom_frog).at(arena_east(80)).stop();
    s.advance(secs(1.0));
    let dry_ms = s.unit_view(dom_frog).move_speed;
    assert_eq!(
        s.view(slardar).move_speed,
        Fixed::from_int(hero_def(HeroId::SLARDAR).unwrap().unit.move_speed)
    );
    s.hero(slardar)
        .cast(AbilityId::SLITHEREEN_CRUSH)
        .until_cast();
    s.advance(ms(850));
    assert!(s.unit_view(dom_frog).move_speed > dry_ms);
}

#[test]
fn psychic_headband_breaks_slark_pounce_leash() {
    let key = master_key_for_neutral(0, HeroId::LINA, 0, 2, "item_psychic_headband", None, false);
    let (mut s, [lina, axe, slark]) = ScenarioBuilder::new()
        .arena_defaults()
        .seed(0)
        .neutral_items(true)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::LINA).at(arena_offset(-200, 0)),
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SLARK).at(arena_east(1200)),
        ])
        .build();
    s.hero(lina)
        .craft_neutral_item(2, "item_psychic_headband", None, false)
        .at(arena_offset(-200, 0))
        .stop();
    s.hero(axe).at(ARENA_WEST).disarm_self(secs(10.0)).stop();
    s.hero(slark)
        .skills(&[(AbilityId::POUNCE, 1)])
        .at(arena_east(220))
        .move_to(ARENA_WEST);
    s.advance(ms(250));
    s.hero(slark).cast(AbilityId::POUNCE).until_cast();
    s.wait_for_effect(axe, EffectId::POUNCE_LEASH, secs(1.0));
    let axe_for_lina = s.entity_of(lina, axe).unwrap();
    s.hero(lina).order(Order::Use {
        slot: ItemSlot::NEUTRAL,
        target: Target::Unit(axe_for_lina),
    });
    s.advance(ms(450));
    assert!(!s.view(axe).has_effect(EffectId::POUNCE_LEASH));
}

#[test]
fn rattlecage_does_not_fire_at_invisible_enemies() {
    let key = master_key_for_neutral(0, HeroId::AXE, 0, 3, "item_rattlecage", None, false);
    let (mut s, [axe, lina, pudge]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .seed(0)
        .neutral_items(true)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LINA).at(arena_east(1200)),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(1400)),
        ])
        .build();
    s.hero(axe)
        .craft_neutral_item(3, "item_rattlecage", None, false)
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(lina)
        .level(6)
        .skills(&[(AbilityId::LAGUNA_BLADE, 1)])
        .at(arena_east(550))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(pudge)
        .item("item_invis_sword")
        .at(arena_east(220))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(pudge).use_item("item_invis_sword").until_cast();
    s.wait_for_status(pudge, StatusFlags::INVISIBLE, secs(1.0));
    assert!(s.entity_of(axe, pudge).is_none());

    let hp0 = s.view(pudge).hp;
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, axe)
        .until_cast();
    s.advance(secs(1.0));
    assert_eq!(s.view(pudge).hp, hp0);
}

#[test]
fn ringmaster_scepter_escape_act_skips_daggers_when_impalement_arts_is_unlearned() {
    let (mut s, [rm, axe]) = TestServer::arena_duel_at(HeroId::RINGMASTER, HeroId::AXE, 1200);
    s.hero(rm)
        .scepter()
        .skills(&[(AbilityId::ESCAPE_ACT, 1)])
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe)
        .at(arena_east(450))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    let hp0 = s.view(axe).hp;
    s.hero(rm).cast_on(AbilityId::ESCAPE_ACT, rm).until_cast();
    s.advance(secs(5.0));
    assert_eq!(s.view(axe).hp, hp0);
    assert!(
        !s.view(axe)
            .has_effect(EffectId::RINGMASTER_IMPALEMENT_BLEED)
    );
}

#[test]
fn sand_king_burrowstrike_does_not_apply_caustic_finale_to_creeps() {
    let (mut s, [sk, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SAND_KING).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let _ = axe;
    s.start_game();
    s.set_game_time(35 * 60);
    s.hero(sk).skills(&[(AbilityId::BURROWSTRIKE, 1)]);
    let (_frog_h, frog_pos) = s.spawn_camp_neutral(sk, NeutralKind::AncientFrog);
    s.hero(sk).at(frog_pos + Vec2::from_ints(-220, 0)).stop();
    let frog_id = camp_neutral_id(&s, sk, NeutralKind::AncientFrog, frog_pos);
    let mark = s.checkpoint();
    s.hero(sk)
        .cast_on(AbilityId::BURROWSTRIKE, frog_pos + Vec2::from_ints(100, 0))
        .until_cast();
    s.advance(ms(650));
    assert!(has_ability_damage(
        &s,
        sk,
        mark,
        AbilityId::BURROWSTRIKE,
        frog_id
    ));
    let frog = s.view_of(sk).unit(frog_id).expect("Ancient Frog visible");
    assert!(
        !frog
            .effects
            .iter()
            .any(|e| e.id == EffectId::CAUSTIC_FINALE_ORB)
    );
}

#[test]
fn shadow_shaman_fowl_play_disjoints_incoming_projectiles() {
    let (mut s, [ss, wk]) =
        TestServer::arena_duel_at(HeroId::SHADOW_SHAMAN, HeroId::WRAITH_KING, 1200);
    s.hero(ss)
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(wk)
        .skills(&[(AbilityId::WRAITHFIRE_BLAST, 1)])
        .at(arena_east(500))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(wk)
        .cast_on(AbilityId::WRAITHFIRE_BLAST, ss)
        .until_cast();
    s.advance(ms(33));
    s.hero(ss).damage(1000, DamageKind::Pure);
    s.wait_for_effect(ss, EffectId::FOWL_PLAY_CHICKEN, secs(0.5));
    s.advance(secs(1.0));
    assert!(!s.view(ss).has_effect(EffectId::WRAITHFIRE_BLAST_DOT));
}

#[test]
fn shredder_stationary_chakram_cuts_trees_planted_inside_its_radius() {
    let (mut s, [timber, axe]) = TestServer::arena_duel_at(HeroId::SHREDDER, HeroId::AXE, 1200);
    s.hero(timber)
        .level(6)
        .skills(&[(AbilityId::CHAKRAM, 1)])
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe)
        .item("item_branches")
        .at(arena_east(450))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(timber)
        .cast_on(AbilityId::CHAKRAM, arena_east(300))
        .until_cast();
    s.advance(secs(1.0));
    s.hero(axe)
        .use_item_on("item_branches", arena_east(340))
        .until_cast();
    s.advance(ms(150));
    assert!(!s.view_of(timber).planted_trees.is_empty());
    s.advance(secs(1.6));
    assert!(s.view_of(timber).planted_trees.is_empty());
}

#[test]
fn wraith_king_shard_reincarnation_skips_skeletons_when_bone_guard_is_unlearned() {
    let (mut s, [wk, axe]) = TestServer::arena_duel_at(HeroId::WRAITH_KING, HeroId::AXE, 1200);
    let _ = axe;
    s.hero(wk)
        .level(6)
        .shard()
        .skills(&[(AbilityId::REINCARNATION, 1)])
        .at(ARENA_WEST)
        .stop();
    let count_rad = |s: &bota_testkit::TestServer| {
        s.view_of(wk)
            .units
            .iter()
            .filter(|u| {
                u.team == Team::Radiant && !matches!(u.kind, UnitKind::Hero | UnitKind::Courier)
            })
            .count()
    };
    let before = count_rad(&s);
    s.hero(wk).cast(AbilityId::REINCARNATION).until_cast();
    s.advance(secs(1.0));
    assert_eq!(count_rad(&s).saturating_sub(before), 0);
}

// ============================================================================
// Shard 12 (3 tests)
// ============================================================================

#[test]
fn skywrath_mystic_flare_destroys_manta_illusions_even_beside_a_real_hero() {
    let (mut s, [sky, axe]) = TestServer::arena_duel_at(HeroId::SKYWRATH_MAGE, HeroId::AXE, 1200);
    s.hero(sky)
        .level(18)
        .max_abilities()
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe).item(ItemId::MANTA).at(arena_east(350)).stop();
    s.hero(axe).use_item(ItemId::MANTA).until_cast();
    s.wait_until(secs(1.0), "Axe Manta illusions spawn", |s| {
        s.illusions_on_team(axe, Team::Dire).len() == 2
    });
    let illus = s.illusions_on_team(axe, Team::Dire);
    for &ill in &illus {
        s.unit(ill).root_self(secs(10.0)).disarm_self(secs(10.0));
    }
    s.hero(sky)
        .cast_on(AbilityId::MYSTIC_FLARE, arena_east(350))
        .until_cast();
    s.advance(ms(700));
    let surviving = illus
        .iter()
        .filter(|&&ill| s.try_unit_view(ill).is_some_and(|u| u.hp > 0))
        .count();
    assert_eq!(surviving, 0);
}

#[test]
fn snapfire_scatterblast_talent_pushes_only_point_blank_targets_to_the_boundary() {
    let (mut s, [snap, axe, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SNAPFIRE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(1400)),
        ])
        .build();
    s.hero(snap)
        .level(20)
        .max_abilities()
        .talent(TalentSlot(4))
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe)
        .at(arena_east(300))
        .disarm_self(secs(10.0))
        .stop();
    s.hero(sven)
        .at(arena_east(510))
        .disarm_self(secs(10.0))
        .stop();
    let origin = s.view(snap).pos;
    let far0 = s.view(sven).pos;
    s.hero(snap)
        .cast_on(AbilityId::SCATTERBLAST, arena_east(650))
        .until_cast();
    s.advance(secs(1.1));
    assert!(
        s.view(axe)
            .pos
            .within(origin + Vec2::from_ints(450, 0), Fixed::from_int(30))
    );
    assert_eq!(s.view(sven).pos, far0);
}

#[test]
fn skywrath_ancient_seal_silences_a_centaur_without_amplifying_spell_damage() {
    let (mut s, [sky, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SKYWRATH_MAGE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let _ = axe;
    s.hero(sky).level(18).max_abilities().item(ItemId::DAGON);
    let (_cent_h, cent_pos) = s.spawn_camp_neutral(sky, NeutralKind::CentaurKhan);
    s.hero(sky)
        .at(cent_pos + Vec2::from_ints(-250, 0))
        .root_self(secs(15.0))
        .disarm_self(secs(15.0));
    let cid = camp_neutral_id(&s, sky, NeutralKind::CentaurKhan, cent_pos);

    let m1 = s.checkpoint();
    s.hero(sky).use_item_on(ItemId::DAGON, cid).until_cast();
    s.advance(ms(300));
    let before = s
        .events_for(sky)
        .since(m1)
        .damaged_unit(cid)
        .by(Inflictor::Item(ItemId::DAGON))
        .amounts()[0];

    s.hero(sky).refresh();
    s.hero(sky)
        .cast_on(AbilityId::ANCIENT_SEAL, cid)
        .until_cast();
    s.advance(ms(350));
    assert!(
        s.view_of(sky)
            .unit(cid)
            .expect("Centaur visible")
            .effects
            .iter()
            .any(|e| e.id == EffectId::ANCIENT_SEAL)
    );
    let m2 = s.checkpoint();
    s.hero(sky).use_item_on(ItemId::DAGON, cid).until_cast();
    s.advance(ms(300));
    let after = s
        .events_for(sky)
        .since(m2)
        .damaged_unit(cid)
        .by(Inflictor::Item(ItemId::DAGON))
        .amounts()[0];
    assert_eq!(after, before);
}

// ============================================================================
// Shard 13 (1 test)
// ============================================================================

#[test]
fn sven_warcry_buffs_the_allied_hero_and_leaves_the_lane_creep_unchanged() {
    let (mut s, [sven, axe, tide]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::AXE).at(arena_east(140)),
            SeatSpec::dire(HeroId::TIDEHUNTER).at(arena_east(1200)),
        ])
        .build();
    let _ = tide;
    s.hero(sven)
        .skills(&[(AbilityId::WARCRY, 1)])
        .at(ARENA_WEST)
        .stop();
    s.hero(axe).at(arena_east(140)).stop();
    s.create_creeps(sven, false, arena_offset(0, 140));
    let cid = s
        .view_of(sven)
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .min_by_key(|u| u.pos.distance_squared(arena_offset(0, 140)))
        .expect("allied lane creep")
        .id;
    let armor0 = s.view_of(sven).unit(cid).unwrap().armor;
    s.hero(sven).cast(AbilityId::WARCRY).until_cast();
    s.advance(ms(100));
    assert!(s.view(axe).has_effect(EffectId::WARCRY));
    let creep = s.view_of(sven).unit(cid).unwrap();
    assert!(!creep.effects.iter().any(|e| e.id == EffectId::WARCRY));
    assert_eq!(creep.armor, armor0);
}

// ============================================================================
// Shard 14 (6 tests)
// ============================================================================

#[test]
fn snowball_windup_leaves_bystanding_allied_hero_outside() {
    let (mut s, [tusk, cm, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TUSK).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN).at(arena_east(100)),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    s.hero(tusk).level(18).max_abilities().at(ARENA_WEST).stop();
    s.hero(cm).at(arena_east(100)).stop();
    s.hero(axe)
        .at(arena_east(450))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(tusk).cast_on(AbilityId::SNOWBALL, axe).until_cast();
    s.advance(ms(600));
    assert!(s.view(tusk).has_effect(EffectId::TUSK_SNOWBALL_MOVEMENT));
    assert!(!s.view(cm).has_effect(EffectId::TUSK_SNOWBALL_MOVEMENT));
}

#[test]
fn walrus_kick_damages_enemy_hero_at_landing() {
    let (mut s, [tusk, axe, pudge]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TUSK).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(1400)),
        ])
        .build();
    s.hero(tusk)
        .level(18)
        .max_abilities()
        .scepter()
        .at(ARENA_WEST)
        .stop();
    s.hero(axe)
        .at(arena_east(150))
        .disarm_self(secs(10.0))
        .stop();
    s.hero(pudge)
        .at(arena_offset(1300, 100))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    let mark = s.checkpoint();
    s.hero(tusk)
        .cast_on(AbilityId::WALRUS_KICK, axe)
        .until_cast();
    s.advance(secs(1.8));
    assert!(s.ability_damage_since(tusk, mark, AbilityId::WALRUS_KICK, axe) > 0);
    assert!(
        s.view(axe)
            .pos
            .within(s.view(pudge).pos, Fixed::from_int(250))
    );
    assert!(s.ability_damage_since(tusk, mark, AbilityId::WALRUS_KICK, pudge) > 0);
}

#[test]
fn bitter_chill_does_not_reduce_an_ogre_seal_pups_attack_speed() {
    let (mut s, [tusk, cm, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::TUSK).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN).at(arena_east(400)),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let _ = axe;
    let (_pup_h, pup_pos) = s.spawn_camp_neutral(cm, NeutralKind::OgreSealPup);
    s.hero(cm)
        .at(pup_pos + Vec2::from_ints(200, 0))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(tusk)
        .at(pup_pos + Vec2::from_ints(-200, 0))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.advance(ms(200));
    let pup_id = camp_neutral_id(&s, cm, NeutralKind::OgreSealPup, pup_pos);
    let near_as = s.view_of(cm).unit(pup_id).unwrap().attack_speed;
    s.hero(tusk).at(pup_pos + Vec2::from_ints(-800, 0));
    s.advance(ms(250));
    let away_as = s.view_of(cm).unit(pup_id).unwrap().attack_speed;
    assert_eq!(near_as, away_as);
}

#[test]
fn soul_rip_does_not_drain_invisible_riki() {
    let (mut s, [undying, axe, riki]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::UNDYING).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
            SeatSpec::dire(HeroId::RIKI).at(arena_east(1400)),
        ])
        .build();
    s.hero(undying)
        .level(18)
        .max_abilities()
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe)
        .at(arena_east(200))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(riki)
        .item("item_shadow_amulet")
        .at(arena_east(350))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(riki)
        .use_item_on("item_shadow_amulet", riki)
        .until_cast();
    s.wait_for_status(riki, StatusFlags::INVISIBLE, secs(2.5));
    assert!(s.entity_of(undying, riki).is_none());
    let mark = s.checkpoint();
    s.hero(undying)
        .cast_on(AbilityId::SOUL_RIP, axe)
        .until_cast();
    s.advance(secs(1.0));
    assert_eq!(
        s.ability_damage_since(riki, mark, AbilityId::SOUL_RIP, riki),
        0
    );
}

#[test]
fn nether_swap_interrupts_an_allied_town_portal_channel() {
    let (mut s, [vs, cm, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VENGEFUL_SPIRIT).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN).at(arena_east(250)),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let _ = axe;
    s.hero(vs).level(18).max_abilities().at(ARENA_WEST).stop();
    s.hero(cm).at(arena_east(250)).refresh().stop();
    s.hero(cm).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::None,
    });
    s.wait_until(secs(0.6), "CM channels TP", |s| {
        s.view_of(cm)
            .teleports
            .iter()
            .any(|tp| tp.slot == SlotId(1))
    });
    s.hero(vs).cast_on(AbilityId::NETHER_SWAP, cm).until_cast();
    s.advance(ms(800));
    assert!(
        !s.view_of(cm)
            .teleports
            .iter()
            .any(|tp| tp.slot == SlotId(1))
    );
}

#[test]
fn predator_does_not_add_damage_against_a_wounded_neutral_creep() {
    let (mut s, [viper, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::VIPER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1500)),
        ])
        .build();
    let _ = axe;
    s.hero(viper).level(18).max_abilities();
    let (_cent_h, cent_pos) = s.spawn_camp_neutral(viper, NeutralKind::CentaurKhan);
    s.hero(viper).at(cent_pos + Vec2::from_ints(-120, 0)).stop();
    let cid = camp_neutral_id(&s, viper, NeutralKind::CentaurKhan, cent_pos);
    s.hero(viper).damage_on(cid, 500, DamageKind::Pure);
    let mark = s.checkpoint();
    s.hero(viper).order(Order::Attack {
        target: Target::Unit(cid),
    });
    s.wait_until(secs(1.5), "Viper hits Centaur", |s| {
        s.events_for(viper)
            .since(mark)
            .damaged_unit(cid)
            .by_attack()
            .count()
            >= 1
    });
    assert!(!has_ability_damage(
        &s,
        viper,
        mark,
        AbilityId::PREDATOR,
        cid
    ));
}

// ============================================================================
// Shard 15 (6 tests)
// ============================================================================

#[test]
fn fatal_bonds_skips_an_invisible_secondary_target() {
    let (mut s, [warlock, axe, bh]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::WARLOCK).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
            SeatSpec::dire(HeroId::BOUNTY_HUNTER).at(arena_east(1400)),
        ])
        .build();
    s.hero(warlock)
        .level(6)
        .max_abilities()
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe)
        .at(arena_east(250))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(bh)
        .level(6)
        .max_abilities()
        .at(arena_east(430))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(bh).cast(AbilityId::SHADOW_WALK).until_cast();
    s.wait_for_status(bh, StatusFlags::INVISIBLE, secs(1.5));
    assert!(s.entity_of(warlock, bh).is_none());
    s.hero(warlock)
        .cast_on(AbilityId::FATAL_BONDS, axe)
        .until_cast();
    s.advance(ms(500));
    assert!(s.view(axe).has_effect(EffectId::FATAL_BONDS));
    assert!(!s.view(bh).has_effect(EffectId::FATAL_BONDS));
}

#[test]
fn maledict_curses_player_controlled_lycan_wolves() {
    let (mut s, [wd, lycan]) = TestServer::arena_duel_at(HeroId::WITCH_DOCTOR, HeroId::LYCAN, 1200);
    s.hero(wd)
        .level(19)
        .max_abilities()
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(lycan)
        .skills(&[(AbilityId::SUMMON_WOLVES, 1)])
        .at(arena_east(250))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(lycan).cast(AbilityId::SUMMON_WOLVES).until_cast();
    s.wait_until(secs(1.0), "Lycan wolf spawns", |s| {
        s.view_of(wd)
            .units
            .iter()
            .any(|u| u.team == Team::Dire && u.kind == UnitKind::Summon)
    });
    let (wolf_id, wolf_pos) = s
        .view_of(wd)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Summon)
        .map(|u| (u.id, u.pos))
        .unwrap();
    let mark = s.checkpoint();
    s.hero(wd)
        .cast_on(AbilityId::MALEDICT, wolf_pos)
        .until_cast();
    s.advance(secs(1.1));
    assert!(s.view_of(wd).unit(wolf_id).is_some_and(|u| u.hp > 0));
    assert!(has_ability_damage(
        &s,
        wd,
        mark,
        AbilityId::MALEDICT,
        wolf_id
    ));
}

#[test]
fn nimbus_strikes_the_nearer_enemy_creep_before_a_more_distant_enemy_hero() {
    let (mut s, [zeus, axe]) = TestServer::arena_duel_at(HeroId::ZEUS, HeroId::AXE, 1200);
    s.hero(zeus)
        .level(19)
        .max_abilities()
        .scepter()
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe)
        .at(arena_east(400))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.create_creeps(zeus, true, ARENA_WEST);
    let axe_id = s.entity_of(zeus, axe).unwrap();
    let creep_ids: Vec<EntityId> = s
        .view_of(zeus)
        .units
        .iter()
        .filter(|u| {
            u.team == Team::Dire && matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
        })
        .map(|u| u.id)
        .collect();
    assert!(!creep_ids.is_empty());
    let mark = s.checkpoint();
    s.hero(zeus)
        .cast_on(AbilityId::NIMBUS, ARENA_WEST)
        .until_cast();
    s.advance(ms(700));
    let hit_creep = creep_ids
        .iter()
        .any(|&c| has_ability_damage(&s, zeus, mark, AbilityId::LIGHTNING_BOLT, c));
    let hit_axe = has_ability_damage(&s, zeus, mark, AbilityId::LIGHTNING_BOLT, axe_id);
    assert_eq!((hit_creep, hit_axe), (true, false));
}

#[test]
fn wisp_relocate_leaves_a_tethered_allied_lane_creep_behind() {
    let (mut s, [io, axe]) = TestServer::arena_duel_at(HeroId::WISP, HeroId::AXE, 2000);
    let _ = axe;
    s.hero(io).level(19).max_abilities().at(ARENA_WEST).stop();
    let dest = Vec2::from_ints(6200, 5000);
    let spawn = arena_east(200);
    s.create_creeps(io, false, spawn);
    let cid = s
        .view_of(io)
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .min_by_key(|u| u.pos.distance_squared(spawn))
        .expect("allied lane creep")
        .id;
    s.hero(io).stun(cid, secs(6.0));
    s.hero(io).cast_on(AbilityId::WISP_TETHER, cid).until_cast();
    s.advance(ms(350));
    assert!(s.view_of(io).unit(cid).is_some_and(|u| {
        u.effects
            .iter()
            .any(|e| e.id == EffectId::WISP_TETHER_HASTE)
    }));
    s.hero(io)
        .cast_on(AbilityId::WISP_RELOCATE, dest)
        .until_cast();
    s.advance(secs(2.2));
    assert!(s.view_of(io).unit(cid).is_some_and(|u| {
        u.effects
            .iter()
            .any(|e| e.id == EffectId::WISP_TETHER_HASTE)
    }));
    s.advance(secs(1.2));
    assert!(s.view(io).pos.within(dest, Fixed::from_int(150)));
    let creep = s.view_of(io).unit(cid).expect("lane creep survives");
    assert!(!creep.pos.within(dest, Fixed::from_int(650)));
}

#[test]
fn death_ward_scepter_bounces_from_a_hero_to_enemy_lane_creeps() {
    let (mut s, [wd, axe]) = TestServer::arena_duel_at(HeroId::WITCH_DOCTOR, HeroId::AXE, 1200);
    s.hero(wd)
        .level(19)
        .max_abilities()
        .scepter()
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe)
        .at(arena_east(250))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    let spawn = arena_east(370);
    s.create_creeps(wd, true, spawn);
    let axe_id = s.entity_of(wd, axe).unwrap();
    let creeps: Vec<EntityId> = s
        .view_of(wd)
        .units
        .iter()
        .filter(|u| {
            u.team == Team::Dire
                && matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
                && u.pos.within(spawn, Fixed::from_int(220))
        })
        .map(|u| u.id)
        .collect();
    assert!(!creeps.is_empty());
    let mark = s.checkpoint();
    s.hero(wd)
        .cast_on(AbilityId::DEATH_WARD, ARENA_WEST)
        .until_cast();
    s.advance(secs(1.4));
    assert!(has_ability_damage(
        &s,
        wd,
        mark,
        AbilityId::DEATH_WARD,
        axe_id
    ));
    assert!(
        creeps
            .iter()
            .any(|&c| has_ability_damage(&s, wd, mark, AbilityId::DEATH_WARD, c))
    );
}

#[test]
fn veil_of_discord_applies_spell_weakness_to_cycloned_enemies() {
    let (mut s, [warlock, axe]) = TestServer::arena_duel_at(HeroId::WARLOCK, HeroId::AXE, 250);
    s.hero(warlock)
        .item("item_veil_of_discord")
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe)
        .item("item_wind_waker")
        .at(arena_east(250))
        .refresh()
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe).use_item_on("item_wind_waker", axe).until_cast();
    let wind_waker = effect_by_key("modifier_wind_waker");
    let veil_debuff = effect_by_key("modifier_item_veil_of_discord_debuff");
    s.wait_for_effect(axe, wind_waker, secs(0.5));
    s.hero(warlock)
        .use_item("item_veil_of_discord")
        .until_cast();
    s.advance(ms(100));
    assert!(s.view(axe).has_effect(veil_debuff));
}
