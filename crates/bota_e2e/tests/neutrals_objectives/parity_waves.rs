//! Migrated behavioral tests from `parity_v2_wave1.rs` (41/42; retired gold-creep test kept
//! internal) and `parity_v2_wave2.rs` (20/20).

use bota_client_core::order_legality::Verdict;
use bota_client_core::ui::{App, Press, Slot, press};
use bota_core::{
    DOTA_ID, NeutralAbility, NeutralKind, ability_def, effect_def, item_by_key, map_of,
};
use bota_proto::{
    AbilityId, AbilitySlot, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    ItemSlot, ModifierSpec, ObjectiveKind, ObjectiveSet, Order, RejectReason, ReplayRecord,
    RuneKind, ServerMsg, SlotId, StatusFlags, TalentSlot, Target, Team, UnitKind, Vec2,
};
use bota_testkit::neutral_duel;
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};

const ARENA: Vec2 = ARENA_WEST;

fn east(dx: i32) -> Vec2 {
    ARENA + Vec2::from_ints(dx, 0)
}

fn offset(dx: i32, dy: i32) -> Vec2 {
    ARENA + Vec2::from_ints(dx, dy)
}

// ── Wave 1 (41 behavioral tests) ─────────────────────────────────────────────

#[test]
fn antimage_counterspell_shard_spawns_illusion_on_hostile_item_reflection() {
    let (mut s, [am, lina]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::ANTIMAGE)
                .at(ARENA)
                .level(18)
                .max_abilities()
                .shard()
                .refresh(),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_EAST)
                .item("item_abyssal_blade")
                .facing(ARENA),
        ])
        .build();

    s.hero(am)
        .cast(AbilityId::COUNTERSPELL)
        .until_cast_within(secs(1.0));
    s.wait_for_effect(am, EffectId::COUNTERSPELL, secs(1.0));
    s.hero(lina).use_item_on("item_abyssal_blade", am);
    s.wait_for_status(lina, StatusFlags::STUNNED, secs(1.5));

    assert!(s.view(lina).is_stunned(), "Overwhelm reflected onto Lina");
    assert!(!s.view(am).is_stunned(), "Counterspell blocked Overwhelm");
    assert_eq!(
        s.view(am).allied_illusions_of(HeroId::ANTIMAGE).count(),
        1,
        "reflected Overwhelm should create one Counterspell Shard illusion"
    );
}

#[test]
fn arc_warden_spark_wraith_hits_through_linkens_without_consuming_it() {
    let (mut s, [arc, lina]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::ARC_WARDEN)
                .at(ARENA)
                .learn(AbilityId::SPARK_WRAITH, 1),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_EAST)
                .item("item_sphere"),
        ])
        .build();

    let mark = s.checkpoint();
    let target = s.view(lina).pos;
    s.hero(arc)
        .cast_on(AbilityId::SPARK_WRAITH, target)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(6.0), "Spark Wraith damages Lina", |s| {
        s.events_for(lina)
            .since(mark)
            .damaged(lina)
            .by(Inflictor::Ability(AbilityId::SPARK_WRAITH))
            .any()
    });
    assert!(
        s.view(lina).item_ready("item_sphere"),
        "Spark Wraith is an area trap and must leave Linken's Sphere ready"
    );
}

#[test]
fn bane_nightmare_accepts_vector_unit_aim() {
    let (mut s, [bane, lina]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::BANE)
                .at(ARENA)
                .learn(AbilityId::NIGHTMARE, 1),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();

    let start = s.view(lina).pos;
    let north = start + Vec2::from_ints(0, 400);
    s.hero(bane)
        .cast_vector(AbilityId::NIGHTMARE, lina, north)
        .until_cast_within(secs(1.5));
    s.wait_until(secs(2.0), "Nightmared Lina walks north", |s| {
        s.view(lina).pos.y > start.y
    });
}

#[test]
fn abaddon_aphotic_shield_shard_does_not_return_blade_mail_reflection() {
    let (mut s, [abaddon, lina]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::ABADDON)
                .at(east(150))
                .learn(AbilityId::APHOTIC_SHIELD, 1)
                .shard(),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_EAST)
                .item("item_blade_mail"),
        ])
        .build();

    s.hero(abaddon)
        .cast_on(AbilityId::APHOTIC_SHIELD, abaddon)
        .until_cast_within(secs(1.0));
    s.wait_for_effect(abaddon, EffectId::APHOTIC_SHIELD, secs(1.0));
    let mark = s.checkpoint();
    s.hero(abaddon).attack(lina).until_hit_within(secs(2.0));
    s.hero(abaddon).stop();
    s.advance(ms(150));

    assert!(
        s.view(abaddon).has_effect(EffectId::APHOTIC_SHIELD),
        "Blade Mail reflection left the shield intact"
    );
    s.events_for(lina)
        .since(mark)
        .damaged(lina)
        .by(Inflictor::Ability(AbilityId::APHOTIC_SHIELD))
        .assert_none();
}

#[test]
fn dominated_forest_troll_high_priest_can_toggle_heal_autocast() {
    let (mut s, [lina, _axe]) = TestServer::arena_duel(HeroId::LINA, HeroId::AXE);
    let priest = s.dominate_neutral(lina, NeutralKind::ForestTrollHighPriest, east(120));
    let heal = NeutralAbility::Heal.id();
    let before = s.unit_view(priest).ability(heal).on;
    s.unit(priest).toggle_auto(heal);
    let toggled = s.unit_view(priest).ability(heal).on;
    assert_ne!(toggled, before, "first Heal autocast toggle flipped state");
    s.unit(priest).toggle_auto(heal);
    assert_eq!(
        s.unit_view(priest).ability(heal).on,
        before,
        "second Heal autocast toggle restored state"
    );
}

#[test]
fn chen_persuaded_fell_spirit_vex_silences_the_enemy_hero() {
    let (mut s, [chen, sven]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::CHEN).at(ARENA),
            SeatSpec::dire(HeroId::SVEN).at(east(380)),
        ])
        .build();
    let creep = s.persuade_neutral(chen, NeutralKind::FelBeast, east(90));
    let vex = NeutralAbility::Vex.id();
    s.unit(creep)
        .cast_on(vex, sven)
        .until_cast_within(secs(2.0));
    s.wait_for_status(sven, StatusFlags::SILENCED, secs(1.5));
    assert!(s.view(sven).is_silenced(), "Vex must silence Sven");
    assert!(!s.view(sven).is_disarmed(), "Vex must not disarm Sven");
}

#[test]
fn dark_seer_wall_of_replica_accepts_a_vector_cast_order() {
    let (mut s, [seer, axe, sven]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::DARK_SEER)
                .at(ARENA)
                .level(6)
                .learn(AbilityId::WALL_OF_REPLICA, 1),
            // Vector pointing north from east(250) rotates the wall to run east-west along y=5000:
            // Axe at east(520) stands on the rotated east-west wall; Sven at offset(250, 320)
            // stands on the unrotated north-south line, clear of the rotated wall.
            SeatSpec::dire(HeroId::AXE).at(east(520)),
            SeatSpec::dire(HeroId::SVEN).at(offset(250, 320)),
        ])
        .build();
    s.hero(axe).hold();
    s.hero(sven).hold();

    let start = east(250);
    let end = start + Vec2::from_ints(0, 250);
    s.hero(seer)
        .cast_vector(AbilityId::WALL_OF_REPLICA, start, end)
        .until_cast_within(secs(1.5));
    assert!(
        !s.view(seer).ability_ready(AbilityId::WALL_OF_REPLICA),
        "Wall of Replica went on cooldown"
    );
    s.wait_until(
        secs(1.5),
        "rotated east-west wall spawns Axe replica",
        |s| s.view(seer).allied_illusions_of(HeroId::AXE).count() >= 1,
    );
    assert_eq!(
        s.view(seer).allied_illusions_of(HeroId::SVEN).count(),
        0,
        "rotated east-west wall must not replicate Sven on the unrotated north-south line"
    );
}

#[test]
fn disruptor_kinetic_fence_accepts_a_vector_cast_order() {
    let (mut s, [disruptor, axe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::DISRUPTOR).at(ARENA).shard(),
            // Vector pointing north from east(250) rotates the fence to run east-west along y=5000:
            // Axe starting south of y=5000 and walking straight north is stopped by the fence.
            SeatSpec::dire(HeroId::AXE).at(offset(250, -90)),
        ])
        .build();
    s.hero(axe).hold();

    let start = east(250);
    let end = start + Vec2::from_ints(0, 250);
    s.hero(disruptor)
        .cast_vector(AbilityId::KINETIC_FENCE, start, end)
        .until_cast_within(secs(1.5));
    assert!(
        !s.view(disruptor).ability_ready(AbilityId::KINETIC_FENCE),
        "Kinetic Fence went on cooldown"
    );
    s.advance(secs(1.1));
    s.hero(axe).move_to(offset(250, 250));
    s.advance(secs(0.8));
    assert!(
        s.view(axe).pos.y < offset(250, 50).y,
        "rotated east-west Kinetic Fence must block Axe walking north across y=5000 (pos={:?})",
        s.view(axe).pos
    );
}

#[test]
fn dazzle_weave_persists_through_a_friendly_manta_dispel() {
    let (mut s, [dazzle, axe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::DAZZLE)
                .at(ARENA)
                .learn(AbilityId::POISON_TOUCH, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(east(200))
                .item(ItemId::MANTA),
        ])
        .build();

    s.hero(dazzle)
        .cast_on(AbilityId::POISON_TOUCH, axe)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(axe, EffectId::INNATE_WEAVE_ARMOR, secs(1.5));
    s.hero(axe)
        .use_item(ItemId::MANTA)
        .until_cast_within(secs(1.0));
    s.advance(ms(250));
    assert!(
        s.view(axe).has_effect(EffectId::INNATE_WEAVE_ARMOR),
        "Manta's basic dispel must preserve Dazzle's undispellable Weave armor reduction"
    );
}

#[test]
fn drow_multishot_allows_movement_at_sixty_five_percent_speed() {
    let (mut s, [drow, _axe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::DROW_RANGER)
                .at(ARENA)
                .learn(AbilityId::MULTISHOT, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();

    let origin = s.view(drow).pos;
    let base_speed = s.view(drow).move_speed;
    s.hero(drow).cast_on(AbilityId::MULTISHOT, east(300));
    s.wait_for_effect(drow, EffectId::MULTISHOT_CHANNEL, secs(1.5));
    s.hero(drow).move_to(offset(0, 350));
    s.advance(ms(200));

    let snap = s.view(drow);
    assert!(
        snap.has_effect(EffectId::MULTISHOT_CHANNEL),
        "Multishot must remain active while moving"
    );
    assert_ne!(snap.pos, origin, "Drow must move during Multishot");
    assert!(
        (snap.move_speed.raw - (base_speed * Fixed::from_ratio(65, 100)).raw).abs()
            <= Fixed::ONE.raw,
        "Drow must move at 65% speed during Multishot: got={} base={}",
        snap.move_speed,
        base_speed
    );
}

#[test]
fn drow_multishot_allows_dust_without_canceling_later_waves() {
    let (mut s, [drow, axe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::DROW_RANGER)
                .at(ARENA)
                .learn(AbilityId::MULTISHOT, 1)
                .item("item_dust"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();

    let aim = s.view(axe).pos;
    s.hero(drow).cast_on(AbilityId::MULTISHOT, aim);
    s.wait_for_effect(drow, EffectId::MULTISHOT_CHANNEL, secs(1.5));
    s.hero(drow)
        .use_item("item_dust")
        .until_cast_within(secs(1.0));
    assert!(
        s.view(drow).has_effect(EffectId::MULTISHOT_CHANNEL),
        "Dust must activate during Multishot without canceling it"
    );
}

#[test]
fn enchanted_satyr_trickster_purges_diffusal_slow_from_an_ally() {
    let (mut s, [ench, axe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::ENCHANTRESS).at(ARENA),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_EAST)
                .item("item_diffusal_blade"),
        ])
        .build();

    let satyr = s.enchant_neutral(ench, NeutralKind::SatyrTrickster, east(-110));
    s.hero(axe)
        .use_item_on("item_diffusal_blade", ench)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(ench, EffectId::DIFFUSAL_BLADE_SLOW, secs(1.0));

    s.unit(satyr)
        .cast_on(NeutralAbility::Purge.id(), ench)
        .until_cast_within(secs(1.5));
    s.wait_for_effect_end(ench, EffectId::DIFFUSAL_BLADE_SLOW, secs(1.5));
}

#[test]
fn gyrocopter_homing_missile_awards_gold_and_xp_when_destroyed_by_enemy_attacks() {
    let (mut s, [gyro, axe, drow]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::GYROCOPTER)
                .at(ARENA)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(east(580)),
            SeatSpec::dire(HeroId::DROW_RANGER)
                .at(offset(190, 50))
                .level(18)
                .max_abilities()
                .refresh(),
        ])
        .build();

    s.hero(drow).apply_modifier(
        Target::None,
        ModifierSpec {
            attack_speed: 600,
            ..ModifierSpec::NOMINAL
        },
        secs(6.0),
    );
    s.hero(gyro)
        .cast_on(AbilityId::HOMING_MISSILE, axe)
        .until_cast_within(secs(1.5));

    s.wait_until(secs(2.0), "Homing Missile spawns", |s| {
        s.view_of(drow)
            .units()
            .any(|u| u.summoned_by == Some(Inflictor::Ability(AbilityId::HOMING_MISSILE)))
    });
    let missile_id = s
        .view_of(drow)
        .units()
        .find(|u| u.summoned_by == Some(Inflictor::Ability(AbilityId::HOMING_MISSILE)))
        .expect("missile visible to Drow")
        .id;

    let xp_before = s.player(axe).xp + s.player(drow).xp;
    let mark = s.checkpoint();
    s.hero(drow).attack(missile_id);
    s.wait_until(secs(3.0), "Drow destroys Homing Missile", |s| {
        s.events_for(drow)
            .since(mark)
            .deaths()
            .of_unit(missile_id)
            .any()
    });
    let bounty = s
        .events_for(drow)
        .since(mark)
        .all()
        .find_map(|ev| match ev.kind {
            EventKind::Died { unit, bounty, .. } if unit == missile_id => Some(bounty),
            _ => None,
        })
        .expect("missile death event");
    let xp_gain = (s.player(axe).xp + s.player(drow).xp) - xp_before;
    assert_eq!(
        (bounty, xp_gain),
        (Some(50), 20),
        "Homing Missile must award 50 gold and 20 XP when destroyed"
    );
}

#[test]
fn player_controlled_shard_golems_can_cast_hurl_boulder_in_quick_succession() {
    let (mut s, [lycan, sven]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::LYCAN).at(ARENA),
            SeatSpec::dire(HeroId::SVEN).at(east(380)),
        ])
        .build();

    let golem = s.dominate_neutral(lycan, NeutralKind::MudGolem, east(120));
    let golem_for_sven = s
        .try_unit_view_for(sven, golem)
        .expect("Sven sees dominated Mud Golem")
        .id;
    s.hero(sven).destroy(golem_for_sven);

    s.wait_until(
        secs(1.0),
        "Mud Golem splits into two owned Shard Golems",
        |s| {
            s.controlled_units(lycan, |u| {
                u.neutral_creep == Some(NeutralKind::MudGolemSplit.id())
                    && u.owner == Some(SlotId(0))
            })
            .len()
                == 2
        },
    );
    let shards = s.controlled_units(lycan, |u| {
        u.neutral_creep == Some(NeutralKind::MudGolemSplit.id()) && u.owner == Some(SlotId(0))
    });
    let boulder = NeutralAbility::HurlBoulder.id();
    s.unit(shards[0])
        .cast_on(boulder, sven)
        .until_cast_within(secs(1.5));
    s.advance(ms(200));
    s.unit(shards[1])
        .cast_on(boulder, sven)
        .until_cast_within(secs(1.5));
}

#[test]
fn juggernaut_omnislash_jump_radius_ignores_shivas_guard_aoe_bonus() {
    let (mut s, [jugg, axe, sven]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::JUGGERNAUT)
                .at(ARENA)
                .level(18)
                .max_abilities()
                .item("item_shivas_guard")
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(east(250)),
            SeatSpec::dire(HeroId::SVEN).at(offset(0, -1500)),
        ])
        .build();

    s.hero(jugg).cast_on(AbilityId::OMNISLASH, axe);
    s.wait_for_effect(jugg, EffectId::OMNISLASH, secs(2.0));
    let first_pos = s.view(jugg).pos;
    // Place Sven at 475u north: outside Omnislash's fixed 425+bound radius, inside Shiva-widened radius.
    s.hero(sven).at(first_pos + Vec2::from_ints(0, 475));
    let sven_snap = s.view(sven);
    let radius = Fixed::from_int(425) + sven_snap.bound;
    assert!(!first_pos.within(sven_snap.pos, radius));
    assert!(first_pos.within(sven_snap.pos, radius + Fixed::from_int(60)));

    let hp_before = sven_snap.hp;
    let mark = s.checkpoint();
    s.hero(jugg).destroy(axe);
    s.wait_for_effect_end(jugg, EffectId::OMNISLASH, secs(1.5));
    s.hero(jugg).stop();
    s.events_for(sven)
        .since(mark)
        .damaged(sven)
        .by(Inflictor::Ability(AbilityId::OMNISLASH))
        .assert_none();
    assert_eq!(
        s.view(sven).hp,
        hp_before,
        "Omnislash must stop when the only other target is beyond its fixed jump radius"
    );
}

#[test]
fn lifestealer_scepter_infest_is_blocked_by_lotus_without_a_return_cast() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::LIFE_STEALER)
                .at(ARENA)
                .level(18)
                .max_abilities()
                .item("item_ultimate_scepter")
                .refresh(),
            SeatSpec::dire(HeroId::LIFE_STEALER)
                .at(east(200))
                .level(18)
                .max_abilities()
                .item("item_ultimate_scepter")
                .item("item_lotus_orb")
                .refresh(),
        ])
        .build();

    s.hero(dire)
        .use_item_on("item_lotus_orb", dire)
        .until_cast_within(secs(1.0));
    s.hero(rad)
        .cast_on(AbilityId::INFEST, dire)
        .until_cast_within(secs(1.5));
    s.advance(ms(500));

    assert!(
        !s.view(rad).has_effect(EffectId::INFEST),
        "Lotus blocked Infest"
    );
    assert!(
        !s.view(dire).has_effect(EffectId::INFEST),
        "Lotus must not reflect Scepter Infest back onto its original caster"
    );
}

#[test]
fn lina_slow_burn_survives_manta_style_basic_dispel() {
    let (mut s, [lina, axe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE)
                .at(east(300))
                .level(18)
                .item("item_manta"),
        ])
        .build();

    let axe_pos = s.view(axe).pos;
    s.hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, axe_pos)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(axe, EffectId::LINA_SLOW_BURN, secs(1.5));
    s.hero(axe)
        .use_item("item_manta")
        .until_cast_within(secs(1.0));
    s.advance(ms(250));
    assert!(
        s.view(axe).has_effect(EffectId::LINA_SLOW_BURN),
        "Lina's undispellable Slow Burn must survive Manta Style's basic dispel"
    );
}

#[test]
fn hivemind_publishes_assimilated_with_its_own_modifier_identity() {
    let (s, [medusa, _axe]) = neutral_duel(
        HeroId::MEDUSA,
        HeroId::AXE,
        4,
        "item_helm_of_the_hivemind",
        Some(item_by_key("item_enhancement_timeless").expect("timeless")),
        false,
    );
    let artifact = item_by_key("item_helm_of_the_hivemind").expect("hivemind");
    let keys: Vec<_> = s
        .view(medusa)
        .effects
        .iter()
        .filter(|e| e.inflictor == Some(Inflictor::Item(artifact)))
        .map(|e| effect_def(e.id).expect("effect").key)
        .collect();
    assert!(!keys.is_empty(), "equipped Hivemind published an effect");
    assert!(
        keys.iter()
            .all(|&k| k == "modifier_item_helm_of_the_hivemind"),
        "expected Hivemind modifier identity, got {keys:?}"
    );
}

#[test]
fn night_stalker_shard_void_requires_a_unit_at_the_area_center() {
    let (mut s, [ns, _axe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::NIGHT_STALKER)
                .at(ARENA)
                .level(18)
                .max_abilities()
                .item("item_aghanims_shard_roshan")
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(east(600)),
        ])
        .build();

    s.hero(ns)
        .use_item("item_aghanims_shard_roshan")
        .until_cast_within(secs(1.0));
    assert!(s.player(ns).has_shard());

    let _ = s.hero(ns).try_cast_on(AbilityId::VOID, east(180));
    s.advance(ms(600));
    assert!(
        s.view(ns).ability_ready(AbilityId::VOID),
        "Shard Void must not consume cooldown for bare ground"
    );
}

#[test]
fn muerta_dead_shot_ricochets_along_the_selected_vector() {
    let (mut s, [muerta, axe, sven]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::MUERTA)
                .at(ARENA)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(east(350)),
            SeatSpec::dire(HeroId::SVEN).at(offset(350, 400)),
        ])
        .build();

    let axe_hp_before = s.view(axe).hp;
    let sven_pos = s.view(sven).pos;
    s.hero(muerta)
        .cast_vector(AbilityId::DEAD_SHOT, axe, sven_pos)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(sven, EffectId::DEAD_SHOT_FEAR, secs(2.0));
    assert!(
        s.view(axe).hp < axe_hp_before,
        "Dead Shot hit primary target Axe"
    );
}

#[test]
fn dominated_black_dragon_applies_the_searing_swoop_burn_to_an_enemy() {
    let (mut s, [axe, sven]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA),
            SeatSpec::dire(HeroId::SVEN).at(offset(420, 170)),
        ])
        .build();

    let dragon = s.dominate_neutral(axe, NeutralKind::BlackDragon, east(180));
    let swoop = s.unit_view(dragon).abilities[0].id;
    let mark = s.checkpoint();
    s.unit(dragon).cast_on(swoop, east(850));

    s.wait_until(secs(5.5), "Sven takes Searing Swoop magical damage", |s| {
        s.events_for(sven).since(mark).all().any(|ev| {
            matches!(
                ev.kind,
                EventKind::Damaged {
                    kind: DamageKind::Magical,
                    inflictor: Some(Inflictor::Ability(ab)),
                    ..
                } if ability_def(ab).is_some_and(|def| {
                    matches!(def.key, "black_dragon_fireball" | "bota_black_dragon_searing_swoop")
                })
            )
        })
    });
    let keys: Vec<_> = s
        .view(sven)
        .effects
        .iter()
        .filter_map(|e| effect_def(e.id).map(|d| d.key))
        .collect();
    assert!(
        keys.contains(&"modifier_black_dragon_fireball_burn"),
        "Searing Swoop must apply burn debuff to Sven: {keys:?}"
    );
}

#[test]
fn jidi_pollen_bag_projects_its_own_modifier_after_using_the_artifact() {
    let (mut s, [axe, sven]) = neutral_duel(
        HeroId::AXE,
        HeroId::SVEN,
        2,
        "item_jidi_pollen_bag",
        None,
        false,
    );
    s.hero(sven).at(east(160));
    let bag = item_by_key("item_jidi_pollen_bag").expect("jidi");
    s.hero(axe).use_neutral().until_cast_within(secs(1.0));
    s.wait_until(secs(1.5), "Sven receives Pollen Bag modifier", |s| {
        s.view(sven).has_effect_from(Inflictor::Item(bag))
    });
    let eff = s
        .view(sven)
        .effect_from(Inflictor::Item(bag))
        .expect("pollen effect");
    assert_eq!(
        effect_def(eff.id).expect("effect").key,
        "modifier_item_jidi_pollen_bag"
    );
}

#[test]
fn idol_of_screeauk_projects_its_own_false_flight_modifier() {
    let (mut s, [axe, _sven]) = neutral_duel(
        HeroId::AXE,
        HeroId::SVEN,
        3,
        "item_idol_of_screeauk",
        None,
        false,
    );
    let idol = item_by_key("item_idol_of_screeauk").expect("idol");
    s.hero(axe).use_neutral().until_cast_within(secs(1.0));
    let eff = s
        .view(axe)
        .effect_from(Inflictor::Item(idol))
        .expect("False Flight modifier active");
    assert_eq!(
        effect_def(eff.id).expect("effect").key,
        "modifier_idol_of_screeauk"
    );
}

#[test]
fn stacked_ancient_camp_projects_the_stacked_neutral_modifier() {
    let camp = map_of(DOTA_ID)
        .camps
        .iter()
        .filter(|c| !c.flooded && c.kind == bota_core::CampKind::Ancient)
        .min_by_key(|c| c.pos.y.raw)
        .expect("dry ancient camp");
    let pull_to = Vec2::from_ints(5300, 7700);
    let (mut s, [axe, _sven]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .day()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(pull_to)
                .level(20)
                .item("item_heart")
                .item("item_travel_boots"),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    s.spawn_neutrals();

    // Walk close to the camp, wake it by hitting a creep, then lead the camp outside its spawn box.
    s.hero(axe).at(camp.pos + Vec2::from_ints(0, -140));
    let original = s.camp_neutrals(axe, camp);
    assert!(!original.is_empty(), "ancient camp spawned creeps");
    s.hero(axe).attack(original[0]).until_hit_within(secs(2.0));
    s.hero(axe).move_to(pull_to);
    s.wait_until(
        secs(6.0),
        "original ancient creeps pulled outside spawn box",
        |s| {
            let view = s.full_view();
            !view
                .units
                .iter()
                .any(|u| u.team == Team::Neutral && u.hp > 0 && camp.spawn_box.contains(u.pos))
                && !camp.spawn_box.contains(s.view(axe).pos)
        },
    );

    // Spawn the stacked wave, then step back into sight to verify modifier_stacked_neutral in Axe's view.
    s.spawn_neutrals();
    let expected_stacked = s
        .full_view()
        .units
        .iter()
        .filter(|u| u.team == Team::Neutral && u.hp > 0 && camp.spawn_box.contains(u.pos))
        .count();
    assert!(expected_stacked > 0, "a stacked ancient wave spawned");
    s.hero(axe).at(camp.pos + Vec2::from_ints(0, -140));
    let newly_stacked: Vec<_> = s
        .camp_neutrals(axe, camp)
        .into_iter()
        .filter(|id| !original.contains(id))
        .collect();
    assert!(
        !newly_stacked.is_empty(),
        "Axe sees newly stacked ancient creeps inside the camp"
    );
    for stacked_id in newly_stacked {
        let stacked_unit = s
            .view_of(axe)
            .unit(stacked_id)
            .expect("visible stacked ancient");
        assert!(
            stacked_unit
                .effects
                .iter()
                .any(|e| effect_def(e.id).is_some_and(|d| d.key == "modifier_stacked_neutral")),
            "newly stacked Ancient creep {stacked_id:?} must disclose modifier_stacked_neutral"
        );
    }
}

#[test]
fn morphling_morph_consumes_linkens_spell_block_instead_of_copying_its_holder() {
    let (mut s, [morph, sven]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::SVEN)
                .at(east(400))
                .level(18)
                .item("item_sphere"),
        ])
        .build();

    s.hero(morph)
        .cast_on(AbilityId::MORPH, sven)
        .until_cast_within(secs(1.5));
    s.advance(ms(300));
    assert!(
        !s.view(sven).item_ready("item_sphere") && !s.view(morph).has_effect(EffectId::MORPH),
        "Linken's must block Morph without copying Sven"
    );
}

#[test]
fn thunderhide_frenzy_buffs_the_selected_allied_hero() {
    let (mut s, [sven, _axe]) = TestServer::arena_duel(HeroId::SVEN, HeroId::AXE);
    let thunderhide = s.dominate_neutral(sven, NeutralKind::BigThunderLizard, east(100));
    let before = s.view(sven).attack_speed;
    let frenzy = NeutralAbility::Frenzy.id();
    s.unit(thunderhide)
        .cast_on(frenzy, sven)
        .until_cast_within(secs(1.5));
    assert_eq!(
        s.view(sven).attack_speed - before,
        75,
        "Thunderhide Frenzy must grant +75 attack speed to the selected allied hero"
    );
}

#[test]
fn thunderhide_slam_damages_an_enemy_at_the_center_on_three_pulses() {
    let (mut s, [sven, axe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA),
            SeatSpec::dire(HeroId::AXE).at(east(170)),
        ])
        .build();
    let thunderhide = s.dominate_neutral(sven, NeutralKind::BigThunderLizard, east(100));
    let slam = NeutralAbility::Slam.id();
    let mark = s.checkpoint();
    s.unit(thunderhide).cast(slam).until_cast_within(secs(1.5));
    s.advance(secs(1.5));
    assert_eq!(
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by(Inflictor::Ability(slam))
            .count(),
        3,
        "Thunderhide Slam must produce 3 damage pulses inside 350 range"
    );
}

#[test]
fn clockwerk_power_cogs_allow_a_flooded_camp_to_spawn() {
    let camp = map_of(DOTA_ID)
        .camps
        .iter()
        .find(|c| c.flooded && c.kind == bota_core::CampKind::Small)
        .expect("small flooded camp");
    let (mut s, [clock, _axe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RATTLETRAP)
                .at(camp.pos)
                .learn(AbilityId::POWER_COGS, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();

    s.hero(clock)
        .cast(AbilityId::POWER_COGS)
        .until_cast_within(secs(1.0));
    s.wait_until(
        secs(1.0),
        "Power Cogs stand inside flooded spawn box",
        |s| {
            s.view_of(clock)
                .units()
                .any(|u| camp.spawn_box.contains(u.pos) && u.has_effect(EffectId::POWER_COG))
        },
    );
    s.hero(clock).at(camp.pos + Vec2::from_ints(0, -800));
    s.spawn_neutrals();

    assert!(
        s.view_of(clock)
            .units()
            .any(|u| camp.spawn_box.contains(u.pos) && u.has_effect(EffectId::POWER_COG)),
        "cogs remain inside spawn box"
    );
    assert!(
        !s.camp_neutrals(clock, camp).is_empty(),
        "Power Cogs must allow a flooded camp to spawn"
    );
}

#[test]
fn prowler_desecrate_armor_loss_is_removed_by_manta_basic_dispel() {
    let (mut s, [axe, chen]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA).item("item_manta"),
            SeatSpec::dire(HeroId::CHEN).at(east(450)),
        ])
        .build();

    let prowler = s.dominate_neutral(chen, NeutralKind::ProwlerShaman, east(220));
    s.unit(prowler)
        .cast(NeutralAbility::Desecrate.id())
        .until_cast_within(secs(1.5));
    let desecrate_effect = EffectId(49);
    s.wait_for_effect(axe, desecrate_effect, secs(1.5));
    s.hero(axe)
        .use_item("item_manta")
        .until_cast_within(secs(1.0));
    s.wait_for_effect_end(axe, desecrate_effect, secs(1.0));
}

#[test]
fn ringmaster_souvenir_client_legality_matches_server_rejection_while_muted() {
    let (mut s, [ringmaster, disruptor, lina]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RINGMASTER).at(ARENA),
            SeatSpec::dire(HeroId::DISRUPTOR)
                .at(east(200))
                .level(6)
                .learn(AbilityId::STATIC_STORM, 1)
                .item("item_ultimate_scepter"),
            SeatSpec::dire(HeroId::LINA).at(east(160)),
        ])
        .build();

    s.hero(lina).suicide();
    s.wait_until(secs(1.0), "Ringmaster receives a Souvenir", |s| {
        s.view(ringmaster).abilities.iter().any(|a| {
            matches!(
                a.id,
                AbilityId::FUNHOUSE_MIRROR
                    | AbilityId::STRONGMAN_TONIC
                    | AbilityId::WHOOPEE_CUSHION
                    | AbilityId::SUMMON_UNICYCLE
            )
        })
    });
    let (slot, souvenir) = s
        .view(ringmaster)
        .abilities
        .iter()
        .enumerate()
        .find_map(|(i, a)| {
            matches!(
                a.id,
                AbilityId::FUNHOUSE_MIRROR
                    | AbilityId::STRONGMAN_TONIC
                    | AbilityId::WHOOPEE_CUSHION
                    | AbilityId::SUMMON_UNICYCLE
            )
            .then_some((AbilitySlot(i as u8), a.id))
        })
        .expect("souvenir slot");

    s.hero(disruptor)
        .cast_on(AbilityId::STATIC_STORM, ARENA)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(ringmaster, EffectId::STATIC_STORM, secs(1.5));

    let target = match souvenir {
        AbilityId::STRONGMAN_TONIC => Target::Unit(s.view(ringmaster).id),
        _ => Target::None,
    };
    let order = Order::Cast { slot, target };
    let (verdict, outcome) = s.hero(ringmaster).try_order_with_parity(order);
    assert_eq!(verdict, Verdict::Illegal(RejectReason::Disabled));
    outcome.expect_rejected(RejectReason::Disabled);
}

#[test]
fn psychic_headband_cannot_push_allied_courier() {
    let (mut s, [lina, _pudge]) = neutral_duel(
        HeroId::LINA,
        HeroId::PUDGE,
        2,
        "item_psychic_headband",
        None,
        false,
    );
    let courier = s.courier(lina).expect("Radiant courier");
    s.unit(courier).at(east(180));
    let before = s.unit_view(courier).pos;
    let courier_id = s.unit_view(courier).id;
    let _ = s.hero(lina).try_order(Order::Use {
        slot: ItemSlot::NEUTRAL,
        target: Target::Unit(courier_id),
    });
    s.advance(secs(1.0));
    assert_eq!(
        s.unit_view(courier).pos,
        before,
        "Psychic Headband must not push allied couriers"
    );
}

#[test]
fn sand_king_burrowstrike_ignores_linkens_sphere() {
    let (mut s, [sk, axe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SAND_KING)
                .at(ARENA)
                .learn(AbilityId::BURROWSTRIKE, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(east(350))
                .item("item_sphere"),
        ])
        .build();

    let axe_hp_before = s.view(axe).hp;
    let axe_pos = s.view(axe).pos;
    let res = s.hero(sk).try_cast_on(AbilityId::BURROWSTRIKE, axe);
    if res.rejected() == [RejectReason::WrongTargetKind] {
        s.hero(sk)
            .cast_on(AbilityId::BURROWSTRIKE, axe_pos)
            .until_cast_within(secs(1.5));
    } else {
        res.expect_accepted();
    }
    s.wait_for_effect(axe, EffectId::BURROWSTRIKE_STUN, secs(1.5));
    assert!(s.view(axe).hp < axe_hp_before);
    assert!(
        s.view(axe).item_ready("item_sphere"),
        "Burrowstrike must not trigger Linken's Sphere"
    );
}

#[test]
fn sand_king_burrowstrike_ignores_lotus_orb() {
    let (mut s, [sk, axe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SAND_KING)
                .at(ARENA)
                .learn(AbilityId::BURROWSTRIKE, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(east(350))
                .item("item_lotus_orb"),
        ])
        .build();

    s.hero(axe)
        .use_item_on("item_lotus_orb", axe)
        .until_cast_within(secs(1.0));
    let sk_hp_before = s.view(sk).hp;
    let axe_pos = s.view(axe).pos;
    let res = s.hero(sk).try_cast_on(AbilityId::BURROWSTRIKE, axe);
    if res.rejected() == [RejectReason::WrongTargetKind] {
        s.hero(sk)
            .cast_on(AbilityId::BURROWSTRIKE, axe_pos)
            .until_cast_within(secs(1.5));
    } else {
        res.expect_accepted();
    }
    s.wait_for_effect(axe, EffectId::BURROWSTRIKE_STUN, secs(1.5));
    assert!(!s.view(sk).has_effect(EffectId::BURROWSTRIKE_STUN));
    assert_eq!(
        s.view(sk).hp,
        sk_hp_before,
        "Lotus Orb must not reflect Burrowstrike"
    );
}

#[test]
fn shadow_shaman_scepter_shackles_can_target_allied_hero() {
    let (mut s, [shaman, ally, _lina]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_SHAMAN)
                .at(ARENA)
                .learn(AbilityId::SHACKLES, 1)
                .item("item_ultimate_scepter"),
            SeatSpec::radiant(HeroId::AXE).at(east(250)),
            SeatSpec::dire(HeroId::LINA).at(east(900)),
        ])
        .build();

    s.hero(shaman)
        .cast_on(AbilityId::SHACKLES, ally)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(ally, EffectId::SHADOW_SHAMAN_SHACKLES, secs(1.5));
}

#[test]
fn silencer_aoe_last_word_talent_casts_on_ground_and_ignores_linkens() {
    let (mut s, [silencer, axe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SILENCER)
                .at(ARENA)
                .level(20)
                .learn(AbilityId::LAST_WORD, 1)
                .talent(TalentSlot(4)),
            SeatSpec::dire(HeroId::AXE)
                .at(east(400))
                .item("item_sphere"),
        ])
        .build();

    s.hero(silencer)
        .cast_on(AbilityId::LAST_WORD, east(420))
        .until_cast_within(secs(1.5));
    s.wait_for_effect(axe, EffectId::LAST_WORD, secs(1.5));
    assert!(s.view(axe).item_ready("item_sphere"));
}

#[test]
fn wildkin_tornado_accepts_an_enemy_hero_as_the_cast_target() {
    let (mut s, [axe, sven]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA),
            SeatSpec::dire(HeroId::SVEN).at(east(550)),
        ])
        .build();
    let wildkin = s.dominate_neutral(axe, NeutralKind::Wildkin, east(250));
    s.unit(wildkin)
        .cast_on(NeutralAbility::Tornado.id(), sven)
        .until_cast_within(secs(2.0));
    s.wait_until(secs(2.0), "Tornado summon appears", |s| {
        s.view_of(axe)
            .neutral_creeps(NeutralKind::WildkinTornado)
            .next()
            .is_some()
    });
}

#[test]
fn tiny_toss_can_land_an_allied_hero_at_a_visible_bounty_rune() {
    let (mut s, [tiny, axe, _sven]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::TINY)
                .at(ARENA)
                .learn(AbilityId::TINY_TOSS, 1),
            SeatSpec::radiant(HeroId::AXE).at(offset(0, 90)),
            SeatSpec::dire(HeroId::SVEN).at(east(900)),
        ])
        .build();

    s.spawn_rune(RuneKind::Bounty, ARENA);
    let rune_pos = s
        .full_view()
        .rune_of_kind(RuneKind::Bounty)
        .expect("spawned bounty rune")
        .pos;
    s.hero(tiny).at(rune_pos - Vec2::from_ints(430, 0));
    let tiny_pos = s.view(tiny).pos;
    s.hero(axe).at(tiny_pos + Vec2::from_ints(0, 90));
    let rune = *s
        .view_of(tiny)
        .rune_of_kind(RuneKind::Bounty)
        .expect("Tiny sees bounty rune");

    s.hero(tiny)
        .cast_on(AbilityId::TINY_TOSS, rune.id)
        .until_cast_within(secs(1.5));
    s.wait_until(secs(2.5), "Toss lands Axe at bounty rune", |s| {
        s.view(axe).pos.within(rune.pos, Fixed::from_int(100))
    });
    assert!(
        s.view_of(tiny).runes.iter().any(|r| r.id == rune.id),
        "Toss leaves the bounty rune on the ground"
    );
}

#[test]
fn rooted_dominated_ogre_seal_cannot_cast_seal_flop() {
    let (mut s, [tide, cm]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER).at(ARENA),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN)
                .at(east(390))
                .item("item_rod_of_atos"),
        ])
        .build();
    let seal = s.dominate_neutral(tide, NeutralKind::OgreSeal, east(90));
    let seal_for_cm = s.try_unit_view_for(cm, seal).expect("CM sees seal").id;
    s.hero(cm)
        .use_item_on("item_rod_of_atos", seal_for_cm)
        .until_cast_within(secs(1.5));
    s.wait_until(secs(1.5), "Rod of Atos roots seal", |s| {
        s.unit_view(seal).is_rooted()
    });

    let before = s.unit_view(seal).pos;
    let mark = s.checkpoint();
    let _ = s.unit(seal).try_cast(NeutralAbility::SealFlop.id());
    s.advance(secs(1.0));
    assert!(
        !s.events_for(tide)
            .since(mark)
            .casts()
            .ability(NeutralAbility::SealFlop.id())
            .any(),
        "rooted Ogre Seal must not cast Seal Flop"
    );
    assert_eq!(s.unit_view(seal).pos, before);
}

#[test]
fn skypiercer_disarm_publishes_its_own_modifier_identity_on_kez() {
    let (mut s, [sven, kez]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA)
                .item("item_skypiercer"),
            SeatSpec::dire(HeroId::KEZ).at(ARENA_EAST),
        ])
        .build();

    s.hero(sven)
        .use_item_on("item_skypiercer", kez)
        .until_cast_within(secs(1.5));
    s.wait_for_status(kez, StatusFlags::DISARMED, secs(1.0));
    let item = item_by_key("item_skypiercer").expect("skypiercer");
    let eff = s
        .view(kez)
        .effect_from(Inflictor::Item(item))
        .expect("Skypiercer debuff on Kez");
    assert_eq!(
        effect_def(eff.id).expect("effect").key,
        "modifier_skypiercer_debuff"
    );
}

#[test]
fn walrus_kick_accepts_vector_target_with_scepter() {
    let (mut s, [tusk, axe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::TUSK)
                .at(ARENA)
                .level(18)
                .max_abilities()
                .scepter()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(east(150)),
        ])
        .build();

    let north = s.view(axe).pos + Vec2::from_ints(0, 400);
    s.hero(tusk)
        .cast_vector(AbilityId::WALRUS_KICK, axe, north)
        .until_cast_within(secs(2.0));
}

#[test]
fn double_tapping_swift_blink_moves_toward_the_teams_fountain() {
    let (mut s, [axe, _viper]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA)
                .item("item_swift_blink"),
            SeatSpec::dire(HeroId::VIPER).at(east(200)),
        ])
        .build();

    let info = s
        .replay_records()
        .into_iter()
        .find_map(|rec| match rec {
            ReplayRecord::Msg(ServerMsg::MatchStart { info }) => Some(info),
            _ => None,
        })
        .expect("MatchStart in replay");
    let swift_blink = item_by_key("item_swift_blink").expect("swift_blink");
    let idx = s
        .view(axe)
        .items
        .iter()
        .position(|slot| slot.is_some_and(|i| i.id == swift_blink))
        .expect("Swift Blink slot");
    let slot = Slot::Item(idx as u8);

    let player = bota_client_core::ReplayPlayer::from_reader(std::io::Cursor::new(Vec::new()));
    let mut app = App::new(bota_client_core::Source::Replay(Box::new(player)));
    app.my_slot = Some(SlotId(0));
    app.handle(ServerMsg::MatchStart { info });
    app.handle(ServerMsg::Snapshot {
        view: s.view_of(axe).as_view().clone(),
    });
    assert_eq!(press(&app, slot, false), Press::Aim(slot));
    app.aiming = Some(slot);

    let from = s.view(axe).pos;
    let home = bota_core::fountain_pos(map_of(DOTA_ID), Team::Radiant);
    let Press::Send(order) = press(&app, slot, false) else {
        panic!("second press must produce a blink order");
    };
    s.hero(axe).order(order);
    s.advance(ms(400));
    assert!(
        home.distance_squared(s.view(axe).pos) < home.distance_squared(from),
        "double-tapping Swift Blink must blink toward Radiant fountain"
    );
}

// ── Wave 2 (20 behavioral tests: vision, fog, replay projection parity) ──────

#[test]
fn batrider_firefly_grants_flying_movement_without_flying_vision() {
    let (mut s, [bat, _lina]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::BATRIDER)
                .at(ARENA)
                .learn(AbilityId::FIREFLY, 1),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();

    s.hero(bat)
        .cast(AbilityId::FIREFLY)
        .until_cast_within(secs(1.0));
    s.wait_for_status(bat, StatusFlags::FLYING_MOVEMENT, secs(1.5));
    assert!(
        !s.view(bat).has_status(StatusFlags::FLYING_VISION),
        "Firefly grants flying movement without flying vision"
    );
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| {
        v.hero(HeroId::BATRIDER)
            .map(|u| u.has_status(StatusFlags::FLYING_VISION))
    });
}

#[test]
fn brp_team_projection_hides_poison_touch_tracking_a_target_that_enters_fog() {
    let (mut s, [dazzle, sven]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::DAZZLE)
                .at(ARENA)
                .learn(AbilityId::POISON_TOUCH, 1),
            SeatSpec::dire(HeroId::SVEN).at(east(550)),
        ])
        .build();

    let source = Inflictor::Ability(AbilityId::POISON_TOUCH);
    s.hero(dazzle)
        .cast_on(AbilityId::POISON_TOUCH, sven)
        .until_launched_within(secs(1.5));
    assert!(
        s.view_of(dazzle)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(source))
    );

    s.hero(sven).at(Vec2::from_ints(13_000, 13_000));
    assert!(s.view_of(dazzle).seat_hero(sven).is_none(), "Sven in fog");
    assert!(
        !s.view_of(dazzle)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(source)),
        "live server withholds projectile tracking hidden target"
    );
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| {
        (
            v.seat_hero(sven).is_some(),
            v.projectiles.iter().any(|p| p.inflictor == Some(source)),
        )
    });
}

#[test]
fn dark_willow_terrorize_keeps_the_feared_target_visible_in_fog() {
    let (mut s, [willow, axe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::DARK_WILLOW)
                .at(ARENA)
                .level(6)
                .learn(AbilityId::TERRORIZE, 1),
            SeatSpec::dire(HeroId::AXE).at(east(200)),
        ])
        .build();

    let aim = s.view(axe).pos;
    s.hero(willow)
        .cast_on(AbilityId::TERRORIZE, aim)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(axe, EffectId::DARK_WILLOW_FEAR, secs(2.0));
    s.hero(axe).at(Vec2::from_ints(13_000, 13_000));
    assert!(s.view(axe).has_effect(EffectId::DARK_WILLOW_FEAR));
    assert!(
        s.view_of(willow).seat_hero(axe).is_some(),
        "Terrorize must provide vision of its feared target in fog"
    );
}

#[test]
fn invoker_sun_strike_reveals_remote_enemies_before_impact() {
    let (mut s, [invoker, axe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(11_300, 11_000)),
        ])
        .build();

    for _ in 0..3 {
        s.hero(invoker).cast(AbilityId::EXORT);
    }
    s.hero(invoker).cast(AbilityId::INVOKE);
    s.advance(ms(100));
    assert!(
        s.view_of(invoker).seat_hero(axe).is_none(),
        "Axe starts in fog"
    );

    let target = s.view(axe).pos;
    let hp_before = s.view(axe).hp;
    s.hero(invoker)
        .cast_on(AbilityId::SUN_STRIKE, target)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.2), "Sun Strike reveals Axe before impact", |s| {
        s.view_of(invoker).seat_hero(axe).is_some()
    });
    assert_eq!(s.view(axe).hp, hp_before, "revealed prior to impact");
    s.wait_until(secs(2.5), "Sun Strike damages Axe", |s| {
        s.view(axe).hp < hp_before
    });
}

#[test]
fn hoodwink_bushwhack_prevents_a_trapped_hero_from_granting_vision() {
    let center = Vec2::from_ints(8250, 5000);
    let (mut s, [hoodwink, axe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::HOODWINK)
                .at(center + Vec2::from_ints(0, -230))
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(center + Vec2::from_ints(0, -100)),
        ])
        .build();

    s.plant_tree(hoodwink, center);
    assert!(s.view(axe).vision_radius.is_some_and(|r| r > Fixed::ZERO));
    s.hero(hoodwink)
        .cast_on(AbilityId::HOODWINK_BUSHWHACK, center)
        .until_cast_within(secs(1.5));
    s.wait_for_status(axe, StatusFlags::STUNNED, secs(1.5));
    assert_eq!(
        s.view(axe).vision_radius,
        Some(Fixed::ZERO),
        "Bushwhack must reduce its trapped victim's vision to zero"
    );
}

#[test]
fn grimstroke_soulbind_grants_vision_of_both_latched_heroes_in_fog() {
    let center = Vec2::from_ints(8350, 5350);
    let (mut s, [grim, axe, sven]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(center + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::SVEN).at(center + Vec2::from_ints(270, 100)),
        ])
        .build();

    let fountain = s.view(grim).pos;
    assert!(s.view_of(grim).seat_hero(axe).is_none());
    assert!(s.view_of(grim).seat_hero(sven).is_none());

    s.hero(grim).at(center);
    s.hero(grim)
        .cast_on(AbilityId::SOULBIND, axe)
        .until_cast_within(secs(1.5));
    s.wait_for_status(axe, StatusFlags::LEASHED, secs(1.5));
    s.wait_for_status(sven, StatusFlags::LEASHED, secs(1.5));

    s.hero(grim).at(fountain);
    s.advance(ms(150));
    assert!(
        s.view_of(grim).seat_hero(axe).is_some() && s.view_of(grim).seat_hero(sven).is_some(),
        "Soulbind must keep both latched heroes visible through fog"
    );
}

#[test]
fn hoodwink_sharpshooter_vision_talent_reveals_invisible_heroes_during_charge() {
    let (mut s, [hoodwink, axe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::HOODWINK)
                .at(Vec2::from_ints(8600, 5600))
                .level(18)
                .max_abilities()
                .level(20)
                .talent(TalentSlot(5))
                .refresh(),
            SeatSpec::dire(HeroId::AXE)
                .at(Vec2::from_ints(9200, 5600))
                .item("item_invis_sword"),
        ])
        .build();

    s.hero(axe)
        .use_item("item_invis_sword")
        .until_cast_within(secs(1.0));
    s.wait_for_status(axe, StatusFlags::INVISIBLE, secs(1.5));
    assert!(s.view_of(hoodwink).seat_hero(axe).is_none());

    let aim = s.view(axe).pos;
    s.hero(hoodwink)
        .cast_on(AbilityId::HOODWINK_SHARPSHOOTER, aim);
    s.wait_for_effect(hoodwink, EffectId::HOODWINK_SHARPSHOOTER_WINDUP, secs(1.5));
    s.wait_until(
        secs(1.0),
        "L20 Sharpshooter vision talent reveals invisible enemy hero while charging",
        |s| s.view_of(hoodwink).seat_hero(axe).is_some(),
    );
}

#[test]
fn team_replay_redacts_the_unit_and_position_of_invisible_item_recipients() {
    let (mut s, [lion, axe, sven]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA)
                .item("item_force_staff")
                .item("item_enchanted_mango"),
            SeatSpec::radiant(HeroId::AXE)
                .at(east(200))
                .item("item_invis_sword"),
            SeatSpec::dire(HeroId::SVEN).at(offset(350, 30)),
        ])
        .build();

    let force = item_by_key("item_force_staff").expect("force");
    let mango = item_by_key("item_enchanted_mango").expect("mango");
    s.hero(axe)
        .use_item("item_invis_sword")
        .until_cast_within(secs(1.0));
    s.wait_for_status(axe, StatusFlags::INVISIBLE, secs(1.5));
    assert!(s.view_of(sven).seat_hero(lion).is_some());
    assert!(s.view_of(sven).seat_hero(axe).is_none());

    s.hero(axe).set_pools(100, 25);
    let mark = s.checkpoint();
    s.hero(lion)
        .use_item_on(mango, axe)
        .until_cast_within(secs(1.0));
    s.hero(lion)
        .use_item_on(force, axe)
        .until_cast_within(secs(1.0));
    s.advance(ms(500));

    let extract = |events: &[bota_testkit::DeliveredEvent]| -> Vec<_> {
        events
            .iter()
            .filter_map(|ev| match ev.kind {
                EventKind::ItemUsed {
                    item, at, target, ..
                } if item == force || item == mango => Some((item, at, target)),
                _ => None,
            })
            .collect()
    };
    let expected = vec![(mango, None, None), (force, None, None)];
    assert_eq!(extract(s.events_for(sven).since(mark).raw()), expected);
    assert_eq!(extract(&s.project_replay_events(Team::Dire)), expected);
}

#[test]
fn glimmer_replay_pov_withholds_cast_from_a_caster_outside_vision() {
    let (mut s, [mirana, sven, axe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .night()
        .seats([
            SeatSpec::radiant(HeroId::MIRANA)
                .at(east(1080))
                .item("item_glimmer_cape"),
            SeatSpec::radiant(HeroId::SVEN).at(east(650)),
            SeatSpec::dire(HeroId::AXE).at(ARENA),
        ])
        .build();

    let glimmer = item_by_key("item_glimmer_cape").expect("glimmer");
    assert!(
        s.view_of(axe).seat_hero(mirana).is_none(),
        "Mirana outside Dire night sight"
    );
    assert!(
        s.view_of(axe).seat_hero(sven).is_some(),
        "Sven visible to Dire"
    );

    let mark = s.checkpoint();
    s.hero(mirana)
        .use_item_on(glimmer, sven)
        .until_cast_within(secs(1.0));
    assert!(
        !s.events_for(axe)
            .since(mark)
            .item_uses()
            .item(glimmer)
            .any()
    );
    let replayed = s.project_replay_events(Team::Dire);
    assert!(
        !replayed
            .iter()
            .any(|ev| matches!(ev.kind, EventKind::ItemUsed { item, .. } if item == glimmer)),
        "Dire replay must withhold Glimmer cast from unseen Mirana"
    );
}

#[test]
fn monkey_king_tree_dance_limits_daytime_vision_while_perched() {
    let (mut s, [mk, _axe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .day()
        .seats([
            SeatSpec::radiant(HeroId::MONKEY_KING)
                .at(ARENA)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(east(1200)),
        ])
        .build();

    s.plant_tree(mk, east(120));
    let tree = *s.view_of(mk).planted_trees.first().expect("planted tree");
    s.hero(mk)
        .cast_on(AbilityId::TREE_DANCE, tree)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(mk, EffectId::TREE_DANCE_PERCH, secs(2.0));
    assert_eq!(
        s.view(mk).vision_radius.map(Fixed::to_int),
        Some(700),
        "Tree Dance must limit Monkey King's daytime vision while perched to 700"
    );
}

#[test]
fn monkey_king_mischief_reveal_matches_the_live_view_in_the_team_replay() {
    let (mut s, [mk, axe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::MONKEY_KING).at(ARENA),
            SeatSpec::dire(HeroId::AXE).at(east(160)),
        ])
        .build();

    s.hero(mk)
        .cast(AbilityId::MISCHIEF)
        .until_cast_within(secs(1.0));
    assert!(s.view(mk).has_effect(EffectId::MISCHIEF_TRANSFORM));
    assert_eq!(
        s.view_of(axe).seat_hero(mk).and_then(|u| u.hero),
        Some(HeroId::MONKEY_KING),
        "nearby Axe detects Mischief transformation in live view"
    );
    s.assert_replay_view_matches_at_current(Team::Dire, |v| v.seat_hero(mk).and_then(|u| u.hero));
}

#[test]
fn hurricane_pike_keeps_its_attack_target_visible_after_pushing_them_into_fog() {
    let (mut s, [drow, axe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .at_game_time(310)
        .seats([
            SeatSpec::radiant(HeroId::DROW_RANGER)
                .at(ARENA)
                .item("item_hurricane_pike"),
            SeatSpec::dire(HeroId::AXE).at(east(220)),
        ])
        .build();

    assert!(s.view_of(drow).seat_hero(axe).is_some());
    s.hero(drow)
        .use_item_on("item_hurricane_pike", axe)
        .until_cast_within(secs(1.0));
    s.wait_for_effect(drow, EffectId::HURRICANE_PIKE_RANGE, secs(1.5));
    s.advance(secs(0.8));

    let dist_sq = s.view(drow).pos.distance_squared(s.view(axe).pos);
    let night_sight = i64::from(Fixed::from_int(800).raw);
    assert!(
        dist_sq > night_sight * night_sight,
        "pushed beyond night sight"
    );
    assert!(
        s.view_of(drow).seat_hero(axe).is_some(),
        "Hurricane Pike must keep its target visible while ranged buff lasts"
    );
}

#[test]
fn phantom_lancer_doppelganger_hides_its_users_body_from_enemy_views() {
    let (mut s, [pl, axe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_LANCER)
                .at(ARENA)
                .level(7)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(east(170)),
        ])
        .build();

    assert!(s.view_of(axe).seat_hero(pl).is_some());
    let here = s.view(pl).pos;
    s.hero(pl).cast_on(AbilityId::DOPPELGANGER, here);
    s.wait_for_effect(pl, EffectId::DOPPELGANGER_PHASE, secs(1.5));

    assert!(
        s.view_of(axe).seat_hero(pl).is_none(),
        "Doppelganger must hide vanished PL from Axe"
    );
    s.assert_replay_view_matches_at_current(Team::Dire, |v| {
        v.hero(HeroId::PHANTOM_LANCER).is_some()
    });
}

#[test]
fn charge_of_darkness_target_indicator_is_visible_only_to_the_casting_side() {
    let (mut s, [sb, axe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::SPIRIT_BREAKER)
                .at(ARENA)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(east(600)),
        ])
        .build();

    let mark = s.checkpoint();
    s.hero(sb)
        .cast_on(AbilityId::CHARGE_OF_DARKNESS, axe)
        .until_cast_within(secs(1.5));
    s.wait_until(secs(1.5), "Radiant sees Charge indicator on Axe", |s| {
        s.view_of(sb)
            .seat_hero(axe)
            .is_some_and(|u| u.has_effect(EffectId::CHARGE_OF_DARKNESS_TARGET))
    });
    assert!(
        !s.view(axe).has_effect(EffectId::CHARGE_OF_DARKNESS_TARGET),
        "enemy live view must hide Charge indicator"
    );
    s.assert_replay_parity_since(Team::Dire, mark);
}

#[test]
fn radigull_eggs_keep_their_reveal_delay_in_snapshots() {
    let (mut s, [axe, sven]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA),
            SeatSpec::dire(HeroId::SVEN).at(east(550)),
        ])
        .build();

    let gull = s.dominate_neutral(axe, NeutralKind::Radigull, east(250));
    s.unit(gull)
        .cast_on(NeutralAbility::Eggstremism.id(), east(600))
        .until_cast_within(secs(1.5));

    let egg_count = |s: &TestServer, viewer| {
        s.view_of(viewer)
            .units()
            .filter(|u| {
                u.team == Team::Radiant
                    && u.kind == UnitKind::WardCombat
                    && u.pos.within(east(500), Fixed::from_int(280))
            })
            .count()
    };
    // Immediately at cast commit, the eggs are suppressed during their 0.3s reveal delay.
    assert_eq!((egg_count(&s, axe), egg_count(&s, sven)), (0, 0));
    s.wait_until(
        secs(1.0),
        "both sides see 2 eggs after 0.3s reveal delay",
        |s| egg_count(s, axe) == 2 && egg_count(s, sven) == 2,
    );
}

#[test]
fn rod_of_atos_cripple_reveals_an_enemy_who_fades_with_shadow_amulet() {
    let (mut s, [lion, axe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA)
                .item("item_rod_of_atos"),
            SeatSpec::dire(HeroId::AXE)
                .at(east(250))
                .item("item_shadow_amulet"),
        ])
        .build();

    s.hero(axe).use_item_on("item_shadow_amulet", axe);
    s.hero(lion).use_item_on("item_rod_of_atos", axe);
    s.wait_for_status(axe, StatusFlags::ROOTED, secs(1.5));
    s.wait_for_status(axe, StatusFlags::INVISIBLE, secs(2.0));
    assert!(s.view(axe).is_rooted() && s.view(axe).is_invisible());
    assert!(
        s.view_of(lion).seat_hero(axe).is_some(),
        "Rod of Atos Cripple must reveal faded Shadow Amulet enemy"
    );
}

#[test]
fn fogged_town_portal_to_public_tower_is_withheld_in_live_and_team_replay() {
    let (mut s, [axe, troll]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE),
            SeatSpec::dire(HeroId::TROLL_WARLORD)
                .at(east(200))
                .refresh(),
        ])
        .build();

    let tower_id = s
        .view_of(troll)
        .units()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .max_by_key(|u| u.pos.distance_squared(ARENA))
        .expect("far Dire tower")
        .id;

    let mark = s.checkpoint();
    s.hero(troll).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Unit(tower_id),
    });
    s.wait_until(secs(1.0), "Troll channels Town Portal", |s| {
        s.view_of(troll)
            .teleports
            .iter()
            .any(|tp| tp.slot == SlotId(1))
    });
    assert!(
        !s.view_of(axe)
            .teleports
            .iter()
            .any(|tp| tp.slot == SlotId(1)),
        "fogged tower withholds enemy TP channel from Radiant"
    );
    s.hero(troll).stop();
    s.wait_until(secs(1.0), "Troll receives TP cancel event", |s| {
        s.events_for(troll).since(mark).all().any(|ev| {
            matches!(
                ev.kind,
                EventKind::Teleported {
                    slot: SlotId(1),
                    landed: false
                }
            )
        })
    });
    assert!(
        !s.events_for(axe).since(mark).all().any(|ev| matches!(
            ev.kind,
            EventKind::Teleported {
                slot: SlotId(1),
                landed: false
            }
        )),
        "Radiant live stream withholds fogged TP cancel"
    );
    s.assert_replay_parity_since(Team::Radiant, mark);
    assert!(
        !s.project_replay_events(Team::Radiant)
            .iter()
            .any(|ev| matches!(
                ev.kind,
                EventKind::Teleported {
                    slot: SlotId(1),
                    landed: false
                }
            )),
        "Radiant team replay withholds fogged TP cancel"
    );
}

#[test]
fn winters_curse_grants_fog_vision_around_its_primary_target() {
    let afar = Vec2::from_ints(5200, 5000);
    let (mut s, [wyvern, axe, sven]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::WINTER_WYVERN)
                .at(afar)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
            SeatSpec::dire(HeroId::SVEN).at(east(430)),
        ])
        .build();

    assert!(s.view_of(wyvern).seat_hero(sven).is_none());
    s.hero(wyvern).at(ARENA);
    s.hero(wyvern)
        .cast_on(AbilityId::WINTERS_CURSE, axe)
        .until_cast_within(secs(1.5));
    s.wait_for_effect(axe, EffectId::WINTERS_CURSE_AURA, secs(1.0));

    s.hero(wyvern).at(afar);
    assert!(s.view(axe).has_effect(EffectId::WINTERS_CURSE_AURA));
    assert!(
        s.view_of(wyvern).seat_hero(sven).is_some(),
        "Winter's Curse must keep the area around its primary target visible in fog"
    );
}

#[test]
fn winters_curse_reveals_its_primary_target_when_moonlight_shadow_fades_in() {
    let (mut s, [wyvern, axe, _sven, mirana]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::WINTER_WYVERN)
                .at(ARENA)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_EAST)
                .level(18)
                .item("item_vitality_booster"),
            SeatSpec::dire(HeroId::SVEN).at(east(430)),
            SeatSpec::dire(HeroId::MIRANA)
                .at(east(950))
                .level(18)
                .max_abilities()
                .refresh(),
        ])
        .build();

    s.hero(wyvern)
        .cast_on(AbilityId::WINTERS_CURSE, axe)
        .until_cast_within(secs(1.5));
    s.hero(mirana)
        .cast(AbilityId::MOONLIGHT_SHADOW)
        .until_cast_within(secs(1.5));
    s.wait_for_status(mirana, StatusFlags::INVISIBLE, secs(3.0));
    assert!(s.view(axe).has_effect(EffectId::WINTERS_CURSE_AURA));
    assert!(s.view(axe).has_effect(EffectId::MOONLIGHT_SHADOW));
    assert!(
        s.view_of(wyvern).seat_hero(axe).is_some(),
        "Winter's Curse must reveal its primary target during Moonlight Shadow"
    );
}

#[test]
fn roshan_respawn_prediction_survives_replay_for_oracles_team_only() {
    let (mut s, [oracle, axe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Roshan))
        .seats([
            SeatSpec::radiant(HeroId::ORACLE)
                .at(bota_core::ROSHAN_DAY_PIT + Vec2::from_ints(0, 90)),
            SeatSpec::dire(HeroId::AXE),
        ])
        .build();

    let roshan = s.roshan_id(oracle).expect("Oracle sees Roshan in day pit");
    s.hero(oracle).destroy(roshan);

    let live = s.lair(oracle).expect("Roshan lair");
    assert_eq!(live.falls, 1);
    let pred = live
        .predicted_respawn_at
        .expect("Oracle's team has exact respawn prediction");
    assert_eq!(
        s.lair(axe).expect("Dire lair").predicted_respawn_at,
        None,
        "enemy team cannot see Oracle's prediction"
    );
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| v.lairs[0].predicted_respawn_at);
    s.assert_replay_view_matches_at_current(Team::Dire, |v| v.lairs[0].predicted_respawn_at);
    let _ = pred;
}
