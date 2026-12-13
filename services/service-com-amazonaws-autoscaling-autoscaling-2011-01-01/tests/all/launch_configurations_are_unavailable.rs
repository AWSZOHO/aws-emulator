// SPDX-License-Identifier: CC0-1.0

//! The launch configuration surface, end to end over the awsQuery wire.
//!
//! Launch configurations are not a resource this account can create: every
//! `CreateLaunchConfiguration` call that states a launch source is refused with HTTP 400 and
//! the error code `UnsupportedOperation` (a `Sender` fault), whatever else it carries, and a
//! call that states none is refused for its own parameters first (`ValidationError`,
//! `the_launch_source_is_validated_before_the_account_refusal` in
//! `refusal_classification_and_wording`). The rest of the surface follows from that —
//! `DescribeLaunchConfigurations` reports the required-but-empty `LaunchConfigurations`
//! element for every page it can be asked for, `DeleteLaunchConfiguration` answers
//! `ValidationError` for every name, and a group that names a launch configuration cannot be
//! created either.
//!
//! Each assertion below spans a SET of requests, because none of this behaviour
//! depends on any one request's values.

use std::sync::Arc;
use std::time::SystemTime;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;

use crate::support::{borrowed, new_engine, p, query, router_with, tag_value, tag_values, xml_unescape};

/// Whether the response carries the `LaunchConfigurations` element at all — the
/// member is `@required`, so it must be PRESENT and empty, never absent.
fn carries_the_launch_configurations_element(xml: &str) -> bool {
    xml.contains("<LaunchConfigurations>") || xml.contains("<LaunchConfigurations/>")
}

/// One request, named by the case it stands for.
type RequestCase<'a> = (&'static str, Vec<(&'a str, &'a str)>);

/// Every `CreateLaunchConfiguration` request that states a launch source is refused with
/// HTTP 400 / `UnsupportedOperation`, whatever else it carries, and stores nothing.
///
/// The rows differ along everything such a request can differ along: which optional
/// members it sets, how many, their size, the launch source it names (an image
/// and instance type, an instance to copy), and a name at each end of the
/// modelled `XmlStringMaxLen255` length range.
#[tokio::test]
async fn every_launch_configuration_create_is_refused() {
    let engine = new_engine();
    let router = router_with(engine.clone());

    let longest_name = "n".repeat(255);
    let cases: Vec<RequestCase<'_>> = vec![
        (
            "the required member and the smallest launch source",
            vec![
                ("LaunchConfigurationName", "lc-bare"),
                ("ImageId", "ami-0123456789abcdef0"),
                ("InstanceType", "t3.micro"),
            ],
        ),
        (
            "the usual create: a name, an image and an instance type",
            vec![
                ("LaunchConfigurationName", "lc-usual"),
                ("ImageId", "ami-0123456789abcdef0"),
                ("InstanceType", "t3.micro"),
            ],
        ),
        (
            "a different image and a different instance type",
            vec![
                ("LaunchConfigurationName", "lc-other"),
                ("ImageId", "ami-00000000000000000"),
                ("InstanceType", "m5.24xlarge"),
            ],
        ),
        (
            "copied from a running EC2 instance instead",
            vec![
                ("LaunchConfigurationName", "lc-from-instance"),
                ("InstanceId", "i-0123456789abcdef0"),
            ],
        ),
        (
            "every optional member the operation takes, set at once",
            vec![
                ("LaunchConfigurationName", "lc-full"),
                ("ImageId", "ami-0123456789abcdef0"),
                ("InstanceType", "t3.micro"),
                ("KeyName", "a-key-pair"),
                ("SecurityGroups.member.1", "sg-01234567"),
                ("SecurityGroups.member.2", "sg-89abcdef"),
                ("ClassicLinkVPCId", "vpc-01234567"),
                ("ClassicLinkVPCSecurityGroups.member.1", "sg-0f0f0f0f"),
                ("UserData", "#!/bin/sh\necho hello\n"),
                ("KernelId", "aki-01234567"),
                ("RamdiskId", "ari-01234567"),
                ("BlockDeviceMappings.member.1.DeviceName", "/dev/xvda"),
                ("BlockDeviceMappings.member.1.Ebs.VolumeSize", "8"),
                ("InstanceMonitoring.Enabled", "false"),
                ("SpotPrice", "0.010"),
                ("IamInstanceProfile", "an-instance-profile"),
                ("EbsOptimized", "true"),
                ("AssociatePublicIpAddress", "true"),
                ("PlacementTenancy", "dedicated"),
                ("MetadataOptions.HttpTokens", "required"),
            ],
        ),
        (
            // `LaunchConfigurationName` is `XmlStringMaxLen255`, so this is the
            // longest name the boundary validator lets through.
            "a name at the top of the modelled length range",
            vec![
                ("LaunchConfigurationName", longest_name.as_str()),
                ("ImageId", "ami-0123456789abcdef0"),
                ("InstanceType", "t3.micro"),
            ],
        ),
        (
            "a name that would be rejected as a group name, with a colon in it",
            vec![
                ("LaunchConfigurationName", "lc:with:colons"),
                ("ImageId", "ami-0123456789abcdef0"),
                ("InstanceType", "t3.micro"),
            ],
        ),
    ];

    for (case, params) in &cases {
        let (status, body) = query(&router, "CreateLaunchConfiguration", params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {body}"
        );
        assert!(
            body.contains("<Code>UnsupportedOperation</Code>"),
            "case {case:?}: expected the UnsupportedOperation code, got {body}"
        );
        assert!(
            body.contains("<Type>Sender</Type>"),
            "case {case:?}: a refused create is a Sender fault, got {body}"
        );
        assert!(
            body.contains("launch templates"),
            "case {case:?}: the refusal must point the caller at launch templates, got {body}"
        );
    }

    // Not one of them stored anything: the describe reports the empty element,
    // and the store itself holds no launch configuration.
    let (status, body) = query(&router, "DescribeLaunchConfigurations", &[]).await;
    assert_eq!(
        status, 200,
        "DescribeLaunchConfigurations after the refusals: got {status}: {body}"
    );
    assert!(
        tag_values(&body, "LaunchConfigurationName").is_empty(),
        "a refused create must store nothing, got {body}"
    );
    let state = autoscaling::state::service_state(&*engine).expect("the service store");
    assert!(
        state.lock().launch_configurations.is_empty(),
        "a refused create must leave the store empty, got {:?}",
        state.lock().launch_configurations
    );

    // And each name the refused creates used is still unknown to every reader.
    for (case, params) in &cases {
        let name = params
            .iter()
            .find(|(key, _)| *key == "LaunchConfigurationName")
            .map(|(_, value)| *value)
            .expect("every case names the configuration");
        let (status, body) = query(
            &router,
            "DescribeLaunchConfigurations",
            &[("LaunchConfigurationNames.member.1", name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: describing the refused name got {status}: {body}"
        );
        assert!(
            tag_values(&body, "LaunchConfigurationName").is_empty(),
            "case {case:?}: the refused name must describe as absent, got {body}"
        );
        assert!(
            carries_the_launch_configurations_element(&body),
            "case {case:?}: the required LaunchConfigurations element must be present, got {body}"
        );
    }
}

/// `DescribeLaunchConfigurations` answers 200 with the required-but-empty
/// `LaunchConfigurations` element for every request shape it can be asked for — and refuses a
/// `NextToken` it did not itself issue, which is no position in its list at all.
#[tokio::test]
async fn describing_launch_configurations_always_answers_the_empty_element() {
    let engine = new_engine();
    let router = router_with(engine.clone());

    // (case, the request's parameters)
    let cases: Vec<RequestCase<'_>> = vec![
        ("no parameters at all", vec![]),
        ("one name", vec![("LaunchConfigurationNames.member.1", "lc-1")]),
        (
            "several names",
            vec![
                ("LaunchConfigurationNames.member.1", "lc-1"),
                ("LaunchConfigurationNames.member.2", "lc-2"),
                ("LaunchConfigurationNames.member.3", "lc-3"),
            ],
        ),
        ("the smallest page", vec![("MaxRecords", "1")]),
        ("the documented default page", vec![("MaxRecords", "50")]),
        ("the documented maximum page", vec![("MaxRecords", "100")]),
        (
            // A token names a position in a page SEQUENCE, which the page size the request
            // states beside it is part of: with no page size there is no sequence to resume,
            // so the read serves its first page (see
            // `a_launch_configuration_page_token_this_read_did_not_issue_is_refused`).
            "a token with no page size beside it",
            vec![("NextToken", "not-a-token")],
        ),
    ];

    for (case, params) in &cases {
        let (status, body) = query(&router, "DescribeLaunchConfigurations", params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status}: {body}"
        );
        assert!(
            carries_the_launch_configurations_element(&body),
            "case {case:?}: the required LaunchConfigurations element must be present, got {body}"
        );
        assert!(
            tag_values(&body, "LaunchConfigurationName").is_empty(),
            "case {case:?}: the list must be empty, got {body}"
        );
        assert!(
            tag_values(&body, "NextToken").is_empty(),
            "case {case:?}: a single empty page carries no NextToken, got {body}"
        );
    }

    // A `MaxRecords` outside the documented range (1..=100) is still refused:
    // that is a bad request, not a page the service cannot fill.
    for (case, max_records) in [
        ("below the smallest page", "0"),
        ("a negative page size", "-1"),
        ("one past the documented maximum", "101"),
        ("far past the documented maximum", "4096"),
    ] {
        let (status, body) = query(
            &router,
            "DescribeLaunchConfigurations",
            &[("MaxRecords", max_records)],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {body}"
        );
        assert!(
            body.contains("<Code>ValidationError</Code>"),
            "case {case:?}: expected the ValidationError code, got {body}"
        );
    }
}

/// The whole sentence this read refuses a `NextToken` it did not issue with: the past-tense
/// sentence quoting the token the caller sent, which is its only variable part. Written out
/// here rather than taken from the implementation, so a wrong sentence there cannot make a row
/// pass.
fn invalid_next_token_message(token: &str) -> String {
    format!("The token '{token}' was invalid")
}

/// RULE: "The token for the next set of items to return. (You received this token from a
/// previous call.)" — a `NextToken` presented with the page SIZE the sequence it names was
/// produced under is resolved, and one this read never issued names no position in that
/// sequence and is refused HTTP 400 / `InvalidNextToken` quoting it; a token presented with no
/// page size names no sequence to resume at all, and the read serves its first page.
///
/// The rows span the forms a token a caller could submit takes — free text, a bare offset, a
/// value spelled like an item's own name, a token another read of this service issued, and
/// text carrying characters the answer's envelope escapes — each presented both ways, and over
/// two selections of this read.
#[tokio::test]
async fn a_launch_configuration_page_token_this_read_did_not_issue_is_refused() {
    let engine = new_engine();
    let router = router_with(engine.clone());
    seed_launch_configurations(&engine, &["lc-a", "lc-b", "lc-c"]);

    // A token another paginated read of this service DID issue, which is still not a position
    // in this read's list.
    let (status, body) = query(
        &router,
        "DescribeAutoScalingGroups",
        &[("MaxRecords", "1")],
    )
    .await;
    assert_eq!(
        status, 200,
        "the read that issues the foreign token must answer 200, got {status}: {body}"
    );
    let foreign = tag_values(&body, "NextToken").first().cloned();

    let mut tokens: Vec<String> = vec![
        "not-a-real-token".to_string(),
        "0".to_string(),
        "1".to_string(),
        "9999".to_string(),
        "lc-a".to_string(),
        "lc-b".to_string(),
        "page 2 of 3".to_string(),
        "<token & 'quoted'>".to_string(),
    ];
    tokens.extend(foreign);

    for token in &tokens {
        // Presented with a page size, the token is resolved — and refused, since this read
        // issued none of these.
        for selection in [
            Vec::new(),
            vec![("LaunchConfigurationNames.member.1", "lc-a")],
        ] {
            let case = format!("the token {token:?} beside a page size");
            let mut params = vec![("NextToken", token.as_str()), ("MaxRecords", "2")];
            params.extend(selection.iter().copied());
            let (status, body) = query(&router, "DescribeLaunchConfigurations", &params).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status}: {body}"
            );
            let code = tag_value(&body, "Code");
            let message = xml_unescape(&tag_value(&body, "Message"));
            assert_eq!(
                (code.as_str(), message.as_str()),
                ("InvalidNextToken", invalid_next_token_message(token).as_str()),
                "case {case:?}: expected the InvalidNextToken refusal quoting the token, got \
                 {code:?} with {message:?}"
            );
        }

        // Presented with no page size, the same token names no sequence to resume: the read
        // serves its first page.
        let case = format!("the token {token:?} with no page size");
        let (status, body) = query(
            &router,
            "DescribeLaunchConfigurations",
            &[("NextToken", token.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the first page, got {status}: {body}"
        );
        assert_eq!(
            tag_values(&body, "LaunchConfigurationName"),
            vec![
                "lc-a".to_string(),
                "lc-b".to_string(),
                "lc-c".to_string()
            ],
            "case {case:?}: expected the whole first page, got {body}"
        );
    }

    // The control: the same read with no token at all is served, so no row above passed
    // because the read refuses everything.
    let (status, body) = query(&router, "DescribeLaunchConfigurations", &[]).await;
    assert_eq!(
        status, 200,
        "the read with no token must be served, got {status}: {body}"
    );
}

/// RULE: a token this read ISSUED resumes the page after the one it was handed back with,
/// whatever page size the next call states — including none at all, which is the shape a
/// client walking this read's own default page sends: the page size is not part of the
/// selection a cursor is bound to, so a walk started without `MaxRecords` advances on the
/// tokens it is handed instead of being served its first page again.
///
/// The rows differ in the page size the walk states — none (the read's own default) and a
/// size of its own — and the collection is one item past that default, so the walk takes more
/// than one page either way.
#[tokio::test]
async fn the_read_advances_on_every_token_it_issued() {
    let engine = new_engine();
    let router = router_with(engine.clone());
    // One past the documented default page (`DEFAULT_MAX_RECORDS`), written zero-padded so
    // the store's key order is the order the names read in.
    let seeded: Vec<String> = (0..51).map(|index| format!("lc-{index:03}")).collect();
    let names: Vec<&str> = seeded.iter().map(String::as_str).collect();
    seed_launch_configurations(&engine, &names);

    // (case, the page size every call of the walk states)
    for (case, max_records) in [
        ("the read's own default page", None),
        ("a page size of the caller's own", Some("20")),
    ] {
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0usize;
        loop {
            let mut params: Vec<(&str, &str)> = Vec::new();
            if let Some(max_records) = max_records {
                params.push(("MaxRecords", max_records));
            }
            if let Some(token) = token.as_deref() {
                params.push(("NextToken", token));
            }
            let (status, body) = query(&router, "DescribeLaunchConfigurations", &params).await;
            assert_eq!(
                status, 200,
                "case {case:?}: page {} must be served, got {status}: {body}",
                pages + 1
            );
            let page = tag_values(&body, "LaunchConfigurationName");
            assert!(
                !page.is_empty(),
                "case {case:?}: page {} must carry items, got {body}",
                pages + 1
            );
            seen.extend(page);
            pages += 1;
            token = tag_values(&body, "NextToken").first().cloned();
            if token.is_none() {
                break;
            }
            assert!(
                pages <= seeded.len(),
                "case {case:?}: the walk must advance on the tokens it is handed, got {pages} \
                 pages over {} items",
                seeded.len()
            );
        }
        assert!(
            pages > 1,
            "case {case:?}: the collection must take more than one page, got {pages}"
        );
        assert_eq!(
            seen, seeded,
            "case {case:?}: the walk must visit every launch configuration once, in name order"
        );
    }
}

/// Seed the store this service reads with launch configurations under `names`.
///
/// No operation can create one, so the rows are written straight into the state
/// the handler reads — the point of the test is the CURSOR, and the cursor is a
/// property of the collection, not of how it was filled.
fn seed_launch_configurations(engine: &Arc<engine::InMemoryEngine>, names: &[&str]) {
    let state = autoscaling::state::service_state(&**engine).expect("the service store");
    let mut state = state.lock();
    for name in names {
        state.launch_configurations.insert(
            (*name).to_string(),
            autoscaling::state::StoredLaunchConfiguration {
                name: (*name).to_string(),
                arn: engine::emulator_arn(
                    "autoscaling",
                    "us-west-2",
                    &format!("launchConfiguration:seeded:launchConfigurationName/{name}"),
                ),
                image_id: "ami-0123456789abcdef0".to_string(),
                instance_type: "t3.micro".to_string(),
                key_name: None,
                security_groups: Vec::new(),
                classic_link_vpc_id: None,
                classic_link_vpc_security_groups: Vec::new(),
                user_data: None,
                kernel_id: None,
                ramdisk_id: None,
                spot_price: None,
                iam_instance_profile: None,
                block_device_mappings: Vec::new(),
                metadata_options: None,
                instance_monitoring_enabled: true,
                ebs_optimized: false,
                associate_public_ip: None,
                placement_tenancy: None,
                created_time: SystemTime::now(),
            },
        );
    }
}

/// `DescribeLaunchConfigurations` pages its collection with a CURSOR of its own: a page is
/// bounded by `MaxRecords`, the token it hands back resumes the page after it, the last page
/// carries none, and a token issued for one selection resumes no other — "(You received this
/// token from a previous call.)" is the whole of what a caller is told about a token, so the
/// only token a page can be reached with is the one the previous page issued.
///
/// The store is seeded directly because no request can fill it (see
/// `every_launch_configuration_create_is_refused`); what is under test here is
/// the cursor, which the empty store cannot exercise.
#[tokio::test]
async fn the_page_cursor_pages_the_launch_configurations_it_is_given() {
    let engine = new_engine();
    let router = router_with(engine.clone());
    seed_launch_configurations(&engine, &["lc-a", "lc-b", "lc-c", "lc-d", "lc-e"]);

    /// One page of the read: the names it carried, and the token that follows it.
    async fn page(
        router: &smithy_server_runtime::MultiServiceRouter,
        case: &str,
        params: &[(&str, &str)],
    ) -> (Vec<String>, Option<String>) {
        let (status, body) = query(router, "DescribeLaunchConfigurations", params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status}: {body}"
        );
        assert!(
            carries_the_launch_configurations_element(&body),
            "case {case:?}: the required LaunchConfigurations element must be present, got {body}"
        );
        (
            tag_values(&body, "LaunchConfigurationName"),
            tag_values(&body, "NextToken").first().cloned(),
        )
    }

    /// `names` as the page's reported list.
    fn listed(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_string()).collect()
    }

    // The rows differ in the page SIZE and in the selection the page is cut from, which is
    // what the cursor generalises over.
    /// One row: the case, the page size, the names the request selects, and the pages it
    /// walks.
    type CursorRow = (
        &'static str,
        Option<&'static str>,
        Vec<&'static str>,
        Vec<Vec<&'static str>>,
    );
    let rows: [CursorRow; 4] = [
        (
            "the whole collection on one page",
            None,
            Vec::new(),
            vec![vec!["lc-a", "lc-b", "lc-c", "lc-d", "lc-e"]],
        ),
        (
            "two names per page",
            Some("2"),
            Vec::new(),
            vec![vec!["lc-a", "lc-b"], vec!["lc-c", "lc-d"], vec!["lc-e"]],
        ),
        (
            "one name per page",
            Some("1"),
            Vec::new(),
            vec![
                vec!["lc-a"],
                vec!["lc-b"],
                vec!["lc-c"],
                vec!["lc-d"],
                vec!["lc-e"],
            ],
        ),
        (
            "a name filter is paged the same way",
            Some("1"),
            vec!["lc-c", "lc-e"],
            vec![vec!["lc-c"], vec!["lc-e"]],
        ),
    ];

    for (case, max_records, selected, pages) in rows {
        let mut token: Option<String> = None;
        for (index, expected) in pages.iter().enumerate() {
            let mut params: Vec<(&str, &str)> = Vec::new();
            if let Some(max_records) = max_records {
                params.push(("MaxRecords", max_records));
            }
            let filters: Vec<(String, String)> = selected
                .iter()
                .enumerate()
                .map(|(position, name)| {
                    p(
                        &format!("LaunchConfigurationNames.member.{}", position + 1),
                        *name,
                    )
                })
                .collect();
            params.extend(borrowed(&filters));
            if let Some(token) = token.as_deref() {
                params.push(("NextToken", token));
            }
            let at = format!("{case}, page {}", index + 1);
            let (reported, next) = page(&router, &at, &params).await;
            assert_eq!(
                reported,
                listed(expected),
                "case {at:?}: expected {expected:?}, got {reported:?}"
            );
            let last = index + 1 == pages.len();
            assert_eq!(
                next.is_none(),
                last,
                "case {at:?}: expected a following token on every page but the last, got \
                 {next:?}"
            );
            token = next;
        }
    }

    // A token one selection issued resumes NO other selection of the same read: it names a
    // position in the list it was issued for.
    let (_, token) = page(
        &router,
        "the first page of the whole collection",
        &[("MaxRecords", "2")],
    )
    .await;
    let token = token.expect("a collection of five has a second page");
    let (status, body) = query(
        &router,
        "DescribeLaunchConfigurations",
        &[
            ("MaxRecords", "2"),
            ("NextToken", token.as_str()),
            ("LaunchConfigurationNames.member.1", "lc-c"),
        ],
    )
    .await;
    assert_eq!(
        status, 400,
        "a token of the whole collection must not resume a filtered selection, got {status}: \
         {body}"
    );
    assert_eq!(
        tag_value(&body, "Code"),
        "InvalidNextToken",
        "expected the InvalidNextToken refusal, got {body}"
    );
}

/// `DeleteLaunchConfiguration` answers HTTP 400 / `ValidationError` for every
/// name, because no name can be the name of a stored launch configuration.
#[tokio::test]
async fn deleting_a_launch_configuration_refuses_every_name() {
    let engine = new_engine();
    let router = router_with(engine.clone());

    let longest_name = "n".repeat(255);
    for (case, name) in [
        ("a plain name", "lc-1"),
        ("a name a create tried to use", "lc-usual"),
        ("a name with punctuation", "lc.1_2-3+4"),
        ("a single character", "x"),
        ("a name at the top of the modelled length range", longest_name.as_str()),
    ] {
        let (status, body) = query(
            &router,
            "DeleteLaunchConfiguration",
            &[("LaunchConfigurationName", name)],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {body}"
        );
        assert!(
            body.contains("<Code>ValidationError</Code>"),
            "case {case:?}: expected the ValidationError code, got {body}"
        );
        assert!(
            body.contains("<Type>Sender</Type>"),
            "case {case:?}: an unknown name is a Sender fault, got {body}"
        );
        assert!(
            body.contains(name),
            "case {case:?}: the refusal must name the configuration asked for, got {body}"
        );
    }
}

/// A group cannot be built on a launch configuration either: the name it would
/// have to point at can never exist, so the create is refused with
/// `ValidationError` and no group is stored. A launch TEMPLATE is the launch
/// source that works.
#[tokio::test]
async fn a_group_cannot_be_created_from_a_launch_configuration() {
    let engine = new_engine();
    let router = router_with(engine.clone());

    for (case, configuration) in [
        ("a name nothing ever created", "lc-missing"),
        ("a name a refused create used", "lc-usual"),
        ("a name with punctuation", "lc.1_2-3"),
    ] {
        let group = format!("asg-for-{}", configuration.replace(['.', '+'], "-"));
        let (status, body) = query(
            &router,
            "CreateAutoScalingGroup",
            &[
                ("AutoScalingGroupName", group.as_str()),
                ("LaunchConfigurationName", configuration),
                ("MinSize", "0"),
                ("MaxSize", "1"),
                ("AvailabilityZones.member.1", "us-west-2a"),
            ],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {body}"
        );
        assert!(
            body.contains("<Code>ValidationError</Code>"),
            "case {case:?}: expected the ValidationError code, got {body}"
        );

        let (status, body) = query(
            &router,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", group.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeAutoScalingGroups got {status}: {body}"
        );
        assert!(
            tag_values(&body, "AutoScalingGroupName").is_empty(),
            "case {case:?}: a refused create must store no group, got {body}"
        );
    }

    // The same group, built on a launch template, is created and reads back.
    let (status, body) = query(
        &router,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", "asg-from-template"),
            ("LaunchTemplate.LaunchTemplateName", "lt-1"),
            // The version the harness's template holds: a group launches from a version the
            // template HAS.
            ("LaunchTemplate.Version", "1"),
            ("MinSize", "0"),
            ("MaxSize", "1"),
            ("AvailabilityZones.member.1", "us-west-2a"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "a group built on a launch template: got {status}: {body}"
    );
    let (status, body) = query(
        &router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", "asg-from-template")],
    )
    .await;
    assert_eq!(status, 200, "DescribeAutoScalingGroups: got {status}: {body}");
    assert_eq!(
        tag_values(&body, "LaunchTemplateName"),
        vec!["lt-1".to_string()],
        "the group must report the launch template it was created with, got {body}"
    );
    assert!(
        tag_values(&body, "LaunchConfigurationName").is_empty(),
        "a template-backed group reports no launch configuration, got {body}"
    );
}
