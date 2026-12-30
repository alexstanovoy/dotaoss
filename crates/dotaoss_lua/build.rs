#![forbid(unsafe_code)]

#[cfg(feature = "aot")]
mod engine {
    pub use luagee_aot::host::{Limits, MathMode};
}

#[cfg(feature = "aot")]
#[path = "aot_host_spec.rs"]
mod spec;

#[cfg(feature = "aot")]
mod aot_build {
    use super::spec;
    use std::collections::{BTreeMap, BTreeSet};
    use std::fmt::Write as _;
    use std::fs;
    use std::path::{Path, PathBuf};

    use luagee_aot::compile::emit::Options;
    use luagee_aot::compile::hir::Hir;
    use luagee_aot::compile::{Entry, Given, Host, Resolver, Source, compile_hosted};
    use luagee_aot::host::{Limits, ModuleName, ModuleNameError};

    const MAX_PACK_ENTRIES: usize = 16_384;
    const BOTSINIT_LUA: &[u8] = include_bytes!("src/runtime/botsinit.lua");
    const DKJSON_LUA: &[u8] = include_bytes!("src/runtime/dkjson.lua");
    const ABILITY_INDEX_LUA: &[u8] = include_bytes!("src/runtime/ability_index.lua");

    struct PackWalkState {
        entries: usize,
        total_bytes: usize,
        sources: BTreeMap<String, Vec<u8>>,
    }

    pub fn run() {
        println!("cargo:rerun-if-env-changed=DOTAOSS_AOT_PACKS");
        println!("cargo:rerun-if-changed=aot_host_spec.rs");
        println!("cargo:rerun-if-changed=src/runtime/botsinit.lua");
        println!("cargo:rerun-if-changed=src/runtime/dkjson.lua");
        println!("cargo:rerun-if-changed=src/runtime/ability_index.lua");

        let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
        write_if_changed(&out_dir.join("fallback.rs"), &compile_fallback());

        let fixtures = [
            ("builtin_fixture", spec::BUILTIN_FIXTURE_SOURCES),
            (
                "stack_overflow_fixture",
                spec::STACK_OVERFLOW_FIXTURE_SOURCES,
            ),
            ("upvalue_limit_fixture", spec::UPVALUE_LIMIT_FIXTURE_SOURCES),
        ];
        let mut compiled_fixtures = Vec::with_capacity(fixtures.len());
        for (mod_name, entries) in fixtures {
            let (fp, code) = compile_fixture(mod_name, entries);
            let file_name = format!("{mod_name}.rs");
            write_if_changed(&out_dir.join(&file_name), &code);
            compiled_fixtures.push((mod_name, fp, file_name));
        }

        let mut compiled_packs = Vec::new();
        let mut seen_fingerprints = BTreeSet::new();
        if let Some(raw) = std::env::var_os("DOTAOSS_AOT_PACKS") {
            for entry in std::env::split_paths(&raw) {
                if entry.as_os_str().is_empty() {
                    continue;
                }
                let root = resolve_pack_root(&entry);
                let sources = read_pack_sources(&root);
                let fingerprint = spec::fingerprint_sources(
                    sources.iter().map(|(k, v)| (k.as_str(), v.as_slice())),
                );
                if !seen_fingerprints.insert(fingerprint) {
                    continue;
                }
                let index = compiled_packs.len();
                let rust_code = compile_pack(&root.display().to_string(), &sources);
                let file_name = format!("pack_{index}.rs");
                write_if_changed(&out_dir.join(&file_name), &rust_code);
                compiled_packs.push((index, fingerprint, file_name));
            }
        }

        let registry = render_registry(&out_dir, &compiled_packs, &compiled_fixtures);
        write_if_changed(&out_dir.join("aot_registry.rs"), &registry);
    }

    fn resolve_pack_root(dir: &Path) -> PathBuf {
        let meta = fs::metadata(dir).unwrap_or_else(|e| {
            panic!(
                "DOTAOSS_AOT_PACKS path {} is unreadable: {e}",
                dir.display()
            )
        });
        assert!(
            meta.is_dir(),
            "DOTAOSS_AOT_PACKS path {} is not a directory",
            dir.display()
        );
        let has_lua = fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("readdir {}: {e}", dir.display()))
            .filter_map(Result::ok)
            .any(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| !name.starts_with('.') && name.ends_with(".lua"))
            });
        let nested_bots = dir.join("bots");
        if !has_lua && nested_bots.is_dir() {
            println!("cargo:rerun-if-changed={}", dir.display());
            nested_bots
        } else {
            dir.to_path_buf()
        }
    }

    fn read_pack_sources(root: &Path) -> BTreeMap<String, Vec<u8>> {
        let mut state = PackWalkState {
            entries: 0,
            total_bytes: 0,
            sources: BTreeMap::new(),
        };
        walk_pack_dir(root, "", 0, &mut state);
        state.sources
    }

    fn walk_pack_dir(dir: &Path, prefix: &str, depth: usize, state: &mut PackWalkState) {
        assert!(
            depth <= ModuleName::MAX_COMPONENTS,
            "pack {} exceeded module depth limit at {prefix:?}",
            dir.display()
        );
        println!("cargo:rerun-if-changed={}", dir.display());
        let mut children: Vec<_> = fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("readdir {}: {e}", dir.display()))
            .collect::<Result<_, _>>()
            .unwrap_or_else(|e| panic!("dirent {}: {e}", dir.display()));
        children.sort_by_key(fs::DirEntry::file_name);
        for entry in children {
            state.entries += 1;
            assert!(
                state.entries <= MAX_PACK_ENTRIES,
                "pack {} exceeded entry limit ({MAX_PACK_ENTRIES})",
                dir.display()
            );
            let os_name = entry.file_name();
            let Some(name) = os_name.to_str() else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            let meta = fs::symlink_metadata(&path)
                .unwrap_or_else(|e| panic!("stat {}: {e}", path.display()));
            assert!(
                !meta.file_type().is_symlink(),
                "symbolic link forbidden in AOT bot pack: {}",
                path.display()
            );
            let relative = if prefix.is_empty() {
                name.to_owned()
            } else {
                format!("{prefix}/{name}")
            };
            if meta.is_dir() {
                walk_pack_dir(&path, &relative, depth + 1, state);
            } else if meta.is_file() {
                admit_pack_file(&path, &relative, meta.len(), state);
            }
        }
    }

    fn admit_pack_file(path: &Path, relative: &str, len: u64, state: &mut PackWalkState) {
        let Some(module) = relative.strip_suffix(".lua") else {
            return;
        };
        let limits = spec::SCRIPT_LIMITS;
        assert!(
            len <= limits.module_size as u64,
            "pack file {} ({len} bytes) exceeds module_size ({})",
            path.display(),
            limits.module_size
        );
        let parsed = match module.parse::<ModuleName>() {
            Ok(parsed) => parsed,
            Err(ModuleNameError::Device) => return,
            Err(e) => panic!(
                "invalid module name {relative:?} in {}: {e}",
                path.display()
            ),
        };
        assert!(
            state.sources.len() < limits.module_count as usize,
            "pack exceeded module_count limit ({}) at {}",
            limits.module_count,
            path.display()
        );
        println!("cargo:rerun-if-changed={}", path.display());
        let bytes = fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        state.total_bytes = state
            .total_bytes
            .checked_add(bytes.len())
            .filter(|&total| total <= limits.scripts_size)
            .unwrap_or_else(|| {
                panic!(
                    "pack exceeded scripts_size limit ({}) at {}",
                    limits.scripts_size,
                    path.display()
                )
            });
        state.sources.insert(format!("bots/{parsed}"), bytes);
    }

    fn dotaoss_host() -> Host {
        let mut gives: Vec<(String, Given)> = Vec::with_capacity(
            spec::CONSTANTS.len()
                + spec::WORKSHOP_CONSTANTS.len()
                + spec::HOST_FUNCTIONS.len()
                + 16,
        );
        gives.push((
            "GetScriptDirectory".to_owned(),
            Given::Text(b"bots".as_slice().into()),
        ));
        gives.push(("require".to_owned(), Given::Require));
        gives.push(("dofile".to_owned(), Given::DoFile));
        gives.push(("debug".to_owned(), Given::Nothing));
        gives.push(("utf8".to_owned(), Given::Nothing));
        gives.push((
            "string.gfind".to_owned(),
            Given::Library("string".to_owned(), "gmatch".to_owned()),
        ));
        gives.push((
            "math.mod".to_owned(),
            Given::Library("math".to_owned(), "fmod".to_owned()),
        ));
        gives.push((
            "package.path".to_owned(),
            Given::Constant(b"./?.lua".as_slice().into()),
        ));
        gives.push(("CDOTA_Bot_Script".to_owned(), Given::Anything));
        gives.push(("CDOTABaseAbility_BotScript".to_owned(), Given::Anything));
        for &(name, value) in spec::CONSTANTS.iter().chain(spec::WORKSHOP_CONSTANTS) {
            gives.push((name.to_owned(), Given::Number(value)));
        }
        for &name in spec::HOST_FUNCTIONS {
            gives.push((name.to_owned(), Given::Function));
        }
        Host {
            gives,
            takes: spec::HOST_TAKES.iter().map(|&s| s.to_owned()).collect(),
            gives_its_own: false,
            loads_more: true,
            changes_strings: false,
            limits: spec::SCRIPT_LIMITS,
        }
    }

    fn compile_fallback() -> String {
        let limits = spec::SCRIPT_LIMITS;
        let host = Host {
            loads_more: true,
            limits,
            ..Host::default()
        };
        let options = Options {
            fuel: true,
            trace: true,
            open: true,
            limits,
            ..Options::default()
        };
        let mut resolver = PackResolver::new(BTreeMap::new());
        compile_hosted(&host, None, &[], &mut resolver, &options)
            .unwrap_or_else(|e| panic!("fallback open-mode AOT compile failed: {e:#?}"))
            .text
    }

    fn compile_fixture(label: &str, fixture_sources: &[(&str, &[u8])]) -> ([u8; 32], String) {
        let mut sources = BTreeMap::new();
        for &(key, bytes) in fixture_sources {
            sources.insert(key.to_owned(), bytes.to_vec());
        }
        let fingerprint =
            spec::fingerprint_sources(sources.iter().map(|(k, v)| (k.as_str(), v.as_slice())));
        let code = compile_pack(label, &sources);
        (fingerprint, code)
    }

    fn is_parseable(name: &[u8], bytes: &[u8], limits: Limits) -> bool {
        let mut hir = Hir {
            limits,
            ..Hir::default()
        };
        hir.add_chunk(bytes, name).is_ok()
    }

    fn compile_pack(label: &str, sources: &BTreeMap<String, Vec<u8>>) -> String {
        let limits = spec::SCRIPT_LIMITS;
        let mut parseable = BTreeMap::new();
        let mut entries = Vec::new();
        for (key, bytes) in sources {
            let chunk_name = format!("@{key}").into_bytes();
            if !is_parseable(&chunk_name, bytes, limits) {
                continue;
            }
            parseable.insert(key.clone(), bytes.clone());
            if spec::is_script_entry(key) {
                entries.push(Entry {
                    source: Source {
                        name: chunk_name,
                        text: bytes.clone(),
                    },
                    own_globals: true,
                });
            }
        }
        entries.push(Entry {
            source: Source {
                name: b"@ability_index".to_vec(),
                text: ABILITY_INDEX_LUA.to_vec(),
            },
            own_globals: false,
        });
        let host = dotaoss_host();
        let mut varies: Vec<String> = parseable
            .keys()
            .filter(|key| !key.contains('.'))
            .map(|key| format!("package.preload.{key}"))
            .collect();
        for runtime_key in ["game/botsinit", "game/dkjson"] {
            varies.push(format!("package.preload.{runtime_key}"));
        }
        let options = Options {
            fuel: true,
            trace: true,
            open: true,
            limits,
            varies,
            ..Options::default()
        };
        let mut resolver = PackResolver::new(parseable);
        compile_hosted(&host, None, &entries, &mut resolver, &options)
            .unwrap_or_else(|e| panic!("AOT compile failed for pack {label}: {e:#?}"))
            .text
    }

    struct PackResolver {
        sources: BTreeMap<String, Vec<u8>>,
    }

    impl PackResolver {
        fn new(mut sources: BTreeMap<String, Vec<u8>>) -> Self {
            sources
                .entry("game/botsinit".to_owned())
                .or_insert_with(|| BOTSINIT_LUA.to_vec());
            sources
                .entry("game/dkjson".to_owned())
                .or_insert_with(|| DKJSON_LUA.to_vec());
            Self { sources }
        }

        fn canonical_key(raw: &str, dot_to_slash: bool) -> Option<String> {
            let trimmed = raw.strip_suffix(".lua").unwrap_or(raw);
            let name: ModuleName = trimmed.parse().ok()?;
            let mut normalized = name.to_string();
            if dot_to_slash && normalized.contains('.') {
                normalized = normalized
                    .replace('.', "/")
                    .parse::<ModuleName>()
                    .ok()?
                    .to_string();
            }
            Some(if let Some(rest) = normalized.strip_prefix("team/") {
                format!("bots/{rest}")
            } else if normalized.starts_with("bots/") || normalized.starts_with("game/") {
                normalized
            } else {
                format!("bots/{normalized}")
            })
        }

        fn normalize_stem(stem: &str, dot_to_slash: bool) -> String {
            let trimmed = stem.strip_suffix(".lua").unwrap_or(stem);
            let normalized = if dot_to_slash {
                trimmed.replace('.', "/")
            } else {
                trimmed.to_owned()
            };
            if let Some(rest) = normalized.strip_prefix("team/") {
                format!("bots/{rest}")
            } else if normalized.starts_with("bots/") || normalized.starts_with("game/") {
                normalized
            } else {
                format!("bots/{normalized}")
            }
        }

        fn lookup(&self, key: &str) -> Option<Source> {
            let text = self.sources.get(key)?;
            Some(Source {
                name: format!("@{key}").into_bytes(),
                text: text.clone(),
            })
        }
    }

    impl Resolver for PackResolver {
        fn module(&mut self, name: &str) -> Option<Source> {
            let key = Self::canonical_key(name, true)?;
            self.lookup(&key)
        }

        fn file(&mut self, path: &str) -> Option<Source> {
            Self::canonical_key(path, false)
                .and_then(|key| self.lookup(&key))
                .or_else(|| Self::canonical_key(path, true).and_then(|key| self.lookup(&key)))
        }

        fn modules(&mut self, stem: &str) -> Option<Vec<String>> {
            let prefix = Self::normalize_stem(stem, true);
            Some(
                self.sources
                    .keys()
                    .filter(|key| key.starts_with(&prefix))
                    .cloned()
                    .collect(),
            )
        }

        fn files(&mut self, stem: &str) -> Option<Vec<String>> {
            let prefix = Self::normalize_stem(stem, false);
            Some(
                self.sources
                    .keys()
                    .filter(|key| key.starts_with(&prefix))
                    .flat_map(|key| [key.clone(), format!("{key}.lua")])
                    .collect(),
            )
        }
    }

    fn render_registry(
        out_dir: &Path,
        packs: &[(usize, [u8; 32], String)],
        fixtures: &[(&str, [u8; 32], String)],
    ) -> String {
        let mut out = String::new();
        writeln!(
            out,
            "#[path = {:?}]\npub mod fallback;",
            out_dir.join("fallback.rs")
        )
        .expect("write");
        for (mod_name, _, file) in fixtures {
            writeln!(
                out,
                "#[cfg(test)]\n#[path = {:?}]\npub mod {mod_name};",
                out_dir.join(file)
            )
            .expect("write");
        }
        writeln!(
            out,
            "#[cfg(test)]\npub static TEST_FIXTURES: &[([u8; 32], &luagee_aot_rt::rt::Program)] = &["
        )
        .expect("write");
        for (mod_name, fp, _) in fixtures {
            writeln!(out, "    ({fp:?}, &{mod_name}::PROGRAM),").expect("write");
        }
        writeln!(out, "];").expect("write");
        for (idx, _, file) in packs {
            writeln!(out, "#[path = {:?}]\nmod pack_{idx};", out_dir.join(file)).expect("write");
        }
        writeln!(out, "pub const PACK_COUNT: usize = {};", packs.len()).expect("write");
        writeln!(
            out,
            "pub static PACKS: &[([u8; 32], &luagee_aot_rt::rt::Program)] = &["
        )
        .expect("write");
        for (idx, fp, _) in packs {
            writeln!(out, "    ({fp:?}, &pack_{idx}::PROGRAM),").expect("write");
        }
        writeln!(out, "];").expect("write");
        out
    }

    fn write_if_changed(path: &Path, content: &str) {
        if fs::read_to_string(path).ok().as_deref() == Some(content) {
            return;
        }
        fs::write(path, content).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
    }
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(feature = "aot")]
    aot_build::run();
}
