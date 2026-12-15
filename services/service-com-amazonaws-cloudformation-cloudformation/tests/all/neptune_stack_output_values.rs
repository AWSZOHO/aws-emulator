// SPDX-License-Identifier: CC0-1.0

//! The OUTPUTS a deployed Amazon Neptune stack publishes — a DB cluster and the DB instances
//! attached to it — end to end over the awsQuery wire.
//!
//! RULE: once a stack's deployment has completed, `DescribeStacks` reports one `Outputs` entry
//! per output the template declares, and each entry carries its `OutputKey` TOGETHER WITH an
//! `OutputValue`: the declared `Value` expression resolved against the stack — a `Ref` to the
//! resource's physical id, an `Fn::GetAtt` to the named attribute as the service that owns the
//! resource published it, and a function composing either of those to the composition of the
//! values they resolved to. A key served without a value is a malformed output: every client
//! reads `OutputValue` directly, so an output is how a stack hands the identifier, the port or
//! the resource id of what it created to whatever runs next.
//!
//! The rows differ along what the rule generalises over: how the output's value is spelled
//! (`Ref` of a resource the stack provisions in the owning API, `Ref` of a resource the stack
//! only declares, `Fn::GetAtt` of a published attribute, and `Fn::Sub`/`Fn::Join` composing
//! two of them), the template spelling (YAML short-form tags and JSON), how many DB instances
//! the cluster carries, whether the template NAMES the cluster and the instances or leaves
//! CloudFormation to generate their identifiers, and whether the identifier it supplies is a
//! literal or comes from a template parameter.
//!
//! `crate::state::template::return_values` is the layer under test — the `Ref`/`Fn::GetAtt`
//! table and the output evaluation over it — reached through the deployment that drives it,
//! together with the `Output` projection `DescribeStacks` serves.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::harness::{physical_resource_id, settled_stack_status, stack_event_reasons};
use crate::stack_lifecycle::{
    create_stack, describe_stack, member, output_value, rds, router, xml_text, REGION,
};

/// What one declared output of these rows must report.
#[derive(Debug, Clone, Copy)]
enum Expect {
    /// The `PhysicalResourceId` the stack reports for this logical id, which is what `Ref`
    /// returns for either Amazon Neptune type ("Ref returns the DBClusterIdentifier" /
    /// "Ref returns the DBInstanceIdentifier").
    Reference(&'static str),
    /// The member the OWNING API reports for the cluster, which is what `Fn::GetAtt` reads off
    /// it: `Port` for the type's `Port`, `DbClusterResourceId` for its `ClusterResourceId`.
    ClusterAttribute(&'static str),
    /// The two resolved `Ref`s this row's function composes, joined by the separator the
    /// template spells it with.
    Composed {
        separator: &'static str,
        logical_ids: [&'static str; 2],
    },
}

/// One deployment of the rule, with every output its template declares.
struct Case {
    case: &'static str,
    stack_name: &'static str,
    template: String,
    /// The extra `CreateStack` members this row submits, which is where a row that takes its
    /// identifiers from template parameters states them.
    parameters: Vec<(String, String)>,
    /// The identifier the template SUPPLIED for a logical id, where it supplied one — the
    /// physical id such a resource carries, since "CloudFormation generates a unique physical
    /// ID" only for a resource the template names nowhere.
    declared_identifiers: &'static [(&'static str, &'static str)],
    outputs: &'static [(&'static str, Expect)],
}

/// The outputs the two-instance rows declare.
const TWO_INSTANCE_OUTPUTS: &[(&str, Expect)] = &[
    ("ClusterRef", Expect::Reference("Cluster")),
    ("ClusterPort", Expect::ClusterAttribute("Port")),
    (
        "ClusterResourceId",
        Expect::ClusterAttribute("DbClusterResourceId"),
    ),
    ("InstanceARef", Expect::Reference("InstanceA")),
    ("InstanceBRef", Expect::Reference("InstanceB")),
    (
        "WriterAddress",
        Expect::Composed {
            separator: "/",
            logical_ids: ["Cluster", "InstanceA"],
        },
    ),
];

/// The outputs the single-instance row declares.
const ONE_INSTANCE_OUTPUTS: &[(&str, Expect)] = &[
    ("ClusterRef", Expect::Reference("Cluster")),
    ("ClusterPort", Expect::ClusterAttribute("Port")),
    (
        "ClusterResourceId",
        Expect::ClusterAttribute("DbClusterResourceId"),
    ),
    ("InstanceRef", Expect::Reference("Instance")),
    (
        "WriterAddress",
        Expect::Composed {
            separator: "|",
            logical_ids: ["Cluster", "Instance"],
        },
    ),
];

/// The instance class the JSON row interpolates for its DB instance; the YAML rows spell the
/// same class inline, their bodies being `concat!`-built literals. Every row declares the same
/// one on purpose, so the rows differ along what the rule generalises over rather than along
/// the hardware they ask for.
const INSTANCE_CLASS: &str = "db.t3.medium";

/// The rows, each a whole deployment.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "two NAMED instances and a named cluster, in YAML",
            stack_name: "neptune-outputs-two-named",
            template: concat!(
                "Resources:\n",
                "  Vpc:\n",
                "    Type: AWS::EC2::VPC\n",
                "    Properties:\n",
                "      CidrBlock: 10.71.0.0/16\n",
                "  SubnetA:\n",
                "    Type: AWS::EC2::Subnet\n",
                "    Properties:\n",
                "      VpcId: !Ref Vpc\n",
                "      CidrBlock: 10.71.1.0/24\n",
                "      AvailabilityZone: us-east-1a\n",
                "  SubnetB:\n",
                "    Type: AWS::EC2::Subnet\n",
                "    Properties:\n",
                "      VpcId: !Ref Vpc\n",
                "      CidrBlock: 10.71.2.0/24\n",
                "      AvailabilityZone: us-east-1b\n",
                "  SecurityGroup:\n",
                "    Type: AWS::EC2::SecurityGroup\n",
                "    Properties:\n",
                "      GroupDescription: the probe stack graph clients\n",
                "      VpcId: !Ref Vpc\n",
                "  SubnetGroup:\n",
                "    Type: AWS::Neptune::DBSubnetGroup\n",
                "    Properties:\n",
                "      DBSubnetGroupName: cfn-outputs-neptune-two-subnets\n",
                "      DBSubnetGroupDescription: the probe stack's graph subnets\n",
                "      SubnetIds:\n",
                "        - !Ref SubnetA\n",
                "        - !Ref SubnetB\n",
                "  Cluster:\n",
                "    Type: AWS::Neptune::DBCluster\n",
                "    Properties:\n",
                "      DBClusterIdentifier: cfn-outputs-neptune-two\n",
                "      DBSubnetGroupName: !Ref SubnetGroup\n",
                "      VpcSecurityGroupIds:\n",
                "        - !GetAtt SecurityGroup.GroupId\n",
                "      DBPort: 8183\n",
                "      DeletionProtection: false\n",
                "      Tags:\n",
                "        - Key: tier\n",
                "          Value: graph\n",
                "  InstanceA:\n",
                "    Type: AWS::Neptune::DBInstance\n",
                "    Properties:\n",
                "      DBClusterIdentifier: !Ref Cluster\n",
                "      DBInstanceIdentifier: cfn-outputs-neptune-two-a\n",
                "      DBInstanceClass: db.t3.medium\n",
                "      Tags:\n",
                "        - Key: role\n",
                "          Value: writer\n",
                "  InstanceB:\n",
                "    Type: AWS::Neptune::DBInstance\n",
                "    DependsOn: InstanceA\n",
                "    Properties:\n",
                "      DBClusterIdentifier: !Ref Cluster\n",
                "      DBInstanceIdentifier: cfn-outputs-neptune-two-b\n",
                "      DBInstanceClass: db.t3.medium\n",
                "      Tags:\n",
                "        - Key: role\n",
                "          Value: reader\n",
                "Outputs:\n",
                "  ClusterRef:\n",
                "    Value: !Ref Cluster\n",
                "  ClusterPort:\n",
                "    Value: !GetAtt Cluster.Port\n",
                "  ClusterResourceId:\n",
                "    Description: the id the owning API minted for the cluster\n",
                "    Value: !GetAtt Cluster.ClusterResourceId\n",
                "  InstanceARef:\n",
                "    Value: !Ref InstanceA\n",
                "  InstanceBRef:\n",
                "    Value: !Ref InstanceB\n",
                "  WriterAddress:\n",
                "    Value: !Sub \"${Cluster}/${InstanceA}\"\n",
            )
            .to_string(),
            parameters: Vec::new(),
            declared_identifiers: &[
                ("Cluster", "cfn-outputs-neptune-two"),
                ("InstanceA", "cfn-outputs-neptune-two-a"),
                ("InstanceB", "cfn-outputs-neptune-two-b"),
            ],
            outputs: TWO_INSTANCE_OUTPUTS,
        },
        Case {
            case: "ONE instance and a cluster whose identifiers CloudFormation generates, in \
                   JSON",
            stack_name: "neptune-outputs-one-generated",
            template: format!(
                r#"{{"Resources":{{
                     "Vpc":{{"Type":"AWS::EC2::VPC","Properties":{{
                       "CidrBlock":"10.72.0.0/16"}}}},
                     "SubnetA":{{"Type":"AWS::EC2::Subnet","Properties":{{
                       "VpcId":{{"Ref":"Vpc"}},"CidrBlock":"10.72.1.0/24",
                       "AvailabilityZone":"us-east-1a"}}}},
                     "SubnetB":{{"Type":"AWS::EC2::Subnet","Properties":{{
                       "VpcId":{{"Ref":"Vpc"}},"CidrBlock":"10.72.2.0/24",
                       "AvailabilityZone":"us-east-1b"}}}},
                     "SubnetGroup":{{"Type":"AWS::Neptune::DBSubnetGroup","Properties":{{
                       "DBSubnetGroupName":"cfn-outputs-neptune-one-subnets",
                       "DBSubnetGroupDescription":"the probe stack's graph subnets",
                       "SubnetIds":[{{"Ref":"SubnetA"}},{{"Ref":"SubnetB"}}]}}}},
                     "Cluster":{{"Type":"AWS::Neptune::DBCluster","Properties":{{
                       "DBSubnetGroupName":{{"Ref":"SubnetGroup"}},
                       "DeletionProtection":false}}}},
                     "Instance":{{"Type":"AWS::Neptune::DBInstance","Properties":{{
                       "DBClusterIdentifier":{{"Ref":"Cluster"}},
                       "DBInstanceClass":"{INSTANCE_CLASS}"}}}}}},
                   "Outputs":{{
                     "ClusterRef":{{"Value":{{"Ref":"Cluster"}}}},
                     "ClusterPort":{{"Value":{{"Fn::GetAtt":["Cluster","Port"]}}}},
                     "ClusterResourceId":{{
                       "Value":{{"Fn::GetAtt":["Cluster","ClusterResourceId"]}}}},
                     "InstanceRef":{{"Value":{{"Ref":"Instance"}}}},
                     "WriterAddress":{{"Value":{{"Fn::Join":["|",[
                       {{"Ref":"Cluster"}},{{"Ref":"Instance"}}]]}}}}}}}}"#
            ),
            parameters: Vec::new(),
            declared_identifiers: &[],
            outputs: ONE_INSTANCE_OUTPUTS,
        },
        Case {
            case: "two instances whose identifiers a template PARAMETER supplies, in YAML",
            stack_name: "neptune-outputs-two-parameterised",
            template: concat!(
                "Parameters:\n",
                "  ClusterId:\n",
                "    Type: String\n",
                "  InstancePrefix:\n",
                "    Type: String\n",
                "Resources:\n",
                "  Vpc:\n",
                "    Type: AWS::EC2::VPC\n",
                "    Properties:\n",
                "      CidrBlock: 10.73.0.0/16\n",
                "  SubnetA:\n",
                "    Type: AWS::EC2::Subnet\n",
                "    Properties:\n",
                "      VpcId: !Ref Vpc\n",
                "      CidrBlock: 10.73.1.0/24\n",
                "      AvailabilityZone: us-east-1a\n",
                "  SubnetB:\n",
                "    Type: AWS::EC2::Subnet\n",
                "    Properties:\n",
                "      VpcId: !Ref Vpc\n",
                "      CidrBlock: 10.73.2.0/24\n",
                "      AvailabilityZone: us-east-1c\n",
                "  SubnetGroup:\n",
                "    Type: AWS::Neptune::DBSubnetGroup\n",
                "    Properties:\n",
                "      DBSubnetGroupName: cfn-outputs-neptune-param-subnets\n",
                "      DBSubnetGroupDescription: the probe stack's graph subnets\n",
                "      SubnetIds:\n",
                "        - !Ref SubnetA\n",
                "        - !Ref SubnetB\n",
                "  Cluster:\n",
                "    Type: AWS::Neptune::DBCluster\n",
                "    Properties:\n",
                "      DBClusterIdentifier: !Ref ClusterId\n",
                "      DBSubnetGroupName: !Ref SubnetGroup\n",
                "      DeletionProtection: false\n",
                "  InstanceA:\n",
                "    Type: AWS::Neptune::DBInstance\n",
                "    Properties:\n",
                "      DBClusterIdentifier: !Ref Cluster\n",
                "      DBInstanceIdentifier: !Sub \"${InstancePrefix}-a\"\n",
                "      DBInstanceClass: db.t3.medium\n",
                "  InstanceB:\n",
                "    Type: AWS::Neptune::DBInstance\n",
                "    Properties:\n",
                "      DBClusterIdentifier: !Ref Cluster\n",
                "      DBInstanceIdentifier: !Sub \"${InstancePrefix}-b\"\n",
                "      DBInstanceClass: db.t3.medium\n",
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
                "  WriterAddress:\n",
                "    Value: !Sub \"${Cluster}/${InstanceA}\"\n",
            )
            .to_string(),
            parameters: vec![
                member("Parameters.member.1.ParameterKey", "ClusterId"),
                member(
                    "Parameters.member.1.ParameterValue",
                    "cfn-outputs-neptune-param",
                ),
                member("Parameters.member.2.ParameterKey", "InstancePrefix"),
                member(
                    "Parameters.member.2.ParameterValue",
                    "cfn-outputs-neptune-param-node",
                ),
            ],
            declared_identifiers: &[
                ("Cluster", "cfn-outputs-neptune-param"),
                ("InstanceA", "cfn-outputs-neptune-param-node-a"),
                ("InstanceB", "cfn-outputs-neptune-param-node-b"),
            ],
            outputs: TWO_INSTANCE_OUTPUTS,
        },
    ]
}

/// Deploy one row and answer the `DescribeStacks` body of the completed stack, quoting the
/// stack's own failure reasons where the create did not complete.
async fn deployed(router: &MultiServiceRouter, case: &Case) -> String {
    let (code, body) =
        create_stack(router, case.stack_name, &case.template, &case.parameters).await;
    assert_eq!(
        code, 200,
        "case {:?}: CreateStack must answer 200, got {code} {body}",
        case.case
    );
    let reached = settled_stack_status(case.case, router, REGION, case.stack_name).await;
    assert_eq!(
        reached,
        status::CREATE_COMPLETE,
        "case {:?}: the stack must reach CREATE_COMPLETE, got {reached} with failure reasons \
         {:?}",
        case.case,
        stack_event_reasons(router, REGION, case.stack_name).await
    );
    let (code, described) = describe_stack(router, case.stack_name).await;
    assert_eq!(
        code, 200,
        "case {:?}: DescribeStacks must answer 200, got {code} {described}",
        case.case
    );
    described
}

/// The owning API's own read of the cluster this row's stack created, by the identifier the
/// stack published for it.
async fn reported_cluster(router: &MultiServiceRouter, case: &Case, identifier: &str) -> String {
    let (code, body) = rds(
        router,
        "DescribeDBClusters",
        &[("DBClusterIdentifier", identifier)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {:?}: DescribeDBClusters({identifier}) must answer 200, got {code} {body}",
        case.case
    );
    body
}

#[tokio::test]
async fn every_output_a_deployed_neptune_stack_declares_carries_its_resolved_value() {
    for case in cases() {
        let router = router();
        let described = deployed(&router, &case).await;

        // The identifier the template SUPPLIED is the physical id of the resource it named, so
        // a `Ref` to it resolves to the value the caller asked for rather than a generated one.
        for (logical_id, declared) in case.declared_identifiers {
            let reported =
                physical_resource_id(&router, case.case, case.stack_name, logical_id).await;
            assert_eq!(
                reported, *declared,
                "case {:?}: the template named {logical_id}, so that is its physical id, got \
                 {reported:?}",
                case.case
            );
        }

        let cluster = physical_resource_id(&router, case.case, case.stack_name, "Cluster").await;
        let reported = reported_cluster(&router, &case, &cluster).await;

        for (key, expect) in case.outputs {
            // The symptom itself: an entry carrying a key and no value is what a client's
            // `{o["OutputKey"]: o["OutputValue"]}` read fails on.
            let served = output_value(&described, key);
            assert!(
                served.as_deref().is_some_and(|value| !value.is_empty()),
                "case {:?}: the {key} output must carry an OutputValue, got {described}",
                case.case
            );
            let served = served.unwrap_or_default();

            let expected = match expect {
                Expect::Reference(logical_id) => {
                    physical_resource_id(&router, case.case, case.stack_name, logical_id).await
                }
                Expect::ClusterAttribute(member) => {
                    let answered = xml_text(&reported, member).unwrap_or_default();
                    assert!(
                        !answered.is_empty(),
                        "case {:?}: the owning API must report {member} for a serving cluster, \
                         got {reported}",
                        case.case
                    );
                    answered
                }
                Expect::Composed {
                    separator,
                    logical_ids,
                } => {
                    let mut parts = Vec::with_capacity(logical_ids.len());
                    for logical_id in logical_ids {
                        parts.push(
                            physical_resource_id(&router, case.case, case.stack_name, logical_id)
                                .await,
                        );
                    }
                    parts.join(separator)
                }
            };
            assert_eq!(
                served, expected,
                "case {:?}: the {key} output must be the resolved expression {expected:?}, got \
                 {served:?}",
                case.case
            );
        }

        // Every value the stack published is also readable by stack id, which is how a client
        // that kept the create's answer addresses the stack it deployed.
        let stack_id = xml_text(&described, "StackId").unwrap_or_default();
        let (code, by_id) = describe_stack(&router, &stack_id).await;
        assert_eq!(
            code, 200,
            "case {:?}: DescribeStacks({stack_id}) must answer 200, got {code} {by_id}",
            case.case
        );
        for (key, _) in case.outputs {
            assert_eq!(
                output_value(&by_id, key),
                output_value(&described, key),
                "case {:?}: the {key} output must read the same by stack id, got {by_id}",
                case.case
            );
        }
    }
}
