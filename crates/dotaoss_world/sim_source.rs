//! Simulation source discovery and canonical hashing for `dotaoss_world::SIM_ID`.
//!
//! Walks normal Cargo workspace dependencies using the real `toml` parser starting from
//! this crate's manifest (covering both monolithic `dotaoss_world` and split
//! `dotaoss_world` -> `dotaoss_sim` + `crates/kits/dotaoss_kit*`), fails closed on any
//! unresolved workspace dependency or unvisited `crates/kits/*` workspace member,
//! excludes lower wire/core rule crates already hashed by `dotaoss_core::BUILD_ID`,
//! and hashes the canonical AST of every reachable production module via the shared
//! canonicalizer in `crates/dotaoss_core/canonical_source.rs`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use sha2::{Digest, Sha256};

#[path = "../dotaoss_core/canonical_source.rs"]
mod canonical_source;
use canonical_source::{
    Hooks, MAX_FILES, MAX_TOTAL_BYTES, canonicalize_file, contained, frame, input_path,
    module_path, normalize_crlf, path_is, portable, read as read_input, use_root, warning,
};

const LABEL: &str = "simulation";

/// Lower rule/wire crates excluded from `SIM_SOURCES_ID`: wire/core rules enter
/// `SIM_ID` via `dotaoss_core::BUILD_ID`. `dotaoss_derive` is intentionally included
/// because its `#[kit]` proc-macro generates hero kit dispatch code.
const EXCLUDED_LOWER_CRATES: &[&str] = &[
    "dotaoss_proto",
    "dotaoss_data",
    "dotaoss_core",
    "dotaoss_wire",
];

/// Root modules of the simulation engine crate that define deterministic match/simulation rules.
const SIM_RULE_MODULES: &[&str] = &["draft", "engine", "game", "pause", "session"];
/// Root modules of the simulation engine crate that are host/lobby/tool plumbing.
const SIM_PLUMBING_MODULES: &[&str] = &["bench_support", "chat", "lobby", "local", "profile"];

pub struct SimIdentity {
    pub sim_sources_id: [u8; 32],
    pub watched_files: BTreeSet<String>,
    pub raw_sources: BTreeSet<String>,
    #[cfg(test)]
    pub crates: BTreeSet<String>,
}

struct Input {
    crate_root: String,
    engine_crate: bool,
    path: PathBuf,
    rust: bool,
    module: bool,
}

#[derive(Debug)]
struct WorkspaceDep {
    package: Option<String>,
    path: Option<String>,
}

#[derive(Debug)]
struct WorkspaceManifest {
    dependencies: BTreeMap<String, WorkspaceDep>,
    members: Vec<String>,
    exclude: Vec<String>,
}

#[derive(Debug)]
struct DepSpec {
    key: String,
    package: Option<String>,
    path: Option<String>,
    workspace: bool,
}

/// Computes `SHA-256("dotaoss-sim/v1" || build_id || sim_sources_id)`.
pub fn combine_sim_id(build_id: [u8; 32], sim_sources_id: [u8; 32]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(b"dotaoss-sim/v1");
    hash.update(build_id);
    hash.update(sim_sources_id);
    hash.finalize().into()
}

/// Decodes a 64-character hex digest into 32 bytes.
pub fn decode_hex_32(hex: &str, name: &str) -> Result<[u8; 32], String> {
    let bytes = hex.as_bytes();
    if bytes.len() != 64 {
        return Err(format!(
            "{name}: expected 64 hex chars, got {}",
            bytes.len()
        ));
    }
    let nibble = |b: u8| match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(format!("{name}: invalid hex byte {b:#04x}")),
    };
    let mut out = [0u8; 32];
    for i in 0..32 {
        out[i] = (nibble(bytes[i * 2])? << 4) | nibble(bytes[i * 2 + 1])?;
    }
    Ok(out)
}

/// Locate the workspace root containing `[workspace]` starting from `manifest_dir`.
pub fn workspace_root(manifest_dir: &Path) -> Result<PathBuf, String> {
    let mut cur = manifest_dir
        .canonicalize()
        .map_err(|error| format!("{}: {error}", manifest_dir.display()))?;
    loop {
        let candidate = cur.join("Cargo.toml");
        if candidate.is_file()
            && let Ok(text) = std::fs::read_to_string(&candidate)
            && has_workspace_table(&text)
        {
            return Ok(cur);
        }
        if !cur.pop() {
            return Err(format!(
                "{}: could not find enclosing workspace Cargo.toml",
                manifest_dir.display()
            ));
        }
    }
}

fn has_workspace_table(manifest: &str) -> bool {
    manifest
        .parse::<toml::Table>()
        .is_ok_and(|table| table.contains_key("workspace"))
}

/// Discover all normal workspace dependency crates reachable from `manifest_dir` (excluding
/// lower rule crates covered by `dotaoss_core::BUILD_ID`) and hash their canonical rule sources.
pub fn identity(workspace: &Path, manifest_dir: &Path) -> Result<SimIdentity, String> {
    let root = workspace
        .canonicalize()
        .map_err(|error| format!("{}: {error}", workspace.display()))?;
    let start_abs = manifest_dir
        .canonicalize()
        .map_err(|error| format!("{}: {error}", manifest_dir.display()))?;
    let start_rel = start_abs
        .strip_prefix(&root)
        .map_err(|_| {
            format!(
                "{}: manifest directory lies outside workspace {}",
                start_abs.display(),
                root.display()
            )
        })?
        .to_path_buf();
    let start_key = portable(&start_rel, LABEL)?;

    let mut watched_files = BTreeSet::new();
    let root_manifest_text = read_utf8(&root, Path::new("Cargo.toml"))?;
    watched_files.insert("Cargo.toml".to_owned());
    let ws = parse_workspace_manifest(&root_manifest_text)?;

    let mut visited_crates: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut crate_queue: Vec<PathBuf> = vec![start_rel];
    while let Some(crate_dir) = crate_queue.pop() {
        let crate_key = portable(&crate_dir, LABEL)?;
        if visited_crates.contains_key(&crate_key) {
            continue;
        }
        let manifest_rel = crate_dir.join("Cargo.toml");
        let manifest_key = portable(&manifest_rel, LABEL)?;
        let manifest_text = read_utf8(&root, &manifest_rel)?;
        let parsed = parse_crate_manifest(&manifest_text, &manifest_key)?;
        if let Some(pkg_name) = parsed.package_name.as_deref()
            && EXCLUDED_LOWER_CRATES.contains(&pkg_name)
        {
            continue;
        }
        watched_files.insert(manifest_key.clone());
        let lib_rel = parsed
            .lib_path
            .map(|rel| crate_dir.join(rel))
            .unwrap_or_else(|| crate_dir.join("src/lib.rs"));
        visited_crates.insert(crate_key.clone(), lib_rel);

        for dep in parsed.deps {
            if dep.workspace {
                let ws_dep = resolve_workspace_dep(&ws, &dep, &manifest_key)?;
                let eff_pkg = dep
                    .package
                    .as_deref()
                    .or(ws_dep.package.as_deref())
                    .unwrap_or(&dep.key);
                if EXCLUDED_LOWER_CRATES.contains(&eff_pkg) {
                    continue;
                }
                if let Some(ws_path) = ws_dep.path.as_deref()
                    && let Some(target_dir) =
                        resolve_in_workspace(&root, Path::new(""), ws_path, &manifest_key)?
                {
                    crate_queue.push(target_dir);
                }
            } else if let Some(rel) = dep.path.as_deref() {
                let eff_pkg = dep.package.as_deref().unwrap_or(&dep.key);
                if EXCLUDED_LOWER_CRATES.contains(&eff_pkg) {
                    continue;
                }
                if let Some(target_dir) =
                    resolve_in_workspace(&root, &crate_dir, rel, &manifest_key)?
                {
                    crate_queue.push(target_dir);
                }
            }
        }
    }

    // Fail closed if any `crates/kits/*` workspace member was not visited from `manifest_dir`.
    if input_path(&root, Path::new("crates/kits"), LABEL)?.is_some_and(|p| p.is_dir()) {
        watched_files.insert("crates/kits".to_owned());
    }
    for kit_member in workspace_kit_members(&root, &ws)? {
        if !visited_crates.contains_key(&kit_member) {
            return Err(format!(
                "workspace kit member `{kit_member}` is not reachable from `{start_key}` normal dependencies; SIM_ID would miss edits to it"
            ));
        }
    }

    let mut pending = Vec::new();
    for (crate_key, lib_rel) in &visited_crates {
        let engine_crate =
            input_path(&root, &Path::new(crate_key).join("src/game/mod.rs"), LABEL)?.is_some();
        pending.push(Input {
            crate_root: crate_key.clone(),
            engine_crate,
            path: lib_rel.clone(),
            rust: true,
            module: true,
        });
    }

    let mut inputs = BTreeMap::new();
    let mut total = 0usize;
    while let Some(input) = pending.pop() {
        let name = portable(&input.path, LABEL)?;
        if inputs.contains_key(&(name.clone(), input.rust)) {
            continue;
        }
        if inputs.len() >= MAX_FILES {
            return Err("too many simulation input files".into());
        }
        let bytes = read_input(&root, &input.path, LABEL)?;
        total += bytes.len();
        if total > MAX_TOTAL_BYTES {
            return Err(format!("{name}: simulation inputs exceed 64 MiB"));
        }
        watched_files.insert(name.clone());
        let (raw, contents) = if input.rust {
            let text = match String::from_utf8(normalize_crlf(&bytes)) {
                Ok(text) => text,
                Err(_) => {
                    warning(
                        &name,
                        "not UTF-8; hashing raw source so rustc can report the error",
                    );
                    inputs.insert((name, true), (true, normalize_crlf(&bytes)));
                    continue;
                }
            };
            let mut hooks = SimHooks {
                crate_root: &input.crate_root,
                engine_crate: input.engine_crate,
            };
            let source = canonicalize_file(&name, &text, &mut hooks)?;
            for include in source.includes {
                if pending.len() >= MAX_FILES {
                    return Err(format!("{name}: too many simulation dependencies"));
                }
                pending.push(Input {
                    crate_root: input.crate_root.clone(),
                    engine_crate: input.engine_crate,
                    path: contained(&input.path, &include.path, LABEL)?,
                    rust: include.rust,
                    module: false,
                });
            }
            if !input.module && !source.modules.is_empty() {
                return Err(format!(
                    "{name}: use normal modules rather than module declarations inside include!"
                ));
            }
            for module in source.modules {
                if pending.len() >= MAX_FILES {
                    return Err(format!("{name}: too many simulation dependencies"));
                }
                pending.push(Input {
                    crate_root: input.crate_root.clone(),
                    engine_crate: input.engine_crate,
                    path: module_path(&root, &module, LABEL)?,
                    rust: true,
                    module: true,
                });
            }
            (source.raw, source.text.into_bytes())
        } else {
            (false, bytes)
        };
        inputs.insert((name, input.rust), (raw, contents));
    }

    let mut hash = Sha256::new();
    let mut raw_sources = BTreeSet::new();
    frame(&mut hash, b"dotaoss-sim-sources/v1");
    for ((name, rust), (raw, bytes)) in inputs {
        if rust && raw {
            raw_sources.insert(name.clone());
        }
        if bytes.is_empty() {
            continue;
        }
        frame(&mut hash, name.as_bytes());
        frame(
            &mut hash,
            if !rust {
                b"data"
            } else if raw {
                b"rust-raw"
            } else {
                b"rust-ast"
            },
        );
        frame(&mut hash, &bytes);
    }

    let sim_sources_id: [u8; 32] = hash.finalize().into();
    Ok(SimIdentity {
        sim_sources_id,
        watched_files,
        raw_sources,
        #[cfg(test)]
        crates: visited_crates.into_keys().collect(),
    })
}

struct CrateManifest {
    package_name: Option<String>,
    lib_path: Option<String>,
    deps: Vec<DepSpec>,
}

fn parse_workspace_manifest(manifest: &str) -> Result<WorkspaceManifest, String> {
    let table = manifest
        .parse::<toml::Table>()
        .map_err(|error| format!("Cargo.toml: invalid TOML: {error}"))?;
    let Some(ws) = table.get("workspace").and_then(toml::Value::as_table) else {
        return Err("Cargo.toml: missing [workspace] table".into());
    };
    let mut dependencies = BTreeMap::new();
    if let Some(deps_val) = ws.get("dependencies") {
        let deps = deps_val
            .as_table()
            .ok_or_else(|| "Cargo.toml: [workspace.dependencies] must be a table".to_owned())?;
        for (key, val) in deps {
            let entry = match val {
                toml::Value::String(_) => WorkspaceDep {
                    package: None,
                    path: None,
                },
                toml::Value::Table(spec) => {
                    let package = optional_string(spec, "package", "Cargo.toml", key)?;
                    let path = optional_string(spec, "path", "Cargo.toml", key)?;
                    WorkspaceDep { package, path }
                }
                _ => {
                    return Err(format!(
                        "Cargo.toml: [workspace.dependencies.{key}] must be a version string or table"
                    ));
                }
            };
            dependencies.insert(key.clone(), entry);
        }
    }
    let members = string_array(ws.get("members"), "Cargo.toml", "workspace.members")?;
    let exclude = string_array(ws.get("exclude"), "Cargo.toml", "workspace.exclude")?;
    Ok(WorkspaceManifest {
        dependencies,
        members,
        exclude,
    })
}

fn parse_crate_manifest(manifest: &str, manifest_key: &str) -> Result<CrateManifest, String> {
    let table = manifest
        .parse::<toml::Table>()
        .map_err(|error| format!("{manifest_key}: invalid TOML: {error}"))?;
    let package_name = table
        .get("package")
        .and_then(toml::Value::as_table)
        .and_then(|pkg| pkg.get("name"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned);
    let lib_path = table
        .get("lib")
        .and_then(toml::Value::as_table)
        .and_then(|lib| lib.get("path"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned);

    let mut deps = Vec::new();
    if let Some(deps_val) = table.get("dependencies") {
        collect_dep_table(deps_val, manifest_key, "dependencies", &mut deps)?;
    }
    if let Some(target_val) = table.get("target") {
        let targets = target_val
            .as_table()
            .ok_or_else(|| format!("{manifest_key}: [target] must be a table"))?;
        for (cfg, cfg_val) in targets {
            let cfg_table = cfg_val
                .as_table()
                .ok_or_else(|| format!("{manifest_key}: [target.{cfg}] must be a table"))?;
            if let Some(tdeps) = cfg_table.get("dependencies") {
                collect_dep_table(
                    tdeps,
                    manifest_key,
                    &format!("target.{cfg}.dependencies"),
                    &mut deps,
                )?;
            }
        }
    }

    Ok(CrateManifest {
        package_name,
        lib_path,
        deps,
    })
}

fn collect_dep_table(
    val: &toml::Value,
    manifest_key: &str,
    section: &str,
    out: &mut Vec<DepSpec>,
) -> Result<(), String> {
    let table = val
        .as_table()
        .ok_or_else(|| format!("{manifest_key}: [{section}] must be a table"))?;
    for (key, spec_val) in table {
        match spec_val {
            toml::Value::String(_) => {}
            toml::Value::Table(spec) => {
                let workspace = match spec.get("workspace") {
                    None => false,
                    Some(toml::Value::Boolean(b)) => *b,
                    Some(_) => {
                        return Err(format!(
                            "{manifest_key}: [{section}.{key}].workspace must be a boolean"
                        ));
                    }
                };
                let package = optional_string(spec, "package", manifest_key, key)?;
                let path = optional_string(spec, "path", manifest_key, key)?;
                out.push(DepSpec {
                    key: key.clone(),
                    package,
                    path,
                    workspace,
                });
            }
            _ => {
                return Err(format!(
                    "{manifest_key}: [{section}.{key}] must be a version string or table"
                ));
            }
        }
    }
    Ok(())
}

fn resolve_workspace_dep<'a>(
    ws: &'a WorkspaceManifest,
    dep: &DepSpec,
    manifest_key: &str,
) -> Result<&'a WorkspaceDep, String> {
    if let Some(found) = ws.dependencies.get(&dep.key) {
        return Ok(found);
    }
    if let Some(pkg) = dep.package.as_deref() {
        if let Some(found) = ws.dependencies.get(pkg) {
            return Ok(found);
        }
        if let Some(found) = ws
            .dependencies
            .values()
            .find(|entry| entry.package.as_deref() == Some(pkg))
        {
            return Ok(found);
        }
    }
    Err(format!(
        "{manifest_key}: workspace dependency `{}` (package={:?}) does not resolve in root [workspace.dependencies]",
        dep.key, dep.package
    ))
}

fn optional_string(
    table: &toml::Table,
    field: &str,
    manifest_key: &str,
    dep_key: &str,
) -> Result<Option<String>, String> {
    match table.get(field) {
        None => Ok(None),
        Some(toml::Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!(
            "{manifest_key}: dependency `{dep_key}` field `{field}` must be a string"
        )),
    }
}

fn string_array(
    value: Option<&toml::Value>,
    manifest_key: &str,
    field: &str,
) -> Result<Vec<String>, String> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let arr = value
        .as_array()
        .ok_or_else(|| format!("{manifest_key}: `{field}` must be an array"))?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let s = item
            .as_str()
            .ok_or_else(|| format!("{manifest_key}: `{field}` entries must be strings"))?;
        out.push(s.to_owned());
    }
    Ok(out)
}

fn workspace_kit_members(root: &Path, ws: &WorkspaceManifest) -> Result<BTreeSet<String>, String> {
    let excluded: BTreeSet<String> = ws
        .exclude
        .iter()
        .map(|s| s.trim_end_matches('/').to_owned())
        .collect();
    let mut kits = BTreeSet::new();
    for pattern in &ws.members {
        let clean = pattern.trim_end_matches('/');
        if let Some(prefix) = clean.strip_suffix("/*") {
            let parent_rel = Path::new(prefix);
            let Some(parent_abs) = input_path(root, parent_rel, LABEL)? else {
                continue;
            };
            if !parent_abs.is_dir() {
                continue;
            }
            let entries = std::fs::read_dir(&parent_abs)
                .map_err(|error| format!("{}: {error}", parent_abs.display()))?;
            for entry in entries {
                let entry = entry.map_err(|error| format!("{}: {error}", parent_abs.display()))?;
                let rel = parent_rel.join(entry.file_name());
                let key = portable(&rel, LABEL)?;
                if excluded.contains(&key) {
                    continue;
                }
                if key.starts_with("crates/kits/")
                    && input_path(root, &rel.join("Cargo.toml"), LABEL)?.is_some()
                {
                    kits.insert(key);
                }
            }
        } else if clean.starts_with("crates/kits/") && !excluded.contains(clean) {
            let rel = Path::new(clean);
            if input_path(root, &rel.join("Cargo.toml"), LABEL)?.is_some() {
                kits.insert(portable(rel, LABEL)?);
            }
        }
    }
    Ok(kits)
}

fn resolve_in_workspace(
    workspace_root: &Path,
    base_dir: &Path,
    rel: &str,
    manifest_key: &str,
) -> Result<Option<PathBuf>, String> {
    if rel.contains('\\') {
        return Err(format!(
            "{manifest_key}: non-portable dependency path `{rel}`"
        ));
    }
    let mut combined = base_dir.to_path_buf();
    for part in Path::new(rel).components() {
        match part {
            Component::Normal(name) => combined.push(name),
            Component::CurDir => {}
            Component::ParentDir => {
                if !combined.pop() {
                    // Sibling repo outside workspace (e.g. `../heatel`): not part of sim sources.
                    return Ok(None);
                }
            }
            _ => {
                return Err(format!(
                    "{manifest_key}: unsupported dependency path `{rel}`"
                ));
            }
        }
    }
    let manifest = combined.join("Cargo.toml");
    if input_path(workspace_root, &manifest, LABEL)?.is_some() {
        Ok(Some(combined))
    } else {
        Err(format!(
            "{manifest_key}: workspace dependency path `{rel}` has no Cargo.toml at `{}`",
            manifest.display()
        ))
    }
}

fn read_utf8(root: &Path, relative: &Path) -> Result<String, String> {
    let name = portable(relative, LABEL)?;
    let bytes = read_input(root, relative, LABEL)?;
    String::from_utf8(normalize_crlf(&bytes)).map_err(|error| format!("{name}: {error}"))
}

struct SimHooks<'a> {
    crate_root: &'a str,
    engine_crate: bool,
}

impl SimHooks<'_> {
    fn crate_lib(&self) -> String {
        format!("{}/src/lib.rs", self.crate_root)
    }

    fn crate_src_prefix(&self) -> String {
        format!("{}/src/", self.crate_root)
    }
}

impl Hooks for SimHooks<'_> {
    fn label(&self) -> &'static str {
        LABEL
    }

    fn keep_item(
        &mut self,
        name: &str,
        is_root_module: bool,
        item: &syn::Item,
    ) -> Result<bool, String> {
        if !self.engine_crate {
            return Ok(true);
        }
        let module = match item {
            syn::Item::Mod(module) => Some(module.ident.to_string()),
            syn::Item::Use(item) => use_root(&item.tree),
            _ => None,
        };
        if is_root_module
            && name == self.crate_lib()
            && let Some(module_name) = &module
        {
            if SIM_PLUMBING_MODULES.contains(&module_name.as_str()) {
                return Ok(false);
            }
            if matches!(item, syn::Item::Mod(m) if m.content.is_none())
                && !SIM_RULE_MODULES.contains(&module_name.as_str())
            {
                return Err(format!(
                    "unclassified simulation root module `{module_name}`; add it to SIM_RULE_MODULES or SIM_PLUMBING_MODULES"
                ));
            }
        }
        Ok(true)
    }

    fn is_declaration_macro(&self, name: &str, path: &syn::Path) -> bool {
        let src_prefix = self.crate_src_prefix();
        self.engine_crate
            && name.strip_prefix(&src_prefix) == Some("game/world.rs")
            && path_is(path, "world_tables")
    }

    fn check_path(&mut self, name: &str, path: &syn::Path) -> Result<(), String> {
        let src_prefix = self.crate_src_prefix();
        let is_sim_module = self.engine_crate
            && name
                .strip_prefix(&src_prefix)
                .is_some_and(|rest| rest.starts_with("game/") || rest.starts_with("engine/"));
        if is_sim_module && path.segments.len() >= 2 && path.segments[0].ident == "crate" {
            let module = path.segments[1].ident.to_string();
            if !["game", "engine", "profile"].contains(&module.as_str()) {
                return Err(format!(
                    "simulation module reaches crate::{module}; keep decision helpers under game or engine"
                ));
            }
        }
        Ok(())
    }
}
