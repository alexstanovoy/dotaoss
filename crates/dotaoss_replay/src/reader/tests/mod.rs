mod clock;
mod errors;
mod fixtures;
mod streaming;

#[test]
fn replay_status_exposes_facts_without_player_text() {
    let source = include_str!("../../reader.rs");
    let file = syn::parse_file(source).expect("valid replay module");
    let block = file
        .items
        .iter()
        .find_map(|item| {
            let syn::Item::Impl(implementation) = item else {
                return None;
            };
            implementation.items.iter().find_map(|item| {
                let syn::ImplItem::Fn(method) = item else {
                    return None;
                };
                (method.sig.ident == "status").then_some(&method.block)
            })
        })
        .expect("the replay status method");
    assert!(
        !quote::quote!(#block).to_string().contains('"'),
        "replay status exposes facts; its words belong to clients"
    );
}
