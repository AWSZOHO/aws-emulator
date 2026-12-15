// SPDX-License-Identifier: CC0-1.0

//! Every resource type the tag operations address, across all three of them.
//!
//! The rule under test: a tag request addresses its resource by the PAIR
//! (`ResourceType`, `ResourceId`), and the type names the ONE store the id is
//! resolved in — so each value of the model's `TagResourceType` set tags,
//! reports and batch-reports that type's own resource, and an id the named type
//! does not hold is refused with that type's OWN not-found error, whichever of
//! the three tag operations carried it. The type the URI names, never the shape
//! of the id, decides which store answers, so no id resolves across types.
//!
//! The table below is one row per value of that set — the thing the rule
//! generalises over — and is checked against `TagResourceType` itself
//! (`ops::types::TAG_RESOURCE_TYPE_VALUES`, rendered from the model), so a value
//! the model gains without a store to resolve it in fails here rather than
//! quietly answering a tag request for a resource nothing owns. The sibling tag
//! suites span the batches, bounds and orderings within one type; what is spanned
//! here is the resource TYPE, and for each one the three tag operations and the
//! two ways an id can fail to name one of its resources (an id another type's
//! resource really holds, and an id nothing created at all).
//!
//! Every test drives the service through the real router, using the SAME harness
//! the other tag suites use, so what is asserted is the HTTP/restXml behaviour a
//! Route 53 client sees.

use std::collections::BTreeSet;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::ops::types::TAG_RESOURCE_TYPE_VALUES;

use crate::health_check_sources::{create_source, source_id, CONFIGS};
use crate::health_checks::{create_health_check, health_check_id};
use crate::hosted_zone_records::{call, create_zone_ok, router, Reply, FIXTURE_VPCS};
use crate::resource_tags::{change_tags, list_tags, tag_pairs_in};
use crate::resource_tags_batch::{list_tags_batch, list_tags_batch_body};

/// One row of the resource-type table: a `TagResourceType` value, the not-found
/// error the store it names answers for an id it does not hold, and one id of
/// that type nothing created.
struct TypeRow {
    /// The `TagResourceType` value this row addresses.
    resource_type: &'static str,
    /// The wire error code a tag request naming an id this type does not hold
    /// must answer with. Each is the not-found error the three tag operations
    /// declare for this resource type.
    not_found: &'static str,
    /// An id the store behind this type holds nothing under.
    unheld_id: &'static str,
    /// The `Name` or `CallerReference` the row's own resource is created with.
    reference: &'static str,
}

/// One row per value of `TagResourceType`, checked against the model's own set
/// by [`the_table_spans_every_modelled_resource_type`].
const ROWS: &[TypeRow] = &[
    TypeRow {
        resource_type: "hostedzone",
        not_found: "NoSuchHostedZone",
        unheld_id: "ZNOSUCHZONE00001",
        reference: "tagged-zone",
    },
    TypeRow {
        resource_type: "healthcheck",
        not_found: "NoSuchHealthCheck",
        unheld_id: "00000000-0000-0000-0000-0000000000c1",
        reference: "tagged-health-check",
    },
    TypeRow {
        resource_type: "healthchecksource",
        not_found: "NoSuchHealthCheckSource",
        unheld_id: "00000000-0000-0000-0000-0000000000c2",
        reference: "tagged-health-check-source",
    },
];

/// The tags every row's resource is given, and the whole set it must report back.
const TAGS: &[(&str, &str)] = &[("Env", "prod"), ("Owner", "dns-team")];

/// Create one resource of `row`'s type and answer the id a tag request addresses
/// it by.
///
/// Each type's resource is created through the operation that MINTS it, so the
/// id a tag request resolves is the id the service itself assigned rather than
/// one this test invented.
async fn create_resource(router: &MultiServiceRouter, row: &TypeRow) -> String {
    match row.resource_type {
        "hostedzone" => {
            create_zone_ok(
                router,
                &format!("{}.example.com", row.reference),
                row.reference,
            )
            .await
        }
        "healthcheck" => {
            let created = create_health_check(
                router,
                row.reference,
                &format!(
                    "<Type>HTTPS</Type><FullyQualifiedDomainName>{}.example.com\
                     </FullyQualifiedDomainName><Port>443</Port>",
                    row.reference
                ),
            )
            .await;
            assert_eq!(
                created.status, 201,
                "case {:?}: expected 201 from CreateHealthCheck, got {} with body {}",
                row.resource_type, created.status, created.body
            );
            health_check_id(&created, row.resource_type)
        }
        "healthchecksource" => {
            // The plain harness' account holds the VPCs of `FIXTURE_VPCS`, and a
            // source is created in a VPC of the account, so the source names the
            // first of them rather than a VPC of its own.
            let created = create_source(
                router,
                row.reference,
                FIXTURE_VPCS[0].0,
                CONFIGS[0].subnets,
                &[],
            )
            .await;
            assert_eq!(
                created.status, 201,
                "case {:?}: expected 201 from CreateHealthCheckSource, got {} with body {}",
                row.resource_type, created.status, created.body
            );
            source_id(row.resource_type, &created)
        }
        other => panic!(
            "case {other:?}: the table names a TagResourceType this suite cannot create a \
             resource of; give it one beside the rows above"
        ),
    }
}

/// `TAGS` as owned pairs, in the tag-key order a tag read reports them in.
fn expected_tags() -> Vec<(String, String)> {
    TAGS.iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// Assert one reply is a tag set naming `resource_type`/`resource_id` and
/// carrying `expected`.
fn assert_tag_set(
    case: &str,
    reply: &Reply,
    resource_type: &str,
    resource_id: &str,
    expected: &[(String, String)],
) {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200, got {} with body {}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.first("ResourceTagSet/ResourceType"),
        Some(resource_type),
        "case {case:?}: the tag set must name the resource type the request addressed; body {}",
        reply.body
    );
    assert_eq!(
        reply.first("ResourceTagSet/ResourceId"),
        Some(resource_id),
        "case {case:?}: the tag set must name the resource the request addressed; body {}",
        reply.body
    );
    assert_eq!(
        tag_pairs_in(&reply.body),
        expected.to_vec(),
        "case {case:?}: the tag set must carry the tags the batch left; body {}",
        reply.body
    );
}

#[test]
fn the_table_spans_every_modelled_resource_type() {
    // The rule is stated over `TagResourceType`'s whole value set, so the table
    // has to be that set: a value the model adds is a store a tag request must
    // resolve in, and a value it drops is a row that no longer means anything.
    let covered: BTreeSet<&str> = ROWS.iter().map(|row| row.resource_type).collect();
    let modelled: BTreeSet<&str> = TAG_RESOURCE_TYPE_VALUES.iter().copied().collect();
    assert_eq!(
        covered, modelled,
        "the table must span every TagResourceType the model declares: expected {modelled:?}, \
         got {covered:?}"
    );
}

#[tokio::test]
async fn every_resource_type_tags_reads_and_batch_reads_its_own_resource() {
    // The rule, per resource type: the write, the single read and the batch read
    // all address the SAME resource of the store the type names, and the batch
    // reports exactly what the single read does.
    let router = router();

    for row in ROWS {
        let id = create_resource(&router, row).await;

        let changed = change_tags(&router, row.resource_type, &id, TAGS, &[]).await;
        assert_eq!(
            changed.status, 200,
            "case {:?}: expected 200 from ChangeTagsForResource, got {} with body {}",
            row.resource_type, changed.status, changed.body
        );

        let listed = list_tags(&router, row.resource_type, &id).await;
        assert_tag_set(
            row.resource_type,
            &listed,
            row.resource_type,
            &id,
            &expected_tags(),
        );

        let batched = list_tags_batch(&router, row.resource_type, &[id.as_str()]).await;
        assert_tag_set(
            row.resource_type,
            &batched,
            row.resource_type,
            &id,
            &expected_tags(),
        );

        // The write is a write: removing one key and editing another leaves the
        // set both reads report changed, so nothing above was echoed back.
        let changed = change_tags(
            &router,
            row.resource_type,
            &id,
            &[("Owner", "sre")],
            &["Env"],
        )
        .await;
        assert_eq!(
            changed.status, 200,
            "case {:?}: expected 200 from the second ChangeTagsForResource, got {} with body {}",
            row.resource_type, changed.status, changed.body
        );
        let after = vec![("Owner".to_string(), "sre".to_string())];
        let listed = list_tags(&router, row.resource_type, &id).await;
        assert_tag_set(row.resource_type, &listed, row.resource_type, &id, &after);
        let batched = list_tags_batch(&router, row.resource_type, &[id.as_str()]).await;
        assert_tag_set(row.resource_type, &batched, row.resource_type, &id, &after);
    }
}

#[tokio::test]
async fn an_id_the_named_type_does_not_hold_is_refused_with_that_type_s_not_found() {
    // The rule's refusal half, over every (type, failing id) pairing: an id of
    // ANOTHER type's resource and an id nothing created both name no resource of
    // the type the URI names, and each of the three tag operations answers that
    // type's own not-found error for them.
    let router = router();

    // One live resource per type, so a cross-type row names an id that really
    // exists — under another type.
    let mut held: Vec<(&TypeRow, String)> = Vec::with_capacity(ROWS.len());
    for row in ROWS {
        let id = create_resource(&router, row).await;
        held.push((row, id));
    }

    for row in ROWS {
        // Every id that must NOT resolve under this row's type: each other
        // type's live resource, and one id nothing holds.
        let mut failing: Vec<(String, String)> = held
            .iter()
            .filter(|(other, _)| other.resource_type != row.resource_type)
            .map(|(other, id)| {
                (
                    format!("a live {} id read as a {}", other.resource_type, row.resource_type),
                    id.clone(),
                )
            })
            .collect();
        failing.push((
            format!("an id no {} was ever created under", row.resource_type),
            row.unheld_id.to_string(),
        ));

        for (case, id) in &failing {
            let operations: [(&str, &str, String, String); 3] = [
                (
                    "ChangeTagsForResource",
                    "POST",
                    format!("/2013-04-01/tags/{}/{id}", row.resource_type),
                    crate::resource_tags::change_tags_body(&[("Owner", "dns-team")], &[]),
                ),
                (
                    "ListTagsForResource",
                    "GET",
                    format!("/2013-04-01/tags/{}/{id}", row.resource_type),
                    String::new(),
                ),
                (
                    "ListTagsForResources",
                    "POST",
                    format!("/2013-04-01/tags/{}", row.resource_type),
                    list_tags_batch_body(&[id.as_str()]),
                ),
            ];

            for (operation, method, uri, body) in &operations {
                let reply = call(&router, method, uri, body).await;
                assert_eq!(
                    (reply.status, reply.error_code()),
                    (404, row.not_found),
                    "case {case:?} through {operation}: expected 404 {}, got {} with body {}",
                    row.not_found,
                    reply.status,
                    reply.body
                );
            }
        }
    }

    // None of those refusals tagged anything: every held resource still carries
    // no tags at all.
    for (row, id) in &held {
        let listed = list_tags(&router, row.resource_type, id).await;
        assert_eq!(
            tag_pairs_in(&listed.body),
            Vec::<(String, String)>::new(),
            "case {:?}: a refused tag request must leave every resource untagged; body {}",
            row.resource_type,
            listed.body
        );
    }
}
