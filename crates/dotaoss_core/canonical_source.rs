//! Shared AST canonicalizer and bounded repository file reader for build/simulation identities.
//!
//! Used by both `crates/dotaoss_core/rules_source.rs` (`BUILD_ID`) and
//! `crates/dotaoss_world/sim_source.rs` (`SIM_ID`) via `#[path]`.

use std::io::Read;
use std::path::{Component, Path, PathBuf};

use proc_macro2::{Delimiter, Group, TokenStream, TokenTree};
use quote::ToTokens;
use sha2::{Digest, Sha256};
use syn::parse::Parser;
use syn::visit_mut::{self, VisitMut};

pub const MAX_FILES: usize = 4_096;
pub const MAX_DEPTH: usize = 32;
pub const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_TOTAL_BYTES: usize = 64 * 1024 * 1024;

pub struct Source {
    pub text: String,
    pub raw: bool,
    pub includes: Vec<Included>,
    pub modules: Vec<Module>,
}

pub struct Included {
    pub path: String,
    pub rust: bool,
}

pub struct Module {
    pub directory: PathBuf,
    pub name: String,
}

pub trait Hooks {
    fn label(&self) -> &'static str;

    fn expand(&mut self, _name: &str, _file: &mut syn::File) -> Result<(), String> {
        Ok(())
    }

    fn keep_item(
        &mut self,
        _name: &str,
        _is_root_module: bool,
        _item: &syn::Item,
    ) -> Result<bool, String> {
        Ok(true)
    }

    fn adjust_mod(&mut self, _name: &str, _is_root_module: bool, _item: &mut syn::ItemMod) {}

    fn is_generated_include(&self, _name: &str, _item: &syn::Macro) -> bool {
        false
    }

    fn is_declaration_macro(&self, _name: &str, _path: &syn::Path) -> bool {
        false
    }

    fn check_path(&mut self, _name: &str, _path: &syn::Path) -> Result<(), String> {
        Ok(())
    }
}

pub fn normalize_crlf(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'\r' && bytes.get(at + 1) == Some(&b'\n') {
            at += 1;
        }
        out.push(bytes[at]);
        at += 1;
    }
    out
}

pub fn warning(name: &str, message: &str) {
    println!(
        "cargo:warning={name}: {}",
        message.lines().collect::<Vec<_>>().join(" ")
    );
}

pub fn frame(hash: &mut Sha256, bytes: &[u8]) {
    hash.update((bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
}

pub fn input_path(root: &Path, relative: &Path, label: &str) -> Result<Option<PathBuf>, String> {
    let name = portable(relative, label)?;
    let mut path = root.to_path_buf();
    for part in relative.components() {
        let Component::Normal(part) = part else {
            return Err(format!("{name}: {label} input escapes the repository"));
        };
        path.push(part);
        match path.symlink_metadata() {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(format!("{name}: {label} inputs must not be symlinks"));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("{name}: {error}")),
        }
    }
    Ok(Some(path))
}

pub fn read(root: &Path, relative: &Path, label: &str) -> Result<Vec<u8>, String> {
    let name = portable(relative, label)?;
    let path = input_path(root, relative, label)?
        .ok_or_else(|| format!("{name}: {label} input not found"))?;
    let meta = path
        .symlink_metadata()
        .map_err(|error| format!("{name}: {error}"))?;
    if !meta.file_type().is_file() {
        return Err(format!("{name}: {label} input is not a regular file"));
    }
    let file = std::fs::File::open(path).map_err(|error| format!("{name}: {error}"))?;
    if !file
        .metadata()
        .map_err(|error| format!("{name}: {error}"))?
        .is_file()
    {
        return Err(format!("{name}: {label} input is not a regular file"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("{name}: {error}"))?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(format!("{name}: {label} input exceeds 8 MiB"));
    }
    Ok(bytes)
}

pub fn module_path(root: &Path, module: &Module, label: &str) -> Result<PathBuf, String> {
    if module.directory.components().count() > MAX_DEPTH {
        return Err(format!(
            "{}: module tree exceeds depth {MAX_DEPTH}",
            module.directory.display()
        ));
    }
    let direct = module.directory.join(format!("{}.rs", module.name));
    let nested = module.directory.join(&module.name).join("mod.rs");
    match (
        input_path(root, &direct, label)?,
        input_path(root, &nested, label)?,
    ) {
        (Some(_), None) => Ok(direct),
        (None, Some(_)) => Ok(nested),
        (None, None) => Err(format!(
            "{}: module source not found (or {})",
            portable(&direct, label)?,
            portable(&nested, label)?
        )),
        (Some(_), Some(_)) => Err(format!(
            "{}: ambiguous module source (also {})",
            portable(&direct, label)?,
            portable(&nested, label)?
        )),
    }
}

pub fn module_directory(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or_else(|| Path::new(""));
    match path.file_name().and_then(|name| name.to_str()) {
        Some("lib.rs" | "mod.rs" | "main.rs") => parent.to_path_buf(),
        _ => parent.join(path.file_stem().expect("a source filename")),
    }
}

pub fn portable(path: &Path, label: &str) -> Result<String, String> {
    path.components()
        .map(|part| match part {
            Component::Normal(name) => name
                .to_str()
                .filter(|name| !name.contains('\\') && !name.chars().any(char::is_control))
                .ok_or_else(|| {
                    format!("{label} input names must be portable UTF-8 without control characters")
                }),
            _ => Err(format!("{label} input escapes the repository")),
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|parts| parts.join("/"))
}

pub fn contained(source: &Path, include: &str, label: &str) -> Result<PathBuf, String> {
    if include.contains('\\') {
        return Err(format!(
            "{}: {label} includes must use portable relative paths",
            source.display()
        ));
    }
    let mut relative = source
        .parent()
        .ok_or_else(|| format!("{}: a source has a parent", source.display()))?
        .to_path_buf();
    for part in Path::new(include).components() {
        match part {
            Component::Normal(name) => relative.push(name),
            Component::CurDir => {}
            Component::ParentDir if relative.pop() => {}
            _ => {
                return Err(format!(
                    "{}: {label} include escapes the repository",
                    source.display()
                ));
            }
        }
    }
    Ok(relative)
}

pub fn canonicalize_file<H: Hooks>(
    name: &str,
    source: &str,
    hooks: &mut H,
) -> Result<Source, String> {
    let source = source.replace("\r\n", "\n");
    let mut file = match syn::parse_file(&source) {
        Ok(file) => file,
        Err(error) => {
            warning(
                name,
                &format!(
                    "cannot canonicalize ({error}); hashing tagged raw source so rustc can report the error"
                ),
            );
            return Ok(Source {
                text: source,
                raw: true,
                includes: Vec::new(),
                modules: Vec::new(),
            });
        }
    };
    if test_only(&file.attrs) {
        return Ok(Source {
            text: String::new(),
            raw: false,
            includes: Vec::new(),
            modules: Vec::new(),
        });
    }
    hooks.expand(name, &mut file)?;
    let root_dir = module_directory(Path::new(name));
    let mut normalize = Normalize {
        name,
        root_dir: root_dir.clone(),
        directory: root_dir,
        hooks,
        includes: Vec::new(),
        modules: Vec::new(),
        error: None,
    };
    normalize.visit_file_mut(&mut file);
    if let Some(error) = normalize.error {
        return Err(format!("{name}: {error}"));
    }
    let text = if file.items.is_empty() {
        String::new()
    } else {
        prettyplease::unparse(&file)
    };
    Ok(Source {
        text,
        raw: false,
        includes: normalize.includes,
        modules: normalize.modules,
    })
}

struct Normalize<'a, H: Hooks> {
    name: &'a str,
    root_dir: PathBuf,
    directory: PathBuf,
    hooks: &'a mut H,
    includes: Vec<Included>,
    modules: Vec<Module>,
    error: Option<String>,
}

impl<H: Hooks> Normalize<'_, H> {
    fn items(&mut self, items: &mut Vec<syn::Item>) {
        let is_root = self.directory == self.root_dir;
        items.retain(|item| {
            if test_only(item_attributes(item)) {
                return false;
            }
            match self.hooks.keep_item(self.name, is_root, item) {
                Ok(keep) => keep,
                Err(error) => {
                    if self.error.is_none() {
                        self.error = Some(error);
                    }
                    false
                }
            }
        });
        for item in items.iter_mut() {
            self.visit_item_mut(item);
        }
        items.retain(|item| {
            !empty_item(item)
                && !matches!(item, syn::Item::Const(item) if item.ident == "_" && !contains_items(&item.expr))
        });
        // rustfmt sorts consecutive imports, including the names within a use tree.
        let mut from = 0;
        while from < items.len() {
            if !matches!(items[from], syn::Item::Use(_)) {
                from += 1;
                continue;
            }
            let end = from
                + items[from..]
                    .iter()
                    .take_while(|item| matches!(item, syn::Item::Use(_)))
                    .count();
            items[from..end].sort_by_cached_key(|item| item.to_token_stream().to_string());
            from = end;
        }
    }
}

impl<H: Hooks> VisitMut for Normalize<'_, H> {
    fn visit_attributes_mut(&mut self, attributes: &mut Vec<syn::Attribute>) {
        attributes.retain(|attribute| {
            !attribute.path().is_ident("doc")
                && !lint_attribute(attribute)
                && !inactive_attribute(attribute)
        });
        for attribute in attributes {
            self.visit_attribute_mut(attribute);
        }
    }

    fn visit_file_mut(&mut self, file: &mut syn::File) {
        self.visit_attributes_mut(&mut file.attrs);
        self.items(&mut file.items);
    }

    fn visit_item_mod_mut(&mut self, item: &mut syn::ItemMod) {
        self.visit_attributes_mut(&mut item.attrs);
        let is_root = self.directory == self.root_dir;
        self.hooks.adjust_mod(self.name, is_root, item);
        if item.attrs.iter().any(path_attribute) {
            self.error = Some("production #[path] modules are not supported".into());
            return;
        }
        if let Some((_, items)) = &mut item.content {
            let directory = self.directory.join(module_name(&item.ident));
            if directory.components().count() > MAX_DEPTH {
                self.error = Some("module tree exceeds depth 32".into());
                return;
            }
            let parent = std::mem::replace(&mut self.directory, directory);
            self.items(items);
            self.directory = parent;
        } else if self.modules.len() < MAX_FILES {
            self.modules.push(Module {
                directory: self.directory.clone(),
                name: module_name(&item.ident),
            });
        } else {
            self.error = Some("too many module declarations".into());
        }
    }

    fn visit_block_mut(&mut self, block: &mut syn::Block) {
        block.stmts.retain(|statement| {
            !matches!(statement, syn::Stmt::Item(item) if test_only(item_attributes(item)))
        });
        visit_mut::visit_block_mut(self, block);
        block
            .stmts
            .retain(|statement| !matches!(statement, syn::Stmt::Item(item) if empty_item(item)));
    }

    fn visit_item_impl_mut(&mut self, item: &mut syn::ItemImpl) {
        item.items.retain(|item| match item {
            syn::ImplItem::Const(item) => !test_only(&item.attrs),
            syn::ImplItem::Fn(item) => !test_only(&item.attrs),
            syn::ImplItem::Type(item) => !test_only(&item.attrs),
            syn::ImplItem::Macro(item) => !test_only(&item.attrs),
            _ => true,
        });
        visit_mut::visit_item_impl_mut(self, item);
    }

    fn visit_item_trait_mut(&mut self, item: &mut syn::ItemTrait) {
        item.items.retain(|item| {
            !test_only(match item {
                syn::TraitItem::Const(item) => &item.attrs,
                syn::TraitItem::Fn(item) => &item.attrs,
                syn::TraitItem::Type(item) => &item.attrs,
                syn::TraitItem::Macro(item) => &item.attrs,
                _ => &[],
            })
        });
        visit_mut::visit_item_trait_mut(self, item);
    }

    fn visit_fields_named_mut(&mut self, fields: &mut syn::FieldsNamed) {
        fields.named = fields
            .named
            .iter()
            .filter(|field| !test_only(&field.attrs))
            .cloned()
            .collect();
        visit_mut::visit_fields_named_mut(self, fields);
    }

    fn visit_fields_unnamed_mut(&mut self, fields: &mut syn::FieldsUnnamed) {
        fields.unnamed = fields
            .unnamed
            .iter()
            .filter(|field| !test_only(&field.attrs))
            .cloned()
            .collect();
        visit_mut::visit_fields_unnamed_mut(self, fields);
    }

    fn visit_item_enum_mut(&mut self, item: &mut syn::ItemEnum) {
        item.variants = item
            .variants
            .iter()
            .filter(|variant| !test_only(&variant.attrs))
            .cloned()
            .collect();
        visit_mut::visit_item_enum_mut(self, item);
    }

    fn visit_use_tree_mut(&mut self, tree: &mut syn::UseTree) {
        visit_mut::visit_use_tree_mut(self, tree);
        if let syn::UseTree::Group(group) = tree {
            let mut entries: Vec<_> = group.items.iter().cloned().collect();
            entries.sort_by_cached_key(|item| item.to_token_stream().to_string());
            group.items = entries.into_iter().collect();
        }
    }

    fn visit_macro_mut(&mut self, item: &mut syn::Macro) {
        if self.hooks.is_generated_include(self.name, item) {
            return;
        }
        let label = self.hooks.label();
        let normalized = if path_is(&item.path, "macro_rules") {
            macro_definition(item.tokens.clone(), 0, label)
        } else if self.hooks.is_declaration_macro(self.name, &item.path) {
            macro_declarations(item.tokens.clone(), 0, label)
        } else {
            Ok(item.tokens.clone())
        };
        match normalized {
            Ok(tokens) => item.tokens = tokens,
            Err(error) => self.error = Some(error),
        }
        if ["include", "include_str", "include_bytes"]
            .iter()
            .any(|name| path_is(&item.path, name))
        {
            match syn::parse2::<syn::LitStr>(item.tokens.clone()) {
                Ok(path) if self.includes.len() < MAX_FILES => self.includes.push(Included {
                    path: path.value(),
                    rust: path_is(&item.path, "include"),
                }),
                Ok(_) => self.error = Some(format!("too many {label} includes")),
                Err(_) => {
                    self.error = Some(format!(
                        "{label} includes must name a literal repository-relative path"
                    ))
                }
            }
        }
        if let Err(error) = included_files(item.tokens.clone(), 0, label, &mut self.includes) {
            self.error = Some(error);
        }
    }

    fn visit_path_mut(&mut self, path: &mut syn::Path) {
        if let Err(error) = self.hooks.check_path(self.name, path)
            && self.error.is_none()
        {
            self.error = Some(error);
        }
        visit_mut::visit_path_mut(self, path);
    }
}

pub fn path_is(path: &syn::Path, name: &str) -> bool {
    path.segments
        .last()
        .is_some_and(|segment| segment.ident == name)
}

fn module_name(name: &syn::Ident) -> String {
    let name = name.to_string();
    name.strip_prefix("r#").unwrap_or(&name).to_owned()
}

pub fn use_root(tree: &syn::UseTree) -> Option<String> {
    match tree {
        syn::UseTree::Path(path) => Some(path.ident.to_string()),
        _ => None,
    }
}

fn path_attribute(attribute: &syn::Attribute) -> bool {
    if attribute.path().is_ident("path") {
        return true;
    }
    attribute.path().is_ident("cfg_attr")
        && attribute
            .parse_args_with(
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
            )
            .is_ok_and(|arguments| {
                arguments
                    .iter()
                    .skip(1)
                    .any(|meta| meta.path().is_ident("path"))
            })
}

fn is_lint_ident(path: &syn::Path) -> bool {
    path.is_ident("allow")
        || path.is_ident("expect")
        || path.is_ident("warn")
        || path.is_ident("deny")
        || path.is_ident("forbid")
}

fn lint_attribute(attribute: &syn::Attribute) -> bool {
    if is_lint_ident(attribute.path()) {
        return true;
    }
    attribute.path().is_ident("cfg_attr")
        && attribute
            .parse_args_with(
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
            )
            .is_ok_and(|arguments| {
                arguments.len() >= 2
                    && arguments
                        .iter()
                        .skip(1)
                        .all(|meta| is_lint_ident(meta.path()))
            })
}

fn inactive_attribute(attribute: &syn::Attribute) -> bool {
    attribute.path().is_ident("cfg_attr")
        && attribute
            .parse_args_with(
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
            )
            .is_ok_and(|arguments| {
                arguments
                    .first()
                    .is_some_and(|condition| cfg_without_tests(condition) == Some(false))
            })
}

fn empty_item(item: &syn::Item) -> bool {
    match item {
        syn::Item::Impl(item) => {
            item.trait_.is_none() && item.items.is_empty() && item.attrs.is_empty()
        }
        syn::Item::Mod(item) => item.content.as_ref().is_some_and(|(_, items)| {
            items
                .iter()
                .all(|item| matches!(item, syn::Item::Use(item) if matches!(item.vis, syn::Visibility::Inherited)))
        }),
        _ => false,
    }
}

fn contains_items(expression: &syn::Expr) -> bool {
    struct Items(bool);
    impl VisitMut for Items {
        fn visit_item_mut(&mut self, _: &mut syn::Item) {
            self.0 = true;
        }
        fn visit_macro_mut(&mut self, item: &mut syn::Macro) {
            if ![
                "assert",
                "assert_eq",
                "assert_ne",
                "debug_assert",
                "debug_assert_eq",
                "debug_assert_ne",
                "matches",
                "panic",
                "unreachable",
            ]
            .iter()
            .any(|name| path_is(&item.path, name))
            {
                self.0 = true;
                return;
            }
            match syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated
                .parse2(item.tokens.clone())
            {
                Ok(mut arguments) => {
                    for argument in &mut arguments {
                        self.visit_expr_mut(argument);
                    }
                }
                Err(_) => self.0 = true,
            }
        }
    }
    let mut items = Items(false);
    items.visit_expr_mut(&mut expression.clone());
    items.0
}

pub fn item_attributes(item: &syn::Item) -> &[syn::Attribute] {
    match item {
        syn::Item::Const(item) => &item.attrs,
        syn::Item::Enum(item) => &item.attrs,
        syn::Item::ExternCrate(item) => &item.attrs,
        syn::Item::Fn(item) => &item.attrs,
        syn::Item::ForeignMod(item) => &item.attrs,
        syn::Item::Impl(item) => &item.attrs,
        syn::Item::Macro(item) => &item.attrs,
        syn::Item::Mod(item) => &item.attrs,
        syn::Item::Static(item) => &item.attrs,
        syn::Item::Struct(item) => &item.attrs,
        syn::Item::Trait(item) => &item.attrs,
        syn::Item::TraitAlias(item) => &item.attrs,
        syn::Item::Type(item) => &item.attrs,
        syn::Item::Union(item) => &item.attrs,
        syn::Item::Use(item) => &item.attrs,
        _ => &[],
    }
}

pub fn test_only(attributes: &[syn::Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        attribute.path().is_ident("test")
            || (attribute.path().is_ident("cfg")
                && attribute
                    .parse_args::<syn::Meta>()
                    .is_ok_and(|meta| cfg_without_tests(&meta) == Some(false)))
    })
}

fn cfg_without_tests(meta: &syn::Meta) -> Option<bool> {
    cfg_value(meta, 0)
}

fn cfg_value(meta: &syn::Meta, depth: usize) -> Option<bool> {
    if depth > 128 {
        return None;
    }
    match meta {
        syn::Meta::Path(path) if path.is_ident("test") => Some(false),
        syn::Meta::List(list) => {
            let children =
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated
                    .parse2(list.tokens.clone())
                    .ok()?;
            if list.path.is_ident("not") && children.len() == 1 {
                return cfg_value(&children[0], depth + 1).map(|value| !value);
            }
            let values: Vec<_> = children
                .iter()
                .map(|child| cfg_value(child, depth + 1))
                .collect();
            if list.path.is_ident("all") {
                if values.contains(&Some(false)) {
                    Some(false)
                } else if values.iter().all(|value| *value == Some(true)) {
                    Some(true)
                } else {
                    None
                }
            } else if list.path.is_ident("any") {
                if values.contains(&Some(true)) {
                    Some(true)
                } else if values.iter().all(|value| *value == Some(false)) {
                    Some(false)
                } else {
                    None
                }
            } else {
                None
            }
        }
        _ => None,
    }
}

// Normalize expansion bodies, retaining literal matcher syntax.
fn macro_definition(tokens: TokenStream, depth: usize, label: &str) -> Result<TokenStream, String> {
    if depth > 128 {
        return Err(format!("{label} macros exceed depth 128"));
    }
    let tokens: Vec<_> = tokens.into_iter().collect();
    let mut out = TokenStream::new();
    for (at, token) in tokens.iter().enumerate() {
        let expansion = at >= 2
            && matches!(&tokens[at - 2], TokenTree::Punct(p) if p.as_char() == '=')
            && matches!(&tokens[at - 1], TokenTree::Punct(p) if p.as_char() == '>');
        let token = match token {
            TokenTree::Group(group) if expansion => TokenTree::Group(Group::new(
                group.delimiter(),
                macro_declarations(group.stream(), depth + 1, label)?,
            )),
            token => token.clone(),
        };
        out.extend([token]);
    }
    Ok(out)
}

fn macro_declarations(
    tokens: TokenStream,
    depth: usize,
    label: &str,
) -> Result<TokenStream, String> {
    if depth > 128 {
        return Err(format!("{label} macros exceed depth 128"));
    }
    let tokens: Vec<_> = tokens.into_iter().collect();
    let mut out = TokenStream::new();
    let mut at = 0;
    while at < tokens.len() {
        if matches!(&tokens[at], TokenTree::Punct(mark) if mark.as_char() == '#') {
            let bracket = at
                + 1
                + usize::from(
                    matches!(tokens.get(at + 1), Some(TokenTree::Punct(mark)) if mark.as_char() == '!'),
                );
            if let Some(TokenTree::Group(group)) = tokens.get(bracket)
                && group.delimiter() == Delimiter::Bracket
                && let Ok(meta) = syn::parse2::<syn::Meta>(group.stream())
            {
                if meta.path().is_ident("doc") || is_lint_ident(meta.path()) {
                    at = bracket + 1;
                    continue;
                }
                let test = meta.path().is_ident("test")
                    || (meta.path().is_ident("cfg")
                        && matches!(meta, syn::Meta::List(list) if syn::parse2::<syn::Meta>(list.tokens.clone()).is_ok_and(|meta| cfg_without_tests(&meta) == Some(false))));
                if test && let Some(end) = declaration_end(&tokens, bracket + 1) {
                    at = end;
                    continue;
                }
            }
        }
        let argument =
            at >= 1 && matches!(&tokens[at - 1], TokenTree::Punct(p) if p.as_char() == '!');
        let token = match &tokens[at] {
            TokenTree::Group(group) if !argument => TokenTree::Group(Group::new(
                group.delimiter(),
                macro_declarations(group.stream(), depth + 1, label)?,
            )),
            token => token.clone(),
        };
        out.extend([token]);
        at += 1;
    }
    Ok(out)
}

// Opaque metavariables may stand for whole items. Keep them conservatively;
// guessing their end could erase the next production sibling.
fn declaration_end(tokens: &[TokenTree], mut at: usize) -> Option<usize> {
    while matches!(tokens.get(at), Some(TokenTree::Punct(mark)) if mark.as_char() == '#') {
        if !matches!(tokens.get(at + 1), Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Bracket)
        {
            return None;
        }
        at += 2;
    }
    if matches!(tokens.get(at), Some(TokenTree::Ident(name)) if name == "pub") {
        at += 1;
        if matches!(tokens.get(at), Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Parenthesis)
        {
            at += 1;
        }
    }
    while matches!(tokens.get(at), Some(TokenTree::Ident(name)) if name == "unsafe" || name == "async" || name == "default")
    {
        at += 1;
    }
    let Some(TokenTree::Ident(kind)) = tokens.get(at) else {
        return None;
    };
    let kind = kind.to_string();
    if ![
        "fn",
        "impl",
        "mod",
        "struct",
        "enum",
        "union",
        "trait",
        "type",
        "const",
        "static",
        "use",
        "extern",
        "macro_rules",
    ]
    .contains(&kind.as_str())
    {
        return None;
    }
    let constant = kind == "const"
        && !matches!(tokens.get(at + 1), Some(TokenTree::Ident(name)) if name == "fn" || name == "unsafe" || name == "async");
    let semicolon = constant || ["static", "type", "use"].contains(&kind.as_str());
    let mut angles = 0usize;
    for (offset, token) in tokens[at..].iter().enumerate() {
        match token {
            TokenTree::Punct(mark) if mark.as_char() == '<' => angles += 1,
            TokenTree::Punct(mark) if mark.as_char() == '>' => angles = angles.saturating_sub(1),
            TokenTree::Punct(mark) if mark.as_char() == ';' && angles == 0 => {
                return Some(at + offset + 1);
            }
            TokenTree::Group(group)
                if group.delimiter() == Delimiter::Brace && angles == 0 && !semicolon =>
            {
                return Some(at + offset + 1);
            }
            _ => {}
        }
    }
    None
}

fn included_files(
    tokens: TokenStream,
    depth: usize,
    label: &str,
    files: &mut Vec<Included>,
) -> Result<(), String> {
    if depth > 128 {
        return Err(format!("{label} macros exceed depth 128"));
    }
    let tokens: Vec<_> = tokens.into_iter().collect();
    for (at, token) in tokens.iter().enumerate() {
        if let TokenTree::Ident(name) = token
            && ["include", "include_str", "include_bytes"]
                .iter()
                .any(|candidate| name == candidate)
            && matches!(tokens.get(at + 1), Some(TokenTree::Punct(p)) if p.as_char() == '!')
            && let Some(TokenTree::Group(group)) = tokens.get(at + 2)
        {
            let path = syn::parse2::<syn::LitStr>(group.stream()).map_err(|_| {
                format!("{label} includes must name a literal repository-relative path")
            })?;
            if files.len() >= MAX_FILES {
                return Err(format!("too many {label} includes"));
            }
            files.push(Included {
                path: path.value(),
                rust: name == "include",
            });
        }
        if let TokenTree::Group(group) = token {
            included_files(group.stream(), depth + 1, label, files)?;
        }
    }
    Ok(())
}
