//! The owner knows a point it aimed at, even when its sight does not reach it.

use bota_proto::{EventKind, ItemId, ItemSlot, Order, Target, Team, Vec2};

use crate::game::World;

use super::support::*;

#[test]
fn a_nonmoving_point_use_tells_its_owner_the_destination_in_fog() {
    for side in [Team::Radiant, Team::Dire] {
        let mut world = World::new();
        let from = Vec2::from_ints(1000, 1000);
        let at = Vec2::from_ints(1900, 1000);
        let hero = seat_hero(&mut world, 0, side, from);
        hand_item(&mut world, hero, ItemId::BLOOD_GRENADE, 1);
        world.settle();
        assert!(
            !world.can_see_point(side, at),
            "the aim is beyond night vision"
        );
        let mut events = advance_validated(
            &mut world,
            None,
            Order::Use {
                slot: ItemSlot(0),
                target: Target::Pos(at),
            },
        );
        for _ in 0..90 {
            if events.iter().any(|event| {
                matches!(
                    event.kind(),
                    EventKind::ItemUsed {
                        item: ItemId::BLOOD_GRENADE,
                        ..
                    }
                )
            }) {
                break;
            }
            events.extend(world.step());
        }
        assert_eq!(
            world.pos(hero),
            Some(from),
            "throwing does not move the caster"
        );
        assert!(!world.can_see_point(side, at));
        let told = crate::game::perspective::visible_events(&events, Some(side));
        let destination = told
            .iter()
            .find_map(|event| match event {
                EventKind::ItemUsed {
                    item: ItemId::BLOOD_GRENADE,
                    at,
                    ..
                } => Some(*at),
                _ => None,
            })
            .expect("one's own use was told");
        assert_eq!(destination, Some(at), "the owner knows its own aimed point");
    }
}

#[cfg(feature = "server")]
#[test]
fn invisible_item_recipients_are_redacted_in_live_views_and_finished_replays() {
    use std::fs::File;
    use std::io::Read;

    use bota_proto::{FrameReader, HeroId, ReplayRecord, ServerMsg};
    use bota_replay::{project::TeamProjector, reader::UnpackedReplay, writer::ReplayWriter};

    let mut cfg = config_on(bota_core::DOTA_ID);
    cfg.cheats = true;
    cfg.picks = picks(&[Team::Radiant, Team::Radiant, Team::Dire]);
    for (pick, hero) in cfg
        .picks
        .iter_mut()
        .zip([HeroId::LION, HeroId::AXE, HeroId::SVEN])
    {
        pick.hero = hero;
    }
    let mut game = LocalDriver::<3>::new(&cfg, true, false);
    let cheat =
        |game: &mut LocalDriver<3>, seat, cheat| game.give(seat, None, Order::Cheat { cheat });
    cheat(&mut game, 0, bota_proto::Cheat::CreepSpawning { on: false });
    for (seat, offset) in [0, 200, 350].into_iter().enumerate() {
        cheat(
            &mut game,
            seat,
            bota_proto::Cheat::Teleport {
                at: Vec2::from_ints(8000 + offset, 5000),
            },
        );
    }
    let slot = |game: &LocalDriver<3>, seat: usize, item| {
        let unit = game.local.hero_of(seat).expect("hero");
        let id = game.local.handle_of(seat, unit).expect("own hero handle");
        let bag = &game.view(seat).unit(id).expect("own hero view").items;
        ItemSlot(
            bag.iter()
                .position(|slot| slot.is_some_and(|held| held.id == item))
                .expect("item") as u8,
        )
    };
    for (seat, item) in [
        (1, ItemId::SHADOW_BLADE),
        (0, ItemId::MANGO),
        (0, ItemId::FORCE_STAFF),
    ] {
        cheat(&mut game, seat, bota_proto::Cheat::Item { item });
    }
    let blade = slot(&game, 1, ItemId::SHADOW_BLADE);
    game.give(
        1,
        None,
        Order::Use {
            slot: blade,
            target: Target::None,
        },
    );
    game.run(24);
    assert!(
        game.view(2)
            .units
            .iter()
            .any(|u| u.hero == Some(HeroId::LION))
    );
    assert!(
        !game
            .view(2)
            .units
            .iter()
            .any(|u| u.hero == Some(HeroId::AXE))
    );
    cheat(
        &mut game,
        1,
        bota_proto::Cheat::SetPools {
            health: 100,
            mana: 25,
        },
    );
    let axe = game.local.hero_of(1).expect("recipient");
    let target = Target::Unit(game.local.handle_of(0, axe).expect("allied recipient"));

    let uses = |events: &[EventKind]| {
        events
            .iter()
            .filter_map(|event| match *event {
                EventKind::ItemUsed {
                    item, target, at, ..
                } if matches!(item, ItemId::MANGO | ItemId::FORCE_STAFF) => {
                    Some((item, target, at))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let expected = [
        (ItemId::MANGO, None, None),
        (ItemId::FORCE_STAFF, None, None),
    ];
    let mut live = Vec::new();
    for item in [ItemId::MANGO, ItemId::FORCE_STAFF] {
        let slot = slot(&game, 0, item);
        game.give(0, None, Order::Use { slot, target });
        for _ in 0..20 {
            live.extend(uses(&game.events[2]));
            game.run(1);
        }
    }
    assert_eq!(live, expected);

    let directory =
        std::env::temp_dir().join(format!("bota-item-recipient-{}", std::process::id()));
    std::fs::create_dir(&directory).expect("private replay directory");
    let path = directory.join("match.brp");
    let mut writer = ReplayWriter::create(&path, None).expect("create replay");
    writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
        info: cfg.info(),
    }));
    for record in game.local.take_records() {
        writer.record(&record);
    }
    assert!(!writer.finish(), "finished replay");
    let mut bytes = Vec::new();
    UnpackedReplay::new(File::open(&path).expect("open replay"))
        .read_to_end(&mut bytes)
        .expect("read compressed replay");
    std::fs::remove_file(&path).expect("remove replay");
    std::fs::remove_dir(&directory).expect("remove replay directory");

    let mut reader = FrameReader::new();
    reader.push(&bytes);
    let mut projector = TeamProjector::new(Team::Dire);
    let mut replay = Vec::new();
    while let Some(record) = reader
        .next_message::<ReplayRecord>()
        .expect("decode replay record")
    {
        if let Some(ServerMsg::Events { events, .. }) = projector.project_record(&record) {
            replay.extend(uses(&events));
        }
    }
    assert_eq!(replay, expected);
}

#[test]
fn invisible_hero_using_item_on_enemy_lit_ground_does_not_leak_item_used() {
    let mut world = World::new();
    let hidden_pos = Vec2::from_ints(1300, 1000);
    seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(1000, 1000));
    let invisible = seat_hero(&mut world, 1, Team::Dire, hidden_pos);
    hand_item(&mut world, invisible, ItemId::BLOOD_GRENADE, 1);
    world.put_modifier(
        invisible,
        crate::game::Modifier::new(
            bota_core::ModifierKind::RuneInvisibility,
            None,
            None,
            Some(600),
        ),
    );
    for held in &mut world.modifiers.get_mut(invisible).expect("mods").0 {
        if held.kind == bota_core::ModifierKind::RuneInvisibility {
            held.ticks_left = Some(600 - bota_core::INVISIBILITY_FADE_TICKS);
        }
    }
    world.settle();
    assert!(world.can_see_point(Team::Radiant, hidden_pos));
    assert!(!world.sees_now(Team::Radiant, invisible));

    let order = Order::Use {
        slot: ItemSlot(0),
        target: Target::Pos(Vec2::from_ints(1500, 1000)),
    };
    assert_eq!(
        world.validate_order(bota_proto::SlotId(1), None, &order),
        Ok(())
    );
    let mut events = world.advance_trusted(&[crate::game::Command {
        slot: bota_proto::SlotId(1),
        unit: None,
        queue: false,
        seq: 0,
        order,
    }]);
    let is_grenade = |e: &EventKind| {
        matches!(
            e,
            EventKind::ItemUsed {
                item: ItemId::BLOOD_GRENADE,
                ..
            }
        )
    };
    for _ in 0..30 {
        if events.iter().any(|e| is_grenade(&e.kind())) {
            break;
        }
        events.extend(world.step());
    }
    let dire_told = crate::game::perspective::visible_events(&events, Some(Team::Dire));
    assert!(
        dire_told.iter().any(is_grenade),
        "owner side receives ItemUsed"
    );
    let radiant_told = crate::game::perspective::visible_events(&events, Some(Team::Radiant));
    assert!(
        !radiant_told
            .iter()
            .any(|e| matches!(e, EventKind::ItemUsed { .. })),
        "enemy without unit sight must never receive ItemUsed: {radiant_told:?}"
    );
}

#[test]
fn active_gem_scan_credits_its_caster_only_for_wards_inside_the_scan() {
    use crate::game::ItemStack;
    for (active_scan, inside) in [(true, true), (true, false), (false, true)] {
        let mut world = World::new();
        let at = Vec2::from_ints(5000, 5000);
        let owner = seat_hero(&mut world, 0, Team::Radiant, at + Vec2::from_ints(800, 0));
        let killer = seat_hero(&mut world, 1, Team::Radiant, at + Vec2::from_ints(100, 0));
        let observer = world.spawn_unit(&bota_core::OBSERVER_WARD, Team::Dire, at);
        world.settle();
        if active_scan {
            let center = if inside {
                at
            } else {
                at + Vec2::from_ints(0, 500)
            };
            assert!(world.use_gem_scan(owner, Target::Pos(center), 350, 90, 1200));
        } else {
            world.lay_loot(
                ItemStack::bought(ItemId::GEM_OF_TRUE_SIGHT, bota_proto::SlotId(0), 0).unwrap(),
                at,
            );
        }
        let before = [0, 1].map(|seat| world.seats[seat].gold);
        world.kill_by_hp_removal(killer, observer);
        let gained = [0, 1].map(|seat| world.seats[seat].gold - before[seat]);
        let receiver = usize::from(!(active_scan && inside));
        assert_eq!(
            gained[receiver], 100,
            "scanner or fallback killer receives the deward bounty (BountyGoldMin/Max 100)"
        );
        assert_eq!(gained[1 - receiver], 0);
    }
}

#[test]
fn queued_unit_casts_do_not_track_fogged_enemies() {
    use bota_proto::{AbilitySlot, HeroId, SlotId};

    let orchid = bota_core::item_by_key("item_orchid").expect("item_orchid");
    for is_item in [false, true] {
        let mut world = World::new();
        let origin = Vec2::from_ints(5000, 5000);
        let seen_pos = origin + Vec2::from_ints(700, 0);
        let hidden_pos = origin + Vec2::from_ints(700, 1200);
        let caster = seated_hero(&mut world, origin, HeroId::SVEN);
        let foe = world.spawn_hero(Team::Dire, seen_pos, SlotId(1), HeroId::PUDGE);
        if is_item {
            hand_item(&mut world, caster, orchid, 0);
        } else if let Some(book) = world.abilities.get_mut(caster) {
            book.slots[0].level = 1;
        }
        if let Some(pool) = world.mana.get_mut(caster) {
            pool.mana = bota_proto::Fixed::from_int(500);
        }
        world.settle();
        assert!(world.can_see(Team::Radiant, foe));

        let order = if is_item {
            Order::Use {
                slot: ItemSlot(0),
                target: Target::Unit(crate::game::wire_id(foe)),
            }
        } else {
            Order::Cast {
                slot: AbilitySlot(0),
                target: Target::Unit(crate::game::wire_id(foe)),
            }
        };
        advance_validated(&mut world, None, order);
        world.transform.get_mut(foe).expect("foe").pos = hidden_pos;
        world.refresh_sight();
        assert!(!world.can_see(Team::Radiant, foe));
        for _ in 0..10 {
            world.step();
        }
        let pos = world.pos(caster).expect("caster");
        assert_eq!(
            pos.y, origin.y,
            "caster must not turn north toward hidden foe (is_item={is_item}, pos={pos:?})"
        );
    }
}

#[test]
fn queued_unit_casts_cancel_when_target_turns_invisible_or_smoked() {
    use bota_proto::{AbilitySlot, HeroId, SlotId};

    for (hidden_kind, offset) in [
        (bota_core::ModifierKind::RuneInvisibility, 700),
        (
            bota_core::ModifierKind::SmokeOfDeceit {
                move_pct: 15,
                break_radius: 1025,
            },
            1150,
        ),
    ] {
        let mut world = World::new();
        let origin = Vec2::from_ints(5000, 5000);
        let caster = seated_hero(&mut world, origin, HeroId::SVEN);
        let foe = world.spawn_hero(
            Team::Dire,
            origin + Vec2::from_ints(offset, 0),
            SlotId(1),
            HeroId::PUDGE,
        );
        if offset > 800 {
            world.spawn_unit(
                &bota_core::OBSERVER_WARD,
                Team::Radiant,
                origin + Vec2::from_ints(offset - 100, 0),
            );
        }
        if let Some(book) = world.abilities.get_mut(caster) {
            book.slots[0].level = 1;
        }
        world.settle();
        advance_validated(
            &mut world,
            None,
            Order::Cast {
                slot: AbilitySlot(0),
                target: Target::Unit(crate::game::wire_id(foe)),
            },
        );
        world.put_modifier(
            foe,
            crate::game::Modifier::new(hidden_kind, None, None, Some(300)),
        );
        if let Some(mods) = world.modifiers.get_mut(foe) {
            for held in &mut mods.0 {
                if held.kind == bota_core::ModifierKind::RuneInvisibility {
                    held.ticks_left = Some(300 - bota_core::INVISIBILITY_FADE_TICKS);
                }
            }
        }
        world.refresh_stats();
        world.refresh_sight();
        world.step();
        assert!(
            world.pending_cast(caster).is_none(),
            "hidden or smoked target must cancel queued unit cast immediately"
        );
    }
}

#[test]
fn marked_target_vision_suppresses_when_unrevealable_and_survives_source_despawn() {
    use bota_core::ModifierKind;
    use bota_proto::{HeroId, SlotId};

    let mut world = World::new();
    let far_radiant = Vec2::from_ints(1000, 1000);
    let target_pos = Vec2::from_ints(9000, 9000);
    let probe = target_pos + Vec2::from_ints(550, 0);
    let source = world.spawn_hero(Team::Radiant, far_radiant, SlotId(0), HeroId::BOUNTY_HUNTER);
    let target = world.spawn_hero(Team::Dire, target_pos, SlotId(1), HeroId::SVEN);
    let bystander = world.spawn_unit(&bota_core::MELEE_CREEP, Team::Neutral, probe);
    let mark = ModifierKind::Track {
        damage_amp_pct: 0,
        full_vision: true,
    };
    world.put_modifier(
        target,
        crate::game::Modifier::new(mark, Some(source), None, Some(300)),
    );
    world.settle();
    assert!(
        world.can_see(Team::Radiant, bystander),
        "the Track talent grants vision beyond the base 400 radius"
    );

    // Shadow Dance (true_sight_immune) suppresses Track's flying vision circle.
    world.put_modifier(
        target,
        crate::game::Modifier::new(
            ModifierKind::ShadowDance { bonus_as: 0 },
            Some(target),
            None,
            Some(60),
        ),
    );
    world.settle();
    assert!(
        !world.can_see(Team::Radiant, bystander),
        "true_sight_immune must suppress Track flying vision circle"
    );
    world.remove_modifiers_where(target, crate::game::RemovalReason::Expired, |m| {
        matches!(m.kind, ModifierKind::ShadowDance { .. })
    });
    // Out-of-world banish also suppresses Track's flying vision circle.
    world.put_modifier(
        target,
        crate::game::Modifier::new(ModifierKind::MantaPhase, Some(target), None, Some(60)),
    );
    world.settle();
    assert!(
        !world.can_see(Team::Radiant, bystander),
        "out_of_world banish must suppress Track flying vision circle"
    );
    world.remove_modifiers_where(target, crate::game::RemovalReason::Expired, |m| {
        matches!(m.kind, ModifierKind::MantaPhase)
    });

    // Despawning the mark source still keeps the mark's flying vision for the opposing side.
    world.despawn(source);
    world.settle();
    assert!(
        world.can_see(Team::Radiant, bystander),
        "the Track talent must keep granting its full vision after the source despawns"
    );

    let replacement = world.spawn_hero(Team::Dire, far_radiant, SlotId(2), HeroId::SVEN);
    assert_eq!(
        replacement.index(),
        source.index(),
        "the caster slot was reused"
    );
    assert_ne!(
        replacement, source,
        "the new occupant has a different generation"
    );
    world.settle();
    assert!(
        world.can_see(Team::Radiant, bystander),
        "the Track vision must stay with the original caster's side after slot reuse"
    );
}

#[test]
fn gem_scan_eviction_and_ward_bound_credit_only_active_scanners() {
    let mut world = World::new();
    let at = Vec2::from_ints(5000, 5000);
    let first = seat_hero(&mut world, 0, Team::Radiant, at + Vec2::from_ints(900, 0));
    let killer = seat_hero(&mut world, 1, Team::Radiant, at + Vec2::from_ints(100, 0));
    let ward_edge = at + Vec2::from_ints(356, 0);
    let observer = world.spawn_unit(&bota_core::OBSERVER_WARD, Team::Dire, ward_edge);
    world.settle();

    // Ward at 356u (inside 350 + 8u ward bound) credits active Gem scanner.
    assert!(world.use_gem_scan(first, Target::Pos(at), 350, 90, 1200));
    let first_gold = world.seats[0].gold;
    world.kill_by_hp_removal(killer, observer);
    assert_eq!(
        world.seats[0].gold - first_gold,
        100,
        "ward within true_sight_radius + 8u ward bound credits scanner the 100 gold bounty"
    );

    // Evicting the first scan via FowViewer cap removes its scan attribution.
    let observer2 = world.spawn_unit(&bota_core::OBSERVER_WARD, Team::Dire, at);
    world.settle();
    for i in 0..crate::game::MAX_FOW_VIEWERS {
        let far = Vec2::from_ints(1500 + (i as i32) * 20, 1500);
        world.add_fow_viewer(Team::Radiant, far, 200, 90);
    }
    let before = [world.seats[0].gold, world.seats[1].gold];
    world.kill_by_hp_removal(killer, observer2);
    assert_eq!(
        world.seats[0].gold, before[0],
        "evicted scanner gets no credit"
    );
    assert_eq!(
        world.seats[1].gold - before[1],
        100,
        "killer receives the 100 gold fallback bounty"
    );
}

fn spawn_test_bolt(
    world: &mut World,
    owner: crate::game::Entity,
    target: crate::game::Entity,
    ability: bota_proto::AbilityId,
    speed: i32,
) {
    let from = world.pos(owner).expect("owner");
    let to = world.pos(target).expect("target");
    let payload = if ability == bota_proto::AbilityId::ASSASSINATE {
        crate::game::TrackingPayload::Assassinate {
            bonus_damage: 100,
            attack_damage: 50,
            stun_ticks: 0,
            damage_amp_bp: bota_core::rules::NOMINAL_BP,
            physical_amp_bp: bota_core::rules::NOMINAL_BP,
            source_team: Team::Radiant,
        }
    } else {
        crate::game::TrackingPayload::SpellHit {
            ability,
            damage: 100,
            damage_kind: bota_proto::DamageKind::Magical,
            damage_amp_bp: bota_core::rules::NOMINAL_BP,
            stun_ticks: 0,
            modifier: None,
            modifier_ticks: 0,
            aoe_radius: 0,
            pierces_bkb: false,
            blockable: true,
            reflected: false,
            source_team: Team::Radiant,
            lance_summon: None,
        }
    };
    world.spawn_tracking_projectile(
        from,
        Team::Radiant,
        crate::game::TrackingProjectile {
            owner,
            target,
            last_pos: to,
            speed,
            disjointable: true,
            payload,
        },
    );
}

fn apply_faded_invis(world: &mut World, unit: crate::game::Entity) {
    use bota_core::ModifierKind;
    world.put_modifier(
        unit,
        crate::game::Modifier::new(ModifierKind::RuneInvisibility, Some(unit), None, Some(300)),
    );
    for held in &mut world.modifiers.get_mut(unit).expect("mods").0 {
        if held.kind == ModifierKind::RuneInvisibility {
            held.ticks_left = Some(300 - bota_core::INVISIBILITY_FADE_TICKS);
        }
    }
}

#[test]
fn invisibility_entry_disjoints_projectiles_per_team_and_exempts_assassinate() {
    use bota_proto::{AbilityId, HeroId, Inflictor, SlotId};

    let has = |world: &World, ab| {
        world.entities.iter().any(|e| {
            world
                .tracking
                .get(e)
                .is_some_and(|p| p.payload.inflictor() == Inflictor::Ability(ab))
        })
    };
    for detected in [false, true] {
        let mut world = World::new();
        let origin = Vec2::from_ints(5000, 5000);
        let caster = world.spawn_hero(Team::Radiant, origin, SlotId(0), HeroId::SVEN);
        let puck = world.spawn_hero(
            Team::Dire,
            origin + Vec2::from_ints(600, 0),
            SlotId(1),
            HeroId::PUCK,
        );
        if detected {
            world.spawn_unit(
                &bota_core::SENTRY_WARD,
                Team::Radiant,
                origin + Vec2::from_ints(500, 0),
            );
        }
        world.settle();
        world.health.get_mut(puck).expect("hp").hp = bota_proto::Fixed::from_int(200);
        spawn_test_bolt(&mut world, caster, puck, AbilityId::STORM_BOLT, 1000);
        spawn_test_bolt(&mut world, caster, puck, AbilityId::ASSASSINATE, 2500);
        let hp_before = world.health.get(puck).expect("hp").hp;

        apply_faded_invis(&mut world, puck);
        world.step();

        assert_eq!(has(&world, AbilityId::STORM_BOLT), detected);
        assert!(has(&world, AbilityId::ASSASSINATE));
        if !detected {
            assert!(
                world.health.get(puck).expect("hp").hp
                    > hp_before + bota_proto::Fixed::from_int(30)
            );
            world.disjoint(puck);
            assert!(!has(&world, AbilityId::ASSASSINATE));
        }
    }
}

#[test]
fn queued_assassinate_does_not_start_windup_or_reveal_target_lost_to_fog() {
    use bota_proto::{Angle, EffectId, HeroId, SlotId};

    let mut world = World::new();
    let origin = Vec2::from_ints(5000, 5000);
    let visible_pos = origin + Vec2::from_ints(700, 0);
    let fog_pos = origin + Vec2::from_ints(2200, 0);
    let sniper = seated_hero(&mut world, origin, HeroId::SNIPER);
    let foe = world.spawn_hero(Team::Dire, visible_pos, SlotId(1), HeroId::PUDGE);
    world.transform.get_mut(sniper).expect("sniper").facing = Angle { brads: 32768 };
    if let Some(book) = world.abilities.get_mut(sniper) {
        book.slots[4].level = 3;
    }
    if let Some(pool) = world.mana.get_mut(sniper) {
        pool.mana = bota_proto::Fixed::from_int(500);
    }
    world.settle();
    assert!(world.can_see(Team::Radiant, foe));

    // Queue Assassinate while visible (Sniper must turn first), then move foe into fog in range.
    let assassinate = super::hero_harness::button_of_book_slot(&world, 0, 4);
    advance_validated(
        &mut world,
        None,
        Order::Cast {
            slot: assassinate,
            target: Target::Unit(crate::game::wire_id(foe)),
        },
    );
    world.transform.get_mut(foe).expect("foe").pos = fog_pos;
    world.refresh_sight();
    for _ in 0..10 {
        world.step();
    }
    assert!(
        !world.has_effect(foe, EffectId::ASSASSINATE_TARGET),
        "queued Assassinate must not apply crosshair mark to a target lost to fog"
    );
    assert!(
        !world.shows(Team::Radiant, foe),
        "queued Assassinate must not reveal a fogged enemy"
    );
}

#[test]
fn visible_assassinate_windup_keeps_revealing_target_moving_into_fog() {
    use bota_proto::{EffectId, HeroId, SlotId};

    let mut world = World::new();
    let origin = Vec2::from_ints(5000, 5000);
    let visible_pos = origin + Vec2::from_ints(700, 0);
    let fog_pos = origin + Vec2::from_ints(2400, 0);
    let sniper = seated_hero(&mut world, origin, HeroId::SNIPER);
    let foe = world.spawn_hero(Team::Dire, visible_pos, SlotId(1), HeroId::PUDGE);
    if let Some(book) = world.abilities.get_mut(sniper) {
        book.slots[4].level = 3;
    }
    if let Some(pool) = world.mana.get_mut(sniper) {
        pool.mana = bota_proto::Fixed::from_int(500);
    }
    world.settle();
    let assassinate = super::hero_harness::button_of_book_slot(&world, 0, 4);
    advance_validated(
        &mut world,
        None,
        Order::Cast {
            slot: assassinate,
            target: Target::Unit(crate::game::wire_id(foe)),
        },
    );
    for _ in 0..5 {
        world.step();
    }
    assert!(
        world.has_effect(foe, EffectId::ASSASSINATE_TARGET),
        "visible Assassinate must legally enter windup and apply crosshair"
    );
    world.transform.get_mut(foe).expect("foe").pos = fog_pos;
    world.step();
    assert!(
        world.shows(Team::Radiant, foe),
        "legally started Assassinate windup must keep revealing target moving out of vision"
    );
}

#[test]
fn hidden_and_pathing_transition_history_moves_the_world_fingerprint() {
    use bota_proto::{AbilityId, HeroId, SlotId};

    let mut world = World::new();
    let origin = Vec2::from_ints(5000, 5000);
    let caster = world.spawn_hero(Team::Radiant, origin, SlotId(0), HeroId::SVEN);
    let puck = world.spawn_hero(
        Team::Dire,
        origin + Vec2::from_ints(600, 0),
        SlotId(1),
        HeroId::PUCK,
    );
    world.settle();
    spawn_test_bolt(&mut world, caster, puck, AbilityId::STORM_BOLT, 1000);
    apply_faded_invis(&mut world, puck);

    let mut cloned = world.clone();
    assert_eq!(world.hash(), cloned.hash());
    cloned.item_wave_c.hidden_entities.push(puck);
    assert_ne!(
        world.hash(),
        cloned.hash(),
        "hidden transition history must be part of the world fingerprint"
    );
    cloned.item_wave_c.hidden_entities.clear();
    cloned
        .item_wave_c
        .pathing_caps
        .push(crate::game::PathingCapState {
            entity: puck,
            caps: 1,
            tree_radius: 0,
            last_valid: None,
        });
    assert_ne!(
        world.hash(),
        cloned.hash(),
        "pathing capability history must be part of the world fingerprint"
    );
}

#[test]
fn corrosive_haze_on_neutral_creep_retains_radiant_sight_after_source_despawn() {
    use bota_core::{ModFlags, ModifierKind, StatDelta};
    use bota_proto::{EffectId, HeroId, SlotId};

    let mut world = World::new();
    let far_radiant = Vec2::from_ints(1000, 1000);
    let creep_pos = Vec2::from_ints(9000, 9000);
    let probe_pos = creep_pos + Vec2::from_ints(150, 0);
    let slardar = world.spawn_hero(Team::Radiant, far_radiant, SlotId(0), HeroId::SLARDAR);
    let neutral = world.spawn_unit(&bota_core::MELEE_CREEP, Team::Neutral, creep_pos);
    let bystander = world.spawn_unit(&bota_core::MELEE_CREEP, Team::Neutral, probe_pos);
    let haze = ModifierKind::StatMod {
        effect: EffectId::SLARDAR_AMPLIFY_DAMAGE,
        stackable: false,
        delta: StatDelta::ZERO,
        flags: ModFlags::NONE,
    };
    world.put_modifier(
        neutral,
        crate::game::Modifier::new(haze, Some(slardar), None, Some(300)),
    );
    world.settle();
    assert!(world.can_see(Team::Radiant, bystander));
    assert!(!world.can_see(Team::Dire, bystander));

    world.despawn(slardar);
    world.settle();
    assert!(
        world.can_see(Team::Radiant, bystander),
        "Neutral creep marked by Radiant must retain Radiant flying vision after source despawn"
    );
    assert!(
        !world.can_see(Team::Dire, bystander),
        "mark reveal must stay attributed only to the granting side"
    );
}

#[test]
fn pending_unit_cast_does_not_reveal_hidden_range_without_sight_pass() {
    use bota_proto::{Angle, HeroId, SlotId};

    let mut base = World::new();
    let origin = Vec2::from_ints(5000, 5000);
    let sniper = seated_hero(&mut base, origin, HeroId::SNIPER);
    let foe = base.spawn_hero(
        Team::Dire,
        origin + Vec2::from_ints(700, 0),
        SlotId(1),
        HeroId::PUDGE,
    );
    base.transform.get_mut(sniper).expect("sniper").facing = Angle { brads: 32768 };
    if let Some(book) = base.abilities.get_mut(sniper) {
        book.slots[4].level = 3;
    }
    if let Some(pool) = base.mana.get_mut(sniper) {
        pool.mana = bota_proto::Fixed::from_int(500);
    }
    base.settle();
    let assassinate = super::hero_harness::button_of_book_slot(&base, 0, 4);
    advance_validated(
        &mut base,
        None,
        Order::Cast {
            slot: assassinate,
            target: Target::Unit(crate::game::wire_id(foe)),
        },
    );
    let probe = |offset: i32| {
        let mut world = base.clone();
        world.transform.get_mut(foe).expect("foe").pos = origin + Vec2::from_ints(offset, 0);
        let out_of_reach = world.cast_out_of_reach(sniper);
        world.step();
        (out_of_reach, world.pending_cast(sniper).is_some())
    };
    assert_eq!(
        probe(2400),
        probe(4100),
        "unseen target positions without an intervening sight pass must produce identical cast state"
    );
}

#[test]
fn pending_unit_cast_treats_ordinary_fog_and_invisible_fog_identically() {
    use bota_proto::{AbilitySlot, HeroId, SlotId};

    let mut base = World::new();
    let origin = Vec2::from_ints(5000, 5000);
    let caster = seated_hero(&mut base, origin, HeroId::SVEN);
    let foe = base.spawn_hero(
        Team::Dire,
        origin + Vec2::from_ints(700, 0),
        SlotId(1),
        HeroId::PUDGE,
    );
    if let Some(book) = base.abilities.get_mut(caster) {
        book.slots[0].level = 1;
    }
    base.settle();
    advance_validated(
        &mut base,
        None,
        Order::Cast {
            slot: AbilitySlot(0),
            target: Target::Unit(crate::game::wire_id(foe)),
        },
    );
    base.transform.get_mut(foe).expect("foe").pos = origin + Vec2::from_ints(2200, 0);
    base.refresh_sight();
    assert!(!base.can_see(Team::Radiant, foe));

    let mut plain_fog = base.clone();
    plain_fog.step();

    let mut invis_fog = base;
    apply_faded_invis(&mut invis_fog, foe);
    invis_fog.refresh_stats();
    invis_fog.step();

    assert_eq!(
        plain_fog.pending_cast(caster).is_some(),
        invis_fog.pending_cast(caster).is_some(),
        "invisibility on an already-fogged target must not diverge from ordinary fog"
    );
}

#[test]
fn corrosive_haze_on_neutral_retains_sight_when_source_slot_recycled_before_first_pass() {
    use bota_core::{ModFlags, ModifierKind, StatDelta};
    use bota_proto::{EffectId, HeroId, SlotId};

    let mut world = World::new();
    let far_radiant = Vec2::from_ints(1000, 1000);
    let creep_pos = Vec2::from_ints(9000, 9000);
    let probe_pos = creep_pos + Vec2::from_ints(150, 0);
    let slardar = world.spawn_hero(Team::Radiant, far_radiant, SlotId(0), HeroId::SLARDAR);
    let neutral = world.spawn_unit(&bota_core::MELEE_CREEP, Team::Neutral, creep_pos);
    let bystander = world.spawn_unit(&bota_core::MELEE_CREEP, Team::Neutral, probe_pos);
    let haze = ModifierKind::StatMod {
        effect: EffectId::SLARDAR_AMPLIFY_DAMAGE,
        stackable: false,
        delta: StatDelta::ZERO,
        flags: ModFlags::NONE,
    };
    world.put_modifier(
        neutral,
        crate::game::Modifier::new(haze, Some(slardar), None, Some(300)),
    );
    let old_index = slardar.index();
    world.despawn(slardar);
    let recycled = world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Dire,
        Vec2::from_ints(1500, 1500),
    );
    assert_eq!(
        recycled.index(),
        old_index,
        "source entity slot was recycled"
    );

    world.settle();
    assert!(
        world.can_see(Team::Radiant, bystander),
        "Radiant must retain mark vision even if source despawned and its slot was recycled before first sight pass"
    );
    assert!(
        !world.can_see(Team::Dire, bystander),
        "recycled Dire tenant must not steal the mark reveal"
    );
}
