//! What the client is told about Chaos Knight: his ability bar, the reach of his abilities and his
//! effect rows. `observe()` does not see them, so every value below was read off live Dota 7029
//! (`GetAbilityByIndex` + `IsHidden`, `GetEffectiveCastRange`, `FindAllModifiers`).

use dotaoss_scenarios::helpers::prelude::*;

/// The buttons on the bar, left to right.
fn bar(s: &TestServer, hero: SeatHandle) -> Vec<&'static str> {
    let view = s.view(hero).as_view();
    let shown = view.abilities.iter().filter(|button| button.visible());
    shown.filter_map(|button| button.id.key()).collect()
}

fn chaos_knight_far_from_pudge() -> (TestServer, SeatHandle) {
    let (s, [ck, _]) = arena_of([
        Seat::rad(Hero::CHAOS_KNIGHT)
            .level(18)
            .learn(Ab::PHANTASM, 3)
            .held()
            .no_auto_attack(),
        dire(Hero::PUDGE, 2400).held().no_auto_attack(),
    ]);
    (s, ck)
}

#[test]
#[ignore = "pv3 RED: during the charge the bar moves the last place: live \
            chaos_knight_armageddons_flank_end stands in the place of chaos_knight_armageddon, \
            before chaos_knight_phantasm, Rust shows it after chaos_knight_phantasm"]
fn flank_end_takes_the_place_of_armageddon_during_the_charge() {
    let (mut s, ck) = chaos_knight_far_from_pudge();
    assert_eq!(
        bar(&s, ck),
        [
            "chaos_knight_chaos_bolt",
            "chaos_knight_reality_rift",
            "chaos_knight_chaos_strike",
            "chaos_knight_armageddon",
            "chaos_knight_phantasm",
        ]
    );
    s.hero(ck).cast(Ab::PHANTASM).until_cast();
    s.advance(1.s());
    s.hero(ck).cast_on(Ab::ARMAGEDDON, arena_east(900));
    s.wait_effect(ck, Ef::ARMAGEDDON_CHARGE);
    assert_eq!(
        bar(&s, ck),
        [
            "chaos_knight_chaos_bolt",
            "chaos_knight_reality_rift",
            "chaos_knight_chaos_strike",
            "chaos_knight_armageddons_flank_end",
            "chaos_knight_phantasm",
        ]
    );
}

#[test]
#[ignore = "pv3 RED: Reality Rift tells the reach of its first rank at every rank: live 600 / 650 / \
            700 / 750, Rust 600 / 600 / 600 / 600"]
fn reality_rift_reach_follows_its_rank() {
    let reach = [1, 2, 3, 4].map(|rank| {
        let (s, [ck, _]) = duel(
            Seat::rad(Hero::CHAOS_KNIGHT)
                .level(7)
                .learn(Ab::REALITY_RIFT, rank),
            dire(Hero::PUDGE, 500),
        );
        s.view(ck).ability_range(Ab::REALITY_RIFT)
    });
    assert_eq!(reach, [600, 650, 700, 750]);
}

#[test]
#[ignore = "pv3 RED: the speed Armageddon gathers on the move is told by no row: live \
            modifier_chaos_knight_armageddon counts it (stack count 5 with 330 move speed), Rust \
            has no such row"]
fn armageddon_row_counts_the_speed_gathered_on_the_move() {
    let (mut s, ck) = chaos_knight_far_from_pudge();
    s.hero(ck).move_to(arena_east(1200));
    // Control: a second on the move brings 5 of speed.
    s.wait_until(3.s(), "the first 5 of speed", |s| {
        s.view(ck).as_view().move_speed == Fixed::from_int(330)
    });
    let rows = &s.view(ck).as_view().effects;
    let gathered = rows
        .iter()
        .find(|row| row.id.key() == Some("modifier_chaos_knight_armageddon"));
    assert_eq!(gathered.map(|row| row.stacks), Some(Some(5)));
}

#[test]
fn damage_range_told_holds_the_damage_shown_when_all_base_damage_is_taken_off() {
    for (items, shown) in [(&["item_rapier"][..], 343), (&[][..], -7)] {
        let (s, ck) = super::ck_under_atrophy_smash_and_howl(items);
        let view = s.view(ck).as_view();
        let (least, greatest) = (view.attack_damage_min, view.attack_damage_max);
        assert!(least < greatest, "{least} to {greatest}");
        assert!(
            (least..=greatest).contains(&shown),
            "{shown} of {least} to {greatest}"
        );
    }
}
