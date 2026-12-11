//! Every effect the world lays with a stat change reads that change from the effect's stat table
//! (`bota_core::effect_stat`), the one source a recording re-derives stats from as well. This
//! test reads the game's sources: an effect a table call names must have a table, and an effect
//! still laid with a stat change written in place must be on [`SNAPSHOT`] (laid later from the
//! numbers its table gave at the cast, as Dota's modifiers keep the values they were made with)
//! or on [`INLINE`], which only shrinks as the effects move onto their tables.

#[allow(dead_code)]
#[path = "../../../../bota_proto/id_codegen.rs"]
mod id_codegen;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use bota_proto::EffectId;
use syn::visit_mut::{self, VisitMut};
use syn::{Expr, ExprStruct, Member};

/// The effects the world still lays with a stat change written in place, not yet on a table.
const INLINE: &[&str] = &[
    "ALACRITY",
    "ANCESTRAL_SPIRIT_BUFF",
    "ANCESTRAL_SPIRIT_IMMUNITY",
    "ARCANE_CURSE",
    "ARCTIC_BURN_FLIGHT",
    "ARCTIC_BURN_SLOW",
    "ASTRAL_IMPRISONMENT_PRISON",
    "BATTLE_TRANCE",
    "BATTLE_TRANCE_ALLY",
    "BERSERKERS_RAGE_MAIM",
    "BLINDING_LIGHT",
    "BLOODLUST",
    "BOULDER_SMASH_SLOW",
    "BOUNTY_HUNTER_WIND_WALK_SLOW",
    "BREAK_OF_DAWN",
    "BREATHE_FIRE_REDUCTION",
    "BRISTLEBACK_ACTIVE",
    "BULLDOZE",
    "BULL_RUSH",
    "CELESTIAL_HAMMER_BURN",
    "CENTAUR_CART",
    "CENTAUR_STAMPEDE_SLOW",
    "CHAKRAM_DEBUFF",
    "CHARGE_OF_DARKNESS",
    "CHRONOSPHERE_SELFBUFF",
    "CINDER_BREW",
    "CLINKZ_STRAFE",
    "CLINKZ_WIND_WALK",
    "COLD_EMBRACE_DAMAGE_BUFF",
    "CONCUSSIVE_SHOT_SLOW",
    "CURSE_OF_THE_FOREST",
    "DARK_ASCENSION",
    "DARK_PORTRAIT_BUFF",
    "DARK_SEER_SURGE_TRAIL",
    "DARK_SEER_WALL_SLOW",
    "DARK_UNITY",
    "DEAD_SHOT_SLOW",
    "DEGEN_AURA_EFFECT",
    "DEMON_ZEAL",
    "DIVINE_FAVOR",
    "DOUBLE_EDGE_BUFF",
    "DOUBLE_EDGE_SLOW",
    "DUAL_BREATH_SLOW",
    "EARTH_SPLITTER",
    "ECHO_SABRE_HASTE",
    "ECHO_SLASH_SLOW",
    "ELDER_DRAGON_FORM",
    "ELDWURMS_EDDA",
    "ENCHANT_DOMINATE",
    "ENCHANT_SLOW",
    "ENIGMA_EVENT_HORIZON",
    "EPICENTER_SLOW",
    "FADE_BOLT_DEBUFF",
    "FIRE_SPIRIT_BURN",
    "FLAMETHROWER_DAMAGE",
    "FLESH_GOLEM",
    "FLESH_GOLEM_PLAGUE",
    "FLING_SLOW",
    "FOWL_PLAY_CHICKEN",
    "FOWL_PLAY_DAMAGE_REDUCTION",
    "FROST_ARROWS_HYPOTHERMIA_SLOW",
    "FROST_ARROWS_SLOW",
    "FROST_BREATH_SLOW",
    "GALVANIZED",
    "GHOSTSHIP_RUM_ABSORB",
    "GHOST_WALK_SLOW",
    "GLACIER_HILLTOP",
    "GRAVEKEEPERS_CLOAK",
    "GRAVEKEEPERS_CLOAK_AURA",
    "GRAVE_CHILL_BUFF",
    "GRAVE_CHILL_DEBUFF",
    "GREATER_BASH_SPEED",
    "GUARDIAN_ANGEL",
    "GUST_SELF_BUFF",
    "GYROSHELL",
    "HAMMER_OF_PURITY_SLOW",
    "HARPY_TAKE_OFF",
    "HAUNT_FEAR",
    "HEALING_WARD_HEAL",
    "HOODWINK_ACORN_SHOT_SLOW",
    "HOODWINK_DECOY_INVIS",
    "HOODWINK_SCURRY_ACTIVE",
    "HOODWINK_SHARPSHOOTER_DEBUFF",
    "HUSKAR_LIFE_BREAK_CHARGE",
    "HUSKAR_LIFE_BREAK_SLOW",
    "ICARUS_DIVE_BURN",
    "ICE_WALL_SLOW",
    "INFEST",
    "INK_SWELL_BUFF",
    "INNER_PEACE",
    "INSATIABLE_HUNGER",
    "JETPACK",
    "JINGU_MASTERY_BUFF",
    "JUXTAPOSE_INVIS",
    "LARGO_CATCHY_LICK_BUFF",
    "LARGO_DOUBLE_TIME_BUFF",
    "LARGO_FIGHT_SONG_BUFF",
    "LARGO_FROGSTOMP_SLOW",
    "LARGO_GROOVIN",
    "LARGO_GROOVIN_ALLY_ARMOR",
    "LESHRAC_LIGHTNING_STORM_SLOW",
    "LESHRAC_NIHILISM",
    "LESHRAC_PULSE_NOVA",
    "LICH_SINISTER_GAZE",
    "LINA_FLAME_CLOAK",
    "LIQUID_COURAGE",
    "LIQUID_FIRE_BURN",
    "LIQUID_ICE_DEBUFF",
    "LITTLE_FRIENDS",
    "LIVING_ARMOR",
    "LONE_DRUID_SAVAGE_ROAR_FEAR",
    "LONE_DRUID_SPIRIT_LINK_SPEED",
    "LUCKY_SHOT",
    "LUNAR_BLESSING",
    "LUNAR_ORBIT",
    "LYCAN_WOLF_CRIPPLE",
    "LYCAN_WOLF_HIGHTAIL",
    "MACROPYRE_ICE_SLOW",
    "MAGNATAUR_EMPOWER",
    "MAGNATAUR_HORN_TOSS_SLOW",
    "MAGNATAUR_RP_STATS",
    "MAGNATAUR_SHOCKWAVE",
    "MAGNATAUR_SKEWER_SLOW",
    "MARCI_BODYGUARDED",
    "MARCI_DISPOSE_SLOW",
    "MARCI_REBOUND_SPEED",
    "MARCI_UNLEASH",
    "MARCI_UNLEASH_FLURRY",
    "MARCI_UNLEASH_PULSE_DEBUFF",
    "MARS_ARENA_KILL_BUFF",
    "MARS_ARENA_REGEN",
    "MARS_BULWARK_ACTIVE",
    "MARS_DAUNTLESS",
    "MARS_GODS_REBUKE_SLOW",
    "MARS_SPEAR_BURN",
    "MEDUSA_SPLIT_SHOT",
    "MELD",
    "MELD_ARMOR",
    "MELTING_STRIKE",
    "METAMORPHOSIS",
    "MIRANA_LEAP_BUFF",
    "MISCHIEF_TRANSFORM",
    "MOONLIGHT_SHADOW",
    "NATURES_ATTENDANTS",
    "NATURES_GRASP",
    "NATURES_GUISE",
    "NIGHT_STALKER_VOID",
    "NYX_BURROW",
    "NYX_VENDETTA",
    "NYX_VENDETTA_FAST",
    "OGRE_IGNITE",
    "OMNIKNIGHT_MARTYR",
    "OPEN_WOUNDS",
    "ORACLE_DECK_DEATH",
    "ORACLE_DECK_THE_LOVERS",
    "ORACLE_FALSE_PROMISE",
    "ORACLE_RAIN_OF_DESTINY",
    "OVERCLOCKING_DEBUFF",
    "OVERLOAD_DEBUFF",
    "PENITENCE",
    "PHANTOM_RUSH_BOOST",
    "PHASED",
    "PIERCE_THE_VEIL",
    "PLANAR_POCKET",
    "POISON_TOUCH",
    "POWERSHOT_SLOW",
    "PRECISION_AURA_BUFF",
    "PRIMAL_SPRING_SLOW",
    "PROXIMITY_MINE_BURN",
    "PSIONIC_TRAP_SLOW",
    "RAGE",
    "REACTIVE_TAZER",
    "REFLECTION_SLOW",
    "REINCARNATE_SLOW",
    "RINGMASTER_ESCAPE_ACT",
    "RINGMASTER_IMPALEMENT_SLOW",
    "RINGMASTER_SPOTLIGHT_DEBUFF",
    "RINGMASTER_STRONGMAN_TONIC",
    "RINGMASTER_WHEEL_SLOW",
    "RINGMASTER_WHIP_CHANNEL",
    "RINGMASTER_WHOOPEE_CUSHION_SLOW",
    "RIP_TIDE",
    "ROCKET_FLARE_SLOW",
    "ROLLUP",
    "SAND_STORM_SLOW",
    "SCORCHED_EARTH",
    "SCORPION_STRIKE_SLOW",
    "SERPENT_WARD",
    "SHADOW_REALM_BUFF",
    "SHADOW_WORD",
    "SHALLOW_GRAVE",
    "SHIELD_OF_THE_SCION_STACK",
    "SHUKUCHI_SLOW",
    "SILENT_AS_THE_GRAVE",
    "SILENT_AS_THE_GRAVE_BONUS",
    "SLARDAR_AMPLIFY_DAMAGE",
    "SLARDAR_SEABORN_SENTINEL_RIVER",
    "SLARDAR_SPRINT",
    "SLITHEREEN_CRUSH_SLOW",
    "SLOWED",
    "SNAPFIRE_LIL_SHREDDER_BUFF",
    "SNAPFIRE_LIL_SHREDDER_DEBUFF",
    "SNAPFIRE_MAGMA_BURN_SLOW",
    "SNAPFIRE_SCATTERBLAST_SLOW",
    "SOLAR_BIND",
    "SPECTRAL_SLUG_ETHEREAL",
    "SPIN_WEB",
    "SPIRIT_FORM",
    "SPIRIT_LANCE_SLOW",
    "SPLINTER_BLAST_SLOW",
    "STARBREAKER_CASTER",
    "STARBREAKER_SLOW",
    "STICKY_BOMB_SLOW",
    "STICKY_BOMB_SLOW_SECONDARY",
    "STONE_GAZE",
    "STONE_GAZE_FACING",
    "STROKE_OF_FATE_SLOW",
    "SUPERNATURAL_STACKS",
    "SWASHBUCKLE_SLOW",
    "TAILWIND",
    "THE_CALLING_SLOW",
    "THUNDER_CLAP",
    "THUNDER_STRIKE_SLOW",
    "TIDEBRINGER_SLOW",
    "TIME_DILATION_SELFBUFF",
    "TINKER_LASER_BLIND",
    "TINKER_WARP_GRENADE",
    "TINY_GROW_LAND_SLOW",
    "TOMBSTONE_ZOMBIE_DEATHLUST",
    "TORRENT_SLOW",
    "TRAMPLE",
    "TUSK_BITTER_CHILL_SLOW",
    "TUSK_DRINKING_BUDDIES_BUFF",
    "TUSK_ICE_SHARDS_SLOW",
    "TUSK_TAG_TEAM_SLOW",
    "TUSK_WALRUS_KICK_SLOW",
    "UNDYING_BITE",
    "UNTOUCHABLE_SLOW",
    "UPHEAVAL",
    "UPHEAVAL_ALLY",
    "UPROAR_ROAR",
    "UPROAR_SLOW",
    "VENGEANCE_AURA",
    "VENOMANCER_NOXIOUS_PLAGUE_PRIMARY",
    "VENOMANCER_VENOMOUS_GALE",
    "VISAGE_ARMOR_REDUCTION",
    "WARLOCK_GOLEM_IMMOLATION",
    "WARLOCK_IMP_SPEED",
    "WAVE_OF_TERROR",
    "WAVE_OF_TERROR_BUFF",
    "WEAVER_SHUKUCHI",
    "WINDRUN",
    "WINTERS_CURSE_TAUNT",
    "WISP_OVERCHARGE",
    "WISP_SPIRITS_SLOW",
    "WISP_TETHER_HASTE",
    "WISP_TETHER_SLOW",
    "WRAITHFIRE_BLAST_DOT",
    "WRAITHFIRE_BLAST_SKELETON_BUFF",
    "WUKONGS_COMMAND_BUFF",
    "ZEUS_LIGHTNING_HANDS",
    "ZEUS_STATIC_FIELD_SLOW",
];

/// The effects laid with a change written in place from numbers their table gave at the cast and
/// a system kept: each has a table, which some table call names.
const SNAPSHOT: &[&str] = &[
    "ACID_SPRAY",
    "FLUX_DEBUFF",
    "ICE_VORTEX",
    "MAGNETIC_FIELD_BUFF",
    "SPARK_WRAITH_SLOW",
];

/// The stat-change literals (`StatDelta { .. }` with a field of its own) each file still writes,
/// whatever effect they end up on, but for the changes of a [`SNAPSHOT`] laying: the change a
/// laying above cannot name keeps its count here.
const LITERALS: &[(&str, usize)] = &[
    ("systems/aura.rs", 1),
    ("systems/bounty_hunter.rs", 3),
    ("systems/brewlings.rs", 2),
    ("systems/brewmaster.rs", 6),
    ("systems/bristleback.rs", 3),
    ("systems/broodmother.rs", 5),
    ("systems/centaur.rs", 4),
    ("systems/chaos_knight.rs", 1),
    ("systems/chen.rs", 6),
    ("systems/clinkz.rs", 2),
    ("systems/dark_seer.rs", 1),
    ("systems/dark_willow.rs", 1),
    ("systems/dawnbreaker.rs", 5),
    ("systems/dazzle.rs", 2),
    ("systems/disruptor.rs", 1),
    ("systems/doom_bringer.rs", 1),
    ("systems/dragon_knight.rs", 3),
    ("systems/drow_ranger.rs", 6),
    ("systems/earth_spirit.rs", 1),
    ("systems/elder_titan.rs", 3),
    ("systems/enchantress.rs", 5),
    ("systems/enigma.rs", 2),
    ("systems/faceless_void.rs", 2),
    ("systems/furion.rs", 1),
    ("systems/grimstroke.rs", 3),
    ("systems/hoodwink.rs", 4),
    ("systems/huskar.rs", 2),
    ("systems/invoker.rs", 3),
    ("systems/invoker_spells.rs", 2),
    ("systems/invoker_ticks.rs", 4),
    ("systems/item_runtime/attacks.rs", 1),
    ("systems/item_runtime/neutral.rs", 2),
    ("systems/jakiro.rs", 2),
    ("systems/juggernaut.rs", 2),
    ("systems/keeper_of_the_light.rs", 3),
    ("systems/kez.rs", 6),
    ("systems/kunkka.rs", 3),
    ("systems/largo.rs", 6),
    ("systems/leshrac.rs", 3),
    ("systems/lich.rs", 1),
    ("systems/life_stealer.rs", 3),
    ("systems/lina.rs", 1),
    ("systems/lone_druid.rs", 4),
    ("systems/luna.rs", 2),
    ("systems/lycan.rs", 4),
    ("systems/magnataur.rs", 5),
    ("systems/marci.rs", 7),
    ("systems/mars.rs", 5),
    ("systems/medusa.rs", 4),
    ("systems/meepo.rs", 2),
    ("systems/mirana.rs", 2),
    ("systems/monkey_king.rs", 4),
    ("systems/muerta.rs", 5),
    ("systems/naga_siren.rs", 1),
    ("systems/night_stalker.rs", 2),
    ("systems/nyx_assassin.rs", 3),
    ("systems/obsidian_destroyer.rs", 1),
    ("systems/ogre_magi.rs", 1),
    ("systems/omniknight.rs", 4),
    ("systems/oracle.rs", 6),
    ("systems/pangolier.rs", 4),
    ("systems/phantom_lancer.rs", 3),
    ("systems/primal_beast.rs", 3),
    ("systems/pugna.rs", 2),
    ("systems/rattletrap.rs", 4),
    ("systems/ringmaster.rs", 7),
    ("systems/rubick.rs", 2),
    ("systems/sand_king.rs", 3),
    ("systems/shadow_demon.rs", 2),
    ("systems/shadow_shaman.rs", 3),
    ("systems/shredder.rs", 6),
    ("systems/skywrath_mage.rs", 2),
    ("systems/slardar.rs", 4),
    ("systems/slark.rs", 1),
    ("systems/snapfire.rs", 4),
    ("systems/spectre.rs", 2),
    ("systems/spell.rs", 1),
    ("systems/spell_tick.rs", 1),
    ("systems/spirit_breaker.rs", 5),
    ("systems/storm_spirit.rs", 2),
    ("systems/strike.rs", 1),
    ("systems/techies.rs", 4),
    ("systems/templar_assassin.rs", 3),
    ("systems/terrorblade.rs", 4),
    ("systems/tinker.rs", 2),
    ("systems/tiny.rs", 2),
    ("systems/treant.rs", 3),
    ("systems/troll_warlord.rs", 6),
    ("systems/tusk.rs", 5),
    ("systems/undying.rs", 6),
    ("systems/vengefulspirit.rs", 3),
    ("systems/visage.rs", 8),
    ("systems/warlock.rs", 5),
    ("systems/weaver.rs", 3),
    ("systems/windrunner.rs", 3),
    ("systems/winter_wyvern.rs", 5),
    ("systems/wisp.rs", 4),
    ("systems/wraith_king.rs", 2),
    ("systems/zeus.rs", 2),
];

fn game_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/game")
}

fn rust_files(directory: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            if entry.file_name() != "tests" {
                rust_files(&path, files)?;
            }
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
    Ok(())
}

/// What one file says about effects and their stat changes.
#[derive(Default)]
struct Scan {
    /// The effects named by a stat-table call (`laid_stat`, `effect_stat`).
    tabled: BTreeSet<String>,
    /// The effects laid with a stat change written in place, each with how many `StatDelta`
    /// literals are its changes.
    inline: BTreeMap<String, usize>,
    /// The stat-change literals with a field of their own.
    literals: usize,
}

/// The effect constant a path names: `Ef::X`, `EffectId::X`, `bota_proto::EffectId::X`.
fn effect_name(expression: &Expr) -> Option<String> {
    let Expr::Path(path) = expression else {
        return None;
    };
    let segments: Vec<String> = path
        .path
        .segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect();
    match segments.as_slice() {
        [.., ty, name] if ty == "Ef" || ty == "EffectId" => Some(name.clone()),
        _ => None,
    }
}

/// The type a stat-change literal with a field of its own builds: `StatDelta`, `PeriodicStats`.
fn change_type(expression: &Expr) -> Option<String> {
    let Expr::Struct(literal) = expression else {
        return None;
    };
    let ty = literal.path.segments.last()?.ident.to_string();
    (matches!(ty.as_str(), "StatDelta" | "PeriodicStats") && !literal.fields.is_empty())
        .then_some(ty)
}

impl Scan {
    /// Records `effect` laid with the change `change`.
    fn lay_inline(&mut self, effect: String, change: &str) {
        *self.inline.entry(effect).or_default() += usize::from(change == "StatDelta");
    }
}

fn field<'a>(literal: &'a ExprStruct, name: &str) -> Option<&'a Expr> {
    literal.fields.iter().find_map(|field| match &field.member {
        Member::Named(ident) if ident == name => Some(&field.expr),
        _ => None,
    })
}

impl VisitMut for Scan {
    fn visit_expr_mut(&mut self, expression: &mut Expr) {
        match &*expression {
            Expr::MethodCall(call) if matches!(call.method.to_string().as_str(), "laid_stat") => {
                self.tabled.extend(call.args.first().and_then(effect_name));
            }
            Expr::Call(call) => {
                let callee = match &*call.func {
                    Expr::Path(path) => path.path.segments.last().map(|s| s.ident.to_string()),
                    _ => None,
                };
                let mut args = call.args.iter();
                match callee.as_deref() {
                    Some("effect_stat" | "laid_stat") => {
                        self.tabled.extend(args.next().and_then(effect_name));
                    }
                    Some("stat_mod") => {
                        if let (Some(effect), Some(change)) = (args.next(), args.next())
                            && let Some(name) = effect_name(effect)
                            && let Some(change) = change_type(change)
                        {
                            self.lay_inline(name, &change);
                        }
                    }
                    _ => {}
                }
            }
            Expr::Struct(literal) => {
                if let Some(effect) = field(literal, "effect").and_then(effect_name)
                    && let Some(change) = ["delta", "per_stack"]
                        .iter()
                        .find_map(|name| field(literal, name).and_then(change_type))
                {
                    self.lay_inline(effect, &change);
                }
                let ty = literal.path.segments.last().map(|s| s.ident.to_string());
                if ty.as_deref() == Some("StatDelta") && !literal.fields.is_empty() {
                    self.literals += 1;
                }
            }
            _ => {}
        }
        visit_mut::visit_expr_mut(self, expression);
    }
}

fn scan(source: &str) -> Scan {
    let mut file = syn::parse_file(source).expect("a game source parses");
    let mut scan = Scan::default();
    scan.visit_file_mut(&mut file);
    scan
}

/// Every game source by its path under `src/game`, scanned.
fn game_scans() -> BTreeMap<String, Scan> {
    let root = game_root();
    let mut files = Vec::new();
    rust_files(&root, &mut files).unwrap();
    files
        .into_iter()
        .map(|file| {
            let path = file
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            (path, scan(&fs::read_to_string(&file).unwrap()))
        })
        .collect()
}

/// The registry's effects by their Rust name.
fn effects_by_name() -> BTreeMap<String, EffectId> {
    let proto = Path::new(env!("CARGO_MANIFEST_DIR")).join("../bota_proto");
    let registry = fs::read_to_string(proto.join(id_codegen::REGISTRY)).unwrap();
    let names = fs::read_to_string(proto.join(id_codegen::RUST_NAMES)).unwrap();
    let ids = id_codegen::parse(&registry, &names).unwrap();
    let at = id_codegen::TYPES
        .iter()
        .position(|ty| *ty == "EffectId")
        .unwrap();
    ids[at]
        .iter()
        .map(|id| (id.symbol.clone(), EffectId(id.number)))
        .collect()
}

fn has_table(effects: &BTreeMap<String, EffectId>, name: &str) -> bool {
    let id = effects
        .get(name)
        .unwrap_or_else(|| panic!("{name} is no registered effect"));
    bota_core::effect_def(*id).is_some_and(|def| def.stat.is_some())
}

#[test]
fn every_effect_a_stat_table_call_names_has_a_table() {
    let effects = effects_by_name();
    let missing: Vec<String> = game_scans()
        .iter()
        .flat_map(|(path, scan)| scan.tabled.iter().map(move |name| (path, name)))
        .filter(|(_, name)| !has_table(&effects, name))
        .map(|(path, name)| format!("{path}: {name}"))
        .collect();
    assert!(
        missing.is_empty(),
        "give these effects a stat table (`.with_stat` on their definition):\n{}",
        missing.join("\n")
    );
}

#[test]
fn every_effect_laid_with_a_stat_change_has_a_table_or_is_still_listed_inline() {
    let effects = effects_by_name();
    let scans = game_scans();
    let laid: BTreeSet<&String> = scans.values().flat_map(|scan| scan.inline.keys()).collect();
    let listed: BTreeSet<&str> = INLINE.iter().copied().collect();
    let mut wrong = Vec::new();
    for name in laid
        .iter()
        .filter(|name| !SNAPSHOT.contains(&name.as_str()))
    {
        if !listed.contains(name.as_str()) {
            wrong.push(format!(
                "{name}: laid with a stat change in place; lay it from its table"
            ));
        }
        if has_table(&effects, name) {
            wrong.push(format!(
                "{name}: has a table but is still laid with a change in place"
            ));
        }
    }
    for name in listed {
        if !laid.iter().any(|laid| laid.as_str() == name) {
            wrong.push(format!(
                "{name}: no longer laid in place; take it off INLINE"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn every_effect_laid_from_a_snapshot_takes_it_from_its_table() {
    let effects = effects_by_name();
    let scans = game_scans();
    let tabled: BTreeSet<&String> = scans.values().flat_map(|scan| &scan.tabled).collect();
    let laid: BTreeSet<&String> = scans.values().flat_map(|scan| scan.inline.keys()).collect();
    let mut wrong = Vec::new();
    for &name in SNAPSHOT {
        if INLINE.contains(&name) {
            wrong.push(format!("{name}: on both SNAPSHOT and INLINE"));
        }
        if !has_table(&effects, name) {
            wrong.push(format!("{name}: give it a stat table"));
        }
        if !tabled.iter().any(|tabled| tabled.as_str() == name) {
            wrong.push(format!("{name}: no table call takes its snapshot"));
        }
        if !laid.iter().any(|laid| laid.as_str() == name) {
            wrong.push(format!(
                "{name}: no longer laid in place; take it off SNAPSHOT"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn stat_change_literals_only_shrink() {
    let scans = game_scans();
    let mut wrong = Vec::new();
    for (path, scan) in &scans {
        let snapshots: usize = scan
            .inline
            .iter()
            .filter(|(name, _)| SNAPSHOT.contains(&name.as_str()))
            .map(|(_, literals)| literals)
            .sum();
        let literals = scan.literals - snapshots;
        let ceiling = LITERALS
            .iter()
            .find(|(listed, _)| listed == path)
            .map_or(0, |&(_, ceiling)| ceiling);
        if literals != ceiling {
            wrong.push(format!(
                "{path}: {literals} stat-change literals, listed {ceiling}"
            ));
        }
    }
    for (path, _) in LITERALS {
        if !scans.contains_key(*path) {
            wrong.push(format!("{path}: no such file; take it off LITERALS"));
        }
    }
    assert!(
        wrong.is_empty(),
        "lay a stat change from its effect's table; lower a count to what the file has:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn the_scan_sees_table_calls_inline_layings_and_literals() {
    let scan = scan(
        "fn f() {
            let a = self.laid_stat(Ef::EARTHSHOCK_SLOW, c, 0);
            let b = Self::effect_stat(EffectId::OVERPOWER, &laying);
            let c = Mk::stat_mod(Ef::X, StatDelta { move_speed_pct: 1, ..StatDelta::ZERO }, F);
            let d = Mk::stat_mod(Ef::Y, StatDelta::ZERO, F);
            let e = Mk::Periodic { effect: Ef::Z, delta: PeriodicStats { attack_speed: 1, ..PeriodicStats::ZERO } };
            let g = Mk::Stacks { effect: Ef::W, per_stack: StatDelta::ZERO };
        }",
    );
    assert_eq!(
        scan.tabled,
        BTreeSet::from(["EARTHSHOCK_SLOW".to_owned(), "OVERPOWER".to_owned()])
    );
    assert_eq!(
        scan.inline,
        BTreeMap::from([("X".to_owned(), 1), ("Z".to_owned(), 0)])
    );
    assert_eq!(scan.literals, 1);
}
