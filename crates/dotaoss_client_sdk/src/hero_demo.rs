//! The Hero Demo addon's buttons, in the addon's own words, turned into the demo rules' cheats.
//!
//! A button of the addon's panel fires a custom game event (`SpawnRuneHastePressed`), and the
//! addon's server script answers it by calling the game's functions and its own with the game's
//! constants and strings (`SpawnRuneInFrontOfUnit( hHero, DOTA_RUNE_HASTE )`,
//! `SendToServerConsole( "dota_spawn_creeps" )`, `Convars:SetBool( "dota_all_vision", ... )`).
//! A host reads those words from the addon's scripts; this module knows which demo rule each of
//! them is. A button that does what a rule here does needs nothing new, whatever its event.

use dotaoss_core::{NEUTRALS, demo_unit_def, template_key};
use dotaoss_proto::{Cheat, CheatSwitches, CreepTier, DemoUnit, HeroId, RuneKind, Team, Vec2};

/// What a button of the addon fires and what the addon's script does when it is fired.
#[derive(Clone, Copy, Debug)]
pub struct AddonEffect<'a> {
    /// The event the button fires, as the addon names it.
    pub event: &'a str,
    /// The functions the event's handler calls, by name.
    pub calls: &'a [String],
    /// The strings the handler passes: console commands, settings, item and unit names.
    pub strings: &'a [String],
    /// The game's constants the handler names (`DOTA_RUNE_HASTE`).
    pub constants: &'a [String],
    /// Whether the team the handler passes on is the other one than the player's (`Some(true)`) or
    /// the player's own (`Some(false)`), as it computes it from the player's team.
    pub other_team: Option<bool>,
    /// What the button sends with the event: the unit a spawn button spawns, the hero (its id and
    /// facet, `"14:0"`) a hero button creates, or the entity a selection button acts on.
    pub argument: Option<&'a str>,
}

impl AddonEffect<'_> {
    fn calls(&self, name: &str) -> bool {
        self.calls.iter().any(|call| call == name)
    }

    fn says(&self, word: &str) -> bool {
        self.strings.iter().any(|string| string == word)
    }
}

/// What the match shows of what the addon's switches flip.
#[derive(Clone, Copy, Debug)]
pub struct DemoState {
    /// The match's cheat switches.
    pub cheats: CheatSwitches,
    /// Whether it is night.
    pub night: bool,
    /// Whether the hero a button is pressed for cannot be harmed.
    pub invulnerable: bool,
    /// Where the player's hero stands, where the addon creates a hero.
    pub hero_at: Vec2,
}

/// A switch's state, and the cheat that sets it.
type Switch = (bool, fn(bool) -> Cheat);

/// A switch of the addon: the setting its handler flips, as the match reports it.
fn switch(effect: &AddonEffect<'_>, state: &DemoState) -> Option<Switch> {
    let cheats = state.cheats;
    if effect.says("dota_all_vision") {
        return Some((cheats.all_vision, |on| Cheat::AllVision { on }));
    }
    if effect.says("dota_hero_demo_towers_enabled") {
        return Some((cheats.towers, |on| Cheat::DemoTowers { on }));
    }
    if effect.says("dota_hero_demo_spawn_creeps_enabled") {
        return Some((cheats.creeps, |on| Cheat::DemoCreeps { on }));
    }
    if effect.says("toggle dota_ability_debug") {
        return Some((cheats.free_spells, |on| Cheat::Wtf { on }));
    }
    if effect.says("dota_enable_regeneration") {
        return Some((cheats.regen, |on| Cheat::DemoRegen { on }));
    }
    if effect.says("dota_enable_xp_gain") {
        return Some((cheats.xp, |on| Cheat::DemoXp { on }));
    }
    if effect.calls("SetTimeOfDay") {
        return Some((state.night, |night| Cheat::TimeOfDay { night }));
    }
    None
}

/// Whether the switch a button flips is on in the match; `None` for a button that is no switch,
/// or one whose setting the match does not report.
pub fn hero_demo_switch(effect: &AddonEffect<'_>, state: &DemoState) -> Option<bool> {
    switch(effect, state).map(|(on, _)| on)
}

/// What a button asks of the host itself rather than of the match's rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostCommand {
    /// `dota_pause`: pause the match, or go on with it.
    Pause,
    /// `disconnect`: leave the match.
    Disconnect,
}

/// The host command the button's handler sends to the console, if it is one.
pub fn hero_demo_host_command(effect: &AddonEffect<'_>) -> Option<HostCommand> {
    effect.strings.iter().find_map(|line| match line.as_str() {
        "dota_pause" => Some(HostCommand::Pause),
        "disconnect" => Some(HostCommand::Disconnect),
        _ => None,
    })
}

/// Whether the event's argument is an entity, which the handler looks up
/// (`EntIndexToHScript( tonumber( data.str ) )`) and acts on: the cheats are for that unit.
pub fn hero_demo_acts_on_entity(effect: &AddonEffect<'_>) -> bool {
    effect.calls("EntIndexToHScript")
}

/// The hero an argument names: the hero id the addon's hero buttons send first (`"14:0"`), or
/// the hero's Dota key Panorama's own events send (`npc_dota_hero_pudge`).
fn argument_hero(argument: Option<&str>) -> Option<HeroId> {
    let argument = argument?;
    let first = argument.split(':').next().unwrap_or(argument);
    match first.parse::<u16>() {
        Ok(id) => dotaoss_core::hero_def(HeroId(id)).map(|_| HeroId(id)),
        Err(_) => dotaoss_core::hero_by_key(argument),
    }
}

/// The cheats that do what the button does, for the hero it is pressed for. Empty where the demo
/// rules have no such rule.
pub fn hero_demo_cheats(effect: &AddonEffect<'_>, state: &DemoState) -> Vec<Cheat> {
    if let Some((on, cheat)) = switch(effect, state) {
        return vec![cheat(!on)];
    }
    let rune = effect
        .constants
        .iter()
        .find_map(|constant| RuneKind::from_dota_constant(constant));
    if effect.calls("SpawnRuneInFrontOfUnit")
        && let Some(kind) = rune
    {
        return vec![Cheat::DemoRune { kind }];
    }
    if effect.calls("CreateUnitByName") {
        return match effect.argument {
            Some(name) => demo_unit(name)
                .map(|unit| Cheat::DemoSpawnUnit { unit })
                .into_iter()
                .collect(),
            None if effect.says("npc_dota_hero_target_dummy") => vec![Cheat::DemoDummy],
            None => Vec::new(),
        };
    }
    if effect.calls("DebugCreateHeroWithVariant") {
        // The side is the one the handler computes from the player's own.
        let Some(enemy) = effect.other_team else {
            return Vec::new();
        };
        return argument_hero(effect.argument)
            .map(|hero| Cheat::CreateHero {
                hero,
                enemy,
                at: state.hero_at,
            })
            .into_iter()
            .collect();
    }
    // A button that hands the game itself a hero by its key, with no handler of the addon's in
    // between (SpawnSelf's Panorama event): the game makes it the player's hero.
    if effect.calls.is_empty()
        && effect.strings.is_empty()
        && let Some(hero) = effect.argument.and_then(dotaoss_core::hero_by_key)
    {
        return vec![Cheat::DemoChangeHero { hero }];
    }
    if effect.calls("DebugChangeTeam") {
        return vec![Cheat::DemoSwapTeam];
    }
    if effect.calls("UpgradeAbility") && effect.calls("HeroLevelUp") {
        let mut cheats = vec![
            Cheat::Levels {
                count: dotaoss_core::rules::HERO_MAX_LEVEL,
            },
            Cheat::MaxAbilities,
        ];
        if effect.calls("AddItemByName") {
            push_demo_added_items(effect, &mut cheats);
        }
        return cheats;
    }
    if effect.calls("HeroLevelUp") {
        return vec![Cheat::Levels { count: 1 }];
    }
    if effect.calls("AddItemByName") {
        let mut cheats = Vec::new();
        push_demo_added_items(effect, &mut cheats);
        if !cheats.is_empty() {
            return cheats;
        }
    }
    if effect.calls("ReplaceHeroWithNoTransfer") {
        return vec![Cheat::ResetHero];
    }
    // The addon's own modifier that takes no damage of any kind
    // (`MODIFIER_PROPERTY_ABSOLUTE_NO_DAMAGE_*`), put on and taken off.
    if effect.calls("AddNewModifier")
        && effect
            .constants
            .iter()
            .any(|constant| constant.starts_with("MODIFIER_PROPERTY_ABSOLUTE_NO_DAMAGE_"))
    {
        return vec![Cheat::Invulnerable {
            on: !state.invulnerable,
        }];
    }
    if effect.calls("DisconnectClient") {
        return vec![Cheat::RemoveHero];
    }
    let spells = effect.says("dota_dev refresh_spells");
    let health = effect.says("dota_dev refresh_health");
    if let Some(what) = dotaoss_proto::RefreshWhat::from_flags(spells, health) {
        return vec![Cheat::RefreshHero { what }];
    }
    // The game's console commands the addon's handlers send, but only those that are the demo
    // panel's own rules: a handler's words never stand for any other cheat.
    effect
        .strings
        .iter()
        .filter_map(|line| crate::parse_command(line, &crate::Plain).ok())
        .find(|cheat| {
            matches!(
                cheat,
                Cheat::SpawnCreeps | Cheat::Refresh | Cheat::Levels { count: 1 }
            )
        })
        .into_iter()
        .collect()
}

/// Pushes any Hero Demo item cheats (`AddItemByName`) named by `effect`.
fn push_demo_added_items(effect: &AddonEffect<'_>, cheats: &mut Vec<Cheat>) {
    if effect.says("item_ultimate_scepter_2")
        && let Some(item) = dotaoss_core::item_by_key("item_ultimate_scepter_2")
    {
        cheats.push(Cheat::Item { item });
    }
    if effect.says("item_aghanims_shard") {
        cheats.push(Cheat::Item {
            item: dotaoss_core::SHARD_ITEM,
        });
    }
    if effect.says("item_madstone_bundle") {
        let primary = dotaoss_core::camp_madstone_award(dotaoss_core::CampKind::Small).primary;
        if let Some(amount) = dotaoss_proto::CheatMadstone::new(u16::from(primary)) {
            cheats.push(Cheat::Madstone { amount });
        }
    }
}

/// The demo unit Dota's name of a unit is: a lane creep of a tier, or a neutral the demo offers.
pub fn demo_unit(name: &str) -> Option<DemoUnit> {
    const LANE: [dotaoss_proto::LaneCreepKind; 4] = [
        dotaoss_proto::LaneCreepKind::MELEE,
        dotaoss_proto::LaneCreepKind::RANGED,
        dotaoss_proto::LaneCreepKind::FLAGBEARER,
        dotaoss_proto::LaneCreepKind::SIEGE,
    ];
    const TIERS: [CreepTier; 3] = [CreepTier::Normal, CreepTier::Super, CreepTier::Mega];
    let lane = LANE.into_iter().flat_map(|kind| {
        TIERS
            .into_iter()
            .map(move |tier| DemoUnit::LaneCreep { kind, tier })
    });
    let neutral = NEUTRALS.iter().map(|neutral| DemoUnit::Neutral {
        id: neutral.kind.id(),
    });
    lane.chain(neutral).find(|&unit| {
        demo_unit_def(unit).is_some_and(|def| {
            [Team::Radiant, Team::Dire]
                .into_iter()
                .any(|team| template_key(def, team) == Some(name))
        })
    })
}
