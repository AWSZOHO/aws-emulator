// SPDX-License-Identifier: CC0-1.0

//! WHERE a reported `DataType` comes from, end to end over the front door.
//!
//! RULE under test: "the data type of the parameter, such as `text`, `aws:ec2:image`, or
//! `json`. The default is `text`" (`smithy_query(query="doc", shape="Parameter",
//! member="DataType")`) — the data type of a parameter is the one DECLARED for its version by
//! whoever wrote it, reported back unchanged by every read, and the default when the write
//! declared none; it is never derived from the value, so a value in the required format of some
//! other data type does not change the member. In the hierarchy AWS publishes its own parameters
//! in, which no caller can write, the writer is the PUBLISHER of the hierarchy a name lies in:
//! the publishers that declare none report the default, image-valued aliases included.
//!
//! Every case goes through the wire a client uses: `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body (`OPERATIONS.md`, "Wire
//! protocol"). Nothing reaches into a state struct; the harness is this crate's own
//! ([`super::public_parameter_catalog`]), which mounts Amazon EC2 beside Parameter Store so an
//! image-valued case can carry an id that service really serves.
//!
//! The rows differ along what the rule generalises over: whether the write declared a data type
//! and which one, whether the value is shaped like the identifier the image data type validates,
//! and which of the four readers answers — the single read, the batch read, the hierarchy read
//! and the metadata read, so no reader can disagree with another about the member.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::parameter_store::{call, published_image_id};
use super::public_parameter_catalog::{
    emulator, is_ami_id, listing, published_data_type, PUBLISHED_DATA_TYPE,
};

/// The data types the rows declare, from the listing `PutParameter` documents
/// (`smithy_query(query="doc", shape="PutParameterRequest", member="DataType")`: "The following
/// data type values are supported. text aws:ec2:image aws:ssm:integration").
const DATA_TYPE_TEXT: &str = "text";

/// See [`DATA_TYPE_TEXT`].
const DATA_TYPE_EC2_IMAGE: &str = "aws:ec2:image";

/// See [`DATA_TYPE_TEXT`].
const DATA_TYPE_INTEGRATION: &str = "aws:ssm:integration";

/// The hierarchy the written rows live in — the account's own, which is the only one a caller
/// may write.
const WRITTEN_PATH: &str = "/data-type-cases";

/// One parameter the account WRITES: what the write declares, and what its value looks like.
struct Written {
    /// What it is, for a case label.
    case: &'static str,
    /// The leaf below [`WRITTEN_PATH`] it is written under.
    leaf: &'static str,
    /// The `DataType` the write declares, or `None` to leave it to the service's default.
    declared: Option<&'static str>,
    /// Whether its value is the id of an image the account can describe, rather than a plain
    /// string — the shape a read must NOT read a data type off.
    image_valued: bool,
    /// Its value when it is not image-valued.
    plain_value: &'static str,
}

/// The written rows: every documented data type, declared and omitted, over both value shapes
/// the rule has to tell apart.
const WRITTEN: &[Written] = &[
    Written {
        case: "no data type declared, over a plain value",
        leaf: "plain-default",
        declared: None,
        image_valued: false,
        plain_value: "a-plain-value",
    },
    Written {
        case: "no data type declared, over a value shaped like an image id",
        leaf: "image-shaped-default",
        declared: None,
        image_valued: true,
        plain_value: "",
    },
    Written {
        case: "the default declared over a value shaped like an image id",
        leaf: "image-shaped-text",
        declared: Some(DATA_TYPE_TEXT),
        image_valued: true,
        plain_value: "",
    },
    Written {
        case: "the image data type declared over an image id",
        leaf: "image-typed",
        declared: Some(DATA_TYPE_EC2_IMAGE),
        image_valued: true,
        plain_value: "",
    },
    Written {
        case: "the integration data type declared over a plain value",
        leaf: "integration-typed",
        declared: Some(DATA_TYPE_INTEGRATION),
        image_valued: false,
        plain_value: "https://example.invalid/webhook",
    },
];

/// The published names the second suite reads: namespaces of different publishers and name
/// forms, both image-valued and fact-valued, and both a publisher that declares a data type of
/// its own and publishers that declare none.
///
/// SOURCE: the namespaces this emulator's published catalog holds — the AMI aliases AWS
/// publishes an operating system's current build under (Amazon EC2 User Guide, "Use a Systems
/// Manager parameter instead of an AMI ID"), the `image_id` leaf and the facts beside it in a
/// service's recommended-image hierarchy (Amazon ECS Developer Guide, "Retrieve Amazon
/// ECS-optimized AMI metadata"), the Ubuntu Server hierarchy Canonical publishes a release's
/// current build through, and the Global Infrastructure reference data published in the same
/// hierarchy by nothing that owns an image.
const PUBLISHED_NAMES: &[&str] = &[
    "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-arm64",
    "/aws/service/ami-windows-latest/Windows_Server-2022-English-Full-Base",
    "/aws/service/ecs/optimized-ami/amazon-linux-2023/recommended/image_id",
    "/aws/service/ecs/optimized-ami/amazon-linux-2023/recommended/os",
    "/aws/service/canonical/ubuntu/server/22.04/stable/current/amd64/hvm/ebs-gp2/ami-id",
    "/aws/service/global-infrastructure/regions/us-west-2/longName",
];

/// The `DataType` of one reported parameter, with the reader that reported it named in the
/// failure.
fn data_type_of(case: &str, reader: &str, parameter: &Value) -> String {
    parameter["DataType"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: {reader} reports a DataType for every parameter: {parameter}")
        })
        .to_string()
}

/// The hierarchy `name` lies in: "the hierarchy is the parameter name except the last part of
/// the parameter" (`smithy_query(query="doc", shape="GetParametersByPathRequest",
/// member="Path")`).
fn hierarchy_of(name: &str) -> String {
    let (above, _leaf) = name
        .rsplit_once('/')
        .unwrap_or_else(|| panic!("a hierarchical name has a parent: {name}"));
    above.to_string()
}

/// What each of the four readers reports as `name`'s data type, as `(reader, data type)`.
async fn reported_data_types(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> Vec<(&'static str, String)> {
    let mut reported = Vec::new();

    let (status, single) = call(router, "GetParameter", &json!({ "Name": name })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetParameter for {name}, got {status} with \
         {single}"
    );
    reported.push((
        "GetParameter",
        data_type_of(case, "GetParameter", &single["Parameter"]),
    ));

    let (status, batch) = call(router, "GetParameters", &json!({ "Names": [name] })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetParameters for {name}, got {status} with \
         {batch}"
    );
    let entries = batch["Parameters"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        entries.len(),
        1,
        "case {case:?}: expected GetParameters to resolve {name} once, got {batch}"
    );
    reported.push((
        "GetParameters",
        data_type_of(case, "GetParameters", &entries[0]),
    ));

    let hierarchy = hierarchy_of(name);
    let page = listing(router, case, &hierarchy, false).await;
    let found = page
        .iter()
        .find(|parameter| parameter["Name"].as_str() == Some(name))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the read of {hierarchy} to report {name}")
        });
    reported.push((
        "GetParametersByPath",
        data_type_of(case, "GetParametersByPath", found),
    ));

    let (status, described) = call(
        router,
        "DescribeParameters",
        &json!({
            "ParameterFilters": [{ "Key": "Name", "Option": "Equals", "Values": [name] }]
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeParameters for {name}, got {status} with \
         {described}"
    );
    let metadata = described["Parameters"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        metadata.len(),
        1,
        "case {case:?}: expected the metadata read to describe {name} once, got {described}"
    );
    reported.push((
        "DescribeParameters",
        data_type_of(case, "DescribeParameters", &metadata[0]),
    ));

    reported
}

/// RULE: the data type a write DECLARED is what every reader reports, and a write that declared
/// none reports the default — whatever the value looks like, so a value shaped like an image id
/// written as text stays text.
#[tokio::test]
async fn every_read_reports_the_data_type_the_write_declared() {
    let router = emulator();
    // An `aws:ec2:image` parameter lands only when its value names an image the account can
    // see, so the image-valued rows take their value from the published catalogue rather than
    // inventing an id.
    let image_id = published_image_id(&router).await;
    assert!(
        is_ami_id(&image_id),
        "the published alias must resolve to an AMI id for the image-valued rows, got \
         {image_id:?}"
    );

    for row in WRITTEN {
        let case = row.case;
        let name = format!("{WRITTEN_PATH}/{}", row.leaf);
        let value = if row.image_valued {
            image_id.clone()
        } else {
            row.plain_value.to_string()
        };
        let mut body = json!({ "Name": name, "Type": "String", "Value": value });
        if let Some(declared) = row.declared {
            body["DataType"] = json!(declared);
        }
        let (status, written) = call(&router, "PutParameter", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from PutParameter for {name}, got {status} with \
             {written}"
        );

        let expected = row.declared.unwrap_or(DATA_TYPE_TEXT);
        for (reader, actual) in reported_data_types(&router, case, &name).await {
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {reader} to report DataType {expected} for {name}, got \
                 {actual:?}"
            );
        }
    }
}

/// RULE, on the hierarchy nothing can write: a published name reports the data type its
/// PUBLISHER records through every reader, so an AWS-published name whose value IS an image id is
/// reported under what its publisher recorded — the default where that publisher declares none —
/// just as a published fact is.
#[tokio::test]
async fn every_read_of_a_published_name_reports_what_its_publisher_records() {
    let router = emulator();

    let mut image_valued = 0_usize;
    let mut image_typed = 0_usize;
    let mut default_typed = 0_usize;
    for name in PUBLISHED_NAMES {
        let case = format!("published name {name}");
        let expected = published_data_type(name);
        if expected == PUBLISHED_DATA_TYPE {
            default_typed += 1;
        } else {
            image_typed += 1;
        }
        let (status, single) = call(&router, "GetParameter", &json!({ "Name": name })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetParameter, got {status} with {single}"
        );
        let value = single["Parameter"]["Value"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if is_ami_id(&value) {
            image_valued += 1;
        }
        for (reader, actual) in reported_data_types(&router, &case, name).await {
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {reader} to report DataType {expected} for the value \
                 {value:?}, got {actual:?}"
            );
        }
    }
    assert!(
        image_valued > 0 && image_typed > 0 && default_typed > 0,
        "the rows must include an image-valued name and publishers on both sides of the data \
         type for this to be the contrast, got {image_valued} image-valued, {image_typed} \
         image-typed and {default_typed} default-typed"
    );
}
