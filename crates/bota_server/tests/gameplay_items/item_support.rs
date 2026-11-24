//! End-to-end wire smoke tests for support items over `LocalMatch` snapshots and event streams.
//! Pure mechanical coverage lives in `crate::game::tests::item_support`.

use bota_core::rules;
use bota_proto::{
    Cheat, DamageKind, EventKind, Inflictor, ItemId, ItemSlot, MapId, Order, OutgoingOrder,
    RuneKind, RuneSet, ServerMsg, SlotId, StatusFlags, Target, Team, Vec2, WorldView,
};
use bota_server::{
    game::{MatchConfig, OrderDelay},
    local::LocalMatch,
};

struct WireMatch {
    game: LocalMatch,
    views: Vec<WorldView>,
    facts: Vec<Vec<EventKind>>,
}

impl WireMatch {
    fn new(runes: RuneSet) -> Self {
        let cfg = MatchConfig {
            immortal_heroes: true,
            runes,
            ..crate::common::match_config(MapId(2), &[Team::Radiant, Team::Radiant, Team::Dire])
        };
        let (game, streams) = LocalMatch::new(&cfg, &[OrderDelay::NONE; 3]).unwrap();
        let mut m = Self {
            game,
            views: extract_views(&streams),
            facts: extract_facts(&streams),
        };
        m.cheat(0, Cheat::CreepSpawning { on: false });
        m.cheat(0, Cheat::AllVision { on: true });
        for (seat, (x, y)) in [(8000, 5000), (7800, 5000), (8600, 5000)]
            .into_iter()
            .enumerate()
        {
            m.teleport(seat, Vec2::from_ints(x, y));
        }
        m.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
        m
    }

    fn order(&mut self, seat: usize, order: Order) {
        let tick = self.game.tick();
        let out = [OutgoingOrder {
            seq: tick,
            seen: tick,
            unit: None,
            order,
            queue: false,
        }];
        let mut orders: [&[OutgoingOrder]; 3] = [&[], &[], &[]];
        orders[seat] = &out;
        let streams = self.game.step(&orders).unwrap();
        self.views = extract_views(&streams);
        self.facts = extract_facts(&streams);
        assert!(
            !streams[seat]
                .iter()
                .any(|m| matches!(m, ServerMsg::OrderRejected { .. }))
        );
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.order(seat, Order::Cheat { cheat });
    }

    fn teleport(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
        self.order(
            seat,
            Order::Move {
                target: Target::None,
            },
        );
    }

    fn advance(&mut self, ticks: u32) {
        for _ in 0..ticks {
            let streams = self.game.step(&[&[], &[], &[]]).unwrap();
            self.views = extract_views(&streams);
            self.facts = extract_facts(&streams);
        }
    }

    fn give(&mut self, seat: usize, key: &str) {
        self.cheat(seat, Cheat::Item { item: item(key) });
        self.advance(1);
    }

    fn use_first(&mut self, seat: usize) {
        self.order(
            seat,
            Order::Use {
                slot: ItemSlot(0),
                target: Target::None,
            },
        );
    }

    fn hero(&self, seat: usize) -> &bota_proto::UnitView {
        let hero = self.game.hero_of(seat).unwrap();
        let handle = self.game.handle_of(seat, hero).unwrap();
        self.views[seat].unit(handle).unwrap()
    }
}

fn item(key: &str) -> ItemId {
    bota_core::ITEMS.iter().find(|d| d.key == key).unwrap().id
}

fn src(key: &str, value: &str) -> i32 {
    bota_core::item_def(item(key))
        .unwrap()
        .value(value)
        .unwrap()[0]
        .int()
}

fn extract_facts(streams: &[Vec<ServerMsg>]) -> Vec<Vec<EventKind>> {
    streams
        .iter()
        .map(|s| {
            s.iter()
                .find_map(|m| match m {
                    ServerMsg::Events { events, .. } => Some(events.clone()),
                    _ => None,
                })
                .unwrap_or_default()
        })
        .collect()
}

fn extract_views(streams: &[Vec<ServerMsg>]) -> Vec<WorldView> {
    streams
        .iter()
        .map(|s| {
            s.iter()
                .find_map(|m| match m {
                    ServerMsg::Snapshot { view } => Some(view.clone()),
                    _ => None,
                })
                .unwrap()
        })
        .collect()
}

#[test]
fn wire_support_aura_barrier_and_lockout_project_through_snapshots() {
    let mut g = WireMatch::new(RuneSet::NONE);
    let mr = g.hero(1).magic_resist;
    g.give(0, "item_pipe");
    g.give(1, "item_pipe");
    assert!(g.hero(1).magic_resist > mr);

    g.use_first(0);
    let pipe = item("item_pipe");
    let def = bota_core::item_def(pipe).unwrap();
    let barrier = g
        .hero(1)
        .effects
        .iter()
        .find(|e| e.inflictor == Some(Inflictor::Item(pipe)) && e.stacks.is_some())
        .cloned()
        .unwrap();
    assert_eq!(
        barrier.stacks,
        Some(src("item_pipe", "barrier_block") as u32)
    );
    let timer = g
        .hero(1)
        .effects
        .iter()
        .find(|e| e.id == def.modifiers[2].effect)
        .unwrap();
    assert_eq!(
        timer.ticks_left,
        Some(def.cooldown - rules::TICKS_PER_SECOND)
    );

    let hp = g.hero(1).hp;
    let dmg = Cheat::Damage {
        target: Target::None,
        amount: 100,
        kind: DamageKind::Magical,
    };
    g.cheat(1, dmg);
    let after = g
        .hero(1)
        .effects
        .iter()
        .find(|e| e.id == barrier.id)
        .unwrap();
    assert!(after.stacks.unwrap() < barrier.stacks.unwrap() && g.hero(1).hp == hp);

    let left = after.ticks_left.unwrap();
    g.use_first(1);
    let locked = g
        .hero(1)
        .effects
        .iter()
        .find(|e| e.id == barrier.id)
        .unwrap();
    assert!(locked.ticks_left.unwrap() < left);
}

#[test]
fn wire_support_heal_and_mana_restoration_emit_events_without_empty_facts() {
    let mut g = WireMatch::new(RuneSet::NONE);
    g.give(0, "item_guardian_greaves");
    g.cheat(
        1,
        Cheat::SetPools {
            health: 25,
            mana: 0,
        },
    );
    let (hp, mana, ally) = (g.hero(1).hp, g.hero(1).mana, g.hero(1).id);
    g.use_first(0);
    assert!(g.hero(1).hp - hp >= src("item_guardian_greaves", "replenish_health"));
    assert!(g.hero(1).mana - mana >= src("item_guardian_greaves", "replenish_mana") - 1);
    assert!(g.facts[1].iter().any(|e| matches!(
        e,
        EventKind::Healed { target, amount, mana, inflictor: Some(Inflictor::Item(u)), .. }
        if *target == ally && *amount > 0 && *mana > 0 && *u == item("item_guardian_greaves")
    )));

    for seat in 0..3 {
        g.cheat(
            seat,
            Cheat::SetPools {
                health: 100,
                mana: 100,
            },
        );
    }
    g.cheat(0, Cheat::Refresh);
    g.use_first(0);
    assert!(g.facts.iter().flatten().all(|f| !matches!(
        f,
        EventKind::Healed {
            amount: 0,
            mana: 0,
            ..
        }
    )));
}

#[test]
fn wire_fog_and_invisibility_filter_item_events_and_never_emit_retired_state() {
    let mut g = WireMatch::new(RuneSet::of(RuneKind::Invisibility));
    g.give(0, "item_radiance");

    let at = bota_core::map_of(MapId(2)).rune_spots[0].at;
    g.teleport(0, at);
    g.cheat(
        0,
        Cheat::SpawnRune {
            kind: RuneKind::Invisibility,
            at,
        },
    );
    g.advance(1);
    if let Some(r) = g.views[0]
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Invisibility)
        .copied()
    {
        g.order(
            0,
            Order::Take {
                target: Target::Unit(r.id),
            },
        );
        g.advance(10);
    }
    g.teleport(0, Vec2::from_ints(8000, 5000));
    g.cheat(0, Cheat::AllVision { on: false });
    g.advance(bota_core::INVISIBILITY_FADE_TICKS + 1);
    assert_ne!(g.hero(0).statuses.bits & StatusFlags::INVISIBLE, 0);
    assert!(!g.views[2].units.iter().any(|u| u.owner == Some(SlotId(0))));

    g.use_first(0);
    assert_ne!(g.hero(0).statuses.bits & StatusFlags::INVISIBLE, 0);
    assert!(
        !g.facts[2].iter().any(
            |e| matches!(e, EventKind::ItemUsed { item: u, .. } if *u == item("item_radiance"))
        )
    );

    g.teleport(
        0,
        bota_core::fountain_pos(bota_core::map_of(MapId(2)), Team::Radiant),
    );
    for _ in 0..3 {
        g.advance(1);
        for facts in [&g.facts[0], &g.facts[2]] {
            assert!(
                !facts
                    .iter()
                    .any(|f| matches!(f, EventKind::RetiredItemState { .. }))
            );
        }
    }
}
