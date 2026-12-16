// SPDX-License-Identifier: CC0-1.0

//! The ARN fields this service places a resource by are read off ONE reading of the ARN form.
//!
//! The rule these cases assert: the partition, Region and account an ARN names are taken from
//! the workspace's single reading of the ARN form (`service_common::arn::parse`), so a value
//! that is not a well-formed ARN names none of them and a field that is empty names nothing —
//! and every decision this service makes from those fields follows that one reading.
//!
//! Two decisions are made from them, and each is driven here through an operation of its own:
//!
//! * where a `CertificateAuthorityArn` PLACES the private CA a create links, which is read
//!   from the partition, Region and account segments against the ones the connector's own ARN
//!   carries (`CreateConnector`);
//! * which Region a stored record is reachable in, which is read from the Region segment of
//!   the ARN a call identifies it by (`GetConnector`, `TagResource`, `ListTagsForResource`).
//!
//! The first case is the readers themselves, over a table of values spanning the class — well
//! formed, partition-global, account-less, six colon-separated fields that are not an ARN,
//! fewer fields than an ARN has, and an empty required field — each compared against the field
//! the shared parse reports for it. The two that follow drive the same readers end to end
//! through the operations above, so the one reading is pinned where a caller can see it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{self, label, new_router, Answer};
use service_com_amazonaws_pcaconnectorscep_pcaconnectorscep::state;

/// The Region every connector of this suite is created in — not the emulator default, so
/// nothing can pass by a hardcoded default.
const HOME_REGION: &str = "eu-west-2";

/// A second Region this service also serves, for a case that rewrites a Region segment.
const OTHER_REGION: &str = "ap-northeast-1";

/// The Region a request whose credential scope names none this service can file a record under
/// is served in.
const DEFAULT_REGION: &str = state::DEFAULT_REGION;

/// The account every ARN this emulator mints carries, taken from the runtime rather than
/// respelled, so a row that names "another account" names one this emulator does not serve.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The settled status of a connector whose CA it could reach.
const STATUS_ACTIVE: &str = state::STATUS_ACTIVE;
/// The settled status of a connector whose creation did not come up.
const STATUS_FAILED: &str = state::STATUS_FAILED;

/// `ConnectorStatusReason` of a connector whose private CA could not be found.
const REASON_NOT_FOUND: &str = state::REASON_PRIVATECA_RESOURCE_NOT_FOUND;
/// `ConnectorStatusReason` of a connector not allowed to use the CA it names.
const REASON_ACCESS_DENIED: &str = state::REASON_PRIVATECA_ACCESS_DENIED;

/// A private-CA ARN in the form `CertificateAuthorityArn`'s own `@pattern` requires:
/// `^arn:aws(-[a-z]+)*:acm-pca:<region>:<12 digits>:certificate-authority/<uuid>$`, so every
/// row differs only in the segments the rule is about.
fn ca_arn(partition: &str, region: &str, account: &str, id: &str) -> String {
    format!("arn:{partition}:acm-pca:{region}:{account}:certificate-authority/{id}")
}

/// A field the shared parse reported, read as the readers under test read one: a field it
/// reports EMPTY names nothing at all (AWS writes a partition-global or account-less resource
/// that way), which is the filter each of them applies.
fn named(field: Option<&str>) -> Option<&str> {
    field.filter(|field| !field.is_empty())
}

/// The same ARN with its Region field replaced — built by taking the other five fields off the
/// shared parse, so the rewrite touches that field and nothing else.
fn with_region(arn: &str, region: &str) -> String {
    let fields = ::service_common::arn::parse(arn)
        .unwrap_or_else(|| panic!("the minted ARN {arn:?} is a well-formed ARN"));
    format!(
        "arn:{}:{}:{region}:{}:{}",
        fields.partition, fields.vendor, fields.account, fields.resource
    )
}

async fn create_connector(router: &MultiServiceRouter, region: &str, body: Value) -> Answer {
    harness::call(router, region, "POST", "/connectors", Some(body)).await
}

async fn get_connector(router: &MultiServiceRouter, region: &str, arn: &str) -> Answer {
    harness::call(
        router,
        region,
        "GET",
        &format!("/connectors/{}", label(arn)),
        None,
    )
    .await
}

async fn list_tags(router: &MultiServiceRouter, region: &str, arn: &str) -> Answer {
    harness::call(router, region, "GET", &format!("/tags/{}", label(arn)), None).await
}

async fn tag_resource(
    router: &MultiServiceRouter,
    region: &str,
    arn: &str,
    tags: Value,
) -> Answer {
    harness::call(
        router,
        region,
        "POST",
        &format!("/tags/{}", label(arn)),
        Some(json!({ "Tags": tags })),
    )
    .await
}

/// Every reader of an ARN field answers exactly what the shared parse reports for that field,
/// with an empty field read as naming nothing.
///
/// The rows span what the rule generalises over: how many fields the value has, whether it
/// opens with the literal the form requires, which fields are empty, and how many colons the
/// resource itself carries.
#[test]
fn every_arn_field_reader_reports_what_the_shared_parse_reports() {
    let cases: &[(&str, &str)] = &[
        (
            "a connector ARN of this service",
            "arn:aws:pca-connector-scep:eu-west-2:000000000000:connector/\
             aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
        ),
        (
            "a challenge ARN, whose resource carries further segments",
            "arn:aws:pca-connector-scep:eu-west-2:000000000000:connector/\
             aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee/challenge/\
             11111111-2222-3333-4444-555555555555",
        ),
        (
            "an ARN whose resource field carries colons",
            "arn:aws-us-gov:acm-pca:us-gov-east-1:123456789012:certificate-authority:one:two",
        ),
        (
            "a partition-global ARN, whose Region field is empty",
            "arn:aws:s3:::a-bucket/an-object",
        ),
        (
            "an account-less ARN of a Region",
            "arn:aws:acm-pca:eu-west-2::certificate-authority/one",
        ),
        (
            "six colon-separated fields that do not open with the ARN literal",
            "x:y:z:us-east-1:000000000000:connector/one",
        ),
        (
            "fewer fields than an ARN has",
            "arn:aws:pca-connector-scep:eu-west-2:000000000000",
        ),
        ("no colon at all", "eu-west-2"),
        ("the empty value", ""),
        (
            "an ARN with no partition",
            "arn::pca-connector-scep:eu-west-2:000000000000:connector/one",
        ),
        (
            "an ARN with no vendor",
            "arn:aws::eu-west-2:000000000000:connector/one",
        ),
        (
            "an ARN with no resource",
            "arn:aws:pca-connector-scep:eu-west-2:000000000000:",
        ),
    ];

    for (case, value) in cases {
        // What the tree's one reading of the ARN form says this value's fields are; a field it
        // reports empty names nothing, which is the filter each reader applies.
        let parsed = ::service_common::arn::parse(value);

        for (name, read, expected) in [
            (
                "partition",
                state::arn_partition(value),
                named(parsed.map(|fields| fields.partition)),
            ),
            (
                "region",
                state::arn_region(value),
                named(parsed.map(|fields| fields.region)),
            ),
            (
                "account",
                state::arn_account(value),
                named(parsed.map(|fields| fields.account)),
            ),
        ] {
            assert_eq!(
                read, expected,
                "case {case:?}: the {name} of {value:?} is what the shared parse reports \
                 ({expected:?}), got {read:?}"
            );
        }
    }
}

/// `CreateConnector` places the private CA its request names by those same fields: a CA whose
/// partition or Region segment is not the one the connector's own ARN carries is the one that
/// cannot be found, one whose account segment differs is the one about permission, and one
/// that agrees in all three comes up.
///
/// The rows differ along which of the three fields differs and how far (another partition, a
/// partition of three words, an adjacent Region, another account), and each row's claim about
/// which field differs is checked against the shared parse before the create is made, so no
/// row can be mislabelled.
#[tokio::test]
async fn create_connector_places_its_private_ca_by_the_fields_the_shared_parse_reports() {
    // (case, the CA the create names, the field that differs from the connector's own ARN,
    //  the reason the connector must settle with)
    let rows: Vec<(&str, String, Option<&str>, Option<&str>)> = vec![
        (
            "a CA of the connector's own partition, Region and account",
            ca_arn(
                "aws",
                HOME_REGION,
                ACCOUNT,
                "11111111-2222-3333-4444-555555555555",
            ),
            None,
            None,
        ),
        (
            "a CA of another partition",
            ca_arn(
                "aws-cn",
                HOME_REGION,
                ACCOUNT,
                "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
            ),
            Some("partition"),
            Some(REASON_NOT_FOUND),
        ),
        (
            "a CA of a partition whose name carries three words",
            ca_arn(
                "aws-us-gov",
                HOME_REGION,
                ACCOUNT,
                "0123456f-89ab-cdef-0123-456789abcdef",
            ),
            Some("partition"),
            Some(REASON_NOT_FOUND),
        ),
        (
            "a CA whose Region name differs only in its number",
            ca_arn(
                "aws",
                "eu-west-3",
                ACCOUNT,
                "deadbeef-0000-1111-2222-333344445555",
            ),
            Some("region"),
            Some(REASON_NOT_FOUND),
        ),
        (
            "a CA of another account",
            ca_arn(
                "aws",
                HOME_REGION,
                "123456789012",
                "99999999-8888-7777-6666-555544443333",
            ),
            Some("account"),
            Some(REASON_ACCESS_DENIED),
        ),
    ];

    for (case, ca, differing_field, reason) in rows {
        let (router, engine) = new_router();
        let created = create_connector(
            &router,
            HOME_REGION,
            json!({ "CertificateAuthorityArn": ca }),
        )
        .await;
        assert_eq!(
            (created.status, created.error_type.as_str()),
            (202, ""),
            "case {case:?}: a create naming {ca:?} is accepted, so expected 202, got {} / {:?}",
            created.status,
            created.body
        );
        let arn = created.text("ConnectorArn");

        // The row's claim about WHICH field differs, read through the same shared parse the
        // service reads the placement through.
        for field in ["partition", "region", "account"] {
            let own = match field {
                "partition" => state::arn_partition(&arn),
                "region" => state::arn_region(&arn),
                _ => state::arn_account(&arn),
            };
            let named = match field {
                "partition" => state::arn_partition(&ca),
                "region" => state::arn_region(&ca),
                _ => state::arn_account(&ca),
            };
            assert_eq!(
                own != named,
                differing_field == Some(field),
                "case {case:?}: the {field} of {ca:?} ({named:?}) against the connector's own \
                 {own:?} must differ exactly when the row says {differing_field:?}"
            );
        }

        harness::release_pending(&engine, &arn);
        let settled = get_connector(&router, HOME_REGION, &arn).await;
        let expected_status = if reason.is_some() {
            STATUS_FAILED
        } else {
            STATUS_ACTIVE
        };
        assert_eq!(
            (
                settled.connector("Status"),
                settled.connector("StatusReason")
            ),
            (
                &json!(expected_status),
                &reason.map_or(Value::Null, |reason| json!(reason))
            ),
            "case {case:?}: a connector linking {ca:?} settles into {expected_status} with \
             reason {reason:?}, got {:?}",
            settled.body
        );
    }
}

/// The Region a record is reachable in is read off the same field of the ARN a call identifies
/// it by: the ARN as this service minted it resolves the record for a read, a tag write and a
/// tag listing alike, and the very same ARN with that one field rewritten resolves nothing in
/// any of them — and writes nothing either.
#[tokio::test]
async fn a_region_scoped_lookup_resolves_only_the_arn_whose_region_field_it_was_minted_with() {
    let (router, engine) = new_router();
    let created = create_connector(
        &router,
        HOME_REGION,
        json!({
            "CertificateAuthorityArn": ca_arn(
                "aws",
                HOME_REGION,
                ACCOUNT,
                "22222222-3333-4444-5555-666677778888",
            ),
        }),
    )
    .await;
    assert_eq!(
        (created.status, created.error_type.as_str()),
        (202, ""),
        "expected 202 from CreateConnector, got {} / {:?}",
        created.status,
        created.body
    );
    let arn = created.text("ConnectorArn");
    harness::release_pending(&engine, &arn);

    // The ARN as minted: each of the three Region-gated operations resolves the record.
    let read = get_connector(&router, HOME_REGION, &arn).await;
    assert_eq!(
        read.connector("Status"),
        &json!(STATUS_ACTIVE),
        "the connector its own ARN names is readable in the Region it was created in, got {:?}",
        read.body
    );
    let tagged = tag_resource(&router, HOME_REGION, &arn, json!({ "owner": "platform" })).await;
    assert_eq!(
        (tagged.status, tagged.error_type.as_str()),
        (204, ""),
        "a tag written through the ARN as minted is accepted, got {} / {:?}",
        tagged.status,
        tagged.body
    );
    let listed = list_tags(&router, HOME_REGION, &arn).await;
    assert_eq!(
        listed.body["Tags"],
        json!({ "owner": "platform" }),
        "the tag written through the ARN as minted reads back, got {} / {:?}",
        listed.status,
        listed.body
    );

    for (case, region) in [
        ("another Region this service serves", OTHER_REGION),
        ("a Region name differing only in its number", "eu-west-3"),
        ("the Region this emulator serves by default", DEFAULT_REGION),
    ] {
        let rewritten = with_region(&arn, region);
        assert_ne!(
            rewritten, arn,
            "case {case:?}: the rewrite must name another Region than {arn:?}"
        );

        let read = get_connector(&router, HOME_REGION, &rewritten).await;
        assert_eq!(
            (read.status, read.error_type.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: {rewritten:?} names no connector a call signed for \
             {HOME_REGION} can read, got {} / {:?}",
            read.status,
            read.body
        );
        harness::assert_tagging_not_found(
            &list_tags(&router, HOME_REGION, &rewritten).await,
            &format!("{case} on ListTagsForResource"),
        );
        harness::assert_tagging_not_found(
            &tag_resource(&router, HOME_REGION, &rewritten, json!({ "owner": "elsewhere" })).await,
            &format!("{case} on TagResource"),
        );
    }

    // None of the refused writes reached the record.
    let listed = list_tags(&router, HOME_REGION, &arn).await;
    assert_eq!(
        listed.body["Tags"],
        json!({ "owner": "platform" }),
        "a write refused by the Region gate changes nothing, got {} / {:?}",
        listed.status,
        listed.body
    );
}
