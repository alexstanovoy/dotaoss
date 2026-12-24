//! `#[derive(IdleState)]`: whether a runtime state holds nothing for a tick to act on.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Fields, Member};

use crate::attributes;

pub fn expand(input: &DeriveInput) -> syn::Result<TokenStream> {
    let Data::Struct(data) = &input.data else {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "IdleState is derived for a struct",
        ));
    };
    let members = counted(&data.fields)?;
    if members.is_empty() {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "no field says whether it is idle",
        ));
    }
    let name = &input.ident;
    let support = attributes::support(&input.attrs, syn::parse_quote!(crate::game))?;
    let (impl_generics, type_generics, where_clause) = input.generics.split_for_impl();
    Ok(quote! {
        const _: () = {
            use #support as __dotaoss_world;
            #[automatically_derived]
            impl #impl_generics __dotaoss_world::IdleState for #name #type_generics #where_clause {
                #[inline]
                fn is_idle(&self) -> bool {
                    #(__dotaoss_world::IdleState::is_idle(&self.#members))&&*
                }
            }
            // The same answer without the trait in scope.
            impl #impl_generics #name #type_generics #where_clause {
                #[inline]
                #[must_use]
                pub fn is_idle(&self) -> bool {
                    __dotaoss_world::IdleState::is_idle(self)
                }
            }
        };
    })
}

/// The fields that must be idle for the whole to be.
fn counted(fields: &Fields) -> syn::Result<Vec<Member>> {
    let mut members = Vec::with_capacity(fields.len());
    for (member, field) in fields.members().zip(fields) {
        if !attributes::idle_skip(&field.attrs)? {
            members.push(member);
        }
    }
    Ok(members)
}
