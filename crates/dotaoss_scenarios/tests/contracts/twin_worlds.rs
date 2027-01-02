//! Twin-worlds privacy gate: pairs of matches that differ only in facts an opposing side must not
//! learn (hero vs illusion, fogged illusions present vs absent, and splitting in plain sight with
//! active effects, airborne missiles, or ticking curses), verified on both live and replayed views
//! and event streams.

use std::collections::BTreeMap;
use std::fmt::Debug;

use dotaoss_core::projection::SideProjector;
use dotaoss_proto::{
    AbilityId, Aim, EffectId, EventKind, HeroId, Inflictor, ItemId, ReplayRecord, ServerMsg,
    SlotId, Team, UnitKind, UnitView, Vec2, WorldView,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_EAST, DurationExt, Seat, SeatHandle, TestServer, offset};

type Difference = (String, String, String);
type Act = Option<(AbilityId, Aim)>;

const FOG_SPOT: Vec2 = Vec2::from_ints(2_000, 2_000);

/// Narrow explicit allowlist for lone-body comparisons (scoreboard hero-seat linkage and talents
/// when a single body stands in sight; pending owner-based scoreboard identity separation).
const LONE_BODY_ALLOWLIST: &[&str] = &["PlayerView.unit", "WorldView.talents"];

fn text(value: &impl Debug) -> String {
    format!("{value:?}").chars().take(120).collect()
}

macro_rules! compare_fields {
    ($a:expr, $b:expr, $out:expr, $row:literal; $($field:ident)*) => {
        $( if $a.$field != $b.$field {
            $out.push((
                concat!($row, ".", stringify!($field)).to_owned(),
                text(&$a.$field),
                text(&$b.$field),
            ));
        } )*
    };
}

/// Compares every field of two bodies except opaque handle, world position, and facing.
fn compare_bodies(a: &UnitView, b: &UnitView, out: &mut Vec<Difference>) {
    compare_fields!(a, b, out, "UnitView";
        kind team hp max_hp mana max_mana move_speed attack_damage attack_range attack_time
        attack_point attack_speed armor magic_resist collision bound attributes primary hero owner
        level attack_damage_min attack_damage_max hp_regen mana_regen neutral_creep status_resist
        evasion hit_health vision_grant gathering lit_for forced creep_tier is_illusion barriers
        summoned_by template objective_ready action host look upgrades activity town_portal neutral
    );
    if a.statuses != b.statuses {
        out.push((
            "UnitView.statuses".into(),
            format!("only_a {:#x}", a.statuses.bits & !b.statuses.bits),
            format!("only_b {:#x}", b.statuses.bits & !a.statuses.bits),
        ));
    }
    let only_in = |u: &UnitView, v: &UnitView| {
        u.effects
            .iter()
            .filter(|e| !v.effects.iter().any(|f| f.id == e.id))
            .map(|e| {
                e.id.key()
                    .unwrap_or("?")
                    .trim_start_matches("modifier_")
                    .to_owned()
            })
            .collect::<Vec<_>>()
            .join("+")
    };
    let (only_a, only_b) = (only_in(a, b), only_in(b, a));
    if only_a != only_b {
        out.push(("UnitView.effects".into(), only_a, only_b));
    }
    let shared_order = |u: &UnitView, v: &UnitView| {
        u.effects
            .iter()
            .filter(|e| v.effects.iter().any(|f| f.id == e.id))
            .map(|e| e.id.0)
            .collect::<Vec<_>>()
    };
    let (ord_a, ord_b) = (shared_order(a, b), shared_order(b, a));
    if ord_a != ord_b {
        out.push((
            "order of UnitView.effects".into(),
            text(&ord_a),
            text(&ord_b),
        ));
    }
    for e in &a.effects {
        let Some(f) = b.effects.iter().find(|f| f.id == e.id) else {
            continue;
        };
        if e.stacks != f.stacks {
            out.push((
                "EffectView.stacks".into(),
                format!("{}: {:?}", e.id.key().unwrap_or("?"), e.stacks),
                text(&f.stacks),
            ));
        }
        if e.time.is_some() != f.time.is_some() {
            out.push((
                "EffectView.time".into(),
                format!("{}: {:?}", e.id.key().unwrap_or("?"), e.time),
                text(&f.time),
            ));
        }
        if e.caster.is_some() != f.caster.is_some() {
            out.push((
                "EffectView.caster".into(),
                format!("{}: {:?}", e.id.key().unwrap_or("?"), e.caster.is_some()),
                text(&f.caster.is_some()),
            ));
        }
        if e.inflictor != f.inflictor {
            out.push((
                "EffectView.inflictor".into(),
                format!("{}: {:?}", e.id.key().unwrap_or("?"), e.inflictor),
                text(&f.inflictor),
            ));
        }
    }
    if a.abilities.len() != b.abilities.len() {
        out.push((
            "UnitView.abilities".into(),
            a.abilities.len().to_string(),
            b.abilities.len().to_string(),
        ));
    }
    for (x, y) in a.abilities.iter().zip(&b.abilities) {
        compare_fields!(x, y, out, "AbilityView"; id level max_level aim passive on own);
    }
    for (x, y) in a.items.iter().zip(&b.items) {
        match (x, y) {
            (Some(x), Some(y)) => {
                compare_fields!(x, y, out, "ItemView";
                    id level charges mode aim owner dispenser rune expires_in on own
                );
            }
            (None, None) => {}
            _ => out.push(("UnitView.items".into(), text(x), text(y))),
        }
    }
}

/// Compares seat-level opponent-visible fields (scoreboard row and talents).
fn compare_seats(a: &WorldView, b: &WorldView, out: &mut Vec<Difference>) {
    let slot = SlotId::of::<0>();
    if let (Some(x), Some(y)) = (a.player(slot), b.player(slot)) {
        compare_fields!(x, y, out, "PlayerView";
            team hero level kills deaths assists respawn_left bought_back_at abandoned connected own
        );
        if x.unit.is_some() != y.unit.is_some() {
            out.push((
                "PlayerView.unit".into(),
                text(&x.unit.is_some()),
                text(&y.unit.is_some()),
            ));
        }
        if x.seen_at.is_some() != y.seen_at.is_some() {
            out.push((
                "PlayerView.seen_at".into(),
                text(&x.seen_at),
                text(&y.seen_at),
            ));
        }
    }
    let has_talents = |v: &WorldView| v.talents.iter().any(|t| t.slot == slot);
    if has_talents(a) != has_talents(b) {
        out.push((
            "WorldView.talents".into(),
            text(&has_talents(a)),
            text(&has_talents(b)),
        ));
    }
}

/// Replaces digits with `#` so structural presence/absence of fields and handles can be compared
/// across twin runs with different opaque handle indices.
fn shape(value: &impl Debug) -> String {
    let mut out = String::new();
    for c in format!("{value:?}").chars() {
        if c.is_ascii_digit() || (matches!(c, '-' | '.') && out.ends_with('#')) {
            if !out.ends_with('#') {
                out.push('#');
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn act(
    s: &mut TestServer,
    rad: SeatHandle,
    what: Act,
    on: impl dotaoss_testkit::IntoTarget,
    at: Vec2,
) -> bool {
    let Some((ability, aim)) = what else {
        return true;
    };
    let hero = s.hero(rad);
    match aim {
        Aim::Unit => hero.try_cast_on(ability, on),
        Aim::Point => hero.try_cast_on(ability, at),
        Aim::Vector => hero.try_cast_vector(ability, at, offset(at, 200, 0)),
        _ => hero.try_cast(ability),
    }
    .is_accepted()
}

fn stage(hero: HeroId, items: &[ItemId], seed: u64) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(hero)
            .level(25)
            .max_abilities()
            .items(items.iter().copied())
            .no_auto_attack()
            .held(),
        Seat::dire(HeroId::PUDGE)
            .at(ARENA_EAST)
            .no_auto_attack()
            .held(),
    ])
    .seed(seed)
    .with_fog()
    .with_replay_parity()
    .build()
}

fn lone_body_views(
    hero: HeroId,
    items: &[ItemId],
    image: bool,
) -> (WorldView, UnitView, WorldView, UnitView) {
    let near = offset(ARENA_EAST, -320, 0);
    let (mut s, [rad, dire]) = stage(hero, items, 11);
    let mark = s.checkpoint();
    s.hero(rad).at(FOG_SPOT);
    s.advance(200.ms());
    let images = s.spawn_manta_illusions(rad);
    s.advance(200.ms());
    if image {
        s.unit(images[0]).at(near);
    } else {
        s.hero(rad).at(near);
    }
    s.advance(100.ms());
    s.assert_all_replay_parity_since(mark);
    let live_view = s.view_of(dire).as_view().clone();
    let replayed = s.project_replay_views(Team::Dire);
    let replay_view = replayed
        .values()
        .find(|v| v.tick == live_view.tick)
        .expect("replayed Dire snapshot at final tick")
        .clone();
    let find_lone = |view: &WorldView| {
        let mut shown = view.units.iter().filter(|u| {
            u.owner == Some(SlotId::of::<0>()) && u.hero == Some(hero) && u.kind == UnitKind::Hero
        });
        let body = shown
            .next()
            .unwrap_or_else(|| panic!("expected lone body for {hero:?} (image={image})"))
            .clone();
        assert!(
            shown.next().is_none(),
            "expected exactly one visible body for {hero:?} (image={image})"
        );
        body
    };
    let live_body = find_lone(&live_view);
    let replay_body = find_lone(&replay_view);
    (live_view, live_body, replay_view, replay_body)
}

fn assert_no_disallowed_diffs(context: &str, diffs: &[Difference], allowlist: &[&str]) {
    let forbidden: Vec<&Difference> = diffs
        .iter()
        .filter(|(field, ..)| !allowlist.contains(&field.as_str()))
        .collect();
    assert!(
        forbidden.is_empty(),
        "{context}: disallowed differences between twin worlds: {forbidden:#?}"
    );
}

#[test]
fn twin_worlds_lone_body_matches_hero_and_image_in_live_and_replay() {
    let items_of = |keys: &[&str]| -> Vec<ItemId> {
        keys.iter()
            .map(|k| ItemId::from_key(k).unwrap_or_else(|| panic!("unknown item key {k}")))
            .collect()
    };
    let flat_items = items_of(&[
        "item_platemail",
        "item_relic",
        "item_cloak",
        "item_talisman_of_evasion",
        "item_hyperstone",
    ]);
    let stat_items = items_of(&[
        "item_boots",
        "item_dragon_lance",
        "item_sange",
        "item_ring_of_health",
        "item_aether_lens",
    ]);
    let cases: &[(HeroId, &str, &[ItemId])] = &[
        (HeroId::PUDGE, "pudge bare", &[]),
        (HeroId::PUDGE, "pudge flat items", &flat_items),
        (HeroId::PUDGE, "pudge stat items", &stat_items),
        (HeroId::ANTIMAGE, "antimage flat items", &flat_items),
        (HeroId::SVEN, "sven flat items", &flat_items),
        (HeroId::CRYSTAL_MAIDEN, "cm stat items", &stat_items),
        (HeroId::LUNA, "luna bare", &[]),
        (HeroId::DROW_RANGER, "drow bare", &[]),
        (HeroId::DROW_RANGER, "drow stat items", &stat_items),
        (HeroId::VENGEFUL_SPIRIT, "vs stat items", &stat_items),
        (HeroId::NAGA_SIREN, "naga bare", &[]),
        (HeroId::SHADOW_FIEND, "sf flat items", &flat_items),
        (HeroId::SNIPER, "sniper flat items", &flat_items),
        (HeroId::WISP, "wisp flat items", &flat_items),
    ];

    for &(hero, label, items) in cases {
        let (live_h_view, live_h, rep_h_view, rep_h) = lone_body_views(hero, items, false);
        let (live_i_view, live_i, rep_i_view, rep_i) = lone_body_views(hero, items, true);

        let mut live_diffs = Vec::new();
        compare_bodies(&live_h, &live_i, &mut live_diffs);
        compare_seats(&live_h_view, &live_i_view, &mut live_diffs);
        assert_no_disallowed_diffs(
            &format!("live lone body ({label})"),
            &live_diffs,
            LONE_BODY_ALLOWLIST,
        );

        let mut replay_diffs = Vec::new();
        compare_bodies(&rep_h, &rep_i, &mut replay_diffs);
        compare_seats(&rep_h_view, &rep_i_view, &mut replay_diffs);
        assert_no_disallowed_diffs(
            &format!("replay lone body ({label})"),
            &replay_diffs,
            LONE_BODY_ALLOWLIST,
        );
    }
}

fn tick_summary(view: &WorldView, events: &[EventKind]) -> BTreeMap<&'static str, String> {
    let mut tick = BTreeMap::new();
    let mut ev_buf = String::new();
    for ev in events {
        ev_buf.push_str(&shape(ev));
        ev_buf.push('\n');
    }
    tick.insert("events", ev_buf);
    tick.insert(
        "players",
        shape(
            &view
                .players
                .iter()
                .map(|p| (p.unit.is_some(), p.seen_at.is_some()))
                .collect::<Vec<_>>(),
        ),
    );
    tick.insert("talents", view.talents.len().to_string());
    tick.insert("aggro", shape(&view.aggro));
    tick.insert("projectiles", shape(&view.projectiles));
    tick.insert("tethers", shape(&view.tethers));
    tick.insert("ground_zones", shape(&view.ground_zones));
    tick.insert("teleports", shape(&view.teleports));
    tick.insert(
        "units",
        shape(
            &view
                .units
                .iter()
                .map(|u| (u.kind, u.template, u.summoned_by))
                .collect::<Vec<_>>(),
        ),
    );
    tick.insert(
        "casters",
        shape(
            &view
                .units
                .iter()
                .flat_map(|u| &u.effects)
                .map(|e| (e.id.key(), e.caster.is_some()))
                .collect::<Vec<_>>(),
        ),
    );
    tick
}

struct WatchedRun {
    live_ticks: Vec<BTreeMap<&'static str, String>>,
    replay_ticks: Vec<BTreeMap<&'static str, String>>,
    live_last: UnitView,
    replay_last: UnitView,
}

fn run_watched_with_fog_images(hero: HeroId, what: Act, with_images: bool) -> WatchedRun {
    let near = offset(ARENA_EAST, -320, 0);
    let (mut s, [rad, dire]) = stage(hero, &[ItemId::MANTA], 23);
    let parity_mark = s.checkpoint();
    s.hero(rad).at(FOG_SPOT);
    s.advance(200.ms());
    if with_images {
        s.spawn_manta_illusions(rad);
    }
    while s.view_of(dire).as_view().tick.index() < 75 {
        s.advance(33.ms());
    }
    s.hero(rad).refresh().at(near);
    while s.view_of(dire).as_view().tick.index() < 85 {
        s.advance(33.ms());
    }
    let seen = s
        .view_of(dire)
        .as_view()
        .units
        .iter()
        .filter(|u| u.owner == Some(SlotId::of::<0>()) && u.hero == Some(hero))
        .count();
    assert_eq!(seen, 1, "expected only the real hero in sight for {hero:?}");
    if what.is_none() {
        s.hero(rad).attack(dire);
    } else {
        assert!(
            act(&mut s, rad, what, dire, ARENA_EAST),
            "action {what:?} must be accepted for {hero:?}"
        );
    }
    let mut live_ticks = Vec::new();
    let mut sample_ticks = Vec::new();
    for _ in 0..60 {
        let step_mark = s.checkpoint();
        s.advance(33.ms());
        let events: Vec<EventKind> = s
            .events_for(dire)
            .since(step_mark)
            .all()
            .map(|e| e.kind.clone())
            .collect();
        let view = s.view_of(dire).as_view();
        sample_ticks.push(view.tick);
        live_ticks.push(tick_summary(view, &events));
    }
    s.assert_all_replay_parity_since(parity_mark);
    let live_last = s
        .view_of(dire)
        .as_view()
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.hero == Some(hero))
        .expect("watched hero in live view")
        .clone();
    let replayed = s.project_replay_ticks_by_time(Team::Dire);
    let by_tick: BTreeMap<_, _> = replayed
        .into_values()
        .map(|(v, evs)| (v.tick, (v, evs)))
        .collect();
    let replay_ticks: Vec<_> = sample_ticks
        .iter()
        .map(|tick| {
            let (v, evs) = by_tick.get(tick).expect("replayed tick");
            tick_summary(v, evs)
        })
        .collect();
    let final_tick = *sample_ticks.last().expect("at least one sampled tick");
    let replay_last = by_tick
        .get(&final_tick)
        .expect("final replayed tick")
        .0
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.hero == Some(hero))
        .expect("watched hero in replay view")
        .clone();
    WatchedRun {
        live_ticks,
        replay_ticks,
        live_last,
        replay_last,
    }
}

fn compare_watched_streams(
    label: &str,
    without_ticks: &[BTreeMap<&'static str, String>],
    with_ticks: &[BTreeMap<&'static str, String>],
    without_last: &UnitView,
    with_last: &UnitView,
) {
    let mut diffs = Vec::new();
    for (idx, (a, b)) in without_ticks.iter().zip(with_ticks).enumerate() {
        for field in [
            "events",
            "players",
            "talents",
            "aggro",
            "projectiles",
            "tethers",
            "ground_zones",
            "teleports",
            "units",
            "casters",
        ] {
            let (x, y) = (
                a.get(field).map_or("", String::as_str),
                b.get(field).map_or("", String::as_str),
            );
            if x != y {
                diffs.push((
                    format!("step {idx} {field}"),
                    x.chars().take(120).collect(),
                    y.chars().take(120).collect(),
                ));
                break;
            }
        }
        if !diffs.is_empty() {
            break;
        }
    }
    compare_fields!(without_last, with_last, diffs, "UnitView";
        move_speed attack_damage attack_range attack_speed armor magic_resist attributes
        status_resist evasion max_hp max_mana hp_regen mana_regen is_illusion summoned_by
    );
    assert!(
        diffs.is_empty(),
        "{label}: fogged illusions altered the opponent's stream: {diffs:#?}"
    );
}

#[test]
fn twin_worlds_fogged_illusions_leave_watched_hero_stream_invariant_live_and_replay() {
    let cases: &[(HeroId, &str, Act)] = &[
        (HeroId::VIPER, "viper attack", None),
        (
            HeroId::PUDGE,
            "pudge meat hook",
            Some((AbilityId::MEAT_HOOK, Aim::Point)),
        ),
        (
            HeroId::WRAITH_KING,
            "wk hellfire blast",
            Some((AbilityId::WRAITHFIRE_BLAST, Aim::Unit)),
        ),
        (
            HeroId::MORPHLING,
            "morphling adaptive strike",
            Some((AbilityId::ADAPTIVE_STRIKE, Aim::Unit)),
        ),
    ];

    for &(hero, label, what) in cases {
        let without = run_watched_with_fog_images(hero, what, false);
        let with = run_watched_with_fog_images(hero, what, true);
        compare_watched_streams(
            &format!("live ({label})"),
            &without.live_ticks,
            &with.live_ticks,
            &without.live_last,
            &with.live_last,
        );
        compare_watched_streams(
            &format!("replay ({label})"),
            &without.replay_ticks,
            &with.replay_ticks,
            &without.replay_last,
            &with.replay_last,
        );
    }
}

#[test]
fn twin_worlds_split_in_sight_hides_body_effect_keys_casters_and_jumps_live_and_replay() {
    // 1. Splitting in sight while wearing persistent effects (Lunar Blessing / Precision Aura /
    // consumed Moon Shard): real hero and illusions must match on every body field, no pre-split
    // effect key may survive on the hero, and across seeds the hero's effect keys must not always
    // rank below its illusions' keys.
    let mut hero_had_non_lowest_key = false;
    let mut replay_hero_had_non_lowest_key = false;
    for seed in 1u64..=12 {
        let near = offset(ARENA_EAST, -320, 0);
        let (mut s, [rad, dire]) = stage(HeroId::LUNA, &[ItemId::MANTA], seed);
        let mark = s.checkpoint();
        s.hero(rad).at(near);
        s.advance(200.ms());
        let live_before: Vec<u32> = s
            .view_of(dire)
            .as_view()
            .units
            .iter()
            .filter(|u| u.hero == Some(HeroId::LUNA))
            .flat_map(|u| &u.effects)
            .map(|e| e.key)
            .collect();
        assert!(
            !live_before.is_empty(),
            "Luna must carry a visible effect before splitting"
        );
        let before_tick = s.view_of(dire).as_view().tick;

        s.spawn_manta_illusions(rad);
        s.advance(300.ms());
        s.assert_all_replay_parity_since(mark);

        let hero_pos = s.view(rad).pos;
        let check_split_view = |kind: &str, view: &WorldView, before_keys: &[u32]| -> bool {
            let hero_id = view
                .units
                .iter()
                .find(|u| u.hero == Some(HeroId::LUNA) && u.pos == hero_pos)
                .map(|u| u.id)
                .expect("real hero in view");
            let bodies: Vec<&UnitView> = view
                .units
                .iter()
                .filter(|u| {
                    u.owner == Some(SlotId::of::<0>())
                        && u.hero == Some(HeroId::LUNA)
                        && u.kind == UnitKind::Hero
                })
                .collect();
            assert!(bodies.len() >= 3, "{kind}: expected hero + 2 illusions");
            let hero_body = *bodies.iter().find(|u| u.id == hero_id).expect("hero row");
            let hero_keys: Vec<u32> = hero_body.effects.iter().map(|e| e.key).collect();
            assert!(
                !hero_keys.is_empty(),
                "{kind}: expected visible effects on hero after split"
            );
            assert!(
                hero_keys.iter().all(|k| !before_keys.contains(k)),
                "{kind} (seed {seed}): real hero retained a pre-split effect key: before={before_keys:?} after={hero_keys:?}"
            );
            let mut min_image_key = u32::MAX;
            for &img in bodies.iter().filter(|u| u.id != hero_id) {
                let mut diffs = Vec::new();
                compare_bodies(hero_body, img, &mut diffs);
                assert_no_disallowed_diffs(
                    &format!("{kind} split body (seed {seed})"),
                    &diffs,
                    &[],
                );
                for e in &img.effects {
                    min_image_key = min_image_key.min(e.key);
                }
            }
            for &body in &bodies {
                for eff in &body.effects {
                    assert!(
                        eff.caster.is_none(),
                        "{kind} (seed {seed}): disguised body effect {:?} leaked caster {:?}",
                        eff.id,
                        eff.caster
                    );
                }
            }
            hero_keys.iter().any(|&k| k > min_image_key)
        };

        let live_after = s.view_of(dire).as_view().clone();
        if check_split_view("live", &live_after, &live_before) {
            hero_had_non_lowest_key = true;
        }
        let replayed = s.project_replay_views(Team::Dire);
        let replay_before: Vec<u32> = replayed
            .values()
            .find(|v| v.tick == before_tick)
            .expect("replayed pre-split view")
            .units
            .iter()
            .filter(|u| u.hero == Some(HeroId::LUNA))
            .flat_map(|u| &u.effects)
            .map(|e| e.key)
            .collect();
        let replay_after = replayed
            .values()
            .find(|v| v.tick == live_after.tick)
            .expect("replayed post-split view");
        if check_split_view("replay", replay_after, &replay_before) {
            replay_hero_had_non_lowest_key = true;
        }
    }
    assert!(
        hero_had_non_lowest_key,
        "across 12 seeds, the real hero's effect keys were always strictly lower than every illusion's"
    );
    assert!(
        replay_hero_had_non_lowest_key,
        "across 12 seeds, the real hero's replayed effect keys were always strictly lower than every illusion's"
    );

    // 2. Phantom Lancer Doppelganger in plain sight must not emit a PositionDiscontinuity naming
    // the real hero in either live or replayed events.
    let near = offset(ARENA_EAST, -320, 0);
    let (mut s, [pl, dire]) = stage(HeroId::PHANTOM_LANCER, &[], 31);
    let mark = s.checkpoint();
    s.hero(pl).at(near);
    s.advance(200.ms());
    let split_mark = s.checkpoint();
    s.hero(pl)
        .cast_on(AbilityId::DOPPELGANGER, offset(near, 150, 0));
    s.advance(2.s());
    s.assert_all_replay_parity_since(mark);
    let live_jumps: Vec<_> = s
        .events_for(dire)
        .since(split_mark)
        .all()
        .filter(|ev| matches!(ev.kind, EventKind::PositionDiscontinuity { .. }))
        .collect();
    assert!(
        live_jumps.is_empty(),
        "Doppelganger in sight leaked PositionDiscontinuity to opponent: {live_jumps:?}"
    );
}

#[test]
fn twin_worlds_split_scrubs_airborne_missile_and_curse_sources_live_and_replay() {
    // 1. Airborne attack missiles launched before a Manta split must not name the hero under its
    // new handle after the split, nor may the landing hit's Damaged event name the hero.
    for hero in [
        HeroId::SHADOW_FIEND,
        HeroId::CRYSTAL_MAIDEN,
        HeroId::LION,
        HeroId::DROW_RANGER,
        HeroId::SNIPER,
        HeroId::WITCH_DOCTOR,
    ] {
        let (mut s, [rad, dire]) = stage(hero, &[ItemId::MANTA], 41);
        let mark = s.checkpoint();
        s.hero(rad).at(offset(ARENA_EAST, -550, 0));
        s.advance(200.ms());
        s.hero(rad).attack(dire);
        let mut launched = false;
        for _ in 0..120 {
            s.advance(33.ms());
            if !s.view_of(dire).as_view().projectiles.is_empty() {
                launched = true;
                break;
            }
        }
        assert!(launched, "{hero:?}: attack missile did not launch in time");
        s.hero(rad).use_item(ItemId::MANTA);
        let mut saw_split_with_missile = false;
        let mut split_tick = None;
        for _ in 0..40 {
            s.advance(33.ms());
            let view = s.view_of(dire).as_view();
            let bodies = view.units.iter().filter(|u| u.hero == Some(hero)).count();
            if bodies > 1 {
                split_tick.get_or_insert(view.tick);
                if !view.projectiles.is_empty() {
                    saw_split_with_missile = true;
                    for p in &view.projectiles {
                        assert_eq!(
                            p.source, None,
                            "live {hero:?}: pre-split airborne missile named source {:?} after split",
                            p.source
                        );
                    }
                    break;
                }
            }
        }
        assert!(
            saw_split_with_missile,
            "{hero:?}: did not observe split while missile was still airborne"
        );
        // Advance so the pre-split missile lands while the disguise group stands.
        let post_split = s.checkpoint();
        s.advance(1.s());
        s.assert_all_replay_parity_since(mark);
        let hero_damages: Vec<_> = s
            .events_for(dire)
            .since(post_split)
            .all()
            .filter_map(|ev| match ev.kind {
                EventKind::Damaged {
                    source: Some(src), ..
                } => Some(src),
                _ => None,
            })
            .collect();
        assert!(
            hero_damages.is_empty(),
            "live {hero:?}: Damaged after split named source handles {hero_damages:?}"
        );
        let replayed = s.project_replay_views(Team::Dire);
        let split_tick = split_tick.expect("split tick");
        let rep_view = replayed
            .values()
            .find(|v| v.tick >= split_tick && !v.projectiles.is_empty())
            .expect("replayed view with airborne missile after split");
        for p in &rep_view.projectiles {
            assert_eq!(
                p.source, None,
                "replay {hero:?}: pre-split airborne missile named source {:?} after split",
                p.source
            );
        }
    }

    // 2. An older damage-over-time curse applied before splitting must not name the hero on ticks
    // after the split, while still disclosing its inflictor.
    let (mut s, [veno, dire]) = stage(HeroId::VENOMANCER, &[ItemId::MANTA], 47);
    let mark = s.checkpoint();
    s.hero(veno).at(offset(ARENA_EAST, -350, 0));
    s.advance(200.ms());
    s.hero(veno)
        .cast_on(AbilityId::VENOMOUS_GALE, ARENA_EAST)
        .until_effect(dire, EffectId::VENOMANCER_VENOMOUS_GALE);
    s.hero(veno).use_item(ItemId::MANTA);
    s.wait_until(1.s(), "Venomancer splits into illusions", |s| {
        s.view_of(dire)
            .as_view()
            .units
            .iter()
            .filter(|u| u.hero == Some(HeroId::VENOMANCER))
            .count()
            > 1
    });
    let after_split = s.checkpoint();
    s.advance(4.s());
    s.assert_all_replay_parity_since(mark);
    let gale_ticks: Vec<_> = s
        .events_for(dire)
        .since(after_split)
        .all()
        .filter_map(|ev| match ev.kind {
            EventKind::Damaged {
                source, inflictor, ..
            } if inflictor == Some(Inflictor::Ability(AbilityId::VENOMOUS_GALE)) => {
                Some((source, inflictor))
            }
            _ => None,
        })
        .collect();
    assert!(
        !gale_ticks.is_empty(),
        "expected Venomous Gale damage ticks after split with inflictor disclosed"
    );
    for (source, inflictor) in &gale_ticks {
        assert_eq!(
            *source, None,
            "ticking curse after split must not name caster (got source={source:?}, inflictor={inflictor:?})"
        );
    }
}

#[test]
fn replay_seek_cold_start_does_not_leak_fogged_hero_sheet_onto_standing_illusion() {
    let hero = HeroId::SHADOW_FIEND;
    let near = offset(ARENA_EAST, -320, 0);
    let plate = ItemId::from_key("item_platemail").expect("item_platemail");
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(hero)
            .level(12)
            .max_abilities()
            .items([ItemId::MANTA])
            .no_auto_attack()
            .held(),
        Seat::dire(HeroId::PUDGE)
            .at(ARENA_EAST)
            .no_auto_attack()
            .held(),
    ])
    .seed(53)
    .with_fog()
    .with_replay_parity()
    .build();

    s.hero(rad).at(FOG_SPOT);
    s.advance(200.ms());
    let ills = s.spawn_manta_illusions(rad);
    s.unit(ills[0]).at(near);
    s.advance(200.ms());
    let before_armor = s
        .view_of(dire)
        .as_view()
        .units
        .iter()
        .find(|u| u.owner == Some(SlotId::of::<0>()) && u.hero == Some(hero))
        .expect("visible illusion before fog upgrade")
        .armor;

    // Level up and buy Platemail while completely in fog.
    s.hero(rad).level(18).item(plate);
    s.advance(500.ms());

    let fogged_real_armor = s.view(rad).armor;
    assert!(
        fogged_real_armor > before_armor,
        "fogged hero armor must increase after leveling up and buying Platemail"
    );

    let check_illusion = |label: &str, view: &WorldView| {
        let images: Vec<&UnitView> = view
            .units
            .iter()
            .filter(|u| {
                u.owner == Some(SlotId::of::<0>())
                    && u.hero == Some(hero)
                    && u.kind == UnitKind::Hero
            })
            .collect();
        assert_eq!(images.len(), 1, "{label}: expected one visible illusion");
        let img = images[0];
        assert_eq!(
            img.level, 12,
            "{label}: illusion leaked fogged hero's new level"
        );
        assert_eq!(
            img.armor, before_armor,
            "{label}: illusion leaked fogged hero's new armor (got {:?}, hero has {:?})",
            img.armor, fogged_real_armor
        );
        assert!(
            !img.items.iter().flatten().any(|i| i.id == plate),
            "{label}: illusion leaked fogged hero's Platemail"
        );
    };

    check_illusion("live", s.view_of(dire).as_view());

    // Simulate a keyframe seek / cold-start replay projector beginning mid-match while the hero
    // stays in fog and the standing illusion is visible to Dire.
    let records = s.replay_records();
    let match_start = records
        .iter()
        .find(|r| matches!(r, ReplayRecord::Msg(ServerMsg::MatchStart { .. })))
        .cloned()
        .expect("MatchStart record");
    let spectates: Vec<usize> = records
        .iter()
        .enumerate()
        .filter(|(_, r)| matches!(r, ReplayRecord::Msg(ServerMsg::Spectate(_))))
        .map(|(i, _)| i)
        .collect();
    assert!(spectates.len() >= 8, "expected at least 8 snapshots");
    let seek_spectate = spectates[spectates.len() - 8];
    let from = (0..seek_spectate)
        .rev()
        .take_while(|&i| matches!(records[i], ReplayRecord::SideFacts(_)))
        .last()
        .unwrap_or(seek_spectate);

    let mut projector = SideProjector::for_replay(Team::Dire);
    assert!(
        matches!(
            projector.project_record(&match_start),
            Some(ServerMsg::MatchStart { .. })
        ),
        "cold-start projector must initialize from MatchStart"
    );
    let mut snapshots_checked = 0usize;
    for rec in &records[from..] {
        if let Some(ServerMsg::Tick(tick_rec)) = projector.project_record(rec) {
            check_illusion(
                &format!("cold-start replay snapshot #{snapshots_checked}"),
                &tick_rec.view,
            );
            snapshots_checked += 1;
            if snapshots_checked >= 6 {
                break;
            }
        }
    }
    assert!(
        snapshots_checked >= 4,
        "must verify at least 4 snapshots after replay seek (checked {snapshots_checked})"
    );
}

#[test]
fn twin_worlds_split_scrubs_bounced_and_delayed_missiles_live_and_replay() {
    let run_case = |label: &str,
                    hero: HeroId,
                    ability: AbilityId,
                    prep_ms: u64,
                    watch_ticks: usize,
                    cast: &dyn Fn(&mut TestServer, SeatHandle, SeatHandle)| {
        let near = offset(ARENA_EAST, -450, 0);
        let (mut s, [rad, dire, _other]) = TestServer::arena([
            Seat::rad(hero)
                .level(25)
                .max_abilities()
                .items([ItemId::MANTA])
                .no_auto_attack()
                .held(),
            Seat::dire(HeroId::PUDGE)
                .at(ARENA_EAST)
                .level(30)
                .no_auto_attack()
                .held(),
            Seat::dire(HeroId::AXE)
                .at(offset(ARENA_EAST, 250, 0))
                .level(30)
                .no_auto_attack()
                .held(),
        ])
        .seed(31)
        .with_fog()
        .with_replay_parity()
        .build();

        let mark = s.checkpoint();
        s.hero(rad).at(near);
        s.advance(200.ms());
        cast(&mut s, rad, dire);
        s.advance(prep_ms.ms());
        s.hero(rad).use_item(ItemId::MANTA);

        let mut split_tick = None;
        for _ in 0..40 {
            s.advance(33.ms());
            let view = s.view_of(dire).as_view();
            if view
                .units
                .iter()
                .filter(|u| u.hero == Some(hero) && u.kind == UnitKind::Hero)
                .count()
                >= 3
            {
                split_tick = Some(view.tick);
                break;
            }
        }
        let split_tick = split_tick.unwrap_or_else(|| panic!("{label}: Manta did not split"));

        let inflictor = Some(Inflictor::Ability(ability));
        let mut live_missiles_seen = 0usize;
        let mut live_launched_seen = 0usize;
        for _ in 0..watch_ticks {
            let step_mark = s.checkpoint();
            s.advance(33.ms());
            let view = s.view_of(dire).as_view();
            for p in &view.projectiles {
                if p.inflictor == inflictor {
                    live_missiles_seen += 1;
                    assert_eq!(
                        p.source, None,
                        "live {label}: post-split projectile leaked source {:?}",
                        p.source
                    );
                }
            }
            for ev in s.events_for(dire).since(step_mark).all() {
                match &ev.kind {
                    EventKind::ProjectileLaunched {
                        source,
                        inflictor: ev_inf,
                        ..
                    } if *ev_inf == inflictor => {
                        live_launched_seen += 1;
                        assert_eq!(
                            *source, None,
                            "live {label}: post-split ProjectileLaunched leaked source {:?}",
                            source
                        );
                    }
                    EventKind::Landed {
                        caster,
                        inflictor: ev_inf,
                        ..
                    } if Some(*ev_inf) == inflictor => {
                        assert_eq!(
                            *caster, None,
                            "live {label}: post-split Landed leaked caster {:?}",
                            caster
                        );
                    }
                    EventKind::Damaged {
                        source,
                        inflictor: ev_inf,
                        ..
                    } if *ev_inf == inflictor => {
                        assert_eq!(
                            *source, None,
                            "live {label}: post-split Damaged leaked source {:?}",
                            source
                        );
                    }
                    _ => {}
                }
            }
        }
        assert!(
            live_missiles_seen > 0,
            "live {label}: expected to observe post-split spell projectiles"
        );
        s.assert_all_replay_parity_since(mark);

        let mut replay_missiles_seen = 0usize;
        let mut replay_launched_seen = 0usize;
        for (view, evs) in s.project_replay_ticks_by_time(Team::Dire).into_values() {
            if view.tick <= split_tick {
                continue;
            }
            for p in &view.projectiles {
                if p.inflictor == inflictor {
                    replay_missiles_seen += 1;
                    assert_eq!(
                        p.source, None,
                        "replay {label}: post-split projectile leaked source {:?}",
                        p.source
                    );
                }
            }
            for ev in &evs {
                match ev {
                    EventKind::ProjectileLaunched {
                        source,
                        inflictor: ev_inf,
                        ..
                    } if *ev_inf == inflictor => {
                        replay_launched_seen += 1;
                        assert_eq!(
                            *source, None,
                            "replay {label}: post-split ProjectileLaunched leaked source {:?}",
                            source
                        );
                    }
                    EventKind::Landed {
                        caster,
                        inflictor: ev_inf,
                        ..
                    } if Some(*ev_inf) == inflictor => {
                        assert_eq!(
                            *caster, None,
                            "replay {label}: post-split Landed leaked caster {:?}",
                            caster
                        );
                    }
                    EventKind::Damaged {
                        source,
                        inflictor: ev_inf,
                        ..
                    } if *ev_inf == inflictor => {
                        assert_eq!(
                            *source, None,
                            "replay {label}: post-split Damaged leaked source {:?}",
                            source
                        );
                    }
                    _ => {}
                }
            }
        }
        assert!(
            replay_missiles_seen > 0,
            "replay {label}: expected to observe post-split spell projectiles"
        );
        assert_eq!(
            live_launched_seen, replay_launched_seen,
            "{label}: live vs replay post-split ProjectileLaunched count must agree"
        );
    };

    // 1. Lich Chain Frost bounce minted after Manta split.
    run_case(
        "lich chain frost",
        HeroId::LICH,
        AbilityId::CHAIN_FROST,
        200,
        150,
        &|s, rad, dire| {
            s.hero(rad).cast_on(AbilityId::CHAIN_FROST, dire);
        },
    );

    // 2. Witch Doctor Paralyzing Cask bounce minted after Manta split.
    run_case(
        "witch doctor paralyzing cask",
        HeroId::WITCH_DOCTOR,
        AbilityId::PARALYZING_CASK,
        200,
        150,
        &|s, rad, dire| {
            s.hero(rad).cast_on(AbilityId::PARALYZING_CASK, dire);
        },
    );

    // 3. Jakiro Dual Breath delayed second (fire) breath minted after Manta split.
    run_case(
        "jakiro dual breath",
        HeroId::JAKIRO,
        AbilityId::DUAL_BREATH,
        60,
        90,
        &|s, rad, _| {
            s.hero(rad)
                .cast_on(AbilityId::DUAL_BREATH, ARENA_EAST)
                .until_cast();
        },
    );
}

#[test]
fn twin_worlds_split_scrubs_delayed_unit_spawns_and_dazzle_soul_caster_live_and_replay() {
    let run_spawn_case = |label: &str,
                          hero: HeroId,
                          prep_ms: u64,
                          watch_ticks: usize,
                          cast: &dyn Fn(&mut TestServer, SeatHandle)| {
        let near = offset(ARENA_EAST, -450, 0);
        let (mut s, [rad, dire, _other]) = TestServer::arena([
            Seat::rad(hero)
                .level(25)
                .max_abilities()
                .items([ItemId::MANTA])
                .no_auto_attack()
                .held(),
            Seat::dire(HeroId::PUDGE)
                .at(ARENA_EAST)
                .level(30)
                .no_auto_attack()
                .held(),
            Seat::dire(HeroId::AXE)
                .at(offset(ARENA_EAST, 250, 0))
                .level(30)
                .no_auto_attack()
                .held(),
        ])
        .seed(31)
        .with_fog()
        .with_replay_parity()
        .build();

        let mark = s.checkpoint();
        s.hero(rad).at(near);
        s.advance(200.ms());
        cast(&mut s, rad);
        s.advance(prep_ms.ms());
        s.hero(rad).use_item(ItemId::MANTA);

        let mut split_tick = None;
        for _ in 0..40 {
            s.advance(33.ms());
            let view = s.view_of(dire).as_view();
            if view
                .units
                .iter()
                .filter(|u| u.hero == Some(hero) && u.kind == UnitKind::Hero)
                .count()
                >= 3
            {
                split_tick = Some(view.tick);
                break;
            }
        }
        let split_tick = split_tick.unwrap_or_else(|| panic!("{label}: Manta did not split"));

        let mut live_spawns = 0usize;
        for _ in 0..watch_ticks {
            let step_mark = s.checkpoint();
            s.advance(33.ms());
            for ev in s.events_for(dire).since(step_mark).all() {
                if let EventKind::UnitSpawned { source, .. } = &ev.kind {
                    live_spawns += 1;
                    assert_eq!(
                        *source, None,
                        "live {label}: post-split UnitSpawned leaked source {:?}",
                        source
                    );
                }
            }
        }
        assert!(
            live_spawns > 0,
            "live {label}: expected post-split UnitSpawned events"
        );
        s.assert_all_replay_parity_since(mark);

        let mut replay_spawns = 0usize;
        for (view, evs) in s.project_replay_ticks_by_time(Team::Dire).into_values() {
            if view.tick <= split_tick {
                continue;
            }
            for ev in &evs {
                if let EventKind::UnitSpawned { source, .. } = ev {
                    replay_spawns += 1;
                    assert_eq!(
                        *source, None,
                        "replay {label}: post-split UnitSpawned leaked source {:?}",
                        source
                    );
                }
            }
        }
        assert_eq!(
            live_spawns, replay_spawns,
            "{label}: live vs replay post-split UnitSpawned count must agree"
        );
    };

    // 1. Undying Tombstone zombies spawned after Manta split.
    run_spawn_case(
        "undying tombstone",
        HeroId::UNDYING,
        1500,
        240,
        &|s, rad| {
            s.hero(rad)
                .cast_on(AbilityId::TOMBSTONE, offset(ARENA_EAST, -200, 250));
        },
    );

    // 2. Weaver The Swarm beetles spawned after Manta split.
    run_spawn_case("weaver the swarm", HeroId::WEAVER, 60, 120, &|s, rad| {
        s.hero(rad)
            .cast_on(AbilityId::THE_SWARM, ARENA_EAST)
            .until_cast();
    });

    // 3. Dazzle Nothl Projection while Manta illusions stand in sight: the projected soul's
    //    `modifier_dazzle_nothl_projection_soul_debuff` must not name the real body as caster
    //    when Dazzle's body belongs to an exposed disguise group.
    let near = offset(ARENA_EAST, -350, 0);
    let (mut s, [dazzle, dire]) = stage(HeroId::DAZZLE, &[ItemId::MANTA], 59);
    let mark = s.checkpoint();
    s.hero(dazzle).at(near);
    s.advance(200.ms());
    let _ills = s.spawn_manta_illusions(dazzle);
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(AbilityId::NOTHL_PROJECTION, offset(ARENA_EAST, -200, 0))
        .until_cast();
    s.advance(200.ms());
    s.assert_all_replay_parity_since(mark);

    let check_soul = |kind: &str, view: &WorldView| {
        let soul_eff = view
            .units
            .iter()
            .flat_map(|u| &u.effects)
            .find(|e| e.id == EffectId::NOTHL_PROJECTION_SOUL)
            .unwrap_or_else(|| panic!("{kind}: expected Nothl Projection soul debuff in view"));
        assert_eq!(
            soul_eff.caster, None,
            "{kind}: Nothl Projection soul debuff leaked disguised body caster {:?}",
            soul_eff.caster
        );
    };
    let live_view = s.view_of(dire).as_view().clone();
    check_soul("live", &live_view);
    let replay_view = s
        .project_replay_views(Team::Dire)
        .into_values()
        .find(|v| v.tick == live_view.tick)
        .expect("replayed Dazzle view");
    check_soul("replay", &replay_view);
}
