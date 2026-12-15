// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH connection types the discovery listing publishes an entry for,
//! and for the published text each entry carries.
//!
//! RULE under test: `ListConnectionTypes` publishes one brief per connector the catalog ships
//! — the modelled `ConnectionType` enum is the key space a connection may be CREATED with and
//! is the wider set, so a type whose product the catalog publishes under another type carries
//! no entry of its own and is listed under none, while a read of it still answers — and each
//! brief's `DisplayName` and `Description` are the catalog's published text for that type: the
//! product name as the catalog publishes it, and either the vendor's own account of the
//! product or the catalog's own entry line over that name, never a sentence spelled from the
//! type's token.
//!
//! The rows differ along what the rule generalises over: whether the catalog publishes an entry
//! of its own for the type, which of the two published description forms it carries, whether
//! its connector is published by this service or by the source's own vendor, and whether
//! another modelled type spells a similar name (two spellings of one product are two entries
//! wherever the catalog publishes two).
//!
//! Members read: `ConnectionTypeBrief$ConnectionType`, `$DisplayName` and `$Description`
//! (`smithy_query shape=ConnectionTypeBrief`), and the same members of a
//! `DescribeConnectionType` answer (`smithy_query operation=DescribeConnectionType`). The
//! entry set and the per-entry text are not modelled, so both are the catalog's recorded
//! publication, carried by this crate's catalog module.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::ops::types::CONNECTION_TYPE_VALUES;
use service_com_amazonaws_glue_awsglue::state::{
    connection_type_published_under, publishes_own_listing_entry,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, ok};

/// One row of the publication table: a connection type, whether the catalog publishes a listing
/// entry of its own for it, and the text it publishes about it.
struct PublishedEntry {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type published.
    connection_type: &'static str,
    /// Whether the listing carries an entry for it.
    listed: bool,
    /// The name the catalog displays the product under.
    display_name: &'static str,
    /// The description the catalog publishes for it.
    description: &'static str,
}

/// The rows. Source: the catalog's recorded `ListConnectionTypes` page, whose brief for a type
/// carries that type's published display name and description, and which carries no entry at
/// all for the NXT spelling of the Raiser's Edge product. Rows the recorded page's first
/// entries did not cite are here too (`SMARTSHEET`, `PIPEDIVE`, `PIPEDRIVE`), so the rule is
/// asserted beyond the entries the issue named.
const PUBLISHED_ENTRIES: &[PublishedEntry] = &[
    PublishedEntry {
        case: "the type the Raiser's Edge product is published under",
        connection_type: "BLACKBAUD",
        listed: true,
        display_name: "Blackbaud Raiser's Edge",
        description: "Blackbaud Raiser's Edge NXT is a comprehensive cloud-based fundraising \
                      and donor management software solution built specifically for nonprofits \
                      and the entire social good community.",
    },
    PublishedEntry {
        case: "the modelled spelling of that same product, published under the type above",
        connection_type: "BLACKBAUDRAISEREDGENXT",
        listed: false,
        display_name: "Blackbaud Raiser's Edge NXT",
        description: "Connection Type for Blackbaud Raiser's Edge NXT",
    },
    PublishedEntry {
        case: "a SaaS application the catalog publishes an account of the product for",
        connection_type: "CIRCLECI",
        listed: true,
        display_name: "CircleCI",
        description: "CircleCI is a continuous integration and continuous delivery platform. \
                      Your CircleCI account contains data about your projects, pipelines, \
                      workflows, and more.",
    },
    PublishedEntry {
        case: "a SaaS application published under the catalog's own entry line",
        connection_type: "SMARTSHEET",
        listed: true,
        display_name: "Smartsheet",
        description: "Connection Type for Smartsheet",
    },
    PublishedEntry {
        case: "a relational engine whose connector this service maintains",
        connection_type: "AZURESQL",
        listed: true,
        display_name: "Azure SQL",
        description: "Connection Type for Azure SQL",
    },
    PublishedEntry {
        case: "one of two modelled spellings of a product the catalog publishes twice",
        connection_type: "PIPEDIVE",
        listed: true,
        display_name: "Pipedrive",
        description: "Connection Type for Pipedrive",
    },
    PublishedEntry {
        case: "the other spelling of that product, published as its own entry",
        connection_type: "PIPEDRIVE",
        listed: true,
        display_name: "Pipedrive",
        description: "Connection Type for Pipedrive",
    },
];

/// Every brief the listing publishes, keyed by the type it is about: the listing pages, so the
/// walk runs to exhaustion rather than trusting one page.
///
/// The walk is BOUNDED: a listing that handed back a continuation token for ever would hang the
/// suite instead of failing it.
async fn listed_briefs(router: &MultiServiceRouter) -> BTreeMap<String, Value> {
    let mut briefs: BTreeMap<String, Value> = BTreeMap::new();
    let mut token: Option<String> = None;
    let mut calls_allowed = CONNECTION_TYPE_VALUES.len() + 16;
    loop {
        let request = match token {
            Some(ref next) => json!({ "NextToken": next }),
            None => json!({}),
        };
        let page = ok(router, "ListConnectionTypes", &request).await;
        for brief in page["ConnectionTypes"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            let Some(connection_type) = brief["ConnectionType"].as_str() else {
                continue;
            };
            assert!(
                briefs
                    .insert(connection_type.to_string(), brief.clone())
                    .is_none(),
                "case {connection_type}: expected one entry per type, got a second one"
            );
        }
        token = page["NextToken"].as_str().map(str::to_string);
        if token.is_none() {
            return briefs;
        }
        calls_allowed = calls_allowed.saturating_sub(1);
        assert!(
            calls_allowed > 0,
            "the listing must come to an end: it handed back a continuation token on every call \
             this walk allows, after {} brief(s)",
            briefs.len()
        );
    }
}

/// Each row is listed exactly where the catalog publishes an entry of its own for it, and the
/// text the catalog publishes for it is what the brief and the read of that one type carry.
#[tokio::test]
async fn the_listing_publishes_one_entry_per_connector_the_catalog_ships() {
    let router = emulator();
    let briefs = listed_briefs(&router).await;

    for row in PUBLISHED_ENTRIES {
        let case = row.case;
        let brief = briefs.get(row.connection_type);
        assert_eq!(
            brief.is_some(),
            row.listed,
            "case {case:?}: expected {} to be {} the listing, got {:?}",
            row.connection_type,
            if row.listed { "in" } else { "out of" },
            brief
        );
        if let Some(brief) = brief {
            assert_eq!(
                brief.get("DisplayName").and_then(Value::as_str),
                Some(row.display_name),
                "case {case:?}: expected the display name {:?}, got {brief}",
                row.display_name
            );
            assert_eq!(
                brief.get("Description").and_then(Value::as_str),
                Some(row.description),
                "case {case:?}: expected the published description {:?}, got {brief}",
                row.description
            );
        }

        // A type the listing does not publish is still a type a create may name, so a read of
        // it answers — and both surfaces publish one text.
        let (status, read) = call(
            &router,
            "DescribeConnectionType",
            &json!({ "ConnectionType": row.connection_type }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a modelled type is described whether or not it is listed, got \
             {status} with {read}"
        );
        assert_eq!(
            read.get("DisplayName").and_then(Value::as_str),
            Some(row.display_name),
            "case {case:?}: expected the read to display the type as the catalog does, got {read}"
        );
        assert_eq!(
            read.get("Description").and_then(Value::as_str),
            Some(row.description),
            "case {case:?}: expected the read to publish the catalog's description, got {read}"
        );
    }
}

/// And the entry set follows the catalog for EVERY modelled type, not only the rows above: a
/// type the catalog publishes an entry of its own for is listed, one whose product it publishes
/// under another type is not, and the type it is published under is itself listed — so no
/// product is published twice and none is dropped.
#[tokio::test]
async fn every_modelled_type_is_listed_exactly_where_the_catalog_publishes_an_entry() {
    let router = emulator();
    let briefs = listed_briefs(&router).await;

    for connection_type in CONNECTION_TYPE_VALUES {
        let case = connection_type;
        let published_under = connection_type_published_under(connection_type);
        assert_eq!(
            briefs.contains_key(*connection_type),
            publishes_own_listing_entry(connection_type),
            "case {case}: expected the listing to carry an entry exactly where the catalog \
             publishes one, got published_under {published_under:?} and listed {}",
            briefs.contains_key(*connection_type)
        );
        if let Some(published_under) = published_under {
            assert!(
                briefs.contains_key(published_under),
                "case {case}: the type its product is published under ({published_under}) must \
                 itself be listed, got {:?}",
                briefs.keys().collect::<Vec<&String>>()
            );
        }
    }

    assert!(
        briefs
            .keys()
            .all(|listed| CONNECTION_TYPE_VALUES.contains(&listed.as_str())),
        "the listing publishes no type a connection cannot be created with, got {:?}",
        briefs.keys().collect::<Vec<&String>>()
    );
}
