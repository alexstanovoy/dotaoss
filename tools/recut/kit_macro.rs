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
