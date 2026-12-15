Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__route53resolver.deploy-resolver-query-logging-config-and-association-round-trip-and-delete cloudformation__route53resolver.deploy-resolver-query-logging-config-nonexistent-destination-rejected cloudformation__route53resolver.deploy-resolver-config-enable-on-create-rejected
Issue-Key: cloudformation__route53resolver.deploy-resolver-query-logging-config-and-association-round-trip-and-delete|run#18|AssertionError|assert cfg["Status"] == "CREATED", f"expected Status CREATED, Resolver reports {cfg['Status']!r}"
Issue-Key: cloudformation__route53resolver.deploy-resolver-query-logging-config-nonexistent-destination-rejected|run#19|AssertionError|assert got == (good_name, want_destination, "CREATED"), (
Issue-Key: cloudformation__route53resolver.deploy-resolver-config-enable-on-create-rejected|run#13|AssertionError|assert got == want, f"control (Ref, GetAtt Id, ResourceId, AutodefinedReverse) {got!r}"
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 4400c808f47e6a77166fe3faaf07c0d1a17b1951

# cloudformation__route53resolver: Resolver resources deployed by CloudFormation never leave their transient state (query-log config stuck CREATING, ResolverConfig stuck DISABLING) and ResolverConfig Ref returns the wrong id

> _Note: this issue was identified against the code base at commit `4400c808f47e6a77166fe3faaf07c0d1a17b1951`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResolverQueryLogConfig

## Description
Three distinct root causes, all on Route 53 Resolver resources that a CloudFormation stack has already driven to CREATE_COMPLETE. They are bundled because they share the service heading the suite lists them under; a fixer must close all three before submitting. Related but NOT covering: open issue 20261109T161636Z-cloudformation-route53resolver-no-aws-route53resolver-resource-type-is.md covers the *unregistered* AWS::Route53Resolver::* resource types (AWS::Route53Resolver::FirewallConfig is still unrecognized, which is why deploy-vpc-configs-cfn-reset-on-delete is skipped here); the types exercised below ARE registered and the stacks DO reach CREATE_COMPLETE, so what follows is a fidelity defect in the resources' own state machines and return values, not a missing resource type.

Cause 1 of 3: ResolverQueryLogConfig.Status never settles from CREATING to CREATED.
AWS: Smithy — ResolverQueryLogConfig.Status targets ResolverQueryLogConfigStatus, enum [CREATING, CREATED, DELETING, FAILED]; the member documentation states CREATING = "Resolver is creating the query logging configuration" and CREATED = "The query logging configuration was successfully created. Resolver is logging queries that originate in the specified VPC." CREATING is a transient state: the configuration converges to CREATED (or to FAILED when the destination is undeliverable). CloudFormation reports CREATE_COMPLETE for AWS::Route53Resolver::ResolverQueryLoggingConfig only once the configuration has converged, so every read of GetResolverQueryLogConfig / ListResolverQueryLogConfigs taken after the stack is CREATE_COMPLETE reports Status "CREATED".
Emulator: after the stack reaches CREATE_COMPLETE, GetResolverQueryLogConfig(ResolverQueryLogConfigId=<Ref of the Config resource>) returns Status "CREATING", not "CREATED". Both failing checks observe it: 'expected Status CREATED, Resolver reports \'CREATING\'' and 'expected the control config (Name, DestinationArn, Status) (<name>, <log-group ARN>, \'CREATED\'), Resolver reports (<name>, <log-group ARN>, \'CREATING\')'. Name, Arn, CreationTime and DestinationArn all match; only Status is wrong, and it is still CREATING after the resource has been fully provisioned, i.e. the state is never advanced at all rather than advanced late.
Why: a client that waits for the documented terminal state — the pattern every console, CDK construct and polling script uses before it trusts that queries are being logged, and that CloudFormation itself relies on for a dependent resource — polls forever on a configuration the emulator has already finished creating, and a client that branches on Status treats a working configuration as still being provisioned.
Fix: the ResolverQueryLogConfig state machine in the route53resolver service state / CreateResolverQueryLogConfig handler — the record must be advanced to CREATED (immediately, or on the first read) instead of being left in the creation-time CREATING value, and GetResolverQueryLogConfig / ListResolverQueryLogConfigs must serialize that settled value.
Traces: cloudformation__route53resolver.deploy-resolver-query-logging-config-and-association-round-trip-and-delete (assert at check line 252), cloudformation__route53resolver.deploy-resolver-query-logging-config-nonexistent-destination-rejected (positive-control assert at check line 228).

Cause 2 of 3: ResolverConfig.AutodefinedReverse never settles from DISABLING to DISABLED.
AWS: Smithy — ResolverConfig.AutodefinedReverse targets ResolverAutodefinedReverseStatus, enum [ENABLING, ENABLED, DISABLING, DISABLED, UPDATING_TO_USE_LOCAL_RESOURCE_SETTING, USE_LOCAL_RESOURCE_SETTING]. DISABLING is the transient state while Resolver tears the autodefined reverse rules down; the settled state is DISABLED. A stack that deployed AWS::Route53Resolver::ResolverConfig with AutodefinedReverseFlag=DISABLE and reached CREATE_COMPLETE has converged, so GetResolverConfig(ResourceId=<vpc>) then reports AutodefinedReverse "DISABLED".
Emulator: GetResolverConfig after CREATE_COMPLETE returns AutodefinedReverse "DISABLING" — the fourth element of the recorded tuple ('rslvr-rc-...', 'rslvr-rc-...', 'vpc-...', 'DISABLING') where "DISABLED" was required. The transient value written at apply time is never advanced.
Why: same class of breakage as cause 1 on a different resource — a client waiting for the VPC's resolver configuration to reach a terminal state never sees one, and a client that reads AutodefinedReverse to decide whether autodefined reverse lookups are off reads "still turning off" for a VPC where they are already off.
Fix: the ResolverConfig state in the route53resolver service state / the UpdateResolverConfig-PutResolverConfig path that the CloudFormation resource applies — settle ENABLING->ENABLED and DISABLING->DISABLED instead of persisting the in-flight value, and have GetResolverConfig serialize the settled one.
Traces: cloudformation__route53resolver.deploy-resolver-config-enable-on-create-rejected (assert at check line 199).

Cause 3 of 3: Ref of AWS::Route53Resolver::ResolverConfig returns the Resolver configuration id instead of the configured VPC id.
AWS: recorded behavior only (CloudFormation resource-type return values are not in the Smithy model). The recording requires Ref of a ResolverConfig resource to be the ResourceId it configures — the VPC id, the same value GetResolverConfig reports in ResourceId — while the Resolver configuration's own id (Smithy: ResolverConfig.Id, "ID for the Resolver configuration", the rslvr-rc-* value) is what Fn::GetAtt <Logical>.Id returns. The two outputs are therefore different values for the same resource.
Emulator: both outputs carry the Resolver configuration id. The stack's Ref output and its GetAtt Id output are the identical rslvr-rc-* string, where Ref was required to be the vpc-* id; in the recorded tuple ('rslvr-rc-9df21774f654c6a8d', 'rslvr-rc-9df21774f654c6a8d', 'vpc-...', ...) the first element is the Ref and should have equalled the third (the VPC). The rslvr-rc-* and vpc-* strings shown are this run's generated ids and are not part of the requirement; the requirement is that Ref = the resource's ResourceId (VPC id) and GetAtt Id = ResolverConfig.Id.
Why: any template that passes the ResolverConfig by Ref — into an output, a parameter, or another resource expecting a VPC id — receives a Resolver-configuration id, so the consuming resource is created against an id that names nothing, and a stack that is correct on AWS silently wires the wrong value here.
Fix: the AWS::Route53Resolver::ResolverConfig resource provider in the cloudformation service — its primary identifier / Ref resolution must return the resource's ResourceId (the VPC id), keeping Fn::GetAtt Id on the Resolver configuration id.
Traces: cloudformation__route53resolver.deploy-resolver-config-enable-on-create-rejected (assert at check line 199, first tuple element).

## Evidence
Suite report, ### cloudformation__route53resolver (1/5 passed, 4 failed):

[mismatch] deploy-resolver-query-logging-config-and-association-round-trip-and-delete
  check line 252: assert cfg["Status"] == "CREATED"
  AssertionError: expected Status CREATED, Resolver reports 'CREATING'
  Expected: GetResolverQueryLogConfig after the stack is CREATE_COMPLETE -> Status "CREATED".
  Actual:   Status "CREATING".

[mismatch] deploy-resolver-query-logging-config-nonexistent-destination-rejected
  check line 228: assert got == (good_name, want_destination, "CREATED")
  AssertionError: expected the control config (Name, DestinationArn, Status) ('sim2real-r53rqlc-good-cfg-<suffix>', 'arn:aws:logs:<region>:<account>:log-group:sim2real-r53rqlc-lg-<suffix>', 'CREATED'), Resolver reports (same Name, same DestinationArn, 'CREATING')
  Expected: Status "CREATED". Actual: "CREATING". Name and DestinationArn agree.

[mismatch] deploy-resolver-config-enable-on-create-rejected
  check line 199: assert got == want, where got = (Outputs.Ref, Outputs.Id, GetResolverConfig.ResourceId, GetResolverConfig.AutodefinedReverse) and want = (<vpc id>, <ResolverConfig.Id>, <vpc id>, "DISABLED")
  AssertionError: control (Ref, GetAtt Id, ResourceId, AutodefinedReverse) ('rslvr-rc-9df21774f654c6a8d', 'rslvr-rc-9df21774f654c6a8d', 'vpc-00000000000000089', 'DISABLING')
  Expected: Ref = the VPC id; AutodefinedReverse = "DISABLED".
  Actual:   Ref = the rslvr-rc-* configuration id (identical to GetAtt Id); AutodefinedReverse = "DISABLING".
  (The concrete rslvr-rc-*/vpc-* ids are per-run generated values, not requirements.)

Not filed here, already owned: [error] deploy-vpc-configs-cfn-reset-on-delete is OWNED by 20261109T161636Z-cloudformation-route53resolver-no-aws-route53resolver-resource-type-is.md (CreateStack: "Template format error: Unrecognized resource types: [AWS::Route53Resolver::FirewallConfig]").

Smithy (services/service-com-amazonaws-route53resolver-route53resolver/smithy-model/com-amazonaws-route53resolver-route53resolver.json):
  ResolverQueryLogConfigStatus enum = [CREATING, CREATED, DELETING, FAILED]
  ResolverAutodefinedReverseStatus enum = [ENABLING, ENABLED, DISABLING, DISABLED, UPDATING_TO_USE_LOCAL_RESOURCE_SETTING, USE_LOCAL_RESOURCE_SETTING]
  ResolverConfig.Id = "ID for the Resolver configuration"; ResolverConfig.ResourceId = "The ID of the Amazon Virtual Private Cloud VPC or a Route 53 Profile that you're configuring Resolver for"

## Steps to Reproduce
Cause 1 (ResolverQueryLogConfig stuck CREATING):
1. logs.CreateLogGroup(logGroupName=<lg>).
2. cloudformation.CreateStack with a template containing an AWS::Route53Resolver::ResolverQueryLoggingConfig whose Name=<cfg> and DestinationArn is <lg>'s ARN (plus, for the round-trip check, an AWS::EC2::VPC and an AWS::Route53Resolver::ResolverQueryLoggingConfigAssociation).
3. Poll DescribeStacks until CREATE_COMPLETE.
4. route53resolver.GetResolverQueryLogConfig(ResolverQueryLogConfigId=<the Config resource's Ref>).
   Expected Status "CREATED"; emulator returns "CREATING". ListResolverQueryLogConfigs(Filters=[{Name:"Name",Values:[<cfg>]}]) shows the same stuck Status.

Causes 2 and 3 (ResolverConfig):
1. ec2.CreateVpc(CidrBlock="10.0.0.0/16"); wait vpc_available.
2. cloudformation.CreateStack with a template containing an AWS::Route53Resolver::ResolverConfig whose ResourceId is that VPC and AutodefinedReverseFlag="DISABLE", with Outputs Ref=!Ref ResolverConfig and Id=!GetAtt ResolverConfig.Id.
3. Poll DescribeStacks until CREATE_COMPLETE; read DescribeStacks Outputs.
   Cause 3: expected the Ref output to be the VPC id; emulator returns the rslvr-rc-* configuration id (equal to the GetAtt Id output).
4. route53resolver.GetResolverConfig(ResourceId=<the VPC id>).
   Cause 2: expected AutodefinedReverse "DISABLED"; emulator returns "DISABLING".
