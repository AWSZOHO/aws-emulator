// SPDX-License-Identifier: CC0-1.0

//! The member layout the Price List API publishes an offer document in.
//!
//! RULE: a product-offer document is published as JSON TEXT (the `PriceList` member
//! carries each one as a string of media type `application/json`), so the ORDER an object
//! of it states its members in is part of the published document and not a formatting
//! choice of whoever renders it. The order the API publishes is neither the order the
//! service states a member in nor the names sorted: an object's members are laid out
//! across the same hash TABLE a submitted map's entries are stated from
//! ([`service_common::submitted_collections::map_entry_table_buckets`],
//! [`service_common::submitted_collections::map_entry_bucket`]) — sixteen buckets doubling
//! past three quarters full, the bucket being the low bits of the member name's string
//! hash folded by its own high half — and the object is written back bucket by bucket.
//! Two members that share a bucket are written in the order the service stated them,
//! which is the order its chain was filled in.
//!
//! So a published object's member order is a function of its member NAMES and the number
//! of them, which this module renders: every object of an offer document is BUILT here in
//! the order the service states its members and WRITTEN in the order the API publishes
//! them. A client that caches, diffs or hashes the document text therefore reads the same
//! bytes from this catalog as from the published price list.

use std::collections::BTreeMap;

use service_common::submitted_collections::{map_entry_bucket, map_entry_table_buckets};

/// One JSON object of an offer document: its members in the order the service states
/// them, each value already rendered as JSON text.
///
/// Built by stating members in order ([`Self::string`], [`Self::object`],
/// [`Self::empty_array`]) and rendered by [`Self::text`].
pub(super) struct PublishedObject {
    /// `(member name, member value as JSON text)`, in the order they were stated.
    members: Vec<(String, String)>,
}

impl PublishedObject {
    /// An object with no members yet.
    pub(super) fn new() -> Self {
        Self {
            members: Vec::new(),
        }
    }

    /// State a member whose value is a string.
    #[must_use]
    pub(super) fn string(self, name: &str, value: &str) -> Self {
        self.member(name, json_string(value))
    }

    /// State a member whose value is another object.
    #[must_use]
    pub(super) fn object(self, name: &str, value: &PublishedObject) -> Self {
        self.member(name, value.text())
    }

    /// State a member whose value is an empty array — the form the API publishes a
    /// dimension's `appliesTo` in.
    #[must_use]
    pub(super) fn empty_array(self, name: &str) -> Self {
        self.member(name, "[]".to_string())
    }

    /// State a member whose value is already rendered JSON text.
    ///
    /// A name stated twice keeps the position it was first stated at and takes the later
    /// value, as the table a published object is read back from holds one entry per name.
    #[must_use]
    fn member(mut self, name: &str, value: String) -> Self {
        match self
            .members
            .iter_mut()
            .find(|(stated, _)| stated == name)
        {
            Some((_, held)) => *held = value,
            None => self.members.push((name.to_string(), value)),
        }
        self
    }

    /// The object as the API publishes it: compact JSON, its members in published order.
    pub(super) fn text(&self) -> String {
        let buckets = map_entry_table_buckets(self.members.len());
        let mut order: Vec<&(String, String)> = self.members.iter().collect();
        // A STABLE sort, so two members that share a bucket keep the order they were
        // stated in — which is the order that bucket's chain was filled in.
        order.sort_by_key(|(name, _)| map_entry_bucket(name, buckets));
        let mut text = String::from("{");
        for (position, (name, value)) in order.iter().enumerate() {
            if position > 0 {
                text.push(',');
            }
            text.push_str(&json_string(name));
            text.push(':');
            text.push_str(value);
        }
        text.push('}');
        text
    }
}

/// A product's `attributes` object: every attribute it publishes, stated in the order
/// the price list publishes a product's attributes in.
///
/// The attributes that IDENTIFY an offer — the service, where it is sold, what it prices
/// and how that usage is billed — are published first, in the order
/// [`PUBLISHED_ATTRIBUTE_SEQUENCE`] names, and every further attribute of the product
/// after them in name order. That is the order the service states them in, which is what
/// decides the published order of two attributes that share a table slot.
pub(super) fn attributes_object(attributes: &BTreeMap<String, String>) -> PublishedObject {
    let mut object = PublishedObject::new();
    for name in PUBLISHED_ATTRIBUTE_SEQUENCE {
        if let Some(value) = attributes.get(*name) {
            object = object.string(name, value);
        }
    }
    // `attributes` is keyed in name order, so what is left is stated in name order.
    for (name, value) in attributes {
        if !PUBLISHED_ATTRIBUTE_SEQUENCE.contains(&name.as_str()) {
            object = object.string(name, value);
        }
    }
    object
}

/// The attributes the price list publishes FIRST for a product, in that order: the
/// service it belongs to, where it is sold, what it prices, and how the usage it prices
/// is billed. An attribute a product does not carry is skipped, and anything the product
/// carries beyond this list is published after it.
///
/// Source: the published offer document itself. The model types a `PriceList` element
/// only as text of media type `application/json`
/// (`smithy_query(query="shape",shape="PriceListJsonItems")`), so it states nothing about
/// which attributes a product publishes or in what order it states them; the published
/// price list is what does.
const PUBLISHED_ATTRIBUTE_SEQUENCE: &[&str] = &[
    "servicecode",
    "location",
    "locationType",
    "instanceType",
    "currentGeneration",
    "instanceFamily",
    "vcpu",
    "physicalProcessor",
    "clockSpeed",
    "memory",
    "storage",
    "networkPerformance",
    "processorArchitecture",
    "tenancy",
    "operatingSystem",
    "licenseModel",
    "usagetype",
    "operation",
    "availabilityzone",
];

/// A string as JSON text, escaped the way the published document escapes it.
fn json_string(value: &str) -> String {
    ::serde_json::Value::String(value.to_string()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The published order of an object's members is a function of the NAMES it states
    /// and how many there are, not of the order they were stated in.
    ///
    /// The rows are the objects a published offer document is built of, each stated the
    /// way the renderer states it, against the order the price list publishes them in.
    #[test]
    fn an_object_is_published_in_the_layout_its_member_names_give_it() {
        let usage_dimension = PublishedObject::new()
            .string("unit", "Hrs")
            .string("description", "a rate")
            .empty_array("appliesTo")
            .string("rateCode", "SKU.TERM.RATE")
            .string("beginRange", "0")
            .string("endRange", "Inf")
            .object(
                "pricePerUnit",
                &PublishedObject::new().string("USD", "0.0052000000"),
            );
        let fee_dimension = PublishedObject::new()
            .string("unit", "Quantity")
            .string("description", "Upfront Fee")
            .empty_array("appliesTo")
            .string("rateCode", "SKU.TERM.FEE")
            .object("pricePerUnit", &PublishedObject::new().string("USD", "123"));
        let term = PublishedObject::new()
            .string("sku", "SKU")
            .string("offerTermCode", "TERM")
            .string("effectiveDate", "2026-10-01T00:00:00Z")
            .object("termAttributes", &PublishedObject::new())
            .object("priceDimensions", &PublishedObject::new());
        let document = PublishedObject::new()
            .object("product", &PublishedObject::new())
            .string("serviceCode", "AmazonEC2")
            .object("terms", &PublishedObject::new())
            .string("version", "20261001000000")
            .string("publicationDate", "2026-10-01T00:00:00Z");
        let rows: &[(&str, &PublishedObject, &[&str])] = &[
            (
                "a usage dimension",
                &usage_dimension,
                &[
                    "unit",
                    "endRange",
                    "description",
                    "appliesTo",
                    "rateCode",
                    "beginRange",
                    "pricePerUnit",
                ],
            ),
            (
                "a one-off fee dimension",
                &fee_dimension,
                &["unit", "description", "appliesTo", "rateCode", "pricePerUnit"],
            ),
            (
                "an offer term",
                &term,
                &[
                    "priceDimensions",
                    "sku",
                    "effectiveDate",
                    "offerTermCode",
                    "termAttributes",
                ],
            ),
            (
                "an offer document",
                &document,
                &[
                    "product",
                    "serviceCode",
                    "terms",
                    "version",
                    "publicationDate",
                ],
            ),
        ];
        for (case, object, published) in rows {
            let text = object.text();
            let names: Vec<&str> = published.to_vec();
            let positions: Vec<usize> = names
                .iter()
                .map(|name| {
                    text.find(&format!("\"{name}\":"))
                        .unwrap_or_else(|| panic!("case {case}: {name} is published in {text}"))
                })
                .collect();
            let mut sorted = positions.clone();
            sorted.sort_unstable();
            assert_eq!(
                positions, sorted,
                "case {case}: expected the members published in the order {names:?}, got \
                 {text}"
            );
        }
    }

    /// An object is laid out across a table as wide as its member COUNT makes it, so one
    /// member more than a table holds is written back from twice as many buckets.
    #[test]
    fn an_object_outgrows_its_table_past_three_quarters_full() {
        // Each row is (members, buckets): the widths the document's own objects are
        // written from — a dimension and a term from the first table, a product's whole
        // attribute inventory from a grown one.
        let rows: &[(usize, usize)] = &[(5, 16), (12, 16), (13, 32), (24, 32), (25, 64), (37, 64)];
        for (members, buckets) in rows.iter().copied() {
            assert_eq!(
                map_entry_table_buckets(members),
                buckets,
                "case {members} members: expected a table of {buckets} buckets, got {}",
                map_entry_table_buckets(members)
            );
        }
    }
}
