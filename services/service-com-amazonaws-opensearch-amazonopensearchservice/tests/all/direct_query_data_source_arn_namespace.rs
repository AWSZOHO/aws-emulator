// SPDX-License-Identifier: CC0-1.0

//! The ARN every path of the direct-query data-source surface publishes: its FORM, and
//! that it is the handle the rest of this service resolves.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness comes from [`super::domain_lifecycle`],
//! the union members and their role ARNs from [`super::direct_query_data_sources`], the
//! tagging helpers from [`super::resource_tags`] and the attachment helpers from
//! [`super::data_source_attachments`]; this suite adds no second copy of any of them.
//!
//! The tests assert RULES over sets of inputs, not one recorded call:
//!
//! * a direct query data source is addressed by an ARN in the OpenSearch Service
//!   namespace under the `datasource` resource type, whose partition, Region, account and
//!   resource id are the partition this emulator mints in, the Region the request was
//!   signed for, the account it serves and the name the add carried — asserted field by
//!   field over a table of adds differing in the union member they carry, in the length
//!   and character classes of the name, and in the Region the add was signed for, and
//!   over all three paths that publish the identifier (the add, the single read and the
//!   inventory), which cannot disagree about it;
//! * that identifier is the handle the service's other surfaces take: the tagging
//!   operations resolve the resource under it and an application attaches the data source
//!   by it, so what a client stores from an answer still names the resource later.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::ATTACHMENT_STATUS_ATTACHED;

use super::data_source_attachments::{active_application, attach, describe_attachment};
use super::direct_query_data_sources::{
    cloud_watch, prometheus, security_lake, COLLECTION_ARN, ROLE_ARN, WORKSPACE_ARN,
};
use super::domain_lifecycle::{
    poll_until, string_member, Answer, Emulator, DEFAULT_ACCESS_KEY_ID, PREFIX, REGION,
};
use super::resource_tags::{add_tags, stored_tags, tag, wire_tags};

/// The service namespace a direct query data source's ARN carries between the partition
/// and the Region.
///
/// `AddDirectQueryDataSource`'s output member `DataSourceArn` is modelled as a plain
/// `String` (`smithy_query(query="operation",operation="AddDirectQueryDataSource")`), so
/// the namespace is the one the service's RECORDED answers address a data source under:
/// the OpenSearch Service plane's token, the same one an application's ARN carries, not
/// the legacy token of the domain plane.
const DATA_SOURCE_ARN_NAMESPACE: &str = "opensearch";

/// The resource type the ARN names a data source under.
const DATA_SOURCE_ARN_RESOURCE_TYPE: &str = "datasource";

/// The partition every ARN this emulator mints is in.
const PARTITION: &str = "aws";

/// The ARN a data source of this account is addressed by, composed here from the fixed
/// parts of the form and the parts taken from the request and the caller's context — so an
/// assertion does not ask the service to confirm its own answer.
fn expected_arn(name: &str, region: &str) -> String {
    format!(
        "arn:{PARTITION}:{DATA_SOURCE_ARN_NAMESPACE}:{region}:{}:{DATA_SOURCE_ARN_RESOURCE_TYPE}/{name}",
        engine::emulator_account_id()
    )
}

/// One add to make, and therefore one identifier to read back on all three paths.
struct Row {
    /// What the case is called when an assertion fails.
    case: &'static str,
    /// The `DataSourceName` the add carries, which is also the name a read uses and the
    /// resource id the ARN ends in.
    name: String,
    /// The `DataSourceType` union, as the wire carries it.
    data_source_type: Value,
    /// The `OpenSearchArns` to send, absent where the union member asks for none.
    open_search_arns: Option<Vec<&'static str>>,
    /// The Region the add is signed for, which the ARN is built for.
    region: &'static str,
}

impl Row {
    /// The request body this row sends: every member it names and no member it does not.
    fn body(&self) -> Value {
        let mut body = json!({
            "DataSourceName": self.name,
            "DataSourceType": self.data_source_type,
        });
        if let Some(arns) = &self.open_search_arns {
            body["OpenSearchArns"] = json!(arns);
        }
        body
    }
}

/// `AddDirectQueryDataSource` signed for `region`, so the ARN the add publishes is built
/// for the Region the request names rather than for the harness's default.
///
/// The harness's own `call` fixes the credential scope's Region, so this builds the
/// request itself — the same bodiless-signature shape it uses, with the scope's Region as
/// the only difference.
async fn add_in_region(emulator: &Emulator, region: &str, body: Value) -> Answer {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("{PREFIX}/opensearch/directQueryDataSource"))
        .header("host", "es.amazonaws.com")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential={DEFAULT_ACCESS_KEY_ID}/20260101/{region}/es/aws4_request, \
                 SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    emulator.dispatch(request).await
}

/// `GetDirectQueryDataSource`:
/// `GET /2021-01-01/opensearch/directQueryDataSource/{DataSourceName}`.
async fn get(emulator: &Emulator, name: &str) -> Answer {
    emulator
        .call(
            "GET",
            &format!("{PREFIX}/opensearch/directQueryDataSource/{name}"),
            None,
        )
        .await
}

/// Every data source `ListDirectQueryDataSources` reports, as (name, ARN) pairs, following
/// the token it answers until a page ends the inventory.
async fn listed_identifiers(emulator: &Emulator, case: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let query = match &token {
            None => String::new(),
            Some(value) => format!("?nexttoken={value}"),
        };
        let answer = emulator
            .call(
                "GET",
                &format!("{PREFIX}/opensearch/directQueryDataSource{query}"),
                None,
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected 200 from ListDirectQueryDataSources, got {} with {:?}",
            answer.status, answer.body
        );
        let page = answer.body["DirectQueryDataSources"]
            .as_array()
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: expected the inventory to report a list, got {:?}",
                    answer.body
                )
            })
            .clone();
        for entry in &page {
            found.push((
                string_member(entry, "DataSourceName", case),
                string_member(entry, "DataSourceArn", case),
            ));
        }
        match answer.body["NextToken"].as_str() {
            None => return found,
            Some(next) => token = Some(next.to_owned()),
        }
    }
}

/// The rows every case below drives: the union member, the name's length and character
/// classes, and the Region the add is signed for all vary, so the form is asserted over
/// the CLASS of add rather than over one of them.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the shortest name the constraint allows, CloudWatchLog, the default Region",
            // `DirectQueryDataSourceName` is `@length(min: 3, max: 80)` with pattern
            // `^[a-z][a-z0-9_]+$`
            // (`smithy_query(query="operation",operation="AddDirectQueryDataSource")`).
            name: "abc".to_string(),
            data_source_type: cloud_watch(ROLE_ARN),
            open_search_arns: Some(vec![COLLECTION_ARN]),
            region: REGION,
        },
        Row {
            case: "a name at the published upper length bound, SecurityLake, another Region",
            name: format!("s{}", "o".repeat(79)),
            data_source_type: security_lake(ROLE_ARN),
            open_search_arns: Some(vec![COLLECTION_ARN]),
            region: "eu-west-1",
        },
        Row {
            case: "a name carrying digits and underscores, Prometheus, a third Region",
            name: "p_9_source_01".to_string(),
            data_source_type: prometheus(ROLE_ARN, WORKSPACE_ARN),
            open_search_arns: None,
            region: "ap-southeast-2",
        },
        Row {
            case: "a Region whose label carries no digit, CloudWatchLog",
            name: "cloudwatch_logs_source".to_string(),
            data_source_type: cloud_watch(ROLE_ARN),
            open_search_arns: Some(vec![COLLECTION_ARN]),
            region: "us-west-2",
        },
    ]
}

/// RULE: a direct query data source is identified by an ARN in the OpenSearch Service
/// namespace under the `datasource` resource type —
/// `arn:<partition>:opensearch:<region>:<account>:datasource/<name>` — whose partition is
/// the one this emulator mints in, whose Region is the one the request was signed for,
/// whose account is the one it serves and whose resource id is the name the add carried;
/// and every path that publishes that identifier publishes the same one.
#[tokio::test]
async fn a_data_source_is_identified_by_an_opensearch_namespace_datasource_arn() {
    let emulator = Emulator::new();
    let account = engine::emulator_account_id();
    let rows = rows();

    for row in &rows {
        let added = add_in_region(&emulator, row.region, row.body()).await;
        assert_eq!(
            added.status, 200,
            "case {}: expected 200 from the add, got {} with {:?}",
            row.case, added.status, added.body
        );
        let published = string_member(&added.body, "DataSourceArn", row.case);
        let expected = expected_arn(&row.name, row.region);
        assert_eq!(
            published, expected,
            "case {}: expected {expected:?}, got {published:?}",
            row.case
        );

        // The same value read field by field, so a failure names WHICH field left the
        // form rather than only that the strings differ.
        let fields: Vec<&str> = published.split(':').collect();
        assert_eq!(
            fields.len(),
            6,
            "case {}: expected the six ARN fields, got {published:?}",
            row.case
        );
        assert_eq!(
            fields[0], "arn",
            "case {}: expected the ARN prefix, got {published:?}",
            row.case
        );
        assert_eq!(
            fields[1], PARTITION,
            "case {}: expected the partition {PARTITION:?}, got {:?}",
            row.case, fields[1]
        );
        assert_eq!(
            fields[2], DATA_SOURCE_ARN_NAMESPACE,
            "case {}: expected the service namespace {DATA_SOURCE_ARN_NAMESPACE:?}, got {:?}",
            row.case, fields[2]
        );
        assert_eq!(
            fields[3], row.region,
            "case {}: expected the Region the request was signed for, got {:?}",
            row.case, fields[3]
        );
        assert_eq!(
            fields[4], account,
            "case {}: expected the account this emulator serves, got {:?}",
            row.case, fields[4]
        );
        assert_eq!(
            fields[5],
            format!("{DATA_SOURCE_ARN_RESOURCE_TYPE}/{}", row.name),
            "case {}: expected the data source's resource field, got {:?}",
            row.case,
            fields[5]
        );
    }

    // The single read publishes the identifier the add did, whatever Region the read is
    // signed for: the ARN names where the resource was made, not where it is read from.
    for row in &rows {
        let read = get(&emulator, &row.name).await;
        assert_eq!(
            read.status, 200,
            "case {}: expected 200 from the read, got {} with {:?}",
            row.case, read.status, read.body
        );
        let reported = string_member(&read.body, "DataSourceArn", row.case);
        let expected = expected_arn(&row.name, row.region);
        assert_eq!(
            reported, expected,
            "case {}: the read publishes the add's identifier, expected {expected:?}, got \
             {reported:?}",
            row.case
        );
    }

    // And so does the inventory, for every row at once.
    let inventory = listed_identifiers(&emulator, "the inventory").await;
    assert_eq!(
        inventory.len(),
        rows.len(),
        "case the inventory: expected one row per add, got {inventory:?}"
    );
    for row in &rows {
        let expected = expected_arn(&row.name, row.region);
        let found = inventory
            .iter()
            .find(|(name, _)| *name == row.name)
            .unwrap_or_else(|| {
                panic!(
                    "case {}: expected the inventory to report it, got {inventory:?}",
                    row.case
                )
            });
        assert_eq!(
            found.1, expected,
            "case {}: the inventory publishes the add's identifier, expected {expected:?}, \
             got {:?}",
            row.case, found.1
        );
    }
}

/// RULE: the ARN a data source's add publishes is the HANDLE the service's other surfaces
/// take it by — the tagging operations resolve the resource under it and an application
/// attaches the data source by it — so an identifier a client stored from one answer still
/// names the resource in a later call.
#[tokio::test]
async fn the_published_identifier_is_the_handle_the_other_surfaces_resolve() {
    let emulator = Emulator::new();
    let name = "handle_resolution_source";
    let case = "the published identifier";

    let added = add_in_region(
        &emulator,
        REGION,
        json!({
            "DataSourceName": name,
            "DataSourceType": cloud_watch(ROLE_ARN),
            "OpenSearchArns": [COLLECTION_ARN],
        }),
    )
    .await;
    assert_eq!(
        added.status, 200,
        "case {case}: expected 200 from the add, got {} with {:?}",
        added.status, added.body
    );
    let arn = string_member(&added.body, "DataSourceArn", case);
    let expected = expected_arn(name, REGION);
    assert_eq!(
        arn, expected,
        "case {case}: expected {expected:?}, got {arn:?}"
    );

    // The tagging surface reads the ARN for its form and then resolves the resource it
    // names, so a handle it cannot read, or one that resolves to nothing, is refused.
    let tags = vec![tag("team", "search")];
    let tagged = add_tags(&emulator, &arn, wire_tags(&tags)).await;
    assert_eq!(
        tagged.status, 200,
        "case {case}: expected the tagging surface to resolve it, got {} with {:?}",
        tagged.status, tagged.body
    );
    let stored = stored_tags(&emulator, &arn, case).await;
    assert_eq!(
        stored, tags,
        "case {case}: expected the tags written under the published identifier, got \
         {stored:?}"
    );

    // An attachment resolves the ARN as a data source of this account: a value naming no
    // kind of resource this service attaches is refused outright, and one that resolves to
    // nothing never reaches ATTACHED.
    let application = active_application(&emulator, "arnhandle").await;
    let attached = attach(&emulator, &application, json!({ "dataSourceArn": arn })).await;
    assert_eq!(
        attached.status, 200,
        "case {case}: expected the attach to take it, got {} with {:?}",
        attached.status, attached.body
    );
    poll_until(
        &format!("{case} reaching {ATTACHMENT_STATUS_ATTACHED}"),
        || async {
            let read = describe_attachment(&emulator, &application, &arn).await;
            read.body["status"].as_str() == Some(ATTACHMENT_STATUS_ATTACHED)
        },
    )
    .await;
}
