use super::*;

fn frames(bytes: &[u8]) -> Vec<MetaRecord> {
    let mut reader = dotaoss_proto::FrameReader::new();
    reader.push(bytes).expect("push");
    std::iter::from_fn(|| reader.next_message().expect("valid metadata frame")).collect()
}

#[test]
fn skipped_structure_event_keeps_its_own_tick_in_metadata() {
    let mut recorder = Recorder::new();
    recorder.start(&test_info(dotaoss_proto::TickRate::DOTA.per_second(), 0));
    let unit = EntityId::new(9, 1);
    recorder.view(&WorldView {
        units: vec![test_unit(unit, UnitKind::Tower, Team::Dire, None)],
        ..WorldView::default()
    });
    let mut view = WorldView {
        tick: Tick::new(104),
        ..WorldView::default()
    };
    view.skipped_ticks.push(dotaoss_proto::SkippedTick {
        tick: Tick::new(103),
        events: vec![EventKind::StructureDestroyed {
            unit,
            team: Team::Dire,
            kind: UnitKind::Tower,
            lane: None,
            tier: None,
            ranged: None,
        }],
    });
    recorder.view(&view);
    let recorded = frames(&recorder.finish());
    assert!(
        recorded
            .iter()
            .any(|r| matches!(r, MetaRecord::Structure { tick: 103, .. }))
    );
}

#[test]
fn permanent_departures_survive_the_normal_budget_in_a_match_without_a_result() {
    let mut recorder = Recorder::new();
    recorder.start(&test_info(dotaoss_proto::TickRate::DOTA.per_second(), 0));
    let sample = MetaRecord::Sample {
        tick: 1,
        slot: 0,
        stats: vec![(0, 1); 60],
    };
    while recorder.out.push(&sample, false) {}
    for slot in 0..dotaoss_proto::limits::MAX_SEATS as u8 {
        let slot = SlotId::new(slot).expect("seat slot in range");
        recorder.push(&ReplayRecord::Leave {
            tick: Tick::new(12),
            slot,
        });
        recorder.push(&ReplayRecord::Leave {
            tick: Tick::new(99),
            slot,
        });
    }
    let bytes = recorder.finish();
    assert!(bytes.len() <= crate::limits::MAX_META_BYTES + crate::limits::END_RESERVE_BYTES);
    let leaves: Vec<_> = frames(&bytes)
        .into_iter()
        .filter_map(|record| match record {
            MetaRecord::Leave { slot, tick } => Some((slot, tick)),
            _ => None,
        })
        .collect();
    assert_eq!(
        leaves,
        (0..dotaoss_proto::limits::MAX_SEATS as u8)
            .map(|slot| (slot, 12))
            .collect::<Vec<_>>()
    );
}

#[test]
fn simultaneous_same_kind_building_falls_have_distinct_location_companions() {
    let mut recorder = Recorder::new();
    recorder.start(&test_info(dotaoss_proto::TickRate::DOTA.per_second(), 0));
    let unit = |idx| EntityId::new(idx, 1);
    let view = WorldView {
        units: [1, 2]
            .map(|idx| test_unit(unit(idx), UnitKind::Tower, Team::Dire, None))
            .into(),
        ..WorldView::default()
    };
    recorder.view(&view);
    let fall = |idx, lane, tier| EventKind::StructureDestroyed {
        unit: unit(idx),
        team: Team::Dire,
        kind: UnitKind::Tower,
        lane: Some(lane),
        tier: Some(tier),
        ranged: None,
    };
    recorder.push(&ReplayRecord::Msg(ServerMsg::Spectate(Box::new(
        dotaoss_proto::FullRecord {
            tick: Tick::new(900),
            view: WorldView {
                tick: Tick::new(900),
                ..view
            },
            events: vec![
                fall(1, dotaoss_core::rules::LANE_MID, 1),
                fall(999, dotaoss_core::rules::LANE_BOT, 4), // Unknown to the first view; no legacy record.
                fall(2, dotaoss_core::rules::LANE_TOP, 2),
            ],
        },
    ))));
    let records = frames(&recorder.finish());
    assert_eq!(
        records
            .iter()
            .filter(|record| matches!(record, MetaRecord::Structure { .. }))
            .count(),
        2
    );
    let locations: Vec<_> = records
        .into_iter()
        .filter_map(|record| match record {
            MetaRecord::StructureLocation {
                index, lane, tier, ..
            } => Some((index, lane, tier)),
            _ => None,
        })
        .collect();
    assert_eq!(
        locations,
        [
            (0, Some(dotaoss_core::rules::LANE_MID), Some(1)),
            (1, Some(dotaoss_core::rules::LANE_TOP), Some(2))
        ]
    );
}

/// What the wire may tell later that schema 1 cannot hold is left out, never written as a
/// record every reader of the file refuses.
#[test]
fn an_identity_schema_1_cannot_hold_is_not_recorded() {
    let mut recorder = Recorder::new();
    recorder.start(&test_info(dotaoss_proto::TickRate::DOTA.per_second(), 0));
    let identity = |name: &str, version: &str| {
        ReplayRecord::Msg(dotaoss_proto::ServerMsg::SeatIdentity(
            dotaoss_proto::SeatIdentity {
                slot: SlotId::of::<0>(),
                name: name.to_owned(),
                bot: true,
                version: Some(version.to_owned()),
            },
        ))
    };
    recorder.push(&identity(
        &"n".repeat(record::MAX_SEAT_NAME_BYTES + 1),
        "v1",
    ));
    recorder.push(&identity(
        "engine",
        &"v".repeat(record::MAX_SEAT_VERSION_BYTES + 1),
    ));
    recorder.push(&identity("engine", "v1"));
    let names: Vec<_> = frames(&recorder.finish())
        .into_iter()
        .filter_map(|record| match record {
            MetaRecord::SeatIdentity(identity) => Some(identity.name),
            _ => None,
        })
        .collect();
    assert_eq!(names, ["engine"]);
}

fn test_info(tick_rate: u16, pregame_ticks: u32) -> MatchInfo {
    let mut rules =
        dotaoss_core::rules_for(dotaoss_core::DOTA_ID, dotaoss_proto::RulePreset::Default);
    rules.pregame_ticks = dotaoss_proto::Ticks::new(pregame_ticks);
    MatchInfo {
        match_id: 42,
        map: dotaoss_core::DOTA_ID,
        tick_rate,
        trees: Vec::new(),
        terrain_cells: 0,
        terrain_rle: Vec::new(),
        opaque_cells: Vec::new(),
        mode: dotaoss_proto::TickMode::Realtime,
        picks: vec![
            dotaoss_proto::Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: dotaoss_proto::HeroId::PHANTOM_LANCER,
            },
            dotaoss_proto::Pick {
                slot: SlotId::of::<1>(),
                team: Team::Radiant,
                hero: dotaoss_proto::HeroId::JUGGERNAUT,
            },
            dotaoss_proto::Pick {
                slot: SlotId::of::<5>(),
                team: Team::Dire,
                hero: dotaoss_proto::HeroId::AXE,
            },
        ],
        shop: Vec::new(),
        fountains: [dotaoss_proto::Vec2::ZERO; 2],
        cheats: false,
        catalogue: dotaoss_core::Catalogue::FULL.items(),
        secret_shops: Vec::new(),
        neutral_items: true,
        rules,
    }
}

fn test_player(slot: u8, team: Team, hero: dotaoss_proto::HeroId, unit: EntityId) -> PlayerView {
    PlayerView {
        slot: SlotId::new(slot).expect("test player slot in range"),
        team,
        hero,
        unit: Some(unit),
        level: 1,
        xp: 0,
        gold: Some(600),
        stash: Some(vec![None; dotaoss_proto::limits::STASH_SLOTS]),
        kit: None,
        kills: 0,
        deaths: 0,
        assists: 0,
        respawn_left: dotaoss_proto::Ticks::ZERO,
        creep_score: Some(dotaoss_proto::CreepScore {
            last_hits: 0,
            denies: 0,
        }),
        seen_at: Some(Tick::ZERO),
        backpack: None,
        bought_back_at: None,
        buyback: None,
        upgrades: None,
        scepter_active: None,
        current_net_worth: Some(600),
        courier_bag: None,
        courier_respawn_left: None,
        reliable_gold: None,
        abandoned: false,
        death_time: None,
        neutral_offer: None,
    }
}

fn test_item(id: dotaoss_proto::ItemId, owner: SlotId) -> dotaoss_proto::ItemView {
    dotaoss_proto::ItemView {
        id,
        charges: Some(1),
        cooldown_left: dotaoss_proto::Ticks::ZERO,
        mute_left: dotaoss_proto::Ticks::ZERO,
        mode: None,
        mana_cost: 0,
        range: 0,
        aim: None,
        owner,
        selling: Some(false),
        dispenser: None,
        locked: Some(false),
        disassembly: None,
        rune: None,
        expires_in: None,
        level: 1,
        sell_price: None,
    }
}

fn test_unit(
    id: EntityId,
    kind: UnitKind,
    team: Team,
    owner: Option<SlotId>,
) -> dotaoss_proto::UnitView {
    dotaoss_proto::UnitView {
        activity: Default::default(),
        objective_ready: None,
        deny: None,
        barriers: Vec::new(),
        id,
        kind,
        team,
        pos: dotaoss_proto::Vec2::ZERO,
        facing: dotaoss_proto::Angle { brads: 0 },
        hp: 500,
        max_hp: 500,
        mana: 200,
        max_mana: 200,
        move_speed: dotaoss_proto::Fixed::from_int(300),
        attack_damage: 50,
        attack_range: dotaoss_proto::Fixed::from_int(150),
        attack_time: dotaoss_proto::GameSpan::from_millis(1700),
        attack_point: dotaoss_proto::GameSpan::from_millis(300),
        attack_speed: 100,
        armor: dotaoss_proto::Fixed::ZERO,
        magic_resist: dotaoss_proto::Fixed::ZERO,
        collision: dotaoss_proto::Fixed::from_int(24),
        bound: dotaoss_proto::Fixed::from_int(24),
        vision_radius: Some(dotaoss_proto::Fixed::from_int(1800)),
        true_sight_radius: Some(dotaoss_proto::Fixed::ZERO),
        statuses: dotaoss_proto::StatusFlags::default(),
        attributes: dotaoss_proto::Attributes {
            strength: dotaoss_proto::Fixed::from_int(20),
            agility: dotaoss_proto::Fixed::from_int(20),
            intelligence: dotaoss_proto::Fixed::from_int(20),
        },
        primary: None,
        hero: None,
        owner,
        level: 1,
        abilities: Vec::new(),
        items: vec![None; dotaoss_proto::limits::HERO_ITEM_SLOTS],
        effects: Vec::new(),
        attack_damage_min: 50,
        attack_damage_max: 50,
        hp_regen: dotaoss_proto::Fixed::ZERO,
        mana_regen: dotaoss_proto::Fixed::ZERO,
        town_portal: None,
        neutral_creep: None,
        cast: None,
        queue: Vec::new(),
        status_resist: dotaoss_proto::Fixed::ZERO,
        evasion: dotaoss_proto::Fixed::ZERO,
        seen_by: None,
        hit_health: None,
        vision_grant: None,
        cast_rates: None,
        gathering: None,
        lit_for: None,
        forced: None,
        channel: None,
        creep_tier: None,
        action_phase: None,
        attack_speed_fraction: 0,
        ability_layout_epoch: 0,
        active_item: None,
        controllable_by: None,
        is_illusion: false,
        model_team_override: None,
        neutral: None,
        control_host: None,
        template: None,
        summoned_by: None,
        hidden_abilities: Vec::new(),
    }
}

fn final_stat(records: &[MetaRecord], slot: u8, id: u16) -> Option<i64> {
    records.iter().rev().find_map(|r| match r {
        MetaRecord::Sample { slot: s, stats, .. } if *s == slot => {
            stats.iter().find(|(k, _)| *k == id).map(|(_, v)| *v)
        }
        _ => None,
    })
}

#[test]
fn illusions_summons_and_wards_attribute_damage_healing_and_kills_to_owner_and_illusions_are_not_heroes()
 {
    let mut rec = Recorder::new();
    rec.start(&test_info(30, 0));

    let pl = EntityId::new(1, 1);
    let pl_illu = EntityId::new(2, 1);
    let treant = EntityId::new(3, 1);
    let jugg = EntityId::new(4, 1);
    let healing_ward = EntityId::new(5, 1);
    let axe = EntityId::new(6, 1);
    let axe_illu = EntityId::new(7, 1);
    let dire_tower = EntityId::new(8, 1);

    let mut u_pl_illu = test_unit(
        pl_illu,
        UnitKind::Hero,
        Team::Radiant,
        Some(SlotId::of::<0>()),
    );
    u_pl_illu.effects.push(dotaoss_proto::EffectView {
        effective_controls: 0,
        id: dotaoss_proto::EffectId::ILLUSION,
        ticks_left: Some(dotaoss_proto::Ticks::new(300)),
        stacks: None,
        caster: Some(pl),
        inflictor: None,
        ticks_total: Some(dotaoss_proto::Ticks::new(300)),
    });
    let mut u_axe_illu = test_unit(
        axe_illu,
        UnitKind::Hero,
        Team::Dire,
        Some(SlotId::of::<5>()),
    );
    u_axe_illu.effects.push(dotaoss_proto::EffectView {
        effective_controls: 0,
        id: dotaoss_proto::EffectId::ILLUSION,
        ticks_left: Some(dotaoss_proto::Ticks::new(300)),
        stacks: None,
        caster: Some(axe),
        inflictor: None,
        ticks_total: Some(dotaoss_proto::Ticks::new(300)),
    });

    let view = WorldView {
        tick: Tick::new(10),
        players: vec![
            test_player(0, Team::Radiant, dotaoss_proto::HeroId::PHANTOM_LANCER, pl),
            test_player(1, Team::Radiant, dotaoss_proto::HeroId::JUGGERNAUT, jugg),
            test_player(5, Team::Dire, dotaoss_proto::HeroId::AXE, axe),
        ],
        units: vec![
            test_unit(pl, UnitKind::Hero, Team::Radiant, Some(SlotId::of::<0>())),
            u_pl_illu,
            test_unit(
                treant,
                UnitKind::CreepMelee,
                Team::Radiant,
                Some(SlotId::of::<0>()),
            ),
            test_unit(jugg, UnitKind::Hero, Team::Radiant, Some(SlotId::of::<1>())),
            test_unit(
                healing_ward,
                UnitKind::Ward,
                Team::Radiant,
                Some(SlotId::of::<1>()),
            ),
            test_unit(axe, UnitKind::Hero, Team::Dire, Some(SlotId::of::<5>())),
            u_axe_illu,
            test_unit(dire_tower, UnitKind::Tower, Team::Dire, None),
        ],
        ..WorldView::default()
    };

    rec.push(&ReplayRecord::Msg(ServerMsg::Spectate(Box::new(
        dotaoss_proto::FullRecord {
            tick: Tick::new(10),
            view,
            events: vec![
                // PL illusion hits real enemy Axe -> counts as PL hero damage (400).
                EventKind::Damaged {
                    source: Some(pl_illu),
                    target: axe,
                    amount: 400,
                    kind: dotaoss_proto::DamageKind::Physical,
                    inflictor: None,
                    removal: false,
                    critical: false,
                },
                // PL hits enemy Axe ILLUSION -> must NOT count as hero damage!
                EventKind::Damaged {
                    source: Some(pl),
                    target: axe_illu,
                    amount: 999,
                    kind: dotaoss_proto::DamageKind::Physical,
                    inflictor: None,
                    removal: false,
                    critical: false,
                },
                // PL summon (treant) hits Dire tower -> counts as PL structure damage (250).
                EventKind::Damaged {
                    source: Some(treant),
                    target: dire_tower,
                    amount: 250,
                    kind: dotaoss_proto::DamageKind::Physical,
                    inflictor: None,
                    removal: false,
                    critical: false,
                },
                // Jugg's Healing Ward heals allied PL (300) AND Jugg himself (500): the scoreboard
                // counts a heal whose recipient is not the healer's own entity, so both count for
                // Jugg's seat. PL's own lifesteal below does not count.
                EventKind::Healed {
                    source: Some(healing_ward),
                    target: pl,
                    amount: 300,
                    mana: 0,
                    inflictor: None,
                },
                EventKind::Healed {
                    source: Some(healing_ward),
                    target: jugg,
                    amount: 500,
                    mana: 0,
                    inflictor: None,
                },
                // Direct self-heal/lifesteal on PL -> must NOT count!
                EventKind::Healed {
                    source: Some(pl),
                    target: pl,
                    amount: 1200,
                    mana: 0,
                    inflictor: None,
                },
                // Enemy illusion dies -> must NOT emit MetaRecord::Kill!
                EventKind::Died {
                    unit: axe_illu,
                    killer: Some(pl),
                    denied: false,
                    gold: 0,
                    bounty: None,
                    assists: 0,
                    awards: None,
                    credited_hero: None,
                    bounty_gross: None,
                },
                // Real Axe killed by PL's summon -> killer must be Hero(0), not Other!
                EventKind::Died {
                    unit: axe,
                    killer: Some(treant),
                    denied: false,
                    gold: 0,
                    bounty: Some(220),
                    assists: 0,
                    awards: None,
                    credited_hero: None,
                    bounty_gross: None,
                },
            ],
        },
    ))));

    let records = frames(&rec.finish());
    assert_eq!(final_stat(&records, 0, stat::HERO_DAMAGE), Some(400));
    assert_eq!(final_stat(&records, 0, stat::STRUCTURE_DAMAGE), Some(250));
    assert_eq!(final_stat(&records, 0, stat::HEALING), Some(0));
    assert_eq!(final_stat(&records, 1, stat::HEALING), Some(800));

    let kills: Vec<_> = records
        .iter()
        .filter_map(|r| match r {
            MetaRecord::Kill {
                victim,
                killer,
                gold,
                ..
            } => Some((*victim, *killer, *gold)),
            _ => None,
        })
        .collect();
    assert_eq!(kills, vec![(Who::Hero(5), Some(Who::Hero(0)), 220)]);
}

#[test]
fn died_event_prefers_credited_hero_and_conclude_reconciles_match_stats() {
    let mut rec = Recorder::new();
    rec.start(&test_info(30, 0));

    let pl = EntityId::new(1, 1);
    let axe = EntityId::new(6, 1);
    let rad_tower = EntityId::new(9, 1);

    let view = WorldView {
        tick: Tick::new(100),
        players: vec![
            test_player(0, Team::Radiant, dotaoss_proto::HeroId::PHANTOM_LANCER, pl),
            test_player(5, Team::Dire, dotaoss_proto::HeroId::AXE, axe),
        ],
        units: vec![
            test_unit(pl, UnitKind::Hero, Team::Radiant, Some(SlotId::of::<0>())),
            test_unit(axe, UnitKind::Hero, Team::Dire, Some(SlotId::of::<5>())),
            test_unit(rad_tower, UnitKind::Tower, Team::Radiant, None),
        ],
        ..WorldView::default()
    };
    rec.push(&ReplayRecord::Msg(ServerMsg::Spectate(Box::new(
        dotaoss_proto::FullRecord {
            tick: Tick::new(100),
            view,
            events: vec![EventKind::Died {
                unit: axe,
                killer: Some(rad_tower),
                denied: false,
                gold: 0,
                bounty: Some(300),
                assists: 0,
                awards: None,
                credited_hero: Some(Box::new(pl)),
                bounty_gross: None,
            }],
        },
    ))));

    let stats = MatchStats {
        duration: dotaoss_proto::Ticks::new(100),
        slots: vec![
            dotaoss_proto::SlotStats {
                slot: SlotId::of::<0>(),
                kills: 1,
                deaths: 0,
                assists: 0,
                last_hits: 10,
                denies: 2,
                net_worth: 5000,
                current_net_worth: 4800,
                hero_damage: 12345,
                structure_damage: 6789,
            },
            dotaoss_proto::SlotStats {
                slot: SlotId::of::<5>(),
                kills: 0,
                deaths: 1,
                assists: 0,
                last_hits: 5,
                denies: 0,
                net_worth: 3000,
                current_net_worth: 2900,
                hero_damage: 4321,
                structure_damage: 111,
            },
        ],
        leaves: Vec::new(),
    };
    rec.push(&ReplayRecord::Msg(ServerMsg::MatchOver {
        winner: Team::Radiant,
        stats,
    }));

    let records = frames(&rec.finish());
    let kills: Vec<_> = records
        .iter()
        .filter_map(|r| match r {
            MetaRecord::Kill { victim, killer, .. } => Some((*victim, *killer)),
            _ => None,
        })
        .collect();
    assert_eq!(kills, vec![(Who::Hero(5), Some(Who::Hero(0)))]);
    assert_eq!(final_stat(&records, 0, stat::HERO_DAMAGE), Some(12345));
    assert_eq!(final_stat(&records, 0, stat::STRUCTURE_DAMAGE), Some(6789));
    assert_eq!(final_stat(&records, 5, stat::HERO_DAMAGE), Some(4321));
    assert_eq!(final_stat(&records, 5, stat::STRUCTURE_DAMAGE), Some(111));
}

#[test]
fn minute_sampling_pre_match_start_and_full_inventory_slots() {
    let mut rec = Recorder::new();
    // Pre-MatchStart identity & name must be preserved instead of dropped.
    rec.push(&ReplayRecord::Msg(ServerMsg::SeatIdentity(
        dotaoss_proto::SeatIdentity {
            slot: SlotId::of::<0>(),
            name: "alpha".to_owned(),
            bot: true,
            version: Some("v1".to_owned()),
        },
    )));
    rec.push(&ReplayRecord::SeatName {
        slot: SlotId::of::<1>(),
        name: "beta".to_owned(),
        bot: false,
    });
    // Non-default tick_rate (20 Hz => 1200 ticks/min) and pregame = 600 ticks.
    rec.start(&test_info(20, 600));

    let pl = EntityId::new(1, 1);
    let courier = EntityId::new(20, 1);
    let mut u_pl = test_unit(pl, UnitKind::Hero, Team::Radiant, Some(SlotId::of::<0>()));
    u_pl.neutral = Some(dotaoss_proto::NeutralEquipmentView {
        artifact: dotaoss_proto::ItemId(164),
        enchantment: Some(dotaoss_proto::NeutralEnchantmentView {
            item: dotaoss_proto::ItemId(176),
            level: 1,
        }),
        cooldown_left: dotaoss_proto::Ticks::ZERO,
        mana_cost: Some(0),
        active: false,
    });
    u_pl.items[0] = Some(test_item(dotaoss_proto::ItemId::TANGO, SlotId::of::<0>()));
    u_pl.town_portal = Some(test_item(
        dotaoss_proto::ItemId::TOWN_PORTAL_SCROLL,
        SlotId::of::<0>(),
    ));
    let mut u_cour = test_unit(
        courier,
        UnitKind::Courier,
        Team::Radiant,
        Some(SlotId::of::<0>()),
    );
    u_cour.items = vec![None; dotaoss_proto::limits::COURIER_ITEM_SLOTS];
    u_cour.items[0] = Some(test_item(dotaoss_proto::ItemId::CLARITY, SlotId::of::<0>()));
    let mut p0 = test_player(0, Team::Radiant, dotaoss_proto::HeroId::PHANTOM_LANCER, pl);
    p0.stash_mut().as_mut().unwrap()[0] = Some(test_item(
        dotaoss_proto::ItemId::IRON_BRANCH,
        SlotId::of::<0>(),
    ));

    // Tick 10 (pregame < 600): must NOT take the 0-minute sample yet!
    let mut view = WorldView {
        tick: Tick::new(10),
        players: vec![p0],
        units: vec![u_pl, u_cour],
        ..WorldView::default()
    };
    rec.view(&view);

    // Tick 600 (horn => minute 0) and tick 1800 (600 + 1200 => minute 1 at 20 Hz).
    view.tick = Tick::new(600);
    rec.view(&view);
    view.tick = Tick::new(1800);
    rec.view(&view);

    let bytes = rec.finish();
    let decoded = crate::meta::decode(&bytes).expect("meta must decode cleanly");
    assert_eq!(decoded.skipped, 0);

    let sample_ticks: Vec<u32> = decoded
        .records
        .iter()
        .filter_map(|r| match r {
            MetaRecord::Sample { tick, slot: 0, .. } => Some(*tick),
            _ => None,
        })
        .collect();
    // Minute 0 at tick 600, minute 1 at tick 1800, closing sample at tick 1800.
    // Crucially NO premature sample at tick 10!
    assert_eq!(sample_ticks, vec![600, 1800, 1800]);

    assert!(decoded.records.iter().any(|r| matches!(
        r,
        MetaRecord::SeatIdentity(id) if id.slot.0 == 0 && id.name == "alpha"
    )));
    assert!(decoded.records.iter().any(|r| matches!(
        r,
        MetaRecord::SeatName { slot: 1, name, bot: false } if name == "beta"
    )));

    let inv = decoded
        .records
        .iter()
        .find_map(|r| match r {
            MetaRecord::Inventory { slot: 0, items, .. } => Some(items.clone()),
            _ => None,
        })
        .expect("inventory record");
    let neutral_base = dotaoss_proto::limits::HERO_ITEM_SLOTS
        + 1
        + dotaoss_proto::limits::STASH_SLOTS
        + dotaoss_proto::limits::COURIER_ITEM_SLOTS;
    assert_eq!(inv[0], Some(dotaoss_proto::ItemId::TANGO.0));
    assert_eq!(inv[9], Some(dotaoss_proto::ItemId::TOWN_PORTAL_SCROLL.0));
    assert_eq!(inv[10], Some(dotaoss_proto::ItemId::IRON_BRANCH.0));
    assert_eq!(inv[16], Some(dotaoss_proto::ItemId::CLARITY.0));
    assert_eq!(inv[neutral_base], Some(164));
    assert_eq!(inv[neutral_base + 1], Some(176));
}

fn entity(idx: u32) -> EntityId {
    EntityId::new(idx, 1)
}

fn heal(source: EntityId, target: EntityId, amount: i32) -> EventKind {
    EventKind::Healed {
        source: Some(source),
        target,
        amount,
        mana: 0,
        inflictor: None,
    }
}

fn healing_after(
    units: Vec<dotaoss_proto::UnitView>,
    players: Vec<PlayerView>,
    events: &[EventKind],
) -> Vec<MetaRecord> {
    let mut rec = Recorder::new();
    rec.start(&test_info(30, 0));
    rec.push(&ReplayRecord::Msg(ServerMsg::Spectate(Box::new(
        dotaoss_proto::FullRecord {
            tick: Tick::new(10),
            view: WorldView {
                tick: Tick::new(10),
                players,
                units,
                ..WorldView::default()
            },
            events: events.to_vec(),
        },
    ))));
    frames(&rec.finish())
}

#[test]
fn healing_counts_restorations_to_a_seats_own_bear_to_other_sides_and_across_seats_but_not_to_the_healer_itself()
 {
    let (druid, bear, largo, enemy, tower) =
        (entity(1), entity(2), entity(3), entity(4), entity(5));
    let units = vec![
        test_unit(
            druid,
            UnitKind::Hero,
            Team::Radiant,
            Some(SlotId::of::<0>()),
        ),
        test_unit(
            bear,
            UnitKind::CreepHero,
            Team::Radiant,
            Some(SlotId::of::<0>()),
        ),
        test_unit(
            largo,
            UnitKind::Hero,
            Team::Radiant,
            Some(SlotId::of::<1>()),
        ),
        test_unit(enemy, UnitKind::Hero, Team::Dire, Some(SlotId::of::<5>())),
        test_unit(tower, UnitKind::Tower, Team::Radiant, None),
    ];
    let players = vec![
        test_player(0, Team::Radiant, dotaoss_proto::HeroId::LONE_DRUID, druid),
        test_player(1, Team::Radiant, dotaoss_proto::HeroId::LARGO, largo),
        test_player(5, Team::Dire, dotaoss_proto::HeroId::AXE, enemy),
    ];
    let records = healing_after(
        units,
        players,
        &[
            heal(druid, bear, 484),
            heal(druid, druid, 10_240),
            heal(largo, bear, 950),
            heal(largo, druid, 1_000),
            heal(largo, enemy, 7),
            heal(largo, tower, 30),
            heal(bear, bear, 15_567),
        ],
    );
    assert_eq!(
        final_stat(&records, 0, stat::HEALING),
        Some(484),
        "druid heals the bear, not himself"
    );
    assert_eq!(
        final_stat(&records, 1, stat::HEALING),
        Some(1_957),
        "bear, druid and an enemy hero count, a tower does not"
    );
    assert_eq!(final_stat(&records, 5, stat::HEALING), Some(0));
}

#[test]
fn healing_between_clones_of_one_seat_counts_but_a_clone_healing_itself_does_not() {
    let (prime, clone) = (entity(1), entity(2));
    let units = vec![
        test_unit(prime, UnitKind::Hero, Team::Dire, Some(SlotId::of::<5>())),
        test_unit(clone, UnitKind::Hero, Team::Dire, Some(SlotId::of::<5>())),
    ];
    let players = vec![test_player(
        5,
        Team::Dire,
        dotaoss_proto::HeroId::MEEPO,
        prime,
    )];
    let records = healing_after(
        units,
        players,
        &[
            heal(clone, prime, 4),
            heal(prime, clone, 6),
            heal(clone, clone, 99),
        ],
    );
    assert_eq!(final_stat(&records, 5, stat::HEALING), Some(10));
}

#[test]
fn healing_does_not_count_restorations_to_hero_like_creeps_the_ledger_is_unproven_for() {
    let (warlock, golem, familiar) = (entity(1), entity(2), entity(3));
    let units = vec![
        test_unit(
            warlock,
            UnitKind::Hero,
            Team::Radiant,
            Some(SlotId::of::<0>()),
        ),
        test_unit(
            golem,
            UnitKind::CreepHero,
            Team::Radiant,
            Some(SlotId::of::<0>()),
        ),
        test_unit(
            familiar,
            UnitKind::CreepHero,
            Team::Radiant,
            Some(SlotId::of::<0>()),
        ),
    ];
    let players = vec![test_player(
        0,
        Team::Radiant,
        dotaoss_proto::HeroId::WARLOCK,
        warlock,
    )];
    let records = healing_after(
        units,
        players,
        &[heal(warlock, golem, 90), heal(warlock, familiar, 40)],
    );
    assert_eq!(final_stat(&records, 0, stat::HEALING), Some(0));
}
