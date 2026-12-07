//! Dota 7.42a gameplay parity suite (migrated from `parity_v4_s05.rs`, 22 tests).

use bota_core::{NeutralAbility, NeutralKind};
use bota_proto::{
    AbilityId, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, ItemSlot,
    ModifierSpec, Order, TalentSlot, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, arena_offset,
    master_key_for_neutral, ms, secs,
};

#[test]
fn s05_01_ice_blast_does_not_shatter_illusions() {
    let (mut s, [aa, naga]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::NAGA_SIREN, 1200);
    s.hero(aa)
        .level(18)
        .skills(&[(AbilityId::ICE_BLAST, 3)])
        .at(ARENA_WEST)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0));
    s.hero(naga)
        .level(18)
        .skills(&[(AbilityId::MIRROR_IMAGE, 1)])
        .at(arena_east(400))
        .stop();
    s.hero(naga).cast(AbilityId::MIRROR_IMAGE).until_cast();
    s.wait_until(secs(2.0), "Dire Mirror Image spawns", |s| {
        !s.illusions_on_team(naga, Team::Dire).is_empty()
    });
    let illu = s.illusions_on_team(naga, Team::Dire)[0];
    // Move real Naga away; keep illusion rooted at its spot below 12% shatter threshold with high MR so base impact doesn't kill it.
    s.hero(naga).at(arena_east(1800)).stop();
    s.unit(illu)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .set_pools(11, 100)
        .apply_modifier(
            Target::None,
            ModifierSpec {
                magic_resist: 9_800,
                ..ModifierSpec::NOMINAL
            },
            secs(10.0),
        );
    let illu_pos = s.unit_view(illu).pos;
    let max_hp = s.unit_view(illu).max_hp;
    let hp0 = s.unit_view(illu).hp;
    assert!(hp0 > 30 && i64::from(hp0) * 100 <= i64::from(max_hp) * 12);

    let mark = s.checkpoint();
    let d = illu_pos - s.view(aa).pos;
    let dist = (i64::from(d.x.to_int()).pow(2) + i64::from(d.y.to_int()).pow(2)).isqrt() as i32;
    let travel_ms = ((dist * 1000 / 1500).saturating_sub(33)).max(33) as u64;
    s.hero(aa)
        .cast_on(AbilityId::ICE_BLAST, illu_pos)
        .until_cast();
    s.advance(ms(travel_ms));
    s.hero(aa).cast(AbilityId::ICE_BLAST_RELEASE).until_cast();
    s.advance(secs(1.5));

    let illu_id = illu.id();
    let hit = s.events_for(naga).since(mark).all().any(|e| {
        matches!(e.kind, EventKind::Damaged { inflictor: Some(Inflictor::Ability(AbilityId::ICE_BLAST)), target, .. } if target == illu_id)
    });
    let shattered = s.events_for(naga).since(mark).all().any(|e| {
        matches!(e.kind, EventKind::Damaged { inflictor: Some(Inflictor::Ability(AbilityId::ICE_BLAST)), target, kind: DamageKind::Pure, removal: true, .. } if target == illu_id)
    });
    assert!(hit, "Ice Blast must impact the Dire illusion");
    assert!(
        !shattered && s.try_unit_view(illu).is_some(),
        "Ice Blast must not shatter illusions"
    );
}

#[test]
fn s05_03_aoe_cold_feet_talent_does_not_trigger_linkens_sphere() {
    let (mut s, [aa, axe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::AXE, 300);
    s.hero(aa)
        .level(25)
        .skills(&[(AbilityId::COLD_FEET, 4)])
        .talent(TalentSlot(7));
    s.hero(axe)
        .item(ItemId::LINKENS_SPHERE)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(300));
    s.hero(aa).cast_on(AbilityId::COLD_FEET, axe).until_cast();
    s.advance(ms(500));
    assert!(s.view(axe).has_effect(EffectId::COLD_FEET));
    assert_eq!(s.view(axe).item(ItemId::LINKENS_SPHERE).cooldown_left, 0);
}

#[test]
fn s05_04_scepter_primal_split_brewlings_receive_brewed_up_bonus() {
    let (mut s, [brew, _axe]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::AXE, 600);
    s.hero(brew).level(18).scepter().skills(&[
        (AbilityId::DRUNKEN_BRAWLER, 4),
        (AbilityId::PRIMAL_SPLIT, 3),
    ]);
    s.hero(brew).cast(AbilityId::PRIMAL_SPLIT).until_cast();
    s.wait_until(secs(2.0), "Earth Brewling spawns", |s| {
        s.try_controlled_unit(brew, |u| {
            u.abilities.iter().any(|a| a.id == AbilityId::HURL_BOULDER)
        })
        .is_some()
    });
    let earth = s.controlled_with_ability(brew, AbilityId::HURL_BOULDER);
    assert_eq!(s.unit_view(earth).armor, Fixed::from_ratio(63, 2));
}

#[test]
fn s05_05_scepter_primal_split_cancel_starts_with_three_second_cooldown() {
    let (mut s, [brew, _axe]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::AXE, 600);
    s.hero(brew)
        .level(18)
        .scepter()
        .skills(&[(AbilityId::PRIMAL_SPLIT, 3)]);
    s.hero(brew).cast(AbilityId::PRIMAL_SPLIT).until_cast();
    s.wait_until(secs(2.0), "Scepter Brewling spawns", |s| {
        s.try_controlled_unit(brew, |u| {
            u.abilities
                .iter()
                .any(|a| a.id == AbilityId::PRIMAL_SPLIT_CANCEL)
        })
        .is_some()
    });
    let unit = s.controlled_with_ability(brew, AbilityId::PRIMAL_SPLIT_CANCEL);
    let cd = s
        .unit_view(unit)
        .ability(AbilityId::PRIMAL_SPLIT_CANCEL)
        .cooldown_left;
    assert!(
        (87..=90).contains(&cd),
        "Scepter Primal Split Cancel starts on 3s CD (got {cd})"
    );
}

#[test]
fn s05_06_fire_brewling_crit_inherits_brewmaster_level_25_stance_talent() {
    let (mut s, [brew, axe]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::AXE, 150);
    s.hero(brew)
        .level(25)
        .skills(&[
            (AbilityId::DRUNKEN_BRAWLER, 4),
            (AbilityId::PRIMAL_SPLIT, 3),
        ])
        .talent(TalentSlot(7));
    s.hero(axe)
        .level(25)
        .item("item_heart")
        .item("item_heart")
        .item("item_heart")
        .item("item_heart")
        .root_self(secs(25.0))
        .disarm_self(secs(25.0))
        .at(arena_east(150));

    s.hero(brew).cast(AbilityId::PRIMAL_SPLIT).until_cast();
    s.wait_until(secs(2.0), "Fire Brewling spawns", |s| {
        s.try_controlled_unit(brew, |u| {
            u.abilities
                .iter()
                .any(|a| a.id == AbilityId::PERMANENT_IMMOLATION)
        })
        .is_some()
    });
    let fire = s.controlled_with_ability(brew, AbilityId::PERMANENT_IMMOLATION);
    let others = s.controlled_units(brew, |u| u.id != fire.id() && u.kind == UnitKind::CreepHero);
    for b in others {
        s.unit(b).move_to(arena_offset(-1200, 0));
    }

    let mark = s.checkpoint();
    s.unit(fire).attack(axe);
    let axe_id = s.entity_of(brew, axe).unwrap();
    let fire_id = fire.id();
    let scan_hits = |s: &bota_testkit::TestServer| {
        let mut normal = None;
        let mut crit = None;
        for e in s.events_for(brew).since(mark).all() {
            if let EventKind::Damaged {
                source: Some(src),
                target,
                amount,
                kind: DamageKind::Physical,
                critical,
                ..
            } = e.kind
                && src == fire_id
                && target == axe_id
            {
                if critical {
                    crit.get_or_insert(amount);
                } else {
                    normal.get_or_insert(amount);
                }
            }
        }
        (normal, crit)
    };
    s.wait_until(secs(17.5), "Fire Brewling lands normal + crit hits", |s| {
        let (n, c) = scan_hits(s);
        n.is_some() && c.is_some()
    });
    let (Some(n), Some(c)) = scan_hits(&s) else {
        unreachable!()
    };
    assert!(
        c * 100 >= n * 240 && c * 100 <= n * 300,
        "Fire Brewling L25 1.5x stance crit must be ~270%: normal={n}, crit={c}"
    );
}

#[test]
fn s05_07_storm_brewling_dispel_magic_dispels_invulnerable_cyclone_target() {
    let (mut s, [brew, axe]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::AXE, 250);
    s.hero(brew)
        .level(18)
        .skills(&[(AbilityId::PRIMAL_SPLIT, 3)]);
    s.hero(axe)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(250));
    s.hero(brew).cast(AbilityId::PRIMAL_SPLIT).until_cast();
    s.wait_until(secs(2.0), "Storm Brewling spawns", |s| {
        s.try_controlled_unit(brew, |u| {
            u.abilities.iter().any(|a| a.id == AbilityId::STORM_CYCLONE)
        })
        .is_some()
    });
    let storm = s.controlled_with_ability(brew, AbilityId::STORM_CYCLONE);
    s.unit(storm)
        .cast_on(AbilityId::STORM_CYCLONE, axe)
        .until_cast();
    s.wait_for_effect(axe, EffectId::STORM_CYCLONE, secs(1.0));
    let axe_pos = s.view(axe).pos;
    s.unit(storm)
        .cast_on(AbilityId::DISPEL_MAGIC, axe_pos)
        .until_cast();
    s.advance(secs(0.8));
    assert!(!s.view(axe).has_effect(EffectId::STORM_CYCLONE));
}

#[test]
fn s05_08_drunken_brawler_brewed_up_extension_defers_hangover_start() {
    let (mut s, [brew, _axe]) = TestServer::arena_duel_at(HeroId::BREWMASTER, HeroId::AXE, 1200);
    s.hero(brew).level(12).skills(&[
        (AbilityId::DRUNKEN_BRAWLER, 4),
        (AbilityId::THUNDER_CLAP, 4),
        (AbilityId::CINDER_BREW, 1),
    ]);
    let armor0 = s.view(brew).armor.to_int();
    s.hero(brew).cast(AbilityId::THUNDER_CLAP).until_cast();
    s.wait_until(secs(1.0), "Brewed Up active", |s| {
        s.view(brew).armor.to_int() >= armor0 + 12
    });
    let t_start = s.game_time();
    s.advance(secs(1.0));
    s.hero(brew)
        .cast_on(AbilityId::CINDER_BREW, arena_east(300))
        .until_cast();
    s.wait_until(secs(8.0), "extended Brewed Up expires", |s| {
        s.view(brew).armor.to_int() <= armor0
    });
    let dur = s.game_time().saturating_sub(t_start);
    assert!(
        dur >= secs(6.8) && dur <= secs(7.3),
        "Cinder Brew extends Brewed Up to 7.0s (got {dur:?})"
    );
    // 7.5s after expiry is still inside the 9.0s Hangover (past unshifted 5s+9s=14s).
    s.advance(secs(7.5));
    s.hero(brew).cast(AbilityId::THUNDER_CLAP).until_cast();
    s.advance(secs(0.7));
    assert!(
        s.view(brew).armor.to_int() <= armor0 + 1,
        "must still be Hungover 7.5s after expiry"
    );
}

#[test]
fn s05_09_natures_prophet_treants_are_not_capped_at_twelve() {
    let (mut s, [np, _axe]) = TestServer::arena_duel_at(HeroId::FURION, HeroId::AXE, 2000);
    s.hero(np)
        .level(25)
        .skills(&[(AbilityId::FORCE_OF_NATURE, 4)])
        .talent(TalentSlot(4))
        .item("item_refresher");
    let center = s.find_forest_cluster(18, 340);
    s.hero(np).at(center + Vec2::from_ints(200, 0));
    s.hero(np)
        .cast_on(AbilityId::FORCE_OF_NATURE, center)
        .until_cast();
    s.advance(secs(1.2));
    assert_eq!(s.summons_on_team(np, Team::Radiant).len(), 7);
    s.hero(np).use_item("item_refresher").until_cast();
    s.hero(np)
        .cast_on(AbilityId::FORCE_OF_NATURE, center)
        .until_cast();
    s.advance(secs(1.2));
    assert_eq!(s.summons_on_team(np, Team::Radiant).len(), 14);
}

#[test]
fn s05_10_lunar_orbit_collision_radius_ignores_aoe_bonuses() {
    let (mut s, [luna, axe]) = TestServer::arena_duel_at(HeroId::LUNA, HeroId::AXE, 480);
    s.hero(luna)
        .level(8)
        .skills(&[(AbilityId::LUNAR_ORBIT, 4)])
        .item("item_gungir");
    s.hero(axe)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(480));
    let mark = s.checkpoint();
    s.hero(luna).cast(AbilityId::LUNAR_ORBIT).until_cast();
    s.advance(secs(3.0));
    assert_eq!(
        s.ability_damage_since(luna, mark, AbilityId::LUNAR_ORBIT, axe),
        0
    );
}

#[test]
fn s05_11_moon_glaives_bounces_do_not_inherit_primary_target_critical_strike() {
    let (mut s, [luna, axe, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LUNA)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::MOON_GLAIVE, 4),
            SeatSpec::dire(HeroId::AXE).at(arena_east(250)).level(18),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(400)).level(18),
        ])
        .build();
    s.hero(luna).item("item_greater_crit");
    for seat in [axe, sven] {
        s.hero(seat)
            .item("item_heart")
            .item("item_heart")
            .item("item_heart")
            .item("item_heart")
            .root_self(secs(20.0))
            .disarm_self(secs(20.0));
    }
    let axe_id = s.entity_of(luna, axe).unwrap();
    let sven_id = s.entity_of(luna, sven).unwrap();
    let mark = s.checkpoint();
    s.hero(luna).attack(axe);
    let scan_bounces = |s: &bota_testkit::TestServer| {
        let mut noncrit_bounce = None;
        let mut crit_bounce = None;
        let mut last_crit = None;
        for e in s.events_for(luna).since(mark).all() {
            if let EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Physical,
                critical,
                inflictor,
                ..
            } = e.kind
            {
                if target == axe_id && inflictor.is_none() {
                    last_crit = Some(critical);
                } else if target == sven_id
                    && inflictor == Some(Inflictor::Ability(AbilityId::MOON_GLAIVE))
                    && let Some(was_crit) = last_crit
                {
                    if was_crit {
                        crit_bounce.get_or_insert(amount);
                    } else {
                        noncrit_bounce.get_or_insert(amount);
                    }
                }
            }
        }
        (noncrit_bounce, crit_bounce)
    };
    s.wait_until(
        secs(10.0),
        "both noncrit and crit primary Moon Glaive bounces",
        |s| {
            let (n, c) = scan_bounces(s);
            n.is_some() && c.is_some()
        },
    );
    let (Some(n), Some(c)) = scan_bounces(&s) else {
        unreachable!()
    };
    assert!(
        (c - n).abs() <= 15,
        "Moon Glaive bounce must not inherit Daedalus crit: normal={n}, after_crit={c}"
    );
}

#[test]
fn s05_12_ancient_frog_congregations_requires_three_enemies_in_crowd() {
    let (mut s, [axe, _luna]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST).level(18),
            SeatSpec::dire(HeroId::LUNA).at(arena_offset(-4000, 0)),
        ])
        .build();
    s.start_game();
    s.set_game_time(35 * 60);
    let (frog, frog_pos) = s.spawn_camp_neutral(axe, NeutralKind::AncientFrog);
    s.hero(axe).at(frog_pos + Vec2::from_ints(150, 0));
    let mark = s.checkpoint();
    s.hero(axe).attack(frog);
    s.advance(secs(4.0));
    assert_eq!(
        s.ability_damage_since(axe, mark, NeutralAbility::CongregationsOfTheDeep.id(), axe),
        0,
        "wild Ancient Frog must not cast Congregations against 1 solo hero"
    );
}

#[test]
fn s05_13_enemy_owned_naga_illusions_proc_rip_tide_and_surviving_illusions_keep_eelskin() {
    let (mut s, [sd, naga]) =
        TestServer::arena_duel_at(HeroId::SHADOW_DEMON, HeroId::NAGA_SIREN, 300);
    s.hero(sd).level(18).skills(&[(AbilityId::DISRUPTION, 4)]);
    s.hero(naga)
        .level(18)
        .skills(&[(AbilityId::RIP_TIDE, 4), (AbilityId::MIRROR_IMAGE, 4)])
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(300));
    s.hero(sd).cast_on(AbilityId::DISRUPTION, naga).until_cast();
    s.wait_until(secs(4.0), "Disruption spawns Radiant Naga illusions", |s| {
        s.illusions_on_team(sd, Team::Radiant).len() >= 2
    });
    let illus = s.illusions_on_team(sd, Team::Radiant);
    let evasion = s.unit_view(illus[0]).evasion;
    let mark = s.checkpoint();
    for ill in &illus {
        s.unit(*ill).attack(naga);
    }
    s.advance(secs(5.0));
    let dmg = s.ability_damage_since(sd, mark, AbilityId::RIP_TIDE, naga);
    assert!(
        dmg > 0 && evasion > Fixed::ZERO,
        "Disruption Naga illusions must proc Rip Tide ({dmg}) and keep Eelskin ({evasion:?})"
    );
}

#[test]
fn s05_14_song_of_the_siren_does_not_sleep_roshan() {
    let (mut s, [naga, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::NAGA_SIREN)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::SONG_OF_THE_SIREN, 3),
            SeatSpec::dire(HeroId::AXE).at(arena_east(2000)),
        ])
        .build();
    let rosh_pos = s
        .full_view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan on map")
        .pos;
    s.hero(naga).at(rosh_pos + Vec2::from_ints(200, 0));
    s.hero(naga).cast(AbilityId::SONG_OF_THE_SIREN).until_cast();
    s.advance(secs(1.0));
    let slept = s
        .view_of(naga)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan visible")
        .effects
        .iter()
        .any(|e| e.id == EffectId::SONG_OF_THE_SIREN);
    assert!(!slept);
}

#[test]
fn s05_15_walking_over_own_power_cog_does_not_permanently_destroy_it() {
    let (mut s, [clock, _axe]) = TestServer::arena_duel_at(HeroId::RATTLETRAP, HeroId::AXE, 1200);
    s.hero(clock).level(8).skills(&[(AbilityId::POWER_COGS, 4)]);
    s.hero(clock).cast(AbilityId::POWER_COGS).until_cast();
    s.advance(ms(350));
    let cog_count = |s: &bota_testkit::TestServer| {
        s.view_of(clock)
            .units
            .iter()
            .filter(|u| {
                u.team == Team::Radiant && u.effects.iter().any(|e| e.id == EffectId::POWER_COG)
            })
            .count()
    };
    assert_eq!(cog_count(&s), 8);
    s.hero(clock).move_to(arena_east(500));
    s.advance(secs(1.5));
    assert_eq!(
        cog_count(&s),
        8,
        "walking over own Power Cogs must sink them, not destroy them"
    );
}

#[test]
fn s05_17_hookshot_stun_radius_and_rocket_flare_vision_widen_with_aoe_bonuses() {
    let (mut s, [clock, axe, sven]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::RATTLETRAP)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::HOOKSHOT, 3)
                .learn(AbilityId::ROCKET_FLARE, 4),
            SeatSpec::dire(HeroId::AXE).at(arena_east(600)),
            SeatSpec::dire(HeroId::SVEN).at(arena_offset(600, 220)),
        ])
        .build();
    s.hero(clock).item("item_gungir");
    s.hero(axe)
        .root_self(secs(25.0))
        .disarm_self(secs(25.0))
        .at(arena_east(600));
    s.hero(sven)
        .root_self(secs(25.0))
        .disarm_self(secs(25.0))
        .at(arena_offset(600, 220));
    let m1 = s.checkpoint();
    s.hero(clock)
        .cast_on(AbilityId::HOOKSHOT, arena_east(600))
        .until_cast();
    s.advance(secs(2.3));
    assert!(s.ability_damage_since(clock, m1, AbilityId::HOOKSHOT, sven) > 0);

    // Drop Iron Branch at 630u east of ARENA_WEST (outside base 600u flare vision, inside 660u widened vision).
    let loot_spot = arena_east(630);
    s.hero(axe).item("item_branches").at(loot_spot);
    let slot = ItemSlot(
        s.view(axe)
            .items
            .iter()
            .position(|it| it.is_some())
            .expect("branch slot") as u8,
    );
    s.hero(axe).order(Order::Put {
        slot,
        target: Target::Pos(loot_spot),
    });
    s.advance(ms(200));
    s.hero(clock).at(arena_offset(-2500, 0));
    s.hero(axe).at(arena_east(3000));
    s.hero(sven).at(arena_offset(3000, 200));
    s.advance(ms(350));
    assert!(
        !s.view_of(clock)
            .loot
            .iter()
            .any(|l| l.pos.within(loot_spot, Fixed::from_int(32)))
    );

    s.hero(clock)
        .cast_on(AbilityId::ROCKET_FLARE, ARENA_WEST)
        .until_cast();
    s.wait_until(
        secs(4.0),
        "widened Rocket Flare reveals dropped branch at 630u",
        |s| {
            s.view_of(clock)
                .loot
                .iter()
                .any(|l| l.pos.within(loot_spot, Fixed::from_int(32)))
        },
    );
}

#[test]
fn s05_18_static_remnant_and_ball_lightning_grant_unobstructed_vision() {
    let (mut s, [storm, axe]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::STORM_SPIRIT)
                .at(ARENA_WEST)
                .level(8)
                .learn(AbilityId::STATIC_REMNANT, 4),
            SeatSpec::dire(HeroId::AXE).at(arena_east(460)),
        ])
        .build();
    let remnant_spot = arena_east(400);
    let loot_spot = arena_east(460);
    s.hero(axe).item("item_branches").at(loot_spot);
    let slot = ItemSlot(
        s.view(axe)
            .items
            .iter()
            .position(|it| it.is_some())
            .expect("branch slot") as u8,
    );
    s.hero(axe).order(Order::Put {
        slot,
        target: Target::Pos(loot_spot),
    });
    s.advance(ms(200));
    s.hero(axe).at(arena_east(3000));

    s.hero(storm)
        .at(remnant_spot)
        .cast_on(AbilityId::STATIC_REMNANT, remnant_spot)
        .until_cast();
    s.advance(ms(150));
    s.hero(storm).at(arena_offset(-4000, 0));
    s.advance(ms(350));
    assert!(
        s.view_of(storm)
            .loot
            .iter()
            .any(|l| l.pos.within(loot_spot, Fixed::from_int(32)))
    );

    // Ball Lightning grants 400u unobstructed vision during flight!
    s.hero(storm).skills(&[(AbilityId::BALL_LIGHTNING, 1)]);
    s.time_of_day(true);
    let zip_loot = arena_offset(-1500, 250);
    s.hero(axe).item("item_branches").at(zip_loot);
    let slot2 = ItemSlot(
        s.view(axe)
            .items
            .iter()
            .position(|it| it.is_some())
            .expect("branch2 slot") as u8,
    );
    s.hero(axe).order(Order::Put {
        slot: slot2,
        target: Target::Pos(zip_loot),
    });
    s.advance(ms(200));
    s.hero(axe).at(arena_east(3000));
    s.hero(storm).at(arena_offset(-2000, 0)).refresh();
    s.hero(storm)
        .cast_on(AbilityId::BALL_LIGHTNING, arena_offset(-1000, 0))
        .until_cast();
    s.wait_until(secs(1.5), "Ball Lightning flight reveals loot", |s| {
        s.view_of(storm)
            .loot
            .iter()
            .any(|l| l.pos.within(zip_loot, Fixed::from_int(32)))
    });
}

#[test]
fn s05_20_crippling_crossbow_heal_reduction_scales_with_dormant_curio() {
    let measure_heal = |with_curio: bool| -> i32 {
        let key = master_key_for_neutral(
            0,
            HeroId::AXE,
            0,
            2,
            "item_crippling_crossbow",
            None,
            with_curio,
        );
        let (mut s, [r, d]) = ScenarioBuilder::new()
            .arena_defaults()
            .neutral_items(true)
            .seed(0)
            .master_key(key)
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
                SeatSpec::dire(HeroId::AXE).at(arena_east(300)),
            ])
            .build();
        s.hero(r)
            .craft_neutral_item(2, "item_crippling_crossbow", None, with_curio);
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
fn s05_21_jidi_pollen_bag_radius_ignores_aoe_bonuses() {
    let key = master_key_for_neutral(0, HeroId::AXE, 0, 2, "item_jidi_pollen_bag", None, false);
    let (mut s, [r, d]) = ScenarioBuilder::new()
        .arena_defaults()
        .neutral_items(true)
        .seed(0)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(945)),
        ])
        .build();
    s.hero(r)
        .craft_neutral_item(2, "item_jidi_pollen_bag", None, false)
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
fn s05_23_ancient_frog_congregations_range_widens_with_aoe() {
    let (mut s, [doom, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::DOOM_BRINGER)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::DEVOUR, 4),
            SeatSpec::dire(HeroId::AXE).at(arena_east(470)),
        ])
        .build();
    s.hero(doom).shard().item("item_gungir");
    s.start_game();
    s.set_game_time(35 * 60);
    let (frog, frog_pos) = s.spawn_camp_neutral(doom, NeutralKind::AncientFrog);
    s.hero(doom).at(frog_pos + Vec2::from_ints(150, 0));
    s.hero(doom).cast_on(AbilityId::DEVOUR, frog).until_cast();
    s.wait_until(secs(1.0), "Doom acquires Congregations", |s| {
        s.view(doom)
            .try_ability(NeutralAbility::CongregationsOfTheDeep.id())
            .is_some()
    });
    s.hero(doom).at(ARENA_WEST);
    s.hero(axe)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(470));
    // Face Doom due east toward Axe at +470 (allow full turn from Devour facing).
    s.hero(doom).move_to(arena_east(470));
    s.advance(ms(500));
    s.hero(doom).stop().at(ARENA_WEST);
    let mark = s.checkpoint();
    s.hero(doom)
        .cast(NeutralAbility::CongregationsOfTheDeep.id())
        .until_cast();
    s.advance(secs(1.2));
    assert!(
        s.ability_damage_since(doom, mark, NeutralAbility::CongregationsOfTheDeep.id(), axe) > 0
    );
}

#[test]
fn s05_26_rubick_stolen_spell_amp_talent_amplifies_stolen_lucent_beam() {
    let measure = |with_talent: bool| -> i32 {
        let (mut s, [rub, luna]) = TestServer::arena_duel_at(HeroId::RUBICK, HeroId::LUNA, 400);
        s.hero(rub).level(25).skills(&[(AbilityId::SPELL_STEAL, 3)]);
        if with_talent {
            s.hero(rub).talent(TalentSlot(6));
        }
        s.hero(luna)
            .level(18)
            .skills(&[(AbilityId::LUCENT_BEAM, 4)])
            .root_self(secs(15.0))
            .disarm_self(secs(15.0));
        s.hero(luna)
            .cast_on(AbilityId::LUCENT_BEAM, rub)
            .until_cast();
        s.advance(secs(1.2));
        s.hero(rub)
            .cast_on(AbilityId::SPELL_STEAL, luna)
            .until_cast();
        s.wait_until(secs(1.5), "Rubick steals Lucent Beam", |s| {
            s.view(rub).try_ability(AbilityId::LUCENT_BEAM).is_some()
        });
        s.hero(luna).refresh();
        let mark = s.checkpoint();
        s.hero(rub)
            .cast_on(AbilityId::LUCENT_BEAM, luna)
            .until_cast();
        s.advance(secs(0.8));
        s.ability_damage_since(rub, mark, AbilityId::LUCENT_BEAM, luna)
    };
    let without = measure(false);
    let with = measure(true);
    assert!(without > 150);
    assert!(
        (with - without * 130 / 100).abs() <= 5,
        "without={without}, with={with}"
    );
}

#[test]
fn s05_27_equal_distance_target_ties_vary_by_match_seed_not_slot_index() {
    let axe_pos = Vec2::from_ints(8400, 8400);
    let mut sven_picks = 0usize;
    let mut lion_picks = 0usize;
    for seed in 1u8..=24 {
        let (mut s, [luna, axe, sven, lion]) = ScenarioBuilder::new()
            .arena_defaults()
            .master_key([seed; 32])
            .seats([
                SeatSpec::radiant(HeroId::LUNA)
                    .at(axe_pos + Vec2::from_ints(-220, 0))
                    .level(8)
                    .learn(AbilityId::MOON_GLAIVE, 1),
                SeatSpec::dire(HeroId::AXE).at(axe_pos),
                SeatSpec::dire(HeroId::SVEN).at(axe_pos + Vec2::from_ints(0, 150)),
                SeatSpec::dire(HeroId::LION).at(axe_pos + Vec2::from_ints(0, -150)),
            ])
            .build();
        for seat in [axe, sven, lion] {
            s.hero(seat).root_self(secs(10.0)).disarm_self(secs(10.0));
        }
        s.hero(luna).at(axe_pos + Vec2::from_ints(-220, 0));
        s.hero(axe).at(axe_pos);
        s.hero(sven).at(axe_pos + Vec2::from_ints(0, 150));
        s.hero(lion).at(axe_pos + Vec2::from_ints(0, -150));
        assert_eq!(
            s.view(sven).pos.distance_squared(s.view(axe).pos),
            s.view(lion).pos.distance_squared(s.view(axe).pos),
            "Sven and Lion equidistant from Axe"
        );
        let sven_id = s.entity_of(luna, sven).unwrap();
        let lion_id = s.entity_of(luna, lion).unwrap();
        let mark = s.checkpoint();
        s.hero(luna).attack(axe);
        let find_first = |s: &bota_testkit::TestServer| {
            s.events_for(luna)
                .since(mark)
                .all()
                .find_map(|e| match e.kind {
                    EventKind::Damaged {
                        inflictor: Some(Inflictor::Ability(AbilityId::MOON_GLAIVE)),
                        target,
                        ..
                    } if target == sven_id || target == lion_id => Some(target),
                    _ => None,
                })
        };
        s.wait_until(secs(2.0), "first Moon Glaive bounce", |s| {
            find_first(s).is_some()
        });
        if find_first(&s) == Some(sven_id) {
            sven_picks += 1;
        } else {
            lion_picks += 1;
        }
    }
    assert!(
        sven_picks > 0 && lion_picks > 0,
        "ties must vary by seed: sven={sven_picks}, lion={lion_picks}"
    );
}
