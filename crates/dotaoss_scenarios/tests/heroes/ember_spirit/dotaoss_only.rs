//! What Ember Spirit's client is told, read off live Dota 7.42a (build 7029) with
//! `FindAllModifiers`, `GetStackCount` and `GetDuration`.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, Inflictor};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_offset};

/// Live holds one `modifier_ember_spirit_fire_remnant_timer`, "Fire Remnants expire after 45
/// seconds", for each Remnant.
#[test]
#[ignore = "pv3 RED: no effect tells when a Fire Remnant runs out: live counts 45 s down for each of two, dotaoss for none"]
fn each_fire_remnant_counts_down_on_ember() {
    let (mut s, [ember, _]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(18)
            .learn(Ab::FIRE_REMNANT, 3),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    for dx in [300, 600] {
        s.hero(ember)
            .cast_on(Ab::FIRE_REMNANT, arena_offset(dx, 200))
            .until_cast();
        s.advance(700.ms());
    }
    // Control: two of the three charges are out.
    assert_eq!(s.view(ember).ability_charges(Ab::FIRE_REMNANT), 1);
    let clocks: Vec<u32> = s
        .view(ember)
        .as_view()
        .effects
        .iter()
        .filter(|e| e.inflictor == Some(Inflictor::Ability(Ab::FIRE_REMNANT)))
        .filter_map(|e| e.time.map(|t| t.total))
        .map(|t| t.count())
        .collect();
    assert_eq!(clocks, [45 * 30; 2]);
}

/// What is left of a barrier is told by `barriers`; Dota's icon has no number.
#[test]
#[ignore = "pv3 RED: Flame Guard's icon is told what is left of its barrier as a count of stacks: live reads 0, dotaoss 300"]
fn flame_guard_is_not_told_as_stacked() {
    let (mut s, [ember, _]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(7)
            .learn(Ab::FLAME_GUARD, 4),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.hero(ember).cast(Ab::FLAME_GUARD).until_cast();
    s.advance(300.ms());
    // Control: the barrier is told where it belongs.
    assert!(s.view(ember).barrier_remaining(Ef::FLAME_GUARD) > 0);
    assert_eq!(s.view(ember).effect_stacks(Ef::FLAME_GUARD).unwrap_or(0), 0);
}

/// Live build 7029: standing beside Ember Spirit puts `modifier_ember_spirit_immolation_debuff`
/// on the burned enemy.
#[test]
#[ignore = "pv3 RED: Immolation damages enemies without applying modifier_ember_spirit_immolation_debuff (live Dota 7029: present; dotaoss: absent)"]
fn immolation_lays_its_burn_debuff_on_burned_enemies() {
    let (mut s, [_ember, pudge]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT).level(7),
        Seat::dire(HeroId::PUDGE).east(140).item("item_heart"),
    ])
    .passive()
    .build();
    let m = s.checkpoint();
    s.advance(1.5.s());
    // Control: Immolation is actually damaging Pudge.
    assert!(
        s.events_for(pudge)
            .since(m)
            .damaged(pudge)
            .by_ability(Ab::IMMOLATION)
            .total()
            > 0
    );
    assert!(
        s.view(pudge).has_effect(Ef::IMMOLATION_DEBUFF),
        "live 7029 puts modifier_ember_spirit_immolation_debuff on burned enemies"
    );
}

/// Live build 7029: Flame Guard puts `modifier_ember_spirit_flame_guard_debuff` (`d = 0.50`) on
/// enemies burned by the aura.
#[test]
#[ignore = "pv3 RED: Flame Guard damages enemies without applying modifier_ember_spirit_flame_guard_debuff (live Dota 7029: present with 0.5 s linger; dotaoss: absent)"]
fn flame_guard_lays_its_burn_debuff_on_burned_enemies() {
    let (mut s, [ember, pudge]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(7)
            .learn(Ab::FLAME_GUARD, 4),
        Seat::dire(HeroId::PUDGE).east(300).item("item_heart"),
    ])
    .passive()
    .build();
    let m = s.checkpoint();
    s.hero(ember).cast(Ab::FLAME_GUARD).until_cast();
    s.advance(1.0.s());
    // Control: Flame Guard is damaging Pudge.
    assert!(
        s.events_for(pudge)
            .since(m)
            .damaged(pudge)
            .by_ability(Ab::FLAME_GUARD)
            .total()
            > 0
    );
    let has_fg_debuff = s.view(pudge).effects.iter().any(|e| {
        dotaoss_core::effect_def(e.id)
            .is_some_and(|def| def.key == "modifier_ember_spirit_flame_guard_debuff")
    });
    assert!(
        has_fg_debuff,
        "live 7029 puts modifier_ember_spirit_flame_guard_debuff on burned enemies"
    );
}

/// Live build 7029: `ember_spirit_fire_remnant` tells reach 1400 bare, 3000 with Aghanim's
/// Scepter, and 3200 with Scepter + Aether Lens.
#[test]
#[ignore = "pv3 RED: Fire Remnant told cast range ignores Scepter 3000 and Aether Lens +200 (live Dota 7029 with Scepter: 3000; dotaoss: 1400)"]
fn fire_remnant_told_reach_includes_scepter_and_aether_lens() {
    let (mut s, [ember, _]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(18)
            .learn(Ab::FIRE_REMNANT, 3),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    // Control: bare cast range is 1400 in both engines.
    assert_eq!(s.view(ember).ability(Ab::FIRE_REMNANT).range(), Some(1400));

    s.hero(ember).scepter();
    s.advance(100.ms());
    assert_eq!(s.view(ember).ability(Ab::FIRE_REMNANT).range(), Some(3000));

    s.hero(ember).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(ember).ability(Ab::FIRE_REMNANT).range(), Some(3200));
}

/// Live build 7029: `ember_spirit_sleight_of_fist` tells reach 650 bare and 850 with Aether Lens.
#[test]
#[ignore = "pv3 RED: Sleight of Fist told cast range ignores Aether Lens +200 (live Dota 7029: 850; dotaoss: 650)"]
fn sleight_of_fist_told_reach_includes_aether_lens() {
    let (mut s, [ember, _]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(7)
            .learn(Ab::SLEIGHT_OF_FIST, 4),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    // Control: bare cast range is 650 in both engines.
    assert_eq!(
        s.view(ember).ability(Ab::SLEIGHT_OF_FIST).range(),
        Some(650)
    );

    s.hero(ember).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(
        s.view(ember).ability(Ab::SLEIGHT_OF_FIST).range(),
        Some(850)
    );
}

/// Activate Fire Remnant shares Fire Remnant's rank and has global range (`None` / `0` in `dotaoss`,
/// rather than pinning Valve's legacy WC3 `99999` KV sentinel).
#[test]
fn activate_fire_remnant_shares_rank_and_has_global_reach() {
    let (s, [ember, _]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(18)
            .learn(Ab::FIRE_REMNANT, 3),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    assert_eq!(
        s.view(ember).ability(Ab::ACTIVATE_FIRE_REMNANT).level,
        Some(3)
    );
    assert_eq!(
        s.view(ember).ability(Ab::ACTIVATE_FIRE_REMNANT).range(),
        Some(0)
    );
}

/// Client projection contract: Sleight of Fist hides Ember Spirit's body while slashing
/// (`StatusFlags::HIDDEN_BODY`; already wired via `stats/fold.rs:921`).
#[test]
fn sleight_of_fist_projects_hidden_body_during_slashes() {
    use dotaoss_proto::StatusFlags;
    use dotaoss_testkit::arena_east;

    let (mut s, [ember, _f1, _f2, _f3]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(10)
            .learn(Ab::SLEIGHT_OF_FIST, 4),
        Seat::dire(HeroId::PUDGE).east(300),
        Seat::dire(HeroId::SVEN).offset(300, 120),
        Seat::dire(HeroId::AXE).offset(300, -120),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(ember)
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(300))
        .until_cast();
    s.advance(150.ms());
    let view = s.view(ember);
    assert!(
        view.has_effect(Ef::SLEIGHT_OF_FIST_CASTER) && view.has_status(StatusFlags::INVULNERABLE),
        "control: Ember Spirit is mid-Sleight of Fist and invulnerable"
    );
    assert!(
        view.has_status(StatusFlags::HIDDEN_BODY),
        "Sleight of Fist must project StatusFlags::HIDDEN_BODY while slashing"
    );
}

/// Client projection contract: Activate Fire Remnant dash hides Ember Spirit's body during zip
/// (`StatusFlags::HIDDEN_BODY`), whereas `ember_spirit/definition.rs:72` omits it.
#[test]
#[ignore = "pv3 RED: R4-092 Ember Spirit Activate Fire Remnant dash does not project StatusFlags::HIDDEN_BODY during zip (ember_spirit/definition.rs:72)"]
fn fire_remnant_dash_projects_hidden_body_during_zip() {
    use dotaoss_proto::StatusFlags;
    use dotaoss_testkit::arena_east;

    let (mut s, [ember, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(18)
            .learn(Ab::FIRE_REMNANT, 3),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(ember)
        .cast_on(Ab::FIRE_REMNANT, arena_east(1200))
        .until_cast();
    s.advance(1.2.s());
    s.hero(ember)
        .cast_on(Ab::ACTIVATE_FIRE_REMNANT, arena_east(1200))
        .until_cast();
    s.advance(200.ms());
    let view = s.view(ember);
    assert!(
        view.has_effect(Ef::FIRE_REMNANT_DASH) && view.has_status(StatusFlags::INVULNERABLE),
        "control: Ember Spirit is mid-Fire Remnant dash and invulnerable"
    );
    assert!(
        view.has_status(StatusFlags::HIDDEN_BODY),
        "Activate Fire Remnant dash must project StatusFlags::HIDDEN_BODY while zipping"
    );
}
