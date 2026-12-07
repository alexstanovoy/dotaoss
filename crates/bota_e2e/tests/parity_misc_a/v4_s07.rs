//! Dota 7.42a gameplay & replay parity suite (migrated from `parity_v4_s07.rs`, 13 tests).

use bota_core::{DOTA_ID, RuneSpotKind, map_of};
use bota_proto::{
    AbilityId, EffectId, Fixed, HeroId, Inflictor, ItemId, Order, RuneKind, TalentSlot, Target,
    Team, Vec2,
};
use bota_testkit::{ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, ms, secs};

#[test]
fn dragon_knight_elder_dragon_form_increases_breathe_fire_cast_range_by_350() {
    let (mut s, [dk, _axe]) = TestServer::arena_duel_at(HeroId::DRAGON_KNIGHT, HeroId::AXE, 1200);
    s.hero(dk).level(18).skills(&[
        (AbilityId::BREATHE_FIRE, 4),
        (AbilityId::ELDER_DRAGON_FORM, 3),
    ]);
    assert_eq!(
        s.view(dk).ability(AbilityId::BREATHE_FIRE).range,
        Some(1000)
    );
    s.hero(dk).cast(AbilityId::ELDER_DRAGON_FORM).until_cast();
    assert!(s.view(dk).has_effect(EffectId::ELDER_DRAGON_FORM));
    assert_eq!(
        s.view(dk).ability(AbilityId::BREATHE_FIRE).range,
        Some(1350)
    );
}

#[test]
fn dragon_knight_elder_dragon_splash_does_not_apply_wyrms_wrath_to_secondary_targets() {
    let (mut s, [dk, axe, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DRAGON_KNIGHT)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::WYRMS_WRATH, 4)
                .learn(AbilityId::ELDER_DRAGON_FORM, 2),
            SeatSpec::dire(HeroId::AXE).at(arena_east(300)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(450)),
        ])
        .build();
    s.hero(axe)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(300));
    s.hero(sven)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(450));
    s.hero(dk).cast(AbilityId::ELDER_DRAGON_FORM).until_cast();
    let mark = s.checkpoint();
    s.hero(dk).attack(axe).until_hit();
    s.hero(dk).stop();
    s.advance(ms(200));
    assert!(s.ability_damage_since(dk, mark, AbilityId::WYRMS_WRATH, axe) > 0);
    assert_eq!(
        s.ability_damage_since(dk, mark, AbilityId::WYRMS_WRATH, sven),
        0
    );
}

#[test]
fn arc_warden_magnetic_field_pulls_and_activates_bounty_rune() {
    let bounty_spot = map_of(DOTA_ID)
        .rune_spots
        .iter()
        .find(|spot| spot.kind == RuneSpotKind::Jungle(Team::Radiant))
        .expect("Radiant bounty rune spot")
        .at;
    let (mut s, [aw, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ARC_WARDEN)
                .at(bounty_spot + Vec2::from_ints(-450, 0))
                .level(6)
                .learn(AbilityId::MAGNETIC_FIELD, 4),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(14000, 14000)),
        ])
        .build();
    s.start_game();
    s.spawn_rune(RuneKind::Bounty, bounty_spot);
    s.advance(ms(150));
    let start_pos = s
        .view_of(aw)
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Bounty)
        .expect("visible Bounty Rune")
        .pos;
    let gold_before = s.player(aw).gold;
    let field_center = s.view(aw).pos;
    s.hero(aw)
        .cast_on(AbilityId::MAGNETIC_FIELD, field_center)
        .until_cast();
    s.advance(secs(1.5));
    let moved_or_activated = match s
        .view_of(aw)
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Bounty)
    {
        None => s.player(aw).gold > gold_before,
        Some(rune) => rune.pos != start_pos,
    };
    assert!(
        moved_or_activated,
        "Magnetic Field must pull and/or activate visible Bounty Rune"
    );
}

#[test]
fn arc_warden_flux_deals_no_damage_after_basic_dispel_in_final_interval() {
    let (mut s, [aw, axe]) = TestServer::arena_duel_at(HeroId::ARC_WARDEN, HeroId::AXE, 500);
    s.hero(aw).level(7).skills(&[(AbilityId::FLUX, 4)]);
    s.hero(axe)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .item(ItemId::LOTUS_ORB)
        .at(arena_east(500));
    s.hero(aw).cast_on(AbilityId::FLUX, axe).until_cast();
    s.wait_for_effect(axe, EffectId::FLUX_DEBUFF, secs(1.0));
    // Advance to 5.6s (after 11th 0.5s beat, inside final 0.5s before 6.0s).
    s.advance(secs(5.6));
    assert!(s.view(axe).has_effect(EffectId::FLUX_DEBUFF));
    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    s.advance(ms(50));
    assert!(!s.view(axe).has_effect(EffectId::FLUX_DEBUFF));
    let mark = s.checkpoint();
    s.advance(secs(1.0));
    assert_eq!(s.ability_damage_since(aw, mark, AbilityId::FLUX, axe), 0);
}

#[test]
fn faceless_void_shard_time_dilation_self_buff_pauses_in_chronosphere() {
    let (mut s, [fv, axe]) = TestServer::arena_duel_at(HeroId::FACELESS_VOID, HeroId::AXE, 200);
    s.hero(fv)
        .level(18)
        .shard()
        .skills(&[(AbilityId::TIME_DILATION, 4), (AbilityId::CHRONOSPHERE, 3)]);
    s.hero(axe)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(200));

    s.hero(fv).cast(AbilityId::TIME_DILATION).until_cast();
    s.wait_for_effect(fv, EffectId::TIME_DILATION_SELFBUFF, secs(1.0));
    s.hero(fv)
        .cast_on(AbilityId::CHRONOSPHERE, ARENA_WEST)
        .until_cast();
    s.wait_for_effect(fv, EffectId::CHRONOSPHERE_SELFBUFF, secs(1.0));
    let left_before = s
        .view(fv)
        .effect(EffectId::TIME_DILATION_SELFBUFF)
        .and_then(|e| e.ticks_left)
        .expect("self-buff ticks_left");
    s.advance(secs(2.0));
    assert!(s.view(fv).has_effect(EffectId::CHRONOSPHERE_SELFBUFF));
    let left_after = s
        .view(fv)
        .effect(EffectId::TIME_DILATION_SELFBUFF)
        .and_then(|e| e.ticks_left)
        .unwrap_or(0);
    assert_eq!(
        left_after, left_before,
        "TIME_DILATION_SELFBUFF must pause inside Chronosphere"
    );
}

#[test]
fn largo_croak_of_genius_reverberates_spell_damage_without_double_magic_resistance() {
    let (mut s, [largo, axe]) = TestServer::arena_duel_at(HeroId::LARGO, HeroId::AXE, 300);
    s.hero(largo)
        .level(15)
        .skills(&[(AbilityId::CATCHY_LICK, 4), (AbilityId::CROAK_OF_GENIUS, 4)]);
    s.hero(axe)
        .item("item_cloak")
        .item("item_cloak")
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(300));
    s.hero(largo)
        .cast_on(AbilityId::CROAK_OF_GENIUS, largo)
        .until_cast();
    s.wait_for_effect(largo, EffectId::LARGO_CROAK_OF_GENIUS_BUFF, secs(1.0));
    let mark = s.checkpoint();
    s.hero(largo)
        .cast_on(AbilityId::CATCHY_LICK, axe)
        .until_cast();
    s.advance(secs(6.2));
    let initial = s.ability_damage_since(largo, mark, AbilityId::CATCHY_LICK, axe);
    let reverb = s.ability_damage_since(largo, mark, AbilityId::CROAK_OF_GENIUS, axe);
    assert!(initial > 0);
    let expected = initial * 40 / 100;
    assert!(
        (reverb - expected).abs() <= 5,
        "initial={initial}, expected~={expected}, got={reverb}"
    );
}

#[test]
fn largo_shard_encore_repeats_essence_distiller_heal_to_largo() {
    let (mut s, [largo, sven, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LARGO).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SVEN).at(arena_east(200)),
            SeatSpec::dire(HeroId::AXE).at(arena_east(400)),
        ])
        .build();
    s.hero(largo).shard().item("item_essence_distiller");
    s.hero(sven)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(200));
    s.hero(largo).destroy(axe);
    s.advance(ms(100));
    assert!(
        s.view(largo)
            .item("item_essence_distiller")
            .charges
            .unwrap_or(0)
            >= 1
    );
    s.hero(largo)
        .use_item_on("item_essence_distiller", sven)
        .until_cast();
    s.advance(ms(150));
    assert!(s.view(sven).has_effect(EffectId::ESSENCE_DISTILLER_HEAL));
    assert!(
        s.view(largo).has_effect(EffectId::ESSENCE_DISTILLER_HEAL),
        "Shard Encore repeats Essence Distiller heal onto Largo"
    );
}

#[test]
fn largo_groovin_armor_aura_persists_while_groovin_stacks_linger() {
    let (mut s, [largo, sven, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LARGO)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::AMPHIBIAN_RHAPSODY, 3)
                .talent(TalentSlot(4)),
            SeatSpec::radiant(HeroId::SVEN).at(arena_east(200)),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    s.hero(sven)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(200));
    s.hero(largo)
        .cast(AbilityId::AMPHIBIAN_RHAPSODY)
        .until_cast();
    s.advance(ms(100));
    s.hero(largo)
        .cast(AbilityId::LARGO_SONG_FIGHT_SONG)
        .until_cast();
    s.advance(secs(1.0));
    s.hero(largo)
        .cast(AbilityId::LARGO_SONG_FIGHT_SONG)
        .until_cast();
    s.advance(secs(0.7));
    assert!(s.view(largo).has_effect(EffectId::LARGO_GROOVIN));
    assert!(s.view(sven).has_effect(EffectId::LARGO_GROOVIN_ALLY_ARMOR));

    // Toggle Rhapsody OFF -> Groovin' stacks linger 5s and ally keeps armor aura!
    s.hero(largo)
        .cast(AbilityId::AMPHIBIAN_RHAPSODY)
        .until_cast();
    s.advance(secs(1.0));
    assert!(s.view(largo).has_effect(EffectId::LARGO_GROOVIN));
    assert!(
        s.view(sven).has_effect(EffectId::LARGO_GROOVIN_ALLY_ARMOR),
        "ally keeps Groovin' Armor Aura while stacks linger"
    );
}

#[test]
fn templar_assassin_psionic_projection_is_interrupted_by_root() {
    let (mut s, [ta, cm]) =
        TestServer::arena_duel_at(HeroId::TEMPLAR_ASSASSIN, HeroId::CRYSTAL_MAIDEN, 350);
    s.hero(ta)
        .level(18)
        .scepter()
        .skills(&[(AbilityId::PSIONIC_TRAP, 3)]);
    s.hero(cm)
        .level(7)
        .skills(&[(AbilityId::FROSTBITE, 4)])
        .root_self(secs(20.0))
        .disarm_self(secs(20.0));
    let trap_pos = ARENA_WEST + Vec2::from_ints(-1400, 0);
    s.hero(ta)
        .cast_on(AbilityId::PSIONIC_TRAP, trap_pos)
        .until_cast();
    s.advance(ms(450));
    let start_pos = s.view(ta).pos;
    s.hero(ta)
        .cast_on(AbilityId::PSIONIC_PROJECTION, trap_pos)
        .until_cast();
    s.advance(ms(500));
    assert!(s.view(ta).channel.is_some());
    s.hero(cm).cast_on(AbilityId::FROSTBITE, ta).until_cast();
    s.advance(secs(2.5));
    assert_eq!(s.view(ta).pos, start_pos);
    assert!(s.view(ta).channel.is_none());
    assert!(
        s.view(ta)
            .ability(AbilityId::PSIONIC_PROJECTION)
            .cooldown_left
            > 0
    );
}

#[test]
fn templar_assassin_second_stacking_meld_applies_armor_cut_before_damage() {
    let (mut s, [ta, axe]) = TestServer::arena_duel_at(HeroId::TEMPLAR_ASSASSIN, HeroId::AXE, 180);
    s.hero(ta)
        .level(15)
        .skills(&[(AbilityId::MELD, 4)])
        .item("item_refresher");
    s.hero(axe)
        .item("item_platemail")
        .item("item_platemail")
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(180));
    let armor0 = s.view(axe).armor;

    s.hero(ta).cast(AbilityId::MELD).until_cast();
    let m1 = s.checkpoint();
    s.hero(ta).attack(axe).until_hit();
    s.hero(ta).stop();
    let first = s
        .events_for(ta)
        .since(m1)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::MELD))
        .amounts()[0];
    assert!(s.view(axe).has_effect(EffectId::MELD_ARMOR));

    s.hero(ta).use_item("item_refresher").until_cast();
    s.hero(ta).cast(AbilityId::MELD).until_cast();
    let m2 = s.checkpoint();
    s.hero(ta).attack(axe).until_hit();
    s.hero(ta).stop();
    let second = s
        .events_for(ta)
        .since(m2)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::MELD))
        .amounts()[0];
    assert_eq!(
        s.view(axe)
            .effects
            .iter()
            .filter(|e| e.id == EffectId::MELD_ARMOR)
            .count(),
        2
    );
    assert_eq!(s.view(axe).armor, armor0 - Fixed::from_int(16));
    assert!(
        second >= first + 25,
        "second Meld ({second}) must exceed first ({first}) by >= 25"
    );
}

#[test]
fn ursa_can_cast_earthshock_in_place_while_rooted() {
    let (mut s, [ursa, cm]) = TestServer::arena_duel_at(HeroId::URSA, HeroId::CRYSTAL_MAIDEN, 200);
    s.hero(ursa).level(8).skills(&[(AbilityId::EARTHSHOCK, 4)]);
    s.hero(cm)
        .level(7)
        .skills(&[(AbilityId::FROSTBITE, 4)])
        .root_self(secs(15.0))
        .disarm_self(secs(15.0));
    s.hero(cm).cast_on(AbilityId::FROSTBITE, ursa).until_cast();
    s.wait_for_effect(ursa, EffectId::FROSTBITE, secs(1.0));
    let pos0 = s.view(ursa).pos;
    let mark = s.checkpoint();
    s.hero(ursa).cast(AbilityId::EARTHSHOCK).until_cast();
    s.advance(ms(500));
    assert!(s.ability_damage_since(ursa, mark, AbilityId::EARTHSHOCK, cm) > 0);
    assert_eq!(
        s.view(ursa).pos,
        pos0,
        "rooted Earthshock slams in place without hopping"
    );
}

#[test]
fn eldwurms_edda_scales_only_from_base_intelligence_not_item_intelligence() {
    let run = |with_staffs: bool| -> (Fixed, Fixed) {
        let (mut s, [ww, _axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .at_game_time(605)
            .seats([
                SeatSpec::radiant(HeroId::WINTER_WYVERN)
                    .at(ARENA_WEST)
                    .learn(AbilityId::ARCTIC_BURN, 1),
                SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
            ])
            .build();
        let base_int = s.view(ww).attributes.intelligence;
        if with_staffs {
            s.hero(ww)
                .item("item_mystic_staff")
                .item("item_mystic_staff");
        }
        let slot = bota_proto::AbilitySlot(
            s.view(ww)
                .abilities
                .iter()
                .position(|a| a.id == AbilityId::ARCTIC_BURN)
                .expect("Arctic Burn slot") as u8,
        );
        s.hero(ww).order(Order::ConsumeEdda { slot });
        s.advance(ms(100));
        assert!(s.view(ww).has_effect(EffectId::ELDWURMS_EDDA));
        if with_staffs {
            for idx in 0..2u8 {
                s.hero(ww).order(Order::Put {
                    slot: bota_proto::ItemSlot(idx),
                    target: Target::None,
                });
            }
            s.advance(ms(100));
        }
        (base_int, s.view(ww).attributes.intelligence)
    };
    let (base_int, int_naked) = run(false);
    let (_, int_staffs) = run(true);
    let expected_bonus = Fixed::from_int((base_int * Fixed::from_ratio(25, 100)).to_int());
    assert_eq!(int_naked, base_int + expected_bonus);
    assert_eq!(
        int_staffs, int_naked,
        "Edda scales strictly from base Intelligence"
    );
}

#[test]
fn live_and_replay_team_views_agree_on_ground_zones_lit_by_essence_distiller_bottle() {
    let (mut s, [lina, alch]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST),
            SeatSpec::dire(HeroId::ALCHEMIST)
                .at(arena_east(250))
                .level(7)
                .learn(AbilityId::ACID_SPRAY, 4),
        ])
        .build();
    s.hero(lina).item("item_essence_distiller");
    s.hero(lina).destroy(alch);
    s.advance(ms(100));
    s.hero(alch).respawn();
    s.advance(ms(100));

    let bottle_spot = arena_east(500);
    s.hero(lina)
        .use_item_on("item_essence_distiller", bottle_spot)
        .until_cast();
    s.advance(ms(150));
    s.hero(lina).at(Vec2::from_ints(2000, 2000));
    s.hero(alch).at(bottle_spot + Vec2::from_ints(800, 0));
    s.advance(ms(150));
    s.hero(alch)
        .cast_on(AbilityId::ACID_SPRAY, bottle_spot)
        .until_cast();
    s.advance(secs(0.7));

    assert!(
        s.view_of(lina)
            .ground_zones
            .iter()
            .any(|z| z.ability == AbilityId::ACID_SPRAY),
        "live Radiant view sees Dire Acid Spray lit by dormant Essence Distiller bottle"
    );
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| {
        v.ground_zones
            .iter()
            .any(|z| z.ability == AbilityId::ACID_SPRAY)
    });
}
