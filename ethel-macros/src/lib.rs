#![allow(unused)]

use proc_macro::TokenStream;

mod tables;

#[proc_macro_derive(Table, attributes(rename, borrowed))]
pub fn derive_table(input: TokenStream) -> TokenStream {
    tables::derive_table_impl(input)
}

type ParseResult<T> = Result<T, TokenStream>;

fn parse_err(item: impl quote::ToTokens, err: impl std::fmt::Display) -> TokenStream {
    syn::Error::new_spanned(item, err).to_compile_error().into()
}

fn get_attribute<'attr>(
    attribs: &'attr [syn::Attribute],
    ident_path_str: &str,
) -> Option<&'attr syn::Attribute> {
    attribs
        .iter()
        .find(|attr| attr.path().is_ident(ident_path_str))
}

fn has_attribute(attribs: &[syn::Attribute], ident_path_str: &str) -> bool {
    get_attribute(attribs, ident_path_str).is_some()
}
fn has_attribute_take(attribs: &mut Vec<syn::Attribute>, ident_path_str: &str) -> bool {
    take_attribute(attribs, ident_path_str).is_some()
}

fn take_attribute(
    attribs: &mut Vec<syn::Attribute>,
    ident_path_str: &str,
) -> Option<syn::Attribute> {
    let mut out = None;
    attribs.retain(|attr| {
        if attr.path().is_ident(ident_path_str) {
            out = Some(attr.clone());
            false
        } else {
            true
        }
    });
    out
}

fn take_attribute_or_err(
    attribs: &mut Vec<syn::Attribute>,
    ident_path_str: &str,
    err: &str,
) -> ParseResult<syn::Attribute> {
    take_attribute(attribs, ident_path_str).ok_or_else(|| parse_err("attributes", err))
}

fn expr_literal_or_err<'ex>(expr: &'ex syn::Expr, err: &str) -> ParseResult<&'ex syn::ExprLit> {
    match expr {
        syn::Expr::Lit(expr_lit) => Ok(expr_lit),
        not_it => Err(parse_err(not_it, err)),
    }
}

fn expr_literal(expr: &syn::Expr) -> Option<&syn::ExprLit> {
    expr_literal_or_err(expr, "").ok()
}
