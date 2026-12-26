//! What the client is told about Clockwerk: his ability bar, the reach of his abilities and his
//! effect rows. `observe()` does not see them, so every value below was read off live Dota 7029
//! (`GetAbilityByIndex` + `IsHidden`, `GetEffectiveCastRange`, `FindAllModifiers`).

use dotaoss_scenarios::helpers::prelude::*;

/// The buttons on the bar, left to right.
fn bar(s: &TestServer, hero: SeatHandle) -> Vec<&'static str> {
    let view = s.view(hero).as_view();
    let shown = view.abilities.iter().filter(|button| button.visible());
    shown.filter_map(|button| button.id.key()).collect()
}

#[test]
#[ignore = "pv3 RED: in flight the bar shows Jetpack and, at its end, its toggle: live \
            rattletrap_jetpack_toggle stands in the place of rattletrap_jetpack, Rust shows both"]
fn jetpack_toggle_takes_the_place_of_jetpack_in_flight() {
    let (mut s, [clockwerk, _]) = arena_of([
        Seat::rad(Hero::RATTLETRAP)
            .level(18)
            .learn(Ab::HOOKSHOT, 3)
            .shard()
            .scepter()
            .held()
            .no_auto_attack(),
        dire(Hero::PUDGE, 1400).held().no_auto_attack(),
    ]);
    s.advance(200.ms());
    assert_eq!(
        bar(&s, clockwerk),
        [
            "rattletrap_battery_assault",
            "rattletrap_power_cogs",
            "rattletrap_rocket_flare",
            "rattletrap_overclocking",
            "rattletrap_jetpack",
            "rattletrap_hookshot",
            "rattletrap_armor_power",
        ]
    );
    s.hero(clockwerk).cast(Ab::JETPACK).until_cast();
    s.advance(100.ms());
    assert_eq!(
        bar(&s, clockwerk),
        [
            "rattletrap_battery_assault",
            "rattletrap_power_cogs",
            "rattletrap_rocket_flare",
            "rattletrap_overclocking",
            "rattletrap_jetpack_toggle",
            "rattletrap_hookshot",
            "rattletrap_armor_power",
        ]
    );
}

#[test]
#[ignore = "pv3 RED: Hookshot tells the reach of its first rank at every rank: live 2000 / 2500 / \
            3000, Rust 2000 / 2000 / 2000"]
fn hookshot_reach_follows_its_rank() {
    let reach = [1, 2, 3].map(|rank| {
        let (s, [clockwerk, _]) = duel(
            Seat::rad(Hero::RATTLETRAP)
                .level(18)
                .learn(Ab::HOOKSHOT, rank),
            dire(Hero::PUDGE, 1400),
        );
        s.view(clockwerk).ability_range(Ab::HOOKSHOT)
    });
    assert_eq!(reach, [2000, 2500, 3000]);
}

#[test]
#[ignore = "pv3 RED: the row of eaten Chainmails has a key without a name or tooltip: live \
            modifier_rattletrap_junk_mail, Rust modifier_rattletrap_armor_power_chainmail"]
fn eaten_chainmail_is_told_as_junk_mail() {
    let (mut s, [clockwerk, _]) = duel(
        Seat::rad(Hero::RATTLETRAP).item("item_chainmail"),
        dire(Hero::PUDGE, 800),
    );
    s.hero(clockwerk)
        .use_item_on("item_chainmail", clockwerk)
        .until_cast();
    s.advance(100.ms());
    // Control: the row counts the Chainmail.
    let row = s
        .view(clockwerk)
        .effect(Ef::ARMOR_POWER_CHAINMAIL)
        .expect("on");
    assert_eq!(row.stacks, Some(1));
    assert_eq!(row.id.key(), Some("modifier_rattletrap_junk_mail"));
}

#[test]
#[ignore = "pv3 RED: the slow after Overclocking has a key without a name or tooltip: live \
            modifier_rattletrap_overheated, Rust modifier_rattletrap_overclocking_debuff"]
fn slow_after_overclocking_is_told_as_overheated() {
    let (mut s, [clockwerk, _]) = duel(
        Seat::rad(Hero::RATTLETRAP).level(18).scepter(),
        dire(Hero::PUDGE, 800),
    );
    s.hero(clockwerk).cast(Ab::OVERCLOCKING).until_cast();
    s.wait_for_effect(clockwerk, Ef::OVERCLOCKING_DEBUFF, 20.s());
    let row = s
        .view(clockwerk)
        .effect(Ef::OVERCLOCKING_DEBUFF)
        .expect("on");
    // Control: the row lasts its 3 seconds.
    assert_eq!(
        s.view(clockwerk).effect_duration(Ef::OVERCLOCKING_DEBUFF),
        Some(3.s())
    );
    assert_eq!(row.id.key(), Some("modifier_rattletrap_overheated"));
}

#[test]
#[ignore = "pv3 RED: Hookshot's told reach leaves out the holder's cast range bonuses: live 2200 \
            with an Aether Lens, Rust 2000"]
fn rattletrap_hookshot_reach_includes_an_aether_lens() {
    let (mut s, [clockwerk, _]) = duel(
        Seat::rad(Hero::RATTLETRAP).level(18).learn(Ab::HOOKSHOT, 1),
        dire(Hero::PUDGE, 1400),
    );
    // Control: bare R1 Hookshot reach is 2000.
    assert_eq!(s.view(clockwerk).ability_range(Ab::HOOKSHOT), 2000);
    s.hero(clockwerk).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(clockwerk).ability_range(Ab::HOOKSHOT), 2200);
}

#[test]
#[ignore = "pv3 RED: toggling Jetpack off leaves no tracker effect row on Clockwerk: live \
            modifier_rattletrap_jetpack_tracker (dur 6s), Rust none"]
fn rattletrap_jetpack_keeps_a_tracker_row_when_toggled_off() {
    let (mut s, [clockwerk, _]) = duel(
        Seat::rad(Hero::RATTLETRAP).level(18).shard(),
        dire(Hero::PUDGE, 1400),
    );
    s.hero(clockwerk).cast(Ab::JETPACK).until_cast();
    s.advance(1.2.s());
    // Control: Jetpack is active before toggling off.
    assert!(s.view(clockwerk).effect(Ef::JETPACK).is_some());
    s.hero(clockwerk).cast(Ab::JETPACK_TOGGLE).until_cast();
    s.advance(100.ms());
    // Live Dota 7029 keeps `modifier_rattletrap_jetpack_tracker` (dur=6.00s) while toggled off.
    assert!(
        s.view(clockwerk)
            .effects
            .iter()
            .any(|row| row.id.key() == Some("modifier_rattletrap_jetpack_tracker")),
        "expected modifier_rattletrap_jetpack_tracker while Jetpack is toggled off: {:?}",
        s.view(clockwerk)
            .effects
            .iter()
            .map(|r| r.id.key())
            .collect::<Vec<_>>()
    );
}

#[test]
#[ignore = "pv3 RED: Power Cogs accept player orders instead of rejecting as uncontrollable \
            summons: Order::Move returns Ok instead of RejectReason::NotYourUnit"]
fn rattletrap_power_cog_rejects_player_orders() {
    let (mut s, [clockwerk, _]) = duel(
        Seat::rad(Hero::RATTLETRAP)
            .level(7)
            .learn(Ab::POWER_COGS, 1),
        dire(Hero::PUDGE, 1400),
    );
    s.hero(clockwerk).cast(Ab::POWER_COGS).until_cast();
    let cog = s.wait_spawn(clockwerk, "Power Cog", |u| u.kind == UnitKind::WardCombat);
    s.unit(cog)
        .try_order(dotaoss_proto::Order::Move {
            target: dotaoss_proto::NavTarget::None,
        })
        .expect_rejected(dotaoss_proto::RejectReason::NotYourUnit);
}
