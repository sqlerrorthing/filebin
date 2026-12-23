use proc_macro::TokenStream;
use quote::quote;
use syn::parse::Nothing;
use syn::{
    Attribute, ItemTrait, Meta, Result, ReturnType, TraitItem, TraitItemFn, Type, TypeParamBound,
    parse_macro_input, parse_quote,
};

/// Defines a service trait, which is also implemented for `&T`, `Box<T>` and `Arc<T>`.
///
/// * The trait requires `Send + Sync + Debug + 'static`, its associated types require
///   `Send + Sync`, and the `Error` type must also be an error
/// * Futures of `async` methods are `Send`
/// * Use `#[result]` to wrap return value into `Result<..., Self::Error>`
/// * Use `#[result(Err)]` where `Err` is your business error,
///   and it will wrap it in `Result<..., ServiceError<Err, Self::Error>>`
#[proc_macro_attribute]
pub fn service(attr: TokenStream, item: TokenStream) -> TokenStream {
    parse_macro_input!(attr as Nothing);
    let mut item = parse_macro_input!(item as ItemTrait);

    match expand(&mut item) {
        Ok(()) => quote!(#item).into(),
        Err(e) => e.into_compile_error().into(),
    }
}

fn expand(item: &mut ItemTrait) -> Result<()> {
    item.attrs
        .push(parse_quote!(#[::service::auto_impl::auto_impl(&, Box, Arc)]));

    item.supertraits.extend::<[TypeParamBound; 4]>([
        parse_quote!(Send),
        parse_quote!(Sync),
        parse_quote!(::core::fmt::Debug),
        parse_quote!('static),
    ]);

    for item in &mut item.items {
        match item {
            TraitItem::Type(ty) => {
                ty.bounds
                    .extend::<[TypeParamBound; 2]>([parse_quote!(Send), parse_quote!(Sync)]);

                if ty.ident == "Error" {
                    ty.bounds.extend::<[TypeParamBound; 2]>([
                        parse_quote!(::core::error::Error),
                        parse_quote!('static),
                    ]);
                }
            }
            TraitItem::Fn(method) => expand_method(method)?,
            _ => {}
        }
    }

    Ok(())
}

fn expand_method(method: &mut TraitItemFn) -> Result<()> {
    let mut output: Type = match &method.sig.output {
        ReturnType::Default => parse_quote!(()),
        ReturnType::Type(_, ty) => (**ty).clone(),
    };

    if let Some(attr) = take_result_attr(&mut method.attrs) {
        let error: Type = match attr.meta {
            Meta::Path(_) => parse_quote!(Self::Error),
            _ => {
                let business: Type = attr.parse_args()?;
                parse_quote!(::service::error::ServiceError<#business, Self::Error>)
            }
        };

        output = parse_quote!(::core::result::Result<#output, #error>);
    }

    if method.sig.asyncness.take().is_some() {
        output = parse_quote!(impl ::core::future::Future<Output = #output> + Send);
    }

    method.sig.output = parse_quote!(-> #output);
    Ok(())
}

fn take_result_attr(attrs: &mut Vec<Attribute>) -> Option<Attribute> {
    let index = attrs.iter().position(|a| a.path().is_ident("result"))?;
    Some(attrs.remove(index))
}
