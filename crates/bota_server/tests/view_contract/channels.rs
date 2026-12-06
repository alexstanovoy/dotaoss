use bota_core::max_channel_ticks;
use bota_proto::{
    AbilityId, AbilitySlot, ChannelView, Cheat, HeroId, ItemId, Order, ServerMsg, SlotId,
    StatusFlags, TalentSlot, Target, Team, UnitKind, Vec2,
};

use crate::harness::{ContractHarness, MAP0, config_for, config_solo_mid, pick};

fn ability_slot(h: &ContractHarness, seat: usize, ability: AbilityId) -> AbilitySlot {
    let view = h.seat_view(seat);
    let uid = view.player(SlotId(seat as u8)).unwrap().unit.unwrap();
    let unit = view.unit(uid).unwrap();
    let idx = unit
        .abilities
        .iter()
        .position(|a| a.id == ability)
        .unwrap_or_else(|| panic!("seat {seat} missing {ability:?}"));
    AbilitySlot(idx as u8)
}

fn setup_channel_arena_with_ally(
    solo_mid: bool,
    hero: HeroId,
    target_hero: HeroId,
    ally_hero: Option<HeroId>,
) -> (ContractHarness, Vec2) {
    let mut picks = vec![
        pick(0, Team::Radiant, hero),
        pick(1, Team::Dire, target_hero),
    ];
    if let Some(ally) = ally_hero {
        picks.push(pick(2, Team::Radiant, ally));
    }
    let mut cfg = if solo_mid {
        config_solo_mid(picks, true)
    } else {
        config_for(MAP0, picks, true)
    };
    cfg.immortal_heroes = true;
    let mut h = ContractHarness::new(cfg);
    let mid = Vec2::from_ints(7500, 7500);
    h.cheat(0, Cheat::AllVision { on: true });
    h.cheat(0, Cheat::Levels { count: 29 });
    h.cheat(0, Cheat::MaxAbilities);
    for t in 0..TalentSlot::COUNT {
        h.step_orders(&[(
            0,
            None,
            Order::LearnTalent {
                talent: TalentSlot(t),
            },
        )]);
    }
    h.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    h.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    h.cheat(0, Cheat::Teleport { at: mid });
    h.cheat(
        1,
        Cheat::Teleport {
            at: mid + Vec2::from_ints(220, 0),
        },
    );
    if ally_hero.is_some() {
        h.cheat(
            2,
            Cheat::Teleport {
                at: mid + Vec2::from_ints(120, 0),
            },
        );
    }
    h.cheat(1, Cheat::Levels { count: 29 });
    h.cheat(0, Cheat::Refresh);
    h.step_idle(2);
    (h, mid)
}

fn setup_channel_arena(
    solo_mid: bool,
    hero: HeroId,
    target_hero: HeroId,
) -> (ContractHarness, Vec2) {
    setup_channel_arena_with_ally(solo_mid, hero, target_hero, None)
}

fn observe_channel(h: &mut ContractHarness, ability: AbilityId, target: Target, min_elapsed: u32) {
    let slot = ability_slot(h, 0, ability);
    h.step_orders(&[(0, None, Order::Cast { slot, target })]);
    let limit = max_channel_ticks(ability).min(600) + 40;
    let hides_caster = matches!(
        ability,
        AbilityId::TRICKS_OF_THE_TRADE | AbilityId::PHASE_SHIFT
    );
    let mut max_seen_own = 0u32;
    let mut max_seen_enemy = 0u32;
    let mut started = false;
    for _ in 0..limit {
        h.step_idle(1);
        let own_uid = h.seat_view(0).player(SlotId(0)).unwrap().unit.unwrap();
        let own_ch = h.seat_view(0).unit(own_uid).and_then(|u| u.channel);
        let foe = h.seat_view(1);
        let mut foe_bodies = foe
            .units
            .iter()
            .filter(|u| u.owner == Some(SlotId(0)) && u.kind == UnitKind::Hero);
        if let Some(ch) = own_ch
            && ch.ability == ability
        {
            started = true;
            max_seen_own = max_seen_own.max(ch.elapsed);
            if hides_caster {
                assert!(
                    foe.player(SlotId(0)).unwrap().unit.is_none() && foe_bodies.next().is_none(),
                    "{ability:?}: enemy received the hidden caster or its channel"
                );
            }
        } else if started {
            break;
        }
        if let Some(elapsed) = foe_bodies
            .filter_map(|u| u.channel)
            .filter(|ch| ch.ability == ability)
            .map(|ch| ch.elapsed)
            .max()
        {
            max_seen_enemy = max_seen_enemy.max(elapsed);
        }
    }
    assert!(
        max_seen_own >= min_elapsed,
        "{ability:?}: own max elapsed {max_seen_own} < expected {min_elapsed}"
    );
    if hides_caster {
        assert_eq!(max_seen_enemy, 0, "{ability:?}: enemy channel elapsed");
    } else {
        assert!(
            max_seen_enemy >= min_elapsed,
            "{ability:?}: enemy max elapsed {max_seen_enemy} < expected {min_elapsed}"
        );
    }
}

#[derive(Clone, Copy)]
enum ChannelAim {
    EnemyUnit,
    AlliedUnit,
    GroundOffset(i32),
    NoTarget,
}

#[test]
fn max_rank_talented_channels_never_trip_client_channel_bound() {
    let cases = [
        (
            HeroId::SHADOW_SHAMAN,
            AbilityId::SHACKLES,
            ChannelAim::EnemyUnit,
            165,
        ),
        (
            HeroId::RIKI,
            AbilityId::TRICKS_OF_THE_TRADE,
            // Dota 7.42a: Scepter +1.0s Tricks of the Trade duration applies on ally casts.
            ChannelAim::AlliedUnit,
            85,
        ),
        (
            HeroId::WARLOCK,
            AbilityId::UPHEAVAL,
            ChannelAim::GroundOffset(200),
            470,
        ),
        (
            HeroId::PRIMAL_BEAST,
            AbilityId::PULVERIZE,
            ChannelAim::EnemyUnit,
            60,
        ),
        (
            HeroId::PUCK,
            AbilityId::PHASE_SHIFT,
            ChannelAim::NoTarget,
            90,
        ),
        (
            HeroId::LICH,
            AbilityId::SINISTER_GAZE,
            ChannelAim::EnemyUnit,
            55,
        ),
        (
            HeroId::BANE,
            AbilityId::FIENDS_GRIP,
            ChannelAim::EnemyUnit,
            165,
        ),
        (
            HeroId::PUDGE,
            AbilityId::DISMEMBER,
            ChannelAim::EnemyUnit,
            75,
        ),
        (
            HeroId::CHEN,
            AbilityId::HAND_OF_GOD,
            ChannelAim::NoTarget,
            170,
        ),
    ];
    for (hero, ability, aim, min_elapsed) in cases {
        let ally = matches!(aim, ChannelAim::AlliedUnit).then_some(HeroId::SVEN);
        let (mut h, mid) = setup_channel_arena_with_ally(true, hero, HeroId::PUDGE, ally);
        let target = match aim {
            ChannelAim::EnemyUnit => {
                Target::Unit(h.handle_of(0, h.local.hero_of(1).unwrap()).unwrap())
            }
            ChannelAim::AlliedUnit => {
                Target::Unit(h.handle_of(0, h.local.hero_of(2).unwrap()).unwrap())
            }
            ChannelAim::GroundOffset(dx) => Target::Pos(mid + Vec2::from_ints(dx, 0)),
            ChannelAim::NoTarget => Target::None,
        };
        observe_channel(&mut h, ability, target, min_elapsed);
    }
}

#[test]
fn tinker_outpost_keen_teleport_and_underlord_fiends_gate_never_trip_channel_bound() {
    // Tinker Keen Teleport to an allied Outpost (4s = 120 ticks > level-1 90 ticks; with all
    // talents learned Tinker's -0.5s talent brings it to 105 ticks, still > 90).
    let (mut h, _) = setup_channel_arena(false, HeroId::TINKER, HeroId::PUDGE);
    let outpost = h
        .seat_view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Outpost)
        .expect("allied outpost on map 0")
        .id;
    observe_channel(&mut h, AbilityId::KEEN_TELEPORT, Target::Unit(outpost), 100);

    // Underlord Fiend's Gate warp channel (Order::Move targeting the near portal endpoint).
    let (mut h, mid) = setup_channel_arena(false, HeroId::ABYSSAL_UNDERLORD, HeroId::PUDGE);
    let gate_slot = ability_slot(&h, 0, AbilityId::DARK_PORTAL);
    h.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot: gate_slot,
            target: Target::Pos(mid + Vec2::from_ints(2000, 0)),
        },
    )]);
    h.step_idle(25);
    let pair = h.local.world().underlord.portals[0];
    let portal = h
        .handle_of(0, pair.endpoints[0])
        .expect("Fiend's Gate endpoint handle");
    h.step_orders(&[(
        0,
        None,
        Order::Move {
            target: Target::Unit(portal),
        },
    )]);
    let mut max_warp = 0u32;
    for _ in 0..105 {
        h.step_idle(1);
        let uid = h.seat_view(0).player(SlotId(0)).unwrap().unit.unwrap();
        if let Some(ch) = h.seat_view(0).unit(uid).and_then(|u| u.channel)
            && ch.ability == AbilityId::TWIN_GATE_WARP
        {
            max_warp = max_warp.max(ch.elapsed);
        }
    }
    assert!(
        max_warp >= 80,
        "Fiend's Gate warp channel must reach >= 80 ticks (got {max_warp})"
    );
}

#[test]
fn lich_edda_rank_five_sinister_gaze_never_trips_channel_bound() {
    let (mut h, _) = setup_channel_arena(true, HeroId::LICH, HeroId::PUDGE);
    let gaze = ability_slot(&h, 0, AbilityId::SINISTER_GAZE);
    h.cheat(
        0,
        Cheat::Item {
            item: ItemId::ELDWURMS_EDDA,
        },
    );
    h.step_orders(&[(0, None, Order::ConsumeEdda { slot: gaze })]);
    let uid = h.seat_view(0).player(SlotId(0)).unwrap().unit.unwrap();
    let level = h.seat_view(0).unit(uid).unwrap().abilities[usize::from(gaze.0)].level;
    assert_eq!(
        level,
        Some(5),
        "Eldwurm's Edda must raise Sinister Gaze to level 5"
    );
    let foe = h.handle_of(0, h.local.hero_of(1).unwrap()).unwrap();
    observe_channel(&mut h, AbilityId::SINISTER_GAZE, Target::Unit(foe), 70);
}

#[test]
fn channel_out_of_range_rejects_elapsed_past_max_channel_ticks() {
    let (mut h, _) = setup_channel_arena(true, HeroId::SHADOW_SHAMAN, HeroId::PUDGE);
    let bound = max_channel_ticks(AbilityId::SHACKLES);
    let uid = h.seat_view(0).player(SlotId(0)).unwrap().unit.unwrap();

    let mut at_bound = h.seat_view(0).clone();
    at_bound.tick += 1;
    let hero = at_bound.units.iter_mut().find(|u| u.id == uid).unwrap();
    hero.statuses.bits |= StatusFlags::CHANNELLING;
    hero.channel = Some(ChannelView {
        ability: AbilityId::SHACKLES,
        elapsed: bound,
    });
    let mut ok_session = h.sessions[0].clone();
    ok_session
        .ingest(ServerMsg::Snapshot { view: at_bound }, &mut ())
        .expect("elapsed == max_channel_ticks must be accepted");

    let mut bad = h.seat_view(0).clone();
    bad.tick += 1;
    let hero = bad.units.iter_mut().find(|u| u.id == uid).unwrap();
    hero.statuses.bits |= StatusFlags::CHANNELLING;
    hero.channel = Some(ChannelView {
        ability: AbilityId::SHACKLES,
        elapsed: bound + 1,
    });
    let err = h.sessions[0]
        .ingest(ServerMsg::Snapshot { view: bad }, &mut ())
        .expect_err("elapsed past max_channel_ticks must fail validation");
    assert!(
        err.to_string()
            .contains("is outside its declared duration or lacks its channel status"),
        "unexpected ChannelOutOfRange message: {err}"
    );
}

#[test]
fn manual_arcane_orb_and_glaives_casts_never_trip_client_cast_bound() {
    for (hero, ability) in [
        (HeroId::OBSIDIAN_DESTROYER, AbilityId::ARCANE_ORB),
        (HeroId::SILENCER, AbilityId::GLAIVES_OF_WISDOM),
    ] {
        let (mut h, _) = setup_channel_arena(true, hero, HeroId::PUDGE);
        let foe_id = h.handle_of(0, h.local.hero_of(1).unwrap()).unwrap();
        let foe_before = h.seat_view(0).unit(foe_id).unwrap().hp;
        let slot = ability_slot(&h, 0, ability);
        h.step_orders(&[(
            0,
            None,
            Order::Cast {
                slot,
                target: Target::Unit(foe_id),
            },
        )]);
        h.step_idle(45);
        let foe_after = h.seat_view(0).unit(foe_id).unwrap().hp;
        assert!(
            foe_after < foe_before,
            "{ability:?} manual cast must land damage without tripping CastOutOfRange"
        );
    }
}
