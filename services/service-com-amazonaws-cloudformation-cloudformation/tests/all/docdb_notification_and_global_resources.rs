// SPDX-License-Identifier: CC0-1.0

//! The Amazon DocumentDB EVENT SUBSCRIPTION and GLOBAL CLUSTER resource types, end to end
//! over the awsQuery wire.
//!
//! RULE under test: **a resource type CloudFormation publishes for a service is a type a
//! template may declare, and a declared resource of it is created in the service that OWNS
//! it, under the identifier the stack publishes — so `CreateStack` accepts the template, the
//! owning service reports the resource while the stack stands, and holds none of it once the
//! stack is deleted.** A type the emulator leaves unregistered is refused outright
//! (`Template format error: Unrecognized resource types: [...]`), which reports nothing about
//! the resource and creates nothing, so each row here asserts the whole round trip rather
//! than only the acceptance.
//!
//! The service that owns these two types is the relational front door Amazon DocumentDB's
//! control plane is served on: its model carries `sigv4Name: rds` and `endpointPrefix: rds`,
//! so a client's own `DescribeEventSubscriptions` / `DescribeGlobalClusters` — the calls an
//! AWS SDK DocumentDB client makes — are what read back what a completed stack created, which
//! is what the rows below read them back through.
//!
//! What the rows span: whether the template NAMES each resource or leaves CloudFormation to
//! generate the name, whether the subscription scopes itself to a source type and event
//! categories or to none at all, whether it asks to be activated, and whether the global
//! cluster declares its storage encryption, its deletion protection and tags of its own or
//! only its engine. The tags every row's global cluster carries are read back through the
//! owning service's own `ListTagsForResource`, by the ARN it reports for the resource.

use std::collections::BTreeMap;

use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{
    call, create_stack, member, rds, resource_event_reason, router, settled_stack, xml_text,
    xml_texts,
};
use crate::stack_outputs::wire_outputs;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The engine the global cluster of every row runs: `AWS::DocDB::GlobalCluster` publishes an
/// `Engine` property, and "Valid values: docdb"
/// (`com.amazonaws.docdb#CreateDBClusterMessage$Engine`) is the one this control plane serves.
const DOCDB_ENGINE: &str = "docdb";

/// What one row expects the owning service to report for the subscription it declared.
#[derive(Debug, Clone, Copy)]
struct Subscription {
    /// The output key the stack publishes the subscription's `Ref` — its name — under.
    name_output: &'static str,
    /// The `SourceType` the subscription is scoped to, or `None` where it names none.
    source_type: Option<&'static str>,
    /// The `Enabled` the subscription must report: "a request that says nothing gets an
    /// activated subscription".
    enabled: &'static str,
}

/// What one row expects the owning service to report for the global cluster it declared.
#[derive(Debug, Clone, Copy)]
struct GlobalCluster {
    /// The output key the stack publishes the global cluster's `Ref` — its identifier — under.
    identifier_output: &'static str,
    /// The `StorageEncrypted` it must report, declared or defaulted by that service.
    storage_encrypted: &'static str,
    /// The `DeletionProtection` it must report, declared or defaulted by that service.
    deletion_protection: &'static str,
    /// The tag the DECLARATION asks for, if any, which the resource must carry beside the
    /// stack's own propagated one.
    declared_tag: Option<(&'static str, &'static str)>,
}

/// One stack declaring both types under test.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: &'static str,
    subscription: Subscription,
    global_cluster: GlobalCluster,
}

const ROWS: &[Row] = &[
    Row {
        case: "a named subscription scoped to a source type and its categories, and a named \
               global cluster declaring its two booleans",
        stack: "cfn-docdb-notify-named",
        template: concat!(
            "Resources:\n",
            "  Topic:\n",
            "    Type: AWS::SNS::Topic\n",
            "    Properties:\n",
            "      TopicName: cfn-docdb-notify-named-topic\n",
            "  Events:\n",
            "    Type: AWS::DocDB::EventSubscription\n",
            "    Properties:\n",
            "      SubscriptionName: cfn-docdb-notify-named-sub\n",
            "      SnsTopicArn: !Ref Topic\n",
            "      SourceType: db-cluster\n",
            "      EventCategories:\n",
            "        - failover\n",
            "        - failure\n",
            "      Enabled: true\n",
            "  Global:\n",
            "    Type: AWS::DocDB::GlobalCluster\n",
            "    Properties:\n",
            "      GlobalClusterIdentifier: cfn-docdb-notify-named-global\n",
            "      Engine: docdb\n",
            "      StorageEncrypted: true\n",
            "      DeletionProtection: false\n",
            "      Tags:\n",
            "        - Key: estate\n",
            "          Value: cfn-docdb-notify-named-estate\n",
            "Outputs:\n",
            "  TopicRef:\n",
            "    Value: !Ref Topic\n",
            "  SubscriptionRef:\n",
            "    Value: !Ref Events\n",
            "  GlobalRef:\n",
            "    Value: !Ref Global\n",
        ),
        subscription: Subscription {
            name_output: "SubscriptionRef",
            source_type: Some("db-cluster"),
            enabled: "true",
        },
        global_cluster: GlobalCluster {
            identifier_output: "GlobalRef",
            storage_encrypted: "true",
            deletion_protection: "false",
            declared_tag: Some(("estate", "cfn-docdb-notify-named-estate")),
        },
    },
    Row {
        case: "an unnamed subscription scoped to nothing and left to be activated, and an \
               unnamed global cluster declaring only its engine",
        stack: "cfn-docdb-notify-generated",
        template: concat!(
            "Resources:\n",
            "  Topic:\n",
            "    Type: AWS::SNS::Topic\n",
            "  Events:\n",
            "    Type: AWS::DocDB::EventSubscription\n",
            "    Properties:\n",
            "      SnsTopicArn: !Ref Topic\n",
            "  Global:\n",
            "    Type: AWS::DocDB::GlobalCluster\n",
            "    Properties:\n",
            "      Engine: docdb\n",
            "Outputs:\n",
            "  TopicRef:\n",
            "    Value: !Ref Topic\n",
            "  SubscriptionRef:\n",
            "    Value: !Ref Events\n",
            "  GlobalRef:\n",
            "    Value: !Ref Global\n",
        ),
        subscription: Subscription {
            name_output: "SubscriptionRef",
            source_type: None,
            enabled: "true",
        },
        global_cluster: GlobalCluster {
            identifier_output: "GlobalRef",
            storage_encrypted: "false",
            deletion_protection: "false",
            declared_tag: None,
        },
    },
];

/// Every output of a settled stack, keyed by `OutputKey`, each asserted to carry a resolved
/// value — which is what a client reading the pair the way an SDK does finds.
fn resolved_outputs(case: &str, described: &str) -> BTreeMap<String, String> {
    let mut resolved = BTreeMap::new();
    for output in wire_outputs(described) {
        let key = output.key.clone().unwrap_or_else(|| {
            panic!("case {case:?}: every Output carries an OutputKey, got {output:?}")
        });
        let value = output.value.clone().unwrap_or_else(|| {
            panic!(
                "case {case:?}: the output {key:?} must report a resolved OutputValue, got \
                 {output:?}"
            )
        });
        assert!(
            !value.is_empty(),
            "case {case:?}: the output {key:?} must report a resolved value, got an empty one"
        );
        resolved.insert(key, value);
    }
    resolved
}

/// What one output of the stack reports.
fn output<'a>(case: &str, outputs: &'a BTreeMap<String, String>, key: &str) -> &'a str {
    outputs
        .get(key)
        .unwrap_or_else(|| panic!("case {case:?}: expected the output {key:?}, got {outputs:?}"))
}

/// The tag key CloudFormation propagates from the STACK to every resource it creates in this
/// suite, whose value is the stack's own name: a tag the declaration does not carry, so a
/// resource holding it holds it because the deployment gave it one.
const STACK_TAG_KEY: &str = "estate-owner";

/// Hold one resource's tags, as the owning API reports them by the ARN it minted, to the pairs
/// the declaration asked for and the one CloudFormation propagates for the stack itself.
///
/// Containment rather than equality: CloudFormation gives every resource it creates its own
/// `aws:cloudformation:*` tags beside the stack's, and which of those it adds is no part of
/// this rule.
async fn assert_tags(router: &MultiServiceRouter, case: &str, arn: &str, wanted: &[(&str, &str)]) {
    let (status_code, body) = rds(router, "ListTagsForResource", &[("ResourceName", arn)]).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: ListTagsForResource({arn}) must answer 200, got {status_code} {body}"
    );
    let held: Vec<(String, String)> = xml_texts(&body, "Key")
        .into_iter()
        .zip(xml_texts(&body, "Value"))
        .collect();
    for (key, value) in wanted {
        assert!(
            held.iter()
                .any(|(held_key, held_value)| held_key == key && held_value == value),
            "case {case:?}: the resource must carry the tag ({key}, {value}), got {held:?}"
        );
    }
}

/// The one record the owning service reports for `member_name` = `identifier` under `action`,
/// or `None` where it holds none.
async fn reported(
    router: &MultiServiceRouter,
    action: &str,
    member_name: &str,
    identifier: &str,
) -> Option<String> {
    let (code, body) = rds(router, action, &[(member_name, identifier)]).await;
    (code == 200).then_some(body)
}

#[tokio::test]
async fn a_declared_documentdb_subscription_and_global_cluster_are_created_in_their_owning_service()
{
    for row in ROWS {
        let router = router();
        let (code, created) = create_stack(
            &router,
            row.stack,
            row.template,
            &[
                member("Tags.member.1.Key", STACK_TAG_KEY),
                member("Tags.member.1.Value", row.stack),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {:?}: CreateStack must accept a template declaring the published \
             AWS::DocDB::* types, got {code} {created}",
            row.case
        );
        let described = settled_stack(&router, row.case, row.stack).await;
        if xml_text(&described, "StackStatus").as_deref() != Some(status::CREATE_COMPLETE) {
            let subscription_reason =
                resource_event_reason(&router, row.stack, "Events", resource_status::CREATE_FAILED)
                    .await;
            let global_reason =
                resource_event_reason(&router, row.stack, "Global", resource_status::CREATE_FAILED)
                    .await;
            panic!(
                "case {:?}: expected the stack to reach {}, got {described} with the \
                 subscription's own reason {subscription_reason:?} and the global cluster's \
                 {global_reason:?}",
                row.case,
                status::CREATE_COMPLETE
            );
        }
        let outputs = resolved_outputs(row.case, &described);

        // The subscription really exists in the service that owns it, under the name the
        // stack published, with the scope and the activation the declaration asked for.
        let subscription_name = output(row.case, &outputs, row.subscription.name_output);
        let subscription = reported(
            &router,
            "DescribeEventSubscriptions",
            "SubscriptionName",
            subscription_name,
        )
        .await
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: expected the owning service to report the subscription \
                 {subscription_name:?}",
                row.case
            )
        });
        assert_eq!(
            xml_text(&subscription, "CustSubscriptionId").as_deref(),
            Some(subscription_name),
            "case {:?}: expected the subscription to be held under the name the stack \
             published, got {subscription}",
            row.case
        );
        assert_eq!(
            xml_text(&subscription, "SourceType").as_deref(),
            row.subscription.source_type,
            "case {:?}: expected the subscription to be scoped to {:?}, got {subscription}",
            row.case,
            row.subscription.source_type
        );
        assert_eq!(
            xml_text(&subscription, "Enabled").as_deref(),
            Some(row.subscription.enabled),
            "case {:?}: expected the subscription to report Enabled {}, got {subscription}",
            row.case,
            row.subscription.enabled
        );
        // ...and it publishes to the topic the same stack created, which is what its
        // `SnsTopicArn` resolved to: `Ref` on an `AWS::SNS::Topic` returns that topic's ARN.
        assert_eq!(
            xml_text(&subscription, "SnsTopicArn").as_deref(),
            Some(output(row.case, &outputs, "TopicRef")),
            "case {:?}: expected the subscription to publish to the topic the stack created, \
             got {subscription} against {outputs:?}",
            row.case
        );

        // The global cluster really exists there too, under the identifier the stack
        // published, running this control plane's engine.
        let global_identifier = output(row.case, &outputs, row.global_cluster.identifier_output);
        let global_cluster = reported(
            &router,
            "DescribeGlobalClusters",
            "GlobalClusterIdentifier",
            global_identifier,
        )
        .await
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: expected the owning service to report the global cluster \
                 {global_identifier:?}",
                row.case
            )
        });
        for (reported_member, expected) in [
            ("GlobalClusterIdentifier", global_identifier),
            ("Engine", DOCDB_ENGINE),
            ("StorageEncrypted", row.global_cluster.storage_encrypted),
            (
                "DeletionProtection",
                row.global_cluster.deletion_protection,
            ),
        ] {
            assert_eq!(
                xml_text(&global_cluster, reported_member).as_deref(),
                Some(expected),
                "case {:?}: expected the global cluster to report {reported_member} \
                 {expected:?}, got {global_cluster}",
                row.case
            );
        }

        // The tags it carries are the ones the declaration asked for AND the one the stack
        // propagates, read back through the owning service by the ARN it reports for the
        // resource.
        let global_arn = xml_text(&global_cluster, "GlobalClusterArn").unwrap_or_else(|| {
            panic!(
                "case {:?}: expected the owning service to report the global cluster's ARN, got \
                 {global_cluster}",
                row.case
            )
        });
        let mut wanted = vec![(STACK_TAG_KEY, row.stack)];
        wanted.extend(row.global_cluster.declared_tag);
        assert_tags(&router, row.case, &global_arn, &wanted).await;

        // And the deletion really removes both: nothing of the stack is left in that service.
        // The stack is described by its ID from here on, which is how a completed deletion is
        // still readable.
        let stack_id = xml_text(&created, "StackId")
            .unwrap_or_else(|| panic!("case {:?}: expected a StackId, got {created}", row.case));
        let (code, deleted) = call(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
        assert_eq!(
            code, 200,
            "case {:?}: DeleteStack must answer 200, got {code} {deleted}",
            row.case
        );
        let described = settled_stack(&router, row.case, &stack_id).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::DELETE_COMPLETE),
            "case {:?}: expected the deletion to complete, got {described}",
            row.case
        );
        for (action, member_name, identifier) in [
            (
                "DescribeEventSubscriptions",
                "SubscriptionName",
                subscription_name,
            ),
            (
                "DescribeGlobalClusters",
                "GlobalClusterIdentifier",
                global_identifier,
            ),
        ] {
            assert!(
                reported(&router, action, member_name, identifier)
                    .await
                    .is_none(),
                "case {:?}: expected the owning service to hold no {identifier} once the stack \
                 was deleted",
                row.case
            );
        }
    }
}
