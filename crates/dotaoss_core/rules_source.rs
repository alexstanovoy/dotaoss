//! Build inputs and their canonical encoding, shared with the regression tests.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

#[path = "canonical_source.rs"]
mod canonical_source;
use canonical_source::{
    Hooks, MAX_FILES, MAX_TOTAL_BYTES, canonicalize_file, contained, frame, input_path,
    module_path, normalize_crlf, portable, read as read_input, warning,
};

#[path = "generated_include.rs"]
mod generated_include;
use generated_include::{generated_item_path, include_position, out_dir_include, path_is};

#[path = "hero_codegen.rs"]
mod hero_codegen;
#[path = "../dotaoss_proto/id_codegen.rs"]
mod id_codegen;
#[path = "neutral_codegen.rs"]
mod neutral_codegen;

const LABEL: &str = "rule";
const PROTO_DIR: &str = "crates/dotaoss_proto";
const PROTO_MODULE: &str = "crates/dotaoss_proto/src/lib.rs";
const WIRE_LAYOUT: &str = "crates/dotaoss_proto/registry/wire.txt";
const IDS_MODULE: &str = "crates/dotaoss_proto/src/ids.rs";
const HEROES_DIR: &str = "crates/dotaoss_core/src/heroes/";
const HEROES_MODULE: &str = "crates/dotaoss_core/src/heroes/mod.rs";
const NEUTRAL_ABILITIES: &str = "crates/dotaoss_core/src/ability_neutral.rs";
const NEUTRAL_UNITS: &str = "crates/dotaoss_core/src/unit_neutral.rs";

pub const SIM_ROOTS: [&str; 2] = ["crates/dotaoss_core/src/lib.rs", PROTO_MODULE];
const TRANSPORT_CODEC_FILES: &[&str] = &[
    "crates/dotaoss_wire/src/unpack.rs",
    "crates/dotaoss_wire/src/frame.rs",
    "crates/dotaoss_wire/src/server/deflate.rs",
];

pub struct Identity {
    pub build_id: [u8; 32],
    pub files: BTreeSet<String>,
    #[cfg(test)]
    pub modules: BTreeSet<String>,
    pub raw_sources: BTreeSet<String>,
    pub generated: BTreeMap<String, String>,
}

struct Input {
    path: PathBuf,
    rust: bool,
    module: bool,
}

pub fn identity(root: &Path) -> Result<Identity, String> {
    let mut pending: Vec<_> = SIM_ROOTS
        .iter()
        .chain(TRANSPORT_CODEC_FILES)
        .map(|path| Input {
            path: PathBuf::from(path),
            rust: true,
            module: true,
        })
        .collect();
    let mut inputs = BTreeMap::new();
    let mut files = BTreeSet::new();
    let mut generation = Generation::new(root);
    #[cfg(test)]
    let mut modules = BTreeSet::new();
    let mut total = 0;
    let wire_layout = normalize_crlf(&read(root, Path::new(WIRE_LAYOUT))?);
    total += wire_layout.len();
    if total > MAX_TOTAL_BYTES {
        return Err(format!("{WIRE_LAYOUT}: rule inputs exceed 64 MiB"));
    }
    files.insert(WIRE_LAYOUT.to_owned());
    while let Some(input) = pending.pop() {
        let name = portable(&input.path, LABEL)?;
        if inputs.contains_key(&(name.clone(), input.rust)) {
            continue;
        }
        if inputs.len() >= MAX_FILES {
            return Err("too many rule input files".into());
        }
        let bytes = read(root, &input.path)?;
        total += bytes.len();
        if total > MAX_TOTAL_BYTES {
            return Err(format!("{name}: rule inputs exceed 64 MiB"));
        }
        files.insert(name.clone());
        #[cfg(test)]
        if input.module {
            modules.insert(name.clone());
        }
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
            let mut hooks = RulesHooks {
                generation: Some(&mut generation),
            };
            let source = canonicalize_file(&name, &text, &mut hooks)?;
            for include in source.includes {
                if pending.len() >= MAX_FILES {
                    return Err(format!("{name}: too many rule dependencies"));
                }
                pending.push(Input {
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
                    return Err(format!("{name}: too many rule dependencies"));
                }
                pending.push(Input {
                    path: module_path(root, &module, LABEL)?,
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
    files.extend(generation.inputs);
    let mut hash = Sha256::new();
    let mut raw_sources = BTreeSet::new();
    frame(&mut hash, b"dotaoss-build/v1");
    frame(&mut hash, WIRE_LAYOUT.as_bytes());
    frame(&mut hash, b"wire-layout");
    frame(&mut hash, &wire_layout);
    let mut ordered: BTreeMap<(String, bool), (String, bool, Vec<u8>)> = BTreeMap::new();
    for ((name, rust), (raw, bytes)) in inputs {
        if rust && raw {
            raw_sources.insert(name.clone());
        }
        if bytes.is_empty() {
            continue;
        }
        let logical = hash_name(&name);
        if let Some((prev, _, _)) =
            ordered.insert((logical.clone(), rust), (name.clone(), raw, bytes))
        {
            return Err(format!(
                "duplicate rule identity key `{logical}` from `{prev}` and `{name}`"
            ));
        }
    }
    for ((logical, rust), (_name, raw, bytes)) in ordered {
        frame(&mut hash, logical.as_bytes());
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
    let build_id: [u8; 32] = hash.finalize().into();
    Ok(Identity {
        build_id,
        files,
        #[cfg(test)]
        modules,
        raw_sources,
        generated: generation.outputs,
    })
}

pub(super) fn read(root: &Path, relative: &Path) -> Result<Vec<u8>, String> {
    read_input(root, relative, LABEL)
}

#[cfg(test)]
pub fn validate_wire_view(root: &Path) -> Result<(), String> {
    use syn::visit_mut::{self, VisitMut};

    let name = "crates/dotaoss_proto/src/view.rs";
    let bytes = read(root, Path::new(name))?;
    let source = String::from_utf8(bytes).map_err(|error| format!("{name}: {error}"))?;
    let mut syntax = syn::parse_file(&source).map_err(|error| format!("{name}: {error}"))?;
    struct ViewFence(Option<String>);
    impl VisitMut for ViewFence {
        fn visit_item_mut(&mut self, item: &mut syn::Item) {
            if !canonical_source::test_only(canonical_source::item_attributes(item)) {
                visit_mut::visit_item_mut(self, item);
            }
        }
        fn visit_item_impl_mut(&mut self, item: &mut syn::ItemImpl) {
            let methods: &[&str] = match &*item.self_ty {
                syn::Type::Path(ty) if path_is(&ty.path, "SeenBy") => &["by"],
                syn::Type::Path(ty) if path_is(&ty.path, "PlayerView") => &["unreliable_gold"],
                syn::Type::Path(ty) if path_is(&ty.path, "WorldView") => &[
                    "game_tick",
                    "day_tick",
                    "unit",
                    "player",
                    "projectile",
                    "scan",
                ],
                _ => {
                    self.0 = Some("manual impl belongs in a simulation helper module".into());
                    return;
                }
            };
            if item.trait_.is_some()
                || item.items.iter().any(|item| {
                    !matches!(item, syn::ImplItem::Fn(function) if methods.contains(&function.sig.ident.to_string().as_str()))
                })
            {
                self.0 = Some(
                    "wire view impl may contain only its existing client-read helpers".into(),
                );
            }
            visit_mut::visit_item_impl_mut(self, item);
        }
    }
    let mut fence = ViewFence(None);
    fence.visit_file_mut(&mut syntax);
    fence
        .0
        .map_or(Ok(()), |error| Err(format!("{name}: {error}")))
}

#[cfg(test)]
pub fn canonical(name: &str, source: &str) -> Result<(String, Vec<String>), String> {
    let mut hooks = RulesHooks { generation: None };
    let source = canonicalize_file(name, source, &mut hooks)?;
    Ok((
        source.text,
        source
            .includes
            .into_iter()
            .map(|include| include.path)
            .collect(),
    ))
}

/// Canonical logical path used when framing `BUILD_ID`.
pub(crate) fn hash_name(name: &str) -> String {
    name.to_owned()
}

struct RulesHooks<'a, 'b> {
    generation: Option<&'a mut Generation<'b>>,
}

impl Hooks for RulesHooks<'_, '_> {
    fn label(&self) -> &'static str {
        LABEL
    }

    fn expand(&mut self, name: &str, file: &mut syn::File) -> Result<(), String> {
        if let Some(generation) = self.generation.as_deref_mut() {
            generation.expand(name, file)?;
        }
        Ok(())
    }

    fn keep_item(
        &mut self,
        name: &str,
        is_root_module: bool,
        item: &syn::Item,
    ) -> Result<bool, String> {
        let module = match item {
            syn::Item::Mod(module) => Some(module.ident.to_string()),
            syn::Item::Use(item) => canonical_source::use_root(&item.tree),
            _ => None,
        };
        if is_root_module
            && name == "crates/dotaoss_core/src/lib.rs"
            && let Some(module_name) = &module
            && ["fingerprint", "tactics", "text"].contains(&module_name.as_str())
        {
            return Ok(false);
        }
        Ok(true)
    }

    fn adjust_mod(&mut self, name: &str, is_root_module: bool, item: &mut syn::ItemMod) {
        // The public Roshan tables are the same rule input as the private module.
        if is_root_module
            && name == "crates/dotaoss_core/src/lib.rs"
            && item.ident == "roshan_data"
            && item.content.is_none()
        {
            item.vis = syn::Visibility::Inherited;
        }
    }

    fn is_generated_include(&self, name: &str, item: &syn::Macro) -> bool {
        name == "crates/dotaoss_core/src/fingerprint.rs"
            && out_dir_include(item).is_some_and(|path| path == "/build_id.rs")
    }

    fn is_declaration_macro(&self, name: &str, path: &syn::Path) -> bool {
        name == "crates/dotaoss_proto/src/match_rule.rs" && path_is(path, "kind_set")
    }
}

// Hash the same declarations rustc receives, in their original module positions.
struct Generation<'a> {
    root: &'a Path,
    ids: Option<id_codegen::Ids>,
    inputs: BTreeSet<String>,
    outputs: BTreeMap<String, String>,
}

impl<'a> Generation<'a> {
    fn new(root: &'a Path) -> Self {
        Self {
            root,
            ids: None,
            inputs: BTreeSet::new(),
            outputs: BTreeMap::new(),
        }
    }

    fn input(&mut self, path: String) -> Result<String, String> {
        let bytes = read(self.root, Path::new(&path))?;
        let text = String::from_utf8(bytes).map_err(|error| format!("{path}: {error}"))?;
        self.inputs.insert(path);
        Ok(text)
    }

    fn ids(&mut self) -> Result<&id_codegen::Ids, String> {
        if self.ids.is_none() {
            let registry = self.input(format!("{PROTO_DIR}/{}", id_codegen::REGISTRY))?;
            let names = self.input(format!("{PROTO_DIR}/{}", id_codegen::RUST_NAMES))?;
            self.ids = Some(id_codegen::parse(&registry, &names)?);
            self.inputs.insert(format!("{PROTO_DIR}/id_codegen.rs"));
        }
        Ok(self.ids.as_ref().expect("initialized IDs"))
    }

    fn expand_ids(&mut self, file: &mut syn::File) -> Result<(), String> {
        for item in &mut file.items {
            let Some(path) = generated_item_path(item) else {
                continue;
            };
            let Some(index) = id_codegen::TYPES
                .iter()
                .position(|ty| path == format!("/{ty}.rs"))
            else {
                continue;
            };
            let ids = self.ids()?;
            let declarations = id_codegen::declarations(id_codegen::TYPES[index], &ids[index]);
            *item = syn::parse_str(&declarations)
                .map_err(|error| format!("{IDS_MODULE}: generated declarations: {error}"))?;
        }
        Ok(())
    }

    fn expand(&mut self, name: &str, file: &mut syn::File) -> Result<(), String> {
        if name == IDS_MODULE {
            return self.expand_ids(file);
        }
        if name == NEUTRAL_ABILITIES {
            let output = "neutral_ability_kind.rs";
            if let Some(at) = include_position(file, output) {
                let rows = neutral_codegen::ability_ids(file)
                    .map_err(|error| format!("{name}: {error}"))?;
                self.inline_item(file, at, output, neutral_codegen::ability_kind(&rows));
            }
            return Ok(());
        }
        if name == NEUTRAL_UNITS {
            return self
                .expand_neutral_units(file)
                .map_err(|error| format!("{name}: {error}"));
        }
        if name == HEROES_MODULE {
            return self.expand_heroes(file);
        }
        if let Some(module) = name
            .strip_prefix(HEROES_DIR)
            .and_then(|path| path.strip_suffix("/kit.rs"))
            && !module.contains('/')
        {
            hero_codegen::expand_legacy_body(file).map_err(|error| format!("{name}: {error}"))?;
        }
        if let Some(module) = name
            .strip_prefix(HEROES_DIR)
            .and_then(|path| path.strip_suffix("/mod.rs"))
            && !module.contains('/')
        {
            self.expand_rows(file, "data", format!("{HEROES_DIR}{module}/data.rs"))?;
            let output = format!("hero_{module}.rs");
            let Some(at) = include_position(file, &output) else {
                return Ok(());
            };
            let definition = format!("{HEROES_DIR}{module}/definition.rs");
            let template = self.input(definition.clone())?;
            let data = self.input(format!("{HEROES_DIR}{module}/data.rs"))?;
            let expanded = hero_codegen::expand(&template, &data, self.ids()?)
                .map_err(|error| format!("{definition}: {error}"))?;
            self.inline(file, at, &output, expanded);
        }
        Ok(())
    }

    /// Expands the imported table `path` in the inline module `module` that includes it. A table
    /// that stands there and is not included so is an error: it would be neither built nor hashed.
    fn expand_rows(
        &mut self,
        file: &mut syn::File,
        module: &str,
        path: String,
    ) -> Result<(), String> {
        let output = format!(
            "{}.rs",
            path.trim_start_matches(HEROES_DIR)
                .trim_end_matches(".rs")
                .replace('/', "_")
        );
        let included = file.items.iter_mut().find_map(|item| match item {
            syn::Item::Mod(item) if item.ident == module => match &mut item.content {
                Some((_, items)) => matches!(items.as_slice(), [item] if
                    generated_item_path(item).as_deref() == Some(&format!("/{output}")))
                .then_some(items),
                None => None,
            },
            _ => None,
        });
        let Some(items) = included else {
            return match input_path(self.root, Path::new(&path), LABEL)? {
                Some(_) => Err(format!(
                    "{path}: expected `mod {module} {{ include!(concat!(env!(\"OUT_DIR\"), \"/{output}\")); }}` beside it"
                )),
                None => Ok(()),
            };
        };
        let text = self.input(path.clone())?;
        let expanded = hero_codegen::rows::Table::read(&text)
            .and_then(|table| table.expand())
            .map_err(|error| format!("{path}: {error}"))?;
        self.write_output(&output, &expanded);
        *items = expanded.items;
        Ok(())
    }

    fn expand_heroes(&mut self, file: &mut syn::File) -> Result<(), String> {
        let shared = "shared_talents_data";
        self.expand_rows(file, shared, format!("{HEROES_DIR}{shared}.rs"))?;
        let body_macro = "hero_body_macro.rs";
        if let Some(at) = include_position(file, body_macro) {
            let item = hero_codegen::legacy_body_macro();
            let generated = syn::File {
                shebang: None,
                attrs: Vec::new(),
                items: vec![item],
            };
            self.write_output(body_macro, &generated);
            file.items.remove(at);
        }
        let output = "registered_heroes.rs";
        if let Some(at) = include_position(file, output) {
            let item = hero_codegen::registered_heroes(&self.ids()?[0]);
            let generated = syn::File {
                shebang: None,
                attrs: Vec::new(),
                items: vec![item],
            };
            self.inline(file, at, output, generated);
        }
        Ok(())
    }

    fn expand_neutral_units(&mut self, file: &mut syn::File) -> Result<(), String> {
        let kind_file = "neutral_unit_kind.rs";
        let slots_file = "neutral_unit_slots.rs";
        if let (Some(kind_at), Some(slots_at)) = (
            include_position(file, kind_file),
            include_position(file, slots_file),
        ) {
            let registry = self.input(format!("{PROTO_DIR}/{}", id_codegen::REGISTRY))?;
            let data = self.input("crates/dotaoss_core/src/neutral_data.rs".into())?;
            let abilities = self.input(NEUTRAL_ABILITIES.into())?;
            let abilities = syn::parse_file(&abilities).map_err(|error| error.to_string())?;
            let abilities = neutral_codegen::ability_ids(&abilities)?;
            let (enum_item, slots) = neutral_codegen::unit_kinds(&registry, &data, &abilities)?;
            self.inline_item(file, kind_at, kind_file, enum_item);
            self.inline_item(file, slots_at, slots_file, slots);
        }
        Ok(())
    }

    fn inline_item(&mut self, file: &mut syn::File, at: usize, output: &str, item: syn::Item) {
        let generated = syn::File {
            shebang: None,
            attrs: Vec::new(),
            items: vec![item],
        };
        self.inline(file, at, output, generated);
    }

    fn inline(&mut self, file: &mut syn::File, at: usize, output: &str, generated: syn::File) {
        self.write_output(output, &generated);
        file.items.splice(at..=at, generated.items);
    }

    fn write_output(&mut self, output: &str, generated: &syn::File) {
        let source = format!(
            "// Generated by dotaoss_core's build script.\n{}",
            prettyplease::unparse(generated)
        );
        self.outputs.insert(output.to_owned(), source);
    }
}
