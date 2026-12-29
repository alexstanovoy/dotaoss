//! What the live oracle cannot be asked through `observe()`: what a client is told of effects that
//! stack, pause and run out one by one, and what Roshan does. Every expected value was read off
//! live Dota 7.42a (build 7029) by script in the same scene.

use dotaoss_core::DOTA_ID;
use dotaoss_proto::{ControlKind, EffectId as Ef, ForcedPhase, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::ab_key as ab;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east, effect};

/// The caster at the west end of the arena and a Centaur 250 to the east of it.
fn scene(hero: HeroId, spell: &str) -> (TestServer, SeatHandle, SeatHandle) {
    let (s, [caster, target]) = TestServer::arena([
        Seat::rad(hero)
            .east(0)
            .facing(arena_east(900))
            .level(20)
            .learn(ab(spell), 4),
        Seat::dire(HeroId::CENTAUR)
            .east(250)
            .facing(arena_east(-900))
            .level(25),
    ])
    .passive()
    .build();
    (s, caster, target)
}

/// A silence pauses Arcane Curse instead of growing its total duration on every tick: the total
/// duration stays bounded in 5..=6s (freezing `ticks_total` at 6.0s rather than extending to 9s).
#[test]
#[ignore = "pv3 RED: every tick a silence pauses Arcane Curse grows ticks_total via prolong(1) (expected 5..=6s, ours 9.033s)"]
fn a_curse_that_a_silence_holds_up_is_told_with_a_full_length_of_five_seconds() {
    let (mut s, silencer, target) = scene(HeroId::SILENCER, "silencer_curse_of_the_silent");
    let curse = effect("modifier_silencer_curse_of_the_silent");
    s.hero(silencer)
        .cast_on(ab("silencer_curse_of_the_silent"), arena_east(250))
        .until_effect(target, curse);
    s.advance(1500.ms());
    assert_eq!(s.view(target).effect_duration(curse), Some(6.s()));
    s.hero(silencer)
        .control(target, ControlKind::Silence, 4.s());
    s.advance(3.s());
    assert!(s.view(target).has_effect(Ef::SILENCED));
    let dur = s
        .view(target)
        .effect_duration(curse)
        .expect("paused Arcane Curse remains on the target");
    assert!(
        (5.s()..=6.s()).contains(&dur),
        "paused Arcane Curse length must stay within 5..=6 s, got {dur:?}"
    );
}

/// Three sprays are one icon with a 3 on it in live: one `modifier_bristleback_quill_spray` with
/// s = 3, over three hidden `modifier_bristleback_quill_spray_stack`.
#[test]
fn stacks_that_run_out_one_by_one_are_told_as_one_row_with_their_count() {
    let spray = effect("modifier_bristleback_quill_spray");
    let (mut s, bristleback, target) = scene(HeroId::BRISTLEBACK, "bristleback_quill_spray");
    s.hero(bristleback)
        .cast(ab("bristleback_quill_spray"))
        .until_effect(target, spray);
    assert_eq!(s.view(target).effect_count(spray), 1);
    for _ in 0..2 {
        s.advance(3500.ms());
        s.hero(bristleback)
            .cast(ab("bristleback_quill_spray"))
            .until_cast();
    }
    s.advance(500.ms());
    let view = s.view(target);
    assert_eq!(
        (view.effect_count(spray), view.effect_stacks(spray)),
        (1, Some(3))
    );
}

/// As the older of two Burning Spears runs out, live goes on telling
/// `modifier_huskar_burning_spear_debuff` with d = 9.000: s = 2, r = 2.400, then s = 1, r = 0.900.
#[test]
#[ignore = "pv3 RED: the full length of a counter shrinks with its older stacks; live d = 9.000, ours 1.967"]
fn a_counter_keeps_its_full_length_when_its_older_stacks_run_out() {
    let (spear, burn) = (
        "huskar_burning_spear",
        effect("modifier_huskar_burning_spear_debuff"),
    );
    let (mut s, huskar, target) = scene(HeroId::HUSKAR, spear);
    s.hero(huskar)
        .cast_on(ab(spear), target)
        .until_effect(target, burn);
    s.hero(huskar).stop();
    s.advance(1500.ms());
    s.hero(huskar).cast_on(ab(spear), target).until_cast();
    s.advance(1.s());
    s.hero(huskar).stop();
    let both = s.view(target);
    assert_eq!(
        (both.effect_stacks(burn), both.effect_duration(burn)),
        (Some(2), Some(9.s()))
    );
    s.wait_until(10.s(), "the older spear burns out", |s| {
        s.view(target).effect_stacks(burn) == Some(1)
    });
    assert_eq!(s.view(target).effect_duration(burn), Some(9.s()));
}

/// Whether Roshan strikes a Riki that attacks him in his pit within 2 s, `hides` telling whether
/// Riki has first cut at him from Tricks of the Trade and broken it off.
fn roshan_strikes_back(hides: bool) -> bool {
    let tricks = ab("riki_tricks_of_the_trade");
    let (mut s, [riki, _lion]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .seats([
            Seat::rad(HeroId::RIKI).level(25).learn(tricks, 4),
            Seat::dire(HeroId::LION).level(25),
        ])
        .build();
    s.start_game();
    let (roshan, pit) = s.find_roshan_in_pit(riki);
    if hides {
        s.hero(riki).cast_on(tricks, pit).until_cast();
        s.advance(1.s());
        s.hero(riki).stop();
    }
    let mark = s.checkpoint();
    s.hero(riki).attack(roshan);
    s.advance(2.s());
    s.events_for(riki).since(mark).damaged(riki).any()
}

/// Roshan turns on one he could not see the moment he can. Live: Riki breaks off Tricks of the
/// Trade at tick 45 and orders an attack; by tick 60 `GetAttackTarget` is Riki, whose health falls
/// from 1800 to 1771 by tick 66.
#[test]
fn roshan_strikes_an_attacker_that_comes_out_of_hiding() {
    assert!(roshan_strikes_back(false), "he strikes one he has seen");
    assert!(roshan_strikes_back(true), "he strikes one that hid");
}

/// How far through the air a Centaur is told to be 0.4 s after `item` or `spell` took it.
fn told_airborne(hero: HeroId, by: Result<&str, ItemId>) -> Option<ForcedPhase> {
    let mut caster = Seat::rad(hero).east(0).facing(arena_east(900)).level(20);
    caster = match by {
        Ok(spell) => caster.learn(ab(spell), 4),
        Err(item) => caster.item(item),
    };
    let (mut s, [caster, target, far]) = TestServer::arena([
        caster,
        Seat::dire(HeroId::CENTAUR)
            .east(150)
            .facing(arena_east(-900))
            .level(20),
        Seat::dire(HeroId::LION)
            .east(700)
            .facing(arena_east(-900))
            .level(20),
    ])
    .passive()
    .build();
    match by {
        Ok("tiny_toss") => {
            s.hero(caster).cast_on(ab("tiny_toss"), far).until_cast();
        }
        Ok(spell) => {
            s.hero(caster).cast_on(ab(spell), target).until_cast();
        }
        Err(item) => {
            s.hero(caster).use_item_on(item, target).until_cast();
        }
    }
    s.advance(400.ms());
    s.view(target).forced.map(|forced| forced.phase)
}

/// Live: `IsCurrentlyVerticalMotionControlled` through the whole flight, 604 above the ground at
/// its top.
#[test]
#[ignore = "pv3 RED: the flight of a toss is told of by no forced view; live is lifted by motion control up to 604, ours None"]
fn a_tossed_hero_is_told_as_airborne() {
    let airborne = Some(ForcedPhase::Airborne);
    assert_eq!(told_airborne(HeroId::LION, Err(ItemId::CYCLONE)), airborne);
    assert_eq!(told_airborne(HeroId::TINY, Ok("tiny_toss")), airborne);
}

/// Live: `IsCurrentlyVerticalMotionControlled` through the whole lift, 186 to 207 above the ground.
#[test]
#[ignore = "pv3 RED: the flight of a lift is told of by no forced view; live is lifted by motion control up to 207, ours None"]
fn a_telekinetically_lifted_hero_is_told_as_airborne() {
    let airborne = Some(ForcedPhase::Airborne);
    assert_eq!(told_airborne(HeroId::LION, Err(ItemId::CYCLONE)), airborne);
    assert_eq!(
        told_airborne(HeroId::RUBICK, Ok("rubick_telekinesis")),
        airborne
    );
}

#[test]
fn stuns_and_roots_hold_for_exact_told_ticks_for_pre_and_post_movement_disables() {
    use dotaoss_proto::AbilityId as Ab;

    let cases = [
        // Post-movement disables (applied after walk in tracking/actions phases).
        ("storm_bolt", HeroId::SVEN, Ab::STORM_BOLT, true),
        ("frostbite", HeroId::CRYSTAL_MAIDEN, Ab::FROSTBITE, true),
        ("fissure", HeroId::EARTHSHAKER, Ab::FISSURE, false),
        // Pre-movement disables (applied during Phase::Effects before walk).
        ("earth_spike", HeroId::LION, Ab::EARTH_SPIKE, false),
        ("ravage", HeroId::TIDEHUNTER, Ab::RAVAGE, false),
        ("ice_path", HeroId::JAKIRO, Ab::ICE_PATH, false),
    ];

    for (name, hero, ability, on_unit) in cases {
        let (mut s, [caster, foe]) = TestServer::arena([
            Seat::rad(hero).level(25).max_abilities(),
            Seat::dire(HeroId::AXE).east(300).level(25),
        ])
        .passive()
        .build();
        s.hero(foe).move_to(arena_east(2500));
        s.advance(200.ms());
        let aim = s.view(foe).pos;
        let tried = if on_unit {
            s.hero(caster).try_cast_on(ability, foe)
        } else {
            s.hero(caster).try_cast_on(ability, aim)
        };
        if !tried.is_accepted() {
            assert!(
                s.hero(caster).try_cast(ability).is_accepted(),
                "{name} cast accepted"
            );
        }

        let tick = std::time::Duration::from_nanos(33_333_334);
        let (mut before, mut told, mut still) = (s.view(foe).pos, None, 0u32);
        for _ in 0..150 {
            s.advance(tick);
            let v = s.view(foe);
            let disabled = v.is_stunned() || v.is_rooted();
            let stood = v.pos == before;
            before = v.pos;
            if told.is_none() && disabled {
                told = v
                    .effects
                    .iter()
                    .filter(|e| e.effective_controls != 0)
                    .filter_map(|e| e.time.map(|t| t.left.count()))
                    .max();
            }
            if told.is_some() {
                if stood {
                    still += 1;
                } else if !disabled {
                    break;
                }
            }
        }
        let expected = told.unwrap_or_else(|| panic!("{name} must apply a timed stun/root"));
        assert_eq!(
            still, expected,
            "{name} must hold movement for exactly its told {expected} ticks, stood {still}"
        );
    }
}
