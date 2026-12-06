//! `UnitView::barriers`: the typed damage barriers a unit wears, told with the effect that shows
//! them, in the live views of both sides, in the replay's projection and under fog.

use bota_core::{BarrierKind as Tier, Dispel, EffectAudience, ModifierKind, effect_def};
use bota_proto::{
    BarrierKind, BarrierView, Cheat, DamageKind, EffectId, HeroId, Inflictor, ItemId, Order,
    ReplayRecord, ServerMsg, SlotId, Target, Team, UnitView, Vec2,
};
use bota_replay::project::TeamProjector;
use bota_server::game::{Entity, ItemStack, Modifier, NeutralSlot};

use crate::harness::{ContractHarness, config_solo_mid, pick};

const TICKS: u32 = 900;
const PIPE: ItemId = ItemId(142);

fn arena(recorded: bool) -> (ContractHarness, Entity, Entity) {
    let picks = vec![
        pick(0, Team::Radiant, HeroId::PUDGE),
        pick(1, Team::Dire, HeroId::AXE),
    ];
    let cfg = config_solo_mid(picks, true);
    let mut h = if recorded {
        ContractHarness::new_recorded(cfg)
    } else {
        ContractHarness::new(cfg)
    };
    let mid = Vec2::from_ints(7500, 7500);
    h.cheat(0, Cheat::AllVision { on: true });
    for seat in [0, 1] {
        h.cheat(seat, Cheat::Levels { count: 18 });
        let at = mid + Vec2::from_ints(seat as i32 * 110, 0);
        h.cheat(seat, Cheat::Teleport { at });
    }
    let (own, foe) = (h.local.hero_of(0).unwrap(), h.local.hero_of(1).unwrap());
    (h, own, foe)
}

/// The first effect the wire has with this audience that nothing hides.
fn effect_told_to(audience: EffectAudience) -> EffectId {
    (0..4096)
        .map(EffectId)
        .find(|&id| {
            effect_def(id)
                .is_some_and(|def| def.audience == audience && !def.hidden && !def.harmful)
        })
        .expect("an effect with that audience")
}

fn barrier(effect: EffectId, kind: Tier, remaining: i32) -> ModifierKind {
    ModifierKind::Barrier {
        effect,
        dispel: Dispel::Unstated,
        kind,
        remaining,
    }
}

fn put(h: &mut ContractHarness, bearer: Entity, source: Entity, kind: ModifierKind) {
    let modifier = Modifier::new(kind, Some(source), Some(Inflictor::Item(PIPE)), Some(TICKS));
    h.local.world_mut().put_modifier(bearer, modifier);
}

fn unit_of(h: &ContractHarness, seat: usize, bearer: Entity) -> Option<&UnitView> {
    h.seat_view(seat).unit(h.handle_of(seat, bearer)?)
}

fn barriers_of(h: &ContractHarness, seat: usize, bearer: Entity) -> Vec<BarrierView> {
    unit_of(h, seat, bearer)
        .expect("the bearer is in the view")
        .barriers
        .clone()
}

/// A barrier is told with the effect that shows it: the effect is in the same view.
fn assert_each_barrier_has_its_effect(unit: &UnitView, context: &str) {
    for barrier in &unit.barriers {
        if let Some(effect) = barrier.effect {
            assert!(
                unit.effects.iter().any(|shown| shown.id == effect),
                "{context}: a barrier of {effect:?} is told without its effect"
            );
        }
        assert!(barrier.remaining > 0, "{context}: {barrier:?}");
        assert!(
            barrier.maximum >= barrier.remaining,
            "{context}: {barrier:?}"
        );
    }
}

fn typed_trio(h: &mut ContractHarness, own: Entity, foe: Entity) -> [EffectId; 3] {
    let effects = [
        EffectId::PAVISE_SHIELD,
        EffectId::WARCRY_BARRIER,
        EffectId::RUNE_SHIELD,
    ];
    put(h, foe, own, barrier(effects[0], Tier::Physical, 300));
    put(h, foe, own, barrier(effects[1], Tier::Magical, 200));
    put(h, foe, own, ModifierKind::RuneShield { left: 500 });
    effects
}

fn row(kind: BarrierKind, remaining: u32, maximum: u32, effect: EffectId) -> BarrierView {
    BarrierView {
        kind,
        remaining,
        maximum,
        effect: Some(effect),
        inflictor: Some(Inflictor::Item(PIPE)),
    }
}

#[test]
fn barriers_of_every_kind_are_told_apart_with_their_figures_to_both_sides() {
    let (mut h, own, foe) = arena(false);
    let [physical, magical, all] = typed_trio(&mut h, own, foe);
    h.step_idle(2);
    let expected = [
        row(BarrierKind::Physical, 300, 300, physical),
        row(BarrierKind::Magical, 200, 200, magical),
        row(BarrierKind::All, 500, 500, all),
    ];
    for seat in [0, 1] {
        assert_eq!(barriers_of(&h, seat, foe), expected, "seat {seat}");
        assert_each_barrier_has_its_effect(unit_of(&h, seat, foe).unwrap(), "trio");
        assert!(
            barriers_of(&h, seat, own).is_empty(),
            "seat {seat}: the other hero wears none"
        );
    }
}

#[test]
fn damage_wears_the_barrier_of_its_kind_down_and_a_spent_one_goes() {
    let (mut h, own, foe) = arena(false);
    let [physical, magical, all] = typed_trio(&mut h, own, foe);
    let hit = |h: &mut ContractHarness, amount, kind| {
        h.local
            .world_mut()
            .push_hit(Some(own), foe, amount, kind, None);
        h.step_idle(1);
    };
    hit(&mut h, 100, DamageKind::Pure);
    for seat in [0, 1] {
        let told = barriers_of(&h, seat, foe);
        assert_eq!(
            told[2],
            row(BarrierKind::All, 400, 500, all),
            "seat {seat}: pure damage"
        );
        assert_eq!(
            told[0].remaining, 300,
            "seat {seat}: nothing physical was dealt"
        );
        assert_eq!(
            told[1].remaining, 200,
            "seat {seat}: nothing magical was dealt"
        );
    }
    hit(&mut h, 120, DamageKind::Magical);
    for seat in [0, 1] {
        let told = barriers_of(&h, seat, foe);
        assert_eq!(told[0].remaining, 300, "seat {seat}");
        assert!(
            (1..200).contains(&told[1].remaining) && told[1].maximum == 200,
            "seat {seat}: {:?}",
            told[1]
        );
        assert_eq!(
            told[2].remaining, 400,
            "seat {seat}: a magical barrier takes it first"
        );
    }
    hit(&mut h, 500, DamageKind::Physical);
    for seat in [0, 1] {
        let told = barriers_of(&h, seat, foe);
        assert!(
            told.iter()
                .all(|barrier| barrier.kind != BarrierKind::Physical),
            "seat {seat}: the spent physical barrier is gone: {told:?}"
        );
        assert!(
            told.iter().all(|barrier| barrier.effect != Some(physical)),
            "seat {seat}"
        );
        let all_left = told.iter().find(|barrier| barrier.effect == Some(all));
        assert!(
            all_left.is_some_and(|barrier| barrier.remaining < 400 && barrier.maximum == 500),
            "seat {seat}: what the physical barrier could not take went to the universal one: {told:?}"
        );
        assert!(
            told.iter().any(|barrier| barrier.effect == Some(magical)),
            "seat {seat}: the magical barrier stands: {told:?}"
        );
        assert_each_barrier_has_its_effect(unit_of(&h, seat, foe).unwrap(), "worn down");
    }
}

#[test]
fn a_barrier_whose_effect_only_the_wearers_side_is_told_stays_off_the_other_side() {
    let (mut h, own, foe) = arena(true);
    let private = effect_told_to(EffectAudience::WearerSide);
    put(&mut h, foe, own, barrier(private, Tier::All, 250));
    h.step_idle(2);
    let wearer = unit_of(&h, 1, foe).unwrap();
    assert_eq!(
        barriers_of(&h, 1, foe),
        [row(BarrierKind::All, 250, 250, private)],
        "the wearer's side is told"
    );
    assert_each_barrier_has_its_effect(wearer, "wearer");
    let opponent = unit_of(&h, 0, foe).unwrap();
    assert!(
        opponent.effects.iter().all(|effect| effect.id != private),
        "the effect is private"
    );
    assert!(
        opponent.barriers.is_empty(),
        "so its barrier is too: {:?}",
        opponent.barriers
    );
    let records = h.local.take_records();
    let projected = replayed_foe(&records, Team::Radiant).expect("the foe is in the projection");
    assert!(projected.barriers.is_empty());
    let own_side = replayed_foe(&records, Team::Dire).expect("the foe is in its own projection");
    assert_eq!(own_side.barriers, barriers_of(&h, 1, foe));
}

fn replayed_foe(records: &[ReplayRecord], team: Team) -> Option<UnitView> {
    let mut replay = TeamProjector::new(team);
    let view = records
        .iter()
        .filter_map(|record| match replay.project_record(record)? {
            ServerMsg::Snapshot { view } => Some(view),
            _ => None,
        })
        .last()
        .expect("the replay has a projected snapshot");
    view.units
        .iter()
        .find(|unit| unit.hero == Some(HeroId::AXE))
        .cloned()
}

#[test]
fn the_team_replay_projects_barriers_as_the_live_views_tell_them() {
    let (mut h, own, foe) = arena(true);
    typed_trio(&mut h, own, foe);
    h.step_idle(2);
    h.local
        .world_mut()
        .push_hit(Some(own), foe, 100, DamageKind::Pure, None);
    h.step_idle(3);
    let live = [0, 1].map(|seat| barriers_of(&h, seat, foe));
    assert_eq!(live[0].len(), 3);
    assert_eq!(live[0][2].remaining, 400);
    let records = h.local.take_records();
    for (team, told) in [(Team::Radiant, &live[0]), (Team::Dire, &live[1])] {
        let projected = replayed_foe(&records, team).expect("the foe is in the projection");
        assert_eq!(&projected.barriers, told, "{team:?}");
    }
}

#[test]
fn a_pipe_of_insight_puts_a_magical_barrier_with_its_full_size_on_its_user() {
    let (mut h, _, foe) = arena(false);
    h.cheat(1, Cheat::Item { item: PIPE });
    let slot = unit_of(&h, 1, foe)
        .unwrap()
        .items
        .iter()
        .position(|held| held.is_some_and(|held| held.id == PIPE))
        .expect("the Pipe is held");
    h.step_orders(&[(
        1,
        None,
        Order::Use {
            slot: bota_proto::ItemSlot(slot as u8),
            target: Target::None,
        },
    )]);
    h.step_idle(10);
    let size = bota_core::item_def(PIPE)
        .expect("the Pipe is in the catalogue")
        .value_int("barrier_block") as u32;
    for seat in [0, 1] {
        let told = barriers_of(&h, seat, foe);
        let [pipe] = told.as_slice() else {
            panic!("seat {seat} is told {told:?}");
        };
        assert_eq!(pipe.kind, BarrierKind::Magical, "seat {seat}");
        assert_eq!((pipe.remaining, pipe.maximum), (size, size), "seat {seat}");
        assert_eq!(pipe.inflictor, Some(Inflictor::Item(PIPE)), "seat {seat}");
        assert_each_barrier_has_its_effect(unit_of(&h, seat, foe).unwrap(), "Pipe");
    }
}

#[test]
fn a_safety_bubble_is_a_barrier_that_only_its_carriers_side_is_told() {
    const BUBBLE: ItemId = ItemId(183);
    let picks = vec![
        pick(0, Team::Radiant, HeroId::PUDGE),
        pick(1, Team::Dire, HeroId::AXE),
    ];
    let mut cfg = config_solo_mid(picks, true);
    cfg.neutral_items = true;
    let mut h = ContractHarness::new_recorded(cfg);
    h.cheat(0, Cheat::AllVision { on: true });
    let (own, foe) = (h.local.hero_of(0).unwrap(), h.local.hero_of(1).unwrap());
    let enchantment = bota_core::item_by_key("item_enhancement_quickened").expect("an enchantment");
    {
        let world = h.local.world_mut();
        world.inventory.get_mut(foe).expect("a bag").neutral = Some(NeutralSlot {
            artifact: ItemStack::granted(BUBBLE, SlotId(1), 0, 1),
            enchantment: ItemStack::granted(enchantment, SlotId(1), 0, 1),
            tier: 4,
        });
        world.settle();
    }
    h.step_idle(5);
    let told = barriers_of(&h, 1, foe);
    let [bubble] = told.as_slice() else {
        panic!("the carrier's side is told one barrier: {told:?}");
    };
    assert_eq!(bubble.kind, BarrierKind::All);
    assert_eq!(bubble.effect, None, "no effect shows it");
    assert_eq!(bubble.inflictor, Some(Inflictor::Item(BUBBLE)));
    assert_eq!(bubble.remaining, bubble.maximum, "it comes full");
    let full = bubble.maximum;
    assert!(full > 0);
    assert!(
        barriers_of(&h, 0, foe).is_empty(),
        "the other side is told none"
    );
    h.local
        .world_mut()
        .push_hit(Some(own), foe, 40, DamageKind::Pure, None);
    h.step_idle(2);
    let worn = barriers_of(&h, 1, foe);
    assert_eq!(worn.len(), 1);
    assert_eq!(worn[0].maximum, full);
    assert!(worn[0].remaining < full, "the hit wore it down: {worn:?}");
    assert!(barriers_of(&h, 0, foe).is_empty());
    let records = h.local.take_records();
    let wearer = replayed_foe(&records, Team::Dire).expect("the foe is in its own projection");
    assert_eq!(wearer.barriers, worn);
    let opponent = replayed_foe(&records, Team::Radiant).expect("the foe is in sight");
    assert!(opponent.barriers.is_empty());
}
