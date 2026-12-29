//! Non-oracle-replayable legacy tests for Shadow Fiend:
//! - Fog of war / spectator `CastView` / projectile wire checks (`.with_fog()`, `.with_spectator()`).
//! - Tower & ward immunity and `GUARDED` tower aura + `WorldView` wire roundtrip (`nearest_tower`).
//! - Fountain shop Mango buying & ground loot pickup (`fountain_pos`, `buy`, `loot`).
//! - 257-hit stack saturation & 100%/99% MR `ModifierSpec` & `RejectReason::*` checks.
//! - Neutral Timeless enhancement (`equip_neutral`) and dual-server determinism trace.

use dotaoss_core::item_by_key;
use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, ActionPhase, ControlKind, EffectId as Ef, EntityId, EventKind,
    Fixed, HeroId, Inflictor, ItemId, LEN_PREFIX, ModifierSpec, Order, RejectReason, StatusFlags,
    Target, Team, UnitKind, Vec2, WorldView, decode_payload, encode_frame_to_vec,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, Checkpoint, DurationExt, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset,
};

fn sf_duel(lvl: u8, skills: &[(Ab, u8)], foe: HeroId, dx: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(lvl)
            .skills(skills)
            .facing(arena_east(dx.max(450))),
        Seat::dire(foe).east(dx),
    ])
    .facing_each_other()
    .passive()
    .build()
}

fn spawn_raze_creep(s: &mut TestServer, sf: SeatHandle, pos: Vec2, tanky: bool) -> UnitHandle {
    let c = s.spawn_demo_melee_creep(sf, Team::Dire, pos);
    s.unit(c).root_self(30.s()).disarm_self(30.s());
    if tanky {
        s.hero(sf).apply_modifier(
            c,
            ModifierSpec {
                max_hp: 40_000,
                ..ModifierSpec::NOMINAL
            },
            30.s(),
        );
    }
    c
}

fn raze_stacks_on(s: &TestServer, unit: SeatHandle) -> u32 {
    s.view(unit).effect_stacks(Ef::SHADOWRAZE).unwrap_or(0)
}

fn raze_burns_on(
    s: &TestServer,
    viewer: SeatHandle,
    mark: Checkpoint,
    target: EntityId,
) -> Vec<i32> {
    s.events_for(viewer)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target: t,
                amount,
                inflictor: Some(Inflictor::Ability(Ab::RAZE_NEAR | Ab::RAZE_MID | Ab::RAZE_FAR)),
                ..
            } if t == target => Some(amount),
            _ => None,
        })
        .collect()
}

fn give_souls(s: &mut TestServer, sf: SeatHandle, foe: SeatHandle, count: u32) {
    let saved = s.view(foe).pos;
    for _ in 0..(count / 4) {
        s.hero(sf).destroy(foe);
        s.wait_death(foe);
        s.hero(foe).respawn();
        s.wait_respawn(foe);
        s.hero(foe).at(saved);
    }
    for _ in 0..(count % 4) {
        let c = s.spawn_demo_melee_creep(sf, Team::Dire, s.view(sf).pos + Vec2::from_ints(200, 0));
        s.hero(sf).destroy(c);
        s.wait_gone(c);
    }
}

#[test]
fn raze_hits_exact_reach_projects_cast_view_and_pays_at_end_of_cast_point() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(7)
            .skills(&[(Ab::RAZE_NEAR, 1), (Ab::PRESENCE, 1)])
            .facing(arena_east(500)),
        Seat::dire(HeroId::PUDGE).east(350),
    ])
    .with_fog()
    .with_spectator()
    .passive()
    .build();
    let near = spawn_raze_creep(&mut s, sf, arena_east(200), false);
    let far = spawn_raze_creep(&mut s, sf, arena_east(900), false);
    let behind = spawn_raze_creep(&mut s, sf, arena_east(-200), false);

    let (stood, mana0) = (s.view(sf).pos, s.view(sf).mana);
    let mark = s.checkpoint();
    s.hero(sf).cast(Ab::RAZE_NEAR);
    s.advance(150.ms());

    assert!(matches!(
        s.view(sf).action,
        Some(dotaoss_proto::UnitActionView {
            phase: ActionPhase::CastPoint,
            inflictor: Some(dotaoss_proto::Inflictor::Ability(Ab::RAZE_NEAR)),
            ..
        })
    ));
    let enemy_sf = s.seen_hero(foe, sf);
    assert!(matches!(
        enemy_sf.action,
        Some(dotaoss_proto::UnitActionView {
            phase: ActionPhase::CastPoint,
            inflictor: Some(dotaoss_proto::Inflictor::Ability(Ab::RAZE_NEAR)),
            ..
        })
    ));
    assert_eq!(s.view(sf).mana, mana0);

    s.wait_until(1.s(), "Raze Near lands", |s| {
        !raze_burns_on(s, sf, mark, near.id()).is_empty()
    });
    assert_eq!(raze_burns_on(&s, sf, mark, near.id()), vec![89]);
    assert!(raze_burns_on(&s, sf, mark, far.id()).is_empty());
    assert!(raze_burns_on(&s, sf, mark, behind.id()).is_empty());
    assert_eq!(s.view(sf).pos, stood);
    assert!(mana0 - s.view(sf).mana >= 73);
    assert!(s.view(sf).ability_cooldown_remaining(Ab::RAZE_NEAR) >= 8.6.s());
}

#[test]
fn raze_ignores_towers_and_wards_while_damaging_creeps() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(6)
            .skills(&[(Ab::RAZE_NEAR, 1), (Ab::REQUIEM, 1)]),
        Seat::dire(HeroId::PUDGE)
            .east(1200)
            .item(ItemId::OBSERVER_WARD),
    ])
    .with_spectator()
    .passive()
    .build();
    let tower = s.nearest_tower(sf, Team::Dire, ARENA_WEST);
    let (tower_pos, tower_hp0) = (s.unit_view(tower).pos, s.unit_view(tower).hp);
    s.hero(sf)
        .at(tower_pos - Vec2::from_ints(450, 0))
        .face_toward(tower_pos)
        .invulnerable(true);
    let ward_spot = tower_pos - Vec2::from_ints(200, 0);
    s.hero(foe)
        .at(tower_pos - Vec2::from_ints(200, 100))
        .use_item_on(ItemId::OBSERVER_WARD, ward_spot)
        .until_cast();
    let ward = s.require_unit(foe, |u| u.team == Team::Dire && u.kind == UnitKind::Ward);
    let ward_hp0 = s.unit_view(ward).hp;
    let creep = spawn_raze_creep(&mut s, sf, tower_pos - Vec2::from_ints(100, 0), false);
    let creep_hp0 = s.unit_view(creep).hp;

    s.hero(sf).cast(Ab::RAZE_MID).until_cast();
    s.advance(50.ms());
    assert!(s.unit_view(creep).hp < creep_hp0);
    assert_eq!(s.unit_view(tower).hp, tower_hp0);
    assert_eq!(s.unit_view(ward).hp, ward_hp0);
}

#[test]
fn raze_and_blood_grenade_hit_invisible_enemies_in_fog() {
    let (mut s, [sf, nyx]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(6)
            .learn(Ab::RAZE_NEAR, 1)
            .item(ItemId::BLOOD_GRENADE)
            .facing(arena_east(450)),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .east(450)
            .level(6)
            .learn(Ab::VENDETTA, 1),
    ])
    .with_fog()
    .with_spectator()
    .passive()
    .build();
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    assert!(!s.can_see(sf, nyx));

    let hp0 = s.view(nyx).hp;
    s.hero(sf).cast(Ab::RAZE_MID).until_cast();
    s.advance(50.ms());
    assert!(s.view(nyx).hp < hp0, "Raze hits unseen enemies in AoE");
    assert!(
        s.spectator()
            .current()
            .unwrap()
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(Ab::RAZE_MID)))
    );

    let hp1 = s.view(nyx).hp;
    s.hero(sf)
        .use_item_on(ItemId::BLOOD_GRENADE, arena_east(450))
        .until_cast();
    s.advance(1.s());
    assert!(s.view(nyx).hp < hp1);
}

#[test]
fn presence_reduces_armor_from_fog_and_respects_break() {
    let (mut s, [sf, sd]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(6)
            .learn(Ab::PRESENCE, 1)
            .item(ItemId::SHADOW_AMULET),
        Seat::dire(HeroId::SHADOW_DEMON).east(2500).level(6),
    ])
    .with_fog()
    .passive()
    .build();
    let base_armor = s.view(sd).armor;

    s.hero(sf)
        .use_item_on(ItemId::SHADOW_AMULET, sf)
        .until_cast();
    s.advance(1.6.s());
    s.hero(sd).at(arena_east(400));
    s.advance(0.6.s());
    assert!(!s.can_see(sd, sf));
    assert_eq!(s.view(sd).armor, base_armor - Fixed::from_ratio(5, 2));

    s.hero(sf).break_passives(5.s());
    s.expect_status(sf, StatusFlags::BROKEN);
    s.advance(0.7.s());
    assert_eq!(s.view(sd).armor, base_armor, "Break suppresses Presence");
}

#[test]
fn scepter_requiem_crowded_damage_trace_is_deterministic() {
    let run_crowded = || {
        let (mut s, [sf, foe]) = TestServer::arena([
            Seat::rad(HeroId::SHADOW_FIEND)
                .level(18)
                .learn(Ab::REQUIEM, 3)
                .scepter(),
            Seat::dire(HeroId::PUDGE).east(1200).level(25),
        ])
        .passive()
        .build();
        give_souls(&mut s, sf, foe, 20);
        s.hero(foe).at(arena_offset(300, 60)).refresh();
        for (dx, dy) in [
            (200, 0),
            (-200, 0),
            (0, 200),
            (0, -200),
            (350, 250),
            (-350, -250),
        ] {
            spawn_raze_creep(&mut s, sf, arena_offset(dx, dy), false);
        }
        s.measure(sf, |s| {
            s.hero(sf).cast(Ab::REQUIEM).until_cast();
            s.advance(3.5.s());
        })
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(Ab::REQUIEM)),
                ..
            } => Some((e.time, target.index(), amount)),
            _ => None,
        })
        .collect::<Vec<_>>()
    };
    let trace_a = run_crowded();
    assert!(!trace_a.is_empty());
    assert_eq!(trace_a, run_crowded());
}

#[test]
fn mango_mana_enables_raze_and_dropped_mango_preserves_charges() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(4)
            .learn(Ab::RAZE_NEAR, 1)
            .gold(300),
        Seat::dire(HeroId::PUDGE).east(450),
    ])
    .passive()
    .build();

    let f_pos = s.fountain_pos(Team::Radiant);
    s.hero(sf).at(f_pos);
    for _ in 0..3 {
        s.hero(sf).buy(ItemId::MANGO);
    }
    assert_eq!(s.view(sf).item(ItemId::MANGO).charges, Some(3));
    s.hero(sf)
        .at(ARENA_WEST)
        .drop_item(ItemId::MANGO, ARENA_WEST);
    s.advance(100.ms());
    let loot_id = s
        .view_of(sf)
        .loot
        .iter()
        .find(|l| l.item == ItemId::MANGO)
        .expect("dropped Mango")
        .id;
    s.hero(sf).order(Order::Take {
        target: dotaoss_proto::TakeTarget(loot_id),
    });
    s.wait_until(1.s(), "SF picks up Mango stack", |s| {
        s.view(sf).has_item(ItemId::MANGO)
    });
    assert_eq!(s.view(sf).item(ItemId::MANGO).charges, Some(3));

    s.advance(3.2.s());
    s.hero(sf).set_pools(100, 0).face_toward(arena_east(450));
    let mana_healed = s
        .measure(sf, |s| {
            s.hero(sf).use_item(ItemId::MANGO).until_cast();
        })
        .heals()
        .by(ItemId::MANGO)
        .total_mana();
    assert_eq!(mana_healed, 100);
    let mana_before_raze = s.view(sf).mana;
    s.hero(sf).cast(Ab::RAZE_MID).until_cast();
    assert_eq!(raze_stacks_on(&s, foe), 1);
    assert!(mana_before_raze - s.view(sf).mana >= 70);
    assert_eq!(s.view(sf).item(ItemId::MANGO).charges, Some(2));
}

#[test]
fn raze_stacks_grow_past_three_and_saturate_at_255() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(10)
            .learn(Ab::RAZE_NEAR, 1)
            .facing(arena_east(450)),
        Seat::dire(HeroId::PUDGE).east(450).level(30),
    ])
    .passive()
    .build();
    s.hero(foe).apply_modifier(
        foe,
        ModifierSpec {
            max_hp: 40_000,
            magic_resist: 5_000,
            ..ModifierSpec::NOMINAL
        },
        300.s(),
    );
    let (mut prev_dmg, mut dmg_255, mut dmg_256) = (0, 0, 0);
    for hit in 0..257i32 {
        s.hero(sf).refresh();
        s.hero(foe).set_pools(100, 100);
        let dmg = s
            .hero(sf)
            .cast(Ab::RAZE_MID)
            .until_hit_on(foe)
            .damage_on(foe);
        if hit > 0 && hit <= 255 {
            assert!(dmg > prev_dmg, "hit #{hit}: {prev_dmg} -> {dmg}");
        }
        if hit == 255 {
            dmg_255 = dmg;
        } else if hit == 256 {
            dmg_256 = dmg;
        }
        prev_dmg = dmg;
    }
    assert_eq!(dmg_256, dmg_255, "damage must saturate at 255 stacks");
    assert_eq!(raze_stacks_on(&s, foe), 255);
}

#[test]
fn raze_coexists_with_tower_aura_and_roundtrips_world_view() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(4)
            .learn(Ab::RAZE_NEAR, 1),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST),
    ])
    .passive()
    .build();
    let tower_pos = s.unit_view(s.nearest_tower(sf, Team::Dire, ARENA_WEST)).pos;
    let (plain_armor, plain_regen) = (s.view(foe).armor, s.view(foe).hp_regen);

    s.hero(foe)
        .at(tower_pos + Vec2::from_ints(120, 0))
        .item(ItemId::MANGO);
    s.hero(sf)
        .at(tower_pos - Vec2::from_ints(330, 0))
        .face_toward(foe);
    s.advance(0.6.s());
    s.hero(sf)
        .cast(Ab::RAZE_MID)
        .until_cast()
        .refresh()
        .cast(Ab::RAZE_MID)
        .until_cast();
    s.expect_effect(foe, Ef::GUARDED);
    assert_eq!(raze_stacks_on(&s, foe), 2);
    assert!(s.view(foe).armor > plain_armor && s.view(foe).hp_regen > plain_regen);

    let view = s.view_of(foe).as_view().clone();
    let encoded = encode_frame_to_vec(&view).unwrap();
    let decoded: WorldView = decode_payload(&encoded[LEN_PREFIX..]).unwrap();
    assert_eq!(decoded, view);

    s.hero(foe).at(ARENA_WEST);
    s.wait_effect_end(foe, Ef::GUARDED);
    assert_eq!(raze_stacks_on(&s, foe), 2);
}

#[test]
fn raze_zero_vs_sub_one_damage_and_failed_casts_preserve_stacks() {
    let (mut s, [sf, foe]) = sf_duel(4, &[(Ab::RAZE_NEAR, 1)], HeroId::PUDGE, 1500);
    let c = spawn_raze_creep(&mut s, sf, arena_east(450), false);
    s.unit(c).apply_modifier(
        c,
        ModifierSpec {
            magic_resist: 10_000,
            ..ModifierSpec::NOMINAL
        },
        5.s(),
    );
    let m_zero = s.checkpoint();
    s.hero(sf).cast(Ab::RAZE_MID).until_cast();
    s.advance(50.ms());
    let zero_burns = raze_burns_on(&s, sf, m_zero, c.id());
    assert!(zero_burns.is_empty() || zero_burns == vec![0]);
    s.expect_no_effect(c, Ef::SHADOWRAZE);

    s.unit(c).clear_modifiers(c).apply_modifier(
        c,
        ModifierSpec {
            magic_resist: 9_900,
            ..ModifierSpec::NOMINAL
        },
        5.s(),
    );
    let m_sub = s.checkpoint();
    s.hero(sf).refresh().cast(Ab::RAZE_MID).until_cast();
    s.advance(50.ms());
    assert_eq!(raze_burns_on(&s, sf, m_sub, c.id()), vec![1]);
    assert_eq!(s.unit_view(c).effect_stacks(Ef::SHADOWRAZE), Some(1));

    s.hero(foe).at(arena_east(450));
    s.hero(sf).refresh().cast(Ab::RAZE_MID).until_cast();
    assert_eq!(raze_stacks_on(&s, foe), 1);
    s.hero(sf)
        .try_cast(Ab::RAZE_MID)
        .expect_rejected(RejectReason::OnCooldown);
    s.hero(sf)
        .refresh()
        .set_pools(100, 0)
        .try_cast(Ab::RAZE_MID)
        .expect_rejected(RejectReason::NotEnoughMana);
    s.hero(sf)
        .refresh()
        .control(sf, ControlKind::Hex, 1.s())
        .try_cast(Ab::RAZE_MID)
        .expect_rejected(RejectReason::Disabled);
    let raze_mid_slot = AbilitySlot::new(
        s.view(sf)
            .abilities
            .iter()
            .position(|a| a.id == Ab::RAZE_MID)
            .unwrap() as u8,
    )
    .expect("slot");
    s.hero(sf).suicide();
    s.wait_death(sf);
    s.hero(sf)
        .try_order(Order::Cast {
            slot: raze_mid_slot,
            target: Target::None,
        })
        .expect_rejected(RejectReason::HeroDead);
    assert_eq!(raze_stacks_on(&s, foe), 1);
}

#[test]
fn shadowraze_shard_with_debuff_amp_does_not_panic_server() {
    let artifact = item_by_key("item_heavy_blade").expect("item_heavy_blade");
    let timeless = item_by_key("item_enhancement_timeless").expect("item_enhancement_timeless");
    let (mut s, [sf, axe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .shard()
            .learn(Ab::RAZE_NEAR, 1)
            .facing(arena_east(200)),
        Seat::dire(HeroId::AXE).east(200),
    ])
    .seed(1)
    .passive()
    .build();
    s.hero(sf)
        .equip_neutral(4, artifact, Some(timeless), false)
        .at(ARENA_WEST)
        .face_toward(axe)
        .hold()
        .cast(Ab::RAZE_NEAR)
        .until_effect(axe, Ef::SHADOWRAZE);
    s.advance(6.2.s());
    s.expect_effect(axe, Ef::SHADOWRAZE);
}
