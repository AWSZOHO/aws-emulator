// SPDX-License-Identifier: CC0-1.0

//! WHOSE channels a catalog record publishes: the support and instruction `resources` it carries
//! and the `sellerEngagements` it offers a buyer.
//!
//! The rule under test: `ResourceType` declares `MANUFACTURER_SUPPORT` ("Support information from
//! the seller") and `MANUFACTURER_INSTRUCTIONS` ("Usage instructions from the seller"), and a
//! `SellerEngagement` is "[a] way you can engage with the seller of a product"
//! (`smithy_query(query="shape",shape="ResourceType,SellerEngagement")`). So what a record
//! publishes beside its own content follows the SELLER that published it: every record of one
//! seller reports that seller's channels — the same `(resourceType, contentType, displayName)`
//! kinds in the same order and the same engagement types — while each record publishes them at
//! addresses of its OWN, and the catalog holds sellers whose channel sets differ in kind, in
//! classification and in length. A read that answered another record's row would hand back
//! another seller's channels, and a projection that derived a fixed list per response would hand
//! every record the same ones.
//!
//! [`crate::record_carried_content`] pins that one record reports the `resourceType` and
//! `contentType` its stored resource IS, and [`crate::catalog_record_breadth`] that the catalog as
//! a whole covers every modelled resource type and content format. What neither covers is the
//! grouping — that the set a record reports is its own SELLER's, the same across that seller's
//! records and different from another seller's — which is what makes a substituted record
//! detectable from the wire.
//!
//! Every request goes through the `MultiServiceRouter`, so the protocol, the routing table and the
//! handlers are exercised end to end, over `SearchListings` -> `GetListing` -> `GetProduct`.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::catalog_drilldown::{array, ok, products_of, router, text, whole_catalog};

/// The channels one record publishes: each resource as the `(resourceType, contentType,
/// displayName)` it reports and each engagement as its `engagementType`, both in the order the
/// record reports them.
type Channels = (Vec<(String, String, String)>, Vec<String>);

/// The `sellerProfileId` the record names in `member` — `publisher` for a listing, `manufacturer`
/// for a product, both a `SellerInformation`
/// (`smithy_query(query="shape",shape="SellerInformation")`).
fn seller_of(record: &Value, member: &str) -> String {
    record
        .get(member)
        .map(|seller| text(seller, "sellerProfileId"))
        .unwrap_or_default()
}

/// The channels `record` publishes, beside the addresses among them a client DEREFERENCES: the
/// `LINK` resources and the engagement forms, each of which is a page of one record.
fn channels(record: &Value) -> (Channels, Vec<String>) {
    let resources = array(record, "resources");
    let engagements = array(record, "sellerEngagements");
    let kinds: Vec<(String, String, String)> = resources
        .iter()
        .map(|resource| {
            (
                text(resource, "resourceType"),
                text(resource, "contentType"),
                text(resource, "displayName"),
            )
        })
        .collect();
    let offered: Vec<String> = engagements
        .iter()
        .map(|engagement| text(engagement, "engagementType"))
        .collect();
    let mut addresses: Vec<String> = resources
        .iter()
        .filter(|resource| text(resource, "contentType") == "LINK")
        .map(|resource| text(resource, "value"))
        .collect();
    addresses.extend(
        engagements
            .iter()
            .map(|engagement| text(engagement, "value")),
    );
    ((kinds, offered), addresses)
}

/// RULE: every record of one seller publishes that seller's channels — the same resource kinds in
/// the same order and the same engagement types — each at addresses of its own record, and the
/// catalog holds sellers whose channel sets differ.
///
/// Rows: every listing of the seeded catalog and every product it associates, read through the
/// operations that report the two members. They span what the rule generalises over: sellers that
/// answer support on a contact, through a page they publish, and in text; sellers that publish
/// usage instructions and sellers that publish none; sellers that offer a buyer several
/// engagements and sellers that offer none; and records of one seller read as a listing and as a
/// product.
#[tokio::test]
async fn a_record_publishes_the_channels_of_its_own_seller() {
    let router = router();

    /// What a record is, for the assertions about it: the call it was read through and the id it
    /// named.
    type Case = String;

    let mut per_seller: BTreeMap<String, Vec<(Case, Channels)>> = BTreeMap::new();
    // Every address the catalog published, against the record that published it: a page is one
    // record's own, so no address may be handed out for two records.
    let mut published: BTreeMap<String, Case> = BTreeMap::new();

    for summary in whole_catalog(&router).await {
        let listing_id = text(&summary, "listingId");
        let listing = ok(
            &router,
            "getListing",
            &json!({ "listingId": listing_id.clone() }),
        )
        .await;
        let mut records: Vec<(Case, String, Value)> = vec![(
            format!("getListing {listing_id}"),
            seller_of(&listing, "publisher"),
            listing.clone(),
        )];
        for product in products_of(&router, &listing).await {
            records.push((
                format!("getProduct {}", text(&product, "productId")),
                seller_of(&product, "manufacturer"),
                product,
            ));
        }

        for (case, seller, record) in records {
            assert!(
                !seller.is_empty(),
                "case {case}: a record names the seller that published it, got {record}"
            );
            let (channels, addresses) = channels(&record);
            for address in addresses {
                if let Some(held) = published.insert(address.clone(), case.clone()) {
                    panic!(
                        "case {case}: a published page belongs to the record that publishes it, \
                         got {address:?}, which {held} publishes too"
                    );
                }
            }
            per_seller.entry(seller).or_default().push((case, channels));
        }
    }

    // Every record of one seller reports that seller's channels.
    let mut sellers_with_several_records = 0_usize;
    for (seller, records) in &per_seller {
        let Some(((first_case, expected), rest)) = records.split_first() else {
            continue;
        };
        if !rest.is_empty() {
            sellers_with_several_records += 1;
        }
        for (case, reported) in rest {
            assert_eq!(
                reported, expected,
                "case {case}: a record publishes the channels of its own seller {seller}, which \
                 {first_case} reports as {expected:?}, got {reported:?}"
            );
        }
    }

    // The rule is asserted where it bites: several sellers published more than one record, and
    // the channel sets of the catalog's sellers differ in kind and in length — so a record given
    // another seller's channels, or a list derived per response, would have collided above.
    let kind_sets: BTreeSet<&Vec<(String, String, String)>> = per_seller
        .values()
        .filter_map(|records| records.first().map(|(_case, (kinds, _offered))| kinds))
        .collect();
    let lengths: BTreeSet<usize> = kind_sets.iter().map(|kinds| kinds.len()).collect();
    let classifications: BTreeSet<&str> = kind_sets
        .iter()
        .flat_map(|kinds| kinds.iter().map(|(resource_type, _, _)| resource_type.as_str()))
        .collect();
    let engagement_counts: BTreeSet<usize> = per_seller
        .values()
        .filter_map(|records| records.first().map(|(_case, (_kinds, offered))| offered.len()))
        .collect();
    assert!(
        sellers_with_several_records > 2,
        "case setup: several sellers must have published more than one record, got \
         {sellers_with_several_records} of {} sellers",
        per_seller.len()
    );
    assert!(
        kind_sets.len() > 2 && lengths.len() > 1,
        "case the whole catalog: its sellers must publish channel sets that differ in kind and in \
         length, got {} distinct sets of lengths {lengths:?}",
        kind_sets.len()
    );
    assert!(
        classifications.len() > 1,
        "case the whole catalog: its sellers must publish both support information and usage \
         instructions, got {classifications:?}"
    );
    assert!(
        engagement_counts.len() > 1,
        "case the whole catalog: a seller that takes no engagement request through the marketplace \
         publishes none, so the engagement sets of its sellers must differ in size, got \
         {engagement_counts:?}"
    );
    assert!(
        published.len() > kind_sets.len(),
        "case the whole catalog: its records must publish pages of their own, got \
         {} addresses",
        published.len()
    );
}
