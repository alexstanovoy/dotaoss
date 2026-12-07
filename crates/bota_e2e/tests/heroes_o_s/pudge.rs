//! Pudge (`npc_dota_hero_pudge`) black-box causal E2E tests (covers legacy `pudge.rs` and
//! `pudge_talents.rs`).

use std::cell::Cell;

use bota_core::{NeutralKind, rules};
use bota_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor,
    ItemId, ItemSlot, Order, RejectReason, RuneKind, SlotId, StatusFlags, TalentSlot, Team,
    UnitKind, Vec2,
};
use bota_testkit::{
    IntoItem, ScenarioBuilder, SeatHandle, SeatSpec, TestServer, assert_duration_approx, ms, secs,
};

fn slot_of(seat: SeatHandle) -> SlotId {
    SlotId(seat.index() as u8)
}

const OPEN_HOME: Vec2 = Vec2::from_ints(8000, 5200);
const FOE_150: Vec2 = Vec2::from_ints(8150, 5200);
const FOE_190: Vec2 = Vec2::from_ints(8190, 5200);
const FOE_200: Vec2 = Vec2::from_ints(8200, 5200);
const FOE_250: Vec2 = Vec2::from_ints(8250, 5200);
const FOE_300: Vec2 = Vec2::from_ints(8300, 5200);
const FOE_600: Vec2 = Vec2::from_ints(8600, 5200);
const FOE_1200: Vec2 = Vec2::from_ints(9200, 5200);
const FOE_FAR: Vec2 = Vec2::from_ints(11000, 5200);

fn dist_f32(a: Vec2, b: Vec2) -> f32 {
    let d = a - b;
    d.x.to_f32().hypot(d.y.to_f32())
}

fn is_lane_creep(kind: UnitKind) -> bool {
    matches!(
        kind,
        UnitKind::CreepMelee
            | UnitKind::CreepFlagbearer
            | UnitKind::CreepRanged
            | UnitKind::CreepSiege
    )
}

fn hook_projectiles(s: &TestServer) -> usize {
    s.full_view()
        .projectiles
        .iter()
        .filter(|p| p.inflictor == Some(Inflictor::Ability(Ab::MEAT_HOOK)))
        .count()
}

fn hook_flying(s: &TestServer) -> bool {
    hook_projectiles(s) > 0
}

fn wait_hook_launched(s: &mut TestServer) {
    s.wait_until(secs(2.0), "Meat Hook launches", hook_flying);
}

fn wait_hook_returned(s: &mut TestServer) {
    s.wait_until(secs(3.5), "Meat Hook finishes returning", |s| {
        !hook_flying(s)
    });
}

fn rot_cloud_pos(s: &TestServer) -> Option<Vec2> {
    s.full_view()
        .projectiles
        .iter()
        .find(|p| p.inflictor == Some(Inflictor::Ability(Ab::ROT)))
        .map(|p| p.pos)
}

fn dismember_mark_pos(s: &TestServer) -> Option<Vec2> {
    s.full_view()
        .projectiles
        .iter()
        .find(|p| p.inflictor == Some(Inflictor::Ability(Ab::DISMEMBER)))
        .map(|p| p.pos)
}

#[test]
fn pudge_base_mana_regen_is_intelligence_only() {
    let (mut s, [pudge, _foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE).at(OPEN_HOME),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_FAR),
        ])
        .build();
    s.hero(pudge).set_pools(100, 0);
    s.advance(secs(10.0));
    let mended = s.view(pudge).mana;
    assert!(
        (7..=8).contains(&mended),
        "L1 Pudge (16 INT, 0 base mana regen) regenerates ~0.8/s = 8 MP over 10s; got {mended}"
    );
}

#[test]
fn meat_hook_travels_full_range_across_aims_and_returns_with_chain() {
    for offset in [
        Vec2::ZERO,
        Vec2::from_ints(20, 0),
        Vec2::from_ints(100, 100),
        Vec2::from_ints(0, -200),
        Vec2::from_ints(1300, 0),
        Vec2::from_ints(1500, 0),
        Vec2 {
            x: Fixed { raw: 1 },
            y: Fixed { raw: 1 },
        },
    ] {
        let (mut s, [pudge, _foe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::PUDGE)
                    .at(OPEN_HOME)
                    .learn(Ab::MEAT_HOOK, 1),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_FAR),
            ])
            .build();
        let home = s.view(pudge).pos;
        s.hero(pudge).cast_on(Ab::MEAT_HOOK, home + offset);
        wait_hook_launched(&mut s);
        let launch_pos = s.view(pudge).pos;
        let furthest_sq = Cell::new(0i64);
        let saw_full_chain = Cell::new(false);
        s.wait_until(secs(3.0), "hook flies out and returns", |s| {
            let count = hook_projectiles(s);
            if count == rules::HOOK_LINKS + 1 {
                saw_full_chain.set(true);
            }
            for p in &s.full_view().projectiles {
                if p.inflictor == Some(Inflictor::Ability(Ab::MEAT_HOOK)) {
                    furthest_sq.set(furthest_sq.get().max(launch_pos.distance_squared(p.pos)));
                }
            }
            count == 0
        });
        assert!(
            saw_full_chain.get(),
            "chain links + hook head must project in view for {offset:?}"
        );
        assert!(
            furthest_sq.get() <= Fixed::from_int(1300).squared_raw(),
            "Hook must not exceed 1300 range for aim {offset:?}"
        );
        assert!(
            furthest_sq.get() >= Fixed::from_int(1240).squared_raw(),
            "Hook must reach full 1300 range for aim {offset:?}"
        );
        assert_eq!(hook_projectiles(&s), 0, "chain must disappear on return");
        assert!(s.is_alive(pudge));
    }
}

#[test]
fn meat_hook_cost_cooldown_pure_damage_and_drags_to_throw_origin() {
    let (mut s, [pudge, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .learn(Ab::MEAT_HOOK, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_600),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    let home = s.view(pudge).pos;
    let mana_before = s.view(pudge).mana;
    let foe_hp_before = s.view(foe).hp;
    let m = s.checkpoint();
    s.hero(pudge).cast_on(Ab::MEAT_HOOK, FOE_600);
    wait_hook_launched(&mut s);
    let thrown_at = s.game_time();
    assert!(
        (mana_before - s.view(pudge).mana - 120).abs() <= 1,
        "L1 Meat Hook costs 120 mana"
    );

    // Wait for latch (Pure damage lands on foe), then walk Pudge north so pull destination is tested.
    s.wait_until(secs(2.0), "hook latches onto foe", |s| {
        s.events_for(pudge)
            .since(m)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::MEAT_HOOK))
            .any()
    });
    let dmg = s
        .events_for(pudge)
        .since(m)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::MEAT_HOOK))
        .kind(DamageKind::Pure)
        .total();
    assert_eq!(dmg, 150, "L1 Meat Hook deals 150 Pure damage");
    assert!(foe_hp_before - s.view(foe).hp >= 148);

    // Freed by latch, Pudge walks north while foe is still dragged to the original cast spot.
    s.hero(pudge).move_to(home + Vec2::from_ints(0, 700));
    wait_hook_returned(&mut s);

    let landed = s.view(foe).pos;
    let expected = home + Vec2::from_ints(50, 0);
    assert!(
        landed.within(expected, Fixed::from_int(30)),
        "hooked foe must land ~50u in front of throw origin {expected:?}, got {landed:?}"
    );
    assert!(
        !s.view(pudge).pos.within(home, Fixed::from_int(80)),
        "Pudge walked away after latch while target still landed at cast origin"
    );

    let cd_left = s.view(pudge).ability_cooldown_remaining(Ab::MEAT_HOOK);
    let elapsed = s.game_time().saturating_sub(thrown_at);
    assert_duration_approx(
        cd_left + elapsed,
        secs(18.0),
        ms(200),
        "L1 Meat Hook cooldown is 18s from throw",
    );
}

#[test]
fn meat_hook_executes_non_ancient_creeps_and_illusions_passes_ancients_and_protected() {
    // 1. Enemy lane creeps (non-ancient): executed via HP removal with ordinary kill credit & bounty.
    let (mut s, [pudge, _foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .learn(Ab::MEAT_HOOK, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_FAR),
        ])
        .build();
    s.create_creeps(pudge, true, FOE_600);
    let pudge_pos = s.view(pudge).pos;
    let wave: Vec<_> = s
        .view_of(pudge)
        .units()
        .filter(|u| {
            u.team == Team::Dire
                && is_lane_creep(u.kind)
                && u.pos.within(FOE_600, Fixed::from_int(300))
        })
        .map(|u| (u.id, u.pos))
        .collect();
    let &(lane_creep, creep_pos) = wave
        .iter()
        .min_by_key(|(_, pos)| pos.distance_squared(pudge_pos))
        .expect("spawned enemy lane creep");
    for &(id, _) in &wave {
        if id != lane_creep {
            s.hero(pudge).destroy(id);
        }
    }
    s.hero(pudge).stun(lane_creep, secs(5.0));
    let m = s.checkpoint();
    s.hero(pudge).cast_on(Ab::MEAT_HOOK, creep_pos);
    wait_hook_launched(&mut s);
    wait_hook_returned(&mut s);
    assert!(
        s.view_of(pudge).unit(lane_creep).is_none(),
        "Meat Hook must execute non-ancient lane creep"
    );
    let pudge_id = s.view(pudge).id;
    assert!(
        s.events_for(pudge).since(m).raw().iter().any(|e| matches!(
            &e.kind,
            EventKind::Died {
                unit,
                killer: Some(k),
                bounty: Some(_),
                ..
            } if *unit == lane_creep && *k == pudge_id
        )),
        "executed lane creep emits Died event with kill credit and bounty"
    );
    assert!(
        !s.events_for(pudge).since(m).raw().iter().any(|e| matches!(
            &e.kind,
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(Ab::MEAT_HOOK)),
                ..
            } if *target == lane_creep
        )),
        "creep execution is HP removal, not Meat Hook spell damage"
    );

    // 2. Non-ancient neutral executes; Ancient neutral passes untouched.
    for (kind, is_ancient) in [
        (NeutralKind::Kobold, false),
        (NeutralKind::CentaurKhan, false),
        (NeutralKind::BlackDragon, true),
        (NeutralKind::GraniteGolem, true),
    ] {
        let (mut sn, [p, _f]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::PUDGE)
                    .at(OPEN_HOME)
                    .learn(Ab::MEAT_HOOK, 1),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_FAR),
            ])
            .build();
        let neutral = sn.spawn_demo_neutral_at(p, kind, FOE_600);
        sn.hero(p).stun(neutral, secs(6.0));
        let hp0 = sn.unit_view(neutral).hp;
        let pos0 = sn.unit_view(neutral).pos;
        let nid = sn.unit_view(neutral).id;
        sn.hero(p).cast_on(Ab::MEAT_HOOK, pos0);
        wait_hook_launched(&mut sn);
        wait_hook_returned(&mut sn);
        if is_ancient {
            let after = sn.view_of(p).unit(nid).expect("Ancient survives");
            assert_eq!(after.hp, hp0, "Ancient {kind:?} takes no damage");
            assert_eq!(after.pos, pos0, "Ancient {kind:?} is not moved");
        } else {
            assert!(
                sn.view_of(p).unit(nid).is_none(),
                "Non-ancient {kind:?} must be executed by Meat Hook"
            );
        }
    }

    // 3. Enemy hero illusion is killed outright regardless of max HP.
    let (mut si, [pi, foe_i]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .learn(Ab::MEAT_HOOK, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND)
                .at(FOE_600)
                .level(30)
                .item(ItemId::MANTA),
        ])
        .build();
    si.hero(foe_i).use_item(ItemId::MANTA).until_cast();
    si.advance(ms(250));
    let ills: Vec<_> = si
        .view_of(foe_i)
        .units()
        .filter(|u| u.team == Team::Dire && u.is_illusion)
        .map(|u| u.id)
        .collect();
    assert!(!ills.is_empty(), "Manta spawns illusions");
    let target_ill = ills[0];
    let ill_pos = si.view_of(foe_i).unit(target_ill).expect("ill").pos;
    si.hero(foe_i).at(FOE_FAR);
    for &other in &ills[1..] {
        si.hero(foe_i).destroy(other);
    }
    si.hero(foe_i).stun(target_ill, secs(5.0));
    si.hero(pi).cast_on(Ab::MEAT_HOOK, ill_pos);
    wait_hook_launched(&mut si);
    wait_hook_returned(&mut si);
    assert!(
        si.view_of(foe_i).unit(target_ill).is_none(),
        "Meat Hook must instantly kill enemy illusion even at L30 HP"
    );

    // 4. Invulnerable hero and Glyph-fortified creeps are passed untouched.
    let (mut sp, [pp, foe_p]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .learn(Ab::MEAT_HOOK, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_600),
        ])
        .build();
    sp.hero(foe_p).invulnerable(true);
    let inv_pos = sp.view(foe_p).pos;
    sp.hero(pp).cast_on(Ab::MEAT_HOOK, inv_pos);
    wait_hook_launched(&mut sp);
    wait_hook_returned(&mut sp);
    assert_eq!(sp.view(foe_p).pos, inv_pos, "Hook passes invulnerable hero");

    // Glyph-fortified creep is passed untouched.
    sp.start_game();
    sp.advance(secs(181.0)); // Glyph first charge arrives at 3:00 post-horn.
    sp.hero(foe_p).at(FOE_FAR);
    sp.create_creeps(pp, true, FOE_600);
    let pp_pos = sp.view(pp).pos;
    let fwave: Vec<_> = sp
        .view_of(pp)
        .units()
        .filter(|u| {
            u.team == Team::Dire
                && is_lane_creep(u.kind)
                && u.pos.within(FOE_600, Fixed::from_int(300))
        })
        .map(|u| (u.id, u.pos))
        .collect();
    let &(fort_creep, _fort_pos) = fwave
        .iter()
        .min_by_key(|(_, pos)| pos.distance_squared(pp_pos))
        .expect("fortified creep");
    for &(id, _) in &fwave {
        if id != fort_creep {
            sp.hero(pp).destroy(id);
        }
    }
    sp.hero(pp)
        .stun(fort_creep, secs(5.0))
        .refresh_hero(true, true);
    sp.hero(foe_p).glyph();
    let fort_pos = sp
        .view_of(pp)
        .unit(fort_creep)
        .expect("fortified creep")
        .pos;
    sp.hero(pp).cast_on(Ab::MEAT_HOOK, fort_pos);
    wait_hook_launched(&mut sp);
    wait_hook_returned(&mut sp);
    assert!(
        sp.view_of(pp).unit(fort_creep).is_some(),
        "Fortified creep survives Meat Hook"
    );
    assert_eq!(
        sp.view_of(pp).unit(fort_creep).expect("creep").pos,
        fort_pos,
        "Fortified creep is not moved by Meat Hook"
    );
}

#[test]
fn meat_hook_execution_leaves_camp_mates_asleep_while_damage_wakes_them() {
    for by_hook in [true, false] {
        let (mut s, [pudge, _foe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::PUDGE)
                    .at(OPEN_HOME)
                    .level(10)
                    .learn(Ab::MEAT_HOOK, 1)
                    .item(ItemId::DAGON),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_FAR),
            ])
            .build();
        let (_victim_handle, victim_pos) = s.spawn_camp_neutral(pudge, NeutralKind::Kobold);
        s.time_of_day(true); // Nighttime AFTER 01:00 spawn so camp mates stay asleep unless damaged.
        s.hero(pudge)
            .control(pudge, ControlKind::Disarm, secs(15.0));
        // Pick an adjacent clear spot with line-of-sight to the sleeping Kobold camp.
        let mut found_victim = None;
        for offset in [
            Vec2::from_ints(-350, 0),
            Vec2::from_ints(350, 0),
            Vec2::from_ints(0, -350),
            Vec2::from_ints(0, 350),
            Vec2::from_ints(-280, -280),
            Vec2::from_ints(280, 280),
            Vec2::from_ints(-280, 280),
            Vec2::from_ints(280, -280),
            Vec2::from_ints(-220, 0),
            Vec2::from_ints(220, 0),
        ] {
            s.hero(pudge).at(victim_pos + offset);
            s.advance(ms(100));
            let pudge_pos = s.view(pudge).pos;
            if let Some(u) = s
                .view_of(pudge)
                .units()
                .filter(|u| u.kind == UnitKind::CreepNeutral)
                .min_by_key(|u| u.pos.distance_squared(pudge_pos))
            {
                found_victim = Some(u.id);
                break;
            }
        }
        let victim_id = found_victim.expect("visible Kobold");
        let mates: Vec<_> = s
            .view_of(pudge)
            .units()
            .filter(|u| {
                u.kind == UnitKind::CreepNeutral
                    && u.id != victim_id
                    && u.pos.within(victim_pos, Fixed::from_int(400))
            })
            .map(|u| (u.id, u.pos))
            .collect();
        assert!(!mates.is_empty(), "Kobold camp must have camp mates");
        let aim_pos = s.view_of(pudge).unit(victim_id).expect("kobold").pos;
        if by_hook {
            s.hero(pudge).cast_on(Ab::MEAT_HOOK, aim_pos);
            wait_hook_launched(&mut s);
            wait_hook_returned(&mut s);
        } else {
            s.hero(pudge)
                .use_item_on(ItemId::DAGON, victim_id)
                .until_cast();
            if s.view_of(pudge).unit(victim_id).is_some() {
                s.hero(pudge)
                    .refresh_hero(true, true)
                    .use_item_on(ItemId::DAGON, victim_id)
                    .until_cast();
            }
        }
        assert!(
            s.view_of(pudge).unit(victim_id).is_none(),
            "victim must be dead (by_hook={by_hook})"
        );
        s.advance(secs(1.0));
        let any_moved = mates.iter().any(|&(id, orig)| {
            s.view_of(pudge)
                .unit(id)
                .is_some_and(|u| !u.pos.within(orig, Fixed::from_int(15)))
        });
        assert_eq!(
            any_moved, !by_hook,
            "Meat Hook HP-removal leaves camp mates asleep while Dagon damage kill wakes them (by_hook={by_hook})"
        );
    }
}

#[test]
fn meat_hook_saves_ally_hero_and_creep_without_damage_stun_or_shard_refund() {
    // 1. Allied hero with Shard: dragged without stun or damage, and NO 50% CD refund in 7.42a.
    let (mut s, [pudge, ally, _foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .learn(Ab::MEAT_HOOK, 1)
                .shard(),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(FOE_600),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_FAR),
        ])
        .build();
    let home = s.view(pudge).pos;
    let ally_hp0 = s.view(ally).hp;
    s.hero(pudge).cast_on(Ab::MEAT_HOOK, FOE_600);
    wait_hook_launched(&mut s);
    let thrown_at = s.game_time();
    let ever_stunned = Cell::new(false);
    s.wait_until(secs(3.0), "hook returns with ally", |s| {
        if s.view(ally).is_stunned() {
            ever_stunned.set(true);
        }
        !hook_flying(s)
    });
    assert!(!ever_stunned.get(), "Hook must not stun an allied hero");
    assert!(
        s.view(ally).hp >= ally_hp0,
        "Hook must not damage an allied hero"
    );
    assert!(
        s.view(ally)
            .pos
            .within(home + Vec2::from_ints(50, 0), Fixed::from_int(30)),
        "allied hero dragged to 50u in front of throw origin"
    );
    let total_cd = s.view(pudge).ability_cooldown_remaining(Ab::MEAT_HOOK)
        + s.game_time().saturating_sub(thrown_at);
    assert_duration_approx(
        total_cd,
        secs(18.0),
        ms(200),
        "Shard ally hook must NOT refund 50% cooldown in 7.42a",
    );

    // 2. Allied creep: dragged without damage or execution.
    s.hero(ally).at(FOE_FAR);
    s.create_creeps(pudge, false, FOE_600);
    let awave: Vec<_> = s
        .view_of(pudge)
        .units()
        .filter(|u| {
            u.team == Team::Radiant
                && is_lane_creep(u.kind)
                && u.pos.within(FOE_600, Fixed::from_int(300))
        })
        .map(|u| (u.id, u.pos))
        .collect();
    let &(ally_creep, c_pos0) = awave
        .iter()
        .min_by_key(|(_, pos)| pos.distance_squared(home))
        .expect("allied creep");
    for &(id, _) in &awave {
        if id != ally_creep {
            s.hero(pudge).destroy(id);
        }
    }
    let c_hp0 = s.view_of(pudge).unit(ally_creep).expect("creep").hp;
    s.hero(pudge)
        .stun(ally_creep, secs(5.0))
        .refresh_hero(true, true);
    s.hero(pudge).cast_on(Ab::MEAT_HOOK, c_pos0);
    wait_hook_launched(&mut s);
    wait_hook_returned(&mut s);
    let c_after = s
        .view_of(pudge)
        .unit(ally_creep)
        .expect("allied creep survives");
    assert!(c_after.hp >= c_hp0, "allied creep takes no damage");
    assert!(
        c_after.pos.within(home, Fixed::from_int(120)),
        "allied creep pulled to Pudge's throw origin (got {:?}, home {home:?})",
        c_after.pos
    );
}

#[test]
fn meat_hook_followthrough_disables_until_expiry_or_immediate_latch_release() {
    // 1. Missed hook: followthrough (~0.53s) blocks move/turn, Rot toggle, and item use.
    let (mut s, [pudge, _foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .level(3)
                .learn(Ab::MEAT_HOOK, 1)
                .learn(Ab::ROT, 1)
                .item(ItemId::CLARITY),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_FAR),
        ])
        .build();
    let home = s.view(pudge).pos;
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, home + Vec2::from_ints(600, 0));
    wait_hook_launched(&mut s);
    let facing0 = s.view(pudge).facing;

    // During followthrough: Rot cast and Clarity use are rejected as Disabled.
    s.hero(pudge)
        .try_cast(Ab::ROT)
        .expect_rejected(RejectReason::Disabled);
    s.hero(pudge)
        .try_use_item_on(ItemId::CLARITY, pudge)
        .expect_rejected(RejectReason::Disabled);
    // Movement/turn locked during followthrough (~0.53s).
    s.hero(pudge).move_to(home - Vec2::from_ints(600, 0));
    s.advance(ms(300));
    assert_eq!(s.view(pudge).pos, home, "cannot walk during followthrough");
    assert_eq!(
        s.view(pudge).facing,
        facing0,
        "cannot turn during followthrough"
    );

    // Once followthrough expires (~0.53s), Pudge turns, walks, and can toggle Rot / use items.
    s.advance(ms(350));
    assert_ne!(
        s.view(pudge).facing,
        facing0,
        "turns after followthrough ends"
    );
    s.advance(ms(400));
    assert!(
        s.view(pudge).pos.x < home.x,
        "walks after followthrough ends"
    );
    s.hero(pudge).cast(Ab::ROT).until_effect(pudge, Ef::ROT);
    s.hero(pudge)
        .use_item_on(ItemId::CLARITY, pudge)
        .until_cast();

    // 2. Hook that latches immediately frees thrower before followthrough would expire.
    let (mut s2, [p2, foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .learn(Ab::MEAT_HOOK, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_250),
        ])
        .build();
    s2.hero(foe2).control(foe2, ControlKind::Disarm, secs(10.0));
    let home2 = s2.view(p2).pos;
    let m2 = s2.checkpoint();
    s2.hero(p2).cast_on(Ab::MEAT_HOOK, FOE_250);
    wait_hook_launched(&mut s2);
    let launched_at = s2.game_time();
    s2.wait_until(secs(1.0), "hook latches near foe", |s| {
        s.events_for(p2)
            .since(m2)
            .damaged(foe2)
            .by(Inflictor::Ability(Ab::MEAT_HOOK))
            .any()
    });
    let facing2 = s2.view(p2).facing;
    s2.hero(p2).move_to(home2 - Vec2::from_ints(600, 0));
    s2.advance(ms(150));
    assert!(
        s2.game_time().saturating_sub(launched_at) < ms(480),
        "freed well before full 0.528s followthrough"
    );
    assert_ne!(
        s2.view(p2).facing,
        facing2,
        "latch lifts followthrough immediately so Pudge turns"
    );
}

#[test]
fn meat_hook_4s_latch_vision_and_tether_fog_clipping() {
    // 1. Latch grants 500u flying vision at latch spot for 4 seconds.
    let (mut s, [pudge, mark, watcher]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .learn(Ab::MEAT_HOOK, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_1200),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_1200 + Vec2::from_ints(0, 300)),
        ])
        .build();
    s.time_of_day(true); // Night vision = 800u -> watcher at (+1100, +300) is in fog.
    s.hero(watcher).stun(watcher, secs(15.0));
    s.hero(mark).stun(mark, secs(15.0));
    s.advance(ms(100));
    let mark_pos = s.view(mark).pos;
    let mark_hp0 = s.view(mark).hp;
    assert!(
        s.entity_of(pudge, watcher).is_none(),
        "watcher must be in fog before hook latch"
    );
    s.hero(pudge).cast_on(Ab::MEAT_HOOK, mark_pos);
    s.wait_until(secs(2.0), "hook latches on mark", |s| {
        s.view(mark).hp < mark_hp0
    });
    assert!(
        s.entity_of(pudge, watcher).is_some(),
        "500u latch vision reveals watcher at +300y"
    );
    s.advance(secs(3.6));
    assert!(
        s.entity_of(pudge, watcher).is_some(),
        "latch vision persists near end of 4s"
    );
    s.wait_until(secs(1.0), "4s latch vision expires", |s| {
        s.entity_of(pudge, watcher).is_none()
    });

    // 2. Opponent sees only the portion of the hook tether inside their vision, without Pudge's origin.
    let (mut sf, [pf, foe_f]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .learn(Ab::MEAT_HOOK, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(OPEN_HOME + Vec2::from_ints(950, 200)),
        ])
        .build();
    sf.time_of_day(true); // Dire night vision = 800u -> sees chain near x=8950, NOT Pudge at x=8000.
    sf.advance(ms(100));
    let origin = sf.view(pf).pos;
    sf.hero(pf)
        .cast_on(Ab::MEAT_HOOK, origin + Vec2::from_ints(1200, 0));
    wait_hook_launched(&mut sf);
    let clip_seen = Cell::new(false);
    let first_tip = Cell::new(None);
    let last_tip = Cell::new(None);
    sf.wait_until(secs(2.5), "hook flies through foe vision", |s| {
        let view = s.view_of(foe_f);
        for tether in &view.tethers {
            for span in &tether.spans {
                assert!(
                    span.start.x > origin.x && span.end.x > origin.x,
                    "tether span clipped to enemy vision must not leak hidden thrower origin"
                );
                if span.start != span.end {
                    clip_seen.set(true);
                }
            }
            if let Some(head) = tether.head {
                assert_eq!(
                    head.origin, None,
                    "fog observer must not learn return destination"
                );
                if let Some(proj) = view.projectile(tether.id) {
                    if first_tip.get().is_none() {
                        first_tip.set(Some(proj.pos));
                    }
                    last_tip.set(Some(proj.pos));
                }
            }
        }
        !hook_flying(s)
    });
    assert!(
        clip_seen.get(),
        "enemy vision must overlap travelling hook tether"
    );
    assert!(
        first_tip
            .get()
            .zip(last_tip.get())
            .is_some_and(|(a, b)| a != b),
        "enemy observed visible hook head moving"
    );
}

#[test]
fn meat_hook_drags_rune_refunds_mana_and_preserves_expiry() {
    let (mut s, [pudge, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .learn(Ab::MEAT_HOOK, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_FAR),
        ])
        .build();
    let spot = bota_core::map_of(bota_proto::MapId(0)).rune_spots[0].at;
    s.spawn_rune(RuneKind::Haste, spot);
    let rune = s
        .full_view()
        .runes
        .iter()
        .min_by_key(|r| r.pos.distance_squared(spot))
        .copied()
        .expect("spawned haste rune");
    let home = rune.pos - Vec2::from_ints(700, 0);
    s.hero(pudge).at(home).refresh_hero(true, true);
    s.hero(foe).at(rune.pos - Vec2::from_ints(350, 140));
    s.advance(ms(100));

    let mana0 = s.view(pudge).mana;
    let m = s.checkpoint();
    s.hero(pudge).cast_on(Ab::MEAT_HOOK, rune.pos);
    wait_hook_launched(&mut s);
    wait_hook_returned(&mut s);

    assert!(
        !s.events_for(pudge)
            .since(m)
            .raw()
            .iter()
            .any(|e| matches!(&e.kind, EventKind::RuneActivated { .. })),
        "hooked rune must not auto-activate"
    );
    assert_eq!(
        s.view(pudge).mana,
        mana0,
        "hooking a rune refunds its full 120 mana cost"
    );
    let landed = s
        .full_view()
        .runes
        .iter()
        .find(|r| r.id == rune.id)
        .copied()
        .expect("rune lies at throw origin");
    assert!(
        landed.pos.within(home, Fixed::from_int(30)),
        "rune landed at hook origin {home:?}, got {:?}",
        landed.pos
    );
    assert_eq!(
        landed.expires_at, rune.expires_at,
        "hooked rune keeps its original river expiry"
    );

    // Enemy hero sent to the landed rune can take it (anybody's where it lands).
    s.hero(foe).at(landed.pos + Vec2::from_ints(50, 0));
    s.advance(ms(100));
    let foe_rune_id = s
        .view_of(foe)
        .runes
        .iter()
        .min_by_key(|r| r.pos.distance_squared(landed.pos))
        .expect("foe sees landed rune")
        .id;
    s.hero(foe).take(foe_rune_id);
    s.advance(ms(300));
    assert!(
        s.events_for(foe)
            .since(m)
            .raw()
            .iter()
            .any(|e| matches!(&e.kind, EventKind::RuneActivated { .. })),
        "enemy hero sent to landed rune activates it"
    );
}

#[test]
fn meat_hook_aether_lens_range_and_shard_distance_bonus_damage() {
    // 1. Aether Lens (+200 cast range in 7.42a) extends Hook flight to 1500.
    let (mut s, [pudge, _foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .learn(Ab::MEAT_HOOK, 1)
                .item(ItemId::AETHER_LENS),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_FAR),
        ])
        .build();
    let home = s.view(pudge).pos;
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, home + Vec2::from_ints(1400, 0));
    wait_hook_launched(&mut s);
    let furthest_sq = Cell::new(0i64);
    s.wait_until(secs(3.0), "lens hook returns", |s| {
        for p in &s.full_view().projectiles {
            if p.inflictor == Some(Inflictor::Ability(Ab::MEAT_HOOK)) {
                furthest_sq.set(furthest_sq.get().max(home.distance_squared(p.pos)));
            }
        }
        !hook_flying(s)
    });
    assert!(
        furthest_sq.get() >= Fixed::from_int(1460).squared_raw()
            && furthest_sq.get() <= Fixed::from_int(1505).squared_raw(),
        "Aether Lens extends Meat Hook to 1500 range"
    );

    // 2. Shard adds 20% of pull distance (distance - 50) as bonus Pure damage, floor of 10.
    let hook_dmg = |apart: i32, shard: bool| -> (i32, i32) {
        let mut spec = SeatSpec::radiant(HeroId::PUDGE)
            .at(OPEN_HOME)
            .learn(Ab::MEAT_HOOK, 1);
        if shard {
            spec = spec.shard();
        }
        let (mut sh, [p, f]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .with_spectator()
            .seats([
                spec,
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(OPEN_HOME + Vec2::from_ints(apart, 0)),
            ])
            .build();
        sh.hero(f)
            .control(f, ControlKind::Disarm, secs(10.0))
            .control(f, ControlKind::Root, secs(10.0));
        let actual_dist = (sh.view(f).pos.x - sh.view(p).pos.x).to_int();
        let m = sh.checkpoint();
        sh.hero(p)
            .cast_on(Ab::MEAT_HOOK, OPEN_HOME + Vec2::from_ints(1200, 0));
        wait_hook_launched(&mut sh);
        wait_hook_returned(&mut sh);
        (
            actual_dist,
            sh.events_for(p)
                .since(m)
                .damaged(f)
                .by(Inflictor::Ability(Ab::MEAT_HOOK))
                .total(),
        )
    };
    let (far_dist, far_shard) = hook_dmg(1200, true);
    let (_, far_base) = hook_dmg(1200, false);
    let far_bonus = far_shard - far_base;
    assert!(
        (far_bonus - (far_dist - 50) / 5).abs() <= 2,
        "Shard far pull bonus should be ~({far_dist}-50)/5 = {}, got {far_bonus}",
        (far_dist - 50) / 5
    );
    let near_bonus = hook_dmg(90, true).1 - hook_dmg(90, false).1;
    assert_eq!(
        near_bonus, 10,
        "Shard short pull earns minimum +10 bonus damage"
    );
}

#[test]
fn rot_burns_slows_lingers_half_second_and_never_kills_owner() {
    let (mut s, [pudge, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .learn(Ab::ROT, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_150),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    let ms0 = s.view(foe).move_speed_f64();
    let m = s.checkpoint();
    s.hero(pudge).cast(Ab::ROT).until_effect(pudge, Ef::ROT);
    s.advance(ms(500));

    let pv = s.view(pudge);
    let own_rots: Vec<_> = pv
        .effects
        .iter()
        .filter(|e| e.inflictor == Some(Inflictor::Ability(Ab::ROT)))
        .collect();
    assert_eq!(own_rots.len(), 1);
    assert_eq!(own_rots[0].id, Ef::ROT);
    assert!(pv.ability(Ab::ROT).on);
    let fv = s.view(foe);
    let foe_rots: Vec<_> = fv
        .effects
        .iter()
        .filter(|e| e.inflictor == Some(Inflictor::Ability(Ab::ROT)))
        .collect();
    assert_eq!(foe_rots.len(), 1);
    assert!(
        s.view(foe)
            .has_status(StatusFlags::SLOWED | StatusFlags::DOT)
    );
    assert!(
        s.view(foe).move_speed_f64() < ms0,
        "Rot slows enemy inside aura"
    );
    let self_ticks = s
        .events_for(pudge)
        .since(m)
        .damaged(pudge)
        .by(Inflictor::Ability(Ab::ROT))
        .count();
    let foe_ticks = s
        .events_for(pudge)
        .since(m)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::ROT))
        .count();
    assert!(
        self_ticks >= 3 && foe_ticks >= 3,
        "Rot burns owner and enemy every 0.2s"
    );

    // Stepping out of Rot: slow lingers ~0.5s with ZERO further burn damage.
    s.hero(foe).at(OPEN_HOME + Vec2::from_ints(600, 0));
    let m_out = s.checkpoint();
    s.advance(ms(350));
    assert!(
        s.view(foe).has_effect(Ef::ROT),
        "Rot slow lingers past leaving"
    );
    s.advance(ms(300));
    assert!(
        !s.view(foe).has_effect(Ef::ROT),
        "Rot slow expires after 0.5s linger"
    );
    assert_eq!(
        s.events_for(pudge)
            .since(m_out)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::ROT))
            .total(),
        0,
        "lingering Rot slow deals no burn damage"
    );

    // Rot toggle off clears self buff and toggle flag.
    s.hero(pudge).cast(Ab::ROT);
    s.wait_for_effect_end(pudge, Ef::ROT, secs(1.0));
    assert!(!s.view(pudge).ability(Ab::ROT).on);

    // Rot never kills its owner (clamps at >= 1 HP).
    s.hero(pudge).level(5).learn(Ab::ROT, 2).set_pools(2, 100);
    s.hero(pudge).cast(Ab::ROT).until_effect(pudge, Ef::ROT);
    s.advance(secs(3.0));
    assert!(s.is_alive(pudge), "Rot self-damage is non-lethal");
    assert!(s.view(pudge).hp >= 1, "Rot leaves at least 1 HP");
}

#[test]
fn rot_cloud_stick_invis_and_rapid_toggle_anti_abuse() {
    let (mut s, [pudge, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .level(7)
                .learn(Ab::ROT, 4)
                .learn(Ab::MEAT_SHIELD, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND)
                .at(FOE_150)
                .item(ItemId::MAGIC_STICK),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    // 1. Toggling Rot on/off gives 0 Magic Stick charges; casting Meat Shield gives 1 charge.
    let m_quick = s.checkpoint();
    s.hero(pudge).cast(Ab::ROT);
    s.advance(ms(40));
    assert_eq!(
        rot_cloud_pos(&s),
        Some(s.view(pudge).pos),
        "Rot cloud follows Pudge"
    );
    s.hero(pudge).at(OPEN_HOME + Vec2::from_ints(0, 80));
    s.advance(ms(50));
    assert_eq!(
        rot_cloud_pos(&s),
        Some(s.view(pudge).pos),
        "Rot cloud tracks movement"
    );
    s.hero(pudge).cast(Ab::ROT);
    s.advance(ms(80));
    assert_eq!(
        rot_cloud_pos(&s),
        None,
        "Rot cloud disappears on toggle off"
    );
    assert!(
        s.events_for(pudge)
            .since(m_quick)
            .damaged(pudge)
            .by(Inflictor::Ability(Ab::ROT))
            .count()
            >= 1,
        "quick on/off toggle still burns Pudge once"
    );
    assert_eq!(
        s.view(foe).item(ItemId::MAGIC_STICK).charges,
        Some(0),
        "Rot toggle must not charge enemy Magic Stick"
    );
    s.hero(pudge).cast(Ab::MEAT_SHIELD).until_cast();
    assert_eq!(
        s.view(foe).item(ItemId::MAGIC_STICK).charges,
        Some(1),
        "Meat Shield cast charges enemy Magic Stick"
    );

    // 2. Rapidly toggling Rot over 1s cannot exceed the 0.2s burn beat rate (<= 6 hits/sec).
    s.hero(pudge).at(OPEN_HOME);
    let m_spam = s.checkpoint();
    for _ in 0..10 {
        s.hero(pudge).cast(Ab::ROT);
        s.advance(ms(100));
    }
    let spam_beats = s
        .events_for(pudge)
        .since(m_spam)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::ROT))
        .count();
    assert!(
        spam_beats <= 6,
        "rapid Rot toggling cannot add extra damage beats (got {spam_beats} in 1s)"
    );
    if s.view(pudge).ability(Ab::ROT).on {
        s.hero(pudge).cast(Ab::ROT);
        s.advance(ms(50));
    }

    // 3. Toggling Rot breaks Invisibility Rune; dying removes the Rot cloud.
    let rune_spot = bota_core::map_of(bota_proto::MapId(0)).rune_spots[0].at;
    s.spawn_rune(RuneKind::Invisibility, rune_spot);
    let rune_pos = s
        .full_view()
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Invisibility)
        .expect("invis rune")
        .pos;
    s.hero(pudge).at(rune_pos + Vec2::from_ints(-40, 0));
    s.hero(foe).at(rune_pos + Vec2::from_ints(500, 0)); // Within 1025u so 7.42 RuneDisguise doesn't mask RuneInvisibility break.
    s.advance(ms(100));
    let pudge_rune_id = s
        .view_of(pudge)
        .runes
        .iter()
        .min_by_key(|r| r.pos.distance_squared(rune_pos))
        .expect("pudge sees invis rune")
        .id;
    s.hero(pudge).take(pudge_rune_id);
    s.wait_until(secs(3.5), "invisibility rune fades", |s| {
        s.view(pudge).is_invisible() && s.view(pudge).has_effect(Ef::RUNE_INVISIBILITY)
    });
    s.hero(pudge).cast(Ab::ROT).until_effect(pudge, Ef::ROT);
    s.advance(ms(100));
    assert!(
        !s.view(pudge).has_effect(Ef::RUNE_INVISIBILITY) && !s.view(pudge).is_invisible(),
        "toggling Rot on breaks invisibility"
    );
    s.hero(pudge).suicide();
    s.advance(ms(100));
    assert_eq!(rot_cloud_pos(&s), None, "Rot cloud disappears on death");
}

#[test]
fn rot_scepter_widens_radius_boosts_dps_and_reduces_restoration() {
    for scepter in [false, true] {
        let mut spec = SeatSpec::radiant(HeroId::PUDGE)
            .at(OPEN_HOME)
            .learn(Ab::ROT, 1);
        if scepter {
            spec = spec.scepter();
        }
        let (mut s, [pudge, foe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .with_spectator()
            .seats([
                spec,
                SeatSpec::dire(HeroId::SHADOW_FIEND)
                    .at(OPEN_HOME + Vec2::from_ints(rules::ROT_RADIUS + 100, 0)),
            ])
            .build();
        s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));
        let hp0 = s.view(foe).hp;
        s.hero(pudge).cast(Ab::ROT).until_effect(pudge, Ef::ROT);
        s.advance(ms(300));
        assert_eq!(
            s.view(foe).has_effect(Ef::ROT),
            scepter,
            "scepter={scepter}"
        );
        if scepter {
            assert!(s.view(foe).hp < hp0, "Scepter Rot damages enemy 350u away");
            s.hero(foe).set_pools(30, 100).item("item_mekansm");
            let pre = s.view(foe).hp;
            s.hero(foe).use_item("item_mekansm").until_cast();
            let healed = s.view(foe).hp - pre;
            assert!(
                healed < 225,
                "Scepter Rot reduces enemy heal restoration by 20% (expected ~200, got {healed})"
            );
        }
    }

    let beat_dmg = |scepter: bool| -> i32 {
        let mut spec = SeatSpec::radiant(HeroId::PUDGE)
            .at(OPEN_HOME)
            .learn(Ab::ROT, 1);
        if scepter {
            spec = spec.scepter();
        }
        let (mut s, [pudge, foe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .with_spectator()
            .seats([spec, SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_150)])
            .build();
        s.hero(foe).control(foe, ControlKind::Disarm, secs(5.0));
        let m = s.checkpoint();
        s.hero(pudge).cast(Ab::ROT).until_effect(pudge, Ef::ROT);
        s.advance(ms(500));
        s.events_for(pudge)
            .since(m)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::ROT))
            .total()
    };
    let base = beat_dmg(false);
    let scep = beat_dmg(true);
    assert!(
        scep >= base * 3,
        "Scepter Rot +90 DPS dramatically increases damage (base={base}, scepter={scep})"
    );
}

#[test]
fn meat_shield_blocks_every_damage_instance_for_four_seconds() {
    let (mut s, [pudge, _foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .learn(Ab::MEAT_SHIELD, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_FAR),
        ])
        .build();
    s.hero(pudge).set_pools(50, 80);
    let mana0 = s.view(pudge).mana;
    s.hero(pudge).cast(Ab::MEAT_SHIELD).until_cast();
    assert!(
        (mana0 - s.view(pudge).mana - 65).abs() <= 1,
        "Meat Shield costs 65 mana"
    );

    let m1 = s.checkpoint();
    s.hero(pudge).damage_on(pudge, 30, DamageKind::Pure);
    s.hero(pudge).damage_on(pudge, 5, DamageKind::Pure);
    s.advance(ms(100));
    let blocked_sum = s.events_for(pudge).since(m1).damaged(pudge).total();
    assert_eq!(blocked_sum, 22, "30->22 and 5->0 under L1 Meat Shield");

    s.advance(secs(3.4));
    let m2 = s.checkpoint();
    s.hero(pudge).damage_on(pudge, 30, DamageKind::Pure);
    s.advance(ms(100));
    assert_eq!(s.events_for(pudge).since(m2).damaged(pudge).total(), 22);

    s.advance(secs(0.8));
    let m3 = s.checkpoint();
    s.hero(pudge).damage_on(pudge, 30, DamageKind::Pure);
    s.advance(ms(100));
    assert_eq!(
        s.events_for(pudge).since(m3).damaged(pudge).total(),
        30,
        "Meat Shield expires after 4s"
    );
}

#[test]
fn flesh_heap_stacking_filters_immediate_hp_break_and_death_persistence() {
    let (mut s, [pudge, ally, foe_near, foe_far, breaker]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE).at(OPEN_HOME),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(OPEN_HOME + Vec2::from_ints(0, 200)),
            SeatSpec::dire(HeroId::SHADOW_FIEND)
                .at(FOE_200)
                .item(ItemId::MANTA),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(OPEN_HOME + Vec2::from_ints(700, 0)),
            SeatSpec::dire(HeroId::VIPER)
                .at(FOE_FAR)
                .level(6)
                .learn(Ab::VIPER_STRIKE, 1),
        ])
        .build();
    for h in [ally, foe_near, foe_far, breaker] {
        s.hero(h).control(h, ControlKind::Disarm, secs(30.0));
    }
    let str0 = s.view(pudge).attributes.strength;
    let max_hp0 = s.view(pudge).max_hp;
    let mr0 = s.view(pudge).magic_resist_bp();

    // 1. Creep, allied hero, far enemy hero, and enemy illusion deaths grant 0 stacks.
    s.create_creeps(pudge, true, FOE_200);
    let creep_id = s
        .view_of(pudge)
        .units()
        .find(|u| {
            u.team == Team::Dire
                && is_lane_creep(u.kind)
                && u.pos.within(FOE_200, Fixed::from_int(250))
        })
        .expect("creep")
        .id;
    s.hero(pudge).destroy(creep_id);
    s.hero(ally).suicide();
    s.hero(foe_far).suicide();
    s.hero(foe_near).use_item(ItemId::MANTA).until_cast();
    s.advance(ms(200));
    for ill in s
        .view_of(foe_near)
        .units()
        .filter(|u| u.team == Team::Dire && u.is_illusion)
        .map(|u| u.id)
        .collect::<Vec<_>>()
    {
        s.hero(foe_near).destroy(ill);
    }
    s.advance(ms(100));
    assert_eq!(
        s.view(pudge).attributes.strength,
        str0,
        "creeps, allies, far enemies, and enemy illusions grant no Flesh Heap stacks"
    );

    // 2. Nearby enemy hero death grants +2 STR, +40 max HP AND heals +40 current HP immediately,
    // without altering magic resistance.
    s.hero(pudge).refresh_hero(false, true);
    s.hero(foe_near).suicide();
    s.advance(ms(100));
    assert_eq!(s.view(pudge).attributes.strength, str0 + Fixed::from_int(2));
    assert_eq!(s.view(pudge).max_hp, max_hp0 + 40);
    assert_eq!(
        s.view(pudge).hp,
        max_hp0 + 40,
        "Flesh Heap immediately grants HP with max HP"
    );
    assert_eq!(
        s.view(pudge).magic_resist_bp(),
        mr0,
        "Flesh Heap leaves MR unchanged"
    );

    // 3. Break (Viper Strike) does NOT disable Flesh Heap strength.
    let str_with_stack = s.view(pudge).attributes.strength;
    s.hero(breaker)
        .at(FOE_300)
        .cast_on(Ab::VIPER_STRIKE, pudge)
        .until_hit();
    assert!(s.view(pudge).is_broken());
    assert_eq!(
        s.view(pudge).attributes.strength,
        str_with_stack,
        "Break leaves Flesh Heap strength intact"
    );

    // 4. Dead Pudge gains NO stack from a nearby enemy hero death, and existing stacks survive death/respawn.
    s.hero(foe_near).respawn().at(FOE_200);
    s.hero(pudge).suicide();
    s.advance(ms(100));
    s.hero(foe_near).suicide();
    s.advance(ms(100));
    s.hero(pudge).respawn();
    s.advance(ms(100));
    assert_eq!(
        s.view(pudge).attributes.strength,
        str_with_stack,
        "Flesh Heap keeps prior 1 stack across death and gains nothing while dead"
    );
}

#[test]
fn dismember_bites_six_times_pulls_heals_pre_mitigation_and_aether_lens() {
    let (mut s, [pudge, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .level(6)
                .learn(Ab::DISMEMBER, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_190).level(15),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));
    s.hero(pudge).set_pools(30, 100);
    let strength = s.view(pudge).attributes.strength;
    let bite = bota_core::dismember_bite_damage(
        bota_core::Dec::of("80"),
        bota_core::Dec::of("0.3"),
        strength,
        bota_core::Ms::secs("2.75"),
        6,
    );
    let pudge_hp0 = s.view(pudge).hp;
    let m = s.checkpoint();
    s.hero(pudge).cast_on(Ab::DISMEMBER, foe).until_cast();
    s.wait_until(secs(1.0), "Dismember takes hold", |s| {
        s.view(foe).is_stunned()
    });
    assert!(
        dismember_mark_pos(&s).is_some(),
        "Dismember hold mark appears"
    );
    let heal_first = s.view(pudge).hp - pudge_hp0;
    assert!(
        heal_first >= bite - 2,
        "Dismember first bite must heal full pre-mitigation {bite}, healed {heal_first}"
    );
    s.wait_for_channel_end(pudge, secs(4.0));
    s.advance(ms(100));
    let bites = s
        .events_for(pudge)
        .since(m)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::DISMEMBER))
        .count();
    assert_eq!(
        bites,
        rules::DISMEMBER_BITES as usize,
        "Dismember bites 6 times"
    );
    assert!(
        s.view(pudge).hp - pudge_hp0 >= bite * 6 - 3,
        "Pudge heals for all 6 full bites"
    );
    let dist = dist_f32(s.view(pudge).pos, s.view(foe).pos);
    assert!(
        (115.0..=135.0).contains(&dist),
        "Dismember pulls target to ~125u (got {dist})"
    );
    assert_eq!(
        dismember_mark_pos(&s),
        None,
        "hold mark clears when channel ends"
    );

    // 2. Order cancels Dismember channel and clears hold mark immediately.
    s.hero(pudge)
        .refresh_hero(true, true)
        .cast_on(Ab::DISMEMBER, foe)
        .until_cast();
    s.wait_until(secs(1.0), "Dismember holds again", |s| {
        s.view(foe).is_stunned()
    });
    s.hero(pudge).stop();
    s.advance(ms(100));
    assert!(!s.view(pudge).is_channeling(), "Stop cancels Dismember");
    assert_eq!(dismember_mark_pos(&s), None);

    // 3. Aether Lens (+200 cast range) lets Pudge Dismember a hero 300u away without walking in.
    for lens in [true, false] {
        let mut spec = SeatSpec::radiant(HeroId::PUDGE)
            .at(OPEN_HOME)
            .level(6)
            .learn(Ab::DISMEMBER, 1);
        if lens {
            spec = spec.item(ItemId::AETHER_LENS);
        }
        let (mut sl, [pl, fl]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .with_spectator()
            .seats([spec, SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_300)])
            .build();
        sl.hero(fl).control(fl, ControlKind::Disarm, secs(10.0));
        let stood = sl.view(pl).pos;
        sl.hero(pl).cast_on(Ab::DISMEMBER, fl);
        let walked = Cell::new(false);
        sl.wait_until(secs(2.0), "Dismember holds", |s| {
            if s.view(pl).pos != stood {
                walked.set(true);
            }
            s.view(fl).is_stunned()
        });
        assert_eq!(
            walked.get(),
            !lens,
            "lens={lens}: walk in only without Aether Lens"
        );
    }
}

#[test]
fn dismember_ends_on_fortify_or_dispel_reveals_invis_and_refuses_allies_and_towers() {
    // 1. Glyph fortifying a Dismembered creep ends channel.
    let (mut s, [pudge, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .level(6)
                .learn(Ab::DISMEMBER, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_FAR),
        ])
        .build();
    s.start_game();
    s.advance(secs(181.0)); // Glyph first charge arrives at 3:00 post-horn.
    s.create_creeps(pudge, true, FOE_150);
    let creep = s
        .view_of(pudge)
        .units()
        .find(|u| {
            u.team == Team::Dire
                && is_lane_creep(u.kind)
                && u.pos.within(FOE_150, Fixed::from_int(200))
        })
        .expect("enemy creep")
        .id;
    s.hero(pudge).stun(creep, secs(2.0));
    s.hero(pudge).cast_on(Ab::DISMEMBER, creep).until_cast();
    s.wait_until(secs(1.0), "channeling on creep", |s| {
        s.view(pudge).is_channeling()
    });
    s.hero(foe).glyph();
    s.wait_for_channel_end(pudge, secs(1.0));
    assert!(
        !s.view(pudge).is_channeling(),
        "Glyph ends Dismember on fortified creep"
    );

    // 2. Strong Dispel removing Dismember debuff (Abaddon Aphotic Shield) ends Pudge's channel.
    let (mut sd, [pd, victim, abaddon]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .level(6)
                .learn(Ab::DISMEMBER, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_150),
            SeatSpec::dire(HeroId::ABADDON)
                .at(FOE_300)
                .level(3)
                .learn(Ab::APHOTIC_SHIELD, 1),
        ])
        .build();
    sd.hero(victim)
        .control(victim, ControlKind::Disarm, secs(10.0));
    sd.hero(abaddon)
        .control(abaddon, ControlKind::Disarm, secs(10.0));
    sd.hero(pd).cast_on(Ab::DISMEMBER, victim).until_cast();
    sd.wait_until(secs(1.0), "victim Dismembered", |s| {
        s.view(victim).is_stunned()
    });
    sd.hero(abaddon)
        .cast_on(Ab::APHOTIC_SHIELD, victim)
        .until_cast();
    sd.wait_for_channel_end(pd, secs(1.0));
    assert!(
        !sd.view(pd).is_channeling(),
        "dispelling Dismember ends channel"
    );

    // 3. Dismember reveals invisible target (Invisibility Rune) for its duration.
    let (mut si, [pi, fi]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .level(6)
                .learn(Ab::DISMEMBER, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_150),
        ])
        .build();
    si.hero(fi).control(fi, ControlKind::Disarm, secs(15.0));
    let spot = bota_core::map_of(bota_proto::MapId(0)).rune_spots[0].at;
    si.spawn_rune(RuneKind::Invisibility, spot);
    let rune_pos = si
        .full_view()
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Invisibility)
        .expect("invis rune")
        .pos;
    si.hero(fi).at(rune_pos + Vec2::from_ints(-30, 0));
    si.hero(pi).at(rune_pos + Vec2::from_ints(-150, 0));
    si.advance(ms(100));
    let fi_rune_id = si
        .view_of(fi)
        .runes
        .iter()
        .min_by_key(|r| r.pos.distance_squared(rune_pos))
        .expect("fi sees invis rune")
        .id;
    si.hero(fi).take(fi_rune_id);
    si.advance(ms(50));
    si.hero(pi).cast_on(Ab::DISMEMBER, fi).until_cast();
    si.advance(secs(2.3));
    assert!(si.view(pi).is_channeling(), "still holding");
    assert!(
        si.entity_of(pi, fi).is_some(),
        "Dismember True Sight keeps target visible through Invisibility Rune"
    );

    // 4. Shard Dismember cannot target allied hero in 7.42a.
    let (mut sa, [pa, ally, _fa]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .level(6)
                .learn(Ab::DISMEMBER, 1)
                .shard(),
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(FOE_150),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_FAR),
        ])
        .build();
    sa.hero(pa)
        .try_cast_on(Ab::DISMEMBER, ally)
        .expect_any_rejected();

    // 5. Tower: Dismember refuses tower (`WrongTargetKind`) and Rot leaves tower untouched.
    let (mut st, [pt, _ft]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .level(7)
                .learn(Ab::ROT, 4)
                .learn(Ab::DISMEMBER, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_FAR),
        ])
        .build();
    let tower = st
        .view_of(pt)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Tower && !u.is_invulnerable())
        .expect("vulnerable enemy T1 tower");
    let tower_id = tower.id;
    let tower_pos = tower.pos;
    let tower_hp0 = tower.hp;
    st.hero(pt)
        .at(tower_pos + Vec2::from_ints(-180, 0))
        .control(pt, ControlKind::Disarm, secs(10.0));
    st.hero(pt)
        .try_cast_on(Ab::DISMEMBER, tower_id)
        .expect_rejected(RejectReason::WrongTargetKind);
    st.hero(pt).cast(Ab::ROT).until_effect(pt, Ef::ROT);
    st.advance(secs(1.0));
    let tower_after = st.view_of(pt).unit(tower_id).expect("tower alive");
    assert_eq!(tower_after.hp, tower_hp0, "Rot deals 0 damage to towers");
    assert!(
        !tower_after.has_effect(Ef::ROT),
        "Rot does not apply to towers"
    );
}

#[test]
fn courier_is_spell_immune_to_hook_and_rot_but_held_by_dismember() {
    let (mut s, [pudge, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(OPEN_HOME)
                .level(6)
                .learn(Ab::MEAT_HOOK, 1)
                .learn(Ab::ROT, 1)
                .learn(Ab::DISMEMBER, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_FAR),
        ])
        .build();
    s.hero(pudge)
        .control(pudge, ControlKind::Disarm, secs(15.0));
    let courier = s.courier(foe).expect("enemy courier");
    let courier_pos = OPEN_HOME + Vec2::from_ints(150, 0);
    s.unit(courier).at(courier_pos).stop();
    s.wait_until(
        secs(4.0),
        "courier fountain invulnerability linger expires",
        |s| !s.unit_view(courier).has_status(StatusFlags::INVULNERABLE),
    );
    assert!(
        s.unit_view(courier).has_status(StatusFlags::MAGIC_IMMUNE),
        "courier is spell immune"
    );

    // 1. Meat Hook passes through courier and executes non-ancient creep behind it.
    s.create_creeps(pudge, true, FOE_600);
    let cwave: Vec<_> = s
        .view_of(pudge)
        .units()
        .filter(|u| {
            u.team == Team::Dire
                && is_lane_creep(u.kind)
                && u.pos.within(FOE_600, Fixed::from_int(300))
        })
        .map(|u| (u.id, u.pos))
        .collect();
    let &(creep, creep_pos) = cwave
        .iter()
        .min_by_key(|(_, pos)| pos.distance_squared(OPEN_HOME))
        .expect("creep behind courier");
    for &(id, _) in &cwave {
        if id != creep {
            s.hero(pudge).destroy(id);
        }
    }
    s.hero(pudge).stun(creep, secs(5.0));
    s.hero(pudge).cast_on(Ab::MEAT_HOOK, creep_pos);
    wait_hook_launched(&mut s);
    wait_hook_returned(&mut s);
    assert_eq!(s.unit_view(courier).pos, courier_pos, "Hook passed courier");
    assert!(
        s.view_of(pudge).unit(creep).is_none(),
        "Hook executed creep beyond courier"
    );

    // 2. Rot neither slows nor debuffs courier.
    let pace = s.unit_view(courier).move_speed;
    s.hero(pudge).cast(Ab::ROT).until_effect(pudge, Ef::ROT);
    s.advance(secs(1.0));
    assert!(!s.unit_view(courier).has_effect(Ef::ROT));
    assert_eq!(s.unit_view(courier).move_speed, pace);
    s.hero(pudge).cast(Ab::ROT);
    s.advance(ms(50));

    // 3. Dismember holds courier (pierces spell immunity), taking 0 of its hit points.
    let c_hp = s.unit_view(courier).hp;
    s.hero(pudge).cast_on(Ab::DISMEMBER, courier).until_cast();
    s.wait_until(secs(1.0), "courier Dismembered", |s| {
        s.unit_view(courier).is_stunned()
    });
    s.advance(secs(1.0));
    assert!(s.unit_view(courier).is_stunned());
    assert_eq!(
        s.unit_view(courier).hp,
        c_hp,
        "Dismember magic bites take none of courier hits"
    );
}

#[test]
fn shard_and_scepter_shop_stock_consumption_privacy_stash_and_roshan_transfers() {
    let shard = "item_aghanims_shard".resolve_item();
    let scepter = "item_ultimate_scepter".resolve_item();
    let blessing_recipe = "item_recipe_ultimate_scepter_2".resolve_item();
    let roshan_shard = "item_aghanims_shard_roshan".resolve_item();
    let roshan_scepter = "item_ultimate_scepter_roshan".resolve_item();

    // 1. Shard stock opens at 15:00 post-horn (990s), costs 1400, consumed, extends Hook +100,
    // cannot be bought again, survives death, hidden from enemy view.
    let (mut s, [pudge, foe]) = ScenarioBuilder::new()
        .no_creeps()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .gold(9000)
                .learn(Ab::MEAT_HOOK, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_FAR),
        ])
        .build();
    s.hero(pudge)
        .try_order(Order::Buy { item: shard })
        .expect_rejected(RejectReason::OutOfStock);
    s.set_game_time(901);
    s.advance(ms(100));

    let p_slot = slot_of(pudge);
    let gold0 = s.full_view().player(p_slot).unwrap().gold.unwrap();
    let nw0 = s
        .full_view()
        .player(p_slot)
        .unwrap()
        .current_net_worth
        .unwrap();
    let bb0 = s.full_view().player(p_slot).unwrap().buyback.unwrap().cost;
    s.hero(pudge).buy(shard);
    s.advance(ms(100));
    assert_eq!(
        s.full_view().player(p_slot).unwrap().gold,
        Some(gold0 - 1400)
    );
    assert_eq!(
        s.full_view().player(p_slot).unwrap().current_net_worth,
        Some(nw0)
    );
    assert_eq!(
        s.full_view().player(p_slot).unwrap().buyback.unwrap().cost,
        bb0
    );
    assert!(
        s.view_of(pudge)
            .player(p_slot)
            .unwrap()
            .upgrades
            .unwrap()
            .shard
    );
    assert_eq!(
        s.view_of(foe).player(p_slot).unwrap().upgrades,
        None,
        "upgrades private in fog"
    );
    assert!(
        !s.view(pudge)
            .items
            .iter()
            .any(|i| i.is_some_and(|x| x.id == shard)),
        "Shard consumed out of bag"
    );
    assert_eq!(
        s.view(pudge).ability(Ab::MEAT_HOOK).range,
        Some(1300 + 100),
        "Shard extends Hook range to 1400"
    );
    s.hero(pudge)
        .try_order(Order::Buy { item: shard })
        .expect_rejected(RejectReason::ItemRestricted);

    // Even when visible to enemy, enemy cannot read upgrades or effective Hook range.
    s.hero(pudge).at(OPEN_HOME);
    s.hero(foe).at(OPEN_HOME + Vec2::from_ints(250, 0));
    s.advance(ms(100));
    assert_eq!(s.view_of(foe).player(p_slot).unwrap().upgrades, None);
    let pudge_id = s.view(pudge).id;
    let seen_by_foe = s.view_of(foe).unit(pudge_id).expect("visible Pudge");
    assert_eq!(
        seen_by_foe
            .abilities
            .iter()
            .find(|a| a.id == Ab::MEAT_HOOK)
            .and_then(|a| a.range),
        None,
        "enemy cannot read effective Hook range"
    );
    // Survives death and dead kit still reports 1400 range.
    s.hero(pudge).suicide();
    s.advance(ms(100));
    assert!(
        s.view_of(pudge)
            .player(p_slot)
            .unwrap()
            .upgrades
            .unwrap()
            .shard
    );
    let dead_view = s.view_of(pudge);
    let dead_player = dead_view.player(p_slot).unwrap();
    let dead_kit = dead_player.kit.as_ref().expect("dead kit");
    assert_eq!(
        dead_kit
            .abilities
            .iter()
            .find(|a| a.id == Ab::MEAT_HOOK)
            .unwrap()
            .range,
        Some(1400)
    );

    // 2. Scepter active tracks bag vs backpack vs blessing; buying Shard while dead consumes it.
    let (mut s2, [p2, foe2]) = ScenarioBuilder::new()
        .no_creeps()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE).gold(9000),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_FAR),
        ])
        .build();
    let p2_slot = slot_of(p2);
    s2.set_game_time(901);
    s2.advance(ms(100));
    assert_eq!(
        s2.view_of(p2).player(p2_slot).unwrap().scepter_active,
        Some(false)
    );
    s2.hero(p2).item(scepter);
    assert_eq!(
        s2.view_of(p2).player(p2_slot).unwrap().scepter_active,
        Some(true)
    );
    s2.hero(p2).move_item_to(scepter, ItemSlot(6));
    s2.advance(ms(100));
    assert_eq!(
        s2.view_of(p2).player(p2_slot).unwrap().scepter_active,
        Some(false)
    );
    s2.hero(p2).move_item_to(scepter, ItemSlot(0));
    s2.advance(ms(100));
    let g2 = s2.full_view().player(p2_slot).unwrap().gold.unwrap();
    let nw2 = s2
        .full_view()
        .player(p2_slot)
        .unwrap()
        .current_net_worth
        .unwrap();
    s2.hero(p2).buy(blessing_recipe);
    s2.advance(ms(100));
    assert_eq!(
        s2.full_view().player(p2_slot).unwrap().gold,
        Some(g2 - 1600)
    );
    assert_eq!(
        s2.full_view().player(p2_slot).unwrap().current_net_worth,
        Some(nw2)
    );
    assert!(
        s2.view_of(p2)
            .player(p2_slot)
            .unwrap()
            .upgrades
            .unwrap()
            .scepter_blessing
    );
    assert_eq!(
        s2.view_of(p2).player(p2_slot).unwrap().scepter_active,
        Some(true)
    );
    assert_eq!(
        s2.view_of(foe2).player(p2_slot).unwrap().scepter_active,
        None
    );
    assert!(!s2.view(p2).items.iter().any(|i| i.is_some()));

    s2.hero(p2).suicide();
    s2.advance(ms(100));
    let g_dead = s2.full_view().player(p2_slot).unwrap().gold.unwrap();
    s2.hero(p2).buy(shard);
    s2.advance(ms(100));
    assert_eq!(
        s2.full_view().player(p2_slot).unwrap().gold,
        Some(g_dead - 1400)
    );
    assert!(
        s2.view_of(p2)
            .player(p2_slot)
            .unwrap()
            .upgrades
            .unwrap()
            .shard
    );

    // 3. Blessing parts bought away from shop wait in stash until hero returns home.
    let (mut s3, [p3, _f3]) = ScenarioBuilder::new()
        .no_creeps()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE).gold(9000),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_FAR),
        ])
        .build();
    let p3_slot = slot_of(p3);
    let home3 = s3.view(p3).pos;
    s3.hero(p3).item(scepter).move_item_to(scepter, ItemSlot(9));
    s3.hero(p3).at(OPEN_HOME);
    s3.advance(ms(50));
    s3.hero(p3).buy(blessing_recipe);
    s3.advance(ms(100));
    assert!(
        !s3.view_of(p3)
            .player(p3_slot)
            .unwrap()
            .upgrades
            .unwrap()
            .scepter_blessing,
        "parts in stash must wait until hero reaches shop"
    );
    s3.hero(p3).at(home3);
    s3.advance(ms(100));
    assert!(
        s3.view_of(p3)
            .player(p3_slot)
            .unwrap()
            .upgrades
            .unwrap()
            .scepter_blessing,
        "returning to shop auto-assembles Scepter Blessing"
    );

    // 4. Free Roshan upgrades keep full net worth, grant once, and can be transferred to an ally.
    for (item, value) in [(roshan_shard, 1400), (roshan_scepter, 5800)] {
        let (mut sr, [giver, recipient, _fr]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::PUDGE).at(OPEN_HOME),
                SeatSpec::radiant(HeroId::PUDGE).at(OPEN_HOME + Vec2::from_ints(100, 0)),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_FAR),
            ])
            .build();
        let g_slot = slot_of(giver);
        let r_slot = slot_of(recipient);
        let nw_r = sr
            .full_view()
            .player(g_slot)
            .unwrap()
            .current_net_worth
            .unwrap();
        sr.hero(giver).item(item);
        assert_eq!(
            sr.full_view().player(g_slot).unwrap().current_net_worth,
            Some(nw_r + value)
        );
        sr.hero(giver).use_item(item).until_cast();
        assert_eq!(
            sr.full_view().player(g_slot).unwrap().current_net_worth,
            Some(nw_r + value)
        );
        assert_eq!(
            sr.full_view().player(g_slot).unwrap().buyback.unwrap().cost,
            200 + (nw_r + value) / 13
        );
        sr.hero(giver).item(item);
        sr.hero(giver)
            .try_use_item(item)
            .expect_rejected(RejectReason::ItemRestricted);
        sr.hero(giver).put_item(item, recipient);
        sr.wait_until(
            secs(2.0),
            "ally receives or auto-consumes Roshan upgrade",
            |s| {
                s.view(recipient).has_item(item)
                    || s.view_of(recipient)
                        .player(r_slot)
                        .and_then(|p| p.upgrades)
                        .is_some_and(|u| u.shard || u.scepter_blessing)
            },
        );
        if sr.view(recipient).has_item(item) {
            sr.hero(recipient).use_item(item).until_cast();
        }
        let u = sr
            .view_of(recipient)
            .player(r_slot)
            .unwrap()
            .upgrades
            .unwrap();
        assert!(
            u.shard || u.scepter_blessing,
            "ally consumed transferred Roshan upgrade"
        );
    }
}

fn pudge_talented(apart: i32, talent: Option<&str>) -> (TestServer, SeatHandle, SeatHandle) {
    let mut spec = SeatSpec::radiant(HeroId::PUDGE)
        .at(OPEN_HOME)
        .level(30)
        .learn(Ab::MEAT_HOOK, 1)
        .learn(Ab::ROT, 1)
        .learn(Ab::MEAT_SHIELD, 1)
        .learn(Ab::DISMEMBER, 1);
    if let Some(t) = talent {
        spec = spec.talent(t);
    }
    let (mut s, [pudge, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            spec,
            SeatSpec::dire(HeroId::SHADOW_FIEND)
                .at(OPEN_HOME + Vec2::from_ints(apart, 0))
                .level(20),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));
    (s, pudge, foe)
}

#[test]
fn pudge_talents_order_armor_rot_slow_hook_damage_and_hook_cooldown() {
    // 1. Learning talent at level 10 via real Order::LearnTalent.
    let (mut s0, [p0, _f0]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE).at(OPEN_HOME).level(10),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(FOE_FAR),
        ])
        .build();
    let armor_pre = s0.view(p0).armor;
    s0.hero(p0).order(Order::LearnTalent {
        talent: TalentSlot(1), // special_bonus_armor_5
    });
    s0.advance(ms(50));
    assert_eq!(
        s0.view(p0).armor - armor_pre,
        Fixed::from_int(5),
        "+5 armor via LearnTalent"
    );

    // 2. Rot slow talent (+10% slow: 14% -> 24%).
    let rot_ms = |talent: Option<&str>| -> f64 {
        let (mut s, p, f) = pudge_talented(150, talent);
        s.hero(p).cast(Ab::ROT).until_effect(f, Ef::ROT);
        s.view(f).move_speed_f64()
    };
    let ms_base = rot_ms(None);
    let ms_tal = rot_ms(Some("special_bonus_unique_pudge_4"));
    assert!(
        ms_tal < ms_base - 20.0,
        "Rot slow talent slows 10% more (base_ms={ms_base}, tal_ms={ms_tal})"
    );

    // 3. Hook damage talent (+150 -> 300 Pure at L1).
    let (mut sd, pd, fd) = pudge_talented(600, Some("special_bonus_unique_pudge_7"));
    let md = sd.checkpoint();
    let fd_pos = sd.view(fd).pos;
    sd.hero(pd).cast_on(Ab::MEAT_HOOK, fd_pos);
    wait_hook_launched(&mut sd);
    wait_hook_returned(&mut sd);
    let dmg = sd
        .events_for(pd)
        .since(md)
        .damaged(fd)
        .by(Inflictor::Ability(Ab::MEAT_HOOK))
        .total();
    assert_eq!(dmg, 300, "+150 Meat Hook damage talent deals 300 at L1");

    // 4. Hook cooldown talent (-4s -> 14s at L1).
    let (mut sc, pc, _fc) = pudge_talented(3000, Some("special_bonus_unique_pudge_5"));
    sc.hero(pc)
        .cast_on(Ab::MEAT_HOOK, OPEN_HOME + Vec2::from_ints(600, 0));
    wait_hook_launched(&mut sc);
    assert_duration_approx(
        sc.view(pc).ability_cooldown_remaining(Ab::MEAT_HOOK),
        secs(14.0),
        ms(200),
        "-4s Hook cooldown talent gives 14s CD at L1",
    );
}

#[test]
fn pudge_talents_dismember_duration_damage_flesh_heap_and_spell_lifesteal() {
    // 1. Dismember duration talent (+0.75s -> 3.5s, 8 bites total).
    let (mut sd, pd, fd) = pudge_talented(150, Some("special_bonus_unique_pudge_6"));
    let md = sd.checkpoint();
    sd.hero(pd).cast_on(Ab::DISMEMBER, fd).until_cast();
    sd.wait_for_channel_end(pd, secs(4.5));
    sd.advance(ms(100));
    let bites = sd
        .events_for(pd)
        .since(md)
        .damaged(fd)
        .by(Inflictor::Ability(Ab::DISMEMBER))
        .count();
    assert_eq!(
        bites, 8,
        "Dismember duration talent bites 8 times over 3.5s"
    );

    // 2. Flesh Heap x1.5 talent: 3 STR per stack (instead of 2) and 12 block at L1 (instead of 8).
    let (mut sf, pf, ff) = pudge_talented(150, Some("special_bonus_unique_pudge_1"));
    let str0 = sf.view(pf).attributes.strength;
    sf.hero(pf).destroy(ff);
    sf.advance(ms(100));
    assert_eq!(
        sf.view(pf).attributes.strength - str0,
        Fixed::from_int(3),
        "x1.5 Flesh Heap talent gives +3 STR per stack"
    );
    sf.hero(pf).cast(Ab::MEAT_SHIELD).until_cast();
    let mf = sf.checkpoint();
    sf.hero(pf).damage_on(pf, 30, DamageKind::Pure);
    sf.advance(ms(100));
    assert_eq!(
        sf.events_for(pf).since(mf).damaged(pf).total(),
        18,
        "x1.5 Meat Shield blocks 12 (30 -> 18)"
    );

    // 3. Dismember x1.5 damage talent & 8% spell lifesteal talent.
    let first_bite_and_heal = |talent: Option<&str>| -> (i32, i32) {
        let (mut s, p, f) = pudge_talented(150, talent);
        s.hero(p).set_pools(30, 100);
        let p_hp0 = s.view(p).hp;
        let m = s.checkpoint();
        s.hero(p).cast_on(Ab::DISMEMBER, f).until_cast();
        s.wait_until(secs(1.0), "first bite lands", |s| {
            s.events_for(p)
                .since(m)
                .damaged(f)
                .by(Inflictor::Ability(Ab::DISMEMBER))
                .any()
        });
        let dmg = s
            .events_for(p)
            .since(m)
            .damaged(f)
            .by(Inflictor::Ability(Ab::DISMEMBER))
            .total();
        let healed = s.view(p).hp - p_hp0;
        (dmg, healed)
    };
    let (dmg_base, heal_base) = first_bite_and_heal(None);
    let (dmg_x15, _) = first_bite_and_heal(Some("special_bonus_unique_pudge_3"));
    assert!(
        dmg_x15 >= dmg_base + dmg_base / 3,
        "x1.5 Dismember damage talent boosts bite (base={dmg_base}, x1.5={dmg_x15})"
    );
    let (_, heal_ls) = first_bite_and_heal(Some("special_bonus_spell_lifesteal_8"));
    assert!(
        (2..=6).contains(&(heal_ls - heal_base)),
        "8% spell lifesteal heals ~3-4 extra on Dismember bite (base={heal_base}, ls={heal_ls})"
    );
}

#[test]
fn pudge_meat_hook_followthrough_stun_matches_live_and_team_replay() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 3. Team replay matches live Meat Hook followthrough stun (own team sees STUNNED, Dire does not).
    let (mut sp, [pudge, axep]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(ARENA)
                .learn(Ab::MEAT_HOOK, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA + Vec2::from_ints(0, 650)),
        ])
        .build();
    sp.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(450))
        .until_cast();
    sp.wait_until(secs(2.0), "Pudge followthrough stunned", |s| {
        s.view(pudge).has_status(StatusFlags::STUNNED)
    });
    let hook_stun = |v: bota_testkit::TeamView<'_>| {
        let u = v
            .as_view()
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::PUDGE))
            .expect("Pudge visible");
        (
            u.statuses.bits & StatusFlags::STUNNED != 0,
            u.effects.iter().any(|e| e.id == Ef::HOOK_FOLLOWTHROUGH),
        )
    };
    assert_eq!(hook_stun(sp.view_of(pudge)), (true, false));
    assert_eq!(hook_stun(sp.view_of(axep)), (false, false));
    sp.assert_replay_view_matches_at_current(Team::Radiant, hook_stun);
    sp.assert_replay_view_matches_at_current(Team::Dire, hook_stun);
}

#[test]
fn pudge_meat_hook_does_not_instantly_execute_dominated_creep() {
    use bota_core::NeutralKind;
    use bota_proto::AbilityId as Ab;
    use bota_proto::DamageKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [pudge, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(ARENA)
                .learn(Ab::MEAT_HOOK, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(500))
                .item("item_helm_of_the_dominator"),
        ])
        .build();
    let wolf = s.spawn_demo_neutral_at(axe, NeutralKind::GiantWolf, arena_east(500));
    s.hero(axe)
        .use_item_on("item_helm_of_the_dominator", wolf)
        .until_cast();
    s.wait_until(secs(1.0), "wolf dominated onto Dire", |s| {
        s.unit_view(wolf).team == Team::Dire
    });
    assert!(s.unit_view(wolf).max_hp >= 1000);
    s.hero(axe).at(ARENA + Vec2::from_ints(0, 700)).stop();
    s.unit(wolf).at(arena_east(450)).stop();
    s.advance(ms(150));

    let wolf_pos = s.unit_view(wolf).pos;
    let wolf_for_rad = s
        .view_of(pudge)
        .units()
        .find(|u| u.neutral_creep == Some(NeutralKind::GiantWolf.id()))
        .expect("Radiant sees dominated wolf")
        .id;
    let m0 = s.checkpoint();
    s.hero(pudge).cast_on(Ab::MEAT_HOOK, wolf_pos).until_cast();
    s.advance(secs(1.5));
    let hook_dmg = s
        .events_for(pudge)
        .since(m0)
        .damaged_unit(wolf_for_rad)
        .by(Inflictor::Ability(Ab::MEAT_HOOK))
        .kind(DamageKind::Pure)
        .total();
    assert_eq!(
        hook_dmg, 150,
        "Meat Hook deals exact 150 Pure to dominated creep"
    );
    assert!(
        s.unit_view(wolf).hp > 500,
        "Meat Hook must not instantly execute Helm-dominated creep-hero"
    );
}

/// H3-007 (M12): `pudge_dismember` Aghanim's Shard ally-swallow was removed in patch 7.38.
#[test]
fn pudge_shard_dismember_cannot_swallow_allied_hero() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [pudge, axe, _sven]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .at(RIVER)
            .level(15)
            .max_abilities()
            .shard(),
        Seat::rad(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(120, 0))
            .level(15),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(1500, 0))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(38)
    .build();

    let _ = s.hero(pudge).try_cast_on(AbilityId::DISMEMBER, axe);
    s.advance(secs(0.5));
    s.expect_no_effect(axe, EffectId::PUDGE_SWALLOW_HIDE);
}
