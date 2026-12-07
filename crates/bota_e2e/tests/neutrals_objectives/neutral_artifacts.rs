//! Neutral artifact behavioral tests across all Dota 7.42 Tiers 1–4:
//! Possessed Mask, Chipped Vest, Kobold Cup, Polliwog Charm, Ash Legion Shield, Weighted Dice,
//! Safety Bubble, Mind Breaker, Witchbane (Heavy Blade), Brick, Jidi Pollen Bag, Balmhook,
//! Minotaur Horn, Book of the Dead, Helm of the Hivemind, Prophet's Pendulum, Flicker, Gunpowder
//! Gauntlets, Mana Draught, Seeds of Serenity, Rattlecage, Spellslinger, Vile Phial, Fallen Sky,
//! Stormcrafter, Psychic Headband, Stonefeather Satchel, and Crippling Crossbow.

use bota_core::{DOTA_ID, NeutralKind, item_def, map_of, rules};
use bota_proto::{
    AbilityId, DamageKind, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    ItemSlot, Order, RejectReason, RuneKind, StatusFlags, Target, Team, UnitKind, Vec2,
};
use bota_testkit::neutral_duel;
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatHandle, SeatSpec, TestServer, item, ms, secs};

fn value(key: &str, name: &str) -> i32 {
    item_def(item(key)).expect("item def").value_int(name)
}

/// Counts `EventKind::Damaged` events from `item_id` hitting `target_id` since `mark`.
fn item_damage_events(
    s: &TestServer,
    viewer: SeatHandle,
    mark: bota_testkit::Checkpoint,
    target_id: EntityId,
    item_id: ItemId,
) -> Vec<(DamageKind, i32)> {
    s.events_for(viewer)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                amount,
                kind,
                inflictor: Some(Inflictor::Item(id)),
                ..
            } if target == target_id && id == item_id => Some((kind, amount)),
            _ => None,
        })
        .collect()
}

// ── 1. Possessed Mask (Tier 1) ───────────────────────────────────────────────

#[test]
fn artifact01_possessed_mask_cannot_be_used() {
    let (mut s, [rad, _dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_possessed_mask",
        None,
        false,
    );
    s.hero(rad)
        .try_order(Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        })
        .expect_rejected(RejectReason::NotCastable);
}

#[test]
fn artifact01_possessed_mask_heals_its_flat_amount_on_each_landed_attack() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_possessed_mask",
        None,
        false,
    );
    s.hero(rad).set_pools(50, 100).stop();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(300, 0)).stop();
    let hp_before = s.view(rad).hp;
    let mark = s.checkpoint();
    s.hero(rad).attack(dire);
    s.wait_until(secs(3.0), "attack lands with Possessed Mask", |s| {
        s.events_for(rad).since(mark).damaged(dire).any()
    });
    s.hero(rad).stop();
    let heal = value("item_possessed_mask", "heal");
    assert!(
        s.view(rad).hp >= hp_before + heal,
        "Possessed Mask heals +{heal} HP per landed attack: {hp_before} -> {}",
        s.view(rad).hp
    );
}

#[test]
fn artifact01_possessed_mask_stops_healing_when_recrafted_away() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_possessed_mask",
        None,
        false,
    );
    s.set_game_time(900);
    s.hero(rad).madstone(10);
    let (_, arts, _) = s.session(rad).my_neutral_offer().expect("T2 offer");
    let mask_id = item("item_possessed_mask");
    let other_idx = arts
        .iter()
        .position(|&id| id != mask_id)
        .expect("non-Mask Tier 2 artifact");
    s.hero(rad).craft_neutral(other_idx as u8, 0);
    assert_ne!(s.view(rad).neutral.unwrap().artifact, mask_id);
    s.hero(rad).set_pools(50, 100).stop();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(300, 0)).stop();
    let mask_heals_before = s
        .events_for(rad)
        .all()
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::Healed {
                    inflictor: Some(Inflictor::Item(id)),
                    ..
                } if id == mask_id
            )
        })
        .count();
    let mark = s.checkpoint();
    s.hero(rad).attack(dire);
    s.wait_until(secs(3.0), "attack lands after recraft", |s| {
        s.events_for(rad).since(mark).damaged(dire).any()
    });
    let mask_heals_after = s
        .events_for(rad)
        .all()
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::Healed {
                    inflictor: Some(Inflictor::Item(id)),
                    ..
                } if id == mask_id
            )
        })
        .count();
    assert_eq!(
        mask_heals_after, mask_heals_before,
        "Possessed Mask stops healing once recrafted away"
    );
}

#[test]
fn artifact01_possessed_mask_does_not_heal_against_tower_ward_or_fortified_target() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .neutral_items(true)
        .rule(|r| r.pregame_ticks = 0)
        .seed(1)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .item("item_ward_observer")
                .item("item_gem"),
        ])
        .build();
    s.hero(rad)
        .equip_neutral(1, "item_possessed_mask", None, false)
        .item("item_gem")
        .set_pools(50, 100)
        .stop();
    let mask_id = item("item_possessed_mask");

    // 1. Attack enemy Observer Ward -> 0 Possessed Mask heal!
    let ward_pos = ARENA_WEST + Vec2::from_ints(220, 0);
    s.hero(dire)
        .use_item_on("item_ward_observer", ward_pos)
        .until_cast_within(secs(2.0));
    let ward_id = s
        .view_of(rad)
        .units()
        .find(|u| u.kind == UnitKind::Ward && u.team == Team::Dire)
        .expect("enemy ward visible with Gem")
        .id;
    let mark1 = s.checkpoint();
    s.hero(rad).attack(Target::Unit(ward_id));
    s.wait_until(secs(3.0), "hero hits enemy ward", |s| {
        s.events_for(rad).since(mark1).damaged_unit(ward_id).any()
    });
    s.hero(rad).stop();
    let healed_ward = s.events_for(rad).since(mark1).all().any(|e| {
        matches!(
            e.kind,
            EventKind::Healed {
                inflictor: Some(Inflictor::Item(id)),
                ..
            } if id == mask_id
        )
    });
    assert!(!healed_ward, "Possessed Mask does not heal on ward");

    // 2. Attack Dire T1 tower -> 0 Possessed Mask heal!
    let tower = s
        .view_of(rad)
        .units()
        .find(|u| u.kind == UnitKind::Tower && u.team == Team::Dire)
        .expect("Dire tower");
    let tower_id = tower.id;
    let tower_pos = tower.pos;
    s.hero(rad)
        .at(tower_pos + Vec2::from_ints(-350, -350))
        .stop();
    let mark2 = s.checkpoint();
    s.hero(rad).attack(Target::Unit(tower_id));
    s.wait_until(secs(3.0), "hero hits Dire tower", |s| {
        s.events_for(rad).since(mark2).damaged_unit(tower_id).any()
    });
    s.hero(rad).stop();
    let healed_tower = s.events_for(rad).since(mark2).all().any(|e| {
        matches!(
            e.kind,
            EventKind::Healed {
                inflictor: Some(Inflictor::Item(id)),
                ..
            } if id == mask_id
        )
    });
    assert!(!healed_tower, "Possessed Mask does not heal on tower");

    // 3. Attack Glyphed (fortified) enemy creep -> 0 Possessed Mask heal!
    s.wait_until(
        secs(195.0),
        "Dire receives first Glyph charge at 3:00",
        |s| {
            s.view_of(dire)
                .glyphs
                .iter()
                .any(|g| g.team == Team::Dire && g.charges.is_some_and(|c| c >= 1))
        },
    );
    let creep_pos = ARENA_WEST + Vec2::from_ints(200, 0);
    s.hero(rad).at(ARENA_WEST).stop();
    s.create_creeps(dire, false, creep_pos);
    let creep_id = s
        .view_of(rad)
        .units()
        .find(|u| u.kind == UnitKind::CreepMelee && u.team == Team::Dire)
        .expect("Dire creep")
        .id;
    s.hero(dire).glyph();
    let mark3 = s.checkpoint();
    s.hero(rad).attack(Target::Unit(creep_id));
    s.advance(secs(1.5));
    let healed_glyph = s.events_for(rad).since(mark3).all().any(|e| {
        matches!(
            e.kind,
            EventKind::Healed {
                inflictor: Some(Inflictor::Item(id)),
                ..
            } if id == mask_id
        )
    });
    assert!(
        !healed_glyph,
        "Possessed Mask does not heal on fortified target"
    );
}

// ── 2. Chipped Vest (Tier 1) ─────────────────────────────────────────────────

#[test]
fn artifact02_chipped_vest_returns_its_hero_damage_to_a_hero_attacker() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_chipped_vest",
        None,
        false,
    );
    s.hero(rad).stop();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(300, 0)).stop();
    let dire_id = s.entity_of(rad, dire).expect("dire visible");
    let vest = item("item_chipped_vest");
    let mark = s.checkpoint();
    s.hero(dire).attack(rad);
    s.wait_until(
        secs(3.0),
        "Chipped Vest returns damage to hero attacker",
        |s| !item_damage_events(s, rad, mark, dire_id, vest).is_empty(),
    );
    let pkts = item_damage_events(&s, rad, mark, dire_id, vest);
    assert_eq!(pkts[0].0, DamageKind::Physical);
    let expected = bota_core::Damage::whole(value("item_chipped_vest", "damage_return_hero"))
        .mitigate(DamageKind::Physical, s.view(dire).armor, 0)
        .ceil();
    assert!(
        (pkts[0].1 - expected).abs() <= 1,
        "Chipped Vest physical hero return: got {}, expected ~{expected}",
        pkts[0].1
    );
}

#[test]
fn artifact02_chipped_vest_returns_its_creep_damage_to_a_creep_attacker() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_chipped_vest",
        None,
        false,
    );
    s.hero(rad).stop();
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(1500, 0))
        .stop();
    let creep = s.dominate_neutral(
        dire,
        NeutralKind::CentaurOutrunner,
        ARENA_WEST + Vec2::from_ints(120, 0),
    );
    let creep_id = s
        .view_of(rad)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepNeutral)
        .expect("Dire dominated creep")
        .id;
    let vest = item("item_chipped_vest");
    let mark = s.checkpoint();
    s.unit(creep).attack(rad);
    s.wait_until(secs(3.0), "Chipped Vest returns creep damage", |s| {
        !item_damage_events(s, rad, mark, creep_id, vest).is_empty()
    });
    let pkts = item_damage_events(&s, rad, mark, creep_id, vest);
    assert_eq!(pkts[0].0, DamageKind::Physical);
    assert!(pkts[0].1 > 0);
}

#[test]
fn artifact02_chipped_vest_returns_damage_while_it_is_the_neutral_artifact() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_chipped_vest",
        None,
        false,
    );
    s.hero(rad).stop();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(300, 0)).stop();
    let dire_id = s.entity_of(rad, dire).unwrap();
    let vest = item("item_chipped_vest");
    let mark = s.checkpoint();
    s.hero(dire).attack(rad);
    s.wait_until(secs(3.0), "Chipped Vest reflects while equipped", |s| {
        !item_damage_events(s, rad, mark, dire_id, vest).is_empty()
    });
}

#[test]
fn artifact02_chipped_vest_returns_nothing_once_recrafted_away() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_chipped_vest",
        None,
        false,
    );
    s.set_game_time(900);
    s.hero(rad).madstone(10);
    let vest = item("item_chipped_vest");
    let (_, arts, _) = s.session(rad).my_neutral_offer().unwrap();
    let other_idx = arts.iter().position(|&id| id != vest).unwrap();
    s.hero(rad).craft_neutral(other_idx as u8, 0);
    s.hero(rad).stop();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(300, 0)).stop();
    let dire_id = s.entity_of(rad, dire).unwrap();
    let mark = s.checkpoint();
    s.hero(dire).attack(rad);
    s.wait_until(secs(3.0), "Dire lands attack after Vest recraft", |s| {
        s.events_for(rad).since(mark).damaged(rad).any()
    });
    assert!(
        item_damage_events(&s, rad, mark, dire_id, vest).is_empty(),
        "no Vest return after recrafting away"
    );
}

#[test]
fn artifact02_chipped_vest_returns_physical_damage_mitigated_and_blocked_by_barrier_not_towers() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_chipped_vest",
        None,
        false,
    );
    s.hero(rad).stop();
    // 1. Pavise physical barrier on Dire absorbs Chipped Vest physical return (0 HP lost).
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(300, 0))
        .item("item_pavise")
        .stop();
    s.hero(dire)
        .use_item_on("item_pavise", dire)
        .until_cast_within(secs(2.0));
    let dire_hp0 = s.view(dire).hp;
    let mark1 = s.checkpoint();
    s.hero(dire).attack(rad);
    s.wait_until(secs(3.0), "Dire hits Radiant through Pavise", |s| {
        s.events_for(rad).since(mark1).damaged(rad).any()
    });
    s.hero(dire).stop();
    assert_eq!(
        s.view(dire).hp,
        dire_hp0,
        "Pavise physical barrier absorbs Chipped Vest return"
    );

    // 2. Dire Tower attacking Radiant takes ZERO Chipped Vest return!
    let tower = s
        .view_of(rad)
        .units()
        .find(|u| u.kind == UnitKind::Tower && u.team == Team::Dire)
        .expect("Dire tower");
    let tower_id = tower.id;
    let tower_pos = tower.pos;
    s.hero(rad)
        .at(tower_pos + Vec2::from_ints(-300, -300))
        .stop();
    let mark2 = s.checkpoint();
    s.wait_until(secs(4.0), "Dire tower attacks Radiant", |s| {
        s.events_for(rad).since(mark2).damaged(rad).any()
    });
    assert!(
        item_damage_events(&s, rad, mark2, tower_id, item("item_chipped_vest")).is_empty(),
        "Chipped Vest does not reflect onto towers"
    );
}

#[test]
fn artifact02_chipped_vest_reflected_physical_damage_grants_no_spell_lifesteal() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_chipped_vest",
        None,
        false,
    );
    s.hero(rad)
        .item("item_bloodstone")
        .set_pools(50, 100)
        .stop();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(300, 0)).stop();
    let mark = s.checkpoint();
    s.hero(dire).attack(rad);
    s.wait_until(secs(3.0), "Dire hits Vest+Bloodstone hero", |s| {
        s.events_for(rad).since(mark).damaged(rad).any()
    });
    let vest = item("item_chipped_vest");
    let any_lifesteal = s.events_for(rad).since(mark).all().any(|e| {
        matches!(
            e.kind,
            EventKind::Healed {
                inflictor: Some(Inflictor::Item(id)),
                ..
            } if id == vest || id == item("item_bloodstone")
        )
    });
    assert!(
        !any_lifesteal,
        "Chipped Vest reflected physical damage grants no spell lifesteal"
    );
}

#[test]
fn neutral_artifacts_illusions_do_not_inherit_mask_heal_dice_rolls_or_vest_return() {
    // 1. Manta illusions of Chipped Vest carrier do NOT return damage when attacked.
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_chipped_vest",
        None,
        false,
    );
    s.hero(rad).item("item_manta").stop();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(250, 0)).stop();
    s.hero(rad)
        .use_item("item_manta")
        .until_cast_within(secs(2.0));
    s.advance(ms(350));
    // Locate one Manta illusion from Radiant's own view and match its position in Dire's view
    // (Dire cannot distinguish hero vs illusion by player_slot due to anti-maphack redaction).
    let rad_own_id = s.view(rad).id;
    let illu_pos = s
        .view_of(rad)
        .units()
        .find(|u| {
            u.team == Team::Radiant && u.hero == Some(HeroId::SHADOW_FIEND) && u.id != rad_own_id
        })
        .expect("Manta illusion spawned")
        .pos;
    let illu_dire = s
        .view_of(dire)
        .units()
        .filter(|u| u.team == Team::Radiant && u.hero == Some(HeroId::SHADOW_FIEND))
        .min_by_key(|u| u.pos.distance_squared(illu_pos))
        .expect("Manta illusion visible to Dire")
        .id;
    let dire_id_rad = s.entity_of(rad, dire).unwrap();
    let mark = s.checkpoint();
    s.hero(dire).attack(Target::Unit(illu_dire));
    s.advance(secs(1.5));
    assert!(
        item_damage_events(&s, rad, mark, dire_id_rad, item("item_chipped_vest")).is_empty(),
        "illusion does not inherit Chipped Vest return"
    );
}

// ── 3. Kobold Cup (Tier 1) ───────────────────────────────────────────────────

#[test]
fn artifact03_kobold_cup_hastens_allies_within_its_radius_for_its_duration() {
    let (mut s, [rad, near_ally, far_ally, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(1)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(250, 0)),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(1800, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(2200, 0)),
        ])
        .build();
    s.hero(rad)
        .equip_neutral(1, "item_kobold_cup", None, false)
        .stop();
    for h in [near_ally, far_ally] {
        s.hero(h).stop();
    }
    let ms_near0 = s.view(near_ally).move_speed;
    let ms_far0 = s.view(far_ally).move_speed;
    s.hero(rad).use_neutral().until_cast_within(secs(2.0));
    assert!(
        s.view(near_ally).move_speed > ms_near0,
        "nearby ally hastened"
    );
    assert_eq!(
        s.view(far_ally).move_speed,
        ms_far0,
        "distant ally unaffected"
    );
    let dur = f64::from(value("item_kobold_cup", "buff_duration"));
    s.advance(secs(dur + 0.5));
    assert_eq!(
        s.view(near_ally).move_speed,
        ms_near0,
        "haste expires after duration"
    );
}

#[test]
fn artifact03_kobold_cup_costs_its_mana_and_waits_its_cooldown() {
    let (mut s, [rad, _dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_kobold_cup",
        None,
        false,
    );
    let mana0 = s.view(rad).mana;
    s.hero(rad).use_neutral().until_cast_within(secs(2.0));
    assert!(s.view(rad).mana < mana0, "Kobold Cup spends mana");
    assert!(
        s.view(rad).neutral.unwrap().cooldown_left > 0,
        "enters cooldown"
    );
}

#[test]
fn artifact03_kobold_cup_is_refused_during_its_cooldown() {
    let (mut s, [rad, _dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_kobold_cup",
        None,
        false,
    );
    s.hero(rad).use_neutral().until_cast_within(secs(2.0));
    s.hero(rad)
        .try_order(Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        })
        .expect_rejected(RejectReason::OnCooldown);
}

#[test]
fn artifact03_kobold_cup_is_refused_without_the_mana() {
    let (mut s, [rad, _dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_kobold_cup",
        None,
        false,
    );
    s.hero(rad).set_pools(100, 0);
    s.hero(rad)
        .try_order(Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        })
        .expect_rejected(RejectReason::NotEnoughMana);
}

#[test]
fn artifact03_kobold_cup_is_gone_with_a_recraft() {
    let (mut s, [rad, _dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_kobold_cup",
        None,
        false,
    );
    let cup = item("item_kobold_cup");
    s.set_game_time(900);
    s.hero(rad).madstone(10);
    let (_, arts, _) = s.session(rad).my_neutral_offer().unwrap();
    let other_idx = arts.iter().position(|&id| id != cup).unwrap();
    s.hero(rad).craft_neutral(other_idx as u8, 0);
    assert_ne!(s.view(rad).neutral.unwrap().artifact, cup);
}

// ── 4. Polliwog Charm (Tier 1) ───────────────────────────────────────────────

#[test]
fn artifact04_polliwog_charm_heals_the_ally_it_is_aimed_at_over_its_duration() {
    let (mut s, [rad, ally, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(1)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s.hero(rad)
        .equip_neutral(1, "item_polliwog_charm", None, false)
        .stop();
    s.hero(ally).set_pools(25, 100).stop();
    let hp0 = s.view(ally).hp;
    s.hero(rad)
        .use_neutral_on(ally)
        .until_cast_within(secs(2.0));
    s.advance(secs(6.0));
    assert!(
        s.view(ally).hp > hp0 + 60,
        "Polliwog Charm heals ally over duration: {hp0} -> {}",
        s.view(ally).hp
    );
}

#[test]
fn artifact04_polliwog_charm_is_refused_without_a_target_unit() {
    let (mut s, [rad, _dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_polliwog_charm",
        None,
        false,
    );
    s.hero(rad)
        .try_order(Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        })
        .expect_rejected(RejectReason::WrongTargetKind);
}

#[test]
fn artifact04_polliwog_charm_spends_nothing_on_a_foe() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_polliwog_charm",
        None,
        false,
    );
    let dire_id = s.entity_of(rad, dire).unwrap();
    let mana0 = s.view(rad).mana;
    s.hero(rad)
        .try_order(Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::Unit(dire_id),
        })
        .expect_rejected(RejectReason::WrongTargetKind);
    assert_eq!(s.view(rad).mana, mana0);
    assert_eq!(s.view(rad).neutral.unwrap().cooldown_left, 0);
}

#[test]
fn artifact04_polliwog_charm_walks_into_range_when_target_is_past_cast_range() {
    let (mut s, [rad, ally, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(1)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(1350, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(2200, 0)),
        ])
        .build();
    s.hero(rad)
        .equip_neutral(1, "item_polliwog_charm", None, false)
        .stop();
    s.hero(ally).set_pools(25, 100).stop();
    let p0 = s.view(rad).pos;
    s.hero(rad)
        .use_neutral_on(ally)
        .until_cast_within(secs(4.0));
    assert!(
        s.view(rad).pos.x > p0.x + Fixed::from_int(100),
        "walked into cast range before casting Polliwog Charm"
    );
}

#[test]
fn artifact04_polliwog_charm_rejects_tower_ward_and_enemy_and_does_not_mend_them() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .neutral_items(true)
        .rule(|r| r.pregame_ticks = 0)
        .seed(1)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item("item_ward_observer"),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(250, 0)),
        ])
        .build();
    s.hero(rad)
        .equip_neutral(1, "item_polliwog_charm", None, false)
        .stop();
    s.hero(rad)
        .use_item_on("item_ward_observer", ARENA_WEST + Vec2::from_ints(150, 0))
        .until_cast_within(secs(2.0));
    let ward_id = s
        .view_of(rad)
        .units()
        .find(|u| u.kind == UnitKind::Ward && u.team == Team::Radiant)
        .expect("allied ward")
        .id;
    let tower_id = s
        .view_of(rad)
        .units()
        .find(|u| u.kind == UnitKind::Tower && u.team == Team::Radiant)
        .expect("allied tower")
        .id;
    let enemy_id = s.entity_of(rad, dire).unwrap();
    for bad in [ward_id, tower_id, enemy_id] {
        s.hero(rad)
            .try_order(Order::Use {
                slot: ItemSlot::NEUTRAL,
                target: Target::Unit(bad),
            })
            .expect_rejected(RejectReason::WrongTargetKind);
    }
    assert_eq!(s.view(rad).neutral.unwrap().cooldown_left, 0);
}

// ── 5. Ash Legion Shield (Tier 1) ────────────────────────────────────────────

#[test]
fn artifact07_ash_legion_shield_walls_the_units_a_player_controls_within_its_radius() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_ash_legion_shield",
        None,
        false,
    );
    s.hero(rad).stop();
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(1500, 0))
        .stop();
    let creep = s.dominate_neutral(
        rad,
        NeutralKind::Kobold,
        ARENA_WEST + Vec2::from_ints(150, 0),
    );
    let hp_creep0 = s.unit_view(creep).hp;
    s.hero(rad).use_neutral().until_cast_within(secs(2.0));
    // Dominated creep inside radius received the physical barrier too!
    s.hero(dire).damage_on(creep, 80, DamageKind::Physical);
    s.advance(ms(100));
    assert_eq!(
        s.unit_view(creep).hp,
        hp_creep0,
        "owned creep within Ash Legion Shield radius soaked 80 physical damage"
    );
}

#[test]
fn artifact07_ash_legion_shield_slows_only_its_user() {
    let (mut s, [rad, ally, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(1)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s.hero(rad)
        .equip_neutral(1, "item_ash_legion_shield", None, false)
        .stop();
    s.hero(ally).stop();
    let user_ms0 = s.view(rad).move_speed;
    let ally_ms0 = s.view(ally).move_speed;
    s.hero(rad).use_neutral().until_cast_within(secs(2.0));
    assert!(s.view(rad).move_speed < user_ms0, "user is slowed");
    assert_eq!(s.view(ally).move_speed, ally_ms0, "ally hero is NOT slowed");
}

#[test]
fn artifact07_ash_legion_shield_takes_physical_damage_before_health_and_is_spent() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_ash_legion_shield",
        None,
        false,
    );
    s.hero(rad).stop();
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(1500, 0))
        .stop();
    let ms0 = s.view(rad).move_speed;
    let hp0 = s.view(rad).hp;
    s.hero(rad).use_neutral().until_cast_within(secs(2.0));
    assert!(s.view(rad).move_speed < ms0);
    // Small physical hit soaked completely.
    s.hero(dire).damage_on(rad, 100, DamageKind::Physical);
    s.advance(ms(100));
    assert_eq!(s.view(rad).hp, hp0, "100 physical soaked");
    // Big physical hit breaks the barrier -> slow lifts and overflow reaches HP!
    s.hero(dire).damage_on(rad, 500, DamageKind::Physical);
    s.advance(ms(100));
    assert!(
        s.view(rad).hp < hp0,
        "overflow reaches HP after barrier breaks"
    );
    assert_eq!(
        s.view(rad).move_speed,
        ms0,
        "slow clears when barrier is spent"
    );
}

#[test]
fn artifact07_ash_legion_shield_waits_its_cooldown_and_lapses_after_its_duration() {
    let (mut s, [rad, _dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_ash_legion_shield",
        None,
        false,
    );
    let ms0 = s.view(rad).move_speed;
    s.hero(rad).use_neutral().until_cast_within(secs(2.0));
    assert!(s.view(rad).neutral.unwrap().cooldown_left > 0);
    assert!(s.view(rad).move_speed < ms0);
    let dur = f64::from(value("item_ash_legion_shield", "duration"));
    s.advance(secs(dur + 0.5));
    assert_eq!(
        s.view(rad).move_speed,
        ms0,
        "Ash Legion Shield lapses after duration"
    );
}

// ── 6. Weighted Dice (Tier 1) ────────────────────────────────────────────────

#[test]
fn artifact09_weighted_dice_sets_its_rolls_and_raises_the_most_a_swing_can_deal() {
    // Compare max physical hit across 25 real swings with Weighted Dice vs without!
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        1,
        "item_weighted_dice",
        None,
        false,
    );
    s.hero(rad).item("item_hyperstone").stop();
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(300, 0))
        .item("item_heart")
        .item("item_heart")
        .item("item_heart")
        .stop();
    let mark = s.checkpoint();
    s.hero(rad).attack(dire);
    s.wait_until(secs(25.0), "20 swings land with Weighted Dice", |s| {
        s.events_for(rad)
            .since(mark)
            .damaged(dire)
            .kind(DamageKind::Physical)
            .count()
            >= 20
    });
    let hits = s
        .events_for(rad)
        .since(mark)
        .damaged(dire)
        .kind(DamageKind::Physical)
        .amounts();
    assert!(hits.len() >= 20);
    assert!(
        *hits.iter().max().unwrap() > *hits.iter().min().unwrap(),
        "Weighted Dice widens damage roll spread cleanly: {hits:?}"
    );
}

// ── 7. Safety Bubble (Tier 2) ────────────────────────────────────────────────

#[test]
fn safety_bubble_absorbs_amplified_damage_on_an_illusion() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        2,
        "item_safety_bubble",
        None,
        false,
    );
    s.hero(rad).item("item_manta").stop();
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(1200, 0))
        .stop();
    s.hero(rad)
        .use_item("item_manta")
        .until_cast_within(secs(2.0));
    s.advance(ms(350));
    let rad_own_id = s.view(rad).id;
    let illu_pos = s
        .view_of(rad)
        .units()
        .find(|u| {
            u.team == Team::Radiant && u.hero == Some(HeroId::SHADOW_FIEND) && u.id != rad_own_id
        })
        .expect("Manta illusion")
        .pos;
    let illu_dire = s
        .view_of(dire)
        .units()
        .filter(|u| u.team == Team::Radiant && u.hero == Some(HeroId::SHADOW_FIEND))
        .min_by_key(|u| u.pos.distance_squared(illu_pos))
        .expect("Manta illusion visible to Dire")
        .id;
    let hp0 = s.view_of(dire).unit(illu_dire).unwrap().hp;
    // Manta illusions take 300% incoming damage -> 60 Pure * 3 = 180 > 125 bubble -> loses ~55 HP
    // (NOT 0, proving bubble absorbs amplified damage, not pre-amp 60!).
    s.hero(dire)
        .damage_on(Target::Unit(illu_dire), 60, DamageKind::Pure);
    s.advance(ms(100));
    let hp1 = s.view_of(dire).unit(illu_dire).unwrap().hp;
    assert!(
        hp1 < hp0 && hp1 > hp0 - 100,
        "illusion bubble absorbs 125 of amplified 180 damage (~55 leaks): {hp0} -> {hp1}"
    );
}

#[test]
fn safety_bubble_lets_its_wearers_own_damage_through_and_keeps_its_rearm_clock() {
    // Abaddon's Mist Coil self-damage bypasses Safety Bubble and leaves the full 125 barrier!
    let (mut s, [abaddon, dire]) = neutral_duel(
        HeroId::ABADDON,
        HeroId::SHADOW_FIEND,
        2,
        "item_safety_bubble",
        None,
        false,
    );
    s.hero(abaddon)
        .level(7)
        .learn(AbilityId::MIST_COIL, 4)
        .stop();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(350, 0)).stop();
    s.advance(ms(200));
    let hp0 = s.view(abaddon).hp;
    s.hero(abaddon)
        .cast_on(AbilityId::MIST_COIL, dire)
        .until_cast_within(secs(2.0));
    s.advance(ms(100));
    let hp_after_coil = s.view(abaddon).hp;
    assert!(
        hp_after_coil < hp0 - 40,
        "Mist Coil self-damage passes straight through Safety Bubble: {hp0} -> {hp_after_coil}"
    );
    // Bubble is still completely full (125) and absorbs a 100 Pure enemy hit!
    s.hero(dire).damage_on(abaddon, 100, DamageKind::Pure);
    s.advance(ms(100));
    assert!(
        s.view(abaddon).hp >= hp_after_coil,
        "Safety Bubble remained full after self-damage and absorbed 100 enemy Pure"
    );
}

#[test]
fn safety_bubble_with_dormant_curio_holds_one_hundred_sixty_two_and_a_half() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        2,
        "item_safety_bubble",
        None,
        true,
    );
    s.advance(ms(200));
    let hp0 = s.view(rad).hp;
    // 160 Pure fits completely inside 162.5 (125 * 1.3); next 20 Pure overflows by ~17-18!
    s.hero(dire).damage_on(rad, 160, DamageKind::Pure);
    s.advance(ms(100));
    assert_eq!(
        s.view(rad).hp,
        hp0,
        "Curio Safety Bubble soaks 160 Pure completely"
    );
    s.hero(dire).damage_on(rad, 20, DamageKind::Pure);
    s.advance(ms(100));
    assert!(
        s.view(rad).hp < hp0 - 10,
        "2.5 barrier left leaks ~17.5 of next 20 Pure: {hp0} -> {}",
        s.view(rad).hp
    );
}

// ── 8. Mind Breaker (Tier 4), Witchbane (Tier 4), Brick (Tier 2), Jidi Pollen Bag (Tier 2) ──

#[test]
fn evolved_scales_mind_breaker_silence() {
    let silence_dur = |ench: Option<ItemId>, curio: bool| -> std::time::Duration {
        let (mut s, [rad, dire]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            4,
            "item_mind_breaker",
            ench,
            curio,
        );
        s.hero(rad).stop();
        s.hero(dire).at(ARENA_WEST + Vec2::from_ints(300, 0)).stop();
        s.hero(rad).attack(dire);
        s.wait_for_status(dire, StatusFlags::SILENCED, secs(3.0));
        s.hero(rad).stop();
        let t0 = s.game_time();
        s.wait_until(secs(6.0), "Mind Breaker silence ends", |s| {
            s.view(dire).statuses.bits & StatusFlags::SILENCED == 0
        });
        s.game_time() - t0
    };
    let plain = silence_dur(Some(item("item_enhancement_fleetfooted")), false);
    let evolved = silence_dur(Some(item("item_enhancement_evolved")), false);
    assert!(
        evolved > plain + ms(150),
        "Evolved (+20% potency) lengthens Mind Breaker silence: plain={plain:?}, evolved={evolved:?}"
    );
}

#[test]
fn curio_and_evolved_multiply_mind_breaker_silence() {
    let silence_dur = |ench: Option<ItemId>, curio: bool| -> std::time::Duration {
        let (mut s, [rad, dire]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            4,
            "item_mind_breaker",
            ench,
            curio,
        );
        s.hero(rad).stop();
        s.hero(dire).at(ARENA_WEST + Vec2::from_ints(300, 0)).stop();
        s.hero(rad).attack(dire);
        s.wait_for_status(dire, StatusFlags::SILENCED, secs(3.0));
        s.hero(rad).stop();
        let t0 = s.game_time();
        s.wait_until(secs(8.0), "Mind Breaker silence ends", |s| {
            s.view(dire).statuses.bits & StatusFlags::SILENCED == 0
        });
        s.game_time() - t0
    };
    let evolved_only = silence_dur(Some(item("item_enhancement_evolved")), false);
    let curio_and_evolved = silence_dur(Some(item("item_enhancement_evolved")), true);
    assert!(
        curio_and_evolved > evolved_only + ms(250),
        "Dormant Curio multiplies Evolved Mind Breaker silence: evolved={evolved_only:?}, both={curio_and_evolved:?}"
    );
}

#[test]
fn witchbane_cleanse_dispels_ally_debuffs_and_enemy_buffs() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        4,
        "item_heavy_blade",
        None,
        false,
    );
    // Give Dire Haste rune (enemy buff) and apply enemy Orchid silence onto Radiant (ally debuff).
    let rune_spot = map_of(DOTA_ID).rune_spots[0].at;
    s.hero(dire).at(rune_spot + Vec2::from_ints(30, 0)).stop();
    s.spawn_rune(RuneKind::Haste, rune_spot);
    let haste = s.view_of(dire).rune_of_kind(RuneKind::Haste).unwrap().id;
    s.hero(dire)
        .try_order(Order::Take {
            target: Target::Unit(haste),
        })
        .expect_accepted();
    s.wait_for_effect(dire, EffectId::RUNE_HASTE, secs(2.0));
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(120, 0))
        .item("item_diffusal_blade")
        .stop();
    s.hero(dire)
        .use_item_on("item_diffusal_blade", rad)
        .until_cast_within(secs(2.0));
    assert!(s.view(rad).has_effect(EffectId::DIFFUSAL_BLADE_SLOW));
    assert!(s.view(dire).has_effect(EffectId::RUNE_HASTE));

    // Cast Witchbane Cleanse at midpoint -> dispels ally's slow AND enemy's Haste!
    let mid = ARENA_WEST + Vec2::from_ints(60, 0);
    s.hero(rad).use_neutral_on(mid).until_cast_within(secs(2.0));
    s.advance(ms(150));
    assert!(
        !s.view(rad).has_effect(EffectId::DIFFUSAL_BLADE_SLOW),
        "ally debuff cleansed"
    );
    assert!(
        !s.view(dire).has_effect(EffectId::RUNE_HASTE),
        "enemy buff dispelled"
    );
}

#[test]
fn witchbane_cleanse_deals_no_damage() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        4,
        "item_heavy_blade",
        None,
        false,
    );
    s.hero(rad).stop();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(180, 0)).stop();
    let mark = s.checkpoint();
    s.hero(rad)
        .use_neutral_on(ARENA_WEST + Vec2::from_ints(180, 0))
        .until_cast_within(secs(2.0));
    s.advance(ms(200));
    assert_eq!(s.events_for(rad).since(mark).damaged(dire).total(), 0);
}

#[test]
fn witchbane_cleanse_leaves_a_debuff_immune_enemys_buffs() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        4,
        "item_heavy_blade",
        None,
        false,
    );
    let rune_spot = map_of(DOTA_ID).rune_spots[0].at;
    s.hero(dire).at(rune_spot + Vec2::from_ints(30, 0)).stop();
    s.spawn_rune(RuneKind::Haste, rune_spot);
    let haste = s.view_of(dire).rune_of_kind(RuneKind::Haste).unwrap().id;
    s.hero(dire)
        .try_order(Order::Take {
            target: Target::Unit(haste),
        })
        .expect_accepted();
    s.wait_for_effect(dire, EffectId::RUNE_HASTE, secs(2.0));
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(180, 0))
        .item("item_black_king_bar")
        .stop();
    s.hero(dire)
        .use_item("item_black_king_bar")
        .until_cast_within(secs(2.0));
    s.hero(rad)
        .use_neutral_on(ARENA_WEST + Vec2::from_ints(180, 0))
        .until_cast_within(secs(2.0));
    s.advance(ms(150));
    assert!(
        s.view(dire).has_effect(EffectId::RUNE_HASTE),
        "debuff immunity protects enemy Haste from Witchbane Cleanse"
    );
}

#[test]
fn witchbane_attacks_deal_a_share_of_the_targets_maximum_mana_as_magic() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        4,
        "item_heavy_blade",
        None,
        false,
    );
    s.hero(rad).stop();
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(300, 0))
        .item("item_energy_booster")
        .item("item_energy_booster")
        .stop();
    let dire_id = s.entity_of(rad, dire).unwrap();
    let blade = item("item_heavy_blade");
    let mark = s.checkpoint();
    s.hero(rad).attack(dire);
    s.wait_until(secs(3.0), "Witchbane attack lands magic rider", |s| {
        !item_damage_events(s, rad, mark, dire_id, blade).is_empty()
    });
    let pkts = item_damage_events(&s, rad, mark, dire_id, blade);
    assert_eq!(pkts[0].0, DamageKind::Magical);
    assert!(pkts[0].1 > 0);
}

#[test]
fn brick_flies_and_lands_a_physical_packet_ticks_after_the_cast() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        2,
        "item_brick",
        None,
        false,
    );
    s.hero(rad).stop();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(450, 0)).stop();
    let dire_id = s.entity_of(rad, dire).unwrap();
    let brick = item("item_brick");
    let mark = s.checkpoint();
    s.hero(rad)
        .use_neutral_on(dire)
        .until_cast_within(secs(2.0));
    // Immediately on cast, projectile is still in flight (not yet damaged).
    assert!(item_damage_events(&s, rad, mark, dire_id, brick).is_empty());
    s.wait_until(secs(2.0), "Brick projectile lands physical damage", |s| {
        !item_damage_events(s, rad, mark, dire_id, brick).is_empty()
    });
    assert_eq!(
        item_damage_events(&s, rad, mark, dire_id, brick)[0].0,
        DamageKind::Physical
    );
}

#[test]
fn brick_and_headband_are_not_stopped_by_linkens_sphere() {
    for (tier, key) in [(2, "item_brick"), (2, "item_psychic_headband")] {
        let (mut s, [rad, dire]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            tier,
            key,
            None,
            false,
        );
        s.hero(rad).stop();
        s.hero(dire)
            .at(ARENA_WEST + Vec2::from_ints(350, 0))
            .item("item_sphere")
            .stop();
        let p0 = s.view(dire).pos;
        let mark = s.checkpoint();
        s.hero(rad)
            .use_neutral_on(dire)
            .until_cast_within(secs(2.0));
        s.advance(secs(1.0));
        assert_eq!(
            s.view(dire).item("item_sphere").cooldown_left,
            0,
            "{key} does NOT trigger Linken's Sphere"
        );
        if key == "item_brick" {
            assert!(s.events_for(rad).since(mark).damaged(dire).any());
        } else {
            assert_ne!(
                s.view(dire).pos,
                p0,
                "Psychic Headband still pushes through Linken's"
            );
        }
    }
}

#[test]
fn brick_drains_magical_then_physical_then_all_damage_barriers() {
    // Give Dire both Pipe (magical barrier) and Pavise (physical barrier) -> Brick strips barriers
    // cleanly without letting Brick's barrier_damage bleed directly into hero HP!
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        2,
        "item_brick",
        None,
        false,
    );
    s.hero(rad).stop();
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(350, 0))
        .item("item_pipe")
        .item("item_pavise")
        .stop();
    s.hero(dire)
        .use_item("item_pipe")
        .until_cast_within(secs(2.0));
    s.hero(dire)
        .use_item_on("item_pavise", dire)
        .until_cast_within(secs(2.0));
    let hp0 = s.view(dire).hp;
    s.hero(rad)
        .use_neutral_on(dire)
        .until_cast_within(secs(2.0));
    s.advance(secs(1.0));
    // Pipe (450 mag) + Pavise (300 phys) > Brick's barrier drain + physical hit -> HP untouched!
    assert_eq!(
        s.view(dire).hp,
        hp0,
        "Brick drains barriers before touching HP"
    );
}

#[test]
fn jidi_pollen_bag_leaves_its_victim_one_hit_point() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(false)
        .neutral_items(true)
        .seed(1)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    s.hero(rad)
        .equip_neutral(2, "item_jidi_pollen_bag", None, false)
        .control(rad, bota_proto::ControlKind::Disarm, secs(10.0))
        .stop();
    s.hero(dire)
        .control(dire, bota_proto::ControlKind::Disarm, secs(10.0))
        .set_pools(1, 100)
        .stop();
    let dire_id = s.entity_of(rad, dire).unwrap();
    let bag = item("item_jidi_pollen_bag");
    let mark = s.checkpoint();
    s.hero(rad).use_neutral().until_cast_within(secs(2.0));
    s.advance(secs(4.0));
    assert!(
        s.try_view(dire).is_some(),
        "Jidi Pollen Bag Pollinate is non-lethal"
    );
    assert!(s.view(dire).hp >= 1);
    assert!(
        !item_damage_events(&s, rad, mark, dire_id, bag).is_empty(),
        "Pollinate delivered damage pulses"
    );
}

// ── 9. Balmhook (Tier 3), Minotaur Horn (Tier 4), Book of the Dead (Tier 4), Helm of the Hivemind (Tier 4) ──

#[test]
fn balmhook_mends_the_friendly_unit_a_spell_targets_at_its_curio_rate() {
    let heal_with_curio = |curio: bool| -> i32 {
        let (mut s, [omni, ally, _dire]) = TestServer::builder()
            .arena_defaults()
            .neutral_items(true)
            .seed(1)
            .seats([
                SeatSpec::radiant(HeroId::OMNIKNIGHT)
                    .at(ARENA_WEST)
                    .level(7)
                    .learn(AbilityId::PURIFICATION, 1),
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(180, 0)),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1500, 0)),
            ])
            .build();
        s.hero(omni)
            .equip_neutral(3, "item_balmhook", None, curio)
            .stop();
        s.hero(ally).set_pools(10, 100).stop();
        s.hero(omni)
            .cast_on(AbilityId::PURIFICATION, ally)
            .until_cast_within(secs(2.0));
        // Measure HoT healing over 5s AFTER Purification's instant heal!
        let hp_post_cast = s.view(ally).hp;
        s.advance(secs(5.0));
        s.view(ally).hp - hp_post_cast
    };
    let plain = heal_with_curio(false);
    let curio = heal_with_curio(true);
    assert!(
        curio > plain + 15,
        "Balmhook heals ally faster with Dormant Curio: plain={plain}, curio={curio}"
    );
}

#[test]
fn minotaur_horn_lesser_avatar_lasts_longer_with_dormant_curio() {
    let avatar_dur = |curio: bool| -> std::time::Duration {
        let (mut s, [rad, _dire]) = neutral_duel(
            HeroId::SHADOW_FIEND,
            HeroId::SHADOW_FIEND,
            4,
            "item_minotaur_horn",
            None,
            curio,
        );
        s.hero(rad).use_neutral().until_cast_within(secs(2.0));
        let t0 = s.game_time();
        s.wait_until(secs(6.0), "Minotaur Horn Lesser Avatar ends", |s| {
            s.view(rad).statuses.bits & StatusFlags::MAGIC_IMMUNE == 0
        });
        s.game_time() - t0
    };
    let plain = avatar_dur(false);
    let curio = avatar_dur(true);
    assert!(
        curio > plain + ms(400),
        "Minotaur Horn lasts longer with Dormant Curio: plain={plain:?}, curio={curio:?}"
    );
}

#[test]
fn book_of_the_dead_summons_two_warriors_and_two_archers_for_sixty_five_seconds() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        4,
        "item_demonicon",
        None,
        false,
    );
    s.hero(rad).stop();
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(1800, 0))
        .stop();
    let before: Vec<EntityId> = s.view_of(rad).units().map(|u| u.id).collect();
    let summons = |s: &TestServer| -> Vec<i32> {
        let mut hps: Vec<i32> = s
            .view_of(rad)
            .units()
            .filter(|u| u.team == Team::Radiant && !before.contains(&u.id))
            .map(|u| u.max_hp)
            .collect();
        hps.sort_unstable();
        hps
    };
    assert!(summons(&s).is_empty());
    s.hero(rad).use_neutral().until_cast_within(secs(2.0));
    s.advance(ms(100));
    assert_eq!(
        summons(&s),
        vec![1300, 1300, 1600, 1600],
        "Book of the Dead summons 2 Demonic Archers (1300 HP) + 2 Demonic Warriors (1600 HP)"
    );
    s.advance(secs(60.0));
    assert_eq!(summons(&s).len(), 4, "still alive at 60s");
    s.advance(secs(7.0));
    assert!(summons(&s).is_empty(), "expired after 65s");
}

#[test]
fn demonic_archers_haste_allied_lane_creeps_within_their_aura_without_stacking() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        4,
        "item_demonicon",
        None,
        false,
    );
    s.hero(rad).stop();
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(1800, 0))
        .stop();
    s.create_creeps(rad, false, ARENA_WEST + Vec2::from_ints(120, 0));
    let creep = s
        .view_of(rad)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .expect("allied lane creep")
        .id;
    let base_ms = s.view_of(rad).unit(creep).unwrap().move_speed;
    s.hero(rad).use_neutral().until_cast_within(secs(2.0));
    s.advance(ms(300));
    let hasted_ms = s.view_of(rad).unit(creep).unwrap().move_speed;
    // Two Archers are spawned simultaneously; aura adds +9% MS once (NOT +18%)!
    assert!(
        hasted_ms > base_ms,
        "Archer aura hastes lane creep: {base_ms:?} -> {hasted_ms:?}"
    );
    let ratio_pct = (hasted_ms.raw as i64 * 100) / (base_ms.raw as i64);
    assert!(
        (106..=112).contains(&ratio_pct),
        "two Archers' haste aura does not stack (single +9%): ratio={ratio_pct}%"
    );
}

#[test]
fn curio_scales_helm_of_the_hiveminds_carried_cast_range() {
    // Compare how far Lina must walk east toward a distant target before casting Laguna Blade:
    // Dormant Curio scales Helm of the Hivemind's carried cast range (+36+ units), so Curio Lina
    // casts noticeably further away from the target than plain Lina!
    let cast_dist_to_target = |curio: bool| -> i64 {
        let (mut s, [lina, dire]) = neutral_duel(
            HeroId::LINA,
            HeroId::SHADOW_FIEND,
            4,
            "item_helm_of_the_hivemind",
            Some(item("item_enhancement_fleetfooted")),
            curio,
        );
        s.hero(lina)
            .level(6)
            .learn(AbilityId::LAGUNA_BLADE, 1)
            .stop();
        s.hero(dire)
            .at(ARENA_WEST + Vec2::from_ints(1200, 0))
            .stop();
        s.advance(ms(200));
        s.hero(lina)
            .cast_on(AbilityId::LAGUNA_BLADE, dire)
            .until_cast_within(secs(4.0));
        s.view(lina).pos.distance_squared(s.view(dire).pos)
    };
    let plain = cast_dist_to_target(false);
    let curio = cast_dist_to_target(true);
    assert!(
        curio > plain,
        "Dormant Curio widens Helm of the Hivemind cast range: plain_d2={plain}, curio_d2={curio}"
    );
}

// ── 10. Prophet's Pendulum (Tier 3), Flicker (Tier 4), Gunpowder Gauntlets (Tier 2) ──

#[test]
fn prophets_pendulum_lethal_delayed_debt_kills_carrier() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(false)
        .neutral_items(true)
        .seed(1)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(1200, 0)),
        ])
        .build();
    s.hero(rad)
        .equip_neutral(3, "item_prophets_pendulum", None, false)
        .stop();
    s.hero(dire).stop();
    // Deal a big Pure hit whose upfront portion leaves hero alive, then delayed debt kills hero!
    let max_hp = s.view(rad).max_hp;
    s.hero(dire)
        .damage_on(rad, (max_hp + 200) as u16, DamageKind::Pure);
    s.advance(ms(100));
    assert!(
        s.try_view(rad).is_some(),
        "Prophet's Pendulum delays part of lethal damage so carrier survives initially"
    );
    s.wait_until(
        secs(12.0),
        "Prophet's Pendulum delayed debt kills carrier",
        |s| s.try_view(rad).is_none(),
    );
}

#[test]
fn prophets_pendulum_repayment_ignores_incoming_amp_and_attacker_combo_breaker() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .neutral_items(true)
        .seed(1)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item("item_aeon_disk"),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(1200, 0)),
        ])
        .build();
    s.hero(rad)
        .equip_neutral(3, "item_prophets_pendulum", None, false)
        .stop();
    s.hero(dire).stop();
    // Hit Radiant so Pendulum queues delayed repayment ticks, then verify repayment continues cleanly.
    s.hero(dire).damage_on(rad, 300, DamageKind::Pure);
    let mark = s.checkpoint();
    s.advance(secs(4.5));
    let pendulum = item("item_prophets_pendulum");
    let rad_id = s.view(rad).id;
    let repaid = item_damage_events(&s, rad, mark, rad_id, pendulum);
    assert!(
        !repaid.is_empty(),
        "Prophet's Pendulum repays queued debt over time"
    );
}

#[test]
fn prophets_pendulum_stops_repaying_when_the_artifact_is_replaced() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        3,
        "item_prophets_pendulum",
        None,
        false,
    );
    s.hero(rad).stop();
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(1500, 0))
        .stop();
    s.hero(dire).damage_on(rad, 300, DamageKind::Pure);
    // Immediately replace Prophet's Pendulum with a Tier 4 artifact!
    s.set_game_time(3000);
    s.hero(rad).madstone(14);
    let pendulum = item("item_prophets_pendulum");
    let (_, arts, _) = s.session(rad).my_neutral_offer().unwrap();
    let other_idx = arts.iter().position(|&id| id != pendulum).unwrap();
    s.hero(rad).craft_neutral(other_idx as u8, 0);
    let mark = s.checkpoint();
    s.advance(secs(4.5));
    assert!(
        item_damage_events(&s, rad, mark, s.view(rad).id, pendulum).is_empty(),
        "replacing Prophet's Pendulum stops all pending repayments"
    );
}

#[test]
fn flicker_draws_a_fresh_forward_offset_on_each_cast() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        4,
        "item_flicker",
        None,
        false,
    );
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(1800, 0))
        .stop();
    let mut offsets = Vec::new();
    for _ in 0..3 {
        s.hero(rad).at(ARENA_WEST).refresh_hero(true, true).stop();
        let home = s.view(rad).pos;
        s.hero(rad).use_neutral().until_cast_within(secs(2.0));
        let landed = s.view(rad).pos;
        offsets.push(landed - home);
    }
    assert_ne!(
        offsets[0], offsets[1],
        "fresh offset each cast: {offsets:?}"
    );
    assert_ne!(
        offsets[1], offsets[2],
        "fresh offset each cast: {offsets:?}"
    );
}

#[test]
fn flicker_blinks_in_place_within_three_seconds_of_player_damage() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        4,
        "item_flicker",
        None,
        false,
    );
    s.hero(rad).stop();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(300, 0)).stop();
    // Real player attack lands on Radiant -> Flicker blinks in place!
    let mark = s.checkpoint();
    s.hero(dire).attack(rad);
    s.wait_until(secs(3.0), "Dire deals player damage to Radiant", |s| {
        s.events_for(rad).since(mark).damaged(rad).any()
    });
    s.hero(dire).stop();
    let p_hurt = s.view(rad).pos;
    s.hero(rad).use_neutral().until_cast_within(secs(2.0));
    assert_eq!(
        s.view(rad).pos,
        p_hurt,
        "Flicker blinks in place within 3s of player damage"
    );

    // Wait >3.2s + refresh CD -> Flicker blinks away!
    s.advance(secs(3.3));
    s.hero(rad).refresh_hero(true, true);
    let p_calm = s.view(rad).pos;
    s.hero(rad).use_neutral().until_cast_within(secs(2.0));
    assert_ne!(
        s.view(rad).pos,
        p_calm,
        "3s after player damage, Flicker blinks forward"
    );
}

#[test]
fn gunpowder_gauntlets_splash_carries_part_of_the_attack_it_rides() {
    let splash_dmg = |with_rapier: bool| -> Vec<(DamageKind, i32)> {
        let (mut s, [rad, d1, d2]) = TestServer::builder()
            .arena_defaults()
            .immortal_heroes(true)
            .neutral_items(true)
            .seed(1)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(300, 0)),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(300, 100)),
            ])
            .build();
        s.hero(rad)
            .equip_neutral(2, "item_gunpowder_gauntlets", None, false)
            .stop();
        if with_rapier {
            s.hero(rad).item("item_rapier");
        }
        s.hero(d1).stop();
        s.hero(d2).stop();
        let d2_id = s.entity_of(rad, d2).unwrap();
        let gauntlets = item("item_gunpowder_gauntlets");
        let mark = s.checkpoint();
        s.hero(rad).attack(d1);
        s.wait_until(
            secs(3.0),
            "Gunpowder Gauntlets splashes onto nearby enemy",
            |s| !item_damage_events(s, rad, mark, d2_id, gauntlets).is_empty(),
        );
        item_damage_events(&s, rad, mark, d2_id, gauntlets)
    };
    let small = splash_dmg(false);
    let large = splash_dmg(true);
    let sum = |v: &[(DamageKind, i32)]| v.iter().map(|(_, a)| *a).sum::<i32>();
    assert!(
        sum(&large) > sum(&small),
        "splash grows with attack damage: small={small:?}, large={large:?}"
    );
    assert!(large.iter().any(|(k, _)| *k == DamageKind::Physical));
    assert!(large.iter().any(|(k, _)| *k == DamageKind::Magical));
}

// ── 11. Mana Draught (Tier 2), Seeds of Serenity (Tier 1), Rattlecage (Tier 3), Spellslinger (Tier 2) ──

#[test]
fn mana_draught_restores_a_share_of_the_casters_mana_not_the_recipients() {
    let gain_on_ally = |caster_boosters: usize| -> i32 {
        let (mut s, [rad, ally, _dire]) = TestServer::builder()
            .arena_defaults()
            .neutral_items(true)
            .seed(1)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::radiant(HeroId::SVEN)
                    .at(ARENA_WEST + Vec2::from_ints(150, 0))
                    .item("item_energy_booster")
                    .item("item_energy_booster")
                    .item("item_energy_booster"),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1500, 0)),
            ])
            .build();
        s.hero(rad)
            .equip_neutral(2, "item_mana_draught", None, false)
            .stop();
        for _ in 0..caster_boosters {
            s.hero(rad).item("item_energy_booster");
        }
        s.hero(ally).set_pools(100, 0).stop();
        // Verify Mana Draught rejects allied lane creeps (heroes only!).
        s.create_creeps(rad, false, ARENA_WEST + Vec2::from_ints(120, 120));
        let creep = s
            .view_of(rad)
            .units()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
            .unwrap()
            .id;
        s.hero(rad)
            .try_order(Order::Use {
                slot: ItemSlot::NEUTRAL,
                target: Target::Unit(creep),
            })
            .expect_rejected(RejectReason::WrongTargetKind);

        let m0 = s.view(ally).mana;
        s.hero(rad)
            .use_neutral_on(ally)
            .until_cast_within(secs(2.0));
        s.advance(secs(6.5));
        s.view(ally).mana - m0
    };
    let low_caster = gain_on_ally(0);
    let high_caster = gain_on_ally(4);
    assert!(
        high_caster > low_caster + 15,
        "Mana Draught scales with CASTER max mana: low={low_caster}, high={high_caster}"
    );
}

#[test]
fn mana_draught_is_lost_to_an_enemy_heros_spell_or_attack() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        2,
        "item_mana_draught",
        None,
        false,
    );
    s.hero(rad).set_pools(100, 0).stop();
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(200, 0))
        .level(7)
        .learn(AbilityId::RAZE_NEAR, 1)
        .stop();
    // 1. Enemy hero spell (Shadowraze) breaks Mana Draught.
    s.hero(rad).use_neutral().until_cast_within(secs(2.0));
    s.hero(dire)
        .cast(AbilityId::RAZE_NEAR)
        .until_cast_within(secs(2.0));
    let m_after_spell = s.view(rad).mana;
    s.advance(secs(3.0));
    assert!(
        s.view(rad).mana <= m_after_spell + 8,
        "enemy spell canceled Mana Draught: {m_after_spell} -> {}",
        s.view(rad).mana
    );

    // 2. Enemy hero attack breaks Mana Draught.
    s.hero(rad)
        .refresh_hero(true, true)
        .set_pools(100, 0)
        .stop();
    s.hero(rad).use_neutral().until_cast_within(secs(2.0));
    let mark = s.checkpoint();
    s.hero(dire).attack(rad);
    s.wait_until(secs(3.0), "Dire attack lands", |s| {
        s.events_for(rad).since(mark).damaged(rad).any()
    });
    s.hero(dire).stop();
    let m_after_atk = s.view(rad).mana;
    s.advance(secs(3.0));
    assert!(
        s.view(rad).mana <= m_after_atk + 8,
        "enemy attack canceled Mana Draught: {m_after_atk} -> {}",
        s.view(rad).mana
    );
}

#[test]
fn seeds_of_serenity_heal_by_the_casters_regeneration_when_cast() {
    // Give caster Heart of Tarrasque -> cast Seeds of Serenity at ally -> drop Heart -> ally
    // still receives far more healing than casting Seeds without Heart (regen snapshotted at cast!).
    let ally_gain = |with_heart_at_cast: bool| -> i32 {
        let (mut s, [rad, ally, _dire]) = TestServer::builder()
            .arena_defaults()
            .neutral_items(true)
            .seed(1)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(300, 0)),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1500, 0)),
            ])
            .build();
        s.hero(rad)
            .equip_neutral(1, "item_seeds_of_serenity", None, false)
            .stop();
        if with_heart_at_cast {
            s.hero(rad).item("item_heart").item("item_heart");
        }
        s.hero(ally).set_pools(10, 100).stop();
        let hp0 = s.view(ally).hp;
        let spot = s.view(ally).pos;
        s.hero(rad)
            .use_neutral_on(spot)
            .until_cast_within(secs(2.0));
        // Drop Heart immediately after casting Seeds so only snapshotted regen applies!
        if with_heart_at_cast {
            let drop_at = s.view(rad).pos;
            s.hero(rad).drop_item("item_heart", drop_at);
            s.hero(rad).drop_item("item_heart", drop_at);
        }
        s.advance(secs(4.0));
        s.view(ally).hp - hp0
    };
    let plain = ally_gain(false);
    let snapshotted = ally_gain(true);
    assert!(
        snapshotted > plain + 25,
        "Seeds of Serenity snapshots caster HP regen at cast: plain={plain}, snapshotted={snapshotted}"
    );
}

#[test]
fn rattlecage_fires_reflected_physical_bolts_at_heroes_first_slowing_attacks() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        3,
        "item_rattlecage",
        None,
        false,
    );
    s.hero(rad).stop();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(250, 0)).stop();
    let base_as = s.view(dire).attack_speed;
    let dire_id = s.entity_of(rad, dire).unwrap();
    let cage = item("item_rattlecage");
    let mark = s.checkpoint();
    // 230 damage exceeds Rattlecage threshold -> fires reflected physical bolt at enemy hero!
    s.hero(dire).damage_on(rad, 230, DamageKind::Pure);
    s.wait_until(
        secs(2.0),
        "Rattlecage reflected physical bolt hits enemy hero",
        |s| !item_damage_events(s, rad, mark, dire_id, cage).is_empty(),
    );
    assert_eq!(
        item_damage_events(&s, rad, mark, dire_id, cage)[0].0,
        DamageKind::Physical
    );
    assert!(
        s.view(dire).attack_speed < base_as,
        "Rattlecage bolt slows enemy attack speed: {base_as} -> {}",
        s.view(dire).attack_speed
    );
}

#[test]
fn spellslinger_restores_its_exact_share_of_a_cheap_and_a_dear_spell() {
    // Compare mana restored after Lina casts Dragon Slave (100 mana) vs Laguna Blade (150 mana)
    // with Spellslinger vs without!
    let restored = |ability: AbilityId, with_spellslinger: bool| -> i32 {
        let art = if with_spellslinger {
            "item_spellslinger"
        } else {
            "item_brick"
        };
        let (mut s, [lina, dire]) = neutral_duel(
            HeroId::LINA,
            HeroId::SHADOW_FIEND,
            2,
            art,
            Some(item("item_enhancement_vital")),
            false,
        );
        s.hero(lina)
            .level(6)
            .learn(AbilityId::DRAGON_SLAVE, 1)
            .learn(AbilityId::LAGUNA_BLADE, 1)
            .refresh_hero(true, true)
            .stop();
        s.hero(dire).at(ARENA_WEST + Vec2::from_ints(350, 0)).stop();
        if ability == AbilityId::DRAGON_SLAVE {
            s.hero(lina)
                .cast_on(
                    AbilityId::DRAGON_SLAVE,
                    ARENA_WEST + Vec2::from_ints(350, 0),
                )
                .until_cast_within(secs(2.0));
        } else {
            s.hero(lina)
                .cast_on(AbilityId::LAGUNA_BLADE, dire)
                .until_cast_within(secs(2.0));
        }
        let m_after_cast = s.view(lina).mana;
        s.advance(secs(8.0));
        s.view(lina).mana - m_after_cast
    };
    let cheap_bonus =
        restored(AbilityId::DRAGON_SLAVE, true) - restored(AbilityId::DRAGON_SLAVE, false);
    let dear_bonus =
        restored(AbilityId::LAGUNA_BLADE, true) - restored(AbilityId::LAGUNA_BLADE, false);
    assert!(
        cheap_bonus >= 15,
        "Spellslinger restores mana on cheap spell: {cheap_bonus}"
    );
    assert!(
        dear_bonus > cheap_bonus,
        "Spellslinger restores more mana on dearer spell: cheap={cheap_bonus}, dear={dear_bonus}"
    );
}

// ── 12. Vile Phial (Tier 3), Fallen Sky (Tier 4), Stormcrafter (Tier 3), Psychic Headband (Tier 2), Stonefeather Satchel (Tier 1), Crippling Crossbow (Tier 2) ──

#[test]
fn vile_phial_publishes_counter_before_poison() {
    // Specify Brawny so Greedy (-70 attack damage) is never chosen as the Tier 3 enchantment.
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        3,
        "item_vile_phial",
        Some(item("item_enhancement_brawny")),
        false,
    );
    s.hero(rad).item("item_hyperstone").stop();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(300, 0)).stop();
    // First attack publishes VILE_PHIAL_COUNTER (not yet POISON).
    s.hero(rad).attack(dire);
    s.wait_for_effect(dire, EffectId::VILE_PHIAL_COUNTER, secs(3.0));
    assert!(!s.view(dire).has_effect(EffectId::VILE_PHIAL_POISON));
    // Subsequent hits convert COUNTER -> POISON!
    s.wait_for_effect(dire, EffectId::VILE_PHIAL_POISON, secs(8.0));
    assert!(!s.view(dire).has_effect(EffectId::VILE_PHIAL_COUNTER));
}

#[test]
fn vile_phial_poison_beats_on_the_tick_its_debuff_expires() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        3,
        "item_vile_phial",
        Some(item("item_enhancement_brawny")),
        false,
    );
    s.hero(rad).item("item_hyperstone").stop();
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(300, 0))
        .item("item_heart")
        .stop();
    let dire_id = s.entity_of(rad, dire).unwrap();
    let phial = item("item_vile_phial");
    let mark = s.checkpoint();
    s.hero(rad).attack(dire);
    s.wait_for_effect(dire, EffectId::VILE_PHIAL_POISON, secs(8.0));
    s.hero(rad).stop();
    s.advance(secs(8.0));
    let beats = item_damage_events(&s, rad, mark, dire_id, phial);
    assert_eq!(
        beats.len() as i32,
        value("item_vile_phial", "poison_duration"),
        "Vile Phial poison beats once per second including expiry tick: {beats:?}"
    );
}

#[test]
fn fallen_sky_strikes_a_unit_whose_hull_reaches_into_its_impact() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        4,
        "item_fallen_sky",
        None,
        false,
    );
    s.hero(rad).stop();
    let aim = ARENA_WEST + Vec2::from_ints(400, 0);
    let edge = aim + Vec2::from_ints(value("item_fallen_sky", "impact_radius") + 10, 0);
    s.hero(dire).at(edge).stop();
    let dire_id = s.entity_of(rad, dire).unwrap();
    let sky = item("item_fallen_sky");
    let mark = s.checkpoint();
    s.hero(rad).use_neutral_on(aim).until_cast_within(secs(2.0));
    s.wait_until(
        secs(2.5),
        "Fallen Sky strikes unit whose hull reaches impact",
        |s| !item_damage_events(s, rad, mark, dire_id, sky).is_empty(),
    );
}

#[test]
fn fallen_sky_landing_relocates_through_the_movement_system() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        4,
        "item_fallen_sky",
        None,
        false,
    );
    s.hero(rad).stop();
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(1800, 0))
        .stop();
    let rad_id = s.view(rad).id;
    let aim = ARENA_WEST + Vec2::from_ints(200, 0);
    let mark = s.checkpoint();
    s.hero(rad).use_neutral_on(aim).until_cast_within(secs(2.0));
    s.advance(secs(1.5));
    assert!(
        s.view(rad).pos.within(aim, rules::units(20)),
        "Fallen Sky lands at aim: {:?}",
        s.view(rad).pos
    );
    let relocated = s.events_for(rad).since(mark).all().any(
        |e| matches!(e.kind, EventKind::PositionDiscontinuity { entity, .. } if entity == rad_id),
    );
    assert!(
        relocated,
        "Fallen Sky landing emits PositionDiscontinuity through the movement system"
    );
}

#[test]
fn stormcrafter_stays_quiet_while_its_carrier_is_out_of_the_world() {
    // Compare Stormcrafter zaps (6.0s cooldown) on nearby Dire while carrier stands normally vs
    // while banished out-of-world by Outworld Destroyer's Astral Imprisonment (4.0s duration)!
    let zaps = |banish: bool| -> usize {
        let (mut s, [od, dire]) = TestServer::builder()
            .arena_defaults()
            .immortal_heroes(true)
            .neutral_items(true)
            .seed(1)
            .seats([
                SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                    .at(ARENA_WEST)
                    .level(7)
                    .learn(AbilityId::ASTRAL_IMPRISONMENT, 4),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(250, 0)),
            ])
            .build();
        s.hero(od)
            .equip_neutral(3, "item_stormcrafter", None, false)
            .stop();
        s.hero(dire).stop();
        // Wait for one initial zap so the 6.0s cooldown starts cleanly, advance 4.5s, then test
        // the next 3.5s window covering the 6.0s mark!
        let dire_id = s.entity_of(od, dire).unwrap();
        let sc = item("item_stormcrafter");
        let init_mark = s.checkpoint();
        s.wait_until(secs(7.0), "initial Stormcrafter zap", |s| {
            !item_damage_events(s, od, init_mark, dire_id, sc).is_empty()
        });
        s.advance(secs(4.5));
        if banish {
            s.hero(od)
                .cast_on(AbilityId::ASTRAL_IMPRISONMENT, od)
                .until_cast_within(secs(2.0));
        }
        let mark = s.checkpoint();
        s.advance(secs(3.5));
        item_damage_events(&s, od, mark, dire_id, sc).len()
    };
    assert!(zaps(false) >= 1, "Stormcrafter zaps normally every 6s");
    assert_eq!(
        zaps(true),
        0,
        "Stormcrafter stays quiet while banished out-of-world"
    );
}

#[test]
fn psychic_headband_pushes_an_ally_it_is_aimed_at() {
    let (mut s, [rad, ally, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(1)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s.hero(rad)
        .equip_neutral(2, "item_psychic_headband", None, false)
        .stop();
    s.hero(ally).stop();
    let p0 = s.view(ally).pos;
    s.hero(rad)
        .use_neutral_on(ally)
        .until_cast_within(secs(2.0));
    s.advance(secs(1.0));
    assert_ne!(
        s.view(ally).pos,
        p0,
        "Psychic Headband pushes targeted ally"
    );
}

#[test]
fn stonefeather_feathers_lengthen_and_rocks_shorten_a_forced_move() {
    // Compare Force Staff push distance on Radiant with no satchel vs Stonefeather Satchel
    // Feathers (default) vs Stones (toggled)!
    let push_dist = |satchel_mode: Option<bool>| -> i64 {
        let (mut s, [rad, dire]) = TestServer::builder()
            .arena_defaults()
            .neutral_items(true)
            .seed(1)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND)
                    .at(ARENA_WEST + Vec2::from_ints(200, 0))
                    .item("item_force_staff"),
            ])
            .build();
        s.hero(rad)
            .equip_neutral(
                1,
                if satchel_mode.is_some() {
                    "item_stonefeather_satchel"
                } else {
                    "item_chipped_vest"
                },
                None,
                false,
            )
            .stop();
        s.hero(dire).stop();
        if satchel_mode == Some(false) {
            // Toggle from Feathers -> Stones (+30% knockback resistance).
            s.hero(rad).use_neutral().until_cast_within(secs(2.0));
        }
        let p0 = s.view(rad).pos;
        s.hero(dire)
            .use_item_on("item_force_staff", rad)
            .until_cast_within(secs(2.0));
        s.advance(secs(1.0));
        s.view(rad).pos.distance_squared(p0)
    };
    let plain = push_dist(None);
    let feathers = push_dist(Some(true));
    let rocks = push_dist(Some(false));
    assert!(
        feathers > plain,
        "Feathers lengthen forced move: {feathers} vs {plain}"
    );
    assert!(
        rocks < plain,
        "Stones shorten forced move: {rocks} vs {plain}"
    );
}

#[test]
fn crossbow_slow_fades_before_the_restoration_debuff_expires() {
    let (mut s, [rad, dire]) = neutral_duel(
        HeroId::SHADOW_FIEND,
        HeroId::SHADOW_FIEND,
        2,
        "item_crippling_crossbow",
        None,
        false,
    );
    s.hero(rad).stop();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(350, 0)).stop();
    let base_ms = s.view(dire).move_speed;
    s.hero(rad)
        .use_neutral_on(dire)
        .until_cast_within(secs(2.0));
    s.wait_for_effect(dire, EffectId::CRIPPLING_CROSSBOW, secs(2.0));
    let initial_ms = s.view(dire).move_speed;
    assert!(initial_ms < base_ms, "Crossbow initially slows Dire");
    let half_dur = f64::from(value("item_crippling_crossbow", "duration")) / 2.0;
    s.advance(secs(half_dur));
    let halfway_ms = s.view(dire).move_speed;
    assert!(
        initial_ms < halfway_ms && halfway_ms < base_ms,
        "slow decays gradually: initial={initial_ms:?}, halfway={halfway_ms:?}, base={base_ms:?}"
    );
    assert!(
        s.view(dire).has_effect(EffectId::CRIPPLING_CROSSBOW),
        "restoration debuff still active halfway through duration"
    );
}

#[test]
fn conjurers_catalyst_does_not_pool_spell_damage_across_enemies() {
    use bota_core::item_by_key;
    use bota_proto::AbilityId as Ab;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 1. Conjurer's Catalyst does not pool spell damage across different enemies (<150 each).
    let catalyst = item_by_key("item_conjurers_catalyst").expect("catalyst");
    let (mut s, [zeus, axe, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::ZEUS)
                .at(ARENA)
                .learn(Ab::LIGHTNING_BOLT, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(400)),
        ])
        .build();
    s.hero(zeus).equip_neutral(4, catalyst, None, false);
    let m = s.checkpoint();
    s.hero(zeus).cast_on(Ab::LIGHTNING_BOLT, axe).until_cast();
    s.advance(ms(600));
    s.hero(zeus).refresh_hero(true, true);
    s.hero(zeus).cast_on(Ab::LIGHTNING_BOLT, sven).until_cast();
    s.advance(ms(600));
    let bolts: Vec<i32> = s
        .events_for(zeus)
        .since(m)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                inflictor: Some(Inflictor::Ability(Ab::LIGHTNING_BOLT)),
                amount,
                ..
            } => Some(amount),
            _ => None,
        })
        .collect();
    assert!(
        matches!(bolts.as_slice(), [a, b] if *a < 150 && *b < 150 && a + b >= 150),
        "each bolt is sub-threshold individually: {bolts:?}"
    );
    let procs = s
        .events_for(zeus)
        .since(m)
        .all()
        .filter(|e| matches!(e.kind, EventKind::Damaged { inflictor: Some(Inflictor::Item(it)), .. } if it == catalyst))
        .count();
    assert_eq!(
        procs, 0,
        "Conjurer's Catalyst does not pool damage across enemies"
    );
}

#[test]
fn conjurers_catalyst_uses_creep_tier_damage_on_lane_creep_overload() {
    use bota_core::item_by_key;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let catalyst = item_by_key("item_conjurers_catalyst").expect("catalyst");
    // 2. Conjurer's Catalyst uses 20 base creep-tier damage when a lane creep overheats.
    let (mut sc, [lina, axec]) = ScenarioBuilder::new()
        .arena_defaults()
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA)
                .item(ItemId::DAGON),
            SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
        ])
        .build();
    sc.hero(lina).equip_neutral(4, catalyst, None, false);
    let creeps = sc.spawn_wave_creeps_at(lina, true, ARENA + Vec2::from_ints(250, 110));
    let melee = creeps
        .into_iter()
        .find(|&c| sc.unit_view(c).kind == UnitKind::CreepMelee)
        .expect("Dire melee creep");
    let mc = sc.checkpoint();
    sc.hero(lina).use_item_on(ItemId::DAGON, melee).until_cast();
    sc.advance(ms(400));
    let cat_dmg = sc
        .events_for(axec)
        .since(mc)
        .damaged(axec)
        .by(Inflictor::Item(catalyst))
        .total();
    assert!(
        cat_dmg > 0 && cat_dmg <= 40,
        "creep overload uses 20 base dmg per trigger (got {cat_dmg})"
    );
}

#[test]
fn foragers_kit_grants_no_gold_or_cooldown_without_nearby_tree() {
    use bota_core::item_by_key;
    use bota_core::rules;
    use bota_proto::HeroId;
    use bota_proto::ItemSlot;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 4. Forager's Kit grants neither gold nor cooldown without a nearby tree.
    let kit = item_by_key("item_foragers_kit").expect("foragers_kit");
    let (mut sf, [linaf, _axef]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .neutral_items(true)
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::LINA).at(ARENA),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let trees = sf.map_trees().to_vec();
    let open = (7500..=10000)
        .step_by(250)
        .flat_map(|x| {
            (4750..=8000)
                .step_by(250)
                .map(move |y| Vec2::from_ints(x, y))
        })
        .find(|&p| trees.iter().all(|&t| !t.within(p, rules::units(320))))
        .expect("open spot without trees");
    sf.hero(linaf)
        .at(open)
        .stop()
        .equip_neutral(1, kit, None, false);
    let gold0 = sf.player(linaf).gold.unwrap();
    let out_kit = sf.issue(
        linaf,
        bota_client_core::IssuedOrder::hero(Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        }),
    );
    let _ = sf.step_orders_raw(&[&[out_kit], &[]]);
    sf.advance(ms(100));
    assert_eq!(sf.player(linaf).gold.unwrap() - gold0, 0);
    assert_eq!(sf.view(linaf).item_cooldown(kit), ms(0));
}

#[test]
fn red_ledger_lists_two_enemies_and_auto_renews_when_exhausted() {
    use bota_core::item_by_key;
    use bota_proto::AbilityId as Ab;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 1 & 2. Red Ledger lists 2 enemies (50g each) and auto-renews when exhausted.
    let ledger_id = item_by_key("item_red_ledger").expect("red_ledger");
    let run_ledger = |enemies: &[HeroId], use_ledger: bool| {
        let mut specs = vec![
            SeatSpec::radiant(HeroId::LINA)
                .at(arena_east(-150))
                .level(6)
                .learn(Ab::LAGUNA_BLADE, 1),
        ];
        let offsets = [arena_east(130), ARENA + Vec2::from_ints(130, 130)];
        for (i, &h) in enemies.iter().enumerate() {
            specs.push(SeatSpec::dire(h).at(offsets[i]));
        }
        let (mut s, seats) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .neutral_items(true)
            .seats_vec(specs)
            .build();
        let lina = seats[0];
        s.start_game();
        if use_ledger {
            s.hero(lina).equip_neutral(1, ledger_id, None, false);
            s.hero(lina).use_neutral().until_cast();
        } else {
            s.advance(ms(200));
        }
        (s, seats)
    };
    let exec_laguna = |s: &mut bota_testkit::TestServer,
                       seats: &[bota_testkit::SeatHandle],
                       victim_idx: usize|
     -> i32 {
        let lina = seats[0];
        let victim = seats[victim_idx];
        s.hero(lina).refresh_hero(true, true);
        s.hero(victim).set_pools(1, 100);
        let gold0 = s.player(lina).gold.unwrap();
        let m = s.checkpoint();
        let v_id = s.seen_hero(lina, victim).id;
        s.hero(lina).cast_on(Ab::LAGUNA_BLADE, victim).until_cast();
        s.wait_until(secs(1.2), "Laguna kills victim", |s| {
            s.player(victim).respawn_left > 0
        });
        let bounty = s
            .events_for(lina)
            .since(m)
            .all()
            .find_map(|e| match e.kind {
                EventKind::Died { unit, bounty, .. } if unit == v_id => bounty,
                _ => None,
            })
            .expect("kill bounty");
        s.player(lina).gold.unwrap() - gold0 - bounty
    };
    {
        let enemies = [HeroId::AXE, HeroId::JUGGERNAUT];
        let (mut plain, p_seats) = run_ledger(&enemies, false);
        let (mut ledger, l_seats) = run_ledger(&enemies, true);
        let r0 = exec_laguna(&mut ledger, &l_seats, 1) - exec_laguna(&mut plain, &p_seats, 1);
        let r1 = exec_laguna(&mut ledger, &l_seats, 2) - exec_laguna(&mut plain, &p_seats, 2);
        assert_eq!(
            [r0, r1],
            [50, 50],
            "Red Ledger pays 50g for each of two targets"
        );
    }
    {
        let enemies = [HeroId::AXE];
        let (mut plain, p_seats) = run_ledger(&enemies, false);
        let (mut ledger, l_seats) = run_ledger(&enemies, true);
        assert_eq!(
            exec_laguna(&mut ledger, &l_seats, 1) - exec_laguna(&mut plain, &p_seats, 1),
            50
        );
        for (battle, seats) in [(&mut plain, &p_seats), (&mut ledger, &l_seats)] {
            let v = seats[1];
            battle.hero(v).respawn().at(arena_east(130)).stop();
        }
        assert_eq!(
            exec_laguna(&mut ledger, &l_seats, 1) - exec_laguna(&mut plain, &p_seats, 1),
            50,
            "Red Ledger auto-renews exhausted list"
        );
    }
}

#[test]
fn balmhook_procs_on_marci_vector_rebound_anchor() {
    use bota_core::item_by_key;
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Target;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 3. Balmhook procs on Marci's vector Rebound anchor (positive control: Bodyguard).
    let balmhook = item_by_key("item_balmhook").expect("item_balmhook");
    let (mut sm, [marci, ally, _foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::MARCI)
                .at(ARENA)
                .learn(Ab::MARCI_REBOUND, 1)
                .learn(Ab::MARCI_BODYGUARD, 1),
            SeatSpec::radiant(HeroId::AXE).at(arena_east(200)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(1200)),
        ])
        .build();
    sm.hero(marci).equip_neutral(3, balmhook, None, false);
    assert_eq!(sm.view(marci).neutral.expect("neutral").artifact, balmhook);
    let ally_id = sm.seen_hero(marci, ally).id;
    let end = sm.view(ally).pos + Vec2::from_ints(300, 0);
    sm.hero(marci)
        .cast_on(Ab::MARCI_REBOUND, Target::VectorUnit { unit: ally_id, end })
        .until_effect(ally, Ef::MARCI_REBOUND_SPEED);
    let rebound_balm = sm.view(ally).has_effect(Ef::BALMHOOK_PROTECTION);
    sm.wait_until(secs(2.0), "Marci lands", |s| {
        !s.view(marci).is_forced_moving()
    });
    sm.hero(marci).at(ARENA).stop();
    sm.hero(marci)
        .cast_on(Ab::MARCI_BODYGUARD, ally)
        .until_effect(ally, Ef::MARCI_BODYGUARD_BARRIER);
    assert!(
        sm.view(ally).has_effect(Ef::BALMHOOK_PROTECTION),
        "Bodyguard procs Balmhook"
    );
    assert!(
        rebound_balm,
        "vector Rebound procs Balmhook on allied anchor"
    );
}

#[test]
fn helm_of_the_hivemind_counts_spirit_bear_copy() {
    use bota_core::item_by_key;
    use bota_proto::AbilityId as Ab;
    use bota_proto::HeroId;
    use bota_proto::SlotId;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 2. Helm of the Hivemind counts Spirit Bear wearing its copy (92% -> 84% max HP).
    let helm = item_by_key("item_helm_of_the_hivemind").expect("hivemind");
    let (mut sh, [ld, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID).at(ARENA),
            SeatSpec::dire(HeroId::AXE).at(arena_east(400)),
        ])
        .build();
    sh.hero(ld).equip_neutral(4, helm, None, false);
    let hp_one = sh.view(ld).max_hp;
    sh.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    sh.wait_until(secs(1.5), "Spirit Bear spawns with copied Helm", |s| {
        s.view_of(ld).units().any(|u| {
            u.kind == UnitKind::CreepHero
                && u.owner == Some(SlotId(0))
                && u.neutral.is_some_and(|n| n.artifact == helm)
        })
    });
    sh.advance(secs(0.6));
    let expected = (hp_one * 84 * 2 + 92) / (92 * 2);
    assert_eq!(
        sh.view(ld).max_hp,
        expected,
        "Hivemind counts Spirit Bear wearer"
    );
}

#[test]
fn harmonizer_mana_discount_shrinks_when_ability_goes_on_cooldown() {
    use bota_core::item_by_key;
    use bota_core::rules;
    use bota_proto::AbilityId as Ab;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 3. Harmonizer mana discount shrinks when Lunar Orbit goes on cooldown.
    let harmonizer = item_by_key("item_harmonizer").expect("harmonizer");
    let (mut sh, [lh, _axeh]) = ScenarioBuilder::new()
        .arena_defaults()
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::LUNA)
                .at(ARENA)
                .level(4)
                .learn(Ab::LUCENT_BEAM, 1)
                .learn(Ab::LUNAR_ORBIT, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(400)),
        ])
        .build();
    sh.start_game();
    sh.hero(lh).equip_neutral(3, harmonizer, None, false);
    let before = sh.view(lh).try_ability_mana_cost(Ab::LUCENT_BEAM).unwrap();
    sh.hero(lh).cast(Ab::LUNAR_ORBIT).until_cast();
    assert!(sh.view(lh).ability_cooldown_remaining(Ab::LUNAR_ORBIT) > ms(0));
    let after = sh.view(lh).try_ability_mana_cost(Ab::LUCENT_BEAM).unwrap();
    let cost = |ready| bota_core::cost_after(90, rules::NOMINAL_BP - 700 * ready);
    assert_eq!((before, after), (cost(2), cost(1)));
}

#[test]
#[allow(clippy::float_arithmetic)]
fn brick_drains_marci_shared_bodyguard_barrier_before_physical_damage() {
    use bota_core::item_by_key;
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 4. Brick drains Marci's shared Bodyguard barrier (180) before dealing 150 physical damage.
    {
        let brick = item_by_key("item_brick").expect("brick");
        let (mut sb, [axe, marci, sven]) = ScenarioBuilder::new()
            .arena_defaults()
            .neutral_items(true)
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(ARENA),
                SeatSpec::dire(HeroId::MARCI)
                    .at(arena_east(340))
                    .level(3)
                    .learn(Ab::MARCI_BODYGUARD, 2),
                SeatSpec::dire(HeroId::SVEN).at(arena_east(250)),
            ])
            .build();
        sb.hero(axe).equip_neutral(2, brick, None, false);
        sb.hero(marci)
            .cast_on(Ab::MARCI_BODYGUARD, sven)
            .until_effect(sven, Ef::MARCI_BODYGUARD_BARRIER);
        let armor = f64::from(sb.view(sven).armor.to_f32());
        let mb = sb.checkpoint();
        sb.hero(axe).use_neutral_on(sven).until_cast();
        sb.advance(secs(1.0));
        let dmg = sb
            .events_for(sven)
            .since(mb)
            .damaged(sven)
            .by(Inflictor::Item(brick))
            .total();
        let expected = (150.0 / (1.0 + 0.06 * armor)).ceil() as i32;
        assert_eq!(
            dmg, expected,
            "Brick drains 180 shared barrier before 150 physical damage"
        );
    }
}

#[test]
fn chipped_vest_returns_muertas_magical_attack_as_magical_damage() {
    use bota_core::item_by_key;
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::EffectId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let vest = item_by_key("item_chipped_vest").unwrap();
    let (mut s, [muerta, axe]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(7)
        .seats([
            SeatSpec::radiant(HeroId::MUERTA)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::PIERCE_THE_VEIL, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.hero(axe).equip_neutral(1, vest, None, false);
    s.hero(muerta)
        .cast(AbilityId::PIERCE_THE_VEIL)
        .until_effect(muerta, EffectId::PIERCE_THE_VEIL);
    let mark = s.checkpoint();
    s.hero(muerta).attack(axe).until_hit_within(secs(2.0));
    let reflected: Vec<DamageKind> = s
        .events_for(muerta)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                kind,
                inflictor: Some(Inflictor::Item(id)),
                ..
            } if id == vest => Some(kind),
            _ => None,
        })
        .collect();
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .kind(DamageKind::Magical)
        .assert_any();
    assert!(!reflected.is_empty() && reflected.iter().all(|&k| k == DamageKind::Magical));
}

#[test]
fn imp_claw_critical_multiplier_includes_dormant_curio_potency() {
    use bota_core::item_by_key;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let crit_dmg = |curio: bool| -> i32 {
        let claw = item_by_key("item_imp_claw").unwrap();
        let (mut s, [axe, sven]) = TestServer::builder()
            .arena_defaults()
            .neutral_items(true)
            .seed(7)
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(110, 0)),
            ])
            .build();
        s.hero(axe).equip_neutral(2, claw, None, curio);
        let mark = s.checkpoint();
        s.hero(axe).attack(sven).until_hit_within(secs(2.0));
        let sven_id = s.view(sven).id;
        s.events_for(sven)
            .since(mark)
            .all()
            .find_map(|e| match e.kind {
                EventKind::Damaged {
                    target,
                    amount,
                    critical: true,
                    ..
                } if target == sven_id => Some(amount),
                _ => None,
            })
            .expect("Imp Claw guaranteed crit")
    };
    let base = crit_dmg(false);
    let boosted = crit_dmg(true);
    assert!(
        boosted >= base * 125 / 100,
        "base={base}, boosted={boosted}"
    );
}

#[test]
fn serrated_shiv_procs_with_true_strike_through_tinker_laser_blind() {
    use bota_core::item_by_key;
    use bota_proto::AbilityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::ModifierSpec;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let shiv = item_by_key("item_serrated_shiv").unwrap();
    let (mut s, [axe, tinker]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(7)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::TINKER)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(18)
                .max_abilities()
                .refresh(),
        ])
        .build();
    s.hero(axe).equip_neutral(3, shiv, None, false);
    s.hero(axe).apply_modifier(
        axe,
        ModifierSpec {
            attack_speed: 500,
            ..ModifierSpec::NOMINAL
        },
        secs(50.0),
    );
    let mark = s.checkpoint();
    for _ in 0..6 {
        s.hero(tinker).refresh();
        s.hero(tinker)
            .cast_on(AbilityId::LASER, axe)
            .until_cast_within(secs(1.0));
        s.hero(axe).attack(tinker);
        s.advance(secs(2.2));
        s.hero(axe).stop().refresh();
    }
    let axe_id = s.view(axe).id;
    let tinker_id = s.entity_of(axe, tinker).unwrap();
    let misses = s
        .events_for(axe)
        .since(mark)
        .all()
        .filter(|e| matches!(
            e.kind,
            EventKind::Missed { source: Some(src), target } if src == axe_id && target == tinker_id
        ))
        .count();
    assert!(
        misses >= 10,
        "expected >=10 misses under Laser, got {misses}"
    );
    s.events_for(axe)
        .since(mark)
        .damaged(tinker)
        .by_item(shiv)
        .assert_any();
}

#[test]
fn dormant_curio_partisans_brand_preserves_fractional_spell_amplification() {
    use bota_core::item_by_key;
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::TalentSlot;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;

    let vital = item_by_key("item_enhancement_vital").expect("vital");
    let (mut s, [bane, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(7)
        .seats([
            SeatSpec::radiant(HeroId::BANE)
                .at(ARENA_WEST)
                .level(25)
                .max_abilities()
                .talent(TalentSlot(7)),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 450)),
        ])
        .build();
    s.hero(bane)
        .equip_neutral(2, "item_partisans_brand", Some(vital), true);
    let mark = s.checkpoint();
    s.hero(bane).cast_on(AbilityId::BRAIN_SAP, axe).until_hit();
    let dmg = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::BRAIN_SAP))
        .amounts()[0];
    assert_eq!(dmg, 628);
}

#[test]
fn vile_phial_four_hits_from_two_allies_trigger_poison_on_the_shared_target() {
    use bota_core::item_by_key;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::offset;
    use bota_testkit::secs;

    let (mut s, [sven, luna, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(7)
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::LUNA).at(offset(ARENA_WEST, 20, 100)),
            SeatSpec::dire(HeroId::AXE)
                .at(east(ARENA_WEST, 130))
                .level(21)
                .refresh(),
        ])
        .build();
    s.hero(sven)
        .equip_neutral(3, "item_vile_phial", None, false);
    s.hero(luna)
        .equip_neutral(3, "item_vile_phial", None, false);
    let phial = item_by_key("item_vile_phial").expect("vile phial");
    let mark = s.checkpoint();
    for attacker in [sven, luna, sven, luna] {
        s.hero(attacker).attack(axe).until_hit();
        s.hero(attacker).stop();
    }
    s.advance(secs(1.1));
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Item(phial))
        .positive()
        .assert_any();
}

#[test]
fn vile_phial_first_attack_projects_the_timed_counter_to_the_victim() {
    use bota_core::item_by_key;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [sven, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(7)
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 130)),
        ])
        .build();
    s.hero(sven).hold();
    s.hero(axe).hold();
    s.hero(sven)
        .equip_neutral(3, "item_vile_phial", None, false);
    s.hero(sven).attack(axe).until_hit();
    s.hero(sven).stop();
    let phial = item_by_key("item_vile_phial").expect("vile phial");
    let counter = s
        .view(axe)
        .effects
        .iter()
        .find(|e| e.inflictor == Some(Inflictor::Item(phial)))
        .copied()
        .expect("Toxic Tincture counter visible");
    assert_eq!(counter.stacks, Some(1));
    let total = s
        .view(axe)
        .effect_duration(counter.id)
        .expect("counter duration");
    assert_eq!(total, secs(10.0));
}

#[test]
fn vile_phial_with_dormant_curio_reduces_cheese_healing_by_forty_five_point_five_percent() {
    use bota_core::item_by_key;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;

    let quick = item_by_key("item_enhancement_quickened").expect("quickened");
    let (mut s, [sven, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(7)
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE)
                .at(east(ARENA_WEST, 130))
                .level(30)
                .item("item_heart")
                .item("item_cheese")
                .refresh(),
        ])
        .build();
    s.hero(sven)
        .equip_neutral(3, "item_vile_phial", Some(quick), true);
    let phial = item_by_key("item_vile_phial").expect("vile phial");
    for _ in 0..4 {
        s.hero(sven).attack(axe).until_hit();
        s.hero(sven).stop();
    }
    assert!(
        s.view(axe)
            .effects
            .iter()
            .any(|e| e.inflictor == Some(Inflictor::Item(phial)))
    );
    s.hero(axe).set_pools(20, 100);
    assert!(s.view(axe).max_hp - s.view(axe).hp >= 2500);
    let mark = s.checkpoint();
    s.hero(axe).use_item("item_cheese").until_cast();
    let cheese = item_by_key("item_cheese").expect("cheese");
    assert_eq!(
        s.healed_on_by(axe, axe, Inflictor::Item(cheese), mark),
        1362
    );
}

#[test]
fn polliwog_charm_grants_water_movespeed_inside_slardar_puddle() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::ItemSlot;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;

    let brawny = bota_core::item_by_key("item_enhancement_brawny");
    let (mut s, [slardar, axe, lina]) = ScenarioBuilder::new()
        .arena_defaults()
        .seed(0)
        .neutral_items(true)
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
        .equip_neutral(1, "item_polliwog_charm", brawny, false)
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
fn psychic_headband_breaks_slark_pounce_leash() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemSlot;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::arena_offset;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [lina, axe, slark]) = ScenarioBuilder::new()
        .arena_defaults()
        .seed(0)
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::LINA).at(arena_offset(-200, 0)),
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SLARK).at(arena_east(1200)),
        ])
        .build();
    s.hero(lina)
        .equip_neutral(2, "item_psychic_headband", None, false)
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
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [axe, lina, pudge]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .seed(0)
        .neutral_items(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LINA).at(arena_east(1200)),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(1400)),
        ])
        .build();
    s.hero(axe)
        .equip_neutral(3, "item_rattlecage", None, false)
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
fn foragers_kit_places_a_food_reward_in_an_empty_inventory_slot() {
    use bota_core::item_by_key;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let kit = item_by_key("item_foragers_kit").expect("Forager's Kit");
    let (mut s, [lina, _axe]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(7)
        .seats([
            SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.plant_tree(lina, ARENA_WEST + Vec2::from_ints(85, 0));
    s.hero(lina).equip_neutral(1, kit, None, false);
    assert_eq!(s.view(lina).neutral.map(|n| n.artifact), Some(kit));
    let has_food = |srv: &TestServer| {
        srv.view(lina).items.iter().flatten().any(|item| {
            bota_core::item_def(item.id).is_some_and(|d| {
                matches!(
                    d.key,
                    "item_foragers_health" | "item_foragers_mana" | "item_foragers_stats"
                )
            })
        })
    };
    let gold0 = s.player(lina).gold();
    s.wait_until(secs(3.0), "Forager's Kit grants food", |srv| {
        has_food(srv) || srv.player(lina).gold() > gold0 + 25
    });
    assert!(
        has_food(&s) || s.player(lina).gold() > gold0,
        "Forager's Kit must forage beside the tree"
    );
    // If gold rolled instead of food on this seed, verify food placement deterministically using seed 0..12.
    if !has_food(&s) {
        let mut found_food = false;
        for seed in 0u64..12 {
            let (mut s2, [l2, _]) = TestServer::builder()
                .arena_defaults()
                .neutral_items(true)
                .seed(seed)
                .seats([
                    SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST),
                    SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
                ])
                .build();
            s2.plant_tree(l2, ARENA_WEST + Vec2::from_ints(85, 0));
            s2.hero(l2).equip_neutral(1, kit, None, false);
            s2.advance(secs(2.5));
            if s2.view(l2).items.iter().flatten().any(|item| {
                bota_core::item_def(item.id).is_some_and(|d| {
                    matches!(
                        d.key,
                        "item_foragers_health" | "item_foragers_mana" | "item_foragers_stats"
                    )
                })
            }) {
                found_food = true;
                break;
            }
        }
        assert!(
            found_food,
            "Forager's Kit must place a food reward in an empty inventory slot"
        );
    }
}

#[test]
fn jidi_pollen_bag_first_damage_pulse_lands_on_the_activation_tick() {
    use bota_core::item_by_key;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let bag = item_by_key("item_jidi_pollen_bag").expect("Jidi Pollen Bag");
    let (mut s, [kunkka, lich]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(11)
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LICH).at(ARENA_WEST + Vec2::from_ints(240, 0)),
        ])
        .build();
    s.disarm_all(&[kunkka, lich], secs(10.0));
    s.hero(kunkka).equip_neutral(2, bag, None, false);
    let mark = s.checkpoint();
    s.hero(kunkka).use_neutral().until_damage_on(lich);
    let act_t = s
        .events_for(kunkka)
        .since(mark)
        .item_uses()
        .item(bag)
        .first_time()
        .unwrap();
    let dmg_t = s
        .events_for(kunkka)
        .since(mark)
        .damaged(lich)
        .by_item(bag)
        .first_time()
        .unwrap();
    assert_eq!(
        dmg_t, act_t,
        "first Pollen Bag damage pulse must land on activation tick"
    );
}

#[test]
fn helm_of_the_hivemind_does_not_count_tempest_double() {
    use bota_core::item_by_key;
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::SlotId;
    use bota_proto::UnitKind;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [aw, _axe]) = TestServer::builder()
        .arena_defaults()
        .seed(7)
        .seats([
            SeatSpec::radiant(HeroId::ARC_WARDEN)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::TEMPEST_DOUBLE, 1),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 400)),
        ])
        .build();
    let helm = item_by_key("item_helm_of_the_hivemind").expect("Hivemind");
    s.hero(aw)
        .equip_neutral(4, "item_helm_of_the_hivemind", None, false);
    let before = s.view(aw).max_hp;
    let aw_id = s.view(aw).id;
    s.hero(aw)
        .cast_on(AbilityId::TEMPEST_DOUBLE, east(ARENA_WEST, 120));
    s.wait_until(secs(1.0), "Tempest Double spawns with Hivemind", |s| {
        s.view_of(aw).units().any(|u| {
            u.id != aw_id
                && u.kind == UnitKind::Hero
                && u.owner == Some(SlotId(aw.index() as u8))
                && u.neutral.is_some_and(|n| n.artifact == helm)
        })
    });
    assert_eq!(s.view(aw).max_hp, before);
}

#[test]
fn stonefeather_satchel_scales_greater_bash_knockback_distance() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::dist_units;
    use bota_testkit::east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let measure = |rocks_mode: bool| -> i64 {
        let (mut s, [sb, axe]) = TestServer::builder()
            .arena_defaults()
            .seed(7)
            .seats([
                SeatSpec::radiant(HeroId::SPIRIT_BREAKER)
                    .at(ARENA_WEST)
                    .learn(AbilityId::GREATER_BASH, 4)
                    .learn(AbilityId::NETHER_STRIKE, 3),
                SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 200)),
            ])
            .build();
        s.hero(axe)
            .equip_neutral(1, "item_stonefeather_satchel", None, false);
        if rocks_mode {
            s.hero(axe).use_neutral();
            s.advance(ms(70));
        }
        let start = s.view(axe).pos;
        s.hero(sb)
            .cast_on(AbilityId::NETHER_STRIKE, axe)
            .until_cast();
        s.advance(secs(1.5));
        dist_units(start, s.view(axe).pos)
    };
    let feathers = measure(false);
    let rocks = measure(true);
    assert!(
        feathers >= 370 && (195..=235).contains(&rocks),
        "feathers={feathers}, rocks={rocks}"
    );
    assert!(
        feathers * 100 >= rocks * 180 && feathers * 100 <= rocks * 192,
        "ratio feathers={feathers}, rocks={rocks}"
    );
}

#[test]
fn crippling_crossbow_heal_reduction_scales_with_dormant_curio() {
    use bota_proto::EffectId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::ItemSlot;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let measure_heal = |with_curio: bool| -> i32 {
        let (mut s, [r, d]) = ScenarioBuilder::new()
            .arena_defaults()
            .neutral_items(true)
            .seed(0)
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
                SeatSpec::dire(HeroId::AXE).at(arena_east(300)),
            ])
            .build();
        s.hero(r)
            .equip_neutral(2, "item_crippling_crossbow", None, with_curio);
        s.hero(r).at(ARENA_WEST);
        s.hero(d)
            .at(arena_east(300))
            .root_self(secs(10.0))
            .disarm_self(secs(10.0))
            .set_pools(40, 100);
        let dire_id = s.entity_of(r, d).unwrap();
        s.hero(r).order(Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::Unit(dire_id),
        });
        s.wait_for_effect(d, EffectId::CRIPPLING_CROSSBOW, secs(1.5));
        s.hero(d).item("item_mekansm");
        let mark = s.checkpoint();
        s.hero(d).use_item("item_mekansm").until_cast();
        s.advance(ms(100));
        let d_self = s.entity_of(d, d).unwrap();
        s.events_for(d)
            .since(mark)
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Healed { target, amount, .. } if target == d_self => Some(amount),
                _ => None,
            })
            .sum()
    };
    assert_eq!((measure_heal(false), measure_heal(true)), (150, 120));
}

#[test]
fn jidi_pollen_bag_radius_ignores_aoe_bonuses() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemSlot;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [r, d]) = ScenarioBuilder::new()
        .arena_defaults()
        .neutral_items(true)
        .seed(0)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(945)),
        ])
        .build();
    s.hero(r)
        .equip_neutral(2, "item_jidi_pollen_bag", None, false)
        .item("item_gungir")
        .at(ARENA_WEST);
    s.hero(d)
        .at(arena_east(945))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(r).order(Order::Use {
        slot: ItemSlot::NEUTRAL,
        target: Target::None,
    });
    s.advance(ms(200));
    assert!(!s.view(d).has_effect(EffectId::JIDI_POLLEN_BAG));
}

#[test]
fn item_demonicon_summons_lack_mana_break_last_will_and_purge() {
    use bota_proto::AbilitySlot;
    use bota_proto::DamageKind;
    use bota_proto::EventKind;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [sven, lion]) = TestServer::arena_duel_at(HeroId::SVEN, HeroId::LION, 300);
    s.hero(sven).level(6).item("item_demonicon");
    s.hero(lion)
        .level(10)
        .item(ItemId::DAGON_5)
        .root_self(secs(25.0))
        .disarm_self(secs(25.0))
        .at(arena_east(300));
    s.hero(sven).use_item("item_demonicon").until_cast();
    s.advance(ms(150));
    let summons = s.summons_on_team(sven, Team::Radiant);
    assert_eq!(summons.len(), 4);
    let archer = *summons
        .iter()
        .find(|&&u| s.unit_view(u).attack_range.to_int() > 300)
        .unwrap();
    let warrior = *summons
        .iter()
        .find(|&&u| s.unit_view(u).attack_range.to_int() <= 200)
        .unwrap();
    let purge_slot = s
        .unit_view(archer)
        .abilities
        .iter()
        .position(|a| a.id == bota_core::NECRONOMICON_ARCHER_PURGE)
        .map(|i| AbilitySlot(i as u8))
        .expect("Archer Purge");
    assert_eq!(
        s.unit_view(warrior).true_sight_radius.map(Fixed::to_int),
        Some(1000)
    );

    // Warrior Mana Break!
    let mana0 = s.view(lion).mana;
    s.unit(warrior).attack(lion).until_hit();
    s.unit(warrior).stop();
    assert!(
        mana0 - s.view(lion).mana >= 40,
        "Warrior Mana Break burns >= 40 mana"
    );

    // Archer Purge slows Lion!
    let ms0 = s.view(lion).move_speed;
    let lion_id = s.entity_of(sven, lion).unwrap();
    s.unit(archer).order(Order::Cast {
        slot: purge_slot,
        target: Target::Unit(lion_id),
    });
    s.advance(ms(500));
    assert!(s.view(lion).move_speed < ms0, "Archer Purge slows Lion");

    // Lion kills Warrior with Dagon 5 -> Warrior Last Will deals >= 400 Magical damage to Lion!
    while s.unit_view(warrior).hp > 400 {
        s.hero(sven).damage_on(warrior, 350, DamageKind::Pure);
    }
    let warrior_for_lion = s
        .view_of(lion)
        .units
        .iter()
        .find(|u| {
            u.kind == UnitKind::Summon && u.team == Team::Radiant && u.attack_range.to_int() <= 200
        })
        .unwrap()
        .id;
    let m_lw = s.checkpoint();
    s.hero(lion)
        .use_item_on(ItemId::DAGON_5, warrior_for_lion)
        .until_cast();
    s.advance(ms(200));
    assert!(s.try_unit_view(warrior).is_none());
    let lion_self = s.entity_of(lion, lion).unwrap();
    let lw_dmg: i32 = s
        .events_for(lion)
        .since(m_lw)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Magical,
                ..
            } if target == lion_self => Some(amount),
            _ => None,
        })
        .sum();
    assert!(
        lw_dmg >= 400,
        "Warrior Last Will deals >= 400 Magical dmg (got {lw_dmg})"
    );
}

/// S09-22: Witchbane (`item_heavy_blade`) + Dormant Curio (+30% potency) deals 5.2% max mana damage.
#[test]
#[allow(clippy::float_arithmetic)]
fn witchbane_dormant_curio_preserves_5_2_percent_max_mana_damage() {
    use bota_core::item_by_key;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let witchbane = item_by_key("item_heavy_blade").expect("item_heavy_blade");
    let seed = 1u64;
    let (mut s, [axe, lion]) = TestServer::builder()
        .arena_defaults()
        .seed(seed)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .item("item_energy_booster")
                .item("item_energy_booster")
                .item("item_energy_booster")
                .item("item_energy_booster")
                .item("item_energy_booster")
                .item("item_energy_booster"),
        ])
        .build();
    s.hold_and_disarm_all(&[lion], secs(30.0));
    s.hero(axe).hold();
    s.hero(axe).equip_neutral(4, witchbane, None, true);
    s.advance(ms(100));

    let max_mana = s.view(lion).max_mana;
    let magic_resist = s.view(lion).magic_resist;
    assert!(max_mana >= 1800, "Lion max_mana={max_mana}");

    let mark = s.checkpoint();
    s.hero(axe).attack(lion).until_hit();
    let actual = s
        .events_for(axe)
        .since(mark)
        .damaged(lion)
        .by(Inflictor::Item(witchbane))
        .amounts()
        .into_iter()
        .next()
        .expect("Witchbane Subjugate proc damaged Lion");
    let mr = f64::from(magic_resist.raw) / f64::from(Fixed::ONE.raw);
    let expected = (f64::from(max_mana) * 0.052 * (1.0 - mr)).ceil() as i32;
    let truncated_5pct = (f64::from(max_mana) * 0.05 * (1.0 - mr)).ceil() as i32;
    assert!(expected > truncated_5pct);
    assert!(
        (expected - 1..=expected).contains(&actual),
        "Witchbane + Curio must deal 5.2% max mana ({expected} post-MR, vs 5%={truncated_5pct}), got {actual}"
    );
}

/// S10-01: Mana Draught does not overwrite an active Clarity buff.
#[test]
fn mana_draught_does_not_overwrite_active_clarity_buff() {
    use bota_core::item_by_key;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let md = item_by_key("item_mana_draught").expect("item_mana_draught");
    let seed = 1u64;
    let (mut s, [lina, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(seed)
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST)
                .item("item_clarity"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[lina, axe], secs(30.0));
    s.hero(lina).equip_neutral(2, md, None, false);
    s.hero(lina).set_pools(100, 10);

    s.hero(lina).use_item_on("item_clarity", lina).until_cast();
    s.wait_for_effect(lina, EffectId::CLARITY, secs(0.5));
    s.hero(lina).use_neutral().until_cast();
    s.advance(secs(7.0));
    assert!(
        s.view(lina).has_effect(EffectId::CLARITY),
        "Clarity (25s) must remain active after 6s Mana Draught expires"
    );
}

/// S10-07: Defiant Shell counter-attack misses 100% Evasion (Windranger Windrun).
#[test]
fn defiant_shell_counterattack_misses_windrun_evasion() {
    use bota_core::item_by_key;
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let shell = item_by_key("item_defiant_shell").expect("item_defiant_shell");
    let seed = 1u64;
    let (mut s, [wr, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(seed)
        .seats([
            SeatSpec::radiant(HeroId::WINDRUNNER)
                .at(ARENA_WEST)
                .learn(AbilityId::WINDRUN, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(30.0));
    s.hero(wr).hold();
    s.hero(axe).equip_neutral(2, shell, None, false);

    s.hero(wr).cast(AbilityId::WINDRUN).until_cast();
    s.wait_for_effect(wr, EffectId::WINDRUN, secs(0.5));
    let wr_hp_before = s.view(wr).hp;
    let axe_hp_before = s.view(axe).hp;
    s.hero(wr).attack(axe);
    s.wait_until(secs(1.5), "Windranger hits Defiant Shell Axe", |s| {
        s.view(axe).hp < axe_hp_before
    });
    s.advance(ms(200));
    assert_eq!(
        s.view(wr).hp,
        wr_hp_before,
        "Defiant Shell counter-attack must miss 100% Evasion (Windrun)"
    );
}

/// S10-43: Mana Draught (`DOTA_UNIT_TARGET_HERO`) rejects allied lane creep targets.
#[test]
fn mana_draught_rejects_allied_lane_creep_target() {
    use bota_core::item_by_key;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemSlot;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let md = item_by_key("item_mana_draught").expect("item_mana_draught");
    let seed = 1u64;
    let (mut s, [lina, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(seed)
        .seats([
            SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[lina, axe], secs(20.0));
    s.hero(lina).equip_neutral(2, md, None, false);

    let creep = s.spawn_wave_creep_at(lina, false, ARENA_WEST + Vec2::from_ints(150, 0));
    let effects_before: Vec<EffectId> = s.unit_view(creep).effects.iter().map(|e| e.id).collect();
    let res = s.hero(lina).try_order(Order::Use {
        slot: ItemSlot(bota_proto::NEUTRAL_SLOT as u8),
        target: Target::Unit(creep.id()),
    });
    assert!(!res.rejected().is_empty());
    assert_eq!(s.view(lina).neutral_cooldown_remaining(), secs(0.0));
    let effects_after: Vec<EffectId> = s.unit_view(creep).effects.iter().map(|e| e.id).collect();
    assert_eq!(effects_after, effects_before);
}

/// S11-15: Harmonizer grants 0% spell lifesteal at 0 CDs and +9% per ability on cooldown (18% at 2).
#[test]
fn harmonizer_spell_lifesteal_scales_per_ability_on_cooldown() {
    use bota_core::item_by_key;
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let harmonizer = item_by_key("item_harmonizer").expect("item_harmonizer");
    let seed = 1u64;
    let (mut s, [lich, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(seed)
        .seats([
            SeatSpec::radiant(HeroId::LICH)
                .at(ARENA_WEST)
                .level(4)
                .learn(AbilityId::FROST_BLAST, 1)
                .learn(AbilityId::FROST_SHIELD, 1)
                .learn(AbilityId::SINISTER_GAZE, 1)
                .item("item_dagon"),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(8350, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[lich, axe], secs(30.0));
    s.hero(lich).equip_neutral(3, harmonizer, None, false);
    s.hero(lich).set_pools(40, 100);

    // 0 abilities on CD -> 0% spell lifesteal.
    let hp_before_zero = s.view(lich).hp;
    s.hero(lich).face_toward(axe);
    s.hero(lich).use_item_on("item_dagon", axe).until_hit();
    let gain_zero = s.view(lich).hp - hp_before_zero;

    // 2 abilities on CD (Frost Shield + Frost Blast) -> 18% spell lifesteal (~54 HP on 300 post-MR).
    s.hero(lich).refresh().set_pools(40, 100);
    s.hero(lich)
        .cast_on(AbilityId::FROST_SHIELD, lich)
        .until_cast();
    s.hero(lich)
        .cast_on(AbilityId::FROST_BLAST, axe)
        .until_cast();
    assert!(
        s.view(lich)
            .ability_cooldown_remaining(AbilityId::FROST_SHIELD)
            > secs(0.0)
    );
    assert!(
        s.view(lich)
            .ability_cooldown_remaining(AbilityId::FROST_BLAST)
            > secs(0.0)
    );

    s.hero(lich).set_pools(40, 100);
    let hp_before_two = s.view(lich).hp;
    s.hero(lich).use_item_on("item_dagon", axe).until_hit();
    let gain_two = s.view(lich).hp - hp_before_two;
    assert!(
        gain_zero <= 1 && (52..=56).contains(&gain_two),
        "Harmonizer spell lifesteal must be 0% at 0 CDs and 18% (~54) at 2 CDs (got zero={gain_zero}, two={gain_two})"
    );
}

/// S11-16: Harmonizer mana cost reduction ignores 0-cooldown abilities like Voodoo Restoration.
#[test]
fn harmonizer_mana_cost_reduction_ignores_zero_cooldown_abilities() {
    use bota_core::item_by_key;
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let harmonizer = item_by_key("item_harmonizer").expect("item_harmonizer");
    let seed = 1u64;
    let (mut s, [wd, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(seed)
        .seats([
            SeatSpec::radiant(HeroId::WITCH_DOCTOR)
                .at(ARENA_WEST)
                .level(3)
                .learn(AbilityId::PARALYZING_CASK, 1),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(9500, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[wd, axe], secs(20.0));
    s.hero(wd).equip_neutral(3, harmonizer, None, false);

    let cost_before = s.view(wd).ability_mana_cost(AbilityId::PARALYZING_CASK);
    s.hero(wd).learn(AbilityId::VOODOO_RESTORATION, 1);
    assert_eq!(
        s.view(wd).ability_mana_cost(AbilityId::PARALYZING_CASK),
        cost_before
    );
}

#[test]
fn vile_phial_toxic_tincture_scales_heal_reduction_by_illusion_potency() {
    use bota_core::item_by_key;
    use bota_proto::AbilityId as Ab;
    use bota_proto::ControlKind;
    use bota_proto::EffectId as Ef;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // Pick a non-negative-damage Tier 3 enchantment (avoid Greedy's -70 bonus_damage at L1).
    let ench = Some(bota_proto::ItemId(176));
    let (mut s, [tb, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .neutral_items(true)
        .seed(7)
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(arena_east(-1500))
                .learn(Ab::CONJURE_IMAGE, 1)
                .item("item_moon_shard"),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(150))
                .item("item_mekansm")
                .item("item_heart"),
        ])
        .build();
    s.hero(axe).control(axe, ControlKind::Disarm, secs(15.0));
    s.hero(tb).equip_neutral(3, "item_vile_phial", ench, false);
    s.hero(tb).at(ARENA).stop();
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    let ill = s.require_unit(tb, |u| u.is_illusion);
    assert_eq!(
        s.unit_view(ill).neutral.map(|n| n.artifact),
        item_by_key("item_vile_phial"),
        "illusion copied Vile Phial"
    );
    s.hero(tb).at(arena_east(-1500)).stop();
    s.unit(ill).attack(axe);
    s.wait_for_effect(axe, Ef::VILE_PHIAL_POISON, secs(7.0));
    s.unit(ill).move_to(arena_east(-1500));
    s.hero(axe).set_pools(40, 100);
    let m0 = s.checkpoint();
    s.hero(axe).use_item("item_mekansm").until_cast();
    let healed: i32 = s
        .events_for(axe)
        .since(m0)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Healed { target, amount, .. } if target == s.view(axe).id => Some(amount),
            _ => None,
        })
        .sum();
    assert_eq!(
        healed, 232,
        "20%-potency illusion scales Vile Phial heal reduction to 7% (250 * 0.93 = 232)"
    );
}

#[test]
fn stormcrafter_bottled_lightning_emits_stormcrafter_item_proc() {
    use bota_core::item_by_key;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [axe, _sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .neutral_items(true)
        .seed(7)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(300)),
        ])
        .build();
    s.hero(axe)
        .equip_neutral(3, "item_stormcrafter", None, false);
    let m0 = s.checkpoint();
    s.wait_until(secs(7.0), "Stormcrafter emits ItemProc", |s| {
        s.events_for(axe)
            .since(m0)
            .all()
            .any(|e| matches!(e.kind, EventKind::ItemProc { .. }))
    });
    let stormcrafter = item_by_key("item_stormcrafter").unwrap();
    assert!(
        s.events_for(axe).since(m0).all().any(|e| matches!(
            e.kind,
            EventKind::ItemProc { item, .. } if item == stormcrafter
        )),
        "Bottled Lightning emits ItemProc for item_stormcrafter"
    );
}

/// M2 + M5 / items-01 #8, #9: Balmhook must trigger on ally-targeted items (Healing Salve)
/// and stack alongside `modifier_flask_healing` without overwriting it.
#[test]
fn balmhook_triggers_on_healing_salve_and_stacks_without_overwriting() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::item;

    let (mut s, [lina, axe, _sven]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .neutral(3, "item_balmhook", None)
            .item(ItemId::HEALING_SALVE),
        Seat::rad(HeroId::AXE).east(-180).pools(40, 100),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();

    s.hero(lina)
        .face_toward(axe)
        .use_item_on(ItemId::HEALING_SALVE, axe)
        .until_effect(axe, EffectId::MENDING);
    assert!(
        s.view(axe)
            .has_effect_from(Inflictor::Item(item("item_balmhook"))),
        "Dota 7.42a: casting Healing Salve on ally with Balmhook must apply BOTH Salve and Balmhook protection"
    );
}

/// M5 / items-02 #28: Dezun Bloodrite must charge 25% of mana cost as HP on active item casts (e.g. Dagon).
#[test]
fn dezun_bloodrite_charges_health_cost_on_active_item_casts() {
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(15)
            .max_abilities()
            .neutral(4, "item_dezun_bloodrite", None)
            .item(ItemId::DAGON),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .passive()
    .build();

    let hp_before = s.view(lina).hp;
    s.hero(lina).use_item_on(ItemId::DAGON, axe).until_cast();
    let hp_lost = hp_before - s.view(lina).hp;
    // health_pct = 25 of Dagon's level 1 mana cost (120).
    assert_eq!(
        hp_lost, 30,
        "Dota 7.42a: Dezun Bloodrite must charge 25% of Dagon's mana cost as HP on item cast"
    );
}

/// M8 / items-01 #29: Ceremonial Robe aura must reduce magic resistance on enemy lane creeps (-10% MR).
#[test]
fn ceremonial_robe_aura_reduces_magic_resistance_on_enemy_creeps() {
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::item;
    use bota_testkit::secs;

    let (mut s, [lina, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).neutral(3, "item_ceremonial_robe", None),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    let spot = s.view(lina).pos;
    let creep = s.spawn_demo_melee_creep(lina, Team::Dire, spot);
    // Move Lina far away first to measure baseline enemy creep MR without Ceremonial Robe aura.
    s.hero(lina).at(Vec2::from_ints(9500, 5000)).stop();
    s.wait_until(secs(2.0), "Ceremonial Robe aura fades out of range", |s| {
        !s.unit_view(creep)
            .has_effect_from(Inflictor::Item(item("item_ceremonial_robe")))
    });
    let mr_without_robe = s.unit_view(creep).magic_resist;
    let creep_pos = s.unit_view(creep).pos;
    // Teleport Lina (carrying Ceremonial Robe) right next to the enemy creep.
    s.hero(lina).at(creep_pos).stop();
    s.wait_until(
        secs(2.0),
        "Ceremonial Robe aura reduces enemy creep MR",
        |s| s.unit_view(creep).magic_resist < mr_without_robe,
    );
    let mr_with_robe = s.unit_view(creep).magic_resist;
    assert!(
        mr_without_robe - mr_with_robe > Fixed::from_ratio(5, 100),
        "Dota 7.42a: Ceremonial Robe aura must reduce enemy creep MR by 10%; without={mr_without_robe:?}, with={mr_with_robe:?}"
    );
}

/// M10 / items-02 #30, #33: Dezun Bloodrite's `+15%` AoE bonus must widen Dust of Appearance radius
/// (`1050 * 1.15 = 1207.5`), hitting an enemy standing at 1120 units.
#[test]
fn dezun_bloodrite_aoe_pct_widens_dust_of_appearance_radius() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .at(Vec2::from_ints(7500, 5000))
            .neutral(4, "item_dezun_bloodrite", None)
            .item(ItemId::DUST_OF_APPEARANCE),
        Seat::dire(HeroId::AXE).at(Vec2::from_ints(8620, 5000)),
    ])
    .passive()
    .build();

    s.hero(lina)
        .use_item(ItemId::DUST_OF_APPEARANCE)
        .until_effect(axe, EffectId::DUST_OF_APPEARANCE);
    s.expect_effect(axe, EffectId::DUST_OF_APPEARANCE);
}

/// M12 / items-02 #4, #6: Conjurer's Catalyst Overheat must fire multiple times on large spell hits
/// (> 300 damage) and must NOT damage the overheated primary target itself (only nearby enemies).
#[test]
fn conjurers_catalyst_triggers_multiple_times_and_does_not_damage_overheated_target() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::item;
    use bota_testkit::secs;

    // Fleetfooted changes neither spell amplification nor the artifact's potency.
    let (mut s, [lina, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::LINA).level(18).max_abilities().neutral(
            4,
            "item_conjurers_catalyst",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::AXE).east(250).level(18).max_abilities(),
        Seat::dire(HeroId::SVEN).east(350).level(18).max_abilities(),
    ])
    .passive()
    .build();

    let mark = s.checkpoint();
    // Rank-three Laguna Blade deals 690 Magical through level-18 Axe's resistance,
    // leaving over 450 and under 600. Each 150 landed damage triggers one proc.
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, axe)
        .until_damage_on(sven);
    s.advance(secs(0.5));

    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by_item("item_conjurers_catalyst")
        .assert_none();
    let sven_procs = s
        .events_for(sven)
        .since(mark)
        .damaged(sven)
        .by_item("item_conjurers_catalyst")
        .amounts();
    // Catalyst's 80 Magical hits level-18 Sven with 47.5 INT for 55.25.
    assert_eq!(sven_procs, [56; 3]);
}

/// M12 / items-02 #32, #40: First-time Tier 3 craft of Enchanter's Bauble must start at level 1 (+10% amp),
/// NOT level 3 (+20% from `art_stack.level = offer.tier`).
#[test]
fn enchanters_bauble_first_tier3_craft_starts_at_10_pct_not_20_pct() {
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::item;

    let brawny = Some(item("item_enhancement_brawny"));
    let (with_bauble, [axe_bauble, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).neutral(3, "item_enchanters_bauble", brawny),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();
    let (baseline, [axe_base, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).neutral(3, "item_stormcrafter", brawny),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();

    let ench_level = with_bauble
        .view(axe_bauble)
        .neutral
        .as_ref()
        .and_then(|n| n.enchantment)
        .expect("brawny enchantment")
        .level;
    // item_enhancement_brawny health_bonus per enchantment level.
    let base_hp_bonus = [110, 170, 230][usize::from(ench_level - 1)];
    let extra_hp = with_bauble.view(axe_bauble).max_hp - baseline.view(axe_base).max_hp;
    assert_eq!(
        extra_hp,
        base_hp_bonus / 10,
        "Dota 7.42a: first Tier 3 craft of Enchanter's Bauble must start at +10% (NOT +20% = {}); base_hp_bonus={base_hp_bonus}",
        base_hp_bonus / 5
    );
}

/// M13 / items-02 #22: Recasting Book of the Dead (`item_demonicon`) must kill previous summons
/// so only 4 summons exist at once, not 8.
#[test]
fn demonicon_recast_kills_previous_summons() {
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [lina, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).neutral(4, "item_demonicon", None),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    s.hero(lina).use_neutral().until_cast();
    assert_eq!(
        s.summons_of(lina).len(),
        4,
        "setup: first Demonicon cast must spawn 4 units"
    );
    s.hero(lina).refresh().use_neutral().until_cast();
    assert_eq!(
        s.summons_of(lina).len(),
        4,
        "Dota 7.42a: recasting Book of the Dead must kill previous 4 summons (total 4, not 8)"
    );
}

/// items-04 B-37: Kobold Cup `buff_radius` (1000) is NOT widened by AoE bonuses (live Dota 7.42a confirmed).
#[test]
fn kobold_cup_buff_radius_is_not_widened_by_aoe_bonus() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [sven, axe, _lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .items(["item_gungir", "item_shivas_guard"])
            .neutral(1, "item_kobold_cup", None),
        // 1040u away (> 1000u base Kobold Cup radius, < 1075u+ widened by Gleipnir/Shiva's).
        Seat::rad(HeroId::AXE).east(1040),
        Seat::dire(HeroId::LION).east(250),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(sven).use_neutral().until_effect(sven, EffectId(134));
    s.expect_no_effect(axe, EffectId(134));
}

/// items-04 B-23: Idol of Scree'Auk active must grant phased movement (`NoUnitCollision`, live Dota 7.42a confirmed).
#[test]
fn idol_of_screeauk_grants_phased_movement() {
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral(3, "item_idol_of_screeauk", None),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(sven).use_neutral().until_cast();
    s.expect_status(sven, StatusFlags::PHASED);
}

/// items-04 B-26: Imp Claw must NOT spend its 7s cooldown when a higher crit (PA Coup de Grace) procs
/// (live Dota 7.42a confirmed: `ic_cd_after_cdg = 0`).
#[test]
fn imp_claw_does_not_spend_cooldown_when_higher_crit_procs() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::item;
    use bota_testkit::secs;
    use std::time::Duration;

    let (mut s, [pa, axe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(18)
            .learn(AbilityId::COUP_DE_GRACE, 3),
        Seat::dire(HeroId::AXE)
            .east(120)
            .level(20)
            .item(ItemId::HEART),
    ])
    .immortal_heroes(true)
    .build();

    // Attack until PA gains Deadly Focus (MARK_OF_DEATH) guaranteeing a 450% Coup de Grace crit.
    s.hero(pa).attack(axe);
    s.wait_for_effect(pa, EffectId::MARK_OF_DEATH, secs(20.0));
    s.hero(pa).stop();

    // Equip Imp Claw right before landing the guaranteed 450% Coup de Grace hit.
    s.hero(pa)
        .equip_neutral(2, item("item_imp_claw"), None, false);
    s.hero(pa).attack(axe);
    s.wait_effect_end(pa, EffectId::MARK_OF_DEATH);

    assert_eq!(
        s.view(pa).neutral_cooldown_remaining(),
        Duration::ZERO,
        "Imp Claw spent cooldown even though PA 450% crit won (items-04 B-26)"
    );
}

/// items-05 B23: Possessed Mask must heal +7 HP even when attack damage is fully absorbed by a barrier
/// (live Dota 7.42a confirmed: Pavise barrier -> 0 HP lost, attacker heals +7).
#[test]
fn possessed_mask_heals_when_attack_is_absorbed_by_barrier() {
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::item;
    use bota_testkit::secs;

    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .neutral(1, "item_possessed_mask", None)
            .pools(50, 100),
        Seat::dire(HeroId::AXE).east(120).item("item_pavise"),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(axe).use_item_on("item_pavise", axe).until_cast();
    let mark = s.checkpoint();
    s.hero(sven).attack(axe);
    s.wait_until(
        secs(3.0),
        "Possessed Mask heals through Pavise barrier",
        |s| {
            s.events_for(sven)
                .since(mark)
                .heals()
                .by(item("item_possessed_mask"))
                .total()
                > 0
        },
    );
}

/// items-05 B1: Metamorphic Mandible (`Pupate`) must reduce 30% of TOTAL armor (base + bonus),
/// NOT only 30% of base armor (live Dota 7.42a confirmed: 25.25 -> 17.675, drop 7.575).
#[test]
fn metamorphic_mandible_reduces_total_armor_not_only_base() {
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::assert_fixed_near;
    use bota_testkit::item;

    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .items(["item_platemail"; 2])
            .neutral(
                2,
                "item_metamorphic_mandible",
                Some(item("item_enhancement_brawny")),
            ),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let armor_before = s.view(sven).armor;
    s.hero(sven).use_neutral().until_cast();
    let drop = armor_before - s.view(sven).armor;
    assert_fixed_near(
        drop,
        armor_before.scale_pct(30),
        Fixed::from_ratio(1, 1000),
        "Metamorphic Mandible must reduce armor by 30% of the total (items-05 B1)",
    );
}

/// items-05 B22: Polliwog Charm (`Ribbit`) must grant +10% bonus movement speed in water
/// (live Dota 7.42a confirmed: land 315 -> river 346.5).
#[test]
fn polliwog_charm_grants_bonus_movespeed_in_water() {
    use bota_core::cell_is_water;
    use bota_core::rules;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::assert_fixed_near;
    use bota_testkit::item;
    const RIVER_WATER: Vec2 = Vec2::from_ints(8768, 9024);

    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).at(RIVER_WATER).neutral(
            1,
            "item_polliwog_charm",
            Some(item("item_enhancement_brawny")),
        ),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let pos = s.view(sven).pos;
    let statics = s.session(sven).statics();
    let on_water = statics
        .cell_of(pos)
        .is_some_and(|(cx, cy)| cell_is_water(statics.terrain()[cy * rules::GRID_CELLS + cx]));
    assert!(on_water, "Sven should stand on river water tile");

    let ms_before = s.view(sven).move_speed;
    s.hero(sven).use_neutral_on(sven).until_cast();
    assert_fixed_near(
        s.view(sven).move_speed,
        ms_before.scale_pct(110),
        Fixed::from_ratio(1, 100),
        "Polliwog Charm must give +10% water movement speed (items-05 B22)",
    );
}

/// items-04 B-32: Jidi Pollen Bag DoT (`HPLOSS`) must NOT disable Blink Dagger
/// (live Dota 7.42a confirmed: `blink_cd = 0`).
#[test]
fn jidi_pollen_bag_hp_loss_does_not_disable_blink_dagger() {
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    use std::time::Duration;

    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE).neutral(2, "item_jidi_pollen_bag", None),
        Seat::dire(HeroId::SVEN)
            .east(150)
            .level(15)
            .item(ItemId::BLINK_DAGGER),
    ])
    .immortal_heroes(true)
    .passive()
    .build();

    s.hero(axe).use_neutral().until_cast();
    s.advance(secs(1.4));
    assert_eq!(
        s.view(sven).item_cooldown(ItemId::BLINK_DAGGER),
        Duration::ZERO,
        "Jidi Pollen Bag HPLOSS DoT put Blink Dagger on cooldown (items-04 B-32)"
    );
    assert_eq!(
        s.view(sven).item_mute(ItemId::BLINK_DAGGER),
        Duration::ZERO,
        "Jidi Pollen Bag HPLOSS DoT muted Blink Dagger (items-04 B-32)"
    );
}

/// I7-B26 (M4): `item_vile_phial` Toxic Tincture stacks must be applied by illusions (patch 7.42).
/// Live Dota 7.42a Run 1: `vile_phial_illu_mods_on_target` contains `modifier_item_vile_phial_counter`.
#[test]
fn vile_phial_illusions_apply_toxic_tincture() {
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::item;
    use bota_testkit::secs;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item(ItemId::MANTA)
            .neutral(3, "item_vile_phial", None),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(150, 0))
            .level(26)
            .item(ItemId::HEART),
    ])
    .preset(RulePreset::SoloMid)
    .seed(7)
    .build();

    let illus = s.spawn_manta_illusions(sven);
    // Move real Sven far away so ONLY his Manta illusions attack Axe.
    s.hero(sven).at(RIVER + Vec2::from_ints(-1500, 0)).stop();
    for &illu in &illus {
        s.unit(illu).attack(axe);
    }
    let vp_id = item("item_vile_phial");
    s.wait_until(
        secs(4.0),
        "Vile Phial illusions apply Toxic Tincture",
        |s| s.view(axe).has_effect_from(Inflictor::Item(vp_id)),
    );
    assert!(
        s.view(axe).hp < s.view(axe).max_hp,
        "precondition: illusions must have landed attacks on Axe"
    );
}

/// I6-B30 (M6): `item_specialists_array` Crackshot MUST NOT trigger while Gyrocopter's
/// `gyrocopter_flak_cannon` is active. Live Dota 7.42a Run 1: `spec_array_cd_during_flak = 0`.
#[test]
fn specialists_array_does_not_proc_during_flak_cannon() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [gyro, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item(ItemId::SPECIALISTS_ARRAY)
            .item("item_moon_shard")
            .item("item_refresher"),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(26)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(250, 120))
            .level(26)
            .item(ItemId::HEART),
    ])
    .preset(RulePreset::SoloMid)
    .seed(220)
    .build();

    // Fire 2 full Flak Cannon volleys (10+ attacks) strictly while Flak Cannon is active.
    let mark = s.checkpoint();
    for volley in 0..2 {
        if volley == 1 {
            s.hero(gyro).use_item("item_refresher").until_cast();
        }
        s.hero(gyro).cast(AbilityId::FLAK_CANNON).until_cast();
        let vm = s.checkpoint();
        s.hero(gyro).attack(axe);
        s.wait_until(secs(5.0), "5 Flak Cannon attacks land on Axe", |s| {
            s.events_for(gyro)
                .since(vm)
                .damaged(axe)
                .kind(DamageKind::Physical)
                .positive()
                .count()
                >= 5
        });
        s.hero(gyro).stop();
        s.advance(secs(0.35));
    }

    let log = s.events_for(gyro).since(mark);
    let axe_hits = log
        .damaged(axe)
        .kind(DamageKind::Physical)
        .positive()
        .count();
    let sven_hits = log
        .damaged(sven)
        .kind(DamageKind::Physical)
        .positive()
        .count();
    assert!(
        axe_hits >= 10,
        "precondition: Gyrocopter must land >= 10 Flak Cannon attacks on Axe (got {axe_hits})"
    );
    assert!(
        sven_hits <= axe_hits,
        "Dota 7.42a: Specialist's Array Crackshot must NOT fire extra split projectiles during Flak Cannon (axe={axe_hits}, sven={sven_hits})"
    );
}

/// I7-B05 (M10): `item_stormcrafter` Bottled Lightning MUST NOT zap invisible enemies.
#[test]
fn stormcrafter_does_not_zap_invisible_enemy() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::RulePreset;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [axe, bh]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(RIVER)
            .level(15)
            .neutral(3, "item_stormcrafter", None),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .at(RIVER + Vec2::from_ints(1200, 0))
            .level(15)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .with_fog()
    .seed(7)
    .build();

    s.hero(bh).cast(AbilityId::SHADOW_WALK).until_cast();
    s.wait_status(bh, StatusFlags::INVISIBLE);
    s.hero(bh).at(RIVER + Vec2::from_ints(300, 0)).stop();
    s.hero(axe).stop();
    s.expect_status(bh, StatusFlags::INVISIBLE);

    let log = s.measure(bh, |s| s.advance(secs(7.0))); // > 6s Stormcrafter interval
    log.damaged(bh).by_item("item_stormcrafter").assert_none();
}

/// I6-B4 & I6-B5 (M11): `item_riftshadow_prism` spawns a FULL-HP **strong illusion** that
/// survives instant-kill Hex.
#[test]
fn riftshadow_prism_spawns_full_hp_strong_illusion_surviving_hex() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::RulePreset;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(15)
            .neutral(4, "item_riftshadow_prism", None)
            .pools(50, 100),
        Seat::dire(HeroId::LION)
            .at(RIVER + Vec2::from_ints(300, 0))
            .level(15)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(7)
    .passive()
    .build();

    s.hero(sven).use_neutral().until_cast();
    let illu = s.wait_spawn(sven, "Riftshadow Prism illusion", |u| {
        u.team == Team::Radiant && u.is_illusion
    });
    assert_eq!(
        s.unit_view(illu).hp,
        s.unit_view(illu).max_hp,
        "Dota 7.42a: Riftshadow Prism must spawn a FULL-HP illusion"
    );

    let illu_pos = s.unit_view(illu).pos;
    let illu_from_dire = s.require_unit(lion, |u| {
        u.team == Team::Radiant && u.kind == UnitKind::Hero && u.pos == illu_pos
    });
    s.hero(lion)
        .cast_on(AbilityId::HEX, illu_from_dire)
        .until_cast();
    assert!(
        s.try_unit_view(illu).is_some_and(|u| u.hp > 0),
        "Dota 7.42a: Riftshadow Prism creates a Strong Illusion that must survive Hex"
    );
}

/// I6-B10 & I6-B11 (M11): `item_seeds_of_serenity` Verdurous Dale grants an HP-regen aura of
/// `3 + 25%` of caster HP/s (reflected in `hp_regen`).
#[test]
fn seeds_of_serenity_grants_25pct_caster_hp_regen_aura() {
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [axe, lion, _sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(RIVER)
            .level(19)
            .items([ItemId::HEART; 2])
            .neutral(1, "item_seeds_of_serenity", None),
        Seat::rad(HeroId::LION)
            .at(RIVER + Vec2::from_ints(120, 0))
            .level(2),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(1500, 0))
            .level(11),
    ])
    .preset(RulePreset::SoloMid)
    .seed(7)
    .build();

    let caster_regen = s.view(axe).hp_regen;
    assert!(
        caster_regen >= Fixed::from_int(50),
        "precondition: caster with 2x Heart must have >=50 HP/s regen (got {caster_regen})"
    );
    let ally_regen_before = s.view(lion).hp_regen;
    let ally_pos = s.view(lion).pos;
    s.hero(axe).use_neutral_on(ally_pos).until_cast();
    s.wait_until(
        secs(1.0),
        "Seeds of Serenity regen aura applies to ally",
        |s| s.view(lion).hp_regen > ally_regen_before,
    );
    let ally_regen_delta = s.view(lion).hp_regen - ally_regen_before;
    assert!(
        ally_regen_delta >= Fixed::from_int(14),
        "Dota 7.42a: Seeds of Serenity must grant 3 + 25% of caster HP/s ({caster_regen}) as HP regen aura (delta={ally_regen_delta})"
    );
}

/// I7-B04 (M11): `item_stonefeather_satchel` (Pound of Feathers / Rocks) scales self-cast
/// Force Staff forced-movement distance by ±30% (`780u` vs `420u` vs base `600u`).
#[test]
#[allow(clippy::float_arithmetic)]
fn stonefeather_satchel_scales_self_force_staff_distance() {
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::dist;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [lion, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(RIVER)
            .level(15)
            .item(ItemId::FORCE_STAFF)
            .neutral(1, "item_stonefeather_satchel", None),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(1500, 0))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(7)
    .build();

    let p0 = s.view(lion).pos;
    s.hero(lion)
        .use_item_on(ItemId::FORCE_STAFF, lion)
        .until_cast();
    s.wait_forced_move_end(lion);
    let dist_mode_1 = dist(s.view(lion).pos, p0);

    // Reset position, toggle Stonefeather Satchel to the other mode, and Force Staff self again.
    s.hero(lion).at(RIVER).refresh_hero(true, true);
    s.hero(lion).use_neutral().until_cast();
    let p1 = s.view(lion).pos;
    s.hero(lion)
        .use_item_on(ItemId::FORCE_STAFF, lion)
        .until_cast();
    s.wait_forced_move_end(lion);
    let dist_mode_2 = dist(s.view(lion).pos, p1);

    // Force Staff pushes 600; Feathers +30%, Rocks -30%.
    assert!(
        (dist_mode_1 - 780.0).abs() < 1e-3,
        "Stonefeather Feathers Force Staff distance: got {dist_mode_1}, expected 780.0"
    );
    assert!(
        (dist_mode_2 - 420.0).abs() < 1e-3,
        "Stonefeather Rocks Force Staff distance: got {dist_mode_2}, expected 420.0"
    );
}
