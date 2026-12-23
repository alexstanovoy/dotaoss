//! Fixtures and helpers the game tests share.

use dotaoss_core::{MELEE_CREEP, Odds, Talent, facing_towards, kind_def, rules};

use crate::game::project::ProjectScratch;
use crate::game::{
    ActionPhase, ActionState, Command, Entity, Event, Health, Hit, ItemStack, LaneAi, Level,
    MatchConfig, Modifier, Seat, Stats, UnitOrder, World, plan_radius, wire_id,
};
use dotaoss_proto::{
    AbilityId, AbilitySlot, Attributes, DamageKind, EffectId, EventKind, Fixed, HeroId, ItemId,
    ItemSlot, MapId, Order, Pick, RejectReason, SlotId, TalentSlot, Target, Team, TickMode,
    UnitView, Vec2, WorldView,
};

pub(crate) fn stats() -> Stats {
    Stats {
        max_hp: Fixed::from_int(20),
        max_mana: Fixed::from_int(20),
        hp_regen: Fixed::ZERO,
        hp_regen_redirect: Fixed::ZERO,
        mana_regen: Fixed::ZERO,
        damage: 0,
        attack_range: Fixed::ZERO,
        chilling_touch_range: Fixed::ZERO,
        acquisition: Fixed::ZERO,
        attack_time: 1000,
        attack_speed: Fixed::from_int(100),
        attributes: Attributes::ZERO,
        primary: None,
        attack_point: 0,
        attack_backswing: 0,
        projectile_speed: None,
        armor: Fixed::ZERO,
        armor_subunits: 0,
        base_armor: Fixed::ZERO,
        min_armor: None,
        glacier_high_ground: false,
        magic_resist: dotaoss_core::MagicResist::NONE,
        immunity_magic_resist: dotaoss_core::MagicResist::NONE,
        status_resist_bp: 0,
        debuff_amp_pct: 0,
        physical_amp_bp: rules::NOMINAL_BP,
        magic_amp_bp: rules::NOMINAL_BP,
        pure_amp_bp: rules::NOMINAL_BP,
        illusion_spell_amp_bp: None,
        cooldown_rate_bp: rules::NOMINAL_BP,
        mana_cost_rate_bp: rules::NOMINAL_BP,
        mana_loss_rate_bp: rules::NOMINAL_BP,
        move_speed: Fixed::ZERO,
        speed_outside_cyclone: None,
        hasted: false,
        turn_rate: 0,
        damage_spread: 0,
        base_attack_damage: 0,
        shown_attack_damage: 0,
        base_attack_spread: 0,
        damage_to_creeps: 0,
        vision: Fixed::ZERO,
        true_sight: Fixed::ZERO,
        hides: false,
        hidden_body: false,
        true_sight_immune: false,
        pit_blind: false,
        neutral_ward_target: false,
        flies: false,
        flying_vision: false,
        unobstructed_movement: false,
        tree_walking: false,
        forced_move_immune: false,
        phased: false,
        out_of_world: false,
        banished_hull: false,
        disrupted: false,
        cyclone: false,
        invulnerable: false,
        song_sleep_only: false,
        target_reveal: crate::game::Visibility::NONE,
        target_detected: crate::game::Visibility::NONE,
        spell_immune: false,
        aoe_bonus: 0,
        aoe_bonus_fraction: Fixed::ZERO,
        aoe_pct: 0,
        bonus_gpm: 0,
        bonus_potency_pct: 0,
        attack_magic_damage: 0,
        enemy_knockback_resist_bp: 0,
        all_knockback_resist_bp: 0,
        cast_range_bonus: 0,
        ethereal: false,
        hit_count: None,
        glyph: false,
        vision_grant: None,
        evasion: Odds::NEVER,
        blind: Odds::NEVER,
        lifesteal_pct: 0,
        attack_heal: 0,
        roll_count: 1,
        spell_lifesteal_pct: 0,
        spell_amp_pct: 0,
        spell_amp_bonus_bp: 0,
        spell_amp_debuff_bp: 0,
        cast_speed_pct: 0,
        cast_time_reduction_pct: 0,
        damage_block: None,
        damage_blocks: [None; dotaoss_core::MAX_DAMAGE_BLOCKS],
        magic_taken_pct: 0,
        spell_amp_taken_pct: 0,
        damage_return_pct: 0,
        true_strike_taken: false,
        attack_proc_hero_magic: 0,
        attack_proc_creep_magic: 0,
        temp_mana_granted: false,
        overflow_mana: Fixed::ZERO,
        shift_hp_bonus: 0,
        astral_mana_delta: 0,
        damage_taken_bp: rules::NOMINAL_BP,
        restoration: crate::game::Restoration::WHOLE,
        heal_restoration: crate::game::Restoration::WHOLE,
        outgoing_heal_bp: rules::NOMINAL_BP,
        outgoing_ally_heal_amp_bp: 0,
        counts_as_melee: true,
        illusion_attack_taken_bp: rules::NOMINAL_BP,
        slow_resist_bp: 0,
        accuracy: Odds::NEVER,
    }
}

pub(crate) fn health(hp: i32) -> Health {
    Health {
        hp: Fixed::from_int(hp),
    }
}

pub(crate) fn config() -> MatchConfig {
    config_on(MapId(1))
}

/// [`config`] on another map with its default rules. Select both together: changing
/// only `map` retains the previous map's rules after their split in 2f459989.
pub(crate) fn config_on(map: MapId) -> MatchConfig {
    config_with_rules(map, dotaoss_proto::RulePreset::Default)
}

/// [`config`] on another map and rule preset.
pub(crate) fn config_with_rules(map: MapId, preset: dotaoss_proto::RulePreset) -> MatchConfig {
    MatchConfig {
        starting_gold_lost: Vec::new(),
        economy_events: Vec::new(),
        match_id: 7,
        stream: 7,
        master_key: [3; 32],
        picks: vec![Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::SHADOW_FIEND,
        }],
        map,
        rules: dotaoss_core::rules_for(map, preset),
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 30,
        cheats: false,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        catalogue: dotaoss_core::Catalogue::FULL,
    }
}

/// Sets one of a hero's ability slots to a level.
pub(crate) fn set_level(world: &mut World, hero: Entity, slot: usize, level: u8) {
    world.abilities.get_mut(hero).expect("a kit").slots[slot].level = level;
}

/// Steps a world `ticks` times.
pub(crate) fn run(world: &mut World, ticks: u32) {
    for _ in 0..ticks {
        world.step();
    }
}

/// A match on [`config`] and its one hero, before any tick.
pub(crate) fn match_hero() -> (World, Entity) {
    let world = World::for_match(&config(), config().rng());
    let hero = world.seats[0].unit.expect("stood up");
    (world, hero)
}

/// Shadow Fiend against Shadow Fiend: Radiant in seat 0, Dire in seat 1.
pub(crate) fn fiend_against_fiend() -> Vec<Pick> {
    picks(&[Team::Radiant, Team::Dire])
}

/// A Radiant hero of the plain kind for seat 0, unseated.
pub(crate) fn hero_at(world: &mut World, at: Vec2) -> Entity {
    world.spawn_hero(Team::Radiant, at, SlotId::of::<0>(), HeroId::SHADOW_FIEND)
}

/// A Radiant hero of one kind sat in a fresh seat 0 with no gold.
pub(crate) fn seated_hero(world: &mut World, at: Vec2, hero: HeroId) -> Entity {
    let unit = world.spawn_hero(Team::Radiant, at, SlotId::of::<0>(), hero);
    let mut seat = Seat::new(
        SlotId::of::<0>(),
        Team::Radiant,
        hero,
        0,
        rules::STASH_SLOTS,
    );
    seat.unit = Some(unit);
    world.seats.push(seat);
    unit
}

/// A hero of the plain kind sat in a fresh seat of a side with no gold.
pub(crate) fn seat_hero(world: &mut World, slot: u8, team: Team, at: Vec2) -> Entity {
    let slot = SlotId::new(slot).expect("test seat slot fits");
    let hero = world.spawn_hero(team, at, slot, HeroId::SHADOW_FIEND);
    let mut seat = Seat::new(slot, team, HeroId::SHADOW_FIEND, 0, rules::STASH_SLOTS);
    seat.unit = Some(hero);
    world.seats.push(seat);
    hero
}

/// What the death the events tell of paid its killer.
pub(crate) fn paid(events: &[Event]) -> Option<i32> {
    events.iter().find_map(|event| match event.kind() {
        EventKind::Died { bounty, .. } => bounty,
        _ => None,
    })
}

/// A unit as a side's view shows it, or the full view for `None`.
pub(crate) fn shown(world: &World, side: Option<Team>, unit: Entity) -> UnitView {
    let view = side.map_or_else(|| world.view_full(), |team| world.view(team));
    view.units
        .into_iter()
        .find(|shown| shown.id == wire_id(unit))
        .expect("in the view")
}

/// What a replay shows `team` of `world` as it stands: the fogless snapshot and the side facts
/// the recording keeps beside it, projected with the handles the world's own views carry.
pub(crate) fn replay_view(world: &World, team: Team) -> WorldView {
    let raw = world.view_full();
    let facts = world.side_facts(&raw, &mut ProjectScratch::default());
    dotaoss_core::projection::project_view_for_team(&raw, team, Some(&facts))
}

/// Who an entity is mid-swing at, if it is mid-swing at all.
pub(crate) fn swinging(world: &World, entity: Entity) -> Option<Entity> {
    match world.action.get(entity).map(|action| action.state) {
        Some(ActionState::Attack {
            target,
            phase: ActionPhase::Before { .. },
        }) => Some(target),
        _ => None,
    }
}

/// A creep of a side with a mind of its own.
pub(crate) fn thinking_creep_of(world: &mut World, team: Team, at: Vec2) -> Entity {
    let creep = world.spawn_unit(&MELEE_CREEP, team, at);
    world.lane_ai.insert(
        creep,
        LaneAi {
            last_seen: None,
            keep_until: 0,
            roused_by: None,
            roused_at_own: false,
            first_wave: false,
            aggro_unlocked: false,
        },
    );
    creep
}

/// Seat 0 gives its hero an order, and the world advances one tick.
pub(crate) fn seat_order(world: &mut World, order: Order) -> Vec<Event> {
    world.advance_trusted(&[Command::unit(
        SlotId::of::<0>(),
        None,
        order,
        dotaoss_proto::QueueMode::Now,
        0,
    )])
}

/// Seat 0 gives a seat-level order, and the world advances one tick.
pub(crate) fn seat_seat_order(world: &mut World, order: dotaoss_proto::SeatOrder) -> Vec<Event> {
    world.advance_trusted(&[Command::seat(SlotId::of::<0>(), order, 0)])
}

/// Seat 0 executes a cheat, and the world advances one tick.
#[allow(dead_code)]
pub(crate) fn seat_cheat(world: &mut World, cheat: dotaoss_proto::Cheat) -> Vec<Event> {
    world.advance_trusted(&[Command::cheat(SlotId::of::<0>(), None, cheat, 0)])
}

/// Seat 0 casts one of its hero's slots, and the world advances one tick.
pub(crate) fn cast(world: &mut World, slot: u8, target: Target) -> Vec<Event> {
    let slot = button_of_book_slot(world, 0, slot);
    seat_order(world, Order::Cast { slot, target })
}

/// A spot with nothing standing within 800 units, and hero-sized room from
/// 100 west to 700 east of it, 200 either side.
pub(crate) fn an_empty_spot(world: &World) -> Vec2 {
    for row in 0..16 {
        for step in 0..60 {
            let at = Vec2::from_ints(5600 + step * 100, 6000 + row * 200);
            let clear = world.entities.iter().all(|entity| {
                !world
                    .transform
                    .get(entity)
                    .is_some_and(|t| t.pos.within(at, Fixed::from_int(800)))
            });
            let room = plan_radius(rules::units(rules::HERO_COLLISION));
            let open = (-2..=14).all(|dx: i32| {
                (-2..=2).all(|dy: i32| {
                    world
                        .clearance
                        .point_clear(at + Vec2::from_ints(dx * 50, dy * 100), room)
                })
            });
            if clear && open {
                return at;
            }
        }
    }
    panic!("the map has room somewhere")
}

/// Puts an effect with no source on a unit for `ticks` ticks.
pub(crate) fn put_on(
    world: &mut World,
    entity: Entity,
    kind: impl Into<dotaoss_core::DeltaModifier>,
    ticks: u32,
) {
    world.put_modifier(
        entity,
        Modifier::from_delta(kind.into(), None, None, Some(ticks)),
    );
}

/// Lays one item in a hero's first slot.
pub(crate) fn hand_item(world: &mut World, hero: Entity, item: ItemId, charges: u8) {
    let owner = world.owner.get(hero).copied().unwrap_or(SlotId::of::<0>());
    let mut stack = fresh_stack(item, charges);
    stack.owner = owner;
    if let Some(bag) = world.inventory.get_mut(hero) {
        bag.slots[0] = Some(stack);
    }
}

/// An untouched stack of one item for seat 0.
pub(crate) fn fresh_stack(item: ItemId, charges: u8) -> ItemStack {
    ItemStack {
        touched: false,
        life: 0,
        ..ItemStack::granted(item, SlotId::of::<0>(), 0, charges)
    }
}

pub(crate) fn slot_of(world: &World, hero: Entity, at: usize) -> Option<ItemStack> {
    world.inventory.get(hero).and_then(|bag| bag.slots[at])
}

/// The standing structure at a spot, however it is guarded.
pub(crate) fn structure_at(world: &World, pos: Vec2) -> Entity {
    world
        .entities
        .iter()
        .find(|e| {
            world.transform.get(*e).is_some_and(|t| t.pos == pos)
                && world
                    .kind
                    .get(*e)
                    .copied()
                    .is_some_and(|kind| kind_def(kind).structure)
        })
        .expect("a structure stands there")
}

/// Whether the structure at a spot may be struck.
pub(crate) fn open_at(world: &World, pos: Vec2) -> bool {
    let it = structure_at(world, pos);
    !world.stats.get(it).expect("settled").invulnerable
}

/// Takes a structure at a spot down the way a fight would.
pub(crate) fn fell_at(world: &mut World, pos: Vec2) {
    let it = structure_at(world, pos);
    let mut events = Vec::new();
    world.bury(vec![(it, None)], &mut events);
    world.step();
}

/// Magic damage told of on one unit.
pub(crate) fn burns_on(events: &[Event], unit: Entity) -> Vec<i32> {
    blows_on(events, unit, DamageKind::Magical)
}

/// What each blow of `dealt` damage in `events` took from `unit`.
pub(crate) fn blows_on(events: &[Event], unit: Entity, dealt: DamageKind) -> Vec<i32> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                target,
                amount,
                kind,
                ..
            } if target == wire_id(unit) && kind == dealt => Some(amount),
            _ => None,
        })
        .collect()
}

/// Shadow Fiend picks for `teams`, numbered `SlotId(0..teams.len())`.
pub(crate) fn picks(teams: &[Team]) -> Vec<Pick> {
    teams
        .iter()
        .enumerate()
        .map(|(slot, &team)| Pick {
            slot: SlotId::new(slot as u8).expect("test pick slot fits"),
            team,
            hero: HeroId::SHADOW_FIEND,
        })
        .collect()
}

/// Shared `N`-seat [`crate::local::LocalMatch`] test driver tracking snapshots, events,
/// rejections, match end, and optional wire recordings.
pub(crate) struct LocalDriver<const N: usize> {
    pub(crate) local: crate::local::LocalMatch,
    pub(crate) seq: u32,
    pub(crate) views: [dotaoss_proto::WorldView; N],
    pub(crate) events: [Vec<EventKind>; N],
    pub(crate) rejected: [Vec<RejectReason>; N],
    pub(crate) wire: [Vec<u8>; N],
    pub(crate) record_wire: bool,
    pub(crate) over: Option<Team>,
}

impl<const N: usize> LocalDriver<N> {
    pub(crate) fn new(cfg: &MatchConfig, recorded: bool, record_wire: bool) -> Self {
        let delays = [crate::game::OrderDelay::NONE; N];
        let (local, opening) = if recorded {
            crate::local::LocalMatch::new_recorded(cfg, &delays)
        } else {
            crate::local::LocalMatch::new(cfg, &delays)
        }
        .expect("a match");
        let mut driver = Self {
            local,
            seq: 0,
            views: std::array::from_fn(|_| dotaoss_proto::WorldView::default()),
            events: std::array::from_fn(|_| Vec::new()),
            rejected: std::array::from_fn(|_| Vec::new()),
            wire: std::array::from_fn(|_| Vec::new()),
            record_wire,
            over: None,
        };
        driver.take(opening);
        driver
    }

    pub(crate) fn take(&mut self, streams: Vec<Vec<dotaoss_proto::ServerMsg>>) {
        for (seat, stream) in streams.into_iter().enumerate() {
            self.events[seat].clear();
            self.rejected[seat].clear();
            for msg in stream {
                if self.record_wire {
                    self.wire[seat]
                        .extend(dotaoss_proto::encode_frame_to_vec(&msg).expect("a frame"));
                }
                match msg {
                    dotaoss_proto::ServerMsg::Tick(record) => {
                        self.views[seat] = record.view;
                        self.events[seat].extend(record.events);
                    }
                    dotaoss_proto::ServerMsg::OrderRejected { reason, .. } => {
                        self.rejected[seat].push(reason)
                    }
                    dotaoss_proto::ServerMsg::MatchOver { winner, .. } => self.over = Some(winner),
                    _ => {}
                }
            }
        }
    }

    pub(crate) fn step_naming(&mut self, orders: [&[(Option<dotaoss_proto::EntityId>, Order)]; N]) {
        let seen = dotaoss_proto::Tick::new(self.local.tick());
        let out: [Vec<dotaoss_proto::OutgoingOrder>; N] = std::array::from_fn(|seat| {
            orders[seat]
                .iter()
                .map(|(unit, order)| {
                    self.seq += 1;
                    dotaoss_proto::OutgoingOrder::unit(
                        self.seq,
                        *unit,
                        *order,
                        seen,
                        dotaoss_proto::QueueMode::Now,
                    )
                })
                .collect()
        });
        let slices: [&[dotaoss_proto::OutgoingOrder]; N] =
            std::array::from_fn(|seat| out[seat].as_slice());
        let streams = self.local.step(&slices).expect("a step");
        self.take(streams);
    }

    pub(crate) fn step_recorded(&mut self, orders: [&[dotaoss_proto::RecordedOrder]; N]) {
        let seen = dotaoss_proto::Tick::new(self.local.tick());
        let out: [Vec<dotaoss_proto::OutgoingOrder>; N] = std::array::from_fn(|seat| {
            orders[seat]
                .iter()
                .map(|order| {
                    self.seq += 1;
                    dotaoss_proto::OutgoingOrder {
                        seq: self.seq,
                        seen,
                        order: order.clone(),
                    }
                })
                .collect()
        });
        let slices: [&[dotaoss_proto::OutgoingOrder]; N] =
            std::array::from_fn(|seat| out[seat].as_slice());
        let streams = self.local.step(&slices).expect("a step");
        self.take(streams);
    }

    pub(crate) fn give(
        &mut self,
        seat: usize,
        unit: Option<dotaoss_proto::EntityId>,
        order: Order,
    ) {
        let given = [(unit, order)];
        let mut orders: [&[(Option<dotaoss_proto::EntityId>, Order)]; N] = [&[]; N];
        orders[seat] = &given;
        self.step_naming(orders);
    }

    pub(crate) fn give_cheat(
        &mut self,
        seat: usize,
        unit: Option<dotaoss_proto::EntityId>,
        cheat: dotaoss_proto::Cheat,
    ) {
        let given = [dotaoss_proto::RecordedOrder::Cheat {
            unit,
            cheat: Box::new(cheat),
        }];
        let mut orders: [&[dotaoss_proto::RecordedOrder]; N] = [&[]; N];
        orders[seat] = &given;
        self.step_recorded(orders);
    }

    pub(crate) fn run(&mut self, ticks: u32) {
        for _ in 0..ticks {
            self.step_naming([&[]; N]);
        }
    }

    pub(crate) fn view(&self, seat: usize) -> &dotaoss_proto::WorldView {
        &self.views[seat]
    }
}

/// Minimal internal white-box arena fixture for `dotaoss_server --lib` unit tests.
pub(crate) struct HeroTestFixture {
    pub world: World,
    pub hero: Entity,
    pub foe: Entity,
    pub mid: Vec2,
}

impl HeroTestFixture {
    pub fn draft(hero_id: HeroId, basics: [AbilityId; 3], ultimate: AbilityId) -> Self {
        use dotaoss_proto::{AbilityId as Ab, DraftedKit};
        let config = super::ability_draft::ad_match_config(
            vec![
                Pick {
                    slot: SlotId::of::<0>(),
                    team: Team::Radiant,
                    hero: hero_id,
                },
                Pick {
                    slot: SlotId::of::<1>(),
                    team: Team::Dire,
                    hero: HeroId::LION,
                },
            ],
            true,
        );
        let kits = [
            DraftedKit::from_picks(SlotId::of::<0>(), basics, ultimate),
            DraftedKit::from_picks(
                SlotId::of::<1>(),
                [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
                Ab::FINGER_OF_DEATH,
            ),
        ];
        let mut world = World::new_ability_draft(&config, &kits).expect("draft match");
        let hero = world.seats[0].unit.expect("drafting hero");
        let foe = world.seats[1].unit.expect("opponent");
        let mid = Vec2::from_ints(9000, 9000);
        world.transform.get_mut(hero).expect("hero transform").pos = mid;
        world.transform.get_mut(foe).expect("foe transform").pos = mid + Vec2::from_ints(900, 0);
        world.set_order(hero, UnitOrder::Stand);
        world.set_order(foe, UnitOrder::Stand);
        world.all_vision = true;
        face_each_other(&mut world, hero, foe);
        world.init_one_man_army();
        world.refresh_stats();
        world.refresh_sight();
        Self {
            world,
            hero,
            foe,
            mid,
        }
    }

    pub fn draft_slot(&self, id: AbilityId) -> u8 {
        self.world
            .view(Team::Radiant)
            .unit(wire_id(self.hero))
            .expect("own unit")
            .abilities
            .iter()
            .position(|ability| ability.id == id)
            .expect("visible ability") as u8
    }

    pub fn draft_order(&mut self, order: Order) {
        self.world.advance_checked(&[Command::unit(
            SlotId::of::<0>(),
            None,
            order,
            dotaoss_proto::QueueMode::Now,
            0,
        )]);
        assert!(
            self.world.refused.is_empty(),
            "{order:?}: {:?}",
            self.world.refused
        );
    }

    pub fn drafted(basics: [AbilityId; 3], ultimate: AbilityId) -> Self {
        Self::draft(HeroId::AXE, basics, ultimate)
    }

    pub fn projected_slot(&self, id: AbilityId) -> AbilitySlot {
        projected_slot(&self.world, self.hero, id)
    }

    #[track_caller]
    pub fn cast_hero_projected(&mut self, id: AbilityId, target: Target) {
        let slot = self.projected_slot(id);
        self.draft_order(Order::Cast { slot, target });
    }

    pub fn new(hero_id: HeroId, enemy_offset: i32) -> Self {
        let mut world = World::new();
        world.all_vision = true;
        let mid = Vec2::from_ints(9000, 9000);
        let hero = spawn_seated(&mut world, 0, Team::Radiant, hero_id, mid);
        let foe = spawn_seated(
            &mut world,
            1,
            Team::Dire,
            HeroId::PUDGE,
            mid + Vec2::from_ints(enemy_offset, 0),
        );
        face_each_other(&mut world, hero, foe);
        world.init_one_man_army();
        world.refresh_stats();
        world.refresh_sight();
        Self {
            world,
            hero,
            foe,
            mid,
        }
    }

    pub fn spawn_seated(
        &mut self,
        slot: u8,
        team: Team,
        hero: HeroId,
        offset: (i32, i32),
    ) -> Entity {
        let unit = spawn_seated(
            &mut self.world,
            slot,
            team,
            hero,
            self.mid + Vec2::from_ints(offset.0, offset.1),
        );
        self.world.refresh_stats();
        unit
    }

    pub fn set_level_and_skills(
        &mut self,
        entity: Entity,
        hero_level: u8,
        skills: impl AsRef<[u8]>,
    ) {
        set_level_and_skills(&mut self.world, entity, hero_level, skills.as_ref());
    }

    pub fn order(&mut self, slot: u8, order: Order) {
        order_for(&mut self.world, slot, order);
    }

    pub fn cheat(&mut self, slot: u8, cheat: dotaoss_proto::Cheat) {
        cheat_for(&mut self.world, slot, cheat);
    }

    pub fn cast(&mut self, slot: u8, ability: u8, target: Target) {
        cast_for(&mut self.world, slot, ability, target);
    }

    pub fn use_item(&mut self, player_slot: u8, item_slot: u8, target: Target) {
        let user = self
            .world
            .seats
            .get(usize::from(player_slot))
            .and_then(|seat| seat.unit);
        let spot = match target {
            Target::Pos(spot) => Some(spot),
            Target::Unit(id) => self.world.of_wire(id).and_then(|unit| self.world.pos(unit)),
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => None,
        };
        if let (Some(user), Some(spot)) = (user, spot)
            && self.world.pos(user).is_some_and(|at| at != spot)
        {
            face_toward(&mut self.world, user, spot);
        }
        self.order(
            player_slot,
            Order::Use {
                slot: ItemSlot::new(item_slot).expect("item slot fits"),
                target,
            },
        );
    }

    pub fn step(&mut self, ticks: u32) {
        step_ticks(&mut self.world, ticks);
    }

    pub fn hp(&self, entity: Entity) -> Fixed {
        self.world.health.get(entity).expect("hp").hp
    }

    pub fn pos(&self, entity: Entity) -> Vec2 {
        self.world.pos(entity).expect("pos")
    }

    pub fn has_modifier(&self, entity: Entity, pred: impl Fn(&Modifier) -> bool) -> bool {
        self.world
            .modifiers
            .get(entity)
            .is_some_and(|m| m.active().any(pred))
    }

    pub fn has_effect(&self, entity: Entity, effect: EffectId) -> bool {
        self.world
            .modifiers
            .get(entity)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == effect))
    }
}

pub(crate) fn projected_slot(world: &World, unit: Entity, id: AbilityId) -> AbilitySlot {
    let view = world.view_full();
    let unit = view
        .units
        .iter()
        .find(|view| view.id == wire_id(unit))
        .unwrap();
    let index = unit
        .abilities
        .iter()
        .position(|ability| ability.id == id)
        .unwrap_or_else(|| panic!("ability {id:?} missing from projection"));
    AbilitySlot::new(index as u8).expect("projected ability slot fits")
}

pub(crate) fn face_toward(world: &mut World, unit: Entity, toward: Vec2) {
    let at = world.pos(unit).expect("the unit stands");
    world
        .transform
        .get_mut(unit)
        .expect("the unit stands")
        .facing = facing_towards(at, toward);
}

fn face_each_other(world: &mut World, one: Entity, other: Entity) {
    let (one_at, other_at) = (
        world.pos(one).expect("one stands"),
        world.pos(other).expect("the other stands"),
    );
    face_toward(world, one, other_at);
    face_toward(world, other, one_at);
}

pub(crate) fn spawn_seated(
    world: &mut World,
    slot: u8,
    team: Team,
    hero: HeroId,
    at: Vec2,
) -> Entity {
    let slot = SlotId::new(slot).expect("test seat slot fits");
    let unit = world.spawn_hero(team, at, slot, hero);
    let mut seat = Seat::new(slot, team, hero, 0, rules::STASH_SLOTS);
    seat.unit = Some(unit);
    world.seats.push(seat);
    unit
}

pub(crate) fn order_for(world: &mut World, slot: u8, order: Order) {
    let slot = SlotId::new(slot).expect("test seat slot fits");
    world.advance_trusted(&[Command::unit(
        slot,
        None,
        order,
        dotaoss_proto::QueueMode::Now,
        0,
    )]);
    assert!(
        world.refused.is_empty(),
        "order {order:?} refused: {:?}",
        world.refused
    );
}

pub(crate) fn cheat_for(world: &mut World, slot: u8, cheat: dotaoss_proto::Cheat) {
    let slot = SlotId::new(slot).expect("test seat slot fits");
    world.advance_trusted(&[Command::cheat(slot, None, cheat, 0)]);
    assert!(
        world.refused.is_empty(),
        "cheat {cheat:?} refused: {:?}",
        world.refused
    );
}

fn button_of_book_slot(world: &World, seat: u8, book_slot: u8) -> AbilitySlot {
    let order = crate::game::ResolvedOrder::Cast {
        slot: crate::game::BookSlot::new(book_slot),
        target: Target::None,
    };
    let seat_slot = SlotId::new(seat).expect("test seat slot fits");
    let unit = world
        .seats
        .iter()
        .find(|held| held.slot == seat_slot)
        .and_then(|held| held.unit);
    match unit.and_then(|unit| world.map_resolved_ability_order(unit, order, false)) {
        Some(crate::game::ResolvedOrder::Cast { slot, .. }) => {
            slot.as_hud().expect("mapped HUD slot fits AbilitySlot")
        }
        _ => AbilitySlot::new(book_slot).expect("ability slot fits"),
    }
}

pub(crate) fn cast_for(world: &mut World, slot: u8, ability: u8, target: Target) {
    let caster = world
        .seats
        .get(usize::from(slot))
        .and_then(|seat| seat.unit);
    let spot = match target {
        Target::Pos(spot) => Some(spot),
        Target::Unit(id) => world.of_wire(id).and_then(|unit| world.pos(unit)),
        Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => None,
    };
    if let (Some(caster), Some(spot)) = (caster, spot)
        && world.pos(caster).is_some_and(|at| at != spot)
    {
        face_toward(world, caster, spot);
    }
    order_for(
        world,
        slot,
        Order::Cast {
            slot: button_of_book_slot(world, slot, ability),
            target,
        },
    );
}

pub(crate) fn stats_of(world: &World, entity: Entity) -> Stats {
    *world.stats.get(entity).expect("stats")
}

pub(crate) fn give_item(world: &mut World, unit: Entity, owner: SlotId, item: ItemId) {
    let stack = ItemStack::bought(item, owner, world.tick).expect("valid item");
    let bag = world.inventory.get_mut(unit).expect("inventory");
    let slot = bag
        .slots
        .iter_mut()
        .take(rules::INVENTORY_SLOTS)
        .find(|s| s.is_none())
        .expect("bag space");
    *slot = Some(stack);
    world.refresh_stats();
}

pub(crate) fn set_level_and_skills(
    world: &mut World,
    hero: Entity,
    hero_level: u8,
    skills: impl AsRef<[u8]>,
) {
    world.level.insert(hero, Level(hero_level));
    if let Some(seat) = world.seats.iter_mut().find(|s| s.unit == Some(hero)) {
        seat.level = hero_level;
    }
    if let Some(book) = world.abilities.get_mut(hero) {
        for (i, &lvl) in skills.as_ref().iter().enumerate() {
            if let Some(slot) = book.slots.get_mut(i)
                && dotaoss_core::ability_def(slot.id)
                    .is_none_or(|def| !def.granted_by_scepter && !def.granted_by_shard)
            {
                slot.level = lvl;
            }
        }
    }
    world.refresh_stats();
    if let Some(stats) = world.stats.get(hero).copied() {
        if let Some(hp) = world.health.get_mut(hero) {
            hp.hp = stats.max_hp;
        }
        if let Some(mp) = world.mana.get_mut(hero) {
            mp.mana = stats.max_mana;
        }
    }
}

pub(crate) fn grant_talent(world: &mut World, hero: Entity, talent: Talent) {
    let book = world.abilities.get_mut(hero).expect("book");
    let tree = book.tree.expect("talent tree");
    let idx = tree
        .iter()
        .position(|&t| t == talent)
        .expect("talent in hero tree");
    book.talents = book
        .talents
        .with(TalentSlot::new(idx as u8).expect("talent slot fits"))
        .expect("valid talent slot");
    world.refresh_stats();
}

pub(crate) fn grant_scepter(world: &mut World, hero: Entity) {
    world.grant_upgrade_on(hero, dotaoss_core::HeroUpgrade::Scepter);
    world.refresh_stats();
}

pub(crate) fn grant_shard(world: &mut World, hero: Entity) {
    world.grant_upgrade_on(hero, dotaoss_core::HeroUpgrade::Shard);
    world.refresh_stats();
}

pub(crate) fn step_ticks(world: &mut World, ticks: u32) {
    for _ in 0..ticks {
        world.advance_trusted(&[]);
    }
}

pub(crate) fn spawn_creep(world: &mut World, team: Team, pos: Vec2) -> Entity {
    let creep = world.spawn_unit(&MELEE_CREEP, team, pos);
    world.refresh_stats();
    creep
}

pub(crate) fn push_attack_hit(world: &mut World, attacker: Entity, target: Entity, amount: i32) {
    let mut hit = Hit::spell_damage(Some(attacker), None, target, amount, DamageKind::Physical)
        .at_share(rules::NOMINAL_BP);
    hit.attack = true;
    hit.spell = false;
    world.hits.push_back(hit);
    world.step();
}

pub(crate) fn full_mana(world: &mut World, entity: Entity) {
    let max = world.stats.get(entity).expect("stats").max_mana;
    if let Some(mp) = world.mana.get_mut(entity) {
        mp.mana = max;
    }
}

pub(crate) fn give_item_key(world: &mut World, hero: Entity, slot: usize, key: &str) -> ItemId {
    let item = dotaoss_core::item_by_key(key).unwrap_or_else(|| panic!("missing item {key}"));
    let owner = world
        .seats
        .iter()
        .find(|s| s.unit == Some(hero))
        .map_or(SlotId::of::<0>(), |s| s.slot);
    let stack = ItemStack::bought(item, owner, world.tick)
        .unwrap_or_else(|| ItemStack::granted(item, owner, world.tick, 0));
    world.inventory.get_mut(hero).expect("bag").slots[slot] = Some(stack);
    world.refresh_stats();
    item
}

pub(crate) fn give_item_slot(world: &mut World, hero: Entity, item: ItemId) -> usize {
    let slot_id = world.owner.get(hero).copied().unwrap_or(SlotId::of::<0>());
    let def = dotaoss_core::item_def(item).expect("item registered");
    let stack = ItemStack::granted(item, slot_id, world.tick, def.charges);
    let bag = world.inventory.get_mut(hero).expect("hero has inventory");
    let at = bag
        .slots
        .iter()
        .take(rules::INVENTORY_SLOTS)
        .position(|s| s.is_none())
        .expect("free inventory slot");
    bag.slots[at] = Some(stack);
    world.settle();
    at
}
