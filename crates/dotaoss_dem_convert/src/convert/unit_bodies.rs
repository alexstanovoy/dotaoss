//! What each unit is by itself, as the server defines it: its hull, its level, whether it walks and
//! strikes, and what raised it.
//!
//! Dota networks some of that not at all, and some as it stands by default: a ward, which neither
//! walks nor strikes, has a pace of 300 and a blow of 1 at a range of 600 there.

use std::sync::OnceLock;

use dotaoss_core::heroes::{
    beastmaster, bex, brewmaster, broodmother, chen, clinkz, crystal_maiden, elder_titan, enigma,
    furion, grimstroke, gyrocopter, invoker, juggernaut, keeper_of_the_light, lich, lone_druid,
    lycan, phoenix, pugna, rattletrap, shadow_shaman, techies, templar_assassin, tidehunter,
    tinker, undying, venomancer, visage, warlock, weaver, wraith_king, zeus,
};
use dotaoss_core::rules::Schedule;
use dotaoss_core::{AuraModifier, MapDef, NeutralAbility, TwinGateDef, UnitDef, UnitIdentity};
use dotaoss_proto::limits::{MAX_EFFECTS_PER_UNIT, MAX_HIDDEN_ABILITIES};
use dotaoss_proto::{
    AbilityId, EffectId, EffectView, Fixed, GameSpan, Inflictor, ItemId, StatusFlags, Team,
    UnitKind, UnitTemplateId, UnitView,
};
use rustc_hash::FxHashMap;

#[cfg(feature = "viewer")]
use super::projection::resolve_npc_template_key;
use crate::kit::held_for_good;

/// A unit as the server defines it, whether a spell or an item raises it, and which when it is
/// always the same.
#[derive(Clone, Copy, Debug)]
pub(super) struct Body {
    pub def: &'static UnitDef,
    pub is_raised: bool,
    pub raised_by: Option<Inflictor>,
}

impl Body {
    /// Of what no spell raises.
    const fn of(def: &'static UnitDef) -> Self {
        Self {
            def,
            is_raised: false,
            raised_by: None,
        }
    }

    /// Whether it is a creep of a lane or of the jungle. What a spell makes of one, or what one
    /// raises, has no cause on the server.
    fn is_a_creep_by_birth(&self) -> bool {
        use UnitKind::{CreepFlagbearer, CreepMelee, CreepNeutral, CreepRanged, CreepSiege};
        !self.is_raised
            && matches!(
                self.def.kind,
                CreepFlagbearer | CreepMelee | CreepNeutral | CreepRanged | CreepSiege
            )
    }

    /// Whether whoever commands it may walk it through a Twin Gate. The server gives a few of what
    /// spells raise abilities of their own in the place of that one.
    fn walks_through_gates(&self) -> bool {
        const LOSE_IT: [Option<Inflictor>; 4] = [
            by(AbilityId::FORGE_SPIRIT),
            by(AbilityId::PRIMAL_SPLIT),
            by(AbilityId::SUMMON_THUNDERHIDE),
            by(AbilityId::ZEALOT),
        ];
        self.is_raised
            && self.def.move_speed > 0
            && !dotaoss_core::kind_def(self.def.kind).fixed
            && !LOSE_IT.contains(&self.raised_by)
    }
}

const fn by(ability: AbilityId) -> Option<Inflictor> {
    Some(Inflictor::Ability(ability))
}

/// The units a spell or an item raises: one of each name, for the levels of a spell differ in
/// what Dota networks.
#[rustfmt::skip]
static RAISED: &[(&UnitDef, Option<Inflictor>)] = &[
    (&beastmaster::RAZORBACK_UNITS[0], by(AbilityId::SUMMON_RAZORBACK)),
    (&beastmaster::RAPTOR_UNITS[0], by(AbilityId::SUMMON_RAPTOR)),
    (&beastmaster::THUNDERHIDE_UNIT, by(AbilityId::SUMMON_THUNDERHIDE)),
    (&bex::BEX_COSMIC_HORROR_UNIT, by(AbilityId::BEX_COSMIC_HORRORS)),
    (&bex::BEX_COSMIC_HORROR_LESSER_UNIT, None),
    (&bex::BEX_TENDRIL_UNIT, None),
    (&brewmaster::BREWLING_UNITS[0][0], by(AbilityId::PRIMAL_SPLIT)),
    (&brewmaster::BREWLING_UNITS[0][1], by(AbilityId::PRIMAL_SPLIT)),
    (&brewmaster::BREWLING_UNITS[0][2], by(AbilityId::PRIMAL_SPLIT)),
    (&brewmaster::BREWLING_UNITS[0][3], by(AbilityId::PRIMAL_SPLIT)),
    (&brewmaster::BREWLING_UNITS[1][0], by(AbilityId::PRIMAL_SPLIT)),
    (&brewmaster::BREWLING_UNITS[1][1], by(AbilityId::PRIMAL_SPLIT)),
    (&brewmaster::BREWLING_UNITS[1][2], by(AbilityId::PRIMAL_SPLIT)),
    (&brewmaster::BREWLING_UNITS[1][3], by(AbilityId::PRIMAL_SPLIT)),
    (&brewmaster::BREWLING_UNITS[2][0], by(AbilityId::PRIMAL_SPLIT)),
    (&brewmaster::BREWLING_UNITS[2][1], by(AbilityId::PRIMAL_SPLIT)),
    (&brewmaster::BREWLING_UNITS[2][2], by(AbilityId::PRIMAL_SPLIT)),
    (&brewmaster::BREWLING_UNITS[2][3], by(AbilityId::PRIMAL_SPLIT)),
    (&broodmother::SPIDERLING_UNITS[0], by(AbilityId::SPAWN_SPIDERLINGS)),
    (&broodmother::SPIDERITE_UNIT, None),
    (&broodmother::WEB_UNIT, by(AbilityId::SPIN_WEB)),
    (&chen::CHEN_ZEALOT_UNIT, by(AbilityId::ZEALOT)),
    (&clinkz::SKELETON_ARCHER_UNIT, by(AbilityId::SKELETON_WALK)),
    (&crystal_maiden::CRYSTAL_CLONE_UNIT, None),
    (&elder_titan::ASTRAL_SPIRIT_UNIT, by(AbilityId::ANCESTRAL_SPIRIT)),
    (&enigma::EIDOLON_UNITS[0], by(AbilityId::DEMONIC_CONVERSION)),
    (&enigma::EIDOLON_UNITS[1], by(AbilityId::DEMONIC_CONVERSION)),
    (&enigma::EIDOLON_UNITS[2], by(AbilityId::DEMONIC_CONVERSION)),
    (&enigma::EIDOLON_UNITS[3], by(AbilityId::DEMONIC_CONVERSION)),
    (&furion::TREANT_UNIT, None),
    (&grimstroke::PHANTOM_UNIT, by(AbilityId::PHANTOMS_EMBRACE)),
    (&gyrocopter::HOMING_MISSILE_UNIT, by(AbilityId::HOMING_MISSILE)),
    (&invoker::FORGED_SPIRIT_UNITS[0][0], by(AbilityId::FORGE_SPIRIT)),
    (&juggernaut::HEALING_WARD_UNIT, by(AbilityId::HEALING_WARD)),
    (&keeper_of_the_light::WILL_O_WISP_UNIT, by(AbilityId::WILL_O_WISP)),
    (&lich::ICE_SPIRE_UNIT, None),
    (&lone_druid::SPIRIT_BEAR_UNIT, by(AbilityId::SPIRIT_BEAR)),
    (&lycan::LYCAN_WOLF_UNITS[0], by(AbilityId::SUMMON_WOLVES)),
    (&lycan::LYCAN_WOLF_UNITS[1], by(AbilityId::SUMMON_WOLVES)),
    (&lycan::LYCAN_WOLF_UNITS[2], by(AbilityId::SUMMON_WOLVES)),
    (&lycan::LYCAN_WOLF_UNITS[3], by(AbilityId::SUMMON_WOLVES)),
    (&phoenix::PHOENIX_SUN_UNIT, by(AbilityId::SUPERNOVA)),
    (&pugna::NETHER_WARD_UNIT, by(AbilityId::NETHER_WARD)),
    (&rattletrap::POWER_COG_UNIT, by(AbilityId::POWER_COGS)),
    (&shadow_shaman::SERPENT_WARD_UNIT, None),
    (&techies::MAD_BARREL_UNIT, by(AbilityId::MUTUALLY_ASSURED_DESTRUCTION)),
    (&techies::PROXIMITY_MINE_UNIT, by(AbilityId::PROXIMITY_MINES)),
    (&templar_assassin::PSIONIC_TRAP_UNIT, by(AbilityId::PSIONIC_TRAP)),
    (&tidehunter::DEAD_IN_THE_WATER_ANCHOR, None),
    (&tinker::TURRET_UNITS[0], by(AbilityId::DEPLOY_TURRETS)),
    (&tinker::TURRET_UNITS[1], by(AbilityId::DEPLOY_TURRETS)),
    (&tinker::TURRET_UNITS[2], by(AbilityId::DEPLOY_TURRETS)),
    (&tinker::TURRET_UNITS[3], by(AbilityId::DEPLOY_TURRETS)),
    (&undying::TOMBSTONE_UNITS[0], by(AbilityId::TOMBSTONE)),
    (&undying::TOMBSTONE_UNITS[1], by(AbilityId::TOMBSTONE)),
    (&undying::TOMBSTONE_UNITS[2], by(AbilityId::TOMBSTONE)),
    (&undying::TOMBSTONE_UNITS[3], by(AbilityId::TOMBSTONE)),
    (&undying::TOMBSTONE_ZOMBIE_UNIT, by(AbilityId::UNDYING_BITE)),
    (&venomancer::PLAGUE_WARD_UNIT, by(AbilityId::PLAGUE_WARD)),
    (&visage::VISAGE_FAMILIAR_UNITS[0], by(AbilityId::SUMMON_FAMILIARS)),
    (&visage::VISAGE_FAMILIAR_UNITS[1], by(AbilityId::SUMMON_FAMILIARS)),
    (&visage::VISAGE_FAMILIAR_UNITS[2], by(AbilityId::SUMMON_FAMILIARS)),
    (&warlock::WARLOCK_GOLEM_UNITS[0], by(AbilityId::CHAOTIC_OFFERING)),
    (&warlock::WARLOCK_IMP_UNIT, None),
    (&weaver::SWARM_BEETLE_UNIT, by(AbilityId::THE_SWARM)),
    (&wraith_king::SKELETON_WARRIOR_UNIT, by(AbilityId::BONE_GUARD)),
    (&zeus::NIMBUS_UNIT, None),
    (&dotaoss_core::DEATH_WARD_UNIT, by(AbilityId::DEATH_WARD)),
    (&dotaoss_core::FIRE_REMNANT_UNIT, by(AbilityId::FIRE_REMNANT)),
    (&dotaoss_core::REMNANT_UNIT, by(AbilityId::STONE_CALLER)),
    (&dotaoss_core::NECRONOMICON_ARCHER, None),
    (&dotaoss_core::NECRONOMICON_WARRIOR, None),
    (&dotaoss_core::RADIGULL_EGG, by(NeutralAbility::Eggstremism.id())),
    (&dotaoss_core::BANNERS[0], Some(Inflictor::Item(ItemId::ROSHANS_BANNER))),
];

fn catalogue() -> &'static FxHashMap<UnitTemplateId, Body> {
    static BY_TEMPLATE: OnceLock<FxHashMap<UnitTemplateId, Body>> = OnceLock::new();
    BY_TEMPLATE.get_or_init(|| {
        let standing = dotaoss_core::FIXED_UNIT_DEFS
            .into_iter()
            .chain([&dotaoss_core::DIRE_FOUNTAIN])
            .chain(dotaoss_core::NEUTRALS.iter().map(|row| &row.def))
            .map(Body::of);
        let raised = RAISED.iter().map(|&(def, raised_by)| Body {
            def,
            is_raised: true,
            raised_by,
        });
        let mut bodies = FxHashMap::default();
        let mut enter = |key: Option<&str>, body| {
            if let Some(id) = key.and_then(UnitTemplateId::of_key) {
                bodies.entry(id).or_insert(body);
            }
        };
        for team in [Team::Radiant, Team::Dire] {
            for body in raised.clone().chain(standing.clone()) {
                enter(dotaoss_core::template_key(body.def, team), body);
            }
            // The maps of older builds stand some of them a little apart from where the server has
            // them, so a place alone does not tell these.
            for lane in 0..3 {
                for tier in 1..=4 {
                    let key = dotaoss_core::tower_key(team, lane, tier);
                    enter(key, Body::of(dotaoss_core::tower_def(tier)));
                }
                for (ranged, def) in [
                    (false, &dotaoss_core::BARRACKS_MELEE),
                    (true, &dotaoss_core::BARRACKS_RANGED),
                ] {
                    enter(
                        dotaoss_core::barracks_key(team, lane, ranged),
                        Body::of(def),
                    );
                }
            }
        }
        bodies
    })
}

/// The unit behind a template, or behind its kind where it has none.
pub(super) fn body_of(
    template: Option<UnitTemplateId>,
    map: &MapDef,
    who: UnitIdentity,
) -> Option<Body> {
    let named = template
        .filter(|_| who.hero.is_none())
        .and_then(|id| catalogue().get(&id).copied());
    named.or_else(|| dotaoss_core::unit_definition(map, who).map(Body::of))
}

/// The kind the live server tells a raised unit of this name as.
#[cfg(feature = "viewer")]
pub(super) fn kind_raised_as(name: &str) -> UnitKind {
    let body = resolve_npc_template_key(name).and_then(|id| catalogue().get(&id));
    match body.map(|body| body.def) {
        Some(def) if def.kind == UnitKind::Ward => UnitKind::WardCombat,
        // The server has the Ancestral Spirit for no such creep, though Dota does.
        Some(def) if def.creep_hero && !name.contains("ancestral_spirit") => UnitKind::CreepHero,
        _ => UnitKind::Summon,
    }
}

/// Whether a unit gains levels of its own, or has its owner's.
fn levels(unit: &UnitView) -> bool {
    matches!(unit.kind, UnitKind::Hero | UnitKind::Courier)
        || unit.summoned_by == by(AbilityId::SPIRIT_BEAR)
}

/// The states Dota keeps on a ward or a building for good, as its way to have spells and other
/// units pass it by. The server has that of what the thing is, and tells none of them.
const STATES_BY_NATURE: u32 = StatusFlags::MAGIC_IMMUNE
    | StatusFlags::DEBUFF_IMMUNE
    | StatusFlags::PHASED
    | StatusFlags::ROOTED
    | StatusFlags::DISARMED;

/// Whether a unit is a thing that stands where it was put, whatever Dota makes it of.
fn is_a_thing(def: &UnitDef) -> bool {
    let kind = dotaoss_core::kind_def(def.kind);
    kind.structure
        || kind.target_class == dotaoss_core::TargetClass::Ward
        || (def.invulnerable && def.move_speed == 0)
}

/// The armor an aura of a unit's own abilities has grown to by the clock: Roshan's Devotion hardens
/// him with every minute.
pub(super) fn armor_by_the_clock(
    abilities: impl Iterator<Item = AbilityId>,
    tick: u32,
    schedule: Schedule,
) -> Fixed {
    let grown = |ability| {
        let aura = dotaoss_core::ability_def(ability)?.aura?;
        let AuraModifier::ArmorGrowth {
            hundredths_per_step,
            ..
        } = aura.modifier
        else {
            return None;
        };
        let steps = aura.growth_clock?.count(tick, schedule);
        let steps = i32::try_from(steps).unwrap_or(i32::MAX);
        Some(Fixed::from_ratio(
            hundredths_per_step.saturating_mul(steps),
            100,
        ))
    };
    abilities
        .filter_map(grown)
        .fold(Fixed::ZERO, |armor, grown| armor + grown)
}

/// Puts what a unit is by itself over what Dota networks of it.
pub(super) fn settle(unit: &mut UnitView, body: Body) {
    let def = body.def;
    unit.summoned_by = unit
        .summoned_by
        .or(body.raised_by)
        .filter(|_| !body.is_a_creep_by_birth());
    let mut lives = unit.effects.iter_mut();
    if let Some(life) = lives.find(|worn| worn.id == EffectId::TIMED_LIFE) {
        life.inflictor = life.inflictor.or(unit.summoned_by);
    }
    let mut held = unit.abilities.iter().chain(&unit.hidden_abilities);
    if unit.owner.is_some()
        && unit.hidden_abilities.len() < MAX_HIDDEN_ABILITIES
        && body.walks_through_gates()
        && held.all(|ability| ability.id != AbilityId::TWIN_GATE_WARP)
    {
        unit.hidden_abilities
            .push(held_for_good(AbilityId::TWIN_GATE_WARP, false));
    }
    if unit.summoned_by == by(AbilityId::SUMMON_FAMILIARS) {
        // They wear what Visage's cloak lends them, and not the cloak.
        let cloak = EffectId::from_key("modifier_visage_gravekeepers_cloak");
        unit.effects.retain(|worn| Some(worn.id) != cloak);
    }
    if is_a_thing(def) {
        unit.statuses.bits &= !STATES_BY_NATURE;
        // Dota roots for good what stands where it was put, and shows a Plague Ward by that alone.
        let shows_as = EffectId::from_key("modifier_venomancer_plague_ward")
            .filter(|_| unit.summoned_by == by(AbilityId::PLAGUE_WARD));
        unit.effects.retain_mut(|worn| {
            if worn.id != EffectId::ROOTED || worn.ticks_left.is_some() {
                return true;
            }
            worn.id = shows_as.unwrap_or(worn.id);
            shows_as.is_some()
        });
        if unit.summoned_by == by(AbilityId::PLAGUE_WARD) {
            unit.statuses.bits |= StatusFlags::MAGIC_IMMUNE | StatusFlags::DEBUFF_IMMUNE;
        }
        if def.spell_immune {
            unit.statuses.bits |= StatusFlags::MAGIC_IMMUNE;
        }
        if def.flies {
            unit.statuses.bits |= StatusFlags::FLYING_MOVEMENT | StatusFlags::FLYING_VISION;
        }
    }
    // What no blow can hurt has a health for the form of it, and Dota's form is another.
    if def.max_hp == 1 {
        unit.hp = unit.hp.min(1);
        unit.max_hp = 1;
    }
    // Of some things whose health is counted in hits Dota tells the share that is left.
    if def.hit_count.is_some() && unit.max_hp == 100 && def.max_hp < 100 {
        unit.hp = ((unit.hp * def.max_hp + 99) / 100).max(1);
        unit.max_hp = def.max_hp;
    }
    unit.collision = Fixed::from_int(def.collision);
    unit.bound = Fixed::from_int(def.bound);
    if unit.kind != UnitKind::Hero {
        unit.true_sight_radius = Some(Fixed::from_int(def.true_sight));
        unit.hit_health = def.hit_count.map(|_| Fixed::from_int(unit.hp));
        if def.move_speed == 0 {
            unit.move_speed = Fixed::ZERO;
        }
        if def.attack_time == 0 {
            unit.attack_damage = 0;
            unit.attack_damage_min = 0;
            unit.attack_damage_max = 0;
            unit.attack_range = Fixed::ZERO;
            unit.attack_time = GameSpan::ZERO;
        }
        if def.attack_point == 0 {
            unit.attack_point = GameSpan::ZERO;
        }
    }
    if !levels(unit) {
        // The first level is no level: the server counts them from the second.
        unit.level = if def.base_level > 1 {
            def.base_level
        } else {
            0
        };
    }
}

/// Puts on a thing of the map what the server shows by it: the way a Twin Gate faces and its glow
/// while someone warps, and the experience a Shrine of Wisdom holds.
pub(super) fn settle_objective(unit: &mut UnitView, map: &MapDef, gates_are_in_use: bool) {
    let shown = match unit.kind {
        // Of neither side, unlike the two ends of a Dark Portal.
        UnitKind::TwinGate if unit.team == Team::Neutral => {
            let away = |gate: &&TwinGateDef| crate::convert::dist_sq_vec2(gate.at, unit.pos);
            if let Some(gate) = map.twin_gates.iter().min_by_key(away) {
                unit.facing = gate.facing;
            }
            gates_are_in_use.then_some(EffectId::TWIN_GATE_ACTIVE)
        }
        UnitKind::Shrine => {
            unit.armor = Fixed::ZERO;
            unit.hp_regen = Fixed::ZERO;
            let ready = unit.objective_ready;
            ready
                .is_some_and(|ready| ready.radiant || ready.dire)
                .then_some(EffectId::XP_FOUNTAIN_AURA)
        }
        _ => None,
    };
    let shown = shown.map(|id| EffectView {
        id,
        ticks_left: None,
        ticks_total: None,
        stacks: None,
        caster: None,
        inflictor: None,
        effective_controls: 0,
    });
    put_on(&mut unit.effects, shown);
}

/// Puts one more effect on a unit, unless it wears as many as a view of it may tell.
pub(super) fn put_on(effects: &mut Vec<EffectView>, worn: Option<EffectView>) {
    let room = effects.len() < MAX_EFFECTS_PER_UNIT;
    effects.extend(worn.filter(|_| room));
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::{
        EntityId, FullRecord, ObjectiveReadiness, ReplayRecord, ServerMsg, SlotId, Tick,
        UnitTemplateId, Vec2, WorldView,
    };

    fn body(key: &str, kind: UnitKind, team: Team) -> Body {
        let who = UnitIdentity {
            kind,
            hero: None,
            neutral: None,
            team,
            pos: Vec2::ZERO,
        };
        let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        body_of(UnitTemplateId::of_key(key), map, who).unwrap_or_else(|| panic!("no body of {key}"))
    }

    /// A unit as Dota networks one that has nothing of its own to say.
    fn networked(kind: UnitKind) -> UnitView {
        UnitView {
            kind,
            hp: 3,
            level: 1,
            move_speed: Fixed::from_int(300),
            attack_damage: 1,
            attack_damage_min: 1,
            attack_damage_max: 1,
            attack_range: Fixed::from_int(600),
            attack_time: GameSpan::from_millis(1700),
            attack_point: GameSpan::from_millis(350),
            ..crate::convert::combat_state::tests::minimal_unit(EntityId::new(7, 1))
        }
    }

    #[test]
    fn a_ward_neither_walks_nor_strikes_nor_has_a_level() {
        for (key, kind) in [
            ("npc_dota_observer_wards", UnitKind::Ward),
            ("npc_dota_sentry_wards", UnitKind::WardSentry),
        ] {
            let mut ward = networked(kind);
            settle(&mut ward, body(key, kind, Team::Radiant));
            assert_eq!(ward.move_speed, Fixed::ZERO, "{key}");
            assert_eq!(ward.attack_damage_max, 0, "{key}");
            assert_eq!(ward.attack_range, Fixed::ZERO, "{key}");
            assert_eq!(ward.attack_time, GameSpan::ZERO, "{key}");
            assert_eq!(ward.level, 0, "{key}");
            assert_eq!(ward.hit_health, Some(Fixed::from_int(3)), "{key}");
        }
    }

    #[test]
    fn whoever_commands_what_a_spell_raised_may_walk_it_through_a_gate() {
        let holds_the_gate = |key, kind, owner| {
            let mut unit = networked(kind);
            unit.owner = owner;
            settle(&mut unit, body(key, kind, Team::Radiant));
            let held: Vec<_> = unit.hidden_abilities.iter().map(|held| held.id).collect();
            held == [AbilityId::TWIN_GATE_WARP]
        };
        let owner = Some(SlotId::of::<0>());
        let boar = "npc_dota_beastmaster_boar";
        assert!(holds_the_gate(boar, UnitKind::Summon, owner));
        assert!(!holds_the_gate(boar, UnitKind::Summon, None));
        for (key, kind) in [
            ("npc_dota_invoker_forged_spirit", UnitKind::Summon),
            ("npc_dota_brewmaster_earth_1", UnitKind::CreepHero),
            ("npc_dota_venomancer_plague_ward", UnitKind::WardCombat),
            ("npc_dota_neutral_ghost", UnitKind::CreepNeutral),
        ] {
            assert!(!holds_the_gate(key, kind, owner), "{key}");
        }
    }

    fn worn(id: EffectId) -> EffectView {
        EffectView {
            id,
            ticks_left: None,
            ticks_total: None,
            stacks: None,
            caster: None,
            inflictor: None,
            effective_controls: 0,
        }
    }

    #[test]
    fn what_roots_a_ward_for_good_is_no_effect_but_shows_a_plague_ward() {
        let shown = |key| {
            let mut ward = networked(UnitKind::WardCombat);
            ward.effects = vec![worn(EffectId::ROOTED)];
            settle(&mut ward, body(key, UnitKind::WardCombat, Team::Radiant));
            let effects: Vec<_> = ward.effects.iter().map(|worn| worn.id.key()).collect();
            effects
        };
        assert_eq!(shown("npc_dota_tinker_turret1"), []);
        assert_eq!(
            shown("npc_dota_venomancer_plague_ward"),
            [Some("modifier_venomancer_plague_ward")]
        );
    }

    /// What a reader of the replay gets of a unit.
    fn read_back(unit: UnitView) -> UnitView {
        let view = WorldView {
            units: vec![unit],
            ..WorldView::default()
        };
        let record = FullRecord::new(Tick::new(1), view, Vec::new());
        let told = ReplayRecord::Msg(ServerMsg::Spectate(Box::new(record)));
        let frame = dotaoss_proto::encode_frame_to_vec(&told).expect("it encodes");
        let payload = &frame[dotaoss_proto::LEN_PREFIX..];
        match dotaoss_proto::decode_payload(payload).expect("it decodes") {
            ReplayRecord::Msg(ServerMsg::Spectate(mut record)) => record.view.units.remove(0),
            other => panic!("another record: {other:?}"),
        }
    }

    #[test]
    fn a_unit_that_holds_as_many_abilities_as_it_may_is_given_no_warp_besides() {
        let held = |others: usize| {
            let mut spiderling = networked(UnitKind::Summon);
            spiderling.owner = Some(SlotId::of::<0>());
            let other = |id| held_for_good(AbilityId(id), false);
            spiderling.hidden_abilities = (9_000..).take(others).map(other).collect();
            let key = "npc_dota_broodmother_spiderling";
            settle(&mut spiderling, body(key, UnitKind::Summon, Team::Radiant));
            let hidden = read_back(spiderling).hidden_abilities;
            let warps = hidden
                .iter()
                .any(|held| held.id == AbilityId::TWIN_GATE_WARP);
            (hidden.len(), warps)
        };
        assert_eq!(held(0), (1, true));
        assert_eq!(held(MAX_HIDDEN_ABILITIES - 1), (MAX_HIDDEN_ABILITIES, true));
        assert_eq!(held(MAX_HIDDEN_ABILITIES), (MAX_HIDDEN_ABILITIES, false));
    }

    #[test]
    fn a_wards_time_is_of_the_item_it_was_planted_with() {
        let mut ward = networked(UnitKind::Ward);
        ward.summoned_by = Some(Inflictor::Item(ItemId::OBSERVER_WARD));
        ward.effects = vec![worn(EffectId::TIMED_LIFE)];
        let key = "npc_dota_observer_wards";
        settle(&mut ward, body(key, UnitKind::Ward, Team::Radiant));
        assert_eq!(ward.effects[0].inflictor, ward.summoned_by);
    }

    #[test]
    fn a_gate_glows_only_while_someone_warps_and_a_shrine_only_while_it_holds_experience() {
        let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        let shown = |kind, team, ready, in_use| {
            let mut thing = networked(kind);
            thing.team = team;
            thing.pos = map.twin_gates[1].at;
            thing.armor = Fixed::from_int(17);
            thing.objective_ready = Some(ObjectiveReadiness {
                radiant: ready,
                dire: ready,
            });
            settle_objective(&mut thing, map, in_use);
            let effects: Vec<_> = thing.effects.iter().map(|effect| effect.id).collect();
            (effects, thing.facing, thing.armor)
        };
        let gate = |in_use| shown(UnitKind::TwinGate, Team::Neutral, true, in_use);
        assert_eq!(gate(true).0, [EffectId::TWIN_GATE_ACTIVE]);
        assert_eq!(gate(false).0, []);
        assert_eq!(gate(false).1, map.twin_gates[1].facing);
        assert_eq!(shown(UnitKind::TwinGate, Team::Dire, true, true).0, []);
        let shrine = |ready| shown(UnitKind::Shrine, Team::Neutral, ready, true);
        assert_eq!(shrine(true).0, [EffectId::XP_FOUNTAIN_AURA]);
        assert_eq!(shrine(false).0, []);
        assert_eq!(shrine(false).2, Fixed::ZERO);
    }

    #[test]
    fn a_creep_by_birth_is_told_as_raised_by_nothing() {
        let told = |key, kind, by_dota| {
            let mut unit = networked(kind);
            unit.summoned_by = by_dota;
            settle(&mut unit, body(key, kind, Team::Radiant));
            unit.summoned_by
        };
        let enchanted = by(AbilityId::ENCHANT);
        let skeleton = "npc_dota_dark_troll_warlord_skeleton_warrior";
        assert_eq!(told(skeleton, UnitKind::CreepNeutral, enchanted), None);
        let ranged = "npc_dota_creep_goodguys_ranged";
        assert_eq!(told(ranged, UnitKind::CreepRanged, enchanted), None);
        assert_eq!(
            told("npc_dota_chen_zealot", UnitKind::CreepMelee, None),
            by(AbilityId::ZEALOT)
        );
        assert_eq!(
            told(
                "npc_dota_clinkz_skeleton_archer",
                UnitKind::WardCombat,
                None
            ),
            by(AbilityId::SKELETON_WALK)
        );
        assert_eq!(
            told("npc_dota_radigull_egg", UnitKind::Summon, None),
            by(NeutralAbility::Eggstremism.id())
        );
    }

    #[test]
    fn what_dota_makes_a_ward_of_is_no_state_of_it() {
        let by_dota = STATES_BY_NATURE | StatusFlags::INVISIBLE;
        for (key, kind, told) in [
            (
                "npc_dota_observer_wards",
                UnitKind::Ward,
                StatusFlags::INVISIBLE,
            ),
            (
                "npc_dota_venomancer_plague_ward",
                UnitKind::WardCombat,
                StatusFlags::INVISIBLE | StatusFlags::MAGIC_IMMUNE | StatusFlags::DEBUFF_IMMUNE,
            ),
            ("npc_dota_broodmother_spiderling", UnitKind::Summon, by_dota),
        ] {
            let mut unit = networked(kind);
            unit.statuses.bits = by_dota;
            settle(&mut unit, body(key, kind, Team::Radiant));
            assert_eq!(unit.statuses.bits, told, "{key}");
        }
    }

    #[test]
    fn a_thing_has_the_states_and_the_health_the_server_gives_it_by_nature() {
        let told = |key, kind| {
            let mut thing = networked(kind);
            (thing.hp, thing.max_hp) = (100, 100);
            settle(&mut thing, body(key, kind, Team::Radiant));
            (thing.statuses.bits, thing.hp, thing.max_hp)
        };
        let flying = StatusFlags::FLYING_MOVEMENT | StatusFlags::FLYING_VISION;
        for (key, kind, by_nature) in [
            (
                "npc_dota_earth_spirit_stone",
                UnitKind::WardCombat,
                (flying, 1, 1),
            ),
            (
                "npc_dota_ember_spirit_remnant",
                UnitKind::WardCombat,
                (0, 1, 1),
            ),
            ("npc_dota_broodmother_web", UnitKind::WardCombat, (0, 1, 1)),
        ] {
            assert_eq!(told(key, kind), by_nature, "{key}");
        }
        let (states, ..) = told("npc_dota_unit_roshans_banner", UnitKind::Banner);
        assert_eq!(states, StatusFlags::MAGIC_IMMUNE);
    }

    #[test]
    fn roshan_hardens_by_the_minute() {
        let schedule = Schedule::of(2700);
        let at = |minute: u32| {
            let tick = schedule.horn + minute * 60 * dotaoss_core::rules::TICKS_PER_SECOND;
            let held = dotaoss_core::ABILITIES
                .iter()
                .filter(|def| matches!(def.key, "roshan_devotion" | "roshan_bash"));
            armor_by_the_clock(held.map(|def| def.id), tick, schedule)
        };
        assert_eq!(at(0), Fixed::ZERO);
        assert_eq!(at(10), Fixed::from_int(4));
    }

    #[test]
    fn a_summon_is_as_large_as_the_server_has_it_and_tells_what_raised_it() {
        let spiderling = "npc_dota_broodmother_spiderling";
        let mut unit = networked(UnitKind::Summon);
        settle(&mut unit, body(spiderling, UnitKind::Summon, Team::Dire));
        assert_eq!(unit.collision, Fixed::from_int(18));
        assert_eq!(unit.bound, Fixed::from_int(8));
        assert_eq!(unit.level, 3);
        assert_eq!(unit.summoned_by, by(AbilityId::SPAWN_SPIDERLINGS));
        assert_eq!(unit.attack_damage, 1, "what strikes keeps its blow");
    }

    #[cfg(feature = "viewer")]
    #[test]
    fn a_raised_unit_is_of_one_kind_by_its_name_and_by_its_class() {
        for (name, kind) in [
            ("npc_dota_techies_land_mine", UnitKind::WardCombat),
            ("npc_dota_venomancer_plague_ward", UnitKind::WardCombat),
            ("npc_dota_visage_familiar2", UnitKind::CreepHero),
            ("npc_dota_warlock_golem", UnitKind::CreepHero),
            ("npc_dota_elder_titan_ancestral_spirit", UnitKind::Summon),
            ("npc_dota_lycan_wolf3", UnitKind::Summon),
        ] {
            assert_eq!(kind_raised_as(name), kind, "{name}");
        }
    }

    #[test]
    fn a_building_is_known_by_its_name_wherever_an_older_map_stands_it() {
        for team in [Team::Radiant, Team::Dire] {
            for lane in 0..3 {
                let tower = dotaoss_core::tower_key(team, lane, 3).expect("a tower");
                let tower = body(tower, UnitKind::Tower, team);
                assert_eq!(tower.def.max_hp, dotaoss_core::tower_def(3).max_hp);
                let ranged = dotaoss_core::barracks_key(team, lane, true).expect("barracks");
                let ranged = body(ranged, UnitKind::Barracks, team);
                assert_eq!(ranged.def.max_hp, dotaoss_core::BARRACKS_RANGED.max_hp);
            }
        }
    }

    #[test]
    fn every_raised_unit_goes_by_a_name_of_its_own() {
        let mut seen = std::collections::BTreeSet::new();
        for (def, _) in RAISED {
            let key = dotaoss_core::template_key(def, Team::Radiant).expect("a name");
            assert!(UnitTemplateId::of_key(key).is_some(), "{key} is registered");
            assert!(seen.insert(key), "{key} is listed twice");
        }
    }

    #[test]
    fn a_hero_and_a_bear_keep_the_level_they_have() {
        let mut bear = networked(UnitKind::CreepHero);
        bear.level = 12;
        settle(
            &mut bear,
            body(
                "npc_dota_lone_druid_bear1",
                UnitKind::CreepHero,
                Team::Radiant,
            ),
        );
        assert_eq!(bear.level, 12);
        let mut courier = networked(UnitKind::Courier);
        courier.level = 9;
        settle(
            &mut courier,
            body("npc_dota_courier", UnitKind::Courier, Team::Radiant),
        );
        assert_eq!(courier.level, 9);
    }
}
