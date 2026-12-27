//! Genuinely non-oracle-replayable legacy Bane scenarios (fog of war, Ability Draft,
//! replay projection, Tower buildings, and custom Roshan rules).
//!
//! `dotaoss_testkit` gaps preventing VScript oracle export here:
//! - `.with_fog()` / `vision_radius` (FogOfWarOrSpectator)
//! - `.ability_draft(...)` (AbilityDraft)
//! - `.with_replay_parity()` / `SideProjector` (ReplayParity)
//! - `.rule(...)` Roshan pit & Lane Tower structure interactions

use dotaoss_core::projection::SideProjector;
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, DraftedKit, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor,
    ObjectiveKind, ObjectiveSet, ServerMsg, SlotId, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, east, offset};

use dotaoss_scenarios::helpers::{cast_on_hits, vs_pudge};

#[test]
fn brain_sap_reaches_roshan_without_awarding_terror() {
    let (mut s, [b, _]) = TestServer::arena([
        Seat::rad(HeroId::BANE).level(7).learn(Ab::BRAIN_SAP, 4),
        Seat::dire(HeroId::PUDGE).east(500),
    ])
    .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Roshan))
    .build();
    let (roshan, rpos) = s.find_roshan_in_pit(b);
    s.hero(b).at(east(rpos, -300));
    assert!(cast_on_hits(&mut s, b, Ab::BRAIN_SAP, roshan, roshan).is_empty());

    let hit = s
        .hero(b)
        .refresh_hero(true, true)
        .cast_on(Ab::BRAIN_SAP, roshan)
        .until_hit_on(roshan);
    assert_eq!(hit.amounts_on(roshan), [300]);
    assert_eq!(
        s.unit_view(roshan)
            .effect_stack_count(Ef::BANE_ICHOR_DEBUFF),
        0
    );
}

#[test]
fn tower_attack_wakes_the_victim_without_transferring_nightmare() {
    let (mut s, [b, foe]) = vs_pudge(HeroId::BANE, 350, 7, &[(Ab::NIGHTMARE, 4)]);
    let tower = s.tower(b, Team::Radiant, 1, 1);
    let tpos = s.unit_view(tower).pos;
    s.hero(b).at(offset(tpos, -200, -350)).hold();
    s.hero(foe).at(offset(tpos, 0, -350)).hold();
    s.hero(b).cast_on(Ab::NIGHTMARE, foe).until_cast();
    s.wait_effect_end(foe, Ef::BANE_NIGHTMARE_INVULN);
    s.expect_effect(foe, Ef::BANE_NIGHTMARE);

    let m = s.checkpoint();
    s.wait_until(3.s(), "tower hits sleeping enemy", |s| {
        s.events_for(b)
            .since(m)
            .damaged(foe)
            .by_source(tower.id())
            .total()
            > 0
    });
    s.expect_no_effect(foe, Ef::BANE_NIGHTMARE);
    s.expect_no_effect(tower, Ef::BANE_NIGHTMARE);
    assert_eq!(s.unit_view(tower).pos, tpos);
}

#[test]
fn bane_and_the_drafter_can_hit_the_drafted_nightmare_without_transferring_it() {
    let (mut s, [axe, foe, b]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(vec![
            DraftedKit::new(
                SlotId::of::<0>(),
                vec![
                    Ab::NIGHTMARE,
                    Ab::BERSERKERS_CALL,
                    Ab::BATTLE_HUNGER,
                    Ab::CULLING_BLADE,
                ],
            ),
            DraftedKit::new(
                SlotId::of::<1>(),
                vec![Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD, Ab::DISMEMBER],
            ),
            DraftedKit::new(
                SlotId::of::<2>(),
                vec![Ab::ENFEEBLE, Ab::BRAIN_SAP, Ab::STORM_BOLT, Ab::FIENDS_GRIP],
            ),
        ])
        .seats([
            Seat::rad(HeroId::AXE)
                .at(ARENA_WEST)
                .level(7)
                .learn(Ab::NIGHTMARE, 4)
                .held(),
            Seat::dire(HeroId::PUDGE).east(300).held(),
            Seat::rad(HeroId::BANE).east(100).held(),
        ])
        .build();
    s.hero(axe).cast_on(Ab::NIGHTMARE, foe).until_cast();
    s.wait_effect_end(foe, Ef::BANE_NIGHTMARE_INVULN);
    for attacker in [axe, b] {
        s.hero(attacker).attack(foe).until_hit_on(foe);
        s.hero(attacker).hold();
        s.expect_effect(foe, Ef::BANE_NIGHTMARE);
        s.expect_no_effect(attacker, Ef::BANE_NIGHTMARE);
    }
}

#[test]
fn bane_lethal_brain_sap_team_replay_preserves_damage_event() {
    let (mut sl, [bl, al]) = TestServer::arena([
        Seat::rad(HeroId::BANE).learn(Ab::BRAIN_SAP, 1),
        Seat::dire(HeroId::AXE).east(240).pools(1, 100),
    ])
    .with_replay_parity()
    .build();
    let live = sl
        .measure(al, |s| {
            s.hero(bl).cast_on(Ab::BRAIN_SAP, al).until_cast();
            s.wait_until(1.s(), "Brain Sap kills Axe", |s| s.player(al).deaths == 1);
        })
        .damaged(al)
        .by(Ab::BRAIN_SAP)
        .kind(DamageKind::Pure)
        .amounts();
    assert_eq!(live.len(), 1);

    let (mut proj, mut r_axe, mut r_dmg) =
        (SideProjector::for_replay(Team::Dire), None, Vec::new());
    for rec in sl.replay_records() {
        if let Some(ServerMsg::Tick(tick)) = proj.project_record(&rec) {
            r_axe = tick
                .view
                .player(SlotId::of::<1>())
                .and_then(|p| p.unit)
                .or(r_axe);
            if tick
                .events
                .iter()
                .any(|e| matches!(e, EventKind::Died { unit, .. } if Some(*unit) == r_axe))
            {
                for e in tick.events {
                    if let EventKind::Damaged {
                        target,
                        kind: DamageKind::Pure,
                        amount,
                        inflictor: Some(Inflictor::Ability(Ab::BRAIN_SAP)),
                        ..
                    } = e
                        && Some(target) == r_axe
                        && amount > 0
                    {
                        r_dmg.push(amount);
                    }
                }
            }
        }
    }
    assert_eq!(
        r_dmg, live,
        "Dire team replay preserves lethal Brain Sap damage"
    );
}

#[test]
fn bane_nightmare_disables_target_vision() {
    let (mut s, [b, axe]) = TestServer::arena([
        Seat::rad(HeroId::BANE).learn(Ab::NIGHTMARE, 1),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .with_fog()
    .build();
    assert!(s.view_of(axe).units().any(|u| u.hero == Some(HeroId::BANE)));
    s.hero(b)
        .cast_on(Ab::NIGHTMARE, axe)
        .until_effect(axe, Ef::BANE_NIGHTMARE)
        .move_to(arena_east(-200));
    s.advance(1.9.s());
    s.expect_effect(axe, Ef::BANE_NIGHTMARE);
    assert_eq!(s.view(axe).vision_radius(), Some(Fixed::ZERO));
    assert!(s.view_of(axe).units().all(|u| u.hero != Some(HeroId::BANE)));
}
