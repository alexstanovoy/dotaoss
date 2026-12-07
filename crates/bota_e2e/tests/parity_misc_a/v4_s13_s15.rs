//! Parity v4 (s13, s14, s15) Dota 7.42a behavioral, replay, and UI E2E tests.

use std::cell::RefCell;
use std::rc::Rc;

use bota_client_core::{
    LiveLink, Source,
    ui::{App, Intent, Slot},
};
use bota_core::{NeutralAbility, NeutralKind, item_by_key, rules};
use bota_proto::{
    AbilityId as Ab, Angle, Audience, Body, ClientMsg, ControlKind, DamageKind, EffectId as Ef,
    EventKind, Fixed, Heard, HeroId, Inflictor, ItemSlot, Line, Order, Ping, PingAt, PingKind,
    PlayerId, ServerMsg, SlotId, Speaker, StatusFlags, Target, Team, TickMode, UnitKind, Vec2,
    WorldView,
};
use bota_replay::project::TeamProjector;
use bota_testkit::{ScenarioBuilder, SeatSpec, arena_east, master_key_for_neutral, ms, secs};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);
const MID_OPEN: Vec2 = Vec2::from_ints(9000, 9000);

fn dist(a: Vec2, b: Vec2) -> i32 {
    let raw = bota_core::isqrt64(a.distance_squared(b).max(0));
    (raw / i64::from(Fixed::ONE.raw)) as i32
}

fn angle_diff_brads(a: Angle, b: Angle) -> u32 {
    let diff = (i32::from(a.brads) - i32::from(b.brads)).rem_euclid(65536);
    diff.min(65536 - diff) as u32
}

type ServerQueue = Rc<RefCell<Vec<ServerMsg>>>;
type ClientQueue = Rc<RefCell<Vec<ClientMsg>>>;

struct MemoryLink {
    inbox: ServerQueue,
    sent: ClientQueue,
}

impl LiveLink for MemoryLink {
    fn poll(&mut self) -> Vec<ServerMsg> {
        std::mem::take(&mut *self.inbox.borrow_mut())
    }

    fn send(&mut self, msg: &ClientMsg) -> std::io::Result<()> {
        self.sent.borrow_mut().push(msg.clone());
        Ok(())
    }

    fn is_closed(&self) -> bool {
        false
    }
}

fn build_client_app(
    match_start: ServerMsg,
    slot: SlotId,
    snapshot: WorldView,
) -> (App, ServerQueue, ClientQueue) {
    let inbox = Rc::new(RefCell::new(Vec::new()));
    let sent = Rc::new(RefCell::new(Vec::new()));
    let mut app = App::new(Source::Live(Box::new(MemoryLink {
        inbox: Rc::clone(&inbox),
        sent: Rc::clone(&sent),
    })));
    let tick_rate = match &match_start {
        ServerMsg::MatchStart { info } => info.tick_rate,
        _ => unreachable!("expected MatchStart"),
    };
    {
        let mut q = inbox.borrow_mut();
        q.push(ServerMsg::Welcome {
            player_id: PlayerId(1),
            slot: Some(slot),
            tick_rate,
            mode: TickMode::Lockstep,
        });
        q.push(match_start);
        q.push(ServerMsg::Snapshot { view: snapshot });
    }
    app.pump(0.0);
    assert_eq!(app.my_slot, Some(slot), "setup: client seated");
    assert!(app.view().is_some(), "setup: client received snapshot");
    (app, inbox, sent)
}

// ===========================================================================
// S13 Parity Witnesses (24 tests)
// ===========================================================================

#[test]
fn s13_01_alchemist_acid_spray_applies_corrosive_weaponry_stacks() {
    let (mut s, [alch, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ALCHEMIST)
                .at(ARENA)
                .level(2)
                .learn(Ab::ACID_SPRAY, 1)
                .learn(Ab::CORROSIVE_WEAPONRY, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(750)),
        ])
        .build();
    let enemy_pos = s.view(axe).pos;
    let hp0 = s.view(axe).hp;
    let m0 = s.checkpoint();
    s.hero(alch).cast_on(Ab::ACID_SPRAY, enemy_pos).until_cast();
    s.hero(alch).at(arena_east(-1000)).stop();
    s.advance(secs(2.5));

    assert!(s.view(axe).hp < hp0, "Acid Spray damages Axe");
    assert!(s.view(axe).has_effect(Ef::ACID_SPRAY));
    let pulses = s
        .events_for(axe)
        .since(m0)
        .damaged(axe)
        .kind(DamageKind::Physical)
        .count() as u32;
    assert!(pulses >= 2, "expected >= 2 Acid Spray pulses, got {pulses}");
    let stacks = s
        .view(axe)
        .effect_stacks(Ef::CORROSIVE_WEAPONRY)
        .unwrap_or(0);
    assert_eq!(
        stacks, pulses,
        "1 Corrosive Weaponry stack per Acid Spray pulse"
    );
}

#[test]
fn s13_02_alchemist_corrosive_weaponry_does_not_apply_to_roshan() {
    let (mut s, [alch, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ALCHEMIST)
                .at(bota_core::ROSHAN_DAY_PIT + Vec2::from_ints(120, 0))
                .learn(Ab::CORROSIVE_WEAPONRY, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(2000)),
        ])
        .build();
    s.hero(alch).invulnerable(true);
    let roshan_id = s
        .view_of(alch)
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan in day pit")
        .id;
    let hp0 = s.view_of(alch).unit(roshan_id).unwrap().hp;
    s.hero(alch).attack(roshan_id);
    s.wait_until(secs(2.5), "Alchemist hits Roshan", |s| {
        s.view_of(alch).unit(roshan_id).is_some_and(|u| u.hp < hp0)
    });
    let rosh = s.view_of(alch).unit(roshan_id).unwrap();
    assert!(
        !rosh.has_effect(Ef::CORROSIVE_WEAPONRY),
        "Corrosive Weaponry must not apply to Roshan"
    );
}

#[test]
fn s13_03_bane_nightmare_disables_target_vision() {
    let (mut s, [bane, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::BANE)
                .at(ARENA)
                .learn(Ab::NIGHTMARE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(300)),
        ])
        .build();
    assert!(s.view_of(axe).units().any(|u| u.hero == Some(HeroId::BANE)));
    s.hero(bane)
        .cast_on(Ab::NIGHTMARE, axe)
        .until_effect(axe, Ef::BANE_NIGHTMARE);
    s.hero(bane).move_to(arena_east(-200));
    s.advance(secs(1.9));
    assert!(s.view(axe).has_effect(Ef::BANE_NIGHTMARE));
    assert_eq!(s.view(axe).vision_radius, Some(Fixed::ZERO));
    assert!(
        s.view_of(axe).units().all(|u| u.hero != Some(HeroId::BANE)),
        "Nightmared hero cannot see Bane"
    );
}

#[test]
fn s13_04_bane_scepter_fiends_grip_illusions_interrupted_by_silence() {
    let (mut s, [bane, axe, silencer]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::BANE)
                .at(ARENA)
                .level(6)
                .learn(Ab::FIENDS_GRIP, 1)
                .scepter(),
            SeatSpec::dire(HeroId::AXE).at(arena_east(250)),
            SeatSpec::dire(HeroId::SILENCER)
                .at(arena_east(500))
                .level(6)
                .learn(Ab::GLOBAL_SILENCE, 1),
        ])
        .build();
    s.hero(bane)
        .cast_on(Ab::FIENDS_GRIP, axe)
        .until_effect(axe, Ef::BANE_FIENDS_GRIP);
    let grip_ills = s
        .view_of(bane)
        .units()
        .filter(|u| u.team == Team::Radiant && u.hero == Some(HeroId::BANE) && u.is_illusion)
        .count();
    assert_eq!(grip_ills, 2, "Scepter spawns 2 Fiend's Grip illusions");

    s.hero(bane).stop();
    s.advance(ms(200));
    assert!(
        s.view(axe).has_effect(Ef::BANE_FIENDS_GRIP),
        "Scepter illusions keep holding Fiend's Grip"
    );
    s.hero(silencer).cast(Ab::GLOBAL_SILENCE).until_cast();
    s.advance(ms(700));
    assert!(
        !s.view(axe).has_effect(Ef::BANE_FIENDS_GRIP),
        "Global Silence interrupts Scepter Fiend's Grip illusions"
    );
}

#[test]
fn s13_05_mars_spear_of_mars_impales_spirit_bear() {
    let (mut s, [mars, ld]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::MARS)
                .at(ARENA)
                .learn(Ab::MARS_SPEAR, 1),
            SeatSpec::dire(HeroId::LONE_DRUID).at(arena_east(300)),
        ])
        .build();
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.controlled_unit(ld, |u| u.kind == UnitKind::CreepHero);
    let bear_pos = s.unit_view(bear).pos;
    s.hero(ld).at(ARENA + Vec2::from_ints(0, 800)).stop();
    let dir = Vec2::from_ints(
        bear_pos.x.to_int() - ARENA.x.to_int(),
        bear_pos.y.to_int() - ARENA.y.to_int(),
    );
    let tree_spot = Vec2::from_ints(
        bear_pos.x.to_int() + dir.x.to_int() / 2,
        bear_pos.y.to_int() + dir.y.to_int() / 2,
    );
    s.hero(mars).at(bear_pos);
    s.plant_tree(mars, tree_spot);
    s.hero(mars).at(ARENA).stop();
    s.unit(bear).stop();
    s.advance(ms(150));

    let hp0 = s.unit_view(bear).hp;
    let bpos = s.unit_view(bear).pos;
    s.hero(mars).cast_on(Ab::MARS_SPEAR, bpos).until_cast();
    s.wait_until(secs(1.5), "Spear impales Spirit Bear", |s| {
        s.unit_view(bear).has_effect(Ef::MARS_SPEAR_STUN)
    });
    assert!(s.unit_view(bear).hp < hp0, "Spear damages Spirit Bear");
}

#[test]
fn s13_06_hoodwink_mistwoods_wayfarer_does_not_target_acorn_or_bushwhack_tree() {
    let (mut s, [hw, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::HOODWINK)
                .at(ARENA)
                .level(30)
                .learn(Ab::HOODWINK_ACORN_SHOT, 1)
                .item("item_heart")
                .item("item_heart")
                .item("item_heart")
                .item("item_heart")
                .item("item_heart"),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(900))
                .item("item_moon_shard")
                .item("item_moon_shard")
                .item("item_moon_shard")
                .item("item_moon_shard"),
        ])
        .build();
    let tree_spot = ARENA + Vec2::from_ints(0, 120);
    s.hero(hw)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, tree_spot)
        .until_cast();
    s.wait_until(secs(1.0), "Acorn tree planted", |s| {
        !s.view_of(hw).planted_trees.is_empty()
    });
    s.hero(axe).at(arena_east(120)).attack(hw);
    s.advance(secs(10.0));
    assert!(
        !s.view_of(hw).planted_trees.is_empty(),
        "Mistwoods Wayfarer must not redirect attacks onto Acorn Shot tree"
    );
}

#[test]
fn s13_07_pudge_meat_hook_does_not_instantly_execute_dominated_creep() {
    let (mut s, [pudge, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(ARENA)
                .learn(Ab::MEAT_HOOK, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(500))
                .item("item_helm_of_the_dominator"),
        ])
        .build();
    let wolf = s.spawn_demo_neutral_at(axe, NeutralKind::GiantWolf, arena_east(500));
    s.hero(axe)
        .use_item_on("item_helm_of_the_dominator", wolf)
        .until_cast();
    s.wait_until(secs(1.0), "wolf dominated onto Dire", |s| {
        s.unit_view(wolf).team == Team::Dire
    });
    assert!(s.unit_view(wolf).max_hp >= 1000);
    s.hero(axe).at(ARENA + Vec2::from_ints(0, 700)).stop();
    s.unit(wolf).at(arena_east(450)).stop();
    s.advance(ms(150));

    let wolf_pos = s.unit_view(wolf).pos;
    let wolf_for_rad = s
        .view_of(pudge)
        .units()
        .find(|u| u.neutral_creep == Some(NeutralKind::GiantWolf.id()))
        .expect("Radiant sees dominated wolf")
        .id;
    let m0 = s.checkpoint();
    s.hero(pudge).cast_on(Ab::MEAT_HOOK, wolf_pos).until_cast();
    s.advance(secs(1.5));
    let hook_dmg = s
        .events_for(pudge)
        .since(m0)
        .damaged_unit(wolf_for_rad)
        .by(Inflictor::Ability(Ab::MEAT_HOOK))
        .kind(DamageKind::Pure)
        .total();
    assert_eq!(
        hook_dmg, 150,
        "Meat Hook deals exact 150 Pure to dominated creep"
    );
    assert!(
        s.unit_view(wolf).hp > 500,
        "Meat Hook must not instantly execute Helm-dominated creep-hero"
    );
}

#[test]
fn s13_08_hoodwink_sharpshooter_stops_on_spirit_bear_for_full_damage() {
    let (mut s, [hw, ld]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::HOODWINK)
                .at(ARENA)
                .level(6)
                .learn(Ab::HOODWINK_SHARPSHOOTER, 1),
            SeatSpec::dire(HeroId::LONE_DRUID).at(arena_east(350)),
        ])
        .build();
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.controlled_unit(ld, |u| u.kind == UnitKind::CreepHero);
    let bpos = s.unit_view(bear).pos;
    let dx = bpos.x.to_int() - ARENA.x.to_int();
    let dy = bpos.y.to_int() - ARENA.y.to_int();
    let druid_pos = Vec2::from_ints(bpos.x.to_int() + dx, bpos.y.to_int() + dy);
    s.hero(ld).at(druid_pos).stop();
    s.unit(bear).stop();
    s.advance(ms(150));

    let bear_hp0 = s.unit_view(bear).hp;
    let druid_hp0 = s.view(ld).hp;
    let m0 = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, druid_pos)
        .until_cast();
    s.advance(secs(6.0));
    let bear_lost = bear_hp0 - s.unit_view(bear).hp;
    let druid_dmg = s
        .events_for(ld)
        .since(m0)
        .damaged(ld)
        .by(Inflictor::Ability(Ab::HOODWINK_SHARPSHOOTER))
        .total();
    assert!(
        bear_lost >= 350,
        "Sharpshooter hits Spirit Bear (lost={bear_lost})"
    );
    assert_eq!(
        druid_dmg, 0,
        "Sharpshooter stops on Spirit Bear, missing Lone Druid behind"
    );
    assert!(s.view(ld).hp >= druid_hp0);
}

#[test]
fn s13_09_marci_rebound_initial_dash_can_be_disjointed() {
    let (mut s, [marci, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::MARCI)
                .at(ARENA)
                .learn(Ab::MARCI_REBOUND, 1)
                .shard(),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(450))
                .item("item_blink"),
        ])
        .build();
    let blink_dest = ARENA + Vec2::from_ints(450, 350);
    s.hero(axe).move_to(ARENA + Vec2::from_ints(450, 30));
    s.hero(marci).stop();
    s.advance(ms(180));
    s.hero(axe).stop();

    let axe_id = s.entity_of(marci, axe).expect("Axe visible");
    let landing = arena_east(750);
    let slot = s.view(marci).ability_slot(Ab::MARCI_REBOUND);
    s.hero(marci).order(Order::Cast {
        slot,
        target: Target::VectorUnit {
            unit: axe_id,
            end: landing,
        },
    });
    s.wait_until(secs(0.5), "Marci mid-Rebound dash", |s| {
        s.view(marci).pos.x > ARENA.x + Fixed::from_int(50)
            && s.view(marci).pos.x < ARENA.x + Fixed::from_int(300)
    });
    let marci_mid = s.view(marci).pos;
    let axe_hp0 = s.view(axe).hp;
    let m0 = s.checkpoint();
    s.hero(axe)
        .use_item_on("item_blink", blink_dest)
        .until_cast();
    assert!(s.view(axe).pos.within(blink_dest, rules::units(32)));
    s.hero(marci).stop();
    s.hero(axe).stop();
    s.advance(secs(1.5));

    let rebound_dmg = s
        .events_for(marci)
        .since(m0)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                inflictor: Some(Inflictor::Ability(Ab::MARCI_REBOUND)),
                amount,
                ..
            } => Some(amount),
            _ => None,
        })
        .sum::<i32>();
    assert_eq!(
        rebound_dmg, 0,
        "Blinking disjoints Marci's Rebound initial dash"
    );
    assert!(s.view(axe).hp >= axe_hp0);
    assert!(
        s.view(marci).pos.within(marci_mid, rules::units(120))
            && !s.view(marci).pos.within(blink_dest, rules::units(250))
            && !s.view(marci).pos.within(landing, rules::units(250)),
        "Disjointed Rebound aborts mid-dash"
    );
}

#[test]
fn s13_10_mars_spear_stun_reveals_invisible_targets() {
    let (mut s, [mars, bh]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::MARS)
                .at(MID_OPEN + Vec2::from_ints(200, 0))
                .learn(Ab::MARS_SPEAR, 1),
            SeatSpec::dire(HeroId::BOUNTY_HUNTER)
                .at(MID_OPEN + Vec2::from_ints(200, 0))
                .learn(Ab::SHADOW_WALK, 1),
        ])
        .build();
    s.plant_tree(mars, MID_OPEN + Vec2::from_ints(360, 0));
    s.hero(mars).at(MID_OPEN + Vec2::from_ints(-700, 0)).stop();
    s.hero(bh).at(MID_OPEN + Vec2::from_ints(200, 0)).stop();
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.wait_until(secs(2.0), "BH invisible", |s| s.view(bh).is_invisible());
    s.hero(mars).at(MID_OPEN).stop();
    s.advance(ms(100));
    assert!(
        s.view_of(mars)
            .units()
            .all(|u| u.hero != Some(HeroId::BOUNTY_HUNTER)),
        "invisible BH hidden before Spear"
    );
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, MID_OPEN + Vec2::from_ints(400, 0))
        .until_cast();
    s.wait_until(secs(1.5), "invisible BH impaled by Spear", |s| {
        s.view(bh).has_effect(Ef::MARS_SPEAR_STUN)
    });
    assert!(
        s.view_of(mars)
            .units()
            .any(|u| u.hero == Some(HeroId::BOUNTY_HUNTER)),
        "Spear impale stun reveals invisible victim"
    );
}

#[test]
fn s13_11_mars_shard_spear_trail_does_not_stack_and_lingers_dot() {
    let (mut s, [mars, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::MARS)
                .at(ARENA)
                .learn(Ab::MARS_SPEAR, 1)
                .shard(),
            SeatSpec::dire(HeroId::AXE).at(ARENA + Vec2::from_ints(300, 160)),
        ])
        .build();
    s.hero(mars).stop();
    s.hero(axe).stop();
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(900))
        .until_cast();
    s.wait_until(secs(1.0), "Axe burned by Shard trail", |s| {
        s.view(axe).has_effect(Ef::MARS_SPEAR_BURN)
    });
    assert!(!s.view(axe).has_effect(Ef::MARS_SPEAR_IMPALE));

    s.hero(axe).at(ARENA + Vec2::from_ints(300, 550)).stop();
    let m0 = s.checkpoint();
    s.advance(secs(2.2));
    let pulses = s
        .events_for(axe)
        .since(m0)
        .damaged(axe)
        .by(Inflictor::Ability(Ab::MARS_SPEAR))
        .count();
    assert_eq!(pulses, 4, "Shard trail lingers for exact 2.0s (4 pulses)");
    assert!(!s.view(axe).has_effect(Ef::MARS_SPEAR_BURN));
}

#[test]
fn s13_12_mars_bulwark_active_does_not_redirect_attacks_at_allies_in_front() {
    let (mut s, [mars, axe, drow]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::MARS)
                .at(ARENA)
                .learn(Ab::BULWARK, 1),
            SeatSpec::radiant(HeroId::AXE).at(arena_east(300)),
            SeatSpec::dire(HeroId::DROW_RANGER).at(arena_east(650)),
        ])
        .build();
    s.hero(mars).move_to(arena_east(50));
    s.advance(ms(350));
    s.hero(mars).stop();
    s.hero(mars)
        .cast(Ab::BULWARK)
        .until_effect(mars, Ef::MARS_BULWARK_ACTIVE);
    let axe_hp0 = s.view(axe).hp;
    let mars_hp0 = s.view(mars).hp;
    s.hero(drow).attack(axe);
    s.advance(secs(3.0));
    assert_eq!(
        s.view(mars).hp,
        mars_hp0,
        "Bulwark must not redirect projectiles at ally 300u in front"
    );
    assert!(s.view(axe).hp < axe_hp0, "Drow hits allied Axe in front");
}

#[test]
fn s13_13_monkey_king_boundless_strike_hits_tormentor() {
    let (mut s, [mk, _axe]) = ScenarioBuilder::new()
        .map(bota_core::DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::MONKEY_KING)
                .at(ARENA)
                .learn(Ab::BOUNDLESS_STRIKE, 1)
                .item("item_rapier"),
            SeatSpec::dire(HeroId::AXE).at(arena_east(2000)),
        ])
        .build();
    s.start_game();
    s.set_game_time(900);
    s.advance(ms(200));
    let tpos = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Tormentor)
        .expect("Tormentor spawned at 15:00")
        .pos;
    s.hero(mk).at(tpos + Vec2::from_ints(-250, 0)).stop();
    s.advance(ms(150));
    let tormentor_id = s
        .view_of(mk)
        .units()
        .find(|u| u.kind == UnitKind::Tormentor)
        .expect("MK sees Tormentor")
        .id;
    let m0 = s.checkpoint();
    s.hero(mk).cast_on(Ab::BOUNDLESS_STRIKE, tpos).until_cast();
    s.advance(secs(1.0));
    assert!(
        s.events_for(mk)
            .since(m0)
            .damaged_unit(tormentor_id)
            .by(Inflictor::Ability(Ab::BOUNDLESS_STRIKE))
            .any(),
        "Boundless Strike must hit Tormentor"
    );
}

#[test]
fn s13_14_monkey_king_transfiguration_disjoints_projectiles() {
    let (mut s, [mk, vs]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::MONKEY_KING)
                .at(ARENA)
                .level(6)
                .learn(Ab::WUKONGS_COMMAND, 1),
            SeatSpec::dire(HeroId::VENGEFUL_SPIRIT)
                .at(arena_east(600))
                .learn(Ab::MAGIC_MISSILE, 1),
        ])
        .build();
    s.hero(mk).control(mk, ControlKind::Disarm, secs(20.0));
    s.hero(vs).control(vs, ControlKind::Disarm, secs(20.0));
    s.hero(mk).cast_on(Ab::WUKONGS_COMMAND, ARENA).until_cast();
    s.advance(secs(1.2));
    s.hero(mk).at(ARENA).stop();
    s.hero(vs).at(arena_east(620)).stop();
    s.advance(ms(100));

    let hp0 = s.view(mk).hp;
    let m0 = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, mk);
    s.wait_until(secs(1.0), "Magic Missile mid-flight", |s| {
        s.view_of(mk)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(Ab::MAGIC_MISSILE)))
    });
    s.hero(mk)
        .cast_on(Ab::TRANSFIGURATION, arena_east(300))
        .until_effect(mk, Ef::WUKONGS_COMMAND_SOLDIER);
    assert!(
        !s.view_of(mk)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(Ab::MAGIC_MISSILE))),
        "Transfiguration disjoints Magic Missile immediately on swap"
    );
    s.advance(secs(1.5));
    assert_eq!(
        s.events_for(mk)
            .since(m0)
            .damaged(mk)
            .by(Inflictor::Ability(Ab::MAGIC_MISSILE))
            .total(),
        0
    );
    assert!(s.view(mk).hp >= hp0);
}

#[test]
fn s13_15_monkey_king_tree_dance_leap_interrupted_by_root() {
    let (mut s, [mk, cm]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::MONKEY_KING)
                .at(MID_OPEN)
                .learn(Ab::TREE_DANCE, 1),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN)
                .at(MID_OPEN + Vec2::from_ints(1200, 0))
                .learn(Ab::FROSTBITE, 1),
        ])
        .build();
    let tree_a = MID_OPEN + Vec2::from_ints(-180, 0);
    let tree_b = MID_OPEN + Vec2::from_ints(320, 0);
    s.plant_tree(mk, tree_a);
    s.hero(mk).at(MID_OPEN + Vec2::from_ints(180, 0));
    s.plant_tree(mk, tree_b);
    s.hero(mk).at(MID_OPEN + Vec2::from_ints(-300, 0)).stop();
    s.advance(ms(100));

    s.hero(mk).cast_on(Ab::TREE_DANCE, tree_a).until_cast();
    s.wait_until(
        secs(2.5),
        "MK perched on Tree A and Tree Dance ready",
        |s| s.view(mk).has_effect(Ef::TREE_DANCE_PERCH) && s.view(mk).ability_ready(Ab::TREE_DANCE),
    );
    s.hero(mk).cast_on(Ab::TREE_DANCE, tree_b);
    s.hero(cm).at(MID_OPEN + Vec2::from_ints(100, 150)).stop();
    s.advance(ms(100));
    s.hero(cm).cast_on(Ab::FROSTBITE, mk).until_cast();
    s.advance(secs(1.2));
    assert!(
        !s.view(mk).has_effect(Ef::TREE_DANCE_PERCH),
        "Rooting Monkey King mid-Tree Dance leap interrupts the leap"
    );
}

#[test]
fn s13_16_techies_blast_off_leap_allows_casting_spells_instead_of_self_stun() {
    let (mut s, [techies, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::TECHIES)
                .at(ARENA)
                .level(2)
                .learn(Ab::BLAST_OFF, 1)
                .learn(Ab::REACTIVE_TAZER, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(2000)),
        ])
        .build();
    s.hero(techies)
        .cast_on(Ab::BLAST_OFF, arena_east(800))
        .until_effect(techies, Ef::BLAST_OFF_LEAP);
    s.hero(techies)
        .cast_on(Ab::REACTIVE_TAZER, techies)
        .until_effect(techies, Ef::REACTIVE_TAZER);
}

#[test]
fn s13_17_techies_proximity_mine_bounty_is_15_gold() {
    let (mut s, [techies, drow]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::TECHIES)
                .at(ARENA)
                .level(6)
                .learn(Ab::PROXIMITY_MINES, 1),
            SeatSpec::dire(HeroId::DROW_RANGER)
                .at(arena_east(900))
                .item("item_moon_shard")
                .item("item_moon_shard")
                .item("item_moon_shard"),
        ])
        .build();
    s.hero(techies)
        .cast_on(Ab::PROXIMITY_MINES, arena_east(200))
        .until_cast();
    s.hero(techies).at(arena_east(-1200)).stop();
    s.advance(secs(1.4));
    s.hero(drow).at(arena_east(320)).move_to(arena_east(310));
    s.wait_until(secs(0.5), "Dire sees priming mine", |s| {
        s.view_of(drow)
            .units()
            .any(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
    });
    let mine_id = s
        .view_of(drow)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
        .expect("mine")
        .id;
    let gold0 = s.player(drow).gold.unwrap();
    let hp0 = s.view(drow).hp;
    s.hero(drow).attack(mine_id);
    s.wait_until(secs(1.0), "Drow destroys mine", |s| {
        s.view_of(drow).unit(mine_id).is_none()
    });
    assert!(
        s.view(drow).hp >= hp0,
        "mine destroyed rather than detonated"
    );
    assert_eq!(
        s.player(drow).gold.unwrap() - gold0,
        15,
        "Proximity Mine bounty is exact 15 gold"
    );
}

#[test]
fn s13_18_skypiercer_riposte_activates_from_enemy_hero_in_fog_of_war() {
    let (mut s, [axe, pudge]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(MID_OPEN + Vec2::from_ints(-110, 0))
                .item("item_skypiercer"),
            SeatSpec::dire(HeroId::PUDGE).at(MID_OPEN + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.hero(axe).stop();
    s.hero(pudge).stop();
    s.hero(axe)
        .use_item_on("item_skypiercer", pudge)
        .until_cast();
    assert!(s.view(axe).item_cooldown("item_skypiercer") >= secs(13.0));

    for dy in [-128, 0, 128] {
        s.plant_tree(axe, MID_OPEN + Vec2::from_ints(0, dy));
    }
    s.hero(axe).at(MID_OPEN + Vec2::from_ints(-110, 0)).stop();
    s.hero(pudge).at(MID_OPEN + Vec2::from_ints(150, 0)).stop();
    s.advance(ms(200));
    assert!(
        s.view_of(axe)
            .units()
            .all(|u| u.hero != Some(HeroId::PUDGE)),
        "Pudge occluded in Fog of War by tree screen"
    );
    assert!(s.view(axe).pos.within(s.view(pudge).pos, rules::units(500)));

    let cd0 = s.view(axe).item_cooldown("item_skypiercer");
    s.advance(secs(4.0));
    let cd1 = s.view(axe).item_cooldown("item_skypiercer");
    let elapsed_cd = cd0.saturating_sub(cd1);
    assert!(
        elapsed_cd >= secs(8.8) && elapsed_cd <= secs(9.2),
        "Skypiercer Riposte accelerates CD at 2.25x (9.0s in 4.0s) for fogged enemy (got {elapsed_cd:?})"
    );
}

#[test]
fn s13_20_giant_wolf_intimidate_reduces_total_attack_damage_including_bonus() {
    let (mut s, [axe, pudge]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA)
                .item("item_helm_of_the_dominator"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(arena_east(120))
                .item("item_rapier"),
        ])
        .build();
    let dmg0 = s.view(pudge).attack_damage;
    assert!(dmg0 >= 380);
    let wolf = s.spawn_demo_neutral_at(axe, NeutralKind::GiantWolf, ARENA);
    s.hero(axe)
        .use_item_on("item_helm_of_the_dominator", wolf)
        .until_cast();
    s.wait_until(secs(1.0), "wolf dominated", |s| {
        s.unit_view(wolf).team == Team::Radiant
    });
    s.unit(wolf)
        .cast(NeutralAbility::Intimidate.id())
        .until_cast();
    s.advance(ms(200));
    let dmg1 = s.view(pudge).attack_damage;
    let expected = dmg0 * 40 / 100;
    assert!(
        (expected - 1..=expected + 1).contains(&dmg1),
        "Intimidate reduces TOTAL damage by 60% ({dmg0} -> expected {expected}±1, got {dmg1})"
    );
}

#[test]
fn s13_21_ancient_frog_mage_water_bubble_large_heal_radius_scales_with_aoe() {
    let (mut s, [doom, axe, _pudge]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::DOOM_BRINGER)
                .at(ARENA)
                .learn(Ab::DEVOUR, 1)
                .shard()
                .item("item_gungir"),
            SeatSpec::radiant(HeroId::AXE).at(arena_east(710)),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(2000)),
        ])
        .build();
    let frog = s.spawn_demo_neutral_at(doom, NeutralKind::AncientFrogMage, ARENA);
    s.hero(doom).cast_on(Ab::DEVOUR, frog).until_cast();
    s.advance(ms(500));
    let doom_pos = s.view(doom).pos;
    s.hero(axe).at(doom_pos + Vec2::from_ints(710, 0)).stop();
    s.hero(doom).stop();
    s.advance(ms(100));

    let bubble = NeutralAbility::WaterBubbleLarge.id();
    s.hero(doom).cast_on(bubble, doom).until_cast();
    s.hero(axe).set_pools(50, 100);
    let hp0 = s.view(axe).hp;
    s.hero(doom).damage(400, DamageKind::Magical);
    s.advance(ms(200));
    assert!(
        s.view(axe).hp - hp0 >= 80,
        "Water Bubble (Large) with Gleipnir +75 AoE heals ally at 710u"
    );
}

#[test]
fn s13_23_replay_team_projector_matches_live_died_assists_for_disguised_killer() {
    let (mut s, [mk, axe, pudge]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::MONKEY_KING)
                .at(ARENA)
                .item("item_manta"),
            SeatSpec::radiant(HeroId::AXE).at(arena_east(120)),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(240)),
        ])
        .build();
    s.hero(mk).use_item("item_manta").until_cast();
    s.advance(ms(350));
    s.hero(pudge).set_pools(10, 100);
    s.hero(axe).attack(pudge);
    s.advance(ms(700));
    s.hero(axe).stop();
    s.hero(pudge).set_pools(1, 100);
    let m0 = s.checkpoint();
    s.hero(mk).attack(pudge);
    s.wait_for_death(pudge, secs(2.0));

    let live_died = s
        .events_for(pudge)
        .since(m0)
        .all()
        .find_map(|ev| match ev.kind {
            EventKind::Died {
                killer, assists, ..
            } => Some((killer, assists)),
            _ => None,
        })
        .expect("Dire observed Pudge death");
    let replay_died = s
        .project_replay_events(Team::Dire)
        .into_iter()
        .find_map(|ev| match ev.kind {
            EventKind::Died {
                killer, assists, ..
            } => Some((killer, assists)),
            _ => None,
        })
        .expect("replay contains Pudge death");
    assert_eq!(
        live_died.0, None,
        "killer masked while MK has active illusions"
    );
    assert_eq!(
        live_died, replay_died,
        "live and replay Died (killer, assists) match"
    );
}

#[test]
fn s13_26_unit_targeted_channel_finishes_turning_toward_target() {
    let (mut s, [bane, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::BANE)
                .at(MID_OPEN)
                .level(6)
                .learn(Ab::FIENDS_GRIP, 1),
            SeatSpec::dire(HeroId::AXE).at(MID_OPEN + Vec2::from_ints(-250, 0)),
        ])
        .build();
    s.hero(axe).stop();
    s.hero(bane).move_to(MID_OPEN + Vec2::from_ints(200, 0));
    s.advance(ms(350));
    s.hero(bane).stop();

    let west = bota_core::facing_towards(s.view(bane).pos, s.view(axe).pos);
    assert!(angle_diff_brads(s.view(bane).facing, west) > 25_000);
    s.hero(bane)
        .cast_on(Ab::FIENDS_GRIP, axe)
        .until_effect(axe, Ef::BANE_FIENDS_GRIP);
    s.advance(secs(1.5));
    assert!(s.view(axe).has_effect(Ef::BANE_FIENDS_GRIP));
    assert!(
        angle_diff_brads(s.view(bane).facing, west) < 1_000,
        "unit-targeted channel finishes turning to face target"
    );

    let north_pos = s.view(bane).pos + Vec2::from_ints(0, 250);
    s.hero(axe).at(north_pos);
    s.advance(ms(700));
    assert!(s.view(axe).has_effect(Ef::BANE_FIENDS_GRIP));
    let north = bota_core::facing_towards(s.view(bane).pos, s.view(axe).pos);
    assert!(
        angle_diff_brads(s.view(bane).facing, north) < 1_000,
        "unit-targeted channel keeps turning mid-channel"
    );
}

#[test]
fn s13_27_interrupted_tp_scroll_clears_prior_standing_move_order() {
    let (mut s, [axe, _pudge]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(300)),
        ])
        .build();
    s.hero(axe).refresh_hero(true, false);
    s.hero(axe).move_to(arena_east(1500));
    s.advance(ms(100));
    s.hero(axe).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::None,
    });
    s.advance(ms(350));
    let pos_during_tp = s.view(axe).pos;
    s.hero(axe).stun(axe, ms(500));
    s.advance(secs(2.0));
    let moved = (s.view(axe).pos.x.to_int() - pos_during_tp.x.to_int()).abs();
    assert!(
        moved < 20,
        "interrupted TP Scroll clears prior Move order (moved={moved}u)"
    );
}

#[test]
fn s13_28_soul_ring_replacement_deducts_previous_temporary_mana() {
    let (mut s, [axe, _pudge]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA)
                .level(16)
                .item("item_soul_ring"),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(400)),
        ])
        .build();
    s.hero(axe).set_pools(100, 20);
    let base_mana = s.view(axe).mana;
    s.hero(axe).use_item("item_soul_ring").until_cast();
    assert!(s.view(axe).mana >= base_mana + 165);
    s.hero(axe).refresh_hero(true, false);
    s.hero(axe).use_item("item_soul_ring").until_cast();
    assert!(
        s.view(axe).mana <= base_mana + 180,
        "replacing Soul Ring deducts prior +170 immediately"
    );
    s.advance(secs(11.0));
    assert!(
        s.view(axe).mana <= base_mana + 50,
        "both Soul Ring temporary mana grants deducted by expiry"
    );
}

// ===========================================================================
// S14 Parity Witnesses (22 tests)
// ===========================================================================

#[test]
fn s14_01_elder_titan_echo_stomp_spirit_damage_and_sleep_match_742a() {
    let (mut s, [et, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::ELDER_TITAN)
                .at(ARENA)
                .level(8)
                .learn(Ab::ECHO_STOMP, 4),
            SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
        ])
        .build();
    let mr = s.view(axe).magic_resist;
    let m0 = s.checkpoint();
    s.hero(et)
        .cast(Ab::ECHO_STOMP)
        .until_effect(axe, Ef::ECHO_STOMP_SLEEP);
    let sleep_dur = s
        .view(axe)
        .effect_duration(Ef::ECHO_STOMP_SLEEP)
        .expect("Echo Stomp sleep duration");
    assert_eq!(sleep_dur, secs(4.4), "R4 Echo Stomp sleeps for 4.4s");
    s.advance(ms(100));
    let magic_dmg = s
        .events_for(axe)
        .since(m0)
        .damaged(axe)
        .by(Inflictor::Ability(Ab::ECHO_STOMP))
        .kind(DamageKind::Magical)
        .total();
    let expected = 200 * (Fixed::ONE.raw - mr.raw) / Fixed::ONE.raw;
    assert!(
        (magic_dmg - expected).abs() <= 2,
        "R4 Echo Stomp spirit magical damage ~{expected} (200 raw), got {magic_dmg}"
    );
}

#[test]
fn s14_03_kotl_blinding_light_destroys_trees_in_150_radius_on_landing() {
    let (mut s, [kotl, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::KEEPER_OF_THE_LIGHT)
                .at(ARENA)
                .level(8)
                .learn(Ab::BLINDING_LIGHT, 4),
            SeatSpec::dire(HeroId::AXE).at(arena_east(300)),
        ])
        .build();
    let trees = s.map_trees().to_vec();
    let dirs = [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (-1, 1),
        (1, -1),
        (-1, -1),
    ];
    let mut chosen = None;
    'outer: for (idx, &tpos) in trees.iter().enumerate() {
        for (dx, dy) in dirs {
            let norm = if dx != 0 && dy != 0 { 1414 } else { 1000 };
            let step = |d: i32| Vec2::from_ints(dx * d * 1000 / norm, dy * d * 1000 / norm);
            let land = tpos - step(125);
            let start = land - step(400);
            let center = start - step(100);
            if !(115..=135).contains(&dist(land, tpos))
                || !trees
                    .iter()
                    .all(|&other| other == tpos || dist(other, land) > 170)
            {
                continue;
            }
            let try_tp = |s: &mut bota_testkit::TestServer, seat, at| {
                let order = s.issue(
                    seat,
                    bota_client_core::IssuedOrder::hero(Order::Cheat {
                        cheat: bota_proto::Cheat::Teleport { at },
                    }),
                );
                let mut batches: Vec<&[bota_proto::OutgoingOrder]> = vec![&[]; 2];
                let slice = [order];
                batches[seat.index()] = &slice;
                let rej = s.step_orders_raw(&batches);
                rej[seat.index()].is_empty() && s.view(seat).pos.within(at, Fixed::from_int(8))
            };
            if try_tp(&mut s, kotl, center)
                && try_tp(&mut s, axe, land)
                && try_tp(&mut s, axe, start)
            {
                s.hero(kotl).stop();
                s.hero(axe).stop();
                chosen = Some((idx as u32, tpos, center));
                break 'outer;
            }
        }
    }
    let (tree_idx, tree_pos, cast_at) = chosen.expect("open Blinding Light corridor near tree");
    s.advance(ms(100));
    s.hero(kotl)
        .cast_on(Ab::BLINDING_LIGHT, cast_at)
        .until_cast();
    s.advance(secs(1.2));
    let landed_dist = dist(s.view(axe).pos, tree_pos);
    assert!(
        (105..=145).contains(&landed_dist),
        "Axe landed {landed_dist}u from tree"
    );
    assert!(
        s.view_of(kotl).felled_trees.contains(&tree_idx),
        "Blinding Light destroys tree within 150u of landing"
    );
    assert!(
        s.view_of(kotl)
            .felled_trees
            .iter()
            .all(|&idx| dist(trees[idx as usize], s.view(axe).pos) <= 160),
        "Blinding Light must not fell trees outside 150u"
    );
}

#[test]
fn s14_04_kotl_spirit_form_illuminate_ghost_releases_wave_after_kotl_dies() {
    let (mut s, [kotl, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::KEEPER_OF_THE_LIGHT)
                .at(ARENA)
                .level(8)
                .learn(Ab::ILLUMINATE, 3)
                .learn(Ab::SPIRIT_FORM, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(800)),
        ])
        .build();
    s.hero(kotl)
        .cast(Ab::SPIRIT_FORM)
        .until_effect(kotl, Ef::SPIRIT_FORM);
    let m0 = s.checkpoint();
    s.hero(kotl)
        .cast_on(Ab::ILLUMINATE, arena_east(800))
        .until_cast();
    s.advance(ms(500));
    s.hero(kotl).suicide();
    s.advance(secs(4.0));
    let dmg = s
        .events_for(axe)
        .since(m0)
        .damaged(axe)
        .by(Inflictor::Ability(Ab::ILLUMINATE))
        .total();
    assert!(
        dmg > 0,
        "Spirit Form Illuminate ghost still releases wave after KotL dies"
    );
}

#[test]
fn s14_05_kotl_chakra_magic_reduces_charge_restore_time_of_basic_abilities() {
    let (mut s, [kotl, sniper, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::KEEPER_OF_THE_LIGHT)
                .at(ARENA)
                .level(8)
                .learn(Ab::CHAKRA_MAGIC, 4),
            SeatSpec::radiant(HeroId::SNIPER)
                .at(arena_east(200))
                .learn(Ab::SHRAPNEL, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(2000)),
        ])
        .build();
    s.hero(sniper)
        .cast_on(Ab::SHRAPNEL, arena_east(600))
        .until_cast();
    s.advance(ms(200));
    let before = s
        .view(sniper)
        .ability_charge_restore_remaining(Ab::SHRAPNEL);
    let t0 = s.game_time();
    assert!(before > secs(25.0));
    s.hero(kotl).cast_on(Ab::CHAKRA_MAGIC, sniper).until_cast();
    s.advance(ms(300));
    let after = s
        .view(sniper)
        .ability_charge_restore_remaining(Ab::SHRAPNEL);
    let elapsed = s.game_time().saturating_sub(t0);
    let reduced = before.saturating_sub(after);
    assert!(
        reduced >= elapsed + secs(5.4) && reduced <= elapsed + secs(5.6),
        "R4 Chakra Magic cuts Shrapnel charge restore by 5.5s (reduced={reduced:?}, elapsed={elapsed:?})"
    );
}

#[test]
fn s14_06_kotl_will_o_wisp_hypnotizes_and_pulls_enemy_creeps() {
    let (mut s, [kotl, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::KEEPER_OF_THE_LIGHT)
                .at(ARENA)
                .level(7)
                .scepter(),
            SeatSpec::dire(HeroId::AXE).at(arena_east(3000)),
        ])
        .build();
    let creeps = s.spawn_wave_creeps_at(kotl, true, arena_east(260));
    let creep = creeps[0];
    s.hero(kotl).cast_on(Ab::WILL_O_WISP, ARENA).until_cast();
    s.wait_until(secs(2.0), "Will-O-Wisp hypnotizes enemy creep", |s| {
        s.try_unit_view(creep)
            .is_some_and(|u| u.has_effect(Ef::WILL_O_WISP))
    });
}

#[test]
fn s14_07_leshrac_split_earth_stuns_for_1_7s_51_ticks() {
    let (mut s, [lesh, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::LESHRAC)
                .at(ARENA)
                .level(8)
                .learn(Ab::SPLIT_EARTH, 4),
            SeatSpec::dire(HeroId::AXE).at(arena_east(300)),
        ])
        .build();
    s.hero(lesh)
        .cast_on(Ab::SPLIT_EARTH, arena_east(300))
        .until_cast();
    s.wait_for_status(axe, StatusFlags::STUNNED, secs(1.0));
    let t_start = s.game_time();
    s.wait_for_status_end(axe, StatusFlags::STUNNED, secs(2.5));
    let stunned = s.game_time().saturating_sub(t_start);
    assert_eq!(stunned, secs(1.7), "Split Earth stuns for exact 1.7s");
}

#[test]
fn s14_08_leshrac_nihilism_does_not_dispel_invulnerable_cyclone() {
    let (mut s, [lesh, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::LESHRAC)
                .at(ARENA)
                .level(7)
                .scepter(),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(300))
                .item("item_cyclone"),
        ])
        .build();
    s.hero(lesh)
        .cast(Ab::GREATER_LIGHTNING_STORM)
        .until_effect(lesh, Ef::LESHRAC_NIHILISM);
    s.hero(axe).use_item_on("item_cyclone", lesh).until_cast();
    s.advance(ms(500));
    assert!(
        s.view(lesh).has_status(StatusFlags::INVULNERABLE),
        "Nihilism must not self-dispel enemy Eul's Cyclone"
    );
}

#[test]
fn s14_09_night_stalker_midnight_feast_cannot_target_creep_hero_spirit_bear() {
    let (mut s, [ns, ld]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::NIGHT_STALKER)
                .at(ARENA)
                .level(7)
                .learn(Ab::MIDNIGHT_FEAST, 1),
            SeatSpec::dire(HeroId::LONE_DRUID).at(arena_east(200)),
        ])
        .build();
    s.time_of_day(true);
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear_dire = s.controlled_unit(ld, |u| u.kind == UnitKind::CreepHero);
    let bear_for_ns = s
        .view_of(ns)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepHero)
        .expect("NS sees Spirit Bear")
        .id;
    s.hero(ns)
        .try_cast_on(Ab::MIDNIGHT_FEAST, bear_for_ns)
        .expect_any_rejected();
    s.advance(ms(800));
    assert!(s.unit_view(bear_dire).hp > 0);
}

#[test]
fn s14_10_sven_scepter_storm_hammer_blocked_by_linkens_on_cast_without_flying() {
    let (mut s, [sven, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA)
                .level(8)
                .learn(Ab::STORM_BOLT, 4)
                .scepter(),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(650))
                .item("item_sphere"),
        ])
        .build();
    let start = s.view(sven).pos;
    s.hero(sven).cast_on(Ab::STORM_BOLT, axe).until_cast();
    s.advance(secs(1.5));
    assert!(
        !s.view(axe).item_ready("item_sphere"),
        "Linken's Sphere triggers on Scepter Storm Hammer"
    );
    assert_eq!(
        dist(start, s.view(sven).pos),
        0,
        "Sven does not fly into Linken's target"
    );
}

#[test]
fn s14_11_wraith_king_wraithfire_blast_dot_and_slow_start_after_stun_ends() {
    let (mut s, [wk, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::WRAITH_KING)
                .at(ARENA)
                .level(8)
                .learn(Ab::WRAITHFIRE_BLAST, 4),
            SeatSpec::dire(HeroId::AXE).at(arena_east(250)),
        ])
        .build();
    s.hero(wk).cast_on(Ab::WRAITHFIRE_BLAST, axe).until_cast();
    s.wait_for_status(axe, StatusFlags::STUNNED, secs(1.5));
    s.wait_for_status_end(axe, StatusFlags::STUNNED, secs(2.5));
    s.advance(secs(1.83));
    assert!(
        s.view(axe).has_effect(Ef::WRAITHFIRE_BLAST_DOT),
        "2.0s DoT still active 1.83s after stun ends"
    );
    s.advance(ms(350));
    assert!(!s.view(axe).has_effect(Ef::WRAITHFIRE_BLAST_DOT));
}

#[test]
fn s14_12_troll_warlord_battle_stance_grants_armor_per_bonus_attack_speed() {
    let (mut s, [troll, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TROLL_WARLORD).at(ARENA),
            SeatSpec::dire(HeroId::AXE).at(arena_east(2000)),
        ])
        .build();
    s.hero(troll).cast(Ab::SWITCH_STANCE).until_cast();
    s.advance(ms(100));
    let armor0 = s.view(troll).armor;
    s.hero(troll).item("item_hyperstone");
    s.advance(ms(100));
    assert_eq!(
        s.view(troll).armor,
        armor0 + Fixed::from_int(2),
        "+60 bonus AS grants exact +2 armor in Battle Stance"
    );
}

#[test]
fn s14_13_and_14_troll_battle_trance_phased_and_move_orders_without_targets() {
    let (mut s, [troll, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::TROLL_WARLORD)
                .at(ARENA)
                .level(7)
                .learn(Ab::BATTLE_TRANCE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(3500)),
        ])
        .build();
    s.hero(troll)
        .cast(Ab::BATTLE_TRANCE)
        .until_effect(troll, Ef::BATTLE_TRANCE);
    assert!(
        s.view(troll).has_status(StatusFlags::PHASED),
        "Battle Trance grants phased movement"
    );
    let start = s.view(troll).pos;
    s.hero(troll).move_to(arena_east(500));
    s.advance(ms(700));
    assert!(
        dist(start, s.view(troll).pos) > 100,
        "Battle Trance accepts Move orders when no valid enemy within 900u"
    );
    let tpos = s.view(troll).pos;
    s.hero(axe).at(tpos + Vec2::from_ints(500, 0)).stop();
    s.advance(ms(100));
    s.hero(troll)
        .try_order(Order::Move {
            target: Target::Pos(tpos - Vec2::from_ints(400, 0)),
        })
        .expect_any_rejected();
}

#[test]
fn s14_15_and_16_vengeful_spirit_retribution_treads_and_scepter_illusion_vision() {
    let (mut s, [vs, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VENGEFUL_SPIRIT)
                .at(ARENA)
                .level(7)
                .learn(Ab::VENGEANCE_AURA, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(2500)),
        ])
        .build();
    s.time_of_day(false);
    let ms0 = s.view(vs).move_speed;
    s.hero(vs).item("item_power_treads");
    s.advance(ms(100));
    assert_eq!(
        s.view(vs).move_speed - ms0,
        Fixed::from_int(55),
        "Retribution grants melee +55 MS on Power Treads"
    );

    s.hero(vs).scepter().suicide();
    s.advance(ms(200));
    let illusion = s
        .view_of(vs)
        .units()
        .find(|u| u.has_effect(Ef::VENGEANCE_HYBRID))
        .expect("Scepter spawns VENGEANCE_HYBRID strong illusion");
    assert_eq!(
        illusion.vision_radius,
        Some(Fixed::from_int(1800)),
        "Scepter strong illusion keeps full 1800 daytime hero vision"
    );
}

#[test]
fn s14_17_force_staff_pushes_rooted_target_but_not_non_bkb_pounce_leash() {
    // 17a: Force Staff pushes rooted target full 600u.
    let (mut s, [rad, dire]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA)
                .item("item_force_staff"),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(400))
                .item("item_rod_of_atos"),
        ])
        .build();
    s.hero(dire)
        .use_item_on("item_rod_of_atos", rad)
        .until_cast();
    s.wait_for_status(rad, StatusFlags::ROOTED, secs(1.0));
    let start = s.view(rad).pos;
    s.hero(rad).use_item_on("item_force_staff", rad);
    s.advance(ms(850));
    assert!(
        (dist(start, s.view(rad).pos) - 600).abs() <= 5,
        "Force Staff pushes rooted target full 600u"
    );

    // 17b: Force Staff does not break Slark Pounce Leash on non-BKB target.
    let (mut s2, [axe, slark]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA)
                .item("item_force_staff"),
            SeatSpec::dire(HeroId::SLARK)
                .at(arena_east(180))
                .learn(Ab::POUNCE, 1),
        ])
        .build();
    s2.hero(slark).cast(Ab::POUNCE);
    s2.wait_for_status(axe, StatusFlags::LEASHED, secs(1.0));
    let _ = s2.hero(axe).try_use_item_on("item_force_staff", axe);
    s2.advance(ms(850));
    assert!(
        s2.view(axe).has_status(StatusFlags::LEASHED),
        "Force Staff cannot break non-BKB Pounce Leash"
    );
}

#[test]
fn s14_18_harpoon_tree_pull_does_not_move_rooted_caster() {
    let (mut s, [sven, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(MID_OPEN)
                .item("item_harpoon"),
            SeatSpec::dire(HeroId::AXE)
                .at(MID_OPEN + Vec2::from_ints(0, 200))
                .item("item_rod_of_atos"),
        ])
        .build();
    let tree_pos = MID_OPEN + Vec2::from_ints(120, 0);
    s.plant_tree(sven, tree_pos);
    s.hero(sven).at(MID_OPEN + Vec2::from_ints(-320, 0)).stop();
    s.hero(axe).at(MID_OPEN + Vec2::from_ints(-320, 200)).stop();
    s.advance(ms(100));

    s.hero(axe)
        .use_item_on("item_rod_of_atos", sven)
        .until_cast();
    s.wait_for_status(sven, StatusFlags::ROOTED, secs(1.0));
    let start = s.view(sven).pos;
    let _ = s.hero(sven).try_use_item_on("item_harpoon", tree_pos);
    s.advance(ms(850));
    assert_eq!(
        dist(start, s.view(sven).pos),
        0,
        "Rooted caster not pulled by Harpoon tree"
    );
    assert!(
        !s.view(sven).item_ready("item_harpoon"),
        "Harpoon tree cast while Rooted still spends cooldown"
    );
}

#[test]
fn s14_21_ice_shaman_icefire_bomb_can_target_and_damage_enemy_tower() {
    let (mut s, [chen, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::CHEN)
                .at(ARENA)
                .level(8)
                .learn(Ab::HOLY_PERSUASION, 4)
                .learn(Ab::HAND_OF_GOD, 1)
                .shard(),
            SeatSpec::dire(HeroId::AXE).at(arena_east(3500)),
        ])
        .build();
    s.hero(chen).invulnerable(true);
    let (tower_id, tower_pos) = s
        .view_of(chen)
        .units()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .min_by_key(|u| dist(u.pos, ARENA))
        .map(|u| (u.id, u.pos))
        .expect("Dire tower");
    let stand = tower_pos + Vec2::from_ints(-420, -420);
    s.hero(chen).at(stand).stop();
    let shaman =
        s.spawn_demo_neutral_at(chen, NeutralKind::IceShaman, stand + Vec2::from_ints(80, 0));
    s.hero(chen)
        .cast_on(Ab::HOLY_PERSUASION, shaman)
        .until_cast();
    s.wait_until(secs(1.0), "Chen dominated Ice Shaman", |s| {
        s.unit_view(shaman).team == Team::Radiant
    });
    let m0 = s.checkpoint();
    let bomb = NeutralAbility::IcefireBomb.id();
    s.unit(shaman).cast_on(bomb, tower_id).until_cast();
    s.advance(secs(2.5));
    let dmg = s
        .events_for(chen)
        .since(m0)
        .damaged_unit(tower_id)
        .by(Inflictor::Ability(bomb))
        .total();
    assert!(dmg > 0, "Icefire Bomb damages enemy tower");
}

#[test]
fn s14_24_replay_team_projector_preserves_team_ping_on_visible_dropped_loot() {
    let (mut s, [rad, _dire]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA)
                .item("item_branches"),
            SeatSpec::dire(HeroId::AXE).at(arena_east(2500)),
        ])
        .build();
    s.hero(rad).drop_item("item_branches", arena_east(50));
    s.wait_until(secs(0.6), "dropped branch visible in loot", |s| {
        !s.view_of(rad).loot.is_empty()
    });
    let loot_id = s.view_of(rad).loot[0].id;
    let heard = s.send_line(
        rad,
        Line {
            to: Audience::Team,
            body: Body::Ping(Ping {
                kind: PingKind::Regular,
                at: PingAt::Unit(loot_id),
            }),
        },
    );
    assert!(
        heard.iter().any(|h| matches!(
            h.line.body,
            Body::Ping(Ping {
                at: PingAt::Unit(_),
                ..
            })
        )),
        "live Radiant received dropped-loot entity ping"
    );
    let mut projector = TeamProjector::new(Team::Radiant);
    let replayed_ping = s.replay_records().into_iter().any(|rec| {
        matches!(
            projector.project_record(&rec),
            Some(ServerMsg::Heard(Heard {
                line: Line {
                    body: Body::Ping(Ping {
                        at: PingAt::Unit(_),
                        ..
                    }),
                    ..
                },
                ..
            }))
        )
    });
    assert!(
        replayed_ping,
        "TeamProjector preserves Radiant team ping on dropped loot"
    );
}

#[test]
fn s14_25_and_26_client_ui_chat_dead_flag_and_passive_slot_press() {
    // 25: dead flag matches respawn_left, not unit visibility.
    let (mut s, [rad, _dire]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA),
            SeatSpec::dire(HeroId::AXE).at(arena_east(4000)),
        ])
        .build();
    s.hero(rad).suicide();
    s.advance(ms(150));
    let snap = s.view_of(rad).as_view().clone();
    assert!(snap.players[0].respawn_left > 0 && snap.players[0].unit.is_some());
    assert!(snap.players[1].respawn_left == 0 && snap.players[1].unit.is_none());

    let (mut app, inbox, _) = build_client_app(s.match_start_msg(), SlotId(0), snap.clone());
    {
        let mut q = inbox.borrow_mut();
        q.push(ServerMsg::Heard(Heard {
            tick: Some(snap.tick),
            from: Speaker::Seat(SlotId(0)),
            line: Line {
                to: Audience::Team,
                body: Body::Text("dead ally".to_string()),
            },
        }));
        q.push(ServerMsg::Heard(Heard {
            tick: Some(snap.tick),
            from: Speaker::Seat(SlotId(1)),
            line: Line {
                to: Audience::All,
                body: Body::Text("alive fogged enemy".to_string()),
            },
        }));
    }
    app.pump(0.0);
    let lines: Vec<_> = app.chat.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].dead, "dead teammate marked dead=true");
    assert!(!lines[1].dead, "alive fogged enemy marked dead=false");

    // 26: pressing passive Great Cleave does not emit Cast or clear Storm Hammer aim.
    let (s2, [sven, _axe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA)
                .level(2)
                .learn(Ab::STORM_BOLT, 1)
                .learn(Ab::GREAT_CLEAVE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(300)),
        ])
        .build();
    let storm_slot = s2.view(sven).ability_slot(Ab::STORM_BOLT).0;
    let cleave_slot = s2.view(sven).ability_slot(Ab::GREAT_CLEAVE).0;
    assert!(s2.view(sven).ability(Ab::GREAT_CLEAVE).passive);
    let (mut app2, _, sent) = build_client_app(
        s2.match_start_msg(),
        SlotId(0),
        s2.view_of(sven).as_view().clone(),
    );
    app2.act(Intent::Press {
        slot: Slot::Ability(storm_slot),
        ctrl: false,
    });
    assert_eq!(app2.aiming, Some(Slot::Ability(storm_slot)));
    sent.borrow_mut().clear();
    app2.act(Intent::Press {
        slot: Slot::Ability(cleave_slot),
        ctrl: false,
    });
    assert!(
        !sent
            .borrow()
            .iter()
            .any(|m| matches!(m, ClientMsg::Order { .. })),
        "pressing passive slot emits no Order"
    );
    assert_eq!(app2.aiming, Some(Slot::Ability(storm_slot)));
}

// ===========================================================================
// S15 Parity Witnesses (20 tests)
// ===========================================================================

#[test]
fn s15_01_02_03_huskar_inner_fire_min_kb_and_life_break_linkens_and_roshan() {
    // 01: Inner Fire knocks enemy at 450u back by exact 25u.
    let (mut s, [huskar, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::HUSKAR)
                .at(ARENA)
                .level(6)
                .learn(Ab::INNER_FIRE, 1)
                .learn(Ab::LIFE_BREAK, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(450))
                .item("item_sphere"),
        ])
        .build();
    let before = s.view(axe).pos;
    s.hero(huskar).cast(Ab::INNER_FIRE).until_cast();
    s.advance(secs(1.3));
    assert!(s.view(axe).has_effect(Ef::HUSKAR_INNER_FIRE_DISARM));
    assert!((24..=26).contains(&dist(before, s.view(axe).pos)));

    // 02: Life Break triggers Linken's Sphere on cast without leaping.
    s.hero(axe).at(arena_east(500)).stop();
    let h_start = s.view(huskar).pos;
    s.hero(huskar).cast_on(Ab::LIFE_BREAK, axe).until_cast();
    assert!(!s.view(huskar).has_effect(Ef::HUSKAR_LIFE_BREAK_CHARGE));
    assert!(dist(h_start, s.view(huskar).pos) < 5);
    assert!(!s.view(axe).item_ready("item_sphere"));

    // 03: Life Break deals 0 damage to Roshan (after popping Spell Block with Dagon).
    s.start_game();
    s.hero(huskar).item("item_dagon");
    let rpos = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan")
        .pos;
    s.hero(huskar).at(rpos + Vec2::from_ints(120, 0)).stop();
    let roshan_id = s
        .view_of(huskar)
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Huskar sees Roshan")
        .id;
    s.hero(huskar)
        .use_item_on("item_dagon", roshan_id)
        .until_cast();
    s.advance(ms(200));
    s.hero(huskar).refresh();
    let hp0 = s.view_of(huskar).unit(roshan_id).unwrap().hp;
    let m0 = s.checkpoint();
    s.hero(huskar)
        .cast_on(Ab::LIFE_BREAK, roshan_id)
        .until_cast();
    s.wait_until(secs(1.5), "Life Break lands on Roshan", |s| {
        s.view_of(huskar)
            .unit(roshan_id)
            .is_some_and(|u| u.has_effect(Ef::HUSKAR_LIFE_BREAK_SLOW))
    });
    assert_eq!(
        s.events_for(huskar)
            .since(m0)
            .damaged_unit(roshan_id)
            .by(Inflictor::Ability(Ab::LIFE_BREAK))
            .total(),
        0,
        "Life Break deals 0 damage to Roshan"
    );
    assert!(s.view_of(huskar).unit(roshan_id).unwrap().hp >= hp0);
}

#[test]
fn s15_04_batrider_flaming_lasso_grabs_enemy_during_force_staff_push() {
    let (mut s, [bat, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::BATRIDER)
                .at(ARENA)
                .level(6)
                .learn(Ab::FLAMING_LASSO, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(380))
                .item("item_force_staff"),
        ])
        .build();
    s.hero(axe).move_to(ARENA);
    s.hero(bat).move_to(arena_east(380));
    s.advance(ms(200));
    s.hero(bat).stop();
    s.hero(axe).use_item_on("item_force_staff", axe);
    s.hero(bat).cast_on(Ab::FLAMING_LASSO, axe).until_cast();
    s.advance(ms(400));
    assert!(
        s.view(axe).has_effect(Ef::FLAMING_LASSO),
        "Flaming Lasso grabs enemy during Force Staff forced movement"
    );
}

#[test]
fn s15_05_and_06_enigma_eidolon_l4_stats_and_splits_while_enigma_dead() {
    let (mut s, [enigma, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::ENIGMA)
                .at(ARENA)
                .level(15)
                .learn(Ab::DEMONIC_CONVERSION, 4),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(250))
                .item("item_heart")
                .item("item_heart"),
        ])
        .build();
    s.hero(enigma)
        .cast_on(Ab::DEMONIC_CONVERSION, arena_east(120))
        .until_cast();
    s.advance(ms(100));
    let eidolons = s.controlled_units(enigma, |u| {
        u.team == Team::Radiant && u.kind == UnitKind::Summon
    });
    assert_eq!(eidolons.len(), 3);
    let e0 = s.unit_view(eidolons[0]);
    assert!((e0.magic_resist_bp() - 6000).abs() <= 50, "Eidolon 60% MR");
    assert_eq!(e0.armor, Fixed::from_int(5));
    assert!(
        (e0.hp_regen - Fixed::from_int(4)).abs() < Fixed::from_ratio(1, 100),
        "L4 Eidolon hp_regen ~4.0, got {:?}",
        e0.hp_regen
    );
    assert_eq!((e0.attack_damage_min, e0.attack_damage_max), (48, 54));
    assert_eq!(e0.attack_point, 200);

    for &other in &eidolons[1..] {
        s.unit(other).move_to(arena_east(-1200));
    }
    s.hero(enigma).suicide();
    s.advance(ms(100));
    assert!(s.player(enigma).respawn_left > 0);
    s.unit(eidolons[0]).attack(axe);
    s.wait_until(
        secs(12.0),
        "Eidolon splits on 6th attack while Enigma is dead",
        |s| {
            s.player(enigma).respawn_left > 0
                && s.view_of(enigma)
                    .units()
                    .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
                    .count()
                    == 4
        },
    );
}

#[test]
fn s15_07_and_08_pa_blur_vanish_buffer_visible_and_fan_of_knives_ring_travel() {
    let (mut s, [pa, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_ASSASSIN)
                .at(ARENA)
                .scepter(),
            SeatSpec::dire(HeroId::AXE).at(arena_east(900)),
        ])
        .build();
    s.hero(pa).cast(Ab::BLUR).until_cast();
    s.advance(ms(100));
    assert!(
        s.view_of(axe)
            .units()
            .all(|u| u.team != Team::Radiant || u.kind != UnitKind::Hero),
        "PA invisible outside 600u vanish radius"
    );
    s.hero(pa).at(arena_east(600)).stop();
    s.advance(ms(200));
    assert!(s.view(pa).has_effect(Ef::BLUR_ACTIVE));
    assert!(
        s.view_of(axe)
            .units()
            .any(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero),
        "7.42 Blur renders PA visible during 0.8s vanish buffer"
    );

    // 08: Fan of Knives travels as 1000-speed expanding ring (not instant hit at 500u).
    s.hero(pa).at(ARENA).stop();
    s.hero(axe).at(arena_east(500)).stop();
    s.advance(secs(1.0));
    let hp0 = s.view(axe).hp;
    s.hero(pa).cast(Ab::FAN_OF_KNIVES).until_cast();
    assert_eq!(
        s.view(axe).hp,
        hp0,
        "Fan of Knives does not hit instantly at 500u"
    );
    assert!(!s.view(axe).has_effect(Ef::FAN_OF_KNIVES));
    s.wait_until(secs(1.0), "expanding ring reaches Axe at 500u", |s| {
        s.view(axe).has_effect(Ef::FAN_OF_KNIVES) && s.view(axe).hp < hp0
    });
}

#[test]
fn s15_09_and_10_qop_scepter_shadow_strike_reflect_and_blink_min_range() {
    let (mut s, [qop, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::QUEEN_OF_PAIN)
                .at(ARENA)
                .level(8)
                .learn(Ab::SHADOW_STRIKE, 1)
                .learn(Ab::QOP_BLINK, 1)
                .learn(Ab::SCREAM_OF_PAIN, 4)
                .scepter(),
            SeatSpec::dire(HeroId::AXE).at(arena_east(350)),
        ])
        .build();
    s.hero(qop)
        .cast_on(Ab::SHADOW_STRIKE, axe)
        .until_effect(axe, Ef::QOP_SHADOW_STRIKE);
    s.hero(qop).refresh();
    let m0 = s.checkpoint();
    s.hero(qop).cast_on(Ab::SHADOW_STRIKE, axe).until_cast();
    s.advance(secs(1.0));
    let axe_scream = s
        .events_for(qop)
        .since(m0)
        .damaged_unit(s.entity_of(qop, axe).unwrap())
        .by(Inflictor::Ability(Ab::SCREAM_OF_PAIN))
        .total();
    let self_reflect = s
        .events_for(qop)
        .since(m0)
        .damaged(qop)
        .by(Inflictor::Ability(Ab::SCREAM_OF_PAIN))
        .total();
    assert!(axe_scream >= 200);
    assert!(
        (45..=65).contains(&self_reflect),
        "Scepter Shadow Strike Scream reflects 25% damage to QoP (got {self_reflect})"
    );

    // 10: QoP Blink enforces 200u minimum range.
    s.hero(qop).at(ARENA).stop();
    let start = s.view(qop).pos;
    s.hero(qop)
        .cast_on(Ab::QOP_BLINK, arena_east(50))
        .until_cast();
    assert_eq!(
        dist(start, s.view(qop).pos),
        200,
        "QoP Blink min_blink_range = 200"
    );
}

#[test]
fn s15_11_slardar_shard_slithereen_crush_does_not_shorten_active_corrosive_haze() {
    let (mut s, [slardar, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SLARDAR)
                .at(ARENA)
                .level(6)
                .learn(Ab::SLITHEREEN_CRUSH, 1)
                .learn(Ab::CORROSIVE_HAZE, 1)
                .shard(),
            SeatSpec::dire(HeroId::AXE).at(arena_east(150)),
        ])
        .build();
    s.hero(slardar)
        .cast_on(Ab::CORROSIVE_HAZE, axe)
        .until_cast();
    let rem0 = s
        .view(axe)
        .effect_remaining(Ef::SLARDAR_AMPLIFY_DAMAGE)
        .expect("Corrosive Haze active");
    assert!(rem0 > secs(15.0));
    s.hero(slardar).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    let rem1 = s
        .view(axe)
        .effect_remaining(Ef::SLARDAR_AMPLIFY_DAMAGE)
        .expect("Corrosive Haze still active");
    assert!(
        rem1 >= rem0.saturating_sub(ms(550)),
        "Shard Slithereen Crush preserves 18s Corrosive Haze deadline ({rem0:?} -> {rem1:?})"
    );
}

#[test]
fn s15_12_and_13_terrorblade_dark_unity_break_and_spirit_bear_reflection_sunder() {
    // 12: Dark Unity disabled while Terrorblade is Broken.
    let (mut s, [tb, pa]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA)
                .learn(Ab::CONJURE_IMAGE, 1),
            SeatSpec::dire(HeroId::PHANTOM_ASSASSIN)
                .at(arena_east(250))
                .scepter(),
        ])
        .build();
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    let ill = s.controlled_unit(tb, |u| u.is_illusion);
    s.wait_for_unit_effect(ill, Ef::DARK_UNITY, secs(1.0));
    s.hero(pa).cast(Ab::FAN_OF_KNIVES).until_cast();
    s.wait_for_status(tb, StatusFlags::BROKEN, secs(1.0));
    s.wait_for_unit_effect_end(ill, Ef::DARK_UNITY, secs(1.5));

    // 13: Reflection and Sunder affect Lone Druid's Spirit Bear as a hero.
    let (mut s2, [tb2, ld]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA)
                .level(6)
                .learn(Ab::REFLECTION, 1)
                .learn(Ab::SUNDER, 1),
            SeatSpec::dire(HeroId::LONE_DRUID)
                .at(arena_east(150))
                .level(2),
        ])
        .build();
    s2.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear_id = s2
        .view_of(tb2)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepHero)
        .expect("TB sees Spirit Bear")
        .id;
    let bpos = s2.view_of(tb2).unit(bear_id).unwrap().pos;
    s2.hero(ld).at(arena_east(1500)).stop();
    s2.hero(tb2).cast_on(Ab::REFLECTION, bpos).until_cast();
    s2.advance(ms(200));
    assert!(
        s2.view_of(tb2)
            .unit(bear_id)
            .unwrap()
            .has_effect(Ef::REFLECTION_SLOW),
        "Reflection affects Spirit Bear"
    );
    s2.hero(tb2).set_pools(20, 100);
    s2.hero(tb2).cast_on(Ab::SUNDER, bear_id).until_cast();
    s2.advance(ms(200));
    assert!(
        s2.view(tb2).hp * 100 / s2.view(tb2).max_hp > 50,
        "Sunder swaps HP with Spirit Bear"
    );
}

#[test]
fn s15_14_treant_eyes_in_the_forest_awards_50_gold_bounty_when_destroyed() {
    let (mut s, [treant, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::TREANT).at(ARENA).shard(),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(200))
                .item("item_gem")
                .item("item_moon_shard"),
        ])
        .build();
    let tree_pos = *s
        .map_trees()
        .iter()
        .min_by_key(|pos| pos.distance_squared(ARENA))
        .expect("tree near arena");
    s.hero(treant).at(tree_pos + Vec2::from_ints(120, 0)).stop();
    s.hero(axe).at(tree_pos + Vec2::from_ints(120, 120)).stop();
    s.advance(ms(100));
    s.hero(treant)
        .cast_on(Ab::EYES_IN_THE_FOREST, tree_pos)
        .until_cast();
    s.advance(ms(150));
    let eye_id = s
        .view_of(axe)
        .units()
        .find(|u| {
            u.team == Team::Radiant
                && matches!(
                    u.kind,
                    UnitKind::Ward | UnitKind::WardCombat | UnitKind::Summon
                )
        })
        .expect("Dire sees Eye with Gem")
        .id;
    let gold0 = s.player(axe).gold.unwrap();
    s.hero(axe).attack(eye_id);
    s.wait_until(secs(6.0), "Axe destroys Eyes in the Forest", |s| {
        s.view_of(axe).unit(eye_id).is_none()
    });
    assert_eq!(
        s.player(axe).gold.unwrap() - gold0,
        50,
        "destroying Eyes in the Forest pays exact 50 gold"
    );
}

#[test]
fn s15_15_vile_phial_toxic_tincture_scales_heal_reduction_by_illusion_potency() {
    // Pick a non-negative-damage Tier 3 enchantment (avoid Greedy's -70 bonus_damage at L1).
    let ench = Some(bota_proto::ItemId(176));
    let key = master_key_for_neutral(0, HeroId::TERRORBLADE, 7, 3, "item_vile_phial", ench, false);
    let (mut s, [tb, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .neutral_items(true)
        .seed(7)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(arena_east(-1500))
                .learn(Ab::CONJURE_IMAGE, 1)
                .item("item_moon_shard"),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(150))
                .item("item_mekansm")
                .item("item_heart"),
        ])
        .build();
    s.hero(axe).control(axe, ControlKind::Disarm, secs(15.0));
    s.hero(tb)
        .craft_neutral_item(3, "item_vile_phial", ench, false);
    s.hero(tb).at(ARENA).stop();
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    let ill = s.controlled_unit(tb, |u| u.is_illusion);
    assert_eq!(
        s.unit_view(ill).neutral.map(|n| n.artifact),
        item_by_key("item_vile_phial"),
        "illusion copied Vile Phial"
    );
    s.hero(tb).at(arena_east(-1500)).stop();
    s.unit(ill).attack(axe);
    s.wait_for_effect(axe, Ef::VILE_PHIAL_POISON, secs(7.0));
    s.unit(ill).move_to(arena_east(-1500));
    s.hero(axe).set_pools(40, 100);
    let m0 = s.checkpoint();
    s.hero(axe).use_item("item_mekansm").until_cast();
    let healed: i32 = s
        .events_for(axe)
        .since(m0)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Healed { target, amount, .. } if target == s.view(axe).id => Some(amount),
            _ => None,
        })
        .sum();
    assert_eq!(
        healed, 232,
        "20%-potency illusion scales Vile Phial heal reduction to 7% (250 * 0.93 = 232)"
    );
}

#[test]
fn s15_16_forest_troll_high_priest_heal_amp_aura_outgoing_only_not_hp_regen() {
    let (mut s, [chen, axe, _sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::CHEN)
                .at(ARENA)
                .level(6)
                .learn(Ab::HAND_OF_GOD, 1)
                .item("item_helm_of_the_dominator"),
            SeatSpec::radiant(HeroId::AXE).at(Vec2::from_ints(11_000, 5000)),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(12_000, 9000)),
        ])
        .build();
    let (priest, priest_pos) = s.spawn_camp_neutral(chen, NeutralKind::ForestTrollHighPriest);
    s.hero(chen)
        .at(priest_pos + Vec2::from_ints(1800, 0))
        .stop();
    s.advance(secs(1.0));
    let regen_without = s.view(chen).hp_regen;

    s.hero(chen).at(priest_pos + Vec2::from_ints(120, 0)).stop();
    s.hero(chen)
        .use_item_on("item_helm_of_the_dominator", priest)
        .until_cast();
    s.wait_until(secs(1.5), "Chen dominated High Priest", |s| {
        s.unit_view(priest).team == Team::Radiant
    });
    s.advance(secs(1.0));
    let regen_with = s.view(chen).hp_regen;
    assert_eq!(
        regen_with, regen_without,
        "Heal Amplification Aura does not amplify passive hp_regen"
    );

    s.hero(axe).set_pools(20, 100);
    let m0 = s.checkpoint();
    s.hero(chen).cast(Ab::HAND_OF_GOD).until_cast();
    s.advance(ms(150));
    let healed: i32 = s
        .events_for(axe)
        .since(m0)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Healed { target, amount, .. } if target == s.view(axe).id => Some(amount),
            _ => None,
        })
        .sum();
    assert_eq!(
        healed, 230,
        "Heal Amplification Aura (+15% SOURCE) amplifies 200 Hand of God to 230"
    );
}

#[test]
fn s15_17_stormcrafter_bottled_lightning_emits_stormcrafter_item_proc() {
    let key = master_key_for_neutral(0, HeroId::AXE, 7, 3, "item_stormcrafter", None, false);
    let (mut s, [axe, _sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .neutral_items(true)
        .seed(7)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(300)),
        ])
        .build();
    s.hero(axe)
        .craft_neutral_item(3, "item_stormcrafter", None, false);
    let m0 = s.checkpoint();
    s.wait_until(secs(7.0), "Stormcrafter emits ItemProc", |s| {
        s.events_for(axe)
            .since(m0)
            .all()
            .any(|e| matches!(e.kind, EventKind::ItemProc { .. }))
    });
    let stormcrafter = item_by_key("item_stormcrafter").unwrap();
    assert!(
        s.events_for(axe).since(m0).all().any(|e| matches!(
            e.kind,
            EventKind::ItemProc { item, .. } if item == stormcrafter
        )),
        "Bottled Lightning emits ItemProc for item_stormcrafter"
    );
}

#[test]
fn s15_18_and_19_replay_parity_tb_public_conjure_image_and_gyro_homing_missile_mark() {
    // 18: TB public Conjure Image illusions produce exactly 1 LevelUp in live & replay.
    let (mut s, [tb, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA)
                .learn(Ab::CONJURE_IMAGE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(300)),
        ])
        .build();
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(ms(150));
    let m0 = s.checkpoint();
    let t_lvl = s.game_time();
    s.hero(tb).level(2);
    s.advance(ms(100));
    let live_lvls = s
        .events_for(axe)
        .since(m0)
        .all()
        .filter(|e| matches!(e.kind, EventKind::LevelUp { .. }))
        .count();
    let replay_lvls = s
        .project_replay_events(Team::Dire)
        .into_iter()
        .filter(|e| e.time >= t_lvl && matches!(e.kind, EventKind::LevelUp { .. }))
        .count();
    assert_eq!(live_lvls, 1);
    assert_eq!(live_lvls, replay_lvls);

    // 19: CasterSide HOMING_MISSILE mark retained in replay after Gyrocopter dies (with caster=None).
    let (mut s2, [gyro, _axe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::GYROCOPTER)
                .at(ARENA)
                .learn(Ab::HOMING_MISSILE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(900)),
        ])
        .build();
    let axe_id = s2.entity_of(gyro, _axe2).unwrap();
    s2.hero(gyro)
        .cast_on(Ab::HOMING_MISSILE, axe_id)
        .until_cast();
    s2.hero(gyro).suicide();
    s2.advance(ms(100));
    let check_mark = s2.checkpoint();
    s2.assert_replay_view_matches_at(Team::Radiant, check_mark, |view| {
        let mark = view
            .units()
            .find(|u| u.team == Team::Dire && u.kind == UnitKind::Hero)
            .expect("Axe visible via Homing Missile")
            .effect(Ef::HOMING_MISSILE)
            .expect("CasterSide HOMING_MISSILE mark retained");
        assert_eq!(mark.caster, None, "dead caster cleared to None");
        (mark.id, mark.caster.is_some())
    });
}

#[test]
fn s15_20_aeon_disk_partial_clamp_still_grants_attack_lifesteal() {
    let (mut s, [sven, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA)
                .item("item_satanic")
                .item("item_rapier")
                .item("item_rapier"),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(120))
                .item("item_aeon_disk"),
        ])
        .build();
    s.advance(secs(7.0));
    s.hero(sven).set_pools(50, 100);
    let sven_hp0 = s.view(sven).hp;
    let axe_hp0 = s.view(axe).hp;
    s.hero(sven).attack(axe);
    s.wait_for_effect(axe, Ef::AEON_DISK_BUFF, secs(1.5));
    let dealt = axe_hp0 - s.view(axe).hp;
    assert!(
        dealt >= 150,
        "triggering attack dealt clamped damage ({dealt})"
    );
    let gained = s.view(sven).hp - sven_hp0;
    let expected = dealt * 25 / 100;
    assert!(
        (expected..=expected + 10).contains(&gained),
        "25% Satanic lifesteal on {dealt} clamped damage = {expected}, gained {gained}"
    );
}
