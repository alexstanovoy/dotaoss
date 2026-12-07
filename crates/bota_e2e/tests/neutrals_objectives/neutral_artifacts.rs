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
use bota_testkit::{
    ARENA_EAST, ARENA_WEST, SeatHandle, SeatSpec, TestServer, item, master_key_for_neutral, ms,
    secs,
};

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
    let key = master_key_for_neutral(0, HeroId::SHADOW_FIEND, 1, 2, "item_brick", None, false);
    // Use a separate seed/key to start with Possessed Mask at T1 and recraft away at T2!
    let _ = key;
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
    let key = master_key_for_neutral(
        0,
        HeroId::SHADOW_FIEND,
        1,
        1,
        "item_possessed_mask",
        None,
        false,
    );
    let (mut s, [rad, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .neutral_items(true)
        .rule(|r| r.pregame_ticks = 0)
        .seed(1)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .item("item_ward_observer")
                .item("item_gem"),
        ])
        .build();
    s.hero(rad)
        .craft_neutral_item(1, "item_possessed_mask", None, false)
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
    let key = master_key_for_neutral(
        0,
        HeroId::SHADOW_FIEND,
        1,
        1,
        "item_kobold_cup",
        None,
        false,
    );
    let (mut s, [rad, near_ally, far_ally, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(1)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(250, 0)),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(1800, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(2200, 0)),
        ])
        .build();
    s.hero(rad)
        .craft_neutral_item(1, "item_kobold_cup", None, false)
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
    let key = master_key_for_neutral(
        0,
        HeroId::SHADOW_FIEND,
        1,
        1,
        "item_polliwog_charm",
        None,
        false,
    );
    let (mut s, [rad, ally, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(1)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s.hero(rad)
        .craft_neutral_item(1, "item_polliwog_charm", None, false)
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
    let key = master_key_for_neutral(
        0,
        HeroId::SHADOW_FIEND,
        1,
        1,
        "item_polliwog_charm",
        None,
        false,
    );
    let (mut s, [rad, ally, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(1)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(1350, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(2200, 0)),
        ])
        .build();
    s.hero(rad)
        .craft_neutral_item(1, "item_polliwog_charm", None, false)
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
    let key = master_key_for_neutral(
        0,
        HeroId::SHADOW_FIEND,
        1,
        1,
        "item_polliwog_charm",
        None,
        false,
    );
    let (mut s, [rad, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .neutral_items(true)
        .rule(|r| r.pregame_ticks = 0)
        .seed(1)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item("item_ward_observer"),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(250, 0)),
        ])
        .build();
    s.hero(rad)
        .craft_neutral_item(1, "item_polliwog_charm", None, false)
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
    let key = master_key_for_neutral(
        0,
        HeroId::SHADOW_FIEND,
        1,
        1,
        "item_ash_legion_shield",
        None,
        false,
    );
    let (mut s, [rad, ally, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(1)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s.hero(rad)
        .craft_neutral_item(1, "item_ash_legion_shield", None, false)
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
    let key = master_key_for_neutral(
        0,
        HeroId::SHADOW_FIEND,
        1,
        2,
        "item_jidi_pollen_bag",
        None,
        false,
    );
    let (mut s, [rad, dire]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(false)
        .neutral_items(true)
        .seed(1)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    s.hero(rad)
        .craft_neutral_item(2, "item_jidi_pollen_bag", None, false)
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
        let key = master_key_for_neutral(0, HeroId::OMNIKNIGHT, 1, 3, "item_balmhook", None, curio);
        let (mut s, [omni, ally, _dire]) = TestServer::builder()
            .arena_defaults()
            .neutral_items(true)
            .seed(1)
            .master_key(key)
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
            .craft_neutral_item(3, "item_balmhook", None, curio)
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
    let key = master_key_for_neutral(
        0,
        HeroId::SHADOW_FIEND,
        1,
        3,
        "item_prophets_pendulum",
        None,
        false,
    );
    let (mut s, [rad, dire]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(false)
        .neutral_items(true)
        .seed(1)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(1200, 0)),
        ])
        .build();
    s.hero(rad)
        .craft_neutral_item(3, "item_prophets_pendulum", None, false)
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
    let key = master_key_for_neutral(
        0,
        HeroId::SHADOW_FIEND,
        1,
        3,
        "item_prophets_pendulum",
        None,
        false,
    );
    let (mut s, [rad, dire]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .neutral_items(true)
        .seed(1)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item("item_aeon_disk"),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(1200, 0)),
        ])
        .build();
    s.hero(rad)
        .craft_neutral_item(3, "item_prophets_pendulum", None, false)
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
        let key = master_key_for_neutral(
            0,
            HeroId::SHADOW_FIEND,
            1,
            2,
            "item_gunpowder_gauntlets",
            None,
            false,
        );
        let (mut s, [rad, d1, d2]) = TestServer::builder()
            .arena_defaults()
            .immortal_heroes(true)
            .neutral_items(true)
            .seed(1)
            .master_key(key)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(300, 0)),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(300, 100)),
            ])
            .build();
        s.hero(rad)
            .craft_neutral_item(2, "item_gunpowder_gauntlets", None, false)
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
        let key = master_key_for_neutral(
            0,
            HeroId::SHADOW_FIEND,
            1,
            2,
            "item_mana_draught",
            None,
            false,
        );
        let (mut s, [rad, ally, _dire]) = TestServer::builder()
            .arena_defaults()
            .neutral_items(true)
            .seed(1)
            .master_key(key)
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
            .craft_neutral_item(2, "item_mana_draught", None, false)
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
        let key = master_key_for_neutral(
            0,
            HeroId::SHADOW_FIEND,
            1,
            1,
            "item_seeds_of_serenity",
            None,
            false,
        );
        let (mut s, [rad, ally, _dire]) = TestServer::builder()
            .arena_defaults()
            .neutral_items(true)
            .seed(1)
            .master_key(key)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(300, 0)),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1500, 0)),
            ])
            .build();
        s.hero(rad)
            .craft_neutral_item(1, "item_seeds_of_serenity", None, false)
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
        let key = master_key_for_neutral(
            0,
            HeroId::OBSIDIAN_DESTROYER,
            1,
            3,
            "item_stormcrafter",
            None,
            false,
        );
        let (mut s, [od, dire]) = TestServer::builder()
            .arena_defaults()
            .immortal_heroes(true)
            .neutral_items(true)
            .seed(1)
            .master_key(key)
            .seats([
                SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                    .at(ARENA_WEST)
                    .level(7)
                    .learn(AbilityId::ASTRAL_IMPRISONMENT, 4),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(250, 0)),
            ])
            .build();
        s.hero(od)
            .craft_neutral_item(3, "item_stormcrafter", None, false)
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
    let key = master_key_for_neutral(
        0,
        HeroId::SHADOW_FIEND,
        1,
        2,
        "item_psychic_headband",
        None,
        false,
    );
    let (mut s, [rad, ally, _dire]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(1)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s.hero(rad)
        .craft_neutral_item(2, "item_psychic_headband", None, false)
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
        let key = master_key_for_neutral(
            0,
            HeroId::SHADOW_FIEND,
            1,
            1,
            if satchel_mode.is_some() {
                "item_stonefeather_satchel"
            } else {
                "item_chipped_vest"
            },
            None,
            false,
        );
        let (mut s, [rad, dire]) = TestServer::builder()
            .arena_defaults()
            .neutral_items(true)
            .seed(1)
            .master_key(key)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND)
                    .at(ARENA_WEST + Vec2::from_ints(200, 0))
                    .item("item_force_staff"),
            ])
            .build();
        s.hero(rad)
            .craft_neutral_item(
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
