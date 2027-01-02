//! Sample values for the tests.
//!
//! Every struct here is built by listing all of its fields, so a new field on
//! a wire type breaks compilation here.

use crate::*;

pub fn entity(idx: u32) -> EntityId {
    EntityId::new(idx, 1)
}

fn fixed(units: i32) -> Fixed {
    Fixed { raw: units << 16 }
}

pub fn ability_view(slot: u16) -> AbilityView {
    AbilityView {
        id: AbilityId(slot),
        level: Some(2),
        max_level: 4,
        aim: Aim::Unit,
        passive: false,
        on: false,
        own: Some(OwnAbilityView {
            cooldown: Some(CooldownView {
                left: Ticks::new(40),
                total: Ticks::new(120),
            }),
            mana_cost: 90,
            range: Some(600),
            learnable: true,
            enabled: true,
            charges: 0,
            charge_restore: None,
        }),
    }
}

pub fn item_view(slot: u16) -> ItemView {
    ItemView {
        expires_in: None,
        level: 1,
        id: ItemId(slot),
        charges: Some(3),
        mode: None,
        aim: Some(Aim::Point),
        owner: SlotId::of::<0>(),
        dispenser: None,
        rune: (slot == 55).then_some(RuneKind::Haste),
        on: None,
        own: Some(OwnItemView {
            cooldown: None,
            mute_left: Ticks::new(15),
            mana_cost: 25,
            range: Some(400),
            recharge_left: Ticks::ZERO,
            selling: false,
            locked: false,
            disassembly: None,
            sell_price: None,
            rune_left: (slot == 55).then_some(Ticks::new(900)),
        }),
    }
}

pub fn rune_view() -> RuneView {
    RuneView {
        id: entity(22),
        pos: Vec2::from_ints(7576, 10328),
        kind: RuneKind::Bounty,
        gold: Some(46),
        seen_by: Some(SeenBy {
            radiant: true,
            dire: true,
        }),
        expires_at: Some(Tick::new(7200)),
    }
}

pub fn loot_view() -> LootView {
    LootView {
        level: 1,
        id: entity(21),
        pos: Vec2::from_ints(6000, 6200),
        item: ItemId(3),
        charges: Some(2),
        seen_by: Some(SeenBy {
            radiant: true,
            dire: false,
        }),
    }
}

pub fn hero_unit() -> UnitView {
    UnitView {
        objective_ready: None,
        activity: Default::default(),
        barriers: Vec::new(),
        id: entity(7),
        kind: UnitKind::Hero,
        team: Team::Radiant,
        pos: Vec2::from_ints(4096, 3200),
        facing: Angle { brads: 12345 },
        hp: 640,
        max_hp: 700,
        mana: 280,
        max_mana: 350,
        move_speed: fixed(300),
        attack_damage: 54,
        attack_damage_min: 54,
        attack_damage_max: 54,
        hp_regen: Fixed::ZERO,
        mana_regen: Fixed::ZERO,
        town_portal: Some(item_view(8)),
        neutral_creep: None,
        status_resist: Fixed { raw: 6553 },
        evasion: Fixed { raw: 9830 },
        hit_health: None,
        vision_grant: None,
        gathering: None,
        lit_for: None,
        forced: None,
        creep_tier: None,
        seen_by: Some(SeenBy {
            radiant: true,
            dire: true,
        }),
        attack_range: fixed(550),
        attack_time: GameSpan::from_millis(1700),
        attack_point: GameSpan::from_millis(500),
        attack_speed: fixed(100),
        attributes: Attributes::ZERO,
        primary: None,
        armor: fixed(3),
        magic_resist: Fixed { raw: 16384 },
        collision: fixed(27),
        bound: fixed(24),
        statuses: StatusFlags {
            bits: StatusFlags::SLOWED | StatusFlags::DOT,
        },
        hero: Some(HeroId(0)),
        owner: Some(SlotId::of::<0>()),
        level: 6,
        abilities: (0..4).map(ability_view).collect(),
        items: (0..9)
            .map(|i| if i < 3 { Some(item_view(i)) } else { None })
            .collect(),
        effects: vec![
            EffectView {
                effective_controls: 0,
                id: EffectId(0),
                key: 1,
                time: Some(CooldownView {
                    left: Ticks::new(120),
                    total: Ticks::new(300),
                }),
                stacks: None,
                caster: Some(entity(2)),
                inflictor: Some(Inflictor::Item(ItemId::HEALING_SALVE)),
            },
            EffectView {
                effective_controls: 0,
                id: EffectId(11),
                key: 2,
                time: None,
                stacks: Some(21),
                caster: None,
                inflictor: Some(Inflictor::Ability(AbilityId::NECROMASTERY)),
            },
        ],
        is_illusion: false,
        neutral: None,
        template: None,
        summoned_by: None,
        action: Some(UnitActionView {
            began: Tick::new(5388),
            phase: ActionPhase::CastPoint,
            phase_zero: Beat::at(Tick::new(5388)),
            inflictor: Some(Inflictor::Ability(AbilityId(9))),
        }),
        host: None,
        look: 0,
        upgrades: UnitUpgrades::default(),
        own: Some(OwnUnitView {
            vision_radius: fixed(1800),
            true_sight_radius: fixed(0),
            queue: vec![
                Order::Move {
                    target: NavTarget::Pos(Vec2::from_ints(5000, 3300)),
                },
                Order::Attack {
                    target: AttackTarget::Unit(entity(12)),
                },
            ],
            hidden_abilities: Vec::new(),
            ability_layout_epoch: 0,
            active_item: None,
            controllable_by: None,
            deny: None,
            rates: CastRates::NOMINAL,
            panel: None,
            courier: None,
        }),
    }
}

pub fn creep_unit(idx: u32) -> UnitView {
    UnitView {
        objective_ready: None,
        activity: Default::default(),
        barriers: Vec::new(),
        id: entity(idx),
        kind: UnitKind::CreepMelee,
        team: Team::Dire,
        pos: Vec2::from_ints(2048, 2048),
        facing: Angle { brads: 0 },
        hp: 480,
        max_hp: 550,
        mana: 0,
        max_mana: 0,
        move_speed: fixed(325),
        attack_damage: 21,
        attack_damage_min: 21,
        attack_damage_max: 21,
        hp_regen: Fixed::ZERO,
        mana_regen: Fixed::ZERO,
        town_portal: None,
        neutral_creep: None,
        status_resist: Fixed::ZERO,
        evasion: Fixed::ZERO,
        hit_health: None,
        vision_grant: None,
        gathering: None,
        lit_for: None,
        forced: None,
        creep_tier: Some(CreepTier::Normal),
        seen_by: None,
        attack_range: fixed(100),
        attack_time: GameSpan::from_millis(1000),
        attack_point: GameSpan::from_millis(466),
        attack_speed: fixed(100),
        attributes: Attributes::ZERO,
        primary: None,
        armor: fixed(2),
        magic_resist: Fixed { raw: 0 },
        collision: fixed(36),
        bound: fixed(16),
        statuses: StatusFlags::default(),
        hero: None,
        owner: None,
        level: 0,
        abilities: Vec::new(),
        items: Vec::new(),
        effects: Vec::new(),
        is_illusion: false,
        neutral: None,
        template: None,
        summoned_by: None,
        action: None,
        host: None,
        look: 0,
        upgrades: UnitUpgrades::default(),
        own: None,
    }
}

pub fn projectile() -> ProjectileView {
    ProjectileView {
        id: entity(99),
        pos: Vec2::from_ints(3000, 3000),
        facing: Angle { brads: 32768 },
        team: Team::Radiant,
        source: Some(entity(1)),
        target: Some(entity(2)),
        inflictor: Some(Inflictor::Ability(AbilityId(2))),
        seen_by: Some(SeenBy::default()),
        model: Some(ProjectileModel::Hero(HeroId(1))),
        disjointable: false,
        homing: true,
    }
}

pub fn player_view(slot: u8) -> PlayerView {
    let mut stashed = item_view(9);
    if let Some(own) = stashed.own.as_mut() {
        own.sell_price = Some(250);
    }
    PlayerView {
        slot: SlotId::new(slot).expect("fixture slot"),
        team: Team::Radiant,
        hero: HeroId(0),
        unit: Some(entity(7)),
        level: 6,
        kills: 3,
        deaths: 1,
        assists: 0,
        respawn_left: Ticks::ZERO,
        seen_at: Some(Tick::new(1500)),
        bought_back_at: Some(Tick::new(900)),
        abandoned: false,
        connected: true,
        own: Some(OwnPlayerView {
            xp: 2400,
            gold: 1200,
            reliable_gold: 0,
            net_worth: 540,
            creep_score: CreepScore {
                last_hits: 42,
                denies: 7,
            },
            buyback: BuybackView {
                ready_at: Tick::new(15_300),
                respawn_penalty: Ticks::new(750),
            },
            backpack: BackpackView::default(),
            upgrades: HeroUpgrades {
                shard: true,
                scepter_blessing: true,
                moon_shard: false,
                scepter_option: 2,
                shard_option: 0,
            },
            stash: Some((0..6).map(|i| (i == 0).then_some(stashed)).collect()),
            kit: Some(Kit {
                abilities: vec![ability_view(0)],
                items: vec![Some(item_view(55)), None],
                town_portal: Some(item_view(8)),
                sellable_slots: 1,
                reincarnating: false,
                neutral: None,
                max_hp: 1400,
                max_mana: 603,
                recap: Some(DeathRecap {
                    fell_at: Tick::new(1490),
                    killer: RecapKiller {
                        attacker: RecapAttacker::Hero(HeroId(3)),
                        player: Some(SlotId::of::<5>()),
                        level: 12,
                    },
                    rows: vec![
                        RecapRow {
                            attacker: RecapAttacker::Hero(HeroId(3)),
                            attack: 300,
                            entries: vec![RecapEntry {
                                source: Inflictor::Ability(AbilityId(7)),
                                damage: 120,
                            }],
                            total: 420,
                        },
                        RecapRow {
                            attacker: RecapAttacker::Unit {
                                kind: UnitKind::CreepNeutral,
                                neutral: Some(NeutralId(2)),
                                tier: None,
                            },
                            attack: 60,
                            entries: Vec::new(),
                            total: 60,
                        },
                    ],
                    physical: 360,
                    magical: 120,
                    pure: 0,
                    total: 480,
                }),
            }),
            kit_mana: Some(250),
            courier_bag: Some(vec![None, Some(item_view(9)), None, None, None, None]),
            courier_respawn_left: Some(Ticks::new(1500)),
            neutral_offers: vec![NeutralOfferView {
                tier: 1,
                madstone: 6,
                madstone_cap: Some(6),
                crafted_tier: 0,
                recrafts: 0,
                offer_tier: Some(1),
                craft_cost: Some(6),
                artifacts: vec![ItemId(164), ItemId(165)],
                enchantments: vec![NeutralEnchantmentView {
                    item: ItemId(176),
                    level: 1,
                }],
                selected_artifact: None,
                selected_enchantment: None,
            }],
        }),
    }
}

/// A view holding one hero, `creeps` creeps, a projectile and two seats.
pub fn world_view(creeps: u32) -> WorldView {
    WorldView {
        tick: Tick::new(5400),
        viewer: Some(Team::Radiant),
        units: std::iter::once(hero_unit())
            .chain((0..creeps).map(|i| creep_unit(100 + i)))
            .collect(),
        projectiles: vec![projectile()],
        players: (0..2).map(player_view).collect(),
        felled_trees: Vec::new(),
        planted_trees: Vec::new(),
        loot: vec![loot_view()],
        aggro: (0..creeps).map(|i| aggro_view(100 + i)).collect(),
        order_delays: vec![OrderDelayView {
            slot: SlotId::of::<0>(),
            ticks: Ticks::new(3),
            settled: Some(OrderSettlement {
                connection: None,
                sequence: 10,
                seen: Some(Tick::new(5390)),
                tick: Tick::new(5394),
            }),
        }],
        skipped_ticks: vec![SkippedTick {
            tick: Tick::new(5398),
            events: all_events().into_iter().take(2).collect(),
        }],
        stock: vec![stock_view()],
        talents: vec![TalentView {
            slot: SlotId::of::<0>(),
            learned: Talents::default()
                .with(TalentSlot::of::<1>())
                .expect("valid talent slot"),
            attribute_bonus: 2,
            may_learn: Some(
                Talents::default()
                    .with(TalentSlot::of::<2>())
                    .expect("valid talent slot")
                    .with(TalentSlot::of::<3>())
                    .expect("valid talent slot"),
            ),
            may_learn_attribute_bonus: Some(true),
        }],
        teleports: vec![TeleportView {
            slot: SlotId::of::<1>(),
            team: Team::Dire,
            building: entity(40),
            destination: Vec2::from_ints(15000, 14000),
            ticks_left: Ticks::new(61),
            ticks_total: Ticks::new(90),
        }],
        glyphs: vec![GlyphView {
            team: Team::Dire,
            active_for: Ticks::new(120),
            ready_after: Some(Ticks::new(9000)),
            charges: Some(1),
        }],
        clock: MatchClock {
            game: 4500,
            paused: false,
            day: Ticks::new(9000),
            light: None,
        },
        scores: [3, 1],
        runes: vec![rune_view()],
        pools: vec![PoolView {
            id: entity(23),
            lotuses: 4,
        }],
        tethers: Vec::new(),
        ground_zones: vec![GroundZoneView {
            id: 1,
            inflictor: Inflictor::Ability(AbilityId::MEAT_HOOK),
            team: Team::Radiant,
            at: Vec2::from_ints(5, 10),
            shape: ZoneShape::Circle { radius: 50 },
            host: None,
            remaining: Ticks::new(60),
            formation: Ticks::ZERO,
        }],
        portals: vec![PortalView {
            team: Team::Radiant,
            entry: Vec2::from_ints(3000, 3000),
            exit: Vec2::from_ints(12000, 12000),
            endpoints: [Some(entity(50)), Some(entity(51))],
            remaining: Ticks::new(600),
        }],
        sights: vec![SightView {
            team: Team::Radiant,
            at: Vec2::from_ints(5000, 5000),
            radius: 600,
            until: Tick::new(5500),
            flying: true,
            true_sight: Fixed::ZERO,
        }],
        pause: Some(PauseView {
            paused_by: Some(SlotId::of::<0>()),
            resume_countdown: Ticks::new(u32::from(PAUSE_RESUME_TICKS)),
            unpause_lock: Ticks::ZERO,
        }),
        predicted_power_rune: Some(Vec2::from_ints(9000, 9000)),
        relocate_warnings: vec![RelocateWarning {
            destination: Vec2::from_ints(9000, 9000),
            ticks_left: Ticks::new(10),
        }],
        cheats: Some(CheatSwitches {
            all_vision: true,
            creeps: false,
            free_spells: true,
            towers: true,
            regen: true,
            xp: true,
        }),
        lairs: vec![LairView {
            objective: ObjectiveKind::Roshan,
            predicted_respawn_at: Some(Tick::new(9000)),
            lair: 0,
            fell_at: Some(Tick::new(1200)),
            falls: 7,
            alive_known_by: SeenBy {
                radiant: true,
                dire: false,
            },
        }],
        scans: vec![ScanView {
            team: Team::Radiant,
            charges: 1,
            next_charge_in: Some(Ticks::new(4000)),
            radars: vec![RadarView {
                at: Vec2::from_ints(7000, 9000),
                ticks_left: Ticks::new(150),
                found: true,
            }],
        }],
        later: vec![
            LaterFact::ChannelTotal {
                unit: entity(7),
                total: Ticks::new(90),
                resisted_by: Some(entity(100)),
            },
            LaterFact::AoeBonus {
                unit: entity(7),
                team: Team::Radiant,
                units: fixed(75),
                pct: 10,
            },
        ],
    }
}

/// A shop down to one of three, the next due in a minute.
pub fn stock_view() -> StockView {
    StockView {
        team: Team::Radiant,
        item: ItemId(53),
        left: 1,
        restock_left: Ticks::new(1800),
    }
}

/// Creep `idx` swinging at the hero, drawn onto it a moment ago.
pub fn aggro_view(idx: u32) -> AggroView {
    AggroView {
        unit: entity(idx),
        target: Some(entity(7)),
        swing: Some(SwingView {
            target: entity(7),
            strike_in: Ticks::new(4),
        }),
        returning: false,
        held_for: Some(Ticks::new(52)),
        draw_wait: Some(Ticks::new(72)),
        engaged: true,
        aggressive: false,
        chasing: false,
    }
}

pub fn match_info() -> MatchInfo {
    MatchInfo {
        match_id: 0xdead_beef,
        map: MapId(1),
        tick_rate: 30,
        mode: TickMode::Lockstep,
        neutral_items: false,
        cheats: false,
        rules: MatchRules {
            preset: RulePreset::Default,
            wave_lanes: LaneSet::of(LaneKind::Mid),
            objectives: ObjectiveSet::of(ObjectiveKind::Outposts).with(ObjectiveKind::Shrines),
            runes: RuneSet::of(RuneKind::Bounty).with(RuneKind::Illusion),
            opening_runes: true,
            pregame_ticks: Ticks::new(900),
            universal_shop: true,
            shop_range: 1000,
            free_purchases: false,
            easy_buy: false,
            death_limit: 0,
            tower_ends_it: false,
            side_towers_invulnerable: false,
            base_blockers: false,
            simultaneous_end: false,
            default_hero: None,
            fixed_respawn_ticks: None,
            respawn_where_fell: false,
            use_hero_starts: false,
            needs_cheats: false,
        },
        catalogue: 54,
        picks: vec![
            Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId(0),
            },
            Pick {
                slot: SlotId::of::<1>(),
                team: Team::Dire,
                hero: HeroId(0),
            },
        ],
    }
}

pub fn lobby_slot() -> LobbySlot {
    LobbySlot {
        slot: SlotId::of::<0>(),
        team: Team::Radiant,
        name: "fan".to_string(),
        role: Some(Role::Bot),
        hero: Some(HeroId(0)),
        ready: true,
    }
}

pub fn match_stats() -> MatchStats {
    MatchStats {
        duration: Ticks::new(54_000),
        leaves: vec![MatchLeave {
            slot: SlotId::of::<0>(),
            tick: Tick::new(53_999),
        }],
        slots: vec![SlotStats {
            slot: SlotId::of::<0>(),
            kills: 3,
            deaths: 1,
            assists: 0,
            last_hits: 42,
            denies: 7,
            net_worth: 5400,
            current_net_worth: 4150,
            hero_damage: 3100,
            structure_damage: 900,
        }],
    }
}

/// Every [`Order`] variant, with every narrowed target shape it takes.
pub fn all_orders() -> Vec<Order> {
    let mut orders = vec![
        Order::Move {
            target: NavTarget::None,
        },
        Order::Attack {
            target: AttackTarget::None,
        },
        Order::Move {
            target: NavTarget::Pos(Vec2::from_ints(100, -100)),
        },
        Order::Attack {
            target: AttackTarget::Pos(Vec2::from_ints(0, 0)),
        },
        Order::Attack {
            target: AttackTarget::Unit(entity(7)),
        },
        Order::Move {
            target: NavTarget::Unit(entity(6)),
        },
        Order::Cast {
            slot: AbilitySlot::of::<3>(),
            target: Target::None,
        },
        Order::Cast {
            slot: AbilitySlot::of::<0>(),
            target: Target::Pos(Vec2::from_ints(512, 512)),
        },
        Order::Cast {
            slot: AbilitySlot::of::<1>(),
            target: Target::Unit(entity(8)),
        },
        Order::Learn {
            slot: AbilitySlot::of::<2>(),
        },
        Order::LearnTalent {
            talent: TalentSlot::of::<7>(),
        },
        Order::LearnAttributeBonus,
        Order::MoveDirection {
            toward: Vec2::from_ints(-40, 2500),
        },
        Order::CraftNeutral {
            artifact: ArtifactIndex::of::<1>(),
            enchantment: EnchantmentIndex::of::<2>(),
        },
        Order::ToggleAuto {
            slot: AbilitySlot::of::<0>(),
        },
        Order::ConsumeEdda {
            slot: AbilitySlot::of::<1>(),
        },
        Order::Patrol {
            to: Vec2::from_ints(2000, 3000),
        },
    ];
    orders.extend(item_orders());
    orders
}

/// Every [`SeatOrder`] variant.
pub fn all_seat_orders() -> Vec<SeatOrder> {
    vec![
        SeatOrder::Glyph,
        SeatOrder::Buyback,
        SeatOrder::Scan {
            at: MapPos::from_ints(7000, 9000).expect("scan pos"),
        },
        SeatOrder::EjectFromStash {
            slot: StashSlot::of::<9>(),
        },
    ]
}

fn item_orders() -> Vec<Order> {
    vec![
        Order::Use {
            slot: ItemSlot::of::<2>(),
            target: Target::Unit(entity(9)),
        },
        Order::Buy { item: ItemId(4) },
        Order::Sell {
            slot: ItemSlot::of::<5>(),
        },
        Order::ChooseUpgrade {
            upgrade: UpgradeKind::Scepter,
            option: core::num::NonZeroU8::new(1).expect("nonzero"),
        },
        Order::ChooseUpgrade {
            upgrade: UpgradeKind::Shard,
            option: core::num::NonZeroU8::new(2).expect("nonzero"),
        },
        Order::Disassemble {
            slot: ItemSlot::of::<3>(),
        },
        Order::SetCombineLock {
            slot: ItemSlot::of::<4>(),
            locked: true,
        },
        Order::Swap {
            from: ItemSlot::of::<0>(),
            to: ItemSlot::of::<7>(),
        },
        Order::Put {
            slot: ItemSlot::of::<1>(),
            target: PutTarget::None,
        },
        Order::Put {
            slot: ItemSlot::of::<0>(),
            target: PutTarget::Pos(Vec2::from_ints(700, 900)),
        },
        Order::Put {
            slot: ItemSlot::of::<6>(),
            target: PutTarget::Unit(entity(10)),
        },
        Order::Take {
            target: TakeTarget::unit(entity(21)),
        },
    ]
}

pub fn all_cheats() -> Vec<Cheat> {
    vec![
        Cheat::Gold {
            amount: CheatGold::of::<500>(),
        },
        Cheat::Levels { count: 3 },
        Cheat::Refresh,
        Cheat::Item { item: ItemId(46) },
        modifier_cheat(),
        Cheat::ClearModifiers {
            target: Target::None,
        },
        Cheat::Suicide,
        Cheat::ResetBuyback,
        Cheat::Experience {
            amount: CheatExperience::of::<500>(),
        },
        Cheat::Restore {
            amounts: CheatRestore::Both {
                health: NonZeroCheatRestoreBp::of::<3500>(),
                mana: NonZeroCheatRestoreBp::of::<3500>(),
            },
            ticks: ModifierTicks::of::<240>(),
        },
        Cheat::Destroy {
            target: Target::Unit(entity(7)),
        },
        Cheat::Madstone {
            amount: CheatMadstone::of::<6>(),
        },
        Cheat::SetGameTime {
            seconds: CheatGameTime::of::<900>(),
        },
        Cheat::RefreshHero {
            what: RefreshWhat::Both,
        },
        Cheat::DemoTowers { on: false },
        Cheat::DemoSwapTeam,
        Cheat::DemoDummy,
        Cheat::DemoChangeHero { hero: HeroId(0) },
        Cheat::DemoCreeps { on: true },
        Cheat::DemoRune {
            kind: RuneKind::Haste,
        },
        Cheat::DemoSpawnUnit {
            unit: DemoUnit::LaneCreep {
                kind: LaneCreepKind::RANGED,
                tier: CreepTier::Mega,
            },
        },
        Cheat::DemoSpawnUnit {
            unit: DemoUnit::Neutral { id: NeutralId(0) },
        },
        Cheat::SetVitals {
            target: Target::Unit(entity(7)),
            vitals: CheatVitals::Both {
                hp: CheatHp::of::<400>(),
                mana: CheatMana::of::<150>(),
            },
        },
        Cheat::SetFacing {
            target: Target::Unit(entity(7)),
            toward: Vec2::from_ints(1500, 2500),
        },
        Cheat::Dispel {
            target: Target::Unit(entity(7)),
            strong: true,
            buffs: false,
        },
        Cheat::EquipNeutral {
            tier: Some(CheatNeutralTier::of::<2>()),
            artifact: Some(ItemId(182)),
            enchantment: Some(NeutralEnchantmentView {
                item: ItemId(176),
                level: 2,
            }),
            curio_boost: true,
        },
        Cheat::Hit {
            target: Target::Unit(entity(7)),
            amount: CheatHitDamage::of::<25_000>(),
            kind: DamageKind::Pure,
            attributed: true,
        },
        Cheat::SpawnUnit {
            unit: DemoUnit::LaneCreep {
                kind: LaneCreepKind::MELEE,
                tier: CreepTier::Normal,
            },
            team: Team::Dire,
            at: Vec2::from_ints(4000, 4000),
        },
        Cheat::PlantTree {
            at: Vec2::from_ints(4200, 4200),
        },
        Cheat::ReliableGold {
            amount: CheatGold::of::<1200>(),
        },
        Cheat::DemoRegen { on: false },
        Cheat::DemoXp { on: false },
    ]
}

/// A modifier cheat on `entity(7)` with every field off nominal.
pub fn modifier_cheat() -> Cheat {
    Cheat::ApplyModifier {
        target: Target::Unit(entity(7)),
        spec: BoundedModifierSpec::new(ModifierSpec {
            magic_resist: 1_000,
            status_resist: 2_000,
            physical_damage: 11_000,
            magic_damage: 12_000,
            pure_damage: 13_000,
            cooldown_rate: 9_000,
            mana_cost_rate: 8_000,
            move_speed: 8_500,
            max_hp: 11_000,
            max_mana: 12_000,
            gold_income: 7_500,
            attack_speed: 600,
        })
        .expect("bounded modifier spec"),
        ticks: ModifierTicks::of::<900>(),
    }
}

/// A view of nothing at all.
pub fn empty_world_view() -> WorldView {
    WorldView {
        tick: Tick::ZERO,
        ..Default::default()
    }
}

/// Every [`EventKind`] variant.
pub fn all_events() -> Vec<EventKind> {
    vec![
        EventKind::Damaged {
            source: Some(entity(7)),
            target: entity(100),
            amount: 54,
            kind: DamageKind::Physical,
            inflictor: None,
            removal: false,
            critical: true,
        },
        EventKind::Damaged {
            source: None,
            target: entity(7),
            amount: 300,
            kind: DamageKind::Pure,
            inflictor: Some(Inflictor::Ability(AbilityId::MEAT_HOOK)),
            removal: true,
            critical: false,
        },
        EventKind::Missed {
            source: Some(entity(7)),
            target: entity(100),
        },
        EventKind::Healed {
            source: None,
            target: entity(7),
            amount: 12,
            mana: 40,
            inflictor: Some(Inflictor::Item(ItemId::TANGO)),
        },
        EventKind::Died {
            credited_hero: None,
            unit: entity(100),
            killer: Some(entity(7)),
            denied: false,
            assists: 0b0000_0110,
            pose: Some(DeathPose {
                at: Vec2::from_ints(2048, 2048),
                facing: Angle { brads: 0 },
            }),
            audience: None,
        },
        EventKind::AbilityCast {
            caster: entity(7),
            ability: AbilityId(3),
            point: None,
            aim_end: None,
            target: None,
            facing: None,
            level: None,
            audience: None,
        },
        EventKind::LevelUp {
            unit: entity(7),
            level: 7,
        },
        EventKind::ItemBought {
            slot: SlotId::of::<0>(),
            item: ItemId(4),
        },
        EventKind::StructureDestroyed {
            unit: entity(200),
            team: Team::Dire,
            kind: UnitKind::Tower,
            lane: Some(1),
            tier: Some(2),
            ranged: None,
        },
        EventKind::Teleported {
            slot: SlotId::of::<1>(),
            landed: true,
        },
        EventKind::Landed {
            inflictor: Inflictor::Item(ItemId::BLOOD_GRENADE),
            caster: Some(entity(7)),
            at: Vec2::from_ints(1500, -700),
            missile: None,
        },
        EventKind::Captured {
            unit: entity(300),
            team: Team::Dire,
            by: Some(entity(7)),
        },
        EventKind::ShrineActivated {
            unit: entity(301),
            team: Team::Radiant,
            xp: 500,
            by: None,
        },
        EventKind::TreeFelled {
            at: Vec2::from_ints(7104, 8576),
            by: Some(entity(7)),
        },
        EventKind::TreeGrew {
            at: Vec2::from_ints(7104, 8576),
        },
        EventKind::ItemUsed {
            caster: Some(entity(7)),
            item: ItemId(31),
            at: Some(Vec2::from_ints(7904, 8976)),
            target: Some(entity(9)),
        },
        EventKind::RuneActivated {
            unit: entity(7),
            kind: RuneKind::Haste,
            bottled: true,
            gold: Some(46),
        },
        EventKind::RuneBottled {
            unit: entity(7),
            kind: RuneKind::Water,
        },
        EventKind::RuneDenied {
            unit: entity(7),
            kind: RuneKind::Shield,
            at: Vec2::from_ints(10396, 8000),
            team: Team::Dire,
        },
        EventKind::LotusPlucked {
            pool: entity(23),
            unit: Some(entity(7)),
            tier: LotusTier::Greater,
        },
        EventKind::AttackLaunched {
            attacker: entity(7),
            target: Some(entity(9)),
        },
        EventKind::Paid {
            to: SlotId::of::<0>(),
            team: Team::Radiant,
            payment: Payment::Gold {
                amount: 37,
                gross: 37,
                why: GoldWhy::KillBounty,
            },
            from: Some(entity(100)),
        },
        EventKind::Paid {
            to: SlotId::of::<0>(),
            team: Team::Radiant,
            payment: Payment::Gold {
                amount: 40,
                gross: 40,
                why: GoldWhy::Rune,
            },
            from: None,
        },
        EventKind::Paid {
            to: SlotId::of::<0>(),
            team: Team::Radiant,
            payment: Payment::Madstone { amount: 2 },
            from: Some(entity(101)),
        },
        EventKind::Proc {
            inflictor: Inflictor::Item(ItemId::MAELSTROM),
            carrier: Some(entity(7)),
            target: Some(entity(100)),
        },
    ]
}

/// Every [`ClientMsg`] variant.
pub fn all_client_msgs() -> Vec<ClientMsg> {
    vec![
        ClientMsg::hello_with_agent(Role::Bot, "engine", None, Some("v1 (sample)".into())),
        ClientMsg::Hello {
            role: Role::Player,
            name: "player-one".to_string(),
            key: Some(SeatKey([7; 32])),
            agent: None,
        },
        ClientMsg::Draft(DraftAction::PickHero(HeroId(0))),
        ClientMsg::Draft(DraftAction::SetReady(true)),
        ClientMsg::Draft(DraftAction::SetCaptain(SeatSlot::of::<0>())),
        ClientMsg::Draft(DraftAction::Ban(HeroId(1))),
        ClientMsg::Draft(DraftAction::Draft(HeroId(2))),
        ClientMsg::Draft(DraftAction::TakeAbility(DraftChoice::Hero(HeroId::AXE))),
        ClientMsg::Match(MatchAction::Pause),
        ClientMsg::Match(MatchAction::Unpause),
        ClientMsg::Match(MatchAction::Leave),
        ClientMsg::Match(MatchAction::DebugPause),
        ClientMsg::Order {
            unit: None,
            seq: 12345,
            order: Order::Attack {
                target: AttackTarget::Unit(entity(7)),
            },
            seen: Some(Tick::new(5399)),
            queue: QueueMode::Append,
            layout: None,
        },
        ClientMsg::Order {
            unit: None,
            seq: 12346,
            order: Order::Move {
                target: NavTarget::Pos(Vec2::from_ints(1200, 1400)),
            },
            seen: Some(Tick::new(5399)),
            queue: QueueMode::ReplaceQueued,
            layout: Some(2),
        },
        ClientMsg::SeatOrder {
            seq: 12347,
            order: SeatOrder::Glyph,
            seen: Some(Tick::new(5399)),
        },
        ClientMsg::Cheat {
            seq: 12348,
            unit: None,
            cheat: Box::new(modifier_cheat()),
            seen: Some(Tick::new(5399)),
        },
        ClientMsg::Ack {
            tick: Tick::new(5400),
        },
        ClientMsg::ViewAs {
            seat: Some(SeatSlot::of::<1>()),
        },
        ClientMsg::Pong,
        ClientMsg::Say(Line {
            to: Audience::All,
            body: Body::Text("gg wp 👍".to_string()),
        }),
        ClientMsg::Compress(Codec::Deflate),
        ClientMsg::Camera(CameraTarget {
            position: Vec2::from_ints(8192, 7424),
            height: Fixed::from_int(128),
            distance: Fixed::from_int(1200),
        }),
        ClientMsg::Probe { id: 4_000_000_007 },
        ClientMsg::Say(Line {
            to: Audience::Team,
            body: Body::Ping(Ping {
                kind: PingKind::Danger,
                at: PingAt::Unit(entity(9)),
            }),
        }),
    ]
}

/// One accepted order as the wire carries it.
pub fn slot_order(slot: u8) -> SlotOrder {
    SlotOrder::unit(
        SlotId::new(slot).expect("fixture slot"),
        Some(entity(30 + u32::from(slot))),
        Order::Attack {
            target: AttackTarget::Unit(entity(7)),
        },
        if slot % 2 == 1 {
            QueueMode::Append
        } else {
            QueueMode::Now
        },
    )
}

/// Every [`ServerMsg`] variant.
pub fn all_server_msgs() -> Vec<ServerMsg> {
    let mut side_rec = SideRecord::empty(Team::Radiant);
    side_rec.tick = Tick::new(5400);
    side_rec.view = world_view(4);
    side_rec.events = all_events();
    vec![
        ServerMsg::WorkshopCastability(WorkshopCastabilityView {
            tick: Tick::new(5400),
            team: Team::Dire,
            units: vec![(
                entity(3),
                WorkshopCastability {
                    abilities: 0b101,
                    items: 1 << ItemSlot::TOWN_PORTAL.index(),
                },
            )],
        }),
        ServerMsg::SeatIdentity(SeatIdentity {
            slot: SlotId::of::<0>(),
            name: "engine".into(),
            bot: true,
            version: Some("v1 (sample)".into()),
        }),
        ServerMsg::Welcome {
            player_id: PlayerId(3),
            slot: Some(SlotId::of::<0>()),
            tick_rate: 30,
            mode: TickMode::Realtime,
            rejoin: SeatKey([9; 32]),
        },
        ServerMsg::LobbyState {
            slots: vec![lobby_slot()],
            same_heroes: true,
            pick: Box::new(PickPhase::Selecting {
                left: GameSpan::from_millis(41_500),
            }),
            heroes: Vec::new(),
        },
        ServerMsg::MatchStart {
            info: Box::new(match_info()),
        },
        ServerMsg::Tick(Box::new(side_rec)),
        ServerMsg::Spectate(Box::new(FullRecord {
            tick: Tick::new(5400),
            view: {
                let mut view = world_view(2);
                view.later.push(LaterFact::ExtraTeleport(TeleportView {
                    slot: SlotId::of::<1>(),
                    team: Team::Dire,
                    building: entity(41),
                    destination: Vec2::from_ints(14800, 13800),
                    ticks_left: Ticks::new(45),
                    ticks_total: Ticks::new(90),
                }));
                view
            },
            events: all_events(),
        })),
        ServerMsg::OrderRejected {
            seq: 12345,
            reason: RejectReason::UnknownTarget,
        },
        ServerMsg::OrderRejected {
            seq: 55,
            reason: RejectReason::NothingToBuy,
        },
        ServerMsg::OrderRejected {
            seq: 56,
            reason: RejectReason::HeroAlive,
        },
        ServerMsg::OrderRejected {
            seq: 57,
            reason: RejectReason::NotAHero,
        },
        ServerMsg::OrderRejected {
            seq: 58,
            reason: RejectReason::NoScanCharge,
        },
        ServerMsg::OrderRejected {
            seq: 59,
            reason: RejectReason::NeutralItemsDisabled,
        },
        ServerMsg::OrderRejected {
            seq: 60,
            reason: RejectReason::NeutralTierLocked,
        },
        ServerMsg::OrderRejected {
            seq: 61,
            reason: RejectReason::NotEnoughMadstone,
        },
        ServerMsg::OrderRejected {
            seq: 62,
            reason: RejectReason::InvalidNeutralChoice,
        },
        ServerMsg::OrderRejected {
            seq: 63,
            reason: RejectReason::NoUpgradeToChoose,
        },
        ServerMsg::OrderRejected {
            seq: 64,
            reason: RejectReason::InvalidUpgradeOption,
        },
        ServerMsg::OrderRejected {
            seq: 65,
            reason: RejectReason::Silenced,
        },
        ServerMsg::MatchOver {
            winner: Team::Radiant,
            stats: match_stats(),
        },
        ServerMsg::ParticipantLeft {
            player_id: PlayerId(3),
            slot: Some(SlotId::of::<0>()),
        },
        ServerMsg::Orders {
            tick: Tick::new(5400),
            orders: vec![slot_order(0), slot_order(1)],
        },
        ServerMsg::Ping,
        ServerMsg::Refused {
            reason: RejectReason::SeatHeld,
        },
        ServerMsg::Heard(heard()),
        ServerMsg::SayRefused {
            reason: SayRefusal::TooFast {
                retry_in: GameSpan::from_millis(700),
            },
        },
        ServerMsg::Compressed(vec![0, 1, 2, 0xff]),
        ServerMsg::Echo { id: 4_000_000_007 },
        ServerMsg::OrderReceived {
            seq: 41,
            tick: Tick::new(5401),
            at_us: 9_000_000_123,
        },
        ServerMsg::Resumed {
            committed: 41,
            fates: vec![OrderFate {
                seq: 41,
                tick: Tick::new(5400),
                rejected: None,
            }],
            baseline: Box::new(SideRecord::empty(Team::Radiant)),
        },
        ServerMsg::MatchAborted {
            reason: AbortReason::TimeLimit,
            stats: Some(match_stats()),
        },
        ServerMsg::MatchAborted {
            reason: AbortReason::Stopped,
            stats: None,
        },
        ServerMsg::MatchAborted {
            reason: AbortReason::Internal,
            stats: None,
        },
        ServerMsg::TimeLimitNear {
            remaining_secs: 300,
        },
    ]
}

/// A team line in Cyrillic and CJK, from a seat in the match.
fn heard() -> Heard {
    Heard {
        tick: Some(Tick::new(5400)),
        from: Speaker::Seat(SlotId::of::<1>()),
        line: Line {
            to: Audience::Team,
            body: Body::Text("мид 下路 ok".to_string()),
        },
    }
}

/// Every [`ReplayRecord`] variant.
pub fn all_replay_records() -> Vec<ReplayRecord> {
    vec![
        ReplayRecord::Msg(ServerMsg::Spectate(Box::new(FullRecord {
            tick: Tick::new(5400),
            view: world_view(1),
            events: all_events(),
        }))),
        ReplayRecord::Orders {
            tick: Tick::new(5400),
            orders: vec![
                SlotOrder::unit(
                    SlotId::of::<0>(),
                    None,
                    Order::Move {
                        target: NavTarget::None,
                    },
                    QueueMode::Now,
                ),
                SlotOrder::seat(SlotId::of::<0>(), SeatOrder::Glyph),
                slot_order(1),
            ],
        },
        ReplayRecord::Heard(Heard {
            tick: None,
            from: Speaker::Spectator("watcher".to_string()),
            line: Line {
                to: Audience::Spectators,
                body: Body::Text("glhf".to_string()),
            },
        }),
        ReplayRecord::Leave {
            tick: Tick::new(5400),
            slot: SlotId::of::<0>(),
        },
        ReplayRecord::SideFacts(SideFacts {
            tick: Tick::new(5400),
            images: vec![(entity(7), entity(3)), (entity(8), entity(3))],
            enemy_bars: vec![(
                entity(3),
                vec![AbilityId(780), AbilityId(781), AbilityId(784)],
            )],
        }),
        ReplayRecord::Camera {
            tick: Tick::new(5400),
            slot: SlotId::of::<0>(),
            view: ReplayCamera::DotaEye {
                eye: Vec2::from_ints(8192, 7424),
                ground: Fixed::from_int(128),
                zoom: Fixed::from_ratio(1, 2),
            },
        },
        ReplayRecord::Keyframe {
            tick: Tick::new(5400),
            records: 1,
        },
        ReplayRecord::InferredOrders {
            tick: Tick::new(5400),
            orders: vec![0, 3],
        },
        ReplayRecord::Quickbuy {
            tick: Tick::new(5400),
            slot: SlotId::of::<0>(),
            items: vec![
                QuickbuyItem {
                    item: ItemId(1),
                    part_of: Some(ItemId(2)),
                },
                QuickbuyItem {
                    item: ItemId(3),
                    part_of: None,
                },
            ],
        },
        ReplayRecord::LobbyClock {
            since_open: GameSpan::from_millis(12_500),
        },
        ReplayRecord::DraftFacts(Box::new(DraftFacts {
            bans: vec![(Some(Team::Radiant), HeroId(0))],
            hidden: vec![(Team::Dire, HeroId(1))],
            considered: vec![(SlotId::of::<0>(), HeroId(0))],
            inspected: vec![(SlotId::of::<0>(), HeroId(1))],
            lanes: vec![(SlotId::of::<0>(), LaneId::Mid)],
        })),
    ]
}

/// Names a variant, and fails to compile when one is added without being
/// covered above.
pub fn client_msg_name(msg: &ClientMsg) -> &'static str {
    match msg {
        ClientMsg::Hello { .. } => "Hello",
        ClientMsg::Draft(_) => "Draft",
        ClientMsg::Match(_) => "Match",
        ClientMsg::Order { .. } => "Order",
        ClientMsg::Ack { .. } => "Ack",
        ClientMsg::ViewAs { .. } => "ViewAs",
        ClientMsg::Pong => "Pong",
        ClientMsg::Say(_) => "Say",
        ClientMsg::Compress(_) => "Compress",
        ClientMsg::Probe { .. } => "Probe",
        ClientMsg::Camera(_) => "Camera",
        ClientMsg::SeatOrder { .. } => "SeatOrder",
        ClientMsg::Cheat { .. } => "Cheat",
    }
}

/// Names a variant, and fails to compile when one is added without being
/// covered above.
pub fn server_msg_name(msg: &ServerMsg) -> &'static str {
    match msg {
        ServerMsg::Welcome { .. } => "Welcome",
        ServerMsg::LobbyState { .. } => "LobbyState",
        ServerMsg::MatchStart { .. } => "MatchStart",
        ServerMsg::Tick(_) => "Tick",
        ServerMsg::Spectate(_) => "Spectate",
        ServerMsg::OrderRejected { .. } => "OrderRejected",
        ServerMsg::MatchOver { .. } => "MatchOver",
        ServerMsg::ParticipantLeft { .. } => "ParticipantLeft",
        ServerMsg::Orders { .. } => "Orders",
        ServerMsg::Ping => "Ping",
        ServerMsg::Refused { .. } => "Refused",
        ServerMsg::Heard(_) => "Heard",
        ServerMsg::SayRefused { .. } => "SayRefused",
        ServerMsg::Compressed(_) => "Compressed",
        ServerMsg::Echo { .. } => "Echo",
        ServerMsg::OrderReceived { .. } => "OrderReceived",
        ServerMsg::MatchAborted { .. } => "MatchAborted",
        ServerMsg::TimeLimitNear { .. } => "TimeLimitNear",
        ServerMsg::SeatIdentity(_) => "SeatIdentity",
        ServerMsg::WorkshopCastability(_) => "WorkshopCastability",
        ServerMsg::Resumed { .. } => "Resumed",
    }
}
