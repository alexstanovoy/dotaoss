use super::engine::{
    EventProjectionCtx, SightOracle, UnitVisibility, project_events_inner,
    project_events_without_view, project_heard, sort_level_up_runs, unit_visibility,
};
use super::*;
use dotaoss_proto::{
    AbilityId, AbilityView, ActionPhase, AggroView, Aim, Angle, Attributes, Beat, CastRates,
    CooldownView, EffectView, Fixed, GameSpan, GlyphView, GroundZoneView, HeroId, Inflictor,
    ItemId, ItemView, LairView, NeutralOfferView, ObjectiveKind, OrderDelayView, OwnAbilityView,
    OwnItemView, OwnNeutralView, OwnPlayerView, OwnUnitView, Payment, PlayerView, QueueMode,
    ScanView, SeenBy, StatusFlags, StockView, SwingView, TalentView, Talents, TeleportView,
    TetherView, Ticks, UnitActionView, UnitKind, UnitUpgrades, UnitView, Vec2, ZoneShape,
};

fn project_events_for_team(events: &[EventKind], view: &WorldView, team: Team) -> Vec<EventKind> {
    project_events_for_team_with_sight(events, view, team, None)
}

fn project_events_for_team_with_sight(
    events: &[EventKind],
    view: &WorldView,
    team: Team,
    sight: Option<&SightGround>,
) -> Vec<EventKind> {
    let oracle = SightOracle::from_view(view, team, None, sight, &[]);
    let UnitVisibility {
        visible_units,
        raw_unit_meta,
        disguise_bodies,
        disguised_heroes,
        visible_mischief_units,
        visible_disguise_illusions,
        ..
    } = unit_visibility(view, team, None);
    let team_slots = view
        .players
        .iter()
        .filter(|pl| pl.team == team)
        .map(|pl| pl.slot)
        .collect();
    let scoreboard_units: BTreeMap<EntityId, Team> = view
        .players
        .iter()
        .filter_map(|pl| pl.unit.map(|uid| (uid, pl.team)))
        .collect();
    let raw_tps: Vec<TeleportView> = view
        .teleports
        .iter()
        .copied()
        .chain(view.later.iter().filter_map(|fact| match *fact {
            dotaoss_proto::LaterFact::ExtraTeleport(tp) => Some(tp),
            _ => None,
        }))
        .collect();
    let ctx = EventProjectionCtx {
        team,
        team_slots: &team_slots,
        teleports: &raw_tps,
        prev_teleports: &[],
        visible_units: &visible_units,
        visible_objects: &view
            .loot
            .iter()
            .filter(|item| item.seen_by.is_none_or(|seen| seen.by(team)))
            .map(|item| item.id)
            .chain(
                view.runes
                    .iter()
                    .filter(|rune| rune.seen_by.is_none_or(|seen| seen.by(team)))
                    .map(|rune| rune.id),
            )
            .collect(),
        prev_visible_units: None,
        prev_disguise_bodies: None,
        raw_unit_meta: &raw_unit_meta,
        prev_raw_units: None,
        projectiles: &view.projectiles,
        prev_projectiles: &[],
        scoreboard_units: &scoreboard_units,
        disguise_bodies: super::engine::EntitySet::Tree(&disguise_bodies),
        disguised_heroes: super::engine::EntitySet::Tree(&disguised_heroes),
        visible_mischief_units: &visible_mischief_units,
        visible_disguise_illusions: &visible_disguise_illusions,
        oracle: &oracle,
    };
    let (mut out, runs) = project_events_inner(events, &ctx);
    sort_level_up_runs(&mut out, &runs);
    out
}

fn project_msg_for_team_with_view(
    msg: &ServerMsg,
    view: Option<&WorldView>,
    team: Team,
) -> Option<ServerMsg> {
    Some(match msg {
        ServerMsg::Tick(_) | ServerMsg::Spectate(_) | ServerMsg::WorkshopCastability(_) => {
            return None;
        }
        ServerMsg::Orders { tick, orders } => ServerMsg::Orders {
            tick: *tick,
            orders: match view {
                Some(v) => {
                    let team_slots: BTreeSet<SlotId> = v
                        .players
                        .iter()
                        .filter(|p| p.team == team)
                        .map(|p| p.slot)
                        .collect();
                    orders
                        .iter()
                        .filter(|o| team_slots.contains(&o.slot))
                        .cloned()
                        .collect()
                }
                None => Vec::new(),
            },
        },
        ServerMsg::Heard(heard) => ServerMsg::Heard(project_heard(
            heard,
            team,
            |slot| view?.player(slot).map(|player| player.team),
            |_| None,
        )?),
        other => other.clone(),
    })
}

fn test_hero(id: EntityId, team: Team, slot: SlotId, hero: HeroId, seen_by: SeenBy) -> UnitView {
    UnitView {
        activity: Default::default(),
        objective_ready: None,
        barriers: Vec::new(),
        id,
        kind: UnitKind::Hero,
        team,
        pos: Vec2::from_ints(500, 500),
        facing: Angle::default(),
        hp: 600,
        max_hp: 600,
        mana: 300,
        max_mana: 300,
        move_speed: Fixed::from_int(300),
        attack_damage: 50,
        attack_damage_min: 50,
        attack_damage_max: 50,
        hp_regen: Fixed::ZERO,
        mana_regen: Fixed::ZERO,
        attack_range: Fixed::from_int(150),
        attack_time: GameSpan::from_millis(1700),
        attack_point: GameSpan::from_millis(300),
        attack_speed: Fixed::from_int(100),
        armor: Fixed::ZERO,
        magic_resist: Fixed::ZERO,
        status_resist: Fixed::ZERO,
        evasion: Fixed::ZERO,
        collision: Fixed::from_int(24),
        bound: Fixed::from_int(24),
        statuses: StatusFlags::default(),
        attributes: Attributes::ZERO,
        primary: None,
        hero: Some(hero),
        owner: Some(slot),
        level: 10,
        abilities: vec![AbilityView {
            id: AbilityId::MEAT_HOOK,
            level: Some(4),
            max_level: 4,
            aim: Aim::Point,
            passive: false,
            on: false,
            own: Some(OwnAbilityView {
                cooldown: Some(CooldownView {
                    left: Ticks::new(150),
                    total: Ticks::new(150),
                }),
                mana_cost: 110,
                range: Some(1300),
                learnable: true,
                enabled: true,
                charges: 2,
                charge_restore: Some(CooldownView {
                    left: Ticks::new(40),
                    total: Ticks::new(40),
                }),
            }),
        }],
        items: vec![Some(ItemView {
            id: ItemId::BLINK_DAGGER,
            level: 1,
            charges: None,
            mode: None,
            aim: Some(Aim::Point),
            owner: slot,
            dispenser: None,
            rune: None,
            expires_in: None,
            on: None,
            own: Some(OwnItemView {
                cooldown: Some(CooldownView {
                    left: Ticks::new(120),
                    total: Ticks::new(120),
                }),
                mute_left: Ticks::new(90),
                mana_cost: 0,
                range: Some(1200),
                recharge_left: Ticks::ZERO,
                selling: true,
                locked: true,
                disassembly: None,
                sell_price: None,
                rune_left: None,
            }),
        })],
        effects: vec![EffectView {
            id: EffectId::ILLUSION,
            key: 1,
            time: Some(CooldownView {
                left: Ticks::new(200),
                total: Ticks::new(200),
            }),
            stacks: None,
            caster: None,
            inflictor: None,
            effective_controls: 0,
        }],
        town_portal: Some(ItemView {
            id: ItemId::TOWN_PORTAL_SCROLL,
            level: 1,
            charges: Some(1),
            mode: None,
            aim: Some(Aim::Building),
            owner: slot,
            dispenser: None,
            rune: None,
            expires_in: None,
            on: None,
            own: Some(OwnItemView {
                cooldown: Some(CooldownView {
                    left: Ticks::new(240),
                    total: Ticks::new(240),
                }),
                mute_left: Ticks::new(30),
                mana_cost: 75,
                range: Some(0),
                recharge_left: Ticks::ZERO,
                selling: false,
                locked: false,
                disassembly: None,
                sell_price: None,
                rune_left: None,
            }),
        }),
        neutral_creep: None,
        action: Some(UnitActionView {
            began: Tick::ZERO,
            phase: ActionPhase::CastPoint,
            phase_zero: Beat::ZERO,
            inflictor: Some(Inflictor::Ability(AbilityId::MEAT_HOOK)),
        }),
        seen_by: Some(seen_by),
        hit_health: None,
        vision_grant: Some((team, Fixed::from_int(300))),
        gathering: None,
        lit_for: None,
        forced: None,
        creep_tier: None,
        is_illusion: false,
        neutral: None,
        host: None,
        look: 0,
        upgrades: UnitUpgrades {
            scepter: true,
            shard: false,
        },
        template: None,
        summoned_by: None,
        own: Some(OwnUnitView {
            vision_radius: Fixed::from_int(1800),
            true_sight_radius: Fixed::ZERO,
            queue: Vec::new(),
            hidden_abilities: Vec::new(),
            ability_layout_epoch: 2,
            active_item: None,
            controllable_by: None,
            deny: None,
            rates: CastRates {
                cooldown_bp: 8500,
                item_cooldown_bp: 8500,
                mana_cost_bp: 10000,
            },
            panel: None,
            courier: None,
        }),
    }
}

fn test_player(slot: SlotId, team: Team, hero: HeroId, unit: EntityId) -> PlayerView {
    PlayerView {
        slot,
        team,
        hero,
        unit: Some(unit),
        level: 10,
        kills: 1,
        deaths: 0,
        assists: 0,
        respawn_left: Ticks::ZERO,
        seen_at: Some(Tick::new(50)),
        bought_back_at: None,
        abandoned: team == Team::Dire,
        connected: true,
        own: Some(OwnPlayerView {
            xp: 4000,
            gold: 1200,
            reliable_gold: 350,
            net_worth: 3000,
            stash: Some(vec![None; 6]),
            ..Default::default()
        }),
    }
}

#[test]
fn projection_without_tree_positions_withholds_raw_felled_indices() {
    let raw = WorldView {
        felled_trees: vec![0, 1],
        ..Default::default()
    };
    assert!(
        project_view_for_team(&raw, Team::Radiant, None)
            .felled_trees
            .is_empty()
    );
    let mut projector = SideProjector::for_replay(Team::Radiant);
    assert!(projector.project_view(&raw).felled_trees.is_empty());
}

#[test]
fn projection_without_history_uses_only_the_visible_enemy_level() {
    let id = EntityId::new(3, 1);
    let slot = SlotId::of::<0>();
    let mut raw = WorldView {
        tick: Tick::new(60),
        players: vec![test_player(slot, Team::Dire, HeroId::LINA, id)],
        ..Default::default()
    };
    let sighting = |raw: &WorldView| {
        let view = project_view_for_team(raw, Team::Radiant, None);
        let enemy = view.player(slot).unwrap();
        (enemy.level, enemy.seen_at)
    };
    assert_eq!(sighting(&raw), (1, None));
    let mut hero = test_hero(
        id,
        Team::Dire,
        slot,
        HeroId::LINA,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    hero.level = 7;
    raw.players[0].level = 7;
    raw.units.push(hero);
    assert_eq!(sighting(&raw), (7, Some(raw.tick)));
}

#[test]
fn projection_remembers_a_higher_enemy_level_when_only_an_older_illusion_is_seen() {
    let id = EntityId::new(3, 1);
    let slot = SlotId::of::<0>();
    let mut copy = test_hero(
        id,
        Team::Dire,
        slot,
        HeroId::LINA,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    copy.id = EntityId::new(id.index() + 1, id.generation());
    copy.level = 4;
    let mut hero = copy.clone();
    hero.id = id;
    hero.level = 7;
    hero.effects.clear();
    let mut player = test_player(slot, Team::Dire, HeroId::LINA, id);
    player.level = hero.level;
    let mut raw = WorldView {
        tick: Tick::new(1),
        units: vec![hero],
        players: vec![player],
        ..Default::default()
    };
    let mut projector = SideProjector::for_replay(Team::Radiant);
    assert_eq!(projector.project_view(&raw).tick, raw.tick);
    raw.tick = raw.tick.next().unwrap();
    raw.units[0].seen_by.as_mut().unwrap().radiant = false;
    raw.units.push(copy);
    let view = projector.project_view(&raw);
    let enemy = view.player(slot).unwrap();
    assert_eq!((enemy.level, enemy.seen_at), (7, Some(raw.tick)));
    let view = project_view_for_team(&raw, Team::Radiant, None);
    let enemy = view.player(slot).unwrap();
    assert_eq!((enemy.level, enemy.seen_at), (4, Some(raw.tick)));
}

#[test]
fn project_view_for_team_strips_enemy_private_fields_and_preserves_own_side() {
    let own_id = EntityId::new(1, 1);
    let enemy_id = EntityId::new(2, 1);
    let enemy_ill_id = EntityId::new(3, 1);
    let enemy_fog_id = EntityId::new(4, 1);
    let fountain_id = EntityId::new(5, 1);

    let mut own_hero = test_hero(
        own_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    // An own-side effect cast by a fogged enemy must keep the effect and scrub only `caster`
    // (matching `dotaoss_server/src/game/project.rs::project_effect`), preserving debuffs and
    // cross-hero `EffectId::ILLUSION` tags when the enemy hero steps into fog.
    own_hero.effects = vec![EffectView {
        id: EffectId::ILLUSION,
        key: 1,
        time: Some(CooldownView {
            left: Ticks::new(100),
            total: Ticks::new(100),
        }),
        stacks: None,
        caster: Some(enemy_fog_id),
        inflictor: None,
        effective_controls: 0,
    }];
    let mut enemy_real = test_hero(
        enemy_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::LINA,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    let neutral = dotaoss_proto::NeutralEquipmentView {
        artifact: Some(ItemId::BLINK_DAGGER),
        enchantment: Some(dotaoss_proto::NeutralEnchantmentView {
            item: ItemId::IRON_BRANCH,
            level: 1,
        }),
        own: Some(OwnNeutralView {
            cooldown: Some(CooldownView {
                left: Ticks::new(90),
                total: Ticks::new(90),
            }),
            mana_cost: 40,
            range: Some(1200),
            on: Some(true),
            crafted_tier: Some(1),
        }),
    };
    let rune = dotaoss_proto::RuneKind::Haste;
    for hero in [&mut own_hero, &mut enemy_real] {
        hero.statuses.bits |= StatusFlags::MUTED | StatusFlags::PRIVATE;
        hero.set_true_sight_radius(Some(Fixed::from_int(500)));
        hero.set_controllable_by(Some(1 << hero.owner.unwrap().index()));
        hero.neutral = Some(neutral);
        let bottle = hero.items[0].as_mut().unwrap();
        bottle.id = ItemId::BOTTLE;
        bottle.rune = Some(rune);
        bottle.own_mut().rune_left = Some(Ticks::new(60));
    }
    enemy_real.effects.clear();
    let enemy_ill = test_hero(
        enemy_ill_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::LINA,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    let enemy_fog = test_hero(
        enemy_fog_id,
        Team::Dire,
        SlotId::of::<6>(),
        HeroId::SLARK,
        SeenBy {
            radiant: false,
            dire: true,
        },
    );
    let mut dire_fountain = test_hero(
        fountain_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::LINA,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    dire_fountain.kind = UnitKind::Fountain;
    dire_fountain.hero = None;
    dire_fountain.owner = None;
    dire_fountain.pos = Vec2::from_ints(14000, 14000);

    let own_pos = own_hero.pos;
    let view = WorldView {
        tick: Tick::new(50),
        viewer: None,
        units: vec![own_hero, enemy_real, enemy_ill, enemy_fog, dire_fountain],
        players: vec![
            test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, own_id),
            test_player(SlotId::of::<5>(), Team::Dire, HeroId::LINA, enemy_id),
            test_player(SlotId::of::<6>(), Team::Dire, HeroId::SLARK, enemy_fog_id),
        ],
        order_delays: vec![
            OrderDelayView {
                slot: SlotId::of::<0>(),
                ticks: Ticks::new(1),
                settled: None,
            },
            OrderDelayView {
                slot: SlotId::of::<5>(),
                ticks: Ticks::new(2),
                settled: None,
            },
        ],
        stock: vec![
            StockView {
                team: Team::Radiant,
                item: ItemId::OBSERVER_WARD,
                left: 2,
                restock_left: Ticks::new(100),
            },
            StockView {
                team: Team::Dire,
                item: ItemId::OBSERVER_WARD,
                left: 1,
                restock_left: Ticks::new(50),
            },
        ],
        glyphs: vec![
            GlyphView {
                team: Team::Radiant,
                active_for: Ticks::new(0),
                ready_after: Some(Ticks::new(0)),
                charges: Some(1),
            },
            GlyphView {
                team: Team::Dire,
                active_for: Ticks::new(0),
                ready_after: Some(Ticks::new(900)),
                charges: Some(0),
            },
        ],
        talents: vec![
            TalentView {
                slot: SlotId::of::<0>(),
                learned: Talents::default(),
                attribute_bonus: 0,
                may_learn: Some(Talents::default()),
                may_learn_attribute_bonus: Some(false),
            },
            TalentView {
                slot: SlotId::of::<5>(),
                learned: Talents::default(),
                attribute_bonus: 0,
                may_learn: Some(Talents::default()),
                may_learn_attribute_bonus: Some(false),
            },
            TalentView {
                slot: SlotId::of::<6>(),
                learned: Talents::default(),
                attribute_bonus: 0,
                may_learn: Some(Talents::default()),
                may_learn_attribute_bonus: Some(false),
            },
        ],
        aggro: vec![AggroView {
            unit: enemy_id,
            target: Some(own_id),
            swing: Some(SwingView {
                target: own_id,
                strike_in: Ticks::new(4),
            }),
            returning: false,
            held_for: Some(Ticks::new(5)),
            draw_wait: Some(Ticks::new(15)),
            engaged: true,
            aggressive: false,
            chasing: false,
        }],
        tethers: vec![TetherView {
            id: EntityId::new(90, 1),
            inflictor: Inflictor::Ability(AbilityId::MEAT_HOOK),
            viewer: Team::Dire,
            source: Some(enemy_id),
            head: None,
            spans: Vec::new(),
        }],
        lairs: vec![LairView {
            objective: ObjectiveKind::Roshan,
            lair: 0,
            fell_at: Some(Tick::new(10)),
            alive_known_by: SeenBy {
                radiant: true,
                dire: true,
            },
            falls: 1,
            predicted_respawn_at: Some(Tick::new(5000)),
        }],
        predicted_power_rune: Some(Vec2::from_ints(9000, 9000)),
        teleports: vec![TeleportView {
            slot: SlotId::of::<6>(),
            team: Team::Dire,
            building: fountain_id,
            destination: Vec2::from_ints(14000, 14000),
            ticks_left: Ticks::new(60),
            ticks_total: Ticks::new(90),
        }],
        ground_zones: vec![
            GroundZoneView {
                id: 0,
                inflictor: Inflictor::Ability(AbilityId::MACROPYRE),
                team: Team::Dire,
                at: Vec2::from_ints(14000, 14000),
                shape: ZoneShape::Circle { radius: 260 },
                host: None,
                remaining: Ticks::new(100),
                formation: Ticks::new(0),
            },
            GroundZoneView {
                id: 1,
                inflictor: Inflictor::Ability(AbilityId::MACROPYRE),
                team: Team::Dire,
                at: own_pos,
                shape: ZoneShape::Circle { radius: 260 },
                host: None,
                remaining: Ticks::new(100),
                formation: Ticks::new(0),
            },
            GroundZoneView {
                id: 2,
                inflictor: Inflictor::Ability(AbilityId::MACROPYRE),
                team: Team::Radiant,
                at: own_pos,
                shape: ZoneShape::Circle { radius: 260 },
                host: None,
                remaining: Ticks::new(75),
                formation: Ticks::new(0),
            },
        ],
        clock: dotaoss_proto::MatchClock {
            light: Some(dotaoss_proto::TimeOfDayOverride::Night),
            ..Default::default()
        },
        ..Default::default()
    };

    let rad = project_view_for_team(&view, Team::Radiant, None);
    assert_eq!(rad.viewer, Some(Team::Radiant));
    assert!(rad.unit(enemy_fog_id).is_none());

    let own = rad.unit(own_id).unwrap();
    assert_eq!(own.effects.len(), 1);
    assert_eq!(own.effects[0].id, EffectId::ILLUSION);
    assert_eq!(own.effects[0].caster, None);
    assert_eq!(own.abilities[0].cooldown_left(), Ticks::new(150));
    assert_eq!(
        own.items[0].as_ref().unwrap().cooldown_left(),
        Ticks::new(120)
    );
    assert_eq!(own.items[0].as_ref().unwrap().mute_left(), Ticks::new(90));
    assert_eq!(own.cast_rates(), Some((8500, 10000)));
    assert_eq!(
        own.vision_grant,
        Some((Team::Radiant, Fixed::from_int(300)))
    );

    assert!(own.vision_radius().is_some());
    assert_eq!(own.true_sight_radius(), Some(Fixed::from_int(500)));
    assert_eq!(own.controllable_by(), Some(1));
    assert_eq!(
        own.statuses.bits & StatusFlags::PRIVATE,
        StatusFlags::PRIVATE
    );
    assert!(own.abilities[0].level.is_some());
    assert_eq!(own.neutral, Some(neutral));
    assert_eq!(own.items[0].unwrap().rune, Some(rune));
    assert_eq!(
        own.items[0].unwrap().own.unwrap().rune_left,
        Some(Ticks::new(60))
    );
    assert_eq!(
        rad.player(SlotId::of::<0>()).unwrap().reliable_gold(),
        Some(350)
    );
    assert_eq!(rad.player(SlotId::of::<5>()).unwrap().reliable_gold(), None);
    assert!(rad.player(SlotId::of::<5>()).unwrap().abandoned);
    assert_eq!(rad.clock.light, view.clock.light);

    let enemy = rad.unit(enemy_id).unwrap();
    assert_eq!(
        (
            enemy.vision_radius(),
            enemy.true_sight_radius(),
            enemy.controllable_by()
        ),
        (None, None, None)
    );
    assert_eq!(
        enemy.statuses.bits & (StatusFlags::MUTED | StatusFlags::PRIVATE),
        StatusFlags::MUTED
    );
    let mut disclosed = neutral;
    crate::redact_neutral_runtime(&mut disclosed);
    assert_eq!(enemy.neutral, Some(disclosed));
    assert_eq!(rad.unit(enemy_ill_id).unwrap().neutral, Some(disclosed));
    assert_eq!(enemy.items[0].unwrap().rune, Some(rune));
    assert_eq!(enemy.items[0].unwrap().own, None);
    assert_eq!(
        (
            enemy.abilities[0].level,
            enemy.abilities[0].mana_cost(),
            enemy.abilities[0].range()
        ),
        (None, None, None)
    );
    assert_eq!(enemy.abilities[0].cooldown_left(), Ticks::ZERO);
    assert_eq!(enemy.abilities[0].learnable(), None);
    assert_eq!(enemy.abilities[0].charges(), 0);
    assert_eq!(enemy.abilities[0].charge_restore_left(), Ticks::ZERO);
    assert_eq!(
        enemy.items[0].as_ref().unwrap().cooldown_left(),
        Ticks::ZERO
    );
    assert_eq!(enemy.items[0].as_ref().unwrap().mute_left(), Ticks::ZERO);
    assert_eq!(
        enemy.town_portal.as_ref().unwrap().cooldown_left(),
        Ticks::ZERO
    );
    assert_eq!(enemy.town_portal.as_ref().unwrap().mute_left(), Ticks::ZERO);
    assert!(enemy.own.is_none());
    assert_eq!(enemy.cast_rates(), None);
    assert_eq!(enemy.vision_grant, None);

    // Enemy illusion tag stripped & PlayerView::unit withheld while same-side illusion is live.
    assert!(rad.unit(enemy_ill_id).unwrap().effects.is_empty());
    assert_eq!(rad.player(SlotId::of::<5>()).unwrap().unit, None);
    assert_eq!(rad.player(SlotId::of::<6>()).unwrap().unit, None);
    assert_eq!(rad.player(SlotId::of::<6>()).unwrap().seen_at, None);

    assert_eq!(rad.order_delays.len(), 1);
    assert_eq!(rad.stock.len(), 1);
    assert_eq!(rad.glyphs[1].ready_after, None);
    assert_eq!(rad.glyphs[1].charges, None);
    assert_eq!(
        rad.talents
            .iter()
            .map(|entry| entry.slot)
            .collect::<Vec<_>>(),
        [SlotId::of::<0>()]
    );
    // The enemy hero swings at a unit of Radiant: its target is told, its windup and wait are not.
    let [foe] = rad.aggro.as_slice() else {
        panic!("one aggro entry, the enemy hero's: {:?}", rad.aggro);
    };
    assert_eq!(foe.unit, enemy_id);
    assert_eq!(foe.target, Some(own_id));
    assert!(foe.engaged);
    assert_eq!(foe.swing, None);
    assert_eq!(foe.draw_wait, None);
    // Walking up to it, the target stays its own side's.
    let mut walking = view.clone();
    walking.aggro[0].engaged = false;
    let rad_walking = project_view_for_team(&walking, Team::Radiant, None);
    assert!(rad_walking.aggro.is_empty());
    // How it carries itself is on the unit, told with it, though what it walks toward is not; and a hero in
    // the fog tells nothing of it.
    let mut posing = walking.clone();
    posing.aggro[0].aggressive = true;
    posing.aggro[0].chasing = true;
    posing.aggro.push(AggroView {
        unit: enemy_fog_id,
        target: None,
        swing: None,
        returning: false,
        held_for: None,
        draw_wait: None,
        engaged: false,
        aggressive: true,
        chasing: true,
    });
    let rad_posing = project_view_for_team(&posing, Team::Radiant, None);
    let [posing_foe] = rad_posing.aggro.as_slice() else {
        panic!("the enemy in sight alone: {:?}", rad_posing.aggro);
    };
    assert_eq!(
        (
            posing_foe.unit,
            posing_foe.target,
            posing_foe.aggressive,
            posing_foe.chasing
        ),
        (enemy_id, None, true, true)
    );
    assert!(rad.tethers.is_empty());
    assert!(!rad.lairs[0].alive_known_by.dire);
    assert!(rad.lairs[0].alive_known_by.radiant);
    assert_eq!(rad.lairs[0].predicted_respawn_at, None);
    assert_eq!(rad.predicted_power_rune, None);
    assert!(rad.teleports.is_empty());
    assert_eq!(rad.ground_zones.len(), 2);
    assert_eq!(rad.ground_zones[0].id, 1);
    assert_eq!(rad.ground_zones[0].team, Team::Radiant);
    assert_eq!(
        rad.ground_zones[0].remaining,
        Ticks::new(75),
        "allied ground zone sorts first with viewer priority and preserves remaining"
    );
    assert_eq!(rad.ground_zones[1].id, 2);
    assert_eq!(rad.ground_zones[1].team, Team::Dire);
    assert_eq!(
        rad.ground_zones[1].remaining,
        Ticks::ZERO,
        "visible enemy ground zone sorts after own-side zone and redacts remaining"
    );

    // Event filtering without a view keeps only public BossFell (with killer cleared).
    let events = project_events_without_view(&[EventKind::BossFell {
        objective: dotaoss_proto::ObjectiveKind::Roshan,
        team: Some(Team::Dire),
        killer: Some(entity(30)),
    }]);
    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0],
        EventKind::BossFell {
            objective: dotaoss_proto::ObjectiveKind::Roshan,
            team: Some(Team::Dire),
            killer: None,
        }
    );
}

#[test]
fn project_view_and_events_enforce_truesight_immune_sighted_objectives_and_event_fow() {
    use dotaoss_proto::{GatheringView, GoldWhy, Order, SkippedTick, SlotOrder};

    let own_id = EntityId::new(1, 1);
    let enemy_vis_id = EntityId::new(2, 1);
    let enemy_fog_id = EntityId::new(3, 1);
    let slark_sd_id = EntityId::new(4, 1);
    let gate_id = EntityId::new(5, 1);
    let shrine_id = EntityId::new(6, 1);

    let mut own = test_hero(
        own_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    own.effects = vec![EffectView {
        id: EffectId::SHADOWRAZE,
        key: 1,
        time: None,
        stacks: None,
        caster: Some(enemy_vis_id),
        inflictor: None,
        effective_controls: 0,
    }];

    let mut enemy_vis = test_hero(
        enemy_vis_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::NAGA_SIREN,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    enemy_vis.effects = vec![EffectView {
        id: EffectId::LUNAR_BLESSING,
        key: 9,
        time: None,
        stacks: None,
        caster: Some(enemy_vis_id),
        inflictor: None,
        effective_controls: 0,
    }];

    let enemy_fog = test_hero(
        enemy_fog_id,
        Team::Dire,
        SlotId::of::<6>(),
        HeroId::LINA,
        SeenBy {
            radiant: false,
            dire: true,
        },
    );

    // Even if `seen_by` were accidentally true, an enemy wearing SHADOW_DANCE must be hidden.
    let mut slark_sd = test_hero(
        slark_sd_id,
        Team::Dire,
        SlotId::of::<7>(),
        HeroId::SLARK,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    slark_sd.effects = vec![EffectView {
        id: EffectId::SHADOW_DANCE,
        key: 2,
        time: Some(CooldownView {
            left: Ticks::new(90),
            total: Ticks::new(120),
        }),
        stacks: None,
        caster: Some(slark_sd_id),
        inflictor: None,
        effective_controls: 0,
    }];

    let mut far_gate = test_hero(
        gate_id,
        Team::Neutral,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    far_gate.kind = UnitKind::TwinGate;
    far_gate.hero = None;
    far_gate.owner = None;
    far_gate.pos = Vec2::from_ints(14000, 14000);
    far_gate.effects = vec![EffectView {
        id: EffectId::TWIN_GATE_ACTIVE,
        key: 3,
        time: Some(CooldownView {
            left: Ticks::new(60),
            total: Ticks::new(90),
        }),
        stacks: None,
        caster: None,
        inflictor: None,
        effective_controls: 0,
    }];

    let mut far_shrine = far_gate.clone();
    far_shrine.id = shrine_id;
    far_shrine.kind = UnitKind::Shrine;
    far_shrine.effects.clear();
    far_shrine.gathering = Some(GatheringView {
        side: Team::Dire,
        progress: Ticks::new(1),
        ticks: Ticks::new(10),
    });

    let raw_events = vec![
        EventKind::ItemBought {
            slot: SlotId::of::<0>(),
            item: ItemId::BLINK_DAGGER,
        },
        EventKind::ItemBought {
            slot: SlotId::of::<5>(),
            item: ItemId::BLINK_DAGGER,
        },
        EventKind::AbilityCast {
            caster: enemy_fog_id,
            ability: AbilityId::LAGUNA_BLADE,
            point: None,
            aim_end: None,
            target: None,
            facing: None,
            level: None,
            audience: None,
        },
        EventKind::Died {
            unit: enemy_vis_id,
            killer: Some(own_id),
            denied: false,
            assists: 0,
            credited_hero: Some(Box::new(own_id)),
            pose: None,
            audience: None,
        },
        EventKind::Paid {
            to: SlotId::of::<0>(),
            team: Team::Radiant,
            payment: Payment::Gold {
                amount: 250,
                gross: 250,
                why: GoldWhy::KillBounty,
            },
            from: Some(enemy_vis_id),
        },
        EventKind::Paid {
            to: SlotId::of::<5>(),
            team: Team::Dire,
            payment: Payment::Gold {
                amount: 50,
                gross: 50,
                why: GoldWhy::Assist,
            },
            from: Some(enemy_vis_id),
        },
    ];

    let mut own_player = test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, own_id);
    own_player.own_mut().neutral_offers = vec![NeutralOfferView {
        tier: 1,
        madstone: 6,
        madstone_cap: Some(10),
        crafted_tier: 0,
        recrafts: 0,
        offer_tier: Some(1),
        craft_cost: Some(6),
        artifacts: vec![ItemId::GRISGRIS],
        enchantments: Vec::new(),
        selected_artifact: None,
        selected_enchantment: None,
    }];
    let mut enemy_player = test_player(
        SlotId::of::<5>(),
        Team::Dire,
        HeroId::NAGA_SIREN,
        enemy_vis_id,
    );
    enemy_player.own_mut().neutral_offers = vec![NeutralOfferView {
        tier: 1,
        madstone: 5,
        madstone_cap: Some(10),
        crafted_tier: 1,
        recrafts: 0,
        offer_tier: None,
        craft_cost: None,
        artifacts: Vec::new(),
        enchantments: Vec::new(),
        selected_artifact: None,
        selected_enchantment: None,
    }];
    let view = WorldView {
        tick: Tick::new(100),
        viewer: None,
        units: vec![own, enemy_vis, enemy_fog, slark_sd, far_gate, far_shrine],
        players: vec![
            own_player,
            enemy_player,
            test_player(SlotId::of::<6>(), Team::Dire, HeroId::LINA, enemy_fog_id),
            test_player(SlotId::of::<7>(), Team::Dire, HeroId::SLARK, slark_sd_id),
        ],
        scans: vec![
            ScanView {
                team: Team::Radiant,
                charges: 1,
                next_charge_in: None,
                radars: Vec::new(),
            },
            ScanView {
                team: Team::Dire,
                charges: 0,
                next_charge_in: Some(Ticks::new(300)),
                radars: Vec::new(),
            },
        ],
        skipped_ticks: vec![SkippedTick {
            tick: Tick::new(99),
            events: raw_events.clone(),
        }],
        ..Default::default()
    };

    let rad = project_view_for_team(&view, Team::Radiant, None);
    assert_eq!(rad.scans.len(), 1, "only own team ScanView must survive");
    assert_eq!(rad.scans[0].team, Team::Radiant);
    assert!(
        rad.player(SlotId::of::<0>())
            .unwrap()
            .neutral_offer()
            .is_some(),
        "own NeutralOfferView must survive"
    );
    assert!(
        rad.player(SlotId::of::<5>())
            .unwrap()
            .neutral_offer()
            .is_none(),
        "enemy NeutralOfferView must be stripped"
    );
    assert!(
        rad.unit(slark_sd_id).is_none(),
        "TRUESIGHT_IMMUNE enemy wearing SHADOW_DANCE must be hidden"
    );
    assert_eq!(
        rad.unit(enemy_vis_id).unwrap().effects[0].caster,
        None,
        "opposing self-cast aura/buff caster must be scrubbed"
    );
    assert!(
        rad.unit(gate_id).unwrap().effects.is_empty(),
        "sighted_only TWIN_GATE_FX must be stripped outside own vision"
    );
    assert_eq!(
        rad.unit(shrine_id).unwrap().gathering,
        None,
        "unsighted Shrine gathering must be stripped"
    );

    let check_events = |evs: &[EventKind]| {
        assert!(evs.iter().any(|e| matches!(
            e,
            EventKind::ItemBought { slot, .. } if *slot == SlotId::of::<0>()
        )));
        assert!(
            !evs.iter().any(|e| matches!(
                e,
                EventKind::ItemBought { slot, .. } if *slot == SlotId::of::<5>()
            )),
            "enemy ItemBought must be stripped"
        );
        assert!(
            !evs.iter()
                .any(|e| matches!(e, EventKind::AbilityCast { .. })),
            "fogged enemy AbilityCast must be stripped"
        );
        assert!(
            evs.iter().any(|e| matches!(e, EventKind::Died { .. })),
            "Died preserved"
        );
        let paid: Vec<_> = evs
            .iter()
            .filter_map(|e| match e {
                EventKind::Paid { team, .. } => Some(*team),
                _ => None,
            })
            .collect();
        assert_eq!(paid, vec![Team::Radiant], "only own Paid preserved");
    };

    check_events(&rad.skipped_ticks[0].events);
    let projected_evs = project_events_for_team(&raw_events, &rad, Team::Radiant);
    check_events(&projected_evs);

    let orders_msg = ServerMsg::Orders {
        tick: Tick::new(100),
        orders: vec![
            SlotOrder::unit(
                SlotId::of::<0>(),
                None,
                Order::Move {
                    target: dotaoss_proto::NavTarget::None,
                },
                QueueMode::Now,
            ),
            SlotOrder::unit(
                SlotId::of::<5>(),
                None,
                Order::Move {
                    target: dotaoss_proto::NavTarget::None,
                },
                QueueMode::Now,
            ),
        ],
    };
    let Some(ServerMsg::Orders { orders, .. }) =
        project_msg_for_team_with_view(&orders_msg, Some(&rad), Team::Radiant)
    else {
        panic!("expected Orders");
    };
    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0].slot, SlotId::of::<0>());
}

#[test]
fn project_closes_smoke_blur_mischief_neutral_active_nonhero_died_tp_pools_and_none_view() {
    use dotaoss_proto::{Order, PoolView, SlotOrder};

    let own_id = EntityId::new(1, 1);
    let pa_blur_id = EntityId::new(2, 1);
    let smoked_id = EntityId::new(3, 1);
    let mk_id = EntityId::new(4, 1);
    let fog_creep_id = EntityId::new(5, 1);
    let far_pool_id = EntityId::new(6, 1);

    let own = test_hero(
        own_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    let mut pa = test_hero(
        pa_blur_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::PHANTOM_ASSASSIN,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    pa.effects = vec![EffectView {
        id: EffectId::BLUR_ACTIVE,
        key: 1,
        time: Some(CooldownView {
            left: Ticks::new(60),
            total: Ticks::new(60),
        }),
        stacks: None,
        caster: Some(pa_blur_id),
        inflictor: None,
        effective_controls: 0,
    }];
    let mut smoked = test_hero(
        smoked_id,
        Team::Dire,
        SlotId::of::<6>(),
        HeroId::LINA,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    smoked.effects = vec![EffectView {
        id: EffectId::RUNE_DISGUISE,
        key: 2,
        time: Some(CooldownView {
            left: Ticks::new(60),
            total: Ticks::new(60),
        }),
        stacks: None,
        caster: Some(smoked_id),
        inflictor: None,
        effective_controls: 0,
    }];
    let mut mk = test_hero(
        mk_id,
        Team::Dire,
        SlotId::of::<7>(),
        HeroId::MONKEY_KING,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    mk.effects = vec![EffectView {
        id: EffectId::MISCHIEF_TRANSFORM,
        key: 3,
        time: None,
        stacks: None,
        caster: Some(mk_id),
        inflictor: None,
        effective_controls: 0,
    }];
    let mut fog_creep = test_hero(
        fog_creep_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::LINA,
        SeenBy {
            radiant: false,
            dire: true,
        },
    );
    fog_creep.kind = UnitKind::CreepMelee;
    fog_creep.hero = None;
    fog_creep.owner = None;
    fog_creep.pos = Vec2::from_ints(14000, 14000);
    let mut far_pool = fog_creep.clone();
    far_pool.id = far_pool_id;
    far_pool.kind = UnitKind::LotusPool;
    far_pool.team = Team::Neutral;
    far_pool.seen_by = Some(SeenBy {
        radiant: true,
        dire: true,
    });

    let view = WorldView {
        tick: Tick::new(120),
        viewer: None,
        units: vec![own, pa, smoked, mk, fog_creep, far_pool],
        players: vec![
            test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, own_id),
            test_player(
                SlotId::of::<5>(),
                Team::Dire,
                HeroId::PHANTOM_ASSASSIN,
                pa_blur_id,
            ),
            test_player(SlotId::of::<6>(), Team::Dire, HeroId::LINA, smoked_id),
            test_player(SlotId::of::<7>(), Team::Dire, HeroId::MONKEY_KING, mk_id),
        ],
        pools: vec![PoolView {
            id: far_pool_id,
            lotuses: 3,
        }],
        ..Default::default()
    };

    let rad = project_view_for_team(&view, Team::Radiant, None);
    assert!(rad.unit(pa_blur_id).is_none(), "PA Blur must be hidden");
    assert!(
        rad.unit(smoked_id).is_none(),
        "Smoke of Deceit must be hidden"
    );
    assert!(
        rad.unit(mk_id).is_none(),
        "open-ground Mischief must omit MK from enemy units"
    );
    assert_eq!(
        rad.planted_trees,
        vec![PlantedTreeView {
            id: 0,
            pos: view.unit(mk_id).unwrap().pos,
            kind: dotaoss_proto::TreeKind::Ordinary,
        }],
        "open-ground Mischief must project an ordinary planted tree"
    );
    assert_eq!(
        rad.player(SlotId::of::<7>()).unwrap().unit,
        None,
        "Mischief hides pl.unit"
    );
    assert_eq!(
        rad.pools[0].lotuses, 0,
        "fogged LotusPool must not leak lotus count"
    );

    let evs = vec![
        EventKind::Died {
            unit: fog_creep_id,
            killer: None,
            denied: false,
            assists: 0,
            credited_hero: None,
            pose: None,
            audience: None,
        },
        EventKind::Teleported {
            slot: SlotId::of::<6>(),
            landed: true,
        },
        EventKind::LotusPlucked {
            pool: far_pool_id,
            unit: Some(smoked_id),
            tier: dotaoss_proto::LotusTier::Healing,
        },
    ];
    let projected = project_events_for_team(&evs, &view, Team::Radiant);
    assert!(
        projected.iter().all(|e| !matches!(
            e,
            EventKind::Died { unit, .. } if *unit == fog_creep_id
        )),
        "fogged non-hero Died must be stripped"
    );
    assert!(
        projected
            .iter()
            .all(|e| !matches!(e, EventKind::Teleported { .. })),
        "fogged enemy Teleported must be stripped"
    );
    assert!(
        projected
            .iter()
            .all(|e| !matches!(e, EventKind::LotusPlucked { .. })),
        "fogged LotusPlucked must be stripped"
    );

    // view == None must fail closed for Orders and enemy Events!
    let ord_msg = ServerMsg::Orders {
        tick: Tick::new(120),
        orders: vec![SlotOrder::unit(
            SlotId::of::<5>(),
            None,
            Order::Move {
                target: dotaoss_proto::NavTarget::None,
            },
            QueueMode::Now,
        )],
    };
    let Some(ServerMsg::Orders { orders, .. }) =
        project_msg_for_team_with_view(&ord_msg, None, Team::Radiant)
    else {
        panic!("expected Orders");
    };
    assert!(orders.is_empty(), "view == None must not leak enemy Orders");
}

#[test]
fn team_projector_freezes_fogged_level_forest_pools_masks_illusions_and_remaps_ids() {
    use crate::{CellGrid, rules};
    use dotaoss_proto::{
        MapId, MatchInfo, ObjectiveSet, Pick, PoolView, RulePreset, RuneSet, TickMode,
    };

    // Build MatchInfo with cliff (east half tier 2) and 2 static trees (one visible on low
    // ground, one behind cliff on high ground).
    let mut cells = vec![0x80u8; rules::GRID_CELLS * rules::GRID_CELLS];
    for y in 0..rules::GRID_CELLS {
        for x in (rules::GRID_CELLS / 2)..rules::GRID_CELLS {
            cells[y * rules::GRID_CELLS + x] = 0x82;
        }
    }
    let mut rle = Vec::new();
    let mut i = 0;
    while i < cells.len() {
        let v = cells[i];
        let mut run = 1u16;
        while i + usize::from(run) < cells.len()
            && cells[i + usize::from(run)] == v
            && run < u16::MAX
        {
            run += 1;
        }
        rle.push((run, v));
        i += usize::from(run);
    }
    let low_pos = CellGrid::cell_center((rules::GRID_CELLS / 2 - 2, rules::GRID_CELLS / 2));
    let high_pos = CellGrid::cell_center((rules::GRID_CELLS / 2 + 2, rules::GRID_CELLS / 2));
    let info = MatchInfo {
        match_id: 42,
        map: MapId(0),
        tick_rate: 30,
        mode: TickMode::Lockstep,
        picks: vec![
            Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::PUDGE,
            },
            Pick {
                slot: SlotId::of::<1>(),
                team: Team::Dire,
                hero: HeroId::LINA,
            },
        ],
        neutral_items: false,
        cheats: false,
        catalogue: crate::Catalogue::FULL.items(),
        rules: dotaoss_proto::MatchRules {
            pregame_ticks: Ticks::new(0),
            shop_range: 0,
            objectives: ObjectiveSet::NONE,
            runes: RuneSet::NONE,
            universal_shop: false,
            ..crate::rules_for(MapId(0), RulePreset::SoloMid)
        },
    };
    let statics = MatchGeometry::with_custom_terrain(
        &info,
        vec![low_pos, high_pos],
        rules::GRID_CELLS as u32,
        rle,
        Vec::new(),
    )
    .expect("custom cliff geometry");
    let mut proj = SideProjector::with_statics(Team::Radiant, statics);

    let own_raw = EntityId::new(100, 2);
    let enemy_raw = EntityId::new(200, 3);
    let enemy_ill_raw = EntityId::new(201, 3);
    let pool_raw = EntityId::new(300, 1);

    let mut own = test_hero(
        own_raw,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        SeenBy {
            radiant: true,
            dire: false,
        },
    );
    own.pos = low_pos;
    own.effects.clear();
    own.action = None;
    let mut enemy_fog = test_hero(
        enemy_raw,
        Team::Dire,
        SlotId::of::<1>(),
        HeroId::LINA,
        SeenBy {
            radiant: false,
            dire: true,
        },
    );
    enemy_fog.pos = high_pos;
    enemy_fog.level = 5;
    enemy_fog.effects.clear();
    enemy_fog.action = None;
    let mut pool_u = enemy_fog.clone();
    pool_u.id = pool_raw;
    pool_u.kind = UnitKind::LotusPool;
    pool_u.team = Team::Neutral;
    pool_u.hero = None;
    pool_u.owner = None;
    pool_u.seen_by = Some(SeenBy {
        radiant: true,
        dire: true,
    });

    let mut pl0 = test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, own_raw);
    pl0.level = 1;
    let mut pl1 = test_player(SlotId::of::<1>(), Team::Dire, HeroId::LINA, enemy_raw);
    pl1.level = 5;

    // Tick 1: enemy is unseen in fog on high ground; both trees are felled and high tree planted.
    // High-ground tree & pool are behind the cliff despite being within 1800 circle radius!
    let snap1 = WorldView {
        tick: Tick::new(1),
        clock: dotaoss_proto::MatchClock {
            game: 1,
            ..Default::default()
        },
        viewer: None,
        units: vec![own.clone(), enemy_fog.clone(), pool_u.clone()],
        players: vec![pl0.clone(), pl1.clone()],
        felled_trees: vec![0, 1],
        planted_trees: vec![
            PlantedTreeView {
                id: 1,
                pos: low_pos,
                kind: dotaoss_proto::TreeKind::Ordinary,
            },
            PlantedTreeView {
                id: 2,
                pos: high_pos,
                kind: dotaoss_proto::TreeKind::Ordinary,
            },
        ],
        pools: vec![PoolView {
            id: pool_raw,
            lotuses: 4,
        }],
        ..Default::default()
    };
    let msg1 = proj
        .project_msg(&ServerMsg::Spectate(Box::new(FullRecord {
            tick: snap1.tick,
            view: snap1,
            events: Vec::new(),
        })))
        .expect("projected tick");
    let ServerMsg::Tick(rec1) = &msg1 else {
        panic!("expected Tick");
    };
    let v1 = &rec1.view;
    assert_eq!(
        v1.felled_trees,
        vec![0],
        "high-ground felled tree behind cliff must not leak"
    );
    assert_eq!(
        v1.planted_trees.iter().map(|t| t.pos).collect::<Vec<_>>(),
        vec![low_pos],
        "high-ground planted tree behind cliff must not leak"
    );
    assert_eq!(
        v1.pools[0].lotuses, 0,
        "high-ground pool behind cliff must not leak lotuses"
    );
    let dire_pl1 = v1.player(SlotId::of::<1>()).unwrap();
    assert_eq!(dire_pl1.level, 1, "unseen enemy level must stay 1");
    assert_eq!(
        dire_pl1.seen_at, None,
        "never-seen enemy seen_at must be None"
    );
    // Every surviving entity ID must be remapped to generation 0!
    assert!(
        v1.units
            .iter()
            .all(|u| u.id.generation() == 0 && u.id != own_raw)
    );
    assert!(rec1.events.is_empty());

    // Tick 2: enemy hero + illusion appear on low ground; illusion wears real hero's sheet (level 7).
    let mut enemy_vis = enemy_fog.clone();
    enemy_vis.pos = low_pos;
    enemy_vis.level = 7;
    enemy_vis.seen_by = Some(SeenBy {
        radiant: true,
        dire: true,
    });
    let mut enemy_ill = test_hero(
        enemy_ill_raw,
        Team::Dire,
        SlotId::of::<1>(),
        HeroId::LINA,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    enemy_ill.pos = low_pos;
    enemy_ill.level = 4; // stale spawn level -> wear_sheet must copy visible real hero's level 7!
    enemy_ill.action = None;
    enemy_ill.effects.push(EffectView {
        id: EffectId::TIMED_LIFE,
        key: 9,
        time: Some(CooldownView {
            left: Ticks::new(137),
            total: Ticks::new(180),
        }),
        stacks: None,
        caster: None,
        inflictor: Some(Inflictor::Item(ItemId(221))),
        effective_controls: 0,
    });
    pl1.level = 7;
    let snap2 = WorldView {
        tick: Tick::new(2),
        clock: dotaoss_proto::MatchClock {
            game: 2,
            ..Default::default()
        },
        viewer: None,
        units: vec![own.clone(), enemy_vis, enemy_ill, pool_u.clone()],
        players: vec![pl0.clone(), pl1.clone()],
        ..Default::default()
    };
    let msg2 = proj
        .project_msg(&ServerMsg::Spectate(Box::new(FullRecord {
            tick: snap2.tick,
            view: snap2,
            events: Vec::new(),
        })))
        .expect("projected tick");
    let ServerMsg::Tick(rec2) = &msg2 else {
        panic!("expected Tick");
    };
    let v2 = &rec2.view;
    assert_eq!(v2.player(SlotId::of::<1>()).unwrap().level, 7);
    assert_eq!(
        v2.player(SlotId::of::<1>()).unwrap().seen_at,
        Some(Tick::new(2))
    );
    assert_eq!(
        v2.player(SlotId::of::<1>()).unwrap().unit,
        None,
        "illusion masks pl.unit"
    );
    let ill_remapped = proj.remapped_id(enemy_ill_raw).expect("remapped illusion");
    assert_eq!(
        v2.unit(ill_remapped).unwrap().level,
        7,
        "wear_sheet must mask visible enemy illusion with real hero's sheet"
    );
    let illusion = v2.unit(ill_remapped).unwrap();
    assert!(!illusion.is_illusion);
    assert!(
        illusion
            .effects
            .iter()
            .all(|effect| effect.id != EffectId::TIMED_LIFE)
    );
    assert!(rec2.events.is_empty());

    // At the first bloom the enemy returns to fog and levels up to 9.
    // Its level stays frozen at 7 while the fogged lotus count gains one.
    enemy_fog.level = 9;
    pl1.level = 9;
    let snap3 = WorldView {
        tick: Tick::new(crate::POOL_GROWTH.first),
        clock: dotaoss_proto::MatchClock {
            game: crate::POOL_GROWTH.first as i32,
            ..Default::default()
        },
        viewer: None,
        units: vec![own, enemy_fog, pool_u],
        players: vec![pl0, pl1],
        pools: vec![PoolView {
            id: pool_raw,
            lotuses: 5,
        }],
        ..Default::default()
    };
    let msg3 = proj
        .project_msg(&ServerMsg::Spectate(Box::new(FullRecord {
            tick: snap3.tick,
            view: snap3,
            events: Vec::new(),
        })))
        .expect("projected tick");
    let ServerMsg::Tick(rec3) = &msg3 else {
        panic!("expected Tick");
    };
    let v3 = &rec3.view;
    assert_eq!(
        v3.player(SlotId::of::<1>()).unwrap().level,
        7,
        "fogged enemy level must stay frozen at last seen level"
    );
    assert_eq!(
        v3.player(SlotId::of::<1>()).unwrap().seen_at,
        Some(Tick::new(2))
    );
    assert_eq!(v3.pools[0].lotuses, 1, "only the scheduled bloom is known");
}

#[test]
fn enemy_teleport_to_fogged_enemy_tower_is_hidden_in_view_and_events() {
    let own_id = EntityId::new(1, 1);
    let enemy_id = EntityId::new(2, 1);
    let tower_id = EntityId::new(3, 1);
    let ward_id = EntityId::new(4, 1);

    let mut own = test_hero(
        own_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        SeenBy {
            radiant: true,
            dire: false,
        },
    );
    own.pos = Vec2::from_ints(2000, 2000);
    own.set_vision_radius(Some(Fixed::from_int(1800)));

    let mut enemy_fog = test_hero(
        enemy_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::LINA,
        SeenBy {
            radiant: false,
            dire: true,
        },
    );
    enemy_fog.pos = Vec2::from_ints(14000, 14000);

    // Enemy tower is always present in `view.units` (static building on minimap),
    // even when completely inside fog of war!
    let mut dire_tower = test_hero(
        tower_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::LINA,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    dire_tower.kind = UnitKind::Tower;
    dire_tower.hero = None;
    dire_tower.owner = None;
    dire_tower.pos = Vec2::from_ints(13500, 13500);
    dire_tower.set_vision_radius(Some(Fixed::from_int(1900)));

    let tp = TeleportView {
        slot: SlotId::of::<5>(),
        team: Team::Dire,
        building: tower_id,
        destination: Vec2::from_ints(13400, 13400),
        ticks_left: Ticks::new(45),
        ticks_total: Ticks::new(90),
    };
    let raw_fog = WorldView {
        tick: Tick::new(100),
        viewer: None,
        units: vec![own.clone(), enemy_fog.clone(), dire_tower.clone()],
        players: vec![
            test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, own_id),
            test_player(SlotId::of::<5>(), Team::Dire, HeroId::LINA, enemy_id),
        ],
        teleports: vec![tp],
        ..Default::default()
    };

    let mut proj = SideProjector::for_replay(Team::Radiant);
    let projected = proj.project_view(&raw_fog);
    assert!(
        projected.teleports.is_empty(),
        "enemy TP to a fogged enemy tower must be hidden even though the tower is in units"
    );
    let events = proj.project_events(&[EventKind::Teleported {
        slot: SlotId::of::<5>(),
        landed: true,
    }]);
    assert!(
        events.is_empty(),
        "Teleported event for a fogged enemy tower TP must be stripped"
    );
    // Stateless event projector must agree.
    let stateless_ev = project_events_for_team(
        &[EventKind::Teleported {
            slot: SlotId::of::<5>(),
            landed: true,
        }],
        &raw_fog,
        Team::Radiant,
    );
    assert!(
        stateless_ev.is_empty(),
        "stateless project_events_for_team must strip fogged enemy tower Teleported"
    );

    // Once Radiant has vision over the tower/landing spot (e.g. observer ward), both show.
    let mut ward = test_hero(
        ward_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        SeenBy {
            radiant: true,
            dire: false,
        },
    );
    ward.kind = UnitKind::Ward;
    ward.hero = None;
    ward.pos = tp.destination;
    ward.set_vision_radius(Some(Fixed::from_int(1600)));
    let raw_seen = WorldView {
        tick: Tick::new(101),
        units: vec![own, enemy_fog, dire_tower, ward],
        ..raw_fog
    };
    let projected_seen = proj.project_view(&raw_seen);
    assert_eq!(
        projected_seen.teleports.len(),
        1,
        "enemy TP to a sighted enemy tower must be visible"
    );
    let events_seen = proj.project_events(&[EventKind::Teleported {
        slot: SlotId::of::<5>(),
        landed: true,
    }]);
    assert_eq!(
        events_seen.len(),
        1,
        "Teleported event for a sighted enemy tower TP must be shown"
    );

    let mut raw_ended = raw_seen;
    raw_ended.tick = raw_ended.tick.next().unwrap();
    raw_ended.teleports.clear();
    assert_eq!(proj.project_view(&raw_ended).tick, raw_ended.tick);
    let cancelled = EventKind::Teleported {
        slot: SlotId::of::<5>(),
        landed: false,
    };
    assert_eq!(
        proj.project_events(std::slice::from_ref(&cancelled)),
        std::slice::from_ref(&cancelled)
    );

    raw_ended.tick = raw_ended.tick.next().unwrap();
    raw_ended.teleports.push(tp);
    assert_eq!(proj.project_view(&raw_ended).tick, raw_ended.tick);
    raw_ended.tick = raw_ended.tick.next().unwrap();
    raw_ended.teleports.clear();
    raw_ended.units.retain(|unit| unit.id != ward_id);
    assert_eq!(proj.project_view(&raw_ended).tick, raw_ended.tick);
    assert!(
        proj.project_events(&[cancelled]).is_empty(),
        "an earlier sighting must not disclose a cancellation once the landing is fogged"
    );
}

#[test]
fn fogged_lotus_grown_and_pool_next_in_and_watcher_team_capture_do_not_leak() {
    use dotaoss_proto::PoolView;

    let own_id = EntityId::new(1, 1);
    let pool_id = EntityId::new(10, 1);
    let watcher_id = EntityId::new(11, 1);
    let outpost_id = EntityId::new(12, 1);

    let mut own = test_hero(
        own_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        SeenBy {
            radiant: true,
            dire: false,
        },
    );
    own.pos = Vec2::from_ints(1000, 1000);
    own.set_vision_radius(Some(Fixed::from_int(1800)));

    let mut pool_u = own.clone();
    pool_u.id = pool_id;
    pool_u.kind = UnitKind::LotusPool;
    pool_u.team = Team::Neutral;
    pool_u.hero = None;
    pool_u.owner = None;
    pool_u.pos = Vec2::from_ints(1200, 1000);
    pool_u.set_vision_radius(Some(Fixed::ZERO));
    pool_u.vision_grant = None;
    pool_u.effects.clear();
    pool_u.seen_by = Some(SeenBy {
        radiant: true,
        dire: true,
    });

    let mut watcher_u = pool_u.clone();
    watcher_u.id = watcher_id;
    watcher_u.kind = UnitKind::Watcher;
    watcher_u.team = Team::Dire;
    watcher_u.lit_for = Some(Team::Dire);
    watcher_u.pos = Vec2::from_ints(14000, 14000);

    let mut outpost_u = pool_u.clone();
    outpost_u.id = outpost_id;
    outpost_u.kind = UnitKind::Outpost;
    outpost_u.team = Team::Dire;
    outpost_u.pos = Vec2::from_ints(14500, 14500);

    let mut proj = SideProjector::for_replay(Team::Radiant);

    // Tick 1: Radiant sees pool FULL (6 lotuses), Watcher is fogged Dire.
    let raw1 = WorldView {
        tick: Tick::new(100),
        viewer: None,
        units: vec![
            own.clone(),
            pool_u.clone(),
            watcher_u.clone(),
            outpost_u.clone(),
        ],
        players: vec![test_player(
            SlotId::of::<0>(),
            Team::Radiant,
            HeroId::PUDGE,
            own_id,
        )],
        pools: vec![PoolView {
            id: pool_id,
            lotuses: crate::POOL_MAX_LOTUSES,
        }],
        ..Default::default()
    };
    let v1 = proj.project_view(&raw1);
    assert_eq!(v1.pools[0].lotuses, crate::POOL_MAX_LOTUSES);
    let w_remapped = proj.remapped_id(watcher_id).expect("watcher mapped");
    let w_view = v1.unit(w_remapped).expect("watcher present");
    assert_eq!(
        w_view.team,
        Team::Neutral,
        "fogged enemy Watcher must not leak capturing team via UnitView::team"
    );
    assert_eq!(w_view.lit_for, None);

    // Watcher capture in fog must be stripped, while Outpost capture remains public.
    let cap_evs = proj.project_events(&[
        EventKind::Captured {
            unit: watcher_id,
            team: Team::Dire,
            by: None,
        },
        EventKind::Captured {
            unit: outpost_id,
            team: Team::Dire,
            by: None,
        },
    ]);
    assert_eq!(
        cap_evs.len(),
        1,
        "fogged enemy Watcher Captured must be stripped while Outpost Captured stays public"
    );

    // Tick 2: Radiant moves away; enemy plucks full pool in fog (5 lotuses).
    own.pos = Vec2::from_ints(9000, 9000);
    let raw2 = WorldView {
        tick: Tick::new(101),
        viewer: None,
        units: vec![own, pool_u, watcher_u, outpost_u],
        players: vec![test_player(
            SlotId::of::<0>(),
            Team::Radiant,
            HeroId::PUDGE,
            own_id,
        )],
        pools: vec![PoolView {
            id: pool_id,
            lotuses: crate::POOL_MAX_LOTUSES - 1,
        }],
        ..Default::default()
    };
    let v2 = proj.project_view(&raw2);
    assert_eq!(v2.pools[0].lotuses, crate::POOL_MAX_LOTUSES);
}

#[test]
fn illusion_fog_and_levelup_and_handle_order_do_not_leak_real_hero() {
    let own_id = EntityId::new(1, 1);
    let real_id = EntityId::new(2, 1);
    let ill1_id = EntityId::new(500, 2);
    let ill2_id = EntityId::new(501, 2);

    let mut own = test_hero(
        own_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        SeenBy {
            radiant: true,
            dire: false,
        },
    );
    own.pos = Vec2::from_ints(1000, 1000);
    own.effects.clear();

    let mut real = test_hero(
        real_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::LINA,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    real.pos = Vec2::from_ints(1200, 1000);
    real.effects.clear();

    let mut ill1 = test_hero(
        ill1_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::LINA,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    ill1.pos = Vec2::from_ints(1250, 1000);
    ill1.effects.retain(|e| e.id == EffectId::ILLUSION);

    let mut ill2 = ill1.clone();
    ill2.id = ill2_id;
    ill2.pos = Vec2::from_ints(1300, 1000);

    let pl0 = test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, own_id);
    let pl5 = test_player(SlotId::of::<5>(), Team::Dire, HeroId::LINA, real_id);

    let mut proj = SideProjector::for_replay(Team::Radiant);

    // Tick 1: real + 2 illusions visible together.
    let raw1 = WorldView {
        tick: Tick::new(10),
        viewer: None,
        units: vec![own.clone(), real.clone(), ill1.clone(), ill2.clone()],
        players: vec![pl0.clone(), pl5.clone()],
        ..Default::default()
    };
    let v1 = proj.project_view(&raw1);
    assert_eq!(v1.player(SlotId::of::<5>()).unwrap().unit, None);
    let real_local_t1 = proj.remapped_id(real_id).expect("real mapped");
    let ill1_local_t1 = proj.remapped_id(ill1_id).expect("ill1 mapped");
    let ill2_local_t1 = proj.remapped_id(ill2_id).expect("ill2 mapped");

    // LevelUp while disguised must emit for ALL visible bodies in the disguise group, sorted
    // by remapped handle (not only for real_id!).
    let lv_evs = proj.project_events(&[EventKind::LevelUp {
        unit: real_id,
        level: 8,
    }]);
    let lv_units: Vec<EntityId> = lv_evs
        .iter()
        .filter_map(|e| match *e {
            EventKind::LevelUp { unit, level: 8 } => Some(unit),
            _ => None,
        })
        .collect();
    let mut expected_lv = vec![real_local_t1, ill1_local_t1, ill2_local_t1];
    expected_lv.sort_unstable();
    assert_eq!(
        lv_units, expected_lv,
        "disguised enemy LevelUp must emit for every visible body in sorted remapped handle order"
    );

    // Tick 2: both illusions walk into fog while still alive in raw.units, real stays visible.
    // The real hero's local handle must not rotate when illusions merely step into fog, and
    // its seat names it as the side sees it alone.
    let mut ill1_fog = ill1.clone();
    ill1_fog.seen_by = Some(SeenBy {
        radiant: false,
        dire: true,
    });
    let mut ill2_fog = ill2.clone();
    ill2_fog.seen_by = Some(SeenBy {
        radiant: false,
        dire: true,
    });
    let raw2 = WorldView {
        tick: Tick::new(11),
        viewer: None,
        units: vec![own.clone(), real.clone(), ill1_fog, ill2_fog],
        players: vec![pl0.clone(), pl5.clone()],
        ..Default::default()
    };
    let v2 = proj.project_view(&raw2);
    assert_eq!(
        v2.player(SlotId::of::<5>()).unwrap().unit,
        Some(real_local_t1),
        "pl.unit names the real hero once the side sees no illusion of it, whatever stands in fog"
    );
    assert_eq!(
        proj.remapped_id(real_id),
        Some(real_local_t1),
        "real hero handle must not rotate merely because illusions stepped into fog"
    );

    // Tick 3: Monkey King under MISCHIEF_TRANSFORM must NOT emit EventKind::LevelUp!
    let mut mk = real.clone();
    mk.hero = Some(HeroId::MONKEY_KING);
    mk.pos = own.pos + Vec2::from_ints(300, 0);
    mk.effects.push(EffectView {
        id: EffectId::MISCHIEF_TRANSFORM,
        key: 5,
        time: None,
        stacks: None,
        caster: Some(real_id),
        inflictor: None,
        effective_controls: 0,
    });
    let raw3 = WorldView {
        tick: Tick::new(12),
        viewer: None,
        units: vec![own.clone(), mk],
        players: vec![pl0.clone(), pl5.clone()],
        ..Default::default()
    };
    assert_eq!(proj.project_view(&raw3).tick, raw3.tick);
    let mk_lv = proj.project_events(&[EventKind::LevelUp {
        unit: real_id,
        level: 9,
    }]);
    assert!(
        mk_lv.is_empty(),
        "LevelUp must be suppressed while enemy hero is disguised by MISCHIEF_TRANSFORM"
    );

    // Across 16 independent disguise rotations, real hero (lowest raw idx=2) must NOT always
    // receive the minimum local EntityId among itself + 2 illusions (idx=500, 501).
    let mut real_was_not_min = false;
    for round in 0..16u32 {
        let r_id = EntityId::new(2, 1);
        let i1_id = EntityId::new(500 + round * 2, 2);
        let i2_id = EntityId::new(501 + round * 2, 2);
        let mut r = real.clone();
        r.id = r_id;
        let mut a = ill1.clone();
        a.id = i1_id;
        let mut b = ill2.clone();
        b.id = i2_id;
        let snap = WorldView {
            tick: Tick::new(20 + round),
            viewer: None,
            units: vec![own.clone(), r, a, b],
            players: vec![
                pl0.clone(),
                test_player(SlotId::of::<5>(), Team::Dire, HeroId::LINA, r_id),
            ],
            ..Default::default()
        };
        assert_eq!(proj.project_view(&snap).tick, snap.tick);
        let lr = proj.remapped_id(r_id).unwrap().index();
        let la = proj.remapped_id(i1_id).unwrap().index();
        let lb = proj.remapped_id(i2_id).unwrap().index();
        if lr > la.min(lb) {
            real_was_not_min = true;
            break;
        }
    }
    assert!(
        real_was_not_min,
        "fresh local EntityId assignment must shuffle disguised handles, not sort by raw EntityId"
    );
}

#[test]
fn fail_closed_project_events_remaps_ids_and_reflection_died_is_hidden() {
    let raw_tower = EntityId::new(777, 4);
    let mut proj = SideProjector::for_replay(Team::Radiant);
    // Before any snapshot, StructureDestroyed still carries an EntityId and MUST be remapped.
    let pre = proj.project_events(&[EventKind::StructureDestroyed {
        unit: raw_tower,
        team: Team::Dire,
        kind: UnitKind::Tower,
        lane: Some(0),
        tier: Some(1),
        ranged: None,
    }]);
    assert_eq!(pre.len(), 1);
    let EventKind::StructureDestroyed { unit, .. } = pre[0] else {
        panic!("expected StructureDestroyed");
    };
    assert_eq!(
        unit.generation(),
        0,
        "pre-snapshot project_events must still remap EntityIds to generation 0"
    );
    assert_ne!(unit, raw_tower);

    // A fogged REFLECTION_ILLUSION-only enemy hero must NOT leak as a public real hero death.
    let own_id = EntityId::new(1, 1);
    let refl_id = EntityId::new(888, 2);
    let own = test_hero(
        own_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        SeenBy {
            radiant: true,
            dire: false,
        },
    );
    let mut refl = test_hero(
        refl_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::LINA,
        SeenBy {
            radiant: false,
            dire: true,
        },
    );
    refl.effects = vec![EffectView {
        id: EffectId::REFLECTION_ILLUSION,
        key: 1,
        time: Some(CooldownView {
            left: Ticks::new(30),
            total: Ticks::new(150),
        }),
        stacks: None,
        caster: None,
        inflictor: None,
        effective_controls: 0,
    }];
    let raw = WorldView {
        tick: Tick::new(50),
        viewer: None,
        units: vec![own, refl],
        players: vec![test_player(
            SlotId::of::<0>(),
            Team::Radiant,
            HeroId::PUDGE,
            own_id,
        )],
        ..Default::default()
    };
    assert_eq!(proj.project_view(&raw).tick, raw.tick);
    let died = proj.project_events(&[EventKind::Died {
        unit: refl_id,
        killer: None,
        denied: false,
        assists: 0,
        credited_hero: None,
        pose: None,
        audience: None,
    }]);
    assert!(
        died.is_empty(),
        "fogged REFLECTION_ILLUSION death must not leak as a public real hero death"
    );
}

#[test]
fn a1_disguised_enemy_damage_heal_and_miss_do_not_unmask_real_hero() {
    let mut proj = SideProjector::for_replay(Team::Radiant);
    let own_id = EntityId::new(1, 1);
    let enemy_id = EntityId::new(2, 1);
    let ill_id = EntityId::new(3, 1);
    let own = test_hero(
        own_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    let mut enemy_real = test_hero(
        enemy_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::LINA,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    enemy_real.effects.clear();
    let enemy_ill = test_hero(
        ill_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::LINA,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    let fog_id = EntityId::new(4, 1);
    let fog_enemy = test_hero(
        fog_id,
        Team::Dire,
        SlotId::of::<6>(),
        HeroId::AXE,
        SeenBy {
            radiant: false,
            dire: true,
        },
    );
    let raw = WorldView {
        tick: Tick::new(20),
        viewer: None,
        units: vec![own, enemy_real, enemy_ill, fog_enemy],
        players: vec![
            test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, own_id),
            test_player(SlotId::of::<5>(), Team::Dire, HeroId::LINA, enemy_id),
            test_player(SlotId::of::<6>(), Team::Dire, HeroId::AXE, fog_id),
        ],
        ..Default::default()
    };
    let projected_view = proj.project_view(&raw);
    assert_eq!(projected_view.tick, raw.tick);
    // While the enemy hero and its disguising illusion are both visible, `PlayerView::unit`
    // stays redacted so combat events carrying opaque side-local handles never unmask which
    // visible body is the real hero (matching live `Match::side()` and Dota 7.42a damage callbacks).
    assert_eq!(
        projected_view
            .player(SlotId::of::<5>())
            .expect("dire player")
            .unit,
        None,
        "disguised enemy seat unit must be hidden in PlayerView"
    );
    let enemy_alias = proj.remapped_id(enemy_id).expect("visible enemy alias");
    let ill_alias = proj.remapped_id(ill_id).expect("visible illusion alias");
    let own_alias = proj.remapped_id(own_id).expect("own alias");
    assert_ne!(enemy_alias, enemy_id, "enemy alias must be opaque");
    assert_ne!(ill_alias, ill_id, "illusion alias must be opaque");
    assert!(
        projected_view
            .units
            .iter()
            .filter(|u| u.team == Team::Dire)
            .all(|u| !u.is_illusion),
        "disguising illusion must not be flagged as illusion to the enemy"
    );

    let projected = proj.project_events(&[
        EventKind::Damaged {
            source: Some(enemy_id),
            target: own_id,
            amount: 80,
            kind: dotaoss_proto::DamageKind::Physical,
            inflictor: None,
            removal: false,
            critical: false,
        },
        EventKind::Healed {
            source: Some(enemy_id),
            target: own_id,
            amount: 20,
            mana: 0,
            inflictor: None,
        },
        EventKind::Missed {
            source: Some(enemy_id),
            target: own_id,
        },
        // Events targeting visible disguised bodies are delivered using their opaque side-local
        // aliases (matching live `Match::side()` and Workshop damage callbacks).
        EventKind::Damaged {
            source: Some(own_id),
            target: ill_id,
            amount: 50,
            kind: dotaoss_proto::DamageKind::Magical,
            inflictor: Some(Inflictor::Ability(AbilityId::MEAT_HOOK)),
            removal: false,
            critical: false,
        },
        // Fogged enemy source must be scrubbed to None (with inflictor hidden), and events
        // targeting a fogged enemy must be dropped.
        EventKind::Damaged {
            source: Some(fog_id),
            target: own_id,
            amount: 35,
            kind: dotaoss_proto::DamageKind::Magical,
            inflictor: Some(Inflictor::Ability(AbilityId::LIGHT_STRIKE_ARRAY)),
            removal: false,
            critical: false,
        },
        EventKind::Damaged {
            source: Some(own_id),
            target: fog_id,
            amount: 40,
            kind: dotaoss_proto::DamageKind::Physical,
            inflictor: None,
            removal: false,
            critical: false,
        },
    ]);
    assert_eq!(
        projected.len(),
        5,
        "visible body events kept with opaque aliases; fogged enemy target dropped: {projected:?}"
    );
    assert!(matches!(
        projected[0],
        EventKind::Damaged { source: None, target, .. } if target == own_alias
    ));
    assert!(matches!(
        projected[1],
        EventKind::Healed { source: None, target, .. } if target == own_alias
    ));
    assert!(matches!(
        projected[2],
        EventKind::Missed { source: None, target } if target == own_alias
    ));
    assert!(matches!(
        projected[3],
        EventKind::Damaged { source: Some(s), target, .. } if s == own_alias && target == ill_alias
    ));
    assert!(matches!(
        projected[4],
        EventKind::Damaged {
            source: None,
            target,
            inflictor: Some(Inflictor::Ability(AbilityId::LIGHT_STRIKE_ARRAY)),
            ..
        } if target == own_alias
    ));
}

#[test]
fn a4_enemy_autocast_on_and_non_nominal_mana_costs_are_scrubbed() {
    let own_id = EntityId::new(1, 1);
    let enemy_id = EntityId::new(2, 1);
    let mut own = test_hero(
        own_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::KUNKKA,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    own.abilities = vec![
        AbilityView {
            id: AbilityId::TIDEBRINGER,
            level: Some(4),
            max_level: 4,
            aim: Aim::Unit,
            passive: false,
            on: true,
            own: Some(OwnAbilityView {
                mana_cost: 0,
                range: Some(0),
                enabled: true,
                ..Default::default()
            }),
        },
        AbilityView {
            id: AbilityId::STORM_BOLT,
            level: Some(4),
            max_level: 4,
            aim: Aim::Unit,
            passive: false,
            on: false,
            own: Some(OwnAbilityView {
                mana_cost: 82,
                range: Some(600),
                enabled: true,
                ..Default::default()
            }),
        },
    ];
    own.town_portal.as_mut().unwrap().set_mana_cost(55);

    let mut enemy = test_hero(
        enemy_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::LESHRAC,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    enemy.effects.clear();
    enemy.abilities = vec![
        AbilityView {
            id: AbilityId::TIDEBRINGER,
            level: Some(4),
            max_level: 4,
            aim: Aim::Unit,
            passive: false,
            on: true,
            own: Some(OwnAbilityView {
                mana_cost: 0,
                range: Some(0),
                enabled: true,
                ..Default::default()
            }),
        },
        AbilityView {
            id: AbilityId::PULSE_NOVA,
            level: Some(3),
            max_level: 3,
            aim: Aim::Own,
            passive: false,
            on: true,
            own: Some(OwnAbilityView {
                mana_cost: 50,
                range: Some(0),
                enabled: true,
                ..Default::default()
            }),
        },
        AbilityView {
            id: AbilityId::STORM_BOLT,
            level: Some(4),
            max_level: 4,
            aim: Aim::Unit,
            passive: false,
            on: false,
            own: Some(OwnAbilityView {
                mana_cost: 82,
                range: Some(600),
                enabled: true,
                ..Default::default()
            }),
        },
    ];
    enemy.town_portal.as_mut().unwrap().set_mana_cost(55);

    let raw = WorldView {
        tick: Tick::new(50),
        viewer: None,
        units: vec![own, enemy],
        players: vec![
            test_player(SlotId::of::<0>(), Team::Radiant, HeroId::KUNKKA, own_id),
            test_player(SlotId::of::<5>(), Team::Dire, HeroId::LESHRAC, enemy_id),
        ],
        ..Default::default()
    };
    let rad = project_view_for_team(&raw, Team::Radiant, None);
    let own_v = rad.unit(own_id).unwrap();
    assert!(own_v.abilities[0].on, "own autocast state must remain");
    assert_eq!(
        own_v.abilities[1].mana_cost(),
        Some(82),
        "own reduced ability mana_cost must remain"
    );
    assert_eq!(
        own_v.town_portal.as_ref().unwrap().mana_cost(),
        55,
        "own reduced item mana_cost must remain"
    );

    let en_v = rad.unit(enemy_id).unwrap();
    assert!(
        !en_v.abilities[0].on,
        "enemy autocast Tidebringer ab.on must be cleared"
    );
    assert!(
        en_v.abilities[1].on,
        "enemy public toggle Pulse Nova ab.on must be preserved"
    );
    assert_eq!(
        en_v.abilities[2].mana_cost(),
        None,
        "enemy ability mana_cost must be withheld"
    );
    assert_eq!(
        en_v.town_portal.as_ref().unwrap().own,
        None,
        "enemy item own must be withheld"
    );
}

#[test]
fn team_ping_never_reaches_the_opposing_team() {
    use dotaoss_proto::{Audience, Body, Heard, Line, Ping, PingAt, PingKind, Speaker};
    let raw = WorldView {
        tick: Tick::new(20),
        players: vec![test_player(
            SlotId::of::<0>(),
            Team::Radiant,
            HeroId::PUDGE,
            EntityId::new(9, 1),
        )],
        ..Default::default()
    };
    let ping = ServerMsg::Heard(Heard {
        tick: Some(raw.tick),
        from: Speaker::Seat(SlotId::of::<0>()),
        line: Line {
            to: Audience::Team,
            body: Body::Ping(Ping {
                kind: PingKind::Regular,
                at: PingAt::Spot(Vec2::ZERO),
            }),
        },
    });
    let mut opponent = SideProjector::for_replay(Team::Dire);
    assert_eq!(opponent.project_view(&raw).tick, raw.tick);
    assert_eq!(opponent.project_msg(&ping), None);
    let mut teammate = SideProjector::for_replay(Team::Radiant);
    assert_eq!(teammate.project_view(&raw).tick, raw.tick);
    assert_eq!(teammate.project_msg(&ping), Some(ping));
}

#[test]
fn team_projection_drops_an_out_of_bounds_ping() {
    use dotaoss_proto::{Audience, Body, Heard, Line, Ping, PingAt, PingKind, Speaker};
    let raw = WorldView {
        tick: Tick::new(20),
        players: vec![test_player(
            SlotId::of::<0>(),
            Team::Radiant,
            HeroId::PUDGE,
            EntityId::new(9, 1),
        )],
        ..Default::default()
    };
    let ping = ServerMsg::Heard(Heard {
        tick: Some(raw.tick),
        from: Speaker::Seat(SlotId::of::<0>()),
        line: Line {
            to: Audience::Team,
            body: Body::Ping(Ping {
                kind: PingKind::Regular,
                at: PingAt::Spot(Vec2::from_ints(-1, 0)),
            }),
        },
    });
    let mut projector = SideProjector::for_replay(Team::Radiant);
    assert_eq!(projector.project_view(&raw).tick, raw.tick);
    assert_eq!(projector.project_msg(&ping), None);
    assert_eq!(
        project_msg_for_team_with_view(&ping, Some(&raw), Team::Radiant),
        None
    );
}

#[test]
fn team_unit_ping_uses_the_visible_handle_and_drops_it_after_fog() {
    use dotaoss_proto::{Audience, Body, Heard, Line, Ping, PingAt, PingKind, Speaker};
    let id = EntityId::new(52, 7);
    let mut raw = WorldView {
        tick: Tick::new(20),
        units: vec![test_hero(
            id,
            Team::Dire,
            SlotId::of::<5>(),
            HeroId::SVEN,
            SeenBy {
                radiant: true,
                dire: true,
            },
        )],
        players: vec![test_player(
            SlotId::of::<0>(),
            Team::Radiant,
            HeroId::PUDGE,
            EntityId::new(9, 1),
        )],
        ..Default::default()
    };
    let ping = |tick| {
        ServerMsg::Heard(Heard {
            tick: Some(tick),
            from: Speaker::Seat(SlotId::of::<0>()),
            line: Line {
                to: Audience::Team,
                body: Body::Ping(Ping {
                    kind: PingKind::Danger,
                    at: PingAt::Unit(id),
                }),
            },
        })
    };
    let mut projector = SideProjector::for_replay(Team::Radiant);
    let local = projector.project_view(&raw).units[0].id;
    let Some(ServerMsg::Heard(Heard {
        line:
            Line {
                body:
                    Body::Ping(Ping {
                        at: PingAt::Unit(told),
                        ..
                    }),
                ..
            },
        ..
    })) = projector.project_msg(&ping(Tick::new(20)))
    else {
        panic!("visible unit ping")
    };
    assert_eq!(told, local);

    raw.tick = Tick::new(21);
    raw.units[0].seen_by.as_mut().unwrap().radiant = false;
    assert!(projector.project_view(&raw).units.is_empty());
    assert_eq!(projector.project_msg(&ping(Tick::new(21))), None);

    raw.tick = Tick::new(22);
    raw.units[0].team = Team::Radiant;
    assert!(projector.project_view(&raw).units.is_empty());
    assert_eq!(projector.project_msg(&ping(Tick::new(22))), None);
}

#[test]
fn order_targets_use_existing_handles_including_their_generation() {
    use dotaoss_proto::Order;

    let actor = EntityId::new(1, 1);
    let target = EntityId::new(2, 1);
    let slot = SlotId::of::<0>();
    let mut raw = WorldView {
        units: vec![test_hero(
            target,
            Team::Dire,
            SlotId::of::<5>(),
            HeroId::SVEN,
            SeenBy::default(),
        )],
        players: vec![test_player(slot, Team::Radiant, HeroId::PUDGE, actor)],
        ..Default::default()
    };
    let attack = |id| {
        SlotOrder::unit(
            slot,
            None,
            Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(id),
            },
            QueueMode::Append,
        )
    };
    let mut projector = SideProjector::for_replay(Team::Radiant);
    assert_eq!(projector.project_view(&raw).tick, raw.tick);
    assert!(projector.project_orders(&[attack(target)]).is_empty());
    assert_eq!(projector.remapped_id(target), None);

    raw.units[0].seen_by.as_mut().unwrap().radiant = true;
    let local = projector.project_view(&raw).units[0].id;
    let replacement = EntityId::new(target.index(), 2);
    assert_eq!(
        projector.project_orders(&[attack(target), attack(replacement)]),
        [attack(local)]
    );
    assert_eq!(projector.remapped_id(replacement), None);

    raw.units[0].seen_by.as_mut().unwrap().radiant = false;
    assert_eq!(projector.project_view(&raw).tick, raw.tick);
    assert!(projector.project_orders(&[attack(target)]).is_empty());
}

#[test]
fn order_frame_can_name_a_rune_first_disclosed_in_its_snapshot() {
    use dotaoss_proto::{Order, RuneKind, RuneView, TakeTarget};
    let mut projector = SideProjector::for_replay(Team::Radiant);
    let player = test_player(
        SlotId::of::<0>(),
        Team::Radiant,
        HeroId::PUDGE,
        EntityId::new(4, 1),
    );
    let mut frame = WorldView {
        tick: Tick::new(2),
        players: vec![player],
        ..WorldView::default()
    };
    assert_eq!(projector.project_view(&frame).tick, frame.tick);
    let rune = EntityId::new(9, 4);
    let order = SlotOrder::unit(
        SlotId::of::<0>(),
        None,
        Order::Take {
            target: TakeTarget::unit(rune),
        },
        QueueMode::Now,
    );
    frame.tick = Tick::new(4);
    frame.runes.push(RuneView {
        id: rune,
        pos: Vec2::ZERO,
        kind: RuneKind::Haste,
        gold: None,
        seen_by: Some(SeenBy {
            radiant: true,
            dire: false,
        }),
        expires_at: None,
    });
    let (orders, next) = projector.project_order_frame(std::slice::from_ref(&order), &frame, None);
    assert_eq!(
        orders,
        [SlotOrder::unit(
            SlotId::of::<0>(),
            None,
            Order::Take {
                target: TakeTarget::unit(next.runes[0].id),
            },
            QueueMode::Now,
        )]
    );
    frame.runes[0].seen_by = Some(SeenBy::default());
    let (orders, next) = projector.project_order_frame(&[order], &frame, None);
    assert!(orders.is_empty() && next.runes.is_empty());
}

#[test]
fn enemy_chainmail_keeps_the_catalogue_aim_without_the_carriers_upgrade() {
    let id = EntityId::new(4, 1);
    let mut clockwerk = test_hero(
        id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::RATTLETRAP,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    let item = clockwerk.items[0].as_mut().unwrap();
    item.id = ItemId::CHAINMAIL;
    item.aim = Some(Aim::Unit);
    let raw = WorldView {
        units: vec![clockwerk],
        ..WorldView::default()
    };
    let own = SideProjector::for_replay(Team::Dire).project_view(&raw);
    assert_eq!(own.units[0].items[0].as_ref().unwrap().aim, Some(Aim::Unit));
    let enemy = SideProjector::for_replay(Team::Radiant).project_view(&raw);
    assert_eq!(enemy.units[0].items[0].as_ref().unwrap().aim, None);
}

fn event_sight_fixture() -> WorldView {
    let visible = SeenBy {
        radiant: true,
        dire: true,
    };
    let mut eye = test_hero(
        EntityId::new(1, 1),
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        visible,
    );
    eye.set_vision_radius(Some(Fixed::from_int(800)));
    let caster = test_hero(
        EntityId::new(2, 1),
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::SVEN,
        visible,
    );
    let mut hidden = test_hero(
        EntityId::new(3, 1),
        Team::Dire,
        SlotId::of::<6>(),
        HeroId::LUNA,
        SeenBy {
            radiant: false,
            dire: true,
        },
    );
    hidden.pos = Vec2::from_ints(5000, 5000);
    WorldView {
        units: vec![eye, caster, hidden],
        ..Default::default()
    }
}

#[test]
fn attack_targets_name_ground_objects_only_while_visible() {
    use dotaoss_proto::{LootView, RuneKind, RuneView};

    let mut raw = event_sight_fixture();
    let attacker = raw.units[0].id;
    let loot = EntityId::new(90, 0);
    let rune = EntityId::new(91, 0);
    let events = [loot, rune].map(|target| EventKind::AttackLaunched {
        attacker,
        target: Some(target),
    });
    for seen in [false, true] {
        let seen_by = Some(SeenBy {
            radiant: seen,
            dire: true,
        });
        raw.loot = vec![LootView {
            id: loot,
            pos: raw.units[0].pos,
            item: ItemId::GEM_OF_TRUE_SIGHT,
            charges: None,
            seen_by,
            level: 1,
        }];
        raw.runes = vec![RuneView {
            id: rune,
            pos: raw.units[0].pos,
            kind: RuneKind::Bounty,
            gold: None,
            seen_by,
            expires_at: None,
        }];
        let expected = [loot, rune].map(|target| EventKind::AttackLaunched {
            attacker,
            target: seen.then_some(target),
        });
        assert_eq!(
            project_events_for_team(&events, &raw, Team::Radiant),
            expected
        );
    }
}

#[test]
fn enemy_item_use_redacts_the_point_and_target_together() {
    let view = event_sight_fixture();
    let [eye, caster, hidden] = view.units.as_slice() else {
        panic!("expected 3 units in event_sight_fixture");
    };
    let use_item = |caster, at, target| EventKind::ItemUsed {
        caster: Some(caster),
        item: ItemId::BLINK_DAGGER,
        at,
        target,
    };
    for event in [
        use_item(caster.id, Some(hidden.pos), Some(eye.id)),
        use_item(caster.id, Some(eye.pos), Some(hidden.id)),
    ] {
        assert_eq!(
            project_events_for_team(&[event], &view, Team::Radiant),
            [use_item(caster.id, None, None)]
        );
    }
    let own = use_item(eye.id, Some(hidden.pos), None);
    let visible = use_item(caster.id, Some(eye.pos), Some(eye.id));
    assert_eq!(
        project_events_for_team(&[own.clone(), visible.clone()], &view, Team::Radiant),
        [own, visible]
    );

    let fog_cast = use_item(hidden.id, Some(eye.pos), Some(eye.id));
    assert!(project_events_for_team(&[fog_cast], &view, Team::Radiant).is_empty());
}

#[test]
fn item_cast_uses_previous_sight_only_when_the_item_breaks_invisibility() {
    let mut view = event_sight_fixture();
    let mut projector = SideProjector::for_replay(Team::Radiant);
    assert_eq!(projector.project_view(&view).tick, view.tick);
    let caster = view.units[1].id;
    let fog = view.units[2].pos;
    view.tick = view.tick.next().unwrap();
    view.units[1].pos = fog;
    view.units[1].seen_by.as_mut().unwrap().radiant = false;
    assert_eq!(projector.project_view(&view).tick, view.tick);

    let blink = EventKind::ItemUsed {
        caster: Some(caster),
        item: ItemId::BLINK_DAGGER,
        at: Some(fog),
        target: None,
    };
    let radiance = EventKind::ItemUsed {
        caster: Some(caster),
        item: crate::item_by_key("item_radiance").expect("Radiance in the catalogue"),
        at: None,
        target: None,
    };
    assert_eq!(
        projector.project_events(&[blink, radiance]),
        [EventKind::ItemUsed {
            caster: None,
            item: ItemId::BLINK_DAGGER,
            at: None,
            target: None,
        }]
    );
}

#[test]
fn charge_indicator_uses_caster_side_even_on_allied_bodies() {
    let mut view = event_sight_fixture();
    let caster = view.units.remove(1);
    view.players.push(test_player(
        SlotId::of::<5>(),
        Team::Dire,
        HeroId::SVEN,
        caster.id,
    ));
    let wearer = view.units[0].id;
    for wearer_team in [Team::Radiant, Team::Dire] {
        view.units[0].team = wearer_team;
        view.units[0].effects = vec![EffectView {
            id: EffectId::CHARGE_OF_DARKNESS_TARGET,
            key: 1,
            time: None,
            stacks: None,
            caster: Some(caster.id),
            inflictor: None,
            effective_controls: 0,
        }];
        let dire = project_view_for_team(&view, Team::Dire, None);
        assert_eq!(dire.unit(wearer).unwrap().effects.len(), 1);
        assert_eq!(dire.unit(wearer).unwrap().effects[0].caster, None);
        let radiant = project_view_for_team(&view, Team::Radiant, None);
        assert!(radiant.unit(wearer).unwrap().effects.is_empty());
    }
    view.players.clear();
    assert!(
        project_view_for_team(&view, Team::Dire, None)
            .unit(wearer)
            .unwrap()
            .effects
            .is_empty()
    );
    view.units[0].effects[0].caster = Some(wearer);
    let dire = project_view_for_team(&view, Team::Dire, None);
    assert_eq!(dire.unit(wearer).unwrap().effects[0].caster, Some(wearer));
    let radiant = project_view_for_team(&view, Team::Radiant, None);
    assert!(radiant.unit(wearer).unwrap().effects.is_empty());
}

#[test]
fn visible_enemy_caster_does_not_disclose_a_fogged_landing() {
    let view = event_sight_fixture();
    let [eye, caster, hidden] = view.units.as_slice() else {
        panic!("expected 3 units in event_sight_fixture");
    };
    let landed = |caster, at| EventKind::Landed {
        caster: Some(caster),
        at,
        inflictor: Inflictor::Item(ItemId::BLOOD_GRENADE),
        missile: None,
    };
    let fogged = landed(caster.id, hidden.pos);
    let visible = landed(caster.id, eye.pos);
    let own = landed(eye.id, hidden.pos);
    assert_eq!(
        project_events_for_team(
            &[fogged, visible.clone(), own.clone()],
            &view,
            Team::Radiant
        ),
        [visible, own]
    );
}

#[test]
fn a_landing_at_a_visible_target_does_not_name_an_unseen_missile() {
    let mut view = event_sight_fixture();
    view.units[0].set_vision_radius(None);
    let target = &view.units[0];
    let caster = view.units[2].id;
    let at = target.pos;
    let missile = EntityId::new(10, 1);
    let shot = ProjectileView {
        id: missile,
        pos: view.units[2].pos,
        facing: Angle::default(),
        team: Team::Dire,
        source: Some(caster),
        target: Some(target.id),
        inflictor: Some(Inflictor::Ability(AbilityId::MAGIC_MISSILE)),
        seen_by: Some(SeenBy {
            radiant: false,
            dire: true,
        }),
        model: None,
        disjointable: true,
        homing: true,
    };
    view.projectiles.push(shot);
    let mut projector = SideProjector::for_replay(Team::Radiant);
    assert!(projector.project_view(&view).projectiles.is_empty());
    view.projectiles.clear();
    assert_eq!(projector.project_view(&view).tick, view.tick);

    let inflictor = Inflictor::Ability(AbilityId::MAGIC_MISSILE);
    let reported = EventKind::Landed {
        inflictor,
        caster: Some(caster),
        at,
        missile: Some(missile),
    };
    let visible = EventKind::Landed {
        inflictor,
        caster: None,
        at,
        missile: None,
    };
    assert_eq!(projector.project_events(&[reported]), [visible]);
    assert_eq!(projector.remapped_id(missile), None);
}

#[test]
fn older_replay_loot_events_follow_the_catalogue_visibility_policy() {
    let view = event_sight_fixture();
    let taken = |item| EventKind::ItemTaken {
        item,
        by: SlotId::of::<6>(),
        team: Team::Dire,
    };
    let announced = taken(ItemId::AEGIS);
    let private = taken(ItemId::ROSHANS_BANNER);
    assert_eq!(
        project_events_for_team(&[private, announced.clone()], &view, Team::Radiant),
        [announced]
    );
}

#[test]
fn enemy_ability_aim_and_passive_use_the_base_ability() {
    let id = EntityId::new(42, 1);
    for (hero, ability, aim, passive, base_aim, base_passive) in [
        (
            HeroId::EARTHSHAKER,
            AbilityId::ENCHANT_TOTEM,
            Aim::Point,
            false,
            Aim::Own,
            false,
        ),
        (
            HeroId::STORM_SPIRIT,
            AbilityId::OVERLOAD,
            Aim::Own,
            false,
            Aim::Own,
            true,
        ),
    ] {
        let mut unit = test_hero(
            id,
            Team::Dire,
            SlotId::of::<5>(),
            hero,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        unit.abilities[0].id = ability;
        unit.abilities[0].aim = aim;
        unit.abilities[0].passive = passive;
        let raw = WorldView {
            units: vec![unit],
            ..Default::default()
        };
        let mut enemy = SideProjector::for_replay(Team::Radiant);
        let projected = enemy.project_view(&raw);
        let enemy_slot = projected.units[0].abilities[0];
        assert_eq!(
            (enemy_slot.aim, enemy_slot.passive),
            (base_aim, base_passive),
            "{ability:?}"
        );
        let own = SideProjector::for_replay(Team::Dire)
            .project_view(&raw)
            .units[0]
            .abilities[0];
        assert_eq!((own.aim, own.passive), (aim, passive));
    }

    // Raised upgrade max_level (Invoker Quas 9->8, Dragon Knight Elder Dragon Form 4->3)
    // resets to the base ability's max_level for enemies while staying raised for own side.
    for (hero, ability, raised_max, base_max) in [
        (HeroId::INVOKER, AbilityId::QUAS, 9u8, 8u8),
        (
            HeroId::DRAGON_KNIGHT,
            AbilityId::ELDER_DRAGON_FORM,
            4u8,
            3u8,
        ),
    ] {
        let mut unit = test_hero(
            id,
            Team::Dire,
            SlotId::of::<5>(),
            hero,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        unit.abilities[0].id = ability;
        unit.abilities[0].max_level = raised_max;
        let raw = WorldView {
            units: vec![unit],
            ..Default::default()
        };
        let enemy_slot = SideProjector::for_replay(Team::Radiant)
            .project_view(&raw)
            .units[0]
            .abilities[0];
        assert_eq!(
            enemy_slot.max_level, base_max,
            "{ability:?} enemy max_level"
        );
        let own_slot = SideProjector::for_replay(Team::Dire)
            .project_view(&raw)
            .units[0]
            .abilities[0];
        assert_eq!(own_slot.max_level, raised_max, "{ability:?} own max_level");
    }
}

#[test]
fn a_hidden_body_stays_on_its_own_side_even_when_the_recording_marks_it_seen() {
    let seen = SeenBy {
        radiant: true,
        dire: true,
    };
    let hidden = EntityId::new(1, 1);
    let visible = EntityId::new(2, 1);
    let mut rider = test_hero(hidden, Team::Radiant, SlotId::of::<0>(), HeroId::PUCK, seen);
    rider.statuses.bits = StatusFlags::HIDDEN_BODY | StatusFlags::OUT_OF_GAME;
    let mut moving_astral = test_hero(visible, Team::Dire, SlotId::of::<1>(), HeroId::SVEN, seen);
    moving_astral.statuses.bits = StatusFlags::OUT_OF_GAME;
    let raw = WorldView {
        units: vec![rider, moving_astral],
        ..Default::default()
    };
    let radiant = project_view_for_team(&raw, Team::Radiant, None);
    assert_eq!(radiant.units.len(), 2);
    assert!(!radiant.units[0].has_world_body());
    assert!(radiant.units[1].has_world_body());
    let dire = project_view_for_team(&raw, Team::Dire, None);
    assert_eq!(dire.units.len(), 1);
    assert_eq!(dire.units[0].team, Team::Dire);
    assert!(dire.units[0].has_world_body());
}

#[test]
fn enemy_ground_zone_is_visible_at_its_rim_with_its_timer_redacted() {
    let id = EntityId::new(1, 1);
    let mut eye = test_hero(
        id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        SeenBy::default(),
    );
    eye.set_vision_radius(Some(Fixed::from_int(600)));
    let raw = WorldView {
        units: vec![eye],
        ground_zones: vec![
            GroundZoneView {
                id: 15,
                inflictor: Inflictor::Ability(AbilityId::SAND_STORM),
                team: Team::Dire,
                at: Vec2::from_ints(1301, 500),
                shape: ZoneShape::Circle { radius: 200 },
                host: None,
                remaining: Ticks::new(80),
                formation: Ticks::new(0),
            },
            GroundZoneView {
                id: 39,
                inflictor: Inflictor::Ability(AbilityId::SAND_STORM),
                team: Team::Dire,
                at: Vec2::from_ints(1300, 500),
                shape: ZoneShape::Circle { radius: 200 },
                host: None,
                remaining: Ticks::new(95),
                formation: Ticks::new(0),
            },
        ],
        ..Default::default()
    };
    let view = SideProjector::for_replay(Team::Radiant).project_view(&raw);
    assert_eq!(
        view.ground_zones,
        [GroundZoneView {
            id: 1,
            remaining: Ticks::new(0),
            ..raw.ground_zones[1]
        }]
    );
}

#[test]
fn a5_ground_zones_are_viewer_local_and_stable_and_planted_tree_ids_are_viewer_local() {
    let own_id = EntityId::new(1, 1);
    let enemy_id = EntityId::new(2, 1);
    let mut own = test_hero(
        own_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        SeenBy {
            radiant: true,
            dire: false,
        },
    );
    own.pos = Vec2::from_ints(1000, 1000);
    let mut enemy = test_hero(
        enemy_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::LINA,
        SeenBy {
            radiant: false,
            dire: true,
        },
    );
    enemy.pos = Vec2::from_ints(10000, 10000);
    enemy.effects.clear();

    let raw1 = WorldView {
        tick: Tick::new(100),
        viewer: None,
        units: vec![own.clone(), enemy.clone()],
        players: vec![
            test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, own_id),
            test_player(SlotId::of::<5>(), Team::Dire, HeroId::LINA, enemy_id),
        ],
        ground_zones: vec![
            GroundZoneView {
                id: 0,
                inflictor: Inflictor::Ability(AbilityId::MEAT_HOOK),
                team: Team::Dire,
                at: Vec2::from_ints(10000, 10000),
                shape: ZoneShape::Circle { radius: 300 },
                host: None,
                remaining: Ticks::new(60),
                formation: Ticks::new(0),
            },
            GroundZoneView {
                id: 1,
                inflictor: Inflictor::Ability(AbilityId::MEAT_HOOK),
                team: Team::Radiant,
                at: Vec2::from_ints(1000, 1000),
                shape: ZoneShape::Circle { radius: 300 },
                host: None,
                remaining: Ticks::new(60),
                formation: Ticks::new(0),
            },
        ],
        planted_trees: vec![
            PlantedTreeView {
                id: 2519,
                pos: Vec2::from_ints(1100, 1100),
                kind: dotaoss_proto::TreeKind::Ordinary,
            },
            PlantedTreeView {
                id: 2588,
                pos: Vec2::from_ints(10100, 10100),
                kind: dotaoss_proto::TreeKind::Ordinary,
            },
        ],
        ..Default::default()
    };

    let mut rad_proj = SideProjector::for_replay(Team::Radiant);
    let mut dire_proj = SideProjector::for_replay(Team::Dire);
    let rv1 = rad_proj.project_view(&raw1);
    let dv1 = dire_proj.project_view(&raw1);
    assert_eq!(rv1.ground_zones.len(), 1);
    assert_eq!(
        rv1.ground_zones[0].id, 1,
        "viewer-local ground zone id must start at 1 without revealing fogged enemy zones"
    );
    assert_eq!(
        dv1.ground_zones[0].id, 1,
        "Dire viewer-local ground zone id must start at 1 independently"
    );
    assert_eq!(rv1.planted_trees.len(), 1);
    assert_eq!(
        rv1.planted_trees[0].id, 0,
        "Radiant planted tree id must start at viewer-local 0"
    );
    assert_eq!(dv1.planted_trees.len(), 1);
    assert_eq!(
        dv1.planted_trees[0].id, 0,
        "Dire planted tree id must start at viewer-local 0 independently"
    );

    // Tree 2519 expires in Radiant sight, then a new tree reuses raw id 2519 -> gets local id 1.
    let mut raw2 = raw1.clone();
    raw2.tick = Tick::new(110);
    raw2.planted_trees.remove(0);
    let rv2 = rad_proj.project_view(&raw2);
    assert!(rv2.planted_trees.is_empty());

    let mut raw3 = raw1;
    raw3.tick = Tick::new(120);
    let rv3 = rad_proj.project_view(&raw3);
    assert_eq!(rv3.planted_trees.len(), 1);
    assert_eq!(
        rv3.planted_trees[0].id, 1,
        "replanted tree reusing raw id must allocate fresh monotonic viewer-local id"
    );

    // Mixed-team visible ground zones sort own-side first while preserving viewer-local stable ids.
    let mut mixed = raw3;
    mixed.tick = Tick::new(130);
    mixed.ground_zones = vec![
        GroundZoneView {
            id: 0,
            inflictor: Inflictor::Ability(AbilityId::MACROPYRE),
            team: Team::Dire,
            at: Vec2::from_ints(1000, 1000),
            shape: ZoneShape::Circle { radius: 300 },
            host: None,
            remaining: Ticks::new(90),
            formation: Ticks::new(0),
        },
        GroundZoneView {
            id: 1,
            inflictor: Inflictor::Ability(AbilityId::MACROPYRE),
            team: Team::Radiant,
            at: Vec2::from_ints(1000, 1000),
            shape: ZoneShape::Circle { radius: 300 },
            host: None,
            remaining: Ticks::new(45),
            formation: Ticks::new(0),
        },
    ];
    mixed.units[1].pos = Vec2::from_ints(1050, 1000);
    let rv_mixed = rad_proj.project_view(&mixed);
    let dv_mixed = dire_proj.project_view(&mixed);
    assert_eq!(
        rv_mixed
            .ground_zones
            .iter()
            .map(|z| (z.id, z.team, z.remaining))
            .collect::<Vec<_>>(),
        vec![
            (1, Team::Radiant, Ticks::new(45)),
            (2, Team::Dire, Ticks::ZERO)
        ]
    );
    assert_eq!(
        dv_mixed
            .ground_zones
            .iter()
            .map(|z| (z.id, z.team, z.remaining))
            .collect::<Vec<_>>(),
        vec![
            (1, Team::Dire, Ticks::new(90)),
            (2, Team::Radiant, Ticks::ZERO)
        ]
    );
    // When the first zone expires, the surviving second zone keeps its exact viewer-local id (2).
    let mut after_expiry = mixed;
    after_expiry.tick = Tick::new(131);
    after_expiry.ground_zones.retain(|z| z.team == Team::Dire);
    let rv_after = rad_proj.project_view(&after_expiry);
    assert_eq!(
        rv_after
            .ground_zones
            .iter()
            .map(|z| (z.id, z.team, z.remaining))
            .collect::<Vec<_>>(),
        vec![(2, Team::Dire, Ticks::ZERO)]
    );
}

#[test]
fn a14_mischief_disguise_uses_melee_lane_creep_template() {
    let own_id = EntityId::new(1, 1);
    let mk_id = EntityId::new(2, 1);
    let own = test_hero(
        own_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    let mut mk = test_hero(
        mk_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::MONKEY_KING,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    mk.effects = vec![EffectView {
        id: EffectId::MISCHIEF_TRANSFORM,
        key: 1,
        time: None,
        stacks: None,
        caster: Some(mk_id),
        inflictor: None,
        effective_controls: 0,
    }];
    let mut creep_nearby = test_hero(
        EntityId::new(3, 1),
        Team::Dire,
        SlotId::of::<6>(),
        HeroId::AXE,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    creep_nearby.kind = UnitKind::CreepMelee;
    creep_nearby.creep_tier = Some(dotaoss_proto::CreepTier::Normal);
    creep_nearby.hp = 550;
    creep_nearby.max_hp = 550;
    creep_nearby.hero = None;
    creep_nearby.owner = None;
    creep_nearby.pos = mk.pos + Vec2::from_ints(60, 0);

    // Without a lane creep nearby, Mischief does not pose as a lane creep.
    let raw_open = WorldView {
        tick: Tick::new(100),
        viewer: None,
        units: vec![own.clone(), mk.clone()],
        players: vec![
            test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, own_id),
            test_player(SlotId::of::<5>(), Team::Dire, HeroId::MONKEY_KING, mk_id),
        ],
        ..Default::default()
    };
    let rad_open = project_view_for_team(&raw_open, Team::Radiant, None);
    assert!(
        rad_open.unit(mk_id).is_none(),
        "open-ground Mischief must omit the hero from enemy units"
    );
    assert_eq!(
        rad_open.planted_trees,
        vec![PlantedTreeView {
            id: 0,
            pos: mk.pos,
            kind: dotaoss_proto::TreeKind::Ordinary,
        }],
        "open-ground Mischief must appear to enemies as an ordinary planted tree"
    );

    // Beside a lane creep, Mischief wears the full melee lane creep sheet (level, abilities, template).
    let raw = WorldView {
        tick: Tick::new(100),
        viewer: None,
        units: vec![own, mk, creep_nearby],
        players: vec![
            test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, own_id),
            test_player(SlotId::of::<5>(), Team::Dire, HeroId::MONKEY_KING, mk_id),
        ],
        ..Default::default()
    };
    let rad = project_view_for_team(&raw, Team::Radiant, None);
    let mk_v = rad.unit(mk_id).expect("disguised MK visible");
    let creep = crate::lane_creep_def(UnitKind::CreepMelee).expect("melee lane creep");
    assert_eq!(mk_v.kind, UnitKind::CreepMelee);
    assert_eq!(
        mk_v.template,
        dotaoss_proto::UnitTemplateId::of_key("npc_dota_creep_badguys_melee"),
        "a Dire hero poses as a Dire creep"
    );
    assert_eq!(mk_v.level, creep.base_level);
    assert_eq!(mk_v.abilities.len(), creep.abilities.len());
    assert_eq!(mk_v.abilities[0].id, AbilityId::CREEP_IRRESOLUTE);
    assert_eq!(mk_v.abilities[0].level, None);
    assert_eq!(mk_v.abilities[0].max_level, 1);
    assert!(mk_v.abilities[0].passive);
    assert_eq!(mk_v.hp, creep.max_hp);
    assert_eq!(mk_v.max_hp, creep.max_hp);
    assert_eq!(mk_v.move_speed, Fixed::from_int(creep.move_speed));
    assert_eq!(mk_v.armor, Fixed::from_int(creep.armor));
    assert_eq!(mk_v.attack_damage_min, creep.damage);
    assert_eq!(mk_v.attack_damage_max, creep.damage + creep.damage_spread);
    assert_eq!(mk_v.hero, None);
    assert!(rad.planted_trees.is_empty());
}

#[test]
fn mischief_creep_disguise_scales_with_match_clock_and_tracks_moving_activity() {
    let own_id = EntityId::new(1, 1);
    let mk_id = EntityId::new(2, 1);
    let creep_id = EntityId::new(3, 1);
    let both = SeenBy {
        radiant: true,
        dire: true,
    };
    let mut own = test_hero(
        own_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        both,
    );
    own.pos = Vec2::from_ints(7000, 7000);
    let mut mk = test_hero(
        mk_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::MONKEY_KING,
        both,
    );
    mk.pos = Vec2::from_ints(7500, 7000);
    mk.effects = vec![EffectView {
        id: EffectId::MISCHIEF_TRANSFORM,
        key: 1,
        time: None,
        stacks: None,
        caster: Some(mk_id),
        inflictor: None,
        effective_controls: 0,
    }];
    let mut creep_nearby = test_hero(creep_id, Team::Dire, SlotId::of::<6>(), HeroId::AXE, both);
    creep_nearby.kind = UnitKind::CreepMelee;
    creep_nearby.creep_tier = Some(dotaoss_proto::CreepTier::Normal);
    creep_nearby.hero = None;
    creep_nearby.owner = None;
    creep_nearby.pos = mk.pos + Vec2::from_ints(60, 0);

    for (minutes, moving, expected_hp, expected_dmg) in [
        (0i32, false, 550, 21),
        (8, true, 562, 22),
        (16, false, 574, 23),
        (30, true, 598, 25),
        (45, false, 622, 27),
    ] {
        let mut mk_tick = mk.clone();
        mk_tick.activity.modifiers.bits = if moving {
            dotaoss_proto::ActivityFlags::MOVING
        } else {
            0
        };
        let mut creep_tick = creep_nearby.clone();
        creep_tick.hp = expected_hp;
        creep_tick.max_hp = expected_hp;
        let mut raw = WorldView {
            tick: Tick::new(100),
            viewer: None,
            units: vec![own.clone(), mk_tick, creep_tick],
            players: vec![
                test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, own_id),
                test_player(SlotId::of::<5>(), Team::Dire, HeroId::MONKEY_KING, mk_id),
            ],
            ..Default::default()
        };
        raw.clock.game = minutes * 60 * crate::rules::TICKS_PER_SECOND as i32;
        let rad = project_view_for_team(&raw, Team::Radiant, None);
        let mk_v = rad.unit(mk_id).expect("creep-disguised MK visible");
        assert_eq!(mk_v.hp, expected_hp);
        assert_eq!(mk_v.max_hp, expected_hp);
        assert_eq!(mk_v.attack_damage, expected_dmg);
        assert_eq!(
            (mk_v.activity.modifiers.bits & dotaoss_proto::ActivityFlags::MOVING) != 0,
            moving
        );
        assert_eq!(
            mk_v.activity.rate_bp,
            dotaoss_proto::ActivityView::NOMINAL_RATE_BP
        );
    }

    // Stateful projector freezes captured tier & upgrades at cast start across the 7:30 boundary
    // and applies Flagbearer Inspiration Aura dynamically from an allied Flagbearer within 700u.
    let fb_id = EntityId::new(4, 1);
    let mut fb = test_hero(fb_id, Team::Dire, SlotId::of::<7>(), HeroId::AXE, both);
    fb.kind = UnitKind::CreepFlagbearer;
    fb.creep_tier = Some(dotaoss_proto::CreepTier::Normal);
    fb.hero = None;
    fb.owner = None;
    fb.hp = 550;
    fb.max_hp = 550;
    fb.pos = mk.pos + Vec2::from_ints(120, 0);

    let mut creep_700 = creep_nearby.clone();
    creep_700.hp = 550;
    creep_700.max_hp = 550;

    let mut proj = SideProjector::for_replay(Team::Radiant);
    let mut raw_727 = WorldView {
        tick: Tick::new(200),
        viewer: None,
        units: vec![own.clone(), mk.clone(), creep_700.clone(), fb.clone()],
        players: vec![
            test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, own_id),
            test_player(SlotId::of::<5>(), Team::Dire, HeroId::MONKEY_KING, mk_id),
        ],
        ..Default::default()
    };
    raw_727.clock.game = 447 * crate::rules::TICKS_PER_SECOND as i32;
    let v_727 = proj.project_view(&raw_727);
    let mk_727 = v_727
        .units
        .iter()
        .find(|u| u.pos == mk.pos)
        .expect("MK disguised beside 7:00 wave");
    assert_eq!((mk_727.max_hp, mk_727.attack_damage), (550, 21));
    assert_eq!(mk_727.effects.len(), 1);
    assert_eq!(mk_727.effects[0].id, EffectId::INSPIRED);
    assert_eq!(mk_727.magic_resist, Fixed::ZERO);

    // Advance past 7:30: captured wave stats stay 550/21, while Flagbearer aura MR ticks to 4%.
    let mut raw_731 = raw_727.clone();
    raw_731.tick = Tick::new(201);
    raw_731.clock.game = 451 * crate::rules::TICKS_PER_SECOND as i32;
    let v_731 = proj.project_view(&raw_731);
    let mk_731 = v_731
        .units
        .iter()
        .find(|u| u.pos == mk.pos)
        .expect("MK remains disguised past 7:30");
    assert_eq!((mk_731.max_hp, mk_731.attack_damage), (550, 21));
    assert_eq!(mk_731.effects.len(), 1);
    assert_eq!(mk_731.effects[0].id, EffectId::INSPIRED);
    assert_eq!(
        mk_731.magic_resist,
        crate::MagicResist::basis_points(400).shown()
    );

    // Hiding beside an allied ranged creep or an enemy super creep copies the nearest allied
    // melee/flagbearer creep, and when two unbroken allied Flagbearers are in reach the later one
    // in entity order wins (matching aura application order).
    let ranged_id = EntityId::new(10, 1);
    let mut ranged = test_hero(ranged_id, Team::Dire, SlotId::of::<8>(), HeroId::AXE, both);
    ranged.kind = UnitKind::CreepRanged;
    ranged.creep_tier = Some(dotaoss_proto::CreepTier::Super);
    ranged.hero = None;
    ranged.owner = None;
    ranged.hp = 475;
    ranged.max_hp = 475;
    ranged.pos = mk.pos + Vec2::from_ints(40, 0);

    let enemy_super_id = EntityId::new(11, 1);
    let mut enemy_super = test_hero(
        enemy_super_id,
        Team::Radiant,
        SlotId::of::<9>(),
        HeroId::AXE,
        both,
    );
    enemy_super.kind = UnitKind::CreepMelee;
    enemy_super.creep_tier = Some(dotaoss_proto::CreepTier::Super);
    enemy_super.hero = None;
    enemy_super.owner = None;
    enemy_super.hp = 700;
    enemy_super.max_hp = 700;
    enemy_super.pos = mk.pos + Vec2::from_ints(30, 0);

    let mut distant_allied_melee = creep_nearby.clone();
    distant_allied_melee.creep_tier = Some(dotaoss_proto::CreepTier::Normal);
    distant_allied_melee.hp = 550;
    distant_allied_melee.max_hp = 550;
    distant_allied_melee.pos = mk.pos + Vec2::from_ints(600, 0);

    let fb2_id = EntityId::new(12, 1);
    let mut fb2 = fb.clone();
    fb2.id = fb2_id;
    fb2.pos = mk.pos + Vec2::from_ints(180, 0);

    let raw_tie = WorldView {
        tick: Tick::new(300),
        viewer: None,
        units: vec![
            own,
            mk.clone(),
            ranged,
            enemy_super,
            distant_allied_melee,
            fb,
            fb2,
        ],
        players: vec![
            test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, own_id),
            test_player(SlotId::of::<5>(), Team::Dire, HeroId::MONKEY_KING, mk_id),
        ],
        ..Default::default()
    };
    let rad_tie = project_view_for_team(&raw_tie, Team::Radiant, None);
    let mk_tie = rad_tie.unit(mk_id).expect("disguised MK visible");
    assert_eq!(mk_tie.creep_tier, Some(dotaoss_proto::CreepTier::Normal));
    assert_eq!((mk_tie.max_hp, mk_tie.attack_damage), (550, 21));
    assert_eq!(mk_tie.effects.len(), 1);
    assert_eq!(mk_tie.effects[0].id, EffectId::INSPIRED);
    assert_eq!(
        mk_tie.effects[0].caster,
        Some(fb2_id),
        "later unbroken Flagbearer in entity order must be named as INSPIRED caster"
    );
}

#[test]
fn landed_unit_projectile_withholds_hidden_target_and_keeps_own_cast() {
    let own_id = EntityId::new(1, 1);
    let ally_id = EntityId::new(2, 1);
    let mk_id = EntityId::new(3, 1);
    let both = SeenBy {
        radiant: true,
        dire: true,
    };
    let mut own = test_hero(own_id, Team::Radiant, SlotId::of::<0>(), HeroId::SVEN, both);
    own.pos = Vec2::from_ints(7000, 7000);
    let mut ally = test_hero(
        ally_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::ABADDON,
        both,
    );
    ally.pos = Vec2::from_ints(7300, 7000);
    let mut mk = test_hero(
        mk_id,
        Team::Dire,
        SlotId::of::<6>(),
        HeroId::MONKEY_KING,
        both,
    );
    mk.pos = Vec2::from_ints(7500, 7000);
    mk.effects = vec![EffectView {
        id: EffectId::MISCHIEF_TRANSFORM,
        key: 1,
        time: None,
        stacks: None,
        caster: Some(mk_id),
        inflictor: None,
        effective_controls: 0,
    }];

    let coil_id = EntityId::new(20, 1);
    let bolt_id = EntityId::new(21, 1);
    let mut raw = WorldView {
        tick: Tick::new(10),
        viewer: None,
        units: vec![own, ally, mk.clone()],
        projectiles: vec![
            ProjectileView {
                id: coil_id,
                pos: Vec2::from_ints(7400, 7000),
                facing: Angle::default(),
                team: Team::Dire,
                source: Some(ally_id),
                target: Some(mk_id),
                inflictor: Some(Inflictor::Ability(AbilityId::MIST_COIL)),
                seen_by: Some(both),
                model: None,
                disjointable: true,
                homing: true,
            },
            ProjectileView {
                id: bolt_id,
                pos: Vec2::from_ints(7400, 7000),
                facing: Angle::default(),
                team: Team::Radiant,
                source: Some(own_id),
                target: Some(mk_id),
                inflictor: Some(Inflictor::Ability(AbilityId::STORM_BOLT)),
                seen_by: Some(both),
                model: None,
                disjointable: true,
                homing: true,
            },
        ],
        players: vec![
            test_player(SlotId::of::<0>(), Team::Radiant, HeroId::SVEN, own_id),
            test_player(SlotId::of::<5>(), Team::Dire, HeroId::ABADDON, ally_id),
            test_player(SlotId::of::<6>(), Team::Dire, HeroId::MONKEY_KING, mk_id),
        ],
        ..Default::default()
    };

    let mut proj = SideProjector::for_replay(Team::Radiant);
    assert_eq!(proj.project_view(&raw).planted_trees.len(), 1);
    raw.tick = Tick::new(11);
    raw.projectiles.clear();
    assert!(proj.project_view(&raw).projectiles.is_empty());

    let out = proj.project_events(&[
        EventKind::Landed {
            inflictor: Inflictor::Ability(AbilityId::MIST_COIL),
            caster: Some(ally_id),
            at: mk.pos,
            missile: Some(coil_id),
        },
        EventKind::Landed {
            inflictor: Inflictor::Ability(AbilityId::STORM_BOLT),
            caster: Some(own_id),
            at: mk.pos,
            missile: Some(bolt_id),
        },
    ]);
    assert_eq!(out.len(), 1);
    assert!(matches!(
        out[0],
        EventKind::Landed {
            inflictor: Inflictor::Ability(AbilityId::STORM_BOLT),
            ..
        }
    ));
}

#[test]
fn landed_hides_fogged_target_withholds_own_cast_on_hidden_enemy_and_keeps_visible() {
    use dotaoss_proto::{FlightEnd, SceneAudience};

    let qop_id = EntityId::new(1, 1);
    let hidden_foe_id = EntityId::new(2, 1);
    let visible_foe_id = EntityId::new(3, 1);
    let both = SeenBy {
        radiant: true,
        dire: true,
    };
    let dire_only = SeenBy {
        radiant: false,
        dire: true,
    };
    let mut qop = test_hero(
        qop_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::QUEEN_OF_PAIN,
        both,
    );
    qop.pos = Vec2::from_ints(7000, 7000);
    let mut hidden_foe = test_hero(
        hidden_foe_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::PUDGE,
        dire_only,
    );
    hidden_foe.pos = Vec2::from_ints(7400, 7000);
    let mut visible_foe = test_hero(
        visible_foe_id,
        Team::Dire,
        SlotId::of::<6>(),
        HeroId::AXE,
        both,
    );
    visible_foe.pos = Vec2::from_ints(7300, 7000);

    let scream_hidden = EntityId::new(30, 1);
    let scream_stale = EntityId::new(31, 1);
    let cask_bounce = EntityId::new(32, 1);
    let scream_visible = EntityId::new(33, 1);
    let shot = |id, target, inflictor, seen_by| ProjectileView {
        id,
        pos: Vec2::from_ints(7200, 7000),
        facing: Angle::default(),
        team: Team::Radiant,
        source: Some(qop_id),
        target: Some(target),
        inflictor: Some(Inflictor::Ability(inflictor)),
        seen_by: Some(seen_by),
        model: None,
        disjointable: false,
        homing: true,
    };
    let mut raw = WorldView {
        tick: Tick::new(10),
        viewer: None,
        units: vec![qop, hidden_foe.clone(), visible_foe.clone()],
        projectiles: vec![
            shot(
                scream_hidden,
                hidden_foe_id,
                AbilityId::SCREAM_OF_PAIN,
                dire_only,
            ),
            // Target was visible on tick 10 (stale seen_by = both) and hid on impact tick 11.
            shot(scream_stale, hidden_foe_id, AbilityId::SCREAM_OF_PAIN, both),
            // Dynamic bounce with stale seen_by = both, governed by ProjectileEnded audience.
            shot(cask_bounce, hidden_foe_id, AbilityId::PARALYZING_CASK, both),
            shot(
                scream_visible,
                visible_foe_id,
                AbilityId::SCREAM_OF_PAIN,
                both,
            ),
        ],
        players: vec![
            test_player(
                SlotId::of::<0>(),
                Team::Radiant,
                HeroId::QUEEN_OF_PAIN,
                qop_id,
            ),
            test_player(SlotId::of::<5>(), Team::Dire, HeroId::PUDGE, hidden_foe_id),
            test_player(SlotId::of::<6>(), Team::Dire, HeroId::AXE, visible_foe_id),
        ],
        ..Default::default()
    };

    let mut rad = SideProjector::for_replay(Team::Radiant);
    let mut dire = SideProjector::for_replay(Team::Dire);
    assert_eq!(rad.project_view(&raw).projectiles.len(), 3);
    assert_eq!(dire.project_view(&raw).projectiles.len(), 4);
    raw.tick = Tick::new(11);
    raw.projectiles.clear();
    assert!(rad.project_view(&raw).projectiles.is_empty());
    assert!(dire.project_view(&raw).projectiles.is_empty());

    let batch = [
        EventKind::ProjectileEnded {
            missile: cask_bounce,
            team: Team::Radiant,
            at: hidden_foe.pos,
            target: Some(hidden_foe_id),
            reason: FlightEnd::Impact,
            audience: Some(SceneAudience {
                event: dire_only,
                point: dire_only,
                source: both,
                target: dire_only,
                level: SeenBy::default(),
            }),
        },
        EventKind::Landed {
            inflictor: Inflictor::Ability(AbilityId::SCREAM_OF_PAIN),
            caster: Some(qop_id),
            at: hidden_foe.pos,
            missile: Some(scream_hidden),
        },
        EventKind::Landed {
            inflictor: Inflictor::Ability(AbilityId::SCREAM_OF_PAIN),
            caster: Some(qop_id),
            at: hidden_foe.pos,
            missile: Some(scream_stale),
        },
        EventKind::Landed {
            inflictor: Inflictor::Ability(AbilityId::PARALYZING_CASK),
            caster: Some(qop_id),
            at: hidden_foe.pos,
            missile: Some(cask_bounce),
        },
        EventKind::Landed {
            inflictor: Inflictor::Ability(AbilityId::SCREAM_OF_PAIN),
            caster: Some(qop_id),
            at: visible_foe.pos,
            missile: Some(scream_visible),
        },
    ];

    let rad_landed: Vec<_> = rad
        .project_events(&batch)
        .into_iter()
        .filter(|ev| matches!(ev, EventKind::Landed { .. }))
        .collect();
    assert_eq!(rad_landed.len(), 1);
    assert!(matches!(
        rad_landed[0],
        EventKind::Landed {
            inflictor: Inflictor::Ability(AbilityId::SCREAM_OF_PAIN),
            at,
            ..
        } if at == visible_foe.pos
    ));

    let dire_landed: Vec<_> = dire
        .project_events(&batch)
        .into_iter()
        .filter(|ev| matches!(ev, EventKind::Landed { .. }))
        .collect();
    assert_eq!(dire_landed.len(), 4);
}

#[test]
fn mischief_open_ground_stateful_projector_keeps_stable_tree_id_and_withholds_unit_events() {
    let own_id = EntityId::new(1, 1);
    let ally_id = EntityId::new(2, 1);
    let mk_id = EntityId::new(3, 1);
    let both = SeenBy {
        radiant: true,
        dire: true,
    };
    let mut own = test_hero(
        own_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        both,
    );
    own.pos = Vec2::from_ints(7000, 7000);
    let mut ally = test_hero(ally_id, Team::Dire, SlotId::of::<5>(), HeroId::LION, both);
    ally.pos = Vec2::from_ints(7350, 7000);
    let mut mk = test_hero(
        mk_id,
        Team::Dire,
        SlotId::of::<6>(),
        HeroId::MONKEY_KING,
        both,
    );
    mk.pos = Vec2::from_ints(7500, 7000);
    mk.effects = vec![EffectView {
        id: EffectId::MISCHIEF_TRANSFORM,
        key: 1,
        time: None,
        stacks: None,
        caster: Some(mk_id),
        inflictor: None,
        effective_controls: 0,
    }];

    let mut proj = SideProjector::for_replay(Team::Radiant);
    let raw1 = WorldView {
        tick: Tick::new(10),
        viewer: None,
        units: vec![own.clone(), ally.clone(), mk.clone()],
        players: vec![
            test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, own_id),
            test_player(SlotId::of::<5>(), Team::Dire, HeroId::LION, ally_id),
            test_player(SlotId::of::<6>(), Team::Dire, HeroId::MONKEY_KING, mk_id),
        ],
        ..Default::default()
    };
    let v1 = proj.project_view(&raw1);
    assert!(v1.units.iter().all(|u| u.pos != mk.pos));
    assert_eq!(
        v1.planted_trees,
        vec![PlantedTreeView {
            id: 0,
            pos: mk.pos,
            kind: dotaoss_proto::TreeKind::Ordinary,
        }]
    );

    // Events targeting the open-ground hidden hero must withhold Healed and redact ItemUsed.
    let evs = proj.project_events(&[
        EventKind::Healed {
            source: Some(ally_id),
            target: mk_id,
            amount: 90,
            mana: 0,
            inflictor: Some(Inflictor::Ability(AbilityId::PURIFICATION)),
        },
        EventKind::ItemUsed {
            caster: Some(ally_id),
            item: ItemId::FORCE_STAFF,
            at: Some(mk.pos),
            target: Some(mk_id),
        },
    ]);
    assert_eq!(
        evs,
        vec![EventKind::ItemUsed {
            caster: proj.remapped_id(ally_id),
            item: ItemId::FORCE_STAFF,
            at: None,
            target: None,
        }]
    );

    // Planting a real tree on the next tick must allocate id 1 while MK's fake tree stays id 0.
    let real_spot = Vec2::from_ints(7200, 7000);
    let mut raw2 = raw1.clone();
    raw2.tick = Tick::new(11);
    raw2.planted_trees.push(PlantedTreeView {
        id: 0,
        pos: real_spot,
        kind: dotaoss_proto::TreeKind::Ordinary,
    });
    let v2 = proj.project_view(&raw2);
    assert_eq!(
        v2.planted_trees,
        vec![
            PlantedTreeView {
                id: 0,
                pos: mk.pos,
                kind: dotaoss_proto::TreeKind::Ordinary,
            },
            PlantedTreeView {
                id: 1,
                pos: real_spot,
                kind: dotaoss_proto::TreeKind::Ordinary,
            },
        ]
    );
}

#[test]
fn a_creep_kills_gross_bounty_is_told_to_the_side_that_earned_it_alone() {
    let hero_id = EntityId::new(1, 1);
    let creep_id = EntityId::new(2, 1);
    let seen_by = SeenBy {
        radiant: true,
        dire: true,
    };
    let hero = test_hero(
        hero_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        seen_by,
    );
    let mut creep = test_hero(
        creep_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::LINA,
        seen_by,
    );
    creep.kind = UnitKind::CreepMelee;
    let raw = WorldView {
        tick: Tick::new(100),
        viewer: None,
        units: vec![hero, creep],
        players: vec![test_player(
            SlotId::of::<0>(),
            Team::Radiant,
            HeroId::PUDGE,
            hero_id,
        )],
        ..Default::default()
    };
    let paid = EventKind::Paid {
        to: SlotId::of::<0>(),
        team: Team::Radiant,
        payment: Payment::Gold {
            amount: 0,
            gross: 40,
            why: dotaoss_proto::GoldWhy::KillBounty,
        },
        from: Some(creep_id),
    };
    let told = |team| {
        let seen = project_view_for_team(&raw, team, None);
        project_events_for_team(std::slice::from_ref(&paid), &seen, team)
    };
    let killers = told(Team::Radiant);
    assert!(
        matches!(
            killers.as_slice(),
            [EventKind::Paid {
                payment: Payment::Gold {
                    amount: 0,
                    gross: 40,
                    ..
                },
                ..
            }]
        ),
        "the side that earned it is told what a full purse took and what it was worth: {killers:?}"
    );
    let fallen = told(Team::Dire);
    assert!(
        fallen.is_empty(),
        "the side that lost the creep is told neither: {fallen:?}"
    );
}

#[test]
fn a_disguising_enemy_illusion_is_told_as_the_unit_of_the_hero_it_images() {
    let ids = [1, 2, 500].map(|idx| EntityId::new(idx, 1));
    let seen_by = SeenBy {
        radiant: true,
        dire: true,
    };
    let own = test_hero(
        ids[0],
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        seen_by,
    );
    let mut real = test_hero(ids[1], Team::Dire, SlotId::of::<5>(), HeroId::LINA, seen_by);
    real.effects.clear();
    real.template = dotaoss_proto::UnitTemplateId::of_key("npc_dota_hero_lina");
    assert!(real.template.is_some());
    let mut illusion = test_hero(ids[2], Team::Dire, SlotId::of::<5>(), HeroId::LINA, seen_by);
    illusion
        .effects
        .retain(|effect| effect.id == EffectId::ILLUSION);
    illusion.template = dotaoss_proto::UnitTemplateId::of_key("npc_dota_hero_pudge");
    let raw = WorldView {
        tick: Tick::new(10),
        viewer: None,
        units: vec![own, real, illusion],
        players: vec![
            test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, ids[0]),
            test_player(SlotId::of::<5>(), Team::Dire, HeroId::LINA, ids[1]),
        ],
        ..Default::default()
    };
    let told = project_view_for_team(&raw, Team::Radiant, None);
    assert_eq!(
        told.unit(ids[2]).expect("the illusion is seen").template,
        dotaoss_proto::UnitTemplateId::of_key("npc_dota_hero_lina")
    );
}

#[test]
fn terrorblade_copy_needs_conjure_image_origin_to_show_illusion_to_the_enemy() {
    let id = EntityId::new(2577, 1);
    let mut copy = test_hero(
        id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::TERRORBLADE,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    copy.abilities[0].id = AbilityId::CONJURE_IMAGE;
    for (inflictor, public) in [
        (None, false),
        (Some(Inflictor::Item(ItemId::MANTA)), false),
        (Some(Inflictor::Ability(AbilityId::CONJURE_IMAGE)), true),
    ] {
        copy.effects = vec![EffectView {
            id: EffectId::ILLUSION,
            key: 1,
            time: None,
            stacks: None,
            caster: None,
            inflictor,
            effective_controls: 0,
        }];
        let raw = WorldView {
            units: vec![copy.clone()],
            ..Default::default()
        };
        let other = SideProjector::for_replay(Team::Radiant).project_view(&raw);
        assert_eq!(unit_is_illusion(&other.units[0]), public, "{inflictor:?}");
        let own = SideProjector::for_replay(Team::Dire).project_view(&raw);
        assert!(unit_is_illusion(&own.units[0]));
    }
}

#[test]
fn cross_seat_disguising_illusion_of_fogged_teammate_masks_owner_slot() {
    let mut proj = SideProjector::for_replay(Team::Radiant);
    let own_id = EntityId::new(1, 1);
    let gyro_id = EntityId::new(2, 1);
    let sd_id = EntityId::new(3, 1);
    let ill_id = EntityId::new(4, 1);
    let own = test_hero(
        own_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    // Dire Gyrocopter (SlotId::of::<5>()) is in fog to Radiant, while Dire Shadow Demon (SlotId::of::<8>())
    // created a visible Disruption illusion of teammate Gyrocopter (`owner: Some(SlotId::of::<8>())`).
    let mut gyro_fog = test_hero(
        gyro_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::GYROCOPTER,
        SeenBy {
            radiant: false,
            dire: true,
        },
    );
    gyro_fog.effects.clear();
    let mut sd_fog = test_hero(
        sd_id,
        Team::Dire,
        SlotId::of::<8>(),
        HeroId::SHADOW_DEMON,
        SeenBy {
            radiant: false,
            dire: true,
        },
    );
    sd_fog.effects.clear();
    let mut gyro_ill = test_hero(
        ill_id,
        Team::Dire,
        SlotId::of::<8>(),
        HeroId::GYROCOPTER,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    gyro_ill.effects = vec![EffectView {
        id: EffectId::ILLUSION,
        key: 1,
        time: Some(CooldownView {
            left: Ticks::new(200),
            total: Ticks::new(300),
        }),
        stacks: None,
        caster: None,
        inflictor: None,
        effective_controls: 0,
    }];

    gyro_ill.neutral = Some(dotaoss_proto::NeutralEquipmentView {
        artifact: Some(ItemId::BLINK_DAGGER),
        enchantment: None,
        own: Some(OwnNeutralView {
            cooldown: Some(CooldownView {
                left: Ticks::new(45),
                total: Ticks::new(45),
            }),
            mana_cost: 40,
            range: Some(1200),
            on: Some(true),
            crafted_tier: Some(1),
        }),
    });
    gyro_fog.neutral = gyro_ill
        .neutral
        .map(|slot| dotaoss_proto::NeutralEquipmentView {
            artifact: Some(ItemId::IRON_BRANCH),
            ..slot
        });

    let raw = WorldView {
        tick: Tick::new(100),
        viewer: None,
        units: vec![own, gyro_fog, sd_fog, gyro_ill],
        players: vec![
            test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, own_id),
            test_player(SlotId::of::<5>(), Team::Dire, HeroId::GYROCOPTER, gyro_id),
            test_player(SlotId::of::<8>(), Team::Dire, HeroId::SHADOW_DEMON, sd_id),
        ],
        ..Default::default()
    };
    let projected = proj.project_view(&raw);
    let vis_gyro = projected
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.hero == Some(HeroId::GYROCOPTER))
        .expect("disguising Disruption illusion must be visible");
    assert_eq!(
        vis_gyro.owner,
        Some(SlotId::of::<5>()),
        "disguising illusion of fogged teammate must mask owner to mimicked hero's slot, not caster's slot"
    );
    let equipment = vis_gyro.neutral.expect("visible illusion equipment");
    assert_eq!(equipment.artifact, Some(ItemId::BLINK_DAGGER));
    assert_eq!(equipment.own, None);
    assert_eq!(equipment.mana_cost(), None);
    assert_eq!(equipment.cooldown_left(), Ticks::ZERO);
}

#[test]
fn own_item_use_targeting_disguised_enemy_redacts_target_handle_but_keeps_point() {
    let mut proj = SideProjector::for_replay(Team::Radiant);
    let own_id = EntityId::new(1, 1);
    let enemy_id = EntityId::new(2, 1);
    let ill_id = EntityId::new(3, 1);
    let own = test_hero(
        own_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    let mut enemy_real = test_hero(
        enemy_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::LINA,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    enemy_real.effects.clear();
    let enemy_ill = test_hero(
        ill_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::LINA,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    let raw = WorldView {
        tick: Tick::new(20),
        viewer: None,
        units: vec![own, enemy_real, enemy_ill],
        players: vec![
            test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, own_id),
            test_player(SlotId::of::<5>(), Team::Dire, HeroId::LINA, enemy_id),
        ],
        ..Default::default()
    };
    assert_eq!(proj.project_view(&raw).tick, raw.tick);
    let aim = Vec2::from_ints(2000, 2000);
    let projected = proj.project_events(&[EventKind::ItemUsed {
        caster: Some(own_id),
        item: ItemId::FORCE_STAFF,
        at: Some(aim),
        target: Some(enemy_id),
    }]);
    assert_eq!(
        projected,
        vec![EventKind::ItemUsed {
            caster: proj.remapped_id(own_id),
            item: ItemId::FORCE_STAFF,
            at: Some(aim),
            target: None,
        }]
    );
}

const SEEN_BY_BOTH: SeenBy = SeenBy {
    radiant: true,
    dire: true,
};
const SEEN_BY_DIRE: SeenBy = SeenBy {
    radiant: false,
    dire: true,
};

fn entity(idx: u32) -> EntityId {
    EntityId::new(idx, 1)
}

/// Radiant's Pudge against a Dire Chaos Knight (slot 1) and two Dire Axes (slots 2 and 3), with
/// a Phantasm illusion of an Axe that Chaos Knight controls; who sees them is given.
fn phantasm_of_an_ally(tick: u32, heroes_seen_by: SeenBy, image_seen_by: SeenBy) -> WorldView {
    let hero = |idx, team, slot, hero, seen_by| {
        let mut unit = test_hero(
            entity(idx),
            team,
            SlotId::new(slot).expect("slot"),
            hero,
            seen_by,
        );
        unit.effects.clear();
        unit
    };
    let image = test_hero(
        entity(5),
        Team::Dire,
        SlotId::of::<1>(),
        HeroId::AXE,
        image_seen_by,
    );
    WorldView {
        tick: Tick::new(tick),
        units: vec![
            hero(0, Team::Radiant, 0, HeroId::PUDGE, SEEN_BY_BOTH),
            hero(1, Team::Dire, 1, HeroId::CHAOS_KNIGHT, heroes_seen_by),
            hero(2, Team::Dire, 2, HeroId::AXE, heroes_seen_by),
            hero(3, Team::Dire, 3, HeroId::AXE, heroes_seen_by),
            image,
        ],
        players: vec![
            test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, entity(0)),
            test_player(
                SlotId::of::<1>(),
                Team::Dire,
                HeroId::CHAOS_KNIGHT,
                entity(1),
            ),
            test_player(SlotId::of::<2>(), Team::Dire, HeroId::AXE, entity(2)),
            test_player(SlotId::of::<3>(), Team::Dire, HeroId::AXE, entity(3)),
        ],
        ..Default::default()
    }
}

fn images(tick: u32, images: &[(u32, u32)]) -> SideFacts {
    SideFacts {
        tick: Tick::new(tick),
        images: images
            .iter()
            .map(|&(image, hero)| (entity(image), entity(hero)))
            .collect(),
        enemy_bars: Vec::new(),
    }
}

fn axe_owners(view: &WorldView) -> Vec<SlotId> {
    let mut owners: Vec<SlotId> = view
        .units
        .iter()
        .filter(|unit| unit.team == Team::Dire && unit.hero == Some(HeroId::AXE))
        .filter_map(|unit| unit.owner)
        .collect();
    owners.sort_unstable();
    owners
}

#[test]
fn side_facts_give_each_phantasm_the_ally_it_images_where_the_type_guess_gives_the_first() {
    let raw = phantasm_of_an_ally(100, SEEN_BY_BOTH, SEEN_BY_BOTH);
    let guessed = SideProjector::for_replay(Team::Radiant).project_view(&raw);
    assert_eq!(
        axe_owners(&guessed),
        [SlotId::of::<2>(), SlotId::of::<2>(), SlotId::of::<3>()],
        "without facts the image of the second Axe is guessed to be the first's"
    );
    let mut projector = SideProjector::for_replay(Team::Radiant);
    projector.note_side_facts(&images(100, &[(5, 3)]));
    let told = projector.project_view(&raw);
    assert_eq!(
        axe_owners(&told),
        [SlotId::of::<2>(), SlotId::of::<3>(), SlotId::of::<3>()],
        "the facts say the image is of the second Axe"
    );
}

#[test]
fn side_facts_of_another_tick_project_as_a_stream_without_facts() {
    let raw = phantasm_of_an_ally(100, SEEN_BY_BOTH, SEEN_BY_BOTH);
    let plain = SideProjector::for_replay(Team::Radiant).project_view(&raw);
    for tick in [99, 101] {
        let mut projector = SideProjector::for_replay(Team::Radiant);
        projector.note_side_facts(&images(tick, &[(5, 3)]));
        assert_eq!(projector.project_view(&raw), plain, "facts of tick {tick}");
    }
}

#[test]
fn side_facts_hold_for_one_snapshot_only() {
    let mut projector = SideProjector::for_replay(Team::Radiant);
    projector.note_side_facts(&images(100, &[(5, 3)]));
    assert_eq!(
        projector
            .project_view(&phantasm_of_an_ally(100, SEEN_BY_BOTH, SEEN_BY_BOTH))
            .tick,
        Tick::new(100)
    );
    let next = projector.project_view(&phantasm_of_an_ally(100, SEEN_BY_BOTH, SEEN_BY_BOTH));
    assert_eq!(
        axe_owners(&next),
        [SlotId::of::<2>(), SlotId::of::<2>(), SlotId::of::<3>()]
    );
}

#[test]
fn side_facts_naming_no_seat_hero_fall_back_to_the_type_guess() {
    let raw = phantasm_of_an_ally(100, SEEN_BY_BOTH, SEEN_BY_BOTH);
    let plain = SideProjector::for_replay(Team::Radiant).project_view(&raw);
    // The image of Radiant's own Pudge, of a unit that is nobody's, and of the image itself.
    for imaged in [0, 9, 5] {
        let mut projector = SideProjector::for_replay(Team::Radiant);
        projector.note_side_facts(&images(100, &[(5, imaged)]));
        assert_eq!(
            projector.project_view(&raw),
            plain,
            "image of unit {imaged}"
        );
    }
}

fn told_over_ticks(imaged: u32, heroes_seen_by: SeenBy, image_seen_by: SeenBy) -> Vec<WorldView> {
    let mut projector = SideProjector::for_replay(Team::Radiant);
    (100..103)
        .map(|tick| {
            projector.note_side_facts(&images(tick, &[(5, imaged)]));
            projector.project_view(&phantasm_of_an_ally(tick, heroes_seen_by, image_seen_by))
        })
        .collect()
}

#[test]
fn two_worlds_differing_only_in_what_an_unseen_image_shows_as_tell_the_enemy_the_same() {
    assert_eq!(
        told_over_ticks(2, SEEN_BY_DIRE, SEEN_BY_DIRE),
        told_over_ticks(3, SEEN_BY_DIRE, SEEN_BY_DIRE),
    );
}

fn unit_of(view: &WorldView, slot: u8) -> Option<EntityId> {
    view.players
        .iter()
        .find(|player| player.slot == SlotId::new(slot).expect("slot"))
        .expect("the seat is in the view")
        .unit
}

#[test]
fn an_unseen_image_of_a_seen_hero_leaves_that_hero_seat_unit_named_as_the_live_side_does() {
    for imaged in [2, 3] {
        for view in told_over_ticks(imaged, SEEN_BY_BOTH, SEEN_BY_DIRE) {
            for slot in [2, 3] {
                assert!(unit_of(&view, slot).is_some(), "image of unit {imaged}");
            }
        }
    }
}

#[test]
fn a_seen_image_of_a_seen_hero_hides_that_hero_seat_unit_as_the_live_side_does() {
    for (imaged, hidden, shown) in [(2, 2, 3), (3, 3, 2)] {
        for view in told_over_ticks(imaged, SEEN_BY_BOTH, SEEN_BY_BOTH) {
            assert_eq!(unit_of(&view, hidden), None, "image of unit {imaged}");
            assert!(unit_of(&view, shown).is_some(), "image of unit {imaged}");
        }
    }
}

/// A Dire Largo seen by Radiant, in Amphibian Rhapsody: its own side's bar shows the songs.
fn largo_in_rhapsody(tick: u32, seen_by: SeenBy) -> WorldView {
    let row = |id| AbilityView {
        id,
        level: Some(3),
        max_level: 4,
        aim: Aim::Unit,
        passive: false,
        on: false,
        own: Some(OwnAbilityView {
            cooldown: Some(CooldownView {
                left: Ticks::new(9),
                total: Ticks::new(9),
            }),
            mana_cost: 50,
            range: Some(600),
            learnable: false,
            enabled: true,
            charges: 0,
            charge_restore: None,
        }),
    };
    let mut largo = test_hero(
        entity(1),
        Team::Dire,
        SlotId::of::<1>(),
        HeroId::LARGO,
        seen_by,
    );
    largo.effects.clear();
    largo.abilities = vec![
        row(AbilityId::LARGO_SONG_FIGHT_SONG),
        row(AbilityId::LARGO_SONG_DOUBLE_TIME),
        row(AbilityId::LARGO_SONG_GOOD_VIBRATIONS),
        row(AbilityId::AMPHIBIAN_RHAPSODY),
    ];
    let mut pudge = test_hero(
        entity(0),
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        SEEN_BY_BOTH,
    );
    pudge.effects.clear();
    pudge.abilities = largo.abilities.clone();
    WorldView {
        tick: Tick::new(tick),
        units: vec![pudge, largo],
        players: vec![
            test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, entity(0)),
            test_player(SlotId::of::<1>(), Team::Dire, HeroId::LARGO, entity(1)),
        ],
        ..Default::default()
    }
}

fn base_bar() -> Vec<AbilityId> {
    vec![
        AbilityId::CATCHY_LICK,
        AbilityId::FROGSTOMP,
        AbilityId::CROAK_OF_GENIUS,
        AbilityId::AMPHIBIAN_RHAPSODY,
    ]
}

fn bars(tick: u32, unit: u32, bar: Vec<AbilityId>) -> SideFacts {
    SideFacts {
        tick: Tick::new(tick),
        images: Vec::new(),
        enemy_bars: vec![(entity(unit), bar)],
    }
}

fn bar_of(view: &WorldView, hero: HeroId) -> Vec<AbilityView> {
    view.units
        .iter()
        .find(|unit| unit.hero == Some(hero))
        .expect("the hero is in the view")
        .abilities
        .clone()
}

#[test]
fn side_facts_give_the_enemy_the_bar_it_is_told_in_place_of_the_songs_it_is_not() {
    let raw = largo_in_rhapsody(100, SEEN_BY_BOTH);
    let plain = bar_of(
        &SideProjector::for_replay(Team::Radiant).project_view(&raw),
        HeroId::LARGO,
    );
    assert_eq!(plain[0].id, AbilityId::LARGO_SONG_FIGHT_SONG);
    let mut projector = SideProjector::for_replay(Team::Radiant);
    projector.note_side_facts(&bars(100, 1, base_bar()));
    let told = bar_of(&projector.project_view(&raw), HeroId::LARGO);
    assert_eq!(
        told.iter().map(|ability| ability.id).collect::<Vec<_>>(),
        base_bar()
    );
    let kept = told[3];
    assert_eq!(
        kept, plain[3],
        "an ability the bars share keeps the row the snapshot has of it"
    );
    for ability in &told {
        assert_eq!(
            (
                ability.level,
                ability.mana_cost(),
                ability.range(),
                ability.cooldown_left()
            ),
            (None, None, None, Ticks::ZERO),
            "{:?} stays redacted for the other side",
            ability.id
        );
    }
}

#[test]
fn side_facts_never_change_the_bar_of_a_unit_of_the_projected_side() {
    let raw = largo_in_rhapsody(100, SEEN_BY_BOTH);
    let own = |facts: Option<SideFacts>| {
        let mut projector = SideProjector::for_replay(Team::Radiant);
        if let Some(facts) = facts {
            projector.note_side_facts(&facts);
        }
        bar_of(&projector.project_view(&raw), HeroId::PUDGE)
    };
    assert_eq!(own(Some(bars(100, 0, base_bar()))), own(None));
}

#[test]
fn side_facts_about_a_unit_in_fog_show_it_to_nobody() {
    let raw = largo_in_rhapsody(100, SEEN_BY_DIRE);
    let mut projector = SideProjector::for_replay(Team::Radiant);
    projector.note_side_facts(&bars(100, 1, base_bar()));
    let told = projector.project_view(&raw);
    assert!(
        told.units
            .iter()
            .all(|unit| unit.hero != Some(HeroId::LARGO)),
        "a bar fact does not put an unseen hero into the view"
    );
}

#[test]
fn project_record_takes_side_facts_into_the_next_snapshot_and_other_records_into_nothing() {
    let raw = phantasm_of_an_ally(100, SEEN_BY_BOTH, SEEN_BY_BOTH);
    let mut projector = SideProjector::for_replay(Team::Radiant);
    assert_eq!(
        projector.project_record(&ReplayRecord::SideFacts(images(100, &[(5, 3)]))),
        None
    );
    assert_eq!(
        projector.project_record(&ReplayRecord::Leave {
            tick: Tick::new(100),
            slot: SlotId::of::<1>()
        }),
        None
    );
    let Some(ServerMsg::Tick(side)) = projector.project_record(&ReplayRecord::Msg(
        ServerMsg::Spectate(Box::new(FullRecord {
            tick: raw.tick,
            view: raw,
            events: Vec::new(),
        })),
    )) else {
        panic!("a spectate record projects to a team tick");
    };
    assert_eq!(
        axe_owners(&side.view),
        [SlotId::of::<2>(), SlotId::of::<3>(), SlotId::of::<3>()]
    );
}

fn flat_match_info() -> MatchInfo {
    use dotaoss_proto::{MapId, ObjectiveSet, Pick, RulePreset, RuneSet, TickMode};

    let mut match_rules = crate::rules_for(MapId::DOTA, RulePreset::Default);
    match_rules.objectives = ObjectiveSet::NONE;
    match_rules.runes = RuneSet::NONE;
    MatchInfo {
        match_id: 77,
        map: MapId::DOTA,
        tick_rate: 30,
        mode: TickMode::Realtime,
        picks: vec![
            Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::AXE,
            },
            Pick {
                slot: SlotId::of::<5>(),
                team: Team::Dire,
                hero: HeroId::LINA,
            },
        ],
        cheats: false,
        neutral_items: false,
        catalogue: crate::Catalogue::FULL.items(),
        rules: match_rules,
    }
}

#[test]
fn side_projector_new_resume_state_matches_continuous_stream() {
    let info = flat_match_info();
    let key = ProjectionKey::from_seed(42);
    assert_eq!(format!("{key:?}"), "ProjectionKey(\"[redacted]\")");

    let mut continuous = SideProjector::new(Side::Radiant, &info, key).expect("projector");
    let mut split = SideProjector::new(Side::Radiant, &info, key).expect("projector");

    let rad_id = EntityId::new(1, 1);
    let dire_id = EntityId::new(2, 1);
    let mut rad = test_hero(
        rad_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::AXE,
        SEEN_BY_BOTH,
    );
    rad.pos = Vec2::from_ints(1200, 1200);
    rad.set_vision_radius(Some(Fixed::from_int(800)));
    let mut dire = test_hero(
        dire_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::LINA,
        SEEN_BY_DIRE,
    );
    dire.pos = Vec2::from_ints(14000, 14000);
    dire.level = 4;

    let rec1 = SpectatorRecord {
        tick: Tick::new(1),
        view: WorldView {
            tick: Tick::new(1),
            units: vec![rad.clone(), dire.clone()],
            players: vec![
                test_player(SlotId::of::<0>(), Team::Radiant, HeroId::AXE, rad_id),
                test_player(SlotId::of::<5>(), Team::Dire, HeroId::LINA, dire_id),
            ],
            felled_trees: vec![0, 1],
            ..Default::default()
        },
        side_facts: SideFacts {
            tick: Tick::new(1),
            ..Default::default()
        },
        events: Vec::new(),
        orders: Vec::new(),
    };

    let mut out_cont = SideRecord::empty(Team::Radiant);
    let mut out_split = SideRecord::empty(Team::Radiant);
    continuous
        .project_into(&rec1, None, &mut out_cont)
        .expect("cont tick 1");
    split
        .project_into(&rec1, None, &mut out_split)
        .expect("split tick 1");
    assert_eq!(out_cont, out_split);

    // Pause, capture state, resume on a brand-new projector, and verify tick 2 matches identically.
    let saved = split.state();
    assert_eq!(saved.team, Side::Radiant);
    assert!(saved.known_handles > 0);
    let mut resumed = SideProjector::resume(&saved, &info, key).expect("resume");

    dire.pos = Vec2::from_ints(1400, 1200);
    dire.seen_by = Some(SEEN_BY_BOTH);
    let rec2 = SpectatorRecord {
        tick: Tick::new(2),
        view: WorldView {
            tick: Tick::new(2),
            units: vec![rad, dire],
            players: vec![
                test_player(SlotId::of::<0>(), Team::Radiant, HeroId::AXE, rad_id),
                test_player(SlotId::of::<5>(), Team::Dire, HeroId::LINA, dire_id),
            ],
            felled_trees: vec![0, 1],
            ..Default::default()
        },
        side_facts: SideFacts {
            tick: Tick::new(2),
            ..Default::default()
        },
        events: vec![EventKind::LevelUp {
            unit: dire_id,
            level: 4,
        }],
        orders: Vec::new(),
    };

    continuous
        .project_into(&rec2, None, &mut out_cont)
        .expect("cont tick 2");
    resumed
        .project_into(&rec2, None, &mut out_split)
        .expect("resumed tick 2");
    assert_eq!(out_cont, out_split);
    assert_eq!(continuous.state(), resumed.state());
}

#[test]
fn side_projector_project_into_precomputed_sight_matches_internal_sight() {
    let info = flat_match_info();
    let geometry = MatchGeometry::new(&info).expect("geometry");
    let sight_map = SightMap::from_geometry(&geometry).expect("sight map");
    let key = ProjectionKey::from_seed(99);

    let mut internal = SideProjector::new(Side::Radiant, &info, key).expect("internal");
    let mut precomputed = SideProjector::new(Side::Radiant, &info, key).expect("precomputed");

    let rad_id = EntityId::new(1, 1);
    let mut rad = test_hero(
        rad_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::AXE,
        SEEN_BY_BOTH,
    );
    let near_tree_pos = geometry.trees()[0];
    let far_tree_idx = geometry
        .trees()
        .iter()
        .position(|&p| !p.within(near_tree_pos, Fixed::from_int(4000)))
        .expect("far tree") as u32;
    let far_tree_pos = geometry.trees()[far_tree_idx as usize];
    rad.pos = near_tree_pos;
    rad.set_vision_radius(Some(Fixed::from_int(800)));

    let rec = SpectatorRecord {
        tick: Tick::new(10),
        view: WorldView {
            tick: Tick::new(10),
            units: vec![rad],
            players: vec![test_player(
                SlotId::of::<0>(),
                Team::Radiant,
                HeroId::AXE,
                rad_id,
            )],
            felled_trees: vec![0, far_tree_idx],
            ..Default::default()
        },
        side_facts: SideFacts {
            tick: Tick::new(10),
            ..Default::default()
        },
        events: vec![
            EventKind::TreeFelled {
                at: near_tree_pos,
                by: Some(rad_id),
            },
            EventKind::TreeFelled {
                at: far_tree_pos,
                by: None,
            },
        ],
        orders: Vec::new(),
    };

    let mut cache = SightCache::new();
    let mut sight = Sight::default();
    Sight::compute_into(
        &sight_map,
        rec.tick,
        &VisionFrame::from_view(&rec.view),
        &mut cache,
        &mut sight,
    )
    .expect("sight compute");

    let mut out_internal = SideRecord::empty(Team::Radiant);
    let mut out_precomputed = SideRecord::empty(Team::Radiant);
    internal
        .project_into(&rec, None, &mut out_internal)
        .expect("internal project");
    precomputed
        .project_into(&rec, Some(&sight), &mut out_precomputed)
        .expect("precomputed project");

    assert_eq!(out_internal, out_precomputed);
    assert_eq!(out_internal.view.felled_trees, vec![0]);
    assert_eq!(out_internal.events.len(), 1);
}

#[test]
fn redact_open_view_strips_settled_and_private_neutral_offers() {
    use dotaoss_proto::OrderSettlement;

    let unit_id = EntityId::new(1, 1);
    let mut seated = test_player(SlotId::of::<0>(), Team::Radiant, HeroId::AXE, unit_id);
    seated.own_mut().neutral_offers = vec![NeutralOfferView {
        tier: 1,
        madstone: 6,
        madstone_cap: Some(10),
        crafted_tier: 0,
        recrafts: 0,
        offer_tier: Some(1),
        craft_cost: Some(6),
        artifacts: vec![ItemId::GRISGRIS],
        enchantments: Vec::new(),
        selected_artifact: None,
        selected_enchantment: None,
    }];
    let view = WorldView {
        tick: Tick::new(5),
        players: vec![seated],
        order_delays: vec![OrderDelayView {
            slot: SlotId::of::<0>(),
            ticks: Ticks::new(3),
            settled: Some(OrderSettlement {
                connection: Some(dotaoss_proto::PlayerId(7)),
                sequence: 12,
                seen: Some(Tick::new(4)),
                tick: Tick::new(5),
            }),
        }],
        ..Default::default()
    };

    assert!(open_view_needs_redaction(&view));
    let open = redact_open_view(&view);
    assert!(!open_view_needs_redaction(&open));
    assert_eq!(open.tick, Tick::new(5));
    assert_eq!(open.order_delays[0].settled, None);
    assert_eq!(
        open.players[0].neutral_offer(),
        None,
        "open-spectator view must strip private neutral_offer"
    );
}

#[test]
fn resolve_visible_and_remap_orders_never_mint_handles() {
    use dotaoss_proto::{Order, SlotOrder};

    let info = flat_match_info();
    let key = ProjectionKey::from_seed(123);
    let mut proj = SideProjector::new(Side::Radiant, &info, key).expect("projector");

    let rad_id = EntityId::new(1, 1);
    let hidden_dire = EntityId::new(2, 1);
    let rec = SpectatorRecord {
        tick: Tick::new(1),
        view: WorldView {
            tick: Tick::new(1),
            units: vec![
                test_hero(
                    rad_id,
                    Team::Radiant,
                    SlotId::of::<0>(),
                    HeroId::AXE,
                    SEEN_BY_BOTH,
                ),
                test_hero(
                    hidden_dire,
                    Team::Dire,
                    SlotId::of::<5>(),
                    HeroId::LINA,
                    SEEN_BY_DIRE,
                ),
            ],
            players: vec![
                test_player(SlotId::of::<0>(), Team::Radiant, HeroId::AXE, rad_id),
                test_player(SlotId::of::<5>(), Team::Dire, HeroId::LINA, hidden_dire),
            ],
            ..Default::default()
        },
        side_facts: SideFacts {
            tick: Tick::new(1),
            ..Default::default()
        },
        events: Vec::new(),
        orders: Vec::new(),
    };
    let mut out = SideRecord::empty(Team::Radiant);
    proj.project_into(&rec, None, &mut out).expect("project");

    let before = proj.state();
    let rad_local = proj.remapped_id(rad_id).expect("rad named");
    assert_eq!(proj.resolve_visible(rad_local), Some(rad_id));
    assert_eq!(proj.resolve_visible(projected_name(999)), None);
    assert_eq!(proj.resolve_visible(rad_id), None);

    let mut remapped = Vec::new();
    let orders = [
        SlotOrder::unit(
            SlotId::of::<0>(),
            Some(rad_id),
            Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(hidden_dire),
            },
            QueueMode::Now,
        ),
        SlotOrder::unit(
            SlotId::of::<0>(),
            Some(rad_id),
            Order::Move {
                target: dotaoss_proto::NavTarget::None,
            },
            QueueMode::Append,
        ),
        SlotOrder::unit(
            SlotId::of::<5>(),
            Some(hidden_dire),
            Order::Move {
                target: dotaoss_proto::NavTarget::None,
            },
            QueueMode::Now,
        ),
    ];
    proj.remap_orders_into(SlotId::of::<0>(), &orders, &mut remapped);
    assert_eq!(remapped.len(), 1);
    assert_eq!(
        remapped[0],
        SlotOrder::unit(
            SlotId::of::<0>(),
            Some(rad_local),
            Order::Move {
                target: dotaoss_proto::NavTarget::None,
            },
            QueueMode::Append,
        )
    );
    assert_eq!(proj.state(), before, "read-only queries must never mint");
}

#[test]
fn fog_indistinguishability_hidden_enemy_mutations_leave_side_record_identical() {
    let info = flat_match_info();
    let key = ProjectionKey::from_seed(555);
    let rad_id = EntityId::new(1, 1);
    let dire_a = EntityId::new(2, 1);
    let dire_b = EntityId::new(50, 7);
    let make_record =
        |enemy_id: EntityId, pos: Vec2, hp: i32, level: u8, items: Vec<Option<ItemView>>| {
            let mut rad = test_hero(
                rad_id,
                Team::Radiant,
                SlotId::of::<0>(),
                HeroId::AXE,
                SEEN_BY_BOTH,
            );
            rad.pos = Vec2::from_ints(1200, 1200);
            rad.set_vision_radius(Some(Fixed::from_int(800)));
            let mut dire = test_hero(
                enemy_id,
                Team::Dire,
                SlotId::of::<5>(),
                HeroId::LINA,
                SEEN_BY_DIRE,
            );
            dire.pos = pos;
            dire.hp = hp;
            dire.level = level;
            dire.items = items;
            let mut dire_player =
                test_player(SlotId::of::<5>(), Team::Dire, HeroId::LINA, enemy_id);
            dire_player.level = level;
            dire_player.set_gold(Some(hp));
            SpectatorRecord {
                tick: Tick::new(2),
                view: WorldView {
                    tick: Tick::new(2),
                    units: vec![rad, dire],
                    players: vec![
                        test_player(SlotId::of::<0>(), Team::Radiant, HeroId::AXE, rad_id),
                        dire_player,
                    ],
                    ..Default::default()
                },
                side_facts: SideFacts {
                    tick: Tick::new(2),
                    ..Default::default()
                },
                events: Vec::new(),
                orders: Vec::new(),
            }
        };

    let rec_a = make_record(dire_a, Vec2::from_ints(14000, 14000), 500, 3, Vec::new());
    let rec_b = make_record(
        dire_b,
        Vec2::from_ints(12345, 11111),
        123,
        15,
        vec![Some(ItemView {
            id: ItemId::BLINK_DAGGER,
            level: 1,
            charges: None,
            mode: None,
            aim: Some(Aim::Point),
            owner: SlotId::of::<5>(),
            dispenser: None,
            rune: None,
            expires_in: None,
            on: None,
            own: Some(OwnItemView {
                cooldown: Some(CooldownView {
                    left: Ticks::new(5),
                    total: Ticks::new(5),
                }),
                mute_left: Ticks::new(0),
                mana_cost: 0,
                range: Some(1200),
                recharge_left: Ticks::ZERO,
                selling: false,
                locked: false,
                disassembly: None,
                sell_price: None,
                rune_left: None,
            }),
        })],
    );

    let mut proj_a = SideProjector::new(Side::Radiant, &info, key).expect("a");
    let mut proj_b = SideProjector::new(Side::Radiant, &info, key).expect("b");
    let mut out_a = SideRecord::empty(Team::Radiant);
    let mut out_b = SideRecord::empty(Team::Radiant);
    proj_a.project_into(&rec_a, None, &mut out_a).expect("a");
    proj_b.project_into(&rec_b, None, &mut out_b).expect("b");

    assert_eq!(out_a, out_b);
    assert_eq!(
        dotaoss_proto::encode_frame_to_vec(&out_a.view).expect("encode a"),
        dotaoss_proto::encode_frame_to_vec(&out_b.view).expect("encode b"),
    );
}

#[test]
fn project_into_precomputed_sight_preserves_essence_distiller_extra_sights() {
    use crate::vision::{Sight, SightCache, SightMap, VisionFrame};

    let info = flat_match_info();
    let geometry = MatchGeometry::new(&info).expect("geometry");
    let sight_map = SightMap::from_geometry(&geometry).expect("sight map");
    let key = ProjectionKey::from_bytes([0x5Au8; 32]);

    let rad_id = EntityId::new(10, 1);
    let dire_id = EntityId::new(11, 1);
    let rad_pos = Vec2::from_ints(2000, 2000);
    let bottle_pos = Vec2::from_ints(7000, 7000);
    let dire_pos = Vec2::from_ints(7050, 7000);

    let mut rad_unit = test_hero(
        rad_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::AXE,
        SEEN_BY_BOTH,
    );
    rad_unit.pos = rad_pos;
    rad_unit.set_vision_radius(Some(Fixed::from_int(800)));
    let mut dire_unit = test_hero(
        dire_id,
        Team::Dire,
        SlotId::of::<1>(),
        HeroId::LINA,
        SEEN_BY_DIRE,
    );
    dire_unit.pos = dire_pos;
    dire_unit.set_vision_radius(Some(Fixed::from_int(800)));

    let make_view = |tick: u32, extra_zone: bool| {
        let mut view = WorldView {
            tick: Tick::new(tick),
            viewer: None,
            units: vec![rad_unit.clone(), dire_unit.clone()],
            players: vec![
                test_player(SlotId::of::<0>(), Team::Radiant, HeroId::AXE, rad_id),
                test_player(SlotId::of::<1>(), Team::Dire, HeroId::LINA, dire_id),
            ],
            ..Default::default()
        };
        if extra_zone {
            view.ground_zones.push(dotaoss_proto::GroundZoneView {
                id: 1,
                inflictor: Inflictor::Ability(AbilityId::LIGHT_STRIKE_ARRAY),
                team: Team::Dire,
                at: dire_pos,
                shape: ZoneShape::Circle { radius: 200 },
                host: None,
                remaining: Ticks::new(30),
                formation: Ticks::new(30),
            });
        }
        view
    };

    // Tick 1: Radiant drops Essence Distiller at `bottle_pos` (far from Radiant hero).
    let rec1 = SpectatorRecord {
        tick: Tick::new(1),
        view: make_view(1, false),
        side_facts: SideFacts {
            tick: Tick::new(1),
            ..Default::default()
        },
        events: vec![EventKind::ItemUsed {
            caster: Some(rad_id),
            item: ItemId::ESSENCE_DISTILLER,
            at: Some(bottle_pos),
            target: None,
        }],
        orders: Vec::new(),
    };
    // Tick 2: Dire casts a ground zone at `dire_pos` (inside the ground bottle's vision, outside
    // Radiant hero's 800u vision).
    let rec2 = SpectatorRecord {
        tick: Tick::new(2),
        view: make_view(2, true),
        side_facts: SideFacts {
            tick: Tick::new(2),
            ..Default::default()
        },
        events: vec![EventKind::AbilityCast {
            caster: dire_id,
            ability: AbilityId::LIGHT_STRIKE_ARRAY,
            point: Some(dire_pos),
            aim_end: None,
            target: None,
            facing: None,
            level: Some(1),
            audience: None,
        }],
        orders: Vec::new(),
    };

    let mut proj_none = SideProjector::new(Side::Radiant, &info, key).expect("none");
    let mut proj_some = SideProjector::new(Side::Radiant, &info, key).expect("some");
    let mut out_none = SideRecord::empty(Team::Radiant);
    let mut out_some = SideRecord::empty(Team::Radiant);
    let mut cache = SightCache::new();
    let mut precomputed = Sight::default();

    for rec in [&rec1, &rec2] {
        // Precomputed sight intentionally omits `extra_sights` (matching a plain view-only compute).
        Sight::compute_into(
            &sight_map,
            rec.tick,
            &VisionFrame::from_view(&rec.view),
            &mut cache,
            &mut precomputed,
        )
        .expect("compute sight");
        proj_none
            .project_into(rec, None, &mut out_none)
            .expect("project None");
        proj_some
            .project_into(rec, Some(&precomputed), &mut out_some)
            .expect("project Some");
        assert_eq!(
            out_some,
            out_none,
            "Some(sight) and None must match on tick {} with active Essence Distiller",
            rec.tick.index()
        );
    }

    // Confirm the bottle actually revealed the ground zone (non-vacuous test).
    assert!(
        !out_some.view.ground_zones.is_empty(),
        "Essence Distiller bottle vision must reveal the Dire ground zone on the Some(sight) path"
    );

    // P2 #10: `project_into` reuses `out.view` Vec allocations in place across ticks.
    let cap_units = out_some.view.units.capacity();
    let ptr_units = out_some.view.units.as_ptr();
    assert!(cap_units >= 1);
    let rec3 = SpectatorRecord {
        tick: Tick::new(3),
        view: make_view(3, true),
        side_facts: SideFacts {
            tick: Tick::new(3),
            ..Default::default()
        },
        events: Vec::new(),
        orders: Vec::new(),
    };
    proj_some
        .project_into(&rec3, Some(&precomputed), &mut out_some)
        .expect("project tick 3");
    assert_eq!(
        out_some.view.units.as_ptr(),
        ptr_units,
        "project_into must reuse out.view.units buffer in place across ticks"
    );
}

#[test]
fn fatal_tick_damage_and_attack_on_visible_enemy_are_preserved_while_fogged_stay_hidden() {
    let info = flat_match_info();
    let key = ProjectionKey::from_bytes([0x3Cu8; 32]);
    let rad_id = EntityId::new(1, 1);
    let seen_dire_id = EntityId::new(2, 1);
    let fog_dire_id = EntityId::new(3, 1);
    let rad_unit = test_hero(
        rad_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::LINA,
        SEEN_BY_BOTH,
    );
    let seen_dire = test_hero(
        seen_dire_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::ZEUS,
        SEEN_BY_BOTH,
    );
    let fog_dire = test_hero(
        fog_dire_id,
        Team::Dire,
        SlotId::of::<6>(),
        HeroId::LION,
        SEEN_BY_DIRE,
    );
    let players = vec![
        test_player(SlotId::of::<0>(), Team::Radiant, HeroId::LINA, rad_id),
        test_player(SlotId::of::<5>(), Team::Dire, HeroId::ZEUS, seen_dire_id),
        test_player(SlotId::of::<6>(), Team::Dire, HeroId::LION, fog_dire_id),
    ];

    let rec1 = SpectatorRecord {
        tick: Tick::new(1),
        view: WorldView {
            tick: Tick::new(1),
            units: vec![rad_unit.clone(), seen_dire, fog_dire],
            players: players.clone(),
            ..Default::default()
        },
        side_facts: SideFacts {
            tick: Tick::new(1),
            ..Default::default()
        },
        events: Vec::new(),
        orders: Vec::new(),
    };
    // Tick 2: both Dire heroes died (removed from `view.units`). Radiant saw `seen_dire_id`
    // on tick 1 so fatal AttackLaunched/Damaged on it must remain visible; `fog_dire_id` was
    // never visible so its Damaged event stays hidden.
    let rec2 = SpectatorRecord {
        tick: Tick::new(2),
        view: WorldView {
            tick: Tick::new(2),
            units: vec![rad_unit],
            players,
            ..Default::default()
        },
        side_facts: SideFacts {
            tick: Tick::new(2),
            ..Default::default()
        },
        events: vec![
            EventKind::AttackLaunched {
                attacker: rad_id,
                target: Some(seen_dire_id),
            },
            EventKind::Damaged {
                source: Some(rad_id),
                target: seen_dire_id,
                amount: 120,
                kind: dotaoss_proto::DamageKind::Magical,
                inflictor: Some(Inflictor::Ability(AbilityId::LAGUNA_BLADE)),
                removal: false,
                critical: false,
            },
            EventKind::Damaged {
                source: Some(rad_id),
                target: fog_dire_id,
                amount: 120,
                kind: dotaoss_proto::DamageKind::Magical,
                inflictor: None,
                removal: false,
                critical: false,
            },
        ],
        orders: Vec::new(),
    };

    let mut proj = SideProjector::new(Side::Radiant, &info, key).expect("proj");
    let mut out = SideRecord::empty(Team::Radiant);
    proj.project_into(&rec1, None, &mut out).expect("tick 1");
    let seen_alias = proj
        .remapped_id(seen_dire_id)
        .expect("seen Dire hero alias");
    proj.project_into(&rec2, None, &mut out).expect("tick 2");

    assert_eq!(
        out.events.len(),
        2,
        "only seen enemy events kept: {:?}",
        out.events
    );
    assert!(matches!(
        out.events[0],
        EventKind::AttackLaunched { target: Some(t), .. } if t == seen_alias
    ));
    assert!(matches!(
        out.events[1],
        EventKind::Damaged { target, amount: 120, .. } if target == seen_alias
    ));
}

#[test]
fn project_view_for_team_exposes_visible_enemy_learned_talents_without_learnability() {
    let own_id = EntityId::new(1, 1);
    let visible_foe_id = EntityId::new(2, 1);
    let fogged_foe_id = EntityId::new(3, 1);
    let mut own = test_hero(
        own_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    own.effects.clear();
    let mut visible_foe = test_hero(
        visible_foe_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::LINA,
        SeenBy {
            radiant: true,
            dire: true,
        },
    );
    visible_foe.effects.clear();
    let mut fogged_foe = test_hero(
        fogged_foe_id,
        Team::Dire,
        SlotId::of::<6>(),
        HeroId::SLARK,
        SeenBy {
            radiant: false,
            dire: true,
        },
    );
    fogged_foe.effects.clear();

    let raw = WorldView {
        tick: Tick::new(20),
        viewer: None,
        units: vec![own, visible_foe, fogged_foe],
        players: vec![
            test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, own_id),
            test_player(SlotId::of::<5>(), Team::Dire, HeroId::LINA, visible_foe_id),
            test_player(SlotId::of::<6>(), Team::Dire, HeroId::SLARK, fogged_foe_id),
        ],
        talents: vec![
            TalentView {
                slot: SlotId::of::<0>(),
                learned: Talents { bits: 0b0001 },
                attribute_bonus: 1,
                may_learn: Some(Talents { bits: 0b0100 }),
                may_learn_attribute_bonus: Some(true),
            },
            TalentView {
                slot: SlotId::of::<5>(),
                learned: Talents { bits: 0b1010 },
                attribute_bonus: 2,
                may_learn: Some(Talents { bits: 0b0001 }),
                may_learn_attribute_bonus: Some(true),
            },
            TalentView {
                slot: SlotId::of::<6>(),
                learned: Talents { bits: 0b0010 },
                attribute_bonus: 0,
                may_learn: Some(Talents { bits: 0b0001 }),
                may_learn_attribute_bonus: Some(false),
            },
        ],
        ..Default::default()
    };

    let rad = project_view_for_team(&raw, Team::Radiant, None);
    assert_eq!(
        rad.talents,
        vec![
            TalentView {
                slot: SlotId::of::<0>(),
                learned: Talents { bits: 0b0001 },
                attribute_bonus: 1,
                may_learn: Some(Talents { bits: 0b0100 }),
                may_learn_attribute_bonus: Some(true),
            },
            TalentView {
                slot: SlotId::of::<5>(),
                learned: Talents { bits: 0b1010 },
                attribute_bonus: 2,
                may_learn: None,
                may_learn_attribute_bonus: None,
            },
        ]
    );
}

#[test]
fn cold_start_and_hero_absent_illusion_never_backfill_sheet_from_fogged_hero() {
    let rad_id = EntityId::new(1, 1);
    let dire_hero_id = EntityId::new(2, 1);
    let dire_ill_id = EntityId::new(9, 1);
    let seen_both = SeenBy {
        radiant: true,
        dire: true,
    };
    let fogged = SeenBy {
        radiant: false,
        dire: true,
    };
    let make_ill = |tick: u32| {
        let mut ill = test_hero(
            dire_ill_id,
            Team::Dire,
            SlotId::of::<5>(),
            HeroId::SHADOW_FIEND,
            seen_both,
        );
        ill.level = 12;
        ill.armor = Fixed::from_int(15);
        ill.is_illusion = true;
        ill.effects = vec![EffectView {
            id: EffectId::ILLUSION,
            key: 1,
            time: Some(CooldownView {
                left: Ticks::new(400u32.saturating_sub(tick)),
                total: Ticks::new(600),
            }),
            stacks: None,
            caster: Some(dire_hero_id),
            inflictor: Some(Inflictor::Item(ItemId::MANTA)),
            effective_controls: 0,
        }];
        ill
    };
    let make_hero = |level: u8, armor: i32| {
        let mut hero = test_hero(
            dire_hero_id,
            Team::Dire,
            SlotId::of::<5>(),
            HeroId::SHADOW_FIEND,
            fogged,
        );
        hero.level = level;
        hero.armor = Fixed::from_int(armor);
        hero.effects.clear();
        hero
    };
    let make_view = |tick: u32, include_hero: bool, hero_level: u8, hero_armor: i32| {
        let mut units = vec![test_hero(
            rad_id,
            Team::Radiant,
            SlotId::of::<0>(),
            HeroId::PUDGE,
            seen_both,
        )];
        if include_hero {
            units.push(make_hero(hero_level, hero_armor));
        }
        units.push(make_ill(tick));
        WorldView {
            tick: Tick::new(tick),
            viewer: None,
            units,
            players: vec![
                test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, rad_id),
                test_player(
                    SlotId::of::<5>(),
                    Team::Dire,
                    HeroId::SHADOW_FIEND,
                    dire_hero_id,
                ),
            ],
            ..Default::default()
        }
    };

    // 1. Cold-start replay projector starting mid-match must never backfill the standing
    //    illusion from the fogged hero across subsequent snapshots.
    let mut cold = SideProjector::for_replay(Team::Radiant);
    for tick in 100..105 {
        let projected = cold.project_view(&make_view(tick, true, 18, 29));
        let shown = projected
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::SHADOW_FIEND))
            .expect("visible Shadow Fiend illusion");
        assert_eq!(shown.level, 12, "cold-start tick {tick} leaked hero level");
        assert_eq!(
            shown.armor,
            Fixed::from_int(15),
            "cold-start tick {tick} leaked hero armor"
        );
    }

    // 2. An illusion born while its hero was absent (dead) must never backfill later when
    //    the hero returns in fog with upgraded stats.
    let mut dead_birth = SideProjector::for_replay(Team::Radiant);
    let initial = dead_birth.project_view(&WorldView {
        tick: Tick::new(50),
        viewer: None,
        units: vec![test_hero(
            rad_id,
            Team::Radiant,
            SlotId::of::<0>(),
            HeroId::PUDGE,
            seen_both,
        )],
        players: vec![
            test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, rad_id),
            test_player(
                SlotId::of::<5>(),
                Team::Dire,
                HeroId::SHADOW_FIEND,
                dire_hero_id,
            ),
        ],
        ..Default::default()
    });
    assert_eq!(initial.tick, Tick::new(50));
    // Tick 51: illusion spawns while hero has no unit row (dead).
    let birth = dead_birth.project_view(&make_view(51, false, 12, 15));
    assert_eq!(birth.tick, Tick::new(51));
    // Ticks 52..55: hero respawns in fog at level 18 with 29 armor.
    for tick in 52..56 {
        let projected = dead_birth.project_view(&make_view(tick, true, 18, 29));
        let shown = projected
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::SHADOW_FIEND))
            .expect("visible Shadow Fiend illusion");
        assert_eq!(
            shown.level, 12,
            "post-respawn tick {tick} leaked hero level"
        );
        assert_eq!(
            shown.armor,
            Fixed::from_int(15),
            "post-respawn tick {tick} leaked hero armor"
        );
    }
}

#[test]
fn same_tick_multi_body_teleported_events_match_ended_sight_and_landed_status() {
    use dotaoss_proto::{LaterFact, RelocationCause};

    let own_id = EntityId::new(1, 1);
    let dire_hero_id = EntityId::new(2, 1);
    let dire_double_id = EntityId::new(3, 1);
    let seen_tower_id = EntityId::new(4, 1);
    let fog_tower_id = EntityId::new(5, 1);

    let seen_dest = Vec2::from_ints(2400, 2000);
    let fog_dest = Vec2::from_ints(13400, 13400);
    let start_pos = Vec2::from_ints(14000, 14000);

    let mut own = test_hero(
        own_id,
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::PUDGE,
        SeenBy {
            radiant: true,
            dire: false,
        },
    );
    own.pos = seen_dest;
    own.set_vision_radius(Some(Fixed::from_int(1800)));

    let mut dire_hero = test_hero(
        dire_hero_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::ARC_WARDEN,
        SeenBy {
            radiant: false,
            dire: true,
        },
    );
    dire_hero.pos = start_pos;

    let mut dire_double = test_hero(
        dire_double_id,
        Team::Dire,
        SlotId::of::<5>(),
        HeroId::ARC_WARDEN,
        SeenBy {
            radiant: false,
            dire: true,
        },
    );
    dire_double.pos = offset_xy(start_pos, 0, 150);

    let make_tower = |id: EntityId, pos: Vec2| {
        let mut t = test_hero(
            id,
            Team::Dire,
            SlotId::of::<5>(),
            HeroId::ARC_WARDEN,
            SeenBy {
                radiant: true,
                dire: true,
            },
        );
        t.kind = UnitKind::Tower;
        t.hero = None;
        t.owner = None;
        t.pos = pos;
        t.set_vision_radius(Some(Fixed::from_int(1900)));
        t
    };
    let seen_tower = make_tower(seen_tower_id, Vec2::from_ints(2500, 2000));
    let fog_tower = make_tower(fog_tower_id, Vec2::from_ints(13500, 13500));

    let mk_tp = |building: EntityId, destination: Vec2, ticks_left: u32| TeleportView {
        slot: SlotId::of::<5>(),
        team: Team::Dire,
        building,
        destination,
        ticks_left: Ticks::new(ticks_left),
        ticks_total: Ticks::new(90),
    };

    let make_view = |tick: u32,
                     hero_pos: Vec2,
                     double_pos: Vec2,
                     primary: Option<TeleportView>,
                     extra: Option<TeleportView>| {
        let mut h = dire_hero.clone();
        h.pos = hero_pos;
        let mut d = dire_double.clone();
        d.pos = double_pos;
        WorldView {
            tick: Tick::new(tick),
            viewer: None,
            units: vec![own.clone(), h, d, seen_tower.clone(), fog_tower.clone()],
            players: vec![
                test_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, own_id),
                test_player(
                    SlotId::of::<5>(),
                    Team::Dire,
                    HeroId::ARC_WARDEN,
                    dire_hero_id,
                ),
            ],
            teleports: primary.into_iter().collect(),
            later: extra.into_iter().map(LaterFact::ExtraTeleport).collect(),
            ..Default::default()
        }
    };

    // 1. Both bodies land on the same tick (one seen, one fogged) with an interleaved visible
    //    event: replay must keep exactly one Teleported, in the exact chronological slot of the
    //    sighted landing (after TreeGrew when fog landed first).
    {
        let mut proj = SideProjector::for_replay(Team::Radiant);
        let seen_tp = mk_tp(seen_tower_id, seen_dest, 1);
        let fog_tp = mk_tp(fog_tower_id, fog_dest, 1);
        assert_eq!(
            proj.project_view(&make_view(
                100,
                start_pos,
                offset_xy(start_pos, 0, 150),
                Some(fog_tp),
                Some(seen_tp)
            ))
            .teleports
            .len(),
            1
        );
        assert_eq!(
            proj.project_view(&make_view(101, fog_dest, seen_dest, None, None))
                .tick,
            Tick::new(101)
        );
        let visible_tree = EventKind::TreeGrew {
            at: Vec2::from_ints(2200, 2000),
        };
        let events = [
            EventKind::Teleported {
                slot: SlotId::of::<5>(),
                landed: true,
            },
            visible_tree.clone(),
            EventKind::Teleported {
                slot: SlotId::of::<5>(),
                landed: true,
            },
            EventKind::PositionDiscontinuity {
                entity: dire_hero_id,
                from: Some(start_pos),
                to: Some(fog_dest),
                cause: RelocationCause::Teleport,
                inflictor: Some(Inflictor::Item(ItemId::TOWN_PORTAL_SCROLL)),
            },
            EventKind::PositionDiscontinuity {
                entity: dire_double_id,
                from: Some(offset_xy(start_pos, 0, 150)),
                to: Some(seen_dest),
                cause: RelocationCause::Teleport,
                inflictor: Some(Inflictor::Item(ItemId::TOWN_PORTAL_SCROLL)),
            },
        ];
        let projected = proj.project_events(&events);
        let tp_positions: Vec<(usize, bool)> = projected
            .iter()
            .enumerate()
            .filter_map(|(i, e)| match *e {
                EventKind::Teleported { landed, .. } => Some((i, landed)),
                _ => None,
            })
            .collect();
        let tree_pos = projected
            .iter()
            .position(|e| *e == visible_tree)
            .expect("visible TreeGrew must survive");
        assert_eq!(
            tp_positions.len(),
            1,
            "same-tick landing with one sighted and one fogged body must emit one Teleported"
        );
        assert!(tp_positions[0].1);
        assert!(
            tp_positions[0].0 > tree_pos,
            "kept Teleported must preserve the sighted landing's order after TreeGrew: {projected:?}"
        );
    }

    // 2. Mixed same-tick without jumps: ticks_left <= 1 (natural landing) vs ticks_left > 1
    //    (early interrupt) must match both count AND landed flag in both visibility polarities.
    for (label, seen_ticks, fog_ticks, want_landed) in [
        ("seen due lands, fog early interrupted", 1, 40, true),
        ("fog due lands, seen early interrupted", 40, 1, false),
    ] {
        let mut proj = SideProjector::for_replay(Team::Radiant);
        let seen_tp = mk_tp(seen_tower_id, seen_dest, seen_ticks);
        let fog_tp = mk_tp(fog_tower_id, fog_dest, fog_ticks);
        assert_eq!(
            proj.project_view(&make_view(
                200,
                start_pos,
                offset_xy(start_pos, 0, 150),
                Some(seen_tp),
                Some(fog_tp)
            ))
            .teleports
            .len(),
            1
        );
        assert_eq!(
            proj.project_view(&make_view(
                201,
                start_pos,
                offset_xy(start_pos, 0, 150),
                None,
                None
            ))
            .tick,
            Tick::new(201)
        );
        let projected = proj.project_events(&[
            EventKind::Teleported {
                slot: SlotId::of::<5>(),
                landed: true,
            },
            EventKind::Teleported {
                slot: SlotId::of::<5>(),
                landed: false,
            },
        ]);
        assert_eq!(
            projected,
            vec![EventKind::Teleported {
                slot: SlotId::of::<5>(),
                landed: want_landed,
            }],
            "{label}: replay must emit only the sighted body's landed={want_landed}"
        );
    }

    // 3. Mixed same-tick when BOTH ended teleports had ticks_left == 1 (one lands, the other is
    //    interrupted on its final tick): PositionDiscontinuity identifies which destination landed.
    for (label, jump_dest, want_landed) in [
        (
            "seen lands at ticks_left=1, fog interrupted at ticks_left=1",
            seen_dest,
            true,
        ),
        (
            "fog lands at ticks_left=1, seen interrupted at ticks_left=1",
            fog_dest,
            false,
        ),
    ] {
        let mut proj = SideProjector::for_replay(Team::Radiant);
        let seen_tp = mk_tp(seen_tower_id, seen_dest, 1);
        let fog_tp = mk_tp(fog_tower_id, fog_dest, 1);
        assert_eq!(
            proj.project_view(&make_view(
                300,
                start_pos,
                offset_xy(start_pos, 0, 150),
                Some(seen_tp),
                Some(fog_tp)
            ))
            .teleports
            .len(),
            1
        );
        let (h_pos, d_pos) = if jump_dest == seen_dest {
            (seen_dest, offset_xy(start_pos, 0, 150))
        } else {
            (start_pos, fog_dest)
        };
        assert_eq!(
            proj.project_view(&make_view(301, h_pos, d_pos, None, None))
                .tick,
            Tick::new(301)
        );
        let jumper = if jump_dest == seen_dest {
            dire_hero_id
        } else {
            dire_double_id
        };
        let projected = proj.project_events(&[
            EventKind::Teleported {
                slot: SlotId::of::<5>(),
                landed: true,
            },
            EventKind::Teleported {
                slot: SlotId::of::<5>(),
                landed: false,
            },
            EventKind::PositionDiscontinuity {
                entity: jumper,
                from: Some(start_pos),
                to: Some(jump_dest),
                cause: RelocationCause::Teleport,
                inflictor: Some(Inflictor::Item(ItemId::TOWN_PORTAL_SCROLL)),
            },
        ]);
        let teleports: Vec<EventKind> = projected
            .into_iter()
            .filter(|e| matches!(e, EventKind::Teleported { .. }))
            .collect();
        assert_eq!(
            teleports,
            vec![EventKind::Teleported {
                slot: SlotId::of::<5>(),
                landed: want_landed,
            }],
            "{label}: replay must emit only the sighted body's landed={want_landed}"
        );
    }

    // 4. Single body interrupted on its final tick (ticks_left == 1, landed: false) at a sighted
    //    tower must still be delivered.
    {
        let mut proj = SideProjector::for_replay(Team::Radiant);
        let seen_tp = mk_tp(seen_tower_id, seen_dest, 1);
        assert_eq!(
            proj.project_view(&make_view(
                400,
                start_pos,
                offset_xy(start_pos, 0, 150),
                Some(seen_tp),
                None
            ))
            .teleports
            .len(),
            1
        );
        assert_eq!(
            proj.project_view(&make_view(
                401,
                start_pos,
                offset_xy(start_pos, 0, 150),
                None,
                None
            ))
            .tick,
            Tick::new(401)
        );
        let broken = EventKind::Teleported {
            slot: SlotId::of::<5>(),
            landed: false,
        };
        assert_eq!(
            proj.project_events(std::slice::from_ref(&broken)),
            vec![broken],
            "single sighted body interrupted on its final tick must still emit Teleported(false)"
        );
    }
}

fn offset_xy(pos: Vec2, dx: i32, dy: i32) -> Vec2 {
    Vec2 {
        x: Fixed {
            raw: pos.x.raw + Fixed::from_int(dx).raw,
        },
        y: Fixed {
            raw: pos.y.raw + Fixed::from_int(dy).raw,
        },
    }
}

#[test]
fn ball_lightning_tree_felled_names_caster_only_when_caster_spot_is_seen() {
    let mut view = event_sight_fixture();
    let eye_pos = view.units[0].pos;
    let fog_pos = view.units[2].pos;
    let storm_id = view.units[1].id;
    view.units[1].hero = Some(HeroId::STORM_SPIRIT);
    view.units[1].statuses.bits |= StatusFlags::HIDDEN_BODY;
    view.units[1].effects.push(EffectView {
        id: EffectId::BALL_LIGHTNING,
        key: 99,
        time: None,
        stacks: None,
        caster: Some(storm_id),
        inflictor: Some(Inflictor::Ability(AbilityId::BALL_LIGHTNING)),
        effective_controls: 0,
    });

    // When Storm Spirit zips through a sighted spot, Dire sees the tree fall and names Storm Spirit.
    view.units[1].pos = eye_pos;
    let tree_at = offset_xy(eye_pos, 40, 0);
    let fell = EventKind::TreeFelled {
        at: tree_at,
        by: Some(storm_id),
    };
    assert_eq!(
        project_events_for_team(std::slice::from_ref(&fell), &view, Team::Radiant),
        vec![EventKind::TreeFelled {
            at: tree_at,
            by: Some(storm_id),
        }]
    );

    // When Storm Spirit zips through fog while felling a tree at a sighted spot, the caster stays hidden.
    view.units[1].pos = fog_pos;
    assert_eq!(
        project_events_for_team(std::slice::from_ref(&fell), &view, Team::Radiant),
        vec![EventKind::TreeFelled {
            at: tree_at,
            by: None,
        }]
    );
}
