// SPDX-License-Identifier: CC0-1.0

//! The `TagSpecifications` of the launch-template version an Auto Scaling group's instance was
//! launched from, read back through Amazon EC2's own wire.
//!
//! RULE: an instance a group launches carries the tags the RESOLVED launch-template version
//! declares for the `instance` resource type — "the tags to apply to the resources that are
//! created during instance launch"
//! (`smithy_query(query="doc",shape="RequestLaunchTemplateData",member="TagSpecifications")`),
//! each entry tagging the resources of its OWN `ResourceType`, so an entry for another type
//! reaches the instance not at all — beside the group's own tags whose `PropagateAtLaunch` is
//! true ("determines whether the tag is added to new instances as they are launched in the
//! group", `Tag$PropagateAtLaunch`) and the tag naming the group. Where both name one key, the
//! group's propagating tag is the value the instance carries, because it is applied to the
//! instance the group launched rather than declared for every launch of the template. A
//! version that declares no specification adds nothing of its own.
//!
//! WHICH version is resolved is the group's selector read at the instant of the launch, so the
//! rows span a pinned number, `$Latest` over a template that has gained a second version, and a
//! group naming no version at all over a template whose default version was moved — and, for
//! what the version declares, an `instance` entry beside an entry for another resource type, no
//! entry at all, and a key the group's own propagating tag also names.
//!
//! The companion suite `launched_instance_launch_template_tags.rs` pins the two reserved tags
//! Amazon EC2 adds for a template launch over the launch-source spellings; this one pins what
//! the version's own specifications put on the instance. Both read the instance back through
//! `DescribeInstances`, which is where a client reads an instance's tags, and every id asserted
//! is one Amazon EC2 minted.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, ec2_query, element_body, emulator, p, query, tag_value, tag_values, REGION,
};

/// The image and instance type every launch template of this suite carries.
const IMAGE_ID: &str = "ami-00000000000000001";
const INSTANCE_TYPE: &str = "t3.micro";

/// The zone the groups of this suite launch in: one of [`REGION`]'s own.
const ZONE: &str = "us-west-2a";

/// The tag this service puts on every instance it launches, spelled out rather than imported
/// so a wrong constant in the implementation cannot make this suite pass.
const GROUP_NAME_TAG: &str = "aws:autoscaling:groupName";

/// How long a case waits for the instance its group reports to resolve in Amazon EC2, and how
/// often it looks again. A BACKSTOP so a failure is a failure rather than a hang: the case
/// waits for the CONDITION, never for a fixed time.
const DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// One `LaunchTemplateData.<member>` parameter of a launch-template write.
fn data(member: &str, value: impl Into<String>) -> (String, String) {
    p(&format!("LaunchTemplateData.{member}"), value)
}

/// One version's `TagSpecifications`, as the parameters a write carries: `entries` is
/// `(resource type, key, value)`, one entry per specification.
fn tag_specifications(entries: &[(&str, &str, &str)]) -> Vec<(String, String)> {
    let mut params = Vec::new();
    for (position, (resource_type, key, value)) in entries.iter().enumerate() {
        let index = position + 1;
        params.push(data(
            &format!("TagSpecification.{index}.ResourceType"),
            *resource_type,
        ));
        params.push(data(&format!("TagSpecification.{index}.Tag.1.Key"), *key));
        params.push(data(&format!("TagSpecification.{index}.Tag.1.Value"), *value));
    }
    params
}

/// Create a launch template whose first version carries `version_data`, and answer its id.
async fn create_template(
    router: &MultiServiceRouter,
    name: &str,
    version_data: &[(String, String)],
) -> String {
    let mut params = vec![
        p("LaunchTemplateName", name),
        data("ImageId", IMAGE_ID),
        data("InstanceType", INSTANCE_TYPE),
    ];
    params.extend_from_slice(version_data);
    let (status, body) = ec2_query(router, "CreateLaunchTemplate", &params).await;
    assert_eq!(
        status, 200,
        "setup {name:?}: CreateLaunchTemplate must answer 200, got {status} with {body}"
    );
    let id = tag_value(&body, "launchTemplateId");
    assert!(
        !id.is_empty(),
        "setup {name:?}: Amazon EC2 must report the template's id, got {body}"
    );
    id
}

/// Add a version carrying `version_data` to `launch_template_id`, and answer the number Amazon
/// EC2 gave it.
async fn create_version(
    router: &MultiServiceRouter,
    launch_template_id: &str,
    version_data: &[(String, String)],
) -> String {
    let mut params = vec![
        p("LaunchTemplateId", launch_template_id),
        data("ImageId", IMAGE_ID),
        data("InstanceType", INSTANCE_TYPE),
    ];
    params.extend_from_slice(version_data);
    let (status, body) = ec2_query(router, "CreateLaunchTemplateVersion", &params).await;
    assert_eq!(
        status, 200,
        "setup: CreateLaunchTemplateVersion must answer 200, got {status} with {body}"
    );
    tag_value(&body, "versionNumber")
}

/// One tag the group under test carries: its key, its value, and whether it propagates.
struct GroupTag {
    key: &'static str,
    value: &'static str,
    propagates: bool,
}

/// Create a group of one instance launching from `launch_template_id`, naming `version` where
/// the row names one, and answer the instance id it launched.
async fn given_the_group(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    launch_template_id: &str,
    version: Option<&str>,
    tags: &[GroupTag],
) -> String {
    let mut params = vec![
        p("AutoScalingGroupName", name),
        p("MinSize", "1"),
        p("MaxSize", "1"),
        p("DesiredCapacity", "1"),
        p("LaunchTemplate.LaunchTemplateId", launch_template_id),
        p("AvailabilityZones.member.1", ZONE),
    ];
    // A group that names NO version is the `$Default` case: the member is left off the request
    // entirely rather than sent with the word in it.
    if let Some(version) = version {
        params.push(p("LaunchTemplate.Version", version));
    }
    for (position, tag) in tags.iter().enumerate() {
        let index = position + 1;
        params.push(p(&format!("Tags.member.{index}.Key"), tag.key));
        params.push(p(&format!("Tags.member.{index}.Value"), tag.value));
        params.push(p(
            &format!("Tags.member.{index}.PropagateAtLaunch"),
            if tag.propagates { "true" } else { "false" },
        ));
    }
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateAutoScalingGroup must answer 200, got {status} with {body}"
    );

    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, body) = query(
            router,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeAutoScalingGroups must answer 200, got {status} with {body}"
        );
        let reported = tag_value(&body, "InstanceId");
        if !reported.is_empty() {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the group to launch one instance, got {body}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The tags Amazon EC2 holds for `instance_id`, looked for again until the instance resolves.
///
/// Read off a `DescribeInstances` that named exactly that instance and scoped to the
/// instance's OWN `tagSet`, so a tag of another resource the launch created cannot be read as
/// the instance's.
async fn instance_tags(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> BTreeMap<String, String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, body) =
            ec2_query(router, "DescribeInstances", &[p("InstanceId.1", instance_id)]).await;
        if status == 200 && tag_value(&body, "instanceId") == instance_id {
            let Some(tag_set) = element_body(&body, "tagSet") else {
                return BTreeMap::new();
            };
            return tag_values(tag_set, "key")
                .into_iter()
                .zip(tag_values(tag_set, "value"))
                .collect();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: Amazon EC2 never resolved {instance_id} in {REGION}, which the \
             group reports as its instance: last answer {status} with {body}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The map a row's expectation is written as.
fn expected(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// One case: the group, the template and version it launches from, the group's own tags, and
/// the tags the instance must carry beside the one naming its group.
struct Row<'a> {
    case: &'static str,
    group: &'static str,
    launch_template_id: &'a str,
    /// The version the group names, or `None` for a group that names none.
    version: Option<&'static str>,
    tags: Vec<GroupTag>,
    carried: Vec<(&'static str, &'static str)>,
}

#[tokio::test]
async fn an_instance_carries_the_instance_tags_its_resolved_template_version_declares() {
    let (router, _engine) = emulator();

    // One template with TWO versions: version 1 declares an `instance` tag and a `volume` tag
    // (which tags a resource that is not the instance), version 2 a different `instance` tag.
    // The group's selector decides which of them an instance carries.
    let versioned = create_template(
        &router,
        "lt-tag-specs-versioned",
        &tag_specifications(&[("instance", "Stage", "v1"), ("volume", "Disk", "root")]),
    )
    .await;
    let second = create_version(
        &router,
        &versioned,
        &tag_specifications(&[("instance", "Stage", "v2")]),
    )
    .await;
    assert_eq!(
        second, "2",
        "setup: the second version of a template is version 2, got {second:?}"
    );

    // A template whose default version is MOVED to its second one, so a group naming no
    // version at all resolves to a number that is not the first.
    let defaulted = create_template(
        &router,
        "lt-tag-specs-defaulted",
        &tag_specifications(&[("instance", "Stage", "default-v1")]),
    )
    .await;
    create_version(
        &router,
        &defaulted,
        &tag_specifications(&[("instance", "Stage", "default-v2")]),
    )
    .await;
    let (status, body) = ec2_query(
        &router,
        "ModifyLaunchTemplate",
        &[
            p("LaunchTemplateId", defaulted.clone()),
            p("SetDefaultVersion", "2"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: ModifyLaunchTemplate must answer 200, got {status} with {body}"
    );

    // A template that declares no specification at all: its instances carry only what the
    // group and the service put on them.
    let untagged = create_template(&router, "lt-tag-specs-untagged", &[]).await;

    let rows: Vec<Row<'_>> = vec![
        Row {
            case: "a group pinned to version 1",
            group: "asg-tag-specs-pinned",
            launch_template_id: &versioned,
            version: Some("1"),
            tags: Vec::new(),
            carried: vec![("Stage", "v1")],
        },
        Row {
            case: "a group on $Latest once a second version exists",
            group: "asg-tag-specs-latest",
            launch_template_id: &versioned,
            version: Some("$Latest"),
            tags: Vec::new(),
            carried: vec![("Stage", "v2")],
        },
        Row {
            case: "a group naming no version, after the default version was moved",
            group: "asg-tag-specs-default",
            launch_template_id: &defaulted,
            version: None,
            tags: Vec::new(),
            carried: vec![("Stage", "default-v2")],
        },
        Row {
            case: "a template declaring no specification, and group tags either way",
            group: "asg-tag-specs-none",
            launch_template_id: &untagged,
            version: Some("1"),
            tags: vec![
                GroupTag {
                    key: "Owner",
                    value: "platform",
                    propagates: true,
                },
                GroupTag {
                    key: "Ledger",
                    value: "internal",
                    propagates: false,
                },
            ],
            carried: vec![("Owner", "platform")],
        },
        Row {
            case: "a propagating group tag whose key the template also declares",
            group: "asg-tag-specs-collision",
            launch_template_id: &versioned,
            version: Some("1"),
            tags: vec![GroupTag {
                key: "Stage",
                value: "from-the-group",
                propagates: true,
            }],
            carried: vec![("Stage", "from-the-group")],
        },
    ];

    for row in rows {
        let case = row.case;
        let instance = given_the_group(
            &router,
            case,
            row.group,
            row.launch_template_id,
            row.version,
            &row.tags,
        )
        .await;
        let read = instance_tags(&router, case, &instance).await;

        let mut wanted = expected(&row.carried);
        // The fact no row spells: the group the instance belongs to.
        wanted.insert(GROUP_NAME_TAG.to_string(), row.group.to_string());
        // The two reserved tags Amazon EC2 adds for a template launch are the companion
        // suite's subject, so they are not compared here — only that nothing of another
        // resource type reached the instance.
        let read: BTreeMap<String, String> = read
            .into_iter()
            .filter(|(key, _)| !key.starts_with("aws:ec2launchtemplate:"))
            .collect();
        assert_eq!(
            read, wanted,
            "case {case:?}: expected the instance {instance} of {} to carry {wanted:?}, got \
             {read:?}",
            row.group
        );
    }
}
