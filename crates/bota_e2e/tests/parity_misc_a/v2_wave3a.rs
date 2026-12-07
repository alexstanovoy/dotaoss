//! Protocol-only causal E2E migrations of `parity_v2_wave3a` (19 tests, Dota 7.42a build 6997).

use bota_core::{NEUTRALS, NeutralAbility, NeutralKind, item_by_key, rules};
use bota_proto::{
    AbilityId, EffectId, EventKind, HeroId, Inflictor, ReplayRecord, ServerMsg, StatusFlags, Team,
    Vec2, WorldView,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};

#[test]
fn kobold_soldier_steal_weapon_travels_before_hitting_enemy() {
    let kind = NEUTRALS
        .iter()
        .find(|n| n.unit == "npc_dota_neutral_kobold_tunneler")
        .expect("Kobold Soldier")
        .kind;
    let (mut s, [lina, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST)
                .item("item_helm_of_the_dominator"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let kobold = s.spawn_demo_neutral_at(lina, kind, ARENA_WEST + Vec2::from_ints(90, 0));
    s.hero(lina)
        .use_item_on("item_helm_of_the_dominator", kobold)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.15));
    s.hero(axe).at(Vec2::from_ints(8520, 5000));
    let ability = NeutralAbility::StealWeaponCast.id();
    let axe_pos = s.view(axe).pos;
    let mark = s.checkpoint();
    s.unit(kobold).cast_on(ability, axe_pos);
    s.wait_until(secs(1.8), "Kobold Steal Weapon cast completed", |srv| {
        srv.events_for(lina).since(mark).all().any(|e| matches!(
            e.kind,
            EventKind::AbilityCast { caster, ability: got, .. } if caster == kobold.id() && got == ability
        ))
    });
    let immediate = s.view(axe).is_broken();
    s.wait_for_status(axe, StatusFlags::BROKEN, secs(1.0));
    assert!(!immediate, "Steal Weapon must travel before applying Break");
}

#[test]
fn chen_persuaded_fell_spirit_vex_waits_for_its_projectile_to_arrive() {
    let (mut s, [chen, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHEN)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::HOLY_PERSUASION, 1),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(8380, 5000)),
        ])
        .build();
    let creep = s.spawn_demo_neutral_at(
        chen,
        NeutralKind::FelBeast,
        ARENA_WEST + Vec2::from_ints(90, 0),
    );
    s.hero(chen)
        .cast_on(AbilityId::HOLY_PERSUASION, creep)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Fel Beast persuaded", |srv| {
        srv.unit_view(creep).team == Team::Radiant
    });
    s.unit(creep).stop();
    let vex = NeutralAbility::Vex.id();
    s.unit(creep)
        .cast_on(vex, sven)
        .until_cast_within(secs(1.0));
    let control = s.view(sven).statuses.bits & (StatusFlags::SILENCED | StatusFlags::DISARMED);
    assert_eq!(
        control, 0,
        "Vex cannot disable distant target on launch tick"
    );
}

#[test]
fn bloodslinger_flight_is_visible_to_both_teams_and_recorded_for_replay() {
    let item = item_by_key("item_bloodslinger").expect("Bloodslinger");
    let inflictor = Inflictor::Item(item);
    let (mut s, [chen, sven]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::CHEN).at(ARENA_WEST).item(item),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(8380, 5000)),
        ])
        .build();
    let target = s.view(sven).pos;
    let mark = s.checkpoint();
    s.hero(chen).use_item_on(item, target);
    s.advance(secs(0.27));
    s.events_for(chen)
        .since(mark)
        .item_uses()
        .item(item)
        .assert_any();
    assert!(!s.events_for(chen).since(mark).all().any(|e| matches!(
        e.kind,
        EventKind::Landed { inflictor: of, .. } if of == inflictor
    )));
    let has_shot = |v: &WorldView| v.projectiles.iter().any(|p| p.inflictor == Some(inflictor));
    let live = [has_shot(&s.view_of(chen)), has_shot(&s.view_of(sven))];
    let shot_t = s.game_time();
    s.advance(secs(0.85));
    assert!(s.events_for(sven).since(mark).all().any(|e| matches!(
        e.kind,
        EventKind::Landed { inflictor: of, at, .. } if of == inflictor && at == target
    )));
    let recorded = s
        .project_replay_views(Team::Radiant)
        .get(&shot_t)
        .is_some_and(has_shot);
    assert_eq!((live, recorded), ([true, true], true));
}

#[test]
fn drow_multishot_arrows_are_published_in_team_view_and_replay() {
    let (mut s, [drow, axe]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::DROW_RANGER)
                .at(ARENA_WEST)
                .learn(AbilityId::MULTISHOT, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(630, 0)),
        ])
        .build();
    let aim = s.view(axe).pos;
    let mark = s.checkpoint();
    s.hero(drow)
        .cast_on(AbilityId::MULTISHOT, aim)
        .until_effect(drow, EffectId::MULTISHOT_CHANNEL);
    s.advance(secs(0.1));
    let arrows = |v: &WorldView| {
        v.projectiles
            .iter()
            .filter(|m| m.inflictor == Some(Inflictor::Ability(AbilityId::MULTISHOT)))
            .count()
    };
    let live = arrows(&s.view_of(drow));
    s.advance(secs(2.0));
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::MULTISHOT)
        .assert_any();
    let recorded = s
        .replay_records()
        .iter()
        .filter_map(|rec| match rec {
            ReplayRecord::Msg(ServerMsg::Snapshot { view }) => Some(arrows(view)),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    assert!(live > 0 && recorded > 0, "live={live}, recorded={recorded}");
}

#[test]
fn earth_spirit_stone_remnant_position_is_published_to_its_owner() {
    let (mut s, [es, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::EARTH_SPIRIT).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let position = ARENA_WEST + Vec2::from_ints(400, 0);
    s.hero(es)
        .cast_on(AbilityId::STONE_CALLER, position)
        .until_cast_within(secs(1.0));
    s.wait_until(
        secs(1.0),
        "Stone Remnant published in owner snapshot",
        |srv| {
            srv.view_of(es)
                .units()
                .any(|u| u.team == Team::Radiant && u.pos == position)
        },
    );
}

#[test]
fn ember_fire_remnant_position_is_published_to_its_owner() {
    let (mut s, [ember, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::EMBER_SPIRIT)
                .at(ARENA_WEST)
                .learn(AbilityId::FIRE_REMNANT, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let position = ARENA_WEST + Vec2::from_ints(400, 0);
    s.hero(ember).cast_on(AbilityId::FIRE_REMNANT, position);
    s.wait_until(secs(3.0), "Fire Remnant published at destination", |srv| {
        srv.view_of(ember)
            .units()
            .any(|u| u.team == Team::Radiant && u.pos == position)
    });
}

#[test]
fn chronosphere_geometry_is_published_while_the_dome_freezes_units() {
    let (mut s, [fv, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::FACELESS_VOID)
                .at(ARENA_WEST)
                .learn(AbilityId::CHRONOSPHERE, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let center = s.view(axe).pos;
    s.hero(fv)
        .cast_on(AbilityId::CHRONOSPHERE, center)
        .until_effect(axe, EffectId::CHRONOSPHERE_FREEZE);
    let rad_view = s.view_of(fv);
    let radiant = rad_view
        .ground_zones
        .iter()
        .find(|z| z.ability == AbilityId::CHRONOSPHERE);
    let dire_view = s.view_of(axe);
    let dire = dire_view
        .ground_zones
        .iter()
        .find(|z| z.ability == AbilityId::CHRONOSPHERE);
    assert!(radiant.is_some_and(|z| z.center == center && z.remaining_ticks == 113));
    assert!(dire.is_some_and(|z| z.center == center && z.remaining_ticks == 0));
}

#[test]
fn kez_grappling_claw_waits_for_hook_impact_before_pulling() {
    let (mut s, [kez, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KEZ)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(800, 0)),
        ])
        .build();
    let start = s.view(kez).pos;
    s.hero(kez)
        .cast_on(AbilityId::GRAPPLING_CLAW, axe)
        .until_cast_within(secs(0.5));
    assert_eq!(s.view(kez).pos, start, "Kez stays put until hook impacts");
}

#[test]
fn medusa_gorgons_grasp_hits_an_enemy_only_once_across_volley_overlap() {
    let (mut s, [dusa, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEDUSA)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let target = s.view(axe).pos;
    let mark = s.checkpoint();
    s.hero(dusa)
        .cast_on(AbilityId::GORGON_GRASP, target)
        .until_cast_within(secs(1.0));
    s.advance(secs(1.7));
    let bursts: Vec<i32> = s
        .events_for(dusa)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::GORGON_GRASP)
        .amounts()
        .into_iter()
        .filter(|&a| a >= 35)
        .collect();
    assert_eq!(bursts.len(), 1, "only one burst per cast: {bursts:?}");
}

#[test]
fn harpoon_waits_for_projectile_impact_before_pulling_an_enemy() {
    let (mut s, [sven, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .item("item_harpoon"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(600, 0)),
        ])
        .build();
    let before = (s.view(sven).pos, s.view(axe).pos);
    s.hero(sven).use_item_on("item_harpoon", axe);
    s.advance(ms(68));
    let early = (s.view(sven).pos, s.view(axe).pos);
    s.advance(secs(0.8));
    assert!(
        s.view(sven).pos.distance_squared(s.view(axe).pos) < before.0.distance_squared(before.1)
    );
    assert_eq!(early, before);
}

#[test]
fn necrophos_death_seeker_lands_at_the_cast_position_of_a_moving_ally() {
    let (mut s, [necro, sven, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::NECROPHOS)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .shard()
                .refresh(),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(590, 0)),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(1200, 0)),
        ])
        .build();
    let cast_pos = s.view(sven).pos;
    let mark = s.checkpoint();
    s.hero(necro)
        .cast_on(AbilityId::DEATH_SEEKER, sven)
        .until_cast_within(secs(1.0));
    s.hero(sven).at(cast_pos + Vec2::from_ints(0, 480));
    s.advance(secs(2.2));
    let landed = s
        .events_for(necro)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Landed {
                at,
                inflictor: Inflictor::Ability(AbilityId::DEATH_SEEKER),
                ..
            } => Some(at),
            _ => None,
        })
        .expect("Death Seeker landed");
    assert!(landed.within(cast_pos, rules::units(80)));
}

#[test]
fn ice_shaman_incendiary_bomb_applies_burn_on_projectile_impact() {
    let (mut s, [sven, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .item("item_helm_of_the_overlord"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(620, 0)),
        ])
        .build();
    let shaman = s.spawn_demo_neutral_at(
        sven,
        NeutralKind::IceShaman,
        ARENA_WEST + Vec2::from_ints(100, 0),
    );
    s.hero(sven)
        .use_item_on("item_helm_of_the_overlord", shaman)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.15));
    assert_eq!(s.unit_view(shaman).team, Team::Radiant);
    s.hero(axe).set_pools(80, 100);
    let bomb = NeutralAbility::IcefireBomb.id();
    let has_burn = |srv: &TestServer| {
        srv.view(axe)
            .effects
            .iter()
            .any(|e| e.inflictor == Some(Inflictor::Ability(bomb)))
    };
    s.unit(shaman)
        .cast_on(bomb, axe)
        .until_cast_within(secs(1.0));
    let on_release = has_burn(&s);
    s.wait_until(secs(1.5), "Incendiary Bomb lands", has_burn);
    assert!(!on_release, "Incendiary Bomb waits for projectile travel");
}

#[test]
fn riki_smoke_screen_publishes_its_visible_zone_with_a_private_timer() {
    let (mut s, [riki, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::RIKI)
                .at(ARENA_WEST)
                .learn(AbilityId::SMOKE_SCREEN, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let center = ARENA_WEST + Vec2::from_ints(200, 0);
    s.hero(riki)
        .cast_on(AbilityId::SMOKE_SCREEN, center)
        .until_effect(axe, EffectId::RIKI_SMOKE_SCREEN);
    let zone = |v: &WorldView| {
        v.ground_zones
            .iter()
            .find(|z| z.ability == AbilityId::SMOKE_SCREEN && z.center == center && z.radius == 400)
            .map(|z| z.remaining_ticks)
    };
    assert_eq!(zone(&s.view_of(riki)), Some(135));
    assert_eq!(zone(&s.view_of(axe)), Some(0));
}

#[test]
fn travelling_spell_projectiles_are_published_in_snapshots_and_replay() {
    for (hero, ability) in [
        (HeroId::PUCK, AbilityId::ILLUSORY_ORB),
        (HeroId::RATTLETRAP, AbilityId::ROCKET_FLARE),
        (HeroId::QUEEN_OF_PAIN, AbilityId::SONIC_WAVE),
    ] {
        let (mut s, [caster, axe]) = TestServer::builder()
            .arena_defaults()
            .with_replay_parity()
            .seats([
                SeatSpec::radiant(hero).at(ARENA_WEST).learn(ability, 1),
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(650, 0)),
            ])
            .build();
        let aim = s.view(axe).pos;
        let mark = s.checkpoint();
        if hero == HeroId::PUCK {
            let caster_pos = s.view(caster).pos;
            s.hero(caster)
                .cast_vector(ability, aim, aim + (aim - caster_pos));
        } else {
            s.hero(caster).cast_on(ability, aim);
        }
        let in_flight = |v: &WorldView| {
            v.projectiles
                .iter()
                .any(|p| p.inflictor == Some(Inflictor::Ability(ability)))
        };
        let mut live = in_flight(&s.view_of(caster));
        for _ in 0..60 {
            s.advance(ms(34));
            live |= in_flight(&s.view_of(caster));
        }
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by_ability(ability)
            .assert_any();
        let team_replay = s
            .project_replay_views(Team::Radiant)
            .values()
            .any(in_flight);
        let full_replay = s.replay_records().iter().any(
            |rec| matches!(rec, ReplayRecord::Msg(ServerMsg::Snapshot { view }) if in_flight(view)),
        );
        assert!(
            live && full_replay && team_replay,
            "{ability:?}: live={live}, full={full_replay}, team={team_replay}"
        );
    }
}

#[test]
fn frog_spike_damage_arrives_after_the_activation_tick() {
    for (kind, spell) in [
        (NeutralKind::Froglet, NeutralAbility::ArmOfTheDeep),
        (NeutralKind::GrownFrog, NeutralAbility::TendrilsOfTheDeep),
    ] {
        let (mut s, [axe, pudge]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(ARENA_WEST + Vec2::from_ints(360, 0))
                    .item("item_helm_of_the_dominator"),
            ])
            .build();
        let frog_pos = ARENA_WEST + Vec2::from_ints(230, 0);
        let frog = s.spawn_demo_neutral_at(pudge, kind, frog_pos);
        s.hero(pudge)
            .use_item_on("item_helm_of_the_dominator", frog)
            .until_cast_within(secs(1.0));
        s.wait_until(secs(1.0), "frog dominated by Dire", |srv| {
            srv.try_controlled_unit(pudge, |u| {
                u.neutral_creep == Some(kind.id()) && u.team == Team::Dire
            })
            .is_some()
        });
        let dom_frog = s.controlled_unit(pudge, |u| {
            u.neutral_creep == Some(kind.id()) && u.team == Team::Dire
        });
        s.unit(dom_frog).at(frog_pos);
        let ability = spell.id();
        let axe_pos = s.view(axe).pos;
        let mark = s.checkpoint();
        s.unit(dom_frog)
            .cast_on(ability, axe_pos)
            .until_cast_within(secs(1.5));
        s.wait_until(secs(2.0), "frog spike hits Axe", |srv| {
            srv.events_for(axe)
                .since(mark)
                .damaged(axe)
                .by_ability(ability)
                .any()
        });
        let cast_t = s
            .events_for(axe)
            .since(mark)
            .casts()
            .ability(ability)
            .first_time()
            .unwrap();
        let hit_t = s
            .events_for(axe)
            .since(mark)
            .damaged(axe)
            .by_ability(ability)
            .first_time()
            .unwrap();
        assert!(
            hit_t > cast_t,
            "{kind:?} spike hit ({hit_t:?}) must follow cast ({cast_t:?})"
        );
    }
}

#[test]
fn ancient_frog_congregation_of_the_deep_fires_traveling_projectiles() {
    let (mut s, [axe, lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(0, 350))
                .item("item_helm_of_the_overlord"),
            SeatSpec::dire(HeroId::LINA).at(ARENA_WEST + Vec2::from_ints(270, 0)),
        ])
        .build();
    let frog = s.spawn_demo_neutral_at(axe, NeutralKind::AncientFrog, ARENA_WEST);
    s.hero(axe).face_toward(ARENA_WEST);
    s.hero(axe)
        .use_item_on("item_helm_of_the_overlord", frog)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.15));
    s.hero(lina).set_pools(100, 100);
    let ability = NeutralAbility::CongregationsOfTheDeep.id();
    assert_eq!(s.unit_view(frog).ability_level(ability), Some(2));
    let hp_before = s.view(lina).hp;
    let mark = s.checkpoint();
    s.unit(frog).cast(ability).until_cast_within(secs(1.0));
    assert_eq!(s.view(lina).hp, hp_before);
    assert!(!s.view(lina).is_stunned());
    s.wait_until(secs(1.0), "Congregation projectile hits Lina", |srv| {
        srv.events_for(lina)
            .since(mark)
            .damaged(lina)
            .by_ability(ability)
            .any()
    });
    assert_eq!(
        s.events_for(lina)
            .since(mark)
            .damaged(lina)
            .by_ability(ability)
            .amounts(),
        vec![197]
    );
}

#[test]
fn dominated_snowball_shot_first_hits_after_its_cast_event() {
    for kind in [NeutralKind::WarpineRaider, NeutralKind::OdobenusFrostmage] {
        let (mut s, [chen, axe]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::CHEN)
                    .at(ARENA_WEST)
                    .item("item_helm_of_the_overlord"),
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(580, 0)),
            ])
            .build();
        let mage = s.spawn_demo_neutral_at(chen, kind, ARENA_WEST + Vec2::from_ints(80, 0));
        s.hero(chen)
            .use_item_on("item_helm_of_the_overlord", mage)
            .until_cast_within(secs(1.0));
        s.advance(secs(0.2));
        let snowball = NeutralAbility::SnowballShot.id();
        let mark = s.checkpoint();
        s.unit(mage).cast_on(snowball, axe).until_damage_on(axe);
        let cast_t = s
            .events_for(chen)
            .since(mark)
            .casts()
            .ability(snowball)
            .first_time()
            .unwrap();
        let hit_t = s
            .events_for(chen)
            .since(mark)
            .damaged(axe)
            .by_ability(snowball)
            .first_time()
            .unwrap();
        assert!(
            hit_t > cast_t,
            "{kind:?} Snowball Shot must travel before hitting"
        );
    }
}

#[test]
fn death_ward_can_be_ordered_to_attack_a_specific_enemy_hero() {
    let (mut s, [wd, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WITCH_DOCTOR)
                .at(ARENA_WEST)
                .level(19)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(8400, 5000)),
        ])
        .build();
    let before: Vec<_> = s.view_of(wd).units().map(|u| u.id).collect();
    let m1 = s.checkpoint();
    s.hero(wd).cast_on(AbilityId::DEATH_WARD, ARENA_WEST);
    s.advance(secs(1.0));
    s.events_for(wd)
        .since(m1)
        .damaged(axe)
        .by_ability(AbilityId::DEATH_WARD)
        .assert_any();
    let ward = s.controlled_unit(wd, |u| u.team == Team::Radiant && !before.contains(&u.id));
    let m2 = s.checkpoint();
    s.unit(ward).attack(sven);
    s.advance(secs(1.4));
    s.events_for(wd)
        .since(m2)
        .damaged(sven)
        .by_ability(AbilityId::DEATH_WARD)
        .assert_any();
}
