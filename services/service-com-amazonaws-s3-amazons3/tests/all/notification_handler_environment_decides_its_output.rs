// SPDX-License-Identifier: CC0-1.0

//! WHERE a converting handler writes when the location is its function's own CONFIGURATION
//! rather than a constant in its source — over both ways a run of that function is started.
//!
//! RULE: a function's configured environment variables — "environment variables that are
//! accessible from function code during execution" (`CreateFunction$Environment`) — are in force
//! for EVERY run of that function, whichever caller started it: a client's own `Invoke` and the
//! asynchronous invocation a bucket's notification configuration makes are the same execution
//! environment, so a handler that derives its output location from a variable writes to the same
//! derived location in both, and two functions configured with different values write to
//! different ones.
//!
//! That is the one leg of the canonical event-driven conversion pipeline none of this crate's
//! other notification suites reaches. [`crate::notification_lambda_handler_run`] owns the
//! emulator, the deployment package and the estate (role, function, grant, bucket, armed
//! configuration) and pins WHICH keys an armed configuration publishes;
//! [`crate::notification_covers_writes_after_it_is_recorded`] pins the configuration's own edges
//! in time; [`crate::notification_probe_rounds_convert_each_admitted_write`] pins successive
//! rounds of probe writes. In every one of them the handler carries its output prefix as a
//! LITERAL and is only ever started by the bucket, so none of them can tell a runtime that
//! exports a function's configured variables from one that does not, and none drives the
//! BACKFILL — the client's own `Invoke` of the same function for the objects that predate the
//! configuration, which is the only way such an object is ever processed, because an event that
//! fires before the configuration is recorded is never delivered.
//!
//! The rows differ along what the rule generalises over: the VALUE the variable carries (a single
//! element, a nested path), WHO started the run (the client's own `Invoke`, the bucket's
//! delivery), WHEN the source was written (before the configuration was recorded, after it), and
//! the shape of the source key (flat, nested under the filtered prefix).
//!
//! Each source holds its OWN rows, so no conversion can stand in for another's, and each
//! conversion is read back the way a client reads it: the object at the derived key, its served
//! media type, and the cells of the worksheet inside the package it holds.

use std::time::Instant;

use base64::Engine as _;
use serde_json::{json, Value};

use crate::bucket_lifecycle::elements_of;
use crate::notification_lambda_handler_run::{
    package, Emulator, BUDGET, FUNCTIONS_URI, HANDLER, INVOKE_ACTION, LOOK, REGION, S3_PRINCIPAL,
    XMLNS,
};

/// The bucket both converters are armed on, and the execution role they run as.
const BUCKET: &str = "etl-environment-derived-output";
const ROLE: &str = "etl-environment-derived-output-role";

/// The suffix every configuration here filters on, which is the one thing the two
/// configurations share.
const FILTER_SUFFIX: &str = ".csv";

/// The event class the configurations name: the whole-type wildcard that stands for every way an
/// object is created (`smithy_query(query="shape",shape="Event")`).
const OBJECT_CREATED: &str = "s3:ObjectCreated:*";

/// The variable whose value decides where a conversion lands.
const OUTPUT_PREFIX_VARIABLE: &str = "OUTPUT_PREFIX";

/// The media type an Office Open XML spreadsheet package is served under, which the handler
/// stamps its own write with.
const WORKBOOK_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

/// The first four bytes of a zip local file header, which is what makes a package a package.
const ZIP_MAGIC: &str = "PK\u{3}\u{4}";

/// The parts an Office Open XML spreadsheet package carries.
const OPC_PARTS: [&str; 5] = [
    "[Content_Types].xml",
    "_rels/.rels",
    "xl/workbook.xml",
    "xl/_rels/workbook.xml.rels",
    "xl/worksheets/sheet1.xml",
];

/// The handler both converters run: for each record it is handed it reads the object the record
/// named, turns the CSV it holds into a minimal Office Open XML spreadsheet package with the
/// standard library's own archive writer, and stores that package through the AWS SDK its runtime
/// supplies — so the write is a real Amazon S3 call made with the function's own execution-role
/// credentials.
///
/// WHERE it stores it is read from the environment the execution environment exports, at IMPORT
/// time, exactly as a handler configured through `Environment` reads it: a runtime that does not
/// export the function's configured variables cannot even import this module.
///
/// The archive is written STORED (`zipfile.ZIP_STORED`) rather than deflated, so the worksheet
/// part can be read out of the stored package itself and the assertions below can be about the
/// cells the handler really wrote.
const CONVERTING_HANDLER: &str = r#"
import csv
import io
import os
import zipfile

import boto3

CLIENT = boto3.client("s3")

OUTPUT_PREFIX = os.environ["OUTPUT_PREFIX"]

SPREADSHEET = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"

CONTENT_TYPES = (
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
    '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
    '<Default Extension="rels" ContentType='
    '"application/vnd.openxmlformats-package.relationships+xml"/>'
    '<Default Extension="xml" ContentType="application/xml"/>'
    '<Override PartName="/xl/workbook.xml" ContentType='
    '"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>'
    '<Override PartName="/xl/worksheets/sheet1.xml" ContentType='
    '"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
    "</Types>"
)

ROOT_RELATIONSHIPS = (
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
    '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
    '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/'
    'relationships/officeDocument" Target="xl/workbook.xml"/>'
    "</Relationships>"
)

WORKBOOK = (
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
    '<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" '
    'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">'
    '<sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>'
)

WORKBOOK_RELATIONSHIPS = (
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
    '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
    '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/'
    'relationships/worksheet" Target="worksheets/sheet1.xml"/>'
    "</Relationships>"
)


def _column(index):
    name = ""
    index += 1
    while index:
        index, remainder = divmod(index - 1, 26)
        name = chr(ord("A") + remainder) + name
    return name


def _sheet(rows):
    body = []
    for number, row in enumerate(rows, start=1):
        cells = "".join(
            '<c r="%s%d" t="inlineStr"><is><t>%s</t></is></c>'
            % (_column(column), number, value)
            for column, value in enumerate(row)
        )
        body.append('<row r="%d">%s</row>' % (number, cells))
    return (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
        "<sheetData>%s</sheetData></worksheet>" % "".join(body)
    )


def _output_key(key):
    stem = key.rsplit("/", 1)[-1].rsplit(".", 1)[0]
    return OUTPUT_PREFIX + stem + ".xlsx"


def lambda_handler(event, context):
    written = []
    for record in event["Records"]:
        bucket = record["s3"]["bucket"]["name"]
        key = record["s3"]["object"]["key"]
        source = CLIENT.get_object(Bucket=bucket, Key=key)["Body"].read().decode("utf-8")
        rows = [row for row in csv.reader(io.StringIO(source)) if row]
        buffer = io.BytesIO()
        with zipfile.ZipFile(buffer, "w", zipfile.ZIP_STORED) as archive:
            archive.writestr("[Content_Types].xml", CONTENT_TYPES)
            archive.writestr("_rels/.rels", ROOT_RELATIONSHIPS)
            archive.writestr("xl/workbook.xml", WORKBOOK)
            archive.writestr("xl/_rels/workbook.xml.rels", WORKBOOK_RELATIONSHIPS)
            archive.writestr("xl/worksheets/sheet1.xml", _sheet(rows))
        output = _output_key(key)
        CLIENT.put_object(
            Bucket=bucket,
            Key=output,
            Body=buffer.getvalue(),
            ContentType=SPREADSHEET,
        )
        written.append(output)
    return {"written": written}
"#;

/// One converter: a function configured with its own `OUTPUT_PREFIX`, armed for its own source
/// prefix on the shared bucket.
struct Converter {
    case: &'static str,
    name: &'static str,
    /// What the function's `Environment` carries as [`OUTPUT_PREFIX_VARIABLE`], and so where its
    /// conversions must land.
    output_prefix: &'static str,
    /// The prefix its notification configuration filters source keys by.
    source_prefix: &'static str,
}

/// The two converters, differing in the VALUE their variable carries — one element, and a path
/// several elements deep — so a conversion that landed under the other's prefix fails its row.
const CONVERTERS: [Converter; 2] = [
    Converter {
        case: "a single-element output prefix",
        name: "etl-converter-flat",
        output_prefix: "converted/",
        source_prefix: "raw/",
    },
    Converter {
        case: "an output prefix several elements deep",
        name: "etl-converter-nested",
        output_prefix: "xlsx/out/",
        source_prefix: "incoming/",
    },
];

/// Who starts a run of the handler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Start {
    /// The client's own `Invoke`, which is how an object written BEFORE the configuration was
    /// recorded is ever processed.
    Backfill,
    /// The asynchronous invocation the bucket's notification configuration makes.
    Delivery,
}

/// One row: a source object, which converter it reaches, and how that run is started.
struct Row {
    case: &'static str,
    /// Index into [`CONVERTERS`].
    converter: usize,
    start: Start,
    key: &'static str,
}

/// The table. Each converter is driven by BOTH starts, so the row that differs from another only
/// in who started the run isolates exactly that.
const ROWS: [Row; 4] = [
    Row {
        case: "a seeded key backfilled by the client's own invoke",
        converter: 0,
        start: Start::Backfill,
        key: "raw/orders-2026-01.csv",
    },
    Row {
        case: "a fresh key the armed configuration delivers",
        converter: 0,
        start: Start::Delivery,
        key: "raw/probe-fresh.csv",
    },
    Row {
        case: "a seeded key backfilled into a nested output prefix",
        converter: 1,
        start: Start::Backfill,
        key: "incoming/ledger.csv",
    },
    Row {
        case: "a nested fresh key delivered into a nested output prefix",
        converter: 1,
        start: Start::Delivery,
        key: "incoming/2026/01/statement.csv",
    },
];

/// The rows the source object at `key` holds: its own, so one row's conversion can never satisfy
/// another's.
fn source_rows(key: &str) -> Vec<Vec<String>> {
    let stem = stem_of(key);
    vec![
        vec!["order".to_string(), "total".to_string()],
        vec![format!("{stem}-1"), "42".to_string()],
        vec![format!("{stem}-2"), "7".to_string()],
    ]
}

/// The CSV text those rows are written as.
fn csv_text(rows: &[Vec<String>]) -> Vec<u8> {
    let mut text = String::new();
    for row in rows {
        text.push_str(&row.join(","));
        text.push('\n');
    }
    text.into_bytes()
}

/// The last element of `key`, with its extension dropped — what the handler names its output
/// after.
fn stem_of(key: &str) -> &str {
    let name = key.rsplit('/').next().unwrap_or(key);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// Where the conversion of `key` must land for `converter`: the variable's value, the key's stem
/// and the package's extension.
fn output_key(converter: &Converter, key: &str) -> String {
    format!("{}{}.xlsx", converter.output_prefix, stem_of(key))
}

/// The letters a spreadsheet addresses the column at `index` by, which is how a cell reference is
/// spelled.
fn column_name(index: usize) -> String {
    let mut name = String::new();
    let mut left = index + 1;
    while left > 0 {
        let remainder = (left - 1) % 26;
        name.insert(0, char::from(b'A' + u8::try_from(remainder).unwrap_or(0)));
        left = (left - 1) / 26;
    }
    name
}

/// The container that arms the bucket: one Lambda configuration per converter, each filtered to
/// its own prefix and the shared suffix. The Lambda list is bound as
/// `CloudFunctionConfiguration` and its ARN member as `CloudFunction`
/// (`smithy_query(query="shape",shape="NotificationConfiguration")`).
fn armed_configuration(account: &str) -> String {
    let configurations: String = CONVERTERS
        .iter()
        .map(|converter| {
            format!(
                "<CloudFunctionConfiguration><Id>{}</Id>\
                 <CloudFunction>{}</CloudFunction><Event>{OBJECT_CREATED}</Event>\
                 <Filter><S3Key>\
                 <FilterRule><Name>prefix</Name><Value>{}</Value></FilterRule>\
                 <FilterRule><Name>suffix</Name><Value>{FILTER_SUFFIX}</Value></FilterRule>\
                 </S3Key></Filter></CloudFunctionConfiguration>",
                converter.name,
                function_arn(account, converter.name),
                converter.source_prefix,
            )
        })
        .collect();
    format!("<NotificationConfiguration xmlns=\"{XMLNS}\">{configurations}</NotificationConfiguration>")
}

/// The ARN of the function named `name` in this account.
fn function_arn(account: &str, name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:{account}:function:{name}")
}

/// The object at `key`, once it is served: waited for by LOOKING for it rather than by sleeping a
/// span of this suite's own choosing. Answers the body and the media type it was served under.
async fn converted_within(
    emulator: &Emulator,
    case: &str,
    key: &str,
) -> (String, Option<String>) {
    let deadline = Instant::now() + BUDGET;
    loop {
        let answer = emulator.s3("GET", &format!("/{BUCKET}/{key}"), &[]).await;
        if answer.status == 200 {
            return (answer.body, answer.content_type);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: nothing was ever written to {key:?} (the last read answered {} with \
             {})",
            answer.status,
            answer.body
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Assert that what was served at `key` is the package the handler built out of `rows`: an archive
/// carrying every part of an Office Open XML spreadsheet, whose worksheet holds the source's own
/// cells at the references the format addresses them by.
fn assert_package_holds(case: &str, key: &str, served: &str, rows: &[Vec<String>]) {
    assert!(
        served.starts_with(ZIP_MAGIC),
        "case {case:?}: expected the object at {key:?} to be an archive, got {} byte(s)",
        served.len()
    );
    for part in OPC_PARTS {
        assert!(
            served.contains(part),
            "case {case:?}: expected the package at {key:?} to hold the part {part:?}, got {} \
             byte(s)",
            served.len()
        );
    }
    let sheet = served
        .split("<sheetData>")
        .nth(1)
        .and_then(|rest| rest.split("</sheetData>").next())
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the package at {key:?} to hold a worksheet, got {} \
                 byte(s)",
                served.len()
            )
        });
    for (index, row) in rows.iter().enumerate() {
        for (column, cell) in row.iter().enumerate() {
            let reference = format!("{}{}", column_name(column), index + 1);
            let written =
                format!("<c r=\"{reference}\" t=\"inlineStr\"><is><t>{cell}</t></is></c>");
            assert!(
                sheet.contains(&written),
                "case {case:?}: expected the worksheet in {key:?} to hold the source cell \
                 {cell:?} at {reference:?}, got {sheet}"
            );
        }
    }
}

/// RULE: a function's configured environment variables are in force for every run of it, whichever
/// caller started it — so the handler's derived output lands under the prefix its own function was
/// configured with, for the client's backfill `Invoke` and for the bucket's own delivery alike.
#[tokio::test]
async fn a_functions_configured_output_prefix_holds_for_every_run_of_it() {
    let emulator = Emulator::new();
    let account = engine::emulator_account_id();

    // The execution role the handler's own Amazon S3 calls are made as: the read of the source
    // object and the write of the conversion are judged against the policies really in force on
    // it.
    emulator
        .query(
            "setup",
            "iam",
            "CreateRole",
            &[
                ("RoleName", ROLE.to_string()),
                (
                    "AssumeRolePolicyDocument",
                    json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "lambda.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    })
                    .to_string(),
                ),
            ],
        )
        .await;
    emulator
        .query(
            "setup",
            "iam",
            "PutRolePolicy",
            &[
                ("RoleName", ROLE.to_string()),
                ("PolicyName", "convert".to_string()),
                (
                    "PolicyDocument",
                    json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": ["s3:GetObject", "s3:PutObject"],
                            "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
                        }],
                    })
                    .to_string(),
                ),
            ],
        )
        .await;

    emulator
        .s3_ok("setup", "PUT", &format!("/{BUCKET}"), &[])
        .await;

    // The SEEDS: written before any configuration is recorded, so the bucket publishes no event
    // for them and the client's own `Invoke` is the only way they are ever processed.
    for row in ROWS.iter().filter(|row| row.start == Start::Backfill) {
        emulator
            .s3_ok(
                row.case,
                "PUT",
                &format!("/{BUCKET}/{}", row.key),
                &csv_text(&source_rows(row.key)),
            )
            .await;
    }

    // Both functions, each carrying its own output prefix in its `Environment`. They are created
    // before either is waited for, so the two provisioning windows the clock owes run together.
    for converter in &CONVERTERS {
        let created = emulator
            .lambda(
                "POST",
                FUNCTIONS_URI,
                serde_json::to_vec(&json!({
                    "FunctionName": converter.name,
                    "Role": format!("arn:aws:iam::{account}:role/{ROLE}"),
                    "Runtime": "python3.12",
                    "Handler": HANDLER,
                    "Timeout": 60,
                    "Environment": {
                        "Variables": {
                            OUTPUT_PREFIX_VARIABLE: converter.output_prefix,
                        },
                    },
                    "Code": {
                        "ZipFile": base64::engine::general_purpose::STANDARD
                            .encode(package(CONVERTING_HANDLER)),
                    },
                }))
                .expect("the create body serializes"),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: CreateFunction must succeed, got {} with {}",
            converter.case, created.status, created.body
        );
    }
    for converter in &CONVERTERS {
        let case = converter.case;
        let deadline = Instant::now() + BUDGET;
        loop {
            let read = emulator
                .lambda(
                    "GET",
                    &format!("{FUNCTIONS_URI}/{}", converter.name),
                    Vec::new(),
                )
                .await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: GetFunction must succeed, got {} with {}",
                read.status, read.body
            );
            let reported: Value = serde_json::from_str(&read.body).unwrap_or(Value::Null);
            let state = reported["Configuration"]["State"].as_str().unwrap_or("");
            if state == "Active" {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the function never reached Active, last reported {state:?}"
            );
            tokio::time::sleep(LOOK).await;
        }
        // The grant Amazon S3 reads before it records a configuration naming the function: "in
        // the case of Lambda destinations, Amazon S3 verifies that the Lambda function
        // permissions grant Amazon S3 permission to invoke the function from the Amazon S3
        // bucket" (`PutBucketNotificationConfiguration`'s own documentation).
        let granted = emulator
            .lambda(
                "POST",
                &format!("{FUNCTIONS_URI}/{}/policy", converter.name),
                serde_json::to_vec(&json!({
                    "StatementId": "s3-invoke",
                    "Action": INVOKE_ACTION,
                    "Principal": S3_PRINCIPAL,
                    "SourceArn": format!("arn:aws:s3:::{BUCKET}"),
                }))
                .expect("the permission body serializes"),
            )
            .await;
        assert_eq!(
            granted.status, 201,
            "case {case:?}: AddPermission must succeed, got {} with {}",
            granted.status, granted.body
        );
    }

    emulator
        .s3_ok(
            "setup",
            "PUT",
            &format!("/{BUCKET}?notification"),
            armed_configuration(account).as_bytes(),
        )
        .await;

    // The DISCOVERY the backfill is driven off: the seeds are listed under the prefix their
    // converter is armed for, which is how a client finds the objects that predate the
    // configuration.
    for row in ROWS.iter().filter(|row| row.start == Start::Backfill) {
        let converter = &CONVERTERS[row.converter];
        let prefix = converter.source_prefix.replace('/', "%2F");
        let answer = emulator
            .s3(
                "GET",
                &format!("/{BUCKET}?list-type=2&prefix={prefix}"),
                &[],
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: ListObjectsV2 must succeed, got {} with {}",
            row.case, answer.status, answer.body
        );
        let keys = elements_of(&answer.body, "Key");
        assert!(
            keys.contains(&row.key.to_string()),
            "case {:?}: expected the listing under {:?} to report the seeded {:?}, got {keys:?}",
            row.case,
            converter.source_prefix,
            row.key
        );
    }

    // The DELIVERED rows: written after the configuration was recorded, so the bucket publishes
    // them with no further call. Their conversions are the barrier that proves the pipeline is
    // live and has drained its events.
    for row in ROWS.iter().filter(|row| row.start == Start::Delivery) {
        emulator
            .s3_ok(
                row.case,
                "PUT",
                &format!("/{BUCKET}/{}", row.key),
                &csv_text(&source_rows(row.key)),
            )
            .await;
    }
    for row in ROWS.iter().filter(|row| row.start == Start::Delivery) {
        let converter = &CONVERTERS[row.converter];
        let target = output_key(converter, row.key);
        let (served, content_type) = converted_within(&emulator, row.case, &target).await;
        assert_eq!(
            content_type.as_deref(),
            Some(WORKBOOK_CONTENT_TYPE),
            "case {:?}: expected {target:?} to be served as the package the handler stamped it, \
             got {content_type:?}",
            row.case
        );
        assert_package_holds(row.case, &target, &served, &source_rows(row.key));
    }

    // The seeds are STILL unconverted — read only now, after a write made later than they were
    // has been delivered and converted, so this is the delivery the bucket never made rather
    // than one it has not made yet.
    for row in ROWS.iter().filter(|row| row.start == Start::Backfill) {
        let target = output_key(&CONVERTERS[row.converter], row.key);
        let answer = emulator
            .s3("GET", &format!("/{BUCKET}/{target}"), &[])
            .await;
        assert_eq!(
            answer.status, 404,
            "case {:?}: {:?} was written before the configuration was recorded, so nothing may \
             have been published for it; the read of {target:?} answered {} with {}",
            row.case, row.key, answer.status, answer.body
        );
    }

    // The BACKFILL: the client invokes the same function itself, once per seeded object, with the
    // event envelope the bucket would have carried.
    for row in ROWS.iter().filter(|row| row.start == Start::Backfill) {
        let converter = &CONVERTERS[row.converter];
        let target = output_key(converter, row.key);
        let answered = emulator
            .lambda(
                "POST",
                &format!("{FUNCTIONS_URI}/{}/invocations", converter.name),
                serde_json::to_vec(&json!({
                    "Records": [{
                        "s3": {
                            "bucket": {"name": BUCKET},
                            "object": {"key": row.key},
                        },
                    }],
                }))
                .expect("the invoke payload serializes"),
            )
            .await;
        assert_eq!(
            answered.status, 200,
            "case {:?}: Invoke must succeed, got {} with {}",
            row.case, answered.status, answered.body
        );
        let reported: Value = serde_json::from_str(&answered.body).unwrap_or(Value::Null);
        assert_eq!(
            reported["written"],
            json!([target.clone()]),
            "case {:?}: expected the run to report the object it wrote at {target:?}, got {}",
            row.case,
            answered.body
        );
        let (served, content_type) = converted_within(&emulator, row.case, &target).await;
        assert_eq!(
            content_type.as_deref(),
            Some(WORKBOOK_CONTENT_TYPE),
            "case {:?}: expected {target:?} to be served as the package the handler stamped it, \
             got {content_type:?}",
            row.case
        );
        assert_package_holds(row.case, &target, &served, &source_rows(row.key));
    }

    // And nothing landed under the OTHER converter's prefix: the two functions were configured
    // with different values, so a conversion under the wrong one is the variable not being in
    // force.
    for converter in &CONVERTERS {
        let prefix = converter.output_prefix.replace('/', "%2F");
        let answer = emulator
            .s3(
                "GET",
                &format!("/{BUCKET}?list-type=2&prefix={prefix}"),
                &[],
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: ListObjectsV2 must succeed, got {} with {}",
            converter.case, answer.status, answer.body
        );
        let mut held = elements_of(&answer.body, "Key");
        held.sort();
        let mut expected: Vec<String> = ROWS
            .iter()
            .filter(|row| CONVERTERS[row.converter].name == converter.name)
            .map(|row| output_key(converter, row.key))
            .collect();
        expected.sort();
        assert_eq!(
            held, expected,
            "case {:?}: expected {:?} to hold exactly this converter's conversions, got {held:?}",
            converter.case, converter.output_prefix
        );
    }
}
