//! Migrated black-box E2E parity suite (originally `parity_v4_s10.rs`).
//!
//! Covers Mana Draught vs Clarity & targeting, Harpy Scout Take Off vs slow & 4% mana drain,
//! Abaddon Curse on towers & Mist Coil health cost (S10-24), Windranger Scepter Tailwind on
//! towers & L25 Powershot execute decay, Undying Shard Bite attack & L15 zombie talent, Defiant
//! Shell vs evasion, ItemProc illusion disguise + replay parity, TreeFelled live-vs-replay
//! parity, Beastmaster Primal Roar BKB shove, Necrophos Scythe vs BKB TP, Pugna Life Drain
//! tracking, Drow Multishot + TP coexistence, self-deny assist suppression, Venomous Gale hero
//! deny, Chen L25/Scepter/banish/Zealot, Kez Shodo Sai/Switch Discipline/Echo Slash/Grappling
//! Claw, and Meepo Geomancy tree regen / Shard Fling speed & creep share (S10-35) / MKB proc
//! apportionment.

use bota_core::{DOTA_RUNE_SPOTS, NeutralAbility, NeutralKind, item_by_key};
use bota_proto::{
    AbilityId, ControlKind, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor, ItemSlot,
    Order, ServerMsg, SlotId, StatusFlags, TalentSlot, Target, Team, UnitKind, Vec2,
};
use bota_replay::project::TeamProjector;
use bota_testkit::{
    ARENA_WEST, SeatHandle, SeatSpec, TestServer, UnitHandle, assert_duration_approx,
    master_key_for_neutral, ms, secs,
};

fn dominate_neutral(s: &mut TestServer, seat: SeatHandle, kind: NeutralKind) -> UnitHandle {
    let (neutral, pos) = s.find_camp_neutral(seat, kind);
    s.hero(seat).item("item_helm_of_the_dominator");
    s.hero(seat)
        .at(pos + Vec2::from_ints(90, 0))
        .face_toward(pos)
        .hold();
    s.hero(seat)
        .use_item_on("item_helm_of_the_dominator", neutral)
        .until_cast();
    let want_slot = SlotId(seat.index() as u8);
    s.wait_until(secs(1.5), "Helm of the Dominator dominates neutral", |s| {
        s.try_unit_view(neutral)
            .is_some_and(|u| u.owner == Some(want_slot))
    });
    neutral
}

// ============================================================================
// ARCH-1: Modifier identity collision on shared EffectId
// ============================================================================

/// S10-01: Mana Draught does not overwrite an active Clarity buff.
#[test]
fn mana_draught_does_not_overwrite_active_clarity_buff() {
    let md = item_by_key("item_mana_draught").expect("item_mana_draught");
    let seed = 1u64;
    let key = master_key_for_neutral(0, HeroId::LINA, seed, 2, md, None, false);
    let (mut s, [lina, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(seed)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST)
                .item("item_clarity"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[lina, axe], secs(30.0));
    s.hero(lina).craft_neutral_item(2, md, None, false);
    s.hero(lina).set_pools(100, 10);

    s.hero(lina).use_item_on("item_clarity", lina).until_cast();
    s.wait_for_effect(lina, EffectId::CLARITY, secs(0.5));
    s.hero(lina).use_neutral().until_cast();
    s.advance(secs(7.0));
    assert!(
        s.view(lina).has_effect(EffectId::CLARITY),
        "Clarity (25s) must remain active after 6s Mana Draught expires"
    );
}

/// S10-02: Harpy Scout Take Off survives enemy slows using `EffectId::SLOWED`.
#[test]
fn harpy_scout_take_off_survives_enemy_slow() {
    let (mut s, [chen, meepo]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::CHEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::MEEPO).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[chen], secs(30.0));
    let harpy = dominate_neutral(&mut s, chen, NeutralKind::HarpyScout);
    let water = DOTA_RUNE_SPOTS[0].at;

    s.unit(harpy).at(water).hold();
    s.hero(meepo).at(water + Vec2::from_ints(90, 0)).hold();
    s.hero(chen).at(water + Vec2::from_ints(-1200, 0)).hold();

    s.unit(harpy)
        .cast(NeutralAbility::TakeOff.id())
        .until_cast();
    s.wait_until(secs(2.0), "Harpy Scout Take Off activates flying", |s| {
        s.unit_view(harpy).has_status(StatusFlags::FLYING_MOVEMENT)
    });

    let harpy_for_meepo = s.unit_handle(
        meepo,
        s.view_of(meepo)
            .units()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepNeutral)
            .expect("Meepo sees flying Harpy Scout")
            .id,
    );
    let hp_before = s.unit_view(harpy).hp;
    s.hero(meepo).attack(harpy_for_meepo);
    s.wait_until(secs(2.0), "Meepo hits Harpy Scout in water", |s| {
        s.unit_view(harpy).hp < hp_before
    });
    assert!(
        s.unit_view(harpy).has_status(StatusFlags::FLYING_MOVEMENT),
        "enemy Geomancy water slow must not cancel Harpy Scout Take Off flying buff"
    );
}

// ============================================================================
// ARCH-2: On-attack hooks against structures
// ============================================================================

/// S10-03: Abaddon Curse of Avernus applies to enemy towers on attack.
#[test]
fn abaddon_curse_of_avernus_applies_to_enemy_towers() {
    let (mut s, [abaddon, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ABADDON)
                .at(ARENA_WEST)
                .learn(AbilityId::CURSE_OF_AVERNUS, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(15.0));

    let tower = s.nearest_tower(abaddon, Team::Dire, ARENA_WEST);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(abaddon)
        .at(tower_pos + Vec2::from_ints(-140, 0))
        .hold();

    let hp_before = s.unit_view(tower).hp;
    s.hero(abaddon).attack(tower);
    s.wait_until(secs(2.0), "Abaddon attacks enemy tower", |s| {
        s.unit_view(tower).hp < hp_before
    });
    assert!(
        s.unit_view(tower)
            .has_effect(EffectId::CURSE_OF_AVERNUS_DEBUFF),
        "Abaddon attack on enemy tower must apply CURSE_OF_AVERNUS_DEBUFF"
    );
}

/// S10-05: Windranger Scepter Tailwind grants stacks when attacking enemy towers.
#[test]
fn windranger_scepter_tailwind_grants_stacks_attacking_enemy_towers() {
    let (mut s, [wr, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WINDRUNNER)
                .at(ARENA_WEST)
                .scepter(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(15.0));

    let tower = s.nearest_tower(wr, Team::Dire, ARENA_WEST);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(wr).at(tower_pos + Vec2::from_ints(-400, 0)).hold();

    let hp_before = s.unit_view(tower).hp;
    s.hero(wr).attack(tower);
    s.wait_until(secs(2.0), "Windranger attacks enemy tower", |s| {
        s.unit_view(tower).hp < hp_before
    });
    assert!(
        s.view(wr).has_effect(EffectId::TAILWIND),
        "Scepter Windranger must gain Tailwind when attacking an enemy tower"
    );
}

// ============================================================================
// ARCH-3: Special attacks vs attack-modifier / evasion pipeline
// ============================================================================

/// S10-06: Undying Shard Bite lands an attack triggering Flesh Golem plague and Desolator.
#[test]
fn undying_bite_lands_attack_triggering_flesh_golem_and_desolator() {
    let (mut s, [undying, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::UNDYING)
                .at(ARENA_WEST)
                .level(6)
                .shard()
                .learn(AbilityId::FLESH_GOLEM, 1)
                .item("item_desolator"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(180, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(15.0));
    s.hero(undying).hold();

    s.hero(undying).cast(AbilityId::FLESH_GOLEM).until_cast();
    s.wait_for_effect(undying, EffectId::FLESH_GOLEM, secs(0.5));
    let armor_before = s.view(axe).armor;

    s.hero(undying).face_toward(axe);
    s.hero(undying)
        .cast_on(AbilityId::UNDYING_BITE, axe)
        .until_cast();
    s.wait_for_effect(axe, EffectId::UNDYING_BITE, secs(1.0));
    assert!(s.view(axe).has_effect(EffectId::FLESH_GOLEM_PLAGUE));
    assert!(s.view(axe).armor < armor_before);
}

/// S10-07: Defiant Shell counter-attack misses 100% Evasion (Windranger Windrun).
#[test]
fn defiant_shell_counterattack_misses_windrun_evasion() {
    let shell = item_by_key("item_defiant_shell").expect("item_defiant_shell");
    let seed = 1u64;
    let key = master_key_for_neutral(1, HeroId::AXE, seed, 2, shell, None, false);
    let (mut s, [wr, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(seed)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::WINDRUNNER)
                .at(ARENA_WEST)
                .learn(AbilityId::WINDRUN, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(30.0));
    s.hero(wr).hold();
    s.hero(axe).craft_neutral_item(2, shell, None, false);

    s.hero(wr).cast(AbilityId::WINDRUN).until_cast();
    s.wait_for_effect(wr, EffectId::WINDRUN, secs(0.5));
    let wr_hp_before = s.view(wr).hp;
    let axe_hp_before = s.view(axe).hp;
    s.hero(wr).attack(axe);
    s.wait_until(secs(1.5), "Windranger hits Defiant Shell Axe", |s| {
        s.view(axe).hp < axe_hp_before
    });
    s.advance(ms(200));
    assert_eq!(
        s.view(wr).hp,
        wr_hp_before,
        "Defiant Shell counter-attack must miss 100% Evasion (Windrun)"
    );
}

// ============================================================================
// ARCH-4: Live perspective vs TeamProjector parity & FoW privacy
// ============================================================================

/// S10-08: `EventKind::ItemProc` scrubs disguised real-hero carrier to `None` live and in replay.
#[test]
fn item_proc_does_not_leak_real_hero_among_illusions_and_matches_replay() {
    let (mut s, [lion, axe]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .learn(AbilityId::HEX, 1)
                .item("item_manta")
                .item("item_phylactery"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[lion, axe], secs(15.0));

    s.hero(lion).use_item("item_manta").until_cast();
    s.wait_until(secs(1.0), "Manta illusions standing", |s| {
        s.view_of(lion)
            .units()
            .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
            .count()
            >= 3
    });

    let mark = s.checkpoint();
    s.hero(lion).face_toward(axe);
    s.hero(lion).cast_on(AbilityId::HEX, axe).until_cast();
    s.wait_until(secs(1.0), "Phylactery ItemProc fires in Dire view", |s| {
        s.events_for(axe)
            .since(mark)
            .raw()
            .iter()
            .any(|ev| matches!(ev.kind, EventKind::ItemProc { .. }))
    });
    let live_carrier = s
        .events_for(axe)
        .since(mark)
        .raw()
        .iter()
        .find_map(|ev| match ev.kind {
            EventKind::ItemProc { carrier, .. } => Some(carrier),
            _ => None,
        });
    let mut projector = TeamProjector::new(Team::Dire);
    let mut replay_carrier = None;
    for rec in s.replay_records() {
        if let Some(ServerMsg::Events { events, .. }) = projector.project_record(&rec) {
            for e in events {
                if let EventKind::ItemProc { carrier, .. } = e {
                    replay_carrier = Some(carrier);
                }
            }
        }
    }
    assert_eq!(live_carrier, Some(None));
    assert_eq!(replay_carrier, Some(None));
}

/// S10-10: Live and `TeamProjector` agree on `TreeFelled` visibility when own team lacks vision.
#[test]
fn replay_tree_felled_visibility_matches_live_for_fogged_own_cut() {
    let (mut s, [lina, axe]) = TestServer::builder()
        .arena_defaults()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST)
                .learn(AbilityId::LIGHT_STRIKE_ARRAY, 1),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(14000, 14000)),
        ])
        .build();
    s.hold_and_disarm_all(&[lina, axe], secs(15.0));

    let tree = s
        .session(lina)
        .statics()
        .trees()
        .iter()
        .copied()
        .find(|t| t.within(ARENA_WEST, Fixed::from_int(1500)))
        .expect("a tree exists near ARENA_WEST");
    s.hero(lina)
        .at(tree + Vec2::from_ints(-200, 0))
        .face_toward(tree)
        .hold();

    s.hero(lina)
        .cast_on(AbilityId::LIGHT_STRIKE_ARRAY, tree)
        .until_cast();
    let mark = s.checkpoint();
    s.hero(lina).at(Vec2::from_ints(2000, 2000)).hold();
    s.advance(secs(1.0));

    let live_felled = s
        .events_for(lina)
        .since(mark)
        .raw()
        .iter()
        .any(|ev| matches!(ev.kind, EventKind::TreeFelled { at, .. } if at.within(tree, Fixed::from_int(300))));
    let replay_felled = s
        .project_replay_events(Team::Radiant)
        .into_iter()
        .any(|ev| matches!(ev.kind, EventKind::TreeFelled { at, .. } if at.within(tree, Fixed::from_int(300))));
    assert_eq!(live_felled, replay_felled);
}

// ============================================================================
// ARCH-5: Debuff Immunity gating
// ============================================================================

/// S10-11: Beastmaster Primal Roar secondary shove pierces Debuff Immunity (BKB).
#[test]
fn beastmaster_primal_roar_shove_pierces_debuff_immunity() {
    let (mut s, [bm, axe, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BEASTMASTER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::PRIMAL_ROAR, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_WEST + Vec2::from_ints(180, 20))
                .item("item_black_king_bar"),
        ])
        .build();
    s.hold_and_disarm_all(&[bm, axe], secs(15.0));
    s.hero(lion).hold();

    s.hero(lion).use_item("item_black_king_bar").until_cast();
    s.hero(lion).hold();
    s.wait_for_status(lion, StatusFlags::MAGIC_IMMUNE, secs(0.5));
    let lion_before = s.view(lion).pos;

    s.hero(bm).face_toward(axe);
    s.hero(bm).cast_on(AbilityId::PRIMAL_ROAR, axe).until_cast();
    s.advance(secs(0.65));
    let dist =
        bota_core::isqrt64(s.view(lion).pos.distance_squared(lion_before)) >> Fixed::FRAC_BITS;
    assert!(
        (295..=305).contains(&dist),
        "Primal Roar secondary shove must push BKB Lion aside by 300u, got {dist}"
    );
}

/// S10-13: Necrophos Reaper's Scythe does not cancel TP channel on a Debuff Immune enemy.
#[test]
fn necrophos_reapers_scythe_does_not_cancel_debuff_immune_channel() {
    let (mut s, [necro, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::NECROPHOS)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::REAPERS_SCYTHE, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .item("item_black_king_bar"),
        ])
        .build();
    s.hold_and_disarm_all(&[necro, axe], secs(15.0));

    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.wait_for_status(axe, StatusFlags::MAGIC_IMMUNE, secs(0.5));
    s.hero(axe).refresh_hero(true, false);
    s.hero(axe).order(Order::Use {
        slot: ItemSlot(bota_core::rules::TOWN_PORTAL_SLOT as u8),
        target: Target::None,
    });
    s.wait_for_status(axe, StatusFlags::CHANNELLING, secs(0.5));

    s.hero(necro).face_toward(axe);
    s.hero(necro)
        .cast_on(AbilityId::REAPERS_SCYTHE, axe)
        .until_cast();
    s.advance(secs(0.85));
    assert!(
        s.view(axe).has_status(StatusFlags::CHANNELLING),
        "Reaper's Scythe must not cancel TP channel on Debuff Immune Axe"
    );
}

// ============================================================================
// ARCH-6: Cast/channel & order-pipeline lifecycle
// ============================================================================

/// S10-16: Stationary unit-targeted channels (Pugna Life Drain) track moving targets.
#[test]
fn stationary_unit_targeted_channel_keeps_turning_toward_target() {
    let (mut s, [pugna, bat]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::LIFE_DRAIN, 1),
            SeatSpec::dire(HeroId::BATRIDER)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .level(7)
                .learn(AbilityId::STICKY_NAPALM, 4),
        ])
        .build();
    s.hold_and_disarm_all(&[pugna, bat], secs(15.0));

    let pugna_pos = s.view(pugna).pos;
    s.hero(bat)
        .cast_on(AbilityId::STICKY_NAPALM, pugna_pos)
        .until_cast();
    s.advance(secs(0.5));
    s.hero(pugna)
        .face_toward(ARENA_WEST + Vec2::from_ints(-400, 0));
    s.hero(pugna)
        .cast_on(AbilityId::LIFE_DRAIN, bat)
        .until_cast();
    s.wait_for_status(pugna, StatusFlags::CHANNELLING, secs(1.5));

    s.hero(bat).move_to(ARENA_WEST + Vec2::from_ints(0, 400));
    let facing_at_start = s.view(pugna).facing;
    s.advance(secs(1.0));
    let facing_later = s.view(pugna).facing;
    let target_heading = bota_core::facing_towards(s.view(pugna).pos, s.view(bat).pos);
    let gap = bota_core::facing_gap(facing_later, target_heading);
    assert!(
        facing_later != facing_at_start && gap < 1_000,
        "Life Drain must track moving target (start={facing_at_start:?}, later={facing_later:?}, gap={gap})"
    );
}

/// S10-17: Drow Ranger Multishot is a non-channeling modifier and coexists with TP Scroll.
#[test]
fn multishot_is_non_channeling_and_coexists_with_town_portal_scroll() {
    let (mut s, [drow, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DROW_RANGER)
                .at(ARENA_WEST)
                .learn(AbilityId::MULTISHOT, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[drow, axe], secs(15.0));
    s.hero(drow).refresh_hero(true, false).face_toward(axe);

    let axe_pos = s.view(axe).pos;
    s.hero(drow)
        .cast_on(AbilityId::MULTISHOT, axe_pos)
        .until_cast();
    s.wait_for_effect(drow, EffectId::MULTISHOT_CHANNEL, secs(0.5));
    assert!(!s.view(drow).has_status(StatusFlags::CHANNELLING));

    let mark = s.checkpoint();
    s.hero(drow).order(Order::Use {
        slot: ItemSlot(bota_core::rules::TOWN_PORTAL_SLOT as u8),
        target: Target::None,
    });
    s.advance(ms(170));
    assert!(s.view(drow).has_status(StatusFlags::CHANNELLING));
    assert!(s.view(drow).has_effect(EffectId::MULTISHOT_CHANNEL));

    s.advance(secs(2.0));
    let post_tp_hits = s
        .events_for(drow)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::MULTISHOT))
        .count();
    assert!(
        post_tp_hits >= 2,
        "Multishot must keep firing remaining waves while TP channels (got {post_tp_hits})"
    );
}

/// S10-18: Hero self-deny/suicide grants no enemy assists on scoreboard or `Died` event.
#[test]
fn hero_self_deny_grants_no_enemy_assists_or_galvanized_charges() {
    let (mut s, [storm, abaddon]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::STORM_SPIRIT).at(ARENA_WEST),
            SeatSpec::dire(HeroId::ABADDON).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[abaddon], secs(15.0));
    s.hero(storm).hold();

    s.hero(storm).attack(abaddon).until_hit();
    s.hero(storm)
        .at(ARENA_WEST + Vec2::from_ints(-2500, 0))
        .hold();

    let mark = s.checkpoint();
    s.hero(abaddon).suicide();
    s.wait_for_death(abaddon, secs(0.5));
    let died_assists = s
        .events_for(storm)
        .since(mark)
        .raw()
        .iter()
        .find_map(|ev| match ev.kind {
            EventKind::Died { assists, .. } => Some(assists),
            _ => None,
        });
    assert_eq!((s.player(storm).assists, died_assists), (0, Some(0)));
}

/// S10-19: Allied hero under Venomous Gale below 25% HP is deniable via ally `Order::Attack`.
#[test]
fn allied_hero_under_venomous_gale_below_quarter_hp_is_deniable() {
    let (mut s, [veno, axe, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VENOMANCER)
                .at(ARENA_WEST)
                .learn(AbilityId::VENOMOUS_GALE, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(420, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[veno, axe], secs(15.0));
    s.hero(lion).hold();

    let axe_pos = s.view(axe).pos;
    s.hero(veno).face_toward(axe_pos);
    s.hero(veno)
        .cast_on(AbilityId::VENOMOUS_GALE, axe_pos)
        .until_cast();
    s.wait_for_effect(axe, EffectId::VENOMANCER_VENOMOUS_GALE, secs(1.5));

    s.hero(axe).set_pools(10, 100);
    let mark = s.checkpoint();
    s.hero(lion).attack(axe);
    let axe_for_lion = s.entity_of(lion, axe).unwrap();
    let lion_self = s.view(lion).id;
    s.wait_until(secs(1.5), "Lion swings to deny Venomous-Galed Axe", |s| {
        s.events_for(lion).since(mark).raw().iter().any(|ev| {
            matches!(
                ev.kind,
                EventKind::AttackLaunched { attacker, target }
                    if attacker == lion_self && target == Some(axe_for_lion)
            )
        })
    });
}

// ============================================================================
// Hero, Item & Neutral Specific Mechanics
// ============================================================================

/// S10-24: Abaddon Mist Coil self-cost is a Health Cost unaffected by incoming damage amp.
#[test]
fn abaddon_mist_coil_health_cost_ignores_incoming_damage_amplification() {
    let (mut s, [abaddon, undying]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ABADDON)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::MIST_COIL, 4),
            SeatSpec::dire(HeroId::UNDYING)
                .at(ARENA_WEST + Vec2::from_ints(140, 0))
                .level(18)
                .learn(AbilityId::FLESH_GOLEM, 3),
        ])
        .build();
    s.hold_and_disarm_all(&[abaddon], secs(15.0));
    s.hero(undying).hold();

    s.hero(undying).cast(AbilityId::FLESH_GOLEM).until_cast();
    s.wait_for_effect(undying, EffectId::FLESH_GOLEM, secs(0.5));
    s.hero(undying).attack(abaddon).until_hit();
    s.wait_for_effect(abaddon, EffectId::FLESH_GOLEM_PLAGUE, secs(0.5));
    s.hero(undying).hold();
    s.advance(ms(100));

    let mark = s.checkpoint();
    s.hero(abaddon).face_toward(undying);
    s.hero(abaddon)
        .cast_on(AbilityId::MIST_COIL, undying)
        .until_cast();
    s.advance(ms(100));
    let self_cost = s
        .events_for(abaddon)
        .since(mark)
        .damaged(abaddon)
        .by(Inflictor::Ability(AbilityId::MIST_COIL))
        .amounts();
    assert_eq!(self_cost, vec![128]);
}

/// S10-25: Chen L25 talent Hand of God applies a Strong Dispel removing stuns from allies.
#[test]
fn chen_l25_hand_of_god_applies_strong_dispel_removing_stuns() {
    let (mut s, [chen, axe, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHEN)
                .at(ARENA_WEST + Vec2::from_ints(0, 400))
                .level(25)
                .learn(AbilityId::HAND_OF_GOD, 1)
                .talent(TalentSlot(7)),
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_WEST + Vec2::from_ints(450, 0))
                .level(7)
                .learn(AbilityId::EARTH_SPIKE, 4),
        ])
        .build();
    s.hold_and_disarm_all(&[chen, axe, lion], secs(15.0));

    s.hero(lion).face_toward(axe);
    s.hero(lion)
        .cast_on(AbilityId::EARTH_SPIKE, axe)
        .until_cast();
    s.wait_for_status(axe, StatusFlags::STUNNED, secs(1.5));

    s.hero(chen).cast(AbilityId::HAND_OF_GOD).until_cast();
    s.advance(secs(0.5));
    assert!(!s.view(axe).is_stunned());
}

/// S10-26: Chen Scepter Hand of God does not grant Debuff Immunity to Chen himself.
#[test]
fn chen_scepter_hand_of_god_does_not_make_chen_himself_debuff_immune() {
    let (mut s, [chen, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHEN)
                .at(ARENA_WEST)
                .level(6)
                .scepter()
                .learn(AbilityId::HAND_OF_GOD, 1),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[chen, lion], secs(15.0));

    s.hero(chen).cast(AbilityId::HAND_OF_GOD).until_cast();
    s.wait_for_status(chen, StatusFlags::CHANNELLING, secs(0.8));
    s.advance(ms(170));
    assert!(!s.view(chen).has_effect(EffectId::HAND_OF_GOD_SCEPTER));
    assert!(!s.view(chen).has_status(StatusFlags::DEBUFF_IMMUNE));
}

/// S10-27: Chen Hand of God heals banished/hidden allies (under Shadow Demon Disruption).
#[test]
fn chen_hand_of_god_heals_banished_allies() {
    let (mut s, [chen, axe, sd]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHEN)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::HAND_OF_GOD, 3),
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::SHADOW_DEMON)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .learn(AbilityId::DISRUPTION, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[chen, axe, sd], secs(15.0));

    s.hero(axe).set_pools(30, 100);
    let hp_before = s.view(axe).hp;
    s.hero(sd).face_toward(axe);
    s.hero(sd).cast_on(AbilityId::DISRUPTION, axe).until_cast();
    s.wait_for_status(axe, StatusFlags::OUT_OF_GAME, secs(1.0));

    s.hero(chen).cast(AbilityId::HAND_OF_GOD).until_cast();
    s.wait_for_status_end(axe, StatusFlags::OUT_OF_GAME, secs(3.5));
    let expected = (hp_before + 600).min(s.view(axe).max_hp);
    assert!(s.view(axe).hp >= expected);
}

/// S10-28: Chen starts with a melee lane creep as Anointed Zealot summonable at match start.
#[test]
fn chen_starts_with_anointed_zealot_summonable_at_match_start() {
    let (mut s, [chen, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CHEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(800, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[chen, axe], secs(15.0));

    s.hero(chen).cast(AbilityId::ZEALOT).until_cast();
    s.advance(secs(0.85));
    let chen_id = s.view(chen).id;
    assert!(s.view_of(chen).units().any(|u| {
        u.team == Team::Radiant
            && u.owner == Some(SlotId(0))
            && u.id != chen_id
            && u.kind != UnitKind::Courier
    }));
}

/// S10-29: Kez Shodo Sai passive crits without applying a stun mark.
#[test]
fn kez_shodo_sai_passive_crits_without_applying_stun_mark() {
    let (mut s, [kez, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KEZ)
                .at(ARENA_WEST)
                .level(19)
                .max_abilities()
                .item("item_moon_shard")
                .item("item_moon_shard"),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(21)
                .item("item_heart"),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(20.0));
    s.hero(kez).cast(AbilityId::SWITCH_DISCIPLINE).until_cast();
    s.advance(ms(100));

    let mark = s.checkpoint();
    s.hero(kez).attack(axe);
    let saw_mark_or_stun = s.wait_until_opt(secs(8.0), |s| {
        s.view(axe).has_effect(EffectId::SHODO_SAI_MARK) || s.view(axe).is_stunned()
    });
    assert!(
        !saw_mark_or_stun,
        "Shodo Sai passive must never apply SHODO_SAI_MARK or stun"
    );
    s.events_for(kez)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::SHODO_SAI))
        .assert_any();
}

/// S10-30: Kez Shard adds +0.2s stun to the Shodo Sai mark trigger (1.0s), not to Parry (0.4s).
#[test]
fn kez_shodo_sai_shard_adds_bonus_stun_to_mark_trigger_not_parry() {
    let (mut s, [kez, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KEZ)
                .at(ARENA_WEST)
                .level(19)
                .max_abilities()
                .shard(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.hero(kez).hold();
    s.hero(axe).hold();

    s.hero(kez).cast(AbilityId::SWITCH_DISCIPLINE).until_cast();
    s.advance(ms(100));
    let axe_pos = s.view(axe).pos;
    s.hero(kez).face_toward(axe_pos);
    s.hero(kez)
        .cast_on(AbilityId::SHODO_SAI, axe_pos)
        .until_cast();
    s.wait_for_effect(kez, EffectId::SHODO_SAI_PARRY, secs(0.5));
    s.hold_and_disarm_all(&[kez], secs(0.8));

    s.hero(axe).attack(kez);
    s.wait_for_effect(axe, EffectId::SHODO_SAI_MARK, secs(1.5));
    let parry_start = s.game_time();
    s.hero(axe).hold();
    s.wait_for_status_end(axe, StatusFlags::STUNNED, secs(1.0));
    let parry_dur = s.game_time() - parry_start;
    assert_duration_approx(
        parry_dur,
        secs(0.4),
        ms(100),
        "Shard must not extend Parry counter-stun past 0.4s",
    );

    s.wait_for_status_end(kez, StatusFlags::DISARMED, secs(1.0));
    s.hero(kez).attack(axe);
    s.wait_for_status(axe, StatusFlags::STUNNED, secs(1.5));
    let mark_start = s.game_time();
    s.hero(kez).hold();
    s.wait_for_status_end(axe, StatusFlags::STUNNED, secs(2.0));
    let mark_dur = s.game_time() - mark_start;
    assert_duration_approx(
        mark_dur,
        secs(1.0),
        ms(100),
        "Shard Shodo Sai mark trigger stun must be 1.0s (0.8s + 0.2s)",
    );
}

/// S10-31: Switch Discipline Katana swap grants +12% damage consumed on the first Katana hit.
#[test]
fn kez_switch_discipline_katana_swap_grants_pct_bonus_consumed_on_first_hit() {
    let (mut s, [kez, axe]) = TestServer::builder()
        .arena_defaults()
        .master_key([3; 32])
        .seats([
            SeatSpec::radiant(HeroId::KEZ)
                .at(ARENA_WEST)
                .item("item_rapier"),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .item("item_heart")
                .item("item_heart"),
        ])
        .build();
    s.hold_and_disarm_all(&[axe], secs(15.0));
    s.hero(kez).hold();

    s.hero(kez).cast(AbilityId::SWITCH_DISCIPLINE).until_cast();
    s.advance(ms(100));
    s.hero(kez).refresh_hero(true, false);
    s.hero(kez).cast(AbilityId::SWITCH_DISCIPLINE).until_cast();
    s.wait_for_effect(kez, EffectId::KEZ_KATANA_SWAP, secs(0.5));
    s.hero(axe).refresh_hero(false, true);

    let mark1 = s.checkpoint();
    s.hero(kez).attack(axe).until_hit();
    s.hero(kez).hold();
    s.advance(ms(50));
    let first_hit = s
        .events_for(kez)
        .since(mark1)
        .damaged(axe)
        .by_attack()
        .amounts()[0];
    assert!(
        !s.view(kez).has_effect(EffectId::KEZ_KATANA_SWAP),
        "Katana swap bonus must be consumed on first Katana hit"
    );

    let mark2 = s.checkpoint();
    s.hero(kez).attack(axe).until_hit();
    let second_hit = s
        .events_for(kez)
        .since(mark2)
        .damaged(axe)
        .by_attack()
        .amounts()[0];
    let expected_first = second_hit * 112 / 100;
    assert!(
        (first_hit - expected_first).abs() <= 20,
        "Katana swap first hit must deal +12% over unboosted hit (first={first_hit}, second={second_hit}, expected~={expected_first})"
    );
}

/// S10-32: Kez Echo Slash deals equal damage on opening and echo strikes.
#[test]
fn kez_echo_slash_deals_equal_damage_on_opening_and_echo_strikes() {
    let (mut s, [kez, axe]) = TestServer::builder()
        .arena_defaults()
        .master_key([3; 32])
        .seats([
            SeatSpec::radiant(HeroId::KEZ)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::ECHO_SLASH, 4),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(21),
        ])
        .build();
    s.hold_and_disarm_all(&[kez, axe], secs(15.0));

    let mark = s.checkpoint();
    s.hero(kez).face_toward(axe);
    s.hero(kez).cast(AbilityId::ECHO_SLASH).until_cast();
    s.advance(secs(2.0));
    let hits = s
        .events_for(kez)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::ECHO_SLASH))
        .amounts();
    assert!(
        hits.len() >= 2,
        "Echo Slash must record both strikes: {hits:?}"
    );
    assert!(
        (hits[0] - hits[1]).abs() <= 15,
        "Echo Slash strikes diverged: {hits:?}"
    );
}

/// S10-33: Kez Grappling Claw on a tree destroys the tree and lands at the tree's position.
#[test]
fn kez_grappling_claw_tree_lands_at_tree_position() {
    let (mut s, [kez, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KEZ)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::GRAPPLING_CLAW, 4),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(14000, 14000)),
        ])
        .build();
    s.hold_and_disarm_all(&[kez, axe], secs(15.0));

    let (tree_idx, tree) = s
        .session(kez)
        .statics()
        .trees()
        .iter()
        .copied()
        .enumerate()
        .find(|(_, t)| t.within(ARENA_WEST, Fixed::from_int(1500)))
        .expect("a tree near ARENA_WEST");
    s.hero(kez)
        .at(tree + Vec2::from_ints(-400, 0))
        .face_toward(tree)
        .hold();

    s.hero(kez)
        .cast_on(AbilityId::GRAPPLING_CLAW, tree)
        .until_cast();
    s.advance(secs(1.5));
    assert!(
        s.view(kez).pos.distance_squared(tree) <= Fixed::from_int(10).squared_raw(),
        "Grappling Claw must land at tree {tree:?}, got {:?}",
        s.view(kez).pos
    );
    assert!(s.view_of(kez).felled_trees.contains(&(tree_idx as u32)));
}

/// S10-34: Meepo Geomancy grants +1 HP regen within 250u of a tree.
#[test]
fn meepo_geomancy_grants_tree_hp_regen_near_trees() {
    let (mut s, [meepo, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO).at(Vec2::from_ints(8192, 8192)),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(14000, 14000)),
        ])
        .build();
    s.hold_and_disarm_all(&[meepo, axe], secs(15.0));

    let open = Vec2::from_ints(8192, 8192);
    assert!(
        s.session(meepo)
            .statics()
            .trees()
            .iter()
            .all(|t| !t.within(open, Fixed::from_int(250)))
    );
    s.advance(ms(200));
    let regen_open = s.view(meepo).hp_regen;

    let tree = s
        .session(meepo)
        .statics()
        .trees()
        .iter()
        .copied()
        .find(|t| t.within(ARENA_WEST, Fixed::from_int(1500)))
        .expect("a tree near ARENA_WEST");
    s.hero(meepo).at(tree + Vec2::from_ints(-80, 0)).hold();
    s.advance(ms(200));
    assert!(s.view(meepo).hp_regen >= regen_open + Fixed::from_ratio(9, 10));
}

/// S10-35: Meepo Shard Divided We Stand does not share damage with a carried allied lane creep.
#[test]
fn meepo_shard_divided_we_stand_does_not_share_damage_with_carried_allied_creep() {
    let (mut s, [meepo, lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(11)
                .learn(AbilityId::DIVIDED_WE_STAND, 1)
                .shard(),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(11)
                .learn(AbilityId::LAGUNA_BLADE, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[meepo, lina], secs(15.0));

    let creep = s.spawn_wave_creep_at(meepo, false, ARENA_WEST + Vec2::from_ints(60, 0));
    let creep_hp_before = s.unit_view(creep).hp;
    s.hero(meepo)
        .cast_on(AbilityId::DIVIDED_WE_STAND, creep)
        .until_cast();
    s.wait_for_effect(meepo, EffectId::FLING_CARRIER, secs(1.0));

    s.hero(lina).face_toward(meepo);
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, meepo)
        .until_cast();
    s.advance(secs(1.2));
    assert_eq!(
        s.try_unit_view(creep).map_or(0, |u| u.hp),
        creep_hp_before,
        "Meepo carrying an allied creep must not share enemy damage with the creep"
    );
}

/// S10-36: Meepo Shard Fling travels at 1000 speed (~0.6s over 600u), not instant teleport.
#[test]
fn meepo_shard_fling_travels_at_1000_speed_instead_of_instant_teleport() {
    let (mut s, [meepo, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(11)
                .learn(AbilityId::DIVIDED_WE_STAND, 1)
                .shard(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(600, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[meepo, axe], secs(15.0));

    let main_id = s.view(meepo).id;
    let clone = s.unit_handle(
        meepo,
        s.view_of(meepo)
            .units()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero && u.id != main_id)
            .expect("Meepo clone exists")
            .id,
    );
    s.hero(meepo)
        .cast_on(AbilityId::DIVIDED_WE_STAND, clone)
        .until_cast();
    s.wait_for_effect(meepo, EffectId::FLING_CARRIER, secs(1.0));

    let axe_pos = s.view(axe).pos;
    s.hero(meepo).face_toward(axe_pos);
    s.hero(meepo)
        .cast_on(AbilityId::FLING_RELEASE, axe_pos)
        .until_cast();
    let cast_time = s.game_time();
    assert!(
        !s.unit_view(clone).pos.within(axe_pos, Fixed::from_int(100)),
        "Fling over 600u must still be in flight on cast, not teleport immediately"
    );
    s.wait_until(secs(1.4), "flung clone reaches target", |s| {
        s.unit_view(clone).pos.within(axe_pos, Fixed::from_int(32))
    });
    let flight = s.game_time() - cast_time;
    assert_duration_approx(
        flight,
        secs(0.6),
        ms(80),
        "600u Fling at 1000 u/s takes ~0.6s",
    );
}

/// S10-37: Divided We Stand apportions item proc chances (MKB pierce) across Meepo clones.
#[test]
fn meepo_divided_we_stand_apportions_item_proc_chance_across_clones() {
    let measure_mkb_procs = |ult_level: u8| -> (usize, usize) {
        let mut meepo_spec = SeatSpec::radiant(HeroId::MEEPO)
            .at(ARENA_WEST)
            .level(21)
            .item("item_monkey_king_bar")
            .item("item_moon_shard")
            .item("item_moon_shard");
        if ult_level > 0 {
            meepo_spec = meepo_spec.learn(AbilityId::DIVIDED_WE_STAND, ult_level);
        }
        let (mut s, [meepo, axe]) = TestServer::builder()
            .arena_defaults()
            .master_key([3; 32])
            .seats([
                meepo_spec,
                SeatSpec::dire(HeroId::AXE)
                    .at(ARENA_WEST + Vec2::from_ints(120, 0))
                    .level(25)
                    .item("item_heart")
                    .item("item_heart"),
            ])
            .build();
        s.hold_and_disarm_all(&[axe], secs(45.0));

        let main_id = s.view(meepo).id;
        let clones: Vec<EntityId> = s
            .view_of(meepo)
            .units()
            .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero && u.id != main_id)
            .map(|u| u.id)
            .collect();
        assert_eq!(clones.len(), usize::from(ult_level));
        for cid in clones {
            let c = s.unit_handle(meepo, cid);
            s.unit(c).at(ARENA_WEST + Vec2::from_ints(-1500, 0)).hold();
        }
        s.advance(ms(200));

        let mkb = item_by_key("item_monkey_king_bar").expect("MKB");
        let mark = s.checkpoint();
        s.hero(meepo).attack(axe);
        s.wait_until(secs(35.0), "main Meepo completes >=40 attacks", |s| {
            s.events_for(meepo)
                .since(mark)
                .damaged(axe)
                .by_source(main_id)
                .by_attack()
                .count()
                >= 40
        });
        let hits = s
            .events_for(meepo)
            .since(mark)
            .damaged(axe)
            .by_source(main_id)
            .by_attack()
            .count();
        let procs = s
            .events_for(meepo)
            .since(mark)
            .damaged(axe)
            .by_source(main_id)
            .by(Inflictor::Item(mkb))
            .count();
        (procs, hits)
    };

    let (procs_1, hits_1) = measure_mkb_procs(0);
    let (procs_2, hits_2) = measure_mkb_procs(1);
    let (procs_4, hits_4) = measure_mkb_procs(3);
    assert!(
        procs_1 >= 26 && procs_2 < procs_1 && procs_4 < procs_2 && procs_4 <= 14,
        "MKB proc rate must drop monotonically with clone count (1={procs_1}/{hits_1}, 2={procs_2}/{hits_2}, 4={procs_4}/{hits_4})"
    );
}

/// S10-39: Undying Shard Bite creep-converted zombies inherit L15 `+20` Zombie Damage talent.
#[test]
fn undying_bite_creep_zombie_inherits_l15_zombie_damage_talent() {
    let measure = |with_talent: bool| -> i32 {
        let mut spec = SeatSpec::radiant(HeroId::UNDYING)
            .at(ARENA_WEST)
            .level(15)
            .shard();
        if with_talent {
            spec = spec.talent(TalentSlot(2));
        }
        let (mut s, [undying, axe]) = TestServer::builder()
            .arena_defaults()
            .seats([
                spec,
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
            ])
            .build();
        s.hold_and_disarm_all(&[undying, axe], secs(15.0));

        let creep = s.spawn_wave_creep_at(undying, true, ARENA_WEST + Vec2::from_ints(120, 0));
        s.hero(undying).face_toward(creep);
        s.hero(undying)
            .cast_on(AbilityId::UNDYING_BITE, creep)
            .until_cast();
        s.wait_until(secs(1.0), "Undying Bite converts creep to Zombie", |s| {
            s.view_of(undying)
                .units()
                .any(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
        });
        s.view_of(undying)
            .units()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
            .expect("converted zombie")
            .attack_damage
    };

    assert_eq!(measure(true) - measure(false), 20);
}

/// S10-41: Windranger L25 Powershot execute threshold decays by 15% per unit pierced.
#[test]
fn windranger_l25_powershot_execute_threshold_reduces_per_unit_pierced() {
    let run = |spawn_creeps: bool| -> bool {
        let (mut s, [wr, axe]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::WINDRUNNER)
                    .at(ARENA_WEST)
                    .level(25)
                    .learn(AbilityId::POWERSHOT, 4)
                    .talent(TalentSlot(7)),
                SeatSpec::dire(HeroId::AXE)
                    .at(ARENA_WEST + Vec2::from_ints(600, 0))
                    .level(25)
                    .item("item_heart")
                    .item("item_heart"),
            ])
            .build();
        s.hold_and_disarm_all(&[wr, axe], secs(15.0));

        if spawn_creeps {
            s.create_creeps(wr, true, ARENA_WEST + Vec2::from_ints(280, 0));
            let creeps: Vec<EntityId> = s
                .view_of(wr)
                .units()
                .filter(|u| u.team == Team::Dire && bota_core::kind_def(u.kind).creep)
                .map(|u| u.id)
                .collect();
            for cid in creeps {
                let c = s.unit_handle(wr, cid);
                s.hero(wr).control(c, ControlKind::Stun, secs(4.0));
            }
        }
        s.advance(ms(100));
        s.hero(axe).set_pools(16, 100);

        let axe_pos = s.view(axe).pos;
        s.hero(wr).face_toward(axe_pos);
        s.hero(wr)
            .cast_on(AbilityId::POWERSHOT, axe_pos)
            .until_cast();
        s.advance(secs(2.0));
        s.is_alive(axe)
    };

    assert!(
        !run(false),
        "unpierced L25 Powershot must execute Axe at ~11% post-hit HP"
    );
    assert!(
        run(true),
        "piercing >=3 creeps decays execute threshold so Axe survives"
    );
}

/// S10-43: Mana Draught (`DOTA_UNIT_TARGET_HERO`) rejects allied lane creep targets.
#[test]
fn mana_draught_rejects_allied_lane_creep_target() {
    let md = item_by_key("item_mana_draught").expect("item_mana_draught");
    let seed = 1u64;
    let key = master_key_for_neutral(0, HeroId::LINA, seed, 2, md, None, false);
    let (mut s, [lina, axe]) = TestServer::builder()
        .arena_defaults()
        .seed(seed)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[lina, axe], secs(20.0));
    s.hero(lina).craft_neutral_item(2, md, None, false);

    let creep = s.spawn_wave_creep_at(lina, false, ARENA_WEST + Vec2::from_ints(150, 0));
    let effects_before: Vec<EffectId> = s.unit_view(creep).effects.iter().map(|e| e.id).collect();
    let res = s.hero(lina).try_order(Order::Use {
        slot: ItemSlot(bota_proto::NEUTRAL_SLOT as u8),
        target: Target::Unit(creep.id()),
    });
    assert!(!res.rejected().is_empty());
    assert_eq!(s.view(lina).neutral_cooldown_remaining(), secs(0.0));
    let effects_after: Vec<EffectId> = s.unit_view(creep).effects.iter().map(|e| e.id).collect();
    assert_eq!(effects_after, effects_before);
}

/// S10-44: Harpy Scout Take Off drains 4% of max mana per second (8/s on 200 max mana).
#[test]
fn harpy_scout_take_off_drains_four_percent_max_mana_per_second() {
    let (mut s, [chen, axe]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::CHEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[chen, axe], secs(20.0));
    let harpy = dominate_neutral(&mut s, chen, NeutralKind::HarpyScout);

    s.unit(harpy)
        .cast(NeutralAbility::TakeOff.id())
        .until_cast();
    s.wait_until(secs(2.0), "Harpy Scout Take Off activates", |s| {
        s.unit_view(harpy).has_status(StatusFlags::DISARMED)
    });
    let max_mana = s.unit_view(harpy).max_mana;
    let mana_before = s.unit_view(harpy).mana;
    assert_eq!(max_mana, 200);
    s.advance(secs(5.0));
    let net_loss = mana_before - s.unit_view(harpy).mana;
    assert!(
        (34..=36).contains(&net_loss),
        "Harpy Scout Take Off must drain 4% max mana/s (net ~35 over 5s), got {net_loss}"
    );
}
