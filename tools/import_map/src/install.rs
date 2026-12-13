//! Opens the packages holding entities, navigation, collision and trigger volumes.

use std::io::Read;
use std::path::{Path, PathBuf};

use heatel::kv3::Value;
use heatel::physics::Physics;
use heatel::{Budget, DirSource, Resource, Vpk};
use heatel_dota::gridnav::GridNav;
use heatel_dota::world::active_entity_lumps;
pub use import_common::{DOTA_PATH_VARIABLE, build};
use sha2::{Digest, Sha256};

/// Most trigger models one map's volumes name.
const MAX_MODELS: usize = 256;

/// The map source can be selected independently of the other data tools.
pub const MAP_SOURCE_VARIABLE: &str = "DOTAOSS_MAP_SOURCE_PATH";

/// Where a map's package lies in an install.
#[derive(Clone, Copy)]
pub struct Package {
    /// The map's name: its package is `<folder>/maps/<name>.vpk`.
    pub name: &'static str,
    /// The folder of `game/` that holds its `maps/`: `dota`, or an addon's `dota_addons/<addon>`.
    pub folder: &'static str,
}

/// Dota's own map.
pub const DOTA: Package = Package {
    name: "dota",
    folder: "dota",
};

/// The hero demo's map, an addon the game ships.
pub const HERO_DEMO: Package = Package {
    name: "hero_demo_main",
    folder: "dota_addons/hero_demo",
};

/// One map package and its decoded data.
pub struct Map {
    /// The checksum of the map package.
    pub fingerprint: String,
    /// The client build of the install the package was read from ([`build`]).
    pub build: String,
    /// The map's name (`dota`): its package is `maps/<name>.vpk`.
    pub name: String,
    /// The entities the map spawns with: those of its own lump, then those of each layer it
    /// switches on at the start, in the order the lump names them.
    pub entities: Vec<Value>,
    /// The navigation grid.
    pub nav: GridNav,
    /// The collision of the map's world: its ground, cliffs and water.
    pub world: Physics,
    source: DirSource,
    package: Vpk,
}

/// The `dota 2 beta` folder `--dota` names, else the one [`DOTA_PATH_VARIABLE`] names.
pub fn install_folder(dota: Option<&Path>) -> Option<PathBuf> {
    dota.map(Path::to_path_buf)
        .or_else(|| std::env::var_os(MAP_SOURCE_VARIABLE).map(PathBuf::from))
        .or_else(|| std::env::var_os(DOTA_PATH_VARIABLE).map(PathBuf::from))
}

/// Resolves the package tree, preferring an explicitly named folder.
pub fn game_dir(dota: Option<&Path>) -> Result<PathBuf, String> {
    import_common::game_dir(install_folder(dota).as_deref(), false)
}

fn map_directory(game: &Path, package: Package) -> Result<PathBuf, String> {
    Ok(game
        .parent()
        .ok_or("the game folder has no parent")?
        .join(package.folder)
        .join("maps"))
}

pub fn fingerprint(game: &Path, package: Package) -> Result<String, String> {
    let path = map_directory(game, package)?.join(format!("{}.vpk", package.name));
    let mut file = std::fs::File::open(&path).map_err(|error| format!("{path:?}: {error}"))?;
    let metadata = file
        .metadata()
        .map_err(|error| format!("{path:?}: {error}"))?;
    if !metadata.is_file() || metadata.len() > 4 << 30 {
        return Err(format!(
            "{path:?}: expected a map package of at most four GiB"
        ));
    }
    let mut reader = (&mut file).take(metadata.len());
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 64 << 10];
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|error| format!("{path:?}: {error}"))?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
    }
    if reader.limit() != 0 {
        return Err(format!("{path:?}: the package size changed while reading"));
    }
    use std::fmt::Write as _;
    let mut checksum = String::with_capacity(64);
    for byte in hash.finalize().iter() {
        write!(checksum, "{byte:02x}").expect("writing to a string");
    }
    Ok(checksum)
}

impl Map {
    /// The map of `package` in the install under `dota` (a `dota 2 beta` folder), else the first
    /// Steam library's.
    pub fn open(dota: Option<&Path>, package: Package) -> Result<Map, String> {
        let name = package.name;
        let game = game_dir(dota)?;
        let fingerprint = fingerprint(&game, package)?;
        let build = build(&game)?;
        let source = DirSource::new(map_directory(&game, package)?);
        let package =
            Vpk::open(&source, &format!("{name}.vpk")).map_err(|e| format!("{name}.vpk: {e}"))?;
        let read = |path: &str| {
            package
                .read_file(&source, path)
                .map_err(|e| format!("{path}: {e}"))
        };
        let nav = GridNav::read(&read(&format!("maps/{name}.gnv"))?).map_err(|e| e.to_string())?;
        let physics = read(&format!("maps/{name}/world_physics.vmdl_c"))?;
        let world = Physics::read(
            &Resource::parse(&physics).map_err(|e| e.to_string())?,
            &mut Budget::default(),
        )
        .map_err(|e| format!("world physics: {e}"))?;
        let world_path = format!("maps/{name}/world.vwrld_c");
        let entities = active_entity_lumps(&source, &[&package], &world_path)
            .map_err(|e| format!("{world_path}: {e}"))?
            .into_iter()
            .flat_map(|lump| lump.entities)
            .collect();
        Ok(Map {
            fingerprint,
            build,
            name: name.to_owned(),
            entities,
            nav,
            world,
            source,
            package,
        })
    }

    /// The collision of a trigger's model (`maps/<map>/entities/<x>.vmdl`), which must be one of
    /// the map's own entity models.
    pub fn volume(&self, model: &str, read: &mut usize) -> Result<Physics, String> {
        *read += 1;
        if *read > MAX_MODELS {
            return Err("more volume models than any map has".into());
        }
        let valid = model.len() <= 256
            && model.starts_with(&format!("maps/{}/entities/", self.name))
            && model.ends_with(".vmdl")
            && model
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_/.-".contains(&c))
            && !model.split('/').any(|part| part == "..");
        if !valid {
            return Err(format!("{model:?}: not a volume model of the map"));
        }
        let bytes = self
            .package
            .read_file(&self.source, &format!("{model}_c"))
            .map_err(|e| format!("{model}: {e}"))?;
        let resource = Resource::parse(&bytes).map_err(|e| format!("{model}: {e}"))?;
        Physics::read(&resource, &mut Budget::default()).map_err(|e| format!("{model}: {e}"))
    }
}

/// An integer key, stored as a number or as its text.
pub fn int(entity: &Value, key: &str) -> Option<i64> {
    match entity.get(key)? {
        Value::String(text) => text.trim().parse().ok(),
        other => other.as_i64(),
    }
}
