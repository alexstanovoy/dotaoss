//! `import_items`: writes `crates/dotaoss_data/src/items.rs` from the `scripts/npc/items.txt`
//! of a local Dota 2 install, for every item the id registry names,
//! `crates/dotaoss_data/src/heroes/<hero>/data.rs` from the hero scripts, for every hero of
//! `HEROES`, and `crates/dotaoss_data/src/neutral_data.rs` from the unit and ability scripts,
//! for every neutral kind of the id registry but Roshan (whose rows `boss.rs` writes). A
//! development tool, never a build step: the tables it writes are committed, hold numbers and
//! Dota's internal names only, and name the client build they were read from.
//!
//! ```text
//! import_items [--dota <"dota 2 beta" folder>] [--check] [--add <item key>]... [--creeps-only | --neutrals-only]
//! ```
//!
//! `--add` appends a registry line for each new item key first. `--check` writes nothing and
//! fails when a committed table holds other rows than the install gives (the client build it
//! names aside). `--creeps-only` checks or updates lane creeps alone. `--neutrals-only` does the same for the jungle.
//!
//! Without `--dota`, `DOTAOSS_DOTA_PATH` names the install (a `dota 2 beta` folder), else the first
//! Steam library's is read; the tests read the same one.

#![forbid(unsafe_code)]

mod ability;
mod ability_draft;
mod boss;
mod coverage;
mod creeps;
mod dec;
mod dem_tables;
mod emit;
mod emit_heroes;
mod emit_rows;
mod hero;
mod install;
mod item;
mod name;
mod nav_hulls;
mod neutral;
mod neutral_crafting;
mod neutral_overrides;
mod overrides;
mod registry;
mod units;
mod value_policy;
#[cfg(test)]
mod wiring;
#[cfg(test)]
mod wiring_all_tables;
#[cfg(test)]
mod wiring_tables;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The DotaOSS checkout this tool belongs to.
fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The committed table.
fn table_path() -> PathBuf {
    repo().join("crates/dotaoss_data/src/items.rs")
}

/// Per-hero generated data path (`crates/dotaoss_data/src/heroes/<dir>/data.rs`).
fn hero_data_path(dir: &str) -> PathBuf {
    repo().join(format!("crates/dotaoss_data/src/heroes/{dir}/data.rs"))
}

/// The manifest of what becomes of every key of the scripts the tool reads.
fn coverage_path() -> PathBuf {
    repo().join("tools/import_items/coverage.tsv")
}

/// The policies of every table the tool reads, in the manifest's order.
const POLICIES: [&coverage::Policy; 6] = [
    &ability::POLICY,
    &value_policy::POLICY,
    &item::POLICY,
    &hero::POLICY,
    &neutral::POLICY,
    &neutral::ABILITY_POLICY,
];

/// Shared generic talents table (`crates/dotaoss_data/src/heroes/shared_talents_data.rs`).
fn shared_talents_path() -> PathBuf {
    repo().join("crates/dotaoss_data/src/heroes/shared_talents_data.rs")
}

/// Sparse small-hull hero table (`crates/dotaoss_data/src/hero_hulls.rs`).
fn hero_hulls_path() -> PathBuf {
    repo().join("crates/dotaoss_data/src/hero_hulls.rs")
}

/// Sparse movement-speed activity-modifier table (`crates/dotaoss_data/src/hero_activity.rs`).
fn hero_activity_path() -> PathBuf {
    repo().join("crates/dotaoss_data/src/hero_activity.rs")
}

/// The client build the committed tables were read from: the `Read from` line of the item table,
/// which every other table names too (a test holds them to it). A run on another build writes
/// that build's name into all of them, so a patch move edits no constant.
fn tables_build() -> Result<String, String> {
    let path = table_path();
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{path:?}: {e}"))?;
    import_common::build_of(&text)
        .map(str::to_owned)
        .ok_or_else(|| format!("{path:?} names no build it was read from"))
}

/// The heroes whose numbers DotaOSS reads from the install: `(dota_key, module_dir)`.
const HEROES: &[(&str, &str)] = &[
    ("npc_dota_hero_pudge", "pudge"),
    ("npc_dota_hero_nevermore", "shadow_fiend"),
    ("npc_dota_hero_sven", "sven"),
    ("npc_dota_hero_lion", "lion"),
    ("npc_dota_hero_queenofpain", "queen_of_pain"),
    ("npc_dota_hero_axe", "axe"),
    ("npc_dota_hero_witch_doctor", "witch_doctor"),
    ("npc_dota_hero_earthshaker", "earthshaker"),
    ("npc_dota_hero_necrolyte", "necrophos"),
    ("npc_dota_hero_sniper", "sniper"),
    ("npc_dota_hero_tidehunter", "tidehunter"),
    ("npc_dota_hero_viper", "viper"),
    ("npc_dota_hero_death_prophet", "death_prophet"),
    ("npc_dota_hero_riki", "riki"),
    ("npc_dota_hero_slark", "slark"),
    ("npc_dota_hero_gyrocopter", "gyrocopter"),
    ("npc_dota_hero_razor", "razor"),
    ("npc_dota_hero_crystal_maiden", "crystal_maiden"),
    ("npc_dota_hero_skywrath_mage", "skywrath_mage"),
    ("npc_dota_hero_luna", "luna"),
    ("npc_dota_hero_skeleton_king", "wraith_king"),
    ("npc_dota_hero_juggernaut", "juggernaut"),
    ("npc_dota_hero_zuus", "zeus"),
    ("npc_dota_hero_lich", "lich"),
    ("npc_dota_hero_antimage", "antimage"),
    ("npc_dota_hero_phantom_assassin", "phantom_assassin"),
    ("npc_dota_hero_shadow_shaman", "shadow_shaman"),
    ("npc_dota_hero_mars", "mars"),
    ("npc_dota_hero_legion_commander", "legion_commander"),
    ("npc_dota_hero_ursa", "ursa"),
    ("npc_dota_hero_spirit_breaker", "spirit_breaker"),
    ("npc_dota_hero_dazzle", "dazzle"),
    ("npc_dota_hero_dragon_knight", "dragon_knight"),
    ("npc_dota_hero_undying", "undying"),
    ("npc_dota_hero_night_stalker", "night_stalker"),
    ("npc_dota_hero_warlock", "warlock"),
    ("npc_dota_hero_chaos_knight", "chaos_knight"),
    ("npc_dota_hero_ogre_magi", "ogre_magi"),
    ("npc_dota_hero_venomancer", "venomancer"),
    ("npc_dota_hero_bounty_hunter", "bounty_hunter"),
    ("npc_dota_hero_abaddon", "abaddon"),
    ("npc_dota_hero_drow_ranger", "drow_ranger"),
    ("npc_dota_hero_lina", "lina"),
    ("npc_dota_hero_omniknight", "omniknight"),
    ("npc_dota_hero_vengefulspirit", "vengefulspirit"),
    ("npc_dota_hero_jakiro", "jakiro"),
    ("npc_dota_hero_tusk", "tusk"),
    ("npc_dota_hero_snapfire", "snapfire"),
    ("npc_dota_hero_dawnbreaker", "dawnbreaker"),
    ("npc_dota_hero_primal_beast", "primal_beast"),
    ("npc_dota_hero_dark_seer", "dark_seer"),
    ("npc_dota_hero_huskar", "huskar"),
    ("npc_dota_hero_medusa", "medusa"),
    ("npc_dota_hero_centaur", "centaur"),
    ("npc_dota_hero_bloodseeker", "bloodseeker"),
    ("npc_dota_hero_slardar", "slardar"),
    ("npc_dota_hero_leshrac", "leshrac"),
    ("npc_dota_hero_bristleback", "bristleback"),
    ("npc_dota_hero_muerta", "muerta"),
    ("npc_dota_hero_alchemist", "alchemist"),
    ("npc_dota_hero_windrunner", "windrunner"),
    ("npc_dota_hero_life_stealer", "life_stealer"),
    ("npc_dota_hero_magnataur", "magnataur"),
    ("npc_dota_hero_nyx_assassin", "nyx_assassin"),
    ("npc_dota_hero_ancient_apparition", "ancient_apparition"),
    ("npc_dota_hero_disruptor", "disruptor"),
    ("npc_dota_hero_tiny", "tiny"),
    ("npc_dota_hero_hoodwink", "hoodwink"),
    ("npc_dota_hero_kunkka", "kunkka"),
    ("npc_dota_hero_sand_king", "sand_king"),
    ("npc_dota_hero_pugna", "pugna"),
    ("npc_dota_hero_dark_willow", "dark_willow"),
    ("npc_dota_hero_storm_spirit", "storm_spirit"),
    ("npc_dota_hero_doom_bringer", "doom_bringer"),
    ("npc_dota_hero_mirana", "mirana"),
    ("npc_dota_hero_enigma", "enigma"),
    ("npc_dota_hero_shredder", "shredder"),
    ("npc_dota_hero_silencer", "silencer"),
    ("npc_dota_hero_obsidian_destroyer", "obsidian_destroyer"),
    ("npc_dota_hero_winter_wyvern", "winter_wyvern"),
    ("npc_dota_hero_weaver", "weaver"),
    ("npc_dota_hero_shadow_demon", "shadow_demon"),
    ("npc_dota_hero_faceless_void", "faceless_void"),
    ("npc_dota_hero_furion", "furion"),
    ("npc_dota_hero_clinkz", "clinkz"),
    ("npc_dota_hero_rattletrap", "rattletrap"),
    ("npc_dota_hero_bane", "bane"),
    ("npc_dota_hero_spectre", "spectre"),
    ("npc_dota_hero_templar_assassin", "templar_assassin"),
    ("npc_dota_hero_puck", "puck"),
    ("npc_dota_hero_batrider", "batrider"),
    ("npc_dota_hero_treant", "treant"),
    ("npc_dota_hero_enchantress", "enchantress"),
    ("npc_dota_hero_abyssal_underlord", "abyssal_underlord"),
    ("npc_dota_hero_ember_spirit", "ember_spirit"),
    ("npc_dota_hero_void_spirit", "void_spirit"),
    ("npc_dota_hero_phoenix", "phoenix"),
    ("npc_dota_hero_pangolier", "pangolier"),
    ("npc_dota_hero_marci", "marci"),
    ("npc_dota_hero_grimstroke", "grimstroke"),
    ("npc_dota_hero_monkey_king", "monkey_king"),
    ("npc_dota_hero_troll_warlord", "troll_warlord"),
    ("npc_dota_hero_phantom_lancer", "phantom_lancer"),
    ("npc_dota_hero_terrorblade", "terrorblade"),
    ("npc_dota_hero_naga_siren", "naga_siren"),
    ("npc_dota_hero_lycan", "lycan"),
    ("npc_dota_hero_beastmaster", "beastmaster"),
    ("npc_dota_hero_broodmother", "broodmother"),
    ("npc_dota_hero_techies", "techies"),
    ("npc_dota_hero_tinker", "tinker"),
    ("npc_dota_hero_keeper_of_the_light", "keeper_of_the_light"),
    ("npc_dota_hero_elder_titan", "elder_titan"),
    ("npc_dota_hero_ringmaster", "ringmaster"),
    ("npc_dota_hero_largo", "largo"),
    ("npc_dota_hero_oracle", "oracle"),
    ("npc_dota_hero_wisp", "wisp"),
    ("npc_dota_hero_earth_spirit", "earth_spirit"),
    ("npc_dota_hero_visage", "visage"),
    ("npc_dota_hero_invoker", "invoker"),
    ("npc_dota_hero_kez", "kez"),
    ("npc_dota_hero_morphling", "morphling"),
    ("npc_dota_hero_rubick", "rubick"),
    ("npc_dota_hero_arc_warden", "arc_warden"),
    ("npc_dota_hero_lone_druid", "lone_druid"),
    ("npc_dota_hero_chen", "chen"),
    ("npc_dota_hero_brewmaster", "brewmaster"),
    ("npc_dota_hero_meepo", "meepo"),
    ("npc_dota_hero_bex", "bex"),
];

fn hero_keys() -> Vec<&'static str> {
    HEROES.iter().map(|(key, _)| *key).collect()
}

fn hero_dir(key: &str) -> &'static str {
    HEROES
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, dir)| *dir)
        .expect("every imported hero has a module dir")
}

/// The committed neutral creep table.
fn neutrals_path() -> PathBuf {
    repo().join("crates/dotaoss_data/src/neutral_data.rs")
}

/// The id registry.
fn registry_path() -> PathBuf {
    repo().join("crates/dotaoss_proto/registry/ids.txt")
}

/// The install `DOTAOSS_DOTA_PATH` names, if it names one: what the tool and its tests read when no
/// `--dota` is given, so a check can be held to a chosen client build rather than whichever one
/// Steam installed last.
fn pinned_install() -> Option<PathBuf> {
    std::env::var_os("DOTAOSS_DOTA_PATH").map(PathBuf::from)
}

struct Args {
    dota: Option<PathBuf>,
    check: bool,
    add: Vec<String>,
    creeps_only: bool,
    neutrals_only: bool,
}

fn args() -> Result<Args, String> {
    let mut parsed = Args {
        dota: pinned_install(),
        check: false,
        add: Vec::new(),
        creeps_only: false,
        neutrals_only: false,
    };
    let mut words = std::env::args().skip(1);
    while let Some(word) = words.next() {
        match word.as_str() {
            "--dota" => parsed.dota = Some(words.next().ok_or("--dota needs a folder")?.into()),
            "--check" => parsed.check = true,
            "--creeps-only" => parsed.creeps_only = true,
            "--neutrals-only" => parsed.neutrals_only = true,
            "--add" => parsed
                .add
                .push(words.next().ok_or("--add needs an item key")?),
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(parsed)
}

fn table_build_of(source: &str) -> Option<&str> {
    import_common::build_of(source).or_else(|| {
        source
            .lines()
            .find_map(|line| line.strip_prefix("// Read from "))
            .map(|named| named.trim_end_matches('.'))
    })
}

/// Why a committed table differs from what the install gives: both client builds named, the
/// one the table was read from and the install's.
fn stale(path: &Path, committed: &str, build: &str) -> String {
    let table_build = table_build_of(committed).unwrap_or("no build named");
    format!(
        "{path:?} differs from what the install gives: the table was read from {table_build}, \
         the install is {build}; run import_items"
    )
}

fn check_or_write(path: &Path, made: &str, check: bool, build: &str) -> Result<(), String> {
    if check {
        let committed = std::fs::read_to_string(path).map_err(|e| format!("{path:?}: {e}"))?;
        if !emit::same_items(&committed, made) {
            return Err(stale(path, &committed, build));
        }
        return Ok(());
    }
    if let Ok(committed) = std::fs::read_to_string(path)
        && emit::same_items(&committed, made)
        && table_build_of(&committed) == Some(build)
    {
        return Ok(());
    }
    std::fs::write(path, made).map_err(|e| format!("{path:?}: {e}"))
}

fn import_neutrals(package: &install::MainPackage, check: bool) -> Result<(), String> {
    let registry_text =
        std::fs::read_to_string(registry_path()).map_err(|e| format!("the registry: {e}"))?;
    let committed_neutrals = std::fs::read_to_string(neutrals_path()).ok();
    let neutrals = rustfmt(&neutral::table(
        package,
        &registry_text,
        committed_neutrals.as_deref(),
    )?)?;
    if check {
        let committed = std::fs::read_to_string(neutrals_path())
            .map_err(|e| format!("{:?}: {e}", neutrals_path()))?;
        if !emit::same_items(&committed, &neutrals) {
            return Err("neutral creep script data is stale".into());
        }
    } else {
        std::fs::write(neutrals_path(), neutrals)
            .map_err(|e| format!("{:?}: {e}", neutrals_path()))?;
    }
    Ok(())
}

fn run() -> Result<(), String> {
    let args = args()?;
    if (args.creeps_only || args.neutrals_only) && !args.add.is_empty() {
        return Err("--creeps-only, --neutrals-only and --add exclude each other".into());
    }
    let package = install::MainPackage::open(args.dota.as_deref())?;
    if args.neutrals_only {
        return import_neutrals(&package, args.check);
    }
    let game = install::game_dir(args.dota.as_deref())?;
    let build = package.build.clone();
    println!("import_items: reading {} ({build})", game.display());
    let committed_build = tables_build()?;
    if build != committed_build {
        if args.check {
            return Err(format!(
                "the committed tables were read from {committed_build}; the install at {} is {build}",
                game.display()
            ));
        }
        println!(
            "import_items: the tables were read from {committed_build}; re-reading them from {build}"
        );
    }
    let creeps = rustfmt(&creeps::table(&package)?)?;
    check_or_write(
        &repo().join("crates/dotaoss_data/src/creep_data.rs"),
        &creeps,
        args.check,
        &build,
    )?;
    if args.creeps_only {
        return Ok(());
    }
    import_neutrals(&package, args.check)?;
    let boss = rustfmt(&boss::table(&package)?)?;
    check_or_write(
        &repo().join("crates/dotaoss_data/src/roshan_data.rs"),
        &boss,
        args.check,
        &build,
    )?;
    let units = rustfmt(&units::table(&package)?)?;
    check_or_write(
        &repo().join("crates/dotaoss_data/src/unit_data.rs"),
        &units,
        args.check,
        &build,
    )?;
    let core_units = rustfmt(&units::core_table(&build))?;
    check_or_write(
        &repo().join("crates/dotaoss_core/src/unit_data.rs"),
        &core_units,
        args.check,
        &build,
    )?;
    run_items_and_heroes(&package, &args, &build)
}

fn run_items_and_heroes(
    package: &install::MainPackage,
    args: &Args,
    build: &str,
) -> Result<(), String> {
    let source = install::read_from(package)?;
    let registry_path = registry_path();
    let mut registry =
        std::fs::read_to_string(&registry_path).map_err(|e| format!("{registry_path:?}: {e}"))?;
    if !args.add.is_empty() {
        if args.check {
            return Err("--check and --add exclude each other".into());
        }
        registry = registry::append(&registry, &args.add, source.items())?;
        std::fs::write(&registry_path, &registry).map_err(|e| format!("{registry_path:?}: {e}"))?;
    }
    let registered = registry::items(&registry)?;
    let table = rustfmt(&emit::table(&source, &registered)?)?;
    let hero_keys = hero_keys();
    let hero_source = install::read_heroes_from(package, &hero_keys)?;
    emit_heroes::check_zero_reads(&hero_source)?;
    let courier_modifiers = units::courier_move_speed_modifiers(package)?;
    let hero_tables = emit_heroes::tables(&hero_source, &courier_modifiers)?;
    let neutral = rustfmt(&neutral_crafting::table(
        &source,
        &install::read_neutral_items_from(package)?,
        &registered,
    )?)?;
    let ad = rustfmt(&ability_draft::table(&hero_source, &registry)?)?;
    let valve_heroes = rustfmt(&dem_tables::valve_heroes(package)?)?;
    let valve_items = rustfmt(&dem_tables::valve_items(package, &registry)?)?;
    let mut outputs = vec![
        (table_path(), table),
        (shared_talents_path(), rustfmt(&hero_tables.shared_talents)?),
        (hero_hulls_path(), rustfmt(&hero_tables.hero_hulls)?),
        (hero_activity_path(), rustfmt(&hero_tables.hero_activity)?),
        (
            repo().join("crates/dotaoss_data/src/neutral_item_data.rs"),
            neutral,
        ),
        (ability_draft::output_path(&repo()), ad),
        (
            repo().join("crates/dotaoss_dem_convert/src/valve_heroes.rs"),
            valve_heroes,
        ),
        (
            repo().join("crates/dotaoss_dem_convert/src/valve_items.rs"),
            valve_items,
        ),
    ];
    for (key, src) in hero_tables.heroes {
        outputs.push((hero_data_path(hero_dir(&key)), rustfmt(&src)?));
    }
    for (path, made) in outputs {
        check_or_write(&path, &made, args.check, build)?;
    }
    let manifest = coverage::manifest(&format!("{}{build}.", emit::BUILD_LINE), &POLICIES);
    check_or_write(&coverage_path(), &manifest, args.check, build)?;
    Ok(())
}

/// `source` as `cargo fmt` leaves it in this repository, so a formatting pass never changes the
/// committed table.
fn rustfmt(source: &str) -> Result<String, String> {
    import_common::rustfmt(&repo(), source)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("import_items: {why}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    /// Fails, naming both builds and the install, unless the install the checks read is the
    /// build the committed tables were read from ([`tables_build`](crate::tables_build)).
    fn assert_the_install_is_the_tables_build() {
        let game =
            crate::install::game_dir(crate::pinned_install().as_deref()).expect("an install");
        let build = crate::install::build(&game).expect("its build");
        let tables = crate::tables_build().expect("the tables' build");
        assert_eq!(
            build,
            tables,
            "the committed tables were read from {tables}; the install at {} is {build}",
            game.display()
        );
    }

    /// Every committed table names the same build as the item table ([`tables_build`](crate::tables_build)).
    #[test]
    fn every_committed_table_names_the_build_it_was_read_from() {
        let mut files: Vec<String> = [
            "crates/dotaoss_data/src/items.rs",
            "crates/dotaoss_data/src/heroes/shared_talents_data.rs",
            "crates/dotaoss_data/src/hero_hulls.rs",
            "crates/dotaoss_data/src/hero_activity.rs",
            "crates/dotaoss_data/src/creep_data.rs",
            "crates/dotaoss_data/src/roshan_data.rs",
            "crates/dotaoss_data/src/unit_data.rs",
            "crates/dotaoss_core/src/unit_data.rs",
            "crates/dotaoss_data/src/ability_draft_data.rs",
            "crates/dotaoss_dem_convert/src/valve_heroes.rs",
            "crates/dotaoss_dem_convert/src/valve_items.rs",
            "crates/dotaoss_data/src/map_data.rs",
            "crates/dotaoss_data/src/map/dota_map.rs",
            "crates/dotaoss_data/src/map/demo_map.rs",
            "tools/import_items/coverage.tsv",
            "tools/import_map/coverage.tsv",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        for &(_, dir) in crate::HEROES {
            files.push(format!("crates/dotaoss_data/src/heroes/{dir}/data.rs"));
        }
        for file in files {
            let text = std::fs::read_to_string(crate::repo().join(&file)).expect("a table");
            let named = text
                .lines()
                .find_map(|line| {
                    line.strip_prefix(crate::emit::BUILD_LINE)
                        .or_else(|| line.strip_prefix("// Read from "))
                })
                .expect("its build line");
            assert_eq!(
                named,
                format!("{}.", crate::tables_build().expect("the tables' build")),
                "{file}"
            );
        }
    }

    /// The values of DotaOSS's heroes' abilities an AoE bonus widens, as emitted in each hero's
    /// `heroes/<dir>/data.rs` (`aoe` before a value's numbers).
    fn dotaoss_aoe_values() -> std::collections::BTreeSet<(String, String)> {
        let mut out = std::collections::BTreeSet::new();
        for &(_, dir) in crate::HEROES {
            let source = std::fs::read_to_string(crate::hero_data_path(dir))
                .unwrap_or_else(|e| panic!("hero data for {dir}: {e}"));
            for row in crate::wiring::imported_table(&source).abilities {
                let widened = row.values.into_iter().filter(|value| value.aoe);
                out.extend(widened.map(|value| (row.key.clone(), value.key)));
            }
        }
        out
    }

    /// The hero values DotaOSS widens by an AoE bonus are those the install's scripts of its heroes
    /// mark `affected_by_aoe_increase` on imported values. Values defined only by retired
    /// facets are absent from the tables.
    #[test]
    #[ignore = "needs a Dota 2 install"]
    fn the_hero_values_an_aoe_bonus_widens_are_the_installs() {
        assert_the_install_is_the_tables_build();
        use heatel::keyvalues::Kv;
        let mut marked = std::collections::BTreeSet::new();
        for &(hero_key, _) in crate::HEROES {
            let short = hero_key
                .strip_prefix("npc_dota_hero_")
                .expect("hero prefix");
            let root = crate::install::hero_script(crate::pinned_install().as_deref(), short)
                .expect("the hero's script");
            let hero_block = root
                .get("DOTAHeroes")
                .and_then(|heroes| heroes.get(hero_key))
                .expect("the hero block");
            let talent_start = match hero_block.get("AbilityTalentStart") {
                Some(Kv::Text(start)) => start.trim().parse().expect("first talent slot"),
                None => crate::hero::DEFAULT_TALENT_START,
                Some(Kv::Block(_)) => panic!("AbilityTalentStart must be a number"),
            };
            let talent_slots = talent_start..talent_start + 8;
            let slotted: std::collections::BTreeSet<&str> = (1..=crate::hero::MAX_SLOT)
                .filter(|n| !talent_slots.contains(n))
                .filter_map(|n| match hero_block.get(&format!("Ability{n}")) {
                    Some(Kv::Text(t)) if !t.trim().is_empty() && t.trim() != "generic_hidden" => {
                        Some(t.trim())
                    }
                    _ => None,
                })
                .chain(crate::hero::unslotted_abilities(hero_key).iter().copied())
                .chain(crate::hero::data_only_abilities(hero_key).iter().copied())
                .collect();
            let abilities = hero_block
                .get("AbilityDefinitions")
                .and_then(Kv::block)
                .expect("its abilities");
            for (ability, def) in abilities {
                if !slotted.contains(ability.as_str()) {
                    continue;
                }
                let Some(values) = def.get("AbilityValues").and_then(Kv::block) else {
                    continue;
                };
                for (key, value) in values {
                    let has_facet = value.block().is_some_and(|entries| {
                        entries
                            .iter()
                            .any(|(k, _)| k.starts_with("special_bonus_facet_"))
                    });
                    let base_text = match value.get("value") {
                        Some(Kv::Text(base)) if !base.trim().is_empty() => Some(base.trim()),
                        _ => None,
                    };
                    let has_base = base_text.is_some();
                    let base_nonzero = base_text.is_some_and(|raw| {
                        let trimmed = raw.strip_prefix(['+', '=']).unwrap_or(raw);
                        trimmed
                            .split_whitespace()
                            .any(|tok| crate::ability::ability_milli(tok).is_ok_and(|m| m != 0))
                    });
                    let has_bonus = value.block().is_some_and(|entries| {
                        entries.iter().any(|(key, _)| {
                            key == "hero_levelup"
                                || (key.starts_with("special_bonus_")
                                    && !key.starts_with("special_bonus_facet_"))
                        })
                    });
                    let retired_facet_only = has_facet && !has_bonus && !base_nonzero;
                    if (has_base || has_bonus)
                        && !retired_facet_only
                        && matches!(value.get("affected_by_aoe_increase"), Some(Kv::Text(flag)) if flag.trim() == "1")
                    {
                        marked.insert((ability.clone(), key.clone()));
                    }
                }
            }
        }
        assert_eq!(marked, dotaoss_aoe_values());
    }

    /// The committed table is what the install on this machine gives, the build it names aside:
    /// a new client build that changes an item fails here until the table is regenerated, or
    /// the 7.41f number is kept by an override.
    #[test]
    #[ignore = "needs a Dota 2 install"]
    fn the_committed_table_is_what_the_install_gives() {
        assert_the_install_is_the_tables_build();
        let package =
            crate::install::MainPackage::open(crate::pinned_install().as_deref()).expect("vpk");
        let creeps = crate::rustfmt(&crate::creeps::table(&package).expect("lane creep scripts"))
            .expect("formatted creep data");
        let committed =
            std::fs::read_to_string(crate::repo().join("crates/dotaoss_data/src/creep_data.rs"))
                .expect("committed creep data");
        assert!(
            crate::emit::same_items(&committed, &creeps),
            "lane creep script data is stale"
        );
        let boss = crate::rustfmt(&crate::boss::table(&package).expect("boss scripts"))
            .expect("formatted scripts");
        let committed =
            std::fs::read_to_string(crate::repo().join("crates/dotaoss_data/src/roshan_data.rs"))
                .expect("committed boss data");
        assert!(
            crate::emit::same_items(&committed, &boss),
            "Roshan data is stale"
        );
        let units = crate::rustfmt(&crate::units::table(&package).expect("unit scripts"))
            .expect("formatted unit data");
        let committed =
            std::fs::read_to_string(crate::repo().join("crates/dotaoss_data/src/unit_data.rs"))
                .expect("committed unit data");
        assert!(
            crate::emit::same_items(&committed, &units),
            "dotaoss_data/src/unit_data.rs is stale"
        );
        let core_units = crate::rustfmt(&crate::units::core_table(&package.build))
            .expect("formatted core unit data");
        let committed =
            std::fs::read_to_string(crate::repo().join("crates/dotaoss_core/src/unit_data.rs"))
                .expect("committed core unit data");
        assert!(
            crate::emit::same_items(&committed, &core_units),
            "dotaoss_core/src/unit_data.rs is stale"
        );
        let source = crate::install::read_from(&package).expect("an install");
        let registry = std::fs::read_to_string(crate::registry_path()).expect("the registry");
        let items = crate::registry::items(&registry).expect("a well-formed registry");
        let table = crate::emit::table(&source, &items).expect("an importable install");
        let table = crate::rustfmt(&table).expect("rustfmt");
        let committed = std::fs::read_to_string(crate::table_path()).expect("the committed table");
        assert!(
            crate::emit::same_items(&committed, &table),
            "the committed table is stale: run import_items"
        );
        let valve_heroes =
            crate::rustfmt(&crate::dem_tables::valve_heroes(&package).expect("valve heroes"))
                .expect("formatted valve heroes");
        let committed = std::fs::read_to_string(
            crate::repo().join("crates/dotaoss_dem_convert/src/valve_heroes.rs"),
        )
        .expect("committed valve heroes");
        assert!(
            crate::emit::same_items(&committed, &valve_heroes),
            "valve_heroes.rs is stale"
        );
        let valve_items = crate::rustfmt(
            &crate::dem_tables::valve_items(&package, &registry).expect("valve items"),
        )
        .expect("formatted valve items");
        let committed = std::fs::read_to_string(
            crate::repo().join("crates/dotaoss_dem_convert/src/valve_items.rs"),
        )
        .expect("committed valve items");
        assert!(
            crate::emit::same_items(&committed, &valve_items),
            "valve_items.rs is stale"
        );
    }

    /// Exact-text drift tripwire for `dotaoss_core::engine_constants`: pins the build 7029
    /// `patchnotes_english.txt` rows backing the binary-only Roshan, wave schedule, and illusion
    /// potency constants without fragile prose parsing. Any future patch that alters these rows
    /// fails loudly here.
    #[test]
    #[ignore = "needs a Dota 2 install"]
    fn engine_constants_patch_notes_match_7029() {
        assert_the_install_is_the_tables_build();
        let package =
            crate::install::MainPackage::open(crate::pinned_install().as_deref()).expect("vpk");
        let notes = package
            .kv("resource/localization/patchnotes/patchnotes_english.txt")
            .expect("patchnotes_english.txt");
        let patch = notes.get("patch").expect("patch block");
        let pinned = [
            (
                "DOTA_Patch_7_42_General_Global_Mechanics_21",
                "Roshan gold per player decreased from 135 to 125",
            ),
            (
                "DOTA_Patch_7_42_General_Global_Mechanics_54",
                "Illusions have a default Item Potency of 20% and can now apply most item on hit effects",
            ),
            (
                "DOTA_Patch_7_42_General_Map_Objectives_12",
                "Base respawn timer now decreases by 1 minute every time Roshan is defeated, to a minimum of 5 minutes",
            ),
            (
                "DOTA_Patch_7_42_General_Map_Objectives_20",
                "Illusions created by Illusion Rune now have 40% Item Potency",
            ),
            (
                "DOTA_Patch_7_42_General_Lane_Creeps__Towers_and_Bases_2",
                "Number of melee creeps spawned no longer increases at 30:00",
            ),
            (
                "DOTA_Patch_7_42_General_Lane_Creeps__Towers_and_Bases_3",
                "Now makes Flagbearer creep spawn every wave after the 30:00 mark (instead of every other wave)",
            ),
            (
                "DOTA_Patch_7_42_General_Lane_Creeps__Towers_and_Bases_4",
                "Time at which 1 Ranged creep is added changed from 40:00 to 35:00",
            ),
            (
                "DOTA_Patch_7_42_General_Lane_Creeps__Towers_and_Bases_11",
                "0:00-29:59: Every 5 minutes, 1 siege creep spawns per wave",
            ),
            (
                "DOTA_Patch_7_42_General_Lane_Creeps__Towers_and_Bases_12",
                "30:00-59:59: Every 2.5 minutes, 1 siege creep spawns per wave",
            ),
            (
                "DOTA_Patch_7_42_General_Lane_Creeps__Towers_and_Bases_13",
                "60:00+: Every 2.5 minutes, 2 siege creeps spawn per wave",
            ),
        ];
        for (key, expected) in pinned {
            assert_eq!(
                patch.nonempty(key),
                Some(expected),
                "patchnotes_english.txt row {key} changed; re-verify dotaoss_core::engine_constants"
            );
        }
    }

    /// The committed hero tables are what the install on this machine gives, the build it names
    /// aside: a new client build that changes a hero fails here until the tables are regenerated.
    #[test]
    #[ignore = "needs a Dota 2 install"]
    fn the_committed_hero_table_is_what_the_install_gives() {
        assert_the_install_is_the_tables_build();
        let package =
            crate::install::MainPackage::open(crate::pinned_install().as_deref()).expect("vpk");
        let keys = crate::hero_keys();
        let source = crate::install::read_heroes_from(&package, &keys).expect("an install");
        let courier_modifiers =
            crate::units::courier_move_speed_modifiers(&package).expect("courier modifiers");
        let tables =
            crate::emit_heroes::tables(&source, &courier_modifiers).expect("importable heroes");
        let shared = crate::rustfmt(&tables.shared_talents).expect("rustfmt");
        let committed_shared = std::fs::read_to_string(crate::shared_talents_path())
            .expect("the committed shared talents table");
        assert!(
            crate::emit::same_items(&committed_shared, &shared),
            "the committed shared talents table is stale: run import_items"
        );
        let hulls = crate::rustfmt(&tables.hero_hulls).expect("rustfmt");
        let committed_hulls =
            std::fs::read_to_string(crate::hero_hulls_path()).expect("the committed hero hulls");
        assert!(
            crate::emit::same_items(&committed_hulls, &hulls),
            "the committed hero hulls table is stale: run import_items"
        );
        let activity = crate::rustfmt(&tables.hero_activity).expect("rustfmt");
        let committed_activity = std::fs::read_to_string(crate::hero_activity_path())
            .expect("the committed hero activity table");
        assert!(
            crate::emit::same_items(&committed_activity, &activity),
            "the committed hero activity table is stale: run import_items"
        );
        let registry = std::fs::read_to_string(crate::registry_path()).expect("the registry");
        let ad = crate::rustfmt(
            &crate::ability_draft::table(&source, &registry).expect("ability draft data"),
        )
        .expect("rustfmt");
        let committed_ad =
            std::fs::read_to_string(crate::ability_draft::output_path(&crate::repo()))
                .expect("the committed ability_draft_data.rs");
        assert!(
            crate::emit::same_items(&committed_ad, &ad),
            "the committed ability_draft_data.rs is stale: run import_items"
        );
        for (key, src) in tables.heroes {
            let formatted = crate::rustfmt(&src).expect("rustfmt");
            let path = crate::hero_data_path(crate::hero_dir(&key));
            let committed = std::fs::read_to_string(&path).expect("the committed hero table");
            assert!(
                crate::emit::same_items(&committed, &formatted),
                "{path:?} is stale: run import_items"
            );
        }
    }

    /// The install's secret-shop components, all sixteen of which this catalogue registers. Pin
    /// their intersection with our live ids, then compare both the importer and committed rows.
    #[test]
    #[ignore = "needs a Dota 2 install"]
    fn registered_secret_items_match_the_installs_secret_shop_keys() {
        assert_the_install_is_the_tables_build();
        use heatel::keyvalues::Kv;
        use std::collections::BTreeSet;
        let package =
            crate::install::MainPackage::open(crate::pinned_install().as_deref()).expect("vpk");
        let source = crate::install::read_from(&package).expect("an install");
        let registry = std::fs::read_to_string(crate::registry_path()).expect("registry");
        let entries = crate::registry::items(&registry).expect("registered ids");
        let expected = BTreeSet::from([
            "item_demon_edge",
            "item_eagle",
            "item_energy_booster",
            "item_hyperstone",
            "item_mystic_staff",
            "item_platemail",
            "item_point_booster",
            "item_reaver",
            "item_relic",
            "item_ring_of_health",
            "item_ring_of_tarrasque",
            "item_talisman_of_evasion",
            "item_tiara_of_selemene",
            "item_ultimate_orb",
            "item_vitality_booster",
            "item_void_stone",
        ]);
        let installed: BTreeSet<_> = entries
            .iter()
            .filter(|entry| !entry.retired)
            .filter(|entry| {
                matches!(source.items().get(&entry.key).and_then(|item| item.get("SecretShop")),
                Some(Kv::Text(value)) if value == "1")
            })
            .map(|entry| entry.key.as_str())
            .collect();
        assert_eq!(
            installed, expected,
            "7.41f secret set among our live catalogue ids"
        );
        let emitted = crate::emit::table(&source, &entries).expect("importable data");
        let committed = std::fs::read_to_string(crate::table_path()).expect("committed data");
        for table in [&emitted, &committed] {
            let flagged: BTreeSet<_> = table
                .split("ItemData = ItemData {")
                .skip(1)
                .filter(|row| row.lines().any(|line| line.trim() == "secret_shop: true,"))
                .map(|row| {
                    row.lines()
                        .find_map(|line| line.trim().strip_prefix("key: \""))
                        .and_then(|key| key.strip_suffix("\","))
                        .expect("row key")
                })
                .collect();
            assert_eq!(
                flagged, installed,
                "secret flags agree with the install's keys"
            );
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires the pinned Dota install"]
fn all_118_heroes_parse_and_emit_cleanly() {
    const ALL_118_HEROES: [&str; 118] = [
        "npc_dota_hero_pudge",
        "npc_dota_hero_nevermore",
        "npc_dota_hero_sven",
        "npc_dota_hero_lion",
        "npc_dota_hero_queenofpain",
        "npc_dota_hero_axe",
        "npc_dota_hero_witch_doctor",
        "npc_dota_hero_earthshaker",
        "npc_dota_hero_necrolyte",
        "npc_dota_hero_sniper",
        "npc_dota_hero_tidehunter",
        "npc_dota_hero_viper",
        "npc_dota_hero_death_prophet",
        "npc_dota_hero_riki",
        "npc_dota_hero_slark",
        "npc_dota_hero_gyrocopter",
        "npc_dota_hero_razor",
        "npc_dota_hero_crystal_maiden",
        "npc_dota_hero_skeleton_king",
        "npc_dota_hero_juggernaut",
        "npc_dota_hero_antimage",
        "npc_dota_hero_phantom_assassin",
        "npc_dota_hero_zuus",
        "npc_dota_hero_lich",
        "npc_dota_hero_skywrath_mage",
        "npc_dota_hero_luna",
        "npc_dota_hero_spirit_breaker",
        "npc_dota_hero_dazzle",
        "npc_dota_hero_shadow_shaman",
        "npc_dota_hero_mars",
        "npc_dota_hero_dragon_knight",
        "npc_dota_hero_undying",
        "npc_dota_hero_legion_commander",
        "npc_dota_hero_ursa",
        "npc_dota_hero_chaos_knight",
        "npc_dota_hero_ogre_magi",
        "npc_dota_hero_night_stalker",
        "npc_dota_hero_warlock",
        "npc_dota_hero_venomancer",
        "npc_dota_hero_bounty_hunter",
        "npc_dota_hero_abaddon",
        "npc_dota_hero_drow_ranger",
        "npc_dota_hero_lina",
        "npc_dota_hero_omniknight",
        "npc_dota_hero_vengefulspirit",
        "npc_dota_hero_jakiro",
        "npc_dota_hero_tusk",
        "npc_dota_hero_snapfire",
        "npc_dota_hero_dawnbreaker",
        "npc_dota_hero_primal_beast",
        "npc_dota_hero_dark_seer",
        "npc_dota_hero_huskar",
        "npc_dota_hero_medusa",
        "npc_dota_hero_centaur",
        "npc_dota_hero_bloodseeker",
        "npc_dota_hero_slardar",
        "npc_dota_hero_leshrac",
        "npc_dota_hero_bristleback",
        "npc_dota_hero_muerta",
        "npc_dota_hero_alchemist",
        "npc_dota_hero_windrunner",
        "npc_dota_hero_life_stealer",
        "npc_dota_hero_magnataur",
        "npc_dota_hero_nyx_assassin",
        "npc_dota_hero_ancient_apparition",
        "npc_dota_hero_disruptor",
        "npc_dota_hero_tiny",
        "npc_dota_hero_hoodwink",
        "npc_dota_hero_kunkka",
        "npc_dota_hero_sand_king",
        "npc_dota_hero_pugna",
        "npc_dota_hero_dark_willow",
        "npc_dota_hero_storm_spirit",
        "npc_dota_hero_doom_bringer",
        "npc_dota_hero_mirana",
        "npc_dota_hero_enigma",
        "npc_dota_hero_shredder",
        "npc_dota_hero_silencer",
        "npc_dota_hero_obsidian_destroyer",
        "npc_dota_hero_winter_wyvern",
        "npc_dota_hero_weaver",
        "npc_dota_hero_shadow_demon",
        "npc_dota_hero_faceless_void",
        "npc_dota_hero_furion",
        "npc_dota_hero_clinkz",
        "npc_dota_hero_rattletrap",
        "npc_dota_hero_bane",
        "npc_dota_hero_spectre",
        "npc_dota_hero_templar_assassin",
        "npc_dota_hero_puck",
        "npc_dota_hero_batrider",
        "npc_dota_hero_treant",
        "npc_dota_hero_enchantress",
        "npc_dota_hero_abyssal_underlord",
        "npc_dota_hero_ember_spirit",
        "npc_dota_hero_void_spirit",
        "npc_dota_hero_phoenix",
        "npc_dota_hero_pangolier",
        "npc_dota_hero_marci",
        "npc_dota_hero_grimstroke",
        "npc_dota_hero_monkey_king",
        "npc_dota_hero_troll_warlord",
        "npc_dota_hero_phantom_lancer",
        "npc_dota_hero_terrorblade",
        "npc_dota_hero_naga_siren",
        "npc_dota_hero_lycan",
        "npc_dota_hero_beastmaster",
        "npc_dota_hero_broodmother",
        "npc_dota_hero_techies",
        "npc_dota_hero_tinker",
        "npc_dota_hero_keeper_of_the_light",
        "npc_dota_hero_elder_titan",
        "npc_dota_hero_ringmaster",
        "npc_dota_hero_largo",
        "npc_dota_hero_oracle",
        "npc_dota_hero_wisp",
        "npc_dota_hero_earth_spirit",
        "npc_dota_hero_visage",
    ];
    let dota = pinned_install();
    let package = install::MainPackage::open(dota.as_deref()).expect("open vpk");
    let source = install::read_heroes_from(&package, &ALL_118_HEROES).expect("read_heroes 118");
    let tables = emit_heroes::tables(&source, &[]).expect("emit_heroes::tables 118");
    assert_eq!(tables.heroes.len(), 118);
    let formatted_shared = rustfmt(&tables.shared_talents).expect("rustfmt shared_talents 118");
    assert!(!formatted_shared.is_empty());

    let mut all_ability_keys = std::collections::BTreeSet::new();
    let mut shared_talent_keys = std::collections::BTreeSet::new();
    for row in wiring::imported_table(&formatted_shared).abilities {
        let ab_key = row.key;
        assert!(
            shared_talent_keys.insert(ab_key.clone()),
            "duplicate shared talent key {ab_key}"
        );
    }
    assert!(!shared_talent_keys.is_empty(), "no shared talent was read");
    for (key, src) in &tables.heroes {
        let formatted = rustfmt(src).unwrap_or_else(|e| panic!("rustfmt {key}: {e}"));
        if let Some((_, dir)) = HEROES.iter().find(|(k, _)| *k == key.as_str()) {
            let committed = std::fs::read_to_string(hero_data_path(dir)).expect("committed hero");
            assert_eq!(committed, formatted, "existing hero {key} changed!");
        }
        let rows = wiring::imported_table(&formatted).abilities;
        assert!(!rows.is_empty(), "no ability of {key} was read");
        for row in rows {
            let ab_key = row.key;
            assert!(
                !shared_talent_keys.contains(&ab_key),
                "ability key {ab_key} on {key} collides with shared talent"
            );
            assert!(
                all_ability_keys.insert(ab_key.clone()),
                "duplicate ability key {ab_key} on {key}"
            );
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires the pinned Dota install"]
fn the_generated_neutral_crafting_table_matches_its_sources() {
    let output = repo().join("crates/dotaoss_data/src/neutral_item_data.rs");
    let pinned = pinned_install();
    let package = install::MainPackage::open(pinned.as_deref()).expect("open vpk");
    let items = install::read_from(&package).expect("the item table");
    let script = install::read_neutral_items_from(&package).expect("the neutral crafting script");
    let registry = std::fs::read_to_string(registry_path()).expect("the registry");
    let registered = registry::items(&registry).expect("a well-formed registry");
    let expected =
        rustfmt(&neutral_crafting::table(&items, &script, &registered).unwrap()).unwrap();
    assert_eq!(
        std::fs::read_to_string(output).expect("the generated table"),
        expected
    );
}
