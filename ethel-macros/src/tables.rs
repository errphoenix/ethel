use proc_macro::TokenStream;
use quote::{ToTokens, format_ident, quote};

use crate::{
    ParseResult, expr_literal_or_err, get_attribute, has_attribute, has_attribute_take, parse_err,
    take_attribute,
};

pub fn derive_table_impl(input: TokenStream) -> TokenStream {
    let input = syn::parse_macro_input!(input as syn::DeriveInput);
    let struc_name = &input.ident;
    let struc_vis = &input.vis;
    let mut rows = Vec::new();
    match input.data {
        syn::Data::Struct(struc) => {
            let fields = struc.fields;
            let parse = fields.iter().try_for_each::<_, ParseResult<()>>(|fld| {
                rows.push(parse_field_row(fld.clone())?);
                Ok(())
            });
            if let Err(err) = parse {
                return err;
            }
        }
        _ => {
            return syn::Error::new_spanned(input, "`Table` can only be derived on `struct`s")
                .to_compile_error()
                .into();
        }
    }
    table_impl(struc_name, struc_vis, &rows).into()
}

#[derive(Clone)]
struct Row {
    vis: syn::Visibility,
    ty: syn::Type,
    name: syn::Ident,
    is_copy: bool,
}

fn parse_field_row(field: syn::Field) -> ParseResult<Row> {
    let mut ident = field
        .ident
        .clone()
        .ok_or(parse_err(&field, "tuple structs are unsupported"))?;
    let vis = field.vis.clone();
    let ty = field.ty.clone();
    let is_copy = !has_attribute(&field.attrs, "borrowed");

    if let Some(attr_rename) = get_attribute(&field.attrs, "rename") {
        let expr_result = attr_rename.parse_args::<syn::Expr>();
        match expr_result {
            Ok(expr) => {
                let new_name = expr_literal_or_err(&expr, "rename value must be a string literal")?;
                if let syn::Lit::Str(str) = &new_name.lit {
                    ident = format_ident!("{}", str.value());
                } else {
                    return Err(parse_err(
                        &new_name.lit,
                        "rename value must be a string literal",
                    ));
                }
            }
            Err(err) => return Err(parse_err(attr_rename, err)),
        }
    }

    Ok(Row {
        vis,
        ty,
        is_copy,
        name: ident,
    })
}

fn table_impl(item: &syn::Ident, vis: &syn::Visibility, rows: &[Row]) -> proc_macro2::TokenStream {
    let table_name = format_ident!("{}Table", item);
    let table_sign = format_ident!("{}Signature", item);
    let item_ref = format_ident!("{}Ref", item);
    let item_mut = format_ident!("{}Mut", item);

    let row_names: Vec<_> = rows.iter().cloned().map(|row| row.name).collect();
    let row_types: Vec<_> = rows.iter().cloned().map(|row| row.ty).collect();

    let RowsImpl {
        getters: rows_getters,
        own_impl: rows_own_impl,
    } = rows_impl(rows, &table_sign);

    quote! {
        #[derive(Debug)]
        #vis struct #item_ref<'rows> {
            #(
                pub #row_names: &'rows #row_types
            ),*
        }
        impl<'rows> #item_ref<'rows> {
            fn to_owned(&self) -> #item {
                #item {
                    #rows_own_impl
                }
            }
        }

        #[derive(Debug)]
        #vis struct #item_mut<'rows> {
            #(
                pub #row_names: &'rows mut #row_types
            ),*
        }
        impl<'rows> #item_mut<'rows> {
            fn to_owned(&self) -> #item {
                #item {
                    #rows_own_impl
                }
            }
        }

        #[derive(Debug, Clone)]
        #vis struct #table_name {
            /// index with IndirectIndex, get real index in data vecs
            indices: Vec<ethel::state::data::DirectIndex>,
            /// freed slots stack
            free: Vec<ethel::state::data::IndirectIndex>,
            /// reverse-id map, parallel to other data vecs
            pub handles: Vec<ethel::state::data::IndirectIndex>,

            #(
                pub #row_names: Vec<#row_types>,
            )*
        }
        impl Default for #table_name {
            fn default() -> Self {
                Self::new()
            }
        }
        impl ethel::state::data::SparseSlot for #table_name {
            fn slots_map(&self) -> &Vec<ethel::state::data::DirectIndex> {
                &self.indices
            }

            fn slots_map_mut(&mut self) -> &mut Vec<ethel::state::data::DirectIndex> {
                &mut self.indices
            }

            fn free_list(&self) -> &Vec<ethel::state::data::IndirectIndex> {
                &self.free
            }

            fn free_list_mut(&mut self) -> &mut Vec<ethel::state::data::IndirectIndex> {
                &mut self.free
            }
        }
        impl ethel::state::data::Column<#item> for #table_name {
            fn len(&self) -> usize {
                self.handles.len()
            }
            fn size(&self) -> usize {
                self.indices.len()
            }

            fn free(&mut self, slot: ethel::state::data::IndirectIndex) {
                if slot.as_int() == 0 {
                    panic!("slot 0 is reserved for degenerate elements and must not be freed");
                }

                let contiguous_slot = self.indices[slot.as_index()];
                if !contiguous_slot.related_to_indirect(&slot) || contiguous_slot.as_int() == 0 {
                    return;
                }

                let contiguous_index = contiguous_slot.as_index();
                let last_index = self.handles.len() - 1;

                let Some(&last_owner) = self.handles.last() else { return };

                let last_owner = *self.handles.last().unwrap();

                self.indices[slot.as_index()] = contiguous_slot.next_generation();

                // do not reassign slot if we are freeing last
                if contiguous_index != last_index {
                    self.indices[last_owner.as_index()] = ethel::state::data::DirectIndex::from_index(
                        contiguous_index,
                        last_owner.generation(),
                    );
                }

                self.handles.swap_remove(contiguous_index);
                #(
                    self.#row_names.swap_remove(contiguous_index);
                )*
                self.free.push(slot.next_generation());
            }

            fn insert<V: Into<#item>>(&mut self, item: V) -> ethel::state::data::IndirectIndex {
                use ethel::state::data::SparseSlot;

                let item = item.into();
                let index = self.next_slot_index();
                let head = self.handles.len();

                self.indices[index.as_index()] = ethel::state::data::DirectIndex::from_index(head, index.generation());
                self.handles.push(index);
                #(
                    self.#row_names.push(item.#row_names);
                )*
                index
            }
        }
        #[allow(unused)]
        impl #table_name {
            pub fn new() -> Self {
                Self {
                    indices: vec![ethel::state::data::DirectIndex::default()],
                    handles: vec![ethel::state::data::IndirectIndex::default()],
                    free: Vec::new(),
                    #(
                        #row_names: vec![Default::default()],
                    )*
                }
            }

            pub fn with_capacity(capacity: usize) -> Self {
                let mut indices = Vec::with_capacity(capacity);
                let mut handles = Vec::with_capacity(capacity);
                indices.push(ethel::state::data::DirectIndex::default());
                handles.push(ethel::state::data::IndirectIndex::default());
                #(
                    let mut #row_names = Vec::with_capacity(capacity);
                    #row_names.push(Default::default());
                )*

                Self {
                    indices,
                    handles,
                    free: Vec::new(),
                    #(
                        #row_names,
                    )*
                }
            }

            pub fn clear(&mut self) {
                self.indices.resize(1, ethel::state::data::DirectIndex::default());
                self.handles.resize(1, ethel::state::data::IndirectIndex::default());
                #(
                    self.#row_names.resize(1, Default::default());
                )*
                self.free.clear();
            }

            /// Returns the "reverse map" for the handle of each element.
            ///
            /// Each handle at position `i` corresponds in parallel to each
            /// element at position `i` in all data rows.
            ///
            /// The value of this handle is the indirect index of that element
            /// across all rows of the same index `i`.
            pub fn handles(&self) -> &[ethel::state::data::IndirectIndex] {
                &self.handles
            }

            /// Returns the "reverse map" for owner indices.
            ///
            /// Each handle at position `i` corresponds in parallel to each
            /// element at position `i` in all data rows.
            ///
            /// The value of this handle is the indirect index of that element
            /// across all rows of the same index `i`.
            pub fn handles_view(&self) -> ethel::state::data::table::SoloView<'_, #table_sign, ethel::state::data::IndirectIndex> {
                ethel::state::data::table::SoloView {
                    alpha: &self.handles[1..],
                    _definition: std::marker::PhantomData,
                }
            }

            pub fn split(&self) -> (
                #(
                    ethel::state::data::table::SoloView<'_, #table_sign, #row_types>,
                )*
            ) {
                (
                    #(
                        ethel::state::data::table::SoloView {
                            alpha: &self.#row_names[1..],
                            _definition: std::marker::PhantomData,
                        },
                    )*
                )
            }

            pub fn split_mut(&mut self) -> (
                #(
                    ethel::state::data::table::SoloViewMut<'_, #table_sign, #row_types>,
                )*
            ) {
                (
                    #(
                        ethel::state::data::table::SoloViewMut {
                            alpha: &mut self.#row_names[1..],
                            _definition: std::marker::PhantomData,
                        },
                    )*
                )
            }

            pub fn split_range<Range>(&self, range: Range) -> (
                #(
                    ethel::state::data::table::SoloView<'_, #table_sign, #row_types>,
                )*

            )
                where Range: Clone + Copy
                    #(
                        + std::slice::SliceIndex<[#row_types], Output = [#row_types]>
                    )*
            {
                (
                    #(
                        ethel::state::data::table::SoloView {
                            alpha: &self.#row_names[range],
                            _definition: std::marker::PhantomData,
                        },
                    )*
                )
            }

            pub fn split_mut_range<Range>(&mut self, range: Range) -> (
                #(
                    ethel::state::data::table::SoloViewMut<'_, #table_sign, #row_types>,
                )*

            )
                where Range: Clone + Copy
                    #(
                        + std::slice::SliceIndex<[#row_types], Output = [#row_types]>
                    )*
            {
                (
                    #(
                        ethel::state::data::table::SoloViewMut {
                            alpha: &mut self.#row_names[range],
                            _definition: std::marker::PhantomData,
                        },
                    )*
                )
            }

            #vis fn item_ref<'rows>(&'rows self, indirect: ethel::state::data::IndirectIndex) -> #item_ref<'rows> {
                use ethel::state::data::Column;
                let direct = self.solve(indirect).as_index();
                #item_ref {
                    #(
                        #row_names: &self.#row_names[direct]
                    ),*
                }
            }
            #vis fn item_mut<'rows>(&'rows mut self, indirect: ethel::state::data::IndirectIndex) -> #item_mut<'rows> {
                use ethel::state::data::Column;
                let direct = self.solve(indirect).as_index();
                #item_mut {
                    #(
                        #row_names: &mut self.#row_names[direct]
                    ),*
                }
            }
            #vis fn item_ref_unchecked<'rows>(&'rows self, indirect: ethel::state::data::IndirectIndex) -> #item_ref<'rows> {
                use ethel::state::data::Column;
                let direct = self.solve(indirect).as_index();
                #item_ref {
                    #(
                        #row_names: unsafe { self.#row_names.get_unchecked(direct) }
                    ),*
                }
            }
            #vis fn item_mut_unchecked<'rows>(&'rows mut self, indirect: ethel::state::data::IndirectIndex) -> #item_mut<'rows> {
                use ethel::state::data::Column;
                let direct = unsafe { self.solve_unchecked(indirect) }.as_index();
                #item_mut {
                    #(
                        #row_names: unsafe { self.#row_names.get_unchecked_mut(direct) }
                    ),*
                }
            }

            #vis fn free_item(&mut self, indirect: ethel::state::data::IndirectIndex) -> #item {
                use ethel::state::data::Column;
                let direct = self.solve(indirect).as_index();
                let item = #item {
                    #(
                        #row_names: std::mem::take(&mut self.#row_names[direct])
                    ),*
                };
                self.free(indirect);
                item
            }

            #rows_getters
        }

        #[derive(Clone, Debug, Default)]
        pub struct #table_sign(
            (
                #(#row_types),*
            )
        );
        impl From<(#(#row_types),*)> for #table_sign {
            fn from(value: (#(#row_types),*)) -> #table_sign {
                #table_sign(value)
            }
        }
        impl From<#table_sign> for #item {
            fn from(#table_sign((#( #row_names ),*)): #table_sign) -> #item {
                #item {
                    #(#row_names),*
                }
            }
        }
        impl From<(#(#row_types),*)> for #item {
            fn from(value: (#(#row_types),*)) -> #item {
                let sign: #table_sign = value.into();
                sign.into()
            }
        }
    }
}

struct RowsImpl {
    getters: proc_macro2::TokenStream,
    own_impl: proc_macro2::TokenStream,
}

fn rows_impl(rows: &[Row], table_sign: &syn::Ident) -> RowsImpl {
    let row_names: Vec<_> = rows.iter().cloned().map(|row| row.name).collect();
    let row_types: Vec<_> = rows.iter().cloned().map(|row| row.ty).collect();

    let row_name_slice: Vec<_> = row_names
        .iter()
        .map(|row| format_ident!("{row}_slice"))
        .collect();
    let row_name_mut_slice: Vec<_> = row_names
        .iter()
        .map(|row| format_ident!("{row}_mut_slice"))
        .collect();
    let row_name_view: Vec<_> = row_names
        .iter()
        .map(|row| format_ident!("{row}_view"))
        .collect();
    let row_name_mut_view: Vec<_> = row_names
        .iter()
        .map(|row| format_ident!("{row}_mut_view"))
        .collect();
    let row_name_view_range: Vec<_> = row_names
        .iter()
        .map(|row| format_ident!("{row}_view_range"))
        .collect();
    let row_name_mut_view_range: Vec<_> = row_names
        .iter()
        .map(|row| format_ident!("{row}_mut_view_range"))
        .collect();

    let mut getters = quote! {
        #(
            pub fn #row_name_slice(&self) -> &[#row_types] {
                &self.#row_names
            }

            pub fn #row_name_mut_slice(&mut self) -> &mut [#row_types] {
                &mut self.#row_names
            }

            pub fn #row_name_view(&self) -> ethel::state::data::table::SoloView<'_, #table_sign, #row_types> {
                ethel::state::data::table::SoloView {
                    alpha: &self.#row_names[1..],
                    _definition: std::marker::PhantomData,
                }
            }

            pub fn #row_name_mut_view(&mut self) -> ethel::state::data::table::SoloViewMut<'_, #table_sign, #row_types> {
                ethel::state::data::table::SoloViewMut {
                    alpha: &mut self.#row_names[1..],
                    _definition: std::marker::PhantomData,
                }
            }

            pub fn #row_name_view_range<Range>(&self, range: Range) -> ethel::state::data::table::SoloView<'_, #table_sign, #row_types>
                where Range: std::slice::SliceIndex<[#row_types], Output = [#row_types]>
            {
                ethel::state::data::table::SoloView {
                    alpha: &self.#row_names[range],
                    _definition: std::marker::PhantomData,
                }
            }

            pub fn #row_name_mut_view_range<Range>(&mut self, range: Range) -> ethel::state::data::table::SoloViewMut<'_, #table_sign, #row_types>
                where Range: std::slice::SliceIndex<[#row_types], Output = [#row_types]>
            {
                ethel::state::data::table::SoloViewMut {
                    alpha: &mut self.#row_names[range],
                    _definition: std::marker::PhantomData,
                }
            }
        )*
    };

    getters.extend(rows.iter().map(
        |Row {
             vis,
             ty,
             name,
             is_copy,
         }| {
            let name_owned = format_ident!("{name}_owned");
            let borrow_name = format_ident!("borrow_{name}");
            let borrow_name_mut = format_ident!("borrow_{name}_mut");
            let get_copy = quote! {
                #vis fn #name(&self, indirect: ethel::state::data::IndirectIndex) -> #ty {
                    use ethel::state::data::Column;
                    let direct = self.solve(indirect);
                    self.#name[direct.as_index()]
                }
            };
            let get_clone = quote! {
                #vis fn #name_owned(&self, indirect: ethel::state::data::IndirectIndex) -> #ty {
                    use ethel::state::data::Column;
                    let direct = self.solve(indirect);
                    self.#name[direct.as_index()].clone()
                }
            };
            let get_borrowed = quote! {
                #vis fn #borrow_name(&self, indirect: ethel::state::data::IndirectIndex) -> &#ty {
                    use ethel::state::data::Column;
                    let direct = self.solve(indirect);
                    &self.#name[direct.as_index()]
                }

                #vis fn #borrow_name_mut(&mut self, indirect: ethel::state::data::IndirectIndex) -> &mut #ty {
                    use ethel::state::data::Column;
                    let direct = self.solve(indirect);
                    &mut self.#name[direct.as_index()]
                }
            };

            if *is_copy {
                quote! { #get_copy }
            } else {
                quote! {
                    #get_clone
                    #get_borrowed
                }
            }
        },
    ));

    let mut own_impl = quote! {};
    own_impl.extend(rows.iter().map(|Row { name, is_copy, .. }| {
        if *is_copy {
            quote! {
                #name: *(self.#name),
            }
        } else {
            quote! {
                #name: self.#name.clone(),
            }
        }
    }));

    RowsImpl { getters, own_impl }
}
