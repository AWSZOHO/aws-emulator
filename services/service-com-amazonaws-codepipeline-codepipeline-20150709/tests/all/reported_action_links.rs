// SPDX-License-Identifier: CC0-1.0

//! WHICH page the deep link an action's state carries names, and on WHOSE host.
//!
//! The rule under test: `ActionState$entityUrl` is the action type's published
//! `entityUrlTemplate` RESOLVED for the action and the read — the console substitution point
//! (`{Console}`) to the AWS management console base of the partition the Region read for
//! belongs to, `{Region}` to the Region the state is read for, and every `{Config:<property>}`
//! reference to the action's configuration value for that property — so the reported link
//! carries the published page's own fixed path, query and fragment on a console host and never
//! on the endpoint the caller reached this API at. A template that names its OWN host — a
//! partner's page, or one a caller registered — keeps that host, because that text is reported
//! rather than composed, and an action type publishing no template reports no link at all.
//!
//! The rows span what the rule generalises over: the action type (a source, an invoke, a
//! deploy, an approval gate that publishes no template, a partner integration whose template
//! names the partner's own host, and ones the CALLER registered, whose template names its
//! system in each of the three forms a URL reference can take plus one that names the
//! console), the configuration values its references resolve to, the Region the state is read
//! in — across three partitions — and the endpoint the reading request addressed (an address
//! with a port, a loopback name, a bracketed IPv6 literal, one of AWS's own hostnames on an
//! emulator served at a port, an in-process caller on a served emulator, and an emulator
//! served on no port at all), which the link's authority does NOT follow.
//!
//! Every assertion goes through the router, and every published template is read back out of
//! `ListActionTypes` rather than written out here: what is asserted is that the state resolves
//! the PUBLISHED template for the action, with the rows the issue cited pinned to the literal
//! URL they must report.

use serde_json::{json, Value};

use crate::pipeline_lifecycle::{build_stage, source_stage, Emulator, ROLE_ARN};

/// The scheme a console deep link is dialled over: the AWS management console is served over
/// HTTPS and nothing else, so both ends of a published template carry this scheme.
const CONSOLE_SCHEME: &str = "https://";

/// The AWS management console base a deep-link template opens at for `region`, written out
/// here rather than read off the implementation.
///
/// Source: the console host of each partition whose Regions carry a label prefix of their own
/// — `console.amazonaws.cn` for the China Regions (`cn-`) and `console.amazonaws-us-gov.com`
/// for the GovCloud Regions (`us-gov-`) — and `console.aws.amazon.com` for every Region of
/// the commercial partition. It is the base a published TEMPLATE carries and the base the
/// link an action's state reports carries too: a template of the catalog is a console deep
/// link at both ends.
pub(crate) fn console_base(region: &str) -> String {
    let host = if region.starts_with("cn-") {
        "console.amazonaws.cn"
    } else if region.starts_with("us-gov-") {
        "console.amazonaws-us-gov.com"
    } else {
        "console.aws.amazon.com"
    };
    format!("{CONSOLE_SCHEME}{host}")
}

/// One row of the table.
struct Row {
    case: &'static str,
    /// The base URL the emulator publishes, when it is served on a port.
    base: Option<&'static str>,
    /// The endpoint the reading request addressed.
    host: Option<&'static str>,
    /// The Region every call of the row is signed for.
    region: &'static str,
    /// The `ActionTypeId` of the action under test, and the owner filter the listing
    /// reports it under.
    category: &'static str,
    owner: &'static str,
    provider: &'static str,
    /// The action's own configuration — what the template's references resolve to.
    configuration: Value,
    /// Whether the action takes the source stage's artifact (its action type's
    /// `inputArtifactDetails` minimum).
    input_artifact: bool,
    /// The `entityUrlTemplate` to REGISTER the action type with, for a row whose owner is
    /// `Custom` — the template text is the caller's, so the forms a `UrlTemplate` may take
    /// are a row's to vary. `None` for an action type the service publishes itself.
    registered_template: Option<&'static str>,
    /// The link the row's read must report, written out in full. `None` for a row that is
    /// asserted against the published template alone.
    expected_url: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        // The two action types the issue cited, each pinned to the link it must report.
        Row {
            case: "a CodeCommit source read on the loopback data port",
            base: None,
            host: Some("127.0.0.1:37915"),
            region: "us-west-2",
            category: "Source",
            owner: "AWS",
            provider: "CodeCommit",
            configuration: json!({"RepositoryName": "etl-repo", "BranchName": "main"}),
            input_artifact: false,
            registered_template: None,
            expected_url: Some(
                "https://console.aws.amazon.com/codesuite/codecommit/repositories/\
                 etl-repo/browse/main?region=us-west-2",
            ),
        },
        Row {
            case: "a Lambda invoke read through a loopback name",
            base: None,
            host: Some("localhost:9297"),
            region: "us-east-1",
            category: "Invoke",
            owner: "AWS",
            provider: "Lambda",
            configuration: json!({"FunctionName": "transform", "UserParameters": "{}"}),
            input_artifact: false,
            registered_template: None,
            expected_url: Some(
                "https://console.aws.amazon.com/lambda/home?region=us-east-1\
                 #/functions/transform",
            ),
        },
        // An action type the issue did not cite, whose template carries its reference in a
        // path segment and the Region in the query.
        Row {
            case: "an S3 deploy read over an IPv6 loopback",
            base: None,
            host: Some("[::1]:9297"),
            region: "eu-west-2",
            category: "Deploy",
            owner: "AWS",
            provider: "S3",
            configuration: json!({
                "BucketName": "deploy-target",
                "Extract": "true",
                "ObjectKey": "app/release.zip",
            }),
            input_artifact: true,
            registered_template: None,
            expected_url: Some(
                "https://console.aws.amazon.com/s3/buckets/deploy-target?region=eu-west-2",
            ),
        },
        // The same deploy action in a CHINA Region: the Region is the template's own
        // substitution point, and the console the link opens at is that partition's.
        Row {
            case: "an S3 deploy read in a China Region",
            base: None,
            host: Some("127.0.0.1:37915"),
            region: "cn-north-1",
            category: "Deploy",
            owner: "AWS",
            provider: "S3",
            configuration: json!({"BucketName": "deploy-target", "Extract": "true"}),
            input_artifact: true,
            registered_template: None,
            expected_url: Some(
                "https://console.amazonaws.cn/s3/buckets/deploy-target?region=cn-north-1",
            ),
        },
        // And in a GOVCLOUD Region, read by an in-process caller on an emulator served on
        // no port at all: that partition's own console.
        Row {
            case: "a Lambda invoke read in a GovCloud Region on an unserved emulator",
            base: None,
            host: None,
            region: "us-gov-west-1",
            category: "Invoke",
            owner: "AWS",
            provider: "Lambda",
            configuration: json!({"FunctionName": "transform"}),
            input_artifact: false,
            registered_template: None,
            expected_url: Some(
                "https://console.amazonaws-us-gov.com/lambda/home\
                 ?region=us-gov-west-1#/functions/transform",
            ),
        },
        // A read that addressed one of AWS's OWN hostnames on an emulator served at a port:
        // the link is the console's whatever endpoint the read arrived at.
        Row {
            case: "a Lambda invoke read at an AWS hostname on a served emulator",
            base: Some("https://127.0.0.1:9443"),
            host: Some("codepipeline.us-west-2.amazonaws.com"),
            region: "us-west-2",
            category: "Invoke",
            owner: "AWS",
            provider: "Lambda",
            configuration: json!({"FunctionName": "transform"}),
            input_artifact: false,
            registered_template: None,
            expected_url: Some(
                "https://console.aws.amazon.com/lambda/home?region=us-west-2\
                 #/functions/transform",
            ),
        },
        Row {
            case: "a Step Functions invoke on an emulator served at its data port",
            base: Some("https://127.0.0.1:9443"),
            host: None,
            region: "ap-southeast-1",
            category: "Invoke",
            owner: "AWS",
            provider: "StepFunctions",
            configuration: json!({
                "StateMachineArn": "arn:aws:states:ap-southeast-1:000000000000:stateMachine:etl",
            }),
            input_artifact: false,
            registered_template: None,
            expected_url: None,
        },
        // A partner integration, whose published template names the PARTNER's own host: that
        // text is the partner's own, so the link reports it as published — the console point
        // is the only one a reported link resolves onto this emulator.
        Row {
            case: "a GitHub source action, whose template names the partner's host",
            base: None,
            host: Some("127.0.0.1:37915"),
            region: "us-east-2",
            category: "Source",
            owner: "ThirdParty",
            provider: "GitHub",
            configuration: json!({
                "Owner": "an-org",
                "Repo": "etl",
                "Branch": "release",
                "OAuthToken": "token",
            }),
            input_artifact: false,
            registered_template: None,
            expected_url: Some("https://github.com/an-org/etl/tree/release"),
        },
        Row {
            case: "an approval gate, whose action type publishes no template",
            base: None,
            host: Some("127.0.0.1:41001"),
            region: "us-east-1",
            category: "Approval",
            owner: "AWS",
            provider: "Manual",
            configuration: json!({"CustomData": "ship it"}),
            input_artifact: false,
            registered_template: None,
            expected_url: None,
        },
        // The three forms a registered `UrlTemplate` can name its system in — a scheme and
        // an authority, an authority alone, and a reference with neither — plus one naming
        // the console, which resolves to the partition's console the way a published
        // template's console point does.
        Row {
            case: "a registered template naming a scheme and a host, served on no port",
            base: None,
            host: None,
            region: "us-east-2",
            category: "Test",
            owner: "Custom",
            provider: "Nightly-Suite_1",
            configuration: json!({"JobName": "nightly"}),
            input_artifact: false,
            registered_template: Some("https://ci.example.test/jobs/{Config:JobName}/runs"),
            expected_url: Some("https://ci.example.test/jobs/nightly/runs"),
        },
        Row {
            case: "a registered template naming a host and no scheme",
            base: None,
            host: Some("127.0.0.1:37915"),
            region: "us-east-2",
            category: "Test",
            owner: "Custom",
            provider: "Nightly-Suite_2",
            configuration: json!({"JobName": "weekly"}),
            input_artifact: false,
            registered_template: Some("//ci.example.test/jobs/{Config:JobName}/runs"),
            expected_url: Some("//ci.example.test/jobs/weekly/runs"),
        },
        Row {
            case: "a registered template naming a path and no host at all",
            base: None,
            host: Some("localhost:9297"),
            region: "us-east-2",
            category: "Test",
            owner: "Custom",
            provider: "Nightly-Suite_3",
            configuration: json!({"JobName": "hourly"}),
            input_artifact: false,
            registered_template: Some("jobs/{Config:JobName}/runs"),
            expected_url: Some("jobs/hourly/runs"),
        },
        Row {
            case: "a registered template naming the console and the Region",
            base: None,
            host: Some("127.0.0.1:41001"),
            region: "ap-northeast-1",
            category: "Test",
            owner: "Custom",
            provider: "Nightly-Suite_4",
            configuration: json!({"JobName": "nightly-2"}),
            input_artifact: false,
            registered_template: Some(
                "{Console}/codesuite/settings/{Config:JobName}?region={Region}",
            ),
            expected_url: Some(
                "https://console.aws.amazon.com/codesuite/settings/nightly-2\
                 ?region=ap-northeast-1",
            ),
        },
    ]
}

/// The action under test, as a declared action of its own stage.
fn action_of(row: &Row) -> Value {
    let mut action = json!({
        "name": "Subject",
        "actionTypeId": {
            "category": row.category,
            "owner": row.owner,
            "provider": row.provider,
            "version": "1",
        },
        "configuration": row.configuration,
    });
    if row.input_artifact {
        action["inputArtifacts"] = json!([{"name": "SourceOut"}]);
    }
    if row.category == "Source" {
        action["outputArtifacts"] = json!([{"name": "SourceOut"}]);
    }
    action
}

/// The declaration the row's action is read out of, and the stage the state reports it
/// under: a source action is the pipeline's own source stage, and any other action acts on
/// what a source stage before it fetched (`state::validate_declaration` holds a
/// declaration to both).
fn declaration_of(row: &Row, name: &str) -> (Value, usize) {
    let (stages, stage_index) = if row.category == "Source" {
        (
            vec![
                json!({"name": "Source", "actions": [action_of(row)]}),
                build_stage("Build", 1),
            ],
            0,
        )
    } else {
        (
            vec![
                source_stage("Source"),
                json!({"name": "Subject", "actions": [action_of(row)]}),
            ],
            1,
        )
    };
    (
        json!({
            "name": name,
            "roleArn": ROLE_ARN,
            "artifactStore": {"type": "S3", "location": "my-bucket"},
            "stages": stages,
        }),
        stage_index,
    )
}

/// `template` as the link a caller FOLLOWS: every `{Config:<property>}` reference replaced by
/// `configuration`'s value for that property.
///
/// The console base and the Region the published template carries are already the ones the
/// listing was read for, and the link an action's state reports carries the same two — which
/// is the rule itself: one text, published and reported on the partition's console — so what
/// this fills in is the per-action references and nothing else.
pub(crate) fn resolved(template: &str, configuration: &Value) -> String {
    let mut link = template.to_string();
    for (property, value) in configuration.as_object().into_iter().flatten() {
        let value = value.as_str().unwrap_or_default();
        link = link.replace(&format!("{{Config:{property}}}"), value);
    }
    link
}

/// The `entityUrlTemplate` the listing publishes for one action type in `region`, or
/// `None` when that action type publishes none.
async fn published_template(emulator: &Emulator, row: &Row) -> Option<String> {
    let catalog = emulator
        .ok_addressed(
            row.region,
            row.host,
            "ListActionTypes",
            &json!({"actionOwnerFilter": row.owner}),
        )
        .await;
    catalog["actionTypes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|entry| {
            entry["id"]["category"] == json!(row.category)
                && entry["id"]["provider"] == json!(row.provider)
        })
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: the listing publishes the action type under test, got {catalog}",
                row.case
            )
        })["settings"]["entityUrlTemplate"]
        .as_str()
        .map(str::to_string)
}

/// Register the row's action type when the CALLER owns it, with the template the row
/// names.
async fn register_if_custom(emulator: &Emulator, row: &Row) {
    let Some(template) = row.registered_template else {
        return;
    };
    emulator
        .ok_addressed(
            row.region,
            row.host,
            "CreateCustomActionType",
            &json!({
                "category": row.category,
                "provider": row.provider,
                "version": "1",
                "settings": {
                    "entityUrlTemplate": template,
                },
                "configurationProperties": [{
                    "name": "JobName",
                    "required": true,
                    "key": true,
                    "secret": false,
                    "queryable": false,
                }],
                "inputArtifactDetails": {"minimumCount": 0, "maximumCount": 1},
                "outputArtifactDetails": {"minimumCount": 0, "maximumCount": 1},
            }),
        )
        .await;
}

/// The `entityUrl` the stored pipeline `pipeline` reports for the row's action, read at the
/// endpoint `host`.
async fn link_read_at(
    emulator: &Emulator,
    row: &Row,
    pipeline: &str,
    host: Option<&str>,
) -> Option<String> {
    let (_declaration, stage_index) = declaration_of(row, pipeline);
    let state = emulator
        .ok_addressed(
            row.region,
            host,
            "GetPipelineState",
            &json!({"name": pipeline}),
        )
        .await;
    state["stageStates"][stage_index]["actionStates"][0]
        .get("entityUrl")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The `entityUrl` the row's pipeline reports for its action under test, and the template
/// the listing publishes for that action type.
async fn reported_link(
    emulator: &Emulator,
    row: &Row,
    pipeline: &str,
) -> (Option<String>, Option<String>) {
    let (declaration, _stage_index) = declaration_of(row, pipeline);
    emulator
        .ok_addressed(
            row.region,
            row.host,
            "CreatePipeline",
            &json!({"pipeline": declaration}),
        )
        .await;
    let template = published_template(emulator, row).await;
    let reported = link_read_at(emulator, row, pipeline, row.host).await;
    (reported, template)
}

#[tokio::test]
async fn an_action_state_links_the_page_its_action_types_template_names() {
    for (index, row) in rows().into_iter().enumerate() {
        let emulator = Emulator::served_at(row.base);
        register_if_custom(&emulator, &row).await;

        let pipeline = format!("linked-{index}");
        let (reported, template) = reported_link(&emulator, &row, &pipeline).await;

        let Some(template) = template else {
            assert_eq!(
                reported, None,
                "case {:?}: the action type publishes no template, so the state reports no \
                 link, got {reported:?}",
                row.case
            );
            continue;
        };

        let expected = resolved(&template, &row.configuration);
        assert!(
            !expected.contains("{Config:") && !expected.contains("{Region}"),
            "case {:?}: every reference of the published template is resolved by the \
             action's configuration and the Region read for, got {expected:?}",
            row.case
        );
        assert_eq!(
            reported.as_deref(),
            Some(expected.as_str()),
            "case {:?}: expected the published template resolved for the action \
             ({expected:?}), got {reported:?}",
            row.case
        );
        // The rows the issue cited, and the ones whose template this suite registered,
        // also state the whole link they must report.
        if let Some(pinned) = row.expected_url {
            assert_eq!(
                reported.as_deref(),
                Some(pinned),
                "case {:?}: expected {pinned:?}, got {reported:?}",
                row.case
            );
        }
    }
}

/// RULE, read as the invariant it exists for: the link an action's state reports is a CONSOLE
/// deep link, so a template's console point resolves to the management console of the Region's
/// partition whatever endpoint the READ arrived at — never to the endpoint the caller reached
/// this API at — while a template naming its own host reports that host whatever endpoint the
/// read arrived at.
#[tokio::test]
async fn a_reported_link_opens_on_the_consoles_host_whatever_endpoint_the_read_arrived_at() {
    // The endpoints one stored pipeline is read at: an address with a port, a loopback name,
    // a bracketed IPv6 literal, one of AWS's own hostnames, and an in-process caller that
    // addressed none.
    let endpoints: [Option<&str>; 5] = [
        Some("127.0.0.1:37915"),
        Some("localhost:9297"),
        Some("[::1]:9297"),
        Some("codepipeline.us-west-2.amazonaws.com"),
        None,
    ];
    let emulator = Emulator::served_at(None);
    let console = Row {
        case: "an action type publishing a console page",
        base: None,
        host: None,
        region: "us-west-2",
        category: "Deploy",
        owner: "AWS",
        provider: "S3",
        configuration: json!({"BucketName": "deploy-target", "Extract": "true"}),
        input_artifact: true,
        registered_template: None,
        expected_url: None,
    };
    let partner = Row {
        case: "a registered action type naming its own host",
        base: None,
        host: None,
        region: "us-west-2",
        category: "Test",
        owner: "Custom",
        provider: "Nightly-Suite_5",
        configuration: json!({"JobName": "nightly"}),
        input_artifact: false,
        registered_template: Some("https://ci.example.test/jobs/{Config:JobName}/runs"),
        expected_url: Some("https://ci.example.test/jobs/nightly/runs"),
    };
    register_if_custom(&emulator, &partner).await;
    for (row, name) in [(&console, "console-page"), (&partner, "partner-page")] {
        let (declaration, _stage_index) = declaration_of(row, name);
        emulator
            .ok_addressed(
                row.region,
                None,
                "CreatePipeline",
                &json!({"pipeline": declaration}),
            )
            .await;
    }
    // The page the console template names, which every read reports whatever endpoint it
    // arrives at: its own fixed path and the Region read for, on the partition's console.
    let page = "/s3/buckets/deploy-target?region=us-west-2";

    for host in endpoints {
        let link = link_read_at(&emulator, &console, "console-page", host)
            .await
            .unwrap_or_else(|| {
                panic!("case {host:?}: the S3 deploy action's state links its page")
            });
        let expected = format!("{}{page}", console_base(console.region));
        assert_eq!(
            link, expected,
            "case {host:?}: expected the published page on the partition's console \
             ({expected:?}), got {link:?}"
        );
        assert!(
            !link.contains("127.0.0.1")
                && !link.contains("localhost")
                && !link.contains("[::1]")
                && !link.contains(smithy_server_runtime::UNSERVED_URL_BASE),
            "case {host:?}: a console deep link names no endpoint of this emulator's, got \
             {link:?}"
        );

        let partner_link = link_read_at(&emulator, &partner, "partner-page", host)
            .await
            .unwrap_or_else(|| {
                panic!("case {host:?}: the registered action type's state links its system")
            });
        assert_eq!(
            partner_link.as_str(),
            partner.expected_url.unwrap_or_default(),
            "case {host:?}: a template naming its own host reports it whatever endpoint \
             the read arrived at, got {partner_link:?}"
        );
    }
}

/// RULE, read in the other direction: the Region the state is read FOR is the Region the
/// template's own `{Region}` point carries and the partition whose console the link opens at,
/// so one stored action read in several Regions names each Region's own page.
#[tokio::test]
async fn the_region_the_state_is_read_for_is_the_one_the_link_names() {
    let emulator = Emulator::served_at(None);
    /// The row under test, read for `region`.
    fn lambda_in(region: &'static str) -> Row {
        Row {
            case: "one pipeline read for several Regions",
            base: None,
            host: None,
            region,
            category: "Invoke",
            owner: "AWS",
            provider: "Lambda",
            configuration: json!({"FunctionName": "transform"}),
            input_artifact: false,
            registered_template: None,
            expected_url: None,
        }
    }

    // One Region of each partition whose Regions carry a label prefix of their own, and two
    // of the commercial partition.
    for region in ["us-west-2", "eu-central-1", "cn-north-1", "us-gov-west-1"] {
        let in_region = lambda_in(region);
        let pipeline = format!("regional-{region}");
        let (declaration, _stage_index) = declaration_of(&in_region, &pipeline);
        emulator
            .ok_addressed(
                region,
                None,
                "CreatePipeline",
                &json!({"pipeline": declaration}),
            )
            .await;
        let template = published_template(&emulator, &in_region)
            .await
            .unwrap_or_else(|| {
                panic!("case {region:?}: the Lambda action type publishes a template")
            });
        let link_base = console_base(region);
        let expected = resolved(&template, &in_region.configuration);
        assert!(
            expected.starts_with(&link_base) && expected.contains(region),
            "case {region:?}: the published template names the console and the Region with \
             the placeholders a read resolves, got {expected:?}"
        );
        let reported = link_read_at(&emulator, &in_region, &pipeline, None)
            .await
            .unwrap_or_default();
        assert_eq!(
            reported, expected,
            "case {region:?}: expected the page the Region's own template lays out \
             ({expected:?}), got {reported:?}"
        );
    }
}

/// RULE, asserted on the AUTHORITY component alone: the host of the deep link an action's
/// state reports is the AWS management console of the partition the Region read for belongs
/// to, so it is never the endpoint the reading request addressed, whichever provider
/// published the template the link resolves from.
///
/// The rows differ along what the rule generalises over: the Region the state is read for —
/// one of every partition whose Regions carry a label prefix of their own plus Regions of the
/// commercial partition, including one past the prefixes the implementation lists — and the
/// action type whose template the link comes from.
#[tokio::test]
async fn a_reported_deep_links_authority_is_the_partitions_console_host() {
    // (the Region a state is read for, the console host its partition is administered
    // through). Source: the Region-label prefixes AWS partitions by — `cn-` for the China
    // Regions and `us-gov-` for the GovCloud Regions — with every other Region, `ap-south-2`
    // among them, in the commercial partition.
    let regions: [(&str, &str); 5] = [
        ("us-west-2", "console.aws.amazon.com"),
        ("ap-south-2", "console.aws.amazon.com"),
        ("eu-west-3", "console.aws.amazon.com"),
        ("cn-northwest-1", "console.amazonaws.cn"),
        ("us-gov-east-1", "console.amazonaws-us-gov.com"),
    ];
    // The endpoint every read below addresses: the link's own host follows none of it.
    let reading_endpoint = "127.0.0.1:44329";
    // The action types the link comes from, with the configuration their templates name.
    let actions: [(&str, &str, Value); 2] = [
        (
            "Source",
            "CodeCommit",
            json!({"RepositoryName": "etl-repo", "BranchName": "main"}),
        ),
        ("Invoke", "Lambda", json!({"FunctionName": "transform"})),
    ];

    let emulator = Emulator::served_at(None);
    for (index, (region, console_host)) in regions.into_iter().enumerate() {
        for (category, provider, configuration) in actions.clone() {
            let row = Row {
                case: "a console deep link read for one partition",
                base: None,
                host: Some(reading_endpoint),
                region,
                category,
                owner: "AWS",
                provider,
                configuration,
                input_artifact: false,
                registered_template: None,
                expected_url: None,
            };
            let pipeline = format!("partitioned-{index}-{provider}");
            let (declaration, _stage_index) = declaration_of(&row, &pipeline);
            emulator
                .ok_addressed(
                    region,
                    row.host,
                    "CreatePipeline",
                    &json!({"pipeline": declaration}),
                )
                .await;
            let link = link_read_at(&emulator, &row, &pipeline, row.host)
                .await
                .unwrap_or_else(|| {
                    panic!(
                        "case {region:?}/{provider}: this action type publishes a deep link, \
                         so the state reports one"
                    )
                });
            // The authority of the reported link: what follows the scheme up to the first
            // path, query or fragment delimiter.
            let authority = link
                .strip_prefix(CONSOLE_SCHEME)
                .and_then(|rest| rest.split(['/', '?', '#']).next());
            assert_eq!(
                authority,
                Some(console_host),
                "case {region:?}/{provider}: expected the partition's console host \
                 {console_host:?}, got {authority:?} in {link:?}"
            );
            assert!(
                !link.contains(reading_endpoint),
                "case {region:?}/{provider}: a console deep link names no endpoint this \
                 API is reached at, got {link:?}"
            );
            assert!(
                link.contains(region) && !link.contains('{'),
                "case {region:?}/{provider}: the link names the Region read for and leaves \
                 no reference unresolved, got {link:?}"
            );
        }
    }
}
