//! Lightweight declaration macros for tests. They only wire up a `TestApp` with a seed and
//! the screen's generated app type; no hidden behavior.

use proc_macro::TokenStream;
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::{parse_macro_input, Ident, ItemFn, LitInt, LitStr, Token};

struct TestArgs {
    screen: Option<String>,
    seed: u64,
}

impl Parse for TestArgs {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut screen = None;
        let mut seed = 7u64;
        while !input.is_empty() {
            let key: Ident = input.parse()?;
            input.parse::<Token![=]>()?;
            match key.to_string().as_str() {
                "screen" => {
                    let lit: LitStr = input.parse()?;
                    screen = Some(lit.value());
                }
                "seed" => {
                    let lit: LitInt = input.parse()?;
                    seed = lit.base10_parse()?;
                }
                other => {
                    return Err(syn::Error::new(
                        key.span(),
                        format!("unknown attribute `{other}` (expected `screen` or `seed`)"),
                    ))
                }
            }
            if input.peek(Token![,]) {
                input.parse::<Token![,]>()?;
            }
        }
        Ok(Self { screen, seed })
    }
}

/// ```ignore
/// #[trel::test(screen = "Tasks", seed = 7)]
/// fn creates_task(app: &mut TestApp) { ... }
/// ```
///
/// Expands to a `#[test]` that builds `TestApp::new::<TasksTestApp>(seed)` and calls the
/// original body. The test module must import the generated alias (e.g.
/// `use tasks_app::TasksTestApp;`).
#[proc_macro_attribute]
pub fn test(attr: TokenStream, item: TokenStream) -> TokenStream {
    let args = parse_macro_input!(attr as TestArgs);
    let func = parse_macro_input!(item as ItemFn);
    let Some(screen) = args.screen else {
        return syn::Error::new(
            proc_macro2::Span::call_site(),
            "#[trel::test] requires `screen = \"<Screen>\"` (and optional `seed = N`)",
        )
        .to_compile_error()
        .into();
    };
    let alias = Ident::new(
        &format!("{screen}TestApp"),
        proc_macro2::Span::call_site(),
    );
    let seed = args.seed;
    let attrs = &func.attrs;
    let vis = &func.vis;
    let name = &func.sig.ident;
    let block = &func.block;

    quote! {
        #(#attrs)*
        #[test]
        #vis fn #name() {
            #[allow(unused_variables, unused_mut)]
            fn __trel_body(app: &mut ::trel::test::TestApp) #block
            let mut app = ::trel::test::TestApp::new::<#alias>(#seed);
            __trel_body(&mut app);
        }
    }
    .into()
}
