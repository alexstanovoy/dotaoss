//! `#[derive(StateHash)]`: the bytes a value adds to the world fingerprint.

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{Data, DeriveInput, Expr, Fields, Ident};

use crate::attributes::{self, Field, Role};

pub fn expand(input: &DeriveInput) -> syn::Result<TokenStream> {
    let fnv = Ident::new("fnv", Span::mixed_site());
    let container = attributes::container(&input.attrs)?;
    let (body, tags) = match &input.data {
        Data::Struct(_) if container.as_u8 => {
            return Err(syn::Error::new_spanned(
                &input.ident,
                "`as_u8` belongs to an enum",
            ));
        }
        Data::Struct(data) => (
            struct_body(&input.ident, &data.fields, container.ext.as_ref(), &fnv)?,
            TokenStream::new(),
        ),
        Data::Enum(_) if container.ext.is_some() => {
            return Err(syn::Error::new_spanned(
                &input.ident,
                "an enum's variants take tags, not `ext`",
            ));
        }
        Data::Enum(data) if container.as_u8 => as_u8_body(input, data, &fnv)?,
        Data::Enum(data) => enum_body(&input.ident, data, &fnv)?,
        Data::Union(_) => {
            return Err(syn::Error::new_spanned(
                &input.ident,
                "StateHash cannot be derived for a union",
            ));
        }
    };
    let name = &input.ident;
    let support = attributes::world_support(&input.attrs)?;
    let mut generics = input.generics.clone();
    for parameter in generics.type_params_mut() {
        parameter
            .bounds
            .push(syn::parse_quote!(__dotaoss_world::StateHash));
    }
    let (impl_generics, type_generics, where_clause) = generics.split_for_impl();
    Ok(quote! {
        const _: () = {
            use #support as __dotaoss_world;
            #[automatically_derived]
            impl #impl_generics __dotaoss_world::StateHash for #name #type_generics #where_clause {
                fn state_hash(&self, #fnv: &mut __dotaoss_world::Fnv) {
                    #body
                }
            }
        };
        #tags
    })
}

fn struct_body(
    name: &Ident,
    fields: &Fields,
    whole: Option<&Expr>,
    fnv: &Ident,
) -> syn::Result<TokenStream> {
    let read = attributes::fields(fields, whole)?;
    let pattern = pattern(quote!(Self), fields, &read);
    let eaten = eat(name, &read, fnv);
    let used = if eaten.is_empty() {
        quote!(let _ = #fnv;)
    } else {
        TokenStream::new()
    };
    Ok(quote! {
        let #pattern = self;
        #used
        #eaten
    })
}

fn enum_body(
    name: &Ident,
    data: &syn::DataEnum,
    fnv: &Ident,
) -> syn::Result<(TokenStream, TokenStream)> {
    let mut arms = Vec::with_capacity(data.variants.len());
    let mut tags = Vec::with_capacity(data.variants.len());
    for variant in &data.variants {
        let Some(tag) = attributes::variant_tag(&variant.attrs)? else {
            return Err(syn::Error::new_spanned(
                &variant.ident,
                "each variant needs `#[state_hash(tag = N)]`, or the enum `#[state_hash(as_u8)]`",
            ));
        };
        let read = attributes::fields(&variant.fields, None)?;
        let ident = &variant.ident;
        let pattern = pattern(quote!(Self::#ident), &variant.fields, &read);
        let eaten = eat(ident, &read, fnv);
        arms.push(quote! {
            #pattern => {
                #fnv.u8(#tag);
                #eaten
            }
        });
        tags.push(tag);
    }
    let body = if arms.is_empty() {
        quote! {
            let _ = #fnv;
            match *self {}
        }
    } else {
        quote! {
            match self {
                #(#arms)*
            }
        }
    };
    Ok((
        body,
        attributes::distinct_tags(name, &tags.iter().collect::<Vec<_>>()),
    ))
}

/// A fieldless enum eaten as its discriminant. The compiler keeps discriminants distinct, and a const assertion keeps
/// each within a byte, so no two variants eat the same one.
fn as_u8_body(
    input: &DeriveInput,
    data: &syn::DataEnum,
    fnv: &Ident,
) -> syn::Result<(TokenStream, TokenStream)> {
    as_u8_refusals(input, data)?;
    let name = &input.ident;
    let variants: Vec<&Ident> = data.variants.iter().map(|variant| &variant.ident).collect();
    // A match rather than `*self as u8`: the enum need not be `Copy`, and an empty one has nothing to eat.
    let body = if variants.is_empty() {
        quote! {
            let _ = #fnv;
            match *self {}
        }
    } else {
        quote! {
            match self {
                #(Self::#variants => #fnv.u8(Self::#variants as u8),)*
            }
        }
    };
    let message = syn::LitStr::new(
        &format!("a discriminant of `{name}` does not fit in a byte"),
        name.span(),
    );
    let in_range = quote! {
        const _: () = {
            #(
                let discriminant = #name::#variants as i128;
                assert!(0 <= discriminant && discriminant <= 255, #message);
            )*
        };
    };
    Ok((body, in_range))
}

/// What `as_u8` cannot eat: a variant with fields, a variant tag, generics.
fn as_u8_refusals(input: &DeriveInput, data: &syn::DataEnum) -> syn::Result<()> {
    if let Some(variant) = data
        .variants
        .iter()
        .find(|variant| !matches!(variant.fields, Fields::Unit))
    {
        return Err(syn::Error::new_spanned(
            &variant.ident,
            "`as_u8` takes an enum of unit variants",
        ));
    }
    let tagged = |variant: &&syn::Variant| {
        variant
            .attrs
            .iter()
            .any(|a| a.path().is_ident("state_hash"))
    };
    if let Some(variant) = data.variants.iter().find(tagged) {
        return Err(syn::Error::new_spanned(
            &variant.ident,
            "an `as_u8` enum is eaten as its discriminant: no tags",
        ));
    }
    if !input.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            &input.generics,
            "`as_u8` takes an enum without generics",
        ));
    }
    Ok(())
}

/// The pattern that binds each field eaten or compared to its binding, by reference.
fn pattern(path: TokenStream, fields: &Fields, read: &[Field]) -> TokenStream {
    match fields {
        Fields::Named(_) => {
            let bound = read
                .iter()
                .filter(|field| !matches!(field.role, Role::Skip))
                .map(|field| {
                    let (member, binding) = (&field.member, &field.binding);
                    quote!(#member: #binding)
                });
            let rest = read
                .iter()
                .any(|field| matches!(field.role, Role::Skip))
                .then(|| quote!(..));
            quote!(#path { #(#bound,)* #rest })
        }
        Fields::Unnamed(_) => {
            let bound = read.iter().map(|field| match field.role {
                Role::Skip => quote!(_),
                _ => {
                    let binding = &field.binding;
                    quote!(#binding)
                }
            });
            quote!(#path(#(#bound),*))
        }
        Fields::Unit => path,
    }
}

/// The plain fields in declaration order, then each extension group, in the order its first field is declared, behind
/// its tag and only when one of its fields differs from that field's default.
fn eat(owner: &Ident, read: &[Field], fnv: &Ident) -> TokenStream {
    let plain = read
        .iter()
        .filter(|field| matches!(field.role, Role::Plain))
        .map(|field| {
            let binding = &field.binding;
            quote!(__dotaoss_world::StateHash::state_hash(#binding, #fnv);)
        });
    let mut groups: Vec<(&Expr, Vec<&Field>)> = Vec::new();
    for field in read {
        let Role::Ext { tag, .. } = &field.role else {
            continue;
        };
        match groups
            .iter_mut()
            .find(|(known, _)| attributes::tag_key(known) == attributes::tag_key(tag))
        {
            Some((_, members)) => members.push(field),
            None => groups.push((tag, vec![field])),
        }
    }
    let extensions = groups.iter().map(|(tag, members)| {
        let differs = members.iter().map(|field| {
            let (binding, ty) = (&field.binding, &field.ty);
            let default = match &field.role {
                Role::Ext {
                    default: Some(default),
                    ..
                } => quote!(#default),
                _ => quote!(<#ty as ::core::default::Default>::default()),
            };
            quote!({
                let default: #ty = #default;
                *#binding != default
            })
        });
        let eaten = members.iter().map(|field| {
            let binding = &field.binding;
            quote!(__dotaoss_world::StateHash::state_hash(#binding, #fnv);)
        });
        quote! {
            if #(#differs)||* {
                #fnv.u8(#tag);
                #(#eaten)*
            }
        }
    });
    let tags: Vec<&Expr> = groups.iter().map(|(tag, _)| *tag).collect();
    let distinct = attributes::distinct_tags(owner, &tags);
    quote!(#(#plain)* #(#extensions)* #distinct)
}
