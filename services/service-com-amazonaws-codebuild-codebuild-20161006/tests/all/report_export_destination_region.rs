// SPDX-License-Identifier: CC0-1.0

//! Where a report group's export destination says its raw data goes, across the REGIONS a
//! report group can be configured in — driven over the wire the router serves (`POST /`
//! with `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1) through the harness
//! [`super::project_build_lifecycle`] owns.
//!
//! The rule under test: the members of `S3ReportExportConfig` the SERVICE supplies rather
//! than the client — the form the raw data is written in
//! (`$packaging`, "NONE ... the default if packaging is not specified") and the key it is
//! encrypted under (`$encryptionKey`, the account's managed Amazon S3 key when the request
//! names none) — are resolved on the WRITE against the Region the request was signed for,
//! so every later read of the record reports them whatever Region that read is signed for.
//!
//! `tests/all/resolved_record_members.rs` beside this one covers the same two members over
//! the destinations one Region can be asked for; this suite adds what that one does not
//! reach: the Region field of the managed key is the configuring request's own, and the
//! stored value is reported unchanged by a read signed for a different Region.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::project_build_lifecycle::{call_in, emulator};
use super::read_response_shape::at;

/// The managed Amazon S3 key a destination naming none is encrypted under, in `region`.
///
/// The alias path is the fixed text AWS documents for that managed key
/// (`Project$encryptionKey`: "CodeBuild uses the managed CMK for Amazon Simple Storage
/// Service (Amazon S3)"); the partition is this emulator's, and the Region and account are
/// environment values — the Region being the one the configuring request was signed for,
/// which is what this suite is about. Written out here rather than taken from the service,
/// so the assertion states the form rather than repeating the code under test.
fn managed_s3_key(region: &str) -> String {
    format!(
        "arn:aws:kms:{region}:{}:alias/aws/s3",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// Create the report group `name` in `region` with the export configuration
/// `export_config`, asserting it succeeded, and hand back the record.
async fn create_report_group_in(
    router: &MultiServiceRouter,
    region: &str,
    name: &str,
    export_config: Value,
) -> Value {
    let (status, body) = call_in(
        router,
        region,
        "CreateReportGroup",
        json!({"name": name, "type": "TEST", "exportConfig": export_config}),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateReportGroup {name:?} in {region}: expected 200, got {status} with {body}"
    );
    body["reportGroup"].clone()
}

/// An `S3` export configuration for `bucket`, with `members` merged into its destination.
fn s3_export(bucket: &str, members: Value) -> Value {
    let mut destination = json!({"bucket": bucket});
    if let (Value::Object(target), Value::Object(extra)) = (&mut destination, members) {
        target.extend(extra);
    }
    json!({"exportConfigType": "S3", "s3Destination": destination})
}

/// RULE: the key a report group's exported raw data is encrypted under and the form that
/// data is written in are resolved when the configuration is PERSISTED — the values the
/// request named, and otherwise the account's managed Amazon S3 key in the Region the
/// request configuring the destination was signed for and the documented default packaging
/// — so every read reports them, whichever Region the read itself is signed for.
///
/// The rows differ along what the rule generalises over: the Region the destination is
/// configured in (four of them), each `ReportPackagingType` value
/// (`smithy_query(query="shape",shape="ReportPackagingType")`: ZIP | NONE), whether the
/// request names packaging or a key at all, and whether the destination names a path.
#[tokio::test]
async fn an_export_destination_states_the_managed_key_of_the_region_it_was_configured_in() {
    // Every group is created against ONE emulator, so the read below asks about all of
    // them at once — and is signed for a Region of its own, which the stored records are
    // not resolved against.
    let router = emulator();
    // (case, the Region the create is signed for, the `exportConfig` it carries, the
    // packaging and the key the record states)
    let rows: Vec<(&str, &str, Value, Value, Value)> = vec![
        (
            "a destination naming neither packaging nor a key",
            "us-west-2",
            s3_export("report-bucket", json!({})),
            json!("NONE"),
            json!(managed_s3_key("us-west-2")),
        ),
        (
            "a destination packaging its raw data as a zip, in another Region",
            "eu-west-1",
            s3_export("report-bucket", json!({"packaging": "ZIP"})),
            json!("ZIP"),
            json!(managed_s3_key("eu-west-1")),
        ),
        (
            "a destination under a path naming the default packaging explicitly",
            "ap-southeast-2",
            s3_export("report-bucket", json!({"packaging": "NONE", "path": "runs"})),
            json!("NONE"),
            json!(managed_s3_key("ap-southeast-2")),
        ),
        (
            // A key the request names is the key the record states, in every Region: the
            // Region decides only the managed key an unnamed one resolves to.
            "a destination naming its own key",
            "us-east-1",
            s3_export("report-bucket", json!({"encryptionKey": "alias/reports"})),
            json!("NONE"),
            json!("alias/reports"),
        ),
    ];

    let mut created: Vec<(&str, String, Value, Value, Value)> = Vec::new();
    for (index, (case, region, export_config, packaging, key)) in rows.into_iter().enumerate() {
        let name = format!("export-region-{index:02}");
        let record = create_report_group_in(&router, region, &name, export_config).await;
        assert_eq!(
            at(&record, "exportConfig.s3Destination.packaging"),
            packaging,
            "case {case:?} / CreateReportGroup: expected the packaging {packaging}, got {record}"
        );
        assert_eq!(
            at(&record, "exportConfig.s3Destination.encryptionKey"),
            key,
            "case {case:?} / CreateReportGroup: expected the encryption key {key}, got {record}"
        );
        let arn = record["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a created report group carries an arn"))
            .to_string();
        created.push((case, arn, record, packaging, key));
    }

    // ONE read naming every group, signed for a Region none of them was configured in: the
    // members are reported as the create resolved them, so nothing is recomputed against
    // the Region of the read.
    let arns: Vec<String> = created.iter().map(|(_, arn, ..)| arn.clone()).collect();
    let reading_region = "eu-central-1";
    let (status, read) = call_in(
        &router,
        reading_region,
        "BatchGetReportGroups",
        json!({"reportGroupArns": arns}),
    )
    .await;
    assert_eq!(
        status, 200,
        "BatchGetReportGroups over every group: expected 200, got {status} with {read}"
    );
    for (position, (case, _, record, packaging, key)) in created.iter().enumerate() {
        let reported = &read["reportGroups"][position];
        assert_eq!(
            at(reported, "exportConfig.s3Destination.packaging"),
            *packaging,
            "case {case:?} / BatchGetReportGroups: expected the packaging {packaging}, got \
             {reported}"
        );
        assert_eq!(
            at(reported, "exportConfig.s3Destination.encryptionKey"),
            *key,
            "case {case:?} / BatchGetReportGroups read in {reading_region}: expected the \
             encryption key {key}, got {reported}"
        );
        // A read states the group's TAG SET, which a create that named no tag answered
        // without; everything else is the stored record verbatim.
        let mut expected = record.clone();
        expected["tags"] = json!([]);
        assert_eq!(
            reported, &expected,
            "case {case:?}: BatchGetReportGroups must report the stored record verbatim, got \
             {read}"
        );
    }
}
