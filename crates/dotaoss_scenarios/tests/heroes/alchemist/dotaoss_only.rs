//! What the client is told about Alchemist: his bar, his Greed counter and the reach of his casts.

use dotaoss_core::{
    AlternateAction, SCEPTER_ITEM,
    admission::{Verdict, item_readiness},
    item_view_alternate_action,
};
use dotaoss_proto::{
    AbilityId as Ab, Aim, ControlKind, EffectId as Ef, EntityId, HeroId, Order, RejectReason,
    StatusFlags, Target, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the Throw button is told after Chemical Rage, not in the brew's slot: live [Acid Spray, Throw, Corrosive Weaponry, Chemical Rage], dotaoss [Acid Spray, Corrosive Weaponry, Chemical Rage, Throw]"]
fn concoction_throw_takes_the_brews_slot_on_the_bar() {
    let (mut s, [alch]) = TestServer::arena([Seat::rad(HeroId::ALCHEMIST)
        .level(10)
        .learn(Ab::UNSTABLE_CONCOCTION, 4)])
    .build();
    let bar = |s: &TestServer| -> Vec<Ab> {
        let hero = s.view(alch);
        let shown = hero.visible_abilities();
        shown.map(|a| a.id).collect()
    };
    let [spray, weaponry, rage] = [Ab::ACID_SPRAY, Ab::CORROSIVE_WEAPONRY, Ab::CHEMICAL_RAGE];
    assert_eq!(bar(&s), [spray, Ab::UNSTABLE_CONCOCTION, weaponry, rage]);

    s.hero(alch).cast(Ab::UNSTABLE_CONCOCTION).until_cast();
    s.advance(500.ms());
    assert_eq!(
        bar(&s),
        [spray, Ab::UNSTABLE_CONCOCTION_THROW, weaponry, rage]
    );
}

#[test]
#[ignore = "pv3 RED: Goblin's Greed tells the clock of its oldest stack: live a count with no clock (duration -1), dotaoss 40 s running down"]
fn goblins_greed_is_a_count_without_a_clock() {
    let (mut s, [alch]) = TestServer::arena([Seat::rad(HeroId::ALCHEMIST).level(10)]).build();
    let creep = s.spawn_demo_melee_creep(alch, Team::Dire, dotaoss_testkit::arena_east(200));
    s.advance(100.ms());
    let before = s.view(alch).effect_stacks(Ef::GOBLINS_GREED);
    s.hero(alch)
        .hit(creep, 10_000, dotaoss_proto::DamageKind::Pure);
    s.advance(100.ms());
    let greed = s.view(alch).effect(Ef::GOBLINS_GREED).expect("one kill");
    assert_ne!(greed.stacks, before, "a kill is counted");
    assert_eq!(greed.time.map(|t| t.total), None);
}

#[test]
#[ignore = "pv3 RED: a cast range bonus is missing from the told reach: live 1100 with an Aether Lens, dotaoss 900"]
fn acid_spray_reach_includes_an_aether_lens() {
    let (mut s, [alch]) = TestServer::arena([Seat::rad(HeroId::ALCHEMIST)
        .level(10)
        .learn(Ab::ACID_SPRAY, 1)])
    .build();
    assert_eq!(s.view(alch).ability(Ab::ACID_SPRAY).range(), Some(900));
    s.hero(alch).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(alch).ability(Ab::ACID_SPRAY).range(), Some(1100));
}

/// Live Dota 7.42a (`build 7029`): gifting Aghanim's Scepter places
/// `modifier_alchemist_scepter_bonus_damage` (stack count 1) on Alchemist, and its tooltip table
/// carries the bonus attack damage (+25) and spell amplification (+5%).
#[test]
#[ignore = "pv3 RED: Alchemist's Scepter gift buff uses invented key modifier_alchemist_scepter_synth with no effect_stat row: live shows modifier_alchemist_scepter_bonus_damage (st=1)"]
fn alchemist_scepter_bonus_damage_uses_its_dota_name_and_stat_row() {
    let (mut s, [alch, ally]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(10)
            .item("item_ultimate_scepter"),
        Seat::rad(HeroId::AXE).east(200),
    ])
    .passive()
    .build();
    s.hero(alch).use_item_on("item_ultimate_scepter", ally);
    s.advance(200.ms());
    // Control: Alchemist's Scepter buff is present with stack count 1.
    let synth = s
        .view(alch)
        .effect(Ef::ALCHEMIST_SCEPTER_SYNTH)
        .expect("scepter bonus buff present");
    assert_eq!(synth.stacks, Some(1));
    assert_eq!(
        synth.id.key(),
        Some("modifier_alchemist_scepter_bonus_damage")
    );
    let laying = dotaoss_core::Laying::unbonused(0).with_stacks(1);
    let stat = dotaoss_core::effect_stat(Ef::ALCHEMIST_SCEPTER_SYNTH, &laying);
    assert!(stat.is_some(), "effect_stat row missing for Scepter bonus");
}

/// Live Dota 7.42a (`build 7029`): `modifier_alchemist_corrosive_weaponry_debuff` slows movement
/// speed and reduces base attack damage per stack; `effect_stat` has no row for its tooltip.
#[test]
#[ignore = "pv3 RED: Corrosive Weaponry has no effect_stat row for its tooltip: live slows movement speed and base attack damage per stack, dotaoss effect_stat returns None"]
fn corrosive_weaponry_has_a_stat_row_for_its_tooltip() {
    let laying = dotaoss_core::Laying::unbonused(0).with_stacks(1);
    assert!(
        dotaoss_core::effect_stat(Ef::CORROSIVE_WEAPONRY, &laying).is_some(),
        "effect_stat row missing for modifier_alchemist_corrosive_weaponry_debuff"
    );
}

/// Live Dota 7.42a (`build 7029`): during the 0.35 s Chemical Rage transformation, Alchemist
/// wears `modifier_alchemist_chemical_rage_transform` (duration 0.35 s), not generic `modifier_stunned`.
#[test]
#[ignore = "pv3 RED: Chemical Rage 0.35 s transform lays generic modifier_stunned: live shows modifier_alchemist_chemical_rage_transform (dur 0.35 s)"]
fn chemical_rage_transform_uses_its_own_modifier_name() {
    let (mut s, [alch, _]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(6)
            .learn(Ab::CHEMICAL_RAGE, 1),
        Seat::dire(HeroId::AXE).east(900),
    ])
    .passive()
    .build();
    s.hero(alch).cast(Ab::CHEMICAL_RAGE).until_cast();
    s.advance(100.ms());
    let view = s.view(alch);
    // Control: Alchemist is stunned during the 0.35 s transformation.
    assert!(view.is_stunned());
    assert!(
        view.effects
            .iter()
            .any(|row| row.id.key() == Some("modifier_alchemist_chemical_rage_transform")),
        "expected modifier_alchemist_chemical_rage_transform, got {:?}",
        view.effects
            .iter()
            .filter_map(|row| row.id.key())
            .collect::<Vec<_>>()
    );
}

#[test]
fn alchemist_scepter_projects_unit_aim_and_gifts_ally_via_item_order() {
    let (mut s, [alch, zeus, axe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST).level(10).item(SCEPTER_ITEM),
        Seat::rad(HeroId::ZEUS).level(6).east(200),
        Seat::dire(HeroId::AXE).east(300).item(SCEPTER_ITEM),
    ])
    .with_replay_parity()
    .passive()
    .build();
    let mark = s.checkpoint();
    s.advance(100.ms());

    // Alchemist sees unit-targeted active aim, clickable readiness, and self-cast alternate action.
    let alch_view = s.view(alch);
    let slot = alch_view.item_slot(SCEPTER_ITEM);
    let scepter = alch_view.item(SCEPTER_ITEM);
    assert_eq!(scepter.aim, Some(Aim::Unit));
    assert_eq!(
        item_readiness(alch_view.as_view(), slot, scepter),
        Verdict::Legal
    );
    assert_eq!(
        item_view_alternate_action(scepter),
        Some(AlternateAction::SelfUnit)
    );

    // Enemy viewing Alchemist never sees the holder-specific aim override; non-Alchemist sees passive None.
    let foe_alch = s.seen_hero(axe, alch);
    assert_eq!(foe_alch.item(SCEPTER_ITEM).aim, None);
    let axe_view = s.view(axe);
    let axe_slot = axe_view.item_slot(SCEPTER_ITEM);
    let axe_scepter = axe_view.item(SCEPTER_ITEM);
    assert_eq!(axe_scepter.aim, None);
    assert_eq!(
        item_readiness(axe_view.as_view(), axe_slot, axe_scepter),
        Verdict::Illegal(RejectReason::NotCastable)
    );
    let unseen = EntityId::new(999, 1);
    assert_eq!(
        s.hero(axe).assert_exact_parity(Order::Use {
            slot: axe_slot,
            target: Target::Unit(unseen),
        }),
        Verdict::Illegal(RejectReason::NotCastable)
    );

    // Under Break, Alchemist's Scepter aim reverts to passive None and unseen targets are
    // refused as NotCastable on both client and server until Break expires.
    s.hero(axe).control(alch, ControlKind::Break, 1.s());
    s.advance(100.ms());
    assert_eq!(s.view(alch).item(SCEPTER_ITEM).aim, None);
    assert_eq!(
        s.hero(alch).assert_exact_parity(Order::Use {
            slot,
            target: Target::Unit(unseen),
        }),
        Verdict::Illegal(RejectReason::NotCastable)
    );
    s.wait_status_end(alch, StatusFlags::BROKEN);
    s.advance(100.ms());
    assert_eq!(s.view(alch).item(SCEPTER_ITEM).aim, Some(Aim::Unit));

    // While Scepter is waking from the backpack, readiness and client/server admission all report NotReady.
    let zeus_id = s.entity_of(alch, zeus).expect("ally Zeus handle");
    let alch_id = s.entity_of(alch, alch).expect("self Alchemist handle");
    s.hero(alch).backpack(SCEPTER_ITEM, 0);
    s.advance(100.ms());
    s.hero(alch).unbackpack(SCEPTER_ITEM, 0);
    s.advance(100.ms());
    let waking_view = s.view(alch);
    let waking_slot = waking_view.item_slot(SCEPTER_ITEM);
    assert_eq!(
        item_readiness(
            waking_view.as_view(),
            waking_slot,
            waking_view.item(SCEPTER_ITEM),
        ),
        Verdict::Illegal(RejectReason::NotReady)
    );
    for target in [
        Target::Unit(zeus_id),
        Target::Unit(alch_id),
        Target::Unit(unseen),
    ] {
        assert_eq!(
            s.hero(alch).assert_exact_parity(Order::Use {
                slot: waking_slot,
                target,
            }),
            Verdict::Illegal(RejectReason::NotReady)
        );
    }
    s.advance(6100.ms());

    // Self-cast Scepter matches client/server parity with no control and under stun/silence/root/ethereal.
    let self_gift = Order::Use {
        slot: waking_slot,
        target: Target::Unit(alch_id),
    };
    assert_eq!(s.hero(alch).assert_exact_parity(self_gift), Verdict::Legal);
    for (control, flag) in [
        (ControlKind::Stun, StatusFlags::STUNNED),
        (ControlKind::Silence, StatusFlags::SILENCED),
        (ControlKind::Root, StatusFlags::ROOTED),
        (ControlKind::Ethereal, StatusFlags::ETHEREAL),
    ] {
        s.hero(axe).control(alch, control, 300.ms());
        s.advance(100.ms());
        assert!(
            s.view(alch).statuses.bits & flag != 0,
            "expected {control:?} to be active on Alchemist"
        );
        assert_eq!(
            s.hero(alch).assert_exact_parity(self_gift),
            Verdict::Legal,
            "self-cast Scepter under {control:?} must be Legal on client and server"
        );
        s.wait_status_end(alch, flag);
        s.advance(100.ms());
    }
    for (control, flag) in [
        (ControlKind::Mute, StatusFlags::MUTED),
        (ControlKind::Hex, StatusFlags::HEXED),
    ] {
        s.hero(axe).control(alch, control, 300.ms());
        s.advance(100.ms());
        assert!(
            s.view(alch).statuses.bits & flag != 0,
            "expected {control:?} to be active on Alchemist"
        );
        assert_eq!(
            s.hero(alch).assert_exact_parity(self_gift),
            Verdict::Illegal(RejectReason::Disabled),
            "self-cast Scepter under {control:?} must be Disabled on client and server"
        );
        s.wait_status_end(alch, flag);
        s.advance(100.ms());
    }

    // Standard unit-targeted item cast order matches client/server parity and gifts Scepter to Zeus.
    let gift = Order::Use {
        slot: waking_slot,
        target: Target::Unit(zeus_id),
    };
    assert_eq!(s.hero(alch).assert_exact_parity(gift), Verdict::Legal);
    s.hero(alch).use_item_on(SCEPTER_ITEM, zeus);
    s.advance(300.ms());

    assert!(!s.view(alch).has_item(SCEPTER_ITEM));
    assert!(s.player(zeus).has_scepter_blessing());
    assert_eq!(s.view(zeus).ability(Ab::NIMBUS).level, Some(1));
    assert_eq!(
        s.view(alch)
            .effect(Ef::ALCHEMIST_SCEPTER_SYNTH)
            .and_then(|e| e.stacks),
        Some(1)
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn alchemist_scepter_self_cast_executes_and_death_clears_projected_aim() {
    let (mut s, [alch, _axe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST).level(10).item(SCEPTER_ITEM),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .with_replay_parity()
    .passive()
    .build();
    let mark = s.checkpoint();
    s.advance(100.ms());

    // While dead, Alchemist's fallen kit keeps passive None; respawning restores Some(Aim::Unit).
    s.hero(alch).suicide();
    s.advance(100.ms());
    let fallen_aim = s
        .player(alch)
        .as_view()
        .kit()
        .expect("fallen kit")
        .items
        .iter()
        .flatten()
        .find(|item| item.id == SCEPTER_ITEM)
        .expect("scepter in fallen kit")
        .aim;
    assert_eq!(fallen_aim, None);
    s.hero(alch).respawn();
    s.advance(100.ms());
    assert_eq!(s.view(alch).item(SCEPTER_ITEM).aim, Some(Aim::Unit));

    // Self-cast Scepter passes client admission and consumes the Scepter onto Alchemist himself.
    let alch_id = s.entity_of(alch, alch).expect("self Alchemist handle");
    let slot = s.view(alch).item_slot(SCEPTER_ITEM);
    let self_gift = Order::Use {
        slot,
        target: Target::Unit(alch_id),
    };
    assert_eq!(s.hero(alch).assert_exact_parity(self_gift), Verdict::Legal);
    s.hero(alch).use_item_on(SCEPTER_ITEM, alch);
    s.advance(300.ms());

    assert!(!s.view(alch).has_item(SCEPTER_ITEM));
    assert!(s.player(alch).has_scepter_blessing());
    assert_eq!(
        s.view(alch)
            .effect(Ef::ALCHEMIST_SCEPTER_SYNTH)
            .and_then(|e| e.stacks),
        Some(1)
    );
    s.assert_all_replay_parity_since(mark);
}
