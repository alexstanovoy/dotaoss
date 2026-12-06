//! Gameplay and contract regressions against Dota 7.42a build 6997.

mod common;

use std::time::Duration;

use bota_core::{DOTA_ID, ROSHAN_DAY_PIT, item_by_key};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    ItemSlot, ModifierSpec, ObjectiveKind, ObjectiveSet, Order, OutgoingOrder, RejectReason,
    ReplayRecord, ServerMsg, SlotId, StatusFlags, TalentSlot, Target, Team, UnitKind, UnitView,
    Vec2, WorldView,
};
use bota_replay::{project::TeamProjector, reader::ReplayPlayer, writer::ReplayWriter};
use bota_server::{game::OrderDelay, local::LocalMatch};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

fn has_status(unit: &UnitView, flag: u32) -> bool {
    unit.statuses.bits & flag != 0
}

fn has_effect(unit: &UnitView, effect: EffectId) -> bool {
    unit.effects.iter().any(|held| held.id == effect)
}

fn item_id(key: &str) -> ItemId {
    item_by_key(key).unwrap_or_else(|| panic!("fixture: unknown item key {key}"))
}

struct Match {
    game: LocalMatch,
    views: Vec<WorldView>,
    events: Vec<Vec<EventKind>>,
}

impl Match {
    fn new(picks: &[(Team, HeroId)], seed: u8) -> Self {
        Self::start(picks, seed, |_| {}, LocalMatch::new)
    }

    fn start(
        picks: &[(Team, HeroId)],
        seed: u8,
        configure: impl FnOnce(&mut bota_server::game::MatchConfig),
        start: impl FnOnce(
            &bota_server::game::MatchConfig,
            &[OrderDelay],
        )
            -> Result<(LocalMatch, Vec<Vec<ServerMsg>>), bota_server::local::LocalError>,
    ) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
            pick.hero = hero;
        }
        config.master_key = [seed; 32];
        config.immortal_heroes = false;
        configure(&mut config);
        let (game, streams) =
            start(&config, &vec![OrderDelay::NONE; picks.len()]).expect("fixture: match starts");
        let mut fixture = Self {
            game,
            views: vec![WorldView::default(); picks.len()],
            events: vec![Vec::new(); picks.len()],
        };
        fixture.record(streams);
        fixture.cheat(0, Cheat::CreepSpawning { on: false });
        fixture
    }

    fn record(&mut self, streams: Vec<Vec<ServerMsg>>) {
        for (seat, stream) in streams.into_iter().enumerate() {
            for message in stream {
                match message {
                    ServerMsg::Snapshot { view } => self.views[seat] = view,
                    ServerMsg::Events { events, .. } => self.events[seat].extend(events),
                    ServerMsg::OrderRejected { reason, .. } => {
                        panic!("fixture: seat {seat} order rejected with {reason:?}");
                    }
                    _ => {}
                }
            }
        }
    }

    fn try_issue(
        &mut self,
        seat: usize,
        unit: Option<EntityId>,
        order: Order,
    ) -> Option<RejectReason> {
        let tick = self.game.tick();
        let outgoing = OutgoingOrder {
            seq: tick,
            seen: tick,
            unit,
            order,
            queue: false,
        };
        let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        orders[seat] = std::slice::from_ref(&outgoing);
        let streams = self.game.step(&orders).expect("fixture: order steps match");
        let mut rejected = None;
        for (idx, stream) in streams.into_iter().enumerate() {
            for message in stream {
                match message {
                    ServerMsg::Snapshot { view } => self.views[idx] = view,
                    ServerMsg::Events { events, .. } => self.events[idx].extend(events),
                    ServerMsg::OrderRejected { reason, .. } if idx == seat => {
                        rejected = Some(reason);
                    }
                    ServerMsg::OrderRejected { reason, .. } => {
                        panic!("fixture: unexpected seat {idx} rejection {reason:?}");
                    }
                    _ => {}
                }
            }
        }
        rejected
    }

    fn issue(&mut self, seat: usize, unit: Option<EntityId>, order: Order) {
        let refusal = self.try_issue(seat, unit, order);
        assert_eq!(
            refusal, None,
            "fixture rejected {order:?} from seat {seat}, unit {unit:?}"
        );
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.issue(seat, None, Order::Cheat { cheat });
    }

    fn place(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
        self.issue(
            seat,
            None,
            Order::Move {
                target: Target::None,
            },
        );
    }

    fn advance(&mut self, ticks: u32) {
        let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        for _ in 0..ticks {
            let streams = self.game.step(&orders).expect("fixture: idle step");
            self.record(streams);
        }
    }

    fn until(&mut self, ticks: u32, ready: impl Fn(&Self) -> bool) {
        for _ in 0..ticks {
            if ready(self) {
                return;
            }
            self.advance(1);
        }
        assert!(
            ready(self),
            "fixture: condition did not occur within {ticks} ticks"
        );
    }

    fn hero_as_seen_by(&self, viewer: usize, owner: usize) -> Option<&UnitView> {
        let owner = SlotId(u8::try_from(owner).expect("fixture: seat slot"));
        self.views[viewer].units.iter().find(|unit| {
            unit.kind == UnitKind::Hero && unit.owner == Some(owner) && !unit.is_illusion
        })
    }

    fn hero(&self, seat: usize) -> &UnitView {
        self.hero_as_seen_by(seat, seat)
            .expect("fixture: own hero in view")
    }

    fn ability_slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let slot = self
            .hero(seat)
            .abilities
            .iter()
            .position(|known| known.id == ability)
            .unwrap_or_else(|| panic!("fixture: seat {seat} has no {ability:?}"));
        AbilitySlot(u8::try_from(slot).expect("fixture: ability slot"))
    }

    fn learn(&mut self, seat: usize, ability: AbilityId) {
        self.cheat(
            seat,
            Cheat::LearnAbility {
                slot: self.ability_slot(seat, ability).0,
            },
        );
    }

    fn learn_to(&mut self, seat: usize, ability: AbilityId, times: u8) {
        for _ in 0..times {
            self.learn(seat, ability);
        }
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        self.issue(
            seat,
            None,
            Order::Cast {
                slot: self.ability_slot(seat, ability),
                target,
            },
        );
    }

    fn give(&mut self, seat: usize, item: ItemId) {
        self.cheat(seat, Cheat::Item { item });
    }

    fn item_slot(&self, seat: usize, item: ItemId) -> ItemSlot {
        let slot = self
            .hero(seat)
            .items
            .iter()
            .position(|held| held.as_ref().is_some_and(|entry| entry.id == item))
            .unwrap_or_else(|| panic!("fixture: seat {seat} missing item {item:?}"));
        ItemSlot(u8::try_from(slot).expect("fixture: item slot"))
    }

    fn use_item(&mut self, seat: usize, item: ItemId, target: Target) {
        let slot = self.item_slot(seat, item);
        self.issue(seat, None, Order::Use { slot, target });
    }
}

/// Wire contract: active ground zones visible to a side (Blood Rite, Nethertoxin) must appear in
/// `WorldView.ground_zones`.
#[test]
fn blood_rite_and_nethertoxin_publish_ground_zones_to_viewers() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::BLOODSEEKER),
            (Team::Dire, HeroId::VIPER),
        ],
        11,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(400, 0));
    game.learn(0, AbilityId::BLOOD_RITE);
    game.learn(1, AbilityId::NETHERTOXIN);

    let spot = ARENA + Vec2::from_ints(200, 0);
    game.cast(0, AbilityId::BLOOD_RITE, Target::Pos(spot));
    game.cast(1, AbilityId::NETHERTOXIN, Target::Pos(spot));
    game.advance(30);

    let radiant_abilities: Vec<_> = game.views[0]
        .ground_zones
        .iter()
        .map(|z| z.ability)
        .collect();
    assert!(
        radiant_abilities.contains(&AbilityId::BLOOD_RITE)
            && radiant_abilities.contains(&AbilityId::NETHERTOXIN),
        "expected both Blood Rite and Nethertoxin ground zones in WorldView.ground_zones, got {radiant_abilities:?}"
    );
}

/// Wire contract: linear skillshot projectiles (Phoenix Fire Spirits, Viper Nethertoxin) must be
/// published as non-homing `ProjectileView` entries while in flight.
#[test]
fn phoenix_fire_spirits_and_viper_nethertoxin_publish_linear_projectiles() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::PHOENIX),
            (Team::Dire, HeroId::VIPER),
        ],
        12,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(950, 0));
    game.learn(0, AbilityId::FIRE_SPIRITS);
    game.learn(1, AbilityId::NETHERTOXIN);

    game.cast(0, AbilityId::FIRE_SPIRITS, Target::None);
    game.advance(2);
    game.cast(
        0,
        AbilityId::LAUNCH_FIRE_SPIRIT,
        Target::Pos(ARENA + Vec2::from_ints(950, 0)),
    );
    game.cast(1, AbilityId::NETHERTOXIN, Target::Pos(ARENA));

    let mut saw_spirit = false;
    let mut saw_toxin = false;
    for _ in 0..25 {
        game.advance(1);
        for p in &game.views[0].projectiles {
            if !p.homing && p.inflictor == Some(Inflictor::Ability(AbilityId::LAUNCH_FIRE_SPIRIT)) {
                saw_spirit = true;
            }
            if !p.homing && p.inflictor == Some(Inflictor::Ability(AbilityId::NETHERTOXIN)) {
                saw_toxin = true;
            }
        }
    }
    assert!(
        saw_spirit && saw_toxin,
        "expected linear ProjectileView entries in flight for Fire Spirit (seen={saw_spirit}) and Nethertoxin (seen={saw_toxin})"
    );
}

/// Dota 7.42a: Chaos Bolt Aghanim's Shard illusion has no damage penalty and deals 100% of Chaos
/// Knight's damage (not Phantasm level-scaled 60%/80%).
#[test]
fn chaos_knight_shard_chaos_bolt_illusion_deals_full_damage() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::CHAOS_KNIGHT),
            (Team::Dire, HeroId::AXE),
        ],
        13,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(350, 0));
    game.cheat(0, Cheat::Levels { count: 10 });
    game.learn(0, AbilityId::CHAOS_BOLT);
    game.learn(0, AbilityId::PHANTASM);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    let heart = item_id("item_heart");
    game.give(0, heart);
    game.give(0, heart);
    game.advance(1);

    let ck_min = game.hero(0).attack_damage_min;
    let ck_max = game.hero(0).attack_damage_max;
    let axe = game
        .hero_as_seen_by(0, 1)
        .expect("fixture: Axe visible")
        .clone();
    let axe_armor = f64::from(axe.armor.raw) / f64::from(Fixed::ONE.raw);
    let armor_mult = 1.0 - (0.06 * axe_armor) / (1.0 + 0.06 * axe_armor.abs());
    let expected_min_100pct = (f64::from(ck_min) * armor_mult).floor() as i32;
    let expected_max_100pct = (f64::from(ck_max) * armor_mult).ceil() as i32;

    game.events[0].clear();
    game.cast(0, AbilityId::CHAOS_BOLT, Target::Unit(axe.id));
    game.until(40, |g| {
        g.views[0]
            .units
            .iter()
            .any(|u| u.is_illusion && u.team == Team::Radiant)
    });
    let ill_id = game.views[0]
        .units
        .iter()
        .find(|u| u.is_illusion && u.team == Team::Radiant)
        .expect("fixture: Shard Chaos Bolt illusion spawned")
        .id;
    // Keep real Chaos Knight idle so only the Shard illusion attacks Axe.
    game.issue(
        0,
        None,
        Order::Move {
            target: Target::None,
        },
    );
    game.until(90, |g| {
        g.events[0].iter().any(|ev| {
            matches!(
                ev,
                EventKind::Damaged {
                    source: Some(src),
                    target,
                    inflictor: None,
                    ..
                } if *src == ill_id && *target == axe.id
            )
        })
    });
    let dealt = game.events[0]
        .iter()
        .find_map(|ev| match ev {
            EventKind::Damaged {
                source: Some(src),
                target,
                inflictor: None,
                amount,
                ..
            } if *src == ill_id && *target == axe.id => Some(*amount),
            _ => None,
        })
        .expect("fixture: illusion attack damage event");

    assert!(
        dealt >= expected_min_100pct - 1 && dealt <= expected_max_100pct + 1,
        "expected Shard Chaos Bolt illusion to deal 100% CK damage ([{}..={}] after {:.2} armor, CK=[{ck_min}..={ck_max}]), got {dealt}",
        expected_min_100pct - 1,
        expected_max_100pct + 1,
        axe_armor
    );
}

/// Dota 7.42a: Chaos Knight's L20 Talent ("Reality Rift Pierces Debuff Immunity") applies Reality
/// Rift's -7 armor reduction through Black King Bar's Debuff Immunity.
#[test]
fn chaos_knight_reality_rift_l20_talent_applies_armor_reduction_through_bkb() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::CHAOS_KNIGHT),
            (Team::Dire, HeroId::AXE),
        ],
        14,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(450, 0));
    game.cheat(0, Cheat::Levels { count: 19 });
    game.learn_to(0, AbilityId::REALITY_RIFT, 4);
    // Talent slot 4 is `special_bonus_unique_chaos_knight` (Reality Rift Pierces Debuff Immunity).
    game.issue(
        0,
        None,
        Order::LearnTalent {
            talent: TalentSlot(4),
        },
    );
    let bkb = item_id("item_black_king_bar");
    game.give(1, bkb);
    game.use_item(1, bkb, Target::None);
    game.advance(1);

    let axe_before = game
        .hero_as_seen_by(0, 1)
        .expect("fixture: Axe visible")
        .clone();
    assert!(
        has_status(&axe_before, StatusFlags::DEBUFF_IMMUNE),
        "fixture: Axe must be Debuff Immune under BKB"
    );
    let armor_before = axe_before.armor;

    game.cast(0, AbilityId::REALITY_RIFT, Target::Unit(axe_before.id));
    game.until(30, |g| {
        g.hero_as_seen_by(0, 1)
            .is_some_and(|u| has_effect(u, EffectId::REALITY_RIFT_DEBUFF))
    });

    let axe_after = game.hero_as_seen_by(0, 1).expect("fixture: Axe visible");
    assert!(
        has_status(axe_after, StatusFlags::DEBUFF_IMMUNE),
        "fixture: BKB must still be active when checking armor"
    );
    let expected_armor = armor_before - Fixed::from_int(7);
    assert_eq!(
        axe_after.armor, expected_armor,
        "expected L20 Reality Rift talent to reduce BKB Axe's armor by 7 (from {armor_before:?} to {expected_armor:?}), got {:?}",
        axe_after.armor
    );
}

/// Dota 7.42a: Chaos Strike lifesteal follows global Lifesteal rules (40% creep penalty, i.e. 60%
/// efficacy vs creeps, and unaffected by outgoing heal amplification such as Holy Locket).
#[test]
fn chaos_knight_chaos_strike_lifesteal_applies_creep_penalty_and_ignores_heal_amp() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::CHAOS_KNIGHT),
            (Team::Dire, HeroId::AXE),
        ],
        15,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(3000, 0));
    game.cheat(0, Cheat::Levels { count: 9 });
    game.learn_to(0, AbilityId::CHAOS_STRIKE, 4);
    let locket = item_id("item_holy_locket");
    game.give(0, locket);
    game.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: true,
            at: ARENA + Vec2::from_ints(120, 0),
        },
    );
    let creep_id = game.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("fixture: enemy melee creep spawned")
        .id;
    game.cheat(
        0,
        Cheat::SetPools {
            health: 40,
            mana: 100,
        },
    );
    game.issue(
        0,
        None,
        Order::Attack {
            target: Target::Unit(creep_id),
        },
    );

    let mut crit_damage = None;
    let mut crit_heal = None;
    let ck_id = game.hero(0).id;
    for _ in 0..300 {
        let hp_before = game.hero(0).hp;
        let ev_start = game.events[0].len();
        game.advance(1);
        let new_events = &game.events[0][ev_start..];
        if let Some(dmg) = new_events.iter().find_map(|ev| match ev {
            EventKind::Damaged {
                source: Some(src),
                target,
                critical: true,
                amount,
                ..
            } if *src == ck_id && *target == creep_id => Some(*amount),
            _ => None,
        }) {
            let healed = new_events
                .iter()
                .find_map(|ev| match ev {
                    EventKind::Healed { target, amount, .. } if *target == ck_id => Some(*amount),
                    _ => None,
                })
                .unwrap_or_else(|| game.hero(0).hp.saturating_sub(hp_before));
            crit_damage = Some(dmg);
            crit_heal = Some(healed);
            break;
        }
    }
    let dmg = crit_damage.expect("fixture: Chaos Strike crit landed on melee creep");
    let healed = crit_heal.expect("fixture: observed heal on crit tick");
    // Level 4 Chaos Strike = 60% lifesteal * 60% creep factor = 36% of damage dealt (no Holy Locket amp).
    let expected = dmg * 36 / 100;
    assert!(
        (healed - expected).abs() <= 1,
        "expected Chaos Strike L4 lifesteal vs creep to be exact 36% (60% * 0.60 creep factor) of {dmg} (= {expected}, ignoring Holy Locket), got {healed}"
    );
}

/// Dota 7.42a: Phantasm Aghanim's Scepter passive gives a 50% chance to spawn an additional
/// illusion under Chaos Knight's control whenever ANY illusion of Chaos Knight is created (including
/// Manta Style).
#[test]
fn chaos_knight_scepter_phantasm_passive_triggers_on_manta_style() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::CHAOS_KNIGHT),
            (Team::Dire, HeroId::AXE),
        ],
        16,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(3000, 0));
    game.cheat(0, Cheat::Levels { count: 17 });
    game.learn_to(0, AbilityId::PHANTASM, 3);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    let manta = item_id("item_manta");
    game.give(0, manta);

    let mut extra_illusions = 0usize;
    for _ in 0..16 {
        game.cheat(0, Cheat::Refresh);
        game.use_item(0, manta, Target::None);
        game.advance(6);
        let count = game.views[0]
            .units
            .iter()
            .filter(|u| {
                u.team == Team::Radiant && u.is_illusion && u.hero == Some(HeroId::CHAOS_KNIGHT)
            })
            .count();
        assert!(
            count >= 2,
            "fixture: Manta Style must create at least 2 CK illusions, got {count}"
        );
        extra_illusions += count - 2;
    }
    assert!(
        extra_illusions > 0,
        "expected Scepter Phantasm passive (50% chance per CK illusion created) to trigger on Manta Style across 16 casts (32 rolls), got 0 bonus illusions"
    );
}

/// Dota 7.42a: Ahead, Armageddon teleports Chaos Knight's illusions within 1300 range to him on
/// charge launch and destroys trees along the charge path.
#[test]
fn chaos_knight_armageddon_teleports_nearby_illusions_and_destroys_trees() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::CHAOS_KNIGHT),
            (Team::Dire, HeroId::AXE),
        ],
        17,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(3000, 0));
    game.cheat(0, Cheat::Levels { count: 6 });
    game.learn(0, AbilityId::PHANTASM);
    game.cast(0, AbilityId::PHANTASM, Target::None);
    game.until(30, |g| {
        g.views[0]
            .units
            .iter()
            .any(|u| u.team == Team::Radiant && u.is_illusion)
    });

    // Walk real CK 500u west while illusions stay near ARENA (well within 1300u teleport radius).
    let west = ARENA + Vec2::from_ints(-500, 0);
    game.issue(
        0,
        None,
        Order::Move {
            target: Target::Pos(west),
        },
    );
    game.until(90, |g| g.hero(0).pos.within(west, Fixed::from_int(30)));

    // Plant an Iron Branch tree directly on CK's eastward charge line.
    let branches = item_id("item_branches");
    game.give(0, branches);
    let tree_spot = game.hero(0).pos + Vec2::from_ints(120, 0);
    game.use_item(0, branches, Target::Pos(tree_spot));
    game.until(20, |g| !g.views[0].planted_trees.is_empty());

    let dest = ARENA + Vec2::from_ints(300, 0);
    game.cast(0, AbilityId::ARMAGEDDON, Target::Pos(dest));
    game.until(60, |g| has_effect(g.hero(0), EffectId::ARMAGEDDON_CHARGE));

    let ck_launch = game.hero(0).pos;
    let max_ill_dist = game.views[0]
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.is_illusion)
        .map(|u| {
            let dx = f64::from(u.pos.x.raw - ck_launch.x.raw) / f64::from(Fixed::ONE.raw);
            let dy = f64::from(u.pos.y.raw - ck_launch.y.raw) / f64::from(Fixed::ONE.raw);
            (dx * dx + dy * dy).sqrt()
        })
        .fold(0.0_f64, f64::max);

    game.advance(45);
    let trees_remaining = game.views[0].planted_trees.len();
    let ck_end = game.hero(0).pos;
    let charged_east = (ck_end.x - ck_launch.x).to_int();

    assert!(
        max_ill_dist <= 220.0 && trees_remaining == 0 && charged_east >= 500,
        "expected Armageddon to teleport nearby illusions to CK on launch (max dist={max_ill_dist:.1}, expected <=220), destroy trees on path (planted trees remaining={trees_remaining}, expected 0), and charge east >= 500u from {ck_launch:?} (ended at {ck_end:?}, dx={charged_east})"
    );
}

/// Dota 7.41 / 7.42a: Legion Commander can cast ANY of her abilities (such as Press the Attack)
/// during Duel, not just Overwhelming Odds.
#[test]
fn legion_commander_can_cast_press_the_attack_during_duel() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::LEGION_COMMANDER),
            (Team::Dire, HeroId::AXE),
        ],
        18,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(140, 0));
    game.cheat(0, Cheat::Levels { count: 6 });
    game.learn(0, AbilityId::DUEL);
    game.learn(0, AbilityId::PRESS_THE_ATTACK);

    let axe_id = game.hero_as_seen_by(0, 1).expect("fixture: Axe visible").id;
    let lc_id = game.hero(0).id;
    game.cast(0, AbilityId::DUEL, Target::Unit(axe_id));
    game.until(20, |g| has_effect(g.hero(0), EffectId::DUEL));

    let pta_slot = game.ability_slot(0, AbilityId::PRESS_THE_ATTACK);
    let refusal = game.try_issue(
        0,
        None,
        Order::Cast {
            slot: pta_slot,
            target: Target::Unit(lc_id),
        },
    );
    assert_eq!(
        refusal, None,
        "expected Legion Commander to be allowed to cast Press the Attack during Duel, got rejection {refusal:?}"
    );
    game.advance(10);
    assert!(
        has_effect(game.hero(0), EffectId::PRESS_THE_ATTACK),
        "expected Press the Attack buff on Legion Commander during Duel"
    );
}

/// Dota 7.41 / 7.42a: Moment of Courage will not activate unless Legion Commander is both attacking
/// and being attacked.
#[test]
fn legion_commander_moment_of_courage_waits_until_lc_is_attacking() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::LEGION_COMMANDER),
            (Team::Dire, HeroId::SNIPER),
        ],
        19,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(0, ARENA);
    // Sniper attacks from 450u (outside LC's melee attack range) while LC stands idle.
    game.place(1, ARENA + Vec2::from_ints(450, 0));
    game.learn_to(0, AbilityId::MOMENT_OF_COURAGE, 4);
    let hyperstone = item_id("item_hyperstone");
    game.give(1, hyperstone);
    game.give(1, hyperstone);

    let lc_id = game.hero_as_seen_by(1, 0).expect("fixture: LC visible").id;
    game.issue(
        1,
        None,
        Order::Attack {
            target: Target::Unit(lc_id),
        },
    );
    let moc_slot = game.ability_slot(0, AbilityId::MOMENT_OF_COURAGE).0 as usize;

    let mut triggered_while_idle = false;
    let mut hits_taken = 0u32;
    for _ in 0..120 {
        let ev_start = game.events[0].len();
        game.advance(1);
        for ev in &game.events[0][ev_start..] {
            if matches!(ev, EventKind::Damaged { target, .. } if *target == game.hero(0).id) {
                hits_taken += 1;
            }
        }
        if game.hero(0).abilities[moc_slot].cooldown_left > 0
            || has_effect(game.hero(0), EffectId::MOMENT_OF_COURAGE_LIFESTEAL)
        {
            triggered_while_idle = true;
            break;
        }
    }
    assert!(
        hits_taken >= 4,
        "fixture: Sniper must land at least 4 attacks on idle LC, landed {hits_taken}"
    );
    assert!(
        !triggered_while_idle,
        "expected Moment of Courage NOT to activate while Legion Commander is not attacking (hits_taken={hits_taken})"
    );
}

/// Dota 7.38 / 7.42a: Moment of Courage lifesteal uses the lifesteal channel and must NOT be
/// amplified by outgoing heal amplification (Holy Locket +25%).
#[test]
fn legion_commander_moment_of_courage_lifesteal_not_amplified_by_holy_locket() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::LEGION_COMMANDER),
            (Team::Dire, HeroId::AXE),
        ],
        20,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(120, 0));
    game.cheat(0, Cheat::Levels { count: 14 });
    game.learn_to(0, AbilityId::MOMENT_OF_COURAGE, 4);
    let locket = item_id("item_holy_locket");
    game.give(0, locket);
    game.cheat(
        0,
        Cheat::SetPools {
            health: 50,
            mana: 100,
        },
    );
    // Keep Axe lower level than LC (so Outfight Them never activates) and tanky without adding damage.
    let booster = item_id("item_vitality_booster");
    game.give(1, booster);
    game.give(1, booster);
    game.give(1, booster);
    game.give(1, booster);
    let hyperstone = item_id("item_hyperstone");
    game.give(1, hyperstone);
    game.give(1, hyperstone);

    let lc_id = game.hero(0).id;
    let axe_as_rad = game.hero_as_seen_by(0, 1).expect("fixture: Axe visible").id;
    let lc_as_dire = game
        .hero_as_seen_by(1, 0)
        .expect("fixture: LC visible to Dire")
        .id;
    game.issue(
        0,
        None,
        Order::Attack {
            target: Target::Unit(axe_as_rad),
        },
    );
    game.issue(
        1,
        None,
        Order::Attack {
            target: Target::Unit(lc_as_dire),
        },
    );

    let mut observed: Option<(i32, i32)> = None;
    for _ in 0..180 {
        let ev_start = game.events[0].len();
        game.advance(1);
        let new_events = &game.events[0][ev_start..];
        if let Some(healed) = new_events.iter().find_map(|ev| match ev {
            EventKind::Healed {
                target,
                inflictor: Some(Inflictor::Ability(AbilityId::MOMENT_OF_COURAGE)),
                amount,
                ..
            } if *target == lc_id => Some(*amount),
            _ => None,
        }) {
            let dmg = new_events
                .iter()
                .find_map(|ev| match ev {
                    EventKind::Damaged {
                        source: Some(src),
                        target,
                        amount,
                        ..
                    } if *src == lc_id && *target == axe_as_rad => Some(*amount),
                    _ => None,
                })
                .unwrap_or(0);
            if dmg > 0 {
                observed = Some((dmg, healed));
                break;
            }
        }
    }
    let (dmg, healed) =
        observed.expect("fixture: Moment of Courage counterattack lifesteal landed");
    // Level 4 Moment of Courage = 85% lifesteal against heroes; Holy Locket must NOT amplify it to 106.25%.
    let expected = dmg * 85 / 100;
    assert!(
        (healed - expected).abs() <= 2,
        "expected Moment of Courage L4 lifesteal to be 85% of {dmg} (= {expected}, unaffected by Holy Locket), got {healed}"
    );
}

/// Dota 7.42a: Sacred Arrow's instant-kill on non-ancient creeps must not emit 10x-creep-HP
/// non-removal Pure spell damage that Fatal Bonds splashes onto bonded enemy heroes (real Dota
/// deals 0 bonded damage to Fatal-Bonded heroes on Sacred Arrow creep instant-kill).
#[test]
fn mirana_sacred_arrow_creep_kill_does_not_deal_overkill_pure_damage_to_fatal_bonds() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::MIRANA),
            (Team::Radiant, HeroId::WARLOCK),
            (Team::Dire, HeroId::AXE),
        ],
        22,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(0, 200));
    game.place(2, ARENA + Vec2::from_ints(300, 150));
    game.learn(0, AbilityId::SACRED_ARROW);
    game.learn_to(1, AbilityId::FATAL_BONDS, 4);
    game.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: true,
            at: ARENA + Vec2::from_ints(300, 0),
        },
    );
    let creep_id = game.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("fixture: Dire melee creep spawned")
        .id;

    game.cast(1, AbilityId::FATAL_BONDS, Target::Unit(creep_id));
    game.until(20, |g| {
        g.hero_as_seen_by(0, 2)
            .is_some_and(|u| has_effect(u, EffectId::FATAL_BONDS))
    });
    // Move Warlock far away after applying Fatal Bonds so Warlock's auto-attacks on bonded creeps
    // do not share unrelated Fatal Bonds damage onto Axe during Sacred Arrow's cast point.
    game.place(1, ARENA + Vec2::from_ints(-1500, 0));

    let axe_before = game.hero_as_seen_by(0, 2).expect("fixture: Axe visible").hp;
    let mirana_pos = game.hero(0).pos;
    let dire_melee_count = |g: &Match| {
        g.views[0]
            .units
            .iter()
            .filter(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
            .count()
    };
    let creeps_before = dire_melee_count(&game);
    // Aim at the closest Fatal-Bonded Dire melee creep so Sacred Arrow hits a bonded creep.
    let target_creep = game.views[0]
        .units
        .iter()
        .filter(|u| {
            u.team == Team::Dire
                && u.kind == UnitKind::CreepMelee
                && has_effect(u, EffectId::FATAL_BONDS)
        })
        .min_by_key(|u| u.pos.distance_squared(mirana_pos))
        .expect("fixture: Fatal-Bonded Dire melee creep alive");
    let creep_pos = target_creep.pos;
    game.cast(0, AbilityId::SACRED_ARROW, Target::Pos(creep_pos));
    game.until(45, |g| dire_melee_count(g) < creeps_before);
    game.advance(2);

    let axe_after = game.hero_as_seen_by(0, 2).map_or(0, |u| u.hp);
    let axe_lost = (axe_before - axe_after).max(0);
    // Real Dota 7.42a Sacred Arrow creep instant-kill triggers 0 Fatal Bonds damage on bonded heroes.
    assert_eq!(
        axe_lost, 0,
        "expected Fatal-Bonded Axe to take 0 damage when Sacred Arrow instant-kills a bonded creep, but Axe lost {axe_lost} HP (from {axe_before} to {axe_after})"
    );
}

/// Dota 7.42a: Cyclone (Eul's Scepter) interrupts both Viper's Scepter Nose Dive and Mirana's Leap
/// and halts horizontal movement immediately while the hero is cycloned.
#[test]
fn cyclone_interrupts_viper_nose_dive_and_mirana_leap() {
    let euls = item_id("item_cyclone");

    // Case 1: Viper Scepter Nose Dive interrupted by Eul's Cyclone.
    let (viper_at_cyclone, viper_after) = {
        let mut game = Match::new(
            &[(Team::Radiant, HeroId::VIPER), (Team::Dire, HeroId::AXE)],
            23,
        );
        game.cheat(0, Cheat::AllVision { on: true });
        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(350, 0));
        game.cheat(0, Cheat::Levels { count: 6 });
        game.cheat(0, Cheat::ToggleUpgrade { scepter: true });
        game.give(1, euls);
        game.advance(1);

        game.cast(
            0,
            AbilityId::NOSE_DIVE,
            Target::Pos(ARENA + Vec2::from_ints(450, 0)),
        );
        game.until(25, |g| has_effect(g.hero(0), EffectId::VIPER_NOSE_DIVE));

        let viper_id = game
            .hero_as_seen_by(1, 0)
            .expect("fixture: Viper visible")
            .id;
        game.use_item(1, euls, Target::Unit(viper_id));
        game.until(10, |g| has_status(g.hero(0), StatusFlags::INVULNERABLE));

        let pos_at_cyclone = game.hero(0).pos;
        game.advance(15);
        (pos_at_cyclone, game.hero(0).pos)
    };

    // Case 2: Mirana Leap interrupted by Eul's Cyclone.
    let (mirana_at_cyclone, mirana_after) = {
        let mut game = Match::new(
            &[(Team::Radiant, HeroId::MIRANA), (Team::Dire, HeroId::AXE)],
            33,
        );
        game.cheat(0, Cheat::AllVision { on: true });
        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(300, 0));
        game.learn_to(0, AbilityId::LEAP, 4);
        game.give(1, euls);
        game.advance(1);

        game.cast(0, AbilityId::LEAP, Target::None);
        game.until(10, |g| has_effect(g.hero(0), EffectId::MIRANA_LEAP));

        let mirana_id = game
            .hero_as_seen_by(1, 0)
            .expect("fixture: Mirana visible")
            .id;
        game.use_item(1, euls, Target::Unit(mirana_id));
        game.until(10, |g| has_status(g.hero(0), StatusFlags::INVULNERABLE));

        let pos_at_cyclone = game.hero(0).pos;
        game.advance(15);
        (pos_at_cyclone, game.hero(0).pos)
    };

    assert!(
        viper_after == viper_at_cyclone && mirana_after == mirana_at_cyclone,
        "expected Eul's Cyclone to halt both Viper Nose Dive ({viper_at_cyclone:?} -> {viper_after:?}) and Mirana Leap ({mirana_at_cyclone:?} -> {mirana_after:?}) while cycloned"
    );
}

/// Dota 7.39e / 7.42a: Phoenix Aghanim's Scepter Supernova cast range on an ally is 450 (not stale
/// 500 from `cast_range_tooltip_scepter`). Unit-targeted cast range includes caster + target hulls
/// (24 + 24 = 48u), so 450u edge-to-edge reaches 498u center-to-center while stale 500u would reach 548u.
#[test]
fn phoenix_scepter_supernova_ally_cast_range_is_450() {
    let cast_at_center_dist = |dist: i32| -> bool {
        let mut game = Match::new(
            &[
                (Team::Radiant, HeroId::PHOENIX),
                (Team::Radiant, HeroId::AXE),
                (Team::Dire, HeroId::SVEN),
            ],
            24,
        );
        game.cheat(0, Cheat::AllVision { on: true });
        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(dist, 0));
        game.place(2, ARENA + Vec2::from_ints(3000, 0));
        game.cheat(0, Cheat::Levels { count: 6 });
        game.learn(0, AbilityId::SUPERNOVA);
        game.cheat(0, Cheat::ToggleUpgrade { scepter: true });
        game.advance(1);

        let ally_id = game.hero(1).id;
        game.cast(0, AbilityId::SUPERNOVA, Target::Unit(ally_id));
        // Supernova cast point is 0.01s (1 tick).
        game.advance(2);

        game.views[0]
            .units
            .iter()
            .any(|u| has_effect(u, EffectId::PHOENIX_SUN))
    };

    // Immediately inside 450u edge-to-edge (490u center-to-center <= 450 + 48 = 498u): triggers at once.
    assert!(
        cast_at_center_dist(490),
        "expected Phoenix at 490u center-to-center (442u edge-to-edge <= 450u Scepter cast range) to trigger Supernova immediately"
    );
    // Immediately outside 450u edge-to-edge (510u center-to-center > 498u, still inside stale 500 + 48 = 548u): must walk closer.
    assert!(
        !cast_at_center_dist(510),
        "expected Phoenix at 510u center-to-center (462u edge-to-edge > 450u Scepter cast range) to walk into 450u range before casting Supernova, but Supernova triggered immediately"
    );
}

/// Dota 7.40 / 7.42a: Tiny's Avalanche applies its stun as an area aura and is unaffected by Status
/// Resistance (no unstunned gaps between waves on a status-resistant target).
#[test]
fn tiny_avalanche_stun_ignores_status_resistance() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::TINY), (Team::Dire, HeroId::AXE)],
        25,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(250, 0));
    game.learn(0, AbilityId::TINY_AVALANCHE);
    // Grant Axe 50% Status Resistance via standard cheat modifier.
    game.cheat(
        1,
        Cheat::ApplyModifier {
            target: Target::None,
            spec: ModifierSpec {
                status_resist: 5_000,
                ..ModifierSpec::NOMINAL
            },
            ticks: 300,
        },
    );
    let axe_pos = game.hero(1).pos;
    game.cast(0, AbilityId::TINY_AVALANCHE, Target::Pos(axe_pos));
    game.until(25, |g| has_status(g.hero(1), StatusFlags::STUNNED));

    let mut gap_ticks = 0u32;
    for _ in 0..30 {
        game.advance(1);
        if !has_status(game.hero(1), StatusFlags::STUNNED) {
            gap_ticks += 1;
        }
    }
    assert_eq!(
        gap_ticks, 0,
        "expected Avalanche stun to ignore 50% Status Resistance with zero unstunned gap ticks over 30 ticks, observed {gap_ticks} unstunned ticks"
    );
}

/// Dota 7.41 / 7.42a: Tiny's Grow Aghanim's Shard +20% Toss landing damage bonus does NOT increase
/// damage dealt to the Tossed unit itself.
#[test]
fn tiny_shard_toss_bonus_damage_excludes_tossed_unit() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::TINY),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        26,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(0, ARENA);
    // Axe is within 275u grab radius (the tossed unit); Sven is the landing target.
    game.place(1, ARENA + Vec2::from_ints(100, 0));
    game.place(2, ARENA + Vec2::from_ints(500, 0));
    game.cheat(0, Cheat::Levels { count: 6 });
    game.learn(0, AbilityId::TINY_TOSS);
    game.learn(0, AbilityId::TINY_GROW);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: false });

    let axe_id = game.hero_as_seen_by(0, 1).expect("fixture: Axe visible").id;
    let sven_id = game
        .hero_as_seen_by(0, 2)
        .expect("fixture: Sven visible")
        .id;
    game.events[0].clear();
    game.cast(0, AbilityId::TINY_TOSS, Target::Unit(sven_id));

    game.until(80, |g| {
        g.events[0].iter().any(|ev| {
            matches!(
                ev,
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(AbilityId::TINY_TOSS)),
                    ..
                } if *target == sven_id
            )
        })
    });

    let toss_dmg = |who: EntityId| {
        game.events[0]
            .iter()
            .find_map(|ev| match ev {
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(AbilityId::TINY_TOSS)),
                    amount,
                    ..
                } if *target == who => Some(*amount),
                _ => None,
            })
            .expect("fixture: Toss damage event")
    };
    let tossed_dmg = toss_dmg(axe_id);
    let landed_on_dmg = toss_dmg(sven_id);
    let expected_landed_min = tossed_dmg * 118 / 100;
    let expected_landed_max = (tossed_dmg * 122 + 99) / 100;
    assert!(
        tossed_dmg < landed_on_dmg
            && (expected_landed_min..=expected_landed_max).contains(&landed_on_dmg),
        "expected Shard Toss +20% landing bonus to apply to Sven ({landed_on_dmg}, expected {expected_landed_min}..={expected_landed_max}) but NOT the tossed unit Axe (got {tossed_dmg})"
    );
}

/// Dota 7.41 / 7.42a: Tree Volley (Aghanim's Scepter) inherits Tree Throw's Aghanim's Shard
/// bonuses, including the slow on hit enemies.
#[test]
fn tiny_tree_volley_applies_shard_slow() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::TINY), (Team::Dire, HeroId::AXE)],
        27,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(450, 0));
    game.cheat(0, Cheat::Levels { count: 6 });
    game.learn_to(0, AbilityId::TINY_TREE_GRAB, 4);
    game.learn(0, AbilityId::TINY_GROW);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    game.cheat(0, Cheat::ToggleUpgrade { scepter: false });

    // Plant trees within Tree Volley's 525u grab radius.
    let branches = item_id("item_branches");
    game.give(0, branches);
    game.use_item(0, branches, Target::Pos(ARENA + Vec2::from_ints(120, 0)));
    game.give(0, branches);
    game.use_item(0, branches, Target::Pos(ARENA + Vec2::from_ints(120, 80)));
    game.advance(2);

    let axe_id = game.hero_as_seen_by(0, 1).expect("fixture: Axe visible").id;
    let axe_pos = game.hero(1).pos;
    game.events[0].clear();
    game.cast(0, AbilityId::TINY_TREE_CHANNEL, Target::Pos(axe_pos));
    game.until(60, |g| {
        g.events[0]
            .iter()
            .any(|ev| matches!(ev, EventKind::Damaged { target, .. } if *target == axe_id))
    });

    assert!(
        has_effect(game.hero(1), EffectId::TINY_GROW_LAND_SLOW),
        "expected Shard-upgraded Tree Volley to apply TINY_GROW_LAND_SLOW debuff to hit enemy"
    );
}

/// Dota 7.42a: Tree Grab's cooldown begins when the tree is thrown (not immediately when grabbed).
#[test]
fn tiny_tree_grab_cooldown_starts_when_tree_is_thrown() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::TINY), (Team::Dire, HeroId::AXE)],
        28,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(3000, 0));
    game.learn(0, AbilityId::TINY_TREE_GRAB);

    let branches = item_id("item_branches");
    game.give(0, branches);
    let tree_spot = ARENA + Vec2::from_ints(100, 0);
    game.use_item(0, branches, Target::Pos(tree_spot));
    game.advance(2);

    game.cast(0, AbilityId::TINY_TREE_GRAB, Target::Pos(tree_spot));
    game.until(20, |g| has_effect(g.hero(0), EffectId::TINY_TREE_GRAB));

    // Hold the grabbed tree for the full L1 cooldown (16s = 480 ticks), then throw it.
    game.advance(480);
    assert!(
        has_effect(game.hero(0), EffectId::TINY_TREE_GRAB),
        "fixture: Tiny must still hold the grabbed tree before throwing"
    );
    let grab_slot = game.ability_slot(0, AbilityId::TINY_TREE_GRAB).0 as usize;
    assert_eq!(
        game.hero(0).abilities[grab_slot].cooldown_left,
        0,
        "Tree Grab cooldown must not start while holding the grabbed tree"
    );
    game.cast(
        0,
        AbilityId::TINY_TOSS_TREE,
        Target::Pos(ARENA + Vec2::from_ints(400, 0)),
    );
    game.until(20, |g| !has_effect(g.hero(0), EffectId::TINY_TREE_GRAB));

    let cd_left = game.hero(0).abilities[grab_slot].cooldown_left;
    assert!(
        cd_left >= 470,
        "expected Tree Grab L1 cooldown (480 ticks) to begin when the tree is thrown, got cooldown_left={cd_left}"
    );
}

/// Dota 7.42a: Tiny's unbroken Insurmountable innate enables Tiny's total Slow Resistance
/// (Insurmountable `0.15% * STR` stacked diminishingly with Sange & Yasha `30%`) to reduce enemy
/// Attack Speed slows (non-Tiny heroes with S&Y alone do NOT resist AS slows).
#[test]
fn tiny_insurmountable_slow_resistance_reduces_enemy_attack_speed_slows() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::TINY), (Team::Dire, HeroId::PHOENIX)],
        29,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(400, 0));
    // Level 30 Tiny has Insurmountable slow resistance (0.15% * STR) plus Sange & Yasha (30%).
    // Extra attack speed keeps Tiny well above MIN_ATTACK_SPEED when slowed by L4 Fire Spirits (-140 AS).
    game.cheat(0, Cheat::Levels { count: 29 });
    let sny = item_id("item_sange_and_yasha");
    let hyperstone = item_id("item_hyperstone");
    game.give(0, sny);
    game.give(0, hyperstone);
    game.give(0, hyperstone);
    game.learn_to(1, AbilityId::FIRE_SPIRITS, 4);
    game.advance(2);

    let str_val = f64::from(game.hero(0).attributes.strength.raw) / f64::from(Fixed::ONE.raw);
    let insurm_sr = (str_val * 0.0015).clamp(0.0, 1.0);
    let total_sr = 1.0 - (1.0 - insurm_sr) * (1.0 - 0.30);
    let expected_as_lost = (140.0 * (1.0 - total_sr)).round() as i32;

    let as_before = game.hero(0).attack_speed;
    game.cast(1, AbilityId::FIRE_SPIRITS, Target::None);
    game.advance(2);
    let tiny_pos = game.hero(0).pos;
    game.cast(1, AbilityId::LAUNCH_FIRE_SPIRIT, Target::Pos(tiny_pos));
    game.until(30, |g| has_effect(g.hero(0), EffectId::FIRE_SPIRIT_BURN));

    let as_after = game.hero(0).attack_speed;
    let as_lost = as_before - as_after;
    assert!(
        (as_lost - expected_as_lost).abs() <= 2,
        "expected Tiny Insurmountable (STR={str_val:.1}) + S&Y (total SR={:.1}%) to reduce Fire Spirits -140 AS slow to {expected_as_lost}±2, got {as_lost} ({as_before} -> {as_after})",
        total_sr * 100.0
    );
}

/// Dota 7.37b / 7.42a: Viper's Predator innate works on Viper's illusions (scaled by illusion
/// outgoing damage reduction) rather than dealing 0 damage.
#[test]
fn viper_illusion_deals_scaled_predator_damage() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::VIPER), (Team::Dire, HeroId::AXE)],
        30,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(350, 0));
    game.cheat(0, Cheat::Levels { count: 9 });
    game.cheat(
        1,
        Cheat::SetPools {
            health: 40,
            mana: 100,
        },
    );
    let manta = item_id("item_manta");
    game.give(0, manta);
    game.use_item(0, manta, Target::None);
    game.until(15, |g| {
        g.views[0]
            .units
            .iter()
            .any(|u| u.team == Team::Radiant && u.is_illusion)
    });

    let ill_id = game.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.is_illusion)
        .expect("fixture: Viper Manta illusion spawned")
        .id;
    let axe_id = game.hero_as_seen_by(0, 1).expect("fixture: Axe visible").id;
    game.issue(
        0,
        None,
        Order::Move {
            target: Target::None,
        },
    );
    game.events[0].clear();
    game.issue(
        0,
        Some(ill_id),
        Order::Attack {
            target: Target::Unit(axe_id),
        },
    );
    game.until(60, |g| {
        g.events[0].iter().any(|ev| {
            matches!(
                ev,
                EventKind::Damaged {
                    source: Some(src),
                    target,
                    inflictor: None,
                    ..
                } if *src == ill_id && *target == axe_id
            )
        })
    });
    game.advance(2);

    let predator_dmg = game.events[0].iter().find_map(|ev| match ev {
        EventKind::Damaged {
            source: Some(src),
            target,
            inflictor: Some(Inflictor::Ability(AbilityId::PREDATOR)),
            amount,
            ..
        } if *src == ill_id && *target == axe_id => Some(*amount),
        _ => None,
    });
    // L10 ranged Manta illusion (28% dealt_bp) vs 40% HP Axe: Predator deals ~28% of real Viper's
    // Predator physical damage (~3 vs ~12 post-armor).
    assert!(
        predator_dmg.is_some_and(|dmg| (1..=6).contains(&dmg)),
        "expected Viper Manta illusion to apply 28%-scaled Predator physical damage against a 40% HP hero, got {predator_dmg:?}"
    );
}

/// Dota 7.41 / 7.42a: Hydra's Breath Miasma poison cannot be applied by illusions or to Roshan.
#[test]
fn hydras_breath_miasma_not_applied_by_illusions_or_to_roshan() {
    let mut game = Match::start(
        &[(Team::Radiant, HeroId::MIRANA), (Team::Dire, HeroId::AXE)],
        31,
        |config| {
            config.rules.objectives = ObjectiveSet::of(ObjectiveKind::Roshan);
        },
        LocalMatch::new,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(0, ARENA);
    game.place(1, ARENA + Vec2::from_ints(350, 0));
    let hydra = item_id("item_hydras_breath");
    let manta = item_id("item_manta");
    game.give(0, hydra);
    game.give(0, manta);
    game.use_item(0, manta, Target::None);
    game.until(15, |g| {
        g.views[0]
            .units
            .iter()
            .any(|u| u.team == Team::Radiant && u.is_illusion)
    });

    let ill_id = game.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.is_illusion)
        .expect("fixture: Mirana Manta illusion spawned")
        .id;
    let axe_id = game.hero_as_seen_by(0, 1).expect("fixture: Axe visible").id;
    game.issue(
        0,
        None,
        Order::Move {
            target: Target::None,
        },
    );
    game.events[0].clear();
    game.issue(
        0,
        Some(ill_id),
        Order::Attack {
            target: Target::Unit(axe_id),
        },
    );
    game.until(60, |g| {
        g.events[0].iter().any(|ev| {
            matches!(
                ev,
                EventKind::Damaged {
                    source: Some(src),
                    target,
                    inflictor: None,
                    ..
                } if *src == ill_id && *target == axe_id
            )
        })
    });
    let illusion_applied_miasma = has_effect(
        game.hero_as_seen_by(0, 1).expect("fixture: Axe visible"),
        EffectId::HYDRAS_BREATH_POISON,
    );

    // Part B: real Mirana attacks Roshan.
    game.place(0, ROSHAN_DAY_PIT + Vec2::from_ints(0, 120));
    let roshan_id = game.views[0]
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("fixture: Roshan present in day pit")
        .id;
    game.events[0].clear();
    game.issue(
        0,
        None,
        Order::Attack {
            target: Target::Unit(roshan_id),
        },
    );
    game.until(60, |g| {
        g.events[0]
            .iter()
            .any(|ev| matches!(ev, EventKind::Damaged { target, .. } if *target == roshan_id))
    });
    let roshan_has_miasma = game.views[0]
        .unit(roshan_id)
        .is_some_and(|u| has_effect(u, EffectId::HYDRAS_BREATH_POISON));

    assert!(
        !illusion_applied_miasma && !roshan_has_miasma,
        "expected Hydra's Breath Miasma NOT to apply from illusions (applied={illusion_applied_miasma}) or to Roshan (applied={roshan_has_miasma})"
    );
}

/// Contract: a team's replay view from `TeamProjector` must match its live `WorldView` identically,
/// including `ground_zones` ordering and assigned IDs when both sides hold visible zones.
#[test]
fn replay_team_projector_matches_live_ground_zone_ordering() {
    let run_with_dire_delay = |dire_delay: u32| -> (
        Vec<bota_proto::GroundZoneView>,
        Vec<bota_proto::GroundZoneView>,
    ) {
        let mut writer =
            ReplayWriter::buffered(None, false).expect("fixture: buffered replay writer");
        let mut game = Match::start(
            &[
                (Team::Radiant, HeroId::ALCHEMIST),
                (Team::Dire, HeroId::ALCHEMIST),
            ],
            33,
            |_| {},
            |config, delays| {
                writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
                    info: config.info(),
                }));
                LocalMatch::new_recorded(config, delays)
            },
        );
        game.cheat(0, Cheat::AllVision { on: true });
        game.place(0, ARENA);
        game.place(1, ARENA + Vec2::from_ints(400, 0));
        game.learn(0, AbilityId::ACID_SPRAY);
        game.learn(1, AbilityId::ACID_SPRAY);

        // Radiant casts first (lower remaining_ticks); Dire casts `dire_delay` ticks later.
        game.cast(
            0,
            AbilityId::ACID_SPRAY,
            Target::Pos(ARENA + Vec2::from_ints(100, 0)),
        );
        game.advance(dire_delay);
        game.cast(
            1,
            AbilityId::ACID_SPRAY,
            Target::Pos(ARENA + Vec2::from_ints(300, 0)),
        );
        game.advance(30 - dire_delay);
        assert_eq!(
            game.views[0].ground_zones.len(),
            2,
            "fixture: both Acid Spray zones active"
        );

        let tick = game.views[0].tick;
        let live_zones = game.views[0].ground_zones.clone();

        for record in game.game.take_records() {
            writer.record(&record);
        }
        let (stats, buffers) = writer.finish_buffered();
        assert!(!stats.truncated, "fixture: complete replay written");
        let bytes = buffers.expect("fixture: replay buffer").replay;

        let mut replay = ReplayPlayer::from_bytes(bytes);
        let mut projector = TeamProjector::new(Team::Radiant);
        let projected_view = (0..100)
            .find_map(|_| {
                replay
                    .poll_played(Duration::from_millis(100))
                    .iter()
                    .find_map(|record| match projector.project_record(record) {
                        Some(ServerMsg::Snapshot { view }) if view.tick == tick => Some(view),
                        _ => None,
                    })
            })
            .unwrap_or_else(|| panic!("fixture: replay did not yield tick {tick}"));

        assert_eq!(
            projected_view.ground_zones, live_zones,
            "expected TeamProjector(Radiant) ground_zones to match live Radiant ground_zones at tick {tick}"
        );
        (live_zones, projected_view.ground_zones)
    };

    let (live_early, replay_early) = run_with_dire_delay(5);
    let (live_late, replay_late) = run_with_dire_delay(10);
    assert_eq!(
        live_early, live_late,
        "live Radiant ground_zones must be invariant to hidden enemy zone remaining_ticks"
    );
    assert_eq!(
        replay_early, replay_late,
        "replay Radiant ground_zones must be invariant to hidden enemy zone remaining_ticks"
    );
}

/// Determinism / RNG stream isolation contract: spell randomness (Chaos Bolt) must use its
/// per-spell stream (`for_spell_choice`) rather than stealing from match-global `Purpose::DamageRoll`
/// and perturbing unrelated attack damage rolls elsewhere on the map.
#[test]
fn chaos_bolt_cast_does_not_perturb_unrelated_attack_damage_rolls() {
    fn attack_sequence(cast_chaos_bolt: bool) -> Vec<i32> {
        let mut game = Match::new(
            &[
                (Team::Radiant, HeroId::CHAOS_KNIGHT),
                (Team::Radiant, HeroId::AXE),
                (Team::Dire, HeroId::SVEN),
                (Team::Dire, HeroId::VIPER),
            ],
            42,
        );
        game.cheat(0, Cheat::AllVision { on: true });
        // Isolated fight A (CK vs Viper) far from fight B (Axe vs Sven).
        game.place(0, Vec2::from_ints(3000, 3000));
        game.place(3, Vec2::from_ints(3350, 3000));
        game.place(1, ARENA);
        game.place(2, ARENA + Vec2::from_ints(120, 0));
        game.learn(0, AbilityId::CHAOS_BOLT);

        // Give Axe a wide attack damage spread via base damage + attacks, and prevent CK/Viper from swinging.
        for seat in [0, 3] {
            game.cheat(
                seat,
                Cheat::Control {
                    target: Target::None,
                    control: bota_proto::ControlKind::Disarm,
                    ticks: 300,
                },
            );
        }
        let hyperstone = item_id("item_hyperstone");
        game.give(1, hyperstone);
        game.give(1, hyperstone);

        if cast_chaos_bolt {
            let viper_id = game
                .hero_as_seen_by(0, 3)
                .expect("fixture: Viper visible")
                .id;
            game.cast(0, AbilityId::CHAOS_BOLT, Target::Unit(viper_id));
        }
        game.advance(20);

        let axe_id = game.hero(1).id;
        let sven_id = game
            .hero_as_seen_by(1, 2)
            .expect("fixture: Sven visible")
            .id;
        game.events[1].clear();
        game.issue(
            1,
            None,
            Order::Attack {
                target: Target::Unit(sven_id),
            },
        );
        game.advance(150);

        let rolls: Vec<i32> = game.events[1]
            .iter()
            .filter_map(|ev| match ev {
                EventKind::Damaged {
                    source: Some(src),
                    target,
                    inflictor: None,
                    amount,
                    ..
                } if *src == axe_id && *target == sven_id => Some(*amount),
                _ => None,
            })
            .collect();
        assert!(
            rolls.len() >= 5,
            "fixture: expected at least 5 Axe auto-attacks on Sven, got {}",
            rolls.len()
        );
        rolls.into_iter().take(5).collect()
    }

    let baseline = attack_sequence(false);
    let with_bolt = attack_sequence(true);
    assert_eq!(
        with_bolt, baseline,
        "expected unrelated Axe->Sven attack damage rolls to be identical whether or not CK cast Chaos Bolt elsewhere (baseline={baseline:?}, with_bolt={with_bolt:?})"
    );
}
