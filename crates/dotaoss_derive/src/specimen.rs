//! `#[derive(Specimen)]`: two values of a type, every field of one at its low specimen and of the other at its high.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Expr, Fields, Ident, Variant};

use crate::attributes::{self, Role};

pub fn expand(input: &DeriveInput) -> syn::Result<TokenStream> {
    misplaced(input)?;
    let (low, high) = match &input.data {
        Data::Struct(data) => {
            let whole = attributes::container(&input.attrs)?.ext;
            (
                build(quote!(Self), &data.fields, whole.as_ref(), Side::Low)?,
                build(quote!(Self), &data.fields, whole.as_ref(), Side::High)?,
            )
        }
        Data::Enum(data) => enum_specimens(input, data)?,
        Data::Union(_) => {
            return Err(syn::Error::new_spanned(
                &input.ident,
                "Specimen cannot be derived for a union",
            ));
        }
    };
    let name = &input.ident;
    let support = attributes::world_support(&input.attrs)?;
    let mut generics = input.generics.clone();
    for parameter in generics.type_params_mut() {
        parameter
            .bounds
            .push(syn::parse_quote!(__dotaoss_world::Specimen));
    }
    let (impl_generics, type_generics, where_clause) = generics.split_for_impl();
    // The trait exists in test builds only, and so does what implements it.
    Ok(quote! {
        #[allow(
            unexpected_cfgs,
            reason = "Specimen supports both cfg(test) and crates with a testing feature"
        )]
        const _: () = {
            #[cfg(any(test, feature = "testing"))]
            const _: () = {
                use #support as __dotaoss_world;
                #[automatically_derived]
                impl #impl_generics __dotaoss_world::Specimen for #name #type_generics #where_clause {
                    fn low() -> Self {
                        #low
                    }

                    fn high() -> Self {
                        #high
                    }
                }
            };
        };
    })
}

/// `#[specimen(..)]` names an enum's variants and says nothing anywhere else: there it is refused, not ignored.
fn misplaced(input: &DeriveInput) -> syn::Result<()> {
    let said = |attributes: &[syn::Attribute]| {
        attributes
            .iter()
            .find(|a| a.path().is_ident("specimen"))
            .cloned()
    };
    let fields: Vec<&syn::Field> = match &input.data {
        Data::Struct(data) => {
            if let Some(attribute) = said(&input.attrs) {
                return Err(syn::Error::new_spanned(
                    attribute,
                    "`specimen` belongs on an enum",
                ));
            }
            data.fields.iter().collect()
        }
        Data::Enum(data) => {
            if let Some(attribute) = data
                .variants
                .iter()
                .find_map(|variant| said(&variant.attrs))
            {
                return Err(syn::Error::new_spanned(
                    attribute,
                    "`specimen` belongs on the enum, not a variant",
                ));
            }
            data.variants
                .iter()
                .flat_map(|variant| &variant.fields)
                .collect()
        }
        Data::Union(_) => Vec::new(),
    };
    match fields.iter().find_map(|field| said(&field.attrs)) {
        Some(attribute) => Err(syn::Error::new_spanned(
            attribute,
            "`specimen` belongs on an enum, not a field",
        )),
        None => Ok(()),
    }
}

#[derive(Clone, Copy)]
enum Side {
    Low,
    High,
}

/// An enum's low specimen is its first variant and its high one its last, unless `#[specimen(low = A, high = B)]` says
/// otherwise.
fn enum_specimens(
    input: &DeriveInput,
    data: &syn::DataEnum,
) -> syn::Result<(TokenStream, TokenStream)> {
    let (low, high) = attributes::specimen_variants(&input.attrs)?;
    let (Some(first), Some(last)) = (data.variants.first(), data.variants.last()) else {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "Specimen cannot be derived for an enum without variants",
        ));
    };
    let low = find(data, low.as_ref())?.unwrap_or(first);
    let high = find(data, high.as_ref())?.unwrap_or(last);
    let (low_ident, high_ident) = (&low.ident, &high.ident);
    if low_ident == high_ident && matches!(low.fields, Fields::Unit) {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "the low and the high specimen are one unit variant: name two with `#[specimen(low = A, high = B)]`",
        ));
    }
    Ok((
        build(quote!(Self::#low_ident), &low.fields, None, Side::Low)?,
        build(quote!(Self::#high_ident), &high.fields, None, Side::High)?,
    ))
}

fn find<'a>(data: &'a syn::DataEnum, name: Option<&Ident>) -> syn::Result<Option<&'a Variant>> {
    let Some(name) = name else { return Ok(None) };
    match data.variants.iter().find(|variant| variant.ident == *name) {
        Some(variant) => Ok(Some(variant)),
        None => Err(syn::Error::new_spanned(name, "no variant of this name")),
    }
}

/// The value at `path` with every field at its `side` specimen; a skipped field holds its default.
fn build(
    path: TokenStream,
    fields: &Fields,
    whole: Option<&Expr>,
    side: Side,
) -> syn::Result<TokenStream> {
    let read = attributes::fields(fields, whole)?;
    let values = read.iter().map(|field| match (&field.role, side) {
        (Role::Skip, _) => quote!(::core::default::Default::default()),
        (_, Side::Low) => quote!(__dotaoss_world::Specimen::low()),
        (_, Side::High) => quote!(__dotaoss_world::Specimen::high()),
    });
    Ok(match fields {
        Fields::Named(_) => {
            let members = read.iter().map(|field| &field.member);
            quote!(#path { #(#members: #values),* })
        }
        Fields::Unnamed(_) => quote!(#path(#(#values),*)),
        Fields::Unit => path,
    })
}
