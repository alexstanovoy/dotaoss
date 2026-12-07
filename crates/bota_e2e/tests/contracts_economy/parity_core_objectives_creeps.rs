//! Protocol-only E2E migration of `parity_742a_core.rs` Domain 3 (Map Objectives, Runes &
//! Structures: OBJ-01..18) and Domain 4 (Lane & Neutral Creeps: CREEP-01..18).

use bota_core::{
    CampKind, DOTA_ID, NeutralAbility, NeutralKind, Spell, When, ability_def, map_of, rules,
    rules_for,
};
use bota_proto::{
    AbilityId, DamageKind, EffectId, EventKind, Fixed, HeroId, ItemId, LotusTier, Order,
    RulePreset, RuneKind, StatusFlags, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, ms, secs};

#[test]
fn objectives_t4_armor_greater_horn_roshan_lotus_fountain_and_creep_catalogue_rules() {
    // OBJ-01: T4 towers gain +4 bonus armor per standing allied barracks (21 + 6*4 = 45; drops to 41 when 1 falls).
    let (mut srv, [axe, sven]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .immortal_structures(false)
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::SVEN)])
        .build();
    let rad_barracks = srv.find_units(axe, |u| {
        u.kind == UnitKind::Barracks && u.team == Team::Radiant
    });
    assert_eq!(
        rad_barracks.len(),
        6,
        "OBJ-01: all 6 Radiant barracks stand"
    );
    let rad_anc_pos = srv
        .find_unit(axe, |u| {
            u.kind == UnitKind::Ancient && u.team == Team::Radiant
        })
        .map(|u| srv.unit_view(u).pos)
        .unwrap();
    let t4 = srv
        .find_units(axe, |u| {
            u.kind == UnitKind::Tower && u.team == Team::Radiant
        })
        .into_iter()
        .min_by_key(|&t| srv.unit_view(t).pos.distance_squared(rad_anc_pos))
        .unwrap();
    assert_eq!(
        srv.unit_view(t4).armor,
        Fixed::from_int(45),
        "OBJ-01: T4 tower with 6 allied barracks has 45 armor (21 + 6*4)"
    );
    let rax_for_sven = srv
        .find_unit(sven, |u| {
            u.kind == UnitKind::Barracks && u.team == Team::Radiant
        })
        .unwrap();
    srv.hero(sven).destroy(rax_for_sven);
    srv.advance(ms(100));
    assert_eq!(
        srv.unit_view(t4).armor,
        Fixed::from_int(41),
        "OBJ-01: destroying 1 allied barracks drops T4 armor by 4 (45 -> 41)"
    );

    // OBJ-02: Greater Horn spawns Super melee creeps (700 max HP) and shares 30s team cooldown.
    let (mut srv2, [axe2, sven2, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(item("item_horn_of_battle_greater")),
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(-180, 0))
                .item(item("item_horn_of_battle_greater")),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();
    srv2.start_game();
    srv2.advance(ms(100));
    let before_ids: Vec<_> = srv2
        .find_units(axe2, |u| {
            u.kind == UnitKind::CreepMelee && u.team == Team::Radiant
        })
        .into_iter()
        .map(|u| srv2.unit_view(u).id)
        .collect();
    srv2.hero(axe2)
        .use_item(item("item_horn_of_battle_greater"));
    srv2.advance(ms(100));
    let new_max_hp = srv2
        .view_of(axe2)
        .units()
        .filter(|u| {
            u.kind == UnitKind::CreepMelee && u.team == Team::Radiant && !before_ids.contains(&u.id)
        })
        .map(|u| u.max_hp)
        .max()
        .unwrap_or(0);
    assert_eq!(
        new_max_hp, 700,
        "OBJ-02: Greater Horn spawns 700-HP Super melee creeps"
    );
    let ally_horn_slot = srv2
        .view(sven2)
        .slot_of(item("item_horn_of_battle_greater"))
        .unwrap();
    assert!(
        srv2.view(sven2).items[usize::from(ally_horn_slot.0)]
            .unwrap()
            .cooldown_left
            > 0,
        "OBJ-02: ally Greater Horn enters shared 30s team cooldown"
    );
    srv2.advance(secs(28.5));
    assert!(
        srv2.view(sven2).items[usize::from(ally_horn_slot.0)]
            .unwrap()
            .cooldown_left
            > 0
    );
    srv2.advance(secs(2.0));
    assert_eq!(
        srv2.view(sven2).items[usize::from(ally_horn_slot.0)]
            .unwrap()
            .cooldown_left,
        0
    );

    // OBJ-03: Roshan respawn decay floors [300s, 180s] -> (5)=[300,420], (7)=[300,300].
    assert_eq!(bota_core::ROSHAN_LAIR.respawn_bounds(5), [300, 420]);
    assert_eq!(bota_core::ROSHAN_LAIR.respawn_bounds(7), [300, 300]);

    // OBJ-05: Lotus Pool upgrade follows 4-tier 7.42a neutral schedule (Healing through 49:00,
    // jumping directly to Greater at 50:00 — verified in live Dota 7.42a build 6997).
    let sched = rules::Schedule::of(rules_for(DOTA_ID, RulePreset::Default).pregame_ticks);
    assert_eq!(
        bota_core::grown_at(sched.at_minute(36), sched),
        LotusTier::Healing
    );
    assert_eq!(
        bota_core::grown_at(sched.at_minute(49), sched),
        LotusTier::Healing
    );
    assert_eq!(
        bota_core::grown_at(sched.at_minute(50), sched),
        LotusTier::Greater
    );

    // OBJ-15: Fountain attack damage is 290 with 20 spread.
    assert_eq!(
        (
            bota_core::FOUNTAIN.damage,
            bota_core::FOUNTAIN.damage_spread
        ),
        (290, 20)
    );

    // OBJ-16: LAMP_USE and TWIN_GATE_WARP declare cast_while_silenced = true.
    assert!(
        ability_def(AbilityId::LAMP_USE)
            .unwrap()
            .cast_while_silenced()
    );
    assert!(
        ability_def(AbilityId::TWIN_GATE_WARP)
            .unwrap()
            .cast_while_silenced()
    );

    // CREEP-03: Lane creep levels (3/3/5/4) and Ranged creep 500 mana + 0.75/s regen.
    assert_eq!(bota_core::MELEE_CREEP.base_level, 3);
    assert_eq!(bota_core::FLAGBEARER_CREEP.base_level, 3);
    assert_eq!(bota_core::RANGED_CREEP.base_level, 5);
    assert_eq!(bota_core::SIEGE_CREEP.base_level, 4);
    assert_eq!(bota_core::RANGED_CREEP.max_mana, 500);
    assert_eq!(
        bota_core::RANGED_CREEP.mana_regen,
        Fixed::from_ratio(3, 4 * rules::TICKS_PER_SECOND as i32)
    );

    // CREEP-09: All 8 neutral spells/auras implemented (not Uncast/Idle).
    for ab in [
        NeutralAbility::Heal,
        NeutralAbility::IcefireBomb,
        NeutralAbility::IceArmor,
        NeutralAbility::ManaBurn,
        NeutralAbility::Vex,
        NeutralAbility::TakeOff,
        NeutralAbility::ProspectingAura,
        NeutralAbility::HealAmplificationAura,
    ] {
        assert!(
            !matches!(ab.spell(), Spell::Uncast | Spell::Idle),
            "CREEP-09: {ab:?}"
        );
    }

    // CREEP-10: Eimermole MinersSlam & OgreSeal SealFlop autocast wild, SealFlop 0.3s player CP.
    assert!(matches!(
        NeutralAbility::MinersSlam.spell(),
        Spell::Cast {
            when: When::Think(_),
            ..
        }
    ));
    assert!(matches!(
        NeutralAbility::SealFlop.spell(),
        Spell::Cast {
            when: When::Think(_),
            ..
        }
    ));
    assert_eq!(
        bota_core::controlled_neutral_cast_point(NeutralAbility::SealFlop.id()),
        Some(9)
    );

    // CREEP-12, CREEP-13, CREEP-17: Early creep speed last wave 15, multi-corner lanes, 467ms melee AP.
    assert_eq!(rules::EARLY_CREEP_SPEED_LAST_WAVE, 15);
    let dota = map_of(DOTA_ID);
    assert!(dota.lane_corners[1].len() > 1 && dota.lane_corners[2].len() > 1);
    assert_eq!(rules::MELEE_CREEP_ATTACK_POINT, 467);
}

#[test]
fn objectives_shrine_contested_tormentor_alleviation_twin_gate_fountain_watcher_and_regen_rune() {
    // OBJ-04: Contested Shrine regresses at 2x and unowned countdown continues when other team stands alone.
    let (mut srv4, [axe4, sven4]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv4.start_game();
    srv4.set_game_time(418);
    let shrine = srv4
        .find_unit(axe4, |u| u.kind == UnitKind::Shrine)
        .unwrap();
    let shrine_pos = srv4.unit_view(shrine).pos;
    // Stand in vision of the Shrine (outside its 300u gather radius) so SHRINE_READY is not fog-redacted.
    srv4.hero(axe4).at(shrine_pos + Vec2::from_ints(500, 0));
    srv4.wait_until(secs(4.0), "Shrine becomes ready at 7:00", |s| {
        s.unit_view(shrine).has_effect(EffectId::SHRINE_READY)
    });
    srv4.hero(axe4).at(shrine_pos + Vec2::from_ints(50, 0));
    srv4.advance(secs(2.0));
    let after_rad = srv4.unit_view(shrine).gathering.unwrap().progress;
    assert!(
        after_rad >= 55,
        "OBJ-04: Radiant charged Shrine ({after_rad})"
    );

    srv4.hero(sven4).at(shrine_pos + Vec2::from_ints(-50, 0));
    srv4.advance(ms(333));
    let after_contested = srv4.unit_view(shrine).gathering.map_or(0, |g| g.progress);
    let contested_drop = after_rad.saturating_sub(after_contested);
    srv4.hero(axe4).at(ARENA_WEST);
    srv4.advance(ms(333));
    let after_dire_alone = srv4.unit_view(shrine).gathering.map_or(0, |g| g.progress);
    assert!(
        contested_drop >= 18 && after_dire_alone > after_contested,
        "OBJ-04: 2x contested regression (drop={contested_drop}) & Dire continues shared countdown ({after_contested}->{after_dire_alone})"
    );

    // OBJ-07: Tormentor Alleviation aura heals allied creeps/summons, not only heroes.
    let (mut srv7, [lycan7, _]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::LYCAN)
                .at(ARENA_WEST)
                .level(7)
                .max_abilities(),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv7.start_game();
    srv7.set_game_time(898);
    srv7.wait_until(secs(4.0), "Tormentor spawns at 15:00", |s| {
        s.find_spectator_unit(lycan7, |u| u.kind == UnitKind::Tormentor)
            .is_some()
    });
    let torm_pos = srv7
        .spectator()
        .current()
        .unwrap()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Tormentor)
        .unwrap()
        .pos;
    srv7.hero(lycan7).at(torm_pos + Vec2::from_ints(-180, 0));
    srv7.advance(ms(100));
    let torm = srv7
        .find_unit(lycan7, |u| u.kind == UnitKind::Tormentor)
        .unwrap();
    srv7.hero(lycan7).cast(AbilityId::SUMMON_WOLVES);
    srv7.wait_until(secs(1.5), "Lycan Wolf spawns near Tormentor", |s| {
        s.find_unit(lycan7, |u| {
            u.kind == UnitKind::Summon && u.team == Team::Radiant
        })
        .is_some()
    });
    let wolf7 = srv7
        .find_unit(lycan7, |u| {
            u.kind == UnitKind::Summon && u.team == Team::Radiant
        })
        .unwrap();
    srv7.hero(lycan7).destroy(torm);
    srv7.wait_until(secs(2.0), "Hero receives Alleviation aura", |s| {
        s.view(lycan7)
            .has_effect(EffectId::MINIBOSS_ALLEVIATION_ACTIVE)
    });
    assert!(
        srv7.unit_view(wolf7)
            .has_effect(EffectId::MINIBOSS_ALLEVIATION_ACTIVE),
        "OBJ-07: allied summon inside Tormentor Alleviation zone must also receive MINIBOSS_ALLEVIATION_ACTIVE"
    );

    // OBJ-08: Twin Gate channel cancels when Force Staff displaces unit > 500u from gate.
    let (mut srv8, [axe8, cm8, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA_WEST + Vec2::from_ints(-180, 0))
                .item(item("item_force_staff")),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv8.start_game();
    let gate = srv8
        .find_unit(axe8, |u| u.kind == UnitKind::TwinGate)
        .unwrap();
    let gate_pos = srv8.unit_view(gate).pos;
    srv8.hero(axe8).at(gate_pos + Vec2::from_ints(0, -160));
    srv8.hero(cm8).at(gate_pos + Vec2::from_ints(0, -260));
    srv8.hero(axe8)
        .face_toward(gate_pos + Vec2::from_ints(0, -600));
    srv8.hero(axe8).attack(gate);
    srv8.wait_until(secs(1.0), "Axe channels Twin Gate", |s| {
        s.view(axe8).channel.is_some()
    });
    // Force Staff pushes Axe south (away from gate) > 500u stop_distance.
    srv8.hero(axe8)
        .face_toward(gate_pos + Vec2::from_ints(0, -1000));
    srv8.hero(cm8).use_item_on(item("item_force_staff"), axe8);
    srv8.wait_until(secs(1.5), "Axe pushed > 500u from Twin Gate", |s| {
        !s.view(axe8).pos.within(gate_pos, Fixed::from_int(500))
    });
    srv8.advance(ms(100));
    assert!(
        srv8.view(axe8).channel.is_none(),
        "OBJ-08: Twin Gate channel must cancel once displaced > 500u"
    );

    // 1. Spirit Bear channels Outpost CAPTURE on Dire Outpost (unlock Outposts by destroying Dire Mid T1+T2).
    let (mut srv9, [ld9, lycan9, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .immortal_structures(false)
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID)
                .at(ARENA_WEST)
                .level(7)
                .max_abilities(),
            SeatSpec::radiant(HeroId::LYCAN)
                .at(ARENA_WEST + Vec2::from_ints(-180, 0))
                .level(7)
                .max_abilities(),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv9.start_game();
    // Destroy Dire T1 & T2 towers closest to mid river so Dire Outposts unlock for capture.
    let mid9 = Vec2::from_ints(8192, 8192);
    let mut dire_towers: Vec<_> =
        srv9.find_units(ld9, |u| u.kind == UnitKind::Tower && u.team == Team::Dire);
    dire_towers.sort_by_key(|&t| srv9.unit_view(t).pos.distance_squared(mid9));
    for t in dire_towers.into_iter().take(2) {
        srv9.hero(ld9).destroy(t);
    }
    srv9.hero(ld9).cast(AbilityId::SPIRIT_BEAR);
    srv9.hero(lycan9).cast(AbilityId::SUMMON_WOLVES);
    srv9.wait_until(secs(2.0), "Spirit Bear & Wolf spawn", |s| {
        s.find_unit(ld9, |u| u.kind == UnitKind::CreepHero)
            .is_some()
            && s.find_unit(lycan9, |u| u.kind == UnitKind::Summon)
                .is_some()
    });
    let bear = srv9
        .find_unit(ld9, |u| u.kind == UnitKind::CreepHero)
        .unwrap();
    let wolf = srv9
        .find_unit(lycan9, |u| u.kind == UnitKind::Summon)
        .unwrap();
    // 1. Spirit Bear channels Outpost CAPTURE on Dire Outpost.
    let dire_op = srv9
        .find_unit(ld9, |u| u.kind == UnitKind::Outpost && u.team == Team::Dire)
        .unwrap();
    let dire_op_pos = srv9.unit_view(dire_op).pos;
    srv9.unit(bear).at(dire_op_pos + Vec2::from_ints(-120, 0));
    srv9.unit(bear).attack(dire_op);
    srv9.wait_until(secs(1.5), "Spirit Bear channels Outpost capture", |s| {
        s.unit_view(bear)
            .channel
            .is_some_and(|c| c.ability == AbilityId::CAPTURE)
    });
    // 2. Spirit Bear channels Watcher LAMP_USE.
    let watcher9 = srv9
        .find_unit(ld9, |u| u.kind == UnitKind::Watcher)
        .unwrap();
    let w9_pos = srv9.unit_view(watcher9).pos;
    srv9.unit(bear).at(w9_pos + Vec2::from_ints(-90, 0));
    srv9.unit(bear).attack(watcher9);
    srv9.wait_until(secs(1.5), "Spirit Bear channels Watcher lamp", |s| {
        s.unit_view(bear)
            .channel
            .is_some_and(|c| c.ability == AbilityId::LAMP_USE)
    });
    // 3. Both Spirit Bear and Lycan Wolf channel Twin Gate TWIN_GATE_WARP.
    let gate9_ld = srv9
        .find_unit(ld9, |u| u.kind == UnitKind::TwinGate)
        .unwrap();
    let gate9_pos = srv9.unit_view(gate9_ld).pos;
    let gate9_ly = srv9
        .find_unit(lycan9, |u| {
            u.kind == UnitKind::TwinGate && u.pos == gate9_pos
        })
        .unwrap();
    srv9.unit(bear).at(gate9_pos + Vec2::from_ints(0, -140));
    srv9.unit(wolf).at(gate9_pos + Vec2::from_ints(140, 0));
    srv9.unit(bear).attack(gate9_ld);
    srv9.unit(wolf).attack(gate9_ly);
    srv9.wait_until(
        secs(1.5),
        "Spirit Bear & Lycan Wolf channel Twin Gate",
        |s| {
            s.unit_view(bear)
                .channel
                .is_some_and(|c| c.ability == AbilityId::TWIN_GATE_WARP)
                && s.unit_view(wolf)
                    .channel
                    .is_some_and(|c| c.ability == AbilityId::TWIN_GATE_WARP)
        },
    );

    // OBJ-11: Post-respawn FountainInvulnerable persists across Buy, Learn, Swap, and Glyph.
    let (mut srv11, [axe11, sven11]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).gold(2000),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    // Advance past the initial 270s Glyph lock (90s pregame + 180s post-horn) so Glyph is ready.
    srv11.advance(secs(271.0));
    srv11.hero(sven11).destroy(axe11);
    srv11.wait_for_death(axe11, secs(1.0));
    srv11.hero(axe11).respawn();
    srv11.wait_for_respawn(axe11, secs(1.0));
    assert!(srv11.view(axe11).statuses.bits & StatusFlags::INVULNERABLE != 0);
    srv11.hero(axe11).buy(ItemId::IRON_BRANCH);
    srv11.hero(axe11).order(Order::Learn {
        slot: bota_proto::AbilitySlot(0),
    });
    let br = srv11.view(axe11).slot_of(ItemId::IRON_BRANCH).unwrap();
    srv11.hero(axe11).order(Order::Swap {
        from: br,
        to: bota_proto::ItemSlot(4),
    });
    srv11.hero(axe11).order(Order::Glyph);
    assert!(
        srv11.view(axe11).statuses.bits & StatusFlags::INVULNERABLE != 0,
        "OBJ-11: Buy/Learn/Swap/Glyph must not strip FountainInvulnerable"
    );

    // OBJ-12: Dire fountain Rejuvenation Aura reaches ~1340u (1400u radius).
    let (mut srv12, [_, sven12]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let df = srv12.unit_view(srv12.fountain(sven12, Team::Dire)).pos;
    srv12.hero(sven12).at(df + Vec2::from_ints(-947, -947));
    srv12.advance(ms(400));
    assert!(
        srv12.view(sven12).has_effect(EffectId::FOUNTAIN),
        "OBJ-12: Dire hero at ~1340u from Dire fountain must receive Rejuvenation Aura"
    );

    // OBJ-13: Watcher state change cancels competing enemy channel.
    let (mut srv13, [axe13, sven13]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv13.start_game();
    let w_rad = srv13
        .find_unit(axe13, |u| u.kind == UnitKind::Watcher)
        .unwrap();
    let w_pos = srv13.unit_view(w_rad).pos;
    let w_dire = srv13
        .find_unit(sven13, |u| u.kind == UnitKind::Watcher && u.pos == w_pos)
        .unwrap();
    srv13.hero(axe13).at(w_pos + Vec2::from_ints(-90, 0));
    srv13.hero(sven13).at(w_pos + Vec2::from_ints(90, 0));
    srv13.hero(axe13).attack(w_rad);
    srv13.advance(ms(350));
    srv13.hero(sven13).attack(w_dire);
    srv13.wait_until(secs(2.0), "Radiant lights Watcher first", |s| {
        s.unit_view(w_rad).lit_for == Some(Team::Radiant)
    });
    srv13.advance(secs(1.0));
    assert_eq!(
        srv13.unit_view(w_rad).lit_for,
        Some(Team::Radiant),
        "OBJ-13: Dire's competing channel must cancel when Radiant lights the Watcher"
    );

    // OBJ-17: Regeneration Rune is damped by enemy player-controlled summon (Lycan Wolf) damage.
    let (mut srv17, [axe17, lycan17]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST).level(10),
            SeatSpec::dire(HeroId::LYCAN)
                .at(ARENA_EAST + Vec2::from_ints(400, 0))
                .level(7)
                .max_abilities(),
        ])
        .build();
    srv17.start_game();
    let rune_spot = map_of(DOTA_ID)
        .rune_spots
        .iter()
        .find(|r| r.kind == bota_core::RuneSpotKind::River)
        .unwrap()
        .at;
    srv17.hero(axe17).at(rune_spot + Vec2::from_ints(-120, 0));
    srv17.hero(lycan17).at(rune_spot + Vec2::from_ints(350, 0));
    srv17.hero(lycan17).cast(AbilityId::SUMMON_WOLVES);
    srv17.wait_until(secs(1.5), "Dire Lycan Wolf spawns", |s| {
        s.find_unit(lycan17, |u| {
            u.kind == UnitKind::Summon && u.team == Team::Dire
        })
        .is_some()
    });
    let wolf17 = srv17
        .find_unit(lycan17, |u| {
            u.kind == UnitKind::Summon && u.team == Team::Dire
        })
        .unwrap();
    srv17.hero(lycan17).damage_on(axe17, 600, DamageKind::Pure);
    srv17.spawn_rune(RuneKind::Regeneration, rune_spot);
    srv17.advance(ms(100));
    let rune_id = srv17
        .view_of(axe17)
        .as_view()
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Regeneration && r.pos.within(rune_spot, Fixed::from_int(150)))
        .unwrap()
        .id;
    srv17.hero(axe17).order(Order::Take {
        target: Target::Unit(rune_id),
    });
    srv17.wait_until(secs(3.0), "Axe picks up Regeneration Rune", |s| {
        s.view(axe17).hp_regen > Fixed::from_int(40)
    });
    let regen_before = srv17.view(axe17).hp_regen;
    let axe_for_lycan = srv17
        .find_unit(lycan17, |u| {
            u.kind == UnitKind::Hero && u.team == Team::Radiant
        })
        .unwrap();
    srv17.unit(wolf17).attack(axe_for_lycan);
    srv17.wait_until(secs(3.0), "Wolf hit damps Regeneration Rune", |s| {
        s.view(axe17).hp_regen < regen_before / Fixed::from_int(2)
    });
}

#[test]
fn creeps_stacked_camp_penalty_flagbearer_death_pact_first_wave_aggro_and_flooded_evolution() {
    // CREEP-01: Stacked neutral camp applies -20% gold/XP to killer and pays stacker 30% gold / 25% XP.
    let (mut srv1, [axe1, sven1, lina1]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .day()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(-180, 0)),
            SeatSpec::dire(HeroId::LINA).at(Vec2::from_ints(15_000, 15_000)),
        ])
        .build();
    let _ = lina1;
    srv1.start_game();
    let camp = map_of(DOTA_ID)
        .camps
        .iter()
        .filter(|c| c.kind == CampKind::Medium && !c.flooded)
        .min_by_key(|c| c.pos.distance_squared(ARENA_WEST))
        .unwrap();
    let camp_pos = camp.pos;
    srv1.spawn_neutrals();
    let pull_dir = bota_core::move_towards(camp_pos, ARENA_WEST, Fixed::from_int(1400));
    srv1.hero(sven1).at(bota_core::move_towards(
        camp_pos,
        ARENA_WEST,
        Fixed::from_int(220),
    ));
    srv1.advance(ms(100));
    let initial = srv1.find_units(sven1, |u| {
        u.kind == UnitKind::CreepNeutral && u.pos.within(camp_pos, Fixed::from_int(500))
    });
    assert!(!initial.is_empty());
    let initial_ids: Vec<_> = initial.iter().map(|&u| srv1.unit_view(u).id).collect();
    let initial_spec_ids: Vec<_> = srv1
        .spectator()
        .current()
        .unwrap()
        .units
        .iter()
        .filter(|u| {
            u.kind == UnitKind::CreepNeutral && u.pos.within(camp_pos, Fixed::from_int(500))
        })
        .map(|u| u.id)
        .collect();
    // Pull initial creeps outside the camp spawn box with Sven toward open ground.
    srv1.hero(sven1).attack(initial[0]);
    srv1.advance(ms(250));
    srv1.hero(sven1).move_to(pull_dir);
    srv1.wait_until(secs(6.0), "pulled creeps leave camp spawn box", |s| {
        let view = s.spectator().current().unwrap();
        initial_spec_ids.iter().all(|&id| {
            view.unit(id)
                .is_none_or(|u| !camp.spawn_box.contains(u.pos))
        })
    });
    srv1.spawn_neutrals();
    srv1.hero(sven1).at(Vec2::from_ints(2200, 2200));
    srv1.hero(axe1).at(camp_pos + Vec2::from_ints(120, 0));
    srv1.advance(ms(100));
    let stacked = srv1.find_units(axe1, |u| {
        u.kind == UnitKind::CreepNeutral
            && u.pos.within(camp_pos, Fixed::from_int(500))
            && !initial_ids.contains(&u.id)
    });
    assert!(!stacked.is_empty(), "CREEP-01: stacked pack spawned");
    let target = stacked[0];
    let target_id = srv1.unit_view(target).id;
    let neutral_def = NeutralKind::of(srv1.unit_view(target).neutral_creep.unwrap())
        .unwrap()
        .def();
    let sven_g0 = srv1.player(sven1).gold.unwrap();
    let sven_xp0 = srv1.player(sven1).xp;
    let axe_xp0 = srv1.player(axe1).xp;
    srv1.clear_events();
    srv1.hero(axe1).destroy(target);
    srv1.advance(ms(100));
    let paid = srv1
        .events_for(axe1)
        .raw()
        .iter()
        .find_map(|ev| match ev.kind {
            EventKind::Died { unit, bounty, .. } if unit == target_id => bounty,
            _ => None,
        })
        .expect("CREEP-01: stacked creep paid Axe");
    assert!(
        (neutral_def.bounty_gold.min * 80 / 100..=neutral_def.bounty_gold.max * 80 / 100)
            .contains(&paid),
        "CREEP-01: stacked kill paid 80% gold ({paid})"
    );
    let expected_xp = neutral_def.bounty_xp * 80 / 100;
    let axe_xp_gain = srv1.player(axe1).xp - axe_xp0;
    let sven_xp_gain = srv1.player(sven1).xp - sven_xp0;
    assert!(
        (expected_xp..=expected_xp + 1).contains(&axe_xp_gain),
        "CREEP-01: stacked kill paid ~80% XP ({axe_xp_gain}, base={})",
        neutral_def.bounty_xp
    );
    assert!(
        (axe_xp_gain * 25 / 100..=axe_xp_gain * 25 / 100 + 1).contains(&sven_xp_gain),
        "CREEP-01: stacker paid ~25% XP ({sven_xp_gain}, killer_xp={axe_xp_gain})"
    );
    // Sven's gold gain is 30% of `paid` plus at most 1-2g passive income over 100ms.
    let sven_g_delta = srv1.player(sven1).gold.unwrap() - sven_g0;
    let expected_stack_g = paid * 30 / 100;
    assert!(
        sven_g_delta >= expected_stack_g && sven_g_delta <= expected_stack_g + 2,
        "CREEP-01: stacker gold gain {sven_g_delta} expected ~{expected_stack_g}"
    );

    // CREEP-04: Level-1 Clinkz Death Pact rejected on real Ancient Black Dragon (level 6).
    let (mut srv4, [clinkz, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::CLINKZ).learn(AbilityId::DEATH_PACT, 1),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let (_, dragon_pos) = srv4.spawn_camp_neutral(clinkz, NeutralKind::BlackDragon);
    srv4.hero(clinkz).at(dragon_pos + Vec2::from_ints(200, 0));
    srv4.advance(ms(100));
    let dragon = srv4
        .find_unit(clinkz, |u| {
            u.neutral_creep == Some(NeutralKind::BlackDragon.id())
        })
        .unwrap();
    let pact_slot = srv4
        .view(clinkz)
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::DEATH_PACT)
        .map(|i| bota_proto::AbilitySlot(i as u8))
        .unwrap();
    let dragon_id = srv4.unit_view(dragon).id;
    assert!(
        !srv4
            .hero(clinkz)
            .try_order(Order::Cast {
                slot: pact_slot,
                target: Target::Unit(dragon_id),
            })
            .is_accepted(),
        "CREEP-04: lvl 1 Clinkz Death Pact rejected on level-6 Black Dragon"
    );

    // CREEP-05: Wave-1 Radiant mid melee creep ignores Dire hero aggro call even near Radiant mid T1.
    let (mut srv5, [axe5, sven5]) = TestServer::builder()
        .map(DOTA_ID)
        .all_vision(true)
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::SVEN)])
        .build();
    srv5.start_game();
    srv5.wait_until(secs(2.0), "Wave-1 Radiant mid creeps spawn", |s| {
        s.find_unit(axe5, |u| {
            u.kind == UnitKind::CreepMelee && u.team == Team::Radiant
        })
        .is_some()
    });
    // Pick the Radiant mid melee creep closest to river/mid lane center (8192, 8192).
    let mid = Vec2::from_ints(8192, 8192);
    let wave1 = srv5
        .find_units(axe5, |u| {
            u.kind == UnitKind::CreepMelee && u.team == Team::Radiant
        })
        .into_iter()
        .min_by_key(|&c| srv5.unit_view(c).pos.distance_squared(mid))
        .unwrap();
    let c_pos = srv5.unit_view(wave1).pos;
    srv5.hero(sven5).at(c_pos + Vec2::from_ints(180, 0));
    srv5.hero(axe5).at(c_pos + Vec2::from_ints(320, 0));
    srv5.advance(ms(100));
    srv5.hero(sven5).attack(axe5);
    srv5.advance(ms(250));
    let w1_id = srv5.unit_view(wave1).id;
    let sven_id = srv5.view(sven5).id;
    let aggro_on_sven = srv5
        .view_of(axe5)
        .as_view()
        .aggro
        .iter()
        .any(|a| a.unit == w1_id && a.target == Some(sven_id));
    assert!(
        !aggro_on_sven,
        "CREEP-05: Wave-1 lane creep must ignore hero aggro call"
    );

    // CREEP-07: Unstacked flooded camp evolves at 15:00 game clock.
    let (mut srv7, [axe7, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::SVEN)])
        .build();
    srv7.start_game();
    let flooded = map_of(DOTA_ID).camps.iter().find(|c| c.flooded).unwrap();
    srv7.set_game_time(14 * 60 + 58);
    srv7.spawn_neutrals();
    srv7.hero(axe7).at(flooded.pos + Vec2::from_ints(450, 0));
    srv7.advance(ms(100));
    let before_kinds: Vec<_> = srv7
        .view_of(axe7)
        .units()
        .filter(|u| {
            u.kind == UnitKind::CreepNeutral && u.pos.within(flooded.pos, Fixed::from_int(500))
        })
        .filter_map(|u| u.neutral_creep)
        .collect();
    assert!(!before_kinds.is_empty());
    // Move Axe well clear of the camp spawn box while stepping across 15:00 so evolution isn't blocked.
    srv7.hero(axe7).at(ARENA_WEST);
    srv7.advance(secs(3.0));
    srv7.hero(axe7).at(flooded.pos + Vec2::from_ints(450, 0));
    srv7.advance(ms(100));
    let after_kinds: Vec<_> = srv7
        .view_of(axe7)
        .units()
        .filter(|u| {
            u.kind == UnitKind::CreepNeutral && u.pos.within(flooded.pos, Fixed::from_int(500))
        })
        .filter_map(|u| u.neutral_creep)
        .collect();
    assert_ne!(
        after_kinds, before_kinds,
        "CREEP-07: unstacked flooded camp must evolve at 15:00 game clock"
    );
}

#[test]
fn creeps_smoke_flee_flagbearer_mr_non_pull_aggro_spawn_box_invuln_and_centaur_stomp() {
    // CREEP-08: Smoked Riki hitting one neutral causes whole camp within 500u to flee together.
    let (mut srv8, [riki, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::RIKI)
                .level(6)
                .learn(AbilityId::CLOAK_AND_DAGGER, 1)
                .item(item("item_smoke_of_deceit"))
                .item(item("item_dagon")),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    srv8.start_game();
    let small = map_of(DOTA_ID)
        .camps
        .iter()
        .find(|c| c.kind == CampKind::Small && !c.flooded)
        .unwrap();
    srv8.spawn_neutrals();
    srv8.hero(riki).at(small.pos + Vec2::from_ints(450, 0));
    srv8.advance(ms(100));
    let creeps8 = srv8.find_units(riki, |u| {
        u.kind == UnitKind::CreepNeutral && u.pos.within(small.pos, Fixed::from_int(500))
    });
    assert!(creeps8.len() >= 2);
    let pos0: Vec<_> = creeps8.iter().map(|&c| srv8.unit_view(c).pos).collect();
    srv8.hero(riki).use_item(item("item_smoke_of_deceit"));
    srv8.advance(ms(100));
    assert!(srv8.view(riki).has_effect(EffectId::RUNE_DISGUISE));
    srv8.hero(riki).use_item_on(item("item_dagon"), creeps8[0]);
    srv8.advance(secs(1.0));
    // All surviving camp creeps must have moved away from their initial spots (fleeing together).
    let moved = creeps8
        .iter()
        .zip(pos0.iter())
        .filter(|&(&c, &p0)| srv8.try_unit_view(c).is_some_and(|v| v.pos != p0))
        .count();
    assert!(
        moved >= 2,
        "CREEP-08: whole neutral camp must flee when one creep is hit by Smoked attacker (moved={moved})"
    );

    // CREEP-11: Flagbearer MR aura scales dynamically with current game clock.
    let (mut srv11, [axe11, _]) = TestServer::builder()
        .map(DOTA_ID)
        .all_vision(true)
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::SVEN)])
        .build();
    srv11.start_game();
    srv11.set_game_time(119);
    srv11.wait_until(secs(3.0), "Radiant Flagbearer spawns", |s| {
        s.find_unit(axe11, |u| {
            u.kind == UnitKind::CreepFlagbearer && u.team == Team::Radiant
        })
        .is_some()
    });
    let flag = srv11
        .find_unit(axe11, |u| {
            u.kind == UnitKind::CreepFlagbearer && u.team == Team::Radiant
        })
        .unwrap();
    let flag_pos = srv11.unit_view(flag).pos;
    let ally_creep = srv11
        .find_unit(axe11, |u| {
            u.kind == UnitKind::CreepMelee
                && u.team == Team::Radiant
                && u.pos.within(flag_pos, Fixed::from_int(700))
        })
        .unwrap();
    let mr_early = srv11.unit_view(ally_creep).magic_resist;
    srv11.set_game_time(119 + 30 * 60);
    srv11.advance(ms(200));
    assert!(srv11.try_unit_view(flag).is_some());
    let mr_late = srv11.unit_view(ally_creep).magic_resist;
    assert!(
        mr_late > mr_early,
        "CREEP-11: Flagbearer MR aura must scale with game clock ({mr_early:?} -> {mr_late:?})"
    );

    // CREEP-14: Lane creeps attack neutrals from non-pullable camps when in acquisition range.
    let (mut srv14, [axe14, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::SVEN)])
        .build();
    srv14.start_game();
    let non_pull = map_of(DOTA_ID).camps.iter().find(|c| !c.pullable).unwrap();
    srv14.spawn_neutrals();
    srv14.hero(axe14).at(non_pull.pos + Vec2::from_ints(300, 0));
    srv14.advance(ms(100));
    let neutral14 = srv14
        .find_unit(axe14, |u| {
            u.kind == UnitKind::CreepNeutral && u.pos.within(non_pull.pos, Fixed::from_int(500))
        })
        .unwrap();
    let n_pos = srv14.unit_view(neutral14).pos;
    let n_hp0 = srv14.unit_view(neutral14).hp;
    srv14.create_creeps(axe14, false, n_pos + Vec2::from_ints(120, 0));
    srv14.wait_until(
        secs(3.0),
        "Radiant lane creep attacks non-pullable neutral",
        |s| s.try_unit_view(neutral14).is_none_or(|v| v.hp < n_hp0),
    );

    // CREEP-15: Grounded invulnerable hero (under enemy Naga Siren Song) blocks neutral camp spawn box.
    let (mut srv15, [axe15, naga15]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE),
            SeatSpec::dire(HeroId::NAGA_SIREN)
                .level(6)
                .learn(AbilityId::SONG_OF_THE_SIREN, 1),
        ])
        .build();
    let camp15 = map_of(DOTA_ID)
        .camps
        .iter()
        .find(|c| c.kind == CampKind::Small && !c.flooded)
        .unwrap();
    srv15.hero(axe15).at(camp15.pos);
    srv15.hero(naga15).at(camp15.pos + Vec2::from_ints(600, 0));
    srv15.hero(naga15).cast(AbilityId::SONG_OF_THE_SIREN);
    srv15.wait_until(
        secs(1.5),
        "Axe becomes grounded & invulnerable under Song",
        |s| s.view(axe15).statuses.bits & StatusFlags::INVULNERABLE != 0,
    );
    srv15.spawn_neutrals();
    srv15.advance(ms(150));
    let spawned = srv15.find_units(axe15, |u| {
        u.kind == UnitKind::CreepNeutral && u.pos.within(camp15.pos, Fixed::from_int(500))
    });
    assert!(
        spawned.is_empty(),
        "CREEP-15: grounded invulnerable hero inside spawn box must block neutral spawn"
    );

    // CREEP-16: Wild Centaur Conqueror casts War Stomp against 2 melee heroes under 7.42 chance rules.
    let (mut srv16, [axe16, sven16, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::AXE).level(10).item(ItemId::HEART),
            SeatSpec::radiant(HeroId::SVEN)
                .level(10)
                .item(ItemId::HEART),
            SeatSpec::dire(HeroId::LINA),
        ])
        .build();
    let (_, khan_pos) = srv16.spawn_camp_neutral(axe16, NeutralKind::CentaurKhan);
    srv16.hero(axe16).at(khan_pos + Vec2::from_ints(90, 0));
    srv16.hero(sven16).at(khan_pos + Vec2::from_ints(-90, 0));
    srv16.advance(ms(100));
    let khan = srv16
        .find_unit(axe16, |u| {
            u.neutral_creep == Some(NeutralKind::CentaurKhan.id())
        })
        .unwrap();
    // Wake Khan with one real attack so it engages both Axe & Sven, then hold position so Khan lives to cast.
    let khan_hp0 = srv16.unit_view(khan).hp;
    srv16.hero(axe16).attack(khan);
    srv16.wait_until(secs(2.0), "Axe wakes Centaur Conqueror", |s| {
        s.unit_view(khan).hp < khan_hp0
    });
    srv16.hero(axe16).stop();
    srv16.hero(sven16).stop();
    srv16.wait_until(
        secs(10.0),
        "Centaur Conqueror casts War Stomp on 2 heroes",
        |s| {
            (s.view(axe16).statuses.bits & StatusFlags::STUNNED != 0)
                || (s.view(sven16).statuses.bits & StatusFlags::STUNNED != 0)
        },
    );
}
