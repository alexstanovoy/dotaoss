//! Phantom Lancer (`npc_dota_hero_phantom_lancer`) Dota 7.42a end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, Cheat, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, Order,
    SlotId, TalentSlot, Target, Team, Vec2,
};

use crate::game::{UnitOrder, wire_id};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, push_attack_hit, stats_of,
};

const SPIRIT_LANCE: u8 = 0;
const DOPPELGANGER: u8 = 1;
const PHANTOM_RUSH: u8 = 2;
const JUXTAPOSE: u8 = 3;

fn pl_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::PHANTOM_LANCER, enemy_offset)
}

fn item_by_key(key: &str) -> ItemId {
    bota_core::ITEMS
        .iter()
        .find(|i| i.key == key)
        .expect("item exists")
        .id
}

fn owned_illusions(fx: &HeroTestFixture) -> Vec<crate::engine::Entity> {
    fx.world
        .entities
        .iter()
        .filter(|&e| {
            fx.world.alive(e)
                && fx
                    .world
                    .illusion
                    .get(e)
                    .is_some_and(|ill| ill.of == fx.hero)
        })
        .collect()
}

fn juxtapose_illusions(fx: &HeroTestFixture) -> Vec<crate::engine::Entity> {
    owned_illusions(fx)
        .into_iter()
        .filter(|&e| {
            fx.world.modifiers.get(e).is_some_and(|m| {
                m.active().any(|h| {
                    h.kind == ModifierKind::Illusion
                        && h.inflictor == Some(Inflictor::Ability(AbilityId::JUXTAPOSE))
                })
            })
        })
        .collect()
}

#[test]
fn phantom_lancer_l1_stats_and_small_hull() {
    let fx = pl_fixture(200);
    let s = stats_of(&fx.world, fx.hero);
    assert_eq!(s.damage, 52);
    assert_eq!(s.damage_spread, 10);
    assert_eq!(s.move_speed, Fixed::from_int(285));
    assert_eq!(s.attack_range, Fixed::from_int(225));
    let hull = fx.world.hull.get(fx.hero).unwrap();
    assert_eq!(hull.collision, Fixed::from_int(18));
    assert_eq!(hull.bound, Fixed::from_int(8));
}

#[test]
fn illusory_armaments_snapshots_attack_damage_and_level_for_three_or_five_seconds() {
    for (talent, seconds) in [(false, 3), (true, 5)] {
        let mut fx = pl_fixture(400);
        let level = if talent { 25 } else { 3 };
        let percent = if talent { 31 } else { 17 };
        give_item(&mut fx.world, fx.hero, SlotId(0), ItemId::RAPIER);
        fx.set_level_and_skills(fx.hero, level, [4, 0, 0, 0, 1]);
        if talent {
            fx.order(
                0,
                Order::LearnTalent {
                    talent: TalentSlot(6),
                },
            );
        }
        let damage = stats_of(&fx.world, fx.hero).damage;
        let threshold = damage * percent / 100;
        fx.cast(0, SPIRIT_LANCE, Target::Unit(wire_id(fx.foe)));
        fx.step(25);
        let ill = owned_illusions(&fx)[0];
        let boosted = stats_of(&fx.world, ill);
        assert_eq!(
            boosted.damage * boosted.physical_amp_bp / rules::NOMINAL_BP,
            threshold
        );
        let ticks = fx
            .world
            .modifiers
            .get(ill)
            .unwrap()
            .active()
            .find(|held| held.kind.effect_id() == EffectId::ILLUSORY_ARMAMENTS_BUFF)
            .unwrap();
        assert_eq!(ticks.ticks_total, Some(seconds * rules::TICKS_PER_SECOND));
        let left = ticks.ticks_left.unwrap();
        fx.world.inventory.get_mut(fx.hero).unwrap().slots[0] = None;
        fx.world.level.insert(fx.hero, crate::game::Level(30));
        fx.world.set_order(ill, UnitOrder::Stand);
        fx.step(left - 1);
        assert_eq!(stats_of(&fx.world, ill).damage, boosted.damage);
        fx.step(1);
        assert!(!fx.has_effect(ill, EffectId::ILLUSORY_ARMAMENTS_BUFF));
        assert!(fx.world.alive(ill));
        let normal = stats_of(&fx.world, ill);
        assert!(normal.damage * normal.physical_amp_bp / rules::NOMINAL_BP < threshold);
    }
}

#[test]
fn spirit_lance_deals_damage_slows_spawns_illusion_and_respects_bkb_and_linkens() {
    let mut fx = pl_fixture(450);
    fx.set_level_and_skills(fx.hero, 7, [4, 0, 0, 0, 1]);

    let hp_before = fx.hp(fx.foe);
    fx.cast(0, SPIRIT_LANCE, Target::Unit(wire_id(fx.foe)));
    fx.step(30);

    assert!(fx.hp(fx.foe) < hp_before, "Spirit Lance must deal damage");
    assert!(
        fx.has_effect(fx.foe, EffectId::SPIRIT_LANCE_SLOW),
        "Spirit Lance must apply slow debuff"
    );
    // Pudge 280 MS, movement_speed_pct -35 at rank 4.
    assert!(
        (stats_of(&fx.world, fx.foe).move_speed - Fixed::from_int(182))
            .abs()
            .raw
            <= 4,
        "Spirit Lance slow must reduce enemy move speed"
    );
    assert_eq!(
        owned_illusions(&fx).len(),
        1,
        "Spirit Lance must spawn 1 illusion"
    );

    // 7.42 BKB: Magical damage still hits (mitigated), slow is attached dormantly.
    let mut fx_bkb = pl_fixture(450);
    fx_bkb.set_level_and_skills(fx_bkb.hero, 7, [4, 0, 0, 0, 1]);
    give_item(
        &mut fx_bkb.world,
        fx_bkb.foe,
        SlotId(1),
        item_by_key("item_black_king_bar"),
    );
    fx_bkb.use_item(1, 0, Target::None);
    fx_bkb.step(2);
    let bkb_ms_before = stats_of(&fx_bkb.world, fx_bkb.foe).move_speed;
    fx_bkb.cast(0, SPIRIT_LANCE, Target::Unit(wire_id(fx_bkb.foe)));
    let damage_events = magical_damage_events(&mut fx_bkb, 30);
    let immune = stats_of(&fx_bkb.world, fx_bkb.foe);
    let damage = super::hero_harness::reported_damage(
        280,
        DamageKind::Magical,
        immune.armor,
        immune.magic_resist_bp,
    );
    assert!(immune.spell_immune);
    assert_eq!(
        damage_events,
        vec![(Some(wire_id(fx_bkb.hero)), wire_id(fx_bkb.foe), damage)]
    );
    assert!(owned_illusions(&fx_bkb).is_empty());
    assert!(fx_bkb.has_effect(fx_bkb.foe, EffectId::SPIRIT_LANCE_SLOW));
    assert_eq!(
        stats_of(&fx_bkb.world, fx_bkb.foe).move_speed,
        bkb_ms_before,
        "Spirit Lance slow must remain dormant while BKB is active"
    );

    // Linken's Sphere blocks Spirit Lance on impact (no damage, no slow, no illusion).
    let mut fx_link = pl_fixture(650);
    fx_link.set_level_and_skills(fx_link.hero, 7, [4, 0, 0, 0, 1]);
    give_item(
        &mut fx_link.world,
        fx_link.foe,
        SlotId(1),
        item_by_key("item_sphere"),
    );
    let link_hp_before = fx_link.hp(fx_link.foe);
    fx_link.cast(0, SPIRIT_LANCE, Target::Unit(wire_id(fx_link.foe)));
    fx_link.step(35);
    assert_eq!(fx_link.hp(fx_link.foe), link_hp_before);
    assert!(!fx_link.has_effect(fx_link.foe, EffectId::SPIRIT_LANCE_SLOW));
    assert_eq!(owned_illusions(&fx_link).len(), 0);
    assert!(
        fx_link.world.inventory.get(fx_link.foe).unwrap().slots[0]
            .as_ref()
            .unwrap()
            .cooldown
            > 0
    );
}

#[test]
fn doppelganger_dispels_banishes_shuffles_and_spawns_two_distinct_illusions() {
    let mut fx = pl_fixture(500);
    fx.set_level_and_skills(fx.hero, 7, [0, 4, 0, 0, 1]);
    let start = fx.pos(fx.hero);
    let target_pos = start + Vec2::from_ints(300, 0);

    // Apply a basic-dispellable debuff before casting Doppelganger.
    let debuff = ModifierKind::StatMod {
        effect: EffectId::SPIRIT_LANCE_SLOW,
        stackable: false,
        delta: bota_core::StatDelta {
            move_speed_pct: -30,
            ..bota_core::StatDelta::ZERO
        },
        flags: bota_core::ModFlags::NONE,
    };
    super::support::put_from(&mut fx.world, fx.hero, debuff, fx.foe, 90);
    fx.world.ensure_stats(fx.hero);

    fx.cast(0, DOPPELGANGER, Target::Pos(target_pos));
    fx.step(10);

    // Immediately dispelled and banished out of world during the 1s delay.
    assert!(
        !fx.has_effect(fx.hero, EffectId::SPIRIT_LANCE_SLOW),
        "Doppelganger must basic-dispel debuffs"
    );
    assert!(
        stats_of(&fx.world, fx.hero).out_of_world,
        "PL must be out of world during Doppelganger vanish"
    );
    assert!(
        stats_of(&fx.world, fx.hero).invulnerable,
        "PL must be invulnerable during Doppelganger vanish"
    );

    // Advance past 1.0s (30 ticks) delay.
    fx.step(35);
    assert!(
        !stats_of(&fx.world, fx.hero).out_of_world,
        "PL must reappear after Doppelganger delay"
    );
    let ills = owned_illusions(&fx);
    assert_eq!(ills.len(), 2, "Doppelganger must spawn 2 illusions");
    let mut dealt_bps: Vec<i32> = ills
        .iter()
        .map(|&e| fx.world.illusion.get(e).unwrap().dealt_bp)
        .collect();
    let mut taken_bps: Vec<i32> = ills
        .iter()
        .map(|&e| fx.world.illusion.get(e).unwrap().taken_bp)
        .collect();
    dealt_bps.sort();
    taken_bps.sort();
    assert_eq!(
        dealt_bps,
        vec![0, 2000],
        "1 decoy (0% dealt) + 1 illusion (20% dealt)"
    );
    assert_eq!(
        taken_bps,
        vec![10_000, 60_000],
        "1 bright (100% taken) + 1 fragile (600% taken)"
    );
}

#[test]
fn phantom_rush_triggers_on_attack_order_respects_toggle_break_and_scepter() {
    let mut fx = pl_fixture(500);
    fx.set_level_and_skills(fx.hero, 7, [0, 0, 4, 0, 1]);
    let base_ms = stats_of(&fx.world, fx.hero).move_speed;
    let foe_pos = fx.pos(fx.foe);

    // Issue an attack order within [275, 825] to rush at 800 speed.
    fx.world.set_order(
        fx.hero,
        UnitOrder::Attack {
            target: fx.foe,
            last_seen: foe_pos,
        },
    );
    fx.step(2);
    assert!(
        fx.has_effect(fx.hero, EffectId::PHANTOM_RUSH_BOOST),
        "Phantom Rush must trigger on attack order within range"
    );
    let rush_stats = stats_of(&fx.world, fx.hero);
    assert_eq!(rush_stats.move_speed, Fixed::from_int(800));
    assert!(rush_stats.phased);
    for _ in 0..30 {
        if fx.world.in_reach(fx.hero, fx.foe) {
            break;
        }
        fx.step(1);
    }
    assert!(fx.world.in_reach(fx.hero, fx.foe));
    assert_eq!(stats_of(&fx.world, fx.hero).move_speed, base_ms);
    assert!(!fx.has_effect(fx.hero, EffectId::PHANTOM_RUSH_BOOST));

    let mut broken = pl_fixture(500);
    broken.set_level_and_skills(broken.hero, 7, [0, 0, 4, 0, 1]);
    super::support::put_from(
        &mut broken.world,
        broken.hero,
        ModifierKind::Broken,
        broken.foe,
        60,
    );
    attack_foe(&mut broken);
    broken.step(2);
    assert!(broken.world.broken(broken.hero));
    assert!(!broken.has_effect(broken.hero, EffectId::PHANTOM_RUSH_BOOST));
    assert_eq!(
        broken.world.abilities.get(broken.hero).unwrap().slots[2].cooldown,
        0
    );

    // Toggle off prevents Phantom Rush from triggering.
    let mut fx_off = pl_fixture(500);
    fx_off.set_level_and_skills(fx_off.hero, 7, [0, 0, 4, 0, 1]);
    fx_off.cast(0, PHANTOM_RUSH, Target::None);
    fx_off.step(2);
    let foe_pos_off = fx_off.pos(fx_off.foe);
    fx_off.world.set_order(
        fx_off.hero,
        UnitOrder::Attack {
            target: fx_off.foe,
            last_seen: foe_pos_off,
        },
    );
    fx_off.step(2);
    assert!(
        !fx_off.has_effect(fx_off.hero, EffectId::PHANTOM_RUSH_BOOST),
        "Toggled-off Phantom Rush must not trigger"
    );

    // Scepter extends max_distance from 825 to 1350.
    let mut fx_scep = pl_fixture(1100);
    fx_scep.set_level_and_skills(fx_scep.hero, 7, [0, 0, 4, 0, 1]);
    grant_scepter(&mut fx_scep.world, fx_scep.hero);
    let foe_pos_scep = fx_scep.pos(fx_scep.foe);
    fx_scep.world.set_order(
        fx_scep.hero,
        UnitOrder::Attack {
            target: fx_scep.foe,
            last_seen: foe_pos_scep,
        },
    );
    fx_scep.step(2);
    assert!(
        fx_scep.has_effect(fx_scep.hero, EffectId::PHANTOM_RUSH_BOOST),
        "Scepter must allow Phantom Rush to trigger at 1100 distance"
    );
}

#[test]
fn juxtapose_enforces_illusion_cap_and_shard_active_grants_invis_and_decoy() {
    let mut fx = pl_fixture(150);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 0, 1, 1]); // Juxtapose L1: max_illusions = 6

    // Drive many attacks; Juxtapose count must stay strictly <= 6 and spawn > 0 illusions.
    for _ in 0..40 {
        let foe_max = fx.max_hp(fx.foe);
        if let Some(h) = fx.world.health.get_mut(fx.foe) {
            h.hp = foe_max;
        }
        push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
        fx.step(1);
        assert!(
            juxtapose_illusions(&fx).len() <= 6,
            "Juxtapose L1 illusion cap (6) exceeded"
        );
    }
    assert!(
        !juxtapose_illusions(&fx).is_empty(),
        "Juxtapose must proc illusions on attacks"
    );

    // Shard active: turns PL invisible with bonus MS and spawns a decoy illusion.
    let mut fx_sh = pl_fixture(400);
    fx_sh.set_level_and_skills(fx_sh.hero, 6, [1, 0, 0, 1, 1]);
    // Without Shard, casting Juxtapose does nothing.
    fx_sh.cast(0, JUXTAPOSE, Target::None);
    fx_sh.step(2);
    assert!(!fx_sh.has_effect(fx_sh.hero, EffectId::JUXTAPOSE_INVIS));

    grant_shard(&mut fx_sh.world, fx_sh.hero);
    let cast_at = fx_sh.pos(fx_sh.hero);
    assert!(fx_sh.world.begin_ability(
        fx_sh.hero,
        bota_proto::AbilitySlot(JUXTAPOSE),
        Target::None
    ));
    assert!(
        fx_sh.has_effect(fx_sh.hero, EffectId::JUXTAPOSE_INVIS),
        "Shard Juxtapose active must grant invisibility"
    );
    assert!(stats_of(&fx_sh.world, fx_sh.hero).hides);
    // invis_movespeed 15%: 285 * 1.15.
    assert!(
        (stats_of(&fx_sh.world, fx_sh.hero).move_speed - Fixed::from_int(285).mul_ratio(115, 100))
            .abs()
            .raw
            <= 4
    );
    let decoys = juxtapose_illusions(&fx_sh);
    assert_eq!(decoys.len(), 1);
    assert_eq!(fx_sh.pos(decoys[0]), cast_at);
    fx_sh.cast(0, SPIRIT_LANCE, Target::Unit(wire_id(fx_sh.foe)));
    fx_sh.step(10);
    assert!(!fx_sh.has_effect(fx_sh.hero, EffectId::JUXTAPOSE_INVIS));
}

#[test]
fn phantom_lancer_talents_and_reset_hero_teardown() {
    let mut fx = pl_fixture(650);
    fx.set_level_and_skills(fx.hero, 25, [4, 4, 4, 3, 1]);

    // L10L talent (+125 Doppelganger cast range: 575 -> 700).
    let base_range = fx
        .world
        .ability_cast_range(fx.hero, AbilityId::DOPPELGANGER, 4, false);
    assert_eq!(base_range, 575);
    fx.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(0),
        },
    );
    let talent_range = fx
        .world
        .ability_cast_range(fx.hero, AbilityId::DOPPELGANGER, 4, false);
    assert_eq!(talent_range, 700);

    // L25R talent (-3s Doppelganger cooldown: 10s -> 7s).
    let base_cd = fx
        .world
        .ability_cooldown(fx.hero, AbilityId::DOPPELGANGER, 4);
    assert_eq!(base_cd, 10 * rules::TICKS_PER_SECOND);
    fx.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(7),
        },
    );
    let talent_cd = fx
        .world
        .ability_cooldown(fx.hero, AbilityId::DOPPELGANGER, 4);
    assert_eq!(talent_cd, 7 * rules::TICKS_PER_SECOND);

    // Spawn illusions and verify Reset teardown cleans up all illusions and runtime trackers.
    let start = fx.pos(fx.hero);
    fx.cast(0, DOPPELGANGER, Target::Pos(start));
    fx.step(35);
    assert!(!owned_illusions(&fx).is_empty());

    let illusion = owned_illusions(&fx)[0];
    let far = fx.pos(fx.foe) + Vec2::from_ints(650, 0);
    fx.world.transform.get_mut(illusion).unwrap().pos = far;
    fx.world.set_order(
        illusion,
        UnitOrder::Attack {
            target: fx.foe,
            last_seen: fx.pos(fx.foe),
        },
    );
    fx.step(1);
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[1].cooldown = 0;
    fx.cast(0, DOPPELGANGER, Target::Pos(start));
    fx.step(5);
    assert!(!fx.world.phantom_lancer.doppel_banishes.is_empty());
    assert!(!fx.world.phantom_lancer.rush_trackers.is_empty());

    fx.world.cheats = true;
    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    assert!(
        owned_illusions(&fx).is_empty(),
        "Reset teardown must despawn all PL illusions"
    );
    assert!(fx.world.phantom_lancer.doppel_banishes.is_empty());
    assert!(fx.world.phantom_lancer.rush_trackers.is_empty());
    assert!(
        fx.world
            .abilities
            .get(fx.hero)
            .is_some_and(|b| b.slots.len() <= 8)
    );
}

fn attack_foe(fx: &mut HeroTestFixture) {
    fx.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(fx.foe)),
        },
    );
}

fn magical_damage_events(
    fx: &mut HeroTestFixture,
    ticks: u32,
) -> Vec<(Option<bota_proto::EntityId>, bota_proto::EntityId, i32)> {
    (0..ticks)
        .flat_map(|_| fx.world.advance_trusted(&[]))
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                source,
                target,
                amount,
                kind: DamageKind::Magical,
                inflictor: Some(Inflictor::Ability(AbilityId::SPIRIT_LANCE)),
                ..
            } => Some((source, target, amount)),
            _ => None,
        })
        .collect()
}

#[test]
fn spirit_lance_lotus_keeps_level_four_summon_without_a_lance_on_the_reflector() {
    let mut fx = pl_fixture(450);
    fx.set_level_and_skills(fx.hero, 7, [4, 0, 0, 0, 1]);
    give_item(&mut fx.world, fx.foe, SlotId(1), ItemId::LOTUS_ORB);
    fx.use_item_on(1, 0, fx.foe);
    assert!(fx.wears(fx.foe, ModifierKind::EchoShell));
    fx.cast(0, SPIRIT_LANCE, Target::Unit(wire_id(fx.foe)));
    fx.step(40);
    assert!(fx.has_effect(fx.foe, EffectId::SPIRIT_LANCE_SLOW));
    assert!(fx.has_effect(fx.hero, EffectId::SPIRIT_LANCE_SLOW));
    let reflected = fx
        .world
        .illusion
        .iter()
        .find(|(_, illusion)| illusion.of == fx.foe)
        .unwrap();
    let summon = fx
        .world
        .modifiers
        .get(reflected.0)
        .unwrap()
        .active()
        .find(|held| held.kind == ModifierKind::Illusion)
        .unwrap();
    assert_eq!(summon.ticks_total, Some(8 * rules::TICKS_PER_SECOND));
    assert_eq!(reflected.1.dealt_bp, 1500);
    assert_eq!(reflected.1.taken_bp, 40_000);
    assert_eq!(fx.world.carried_level(fx.foe, AbilityId::SPIRIT_LANCE), 0);
}

#[test]
fn phantom_rush_scepter_passes_each_enemy_once_before_travel_threshold() {
    let mut fx = pl_fixture(1150);
    fx.set_level_and_skills(fx.hero, 7, [0, 0, 4, 1, 1]);
    grant_scepter(&mut fx.world, fx.hero);
    let passed = fx.spawn_seated(2, Team::Dire, HeroId::SVEN, (225, 75));
    attack_foe(&mut fx);
    fx.step(16);
    let track = fx
        .world
        .phantom_lancer
        .rush_trackers
        .iter()
        .find(|r| r.unit == fx.hero)
        .unwrap();
    assert_eq!(track.passed, vec![passed]);
    assert!(fx.pos(fx.hero).within(fx.mid, Fixed::from_int(599)));
    assert_eq!(juxtapose_illusions(&fx).len(), 1);
}

#[test]
fn spirit_lance_copies_multiply_talent_by_each_illusions_outgoing_share() {
    use crate::game::TrackingPayload;
    let mut fx = pl_fixture(500);
    fx.set_level_and_skills(fx.hero, 20, [4, 4, 0, 0, 1]);
    fx.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(5),
        },
    );
    fx.cast(0, DOPPELGANGER, Target::Pos(fx.mid));
    fx.step(37);
    fx.world.mana.get_mut(fx.hero).unwrap().mana = Fixed::from_int(500);
    fx.cast(0, SPIRIT_LANCE, Target::Unit(wire_id(fx.foe)));
    fx.step(9);
    let mut copies: Vec<_> = fx
        .world
        .tracking
        .iter()
        .filter_map(|(_, projectile)| match projectile.payload {
            TrackingPayload::SpellHit {
                ability: AbilityId::SPIRIT_LANCE,
                damage,
                lance_summon: None,
                ..
            } => Some(damage),
            _ => None,
        })
        .collect();
    copies.sort_unstable();
    assert_eq!(copies, vec![0, 22]);
}

#[test]
fn spirit_lance_counterspell_blocks_original_and_returns_level_four_lance() {
    let mut fx = pl_fixture(450);
    let anti = fx.spawn_seated(2, Team::Dire, HeroId::ANTIMAGE, (450, 0));
    fx.world.transform.get_mut(fx.foe).unwrap().pos = fx.mid + Vec2::from_ints(2000, 0);
    fx.set_level_and_skills(fx.hero, 7, [4, 0, 0, 0, 1]);
    fx.set_level_and_skills(anti, 7, [0, 0, 4]);
    fx.cast(2, 2, Target::None);
    assert!(fx.has_effect(anti, EffectId::COUNTERSPELL));
    fx.cast(0, SPIRIT_LANCE, Target::Unit(wire_id(anti)));
    let damage_events = magical_damage_events(&mut fx, 42);
    let stats = stats_of(&fx.world, fx.hero);
    let reflected = super::hero_harness::reported_damage(
        280,
        DamageKind::Magical,
        stats.armor,
        stats.magic_resist_bp,
    );
    assert_eq!(
        damage_events,
        vec![(Some(wire_id(anti)), wire_id(fx.hero), reflected)]
    );
    assert!(!fx.has_effect(anti, EffectId::SPIRIT_LANCE_SLOW));
    assert!(owned_illusions(&fx).is_empty());
    assert!(fx.has_effect(fx.hero, EffectId::SPIRIT_LANCE_SLOW));
    assert!(
        fx.world
            .illusion
            .iter()
            .any(|(_, illusion)| illusion.of == anti)
    );
}

#[test]
fn doppelganger_extends_ungathered_illusions_and_clears_landing_trees() {
    let mut f = pl_fixture(350);
    f.set_level_and_skills(f.hero, 7, [4, 4, 0, 0, 1]);
    f.cast(0, SPIRIT_LANCE, Target::Unit(wire_id(f.foe)));
    f.step(26);
    let illusion = owned_illusions(&f)[0];
    let far = f.mid + Vec2::from_ints(1800, 0);
    f.world.transform.get_mut(illusion).unwrap().pos = far;
    f.world.set_order(illusion, UnitOrder::Stand);
    let lifetime = |world: &crate::game::World| {
        world
            .modifiers
            .get(illusion)
            .unwrap()
            .active()
            .find(|held| held.kind == ModifierKind::Illusion)
            .unwrap()
            .ticks_left
            .unwrap()
    };
    let before = lifetime(&f.world);
    let destination = f.pos(f.hero) + Vec2::from_ints(-200, 0);
    f.world.trees.plant(destination, f.world.tick + 300);
    f.world.lay_passability();
    f.cast(0, DOPPELGANGER, Target::Pos(destination));
    f.step(10);
    assert!(!f.has_effect(illusion, EffectId::DOPPELGANGER_PHASE));
    assert_eq!(
        lifetime(&f.world),
        before + 2 * rules::TICKS_PER_SECOND - 11
    );
    f.step(30);
    assert!(
        f.world
            .trees
            .planted()
            .iter()
            .all(|tree| tree.at != destination)
    );
    assert_eq!(f.pos(illusion), far);
    assert!(f.pos(f.hero).within(destination, Fixed::from_int(325)));
}

#[test]
fn juxtapose_invisibility_ends_when_the_attack_releases() {
    let mut f = pl_fixture(150);
    f.set_level_and_skills(f.hero, 6, [0, 0, 0, 1, 1]);
    grant_shard(&mut f.world, f.hero);
    assert!(
        f.world
            .begin_ability(f.hero, bota_proto::AbilitySlot(JUXTAPOSE), Target::None)
    );
    assert!(f.has_effect(f.hero, EffectId::JUXTAPOSE_INVIS));
    attack_foe(&mut f);
    f.step(25);
    assert!(!f.has_effect(f.hero, EffectId::JUXTAPOSE_INVIS));
    assert!(!stats_of(&f.world, f.hero).hides);
}
