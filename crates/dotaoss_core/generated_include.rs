//! Recognize the generated-file includes used by the build and the importer.

use syn::parse::Parser;

pub fn path_is(path: &syn::Path, name: &str) -> bool {
    path.segments
        .last()
        .is_some_and(|segment| segment.ident == name)
}

pub fn out_dir_include(item: &syn::Macro) -> Option<String> {
    if !path_is(&item.path, "include") {
        return None;
    }
    let expression = syn::parse2::<syn::ExprMacro>(item.tokens.clone()).ok()?;
    if !path_is(&expression.mac.path, "concat") {
        return None;
    }
    let arguments = syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated
        .parse2(expression.mac.tokens)
        .ok()?;
    if arguments.len() != 2 {
        return None;
    }
    let syn::Expr::Macro(environment) = &arguments[0] else {
        return None;
    };
    let syn::Expr::Lit(syn::ExprLit {
        lit: syn::Lit::Str(file),
        ..
    }) = &arguments[1]
    else {
        return None;
    };
    (path_is(&environment.mac.path, "env")
        && syn::parse2::<syn::LitStr>(environment.mac.tokens.clone())
            .is_ok_and(|key| key.value() == "OUT_DIR"))
    .then(|| file.value())
}

pub fn generated_item_path(item: &syn::Item) -> Option<String> {
    match item {
        syn::Item::Macro(item) if item.attrs.is_empty() => out_dir_include(&item.mac),
        _ => None,
    }
}

pub fn include_position(file: &syn::File, output: &str) -> Option<usize> {
    file.items.iter().position(|item| {
        generated_item_path(item).is_some_and(|path| path.strip_prefix('/') == Some(output))
    })
}
