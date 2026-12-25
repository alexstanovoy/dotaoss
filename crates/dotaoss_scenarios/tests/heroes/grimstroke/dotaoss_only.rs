//! What the client is told about Grimstroke: the reach of his abilities, his effects, and his
//! Phantom. `observe()` does not see them, so every value below was read off live Dota 7029
//! (`GetEffectiveCastRange`, `FindAllModifiers`, `IsControllableByAnyPlayer`).

use dotaoss_scenarios::helpers::prelude::*;

#[test]
#[ignore = "pv3 RED: Ink Swell tells the reach of its first rank at every rank: live 650 / 700 / \
            750 / 800, Rust 650 / 650 / 650 / 650"]
fn ink_swell_reach_follows_its_rank() {
    let reach = [1, 2, 3, 4].map(|rank| {
        let (s, [grim, _]) = duel(
            Seat::rad(Hero::GRIMSTROKE)
                .level(7)
                .learn(Ab::INK_SWELL, rank),
            dire(Hero::SVEN, 600),
        );
        s.view(grim).ability_range(Ab::INK_SWELL)
    });
    assert_eq!(reach, [650, 700, 750, 800]);
}

#[test]
#[ignore = "pv3 RED: Dark Portrait puts an invented effect name on its illusion: live Dota 7029 \
            uses modifier_grimstroke_scepter_buff, dotaoss uses modifier_grimstroke_dark_portrait_buff"]
fn dark_portrait_illusion_buff_goes_by_its_dota_name() {
    let (mut s, [grim, foe]) = duel(
        Seat::rad(Hero::GRIMSTROKE).level(18).scepter(),
        dire(Hero::PUDGE, 400),
    );
    s.advance(100.ms());
    s.hero(grim).cast_on(Ab::DARK_PORTRAIT, foe).until_cast();
    s.advance(500.ms());
    let ill = s.illusion(grim, 0);
    let keys: Vec<&'static str> = s
        .unit_view(ill)
        .effects
        .iter()
        .filter_map(|row| row.id.key())
        .collect();
    assert!(
        keys.contains(&"modifier_grimstroke_scepter_buff"),
        "expected modifier_grimstroke_scepter_buff on Dark Portrait illusion, got {keys:?}"
    );
}

#[test]
#[ignore = "pv3 RED: Stroke of Fate told reach leaves out its L25R +70% talent: live Dota 7029 \
            reads 2380 (1400 * 1.7), dotaoss reads 1400"]
fn stroke_of_fate_reach_includes_its_l25_talent() {
    let (s_base, [g_base, _]) = duel(
        Seat::rad(Hero::GRIMSTROKE)
            .level(25)
            .learn(Ab::STROKE_OF_FATE, 4),
        dire(Hero::SVEN, 900),
    );
    assert_eq!(s_base.view(g_base).ability_range(Ab::STROKE_OF_FATE), 1400);

    let (s_tal, [g_tal, _]) = duel(
        Seat::rad(Hero::GRIMSTROKE)
            .level(25)
            .learn(Ab::STROKE_OF_FATE, 4)
            .talent("special_bonus_unique_grimstroke_3"),
        dire(Hero::SVEN, 900),
    );
    assert_eq!(s_tal.view(g_tal).ability_range(Ab::STROKE_OF_FATE), 2380);
}
