Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__mq.deploy-amazonmq-broker-engine-version-rejected-then-config-association-verified
Issue-Key: cloudformation__mq.deploy-amazonmq-broker-engine-version-rejected-then-config-association-verified|run#29|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.mq#mq
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.mq#mq
Issue-Commit: 075d41b9b152f8cdb16a229d5169258533e54f3b

# cloudformation__mq: a valid AWS::AmazonMQ::Broker stack whose every resource reached CREATE_COMPLETE is rolled back to ROLLBACK_COMPLETE, and the rollback records no CREATE_FAILED event or reason

> _Note: this issue was identified against the code base at commit `075d41b9b152f8cdb16a229d5169258533e54f3b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause in this service pairing, on the POSITIVE-CONTROL leg of the check (the negative leg — the EngineVersion MQ does not offer — now gets past the reason assertions that the open issue 20261211T013219Z-cloudformation-mq-an-amazon-mq-resource-refused-by.md still owns; that issue is about the ResourceStatusReason ENVELOPE of a refused resource and does not cover this, because here nothing is refused at all).

Cause 1 of 1: a stack that declares a VPC, a subnet, a security group, an AWS::AmazonMQ::Configuration, an AWS::AmazonMQ::Broker with an engine version the emulator's own DescribeBrokerEngineTypes offers, and an AWS::AmazonMQ::ConfigurationAssociation is driven to ROLLBACK_COMPLETE even though every one of its six resources reached CREATE_COMPLETE, and the rollback is recorded with NO failure event: DescribeStackEvents carries no CREATE_FAILED row for any resource and none for the stack, so nothing anywhere states a reason. Failing check: cloudformation__mq.deploy-amazonmq-broker-engine-version-rejected-then-config-association-verified (verdict mismatch).

AWS: Smithy (services/service-com-amazonaws-cloudformation-cloudformation/smithy-model/com-amazonaws-cloudformation-cloudformation.json) models StackStatus with CREATE_IN_PROGRESS, CREATE_FAILED, CREATE_COMPLETE, ROLLBACK_IN_PROGRESS, ROLLBACK_COMPLETE, and StackEvent$ResourceStatus with the same per-resource values; StackEvent$ResourceStatusReason is documented "Success/failure message associated with the resource." The rule those encode, and that AWS follows: a CreateStack whose every declared resource reaches CREATE_COMPLETE reaches CREATE_COMPLETE itself, and a stack only unwinds after SOMETHING failed — the failure is recorded as a CREATE_FAILED event (on the failing resource, or on the stack itself for a stack-level failure such as an expired timeout or a rollback trigger) carrying the ResourceStatusReason that says why, and only then does the stack go ROLLBACK_IN_PROGRESS -> ROLLBACK_COMPLETE, deleting what it had created. There is no path in which CloudFormation rolls a creation back while reporting every resource created and no failure of any kind. For the resources themselves this is also recorded behavior: the same template with an offered EngineVersion deploys on AWS, the broker reads back through mq DescribeBroker with the declared EngineType/EngineVersion/DeploymentMode/HostInstanceType/PubliclyAccessible/SubnetIds/SecurityGroups, and the association puts the template's configuration revision in force as the broker's Configurations.Current.

Emulator: the control stack's six resources are all reported CREATE_COMPLETE and are then all deleted again, and the stack settles in ROLLBACK_COMPLETE. The decisive (non-IN_PROGRESS) DescribeStackEvents rows, oldest first, are Configuration CREATE_COMPLETE, Vpc CREATE_COMPLETE, Sg CREATE_COMPLETE, Subnet CREATE_COMPLETE, Broker CREATE_COMPLETE, ConfigAssoc CREATE_COMPLETE, then ConfigAssoc / Configuration / Broker / Subnet / Sg / Vpc DELETE_COMPLETE, then the stack row ROLLBACK_COMPLETE. No CREATE_FAILED row exists for any logical id or for the stack, so the reason the creation was abandoned is unobservable through the API a client has. Hypothesis (neither the model nor the recording states this): the decision to unwind is taken by the stack-level completion path rather than by a resource's provider — e.g. a stabilisation barrier that expires or an output/attribute resolution step that runs after the per-resource walk — which is why it leaves no resource-level CREATE_FAILED behind; a fixer should confirm in the actual unwind path rather than take this as given.

Why: a client that deploys an Amazon MQ broker through CloudFormation gets no broker at all for a template AWS deploys successfully, and gets no diagnosis either: DescribeStackEvents shows every resource created, so tooling, CI and operators cannot tell a failed deployment from a successful one that was torn down, cannot find which resource or condition broke, and cannot retry anything specific. Every later fact the deployment exists for — the broker read back by DescribeBroker, the ConfigurationAssociation moving the broker onto the template's configuration revision, Fn::GetAtt Broker.Arn / Broker.ConfigurationId / Broker.ConfigurationRevision and Configuration.Arn / Configuration.Revision in the stack's Outputs — is unreachable.

Fix: the CloudFormation create-stack completion/unwind path in services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioning.rs (the settle/advance_stabilisations pass and create_stack's own failure path) — a creation whose every resource reached CREATE_COMPLETE must settle the stack CREATE_COMPLETE, and any stack-level failure it does take must first record a CREATE_FAILED event with a ResourceStatusReason naming the cause before ROLLBACK_IN_PROGRESS. Note for whoever re-replays this check: once the stack completes, the next assertions read the broker's Configurations.Current against the association, and AWS::AmazonMQ::ConfigurationAssociation has no arm in services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner.rs (no occurrence of ConfigurationAssociation in that file), i.e. the type is still declared-only, so that leg is expected to need work too — it is not part of this cause and is not claimed here.

Traces: cloudformation__mq.deploy-amazonmq-broker-engine-version-rejected-then-config-association-verified.

## Evidence
Check: cloudformation__mq.deploy-amazonmq-broker-engine-version-rejected-then-config-association-verified, verdict [mismatch].

Actual (emulator), verbatim from the replay report:
  File "check_cloudformation__mq_deploy_amazonmq_broker_engine_version_rejected_then_config_association_verified.py", line 348, in run
    assert status == "CREATE_COMPLETE", (
  AssertionError: control stack ended 'ROLLBACK_COMPLETE': [('Configuration', 'CREATE_COMPLETE'), ('Vpc', 'CREATE_COMPLETE'), ('Sg', 'CREATE_COMPLETE'), ('Subnet', 'CREATE_COMPLETE'), ('Broker', 'CREATE_COMPLETE'), ('ConfigAssoc', 'CREATE_COMPLETE'), ('ConfigAssoc', 'DELETE_COMPLETE'), ('Configuration', 'DELETE_COMPLETE'), ('Broker', 'DELETE_COMPLETE'), ('Subnet', 'DELETE_COMPLETE'), ('Sg', 'DELETE_COMPLETE'), ('Vpc', 'DELETE_COMPLETE'), ('<stack name>', 'ROLLBACK_COMPLETE')]
The list is decisive_rows(stack_events(...)) = every non-IN_PROGRESS (LogicalResourceId, ResourceStatus) pair, oldest first. It contains no CREATE_FAILED row at all — neither for a resource nor for the stack.

What the check did before that point (all of it accepted by the emulator):
  mq.describe_broker_engine_types(EngineType='ACTIVEMQ') -> the offered ACTIVEMQ versions; the newest is used as the control stack's EngineVersion.
  cloudformation.create_stack(StackName=<unique>, Tags=[{Key: 'sim2real', Value: <stack name>}], Parameters=[{AdminPassword: <generated>}], TemplateBody=<the template below>) -> a StackId.
  wait_stack polls DescribeStacks(StackName=<StackId>) every 2 s until a terminal StackStatus.
Template resources: Vpc (AWS::EC2::VPC), Subnet (AWS::EC2::Subnet, AvailabilityZone Fn::Select[0, Fn::GetAZs '']), Sg (AWS::EC2::SecurityGroup), Configuration (AWS::AmazonMQ::Configuration, EngineType ACTIVEMQ, Data = base64 of a minimal <broker/> document), Broker (AWS::AmazonMQ::Broker, EngineType ACTIVEMQ, EngineVersion = the offered version, DeploymentMode SINGLE_INSTANCE, HostInstanceType mq.t3.micro, PubliclyAccessible false, SubnetIds [Ref Subnet], SecurityGroups [GetAtt Sg.GroupId], Users [{admin, Ref AdminPassword}]), ConfigAssoc (AWS::AmazonMQ::ConfigurationAssociation, Broker = Ref Broker, Configuration = {Id: Ref Configuration, Revision: GetAtt Configuration.Revision}); Outputs read Ref/GetAtt on each, including Broker.Arn, Broker.ConfigurationId, Broker.ConfigurationRevision, Configuration.Arn and Configuration.Revision.

Expected (AWS):
- DescribeStacks(StackName=<StackId>).Stacks[0].StackStatus == 'CREATE_COMPLETE' after the six resources report CREATE_COMPLETE; no DELETE_* rows for them, and the stack's Outputs all carry an OutputValue.
- Had anything failed, DescribeStackEvents would carry exactly one CREATE_FAILED row — on the failing resource, or on the stack's own logical id for a stack-level failure — with a ResourceStatusReason stating the cause, BEFORE ROLLBACK_IN_PROGRESS/ROLLBACK_COMPLETE.
- mq.ListBrokers lists the declared BrokerName with the BrokerId the stack reports as Ref Broker, and DescribeBroker(BrokerId) answers EngineType 'ActiveMQ', the declared EngineVersion, DeploymentMode 'SINGLE_INSTANCE', HostInstanceType 'mq.t3.micro', PubliclyAccessible false, SubnetIds [the subnet], SecurityGroups [the group], and Configurations.Current == (the template configuration's Id, its Revision).

Actual: the stack is ROLLBACK_COMPLETE with every resource deleted and no failure recorded, so none of the MQ-side facts is reachable.

Requirement vs per-run values: the requirement is the terminal StackStatus for a creation whose resources all completed (CREATE_COMPLETE), and that any unwinding be preceded by a CREATE_FAILED event carrying a ResourceStatusReason. The stack/broker/configuration names, the generated admin password, the account id, the region, the CIDRs, the request tokens and the particular offered version list are per-run values and are not part of it.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point botocore at it.
2. mq = client('mq'); versions = sorted((v['Name'] for v in mq.describe_broker_engine_types(EngineType='ACTIVEMQ')['BrokerEngineTypes'][0]['EngineVersions']), reverse=True); good = versions[0].
3. cfn = client('cloudformation'); cfn.create_stack(StackName='<unique>', Parameters=[{'ParameterKey': 'AdminPassword', 'ParameterValue': '<generated>'}], Tags=[{'Key': 'sim2real', 'Value': '<the stack name>'}], TemplateBody=json.dumps(<the check's template: Vpc 10.84.0.0/16, Subnet 10.84.1.0/24 in Fn::Select[0, Fn::GetAZs ''], Sg, Configuration (AWS::AmazonMQ::Configuration, ACTIVEMQ, Data=base64 minimal <broker/>), Broker (AWS::AmazonMQ::Broker, ACTIVEMQ, EngineVersion=good, SINGLE_INSTANCE, mq.t3.micro, PubliclyAccessible False, SubnetIds [Ref Subnet], SecurityGroups [GetAtt Sg.GroupId], Users [{admin, Ref AdminPassword}]), ConfigAssoc (AWS::AmazonMQ::ConfigurationAssociation, Broker=Ref Broker, Configuration={Id: Ref Configuration, Revision: GetAtt Configuration.Revision}), plus the Outputs listed in Evidence>)).
4. Poll cfn.describe_stacks(StackName=<the returned StackId>)['Stacks'][0]['StackStatus'] every 2 s to a terminal status.
   Expect (AWS): CREATE_COMPLETE.
   Observe: ROLLBACK_COMPLETE.
5. Read cfn.describe_stack_events(StackName=<StackId>) across all pages and list the non-IN_PROGRESS (LogicalResourceId, ResourceStatus) pairs oldest first.
   Expect: six CREATE_COMPLETE rows and nothing deleted; or, if the stack did fail, exactly one CREATE_FAILED row with a non-empty ResourceStatusReason before the rollback.
   Observe: six CREATE_COMPLETE rows, then six DELETE_COMPLETE rows, then the stack's ROLLBACK_COMPLETE — and no CREATE_FAILED row and no ResourceStatusReason anywhere.
6. Call mq.list_brokers() and confirm the declared BrokerName is absent (the broker the stack created was deleted again).
7. Re-replay check cloudformation__mq.deploy-amazonmq-broker-engine-version-rejected-then-config-association-verified to confirm the fix; after the stack reaches CREATE_COMPLETE the check goes on to assert DescribeBroker's fields and that the broker's Configurations.Current equals the association's (Id, Revision).
