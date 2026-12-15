// SPDX-License-Identifier: CC0-1.0

//! What EVERY read of a cluster's registered container instances reports once the capacity
//! has arrived, driven end to end over the shared wire harness in [`crate::ecs_wire`] with
//! the Amazon EC2 service mounted beside this one on the same engine — so the machine is
//! launched through EC2's OWN API and nothing is written into a store by hand.
//!
//! # The rule under test
//!
//! > A read that reports facts of the container instances registered into a cluster
//! > materialises, before it reads, every registration the clock had already made due at that
//! > instant — so the FIRST such read after an instance of the account joins the cluster
//! > reports it, whichever of those reads it happens to be, and any two of them at one instant
//! > report the same set of container instances.
//!
//! The registration is the agent's own: "this action is only used by the Amazon ECS agent,
//! and it is not intended for use outside of the agent. Registers an EC2 instance into the
//! specified cluster" (`RegisterContainerInstance`), so no client call stands between the
//! launch and the cluster holding the capacity. What each read then reports is its own
//! modelled contract over that one registry:
//!
//! * `Cluster$registeredContainerInstancesCount` — "the number of container instances
//!   registered into the cluster. This includes container instances in both ACTIVE and
//!   DRAINING status";
//! * `ListContainerInstances` — "returns a list of container instances in a specified
//!   cluster", which by default "include[s] container instances set to all states other than
//!   INACTIVE";
//! * `ListAttributes` — "when you specify a target type and cluster, ListAttributes returns a
//!   list of attribute objects, one for each attribute on each resource", each carrying the
//!   `targetId` of the resource it is on, and a value written with `PutAttributes` is one of
//!   them ("attributes can be applied to … container instances").
//!
//! # What the rows span
//!
//! The table differs along what the rule generalises over: WHICH of the three reads is asked
//! FIRST — the one whose answer must already carry the capacity — the FORM the launch's user
//! data configures the agent in, the INSTANCE TYPE the capacity comes from (what the built-in
//! attributes are read off), the CLUSTER of the account the instance joins, and the custom
//! attribute written over it.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    count, create_cluster, ec2_element, ec2_form, emulator_with_ec2, list, ok, poll_until, string,
};

/// The cluster most rows join.
const CLUSTER: &str = "settlefleet";

/// A SECOND cluster of the account, so a row proves the reads answer for the cluster the
/// instance's own user data named rather than for whichever cluster exists.
const OTHER_CLUSTER: &str = "settlespare";

/// The AMI every launch boots. Well-formed (`ami-<17 hexadecimal digits>`), which is all a
/// launch needs; which AMI carries the container agent is not a fact this emulator publishes.
const IMAGE_ID: &str = "ami-0123456789abcdef0";

/// The two instance types the rows launch: the built-in attributes a registration reports are
/// read off the type, so a small one and a large one are what makes that readable.
const SMALL_TYPE: &str = "t3.micro";
const LARGE_TYPE: &str = "m5.4xlarge";

/// The one `ListAttributes$targetType` the model declares.
const CONTAINER_INSTANCE: &str = "container-instance";

/// The built-in attributes a registration reports that these rows read back, with the fact
/// each one carries. Both are read off the instance's own Amazon EC2 record, which is why a
/// row can assert them from what it launched.
const ATTRIBUTE_INSTANCE_TYPE: &str = "ecs.instance-type";
const ATTRIBUTE_AMI_ID: &str = "ecs.ami-id";

/// Which read a row asks FIRST — before any other call of this service has had the chance to
/// materialise the registration the clock owes.
#[derive(Debug, Clone, Copy)]
enum FirstRead {
    /// `ListAttributes` over the cluster's container-instance targets.
    Attributes,
    /// `ListContainerInstances` over the cluster.
    Instances,
    /// `DescribeClusters` and the count it carries.
    Clusters,
}

/// How a row's launch configures the agent on the machine it starts.
#[derive(Debug, Clone, Copy)]
enum Configuration {
    /// The documented shell line that appends the assignment to the agent's configuration
    /// file, base64 as a launch carries it.
    ShellLine,
    /// The same line with the assignment quoted.
    QuotedShellLine,
    /// A bare `ECS_CLUSTER=<cluster>` in plain text, which is what the agent's configuration
    /// file itself holds.
    PlainAssignment,
}

impl Configuration {
    /// The `UserData` a launch into `cluster` carries for this form.
    fn user_data(self, cluster: &str) -> String {
        use ::base64::Engine as _;

        let text = match self {
            Self::ShellLine => {
                format!("#!/bin/bash\necho ECS_CLUSTER={cluster} >> /etc/ecs/ecs.config\n")
            }
            Self::QuotedShellLine => {
                format!("#!/bin/bash\necho \"ECS_CLUSTER={cluster}\" >> /etc/ecs/ecs.config\n")
            }
            // Plain text, which is what an instance whose launch did not encode its user data
            // carries.
            Self::PlainAssignment => return format!("ECS_CLUSTER={cluster}"),
        };
        ::base64::engine::general_purpose::STANDARD.encode(text)
    }
}

/// One row: which read is asked first, what the launch looks like, the cluster it joins, and
/// the custom attribute written over the registration it earns.
struct Row {
    case: &'static str,
    first: FirstRead,
    configuration: Configuration,
    instance_type: &'static str,
    cluster: &'static str,
    attribute: (&'static str, &'static str),
}

const ROWS: [Row; 4] = [
    Row {
        case: "ListAttributes asked first, the documented shell line",
        first: FirstRead::Attributes,
        configuration: Configuration::ShellLine,
        instance_type: SMALL_TYPE,
        cluster: CLUSTER,
        attribute: ("stack", "blue"),
    },
    Row {
        case: "ListContainerInstances asked first, a bare assignment on a larger type",
        first: FirstRead::Instances,
        configuration: Configuration::PlainAssignment,
        instance_type: LARGE_TYPE,
        cluster: CLUSTER,
        attribute: ("tier", "frontend"),
    },
    Row {
        case: "DescribeClusters asked first, a quoted value naming the other cluster",
        first: FirstRead::Clusters,
        configuration: Configuration::QuotedShellLine,
        instance_type: SMALL_TYPE,
        cluster: OTHER_CLUSTER,
        attribute: ("stack", "green"),
    },
    Row {
        case: "ListAttributes asked first on the other cluster, a larger type",
        first: FirstRead::Attributes,
        configuration: Configuration::PlainAssignment,
        instance_type: LARGE_TYPE,
        cluster: OTHER_CLUSTER,
        attribute: ("rack", "b/7"),
    },
];

/// Launch ONE instance of `row` through Amazon EC2's own API and answer the instance id it
/// minted. No subnet is named: "if you don't specify a subnet ID, we choose a default subnet
/// from your default VPC for you" (`RunInstances`).
async fn launch(router: &MultiServiceRouter, row: &Row) -> String {
    let user_data = row.configuration.user_data(row.cluster);
    let launched = ec2_form(
        router,
        "RunInstances",
        &[
            ("ImageId", IMAGE_ID),
            ("InstanceType", row.instance_type),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("UserData", user_data.as_str()),
        ],
        row.case,
    )
    .await;
    ec2_element(&launched, "instanceId", row.case)
}

/// What `ListAttributes` reports for `cluster`'s container-instance targets.
async fn list_attributes(router: &MultiServiceRouter, cluster: &str, case: &str) -> Value {
    ok(
        router,
        "ListAttributes",
        json!({ "cluster": cluster, "targetType": CONTAINER_INSTANCE }),
        case,
    )
    .await
}

/// What `ListContainerInstances` reports for `cluster`.
async fn list_container_instances(
    router: &MultiServiceRouter,
    cluster: &str,
    case: &str,
) -> Value {
    ok(
        router,
        "ListContainerInstances",
        json!({ "cluster": cluster }),
        case,
    )
    .await
}

/// What `DescribeClusters` reports for `cluster`.
async fn describe_cluster(router: &MultiServiceRouter, cluster: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeClusters",
        json!({ "clusters": [cluster] }),
        case,
    )
    .await;
    list(&body, "clusters", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the cluster {cluster} back, got {body}"))
}

/// The `(name, value)` pairs of the attributes `listed` reports, keyed by name, with every
/// `targetId` collected beside them so a caller can assert WHICH resource they are on.
fn attributes_of(listed: &Value, case: &str) -> (BTreeMap<String, String>, Vec<String>) {
    let mut values = BTreeMap::new();
    let mut targets = Vec::new();
    for attribute in list(listed, "attributes", case) {
        let name = string(&attribute, "name", case);
        let value = attribute["value"].as_str().unwrap_or_default().to_string();
        values.insert(name, value);
        targets.push(string(&attribute, "targetId", case));
    }
    (values, targets)
}

/// The capacity an Amazon EC2 instance gives its cluster is reported by whichever of the
/// cluster's reads is asked FIRST, and the three of them agree about it.
#[tokio::test]
async fn every_read_of_a_cluster_s_capacity_settles_the_registration_the_clock_owes() {
    for row in &ROWS {
        let case = row.case;
        // A fresh emulator per row, so the read asked FIRST really is the first call of this
        // service to reach the registration: a read taken earlier in another row's estate
        // would have materialised it already.
        let router = emulator_with_ec2();
        create_cluster(&router, row.cluster, case).await;
        let instance_id = launch(&router, row).await;

        // The row's own read, polled until the capacity shows up in IT — the registration is
        // owed by the clock, so the wait is for the condition and never for a span.
        match row.first {
            FirstRead::Attributes => {
                poll_until(
                    case,
                    "ListAttributes to report the registration's attributes",
                    || list_attributes(&router, row.cluster, case),
                    |body| !list(body, "attributes", case).is_empty(),
                )
                .await;
            }
            FirstRead::Instances => {
                poll_until(
                    case,
                    "ListContainerInstances to report the registered instance",
                    || list_container_instances(&router, row.cluster, case),
                    |body| !list(body, "containerInstanceArns", case).is_empty(),
                )
                .await;
            }
            FirstRead::Clusters => {
                poll_until(
                    case,
                    "DescribeClusters to count the registered instance",
                    || describe_cluster(&router, row.cluster, case),
                    |cluster| count(cluster, "registeredContainerInstancesCount", case) >= 1,
                )
                .await;
            }
        }

        // And now the three reads at one instant: the same one container instance, counted,
        // listed and carrying the attributes of the machine it was registered for.
        let listed = list_container_instances(&router, row.cluster, case).await;
        let arns: Vec<String> = list(&listed, "containerInstanceArns", case)
            .iter()
            .filter_map(|value| value.as_str().map(str::to_string))
            .collect();
        assert_eq!(
            arns.len(),
            1,
            "case {case:?}: expected exactly the one registered instance, got {arns:?}"
        );
        let arn = arns[0].clone();

        let cluster = describe_cluster(&router, row.cluster, case).await;
        assert_eq!(
            count(&cluster, "registeredContainerInstancesCount", case),
            1,
            "case {case:?}: expected the cluster to count its one registered instance, got \
             {cluster}"
        );

        let (reported, targets) = attributes_of(
            &list_attributes(&router, row.cluster, case).await,
            case,
        );
        assert!(
            targets.iter().all(|target| *target == arn),
            "case {case:?}: expected every attribute to be on {arn}, got {targets:?}"
        );
        assert_eq!(
            reported.get(ATTRIBUTE_INSTANCE_TYPE).map(String::as_str),
            Some(row.instance_type),
            "case {case:?}: expected the built-in {ATTRIBUTE_INSTANCE_TYPE} of the machine \
             launched, got {reported:?}"
        );
        assert_eq!(
            reported.get(ATTRIBUTE_AMI_ID).map(String::as_str),
            Some(IMAGE_ID),
            "case {case:?}: expected the built-in {ATTRIBUTE_AMI_ID} of the machine launched, \
             got {reported:?}"
        );
        // The instance the reads report is the machine that was launched, read back through
        // the describe that names it.
        let described = ok(
            &router,
            "DescribeContainerInstances",
            json!({ "cluster": row.cluster, "containerInstances": [arn.clone()] }),
            case,
        )
        .await;
        let instance = list(&described, "containerInstances", case)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: expected {arn} back, got {described}"));
        assert_eq!(
            string(&instance, "ec2InstanceId", case),
            instance_id,
            "case {case:?}: expected the registration of the machine that was launched, got \
             {instance}"
        );

        // A CUSTOM attribute written over that registration is one of the attributes the
        // listing reports, by name and by value, and it is on the same target.
        let (name, value) = row.attribute;
        ok(
            &router,
            "PutAttributes",
            json!({
                "cluster": row.cluster,
                "attributes": [{
                    "name": name,
                    "value": value,
                    "targetType": CONTAINER_INSTANCE,
                    "targetId": arn.clone(),
                }],
            }),
            case,
        )
        .await;
        let filtered = ok(
            &router,
            "ListAttributes",
            json!({
                "cluster": row.cluster,
                "targetType": CONTAINER_INSTANCE,
                "attributeName": name,
                "attributeValue": value,
            }),
            case,
        )
        .await;
        let (written, written_targets) = attributes_of(&filtered, case);
        assert_eq!(
            written.get(name).map(String::as_str),
            Some(value),
            "case {case:?}: expected the attribute just written back, got {written:?}"
        );
        assert_eq!(
            written_targets,
            vec![arn.clone()],
            "case {case:?}: expected the attribute on {arn}, got {written_targets:?}"
        );
    }
}
