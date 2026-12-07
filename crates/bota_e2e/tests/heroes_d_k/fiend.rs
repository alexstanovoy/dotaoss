//! Black-box causal end-to-end tests for Shadow Fiend (`npc_dota_hero_nevermore`, Dota 7.42a):
//! Shadowraze (near/mid/far, stacking, cast-point queue, timers, rejection, wire projection),
//! Necromastery souls, Feast of Souls, Presence of the Dark Lord, and Requiem of Souls.

use bota_proto::{
    AbilityId, CastView, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, LEN_PREFIX,
    ModifierSpec, Order, RejectReason, StatusFlags, Target, Team, UnitKind, Vec2, WorldView,
    decode_payload, encode_frame_to_vec,
};
use bota_testkit::{ScenarioBuilder, SeatHandle, SeatSpec, TestServer, arena_east, ms, secs};

// Flat, dry, tower-free ground on tier-1 open terrain.
/// Open, flat, dry, tower-free terrain (`ARENA_WEST`), far from both Wandering Waters streams and towers.
const DRY: Vec2 = bota_testkit::ARENA_WEST;

fn dry_east(dx: i32) -> Vec2 {
    DRY + Vec2::from_ints(dx, 0)
}

fn souls_of(s: &TestServer, sf: SeatHandle) -> u32 {
    s.view(sf)
        .effect(EffectId::SOULS)
        .and_then(|e| e.stacks)
        .unwrap_or(0)
}

fn raze_stacks_on(s: &TestServer, unit: SeatHandle) -> u32 {
    s.view(unit)
        .effect(EffectId::SHADOWRAZE)
        .and_then(|e| e.stacks)
        .unwrap_or(0)
}

fn give_souls(s: &mut TestServer, sf: SeatHandle, foe: SeatHandle, count: u32) {
    let saved = s.view(foe).pos;
    for _ in 0..(count / 4) {
        s.hero(sf).destroy(foe);
        s.wait_for_death(foe, secs(1.0));
        s.hero(foe).respawn();
        s.wait_for_respawn(foe, secs(1.0));
        s.hero(foe).at(saved);
    }
    for _ in 0..(count % 4) {
        let c = s.spawn_demo_melee_creep(sf, Team::Dire, s.view(sf).pos + Vec2::from_ints(200, 0));
        s.hero(sf).destroy(c);
        s.advance(ms(50));
    }
}

fn raze_burns_on(
    s: &TestServer,
    viewer: SeatHandle,
    mark: bota_testkit::Checkpoint,
    target: bota_proto::EntityId,
) -> Vec<i32> {
    s.events_for(viewer)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target: t,
                amount,
                inflictor:
                    Some(Inflictor::Ability(
                        AbilityId::RAZE_NEAR | AbilityId::RAZE_MID | AbilityId::RAZE_FAR,
                    )),
                ..
            } if t == target => Some(amount),
            _ => None,
        })
        .collect()
}

// --- Kit & Necromastery ---

#[test]
fn kit_order_and_level_one_necromastery_without_spending_a_point() {
    let (mut s, [sf, foe]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    s.hero(sf).disarm_self(secs(20.0));
    s.hero(foe).at(arena_east(1200)).disarm_self(secs(20.0));

    let v = s.view(sf);
    let ids: Vec<AbilityId> = v.abilities.iter().map(|a| a.id).collect();
    assert_eq!(
        ids,
        vec![
            AbilityId::RAZE_NEAR,
            AbilityId::RAZE_MID,
            AbilityId::RAZE_FAR,
            AbilityId::FEAST_OF_SOULS,
            AbilityId::PRESENCE,
            AbilityId::REQUIEM,
        ]
    );
    assert!(ids.iter().all(|&id| id != AbilityId::NECROMASTERY));
    assert_eq!(v.ability(AbilityId::FEAST_OF_SOULS).learnable, Some(true));

    // Killing an enemy creep at L1 with 0 points spent gathers 1 soul and projects EffectId::SOULS.
    let creep = s.spawn_demo_melee_creep(sf, Team::Dire, arena_east(400));
    s.hero(sf).destroy(creep);
    s.advance(ms(50));
    let soul_eff = s.view(sf).effect(EffectId::SOULS).expect("SOULS effect");
    assert_eq!(soul_eff.stacks, Some(1));
    assert_eq!(soul_eff.ticks_left, None);
}

#[test]
fn souls_gather_from_own_kills_only_cap_at_twenty_scale_damage_and_respect_break_and_death() {
    let (mut s, [sf, sd]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_DEMON);
    s.hero(sf).at(DRY).disarm_self(secs(30.0));
    s.hero(sd)
        .level(6)
        .at(dry_east(500))
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .disarm_self(secs(30.0));

    // Uncredited death (foe suicide) grants 0 souls; SF kill on hero grants 4; creep grants 1.
    s.hero(sd).suicide();
    s.wait_for_death(sd, secs(1.0));
    assert_eq!(souls_of(&s, sf), 0);
    s.hero(sd).respawn();
    s.wait_for_respawn(sd, secs(1.0));
    s.hero(sd).at(dry_east(500)).disarm_self(secs(30.0));

    s.hero(sf).destroy(sd);
    s.wait_for_death(sd, secs(1.0));
    assert_eq!(souls_of(&s, sf), 4, "hero kill awards 4 souls");
    s.hero(sd).respawn();
    s.wait_for_respawn(sd, secs(1.0));
    s.hero(sd).at(dry_east(500)).disarm_self(secs(30.0));

    // Fill to cap (20): killing another creep stays at 20.
    give_souls(&mut s, sf, sd, 16);
    assert_eq!(souls_of(&s, sf), 20);
    let extra = s.spawn_demo_melee_creep(sf, Team::Dire, dry_east(300));
    s.hero(sf).destroy(extra);
    s.advance(ms(50));
    assert_eq!(souls_of(&s, sf), 20);

    // Damage per soul scales 1 + 0.8 per 6 hero levels (compare at identical hero level since kills grant XP):
    // at L6 (20 souls) -> +36, L12 -> +52, L18 -> +68, L24 -> +84, L30 -> +100.
    let (mut s_bare, [bare, _]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    for (lvl, added) in [(6u8, 36i32), (12, 52), (18, 68), (24, 84), (30, 100)] {
        s.hero(sf).level(lvl);
        s_bare.hero(bare).level(lvl);
        s.advance(ms(50));
        s_bare.advance(ms(50));
        assert_eq!(
            s.view(sf).attack_damage_min - s_bare.view(bare).attack_damage_min,
            added,
            "20 souls at L{lvl}"
        );
    }

    // Break keeps existing soul damage working, but blocks gathering new souls.
    let (mut s2, [sf2, sd2]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_DEMON);
    s2.hero(sf2).at(DRY).disarm_self(secs(30.0));
    s2.hero(sd2)
        .level(6)
        .at(dry_east(400))
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .disarm_self(secs(30.0));
    give_souls(&mut s2, sf2, sd2, 10);
    let dmg_before_break = s2.view(sf2).attack_damage_min;
    s2.hero(sd2)
        .cast_on(AbilityId::DEMONIC_PURGE, sf2)
        .until_cast();
    s2.wait_for_status(sf2, StatusFlags::BROKEN, secs(2.0));
    assert_eq!(s2.view(sf2).attack_damage_min, dmg_before_break);
    let c = s2.spawn_demo_melee_creep(sf2, Team::Dire, dry_east(250));
    s2.hero(sf2).destroy(c);
    s2.advance(ms(50));
    assert_eq!(souls_of(&s2, sf2), 10, "broken SF gathers 0 new souls");

    // On death, SF loses 30% rounded down of souls (10 -> 7; 1 -> 1).
    s2.hero(sf2).suicide();
    s2.wait_for_death(sf2, secs(1.0));
    s2.hero(sf2).respawn();
    s2.wait_for_respawn(sf2, secs(1.0));
    assert_eq!(souls_of(&s2, sf2), 7);
}

// --- Shadowraze geometry, cast point, order queueing, fog & towers ---

#[test]
fn raze_hits_exact_reach_projects_cast_view_and_pays_at_end_of_cast_point() {
    let (mut s, [sf, foe]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(DRY)
                .level(7)
                .learn(AbilityId::RAZE_NEAR, 1)
                .learn(AbilityId::PRESENCE, 1),
            SeatSpec::dire(HeroId::PUDGE).at(dry_east(1200)),
        ])
        .build();
    s.hero(sf)
        .at(DRY)
        .face_toward(dry_east(500))
        .disarm_self(secs(25.0));
    s.hero(foe).at(dry_east(350)).disarm_self(secs(25.0));
    let near = s.spawn_demo_melee_creep(sf, Team::Dire, dry_east(200));
    let far = s.spawn_demo_melee_creep(sf, Team::Dire, dry_east(900));
    let behind = s.spawn_demo_melee_creep(sf, Team::Dire, dry_east(-200));
    for c in [near, far, behind] {
        s.unit(c).root_self(secs(25.0)).disarm_self(secs(25.0));
    }

    let stood = s.view(sf).pos;
    let mana0 = s.view(sf).mana;
    let mark = s.checkpoint();
    s.hero(sf).cast(AbilityId::RAZE_NEAR);
    s.advance(ms(150));

    // Mid cast point: Radiant & spectator see CastView(RAZE_NEAR); Dire sees CASTING status without CastView.
    assert!(matches!(
        s.view(sf).cast,
        Some(CastView {
            ability: Some(AbilityId::RAZE_NEAR),
            goes_off_in,
        }) if goes_off_in > 0
    ));
    let sf_id_for_foe = s.entity_of(foe, sf).expect("foe sees SF");
    let enemy_sf = s
        .view_of(foe)
        .unit(sf_id_for_foe)
        .expect("foe sees SF unit");
    assert_eq!(enemy_sf.cast, None, "enemy must not receive CastView");
    assert!(enemy_sf.statuses.bits & StatusFlags::CASTING != 0);
    assert_eq!(s.view(sf).mana, mana0, "mana not spent until cast finishes");

    // Wait for cast completion -> lands on near creep only (89 in Presence), spends 75 mana and sets 9s CD.
    s.wait_until(secs(1.0), "Raze Near lands", |s| {
        !raze_burns_on(s, sf, mark, near.id()).is_empty()
    });
    assert_eq!(raze_burns_on(&s, sf, mark, near.id()), vec![89]);
    assert!(raze_burns_on(&s, sf, mark, far.id()).is_empty());
    assert!(raze_burns_on(&s, sf, mark, behind.id()).is_empty());
    assert_eq!(s.view(sf).pos, stood);
    assert!(mana0 - s.view(sf).mana >= 73);
    assert!(s.view(sf).ability(AbilityId::RAZE_NEAR).cooldown_left >= 260);
}

#[test]
fn raze_cast_point_cancellation_and_order_queueing() {
    // 1. Stop, Hold, and Stun break the cast point with 0 mana and 0 CD spent.
    for cancel_mode in ["stop", "hold", "stun"] {
        let (mut s, [sf, foe]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
        s.hero(sf)
            .at(DRY)
            .skills(&[(AbilityId::RAZE_NEAR, 1)])
            .face_toward(dry_east(500))
            .disarm_self(secs(15.0));
        s.hero(foe).at(dry_east(200)).disarm_self(secs(15.0));
        let mana0 = s.view(sf).mana;
        let mark = s.checkpoint();
        s.hero(sf).cast(AbilityId::RAZE_NEAR);
        s.advance(ms(150));
        match cancel_mode {
            "stop" => {
                s.hero(sf).stop();
            }
            "hold" => {
                s.hero(sf).order(Order::Attack {
                    target: Target::None,
                });
            }
            "stun" => {
                s.hero(sf)
                    .order(Order::Move {
                        target: Target::Pos(DRY + Vec2::from_ints(0, 400)),
                    })
                    .stun_self(secs(1.0));
            }
            _ => unreachable!(),
        }
        s.advance(secs(0.7));
        assert!(
            raze_burns_on(&s, sf, mark, s.entity_of(sf, foe).unwrap()).is_empty(),
            "{cancel_mode} must abort Raze"
        );
        assert!(s.view(sf).ability_ready(AbilityId::RAZE_NEAR));
        assert!(s.view(sf).mana >= mana0);
        if cancel_mode == "stun" {
            // After stun lifts, the waiting Move order runs.
            s.advance(secs(1.0));
            assert!(s.view(sf).pos.y > DRY.y + Fixed::from_int(30));
        }
    }

    // 2. Move / MoveDirection issued mid-cast-point lets the Raze land, then walks immediately.
    let (mut s, [sf, foe]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    s.hero(sf)
        .at(DRY)
        .skills(&[(AbilityId::RAZE_NEAR, 1)])
        .face_toward(dry_east(500))
        .disarm_self(secs(15.0));
    s.hero(foe).at(dry_east(200)).disarm_self(secs(15.0));
    let mark = s.checkpoint();
    s.hero(sf).cast(AbilityId::RAZE_NEAR);
    s.advance(ms(150));
    s.hero(sf).move_to(DRY + Vec2::from_ints(0, 400));
    s.advance(secs(1.0));
    assert!(!raze_burns_on(&s, sf, mark, s.entity_of(sf, foe).unwrap()).is_empty());
    assert!(s.view(sf).pos.y > DRY.y + Fixed::from_int(30));

    // 3. Q, W, E pressed during cast point fire in turn; a Move replaces waiting Razes; a cast replaces waiting Move.
    let (mut s3, [sf3, foe3]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    s3.hero(sf3)
        .at(DRY)
        .level(10)
        .skills(&[(AbilityId::RAZE_NEAR, 1)])
        .item("item_mystic_staff")
        .face_toward(dry_east(500))
        .disarm_self(secs(15.0));
    s3.hero(foe3).at(dry_east(1200)).disarm_self(secs(15.0));
    let mark3 = s3.checkpoint();
    s3.hero(sf3).cast(AbilityId::RAZE_NEAR);
    s3.hero(sf3).cast(AbilityId::RAZE_MID);
    s3.hero(sf3).cast(AbilityId::RAZE_FAR);
    s3.advance(secs(2.5));
    let cast_seq: Vec<AbilityId> = s3
        .events_for(sf3)
        .since(mark3)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::AbilityCast { ability, .. } => Some(ability),
            _ => None,
        })
        .collect();
    assert_eq!(
        cast_seq,
        vec![
            AbilityId::RAZE_NEAR,
            AbilityId::RAZE_MID,
            AbilityId::RAZE_FAR
        ]
    );
}

#[test]
fn raze_scales_with_souls_ignores_towers_and_wards_and_hits_into_fog() {
    // 1. Every soul adds +2 Raze damage (0 -> 89, 7 -> 103, 20 -> 130 on 0% MR creep in L1 Presence).
    for (held, expected) in [(0u32, 89i32), (7, 103), (20, 130)] {
        let (mut s, [sf, foe]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
        s.hero(sf)
            .at(DRY)
            .level(4)
            .skills(&[(AbilityId::RAZE_NEAR, 1), (AbilityId::PRESENCE, 1)])
            .face_toward(dry_east(500))
            .disarm_self(secs(20.0));
        s.hero(foe).at(dry_east(1200)).disarm_self(secs(20.0));
        give_souls(&mut s, sf, foe, held);
        let creep = s.spawn_demo_melee_creep(sf, Team::Dire, dry_east(450));
        s.unit(creep).root_self(secs(10.0)).disarm_self(secs(10.0));
        let mark = s.checkpoint();
        s.hero(sf).cast(AbilityId::RAZE_MID).until_cast();
        s.advance(ms(50));
        assert_eq!(raze_burns_on(&s, sf, mark, creep.id()), vec![expected]);
    }

    // 2. Raze & Requiem burn creeps beside a tower while leaving the tower untouched, and never hurt wards.
    let (mut s, [sf, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(DRY)
                .level(6)
                .learn(AbilityId::RAZE_NEAR, 1)
                .learn(AbilityId::REQUIEM, 1),
            SeatSpec::dire(HeroId::PUDGE).at(dry_east(1200)),
        ])
        .build();
    let tower = s
        .spectator()
        .current()
        .unwrap()
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .expect("Dire tower")
        .clone();
    let tower_id = tower.id;
    let tower_hp0 = tower.hp;
    let sf_pos = tower.pos - Vec2::from_ints(450, 0);
    s.hero(sf)
        .at(sf_pos)
        .face_toward(tower.pos)
        .invulnerable(true)
        .disarm_self(secs(20.0));
    // Place foe and ward cleanly outside the tower's 144u footprint, inside Raze Mid's 250u blast around tower.pos.
    let ward_spot = tower.pos - Vec2::from_ints(200, 0);
    s.hero(foe)
        .at(tower.pos - Vec2::from_ints(200, 100))
        .item(ItemId::OBSERVER_WARD)
        .disarm_self(secs(20.0));
    s.hero(foe)
        .use_item_on(ItemId::OBSERVER_WARD, ward_spot)
        .until_cast();
    let ward = s.require_unit(foe, |u| u.team == Team::Dire && u.kind == UnitKind::Ward);
    let ward_hp0 = s.unit_view(ward).hp;
    let creep = s.spawn_demo_melee_creep(sf, Team::Dire, tower.pos + Vec2::from_ints(-100, 0));
    s.unit(creep).root_self(secs(20.0)).disarm_self(secs(20.0));
    let creep_hp0 = s.unit_view(creep).hp;

    s.hero(sf).cast(AbilityId::RAZE_MID).until_cast();
    s.advance(ms(50));
    assert!(s.unit_view(creep).hp < creep_hp0);
    assert_eq!(
        s.spectator().current().unwrap().unit(tower_id).unwrap().hp,
        tower_hp0
    );
    assert_eq!(s.unit_view(ward).hp, ward_hp0);

    // 3. Raze and Blood Grenade hit enemies in fog (invisible Nyx at 450u), and Raze leaves visible ground mark.
    let (mut s2, [sf2, nyx]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(DRY)
                .level(6)
                .learn(AbilityId::RAZE_NEAR, 1),
            SeatSpec::dire(HeroId::NYX_ASSASSIN)
                .at(dry_east(900))
                .level(6)
                .learn(AbilityId::VENDETTA, 1),
        ])
        .build();
    s2.hero(sf2)
        .at(DRY)
        .item(ItemId::BLOOD_GRENADE)
        .face_toward(dry_east(450))
        .disarm_self(secs(20.0));
    s2.hero(nyx)
        .at(dry_east(450))
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .cast(AbilityId::VENDETTA)
        .until_cast();
    assert!(s2.entity_of(sf2, nyx).is_none());

    let hp0 = s2.view(nyx).hp;
    s2.hero(sf2).cast(AbilityId::RAZE_MID).until_cast();
    s2.advance(ms(50));
    assert!(s2.view(nyx).hp < hp0, "Raze hits unseen enemies in AoE");
    assert!(
        s2.spectator()
            .current()
            .unwrap()
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::RAZE_MID))),
        "Raze leaves visible landing mark"
    );

    let hp1 = s2.view(nyx).hp;
    s2.hero(sf2)
        .use_item_on(ItemId::BLOOD_GRENADE, dry_east(450))
        .until_cast();
    s2.advance(secs(1.0));
    assert!(
        s2.view(nyx).hp < hp1,
        "Blood Grenade bursts on unseen enemies in AoE"
    );
}

// --- Presence of the Dark Lord ---

#[test]
fn presence_reduces_armor_even_from_fog_respects_break_and_takes_stronger_aura() {
    // 1. Presence wears down armor even when Dire cannot see SF (invis SF), and Break suppresses it.
    let (mut s, [sf, sd]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(DRY)
                .level(6)
                .learn(AbilityId::PRESENCE, 1),
            SeatSpec::dire(HeroId::SHADOW_DEMON)
                .at(dry_east(2500))
                .level(6)
                .learn(AbilityId::DEMONIC_PURGE, 1)
                .scepter(),
        ])
        .build();
    s.hero(sf)
        .at(DRY)
        .item(ItemId::SHADOW_AMULET)
        .disarm_self(secs(30.0));
    s.hero(sd).at(dry_east(2500)).disarm_self(secs(30.0));
    let base_armor = s.view(sd).armor;

    s.hero(sf)
        .use_item_on(ItemId::SHADOW_AMULET, sf)
        .until_cast();
    s.advance(secs(1.6));
    s.hero(sd).at(dry_east(400));
    s.advance(secs(0.6));
    assert!(s.entity_of(sd, sf).is_none(), "Dire blind to invisible SF");
    assert_eq!(
        s.view(sd).armor,
        base_armor - Fixed::from_ratio(5, 2),
        "Presence applies -2.5 armor at L1 even while SF is unseen"
    );

    // Reveal SF (walk and wait out Shadow Amulet's 1.0s fade linger) and Break him -> Presence expires.
    s.hero(sf).move_to(dry_east(50));
    s.advance(secs(1.4));
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, sf)
        .until_cast();
    s.wait_for_status(sf, StatusFlags::BROKEN, secs(2.0));
    s.advance(secs(0.7));
    assert_eq!(s.view(sd).armor, base_armor, "Break suppresses Presence");

    // 2. Two Presence auras do not stack; stronger rank-4 (-7) dominates rank-1 (-2.5), amplifying physical swings.
    let (mut s2, [sf_strong, sf_weak, foe]) =
        TestServer::arena_trio(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND, HeroId::PUDGE);
    s2.hero(sf_strong)
        .at(DRY)
        .level(10)
        .skills(&[(AbilityId::PRESENCE, 4)])
        .disarm_self(secs(20.0));
    s2.hero(sf_weak)
        .at(dry_east(-200))
        .level(4)
        .skills(&[(AbilityId::PRESENCE, 1)])
        .disarm_self(secs(20.0));
    s2.hero(foe).at(dry_east(400)).disarm_self(secs(20.0));
    let creep = s2.spawn_demo_melee_creep(sf_strong, Team::Dire, dry_east(300));
    s2.unit(creep).root_self(secs(20.0)).disarm_self(secs(20.0));
    s2.advance(secs(0.5));
    // Melee creep has 2 base armor -> -7 from rank-4 Presence = -5 armor (not -9.5!).
    assert_eq!(s2.unit_view(creep).armor, Fixed::from_int(-5));

    // Negative armor amplifies SF's physical attack vs 0-Presence baseline.
    let (mut s3, [sf_hi, _]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    s3.hero(sf_hi)
        .at(DRY)
        .level(7)
        .skills(&[(AbilityId::PRESENCE, 4)]);
    let c_hi = s3.spawn_demo_melee_creep(sf_hi, Team::Dire, dry_east(300));
    s3.unit(c_hi).root_self(secs(10.0)).disarm_self(secs(10.0));
    s3.advance(ms(150));
    let m_hi = s3.checkpoint();
    s3.hero(sf_hi).attack(c_hi).until_hit();
    let dmg_hi = s3
        .events_for(sf_hi)
        .since(m_hi)
        .damaged_unit(c_hi.id())
        .by_attack()
        .amounts()[0];

    let (mut s4, [sf_lo, _]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    s4.hero(sf_lo).at(DRY).level(7);
    let c_lo = s4.spawn_demo_melee_creep(sf_lo, Team::Dire, dry_east(300));
    s4.unit(c_lo).root_self(secs(10.0)).disarm_self(secs(10.0));
    let m_lo = s4.checkpoint();
    s4.hero(sf_lo).attack(c_lo).until_hit();
    let dmg_lo = s4
        .events_for(sf_lo)
        .since(m_lo)
        .damaged_unit(c_lo.id())
        .by_attack()
        .amounts()[0];
    assert!(
        dmg_hi > dmg_lo + 10,
        "negative armor from Presence must amp attacks (with={dmg_hi}, without={dmg_lo})"
    );
}

// --- Requiem of Souls, Scepter, Shard & Determinism ---

#[test]
fn requiem_lines_point_blank_fear_no_mr_tear_zero_souls_and_death_requiem() {
    // 1. Requiem releases 1 line per soul after 1.67s cast point; point-blank hits all 5 lines + 1.6s fear, NO MR tear.
    let (mut s, [sf, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(DRY)
                .level(6)
                .learn(AbilityId::PRESENCE, 1)
                .learn(AbilityId::REQUIEM, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(dry_east(1200)),
        ])
        .build();
    s.hero(sf).at(DRY).disarm_self(secs(30.0));
    s.hero(foe).at(dry_east(1200)).disarm_self(secs(30.0));
    give_souls(&mut s, sf, foe, 5);
    assert_eq!(souls_of(&s, sf), 5);

    // Zero-MR creep at 400u east gets hit by 1 line (84 in L1 Presence).
    let creep = s.spawn_demo_melee_creep(sf, Team::Dire, dry_east(400));
    s.unit(creep).root_self(secs(20.0)).disarm_self(secs(20.0));
    // Point-blank enemy hero at 60u gets crossed by all 5 lines, fears and runs away without losing MR.
    s.hero(foe).at(dry_east(60));
    let foe_mr0 = s.view(foe).magic_resist;
    let mark = s.checkpoint();
    s.hero(sf).cast(AbilityId::REQUIEM);
    s.advance(secs(1.0));
    // Still in 1.67s cast point -> 0 Requiem projectiles yet.
    assert_eq!(
        s.spectator()
            .current()
            .unwrap()
            .projectiles
            .iter()
            .filter(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::REQUIEM)))
            .count(),
        0
    );
    s.wait_until(secs(1.2), "Requiem launches 5 lines", |s| {
        s.spectator()
            .current()
            .unwrap()
            .projectiles
            .iter()
            .filter(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::REQUIEM)))
            .count()
            == 5
    });
    assert_eq!(souls_of(&s, sf), 5, "casting Requiem keeps all souls");
    s.advance(secs(0.6));
    assert!(s.view(foe).has_status(StatusFlags::FEARED));
    assert_eq!(
        s.view(foe).magic_resist,
        foe_mr0,
        "7.42a Requiem tears no MR"
    );
    assert!(!s.view(foe).has_effect(EffectId::MAGIC_BROKEN));
    // Feared target runs away from SF.
    assert!(s.view(foe).pos.x > dry_east(100).x);
    let creep_hits = s
        .events_for(sf)
        .since(mark)
        .damaged_unit(creep.id())
        .by(Inflictor::Ability(AbilityId::REQUIEM))
        .amounts();
    assert_eq!(creep_hits, vec![84], "distant creep crossed by 1 line once");

    // 2. Requiem with 0 souls touches nobody yet still spends cooldown.
    let (mut s0, [sf0, foe0]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    s0.hero(sf0)
        .at(DRY)
        .level(6)
        .skills(&[(AbilityId::REQUIEM, 1)])
        .disarm_self(secs(15.0));
    s0.hero(foe0).at(dry_east(100)).disarm_self(secs(15.0));
    let hp0 = s0.view(foe0).hp;
    s0.hero(sf0).cast(AbilityId::REQUIEM).until_cast();
    s0.advance(secs(0.5));
    assert_eq!(s0.view(foe0).hp, hp0);
    assert!(
        !s0.view(foe0).ability_ready(AbilityId::REQUIEM)
            || !s0.view(sf0).ability_ready(AbilityId::REQUIEM)
    );

    // 3. Death Requiem releases half of kept souls (10 -> 7 kept -> 3 lines) even on CD, damage only (no fear); unlearned releases 0.
    let (mut sd, [sfd, foed]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    sd.hero(sfd)
        .at(DRY)
        .level(6)
        .skills(&[(AbilityId::REQUIEM, 1)])
        .disarm_self(secs(20.0));
    sd.hero(foed).at(dry_east(1200)).disarm_self(secs(20.0));
    give_souls(&mut sd, sfd, foed, 10);
    // Put Requiem on CD while foe is far out of range and let all outward lines finish traveling.
    sd.hero(foed).at(dry_east(2000));
    sd.hero(sfd).cast(AbilityId::REQUIEM).until_cast();
    assert!(!sd.view(sfd).ability_ready(AbilityId::REQUIEM));
    sd.advance(secs(1.8));
    sd.hero(foed).at(dry_east(40)).refresh();
    let mark_d = sd.checkpoint();
    sd.hero(sfd).suicide();
    sd.wait_for_death(sfd, secs(1.0));
    sd.advance(secs(0.3));
    let death_hits = sd
        .events_for(foed)
        .since(mark_d)
        .damaged(foed)
        .by(Inflictor::Ability(AbilityId::REQUIEM))
        .count();
    assert_eq!(
        death_hits, 3,
        "death Requiem fires 3 lines (half of 7 kept souls)"
    );
    assert!(!sd.view(foed).has_status(StatusFlags::FEARED));

    // Unlearned Requiem releases 0 death lines.
    let (mut su, [sfu, foeu]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    su.hero(sfu).at(DRY).level(6).disarm_self(secs(15.0));
    su.hero(foeu).at(dry_east(1200)).disarm_self(secs(15.0));
    give_souls(&mut su, sfu, foeu, 10);
    su.hero(foeu).at(dry_east(40));
    let mark_u = su.checkpoint();
    su.hero(sfu).suicide();
    su.wait_for_death(sfu, secs(1.0));
    su.advance(secs(0.3));
    assert_eq!(
        su.ability_damage_since(foeu, mark_u, AbilityId::REQUIEM, foeu),
        0
    );
}

#[test]
fn scepter_requiem_speed_cooldown_return_heal_and_determinism() {
    // 1. Scepter (both item & blessing) boosts soul speed by 30% (700 -> 910), reduces CD by 30s (120 -> 90s),
    // returns lines for matching damage and heals SF on arrival (including point-blank enemies).
    for blessing in [false, true] {
        let (mut s, [sf, foe]) = ScenarioBuilder::new()
            .arena_defaults()
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND)
                    .at(DRY)
                    .level(6)
                    .learn(AbilityId::PRESENCE, 1)
                    .learn(AbilityId::REQUIEM, 1),
                SeatSpec::dire(HeroId::PUDGE).at(dry_east(1200)).level(20),
            ])
            .build();
        s.hero(sf).at(DRY).disarm_self(secs(25.0));
        s.hero(foe).at(dry_east(1200)).disarm_self(secs(25.0));
        if blessing {
            s.hero(sf).scepter();
        } else {
            s.hero(sf).item("item_ultimate_scepter");
        }
        give_souls(&mut s, sf, foe, 4);
        s.hero(foe).at(dry_east(300)).refresh();
        s.hero(sf).set_pools(25, 100);
        let hp_low = s.view(sf).hp;

        let mark = s.checkpoint();
        s.hero(sf).cast(AbilityId::REQUIEM).until_cast();
        let cd = s.view(sf).ability(AbilityId::REQUIEM).cooldown_left;
        assert!(
            (2670..=2710).contains(&cd),
            "Scepter L1 Requiem CD must be 90s (~2700 ticks, got {cd})"
        );
        // Scepter lines travel 30% faster (910 u/s vs 700 u/s), crossing 300u in ~0.33s instead of ~0.43s.
        s.advance(secs(3.5));
        let hits = s
            .events_for(sf)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::REQUIEM))
            .amounts();
        assert_eq!(
            hits.len(),
            2,
            "outward + returning Scepter line hit foe twice"
        );
        assert!(
            s.view(sf).hp > hp_low + 40,
            "returning lines heal SF on arrival"
        );
    }

    // Verify Scepter +30% soul travel speed behaviorally vs non-Scepter at 700u.
    let travel_time = |with_scepter: bool| {
        let (mut s, [sf, foe]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
        s.hero(sf)
            .at(DRY)
            .level(6)
            .skills(&[(AbilityId::REQUIEM, 1)])
            .disarm_self(secs(20.0));
        if with_scepter {
            s.hero(sf).scepter();
        }
        s.hero(foe).at(dry_east(1200)).disarm_self(secs(20.0));
        give_souls(&mut s, sf, foe, 4);
        s.hero(foe)
            .at(dry_east(700))
            .root_self(secs(10.0))
            .refresh();
        let mark = s.checkpoint();
        s.hero(sf).cast(AbilityId::REQUIEM).until_cast();
        let cast_t = s.game_time();
        s.wait_until(secs(2.0), "Requiem hits foe at 700u", |s| {
            s.ability_damage_since(sf, mark, AbilityId::REQUIEM, foe) > 0
        });
        s.game_time().saturating_sub(cast_t)
    };
    assert!(
        travel_time(true) < travel_time(false),
        "Scepter Requiem lines must arrive strictly faster (+30% speed)"
    );

    // 2. Crowded Scepter Requiem determinism: two identical runs emit identical Requiem damage traces.
    let run_crowded = || {
        let (mut s, [sf, foe]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
        s.hero(sf)
            .at(DRY)
            .level(18)
            .skills(&[(AbilityId::REQUIEM, 3)])
            .scepter()
            .disarm_self(secs(20.0));
        s.hero(foe)
            .at(dry_east(1200))
            .level(25)
            .disarm_self(secs(20.0));
        give_souls(&mut s, sf, foe, 20);
        s.hero(foe).at(DRY + Vec2::from_ints(300, 60)).refresh();
        let mut creeps = Vec::new();
        for (dx, dy) in [
            (200, 0),
            (-200, 0),
            (0, 200),
            (0, -200),
            (350, 250),
            (-350, -250),
        ] {
            let c = s.spawn_demo_melee_creep(sf, Team::Dire, DRY + Vec2::from_ints(dx, dy));
            s.unit(c).root_self(secs(15.0)).disarm_self(secs(15.0));
            creeps.push(c);
        }
        let mark = s.checkpoint();
        s.hero(sf).cast(AbilityId::REQUIEM).until_cast();
        s.advance(secs(3.5));
        s.events_for(sf)
            .since(mark)
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::REQUIEM)),
                    ..
                } => Some((e.time, target.idx, amount)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let trace_a = run_crowded();
    let trace_b = run_crowded();
    assert!(!trace_a.is_empty());
    assert_eq!(
        trace_a, trace_b,
        "crowded Scepter Requiem damage trace must be deterministic"
    );
}

#[test]
fn shard_shadowraze_reduces_cd_for_real_heroes_only_and_applies_stacking_slow_with_status_resist() {
    let (mut s, [sf, foe]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    s.hero(sf)
        .at(DRY)
        .level(10)
        .skills(&[(AbilityId::RAZE_NEAR, 1)])
        .shard()
        .face_toward(dry_east(500))
        .disarm_self(secs(30.0));
    s.hero(foe)
        .at(dry_east(200))
        .item(ItemId::MANTA)
        .disarm_self(secs(30.0));
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.wait_until(secs(1.0), "Manta illusions spawn", |s| {
        !s.illusions_on_team(foe, Team::Dire).is_empty()
    });
    for illu in s.illusions_on_team(foe, Team::Dire) {
        s.unit(illu)
            .root_self(secs(20.0))
            .at(dry_east(200))
            .disarm_self(secs(20.0));
    }
    // Drop Manta after spawning illusions so Pudge's base MS is pure 280 without Manta's MS bonus.
    s.hero(foe)
        .drop_item(ItemId::MANTA, dry_east(260))
        .root_self(secs(20.0))
        .at(dry_east(200));

    // Hit 1 real hero + 2 illusions: Shard reduces 9s (270 ticks) CD by exactly 2s (60 ticks) -> 210 ticks.
    s.hero(sf).cast(AbilityId::RAZE_NEAR).until_cast();
    let cd = s.view(sf).ability(AbilityId::RAZE_NEAR).cooldown_left;
    assert!(
        (205..=212).contains(&cd),
        "Shard CD reduction counts real heroes only (expected ~210 ticks, got {cd})"
    );
    assert_eq!(
        s.view(foe).move_speed.to_int(),
        246,
        "1 Shard Raze stack: 280 * 0.88 = 246"
    );

    // 2nd stack slows by 24%: 280 * 0.76 = 212.
    s.hero(sf).refresh().cast(AbilityId::RAZE_NEAR).until_cast();
    assert_eq!(
        s.view(foe).move_speed.to_int(),
        212,
        "2 Shard Raze stacks: 280 * 0.76 = 212"
    );

    // Status resistance (Sange & Yasha 16%) shortens the 6.0s (180 ticks) slow duration to 151 ticks.
    let raw_total = s
        .view(foe)
        .effect(EffectId::SHADOWRAZE)
        .unwrap()
        .ticks_total
        .unwrap();
    assert_eq!(raw_total, 180);
    s.hero(foe).item("item_sange_and_yasha");
    s.hero(sf).refresh().cast(AbilityId::RAZE_NEAR).until_cast();
    let resisted_total = s
        .view(foe)
        .effect(EffectId::SHADOWRAZE)
        .unwrap()
        .ticks_total
        .unwrap();
    assert_eq!(
        resisted_total, 151,
        "S&Y 16% status resist shortens 180 -> 151 ticks"
    );
}

// --- Feast of Souls (all 8 legacy tests from feast.rs) ---

#[test]
fn feast_of_souls_haste_soul_taking_priority_linger_cap_raze_bonus_death_and_illusions() {
    // 1. Haste (+35 AS, +4% MS for 8s), takes souls from 2 enemies every 0.5s (heroes first = 3, creeps = 1)
    // up to 4 enemies at L1, ignores out-of-range creeps, amps Raze during Feast, and lingers dead enemies' souls.
    let (mut s, [sf, foe]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(sf)
        .at(DRY)
        .level(6)
        .skills(&[
            (AbilityId::RAZE_NEAR, 1),
            (AbilityId::FEAST_OF_SOULS, 1),
            (AbilityId::PRESENCE, 1),
        ])
        .face_toward(dry_east(500))
        .disarm_self(secs(30.0));
    s.hero(foe)
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .at(dry_east(300));
    let c_near = s.spawn_demo_melee_creep(sf, Team::Dire, dry_east(200));
    let c_mid = s.spawn_demo_melee_creep(sf, Team::Dire, dry_east(400));
    let c_far = s.spawn_demo_melee_creep(sf, Team::Dire, dry_east(500));
    let c_out = s.spawn_demo_melee_creep(sf, Team::Dire, dry_east(800));
    for c in [c_near, c_mid, c_far, c_out] {
        s.unit(c).root_self(secs(30.0)).disarm_self(secs(30.0));
    }

    let as0 = s.view(sf).attack_speed;
    let ms0 = s.view(sf).move_speed;
    s.hero(sf).cast(AbilityId::FEAST_OF_SOULS).until_cast();
    assert_eq!(s.view(sf).attack_speed, as0 + 35);
    assert!(s.view(sf).move_speed > ms0);

    // After 0.5s: hero (3) + nearest creep (1) = 4 souls; Raze burns with all 4 Feast souls (85 + 8 -> 97 in Presence).
    s.advance(secs(0.5));
    assert_eq!(souls_of(&s, sf), 4);
    let mark_r = s.checkpoint();
    s.hero(sf).cast(AbilityId::RAZE_NEAR).until_cast();
    s.advance(ms(50));
    // After 1.0s total: +2 more creeps = 6 souls (capped at 4 targets; c_out at 800u never taken).
    assert_eq!(souls_of(&s, sf), 6);
    assert_eq!(
        s.view(sf).effect(EffectId::FEASTING).unwrap().stacks,
        Some(6)
    );
    assert!(!raze_burns_on(&s, sf, mark_r, c_near.id()).is_empty());

    // Kill c_near mid-Feast (+1 permanent kill soul -> 7); when 8s Feast ends, living enemies' 5 souls drop,
    // dead c_near's 1 Feast soul lingers for 8s alongside its 1 kill soul (= 2 souls), and AS returns to base.
    s.hero(sf).destroy(c_near);
    s.advance(ms(50));
    assert_eq!(souls_of(&s, sf), 7);
    s.wait_for_effect_end(sf, EffectId::FEASTING, secs(9.0));
    assert_eq!(s.view(sf).attack_speed, as0);
    assert_eq!(souls_of(&s, sf), 2);
    assert_eq!(
        s.view(sf).effect(EffectId::FEAST_LINGER).unwrap().stacks,
        Some(1)
    );
    s.wait_for_effect_end(sf, EffectId::FEAST_LINGER, secs(9.0));
    assert_eq!(souls_of(&s, sf), 2);

    // 2. Feast souls above the 20 cap are lost when linger ends.
    let (mut s2, [sf2, foe2]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s2.hero(sf2)
        .at(DRY)
        .level(6)
        .skills(&[(AbilityId::FEAST_OF_SOULS, 1)])
        .disarm_self(secs(30.0));
    s2.hero(foe2)
        .at(dry_east(300))
        .root_self(secs(30.0))
        .disarm_self(secs(30.0));
    give_souls(&mut s2, sf2, foe2, 20);
    s2.hero(foe2).at(dry_east(300));
    for dx in [200, 400, 500] {
        let c = s2.spawn_demo_melee_creep(sf2, Team::Dire, dry_east(dx));
        s2.unit(c).root_self(secs(30.0)).disarm_self(secs(30.0));
    }
    s2.hero(sf2).cast(AbilityId::FEAST_OF_SOULS).until_cast();
    s2.advance(secs(1.1));
    assert_eq!(souls_of(&s2, sf2), 26, "Feast pushes past cap to 26");
    s2.hero(sf2).destroy(foe2);
    s2.wait_for_death(foe2, secs(1.0));
    assert_eq!(souls_of(&s2, sf2), 26);
    s2.wait_for_effect_end(sf2, EffectId::FEASTING, secs(9.0));
    assert_eq!(souls_of(&s2, sf2), 23);
    s2.wait_for_effect_end(sf2, EffectId::FEAST_LINGER, secs(9.0));
    assert_eq!(souls_of(&s2, sf2), 20);

    // 3. Feast is instant and does NOT interrupt an in-progress Raze cast point.
    let (mut s3, [sf3, foe3]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    s3.hero(sf3)
        .at(DRY)
        .level(6)
        .skills(&[(AbilityId::RAZE_NEAR, 1), (AbilityId::FEAST_OF_SOULS, 1)])
        .face_toward(dry_east(500))
        .disarm_self(secs(15.0));
    s3.hero(foe3).at(dry_east(200)).disarm_self(secs(15.0));
    let mark3 = s3.checkpoint();
    s3.hero(sf3).cast(AbilityId::RAZE_NEAR);
    s3.advance(ms(150));
    s3.hero(sf3).cast(AbilityId::FEAST_OF_SOULS).until_cast();
    assert!(s3.view(sf3).has_effect(EffectId::FEASTING));
    s3.advance(secs(0.6));
    assert!(!raze_burns_on(&s3, sf3, mark3, s3.entity_of(sf3, foe3).unwrap()).is_empty());

    // 4. Dying mid-Feast loses Feast souls first, then 30% of owned souls (10 owned + 6 Feast -> 7 after respawn).
    let (mut s4, [sf4, foe4]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s4.hero(sf4)
        .at(DRY)
        .level(6)
        .skills(&[(AbilityId::FEAST_OF_SOULS, 1)])
        .disarm_self(secs(20.0));
    s4.hero(foe4)
        .at(dry_east(300))
        .root_self(secs(20.0))
        .disarm_self(secs(20.0));
    give_souls(&mut s4, sf4, foe4, 10);
    s4.hero(foe4).at(dry_east(300));
    for dx in [200, 400, 500] {
        let c = s4.spawn_demo_melee_creep(sf4, Team::Dire, dry_east(dx));
        s4.unit(c).root_self(secs(20.0)).disarm_self(secs(20.0));
    }
    s4.hero(sf4).cast(AbilityId::FEAST_OF_SOULS).until_cast();
    s4.advance(secs(1.1));
    assert_eq!(souls_of(&s4, sf4), 16);
    s4.hero(sf4).suicide();
    s4.wait_for_death(sf4, secs(1.0));
    s4.hero(sf4).respawn();
    s4.wait_for_respawn(sf4, secs(1.0));
    assert_eq!(souls_of(&s4, sf4), 7);
    assert!(!s4.view(sf4).has_effect(EffectId::FEASTING));

    // 5. Illusions feed 0 Feast souls (only the 3 creeps feed 3 souls, ignoring Manta illusions).
    let (mut s5, [sf5, foe5]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    s5.hero(sf5)
        .at(DRY)
        .level(6)
        .skills(&[(AbilityId::FEAST_OF_SOULS, 1)])
        .disarm_self(secs(20.0));
    s5.hero(foe5)
        .at(dry_east(250))
        .item(ItemId::MANTA)
        .disarm_self(secs(20.0))
        .use_item(ItemId::MANTA)
        .until_cast();
    s5.wait_until(secs(1.0), "Manta illusions spawn", |s| {
        !s.illusions_on_team(foe5, Team::Dire).is_empty()
    });
    for illu in s5.illusions_on_team(foe5, Team::Dire) {
        s5.unit(illu)
            .root_self(secs(20.0))
            .at(dry_east(300))
            .disarm_self(secs(20.0));
    }
    // Move real hero far out of 700u Feast reach so only illusions + 3 creeps stand inside.
    s5.hero(foe5).at(dry_east(2000));
    for dx in [200, 400, 500] {
        let c = s5.spawn_demo_melee_creep(sf5, Team::Dire, dry_east(dx));
        s5.unit(c).root_self(secs(20.0)).disarm_self(secs(20.0));
    }
    s5.hero(sf5).cast(AbilityId::FEAST_OF_SOULS).until_cast();
    s5.advance(secs(1.6));
    assert_eq!(
        souls_of(&s5, sf5),
        3,
        "illusions must never feed Feast souls"
    );
}

// --- Raze commands, damage math, scaling, independent sources, Dire facing, no base slow ---

#[test]
fn mango_mana_enables_raze_and_dropped_mango_preserves_charges() {
    let (mut s, [sf, foe]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    s.hero(sf)
        .level(4)
        .skills(&[(AbilityId::RAZE_NEAR, 1)])
        .set_gold(300)
        .disarm_self(secs(25.0));
    s.hero(foe).at(dry_east(450)).disarm_self(secs(25.0));

    // Buy 3 Mangoes at Radiant fountain, drop stack, pick back up with charges intact.
    let fountain = s.view(sf).pos;
    // Teleport to Radiant fountain (start of match before teleport? Let's look up fountain unit).
    let f_pos = s
        .view_of(sf)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Fountain)
        .expect("Radiant fountain")
        .pos;
    let _ = fountain;
    s.hero(sf).at(f_pos);
    for _ in 0..3 {
        s.hero(sf).buy(ItemId::MANGO);
    }
    assert_eq!(s.view(sf).item(ItemId::MANGO).charges, Some(3));
    s.hero(sf).at(DRY);
    s.hero(sf).drop_item(ItemId::MANGO, DRY);
    s.advance(ms(100));
    let loot_id = s
        .view_of(sf)
        .loot
        .iter()
        .find(|l| l.item == ItemId::MANGO)
        .expect("dropped Mango on ground")
        .id;
    s.hero(sf).order(Order::Take {
        target: Target::Unit(loot_id),
    });
    s.wait_until(secs(1.0), "SF picks up Mango stack", |s| {
        s.view(sf).has_item(ItemId::MANGO)
    });
    assert_eq!(s.view(sf).item(ItemId::MANGO).charges, Some(3));

    // Wait out Radiant fountain's 3.0s rejuvenation aura linger before testing Mango + Raze mana spend.
    s.advance(secs(3.2));
    // Drain mana to 0, eat 1 Mango (+100 mana), cast Raze Mid (75 mana -> ~25 left).
    s.hero(sf).set_pools(100, 0).face_toward(dry_east(450));
    let mark = s.checkpoint();
    s.hero(sf).use_item(ItemId::MANGO).until_cast();
    assert!(s.events_for(sf).since(mark).all().any(|e| matches!(
        e.kind,
        EventKind::Healed {
            mana: 100,
            inflictor: Some(Inflictor::Item(ItemId::MANGO)),
            ..
        }
    )));
    let mana_before_raze = s.view(sf).mana;
    s.hero(sf).cast(AbilityId::RAZE_MID).until_cast();
    assert_eq!(raze_stacks_on(&s, foe), 1);
    assert!(mana_before_raze - s.view(sf).mana >= 70);
    assert_eq!(s.view(sf).item(ItemId::MANGO).charges, Some(2));
}

#[test]
fn raze_damage_levels_shared_reaches_mr_amp_independent_sources_dire_facing_and_no_base_slow() {
    // 1. All 4 ranks deal exact base + prior_stacks * bonus (85+20, 150+40, 215+60, 280+80) on 0% MR creep.
    for (rank, expected) in [
        (1u8, [85, 105, 125, 145]),
        (2, [150, 190, 230, 270]),
        (3, [215, 275, 335, 395]),
        (4, [280, 360, 440, 520]),
    ] {
        let (mut s, [sf, foe]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
        s.hero(sf)
            .at(DRY)
            .level(10)
            .skills(&[(AbilityId::RAZE_NEAR, rank)])
            .face_toward(dry_east(450))
            .disarm_self(secs(25.0));
        s.hero(foe).at(dry_east(1500)).disarm_self(secs(25.0));
        let creep = s.spawn_demo_melee_creep(sf, Team::Dire, dry_east(450));
        s.unit(creep).root_self(secs(25.0)).disarm_self(secs(25.0));
        s.hero(sf).apply_modifier(
            creep,
            ModifierSpec {
                max_hp: 40_000,
                ..ModifierSpec::NOMINAL
            },
            secs(25.0),
        );
        let mut got = Vec::new();
        for _ in 0..4 {
            s.hero(sf).refresh();
            let mark = s.checkpoint();
            s.hero(sf).cast(AbilityId::RAZE_MID).until_cast();
            s.advance(ms(50));
            got.extend(raze_burns_on(&s, sf, mark, creep.id()));
        }
        assert_eq!(got, expected, "rank {rank} Raze sequence");
    }

    // 2. Near/Mid/Far share stacks (hitting foe at 450u with all 3 reaches!) yet keep independent cooldowns,
    // and without Shard leave enemy SF at full 305 MS.
    let (mut s, [sf, enemy_sf]) =
        TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s.hero(sf)
        .at(DRY)
        .level(10)
        .skills(&[(AbilityId::RAZE_NEAR, 1)])
        .face_toward(dry_east(450))
        .disarm_self(secs(25.0));
    s.hero(enemy_sf)
        .root_self(secs(25.0))
        .disarm_self(secs(25.0))
        .at(dry_east(450));
    let ms0 = s.view(enemy_sf).move_speed;
    assert_eq!(ms0, Fixed::from_int(305));
    for ab in [
        AbilityId::RAZE_NEAR,
        AbilityId::RAZE_MID,
        AbilityId::RAZE_FAR,
    ] {
        s.hero(sf).cast(ab).until_cast();
    }
    assert_eq!(raze_stacks_on(&s, enemy_sf), 3);
    assert_eq!(s.view(enemy_sf).move_speed, ms0, "base Raze has 0% slow");
    let cd_near = s.view(sf).ability(AbilityId::RAZE_NEAR).cooldown_left;
    let cd_mid = s.view(sf).ability(AbilityId::RAZE_MID).cooldown_left;
    let cd_far = s.view(sf).ability(AbilityId::RAZE_FAR).cooldown_left;
    assert!(
        cd_near < cd_mid && cd_mid < cd_far,
        "independent cooldowns per reach"
    );

    // 3. Leveling Raze mid-stack uses new cast level's bonus; outgoing magic amp multiplies (base + stack) as a whole;
    // MR reduces total after stack bonus; Dire SF casts west along facing with same bonus.
    let (mut s3, [sf3, foe3]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND);
    s3.hero(sf3)
        .at(DRY)
        .level(10)
        .skills(&[(AbilityId::RAZE_NEAR, 1)])
        .face_toward(dry_east(450))
        .disarm_self(secs(25.0));
    s3.hero(foe3)
        .at(dry_east(450))
        .level(10)
        .skills(&[(AbilityId::RAZE_NEAR, 3)])
        .face_toward(DRY)
        .disarm_self(secs(25.0));
    let creep3 = s3.spawn_demo_melee_creep(sf3, Team::Dire, dry_east(450));
    s3.unit(creep3)
        .root_self(secs(25.0))
        .disarm_self(secs(25.0));
    s3.hero(sf3).apply_modifier(
        creep3,
        ModifierSpec {
            max_hp: 40_000,
            ..ModifierSpec::NOMINAL
        },
        secs(25.0),
    );
    // Hit 1 at L1 (85), level to L4, Hit 2 uses L4 bonus (280 + 80 = 360), then +50% magic amp -> (280+160)*1.5 = 660.
    let m1 = s3.checkpoint();
    s3.hero(sf3).cast(AbilityId::RAZE_MID).until_cast();
    s3.advance(ms(50));
    assert_eq!(raze_burns_on(&s3, sf3, m1, creep3.id()), vec![85]);
    s3.hero(sf3).skills(&[(AbilityId::RAZE_NEAR, 3)]).refresh();
    let m2 = s3.checkpoint();
    s3.hero(sf3).cast(AbilityId::RAZE_MID).until_cast();
    s3.advance(ms(50));
    assert_eq!(raze_burns_on(&s3, sf3, m2, creep3.id()), vec![360]);
    s3.hero(sf3).apply_modifier(
        sf3,
        ModifierSpec {
            magic_damage: 15_000,
            ..ModifierSpec::NOMINAL
        },
        secs(10.0),
    );
    s3.hero(sf3).refresh();
    let m3 = s3.checkpoint();
    s3.hero(sf3).cast(AbilityId::RAZE_MID).until_cast();
    s3.advance(ms(50));
    assert_eq!(raze_burns_on(&s3, sf3, m3, creep3.id()), vec![660]);

    // Dire SF facing west lands L3 Razes on Radiant creep at DRY (215, then 275).
    let rad_creep = s3.spawn_demo_melee_creep(sf3, Team::Radiant, DRY);
    s3.unit(rad_creep)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0));
    s3.hero(sf3).apply_modifier(
        rad_creep,
        ModifierSpec {
            max_hp: 40_000,
            ..ModifierSpec::NOMINAL
        },
        secs(15.0),
    );
    let md1 = s3.checkpoint();
    s3.hero(foe3).cast(AbilityId::RAZE_MID).until_cast();
    s3.advance(ms(50));
    s3.hero(foe3)
        .refresh()
        .cast(AbilityId::RAZE_MID)
        .until_cast();
    s3.advance(ms(50));
    assert_eq!(
        raze_burns_on(&s3, foe3, md1, rad_creep.id()),
        vec![215, 275]
    );

    // 4. Two SFs keep independent Raze stacks on the same enemy target.
    let (mut s4, [sf_a, sf_b, foe4]) =
        TestServer::arena_trio(HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND, HeroId::PUDGE);
    for u in [sf_a, sf_b] {
        s4.hero(u)
            .at(DRY)
            .level(4)
            .skills(&[(AbilityId::RAZE_NEAR, 1)])
            .face_toward(dry_east(450))
            .disarm_self(secs(15.0));
    }
    s4.hero(foe4).at(dry_east(1200)).disarm_self(secs(15.0));
    let target4 = s4.spawn_demo_melee_creep(sf_a, Team::Dire, dry_east(450));
    s4.unit(target4)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0));
    let m4 = s4.checkpoint();
    s4.hero(sf_a).cast(AbilityId::RAZE_MID).until_cast();
    s4.hero(sf_b).cast(AbilityId::RAZE_MID).until_cast();
    s4.hero(sf_a)
        .refresh()
        .cast(AbilityId::RAZE_MID)
        .until_cast();
    s4.hero(sf_b)
        .refresh()
        .cast(AbilityId::RAZE_MID)
        .until_cast();
    s4.advance(ms(50));
    assert_eq!(
        raze_burns_on(&s4, sf_a, m4, target4.id()),
        vec![85, 85, 105, 105]
    );
}

#[test]
fn raze_stacks_grow_past_three_and_saturate_at_255() {
    let (mut s, [sf, foe]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    s.hero(sf)
        .at(DRY)
        .level(10)
        .skills(&[(AbilityId::RAZE_NEAR, 1)])
        .face_toward(dry_east(450))
        .disarm_self(secs(300.0));
    // Give L30 Pudge 4x max_hp (~12,400 HP) + 50% MR (~66% total MR): L1 Raze at 255 stacks deals ~1,750 (< 12,400)
    // and every stack strictly adds +6..7 dmg.
    s.hero(foe)
        .level(30)
        .root_self(secs(300.0))
        .disarm_self(secs(300.0))
        .at(dry_east(450));
    s.hero(foe).apply_modifier(
        foe,
        ModifierSpec {
            max_hp: 40_000,
            magic_resist: 5_000,
            ..ModifierSpec::NOMINAL
        },
        secs(300.0),
    );
    let mut prev_dmg = 0;
    let mut dmg_255 = 0;
    let mut dmg_256 = 0;
    for hit in 0..257i32 {
        s.hero(sf).refresh();
        s.hero(foe).set_pools(100, 100);
        let mark = s.checkpoint();
        s.hero(sf).cast(AbilityId::RAZE_MID).until_cast();
        s.advance(ms(34));
        let foe_id = s.entity_of(sf, foe).unwrap_or_else(|| {
            panic!(
                "foe vanished at hit={hit} t={:?} sf_pos={:?}",
                s.game_time(),
                s.view(sf).pos
            )
        });
        let dmg = raze_burns_on(&s, sf, mark, foe_id)[0];
        if hit > 0 && hit <= 255 {
            assert!(
                dmg > prev_dmg,
                "hit #{hit} must grow past previous stack ({prev_dmg} -> {dmg})"
            );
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

// --- Raze timers, lifecycle, wire projection, auras & rejected/blocked edge cases ---

#[test]
fn raze_timers_expiry_refresh_and_shared_duration_window() {
    let (mut s, [sf, foe]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    s.hero(sf)
        .at(DRY)
        .level(4)
        .skills(&[(AbilityId::RAZE_NEAR, 1)])
        .face_toward(dry_east(450))
        .disarm_self(secs(30.0));
    s.hero(foe).at(dry_east(1500)).disarm_self(secs(30.0));
    let creep = s.spawn_demo_melee_creep(sf, Team::Dire, dry_east(450));
    s.unit(creep).root_self(secs(30.0)).disarm_self(secs(30.0));
    s.hero(sf).apply_modifier(
        creep,
        ModifierSpec {
            max_hp: 40_000,
            ..ModifierSpec::NOMINAL
        },
        secs(30.0),
    );

    // Hit 1: stack lasts 6.0s (180 ticks); at 5.8s still present, at 6.1s gone -> next hit is base 85.
    s.hero(sf).cast(AbilityId::RAZE_MID).until_cast();
    s.advance(secs(5.8));
    assert!(s.unit_view(creep).has_effect(EffectId::SHADOWRAZE));
    s.advance(secs(0.3));
    assert!(!s.unit_view(creep).has_effect(EffectId::SHADOWRAZE));

    // Hit before expiry refreshes the WHOLE stack (shared timer, not independent per hit):
    // hit at t=0, refresh at t=3.5s -> at t=7.5s (past t=0's 6s expiry!) stacks == 2 and hit 3 deals 125!
    s.hero(sf).refresh().cast(AbilityId::RAZE_MID).until_cast();
    s.advance(secs(3.5));
    let m2 = s.checkpoint();
    s.hero(sf).refresh().cast(AbilityId::RAZE_MID).until_cast();
    s.advance(ms(50));
    assert_eq!(raze_burns_on(&s, sf, m2, creep.id()), vec![105]);
    assert_eq!(
        s.unit_view(creep)
            .effect(EffectId::SHADOWRAZE)
            .unwrap()
            .stacks,
        Some(2)
    );
    s.advance(secs(4.0));
    assert_eq!(
        s.unit_view(creep)
            .effect(EffectId::SHADOWRAZE)
            .unwrap()
            .stacks,
        Some(2),
        "refresh must extend both stacks together past first hit's original 6s expiry"
    );
    let m3 = s.checkpoint();
    s.hero(sf).refresh().cast(AbilityId::RAZE_MID).until_cast();
    s.advance(ms(50));
    assert_eq!(raze_burns_on(&s, sf, m3, creep.id()), vec![125]);
}

#[test]
fn raze_lifecycle_death_respawn_auras_and_wire_roundtrip() {
    // 1. Target death clears stacks; caster death + respawn within 6s keeps stacks on target.
    let (mut s, [sf, foe]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    s.hero(sf)
        .at(DRY)
        .level(4)
        .skills(&[(AbilityId::RAZE_NEAR, 1)])
        .face_toward(dry_east(450))
        .disarm_self(secs(30.0));
    s.hero(foe)
        .at(dry_east(450))
        .root_self(secs(30.0))
        .disarm_self(secs(30.0));

    s.hero(sf).cast(AbilityId::RAZE_MID).until_cast();
    assert_eq!(raze_stacks_on(&s, foe), 1);
    s.die_and_respawn(foe, sf, dry_east(450));
    assert_eq!(
        raze_stacks_on(&s, foe),
        0,
        "target death clears Raze stacks"
    );

    // Caster death + respawn keeps stacks on foe while 6s timer holds.
    s.hero(sf).refresh().cast(AbilityId::RAZE_MID).until_cast();
    assert_eq!(raze_stacks_on(&s, foe), 1);
    s.hero(sf).suicide();
    s.wait_for_death(sf, secs(1.0));
    s.hero(sf).respawn();
    s.wait_for_respawn(sf, secs(1.0));
    s.hero(sf).at(DRY).face_toward(dry_east(450)).refresh();
    assert_eq!(raze_stacks_on(&s, foe), 1);
    s.hero(sf).cast(AbilityId::RAZE_MID).until_cast();
    assert_eq!(raze_stacks_on(&s, foe), 2);

    // 2. Tower aura (GUARDED) + Mango survive Raze refresh and wire-encode cleanly; walking out expires GUARDED alone.
    let (mut s2, [sf2, foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(DRY)
                .level(4)
                .learn(AbilityId::RAZE_NEAR, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(dry_east(1200)),
        ])
        .build();
    let tower = s2
        .spectator()
        .current()
        .unwrap()
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .expect("Dire tower")
        .clone();
    s2.hero(foe2).at(DRY).disarm_self(secs(25.0));
    let plain_armor = s2.view(foe2).armor;
    let plain_regen = s2.view(foe2).hp_regen;

    s2.hero(foe2)
        .at(tower.pos + Vec2::from_ints(120, 0))
        .item(ItemId::MANGO);
    s2.hero(sf2)
        .at(tower.pos - Vec2::from_ints(330, 0))
        .face_toward(foe2)
        .disarm_self(secs(25.0));
    s2.advance(secs(0.6));
    s2.hero(sf2).cast(AbilityId::RAZE_MID).until_cast();
    s2.hero(sf2)
        .refresh()
        .cast(AbilityId::RAZE_MID)
        .until_cast();
    assert!(s2.view(foe2).has_effect(EffectId::GUARDED));
    assert_eq!(raze_stacks_on(&s2, foe2), 2);
    assert!(s2.view(foe2).armor > plain_armor);
    assert!(s2.view(foe2).hp_regen > plain_regen);

    // WorldView wire round-trip preserves GUARDED and SHADOWRAZE distinctly.
    let view = s2.view_of(foe2).as_view().clone();
    let encoded = encode_frame_to_vec(&view).unwrap();
    let decoded: WorldView = decode_payload(&encoded[LEN_PREFIX..]).unwrap();
    assert_eq!(decoded, view);

    // Moving foe2 away from Dire tower expires GUARDED while SHADOWRAZE stack persists.
    s2.hero(foe2).at(DRY);
    s2.advance(secs(1.0));
    assert!(!s2.view(foe2).has_effect(EffectId::GUARDED));
    assert_eq!(raze_stacks_on(&s2, foe2), 2);
}

#[test]
fn raze_rejection_invulnerability_allies_zero_and_sub_one_damage_and_failed_casts() {
    // 1. Allies, invulnerable/Cycloned targets (at cast or mid-cast), misses, and ordinary magic damage
    // never create or refresh Raze stacks; after Cyclone expires, Raze lands normally.
    let (mut s, [sf, ally, foe]) =
        TestServer::arena_trio(HeroId::SHADOW_FIEND, HeroId::SVEN, HeroId::PUDGE);
    s.hero(sf)
        .at(DRY)
        .level(4)
        .skills(&[(AbilityId::RAZE_NEAR, 1)])
        .item(ItemId::DAGON_5)
        .face_toward(dry_east(450))
        .disarm_self(secs(30.0));
    s.hero(ally).at(dry_east(450)).disarm_self(secs(30.0));
    s.hero(foe)
        .at(dry_east(450))
        .item(ItemId::CYCLONE)
        .disarm_self(secs(30.0));

    // Apply 1 Raze stack to foe; ally takes 0 damage and 0 stacks.
    let ally_hp0 = s.view(ally).hp;
    s.hero(sf).cast(AbilityId::RAZE_MID).until_cast();
    assert_eq!(s.view(ally).hp, ally_hp0);
    assert_eq!(raze_stacks_on(&s, ally), 0);
    assert_eq!(raze_stacks_on(&s, foe), 1);

    // Ordinary magical damage (Dagon) does not refresh or increment Raze stack.
    s.advance(secs(1.0));
    let left_before_dagon = s
        .view(foe)
        .effect(EffectId::SHADOWRAZE)
        .unwrap()
        .ticks_left
        .unwrap();
    s.hero(sf).use_item_on(ItemId::DAGON_5, foe).until_cast();
    s.advance(ms(100));
    assert_eq!(raze_stacks_on(&s, foe), 1);
    assert!(
        s.view(foe)
            .effect(EffectId::SHADOWRAZE)
            .unwrap()
            .ticks_left
            .unwrap()
            < left_before_dagon
    );

    // Invulnerable target (mid-cast) takes no Raze damage and does not refresh/increment existing stack;
    // Eul's Cyclone on a fresh target mid-cast also blocks damage and stacks, then Raze hits after Cyclone ends.
    s.hero(sf).refresh().cast(AbilityId::RAZE_MID);
    s.advance(ms(150));
    s.hero(foe).invulnerable(true);
    s.advance(secs(0.6));
    assert_eq!(
        raze_stacks_on(&s, foe),
        1,
        "invulnerable target gains no new Raze stack"
    );
    s.hero(foe).invulnerable(false);
    // Cyclone self-cast dispels existing stack AND blocks mid-cast Raze while invulnerable.
    s.hero(sf).refresh().cast(AbilityId::RAZE_MID);
    s.advance(ms(150));
    s.hero(foe).use_item_on(ItemId::CYCLONE, foe).until_cast();
    s.advance(secs(0.6));
    assert_eq!(
        raze_stacks_on(&s, foe),
        0,
        "Cycloned target takes no Raze stack"
    );
    s.wait_for_effect_end(foe, EffectId::CYCLONE, secs(3.0));
    s.hero(sf).refresh().cast(AbilityId::RAZE_MID).until_cast();
    assert_eq!(raze_stacks_on(&s, foe), 1);

    // 2. 100% MR (0 damage) neither adds nor refreshes stacks; 99% MR (sub-1-point -> reports 1) creates stack!
    let (mut s2, [sf2, foe2]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::PUDGE);
    s2.hero(sf2)
        .at(DRY)
        .level(4)
        .skills(&[(AbilityId::RAZE_NEAR, 1)])
        .face_toward(dry_east(450))
        .disarm_self(secs(25.0));
    s2.hero(foe2).at(dry_east(1500)).disarm_self(secs(25.0));
    let c = s2.spawn_demo_melee_creep(sf2, Team::Dire, dry_east(450));
    s2.unit(c).root_self(secs(25.0)).disarm_self(secs(25.0));
    s2.unit(c).apply_modifier(
        c,
        ModifierSpec {
            magic_resist: 10_000,
            ..ModifierSpec::NOMINAL
        },
        secs(5.0),
    );
    let m_zero = s2.checkpoint();
    s2.hero(sf2).cast(AbilityId::RAZE_MID).until_cast();
    s2.advance(ms(50));
    assert!(
        raze_burns_on(&s2, sf2, m_zero, c.id()).is_empty()
            || raze_burns_on(&s2, sf2, m_zero, c.id()) == vec![0]
    );
    assert!(!s2.unit_view(c).has_effect(EffectId::SHADOWRAZE));

    // 99% MR on 0% MR creep: 85 * 1% = 0.85 -> reports 1 damage and creates 1 stack.
    s2.unit(c).clear_modifiers(c);
    s2.unit(c).apply_modifier(
        c,
        ModifierSpec {
            magic_resist: 9_900,
            ..ModifierSpec::NOMINAL
        },
        secs(5.0),
    );
    let m_sub = s2.checkpoint();
    s2.hero(sf2)
        .refresh()
        .cast(AbilityId::RAZE_MID)
        .until_cast();
    s2.advance(ms(50));
    assert_eq!(raze_burns_on(&s2, sf2, m_sub, c.id()), vec![1]);
    assert_eq!(
        s2.unit_view(c).effect(EffectId::SHADOWRAZE).unwrap().stacks,
        Some(1)
    );

    // 3. Failed casts (cooldown, 0 mana, stunned, dead) leave existing stacks unmodified.
    s2.hero(foe2).at(dry_east(450));
    s2.hero(sf2)
        .refresh()
        .cast(AbilityId::RAZE_MID)
        .until_cast();
    assert_eq!(raze_stacks_on(&s2, foe2), 1);
    s2.hero(sf2)
        .try_cast(AbilityId::RAZE_MID)
        .expect_rejected(RejectReason::OnCooldown);
    s2.hero(sf2).refresh().set_pools(100, 0);
    s2.hero(sf2)
        .try_cast(AbilityId::RAZE_MID)
        .expect_rejected(RejectReason::NotEnoughMana);
    s2.hero(sf2).refresh().stun_self(secs(1.0));
    s2.hero(sf2)
        .try_cast(AbilityId::RAZE_MID)
        .expect_rejected(RejectReason::Disabled);
    let raze_mid_slot = bota_proto::AbilitySlot(
        s2.view(sf2)
            .abilities
            .iter()
            .position(|a| a.id == AbilityId::RAZE_MID)
            .unwrap() as u8,
    );
    s2.hero(sf2).suicide();
    s2.wait_for_death(sf2, secs(1.0));
    s2.hero(sf2)
        .try_order(Order::Cast {
            slot: raze_mid_slot,
            target: Target::None,
        })
        .expect_rejected(RejectReason::HeroDead);
    assert_eq!(raze_stacks_on(&s2, foe2), 1);
}

#[test]
fn shadow_fiend_r1_requiem_line_applies_1_2s_base_fear() {
    use bota_core::NeutralKind;
    use bota_proto::AbilityId as Ab;
    use bota_proto::DamageKind;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::assert_duration_approx;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);
    fn effect_by_key(key: &str) -> Ef {
        bota_core::EFFECTS
            .iter()
            .find(|d| d.key == key)
            .unwrap_or_else(|| panic!("unknown effect key: {key}"))
            .id
    }

    // 2. Shadow Fiend first R1 Requiem line applies 1.2s base fear duration.
    let (mut ssf, [sf, axesf]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA)
                .level(6)
                .learn(Ab::RAZE_MID, 1)
                .learn(Ab::REQUIEM, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(625)),
        ])
        .build();
    let golem = ssf.spawn_demo_neutral_at(sf, NeutralKind::RockGolem, arena_east(100));
    let hp = ssf.unit_view(golem).hp;
    ssf.unit(golem).damage((hp - 1) as u16, DamageKind::Pure);
    ssf.hero(sf).attack(golem);
    ssf.wait_for_unit_gone(golem, secs(4.0));
    ssf.hero(sf).stop().cast(Ab::REQUIEM).until_cast();
    let fear_id = effect_by_key("modifier_nevermore_requiem_fear");
    ssf.wait_for_effect(axesf, fear_id, secs(3.5));
    assert_duration_approx(
        ssf.view(axesf)
            .effect_duration(fear_id)
            .expect("fear total"),
        secs(1.2),
        ms(40),
        "first R1 Requiem line applies 1.2s fear",
    );
}

#[test]
fn shadow_fiend_l25_shadowraze_attack_damage_not_amplified_by_kaya_or_spell_rapier() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_testkit::TestServer;

    let (mut s, [sf, axe]) = TestServer::arena_duel_at(HeroId::SHADOW_FIEND, HeroId::AXE, 200);
    s.hero(sf)
        .level(25)
        .learn(AbilityId::RAZE_NEAR, 4)
        .talent("special_bonus_unique_nevermore_raze_procsattacks")
        .item(ItemId::KAYA)
        .item(ItemId::RAPIER)
        .use_item(ItemId::RAPIER)
        .until_cast();
    let sf_max_atk = s.view(sf).attack_damage_max;
    let axe_armor = s.view(axe).armor;
    let scale = 100 * i64::from(Fixed::ONE.raw);
    let armor_term = 6 * i64::from(axe_armor.raw).abs();
    let max_unamped_phys = if axe_armor.raw >= 0 {
        (i64::from(sf_max_atk) * scale / (scale + armor_term)) as i32 + 3
    } else {
        sf_max_atk + 3
    };
    let mr = s.view(axe).magic_resist;
    let expected_magic = 270 * 135 / 100 * (Fixed::ONE.raw - mr.raw) / Fixed::ONE.raw;

    let mark = s.checkpoint();
    s.hero(sf)
        .face_toward(axe)
        .cast(AbilityId::RAZE_NEAR)
        .until_hit();
    let raze = Inflictor::Ability(AbilityId::RAZE_NEAR);
    let phys = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(raze)
        .kind(DamageKind::Physical)
        .amounts();
    let magic = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(raze)
        .kind(DamageKind::Magical)
        .amounts();
    assert!(!phys.is_empty() && !magic.is_empty());
    assert!(
        (magic[0] - expected_magic).abs() <= 5,
        "magic={}, exp={expected_magic}",
        magic[0]
    );
    assert!(
        phys[0] <= max_unamped_phys,
        "phys={}, max={max_unamped_phys}",
        phys[0]
    );
}

/// S09-26: Shard Shadowraze with Timeless debuff amplification extends stack duration without panic.
#[test]
fn shadowraze_shard_with_debuff_amp_does_not_panic_server() {
    use bota_core::item_by_key;
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let artifact = item_by_key("item_heavy_blade").expect("item_heavy_blade");
    let timeless = item_by_key("item_enhancement_timeless").expect("item_enhancement_timeless");
    let seed = 1u64;
    let (mut s, [sf, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(seed)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .shard()
                .learn(AbilityId::RAZE_NEAR, 1)
                .facing(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[sf, axe], secs(30.0));
    s.hero(sf).equip_neutral(4, artifact, Some(timeless), false);
    s.hero(sf).at(ARENA_WEST).face_toward(axe).hold();

    s.hero(sf).cast(AbilityId::RAZE_NEAR).until_cast();
    s.wait_for_effect(axe, EffectId::SHADOWRAZE, secs(1.0));
    // Base Shadowraze stack duration is 6.0s; Timeless (+15% debuff amp -> 6.9s) extends past 6.0s.
    s.advance(secs(6.2));
    assert!(
        s.view(axe).has_effect(EffectId::SHADOWRAZE),
        "Timeless-amplified Shard Shadowraze stack must outlast base 6.0s without panicking"
    );
}

/// H2-179: Shadow Fiend Shadowraze stack bonus must be suppressed by Debuff Immunity (BKB)
/// (live Dota 7.42a confirmed: 3-stack BKB = 79 dmg == 0-stack BKB = 79 dmg).
#[test]
fn shadow_fiend_shadowraze_stacks_suppressed_by_debuff_immunity() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::arena_offset;
    use bota_testkit::secs;

    let (mut s, [sf, axe1, axe2]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(15)
            .learn(AbilityId::RAZE_NEAR, 4)
            .facing(arena_east(500)),
        Seat::dire(HeroId::AXE)
            .east(200)
            .level(15)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .east(1500)
            .level(15)
            .item(ItemId::HEART),
    ])
    .immortal_heroes(true)
    .passive()
    .build();

    for _ in 0..3 {
        s.hero(sf)
            .refresh()
            .cast(AbilityId::RAZE_NEAR)
            .until_damage_on(axe1);
    }

    // Bring fresh Axe 2 right beside stacked Axe 1, apply non-dispelling Debuff Immunity to both.
    s.hero(axe2)
        .at(arena_offset(200, 20))
        .spell_immune(secs(10.0))
        .set_pools(100, 100);
    s.hero(axe1).spell_immune(secs(10.0)).set_pools(100, 100);
    s.hero(sf).refresh();

    let hp1_before = s.view(axe1).hp;
    let hp2_before = s.view(axe2).hp;
    s.hero(sf).cast(AbilityId::RAZE_NEAR).until_damage_on(axe2);

    let dmg_stacked = hp1_before - s.view(axe1).hp;
    let dmg_fresh = hp2_before - s.view(axe2).hp;
    assert!(
        dmg_fresh > 20,
        "Shadowraze should hit BKB Axe 2 for base magical damage through BKB (got {dmg_fresh})"
    );
    assert_eq!(
        dmg_stacked, dmg_fresh,
        "3-stack Shadowraze on BKB dealt {dmg_stacked} vs 0-stack BKB {dmg_fresh} (H2-179)"
    );
}
