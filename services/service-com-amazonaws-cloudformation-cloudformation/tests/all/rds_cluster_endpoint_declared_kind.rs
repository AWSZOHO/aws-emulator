// SPDX-License-Identifier: CC0-1.0

//! The KIND of custom endpoint an `AWS::RDS::DBClusterEndpoint` declares, end to end over the
//! awsQuery wire.
//!
//! RULE under test: **the type states the kind of custom endpoint it wants under either of its
//! two property names — `EndpointType` and `CustomEndpointType` — and both carry the value
//! `CreateDBClusterEndpoint`'s own `EndpointType` member takes, so a stack declaring either
//! reaches `CREATE_COMPLETE` with the endpoint Amazon RDS really holds, and every value the
//! resource publishes is the one `DescribeDBClusterEndpoints` reports for it.**
//!
//! Amazon RDS has ONE input for the kind — `CreateDBClusterEndpoint$EndpointType`, "The type of
//! the endpoint, one of: READER, WRITER, ANY" (`smithy_query(query="operation",
//! operation="CreateDBClusterEndpoint")`) — and reports the endpoint it creates from it with
//! `DBClusterEndpoint$EndpointType` `CUSTOM` and `DBClusterEndpoint$CustomEndpointType`
//! carrying the asked-for kind, which is why the type's two spellings are one property: a
//! declaration stating either must reach that service as the same request, and a declaration
//! stating `CustomEndpointType` must not fail the resource.
//!
//! The rows differ along what the rule generalises over: WHICH of the two property names states
//! the kind, WHICH kind it states, and what else the declaration carries beside it (a tag list,
//! the two membership lists, nothing). Each row drives the real request path for both services
//! through one router — the CloudFormation calls over the awsQuery wire and the Amazon RDS
//! calls as a client's SDK makes them — so what is asserted is what a client that deploys by
//! template and then calls `DescribeDBClusterEndpoints` observes.

use crate::stack_lifecycle::{
    create_stack, output_value, rds, resource_event_reason, router, settled_stack, xml_blocks,
    xml_text,
};
use crate::stack_tag_propagation::STACK_NAME_TAG;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// One stack declaring one custom cluster endpoint.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: &'static str,
    /// The `DBClusterEndpointIdentifier` the declaration asks Amazon RDS for.
    identifier: &'static str,
    /// The kind of custom endpoint the declaration states, whichever property it states it
    /// under: what `DBClusterEndpoint$CustomEndpointType` must report back.
    kind: &'static str,
    /// The `Tags` entry the declaration carries, where it carries one: Amazon RDS must hold it
    /// on the endpoint, reported by the tag operation that addresses one by its ARN.
    declared_tag: Option<(&'static str, &'static str)>,
}

/// The logical id every row declares its endpoint under, so the event read and the outputs are
/// written once.
const ENDPOINT_LOGICAL_ID: &str = "Endpoint";

/// The value `DBClusterEndpoint$EndpointType` carries for an endpoint created from the type's
/// declared kind: Amazon RDS reports a custom endpoint as `CUSTOM` and publishes the declared
/// kind under `CustomEndpointType` instead.
const CUSTOM: &str = "CUSTOM";

/// The status `DBClusterEndpoint$Status` reports for an endpoint that is serving.
const AVAILABLE: &str = "available";

const ROWS: &[Row] = &[
    Row {
        case: "the kind stated as CustomEndpointType, with a tag list beside it",
        stack: "rds-ce-kind-custom-any",
        template: concat!(
            "Resources:\n",
            "  Cluster:\n",
            "    Type: AWS::RDS::DBCluster\n",
            "    DeletionPolicy: Delete\n",
            "    Properties:\n",
            "      Engine: aurora-mysql\n",
            "      MasterUsername: dbadmin\n",
            "      MasterUserPassword: an-example-password\n",
            "  Endpoint:\n",
            "    Type: AWS::RDS::DBClusterEndpoint\n",
            "    Properties:\n",
            "      DBClusterIdentifier: !Ref Cluster\n",
            "      DBClusterEndpointIdentifier: rds-ce-kind-any-endpoint\n",
            "      CustomEndpointType: ANY\n",
            "      Tags:\n",
            "        - Key: purpose\n",
            "          Value: behavioral-check\n",
            "Outputs:\n",
            "  EndpointRef:\n",
            "    Value: !Ref Endpoint\n",
            "  EndpointArn:\n",
            "    Value: !GetAtt Endpoint.DBClusterEndpointArn\n",
            "  Served:\n",
            "    Value: !GetAtt Endpoint.Endpoint\n",
            "  Kind:\n",
            "    Value: !GetAtt Endpoint.EndpointType\n",
            "  ResourceId:\n",
            "    Value: !GetAtt Endpoint.DBClusterEndpointResourceIdentifier\n",
        ),
        identifier: "rds-ce-kind-any-endpoint",
        kind: "ANY",
        declared_tag: Some(("purpose", "behavioral-check")),
    },
    Row {
        case: "the kind stated as CustomEndpointType, with both membership lists beside it",
        stack: "rds-ce-kind-custom-reader",
        template: concat!(
            "Resources:\n",
            "  Cluster:\n",
            "    Type: AWS::RDS::DBCluster\n",
            "    DeletionPolicy: Delete\n",
            "    Properties:\n",
            "      Engine: aurora-postgresql\n",
            "      MasterUsername: dbadmin\n",
            "      MasterUserPassword: an-example-password\n",
            "  Endpoint:\n",
            "    Type: AWS::RDS::DBClusterEndpoint\n",
            "    Properties:\n",
            "      DBClusterIdentifier: !Ref Cluster\n",
            "      DBClusterEndpointIdentifier: rds-ce-kind-reader-endpoint\n",
            "      CustomEndpointType: READER\n",
            "      StaticMembers: []\n",
            "      ExcludedMembers: []\n",
            "Outputs:\n",
            "  EndpointRef:\n",
            "    Value: !Ref Endpoint\n",
            "  EndpointArn:\n",
            "    Value: !GetAtt Endpoint.DBClusterEndpointArn\n",
            "  Served:\n",
            "    Value: !GetAtt Endpoint.Endpoint\n",
            "  Kind:\n",
            "    Value: !GetAtt Endpoint.EndpointType\n",
            "  ResourceId:\n",
            "    Value: !GetAtt Endpoint.DBClusterEndpointResourceIdentifier\n",
        ),
        identifier: "rds-ce-kind-reader-endpoint",
        kind: "READER",
        declared_tag: None,
    },
    Row {
        case: "the kind stated as EndpointType, the other spelling, and nothing else",
        stack: "rds-ce-kind-endpoint-type-writer",
        template: concat!(
            "Resources:\n",
            "  Cluster:\n",
            "    Type: AWS::RDS::DBCluster\n",
            "    DeletionPolicy: Delete\n",
            "    Properties:\n",
            "      Engine: aurora-mysql\n",
            "      MasterUsername: dbadmin\n",
            "      MasterUserPassword: an-example-password\n",
            "  Endpoint:\n",
            "    Type: AWS::RDS::DBClusterEndpoint\n",
            "    Properties:\n",
            "      DBClusterIdentifier: !Ref Cluster\n",
            "      DBClusterEndpointIdentifier: rds-ce-kind-writer-endpoint\n",
            "      EndpointType: WRITER\n",
            "Outputs:\n",
            "  EndpointRef:\n",
            "    Value: !Ref Endpoint\n",
            "  EndpointArn:\n",
            "    Value: !GetAtt Endpoint.DBClusterEndpointArn\n",
            "  Served:\n",
            "    Value: !GetAtt Endpoint.Endpoint\n",
            "  Kind:\n",
            "    Value: !GetAtt Endpoint.EndpointType\n",
            "  ResourceId:\n",
            "    Value: !GetAtt Endpoint.DBClusterEndpointResourceIdentifier\n",
        ),
        identifier: "rds-ce-kind-writer-endpoint",
        kind: "WRITER",
        declared_tag: None,
    },
];

/// The `DBClusterEndpointList` entries Amazon RDS reports under one identifier.
async fn reported(
    router: &smithy_server_runtime::MultiServiceRouter,
    identifier: &str,
) -> Vec<String> {
    let (code, body) = rds(
        router,
        "DescribeDBClusterEndpoints",
        &[("DBClusterEndpointIdentifier", identifier)],
    )
    .await;
    assert_eq!(
        code, 200,
        "expected DescribeDBClusterEndpoints to answer 200 for {identifier}, got {code} {body}"
    );
    xml_blocks(&body, "DBClusterEndpointList")
}

#[tokio::test]
async fn a_declared_custom_cluster_endpoint_is_created_under_the_kind_either_property_states() {
    for row in ROWS {
        let router = router();
        let (code, created) = create_stack(&router, row.stack, row.template, &[]).await;
        assert_eq!(
            code, 200,
            "case {:?}: CreateStack must answer 200, got {code} {created}",
            row.case
        );
        let described = settled_stack(&router, row.case, row.stack).await;
        if xml_text(&described, "StackStatus").as_deref() != Some(status::CREATE_COMPLETE) {
            let reason = resource_event_reason(
                &router,
                row.stack,
                ENDPOINT_LOGICAL_ID,
                resource_status::CREATE_FAILED,
            )
            .await;
            panic!(
                "case {:?}: expected the stack to reach {}, got {described} with the endpoint's \
                 own reason {reason:?}",
                row.case,
                status::CREATE_COMPLETE
            );
        }

        // Amazon RDS holds exactly one endpoint under the declared identifier, in the kind the
        // declaration asked for — reported as a CUSTOM endpoint whose `CustomEndpointType` is
        // that kind, whichever property name stated it.
        let endpoints = reported(&router, row.identifier).await;
        assert_eq!(
            endpoints.len(),
            1,
            "case {:?}: expected exactly one endpoint under {}, got {endpoints:?}",
            row.case,
            row.identifier
        );
        let record = &endpoints[0];
        assert_eq!(
            xml_text(record, "CustomEndpointType").as_deref(),
            Some(row.kind),
            "case {:?}: expected the declared kind {}, got {record}",
            row.case,
            row.kind
        );
        assert_eq!(
            xml_text(record, "EndpointType").as_deref(),
            Some(CUSTOM),
            "case {:?}: expected a custom endpoint, got {record}",
            row.case
        );
        assert_eq!(
            xml_text(record, "Status").as_deref(),
            Some(AVAILABLE),
            "case {:?}: expected the endpoint to be serving, got {record}",
            row.case
        );

        // ...and every value the resource publishes is the one that service reports for it.
        for (output, member) in [
            ("EndpointArn", "DBClusterEndpointArn"),
            ("Served", "Endpoint"),
            ("Kind", "EndpointType"),
            ("ResourceId", "DBClusterEndpointResourceIdentifier"),
        ] {
            let published = output_value(&described, output);
            assert_eq!(
                published.as_deref(),
                xml_text(record, member).as_deref(),
                "case {:?}: expected the stack's {output} output to carry the {member} Amazon \
                 RDS reports, got {published:?} against {record}",
                row.case
            );
        }
        let reference = output_value(&described, "EndpointRef");
        assert_eq!(
            reference.as_deref(),
            xml_text(record, "DBClusterEndpointArn").as_deref(),
            "case {:?}: expected Ref to resolve to the endpoint's ARN, got {reference:?} \
             against {record}",
            row.case
        );

        // The tags the declaration asked for are really ON the endpoint: Amazon RDS reports
        // them for the ARN the resource publishes, beside the three CloudFormation records on
        // every resource it creates.
        if let Some((key, value)) = row.declared_tag {
            let arn = xml_text(record, "DBClusterEndpointArn").unwrap_or_default();
            let (code, listed) =
                rds(&router, "ListTagsForResource", &[("ResourceName", &arn)]).await;
            assert_eq!(
                code, 200,
                "case {:?}: expected ListTagsForResource to answer 200 for {arn}, got {code} \
                 {listed}",
                row.case
            );
            let tags: Vec<(Option<String>, Option<String>)> = xml_blocks(&listed, "Tag")
                .iter()
                .map(|tag| (xml_text(tag, "Key"), xml_text(tag, "Value")))
                .collect();
            assert!(
                tags.contains(&(Some(key.to_string()), Some(value.to_string()))),
                "case {:?}: expected the declared tag {key}={value} on the endpoint, got \
                 {tags:?}",
                row.case
            );
            assert!(
                tags.iter().any(|(tag_key, tag_value)| {
                    tag_key.as_deref() == Some(STACK_NAME_TAG)
                        && tag_value.as_deref() == Some(row.stack)
                }),
                "case {:?}: expected CloudFormation's own {STACK_NAME_TAG} on the endpoint, \
                 got {tags:?}",
                row.case
            );
        }
    }
}
