//! Protocol-only causal E2E migrations of `parity_v2_wave3b` (38 tests, Dota 7.42a build 6997).

use bota_core::{NeutralAbility, NeutralKind, effect_def, item_by_key};
use bota_proto::{
    AbilityId, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, ModifierSpec,
    ReplayRecord, ServerMsg, StatusFlags, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_EAST, ARENA_WEST, SeatHandle, SeatSpec, TestServer, master_key_for_neutral, ms, secs,
};

// ============================================================================
// shard_01 (4 tests)
// ============================================================================

#[test]
fn antimage_empowered_mana_break_blocks_arcane_blink_mana_gain() {
    let (mut s, [am, lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ANTIMAGE)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter()
                .refresh(),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_EAST)
                .item("item_arcane_blink"),
        ])
        .build();
    s.hero(am)
        .cast_on(AbilityId::ANTIMAGE_BLINK, Vec2::from_ints(8140, 5000))
        .until_cast_within(secs(1.0));
    s.hero(am)
        .attack(lina)
        .until_effect(lina, EffectId::EMPOWERED_MANA_BREAK_DEBUFF);
    s.hero(am).stop();
    let before = s.view(lina).mana;
    assert!(s.view(lina).max_mana - before > 20);
    // Wait past Blink's 3s damage cooldown while Empowered Mana Break (6s) is still active.
    s.advance(secs(3.1));
    assert!(
        s.view(lina)
            .has_effect(EffectId::EMPOWERED_MANA_BREAK_DEBUFF)
    );
    let dest = Vec2::from_ints(8400, 5000);
    s.hero(lina)
        .face_toward(dest)
        .use_item_on("item_arcane_blink", dest)
        .until_cast_within(secs(1.0));
    assert_eq!(s.view(lina).pos, dest);
    assert_eq!(s.view(lina).mana, before);
}

#[test]
fn ancient_apparition_ice_blast_credits_ally_who_crosses_shatter_threshold() {
    let (mut s, [aa, lina, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ANCIENT_APPARITION)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::radiant(HeroId::LINA)
                .at(Vec2::from_ints(8075, 5150))
                .learn(AbilityId::DRAGON_SLAVE, 1),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(8550, 5000)),
        ])
        .build();
    s.hero(aa)
        .control(aa, bota_proto::ControlKind::Disarm, secs(15.0));
    let axe_pos = s.view(axe).pos;
    s.hero(aa).face_toward(axe_pos);
    s.hero(aa).cast_on(AbilityId::ICE_BLAST, axe_pos);
    s.advance(secs(0.47));
    s.hero(aa)
        .cast(AbilityId::ICE_BLAST_RELEASE)
        .until_effect(axe, EffectId::ICE_BLAST);
    s.hero(axe).set_pools(20, 100);
    let axe_id = s.entity_of(aa, axe).unwrap();
    let lina_id = s.entity_of(aa, lina).unwrap();
    let mark = s.checkpoint();
    s.hero(lina)
        .at(axe_pos + Vec2::from_ints(-200, 0))
        .face_toward(axe_pos);
    s.hero(lina).cast_on(AbilityId::DRAGON_SLAVE, axe_pos);
    s.wait_for_death(axe, secs(1.2));
    let credit = s
        .events_for(aa)
        .since(mark)
        .all()
        .find_map(|e| match &e.kind {
            EventKind::Died {
                unit,
                credited_hero,
                ..
            } if *unit == axe_id => credited_hero.as_deref().copied(),
            _ => None,
        });
    assert_eq!(credit, Some(lina_id));
}

#[test]
fn arc_warden_tempest_double_cannot_proc_skull_basher() {
    let (mut s, [arc, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ARC_WARDEN)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_basher")
                .refresh(),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_EAST)
                .item("item_heart"),
        ])
        .build();
    s.hero(axe)
        .apply_modifier(
            axe,
            ModifierSpec {
                max_hp: 40_000,
                ..ModifierSpec::NOMINAL
            },
            secs(30.0),
        )
        .set_pools(100, 100);
    s.hero(arc)
        .cast_on(AbilityId::TEMPEST_DOUBLE, Vec2::from_ints(8100, 5000));
    let arc_id = s.view(arc).id;
    s.wait_until(secs(1.5), "Tempest Double spawned", |srv| {
        srv.try_controlled_unit(arc, |u| {
            u.hero == Some(HeroId::ARC_WARDEN) && u.id != arc_id
        })
        .is_some()
    });
    s.hero(arc).stop();
    let clone = s.controlled_unit(arc, |u| {
        u.hero == Some(HeroId::ARC_WARDEN) && u.id != arc_id
    });
    s.unit(clone).apply_modifier(
        clone,
        ModifierSpec {
            attack_speed: 600,
            physical_damage: 2500,
            ..ModifierSpec::NOMINAL
        },
        secs(24.0),
    );
    assert!(s.unit_view(clone).has_item(ItemId::SKULL_BASHER));
    let mark = s.checkpoint();
    s.unit(clone).attack(axe);
    let mut bash = false;
    for _ in 0..160 {
        s.advance(ms(100));
        if s.view(axe).has_effect(EffectId::BASHED) {
            bash = true;
            break;
        }
    }
    assert!(s.events_for(arc).since(mark).all().any(|e| matches!(
        e.kind,
        EventKind::Damaged { source: Some(src), .. } if src == clone.id()
    )));
    assert!(!bash);
}

#[test]
fn axe_counter_helix_scepter_keeps_enemy_attacks_against_other_heroes_intact() {
    let debuff = bota_core::EFFECTS
        .iter()
        .find(|e| e.key == "modifier_axe_counter_helix_damage_reduction")
        .unwrap()
        .id;
    let (mut s, [axe, tiny, lina]) = TestServer::builder()
        .arena_defaults()
        .seed(7)
        .master_key([7; 32])
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(Vec2::from_ints(8130, 5000))
                .level(18)
                .max_abilities()
                .scepter()
                .refresh(),
            SeatSpec::radiant(HeroId::TINY).at(Vec2::from_ints(8250, 5150)),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();
    s.hero(axe)
        .attack(lina)
        .until_effect_within(lina, debuff, secs(6.5));
    s.hero(axe).stop();
    let hit_damage = |srv: &mut TestServer, defender: SeatHandle| -> i32 {
        let m = srv.checkpoint();
        srv.hero(lina).attack(defender).until_hit_within(secs(2.0));
        srv.hero(lina).stop();
        assert!(srv.view(lina).has_effect(debuff));
        let lina_id = srv.entity_of(axe, lina).unwrap();
        let def_id = srv.entity_of(axe, defender).unwrap();
        srv.events_for(axe)
            .since(m)
            .all()
            .find_map(|e| match e.kind {
                EventKind::Damaged {
                    source: Some(by),
                    target: on,
                    inflictor: None,
                    amount,
                    ..
                } if by == lina_id && on == def_id => Some(amount),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(s.view(tiny).armor, Fixed::ZERO);
    // Tiny has 0 armor and 16 innate melee block; Lina's attack damage against Tiny is unreduced by Helix.
    let tiny_dmg = hit_damage(&mut s, tiny);
    let min_unreduced_tiny = s.view(lina).attack_damage_min - 16;
    assert!(
        tiny_dmg >= min_unreduced_tiny,
        "Helix debuff must not reduce Lina's attacks vs Tiny: {tiny_dmg} >= {min_unreduced_tiny}"
    );
    s.hero(lina).item("item_rapier");
    let floor = bota_core::mitigate(
        s.view(lina).attack_damage_min - 16,
        DamageKind::Physical,
        s.view(axe).armor,
        0,
    );
    let axe_dmg = hit_damage(&mut s, axe);
    assert!(
        axe_dmg < floor,
        "Helix reduces Lina's attacks vs Axe: {axe_dmg} < {floor}"
    );
}

// ============================================================================
// shard_02 (2 tests)
// ============================================================================

#[test]
fn bloodthorn_does_not_give_true_strike_to_another_players_hero() {
    let misses = |apply_soul_rend: bool| -> usize {
        let (mut s, [bh, sven, jugg]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::BOUNTY_HUNTER)
                    .at(ARENA_WEST)
                    .item("item_bloodthorn")
                    .refresh(),
                SeatSpec::dire(HeroId::SVEN)
                    .at(Vec2::from_ints(8380, 5000))
                    .item("item_butterfly")
                    .item("item_butterfly")
                    .item("item_butterfly"),
                SeatSpec::radiant(HeroId::JUGGERNAUT).at(Vec2::from_ints(8250, 5050)),
            ])
            .build();
        s.hero(jugg).apply_modifier(
            jugg,
            ModifierSpec {
                attack_speed: 1000,
                ..ModifierSpec::NOMINAL
            },
            secs(10.0),
        );
        if apply_soul_rend {
            s.hero(bh)
                .use_item_on("item_bloodthorn", sven)
                .until_cast_within(secs(1.0));
            assert!(s.view(sven).has_status(StatusFlags::SILENCED));
        } else {
            s.advance(secs(0.17));
        }
        let mark = s.checkpoint();
        s.hero(jugg).attack(sven);
        s.advance(secs(3.7));
        let jugg_id = s.view(jugg).id;
        let sven_id = s.entity_of(jugg, sven).unwrap();
        let launched = s
            .events_for(jugg)
            .since(mark)
            .all()
            .filter(|e| {
                matches!(
                    e.kind,
                    EventKind::AttackLaunched { attacker, target: Some(on) }
                        if attacker == jugg_id && on == sven_id
                )
            })
            .count();
        assert!(launched >= 6);
        s.events_for(jugg)
            .since(mark)
            .all()
            .filter(|e| {
                matches!(
                    e.kind,
                    EventKind::Missed { source: Some(by), target: on }
                        if by == jugg_id && on == sven_id
                )
            })
            .count()
    };
    assert!(misses(false) > 0);
    assert!(misses(true) > 0);
}

#[test]
fn bloodslinger_records_its_health_cost_as_self_hp_removal() {
    let item = item_by_key("item_bloodslinger").unwrap();
    let (mut s, [chen, sven]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::CHEN).at(ARENA_WEST).item(item),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(8380, 5000)),
        ])
        .build();
    let pos = s.view(sven).pos;
    let mark = s.checkpoint();
    s.hero(chen).use_item_on(item, pos);
    s.advance(secs(0.3));
    let is_cost = |e: &EventKind| {
        matches!(
            e,
            EventKind::Damaged {
                source: Some(src),
                target,
                amount: 100,
                kind: DamageKind::Pure,
                inflictor: Some(Inflictor::Item(used)),
                removal: true,
                ..
            } if src == target && *used == item
        )
    };
    let live = s
        .events_for(chen)
        .since(mark)
        .all()
        .any(|e| is_cost(&e.kind));
    let recorded = s.replay_records().iter().any(|rec| {
        matches!(rec, ReplayRecord::Msg(ServerMsg::Events { events, .. }) if events.iter().any(is_cost))
    });
    assert_eq!((live, recorded), (true, true));
}

// ============================================================================
// shard_03 (1 test)
// ============================================================================

#[test]
fn chipped_vest_returns_muertas_magical_attack_as_magical_damage() {
    let vest = item_by_key("item_chipped_vest").unwrap();
    let mk = master_key_for_neutral(1, HeroId::AXE, 7, 1, vest, None, false);
    let (mut s, [muerta, axe]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(7)
        .master_key(mk)
        .seats([
            SeatSpec::radiant(HeroId::MUERTA)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::PIERCE_THE_VEIL, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.hero(axe).craft_neutral_item(1, vest, None, false);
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

// ============================================================================
// shard_04 (4 tests)
// ============================================================================

fn devastator_tower_attack() -> (
    TestServer,
    SeatHandle,
    SeatHandle,
    bota_proto::EntityId,
    Fixed,
) {
    let tower_pos = Vec2::from_ints(10048, 10064);
    let (mut s, [drow, axe]) = TestServer::builder()
        .arena_defaults()
        .immortal_structures(false)
        .seats([
            SeatSpec::radiant(HeroId::DROW_RANGER)
                .at(tower_pos + Vec2::from_ints(-330, -220))
                .item("item_devastator"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let tower_dire_h = s.controlled_unit(axe, |u| {
        u.kind == UnitKind::Tower && u.team == Team::Dire && u.pos == tower_pos
    });
    let initial_mr = s.unit_view(tower_dire_h).magic_resist;
    let tower_rad = s.controlled_unit(drow, |u| u.kind == UnitKind::Tower && u.pos == tower_pos);
    let mark = s.checkpoint();
    s.hero(drow).attack(tower_rad);
    s.wait_until(secs(3.0), "normal attack hit tower", |srv| {
        srv.events_for(axe).since(mark).all().any(|e| {
            matches!(
                e.kind,
                EventKind::Damaged { target, inflictor: None, amount, .. }
                    if target == tower_dire_h.id() && amount > 0
            )
        })
    });
    s.hero(drow).stop();
    (s, drow, axe, tower_dire_h.id(), initial_mr)
}

#[test]
fn devastator_witch_blade_deals_reduced_periodic_damage_to_towers() {
    let (mut s, drow, axe, tower, _) = devastator_tower_attack();
    let item = item_by_key("item_devastator").unwrap();
    s.advance(secs(2.0));
    let beats: Vec<i32> = s
        .events_for(axe)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                kind: DamageKind::Magical,
                inflictor: Some(Inflictor::Item(src)),
                amount,
                ..
            } if target == tower && src == item => Some(amount),
            _ => None,
        })
        .collect();
    let tower_mr = s.view_of(axe).unit(tower).unwrap().magic_resist;
    let raw = s.view(drow).attributes.intelligence * Fixed::from_ratio(85 * 40, 10_000);
    let expected = (raw * (Fixed::ONE - tower_mr)).to_int();
    assert!(beats.iter().any(|&a| a > 0));
    assert!(beats.iter().all(|&a| (a - expected).abs() <= 1));
}

#[test]
fn devastator_magic_corruption_reduces_tower_magic_resistance() {
    let (s, _drow, axe, tower, initial_mr) = devastator_tower_attack();
    let unit = s.view_of(axe).unit(tower).unwrap();
    assert!(unit.has_effect(EffectId::DEVASTATOR_MAGIC_RESIST));
    assert!(unit.magic_resist < initial_mr);
}

#[test]
fn ember_sleight_scales_devastator_magic_corruption() {
    let (mut s, [ember, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::EMBER_SPIRIT)
                .at(ARENA_WEST)
                .learn(AbilityId::SLEIGHT_OF_FIST, 1)
                .item("item_devastator"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let baseline = s.view(axe).magic_resist;
    let origin = s.view(axe).pos;
    s.hero(ember)
        .cast_on(AbilityId::SLEIGHT_OF_FIST, origin)
        .until_effect(axe, EffectId::DEVASTATOR_MAGIC_RESIST);
    s.advance(ms(34));
    let expected = baseline - (Fixed::ONE - baseline) * Fixed::from_ratio(12, 100);
    assert!((s.view(axe).magic_resist.raw - expected.raw).abs() <= Fixed::from_ratio(1, 1000).raw);
}

#[test]
fn echo_sabre_second_strike_does_not_refresh_first_strike_slow() {
    let (mut s, [dk, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DRAGON_KNIGHT)
                .at(ARENA_WEST)
                .item("item_echo_sabre"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let mark = s.checkpoint();
    s.hero(dk).attack(axe);
    let hits = |srv: &TestServer| {
        srv.events_for(axe)
            .since(mark)
            .all()
            .filter(|e| {
                matches!(
                    e.kind,
                    EventKind::Damaged { target, inflictor: None, amount, .. }
                        if target == srv.view(axe).id && amount > 0
                )
            })
            .count()
    };
    let expiry = |srv: &TestServer| {
        srv.view(axe)
            .effect_remaining(EffectId::ECHO_SABRE_SLOW)
            .map(|r| srv.game_time() + r)
    };
    s.wait_until(secs(3.0), "first attack lands", |srv| hits(srv) >= 1);
    let first_exp = expiry(&s).expect("first attack applies Echo Sabre slow");
    s.wait_until(secs(1.0), "Echo Strike follow-up lands", |srv| {
        hits(srv) >= 2
    });
    assert!(expiry(&s).is_none_or(|e| e <= first_exp + ms(5)));
}

// ============================================================================
// shard_05 (6 tests)
// ============================================================================

#[test]
fn ogre_frostmage_ice_armor_slows_enemy_melee_attackers() {
    let (mut s, [axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item("item_helm_of_the_dominator"),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    let ogre = s.spawn_demo_neutral_at(
        axe,
        NeutralKind::OgreMagi,
        ARENA_WEST + Vec2::from_ints(0, 120),
    );
    s.hero(axe)
        .face_toward(ARENA_WEST + Vec2::from_ints(0, 120))
        .use_item_on("item_helm_of_the_dominator", ogre)
        .until_cast_within(secs(1.0));
    s.advance(ms(68));
    assert_eq!(s.unit_view(ogre).team, Team::Radiant);
    let armor0 = s.view(axe).armor;
    s.unit(ogre)
        .cast_on(NeutralAbility::IceArmor.id(), axe)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.5));
    assert!(s.view(axe).armor > armor0);
    assert!(
        s.view(axe)
            .effects
            .iter()
            .any(|e| { e.inflictor == Some(Inflictor::Ability(NeutralAbility::IceArmor.id())) })
    );
    let before = (s.view(sven).move_speed, s.view(sven).attack_speed);
    s.hero(sven).attack(axe).until_hit_within(secs(2.0));
    s.advance(ms(34));
    let after = (s.view(sven).move_speed, s.view(sven).attack_speed);
    assert!(after.0 < before.0 && after.1 < before.1);
}

#[test]
fn gyrocopter_flak_cannon_scales_diffusal_mana_burn_on_secondary_attacks() {
    let (mut s, [gyro, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GYROCOPTER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_diffusal_blade")
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(175, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(250, 100)),
        ])
        .build();
    s.hero(gyro)
        .cast(AbilityId::FLAK_CANNON)
        .until_cast_within(secs(0.5));
    s.hero(axe).refresh();
    s.hero(sven).refresh();
    let before = [s.view(axe).mana, s.view(sven).mana];
    let mark = s.checkpoint();
    s.hero(gyro).attack(axe);
    let (mut hit0, mut hit1) = (false, false);
    let (mut loss0, mut loss1) = (0, 0);
    for _ in 0..35 {
        if !hit0 && s.events_for(gyro).since(mark).damaged(axe).any() {
            hit0 = true;
            loss0 = before[0] - s.view(axe).mana;
        }
        if !hit1 && s.events_for(gyro).since(mark).damaged(sven).any() {
            hit1 = true;
            loss1 = before[1] - s.view(sven).mana;
        }
        if hit0 && hit1 {
            break;
        }
        s.advance(ms(34));
    }
    assert_eq!((hit0, hit1), (true, true));
    assert_eq!(loss0, 40);
    assert_eq!(loss1, 20);
}

#[test]
fn gyrocopter_flak_cannon_secondary_attacks_cannot_crit_with_daedalus() {
    let (mut s, [gyro, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .wtf(true)
        .seats([
            SeatSpec::radiant(HeroId::GYROCOPTER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_greater_crit")
                .refresh(),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(175, 0))
                .level(18),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(250, 100))
                .level(18),
        ])
        .build();
    for foe in [axe, sven] {
        s.hero(foe)
            .level(30)
            .item("item_heart")
            .item("item_heart")
            .item("item_heart")
            .apply_modifier(
                foe,
                ModifierSpec {
                    max_hp: 40_000,
                    ..ModifierSpec::NOMINAL
                },
                secs(20.0),
            )
            .refresh();
    }
    let mark = s.checkpoint();
    for _ in 0..3 {
        s.hero(axe).set_pools(100, 100);
        s.hero(sven).set_pools(100, 100);
        s.hero(gyro).cast(AbilityId::FLAK_CANNON);
        s.hero(gyro).attack(axe);
        s.advance(secs(4.0));
    }
    let gyro_id = s.view(gyro).id;
    let axe_id = s.entity_of(gyro, axe).unwrap();
    let sven_id = s.entity_of(gyro, sven).unwrap();
    let (mut p_crits, mut s_crits, mut s_hits) = (0, 0, 0);
    for e in s.events_for(gyro).since(mark).all() {
        if let EventKind::Damaged {
            source: Some(src),
            target,
            inflictor: None | Some(Inflictor::Ability(AbilityId::FLAK_CANNON)),
            critical,
            ..
        } = e.kind
            && src == gyro_id
        {
            if target == axe_id {
                p_crits += usize::from(critical);
            }
            if target == sven_id {
                s_hits += 1;
                s_crits += usize::from(critical);
            }
        }
    }
    assert!(p_crits > 0 && s_hits >= 8 && s_crits == 0);
}

#[test]
fn grimstroke_dark_portrait_uses_half_potency_for_the_cloned_diffusal_blade() {
    let (mut s, [grim, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_ultimate_scepter")
                .refresh(),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .item("item_diffusal_blade"),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(325, 0)),
        ])
        .build();
    s.hero(sven).refresh();
    s.hero(grim)
        .cast_on(AbilityId::DARK_PORTRAIT, axe)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.5), "Dark Portrait illusion", |srv| {
        srv.try_controlled_unit(grim, |u| {
            u.team == Team::Radiant && u.hero == Some(HeroId::AXE)
        })
        .is_some()
    });
    let illu = s.controlled_unit(grim, |u| {
        u.team == Team::Radiant && u.hero == Some(HeroId::AXE)
    });
    let before = s.view(sven).mana;
    let hp0 = s.view(sven).hp;
    s.unit(illu).attack(sven);
    s.wait_until(secs(2.0), "Portrait hits Sven", |srv| {
        srv.view(sven).hp < hp0
    });
    assert_eq!(before - s.view(sven).mana, 20);
}

#[test]
fn furion_treant_includes_hero_bonus_in_the_same_physical_attack() {
    let (mut s, [np, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::FURION)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(190, 0)),
        ])
        .build();
    let tree = ARENA_WEST + Vec2::from_ints(100, 0);
    s.plant_tree(np, tree);
    s.hero(np)
        .cast_on(AbilityId::FORCE_OF_NATURE, tree)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Treant summoned", |srv| {
        srv.try_controlled_unit(np, |u| {
            u.team == Team::Radiant && u.kind == UnitKind::Summon
        })
        .is_some()
    });
    let treant = s.controlled_unit(np, |u| {
        u.team == Team::Radiant && u.kind == UnitKind::Summon
    });
    let mark = s.checkpoint();
    s.unit(treant).attack(axe);
    s.advance(secs(2.4));
    let axe_id = s.entity_of(np, axe).unwrap();
    let (mut reg, mut bonus) = (0, 0);
    for e in s.events_for(np).since(mark).all() {
        if let EventKind::Damaged {
            source: Some(src),
            target,
            kind: DamageKind::Physical,
            inflictor,
            ..
        } = e.kind
            && src == treant.id()
            && target == axe_id
        {
            match inflictor {
                None => reg += 1,
                Some(Inflictor::Ability(AbilityId::FORCE_OF_NATURE)) => bonus += 1,
                _ => {}
            }
        }
    }
    assert!(reg > 0 && bonus == 0);
}

#[test]
fn gyrocopter_flak_cannon_attributes_secondary_damage_to_the_ability() {
    let (mut s, [gyro, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GYROCOPTER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(175, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(250, 100)),
        ])
        .build();
    s.hero(gyro).cast(AbilityId::FLAK_CANNON);
    let mark = s.checkpoint();
    s.hero(gyro).attack(axe).until_hit_within(secs(1.5));
    s.wait_until(secs(1.0), "Flak secondary hit Sven", |srv| {
        srv.events_for(gyro)
            .since(mark)
            .damaged(sven)
            .kind(DamageKind::Physical)
            .any()
    });
    let gyro_id = s.view(gyro).id;
    let sven_id = s.entity_of(gyro, sven).unwrap();
    let infl = s
        .events_for(gyro)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Damaged {
                source: Some(src),
                target,
                kind: DamageKind::Physical,
                inflictor,
                ..
            } if src == gyro_id && target == sven_id => Some(inflictor),
            _ => None,
        });
    assert_eq!(infl, Some(Some(Inflictor::Ability(AbilityId::FLAK_CANNON))));
}

// ============================================================================
// shard_06 (2 tests)
// ============================================================================

#[test]
fn kunkka_admirals_rum_triggers_when_a_tower_hit_crosses_the_threshold() {
    let tower_pos = Vec2::from_ints(10048, 10064);
    let (mut s, [kunkka, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA).at(tower_pos + Vec2::from_ints(-220, 0)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let tower = s.controlled_unit(kunkka, |u| {
        u.kind == UnitKind::Tower && u.team == Team::Dire && u.pos == tower_pos
    });
    s.hero(kunkka).set_pools(66, 100);
    let mark = s.checkpoint();
    let kunkka_id = s.view(kunkka).id;
    s.wait_until(secs(3.5), "tower hits Kunkka", |srv| {
        srv.events_for(kunkka).since(mark).all().any(|e| matches!(
            e.kind,
            EventKind::Damaged { source: Some(from), target, .. } if from == tower.id() && target == kunkka_id
        ))
    });
    assert!(s.view(kunkka).hp * 100 < s.view(kunkka).max_hp * 65);
    assert!(s.view(kunkka).has_effect(EffectId::GHOSTSHIP_RUM_ABSORB));
}

#[test]
fn kez_raptor_dance_does_not_cleave_through_battle_fury() {
    let (mut s, [kez, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KEZ)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_bfury")
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(325, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(550, 0)),
        ])
        .build();
    let mark = s.checkpoint();
    s.hero(kez).cast(AbilityId::RAPTOR_DANCE);
    s.advance(secs(4.0));
    s.events_for(kez)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::RAPTOR_DANCE)
        .assert_any();
    s.events_for(kez)
        .since(mark)
        .damaged(sven)
        .by_item("item_bfury")
        .assert_none();
}

// ============================================================================
// shard_07 (2 tests)
// ============================================================================

#[test]
fn hand_of_midas_reports_transmute_as_item_attributed_hp_removal() {
    let (mut s, [fv, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::FACELESS_VOID)
                .at(ARENA_WEST)
                .item("item_hand_of_midas"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(1000, 0)),
        ])
        .build();
    let troll = s.spawn_demo_neutral_at(
        fv,
        NeutralKind::DarkTroll,
        ARENA_WEST + Vec2::from_ints(175, 0),
    );
    let mark = s.checkpoint();
    s.hero(fv)
        .use_item_on("item_hand_of_midas", troll)
        .until_cast_within(secs(1.0));
    s.wait_for_unit_gone(troll, secs(0.5));
    let dmg: Vec<_> = s
        .events_for(fv)
        .since(mark)
        .all()
        .take_while(|e| !matches!(e.kind, EventKind::Died { unit, .. } if unit == troll.id()))
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                inflictor,
                removal,
                ..
            } if target == troll.id() => Some((inflictor, removal)),
            _ => None,
        })
        .collect();
    assert_eq!(
        dmg,
        vec![(Some(Inflictor::Item(ItemId::HAND_OF_MIDAS)), true)]
    );
}

#[test]
fn black_drake_aura_amplifies_banes_pure_brain_sap() {
    let sap = |drake_present: bool| -> i32 {
        let (mut s, [bane, axe]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::BANE)
                    .at(ARENA_WEST)
                    .learn(AbilityId::BRAIN_SAP, 1),
                SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
            ])
            .build();
        s.start_game();
        if drake_present {
            let near = s.view(axe).pos + Vec2::from_ints(0, 165);
            let _ = s.spawn_demo_neutral_at(bane, NeutralKind::BlackDrake, near);
            s.wait_until(secs(0.5), "Black Drake aura on Axe", |srv| {
                srv.view(axe).effects.iter().any(|e| {
                    effect_def(e.id)
                        .is_some_and(|d| d.key == "modifier_black_drake_magic_amplification")
                })
            });
        }
        let mark = s.checkpoint();
        s.hero(bane)
            .cast_on(AbilityId::BRAIN_SAP, axe)
            .until_cast_within(secs(1.0));
        s.events_for(bane)
            .since(mark)
            .damaged(axe)
            .kind(DamageKind::Pure)
            .by_ability(AbilityId::BRAIN_SAP)
            .amounts()[0]
    };
    let base = sap(false);
    let amp = sap(true);
    assert!(
        amp > base,
        "Black Drake aura amplifies Brain Sap: {base} -> {amp}"
    );
}

// ============================================================================
// shard_08 (4 tests)
// ============================================================================

#[test]
fn hydras_breath_split_projectile_applies_miasma_to_the_secondary_target() {
    let hydra = item_by_key("item_hydras_breath").unwrap();
    let (mut s, [viper, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VIPER).at(ARENA_WEST).item(hydra),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(220, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(330, 60)),
        ])
        .build();
    let mark = s.checkpoint();
    s.hero(viper).attack(axe);
    s.wait_until(secs(12.0), "Hydra split projectile hit Sven", |srv| {
        srv.events_for(sven)
            .since(mark)
            .damaged(sven)
            .kind(DamageKind::Physical)
            .by_item(hydra)
            .any()
    });
    assert!(s.view(sven).has_effect(EffectId::HYDRAS_BREATH_POISON));
}

#[test]
fn infused_raindrop_does_not_spend_charges_on_jidi_pollen_bag_hp_removal() {
    let bag = item_by_key("item_jidi_pollen_bag").unwrap();
    let mk = master_key_for_neutral(0, HeroId::AXE, 7, 2, bag, None, false);
    let (mut s, [axe, sven]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(7)
        .master_key(mk)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::UNDYING)
                .at(ARENA_WEST + Vec2::from_ints(160, 0))
                .level(30)
                .learn(AbilityId::FLESH_GOLEM, 3)
                .item("item_infused_raindrop")
                .item("item_heart")
                .item("item_heart")
                .item("item_heart")
                .item("item_heart")
                .item("item_heart"),
        ])
        .build();
    s.hero(sven)
        .cast(AbilityId::FLESH_GOLEM)
        .until_effect(sven, EffectId::FLESH_GOLEM);
    s.hero(sven).set_pools(100, 100);
    s.hero(axe).craft_neutral_item(2, bag, None, false);
    let charges_before = s.view(sven).item("item_infused_raindrop").charges;
    let mark = s.checkpoint();
    s.hero(axe).use_neutral();
    s.advance(secs(2.3));
    assert!(s.view(sven).max_hp > 9000);
    let sven_id = s.view(sven).id;
    assert!(s.events_for(sven).since(mark).all().any(|e| matches!(
        e.kind,
        EventKind::Damaged { target, inflictor: Some(Inflictor::Item(it)), removal: true, .. }
            if target == sven_id && it == bag
    )));
    assert_eq!(
        s.view(sven).item("item_infused_raindrop").charges,
        charges_before
    );
}

#[test]
fn imp_claw_critical_multiplier_includes_dormant_curio_potency() {
    let crit_dmg = |curio: bool| -> i32 {
        let claw = item_by_key("item_imp_claw").unwrap();
        let mk = master_key_for_neutral(0, HeroId::AXE, 7, 2, claw, None, curio);
        let (mut s, [axe, sven]) = TestServer::builder()
            .arena_defaults()
            .neutral_items(true)
            .seed(7)
            .master_key(mk)
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(110, 0)),
            ])
            .build();
        s.hero(axe).craft_neutral_item(2, claw, None, curio);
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
fn shadow_blade_backstab_does_not_add_damage_to_the_first_attack_on_a_tower() {
    let tower_dmg = |shadow_walk: bool| -> i32 {
        let (mut s, [axe, _sven]) = TestServer::builder()
            .arena_defaults()
            .immortal_structures(false)
            .seats([
                SeatSpec::radiant(HeroId::AXE)
                    .at(ARENA_WEST)
                    .item("item_invis_sword"),
                SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
            ])
            .build();
        let tower = s
            .view_of(axe)
            .units()
            .filter(|u| u.kind == UnitKind::Tower && u.team == Team::Dire)
            .min_by_key(|u| u.pos.distance_squared(ARENA_WEST))
            .unwrap();
        let (tower_id, tower_pos) = (tower.id, tower.pos);
        let tower_h = s.unit_handle(axe, tower_id);
        s.hero(axe)
            .at(tower_pos - Vec2::from_ints(175, 0))
            .invulnerable(true);
        if shadow_walk {
            s.hero(axe).use_item("item_invis_sword");
        }
        s.advance(secs(1.0));
        assert_eq!(
            s.view(axe).effects.iter().any(|e| {
                effect_def(e.id)
                    .is_some_and(|d| d.key == "modifier_item_invisibility_edge_windwalk")
            }),
            shadow_walk
        );
        let mark = s.checkpoint();
        s.hero(axe).attack(tower_h);
        s.advance(secs(1.5));
        let axe_id = s.view(axe).id;
        s.events_for(axe)
            .since(mark)
            .all()
            .find_map(|e| match e.kind {
                EventKind::Damaged {
                    source: Some(src),
                    target,
                    amount,
                    kind: DamageKind::Physical,
                    ..
                } if src == axe_id && target == tower_id => Some(amount),
                _ => None,
            })
            .expect("Axe hit tower")
    };
    let ordinary = tower_dmg(false);
    let from_sw = tower_dmg(true);
    assert!(
        from_sw <= ordinary + 6,
        "ordinary={ordinary}, shadow_walk={from_sw}"
    );
}

// ============================================================================
// shard_09 (1 test)
// ============================================================================

#[test]
fn pangolier_fortune_reduces_brewmaster_fire_stance_crit_proc_chance() {
    let crits = |defender: HeroId| -> usize {
        let (mut s, [brew, foe]) = TestServer::builder()
            .arena_defaults()
            .wtf(true)
            .seed(3)
            .master_key([3; 32])
            .seats([
                SeatSpec::radiant(HeroId::BREWMASTER)
                    .at(ARENA_WEST)
                    .level(8)
                    .max_abilities(),
                SeatSpec::dire(defender).at(ARENA_WEST + Vec2::from_ints(170, 0)),
            ])
            .build();
        s.hero(brew).cast(AbilityId::DRUNKEN_BRAWLER);
        s.advance(secs(0.27));
        let storm_as = s.view(brew).attack_speed;
        s.hero(brew).cast(AbilityId::DRUNKEN_BRAWLER);
        s.advance(secs(0.27));
        assert!(s.view(brew).attack_speed > storm_as);
        s.hero(brew).apply_modifier(
            brew,
            ModifierSpec {
                physical_damage: 2500,
                attack_speed: 600,
                ..ModifierSpec::NOMINAL
            },
            secs(40.0),
        );
        s.hero(foe)
            .apply_modifier(
                foe,
                ModifierSpec {
                    max_hp: 40_000,
                    ..ModifierSpec::NOMINAL
                },
                secs(40.0),
            )
            .set_pools(100, 100);
        let mark = s.checkpoint();
        s.hero(brew).attack(foe);
        s.advance(secs(28.0));
        let from = s.view(brew).id;
        let to = s.entity_of(brew, foe).unwrap();
        let attacks: Vec<bool> = s
            .events_for(brew)
            .since(mark)
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Damaged {
                    source: Some(src),
                    target,
                    critical,
                    inflictor: None,
                    ..
                } if src == from && target == to => Some(critical),
                _ => None,
            })
            .take(60)
            .collect();
        assert_eq!(attacks.len(), 60);
        attacks.into_iter().filter(|&c| c).count()
    };
    let ordinary = crits(HeroId::AXE);
    let pango = crits(HeroId::PANGOLIER);
    assert!(pango < ordinary, "Axe={ordinary}/60, Pangolier={pango}/60");
}

// ============================================================================
// shard_10 (2 tests)
// ============================================================================

#[test]
fn orb_of_corrosion_does_not_amplify_desolators_first_attack() {
    let strike = |with_corr: bool| {
        let mut sven_spec = SeatSpec::radiant(HeroId::SVEN)
            .at(ARENA_WEST)
            .item("item_desolator");
        if with_corr {
            sven_spec = sven_spec.item("item_orb_of_corrosion");
        }
        let (mut s, [sven, axe]) = TestServer::builder()
            .arena_defaults()
            .seats([
                sven_spec,
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(430, 0)),
            ])
            .build();
        let atk = s.view(sven).attack_damage;
        let armor0 = s.view(axe).armor;
        let mark = s.checkpoint();
        s.hero(sven).attack(axe).until_hit_within(secs(2.0));
        let hit_cut = armor0 - s.view(axe).armor;
        let axe_id = s.view(axe).id;
        let dmg = s
            .events_for(axe)
            .since(mark)
            .all()
            .find_map(|e| match e.kind {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: None,
                    ..
                } if target == axe_id && amount > 0 => Some(amount),
                _ => None,
            })
            .unwrap();
        s.advance(ms(34));
        let settled_cut = armor0 - s.view(axe).armor;
        (atk, hit_cut, settled_cut, dmg)
    };
    let (a0, h0, s0, d0) = strike(false);
    let (a1, h1, s1, d1) = strike(true);
    assert_eq!(a0, a1);
    assert_eq!(s0, s1);
    assert_eq!((d1, h1), (d0, h0));
}

#[test]
fn pugna_nether_ward_zaps_battery_assault_but_allows_pavise() {
    let (mut s, [pugna, cw, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .learn(AbilityId::NETHER_WARD, 1),
            SeatSpec::dire(HeroId::RATTLETRAP)
                .at(ARENA_WEST + Vec2::from_ints(450, 0))
                .learn(AbilityId::BATTERY_ASSAULT, 1)
                .item("item_pavise"),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(550, 150)),
        ])
        .build();
    s.hero(pugna)
        .cast_on(AbilityId::NETHER_WARD, ARENA_WEST + Vec2::from_ints(110, 0));
    s.wait_until(secs(1.0), "Nether Ward stands", |srv| {
        srv.view_of(pugna).units().any(|u| {
            u.effects
                .iter()
                .any(|e| e.id == EffectId::PUGNA_NETHER_WARD)
        })
    });
    let mark = s.checkpoint();
    s.hero(cw)
        .use_item_on("item_pavise", sven)
        .until_effect(sven, EffectId(182));
    assert_eq!(
        s.events_for(cw)
            .since(mark)
            .damaged(cw)
            .by_ability(AbilityId::NETHER_WARD)
            .count(),
        0
    );
    s.hero(cw).cast(AbilityId::BATTERY_ASSAULT);
    s.wait_until(secs(1.0), "Nether Ward zaps Clockwerk", |srv| {
        srv.events_for(cw)
            .since(mark)
            .damaged(cw)
            .by_ability(AbilityId::NETHER_WARD)
            .any()
    });
}

// ============================================================================
// shard_11 (4 tests)
// ============================================================================

#[test]
fn shadow_demon_demonic_purge_end_damage_hits_disrupted_target() {
    let (mut s, [sd, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_DEMON)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::DISRUPTION, 1)
                .learn(AbilityId::DEMONIC_PURGE, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    s.disarm_all(&[sd], secs(10.0));
    let mark = s.checkpoint();
    s.hero(sd).cast_on(AbilityId::DEMONIC_PURGE, axe);
    s.advance(secs(110.0 / 30.0));
    s.hero(sd).cast_on(AbilityId::DISRUPTION, axe);
    s.advance(secs(40.0 / 30.0));
    assert!(!s.view(axe).has_world_body());
    assert!(s.entity_of(sd, axe).is_none());
    s.advance(secs(70.0 / 30.0));
    assert_eq!(
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by_ability(AbilityId::DEMONIC_PURGE)
            .amounts(),
        vec![219]
    );
    s.events_for(sd)
        .since(mark)
        .damaged_any()
        .by_ability(AbilityId::DEMONIC_PURGE)
        .assert_none();
}

#[test]
fn shadow_demon_disseminate_reflects_pre_mitigation_damage() {
    let (mut s, [sd, axe, lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_DEMON)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::DISSEMINATE, 4),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .item("item_cloak")
                .item("item_pipe")
                .item("item_glimmer_cape")
                .item("item_mage_slayer"),
            SeatSpec::dire(HeroId::LINA).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();
    s.hero(sd)
        .cast_on(AbilityId::DISSEMINATE, axe)
        .until_cast_within(secs(1.0));
    let lina_hp0 = s.view(lina).hp;
    s.hero(sd).damage_on(axe, 1000, DamageKind::Magical);
    s.advance(secs(0.17));
    assert!(lina_hp0 - s.view(lina).hp >= 220);
}

#[test]
fn shadow_demon_disseminate_hp_removal_does_not_mute_blink_dagger() {
    let (mut s, [sd, axe, lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_DEMON)
                .at(ARENA_WEST)
                .learn(AbilityId::DISSEMINATE, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(350, 0))
                .item("item_blink"),
        ])
        .build();
    s.hero(sd)
        .cast_on(AbilityId::DISSEMINATE, axe)
        .until_cast_within(secs(1.0));
    let mark = s.checkpoint();
    s.hero(sd).damage_on(axe, 400, DamageKind::Pure);
    s.advance(secs(0.1));
    let lina_id = s.view(lina).id;
    let removal = s
        .events_for(lina)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(AbilityId::DISSEMINATE)),
                amount,
                removal,
                ..
            } if target == lina_id && amount > 0 => Some(removal),
            _ => None,
        });
    let blink = s.view(lina).item("item_blink");
    assert_eq!(
        (removal, blink.cooldown_left, blink.mute_left),
        (Some(true), 0, 0)
    );
}

// ============================================================================
// shard_12 (3 tests)
// ============================================================================

#[test]
fn sniper_assassinate_uses_bonus_potency_on_desolator_corruption() {
    let (mut s, [sniper, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_desolator")
                .refresh(),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(1350, 0))
                .level(18),
        ])
        .build();
    let armor0 = s.view(axe).armor;
    s.hero(sniper)
        .cast_on(AbilityId::ASSASSINATE, axe)
        .until_effect(axe, EffectId::DESOLATOR_CORRUPTION);
    assert_eq!(armor0 - s.view(axe).armor, Fixed::from_int(9));
}

#[test]
fn skywrath_shield_of_the_scion_does_not_trigger_from_dagon() {
    let (mut s, [sky, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SKYWRATH_MAGE)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_dagon")
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    let mark = s.checkpoint();
    s.hero(sky)
        .use_item_on("item_dagon", axe)
        .until_damage_on(axe);
    s.events_for(sky)
        .since(mark)
        .damaged(axe)
        .by_item("item_dagon")
        .assert_any();
    assert!(
        !s.view(sky)
            .has_effect(EffectId::SHIELD_OF_THE_SCION_BARRIER)
    );
}

#[test]
fn serrated_shiv_procs_with_true_strike_through_tinker_laser_blind() {
    let shiv = item_by_key("item_serrated_shiv").unwrap();
    let mk = master_key_for_neutral(0, HeroId::AXE, 7, 3, shiv, None, false);
    let (mut s, [axe, tinker]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(7)
        .master_key(mk)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::TINKER)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(18)
                .max_abilities()
                .refresh(),
        ])
        .build();
    s.hero(axe).craft_neutral_item(3, shiv, None, false);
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

// ============================================================================
// shard_13 (1 test)
// ============================================================================

#[test]
fn techies_blast_off_reports_its_nonlethal_pure_self_damage_live_and_in_team_replay() {
    let (mut s, [tech, _axe]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::TECHIES)
                .at(ARENA_WEST)
                .learn(AbilityId::BLAST_OFF, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(450, 0)),
        ])
        .build();
    let before = s.view(tech).hp;
    let mark = s.checkpoint();
    s.hero(tech)
        .cast_on(AbilityId::BLAST_OFF, ARENA_WEST + Vec2::from_ints(350, 0));
    s.advance(secs(2.0));
    let after = s.view(tech).hp;
    assert!(0 < after && after < before);
    let self_dmg = |e: &EventKind| {
        matches!(
            e,
            EventKind::Damaged {
                source: Some(src),
                target,
                amount,
                kind: DamageKind::Pure,
                inflictor: Some(Inflictor::Ability(AbilityId::BLAST_OFF)),
                ..
            } if src == target && *amount > 0
        )
    };
    let live = s
        .events_for(tech)
        .since(mark)
        .all()
        .filter(|e| self_dmg(&e.kind))
        .count();
    let replay = s
        .project_replay_events(Team::Radiant)
        .into_iter()
        .filter(|e| self_dmg(&e.kind))
        .count();
    assert_eq!((live, replay), (1, 1));
}

// ============================================================================
// shard_14 (1 test)
// ============================================================================

#[test]
fn swift_blink_uses_a_damage_mute_without_resetting_its_cooldown() {
    let (mut s, [axe, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item("item_swift_blink"),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(18)
                .max_abilities()
                .refresh(),
        ])
        .build();
    s.hero(lion)
        .cast_on(AbilityId::FINGER_OF_DEATH, axe)
        .until_damage_on(axe);
    let swift = s.view(axe).item("item_swift_blink");
    assert_eq!((swift.mute_left > 0, swift.cooldown_left), (true, 0));
}

// ============================================================================
// shard_15 (1 test)
// ============================================================================

#[test]
fn focus_fire_scales_desolator_corruption_to_seventy_five_percent() {
    let (mut s, [wr, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WINDRUNNER)
                .at(ARENA_WEST)
                .level(6)
                .max_abilities()
                .item("item_desolator")
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let before = s.view(axe).armor;
    s.hero(wr)
        .cast_on(AbilityId::FOCUSFIRE, axe)
        .until_effect(axe, EffectId::DESOLATOR_CORRUPTION);
    assert_eq!(before - s.view(axe).armor, Fixed::from_ratio(9, 2));
}
