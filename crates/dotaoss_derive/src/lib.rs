//! Derives for the parts of `dotaoss_world`'s state: `StateHash` says what of a value goes into the world fingerprint,
//! `Specimen` gives the two values of it the fingerprint test sets every part of the world to, and `IdleState` says
//! whether a hero's runtime state holds nothing for a tick to act on.
//!
//! `#[world_support(path)]` names the module exporting `StateHash`, `Specimen` and `Fnv`, `crate::engine` where it is not
//! said, or the one exporting `IdleState`, else `crate::game`.
//!
//! # `#[derive(StateHash)]`
//!
//! A struct eats its fields in declaration order. A field says otherwise with `#[state_hash(..)]`:
//!
//! - `skip = "reason"`: left out. The reason is required: a field the fingerprint does not see must be one the
//!   simulation never tells apart, such as a cache rebuilt from other state.
//! - `ext = TAG`, optionally with `default = VALUE` (else `Default::default()`): an extension field, added after
//!   fingerprints were pinned. Extension fields with the same tag form a group; after every plain field, each group, in
//!   the order its first field is declared, eats its tag and then its fields, only when one of them differs from its
//!   default. At their defaults they add no bytes, so a pinned fingerprint stays what it was.
//!
//! A struct that says `#[state_hash(ext = TAG)]` is one extension group: it eats nothing while every field is at its
//! default (a field may name its own with `default = VALUE`), else its tag and every field.
//!
//! An enum eats a tag per variant, `#[state_hash(tag = N)]` with `N` a `u8`, then the variant's fields as a struct
//! does. Two variants with the same tag fail to compile. A fieldless enum may instead say `#[state_hash(as_u8)]` and
//! eat its discriminant, which the compiler keeps distinct; a discriminant outside `0..=255` fails to compile.
//!
//! An option said twice is refused, and so is `#[specimen(..)]` anywhere but on an enum.
//!
//! # `#[derive(Specimen)]`
//!
//! `low()` sets every field to its low specimen and `high()` every field to its high one; a skipped field holds its
//! default in both. An enum's specimens are its first and its last variant, or the ones `#[specimen(low = A, high =
//! B)]` names; both being one unit variant is refused, as they would be one value. The impl is compiled in test builds
//! only, as the trait is.
//!
//! # `#[derive(IdleState)]`
//!
//! A struct is idle when every field is: an empty list, a `None`, a `false`, a zero. `#[idle_state(skip = "reason")]`
//! leaves a field out, and the reason is required: a tick that is skipped because of it must have had nothing to do.
//! The type gets an `is_idle` of its own too, so that a caller needs no trait in scope.
//!
//! ```compile_fail,E0080
//! # mod engine {
//! #     pub struct Fnv;
//! #     impl Fnv { pub fn u8(&mut self, _: u8) {} }
//! #     pub trait StateHash { fn state_hash(&self, fnv: &mut Fnv); }
//! # }
//! // Two variants with one tag would eat the same bytes: the build stops.
//! #[derive(dotaoss_derive::StateHash)]
//! enum Phase {
//!     #[state_hash(tag = 1)]
//!     Idle,
//!     #[state_hash(tag = 1)]
//!     Swing,
//! }
//! # fn main() {}
//! ```
//!
//! ```compile_fail,E0080
//! # mod engine {
//! #     pub struct Fnv;
//! #     impl Fnv { pub fn u8(&mut self, _: u8) {} }
//! #     pub trait StateHash { fn state_hash(&self, fnv: &mut Fnv); }
//! #     impl StateHash for u8 { fn state_hash(&self, fnv: &mut Fnv) { fnv.u8(*self) } }
//! # }
//! // Two extension groups with one tag (spelled differently) are refused the same way.
//! #[derive(dotaoss_derive::StateHash)]
//! struct Mana {
//!     mana: u8,
//!     #[state_hash(ext = 0x5F)]
//!     restored: u8,
//!     #[state_hash(ext = 95)]
//!     drained: u8,
//! }
//! # fn main() {}
//! ```
//!
//! ```compile_fail,E0080
//! # mod engine {
//! #     pub struct Fnv;
//! #     impl Fnv { pub fn u8(&mut self, _: u8) {} }
//! #     pub trait StateHash { fn state_hash(&self, fnv: &mut Fnv); }
//! # }
//! // 256 would eat the byte 0, as `Idle` does: the build stops.
//! #[derive(dotaoss_derive::StateHash)]
//! #[state_hash(as_u8)]
//! enum Phase {
//!     Idle = 0,
//!     Swing = 256,
//! }
//! # fn main() {}
//! ```
//!
//! ```compile_fail,E0080
//! # mod engine {
//! #     pub struct Fnv;
//! #     impl Fnv { pub fn u8(&mut self, _: u8) {} }
//! #     pub trait StateHash { fn state_hash(&self, fnv: &mut Fnv); }
//! # }
//! // A negative discriminant would eat a byte another variant may own: refused the same way.
//! #[derive(dotaoss_derive::StateHash)]
//! #[state_hash(as_u8)]
//! #[repr(i16)]
//! enum Phase {
//!     Idle = -1,
//!     Swing = 255,
//! }
//! # fn main() {}
//! ```

#![forbid(unsafe_code)]

mod attributes;
mod idle_state;
mod specimen;
mod state_hash;

use proc_macro::TokenStream;

#[proc_macro_derive(StateHash, attributes(state_hash, world_support))]
pub fn derive_state_hash(input: TokenStream) -> TokenStream {
    let input = syn::parse_macro_input!(input as syn::DeriveInput);
    state_hash::expand(&input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

#[proc_macro_derive(Specimen, attributes(state_hash, specimen, world_support))]
pub fn derive_specimen(input: TokenStream) -> TokenStream {
    let input = syn::parse_macro_input!(input as syn::DeriveInput);
    specimen::expand(&input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

#[proc_macro_derive(IdleState, attributes(idle_state, world_support))]
pub fn derive_idle_state(input: TokenStream) -> TokenStream {
    let input = syn::parse_macro_input!(input as syn::DeriveInput);
    idle_state::expand(&input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Turns `impl World { .. }` into a local extension trait and its implementation so a hero's
/// ability bodies can live in a separate kit crate without violating Rust's orphan rule (E0116).
#[proc_macro_attribute]
pub fn kit(
    attr: proc_macro::TokenStream,
    item: proc_macro::TokenStream,
) -> proc_macro::TokenStream {
    let name = syn::parse_macro_input!(attr as syn::Ident);
    let item = syn::parse_macro_input!(item as syn::ItemImpl);
    let target = &item.self_ty;
    let mut declared = Vec::new();
    let mut defined = Vec::new();
    for part in item.items {
        match part {
            syn::ImplItem::Fn(mut f) => {
                f.vis = syn::Visibility::Inherited;
                f.sig.constness = None;
                let mut sig = f.sig.clone();
                for (i, arg) in sig.inputs.iter_mut().enumerate() {
                    if let syn::FnArg::Typed(arg) = arg {
                        let ident = quote::format_ident!("arg_{i}");
                        *arg.pat = syn::parse_quote!(#ident);
                    }
                }
                let decl_attrs = f
                    .attrs
                    .iter()
                    .filter(|a| a.path().is_ident("cfg") || a.path().is_ident("must_use"));
                declared.push(quote::quote!(#(#decl_attrs)* #sig;));
                f.attrs
                    .retain(|a| !a.path().is_ident("must_use") && !a.path().is_ident("expect"));
                defined.push(quote::quote!(#f));
            }
            syn::ImplItem::Const(mut c) => {
                c.vis = syn::Visibility::Inherited;
                let (ident, ty) = (&c.ident, &c.ty);
                declared.push(quote::quote!(const #ident: #ty;));
                defined.push(quote::quote!(#c));
            }
            other => {
                return syn::Error::new_spanned(other, "a kit holds functions and constants")
                    .to_compile_error()
                    .into();
            }
        }
    }
    quote::quote! {
        #[allow(
            clippy::too_many_arguments,
            reason = "kit trait mirrors original World method signatures"
        )]
        pub trait #name { #(#declared)* }
        impl #name for #target { #(#defined)* }
    }
    .into()
}

#[cfg(test)]
mod tests {
    use syn::parse_quote;

    fn refusal(input: syn::DeriveInput) -> String {
        match super::state_hash::expand(&input) {
            Ok(_) => panic!("the derive was expected to refuse its input"),
            Err(error) => error.to_string(),
        }
    }

    fn specimen_refusal(input: syn::DeriveInput) -> String {
        match super::specimen::expand(&input) {
            Ok(_) => panic!("the derive was expected to refuse its input"),
            Err(error) => error.to_string(),
        }
    }

    fn idle_refusal(input: syn::DeriveInput) -> String {
        match super::idle_state::expand(&input) {
            Ok(_) => panic!("the derive was expected to refuse its input"),
            Err(error) => error.to_string(),
        }
    }

    #[test]
    fn an_idle_skip_without_a_reason_is_refused() {
        let message = idle_refusal(parse_quote! {
            struct State { waves: Vec<u8>, #[idle_state(skip = " ")] towers: u16 }
        });
        assert_eq!(message, "`skip` needs the reason the field is left out");
    }

    #[test]
    fn an_idle_skip_said_twice_is_refused() {
        let message = idle_refusal(parse_quote! {
            struct State { #[idle_state(skip = "a", skip = "b")] towers: u16 }
        });
        assert_eq!(message, "`skip` is said twice");
    }

    #[test]
    fn an_unknown_idle_option_is_refused() {
        let message = idle_refusal(parse_quote! {
            struct State { #[idle_state(ignore = "a")] towers: u16 }
        });
        assert_eq!(message, "expected `skip = \"reason\"`");
    }

    #[test]
    fn a_state_with_no_field_to_ask_is_refused() {
        let message = idle_refusal(parse_quote! {
            struct State { #[idle_state(skip = "a count")] towers: u16 }
        });
        assert_eq!(message, "no field says whether it is idle");
    }

    #[test]
    fn an_idle_enum_is_refused() {
        let message = idle_refusal(parse_quote! {
            enum Phase { Idle, Swing }
        });
        assert_eq!(message, "IdleState is derived for a struct");
    }

    #[test]
    fn a_raw_identifier_field_derives() {
        let input: syn::DeriveInput = parse_quote! {
            struct Kind { r#type: u8, #[state_hash(ext = 1)] r#match: bool }
        };
        assert!(super::state_hash::expand(&input).is_ok());
        assert!(super::specimen::expand(&input).is_ok());
    }

    #[test]
    fn an_extension_tag_said_twice_is_refused() {
        let message = refusal(parse_quote! {
            struct Mana { #[state_hash(ext = 1, ext = 2)] mana: u32 }
        });
        assert_eq!(message, "`ext` is said twice");
    }

    #[test]
    fn an_extension_tag_said_in_two_attributes_is_refused() {
        let message = refusal(parse_quote! {
            struct Mana { #[state_hash(ext = 1)] #[state_hash(ext = 2)] mana: u32 }
        });
        assert_eq!(message, "`ext` is said twice");
    }

    #[test]
    fn a_default_said_twice_is_refused() {
        let message = refusal(parse_quote! {
            struct Mana { #[state_hash(ext = 1, default = 1, default = 2)] mana: u32 }
        });
        assert_eq!(message, "`default` is said twice");
    }

    #[test]
    fn a_skip_said_twice_is_refused() {
        let message = refusal(parse_quote! {
            struct Cached { #[state_hash(skip = "a cache", skip = "a cache")] cache: u32 }
        });
        assert_eq!(message, "`skip` is said twice");
    }

    #[test]
    fn a_variant_tag_said_twice_is_refused() {
        let message = refusal(parse_quote! {
            enum Phase { #[state_hash(tag = 1, tag = 2)] Idle }
        });
        assert_eq!(message, "`tag` is said twice");
    }

    #[test]
    fn as_u8_said_twice_is_refused() {
        let message = refusal(parse_quote! {
            #[state_hash(as_u8, as_u8)]
            enum Phase { Idle }
        });
        assert_eq!(message, "`as_u8` is said twice");
    }

    #[test]
    fn a_struct_extension_tag_said_twice_is_refused() {
        let message = refusal(parse_quote! {
            #[state_hash(ext = 1, ext = 2)]
            struct State { gales: u32 }
        });
        assert_eq!(message, "`ext` is said twice");
    }

    #[test]
    fn an_as_u8_enum_with_generics_is_refused() {
        let message = refusal(parse_quote! {
            #[state_hash(as_u8)]
            enum Phase<T> { Idle, Swing }
        });
        assert_eq!(message, "`as_u8` takes an enum without generics");
    }

    #[test]
    fn a_specimen_variant_said_twice_is_refused() {
        let low = specimen_refusal(parse_quote! {
            #[specimen(low = Idle, low = Swing)]
            enum Phase { Idle, Swing }
        });
        assert_eq!(low, "`low` is said twice");
        let high = specimen_refusal(parse_quote! {
            #[specimen(high = Idle, high = Swing)]
            enum Phase { Idle, Swing }
        });
        assert_eq!(high, "`high` is said twice");
    }

    #[test]
    fn a_specimen_attribute_on_a_struct_is_refused() {
        let message = specimen_refusal(parse_quote! {
            #[specimen(low = Idle)]
            struct State { gales: u32 }
        });
        assert_eq!(message, "`specimen` belongs on an enum");
    }

    #[test]
    fn a_specimen_attribute_on_a_field_is_refused() {
        let message = specimen_refusal(parse_quote! {
            struct State { #[specimen(typo = 1)] gales: u32 }
        });
        assert_eq!(message, "`specimen` belongs on an enum, not a field");
    }

    #[test]
    fn a_specimen_attribute_on_a_variant_is_refused() {
        let message = specimen_refusal(parse_quote! {
            enum Phase { #[specimen(low = Idle)] Idle, Swing }
        });
        assert_eq!(message, "`specimen` belongs on the enum, not a variant");
    }

    #[test]
    fn a_specimen_attribute_on_a_variant_field_is_refused() {
        let message = specimen_refusal(parse_quote! {
            enum Phase { Idle, Swing { #[specimen(low = Idle)] left: u8 } }
        });
        assert_eq!(message, "`specimen` belongs on an enum, not a field");
    }

    const ONE_VALUE: &str = "the low and the high specimen are one unit variant: name two with `#[specimen(low = A, high = B)]`";

    #[test]
    fn one_unit_variant_as_both_specimens_is_refused() {
        let named = specimen_refusal(parse_quote! {
            #[specimen(low = Swing, high = Swing)]
            enum Phase { Idle, Swing }
        });
        assert_eq!(named, ONE_VALUE);
        let defaulted = specimen_refusal(parse_quote! {
            #[specimen(low = Swing)]
            enum Phase { Idle, Swing }
        });
        assert_eq!(defaulted, ONE_VALUE);
        let lone = specimen_refusal(parse_quote! {
            enum Phase { Idle }
        });
        assert_eq!(lone, ONE_VALUE);
    }

    #[test]
    fn one_variant_with_fields_may_be_both_specimens() {
        let input: syn::DeriveInput = parse_quote! {
            enum Phase { Swing { left: u8 } }
        };
        assert!(super::specimen::expand(&input).is_ok());
    }

    #[test]
    fn a_skip_without_a_reason_is_refused() {
        let message = refusal(parse_quote! {
            struct Cached { #[state_hash(skip = " ")] cache: u32 }
        });
        assert_eq!(message, "`skip` needs the reason the field is left out");
    }

    #[test]
    fn a_skip_with_an_extension_tag_is_refused() {
        let message = refusal(parse_quote! {
            struct Cached { #[state_hash(skip = "a cache", ext = 1)] cache: u32 }
        });
        assert_eq!(message, "a skipped field takes no `ext` or `default`");
    }

    #[test]
    fn a_default_without_an_extension_tag_is_refused() {
        let message = refusal(parse_quote! {
            struct Mana { #[state_hash(default = 0)] mana: u32 }
        });
        assert_eq!(message, "`default` belongs to an `ext` field");
    }

    #[test]
    fn a_variant_without_a_tag_is_refused() {
        let message = refusal(parse_quote! {
            enum Phase { #[state_hash(tag = 1)] Idle, Swing }
        });
        assert_eq!(
            message,
            "each variant needs `#[state_hash(tag = N)]`, or the enum `#[state_hash(as_u8)]`"
        );
    }

    #[test]
    fn an_as_u8_enum_with_fields_is_refused() {
        let message = refusal(parse_quote! {
            #[state_hash(as_u8)]
            enum Phase { Idle, Swing(u8) }
        });
        assert_eq!(message, "`as_u8` takes an enum of unit variants");
    }

    #[test]
    fn a_field_tag_inside_a_whole_struct_group_is_refused() {
        let message = refusal(parse_quote! {
            #[state_hash(ext = 0xA2)]
            struct State { #[state_hash(ext = 0xA3)] gales: u32 }
        });
        assert_eq!(
            message,
            "a field of a struct that is one extension group takes no `ext` of its own"
        );
    }

    #[test]
    fn an_unknown_option_is_refused() {
        let message = refusal(parse_quote! {
            struct Mana { #[state_hash(rename = "x")] mana: u32 }
        });
        assert_eq!(
            message,
            "expected `ext = TAG`, `default = VALUE` or `skip = \"reason\"`"
        );
    }
}
