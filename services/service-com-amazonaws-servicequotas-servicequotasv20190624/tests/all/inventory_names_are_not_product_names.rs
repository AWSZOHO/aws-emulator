// SPDX-License-Identifier: CC0-1.0

//! A `ServiceCode`'s registered display name, where it is NOT the product name the code
//! suggests.
//!
//! THE RULE, over the inventory rather than over one entry: `ListServices` reports, for
//! every integrated `ServiceCode`, the display name the integrated-service inventory
//! registers for THAT code, reproduced character for character — never the console's
//! product name for the product the code belongs to, never a form derived from the code,
//! and never the `ServiceCode` echoed back
//! (`smithy_query(query="shape", shape="ServiceInfo")`:
//! `ServiceInfo{ServiceCode @length 1..63 @pattern ^[a-zA-Z][a-zA-Z0-9-]{1,63}$,
//! ServiceName}` — the model fixes an entry's shape and enumerates no catalog, so the
//! registered strings are recorded behaviour).
//!
//! What this suite owns, and what it does NOT: `registered_display_name_forms.rs` owns the
//! forms a parenthesised TAIL takes, `integrated_service_display_names.rs` owns that a
//! name is the code's own rather than a sibling's, `inventory_registered_display_names.rs`
//! owns coverage and discovery, and `catalog_identity.rs` owns that no entry at all
//! reports its own code. None of them spans the entries whose registered name and whose
//! PRODUCT name differ — a prefix the registration drops or adds, a word it inserts, a
//! scope it parenthesises, a separator it spells differently, a product family it names
//! instead of the one the code spells out — which is the class a "tidy up" silently
//! rewrites. That class is the table here: one row per form of difference, each carrying
//! the product name the form invites, so a rewrite in either direction fails.
//!
//! The harness (`client`, `emulator`, `service_inventory`, `default_quotas`, `walk_pages`)
//! is the one `quota_workflow.rs` owns.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::quota_workflow::{
    client, default_quotas, emulator, service_inventory, walk_pages, Client,
};

/// One row of the integrated-service inventory whose registered name is not the product
/// name its code suggests.
struct Registered {
    code: &'static str,
    /// The display name the inventory registers for `code`.
    name: &'static str,
    /// The product name a rewrite reaches for: what `name` must NOT be.
    rewritten: &'static str,
    /// What makes this row a different FORM of difference from the others.
    form: &'static str,
}

/// The rows this suite pins.
///
/// SOURCE: AWS's own integrated-service inventory — the `ServiceInfo{ServiceCode,
/// ServiceName}` pairs `aws service-quotas list-services` reports, which is the table
/// `src/state.rs::SEED_SERVICE_CATALOG` carries.
///
/// The rows differ along what the rule generalises over — HOW the registered name differs
/// from the product name of the same code — rather than repeating one case: a prefix the
/// registration drops, a prefix it adds, a word it inserts, a scope it parenthesises, a
/// separator and spelling of its own, a product family named instead of the one the code
/// spells out, a renamed plane, and codes whose registered name is a plain phrase. The
/// last of them is also the shortest code the modelled pattern admits.
const REGISTERED: &[Registered] = &[
    Registered {
        code: "security-ir",
        name: "Security Incident Response",
        rewritten: "AWS Security Incident Response",
        form: "a product name registered WITHOUT the prefix the product carries",
    },
    Registered {
        code: "vmimportexport",
        name: "EC2 VM Import/Export",
        rewritten: "VM Import/Export",
        form: "a feature name registered WITH the service it belongs to in front of it",
    },
    Registered {
        code: "workspaces-instances",
        name: "Amazon WorkSpaces Managed Instances",
        rewritten: "Amazon WorkSpaces Instances",
        form: "a registration carrying a word the code does not spell out",
    },
    Registered {
        code: "waf-regional",
        name: "AWS WAF Classic (Regional)",
        rewritten: "AWS WAF Classic Regional",
        form: "a scope registered in parentheses rather than as a trailing word",
    },
    Registered {
        code: "ssm-quicksetup",
        name: "AWS Systems Manager - Quicksetup",
        rewritten: "AWS Systems Manager Quick Setup",
        form: "a plane registered behind a dash, spelled as one word",
    },
    Registered {
        code: "snowball",
        name: "AWS Snow Family",
        rewritten: "AWS Snowball",
        form: "the product FAMILY's name, where the code names one device",
    },
    Registered {
        code: "scn",
        name: "Amazon Connect Decisions",
        rewritten: "AWS Supply Chain",
        form: "a registration naming a different product family from the code",
    },
    Registered {
        code: "wisdom",
        name: "Connect AI agent",
        rewritten: "Amazon Connect Wisdom",
        form: "a renamed plane, registered with no prefix and no former name",
    },
    Registered {
        code: "securityagent",
        name: "AWS Security Agent",
        rewritten: "securityagent",
        form: "a product name where the code reads as one unspaced word",
    },
    Registered {
        code: "supportauthz",
        name: "AWS Support Authorization",
        rewritten: "supportauthz",
        form: "a plane named for what it authorizes, where the code abbreviates it",
    },
    Registered {
        code: "ts",
        name: "Diagnostic Tools",
        rewritten: "ts",
        form: "a plain phrase on the shortest code the modelled pattern admits",
    },
];

/// `ServiceCode -> ServiceName`, as `ListServices` reports the whole inventory, asserting
/// that a code is listed once.
async fn inventory(client: &Client) -> BTreeMap<String, String> {
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for service in service_inventory(client).await {
        let code = service["ServiceCode"]
            .as_str()
            .unwrap_or_else(|| panic!("case ListServices: an entry without a code: {service}"))
            .to_string();
        let name = service["ServiceName"]
            .as_str()
            .unwrap_or_else(|| panic!("case {code}: an entry without a name: {service}"))
            .to_string();
        if let Some(first) = names.insert(code.clone(), name.clone()) {
            panic!("case {code}: a code is listed once, got {first:?} and {name:?}");
        }
    }
    names
}

/// The applied quotas of one service code.
async fn applied_quotas(client: &Client, service_code: &str) -> Vec<Value> {
    walk_pages(
        client,
        "ListServiceQuotas",
        &json!({"ServiceCode": service_code}),
        "Quotas",
        None,
    )
    .await
}

/// Each registered name is reported as registered — not as the product name of the same
/// code, and not as the code — whatever Region the inventory is read at and whatever page
/// size the walk uses.
#[tokio::test]
async fn a_registered_name_is_reported_rather_than_the_product_name() {
    let engine = emulator();

    // The inventory is the same in every Region, and `MaxResults` only cuts it into
    // pages, so the three reads make this about the registered string rather than about
    // one view of it: one Region unpaged, another at the largest page the model allows,
    // and a third at a size that puts a page boundary somewhere else entirely.
    let reads = [
        ("us-west-2", None),
        ("eu-west-1", Some(100)),
        ("ap-southeast-2", Some(7)),
    ];

    for (region, page_size) in reads {
        let client = client(&engine, region);
        let names: BTreeMap<String, String> = match page_size {
            None => inventory(&client).await,
            Some(size) => walk_pages(&client, "ListServices", &json!({}), "Services", Some(size))
                .await
                .iter()
                .filter_map(|service| {
                    Some((
                        service["ServiceCode"].as_str()?.to_string(),
                        service["ServiceName"].as_str()?.to_string(),
                    ))
                })
                .collect(),
        };

        for row in REGISTERED {
            let case = format!("{region} MaxResults={page_size:?} {} ({})", row.code, row.form);
            let reported = names.get(row.code).map(String::as_str);
            assert_eq!(
                reported,
                Some(row.name),
                "case {case}: expected the registered display name, not the product name \
                 {:?}, got {reported:?}",
                row.rewritten
            );
            assert_ne!(
                reported,
                Some(row.code),
                "case {case}: a display name is never the ServiceCode echoed back"
            );
        }
    }
}

/// A code the inventory lists under one of these names RESOLVES: the discovery call hands
/// a client a code the quota listings accept, and every quota row of that code repeats the
/// registered name rather than re-forming one.
#[tokio::test]
async fn a_code_registered_under_such_a_name_resolves_its_quota_reads() {
    let engine = emulator();
    let client = client(&engine, "us-east-1");

    for row in REGISTERED {
        let case = format!("{} ({})", row.code, row.form);
        let response = client
            .ok(
                "ListAWSDefaultServiceQuotas",
                json!({"ServiceCode": row.code}),
            )
            .await;
        assert!(
            response["Quotas"].is_array(),
            "case {case}: a listed code must resolve its default-quota listing, got {response}"
        );

        for quota in default_quotas(&client, row.code).await {
            assert_eq!(
                quota["ServiceName"],
                json!(row.name),
                "case {case}: a default-quota row carries the registered name, got {quota}"
            );
        }
        for quota in applied_quotas(&client, row.code).await {
            assert_eq!(
                quota["ServiceName"],
                json!(row.name),
                "case {case}: an applied row carries the registered name, got {quota}"
            );
        }
    }
}
