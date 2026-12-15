//! Black-box causal end-to-end tests for Shadow Fiend (`npc_dota_hero_nevermore`, Dota 7.42a):
//! Shadowraze, Necromastery souls, Feast of Souls, Presence of the Dark Lord, and Requiem of Souls.

use dotaoss_core::{NeutralKind, item_by_key};
use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, CastView, DamageKind, EffectId as Ef, EntityId, EventKind, Fixed,
    HeroId, Inflictor, ItemId, LEN_PREFIX, ModifierSpec, Order, RejectReason, StatusFlags, Target,
    Team, UnitKind, Vec2, WorldView, decode_payload, encode_frame_to_vec,
};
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

fn souls_of(s: &TestServer, sf: SeatHandle) -> u32 {
    s.view(sf).effect_stacks(Ef::SOULS).unwrap_or(0)
}

fn raze_stacks_on(s: &TestServer, unit: SeatHandle) -> u32 {
    s.view(unit).effect_stacks(Ef::SHADOWRAZE).unwrap_or(0)
}

fn respawn_at(s: &mut TestServer, seat: SeatHandle, pos: Vec2) {
    s.hero(seat).respawn();
    s.wait_respawn(seat);
    s.hero(seat).at(pos);
}

fn give_souls(s: &mut TestServer, sf: SeatHandle, foe: SeatHandle, count: u32) {
    let saved = s.view(foe).pos;
    for _ in 0..(count / 4) {
        s.hero(sf).destroy(foe);
        s.wait_death(foe);
        respawn_at(s, foe, saved);
    }
    for _ in 0..(count % 4) {
        let c = s.spawn_demo_melee_creep(sf, Team::Dire, s.view(sf).pos + Vec2::from_ints(200, 0));
        s.hero(sf).destroy(c);
        s.wait_gone(c);
    }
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

// --- Kit & Necromastery ---

#[test]
fn kit_order_and_level_one_necromastery_without_spending_a_point() {
    let (mut s, [sf, _]) = sf_duel(1, &[], HeroId::PUDGE, 1200);
    let v = s.view(sf);
    assert_eq!(
        v.ability_bar(),
        vec![
            Ab::RAZE_NEAR,
            Ab::RAZE_MID,
            Ab::RAZE_FAR,
            Ab::FEAST_OF_SOULS,
            Ab::PRESENCE,
            Ab::REQUIEM
        ]
    );
    assert_eq!(v.ability(Ab::FEAST_OF_SOULS).learnable, Some(true));

    let creep = s.spawn_demo_melee_creep(sf, Team::Dire, arena_east(400));
    s.hero(sf).destroy(creep);
    s.wait_gone(creep);
    let soul_eff = s.view(sf).effect(Ef::SOULS).expect("SOULS effect");
    assert_eq!((soul_eff.stacks, soul_eff.ticks_left), (Some(1), None));
}

#[test]
fn necromastery_gathers_own_kills_caps_at_twenty_and_scales_with_level() {
    let (mut s, [sf, foe]) = sf_duel(1, &[], HeroId::SHADOW_DEMON, 500);

    // Uncredited death (suicide) grants 0 souls; SF kill on hero grants 4; cap at 20.
    s.hero(foe).suicide();
    s.wait_death(foe);
    assert_eq!(souls_of(&s, sf), 0);
    respawn_at(&mut s, foe, arena_east(500));
    s.hero(foe).disarm_self(30.s());

    s.hero(sf).destroy(foe);
    s.wait_death(foe);
    assert_eq!(souls_of(&s, sf), 4, "hero kill awards 4 souls");
    respawn_at(&mut s, foe, arena_east(500));
    s.hero(foe).disarm_self(30.s());

    give_souls(&mut s, sf, foe, 16);
    assert_eq!(souls_of(&s, sf), 20);
    let extra = s.spawn_demo_melee_creep(sf, Team::Dire, arena_east(300));
    s.hero(sf).destroy(extra);
    s.wait_gone(extra);
    assert_eq!(souls_of(&s, sf), 20);

    // Damage per soul scales 1 + 0.8 per 6 hero levels (compare at identical hero level).
    let (mut s_bare, [bare, _]) = sf_duel(1, &[], HeroId::PUDGE, 1200);
    for (lvl, added) in [(6u8, 36i32), (12, 52), (18, 68), (24, 84), (30, 100)] {
        s.hero(sf).level(lvl);
        s_bare.hero(bare).level(lvl);
        s.advance(50.ms());
        s_bare.advance(50.ms());
        assert_eq!(
            s.view(sf).attack_damage_min - s_bare.view(bare).attack_damage_min,
            added,
            "20 souls at L{lvl}"
        );
    }
}

#[test]
fn necromastery_respects_break_and_loses_thirty_percent_on_death() {
    let (mut s, [sf, foe]) = sf_duel(1, &[], HeroId::SHADOW_DEMON, 400);
    give_souls(&mut s, sf, foe, 10);
    let dmg_before = s.view(sf).attack_damage_min;

    // Break keeps existing soul damage working, but blocks gathering new souls.
    s.hero(sf).break_passives(5.s());
    s.expect_status(sf, StatusFlags::BROKEN);
    assert_eq!(s.view(sf).attack_damage_min, dmg_before);
    let c = s.spawn_demo_melee_creep(sf, Team::Dire, arena_east(250));
    s.hero(sf).destroy(c);
    s.wait_gone(c);
    assert_eq!(souls_of(&s, sf), 10, "broken SF gathers 0 new souls");

    // On death, SF loses 30% rounded down of souls (10 -> 7).
    s.hero(sf).suicide();
    s.wait_death(sf);
    respawn_at(&mut s, sf, ARENA_WEST);
    assert_eq!(souls_of(&s, sf), 7);
}

// --- Shadowraze geometry, cast point, order queueing, fog & towers ---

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
        s.view(sf).cast,
        Some(CastView { ability: Some(Ab::RAZE_NEAR), goes_off_in }) if !goes_off_in.is_zero()
    ));
    let enemy_sf = s.seen_hero(foe, sf);
    assert_eq!(enemy_sf.cast, None, "enemy must not receive CastView");
    assert!(enemy_sf.statuses.bits & StatusFlags::CASTING != 0);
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
fn raze_cast_point_cancelled_by_stop_hold_and_stun() {
    for cancel_mode in ["stop", "hold", "stun"] {
        let (mut s, [sf, foe]) = sf_duel(1, &[(Ab::RAZE_NEAR, 1)], HeroId::PUDGE, 200);
        let mana0 = s.view(sf).mana;
        let mark = s.checkpoint();
        s.hero(sf).cast(Ab::RAZE_NEAR);
        s.advance(150.ms());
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
                        target: Target::Pos(arena_offset(0, 400)),
                    })
                    .stun_self(1.s());
            }
            _ => unreachable!(),
        }
        s.advance(0.7.s());
        assert!(raze_burns_on(&s, sf, mark, s.entity_of(sf, foe).unwrap()).is_empty());
        assert!(s.view(sf).ability_ready(Ab::RAZE_NEAR) && s.view(sf).mana >= mana0);
        if cancel_mode == "stun" {
            s.advance(1.s());
            assert!(s.view(sf).pos.y > ARENA_WEST.y + Fixed::from_int(30));
        }
    }
}

#[test]
fn raze_cast_point_allows_followup_move_and_queues_all_three_razes() {
    // Move issued mid-cast-point lets Raze land, then walks immediately.
    let (mut s, [sf, foe]) = sf_duel(1, &[(Ab::RAZE_NEAR, 1)], HeroId::PUDGE, 200);
    let mark = s.checkpoint();
    s.hero(sf).cast(Ab::RAZE_NEAR);
    s.advance(150.ms());
    s.hero(sf).move_to(arena_offset(0, 400));
    s.advance(1.s());
    assert!(!raze_burns_on(&s, sf, mark, s.entity_of(sf, foe).unwrap()).is_empty());
    assert!(s.view(sf).pos.y > ARENA_WEST.y + Fixed::from_int(30));

    // Q, W, E pressed during cast point fire in turn.
    let (mut s3, [sf3, _]) = sf_duel(10, &[(Ab::RAZE_NEAR, 1)], HeroId::PUDGE, 1200);
    s3.hero(sf3).item("item_mystic_staff");
    let cast_seq: Vec<Ab> = s3
        .measure(sf3, |s| {
            s.hero(sf3).cast(Ab::RAZE_NEAR);
            s.hero(sf3).cast(Ab::RAZE_MID);
            s.hero(sf3).cast(Ab::RAZE_FAR);
            s.advance(2.5.s());
        })
        .all()
        .filter_map(|e| match e.kind {
            EventKind::AbilityCast { ability, .. } => Some(ability),
            _ => None,
        })
        .collect();
    assert_eq!(cast_seq, vec![Ab::RAZE_NEAR, Ab::RAZE_MID, Ab::RAZE_FAR]);
}

#[test]
fn raze_scales_damage_by_two_per_soul() {
    for (held, expected) in [(0u32, 89i32), (7, 103), (20, 130)] {
        let (mut s, [sf, foe]) = sf_duel(
            4,
            &[(Ab::RAZE_NEAR, 1), (Ab::PRESENCE, 1)],
            HeroId::PUDGE,
            1200,
        );
        give_souls(&mut s, sf, foe, held);
        let creep = spawn_raze_creep(&mut s, sf, arena_east(450), false);
        let mark = s.checkpoint();
        s.hero(sf).cast(Ab::RAZE_MID).until_cast();
        s.advance(50.ms());
        assert_eq!(raze_burns_on(&s, sf, mark, creep.id()), vec![expected]);
    }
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

// --- Presence of the Dark Lord ---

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
fn presence_stronger_aura_wins_and_amplifies_physical_attacks() {
    let (mut s, [sf_strong, _, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(10)
            .learn(Ab::PRESENCE, 4),
        Seat::rad(HeroId::SHADOW_FIEND)
            .east(-200)
            .level(4)
            .learn(Ab::PRESENCE, 1),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .passive()
    .build();
    let creep = spawn_raze_creep(&mut s, sf_strong, arena_east(300), false);
    s.advance(0.5.s());
    // Melee creep 2 base armor - 7 from rank-4 Presence = -5 (not -9.5).
    assert_eq!(s.unit_view(creep).armor, Fixed::from_int(-5));

    // Negative armor amplifies SF's physical attack vs 0-Presence baseline.
    let hit_creep = |with_presence: bool| {
        let skills: &[(Ab, u8)] = if with_presence {
            &[(Ab::PRESENCE, 4)]
        } else {
            &[]
        };
        let (mut sp, [sfp, _]) = TestServer::arena([
            Seat::rad(HeroId::SHADOW_FIEND).level(7).skills(skills),
            Seat::dire(HeroId::PUDGE).east(1200).passive(),
        ])
        .build();
        let c = spawn_raze_creep(&mut sp, sfp, arena_east(300), false);
        sp.advance(150.ms());
        sp.measure(sfp, |s| {
            s.hero(sfp).attack(c).until_hit();
        })
        .damaged_unit(c.id())
        .by_attack()
        .amounts()[0]
    };
    let (dmg_hi, dmg_lo) = (hit_creep(true), hit_creep(false));
    assert!(dmg_hi > dmg_lo + 10, "with={dmg_hi}, without={dmg_lo}");
}

// --- Requiem of Souls, Scepter, Shard & Determinism ---

#[test]
fn requiem_lines_point_blank_fear_no_mr_tear_and_zero_souls() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(6)
            .skills(&[(Ab::PRESENCE, 1), (Ab::REQUIEM, 1)]),
        Seat::dire(HeroId::SHADOW_FIEND).east(1200),
    ])
    .with_spectator()
    .passive()
    .build();
    give_souls(&mut s, sf, foe, 5);
    assert_eq!(souls_of(&s, sf), 5);

    let creep = spawn_raze_creep(&mut s, sf, arena_east(400), false);
    s.hero(foe).at(arena_east(60));
    let foe_mr0 = s.view(foe).magic_resist;
    let mark = s.checkpoint();
    s.hero(sf).cast(Ab::REQUIEM);
    s.advance(1.s());
    let count_lines = |s: &TestServer| {
        s.spectator()
            .current()
            .unwrap()
            .projectiles
            .iter()
            .filter(|p| p.inflictor == Some(Inflictor::Ability(Ab::REQUIEM)))
            .count()
    };
    assert_eq!(count_lines(&s), 0, "still in 1.67s cast point");
    s.wait_until(1.2.s(), "Requiem launches 5 lines", |s| count_lines(s) == 5);
    assert_eq!(souls_of(&s, sf), 5, "casting Requiem keeps all souls");
    s.advance(0.6.s());
    s.expect_status(foe, StatusFlags::FEARED);
    assert_eq!(
        s.view(foe).magic_resist,
        foe_mr0,
        "7.42a Requiem tears no MR"
    );
    // The slow rides on Dota's `modifier_nevermore_requiem_slow`, which tears no resistance.
    s.expect_effect(foe, Ef::REQUIEM_SLOW);
    assert!(s.view(foe).pos.x > arena_east(100).x);
    assert_eq!(
        s.events_for(sf)
            .since(mark)
            .damaged_unit(creep.id())
            .by_ability(Ab::REQUIEM)
            .amounts(),
        vec![84]
    );

    // Requiem with 0 souls touches nobody yet still spends cooldown.
    let (mut s0, [sf0, foe0]) = sf_duel(6, &[(Ab::REQUIEM, 1)], HeroId::PUDGE, 100);
    let hp0 = s0.view(foe0).hp;
    s0.hero(sf0).cast(Ab::REQUIEM).until_cast();
    s0.advance(0.5.s());
    assert_eq!(s0.view(foe0).hp, hp0);
    s0.expect_cooldown(sf0, Ab::REQUIEM);
}

#[test]
fn requiem_on_death_releases_half_kept_souls_without_fear_when_learned() {
    let (mut sd, [sfd, foed]) = sf_duel(6, &[(Ab::REQUIEM, 1)], HeroId::PUDGE, 1200);
    give_souls(&mut sd, sfd, foed, 10);
    sd.hero(foed).at(arena_east(2000));
    sd.hero(sfd).cast(Ab::REQUIEM).until_cast();
    sd.expect_cooldown(sfd, Ab::REQUIEM);
    sd.advance(1.8.s());
    sd.hero(foed).at(arena_east(40)).refresh();
    let death_hits = sd
        .measure(foed, |s| {
            s.hero(sfd).suicide();
            s.wait_death(sfd);
            s.advance(0.3.s());
        })
        .damaged(foed)
        .by_ability(Ab::REQUIEM)
        .count();
    assert_eq!(death_hits, 3, "death Requiem fires half of 7 kept souls");
    sd.expect_no_status(foed, StatusFlags::FEARED);

    // Unlearned Requiem releases 0 death lines.
    let (mut su, [sfu, foeu]) = sf_duel(6, &[], HeroId::PUDGE, 1200);
    give_souls(&mut su, sfu, foeu, 10);
    su.hero(foeu).at(arena_east(40));
    let mark_u = su.checkpoint();
    su.hero(sfu).suicide();
    su.wait_death(sfu);
    su.advance(0.3.s());
    su.expect_no_damage(foeu, mark_u, foeu);
}

#[test]
fn scepter_requiem_speed_cooldown_return_damage_and_heal() {
    for blessing in [false, true] {
        let mut sf_spec = Seat::rad(HeroId::SHADOW_FIEND)
            .level(6)
            .skills(&[(Ab::PRESENCE, 1), (Ab::REQUIEM, 1)]);
        sf_spec = if blessing {
            sf_spec.scepter()
        } else {
            sf_spec.item("item_ultimate_scepter")
        };
        let (mut s, [sf, foe]) =
            TestServer::arena([sf_spec, Seat::dire(HeroId::PUDGE).east(1200).level(20)])
                .with_spectator()
                .passive()
                .build();
        give_souls(&mut s, sf, foe, 4);
        s.hero(foe).at(arena_east(300)).refresh();
        s.hero(sf).set_pools(25, 100);
        let hp_low = s.view(sf).hp;

        let hits = s
            .measure(sf, |s| {
                s.hero(sf).cast(Ab::REQUIEM).until_cast();
                // On the 30 Hz tick grid the duration is exact.
                assert_eq!(
                    s.view(sf).ability_cooldown_remaining(Ab::REQUIEM),
                    90.s(),
                    "Scepter L1 Requiem CD must be 90s"
                );
                s.advance(3.5.s());
            })
            .damaged(foe)
            .by_ability(Ab::REQUIEM)
            .count();
        assert_eq!(hits, 2, "outward + returning Scepter line hit foe twice");
        assert!(s.view(sf).hp > hp_low + 40);
    }

    // Scepter +30% soul travel speed arrives strictly faster at 700u.
    let travel_time = |with_scepter: bool| {
        let (mut s, [sf, foe]) = sf_duel(6, &[(Ab::REQUIEM, 1)], HeroId::PUDGE, 1200);
        if with_scepter {
            s.hero(sf).scepter();
        }
        give_souls(&mut s, sf, foe, 4);
        s.hero(foe).at(arena_east(700)).root_self(10.s()).refresh();
        let mark = s.checkpoint();
        s.hero(sf).cast(Ab::REQUIEM).until_cast();
        let cast_t = s.game_time();
        s.wait_until(2.s(), "Requiem hits foe at 700u", |s| {
            s.ability_damage_since(sf, mark, Ab::REQUIEM, foe) > 0
        });
        s.game_time().saturating_sub(cast_t)
    };
    assert!(travel_time(true) < travel_time(false));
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
fn shard_shadowraze_reduces_cd_for_real_heroes_only_and_applies_stacking_slow_with_status_resist() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(10)
            .learn(Ab::RAZE_NEAR, 1)
            .shard()
            .facing(arena_east(500)),
        Seat::dire(HeroId::PUDGE).east(200),
    ])
    .passive()
    .build();
    for illu in s.spawn_manta_illusions(foe) {
        s.unit(illu)
            .root_self(20.s())
            .at(arena_east(200))
            .disarm_self(20.s());
    }
    // Drop Manta so Pudge's base MS is pure 280 without Manta's MS bonus.
    s.hero(foe)
        .drop_item(ItemId::MANTA, arena_east(260))
        .root_self(20.s())
        .at(arena_east(200));

    // 1 real hero + 2 illusions: Shard reduces 9s CD by exactly 2s -> 7s.
    s.hero(sf).cast(Ab::RAZE_NEAR).until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(sf).ability_cooldown_remaining(Ab::RAZE_NEAR),
        7.s(),
        "Shard CD reduction counts real heroes only (9s - 2s = 7s)"
    );
    assert_eq!(s.view(foe).move_speed.to_int(), 246);

    s.hero(sf).refresh().cast(Ab::RAZE_NEAR).until_cast();
    assert_eq!(s.view(foe).move_speed.to_int(), 212);

    // S&Y 16% status resistance shortens 6.0s (180t) slow duration to 151t.
    assert_eq!(
        s.view(foe).effect(Ef::SHADOWRAZE).unwrap().ticks_total,
        Some(dotaoss_proto::Ticks::new(180))
    );
    s.hero(foe).item(ItemId::SANGE_AND_YASHA);
    s.hero(sf).refresh().cast(Ab::RAZE_NEAR).until_cast();
    assert_eq!(
        s.view(foe).effect(Ef::SHADOWRAZE).unwrap().ticks_total,
        Some(dotaoss_proto::Ticks::new(151))
    );
}

// --- Feast of Souls ---

#[test]
fn feast_of_souls_haste_priority_raze_bonus_and_linger() {
    let (mut s, [sf, _]) = sf_duel(
        6,
        &[
            (Ab::RAZE_NEAR, 1),
            (Ab::FEAST_OF_SOULS, 1),
            (Ab::PRESENCE, 1),
        ],
        HeroId::SHADOW_FIEND,
        300,
    );
    let c_near = spawn_raze_creep(&mut s, sf, arena_east(200), false);
    for dx in [400, 500, 800] {
        spawn_raze_creep(&mut s, sf, arena_east(dx), false);
    }

    let (as0, ms0) = (s.view(sf).attack_speed, s.view(sf).move_speed);
    s.hero(sf).cast(Ab::FEAST_OF_SOULS).until_cast();
    assert_eq!(s.view(sf).attack_speed, as0 + 35);
    assert!(s.view(sf).move_speed > ms0);

    // After 0.5s: hero (3) + nearest creep (1) = 4 souls; after 1.0s: +2 more creeps = 6 (capped at 4 targets).
    s.advance(0.5.s());
    assert_eq!(souls_of(&s, sf), 4);
    let mark_r = s.checkpoint();
    s.hero(sf).cast(Ab::RAZE_NEAR).until_cast();
    s.advance(50.ms());
    assert_eq!(souls_of(&s, sf), 6);
    assert_eq!(s.view(sf).effect_stacks(Ef::FEASTING), Some(6));
    assert!(!raze_burns_on(&s, sf, mark_r, c_near.id()).is_empty());

    // Kill c_near mid-Feast (+1 permanent -> 7); after Feast ends, dead c_near's 1 Feast soul lingers (= 2 total).
    s.hero(sf).destroy(c_near);
    s.wait_gone(c_near);
    assert_eq!(souls_of(&s, sf), 7);
    s.wait_for_effect_end(sf, Ef::FEASTING, 9.s());
    assert_eq!((s.view(sf).attack_speed, souls_of(&s, sf)), (as0, 2));
    assert_eq!(s.view(sf).effect_stacks(Ef::FEAST_LINGER), Some(1));
    s.wait_for_effect_end(sf, Ef::FEAST_LINGER, 9.s());
    assert_eq!(souls_of(&s, sf), 2);
}

#[test]
fn feast_of_souls_cap_overflow_and_death_loss() {
    // Feast souls above the 20 cap drop when linger ends.
    let (mut s, [sf, foe]) = sf_duel(6, &[(Ab::FEAST_OF_SOULS, 1)], HeroId::SHADOW_FIEND, 300);
    give_souls(&mut s, sf, foe, 20);
    s.hero(foe).at(arena_east(300));
    for dx in [200, 400, 500] {
        spawn_raze_creep(&mut s, sf, arena_east(dx), false);
    }
    s.hero(sf).cast(Ab::FEAST_OF_SOULS).until_cast();
    s.advance(1.1.s());
    assert_eq!(souls_of(&s, sf), 26);
    s.hero(sf).destroy(foe);
    s.wait_death(foe);
    assert_eq!(souls_of(&s, sf), 26);
    s.wait_for_effect_end(sf, Ef::FEASTING, 9.s());
    assert_eq!(souls_of(&s, sf), 23);
    s.wait_for_effect_end(sf, Ef::FEAST_LINGER, 9.s());
    assert_eq!(souls_of(&s, sf), 20);

    // Dying mid-Feast drops Feast souls first, then 30% of owned souls (10 owned + 6 Feast -> 7).
    let (mut s4, [sf4, foe4]) = sf_duel(6, &[(Ab::FEAST_OF_SOULS, 1)], HeroId::SHADOW_FIEND, 300);
    give_souls(&mut s4, sf4, foe4, 10);
    s4.hero(foe4).at(arena_east(300));
    for dx in [200, 400, 500] {
        spawn_raze_creep(&mut s4, sf4, arena_east(dx), false);
    }
    s4.hero(sf4).cast(Ab::FEAST_OF_SOULS).until_cast();
    s4.advance(1.1.s());
    assert_eq!(souls_of(&s4, sf4), 16);
    s4.hero(sf4).suicide();
    s4.wait_death(sf4);
    respawn_at(&mut s4, sf4, ARENA_WEST);
    assert_eq!(souls_of(&s4, sf4), 7);
    s4.expect_no_effect(sf4, Ef::FEASTING);
}

#[test]
fn feast_of_souls_does_not_interrupt_raze_and_ignores_illusions() {
    // Feast is instant and does NOT interrupt an in-progress Raze cast point.
    let (mut s, [sf, foe]) = sf_duel(
        6,
        &[(Ab::RAZE_NEAR, 1), (Ab::FEAST_OF_SOULS, 1)],
        HeroId::PUDGE,
        200,
    );
    let mark = s.checkpoint();
    s.hero(sf).cast(Ab::RAZE_NEAR);
    s.advance(150.ms());
    s.hero(sf)
        .cast(Ab::FEAST_OF_SOULS)
        .until_effect(sf, Ef::FEASTING);
    s.advance(0.6.s());
    assert!(!raze_burns_on(&s, sf, mark, s.entity_of(sf, foe).unwrap()).is_empty());

    // Illusions feed 0 Feast souls (only the 3 creeps feed 3 souls).
    let (mut s5, [sf5, foe5]) = sf_duel(6, &[(Ab::FEAST_OF_SOULS, 1)], HeroId::PUDGE, 250);
    for illu in s5.spawn_manta_illusions(foe5) {
        s5.unit(illu)
            .root_self(20.s())
            .at(arena_east(300))
            .disarm_self(20.s());
    }
    s5.hero(foe5).at(arena_east(2000));
    for dx in [200, 400, 500] {
        spawn_raze_creep(&mut s5, sf5, arena_east(dx), false);
    }
    s5.hero(sf5).cast(Ab::FEAST_OF_SOULS).until_cast();
    s5.advance(1.6.s());
    assert_eq!(
        souls_of(&s5, sf5),
        3,
        "illusions must never feed Feast souls"
    );
}

// --- Raze commands, damage math, scaling, independent sources, Dire facing, no base slow ---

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
        target: Target::Unit(loot_id),
    });
    s.wait_until(1.s(), "SF picks up Mango stack", |s| {
        s.view(sf).has_item(ItemId::MANGO)
    });
    assert_eq!(s.view(sf).item(ItemId::MANGO).charges, Some(3));

    // Wait out Radiant fountain's 3.0s rejuvenation aura linger before testing Mango + Raze.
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
fn raze_rank_scaling_and_shared_reaches_without_base_slow() {
    // 1. All 4 ranks deal exact base + prior_stacks * bonus on 0% MR creep.
    for (rank, expected) in [
        (1u8, [85, 105, 125, 145]),
        (2, [150, 190, 230, 270]),
        (3, [215, 275, 335, 395]),
        (4, [280, 360, 440, 520]),
    ] {
        let (mut s, [sf, _]) = sf_duel(10, &[(Ab::RAZE_NEAR, rank)], HeroId::PUDGE, 1500);
        let creep = spawn_raze_creep(&mut s, sf, arena_east(450), true);
        let mut got = Vec::new();
        for _ in 0..4 {
            let mark = s.checkpoint();
            s.hero(sf).refresh().cast(Ab::RAZE_MID).until_cast();
            s.advance(50.ms());
            got.extend(raze_burns_on(&s, sf, mark, creep.id()));
        }
        assert_eq!(got, expected, "rank {rank} Raze sequence");
    }

    // 2. Near/Mid/Far share stacks yet keep independent cooldowns and 0% base slow.
    let (mut s, [sf, enemy_sf]) = sf_duel(10, &[(Ab::RAZE_NEAR, 1)], HeroId::SHADOW_FIEND, 450);
    let ms0 = s.view(enemy_sf).move_speed;
    assert_eq!(ms0, Fixed::from_int(305));
    for ab in [Ab::RAZE_NEAR, Ab::RAZE_MID, Ab::RAZE_FAR] {
        s.hero(sf).cast(ab).until_cast();
    }
    assert_eq!(raze_stacks_on(&s, enemy_sf), 3);
    assert_eq!(s.view(enemy_sf).move_speed, ms0, "base Raze has 0% slow");
    let cd_near = s.view(sf).ability_cooldown_remaining(Ab::RAZE_NEAR);
    let cd_mid = s.view(sf).ability_cooldown_remaining(Ab::RAZE_MID);
    let cd_far = s.view(sf).ability_cooldown_remaining(Ab::RAZE_FAR);
    assert!(cd_near < cd_mid && cd_mid < cd_far);
}

#[test]
fn raze_mid_stack_leveling_magic_amp_dire_facing_and_independent_sources() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(10)
            .learn(Ab::RAZE_NEAR, 1)
            .facing(arena_east(450)),
        Seat::dire(HeroId::SHADOW_FIEND)
            .east(450)
            .level(10)
            .learn(Ab::RAZE_NEAR, 3)
            .facing(ARENA_WEST),
    ])
    .passive()
    .build();
    let creep = spawn_raze_creep(&mut s, sf, arena_east(450), true);

    // Hit 1 at L1 (85), level to L4 (280 + 80 = 360), +50% magic amp -> (280+160)*1.5 = 660.
    let cast_mid = |s: &mut TestServer| {
        let m = s.checkpoint();
        s.hero(sf).cast(Ab::RAZE_MID).until_cast();
        s.advance(50.ms());
        raze_burns_on(s, sf, m, creep.id())
    };
    assert_eq!(cast_mid(&mut s), vec![85]);
    s.hero(sf).skills(&[(Ab::RAZE_NEAR, 3)]).refresh();
    assert_eq!(cast_mid(&mut s), vec![360]);
    s.hero(sf)
        .apply_modifier(
            sf,
            ModifierSpec {
                magic_damage: 15_000,
                ..ModifierSpec::NOMINAL
            },
            10.s(),
        )
        .refresh();
    assert_eq!(cast_mid(&mut s), vec![660]);

    // Dire SF facing west lands L3 Razes on Radiant creep at ARENA_WEST (215, then 275).
    let rad_creep = s.spawn_demo_melee_creep(sf, Team::Radiant, ARENA_WEST);
    s.unit(rad_creep).root_self(15.s()).disarm_self(15.s());
    s.hero(sf).apply_modifier(
        rad_creep,
        ModifierSpec {
            max_hp: 40_000,
            ..ModifierSpec::NOMINAL
        },
        15.s(),
    );
    let md = s.checkpoint();
    s.hero(foe)
        .cast(Ab::RAZE_MID)
        .until_cast()
        .refresh()
        .cast(Ab::RAZE_MID)
        .until_cast();
    s.advance(50.ms());
    assert_eq!(raze_burns_on(&s, foe, md, rad_creep.id()), vec![215, 275]);

    // Two SFs keep independent Raze stacks on the same enemy target.
    let (mut s4, [sf_a, sf_b, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(4)
            .learn(Ab::RAZE_NEAR, 1)
            .facing(arena_east(450)),
        Seat::rad(HeroId::SHADOW_FIEND)
            .at(ARENA_WEST)
            .level(4)
            .learn(Ab::RAZE_NEAR, 1)
            .facing(arena_east(450)),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    let target4 = spawn_raze_creep(&mut s4, sf_a, arena_east(450), false);
    let m4 = s4.checkpoint();
    s4.hero(sf_a).cast(Ab::RAZE_MID).until_cast();
    s4.hero(sf_b).cast(Ab::RAZE_MID).until_cast();
    s4.hero(sf_a).refresh().cast(Ab::RAZE_MID).until_cast();
    s4.hero(sf_b).refresh().cast(Ab::RAZE_MID).until_cast();
    s4.advance(50.ms());
    assert_eq!(
        raze_burns_on(&s4, sf_a, m4, target4.id()),
        vec![85, 85, 105, 105]
    );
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

// --- Raze timers, lifecycle, wire projection, auras & rejected/blocked edge cases ---

#[test]
fn raze_timers_expiry_refresh_and_shared_duration_window() {
    let (mut s, [sf, _]) = sf_duel(4, &[(Ab::RAZE_NEAR, 1)], HeroId::PUDGE, 1500);
    let creep = spawn_raze_creep(&mut s, sf, arena_east(450), true);

    s.hero(sf).cast(Ab::RAZE_MID).until_cast();
    s.advance(5.8.s());
    s.expect_effect(creep, Ef::SHADOWRAZE);
    s.advance(0.3.s());
    s.expect_no_effect(creep, Ef::SHADOWRAZE);

    // Hit before expiry refreshes the WHOLE stack together past hit 1's original 6s expiry.
    s.hero(sf).refresh().cast(Ab::RAZE_MID).until_cast();
    s.advance(3.5.s());
    let m2 = s.checkpoint();
    s.hero(sf).refresh().cast(Ab::RAZE_MID).until_cast();
    s.advance(50.ms());
    assert_eq!(raze_burns_on(&s, sf, m2, creep.id()), vec![105]);
    assert_eq!(s.unit_view(creep).effect_stacks(Ef::SHADOWRAZE), Some(2));
    s.advance(4.s());
    assert_eq!(s.unit_view(creep).effect_stacks(Ef::SHADOWRAZE), Some(2));
    let m3 = s.checkpoint();
    s.hero(sf).refresh().cast(Ab::RAZE_MID).until_cast();
    s.advance(50.ms());
    assert_eq!(raze_burns_on(&s, sf, m3, creep.id()), vec![125]);
}

#[test]
fn raze_stacks_clear_on_target_death_and_persist_through_caster_respawn() {
    let (mut s, [sf, foe]) = sf_duel(4, &[(Ab::RAZE_NEAR, 1)], HeroId::PUDGE, 450);

    s.hero(sf).cast(Ab::RAZE_MID).until_cast();
    assert_eq!(raze_stacks_on(&s, foe), 1);
    s.die_and_respawn(foe, sf, arena_east(450));
    assert_eq!(raze_stacks_on(&s, foe), 0);

    s.hero(sf).refresh().cast(Ab::RAZE_MID).until_cast();
    assert_eq!(raze_stacks_on(&s, foe), 1);
    s.hero(sf).suicide();
    s.wait_death(sf);
    respawn_at(&mut s, sf, ARENA_WEST);
    s.hero(sf).face_toward(arena_east(450)).refresh();
    assert_eq!(raze_stacks_on(&s, foe), 1);
    s.hero(sf).cast(Ab::RAZE_MID).until_cast();
    assert_eq!(raze_stacks_on(&s, foe), 2);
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
fn raze_ignores_allies_dagon_invulnerable_and_cycloned_targets() {
    let (mut s, [sf, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(4)
            .learn(Ab::RAZE_NEAR, 1)
            .item(ItemId::DAGON_5)
            .facing(arena_east(450)),
        Seat::rad(HeroId::SVEN).east(450),
        Seat::dire(HeroId::PUDGE).east(450).item(ItemId::CYCLONE),
    ])
    .passive()
    .build();

    let ally_hp0 = s.view(ally).hp;
    s.hero(sf).cast(Ab::RAZE_MID).until_cast();
    assert_eq!(s.view(ally).hp, ally_hp0);
    assert_eq!((raze_stacks_on(&s, ally), raze_stacks_on(&s, foe)), (0, 1));

    // Ordinary magical damage (Dagon) does not refresh or increment Raze stack.
    s.advance(1.s());
    let left_before = s.view(foe).effect_remaining(Ef::SHADOWRAZE).unwrap();
    s.hero(sf).use_item_on(ItemId::DAGON_5, foe).until_cast();
    s.advance(100.ms());
    assert_eq!(raze_stacks_on(&s, foe), 1);
    assert!(s.view(foe).effect_remaining(Ef::SHADOWRAZE).unwrap() < left_before);

    // Invulnerable mid-cast gains no stack; Cyclone dispels existing & blocks mid-cast; post-Cyclone hits.
    s.hero(sf).refresh().cast(Ab::RAZE_MID);
    s.advance(150.ms());
    s.hero(foe).invulnerable(true);
    s.advance(0.6.s());
    assert_eq!(raze_stacks_on(&s, foe), 1);
    s.hero(foe).invulnerable(false);

    s.hero(sf).refresh().cast(Ab::RAZE_MID);
    s.advance(150.ms());
    s.hero(foe).use_item_on(ItemId::CYCLONE, foe).until_cast();
    s.advance(0.6.s());
    assert_eq!(raze_stacks_on(&s, foe), 0);
    s.wait_effect_end(foe, Ef::CYCLONE);
    s.hero(sf).refresh().cast(Ab::RAZE_MID).until_cast();
    assert_eq!(raze_stacks_on(&s, foe), 1);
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

    // 99% MR on 0% MR creep: 85 * 1% = 0.85 -> reports 1 damage and creates 1 stack.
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

    // Failed casts (cooldown, 0 mana, stunned, dead) leave existing stacks unmodified.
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
        .stun_self(1.s())
        .try_cast(Ab::RAZE_MID)
        .expect_rejected(RejectReason::Disabled);
    let raze_mid_slot = AbilitySlot(
        s.view(sf)
            .abilities
            .iter()
            .position(|a| a.id == Ab::RAZE_MID)
            .unwrap() as u8,
    );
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
fn shadow_fiend_r1_requiem_line_applies_1_2s_base_fear() {
    let (mut s, [sf, axe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(6)
            .skills(&[(Ab::RAZE_MID, 1), (Ab::REQUIEM, 1)]),
        Seat::dire(HeroId::AXE).east(625),
    ])
    .build();
    let golem = s.spawn_demo_neutral_at(sf, NeutralKind::RockGolem, arena_east(100));
    let hp = s.unit_view(golem).hp;
    s.unit(golem).damage((hp - 1) as u16, DamageKind::Pure);
    s.hero(sf).attack(golem);
    s.wait_gone(golem);
    s.hero(sf)
        .stop()
        .cast(Ab::REQUIEM)
        .until_effect(axe, Ef::FEARED);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(axe).effect_duration(Ef::FEARED).expect("fear total"),
        1.2.s(),
        "first R1 Requiem line applies 1.2s fear"
    );
}

#[test]
fn shadow_fiend_l25_shadowraze_attack_damage_not_amplified_by_kaya_or_spell_rapier() {
    let (mut s, [sf, axe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(25)
            .learn(Ab::RAZE_NEAR, 4)
            .talent("special_bonus_unique_nevermore_raze_procsattacks")
            .items([ItemId::KAYA, ItemId::RAPIER]),
        Seat::dire(HeroId::AXE).east(200),
    ])
    .build();
    s.hero(sf).use_item(ItemId::RAPIER).until_cast();
    let (sf_max_atk, axe_armor, mr) = (
        s.view(sf).attack_damage_max,
        s.view(axe).armor,
        s.view(axe).magic_resist,
    );
    let max_unamped_phys = dotaoss_core::Damage::whole(sf_max_atk)
        .mitigate(DamageKind::Physical, axe_armor, 0)
        .ceil();
    // Shadowraze L4 is 280. Kaya and spell Rapier add 6% and 25% to the magical packet.
    let keep = 10000 - dotaoss_core::magic_resist_bp(mr);
    let expected_magic = ((280_i64 * 131 * i64::from(keep) + 999999) / 1_000_000) as i32;
    let log = s.measure(axe, |s| {
        s.hero(sf).face_toward(axe).cast(Ab::RAZE_NEAR).until_hit();
    });
    let phys = log
        .damaged(axe)
        .by_ability(Ab::RAZE_NEAR)
        .kind(DamageKind::Physical)
        .amounts();
    let magic = log
        .damaged(axe)
        .by_ability(Ab::RAZE_NEAR)
        .kind(DamageKind::Magical)
        .amounts();
    assert!(!phys.is_empty() && !magic.is_empty());
    assert_eq!(magic[0], expected_magic);
    assert!(phys[0] <= max_unamped_phys);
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
    // Base Shadowraze duration 6.0s; Timeless (+15% debuff amp -> 6.9s) outlasts 6.0s.
    s.advance(6.2.s());
    s.expect_effect(axe, Ef::SHADOWRAZE);
}

#[test]
fn shadow_fiend_shadowraze_stacks_suppressed_by_debuff_immunity() {
    let (mut s, [sf, axe1, axe2]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(15)
            .learn(Ab::RAZE_NEAR, 4)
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
            .cast(Ab::RAZE_NEAR)
            .until_damage_on(axe1);
    }
    s.hero(axe2)
        .at(arena_offset(200, 20))
        .spell_immune(10.s())
        .set_pools(100, 100);
    s.hero(axe1).spell_immune(10.s()).set_pools(100, 100);
    s.hero(sf).refresh();

    let (hp1_before, hp2_before) = (s.view(axe1).hp, s.view(axe2).hp);
    s.hero(sf).cast(Ab::RAZE_NEAR).until_damage_on(axe2);

    let (dmg_stacked, dmg_fresh) = (hp1_before - s.view(axe1).hp, hp2_before - s.view(axe2).hp);
    assert!(dmg_fresh > 20 && dmg_stacked == dmg_fresh);
}

/// Shadow Fiend can pass through units while winding up Requiem of Souls. The checkpoint
/// lies inside its data-defined 1.67 s cast point, before any outgoing Requiem line.
#[test]
fn dotaoss_bug_requiem_phases_shadow_fiend_during_its_cast_point() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [fiend, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(6)
            .learn(Ab::REQUIEM, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(900).passive(),
    ])
    .build();
    s.hero(fiend).try_cast(Ab::REQUIEM).expect_accepted();
    s.advance(500.ms());
    s.observe(fiend).phased.assert_true();
}
