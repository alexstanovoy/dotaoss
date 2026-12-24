//! What the `#[state_hash(..)]`, `#[specimen(..)]` and `#[idle_state(..)]` attributes say, read once into plain values.

use proc_macro2::{Span, TokenStream};
use quote::{ToTokens, quote};
use syn::meta::ParseNestedMeta;
use syn::{Attribute, Expr, Fields, Ident, LitStr, Member, Type};

pub fn world_support(attributes: &[Attribute]) -> syn::Result<syn::Path> {
    support(attributes, syn::parse_quote!(crate::engine))
}

/// The module `#[world_support(path)]` names, or `usual` where it is not said.
pub fn support(attributes: &[Attribute], usual: syn::Path) -> syn::Result<syn::Path> {
    let mut paths = attributes
        .iter()
        .filter(|a| a.path().is_ident("world_support"));
    let Some(path) = paths.next() else {
        return Ok(usual);
    };
    if let Some(extra) = paths.next() {
        return Err(syn::Error::new_spanned(
            extra,
            "duplicate world support path",
        ));
    }
    path.parse_args_with(syn::Path::parse_mod_style)
}

/// How one field goes into the fingerprint.
pub enum Role {
    /// Eaten in declaration order.
    Plain,
    /// Eaten after the plain fields, behind its tag, only when its group differs from the defaults: a field added after
    /// a catalogue was pinned leaves that catalogue's bytes alone.
    Ext {
        tag: Box<Expr>,
        default: Option<Box<Expr>>,
    },
    /// Left out; the reason says why the simulation does not tell two values of it apart.
    Skip,
}

/// One field of a struct or of an enum variant.
pub struct Field {
    /// How the field is named in a struct expression or pattern.
    pub member: Member,
    /// The name it is bound to when matched; no user code can name it.
    pub binding: Ident,
    pub ty: Type,
    pub role: Role,
}

/// Sets an option said once; saying it again is refused rather than one value silently winning.
fn once<T>(slot: &mut Option<T>, value: T, meta: &ParseNestedMeta, name: &str) -> syn::Result<()> {
    if slot.is_some() {
        return Err(meta.error(format!("`{name}` is said twice")));
    }
    *slot = Some(value);
    Ok(())
}

/// Reads the fields of a struct or variant; `whole` is the tag of a struct that is one extension group.
pub fn fields(fields: &Fields, whole: Option<&Expr>) -> syn::Result<Vec<Field>> {
    let mut read = Vec::with_capacity(fields.len());
    for (index, field) in fields.iter().enumerate() {
        let member = match &field.ident {
            Some(name) => Member::Named(name.clone()),
            None => Member::Unnamed(index.into()),
        };
        // By position, not by name: a field named `r#type` would make no identifier.
        let binding = Ident::new(&format!("field_{index}"), Span::mixed_site());
        let role = role(&field.attrs, whole)?;
        read.push(Field {
            member,
            binding,
            ty: field.ty.clone(),
            role,
        });
    }
    Ok(read)
}

fn role(attributes: &[Attribute], whole: Option<&Expr>) -> syn::Result<Role> {
    let mut tag = None;
    let mut default = None;
    let mut skip = None;
    for attribute in attributes
        .iter()
        .filter(|attribute| attribute.path().is_ident("state_hash"))
    {
        attribute.parse_nested_meta(|meta| {
            if meta.path.is_ident("ext") {
                once(&mut tag, meta.value()?.parse::<Expr>()?, &meta, "ext")?;
            } else if meta.path.is_ident("default") {
                once(
                    &mut default,
                    meta.value()?.parse::<Expr>()?,
                    &meta,
                    "default",
                )?;
            } else if meta.path.is_ident("skip") {
                once(&mut skip, reason(&meta)?, &meta, "skip")?;
            } else {
                return Err(
                    meta.error("expected `ext = TAG`, `default = VALUE` or `skip = \"reason\"`")
                );
            }
            Ok(())
        })?;
    }
    match (tag, default, skip, whole) {
        (None, None, None, None) => Ok(Role::Plain),
        (None, default, None, Some(whole)) => Ok(Role::Ext {
            tag: Box::new(whole.clone()),
            default: default.map(Box::new),
        }),
        (Some(tag), default, None, None) => Ok(Role::Ext {
            tag: Box::new(tag),
            default: default.map(Box::new),
        }),
        (None, None, Some(_), _) => Ok(Role::Skip),
        (Some(tag), _, None, Some(_)) => Err(syn::Error::new_spanned(
            tag,
            "a field of a struct that is one extension group takes no `ext` of its own",
        )),
        (None, Some(default), None, None) => Err(syn::Error::new_spanned(
            default,
            "`default` belongs to an `ext` field",
        )),
        (_, _, Some(reason), _) => Err(syn::Error::new_spanned(
            reason,
            "a skipped field takes no `ext` or `default`",
        )),
    }
}

/// Whether `#[idle_state(skip = "reason")]` leaves a field out of the idle check.
pub fn idle_skip(attributes: &[Attribute]) -> syn::Result<bool> {
    let mut skip = None;
    for attribute in attributes
        .iter()
        .filter(|attribute| attribute.path().is_ident("idle_state"))
    {
        attribute.parse_nested_meta(|meta| {
            if !meta.path.is_ident("skip") {
                return Err(meta.error("expected `skip = \"reason\"`"));
            }
            once(&mut skip, reason(&meta)?, &meta, "skip")
        })?;
    }
    Ok(skip.is_some())
}

/// The reason a `skip` gives, which it may not leave blank.
fn reason(meta: &ParseNestedMeta) -> syn::Result<LitStr> {
    let reason: LitStr = meta.value()?.parse()?;
    if reason.value().trim().is_empty() {
        return Err(meta.error("`skip` needs the reason the field is left out"));
    }
    Ok(reason)
}

/// The tag of an enum variant: `#[state_hash(tag = N)]`.
pub fn variant_tag(attributes: &[Attribute]) -> syn::Result<Option<Expr>> {
    let mut tag = None;
    for attribute in attributes
        .iter()
        .filter(|attribute| attribute.path().is_ident("state_hash"))
    {
        attribute.parse_nested_meta(|meta| {
            if !meta.path.is_ident("tag") {
                return Err(meta.error("expected `tag = N` on a variant"));
            }
            once(&mut tag, meta.value()?.parse::<Expr>()?, &meta, "tag")
        })?;
    }
    Ok(tag)
}

/// What a type says of itself with `#[state_hash(..)]`.
#[derive(Default)]
pub struct Container {
    /// `as_u8`: a fieldless enum eaten as its discriminant.
    pub as_u8: bool,
    /// `ext = TAG`: a struct that is one extension group, every field in it.
    pub ext: Option<Expr>,
}

pub fn container(attributes: &[Attribute]) -> syn::Result<Container> {
    let mut container = Container::default();
    for attribute in attributes
        .iter()
        .filter(|attribute| attribute.path().is_ident("state_hash"))
    {
        attribute.parse_nested_meta(|meta| {
            if meta.path.is_ident("as_u8") {
                if container.as_u8 {
                    return Err(meta.error("`as_u8` is said twice"));
                }
                container.as_u8 = true;
            } else if meta.path.is_ident("ext") {
                once(
                    &mut container.ext,
                    meta.value()?.parse::<Expr>()?,
                    &meta,
                    "ext",
                )?;
            } else {
                return Err(meta.error("expected `as_u8` on an enum or `ext = TAG` on a struct"));
            }
            Ok(())
        })?;
    }
    Ok(container)
}

/// The variants an enum's specimens are, `#[specimen(low = A, high = B)]`; each is `None` where it is not said.
pub fn specimen_variants(attributes: &[Attribute]) -> syn::Result<(Option<Ident>, Option<Ident>)> {
    let mut low = None;
    let mut high = None;
    for attribute in attributes
        .iter()
        .filter(|attribute| attribute.path().is_ident("specimen"))
    {
        attribute.parse_nested_meta(|meta| {
            if meta.path.is_ident("low") {
                once(&mut low, meta.value()?.parse::<Ident>()?, &meta, "low")?;
            } else if meta.path.is_ident("high") {
                once(&mut high, meta.value()?.parse::<Ident>()?, &meta, "high")?;
            } else {
                return Err(meta.error("expected `low = Variant` or `high = Variant`"));
            }
            Ok(())
        })?;
    }
    Ok((low, high))
}

/// A const item that fails to compile when two of `tags` are equal, so that two variants (or two extension groups)
/// can never eat the same tag.
pub fn distinct_tags(owner: &Ident, tags: &[&Expr]) -> TokenStream {
    if tags.len() < 2 {
        return TokenStream::new();
    }
    let count = tags.len();
    let message = LitStr::new(
        &format!("two parts of `{owner}` share a state_hash tag"),
        owner.span(),
    );
    quote! {
        const _: () = {
            let tags: [u8; #count] = [#(#tags),*];
            let mut first = 0;
            while first < tags.len() {
                let mut second = first + 1;
                while second < tags.len() {
                    assert!(tags[first] != tags[second], #message);
                    second += 1;
                }
                first += 1;
            }
        };
    }
}

/// The key that groups extension fields: two fields with the same tag tokens are one group.
pub fn tag_key(tag: &Expr) -> String {
    tag.to_token_stream().to_string()
}
