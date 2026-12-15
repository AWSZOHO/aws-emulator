// SPDX-License-Identifier: CC0-1.0

//! The Amazon Neptune DB INSTANCES a stack declares — `AWS::Neptune::DBInstance` — and the
//! OUTPUTS such a stack publishes for them, end to end over the awsQuery wire.
//!
//! RULE: a stack that completes reports one `Outputs` entry per output its template declares
//! whose condition holds, and each entry carries BOTH its `OutputKey` and an `OutputValue`
//! equal to the resolved value of that output's expression — a `Ref` resolving to the
//! resource's physical id and an `Fn::GetAtt` to the attribute the service that OWNS the
//! resource published for it, so a client reading an output to learn an identifier, an
//! endpoint or a port is handed a value that really addresses something
//! (`smithy_query(query="shape", shape="Output")`: `Output` = `{ OutputKey, OutputValue,
//! Description, ExportName }`). A value that addresses nothing would be no answer: the
//! instance a `Ref` output names is one the owning API holds, as a MEMBER of the cluster its
//! declaration names.
//!
//! The rows differ along what the rule generalises over: how many instances the template
//! declares (one, and a writer beside a reader), whether the template NAMES each instance or
//! leaves CloudFormation to generate the identifier, the template spelling (YAML and JSON), and
//! the DB instance class the declaration asks for — with every row reading outputs of both
//! kinds, `Ref` and `Fn::GetAtt`, off the cluster and off its instances.
//!
//! `crate::state::provisioner::neptune_relational` is the layer under test, reached through the
//! deployment that drives it, together with the `Outputs` projection `DescribeStacks` answers
//! with.

use service_com_amazonaws_cloudformation_cloudformation::state::status;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{settled_stack_status, stack_event_reasons};
use crate::stack_lifecycle::{
    call, create_stack, describe_stack, member, output_value, rds, router, xml_blocks, xml_text,
    REGION,
};

/// The engine every instance of this type runs, and the class each row declares for one — a
/// class the owning API publishes for this engine, read back off the instance below.
const NEPTUNE_ENGINE: &str = "neptune";

/// The status a provisioned, usable DB instance serves in, which is the status the stack holds
/// its own completion open until the owning API reports.
const INSTANCE_AVAILABLE: &str = "available";

/// How long a case waits for the owning API to stop holding an instance the stack's deletion
/// removed, and how often it looks again.
///
/// Generous on purpose: the removal is due at an INSTANT the stack's own clock records and what
/// is waited FOR is the API no longer holding the instance, so the wait ends as soon as that
/// holds rather than after a span of wall clock.
const GONE_DEADLINE: ::std::time::Duration = ::std::time::Duration::from_secs(120);
const GONE_POLL_INTERVAL: ::std::time::Duration = ::std::time::Duration::from_millis(50);

/// One DB instance a row declares: its logical id, the identifier the template states (or
/// `None` where CloudFormation generates it) and the class it asks for.
struct DeclaredInstance {
    logical_id: &'static str,
    declared_identifier: Option<&'static str>,
    instance_class: &'static str,
}

/// One row: the stack a template declares, and the instances the owning API must hold once it
/// is deployed.
struct InstanceCase {
    case: &'static str,
    stack_name: &'static str,
    /// The cluster's logical id, which every instance of the row names in its
    /// `DBClusterIdentifier`.
    cluster_logical_id: &'static str,
    instances: &'static [DeclaredInstance],
    template: &'static str,
}

/// The rows: a WRITER beside a READER with both identifiers declared, in YAML, on the
/// burstable class; and a single instance whose identifier CloudFormation generates, in JSON,
/// on a memory-optimised class.
const INSTANCE_CASES: &[InstanceCase] = &[
    InstanceCase {
        case: "a writer and a reader, declared identifiers, in YAML",
        stack_name: "neptune-instances-writer-and-reader",
        cluster_logical_id: "Cluster",
        instances: &[
            DeclaredInstance {
                logical_id: "InstanceA",
                declared_identifier: Some("cfn-probe-neptune-member-a"),
                instance_class: "db.t3.medium",
            },
            DeclaredInstance {
                logical_id: "InstanceB",
                declared_identifier: Some("cfn-probe-neptune-member-b"),
                instance_class: "db.t3.medium",
            },
        ],
        template: concat!(
            "Resources:\n",
            "  Vpc:\n",
            "    Type: AWS::EC2::VPC\n",
            "    Properties:\n",
            "      CidrBlock: 10.70.0.0/16\n",
            "  SubnetA:\n",
            "    Type: AWS::EC2::Subnet\n",
            "    Properties:\n",
            "      VpcId: !Ref Vpc\n",
            "      CidrBlock: 10.70.1.0/24\n",
            "      AvailabilityZone: us-east-1a\n",
            "  SubnetB:\n",
            "    Type: AWS::EC2::Subnet\n",
            "    Properties:\n",
            "      VpcId: !Ref Vpc\n",
            "      CidrBlock: 10.70.2.0/24\n",
            "      AvailabilityZone: us-east-1b\n",
            "  SubnetGroup:\n",
            "    Type: AWS::Neptune::DBSubnetGroup\n",
            "    Properties:\n",
            "      DBSubnetGroupName: cfn-probe-neptune-members-subnets\n",
            "      DBSubnetGroupDescription: the probe stack's graph subnets\n",
            "      SubnetIds:\n",
            "        - !Ref SubnetA\n",
            "        - !Ref SubnetB\n",
            "  Cluster:\n",
            "    Type: AWS::Neptune::DBCluster\n",
            "    Properties:\n",
            "      DBClusterIdentifier: cfn-probe-neptune-members\n",
            "      DBSubnetGroupName: !Ref SubnetGroup\n",
            "      DeletionProtection: false\n",
            "  InstanceA:\n",
            "    Type: AWS::Neptune::DBInstance\n",
            "    Properties:\n",
            "      DBInstanceIdentifier: cfn-probe-neptune-member-a\n",
            "      DBInstanceClass: db.t3.medium\n",
            "      DBClusterIdentifier: !Ref Cluster\n",
            "  InstanceB:\n",
            "    Type: AWS::Neptune::DBInstance\n",
            "    DependsOn: InstanceA\n",
            "    Properties:\n",
            "      DBInstanceIdentifier: cfn-probe-neptune-member-b\n",
            "      DBInstanceClass: db.t3.medium\n",
            "      DBClusterIdentifier: !Ref Cluster\n",
            "Outputs:\n",
            "  ClusterRef:\n",
            "    Value: !Ref Cluster\n",
            "  ClusterPort:\n",
            "    Value: !GetAtt Cluster.Port\n",
            "  ClusterResourceId:\n",
            "    Value: !GetAtt Cluster.ClusterResourceId\n",
            "  InstanceARef:\n",
            "    Value: !Ref InstanceA\n",
            "  InstanceBRef:\n",
            "    Value: !Ref InstanceB\n",
            "  InstanceAEndpoint:\n",
            "    Value: !GetAtt InstanceA.Endpoint\n",
            "  InstanceAPort:\n",
            "    Value: !GetAtt InstanceA.Port\n",
            "  InstanceBEndpoint:\n",
            "    Value: !GetAtt InstanceB.Endpoint\n",
            "  InstanceBPort:\n",
            "    Value: !GetAtt InstanceB.Port\n",
        ),
    },
    InstanceCase {
        case: "ONE instance, a GENERATED identifier, in JSON",
        stack_name: "neptune-instances-generated-identifier",
        cluster_logical_id: "Cluster",
        instances: &[DeclaredInstance {
            logical_id: "Instance",
            declared_identifier: None,
            instance_class: "db.r5.large",
        }],
        template: concat!(
            r#"{"Resources":{"#,
            r#""Vpc":{"Type":"AWS::EC2::VPC","Properties":{"CidrBlock":"10.71.0.0/16"}},"#,
            r#""SubnetA":{"Type":"AWS::EC2::Subnet","Properties":{"#,
            r#""VpcId":{"Ref":"Vpc"},"CidrBlock":"10.71.1.0/24","#,
            r#""AvailabilityZone":"us-east-1a"}},"#,
            r#""SubnetB":{"Type":"AWS::EC2::Subnet","Properties":{"#,
            r#""VpcId":{"Ref":"Vpc"},"CidrBlock":"10.71.2.0/24","#,
            r#""AvailabilityZone":"us-east-1b"}},"#,
            r#""SubnetGroup":{"Type":"AWS::Neptune::DBSubnetGroup","Properties":{"#,
            r#""DBSubnetGroupName":"cfn-probe-neptune-single-subnets","#,
            r#""DBSubnetGroupDescription":"the probe stack's graph subnets","#,
            r#""SubnetIds":[{"Ref":"SubnetA"},{"Ref":"SubnetB"}]}},"#,
            r#""Cluster":{"Type":"AWS::Neptune::DBCluster","Properties":{"#,
            r#""DBSubnetGroupName":{"Ref":"SubnetGroup"},"DeletionProtection":false}},"#,
            r#""Instance":{"Type":"AWS::Neptune::DBInstance","Properties":{"#,
            r#""DBInstanceClass":"db.r5.large","#,
            r#""DBClusterIdentifier":{"Ref":"Cluster"}}}},"#,
            r#""Outputs":{"#,
            r#""ClusterRef":{"Value":{"Ref":"Cluster"}},"#,
            r#""ClusterPort":{"Value":{"Fn::GetAtt":["Cluster","Port"]}},"#,
            r#""ClusterResourceId":{"#,
            r#""Value":{"Fn::GetAtt":["Cluster","ClusterResourceId"]}},"#,
            r#""InstanceRef":{"Value":{"Ref":"Instance"}},"#,
            r#""InstanceEndpoint":{"Value":{"Fn::GetAtt":["Instance","Endpoint"]}},"#,
            r#""InstancePort":{"Value":{"Fn::GetAtt":["Instance","Port"]}}}}"#,
        ),
    },
];

/// The owning API's own read of one DB instance, by the identifier it was created under.
async fn describe_instance(router: &MultiServiceRouter, identifier: &str) -> (u16, String) {
    rds(
        router,
        "DescribeDBInstances",
        &[("DBInstanceIdentifier", identifier)],
    )
    .await
}

/// Read the instance through the owning API until it answers that it no longer holds it, and
/// answer that last read — the 200 it kept answering where the deadline passed first, which is
/// what the caller's assertion then names.
async fn until_gone(router: &MultiServiceRouter, identifier: &str) -> (u16, String) {
    let deadline = ::tokio::time::Instant::now() + GONE_DEADLINE;
    loop {
        let answered = describe_instance(router, identifier).await;
        if answered.0 != 200 || ::tokio::time::Instant::now() >= deadline {
            return answered;
        }
        ::tokio::time::sleep(GONE_POLL_INTERVAL).await;
    }
}

/// The `PhysicalResourceId` the stack reports for one of its resources.
async fn physical_id(router: &MultiServiceRouter, stack: &str, logical_id: &str) -> String {
    let (status_code, body) = call(
        router,
        "DescribeStackResources",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical_id),
        ],
    )
    .await;
    assert_eq!(
        status_code, 200,
        "DescribeStackResources({stack}, {logical_id}) must answer 200, got {status_code} \
         {body}"
    );
    xml_text(&body, "PhysicalResourceId").unwrap_or_default()
}

/// Deploy `template` as `stack_name` and answer the `DescribeStacks` body of the completed
/// stack, quoting the stack's own failure reasons when the create did not complete.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status_code, body) = create_stack(router, stack_name, template, &[]).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: CreateStack must answer 200, got {status_code} {body}"
    );
    let reached = settled_stack_status(case, router, REGION, stack_name).await;
    assert_eq!(
        reached,
        status::CREATE_COMPLETE,
        "case {case:?}: the stack must reach CREATE_COMPLETE, got {reached} with failure \
         reasons {:?}",
        stack_event_reasons(router, REGION, stack_name).await
    );
    let (status_code, described) = describe_stack(router, stack_name).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: DescribeStacks must answer 200, got {status_code} {described}"
    );
    described
}

/// Every `OutputKey` the template of `case` declares, read out of the template itself so the
/// assertion covers each declared output rather than the ones the response happened to carry.
///
/// Both spellings state an output as a named member of the `Outputs` section, so the keys are
/// the names at that one level: the YAML rows indent them by two spaces under `Outputs:`, and
/// the JSON rows name them as the members of that object.
fn declared_output_keys(template: &str) -> Vec<String> {
    if let Some(section) = template.split_once("\"Outputs\":{") {
        return section
            .1
            .match_indices("\":{\"Value\"")
            .filter_map(|(end, _)| {
                let before = &section.1[..end];
                before.rfind('"').map(|start| before[start + 1..].to_string())
            })
            .collect();
    }
    let Some((_, section)) = template.split_once("Outputs:\n") else {
        return Vec::new();
    };
    section
        .lines()
        .filter(|line| line.starts_with("  ") && !line.starts_with("    "))
        .filter_map(|line| line.trim().strip_suffix(':').map(str::to_string))
        .collect()
}

#[tokio::test]
async fn a_completed_stack_publishes_a_value_for_every_output_it_declares() {
    for case in INSTANCE_CASES {
        let router = router();
        let described = deployed(&router, case.case, case.stack_name, case.template).await;

        // The rule itself: every declared output is reported, and every reported entry carries
        // a value beside its key — a key with no value is what a client's
        // `{o["OutputKey"]: o["OutputValue"]}` read cannot proceed past.
        let keys = declared_output_keys(case.template);
        assert!(
            keys.len() >= 6,
            "case {:?}: the row's own template must declare the outputs this asserts over, \
             read {keys:?}",
            case.case
        );
        for key in &keys {
            let value = output_value(&described, key);
            assert!(
                value.as_deref().is_some_and(|value| !value.is_empty()),
                "case {:?}: the output {key} must carry an OutputValue, got {value:?} in \
                 {described}",
                case.case
            );
        }

        // ...and each value is the RESOLVED expression. "Ref returns the resource name" for an
        // instance and the `DBClusterIdentifier` for a cluster, which is each resource's
        // physical id.
        let cluster = physical_id(&router, case.stack_name, case.cluster_logical_id).await;
        assert_eq!(
            output_value(&described, "ClusterRef").as_deref(),
            Some(cluster.as_str()),
            "case {:?}: the ClusterRef output must be the cluster's identifier, got {described}",
            case.case
        );

        // The cluster's two `Fn::GetAtt` outputs are what the owning API answered for it.
        let (status_code, reported_cluster) = rds(
            &router,
            "DescribeDBClusters",
            &[("DBClusterIdentifier", cluster.as_str())],
        )
        .await;
        assert_eq!(
            status_code, 200,
            "case {:?}: DescribeDBClusters({cluster}) must answer 200, got {status_code} \
             {reported_cluster}",
            case.case
        );
        for (output, reported_member) in [
            ("ClusterPort", "Port"),
            ("ClusterResourceId", "DbClusterResourceId"),
        ] {
            let answered = xml_text(&reported_cluster, reported_member).unwrap_or_default();
            assert!(
                !answered.is_empty(),
                "case {:?}: the owning API must report {reported_member} for the cluster, got \
                 {reported_cluster}",
                case.case
            );
            assert_eq!(
                output_value(&described, output).as_deref(),
                Some(answered.as_str()),
                "case {:?}: the {output} output must be the {reported_member} the owning API \
                 answered, got {described}",
                case.case
            );
        }

        // Each instance the template declares EXISTS in the API that owns the type, under the
        // identifier the stack published for it, serving, on the class the template asked for,
        // running this type's engine.
        let mut identifiers = Vec::new();
        for declared in case.instances {
            let identifier = physical_id(&router, case.stack_name, declared.logical_id).await;
            assert!(
                !identifier.is_empty(),
                "case {:?}: the stack must publish a physical id for {}",
                case.case,
                declared.logical_id
            );
            if let Some(stated) = declared.declared_identifier {
                assert_eq!(
                    identifier, stated,
                    "case {:?}: the template named {}, so its physical id is the identifier \
                     the owning API stored it under",
                    case.case, declared.logical_id
                );
            }
            assert_eq!(
                output_value(&described, &format!("{}Ref", declared.logical_id)).as_deref(),
                Some(identifier.as_str()),
                "case {:?}: the {}Ref output must be the instance's identifier, got {described}",
                case.case,
                declared.logical_id
            );

            let (status_code, reported) = describe_instance(&router, &identifier).await;
            assert_eq!(
                status_code, 200,
                "case {:?}: DescribeDBInstances({identifier}) must answer 200, got \
                 {status_code} {reported}",
                case.case
            );
            assert_eq!(
                xml_text(&reported, "DBInstanceStatus").as_deref(),
                Some(INSTANCE_AVAILABLE),
                "case {:?}: a completed stack's instance must be serving, got {reported}",
                case.case
            );
            assert_eq!(
                xml_text(&reported, "Engine").as_deref(),
                Some(NEPTUNE_ENGINE),
                "case {:?}: the instance must run this type's own engine, got {reported}",
                case.case
            );
            assert_eq!(
                xml_text(&reported, "DBInstanceClass").as_deref(),
                Some(declared.instance_class),
                "case {:?}: the instance must run the class the template declared, got \
                 {reported}",
                case.case
            );
            assert_eq!(
                xml_text(&reported, "DBClusterIdentifier").as_deref(),
                Some(cluster.as_str()),
                "case {:?}: the instance must belong to the cluster its declaration named, \
                 got {reported}",
                case.case
            );

            // ...and the endpoint and the port the stack publishes for it are the ones that
            // API published, which is what a client reading one out of an output connects to.
            let endpoint = xml_blocks(&reported, "Endpoint")
                .into_iter()
                .next()
                .unwrap_or_default();
            for (suffix, reported_member) in [("Endpoint", "Address"), ("Port", "Port")] {
                let answered = xml_text(&endpoint, reported_member).unwrap_or_default();
                assert!(
                    !answered.is_empty(),
                    "case {:?}: the owning API must report {reported_member} for a serving \
                     instance, got {reported}",
                    case.case
                );
                assert_eq!(
                    output_value(&described, &format!("{}{suffix}", declared.logical_id))
                        .as_deref(),
                    Some(answered.as_str()),
                    "case {:?}: the {}{suffix} output must be the {reported_member} the owning \
                     API answered, got {described}",
                    case.case,
                    declared.logical_id
                );
            }
            identifiers.push(identifier);
        }

        // The cluster's own membership is the other half of the rule: every instance the stack
        // created is one of its members, exactly one of them is the writer, and no member names
        // an instance the stack did not create.
        let members = xml_blocks(&reported_cluster, "DBClusterMember");
        let mut reported_members: Vec<String> = members
            .iter()
            .filter_map(|entry| xml_text(entry, "DBInstanceIdentifier"))
            .collect();
        reported_members.sort();
        let mut expected = identifiers.clone();
        expected.sort();
        assert_eq!(
            reported_members, expected,
            "case {:?}: the cluster must report one member per instance the stack created, \
             got {reported_cluster}",
            case.case
        );
        let writers = members
            .iter()
            .filter(|entry| xml_text(entry, "IsClusterWriter").as_deref() == Some("true"))
            .count();
        assert_eq!(
            writers, 1,
            "case {:?}: exactly one member must be the cluster's writer, got \
             {reported_cluster}",
            case.case
        );

        // ...and deleting the stack takes the instances away again, under the owning API's own
        // not-found code.
        let stack_id = xml_text(&described, "StackId").unwrap_or_default();
        let (status_code, deleted) = call(
            &router,
            "DeleteStack",
            &[member("StackName", case.stack_name)],
        )
        .await;
        assert_eq!(
            status_code, 200,
            "case {:?}: DeleteStack must answer 200, got {status_code} {deleted}",
            case.case
        );
        let reached = settled_stack_status(case.case, &router, REGION, &stack_id).await;
        assert_eq!(
            reached,
            status::DELETE_COMPLETE,
            "case {:?}: the deletion must complete, got {reached:?} with reasons {:?}",
            case.case,
            stack_event_reasons(&router, REGION, &stack_id).await
        );
        for identifier in &identifiers {
            let (status_code, reported) = until_gone(&router, identifier).await;
            assert_eq!(
                status_code, 404,
                "case {:?}: deleting the stack must delete the instance it created, got \
                 {status_code} {reported}",
                case.case
            );
            assert_eq!(
                xml_text(&reported, "Code").as_deref(),
                Some("DBInstanceNotFound"),
                "case {:?}: it must be gone under the API's own not-found code, got {reported}",
                case.case
            );
        }
    }
}
