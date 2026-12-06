//! Gameplay and replay contract regressions for Dota 7.42a (build 6997) — part s07.

mod common;

use std::time::Duration;

use bota_core::{DOTA_ID, item_by_key, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor,
    ItemSlot, MatchInfo, Order, OutgoingOrder, RejectReason, ReplayRecord, RuneKind, ServerMsg,
    TalentSlot, Target, Team, UnitView, Vec2, WorldView,
};
use bota_replay::{project::TeamProjector, reader::ReplayPlayer, writer::ReplayWriter};
use bota_server::{game::OrderDelay, local::LocalMatch};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

struct Match {
    game: LocalMatch,
    info: MatchInfo,
    views: Vec<WorldView>,
    events: Vec<Vec<(u32, EventKind)>>,
}

impl Match {
    fn new(picks: &[(Team, HeroId)]) -> Self {
        Self::start(picks, false)
    }

    fn recorded(picks: &[(Team, HeroId)]) -> Self {
        Self::start(picks, true)
    }

    fn start(picks: &[(Team, HeroId)], recorded: bool) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        config.immortal_heroes = false;
        for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
            pick.hero = hero;
        }
        let info = config.info();
        let delays = vec![OrderDelay::NONE; picks.len()];
        let (game, opening) = if recorded {
            LocalMatch::new_recorded(&config, &delays)
        } else {
            LocalMatch::new(&config, &delays)
        }
        .expect("start local match");
        let mut scenario = Self {
            game,
            info,
            views: vec![WorldView::default(); picks.len()],
            events: vec![Vec::new(); picks.len()],
        };
        assert_eq!(scenario.record(opening), None, "opening stream rejected");
        scenario.cheat(0, Cheat::CreepSpawning { on: false });
        scenario
    }

    fn record(&mut self, streams: Vec<Vec<ServerMsg>>) -> Option<(usize, RejectReason)> {
        let mut rejected = None;
        for (seat, stream) in streams.into_iter().enumerate() {
            for msg in stream {
                match msg {
                    ServerMsg::Snapshot { view } => self.views[seat] = view,
                    ServerMsg::Events { tick, events } => {
                        self.events[seat].extend(events.into_iter().map(|e| (tick, e)));
                    }
                    ServerMsg::OrderRejected { reason, .. } if rejected.is_none() => {
                        rejected = Some((seat, reason));
                    }
                    _ => {}
                }
            }
        }
        rejected
    }

    fn submit(
        &mut self,
        seat: usize,
        unit: Option<EntityId>,
        order: Order,
    ) -> Option<(usize, RejectReason)> {
        let tick = self.game.tick();
        let sent = [OutgoingOrder {
            seq: tick,
            seen: tick,
            unit,
            order,
            queue: false,
        }];
        let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        orders[seat] = &sent;
        let streams = self.game.step(&orders).expect("advance order tick");
        self.record(streams)
    }

    fn order_unit(&mut self, seat: usize, unit: Option<EntityId>, order: Order) {
        assert_eq!(
            self.submit(seat, unit, order),
            None,
            "seat {seat} order {order:?} rejected"
        );
    }

    fn order(&mut self, seat: usize, order: Order) {
        self.order_unit(seat, None, order);
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.order(seat, Order::Cheat { cheat });
    }

    fn place(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
        self.order(
            seat,
            Order::Move {
                target: Target::None,
            },
        );
    }

    fn wait(&mut self, ticks: u32) {
        let empty: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        for _ in 0..ticks {
            let streams = self.game.step(&empty).expect("advance idle tick");
            assert_eq!(self.record(streams), None, "deferred order rejected");
        }
    }

    fn hero(&self, seat: usize) -> &UnitView {
        let id = self.views[seat].players[seat]
            .unit
            .expect("seat hero handle");
        self.views[seat].unit(id).expect("own hero view")
    }

    fn handle(&self, viewer: usize, owner: usize) -> EntityId {
        let entity = self.game.hero_of(owner).expect("owner hero entity");
        self.game
            .handle_of(viewer, entity)
            .expect("target visible to viewer")
    }

    fn slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let idx = self
            .hero(seat)
            .abilities
            .iter()
            .position(|a| a.id == ability)
            .unwrap_or_else(|| panic!("seat {seat} missing ability {ability:?}"));
        AbilitySlot(u8::try_from(idx).expect("ability slot fits u8"))
    }

    fn learn_to(&mut self, seat: usize, ability: AbilityId, rank: u8) {
        let slot = self.slot(seat, ability);
        for _ in 0..rank {
            self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
        }
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        let slot = self.slot(seat, ability);
        self.order(seat, Order::Cast { slot, target });
    }

    fn give(&mut self, seat: usize, key: &str) -> ItemSlot {
        let item = item_by_key(key).unwrap_or_else(|| panic!("unknown item key {key}"));
        self.cheat(seat, Cheat::Item { item });
        let idx = self
            .hero(seat)
            .items
            .iter()
            .rposition(|s| s.is_some_and(|s| s.id == item))
            .unwrap_or_else(|| panic!("seat {seat} did not receive {key}"));
        ItemSlot(u8::try_from(idx).expect("item slot fits u8"))
    }

    fn use_item(&mut self, seat: usize, slot: ItemSlot, target: Target) {
        self.order(seat, Order::Use { slot, target });
    }

    fn has_effect(&self, seat: usize, effect: EffectId) -> bool {
        self.hero(seat).effects.iter().any(|e| e.id == effect)
    }

    fn clear_events(&mut self) {
        for log in &mut self.events {
            log.clear();
        }
    }

    fn replay_records(&mut self) -> Vec<ReplayRecord> {
        let mut writer = ReplayWriter::buffered(None, false).expect("open buffered replay");
        writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
            info: self.info.clone(),
        }));
        for record in self.game.take_records() {
            writer.record(&record);
        }
        let (stats, buffers) = writer.finish_buffered();
        assert!(!stats.truncated, "fixture replay truncated");
        let bytes = buffers.expect("recorded replay bytes").replay;
        let last_tick = self.game.tick();
        let mut replay = ReplayPlayer::from_bytes(bytes);
        replay.advance_ticks(f64::from(last_tick));
        let mut records = Vec::new();
        for _ in 0..256 {
            records.extend(replay.poll_played(Duration::ZERO));
            if replay.finished() || replay.error().is_some() {
                break;
            }
        }
        assert!(
            replay.finished(),
            "replay did not finish cleanly: {:?} / {:?}",
            replay.status(),
            replay.error()
        );
        records
    }
}

fn east(dist: i32) -> Vec2 {
    ARENA + Vec2::from_ints(dist, 0)
}

fn ability_damage_events(
    events: &[(u32, EventKind)],
    ability: AbilityId,
    target: EntityId,
) -> Vec<(u32, i32)> {
    events
        .iter()
        .filter_map(|(tick, ev)| match *ev {
            EventKind::Damaged {
                inflictor: Some(Inflictor::Ability(id)),
                target: victim,
                amount,
                ..
            } if id == ability && victim == target => Some((*tick, amount)),
            _ => None,
        })
        .collect()
}

// ============================================================================
// S07-01: Dragon Knight Elder Dragon Form +350 ability cast range on all abilities
// ============================================================================

/// Dota 7.41–7.42a: Elder Dragon Form grants `+350` cast range to all abilities
/// (not items), raising Breathe Fire's cast range from 1000 to 1350.
#[test]
fn dragon_knight_elder_dragon_form_increases_breathe_fire_cast_range_by_350() {
    let mut m = Match::new(&[
        (Team::Radiant, HeroId::DRAGON_KNIGHT),
        (Team::Dire, HeroId::AXE),
    ]);
    m.place(0, ARENA);
    m.place(1, east(1200));
    m.cheat(0, Cheat::Levels { count: 17 });
    m.learn_to(0, AbilityId::BREATHE_FIRE, 4);
    m.learn_to(0, AbilityId::ELDER_DRAGON_FORM, 3);
    m.wait(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);

    let base_range = m.hero(0).abilities[usize::from(m.slot(0, AbilityId::BREATHE_FIRE).0)]
        .range
        .expect("Breathe Fire reports cast range");
    assert_eq!(base_range, 1000, "fixture baseline Breathe Fire range");

    m.cast(0, AbilityId::ELDER_DRAGON_FORM, Target::None);
    m.wait(2);
    assert!(m.has_effect(0, EffectId::ELDER_DRAGON_FORM));

    let dragon_range = m.hero(0).abilities[usize::from(m.slot(0, AbilityId::BREATHE_FIRE).0)]
        .range
        .expect("Breathe Fire reports cast range in Dragon Form");
    assert_eq!(
        dragon_range, 1350,
        "Elder Dragon Form must grant +350 cast range to Breathe Fire (1000 + 350 = 1350)"
    );
}

// ============================================================================
// S07-02: Dragon Knight Elder Dragon Form splash must not apply Wyrm's Wrath
// ============================================================================

/// Dota 7.41–7.42a: Red/Blue Dragon splash applies Corrosive Breath and Frost
/// Breath to secondary targets; other attack modifiers (including Wyrm's Wrath
/// bonus magical damage) affect only the primary target.
#[test]
fn dragon_knight_elder_dragon_splash_does_not_apply_wyrms_wrath_to_secondary_targets() {
    let mut m = Match::new(&[
        (Team::Radiant, HeroId::DRAGON_KNIGHT),
        (Team::Dire, HeroId::AXE),
        (Team::Dire, HeroId::SVEN),
    ]);
    m.place(0, ARENA);
    m.place(1, east(300));
    m.place(2, east(450));
    m.cheat(0, Cheat::Levels { count: 17 });
    m.learn_to(0, AbilityId::WYRMS_WRATH, 4);
    m.learn_to(0, AbilityId::ELDER_DRAGON_FORM, 2);
    m.wait(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);

    m.cast(0, AbilityId::ELDER_DRAGON_FORM, Target::None);
    m.wait(2);
    m.clear_events();

    let primary = m.handle(0, 1);
    let secondary = m.handle(0, 2);
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(primary),
        },
    );
    m.wait(45);

    let primary_wrath = ability_damage_events(&m.events[0], AbilityId::WYRMS_WRATH, primary);
    let secondary_wrath = ability_damage_events(&m.events[0], AbilityId::WYRMS_WRATH, secondary);
    assert!(
        !primary_wrath.is_empty(),
        "fixture: primary target must take Wyrm's Wrath magical damage"
    );
    assert!(
        secondary_wrath.is_empty(),
        "Elder Dragon Form splash must not deal Wyrm's Wrath magical damage to secondary targets, got {secondary_wrath:?}"
    );
}

// ============================================================================
// S07-03: Arc Warden Magnetic Field pulls and activates Bounty Runes
// ============================================================================

/// Dota 7.38–7.42a: Magnetic Field pulls all visible runes (including Bounty
/// and Water runes, not only Power runes) within `rune_pull_radius` (800) and
/// activates runes inside the field.
#[test]
fn arc_warden_magnetic_field_pulls_and_activates_bounty_rune() {
    let mut m = Match::new(&[
        (Team::Radiant, HeroId::ARC_WARDEN),
        (Team::Dire, HeroId::AXE),
    ]);
    m.cheat(0, Cheat::StartGame);
    m.cheat(0, Cheat::Levels { count: 5 });
    m.learn_to(0, AbilityId::MAGNETIC_FIELD, 4);

    // Spawn a Bounty Rune at the nearest bounty rune spot and move Arc Warden beside it.
    let bounty_spot = bota_core::map_of(DOTA_ID)
        .rune_spots
        .iter()
        .find(|spot| spot.kind == bota_core::RuneSpotKind::Jungle(Team::Radiant))
        .expect("Dota map has bounty rune spots")
        .at;
    m.place(0, bounty_spot + Vec2::from_ints(-450, 0));
    m.place(1, Vec2::from_ints(14000, 14000));
    m.cheat(
        0,
        Cheat::SpawnRune {
            kind: RuneKind::Bounty,
            at: bounty_spot,
        },
    );
    m.wait(4);

    let rune_before = m.views[0]
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Bounty)
        .expect("fixture spawned visible Bounty Rune");
    let start_pos = rune_before.pos;
    let field_center = m.hero(0).pos;
    let gold_before = m.views[0].players[0].gold;

    m.cast(0, AbilityId::MAGNETIC_FIELD, Target::Pos(field_center));
    m.wait(45);

    let moved_or_activated = match m.views[0].runes.iter().find(|r| r.kind == RuneKind::Bounty) {
        None => m.views[0].players[0].gold > gold_before,
        Some(rune) => rune.pos != start_pos,
    };
    assert!(
        moved_or_activated,
        "Magnetic Field within 800u must pull and/or activate a visible Bounty Rune (stayed fixed at {start_pos:?})"
    );
}

// ============================================================================
// S07-04: Arc Warden Flux must deal no phantom final tick after basic dispel
// ============================================================================

/// Dota 7.42a: Flux is basic-dispellable (`SPELL_DISPELLABLE_YES`). Once
/// dispelled in its final 0.5s window (after tick 11 at 5.5s, before 6.0s),
/// it must not fire a phantom final damage beat.
#[test]
fn arc_warden_flux_deals_no_damage_after_basic_dispel_in_final_interval() {
    let mut m = Match::new(&[
        (Team::Radiant, HeroId::ARC_WARDEN),
        (Team::Dire, HeroId::AXE),
    ]);
    m.place(0, ARENA);
    m.place(1, east(500));
    m.cheat(0, Cheat::Levels { count: 6 });
    m.learn_to(0, AbilityId::FLUX, 4);
    let lotus = m.give(1, "item_lotus_orb");
    m.wait(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);

    let foe = m.handle(0, 1);
    m.cast(0, AbilityId::FLUX, Target::Unit(foe));
    // Wait until Flux lands, then advance to 5.6s (168 ticks after application:
    // after the 11th 0.5s beat at 165 ticks, inside the final 0.5s before 180 ticks).
    let mut applied_at = None;
    for _ in 0..20 {
        m.wait(1);
        if m.has_effect(1, EffectId::FLUX_DEBUFF) {
            applied_at = Some(m.game.tick());
            break;
        }
    }
    assert!(applied_at.is_some(), "fixture applied FLUX_DEBUFF");
    m.wait(168);
    assert!(
        m.has_effect(1, EffectId::FLUX_DEBUFF),
        "fixture: Flux debuff still active before final-window dispel"
    );

    // Basic-dispel Flux via self-cast Lotus Orb, then watch for phantom damage.
    let self_dire = m.handle(1, 1);
    m.use_item(1, lotus, Target::Unit(self_dire));
    m.wait(1);
    assert!(
        !m.has_effect(1, EffectId::FLUX_DEBUFF),
        "fixture: Lotus Orb basic dispel removed FLUX_DEBUFF"
    );
    m.clear_events();
    m.wait(25);

    let phantom_hits = ability_damage_events(&m.events[0], AbilityId::FLUX, foe);
    assert!(
        phantom_hits.is_empty(),
        "Flux must deal zero damage after being basic-dispelled, got phantom hit(s) {phantom_hits:?}"
    );
}

// ============================================================================
// S07-06: Faceless Void Shard Time Dilation self-buff pauses in Chronosphere
// ============================================================================

/// Dota 7.41–7.42a: Both Time Dilation's enemy debuff and Faceless Void's
/// Aghanim's Shard self-buff (`TIME_DILATION_SELFBUFF`) pause their duration
/// while inside Chronosphere.
#[test]
fn faceless_void_shard_time_dilation_self_buff_pauses_in_chronosphere() {
    let mut m = Match::new(&[
        (Team::Radiant, HeroId::FACELESS_VOID),
        (Team::Dire, HeroId::AXE),
    ]);
    m.place(0, ARENA);
    m.place(1, east(200));
    m.cheat(0, Cheat::Levels { count: 17 });
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    m.learn_to(0, AbilityId::TIME_DILATION, 4);
    m.learn_to(0, AbilityId::CHRONOSPHERE, 3);
    m.wait(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);

    m.cast(0, AbilityId::TIME_DILATION, Target::None);
    m.wait(5);
    assert!(
        m.has_effect(0, EffectId::TIME_DILATION_SELFBUFF),
        "fixture: Shard Time Dilation self-buff active"
    );

    m.cast(0, AbilityId::CHRONOSPHERE, Target::Pos(ARENA));
    m.wait(12);
    assert!(
        m.has_effect(0, EffectId::CHRONOSPHERE_SELFBUFF),
        "fixture: Faceless Void inside own Chronosphere"
    );

    let left_before = m
        .hero(0)
        .effects
        .iter()
        .find(|e| e.id == EffectId::TIME_DILATION_SELFBUFF)
        .expect("self-buff present at Chrono entry")
        .ticks_left
        .expect("self-buff exposes ticks_left to own team");

    // Advance 60 ticks (2.0s) while remaining inside Chronosphere (rank 3 lasts 4.75s = 143 ticks).
    m.wait(60);
    assert!(
        m.has_effect(0, EffectId::CHRONOSPHERE_SELFBUFF),
        "fixture: still inside Chronosphere after 2s"
    );

    let left_after = m
        .hero(0)
        .effects
        .iter()
        .find(|e| e.id == EffectId::TIME_DILATION_SELFBUFF)
        .and_then(|e| e.ticks_left)
        .unwrap_or(0);
    assert_eq!(
        left_after, left_before,
        "Shard TIME_DILATION_SELFBUFF must pause inside Chronosphere (dropped from {left_before} to {left_after} over 60 ticks)"
    );
}

// ============================================================================
// S07-07: Largo Croak of Genius must not double-apply Magic Resistance
// ============================================================================

/// Dota 7.42a: Rank-4 Croak of Genius reverberates 40% of eligible spell
/// damage over 5 seconds as Magical damage. Mitigating target Magic Resistance
/// once (not twice) means total reverb damage over 5 seconds equals ~40% of the
/// initial landed spell damage regardless of how much Magic Resistance the
/// target wears.
#[test]
fn largo_croak_of_genius_reverberates_spell_damage_without_double_magic_resistance() {
    let mut m = Match::new(&[(Team::Radiant, HeroId::LARGO), (Team::Dire, HeroId::AXE)]);
    m.place(0, ARENA);
    m.place(1, east(300));
    m.cheat(0, Cheat::Levels { count: 14 });
    m.learn_to(0, AbilityId::CATCHY_LICK, 4);
    m.learn_to(0, AbilityId::CROAK_OF_GENIUS, 4);
    // Give target two Cloaks (~50%+ MR) so 1x MR vs 2x MR diverges sharply.
    m.give(1, "item_cloak");
    m.give(1, "item_cloak");
    m.wait(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);

    let self_rad = m.handle(0, 0);
    let foe = m.handle(0, 1);
    m.cast(0, AbilityId::CROAK_OF_GENIUS, Target::Unit(self_rad));
    m.wait(10);
    assert!(
        m.has_effect(0, EffectId::LARGO_CROAK_OF_GENIUS_BUFF),
        "fixture: Croak of Genius buff active"
    );

    m.clear_events();
    m.cast(0, AbilityId::CATCHY_LICK, Target::Unit(foe));
    // Wait full 5s reverb duration + cast/travel margin.
    m.wait(185);

    let initial: i32 = ability_damage_events(&m.events[0], AbilityId::CATCHY_LICK, foe)
        .into_iter()
        .map(|(_, amt)| amt)
        .sum();
    let reverb: i32 = ability_damage_events(&m.events[0], AbilityId::CROAK_OF_GENIUS, foe)
        .into_iter()
        .map(|(_, amt)| amt)
        .sum();
    assert!(initial > 0, "fixture: Catchy Lick landed damage");
    // Expected: 40% of initial landed damage (1x MR), with small rounding tolerance.
    // Under double-MR at ~50% MR, reverb drops to ~20% of initial instead of 40%.
    let expected = initial * 40 / 100;
    assert!(
        (reverb - expected).abs() <= 5,
        "Croak of Genius (40% reverb) must not double-apply MR: initial={initial}, expected reverb~={expected}, got {reverb}"
    );
}

// ============================================================================
// S07-08: Largo Shard Encore repeats Essence Distiller heal buff to Largo
// ============================================================================

/// Dota 7.42a: Largo's Aghanim's Shard Encore repeats any unit-targeted
/// friendly-hero buff Largo casts onto himself (when cast on an ally) or onto
/// the nearest allied hero (when cast on himself). Essence Distiller's allied
/// Soul Release heal buff (`ESSENCE_DISTILLER_HEAL`) is a unit-target friendly
/// hero buff and must repeat onto Largo.
#[test]
fn largo_shard_encore_repeats_essence_distiller_heal_to_largo() {
    let mut m = Match::new(&[
        (Team::Radiant, HeroId::LARGO),
        (Team::Radiant, HeroId::SVEN),
        (Team::Dire, HeroId::AXE),
    ]);
    m.place(0, ARENA);
    m.place(1, east(200));
    m.place(2, east(400));
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    let distiller = m.give(0, "item_essence_distiller");
    m.wait(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);

    // Kill enemy Axe within 1500u so Largo's empty Essence Distiller gains 2 charges.
    let axe = m.handle(0, 2);
    m.cheat(
        0,
        Cheat::Destroy {
            target: Target::Unit(axe),
        },
    );
    m.wait(2);
    let charges = m.hero(0).items[usize::from(distiller.0)]
        .expect("distiller present")
        .charges
        .unwrap_or(0);
    assert!(
        charges >= 1,
        "fixture: Essence Distiller gained charges on nearby enemy hero death"
    );

    let sven = m.handle(0, 1);
    m.use_item(0, distiller, Target::Unit(sven));
    m.wait(3);

    assert!(
        m.has_effect(1, EffectId::ESSENCE_DISTILLER_HEAL),
        "fixture: allied Sven received ESSENCE_DISTILLER_HEAL"
    );
    assert!(
        m.has_effect(0, EffectId::ESSENCE_DISTILLER_HEAL),
        "Largo with Aghanim's Shard Encore must also receive ESSENCE_DISTILLER_HEAL when casting Essence Distiller on an allied hero"
    );
}

// ============================================================================
// S07-09: Largo L20 Groovin' Armor Aura persists while Groovin' stacks linger
// ============================================================================

/// Dota 7.42a: Largo's Level 20 talent grants allies 50% of Largo's Groovin'
/// armor as an aura, and Groovin' stacks linger for 5 seconds after Amphibian
/// Rhapsody toggles off. Allies must keep the Groovin' Armor Aura while Largo's
/// Groovin' stacks linger.
#[test]
fn largo_groovin_armor_aura_persists_while_groovin_stacks_linger() {
    let mut m = Match::new(&[
        (Team::Radiant, HeroId::LARGO),
        (Team::Radiant, HeroId::SVEN),
        (Team::Dire, HeroId::AXE),
    ]);
    m.place(0, ARENA);
    m.place(1, east(200));
    m.place(2, east(1200));
    m.cheat(0, Cheat::Levels { count: 19 });
    m.learn_to(0, AbilityId::AMPHIBIAN_RHAPSODY, 3);
    // Learn L20 left talent (`special_bonus_unique_largo_6`: 50% Groovin' Armor Aura).
    m.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(4),
        },
    );
    m.wait(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);

    // Toggle Amphibian Rhapsody ON and strum Fight Song on beats to build Groovin' stacks
    // while waiting out Rhapsody's 1.5s (45-tick) toggle cooldown.
    m.cast(0, AbilityId::AMPHIBIAN_RHAPSODY, Target::None);
    m.wait(2);
    m.cast(0, AbilityId::LARGO_SONG_FIGHT_SONG, Target::None);
    m.wait(30);
    m.cast(0, AbilityId::LARGO_SONG_FIGHT_SONG, Target::None);
    m.wait(20);
    assert!(
        m.has_effect(0, EffectId::LARGO_GROOVIN),
        "fixture: Largo built Groovin' stacks"
    );
    assert!(
        m.has_effect(1, EffectId::LARGO_GROOVIN_ALLY_ARMOR),
        "fixture: nearby ally receives Groovin' Armor Aura during Rhapsody"
    );

    // Toggle Amphibian Rhapsody OFF; Groovin' stacks linger on Largo for 5 seconds (150 ticks).
    m.cast(0, AbilityId::AMPHIBIAN_RHAPSODY, Target::None);
    m.wait(30);
    assert!(
        m.has_effect(0, EffectId::LARGO_GROOVIN),
        "fixture: Largo's Groovin' stacks still linger 1s after ending Rhapsody"
    );
    assert!(
        m.has_effect(1, EffectId::LARGO_GROOVIN_ALLY_ARMOR),
        "nearby ally must keep Groovin' Armor Aura while Largo's Groovin' stacks still linger"
    );
}

// ============================================================================
// S07-10: Templar Assassin Psionic Projection is interrupted by Root
// ============================================================================

/// Dota 7.41e–7.42a: Templar Assassin's Psionic Projection
/// (`templar_assassin_trap_teleport`) is interrupted when TA is rooted during
/// its 2-second channel.
#[test]
fn templar_assassin_psionic_projection_is_interrupted_by_root() {
    let mut m = Match::new(&[
        (Team::Radiant, HeroId::TEMPLAR_ASSASSIN),
        (Team::Dire, HeroId::CRYSTAL_MAIDEN),
    ]);
    m.place(0, ARENA);
    m.place(1, east(350));
    m.cheat(0, Cheat::Levels { count: 17 });
    m.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    m.learn_to(0, AbilityId::PSIONIC_TRAP, 3);
    m.learn_to(1, AbilityId::FROSTBITE, 4);
    m.wait(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);

    // Plant a Psionic Trap 1400u away, then start channeling Psionic Projection to it.
    let trap_pos = ARENA + Vec2::from_ints(-1400, 0);
    m.cast(0, AbilityId::PSIONIC_TRAP, Target::Pos(trap_pos));
    m.wait(14);
    let start_pos = m.hero(0).pos;

    m.cast(0, AbilityId::PSIONIC_PROJECTION, Target::Pos(trap_pos));
    m.wait(15);
    assert!(
        m.hero(0).channel.is_some(),
        "fixture: TA is channeling Psionic Projection"
    );

    // Enemy Crystal Maiden casts Frostbite (Root) on TA midway through the 2s channel.
    let ta = m.handle(1, 0);
    m.cast(1, AbilityId::FROSTBITE, Target::Unit(ta));
    m.wait(75);

    let end_pos = m.hero(0).pos;
    let proj_slot = m.slot(0, AbilityId::PSIONIC_PROJECTION).0 as usize;
    let proj_cd = m.hero(0).abilities[proj_slot].cooldown_left;
    assert!(
        end_pos == start_pos && m.hero(0).channel.is_none() && proj_cd > 0,
        "Root (Frostbite) must immediately interrupt Psionic Projection leaving TA at {start_pos:?} with channel ended and ability on cooldown (end={end_pos:?}, channel={:?}, cd={proj_cd})",
        m.hero(0).channel
    );
}

// ============================================================================
// S07-11: Second stacking Templar Assassin Meld applies armor cut before damage
// ============================================================================

/// Dota 7.42a: Meld armor reduction stacks independently (`StackPolicy::Multiple`)
/// and is applied before the Meld strike's damage calculation. A second Meld
/// strike while the first `-8` armor debuff is still active must deal its
/// deterministic 200 physical bonus damage against `-16` total armor (strictly
/// more than the first strike against `-8`).
#[test]
fn templar_assassin_second_stacking_meld_applies_armor_cut_before_damage() {
    let mut m = Match::new(&[
        (Team::Radiant, HeroId::TEMPLAR_ASSASSIN),
        (Team::Dire, HeroId::AXE),
    ]);
    m.place(0, ARENA);
    m.place(1, east(180));
    m.cheat(0, Cheat::Levels { count: 14 });
    m.learn_to(0, AbilityId::MELD, 4);
    // Give target high armor (+20 via two Platemail) so -8 vs -16 armor produces a large delta.
    m.give(1, "item_platemail");
    m.give(1, "item_platemail");
    let refresher = m.give(0, "item_refresher");
    m.wait(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);

    let axe_armor_before = m.hero(1).armor;
    let axe = m.handle(0, 1);

    // First Meld strike (armor drops from base+20 by -8 before damage).
    m.cast(0, AbilityId::MELD, Target::None);
    m.wait(2);
    m.clear_events();
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe),
        },
    );
    let mut first_meld_bonus = None;
    for _ in 0..45 {
        m.wait(1);
        if let Some((_, amt)) = ability_damage_events(&m.events[0], AbilityId::MELD, axe)
            .into_iter()
            .next()
        {
            first_meld_bonus = Some(amt);
            break;
        }
    }
    let first_damage = first_meld_bonus.expect("fixture: first Meld bonus physical hit landed");
    m.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    assert!(
        m.has_effect(1, EffectId::MELD_ARMOR),
        "fixture: first Meld armor debuff active on target"
    );

    // Immediately refresh Meld via Refresher Orb and land a second stacking Meld strike.
    m.use_item(0, refresher, Target::None);
    m.wait(2);
    m.cast(0, AbilityId::MELD, Target::None);
    m.wait(2);
    m.clear_events();
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(axe),
        },
    );
    let mut second_meld_bonus = None;
    for _ in 0..45 {
        m.wait(1);
        if let Some((_, amt)) = ability_damage_events(&m.events[0], AbilityId::MELD, axe)
            .into_iter()
            .next()
        {
            second_meld_bonus = Some(amt);
            break;
        }
    }
    let second_damage = second_meld_bonus.expect("fixture: second Meld bonus physical hit landed");
    let meld_stacks = m
        .hero(1)
        .effects
        .iter()
        .filter(|e| e.id == EffectId::MELD_ARMOR)
        .count();
    assert_eq!(
        meld_stacks, 2,
        "fixture: both Meld armor debuffs stacked on target"
    );
    assert_eq!(
        m.hero(1).armor,
        axe_armor_before - Fixed::from_int(16),
        "two stacking L4 Meld strikes must reduce target armor by exact -16 (before={axe_armor_before:?}, after={:?})",
        m.hero(1).armor
    );
    // At ~22.3 armor, -8 armor (14.3 -> ~0.538x -> ~108 dmg) vs -16 armor (6.3 -> ~0.725x -> ~145 dmg)
    // raises the deterministic 200-damage Meld physical bonus hit by ~37 damage.
    assert!(
        second_damage >= first_damage + 25,
        "second stacking Meld strike must calculate damage with its own -8 armor cut applied first (first_meld_bonus={first_damage}, second_meld_bonus={second_damage})"
    );
}

// ============================================================================
// S07-12: Ursa can cast Earthshock in place while rooted
// ============================================================================

/// Dota 7.23f–7.42a: Earthshock has no `ROOT_DISABLES` behavior; when Ursa is
/// rooted, Earthshock can still be cast in place (without hopping forward),
/// dealing full AoE damage and slow.
#[test]
fn ursa_can_cast_earthshock_in_place_while_rooted() {
    let mut m = Match::new(&[
        (Team::Radiant, HeroId::URSA),
        (Team::Dire, HeroId::CRYSTAL_MAIDEN),
    ]);
    m.place(0, ARENA);
    m.place(1, east(200));
    m.cheat(0, Cheat::Levels { count: 7 });
    m.learn_to(0, AbilityId::EARTHSHOCK, 4);
    m.learn_to(1, AbilityId::FROSTBITE, 4);
    m.wait(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);

    let ursa = m.handle(1, 0);
    let cm = m.handle(0, 1);
    m.cast(1, AbilityId::FROSTBITE, Target::Unit(ursa));
    m.wait(12);
    assert!(
        m.has_effect(0, EffectId::FROSTBITE),
        "fixture: Ursa rooted by Frostbite"
    );

    let pos_before = m.hero(0).pos;
    m.clear_events();
    let slot = m.slot(0, AbilityId::EARTHSHOCK);
    let rejection = m.submit(
        0,
        None,
        Order::Cast {
            slot,
            target: Target::None,
        },
    );
    assert_eq!(
        rejection, None,
        "rooted Ursa must be allowed to cast Earthshock in place, got {rejection:?}"
    );
    m.wait(15);

    let hits = ability_damage_events(&m.events[0], AbilityId::EARTHSHOCK, cm);
    assert!(
        !hits.is_empty(),
        "rooted Earthshock must slam in place and damage nearby enemy"
    );
    assert_eq!(
        m.hero(0).pos,
        pos_before,
        "rooted Earthshock must not hop Ursa forward"
    );
}

// ============================================================================
// S07-13: Eldwurm's Edda scales from base Intelligence, not item Intelligence
// ============================================================================

/// Dota 7.41–7.42a: Consuming Eldwurm's Edda grants `+25%` of Winter Wyvern's
/// **base** Intelligence at consumption time. Carried Intelligence items (such
/// as Mystic Staff) must not inflate the permanent Intelligence granted.
#[test]
fn eldwurms_edda_scales_only_from_base_intelligence_not_item_intelligence() {
    let run = |with_staffs: bool| -> (Fixed, Fixed) {
        let mut m = Match::new(&[
            (Team::Radiant, HeroId::WINTER_WYVERN),
            (Team::Dire, HeroId::AXE),
        ]);
        m.place(0, ARENA);
        m.place(1, east(1200));
        m.cheat(0, Cheat::StartGame);
        m.learn_to(0, AbilityId::ARCTIC_BURN, 1);
        let base_int_before = m.hero(0).attributes.intelligence;
        let s1 = if with_staffs {
            Some(m.give(0, "item_mystic_staff"))
        } else {
            None
        };
        let s2 = if with_staffs {
            Some(m.give(0, "item_mystic_staff"))
        } else {
            None
        };
        m.cheat(0, Cheat::SetGameTime { seconds: 605 });
        m.wait(2);

        let slot = m.slot(0, AbilityId::ARCTIC_BURN);
        m.order(0, Order::ConsumeEdda { slot });
        m.wait(2);
        assert!(
            m.has_effect(0, EffectId::ELDWURMS_EDDA),
            "fixture: Eldwurm's Edda consumed"
        );
        // Drop both Mystic Staffs after consumption to compare pure post-Edda Intelligence.
        for item_slot in [s1, s2].into_iter().flatten() {
            m.order(
                0,
                Order::Put {
                    slot: item_slot,
                    target: Target::None,
                },
            );
        }
        m.wait(2);
        (base_int_before, m.hero(0).attributes.intelligence)
    };

    let (base_int, int_naked) = run(false);
    let (_, int_with_staffs) = run(true);
    let expected_bonus = Fixed::from_int((base_int * Fixed::from_ratio(25, 100)).to_int());
    assert_eq!(
        int_naked,
        base_int + expected_bonus,
        "Eldwurm's Edda must grant +25% of base Intelligence ({expected_bonus} over {base_int}), got {int_naked}"
    );
    assert_eq!(
        int_with_staffs, int_naked,
        "Eldwurm's Edda must scale from base Intelligence only; carrying 2x Mystic Staff (+50 item Int) inflated permanent Int from {int_naked} to {int_with_staffs}"
    );
}

// ============================================================================
// S07-15: Live vs Replay TeamProjector agree on ground zones lit by Essence Distiller
// ============================================================================

/// Replay contract: `TeamProjector` projecting the spectator `.brp` stream for
/// Radiant must match live `LocalMatch` Radiant `WorldView`. A dormant Essence
/// Distiller ground bottle provides 450u vision on the server, lighting enemy
/// ground zones (e.g. Alchemist Acid Spray) even after Radiant leaves unit sight.
#[test]
fn live_and_replay_team_views_agree_on_ground_zones_lit_by_essence_distiller_bottle() {
    let mut m = Match::recorded(&[
        (Team::Radiant, HeroId::LINA),
        (Team::Dire, HeroId::ALCHEMIST),
    ]);
    m.place(0, ARENA);
    m.place(1, east(250));
    m.learn_to(1, AbilityId::ACID_SPRAY, 4);
    let distiller = m.give(0, "item_essence_distiller");
    m.wait(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);

    // Charge Radiant's Essence Distiller by killing Alchemist once, then respawning him.
    let alch = m.handle(0, 1);
    m.cheat(
        0,
        Cheat::Destroy {
            target: Target::Unit(alch),
        },
    );
    m.wait(2);
    m.cheat(1, Cheat::Respawn);
    m.wait(2);

    // Radiant drops a dormant Essence Distiller bottle at bottle_spot (450u sight for 15s),
    // then teleports far away so ONLY the dormant bottle lights bottle_spot.
    let bottle_spot = east(500);
    m.use_item(0, distiller, Target::Pos(bottle_spot));
    m.wait(4);
    m.place(0, Vec2::from_ints(2000, 2000));
    // Place Dire Alchemist 800u past bottle_spot (outside 450u latch range, inside 900u cast range)
    // and cast Acid Spray centered on bottle_spot.
    m.place(1, bottle_spot + Vec2::from_ints(800, 0));
    m.wait(4);
    m.cast(1, AbilityId::ACID_SPRAY, Target::Pos(bottle_spot));
    m.wait(20);

    let check_tick = m.game.tick();
    let live_sees_zone = m.views[0]
        .ground_zones
        .iter()
        .any(|z| z.ability == AbilityId::ACID_SPRAY);
    assert!(
        live_sees_zone,
        "fixture: live Radiant view sees Dire Acid Spray lit by dormant Essence Distiller bottle"
    );

    let records = m.replay_records();
    let mut projector = TeamProjector::new(Team::Radiant);
    let mut replay_sees_zone = None;
    for record in &records {
        if let Some(ServerMsg::Snapshot { view }) = projector.project_record(record)
            && view.tick == check_tick
        {
            replay_sees_zone = Some(
                view.ground_zones
                    .iter()
                    .any(|z| z.ability == AbilityId::ACID_SPRAY),
            );
        }
    }
    assert_eq!(
        replay_sees_zone,
        Some(true),
        "TeamProjector replay view for Radiant must agree with live view and show the Acid Spray ground zone lit by Radiant's dormant Essence Distiller bottle"
    );
}
