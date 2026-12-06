//! Build 6997 gameplay, fog-of-war, and team replay regression witnesses (round pv4, part 11).

mod common;

use bota_core::{DOTA_ID, NEUTRAL_CRAFTING, NeutralAbility, NeutralKind, item_by_key, rules};
use bota_proto::{
    AbilityId, AbilitySlot, ActivityFlags, Cheat, ControlKind, DamageKind, EffectId, EntityId,
    EventKind, HeroId, Inflictor, ItemSlot, Order, OutgoingOrder, RejectReason, ServerMsg, SlotId,
    StatusFlags, TalentSlot, Target, Team, UnitView, Vec2, WorldView,
};
use bota_server::{game::OrderDelay, local::LocalMatch};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);
const SECOND: u32 = rules::TICKS_PER_SECOND;

struct Match {
    game: LocalMatch,
    streams: Vec<Vec<ServerMsg>>,
}

impl Match {
    fn new(picks: &[(Team, HeroId)], recorded: bool) -> Self {
        Self::seeded(picks, recorded, 3)
    }

    fn seeded(picks: &[(Team, HeroId)], recorded: bool, seed: u8) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(side, _)| side).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        config.master_key = [seed; 32];
        config.immortal_heroes = false;
        config.neutral_items = true;
        for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
            pick.hero = hero;
        }
        let delays = vec![OrderDelay::NONE; picks.len()];
        let (game, streams) = if recorded {
            LocalMatch::new_recorded(&config, &delays)
        } else {
            LocalMatch::new(&config, &delays)
        }
        .expect("start local match");
        let mut game = Self { game, streams };
        game.cheat(0, Cheat::CreepSpawning { on: false });
        game
    }

    fn step(&mut self, issued: Option<(usize, Option<EntityId>, Order)>) -> Vec<RejectReason> {
        let mut by_seat: Vec<&[OutgoingOrder]> = vec![&[]; self.streams.len()];
        let outgoing;
        if let Some((seat, unit, order)) = issued {
            let tick = self.game.tick();
            outgoing = [OutgoingOrder {
                seq: tick,
                seen: tick,
                unit,
                order,
                queue: false,
            }];
            by_seat[seat] = &outgoing;
        }
        self.streams = self.game.step(&by_seat).expect("advance local match");
        self.streams
            .iter()
            .flatten()
            .filter_map(|message| match message {
                ServerMsg::OrderRejected { reason, .. } => Some(*reason),
                _ => None,
            })
            .collect()
    }

    fn order_for(&mut self, seat: usize, unit: Option<EntityId>, order: Order) {
        let rejected = self.step(Some((seat, unit, order)));
        assert!(
            rejected.is_empty(),
            "setup order {order:?} rejected: {rejected:?}"
        );
    }

    fn order(&mut self, seat: usize, order: Order) {
        self.order_for(seat, None, order);
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.order(seat, Order::Cheat { cheat });
    }

    fn place(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
    }

    fn advance(&mut self, ticks: u32) {
        for _ in 0..ticks {
            let rejected = self.step(None);
            assert!(rejected.is_empty(), "deferred order rejected: {rejected:?}");
        }
    }

    fn view(&self, seat: usize) -> &WorldView {
        self.streams[seat]
            .iter()
            .find_map(|message| match message {
                ServerMsg::Snapshot { view } => Some(view),
                _ => None,
            })
            .expect("seat receives a snapshot")
    }

    fn handle(&self, viewer: usize, seat: usize) -> EntityId {
        self.view(viewer)
            .player(SlotId(seat as u8))
            .and_then(|player| player.unit)
            .expect("hero is visible")
    }

    fn hero(&self, seat: usize) -> &UnitView {
        self.view(seat)
            .unit(self.handle(seat, seat))
            .expect("own hero in snapshot")
    }

    fn events(&self, seat: usize) -> impl Iterator<Item = &EventKind> {
        self.streams[seat]
            .iter()
            .filter_map(|message| match message {
                ServerMsg::Events { events, .. } => Some(events),
                _ => None,
            })
            .flatten()
    }

    fn slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let slot = self
            .hero(seat)
            .abilities
            .iter()
            .position(|held| held.id == ability);
        AbilitySlot(slot.unwrap_or_else(|| panic!("seat {seat} lacks {ability:?}")) as u8)
    }

    fn learn(&mut self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let slot = self.slot(seat, ability);
        self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
        assert!(
            self.hero(seat).abilities[usize::from(slot.0)]
                .level
                .is_some_and(|level| level >= 1),
            "seat {seat} failed to learn {ability:?}"
        );
        slot
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        let slot = self.slot(seat, ability);
        self.order(seat, Order::Cast { slot, target });
    }

    fn give(&mut self, seat: usize, key: &str) -> ItemSlot {
        let item = item_by_key(key).expect("item exists");
        self.cheat(seat, Cheat::Item { item });
        let slot = self
            .hero(seat)
            .items
            .iter()
            .position(|held| held.is_some_and(|held| held.id == item));
        ItemSlot(slot.unwrap_or_else(|| panic!("seat {seat} lacks {key}")) as u8)
    }

    fn use_item(&mut self, seat: usize, slot: ItemSlot, target: Target) {
        self.order(seat, Order::Use { slot, target });
    }

    fn disarm(&mut self, seat: usize) {
        self.cheat(
            seat,
            Cheat::Control {
                target: Target::None,
                control: ControlKind::Disarm,
                ticks: 900,
            },
        );
    }
}

fn has_effect(unit: &UnitView, id: EffectId) -> bool {
    unit.effects.iter().any(|effect| effect.id == id)
}

fn craft_harmonizer(picks: &[(Team, HeroId)]) -> Match {
    let harmonizer = item_by_key("item_harmonizer").expect("Harmonizer ID");
    let game = (1u8..=32)
        .find_map(|seed| {
            let mut game = Match::seeded(picks, false, seed);
            game.cheat(0, Cheat::StartGame);
            for (index, tier) in NEUTRAL_CRAFTING.tiers.iter().take(3).enumerate() {
                if tier.start_seconds > 0 {
                    game.cheat(
                        0,
                        Cheat::SetGameTime {
                            seconds: tier.start_seconds + 1,
                        },
                    );
                }
                game.cheat(0, Cheat::Madstone { amount: 20 });
                let offer = game
                    .events(0)
                    .find_map(|event| match event {
                        EventKind::NeutralCrafting(offer) if offer.slot == SlotId(0) => {
                            Some(offer.clone())
                        }
                        _ => None,
                    })
                    .expect("fixture crafting offer");
                assert_eq!(offer.offer_tier, Some(index as u8 + 1));
                let artifact = if index == 2 {
                    offer
                        .artifacts
                        .iter()
                        .position(|&item| item == harmonizer)? as u8
                } else {
                    0
                };
                game.order(
                    0,
                    Order::CraftNeutral {
                        artifact,
                        enchantment: 0,
                    },
                );
            }
            Some(game)
        })
        .expect("fixture must offer Harmonizer at tier 3");
    assert_eq!(
        game.hero(0)
            .neutral
            .expect("fixture crafted neutral")
            .artifact,
        harmonizer
    );
    game
}

/// S11-01: Bramble Maze must provide True Sight over rooted invisible targets (Patch 7.31).
#[test]
fn dark_willow_bramble_maze_reveals_rooted_invisible_enemy() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::DARK_WILLOW),
            (Team::Dire, HeroId::BOUNTY_HUNTER),
        ],
        false,
    );
    let maze_center = Vec2::from_ints(8150, 5000);
    // Bramble Maze places its first inner cardinal bush at `placement_range * 40 / 100 = 200u` east.
    let target_pos = Vec2::from_ints(8350, 5000);
    game.place(0, ARENA);
    game.place(1, target_pos);
    game.disarm(0);
    game.disarm(1);
    game.learn(0, AbilityId::BRAMBLE_MAZE);
    let shadow_walk = game.learn(1, AbilityId::SHADOW_WALK);

    game.order(
        1,
        Order::Cast {
            slot: shadow_walk,
            target: Target::None,
        },
    );
    game.advance(SECOND * 2);
    // Re-center invisible Bounty Hunter directly on the inner east bush and hold position.
    game.place(1, target_pos);
    game.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    assert!(
        game.hero(1).statuses.bits & StatusFlags::INVISIBLE != 0,
        "setup: Bounty Hunter must be invisible before Bramble Maze"
    );
    assert!(
        game.view(0)
            .player(SlotId(1))
            .and_then(|p| p.unit)
            .is_none(),
        "setup: Radiant must not see invisible Bounty Hunter before Bramble Maze"
    );

    common::face_hero(&mut game.game, 0, maze_center);
    game.cast(0, AbilityId::BRAMBLE_MAZE, Target::Pos(maze_center));
    let mut rooted = false;
    for _ in 0..SECOND * 2 {
        game.advance(1);
        if has_effect(game.hero(1), EffectId::BRAMBLE_MAZE_ROOT) {
            rooted = true;
            break;
        }
    }
    assert!(
        rooted,
        "setup: Bramble Maze bush must latch onto invisible Bounty Hunter (dw_pos={:?}, bh_pos={:?}, cd={}, brambles={})",
        game.hero(0).pos,
        game.hero(1).pos,
        game.hero(0).abilities[usize::from(game.slot(0, AbilityId::BRAMBLE_MAZE).0)].cooldown_left,
        game.game.world().dark_willow.brambles.len()
    );
    assert!(
        game.view(0)
            .player(SlotId(1))
            .and_then(|p| p.unit)
            .is_some(),
        "Bramble Maze must provide True Sight over rooted invisible enemies, but Radiant still cannot see Bounty Hunter"
    );
}

/// S11-02: Shadow Realm must prevent allies from targeting Dark Willow with abilities or items,
/// while Dark Willow can still target herself (Patch 7.39d).
#[test]
fn dark_willow_shadow_realm_blocks_ally_ability_and_item_targeting() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::DARK_WILLOW),
            (Team::Radiant, HeroId::LICH),
            (Team::Dire, HeroId::AXE),
        ],
        false,
    );
    game.place(0, ARENA);
    game.place(1, Vec2::from_ints(8180, 5000));
    game.place(2, Vec2::from_ints(9200, 5000));
    game.disarm(0);
    game.disarm(1);
    game.disarm(2);
    game.learn(0, AbilityId::SHADOW_REALM);
    game.learn(1, AbilityId::FROST_SHIELD);
    let ally_glimmer = game.give(1, "item_glimmer_cape");
    let self_glimmer = game.give(0, "item_glimmer_cape");

    game.cast(0, AbilityId::SHADOW_REALM, Target::None);
    game.advance(2);
    assert!(
        has_effect(game.hero(0), EffectId::SHADOW_REALM_BUFF),
        "setup: Dark Willow must be in Shadow Realm"
    );

    let willow_for_lich = game.handle(1, 0);
    let frost_slot = game.slot(1, AbilityId::FROST_SHIELD);
    let _ = game.step(Some((
        1,
        None,
        Order::Cast {
            slot: frost_slot,
            target: Target::Unit(willow_for_lich),
        },
    )));
    game.advance(15);
    let ally_spell_landed = has_effect(game.hero(0), EffectId::LICH_FROST_SHIELD);

    let _ = game.step(Some((
        1,
        None,
        Order::Use {
            slot: ally_glimmer,
            target: Target::Unit(willow_for_lich),
        },
    )));
    game.advance(5);
    let ally_item_landed = has_effect(game.hero(0), EffectId::GLIMMER_CAPE_FADE);

    // Self-casting Glimmer Cape during Shadow Realm remains allowed.
    let willow_self = game.handle(0, 0);
    game.use_item(0, self_glimmer, Target::Unit(willow_self));
    game.advance(2);
    assert!(
        has_effect(game.hero(0), EffectId::GLIMMER_CAPE_FADE),
        "setup: Dark Willow must still be able to target herself in Shadow Realm"
    );

    assert!(
        !ally_spell_landed && !ally_item_landed,
        "Allies must not be able to target Dark Willow during Shadow Realm (ally_spell_landed={ally_spell_landed}, ally_item_landed={ally_item_landed})"
    );
}

/// S11-03: Pixie Dust must empower to 100% whenever Dark Willow becomes untargetable from any
/// source, such as Ringmaster's Escape Act (Patch 7.41).
#[test]
fn dark_willow_pixie_dust_empowers_inside_ringmaster_escape_act() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::DARK_WILLOW),
            (Team::Radiant, HeroId::RINGMASTER),
            (Team::Dire, HeroId::AXE),
        ],
        false,
    );
    game.place(0, ARENA);
    game.place(1, Vec2::from_ints(8180, 5000));
    game.place(2, Vec2::from_ints(9200, 5000));
    game.disarm(0);
    game.disarm(1);
    game.disarm(2);
    game.learn(0, AbilityId::SHADOW_REALM);
    game.learn(1, AbilityId::ESCAPE_ACT);
    game.give(0, "item_ring_of_tarrasque");
    // Wait for the fountain regeneration aura linger to expire after teleporting to the arena.
    game.advance(SECOND * 4);

    let baseline_regen = game.hero(0).hp_regen;
    game.cast(0, AbilityId::SHADOW_REALM, Target::None);
    game.advance(2);
    let realm_regen = game.hero(0).hp_regen;
    assert!(
        realm_regen > baseline_regen,
        "setup: Shadow Realm must empower Pixie Dust regen (baseline={baseline_regen}, realm={realm_regen})"
    );

    // Wait for Shadow Realm to expire and confirm regen returns to baseline.
    game.advance(SECOND * 6);
    assert!(
        !has_effect(game.hero(0), EffectId::SHADOW_REALM_BUFF),
        "setup: Shadow Realm must have expired"
    );
    assert_eq!(game.hero(0).hp_regen, baseline_regen);

    let willow_for_ringmaster = game.handle(1, 0);
    common::face_hero_toward_hero(&mut game.game, 1, 0);
    game.cast(
        1,
        AbilityId::ESCAPE_ACT,
        Target::Unit(willow_for_ringmaster),
    );
    game.advance(12);
    assert!(
        has_effect(game.hero(0), EffectId::RINGMASTER_ESCAPE_ACT),
        "setup: Dark Willow must be inside Ringmaster's Escape Act box"
    );

    let boxed_regen = game.hero(0).hp_regen;
    assert_eq!(
        boxed_regen, realm_regen,
        "Pixie Dust must empower to 100% while untargetable inside Escape Act (expected {realm_regen}, got {boxed_regen}; baseline={baseline_regen})"
    );
}

/// S11-04: Doom ultimate must apply a Basic Dispel to the target on cast (build 6997 tooltip).
#[test]
fn doom_ultimate_applies_basic_dispel_on_cast() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::DOOM_BRINGER),
            (Team::Dire, HeroId::LICH),
        ],
        false,
    );
    game.place(0, ARENA);
    game.place(1, Vec2::from_ints(8250, 5000));
    game.disarm(0);
    game.disarm(1);
    game.cheat(0, Cheat::Levels { count: 5 });
    game.learn(0, AbilityId::DOOM);
    game.learn(1, AbilityId::FROST_SHIELD);

    let lich_self = game.handle(1, 1);
    game.cast(1, AbilityId::FROST_SHIELD, Target::Unit(lich_self));
    game.advance(10);
    assert!(
        has_effect(game.hero(1), EffectId::LICH_FROST_SHIELD),
        "setup: Lich must wear basic-dispellable Frost Shield before Doom"
    );

    let lich_for_doom = game.handle(0, 1);
    common::face_hero_toward_hero(&mut game.game, 0, 1);
    game.cast(0, AbilityId::DOOM, Target::Unit(lich_for_doom));
    game.advance(SECOND);
    assert!(
        has_effect(game.hero(1), EffectId::DOOM),
        "setup: Doom debuff must land on Lich"
    );
    assert!(
        !has_effect(game.hero(1), EffectId::LICH_FROST_SHIELD),
        "Doom must apply a Basic Dispel on cast and purge Frost Shield, but Frost Shield is still active"
    );
}

/// S11-05: Neutral abilities stolen by Doom's Devour auto-level at neutral scaling
/// milestones (15:00 -> level 2, 30:00 -> level 3, capped at ability max_level).
#[test]
fn doom_devoured_neutral_ability_auto_levels_at_fifteen_minutes() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::DOOM_BRINGER),
            (Team::Dire, HeroId::AXE),
        ],
        false,
    );
    game.cheat(0, Cheat::StartGame);
    game.cheat(0, Cheat::AllVision { on: true });
    game.cheat(0, Cheat::SetGameTime { seconds: 65 });
    game.cheat(0, Cheat::SpawnNeutrals);
    game.cheat(0, Cheat::Levels { count: 7 });
    // Rank 4 Devour allows eating creeps up to level 6.
    for _ in 0..4 {
        game.learn(0, AbilityId::DEVOUR);
    }

    let (creep_pos, stolen_ability, creep_kind) = game
        .game
        .world()
        .view_full()
        .units
        .iter()
        .find_map(|unit| {
            let kind = unit.neutral_creep.and_then(NeutralKind::of)?;
            if kind.def().ancient {
                return None;
            }
            let ability = kind.neutral().abilities.iter().copied().find(|ab| {
                let def = &ab.entry().def;
                !def.hidden && def.max_level >= 2
            })?;
            Some((unit.pos, ability.id(), kind))
        })
        .expect("setup: map must have a non-ancient neutral creep with a scaling ability");

    game.place(
        0,
        Vec2::from_ints(creep_pos.x.to_int() - 120, creep_pos.y.to_int()),
    );
    game.advance(1);
    let creep_id = game
        .view(0)
        .units
        .iter()
        .find(|unit| unit.neutral_creep == Some(creep_kind.id()) && unit.pos == creep_pos)
        .expect("setup: Doom sees neutral creep after teleporting beside it")
        .id;
    common::face_hero(&mut game.game, 0, creep_pos);
    game.cast(0, AbilityId::DEVOUR, Target::Unit(creep_id));
    game.advance(18);

    let level_before = game
        .hero(0)
        .abilities
        .iter()
        .find(|ab| ab.id == stolen_ability)
        .and_then(|ab| ab.level);
    assert_eq!(
        level_before,
        Some(1),
        "setup: Doom must acquire {stolen_ability:?} at level 1 before 15:00"
    );

    game.cheat(
        0,
        Cheat::SetGameTime {
            seconds: 15 * 60 + 5,
        },
    );
    game.advance(10);

    let level_after = game
        .hero(0)
        .abilities
        .iter()
        .find(|ab| ab.id == stolen_ability)
        .and_then(|ab| ab.level);
    assert_eq!(
        level_after,
        Some(2),
        "Devoured neutral ability {stolen_ability:?} must auto-level to 2 after 15:00, got {level_after:?}"
    );

    // Crossing 30:00 raises it to level 3 (or ability max_level if lower).
    let expected_30 =
        bota_core::ability_def(stolen_ability).map_or(3, |def| 3u8.min(def.max_level));
    game.cheat(
        0,
        Cheat::SetGameTime {
            seconds: 30 * 60 + 5,
        },
    );
    game.advance(10);
    let level_after_30 = game
        .hero(0)
        .abilities
        .iter()
        .find(|ab| ab.id == stolen_ability)
        .and_then(|ab| ab.level);
    assert_eq!(
        level_after_30,
        Some(expected_30),
        "Devoured neutral ability {stolen_ability:?} must auto-level to {expected_30} after 30:00, got {level_after_30:?}"
    );
}

/// S11-06: Waveform has `DOTA_ABILITY_BEHAVIOR_OVERSHOOT` and must immediately cast in the target
/// direction when aimed beyond cast range without walking first (Patch 7.41c).
#[test]
fn morphling_waveform_overshoots_immediately_without_walking() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::MORPHLING),
            (Team::Dire, HeroId::AXE),
        ],
        false,
    );
    game.place(0, ARENA);
    game.place(1, Vec2::from_ints(9500, 5000));
    game.disarm(0);
    game.disarm(1);
    game.learn(0, AbilityId::WAVEFORM);

    let far_aim = Vec2::from_ints(9400, 5000); // 1400u east (> 700u rank-1 cast range).
    common::face_hero(&mut game.game, 0, far_aim);
    game.cast(0, AbilityId::WAVEFORM, Target::Pos(far_aim));

    let mut entered_waveform = false;
    for _ in 0..14 {
        game.advance(1);
        if has_effect(game.hero(0), EffectId::WAVEFORM) {
            entered_waveform = true;
            break;
        }
    }
    let pos_after = game.hero(0).pos;
    assert!(
        entered_waveform,
        "Waveform with OVERSHOOT must begin immediately when cast past 700 range instead of walking (pos after 14 ticks={pos_after:?}, start={ARENA:?})"
    );
    // Let Waveform finish and verify exact clamped rank-1 endpoint (~700u east, not 1400u).
    game.advance(30);
    let moved_x = game.hero(0).pos.x.to_int() - ARENA.x.to_int();
    assert!(
        (moved_x - 700).abs() <= 15,
        "Waveform cast past 700 range must clamp endpoint to rank-1 cast range 700u (moved_x={moved_x})"
    );
}

/// S11-07: Adaptive Strike must be a real disjointable tracking projectile that emits a
/// `ProjectileView` and is dodged by Blink Dagger.
#[test]
fn morphling_adaptive_strike_is_a_disjointable_tracking_projectile() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::MORPHLING),
            (Team::Dire, HeroId::AXE),
        ],
        false,
    );
    game.place(0, ARENA);
    game.place(1, Vec2::from_ints(8550, 5000));
    game.disarm(0);
    game.disarm(1);
    game.learn(0, AbilityId::ADAPTIVE_STRIKE);
    let blink = game.give(1, "item_blink");
    let axe_hp_before = game.hero(1).hp;

    let axe_for_morph = game.handle(0, 1);
    common::face_hero_toward_hero(&mut game.game, 0, 1);
    game.cast(0, AbilityId::ADAPTIVE_STRIKE, Target::Unit(axe_for_morph));
    // Cast point is 0.25s (~8 ticks); at tick 10 the projectile is launched and in flight (~14 ticks travel).
    game.advance(10);
    assert!(
        game.hero(0).abilities[usize::from(game.slot(0, AbilityId::ADAPTIVE_STRIKE).0)]
            .cooldown_left
            > 0,
        "setup: Adaptive Strike must have launched"
    );

    let proj_pos_t0 = game
        .view(0)
        .projectiles
        .iter()
        .find(|proj| {
            proj.inflictor == Some(Inflictor::Ability(AbilityId::ADAPTIVE_STRIKE))
                && proj.disjointable
        })
        .map(|proj| proj.pos);
    game.advance(1);
    let proj_pos_t1 = game
        .view(0)
        .projectiles
        .iter()
        .find(|proj| {
            proj.inflictor == Some(Inflictor::Ability(AbilityId::ADAPTIVE_STRIKE))
                && proj.disjointable
        })
        .map(|proj| proj.pos);
    let saw_projectile = proj_pos_t0.is_some();
    if let (Some(p0), Some(p1)) = (proj_pos_t0, proj_pos_t1) {
        // 1150 u/s at 30 Hz = 38.33 u/tick.
        let step_u = (p1.x - p0.x).to_int();
        assert!(
            (36..=40).contains(&step_u),
            "Adaptive Strike projectile must travel at 1150 u/s (~38 u/tick), moved {step_u}u in 1 tick"
        );
    }

    // Axe blinks far away mid-flight to disjoint the projectile.
    let blink_dest = Vec2::from_ints(9500, 5000);
    common::face_hero(&mut game.game, 1, blink_dest);
    game.use_item(1, blink, Target::Pos(blink_dest));

    let mut took_adaptive_damage = false;
    for _ in 0..SECOND {
        game.advance(1);
        for event in game.events(1) {
            if matches!(
                event,
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::ADAPTIVE_STRIKE)),
                    amount,
                    ..
                } if *amount > 0
            ) {
                took_adaptive_damage = true;
            }
        }
    }

    assert!(
        saw_projectile && !took_adaptive_damage && game.hero(1).hp >= axe_hp_before,
        "Adaptive Strike must emit a disjointable tracking ProjectileView and be disjointed by Blink Dagger (saw_projectile={saw_projectile}, took_adaptive_damage={took_adaptive_damage}, hp_before={axe_hp_before}, hp_after={})",
        game.hero(1).hp
    );
}

/// S11-08: Attribute Shift (Strength) health gain must respect negative Health Restoration effects
/// such as Eye of Skadi (`-40%` Health Restoration; Patch 7.39b).
#[test]
fn morphling_attribute_shift_strength_respects_negative_health_restoration() {
    let measure = |with_skadi: bool| {
        let mut game = Match::new(
            &[
                (Team::Radiant, HeroId::MORPHLING),
                (Team::Dire, HeroId::AXE),
            ],
            false,
        );
        game.place(0, ARENA);
        game.place(1, Vec2::from_ints(9500, 5000));
        game.disarm(0);
        if !with_skadi {
            game.disarm(1);
        }
        game.cheat(0, Cheat::Levels { count: 7 });
        for _ in 0..4 {
            game.learn(0, AbilityId::ATTRIBUTE_SHIFT_AGI);
        }
        if with_skadi {
            game.give(1, "item_skadi");
        }
        // Wait for fountain aura linger to expire so HP gain comes purely from Attribute Shift + base regen.
        game.advance(SECOND * 4);
        if with_skadi {
            // Move Axe adjacent to Morphling long enough to land 1 Eye of Skadi strike, then disarm and move away.
            game.place(1, Vec2::from_ints(8120, 5000));
            let morph_for_axe = game.handle(1, 0);
            game.order(
                1,
                Order::Attack {
                    target: Target::Unit(morph_for_axe),
                },
            );
            let mut applied = false;
            for _ in 0..SECOND * 2 {
                game.advance(1);
                if has_effect(game.hero(0), EffectId::SKADI_SLOW) {
                    applied = true;
                    break;
                }
            }
            assert!(
                applied,
                "setup: Axe must apply Eye of Skadi debuff to Morphling"
            );
            game.disarm(1);
            game.place(1, Vec2::from_ints(9500, 5000));
        }
        game.cheat(
            0,
            Cheat::SetPools {
                health: 30,
                mana: 100,
            },
        );
        let hp_before = game.hero(0).hp;
        let str_before = game.hero(0).attributes.strength;
        let regen_per_sec = game.hero(0).hp_regen.to_int();
        game.cast(0, AbilityId::ATTRIBUTE_SHIFT_STR, Target::None);
        game.advance(SECOND);
        (
            game.hero(0).hp - hp_before,
            game.hero(0).attributes.strength - str_before,
            regen_per_sec,
        )
    };

    let (base_gain, base_str_delta, base_regen) = measure(false);
    let (reduced_gain, reduced_str_delta, reduced_regen) = measure(true);
    let base_shift_only = base_gain - base_regen;
    let reduced_shift_only = reduced_gain - reduced_regen;
    assert!(
        base_str_delta.to_int() >= 10 && base_shift_only >= 200,
        "setup: baseline Attribute Shift (STR) must add substantial HP (str_delta={base_str_delta}, shift_gain={base_shift_only})"
    );
    assert_eq!(
        reduced_str_delta, base_str_delta,
        "setup: both runs must shift the same amount of Strength"
    );
    // With -50% Health Restoration from Eye of Skadi (7.42a KV `restoration_reduction = 50`),
    // regen-isolated HP gain must be ~50% of baseline.
    let pct = reduced_shift_only * 100 / base_shift_only;
    assert!(
        (47..=53).contains(&pct),
        "Attribute Shift (Strength) regen-isolated HP gain must be cut to ~50% under Eye of Skadi -50% restoration (baseline={base_shift_only}, under_skadi={reduced_shift_only}, pct={pct}%)"
    );
}

/// S11-09: Burrowstrike ending inside active Sand Storm must immediately keep/regain invisibility
/// rather than resetting the fade delay (Patch 7.41).
#[test]
fn sand_king_burrowstrike_ending_inside_sand_storm_keeps_invisibility() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::SAND_KING),
            (Team::Dire, HeroId::AXE),
        ],
        false,
    );
    game.place(0, ARENA);
    game.place(1, Vec2::from_ints(9600, 5000));
    game.disarm(0);
    game.disarm(1);
    game.learn(0, AbilityId::BURROWSTRIKE);
    game.learn(0, AbilityId::SAND_STORM);

    game.cast(0, AbilityId::SAND_STORM, Target::None);
    game.advance(SECOND);
    assert!(
        has_effect(game.hero(0), EffectId::SAND_STORM)
            && game.hero(0).statuses.bits & StatusFlags::INVISIBLE != 0,
        "setup: Sand King must be invisible inside Sand Storm before Burrowstrike"
    );

    let landing = Vec2::from_ints(8180, 5000); // Well inside Sand Storm's radius.
    common::face_hero(&mut game.game, 0, landing);
    game.cast(0, AbilityId::BURROWSTRIKE, Target::Pos(landing));
    game.advance(10);

    assert!(
        game.hero(0).pos.x.to_int() >= 8150 && has_effect(game.hero(0), EffectId::SAND_STORM),
        "setup: Sand King must have finished Burrowstrike inside Sand Storm (pos={:?})",
        game.hero(0).pos
    );
    assert!(
        game.hero(0).statuses.bits & StatusFlags::INVISIBLE != 0,
        "Burrowstrike ending within Sand Storm's AoE must immediately restore invisibility instead of resetting fade delay"
    );
}

/// S11-10: Burrowstrike on alt-cast must immediately cast in the target direction without walking
/// into cast range first (Patch 7.36 / build 6997 KV `DOTA_ABILITY_BEHAVIOR_ALT_CASTABLE`).
#[test]
fn sand_king_burrowstrike_alt_cast_casts_immediately_without_walking() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::SAND_KING),
            (Team::Dire, HeroId::AXE),
        ],
        false,
    );
    game.place(0, ARENA);
    game.place(1, Vec2::from_ints(9600, 5000));
    game.disarm(0);
    game.disarm(1);
    let burrow = game.learn(0, AbilityId::BURROWSTRIKE);

    game.order(0, Order::ToggleAuto { slot: burrow });
    assert!(
        game.hero(0).abilities[usize::from(burrow.0)].on,
        "setup: Burrowstrike alt-cast must be enabled"
    );

    let far_aim = Vec2::from_ints(9200, 5000); // 1200u east (> 550u rank-1 cast range).
    common::face_hero(&mut game.game, 0, far_aim);
    game.cast(0, AbilityId::BURROWSTRIKE, Target::Pos(far_aim));
    game.advance(10);

    let cd = game.hero(0).abilities[usize::from(burrow.0)].cooldown_left;
    let moved_x = game.hero(0).pos.x.to_int() - ARENA.x.to_int();
    assert!(
        cd > 0 && (moved_x - 550).abs() <= 15,
        "Alt-cast Burrowstrike must cast immediately and clamp endpoint to rank-1 cast range 550u (cd={cd}, moved_x={moved_x})"
    );
}

/// S11-11: Casting Sand Storm must disjoint incoming disjointable projectiles (build 6997 Note0).
#[test]
fn sand_king_sand_storm_disjoints_incoming_projectile() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::SAND_KING),
            (Team::Dire, HeroId::LICH),
        ],
        false,
    );
    game.place(0, ARENA);
    game.place(1, Vec2::from_ints(8550, 5000));
    game.disarm(0);
    game.learn(0, AbilityId::SAND_STORM);
    let hp_before = game.hero(0).hp;

    let sk_for_lich = game.handle(1, 0);
    common::face_hero_toward_hero(&mut game.game, 1, 0);
    game.order(
        1,
        Order::Attack {
            target: Target::Unit(sk_for_lich),
        },
    );

    let mut launched = false;
    for _ in 0..SECOND {
        game.advance(1);
        if game
            .view(0)
            .projectiles
            .iter()
            .any(|proj| proj.target == Some(game.handle(0, 0)) && proj.disjointable)
        {
            launched = true;
            break;
        }
    }
    assert!(launched, "setup: Lich attack projectile must be in flight");

    // Stop Lich from launching a second attack and cast Sand Storm to disjoint the first.
    game.disarm(1);
    game.cast(0, AbilityId::SAND_STORM, Target::None);
    game.advance(SECOND);

    let hp_after = game.hero(0).hp;
    assert!(
        hp_after >= hp_before,
        "Sand Storm must disjoint incoming attack projectile (hp_before={hp_before}, hp_after={hp_after})"
    );
}

/// S11-12: Wheel of Wonder (`SPELL_IMMUNITY_ENEMIES_NO`) must not slow, mesmerize, or trigger
/// premature `wheel_stun` detonation on a Debuff Immune enemy hero (verified in Dota 7.42a build
/// 6997: non-BKB detonates early at ~4.27s, while BKB lives full 4.0s `trap_duration` to ~5.17s).
#[test]
fn ringmaster_wheel_of_wonder_does_not_slow_or_mesmerize_debuff_immune_enemy() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::RINGMASTER),
            (Team::Dire, HeroId::AXE),
        ],
        false,
    );
    // Start game so pre-game speed buffs do not skew move_speed, and use open arena geometry
    // past min_range (700) and outside 600u aggro range so Axe stays facing the landed wheel.
    game.cheat(0, Cheat::StartGame);
    let origin = Vec2::from_ints(9000, 9000);
    let axe_spot = Vec2::from_ints(9920, 9000);
    let wheel_spot = Vec2::from_ints(10200, 9000);
    game.place(0, origin);
    game.place(1, axe_spot);
    game.disarm(0);
    game.disarm(1);
    game.cheat(0, Cheat::Levels { count: 5 });
    game.learn(0, AbilityId::WHEEL_OF_WONDER);
    let bkb = game.give(1, "item_black_king_bar");

    // Axe activates BKB (6s duration) and directly faces the wheel landing position.
    let base_ms = game.hero(1).move_speed;
    common::face_hero(&mut game.game, 1, wheel_spot);
    game.use_item(1, bkb, Target::None);
    assert!(
        game.hero(1).statuses.bits & StatusFlags::DEBUFF_IMMUNE != 0,
        "setup: Axe must be Debuff Immune under Black King Bar"
    );

    common::face_hero(&mut game.game, 0, wheel_spot);
    let cast_tick = game.game.tick();
    game.cast(0, AbilityId::WHEEL_OF_WONDER, Target::Pos(wheel_spot));
    let axe_id = game.handle(1, 1);

    // Wheel rolls 1200u at 1200u/s + 0.2s cast point (~36 ticks).
    // If BKB wrongly triggers mesmerize after 0.5s face_duration (~51 ticks), premature wheel_stun
    // (2.5s = 75 ticks) explodes the wheel at ~126 ticks (~4.2s) instead of full trap_duration
    // (4.0s = 120 ticks -> ~156 ticks / ~5.2s).
    let mut slowed = false;
    let mut taunted = false;
    let mut armed_tick = None;
    let mut explosion_tick = None;
    for _ in 0..SECOND * 6 {
        game.advance(1);
        let tick = game.game.tick();
        if armed_tick.is_none()
            && game
                .game
                .world()
                .ringmaster
                .wheels
                .iter()
                .any(|w| !w.rolling)
        {
            armed_tick = Some(tick);
        }
        let axe = game.hero(1);
        if axe.statuses.bits & StatusFlags::DEBUFF_IMMUNE != 0 {
            if axe.move_speed < base_ms {
                slowed = true;
            }
            if axe.statuses.bits & StatusFlags::TAUNTED != 0 {
                taunted = true;
            }
        }
        if explosion_tick.is_none() {
            for ev in game.events(1) {
                if let EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::WHEEL_OF_WONDER)),
                    ..
                } = ev
                    && *target == axe_id
                    && *amount >= 40
                {
                    explosion_tick = Some(tick);
                }
            }
        }
    }

    let armed_at = armed_tick.expect("setup: Wheel of Wonder must arm after rolling");
    let exploded_at = explosion_tick
        .expect("setup: Wheel of Wonder must eventually detonate and hit Axe inside radius");
    let since_armed = exploded_at - armed_at;
    let explosion_ticks = exploded_at - cast_tick;
    assert!(
        !slowed && !taunted && (118..=122).contains(&since_armed),
        "Wheel of Wonder (SPELL_IMMUNITY_ENEMIES_NO) must not slow, taunt, or prematurely detonate on a Debuff Immune enemy (slowed={slowed}, taunted={taunted}, since_armed={since_armed}, total={explosion_ticks}, expected 120 ticks from arming)"
    );
}

/// S11-13: Aghanim's Scepter Death Ward bounces must prioritize heroes over closer creeps
/// (Patch 7.34).
#[test]
fn witch_doctor_scepter_death_ward_bounces_prioritize_heroes_over_creeps() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::WITCH_DOCTOR),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::LICH),
        ],
        false,
    );
    game.place(0, ARENA);
    // Death Ward at 8100: Axe at 8400 (300u, primary hero target), enemy creeps spawned at 8550
    // (150u from Axe), Lich at 8750 (350u from Axe — within 575 bounce radius, further than creep).
    game.place(1, Vec2::from_ints(8400, 5000));
    game.place(2, Vec2::from_ints(8750, 5000));
    game.disarm(0);
    game.disarm(1);
    game.disarm(2);
    game.cheat(0, Cheat::Levels { count: 5 });
    game.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    game.learn(0, AbilityId::DEATH_WARD);
    game.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: true,
            at: Vec2::from_ints(8550, 5000),
        },
    );
    // Freeze every spawned enemy creep in place so it stays closer to Axe than Lich is.
    let creeps: Vec<EntityId> = game
        .view(0)
        .units
        .iter()
        .filter(|unit| unit.team == Team::Dire && bota_core::kind_def(unit.kind).creep)
        .map(|unit| unit.id)
        .collect();
    assert!(!creeps.is_empty(), "setup: enemy creeps must spawn");
    for creep in &creeps {
        game.cheat(
            0,
            Cheat::Stun {
                target: Target::Unit(*creep),
                ticks: 300,
            },
        );
    }

    let axe_id = game.handle(0, 1);
    let lich_id = game.handle(0, 2);
    let ward_pos = Vec2::from_ints(8100, 5000);
    common::face_hero(&mut game.game, 0, ward_pos);
    game.cast(0, AbilityId::DEATH_WARD, Target::Pos(ward_pos));

    let mut first_bounce_target: Option<EntityId> = None;
    for _ in 0..SECOND * 2 {
        game.advance(1);
        for event in game.events(0) {
            if let EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(AbilityId::DEATH_WARD)),
                amount,
                ..
            } = event
                && *amount > 0
                && *target != axe_id
            {
                first_bounce_target = Some(*target);
                break;
            }
        }
        if first_bounce_target.is_some() {
            break;
        }
    }
    let hit = first_bounce_target.expect("setup: Scepter Death Ward must bounce off Axe");
    assert_eq!(
        hit, lich_id,
        "Scepter Death Ward bounce must prioritize hero Lich ({lich_id:?}) over nearer creep ({hit:?})"
    );
}

/// S11-14: Witch Doctor's level-20 Maledict spread talent must launch disjointable projectiles
/// (Patch 7.39).
#[test]
fn witch_doctor_maledict_spread_talent_is_disjointable() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::WITCH_DOCTOR),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::LICH),
        ],
        false,
    );
    let axe_pos = Vec2::from_ints(8250, 5000);
    let lich_pos = Vec2::from_ints(8650, 5000); // 400u from Axe: outside Maledict AoE, inside spread radius.
    game.place(0, ARENA);
    game.place(1, axe_pos);
    game.place(2, lich_pos);
    game.disarm(0);
    game.disarm(1);
    game.disarm(2);
    game.cheat(0, Cheat::Levels { count: 19 });
    game.learn(0, AbilityId::MALEDICT);
    // Index 5 in Witch Doctor's talent tree is `special_bonus_unique_witch_doctor_maledict_spread`.
    game.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(5),
        },
    );
    let blink = game.give(2, "item_blink");
    let lich_hp_before = game.hero(2).hp;

    common::face_hero(&mut game.game, 0, axe_pos);
    game.cast(0, AbilityId::MALEDICT, Target::Pos(axe_pos));
    game.advance(15);
    assert!(
        has_effect(game.hero(1), EffectId::MALEDICT),
        "setup: Axe must be cursed by Maledict"
    );
    assert!(
        !has_effect(game.hero(2), EffectId::MALEDICT),
        "setup: Lich must stand outside Maledict's initial cast AoE"
    );

    // Damage Axe so the first Maledict burst produces substantial spread damage.
    let axe_for_wd = game.handle(0, 1);
    game.cheat(
        0,
        Cheat::Damage {
            target: Target::Unit(axe_for_wd),
            amount: 400,
            kind: DamageKind::Pure,
        },
    );

    let lich_for_dire = game.handle(2, 2);
    let mut spread_disjointable: Option<bool> = None;
    for _ in 0..SECOND * 5 {
        game.advance(1);
        if let Some(proj) = game.view(2).projectiles.iter().find(|proj| {
            proj.target == Some(lich_for_dire)
                && proj.inflictor == Some(Inflictor::Ability(AbilityId::MALEDICT))
        }) {
            spread_disjointable = Some(proj.disjointable);
            let blink_dest = Vec2::from_ints(9600, 5000);
            common::face_hero(&mut game.game, 2, blink_dest);
            game.use_item(2, blink, Target::Pos(blink_dest));
            break;
        }
    }
    let disjointable =
        spread_disjointable.expect("setup: Maledict spread projectile must launch toward Lich");
    game.advance(SECOND);
    let lich_hp_after = game.hero(2).hp;
    assert!(
        disjointable && lich_hp_after >= lich_hp_before,
        "Maledict spread projectile must be disjointable and dodged by Blink Dagger (disjointable={disjointable}, lich_hp {lich_hp_before}->{lich_hp_after})"
    );
}

/// S11-15: Harmonizer must grant 0% spell lifesteal when 0 abilities are on cooldown and scale by
/// +9% per ability on cooldown, rather than applying a flat static 9% (Patch 7.42).
#[test]
fn harmonizer_spell_lifesteal_scales_per_ability_on_cooldown() {
    let mut game = craft_harmonizer(&[(Team::Radiant, HeroId::LICH), (Team::Dire, HeroId::AXE)]);
    game.place(0, ARENA);
    game.place(1, Vec2::from_ints(8350, 5000));
    game.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    game.disarm(0);
    game.disarm(1);
    game.cheat(0, Cheat::Levels { count: 3 });
    game.learn(0, AbilityId::FROST_BLAST);
    game.learn(0, AbilityId::FROST_SHIELD);
    game.learn(0, AbilityId::SINISTER_GAZE);
    let dagon = game.give(0, "item_dagon");
    game.cheat(
        0,
        Cheat::SetPools {
            health: 40,
            mana: 100,
        },
    );

    // 0 abilities on cooldown: casting Dagon should grant 0% spell lifesteal from Harmonizer.
    let axe_for_lich = game.handle(0, 1);
    common::face_hero_toward_hero(&mut game.game, 0, 1);
    let hp_before_zero = game.hero(0).hp;
    game.use_item(0, dagon, Target::Unit(axe_for_lich));
    game.advance(3);
    let gain_zero_cd = game.hero(0).hp - hp_before_zero;

    // Put 2 abilities on cooldown using Frost Shield + Frost Blast, then cast Dagon again.
    game.cheat(0, Cheat::Refresh);
    game.cheat(
        0,
        Cheat::SetPools {
            health: 40,
            mana: 100,
        },
    );
    let lich_self = game.handle(0, 0);
    game.cast(0, AbilityId::FROST_SHIELD, Target::Unit(lich_self));
    game.advance(12);
    game.cast(0, AbilityId::FROST_BLAST, Target::Unit(axe_for_lich));
    game.advance(15);
    assert!(
        game.hero(0).abilities[usize::from(game.slot(0, AbilityId::FROST_SHIELD).0)].cooldown_left
            > 0
            && game.hero(0).abilities[usize::from(game.slot(0, AbilityId::FROST_BLAST).0)]
                .cooldown_left
                > 0,
        "setup: two abilities must be on cooldown before second Dagon"
    );
    game.cheat(
        0,
        Cheat::SetPools {
            health: 40,
            mana: 100,
        },
    );
    let hp_before_two = game.hero(0).hp;
    game.use_item(0, dagon, Target::Unit(axe_for_lich));
    game.advance(3);
    let gain_two_cd = game.hero(0).hp - hp_before_two;
    let dagon_after_mr = 300; // 400 magical damage * 0.75 (25% base magic resist)
    let expected_two_cd = dagon_after_mr * 18 / 100; // 2 abilities on CD -> 18% spell lifesteal (~54)

    assert!(
        gain_zero_cd <= 1 && (expected_two_cd - 2..=expected_two_cd + 2).contains(&gain_two_cd),
        "Harmonizer spell lifesteal must be exact 0% at 0 abilities on CD and 18% at 2 abilities on CD (gain_zero_cd={gain_zero_cd}, gain_two_cd={gain_two_cd}, expected_two_cd={expected_two_cd})"
    );
}

/// S11-16: Harmonizer Note0 states it "Only considers abilities that are visible and have a
/// cooldown", so 0-cooldown abilities like Voodoo Restoration must not add a 7% mana discount.
#[test]
fn harmonizer_mana_cost_reduction_ignores_zero_cooldown_abilities() {
    let mut game = craft_harmonizer(&[
        (Team::Radiant, HeroId::WITCH_DOCTOR),
        (Team::Dire, HeroId::AXE),
    ]);
    game.cheat(0, Cheat::Levels { count: 2 });
    let cask_slot = usize::from(game.learn(0, AbilityId::PARALYZING_CASK).0);
    let cost_one_cd_ability = game.hero(0).abilities[cask_slot]
        .mana_cost
        .expect("own mana cost");

    // Learning Voodoo Restoration (AbilityCooldown = 0.0) must not grant another 7% discount.
    game.learn(0, AbilityId::VOODOO_RESTORATION);
    let cost_after_zero_cd_ability = game.hero(0).abilities[cask_slot]
        .mana_cost
        .expect("own mana cost");

    assert_eq!(
        cost_after_zero_cd_ability, cost_one_cd_ability,
        "Harmonizer must ignore 0-cooldown Voodoo Restoration when counting ready abilities (before={cost_one_cd_ability}, after={cost_after_zero_cd_ability})"
    );
}

/// S11-17: Wild Croaker (`npc_dota_neutral_grown_frog`) must only cast Tendrils of the Deep when
/// three or more enemies stand within 600 radius, not against a lone hero (Patch 7.38).
#[test]
fn grown_frog_does_not_cast_tendrils_of_the_deep_against_a_lone_hero() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::LICH)],
        false,
    );
    game.cheat(0, Cheat::StartGame);
    game.cheat(0, Cheat::AllVision { on: true });
    // Flooded camps evolve every 5 minutes; at 20:05 GrownFrog (Croaker) is present.
    game.cheat(
        0,
        Cheat::SetGameTime {
            seconds: 20 * 60 + 5,
        },
    );
    game.cheat(0, Cheat::SpawnNeutrals);

    let frog_pos = game
        .game
        .world()
        .view_full()
        .units
        .iter()
        .find(|unit| unit.neutral_creep == Some(NeutralKind::GrownFrog.id()))
        .map(|unit| unit.pos)
        .expect("setup: map must spawn a wild GrownFrog");

    // Move Dire Lich far away so Axe is the sole enemy within 600 radius of the GrownFrog camp.
    game.place(1, Vec2::from_ints(14_000, 14_000));
    // Place Axe directly at the frog's spot so the teleport snaps cleanly onto walkable ground
    // right beside the frog, then attack it at level 1 (so it stays alive to fight back).
    game.place(0, frog_pos);
    game.advance(1);
    let frog_id = game
        .view(0)
        .units
        .iter()
        .filter(|unit| unit.neutral_creep == Some(NeutralKind::GrownFrog.id()))
        .min_by_key(|unit| unit.pos.distance_squared(frog_pos))
        .expect("setup: Radiant sees wild GrownFrog")
        .id;

    // Attack the wild GrownFrog with lone Axe to rouse the camp, then hold position beside it.
    game.order(
        0,
        Order::Attack {
            target: Target::Unit(frog_id),
        },
    );

    let tendrils = NeutralAbility::TendrilsOfTheDeep.id();
    let mut cast_tendrils = false;
    let mut saw_frog_hit_axe = false;
    let axe_id = game.handle(0, 0);
    for _ in 0..SECOND * 4 {
        game.advance(1);
        for event in game.events(0) {
            if matches!(
                event,
                EventKind::AbilityCast { ability, .. } if *ability == tendrils
            ) {
                cast_tendrils = true;
            }
            if matches!(
                event,
                EventKind::Damaged { target, amount, .. } if *target == axe_id && *amount > 0
            ) {
                saw_frog_hit_axe = true;
            }
        }
        if cast_tendrils {
            break;
        }
    }
    assert!(
        saw_frog_hit_axe || cast_tendrils,
        "setup: wild GrownFrog camp must be roused and fighting lone Axe (axe_pos={:?}, frog_pos={:?})",
        game.hero(0).pos,
        frog_pos
    );
    assert!(
        !cast_tendrils,
        "Wild GrownFrog must require 3+ enemies within 600 radius to cast Tendrils of the Deep, but it cast against a lone hero"
    );
}

/// S11-18: Live enemy Fog-of-War views must not unmask a disguising illusion through `UnitView::activity`
/// diverging from the worn hero sheet's `move_speed`.
#[test]
fn live_enemy_view_activity_does_not_unmask_disguising_illusion() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::LICH)],
        false,
    );
    game.place(0, ARENA);
    game.place(1, Vec2::from_ints(8400, 5000));
    game.disarm(0);
    game.disarm(1);
    let manta = game.give(0, "item_manta");
    let phase = game.give(0, "item_phase_boots");

    game.use_item(0, manta, Target::None);
    game.advance(10);
    // Phase Boots speeds up only the real hero while illusions retain base movement speed.
    game.use_item(0, phase, Target::None);
    game.advance(2);

    let dire_axes: Vec<&UnitView> = game
        .view(1)
        .units
        .iter()
        .filter(|unit| unit.team == Team::Radiant && unit.hero == Some(HeroId::AXE))
        .collect();
    assert_eq!(
        dire_axes.len(),
        3,
        "setup: Dire must see real Axe plus both Manta illusions"
    );
    // All 3 bodies wear the hero's boosted move_speed via `wear_sheet`.
    assert!(
        dire_axes
            .windows(2)
            .all(|pair| pair[0].move_speed == pair[1].move_speed),
        "setup: wear_sheet must equalize displayed move_speed across all 3 Axe bodies"
    );

    let rates: Vec<(u32, ActivityFlags)> = dire_axes
        .iter()
        .map(|unit| (unit.activity.rate_bp, unit.activity.modifiers))
        .collect();
    assert!(
        rates.windows(2).all(|pair| pair[0] == pair[1]),
        "UnitView::activity must not diverge between real hero and disguising illusions (rates={rates:?}, move_speed={})",
        dire_axes[0].move_speed
    );
}
