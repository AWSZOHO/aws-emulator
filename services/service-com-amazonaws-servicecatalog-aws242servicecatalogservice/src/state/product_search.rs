// SPDX-License-Identifier: CC0-1.0

//! The SEARCH over a catalog's products: what a `Filters` entry selects, what a `SortBy`
//! field orders by, and the product each one reads those values off.
//!
//! The end-user search (`SearchProducts`) and the administrator search
//! (`SearchProductsAsAdmin`) differ in WHICH products they can see — the end user reaches a
//! product only through a launch path, the administrator sees the whole catalog — and in
//! how much of each product they report, never in what a filter key or a sort field MEANS.
//! So the vocabulary of both, and the matching and ordering behind it, live here once:
//! two searches over the same state cannot select or order one product two different ways.
//!
//! Every value matched comes from stored state, read through [`Product`]'s own projections
//! so a search cannot report a product the reads of one product do not.

use std::collections::HashMap;
use std::time::SystemTime;

use crate::ops::types::{ProductViewDetail, ProductViewSummary, PRODUCT_VIEW_FILTER_BY_VALUES};

use super::{product_source, Product};

/// The `ProductViewFilterBy` key whose values are matched against the product view's
/// TEXT rather than against one member of it.
pub const FILTER_BY_FULL_TEXT_SEARCH: &str = "FullTextSearch";

/// The `ProductViewFilterBy` key selecting on `ProductViewSummary$Owner`.
pub const FILTER_BY_OWNER: &str = "Owner";

/// The `ProductViewFilterBy` key selecting on `ProductViewSummary$Type`.
pub const FILTER_BY_PRODUCT_TYPE: &str = "ProductType";

/// The `ProductViewFilterBy` key selecting on the product a product was COPIED FROM.
pub const FILTER_BY_SOURCE_PRODUCT_ID: &str = "SourceProductId";

/// `SortOrder`'s descending value (`smithy_query query="shape" shape="SortOrder"`:
/// `ASCENDING` | `DESCENDING`).
pub const SORT_ORDER_DESCENDING: &str = "DESCENDING";

/// `ProductViewSortBy`'s value ordering by the product's name.
pub const SORT_BY_TITLE: &str = "Title";

/// `ProductViewSortBy`'s value ordering by how many versions the product carries.
pub const SORT_BY_VERSION_COUNT: &str = "VersionCount";

/// The most filter values one search may carry, over all of its keys.
///
/// The model constrains `ProductViewFilters` neither in entries nor in values, and each
/// value is matched against every stored product the search can see — so this is the
/// EMULATOR's bound on the one factor of that product a request chooses freely, and it is
/// checked before any matching runs. Finite and small: more values than a product has
/// matchable attributes cannot narrow a result further.
pub const MAX_FILTER_VALUES: usize = 20;

/// The search terms one request carries, by the product-view attribute each one selects
/// on.
///
/// Built once per request, so the filter map is validated before any product is read and
/// each stored product is matched against the terms rather than against the map.
#[derive(Debug, Default)]
pub struct ProductSearchFilters<'a> {
    /// `FullTextSearch`: matched against the product view's text.
    full_text: Vec<&'a str>,
    /// `Owner`: matched against `ProductViewSummary$Owner`.
    owners: Vec<&'a str>,
    /// `ProductType`: matched against `ProductViewSummary$Type`.
    product_types: Vec<&'a str>,
    /// `SourceProductId`: matched against the products a product's versions were copied
    /// from.
    source_product_ids: Vec<&'a str>,
}

impl<'a> ProductSearchFilters<'a> {
    /// The terms the request's `Filters` map carries, answering the PARAMETER MESSAGE of a
    /// key the model does not admit, or of a request carrying more values than
    /// [`MAX_FILTER_VALUES`] — each caller lifts that message into its own operation's
    /// `InvalidParametersException`.
    ///
    /// `ProductViewFilters` is keyed by `ProductViewFilterBy`
    /// (`smithy_query query="shape" shape="ProductViewFilterBy"`), so a filter under any
    /// other key names no search either operation can run.
    pub fn from_request(
        filters: Option<&'a HashMap<String, Vec<String>>>,
    ) -> Result<Self, String> {
        let mut terms = Self::default();
        let mut count = 0usize;
        for (key, values) in filters.into_iter().flatten() {
            let bucket = match key.as_str() {
                FILTER_BY_FULL_TEXT_SEARCH => &mut terms.full_text,
                FILTER_BY_OWNER => &mut terms.owners,
                FILTER_BY_PRODUCT_TYPE => &mut terms.product_types,
                FILTER_BY_SOURCE_PRODUCT_ID => &mut terms.source_product_ids,
                other => {
                    return Err(format!(
                        "Invalid Filters key {other}: the accepted keys are {}.",
                        PRODUCT_VIEW_FILTER_BY_VALUES.join(", ")
                    ))
                }
            };
            // An empty value selects nothing of its own — every product carries it — so
            // it is dropped rather than widening the result to the whole catalog.
            bucket.extend(
                values
                    .iter()
                    .map(String::as_str)
                    .filter(|value| !value.is_empty()),
            );
            count += values.len();
        }
        if count > MAX_FILTER_VALUES {
            return Err(format!(
                "A search cannot carry more than {MAX_FILTER_VALUES} Filters values."
            ));
        }
        Ok(terms)
    }

    /// Whether `candidate` satisfies every filter this request carries.
    ///
    /// The keys NARROW one another — a product is selected only when each key it carries
    /// matches — and the values under ONE key widen it, because a key names one attribute
    /// and a product carries one value for it: a product matching any value of that key
    /// matches the key.
    pub fn selects(&self, candidate: &ProductCandidate) -> bool {
        // An attribute-keyed filter selects the products whose attribute IS the value;
        // `FullTextSearch` is the one that searches, matching a term that appears
        // ANYWHERE in the product view's text, case-insensitively.
        key_selects(&self.full_text, |term| {
            candidate
                .searchable_text()
                .any(|text| contains_ignoring_case(text, term))
        }) && key_selects(&self.owners, |owner| candidate.product.owner == owner)
            && key_selects(&self.product_types, |product_type| {
                candidate.product.product_type == product_type
            })
            && key_selects(&self.source_product_ids, |source| {
                candidate
                    .source_product_ids()
                    .any(|copied_from| copied_from == source)
            })
    }
}

/// Whether one filter key selects a product: a key carrying no value selects every
/// product (it narrows nothing), and one carrying values selects a product that matches
/// any of them.
fn key_selects(values: &[&str], mut matches: impl FnMut(&str) -> bool) -> bool {
    values.is_empty() || values.iter().any(|value| matches(value))
}

/// Whether `haystack` contains `needle`, ignoring ASCII case.
///
/// A byte-window comparison rather than two lowercased copies: a term is matched against
/// every searchable value of every product the search can see, so matching one allocates
/// nothing and a term longer than the text it is matched against costs nothing at all.
fn contains_ignoring_case(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack
        .as_bytes()
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}

/// One product a search can see, read out of the store so the store's lock is held for
/// the read alone and every match, sort and projection runs outside it.
#[derive(Debug)]
pub struct ProductCandidate {
    /// The stored product itself, so a search reports it through the SAME projections
    /// every read of one product goes through ([`Product::view_summary`],
    /// [`Product::detail`]) rather than through a second rendering of its own.
    product: Product,
}

impl ProductCandidate {
    /// Read one stored product into a candidate.
    pub fn of(product: &Product) -> Self {
        Self {
            product: product.clone(),
        }
    }

    /// The product's id, the one value no two products share: the tie-breaker every
    /// sort falls back on.
    pub fn id(&self) -> &str {
        &self.product.id
    }

    /// This product as the end-user search reports it.
    pub fn summary(&self) -> ProductViewSummary {
        self.product.view_summary()
    }

    /// This product as the administrator search reports it; `now` is what the derived
    /// product `Status` is read at.
    pub fn detail(&self, now: SystemTime) -> ProductViewDetail {
        self.product.detail(now)
    }

    /// The catalog this product came FROM ([`product_source`]), which is what a search's
    /// `ProductType` aggregation groups it under.
    pub fn product_source(&self) -> &'static str {
        product_source(&self.product.product_type)
    }

    /// The vendor a product view carries (`ProductViewSummary$Distributor`), which a
    /// search's `Vendor` aggregation groups it under.
    pub fn distributor(&self) -> Option<&str> {
        self.product.distributor.as_deref()
    }

    /// The text a `FullTextSearch` term is matched against: the product view's own
    /// user-facing text — the name, the owner, the short description and the distributor.
    /// A member the product does not carry contributes nothing.
    fn searchable_text(&self) -> impl Iterator<Item = &str> {
        [
            Some(self.product.name.as_str()),
            Some(self.product.owner.as_str()),
            self.product.short_description.as_deref(),
            self.product.distributor.as_deref(),
        ]
        .into_iter()
        .flatten()
    }

    /// The products this product's versions were copied from, which is what a
    /// `SourceProductId` filter selects on.
    fn source_product_ids(&self) -> impl Iterator<Item = &str> {
        self.product
            .provisioning_artifacts
            .values()
            .filter_map(|artifact| artifact.copied_from.as_ref())
            .map(|lineage| lineage.source_product_id.as_str())
    }

    /// This candidate's value for the sort field `field`, which
    /// [`product_sort_field`] has already been checked to admit.
    ///
    /// One orderable key for every field: `Title` orders by the product's name,
    /// `VersionCount` by how many versions it carries and `CreationDate` by when it was
    /// created — each as a value whose own ordering IS the field's, so one comparison
    /// sorts any of them.
    fn sort_key(&self, field: &str) -> SortKey<'_> {
        match field {
            SORT_BY_TITLE => SortKey::Text(self.product.name.as_str()),
            SORT_BY_VERSION_COUNT => SortKey::Count(self.product.provisioning_artifacts.len()),
            _ => SortKey::Instant(self.product.created_time),
        }
    }
}

/// One product's value for the field a search sorts by.
///
/// A sort compares two candidates' keys for the SAME field, so the variants are never
/// mixed; each one orders the way its own field does — text lexicographically, a count
/// and an instant numerically — rather than through a rendering of it, so `VersionCount`
/// does not order 10 before 9.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum SortKey<'a> {
    Text(&'a str),
    Count(usize),
    Instant(SystemTime),
}

/// The `ProductViewSortBy` field a request names, or `None` for a request that names
/// none — "the sort field. If no value is specified, the results are not sorted".
///
/// Answers the PARAMETER MESSAGE of a value the modelled enum does not admit, which each
/// caller lifts into its own operation's `InvalidParametersException`.
pub fn product_sort_field(sort_by: Option<&str>) -> Result<Option<&str>, String> {
    sort_by
        .filter(|field| !field.is_empty())
        .map(|field| {
            crate::ops::types::PRODUCT_VIEW_SORT_BY_VALUES
                .contains(&field)
                .then_some(field)
                .ok_or_else(|| {
                    format!(
                        "Invalid SortBy {field}: the valid values are {}.",
                        crate::ops::types::PRODUCT_VIEW_SORT_BY_VALUES.join(", ")
                    )
                })
        })
        .transpose()
}

/// Order `matched` by the field `sort_by` names, in the order `sort_order` asks for.
///
/// With no sort field "the results are not sorted": the candidates keep the store's own
/// order (ascending product id), which is stable across calls — what makes a search's page
/// cursor resume exactly where the previous page stopped.
pub fn sort_candidates(
    matched: &mut [ProductCandidate],
    sort_by: Option<&str>,
    sort_order: Option<&str>,
) {
    let Some(field) = sort_by else {
        return;
    };
    matched.sort_by(|left, right| {
        left.sort_key(field)
            .cmp(&right.sort_key(field))
            // Two products that sort equal are ordered by the one value no two of them
            // share, so a page cursor resumes deterministically.
            .then_with(|| left.id().cmp(right.id()))
    });
    if sort_order == Some(SORT_ORDER_DESCENDING) {
        matched.reverse();
    }
}
