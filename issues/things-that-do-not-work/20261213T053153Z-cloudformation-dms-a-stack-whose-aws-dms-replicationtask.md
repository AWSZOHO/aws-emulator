Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__dms.deploy-dms-replication-task-round-trip-update-then-gone-with-stack
Issue-Key: database-migration-service|DescribeReplicationTasks|ResourceNotFoundFault
Issue-Finder-Service: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Commit: 05a0a53c3ce5d8d4ebf912623d3d5acfd563452c

# cloudformation__dms: a stack whose AWS::DMS::ReplicationTask stack reaches CREATE_COMPLETE leaves DMS holding no such task — DescribeReplicationTasks on the replication-task-id refuses ResourceNotFoundFault

> _Note: this issue was identified against the code base at commit `05a0a53c3ce5d8d4ebf912623d3d5acfd563452c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause.

Cause 1 of 1: a CloudFormation stack of DMS resources (AWS::DMS::ReplicationInstance + two AWS::DMS::Endpoint + AWS::DMS::ReplicationTask) reports CREATE_COMPLETE, but the replication task it claims to have created is not present in DMS state. Failing check: cloudformation__dms.deploy-dms-replication-task-round-trip-update-then-gone-with-stack.

AWS: CreateStack on a template containing AWS::DMS::ReplicationTask (ReplicationTaskIdentifier, MigrationType 'full-load', ReplicationInstanceArn/SourceEndpointArn/TargetEndpointArn taken by Ref from the sibling instance and endpoints, TableMappings, Tags) provisions a real replication task before the stack reaches CREATE_COMPLETE; the resource's Ref and Fn::GetAtt ReplicationTaskArn are that task's ReplicationTaskArn. After CREATE_COMPLETE the task is therefore readable through the DMS control plane: DescribeReplicationTasks with Filters=[{Name:'replication-task-id', Values:[<ReplicationTaskIdentifier>]}] returns HTTP 200 with exactly one ReplicationTasks row, settling at Status 'ready', whose ReplicationTaskArn equals the stack's Ref/GetAtt output and whose ReplicationTaskIdentifier, MigrationType, ReplicationInstanceArn, SourceEndpointArn, TargetEndpointArn and TableMappings are the template's (Smithy, DMS: DescribeReplicationTasks input Filters/MaxRecords/Marker/WithoutSettings, output ReplicationTasks+Marker, sole modelled error ResourceNotFoundFault — client, HTTP 400, paginated on Marker). ResourceNotFoundFault with message 'No tasks found using provided filter.' is AWS's answer only when NO task matches the filter — the recording uses exactly that code/message pair as the expected answer after the stack is deleted — so it is the wrong answer for a task a completed stack created. Fixed text of that message: the whole sentence 'No tasks found using provided filter.'; it carries no variable part.

Emulator: the create stack reaches CREATE_COMPLETE (the check's status assertion passes), and the very next read — DescribeReplicationTasks filtered on the replication-task-id the template named, polled for up to 300 s — is refused HTTP 400 ResourceNotFoundFault 'No tasks found using provided filter.'. So CloudFormation reported a created DMS replication task that DMS does not hold. Hypothesis: the AWS::DMS::ReplicationTask resource provider stabilizes the resource without performing the DMS CreateReplicationTask state transition (so no task is projected into DMS state), or it creates the task under an identifier other than the template's ReplicationTaskIdentifier so the replication-task-id filter matches nothing. This is the same shape of defect as the already-open issue 20261209T104213Z-cloudformation-dms-a-stack-whose-aws-dms-endpoint.md (AWS::DMS::Endpoint not observable in DMS after CREATE_COMPLETE), but a distinct resource type and a distinct refused operation (DescribeReplicationTasks), so that issue does not cover it; fixing the endpoint provider alone leaves this check refused.

Why: a client that deploys a DMS migration through CloudFormation gets a stack that claims success while the replication task it depends on does not exist. Starting, modifying, tagging or describing the task, and any stack that imports the task ARN, all fail against a stack whose status says the resource is live, and the stack status cannot distinguish a real deployment failure from a successful one. It also erases the negative half of this behavior: a present and an absent task are indistinguishable, so the post-delete assertions (DescribeReplicationTasks/ModifyReplicationTask/ListTagsForResource refusing ResourceNotFoundFault for a deleted task) can no longer confirm that anything was removed.

Fix: the AWS::DMS::ReplicationTask resource provider in the CloudFormation service crate's resource-type registry — its create path must perform the DMS CreateReplicationTask state transition with the template's ReplicationTaskIdentifier, MigrationType, instance/endpoint ARNs, TableMappings and Tags, and only then report CREATE_COMPLETE with the created ReplicationTaskArn as the resource's PhysicalResourceId/Ref and as Fn::GetAtt ReplicationTaskArn; its update path must modify that same task in place (same ARN) rather than replace it. If the task is in fact created under a different identifier, the alternative site is the replication-task-id filter matching in the DMS DescribeReplicationTasks handler.

Traces: cloudformation__dms.deploy-dms-replication-task-round-trip-update-then-gone-with-stack. Everything after the first post-create read was never reached (ARN-shape checks on all Refs, endpoint and replication-instance read-back, the in-place TableMappings/tag UpdateStack keeping the same task ARN, and the post-delete refusals), so re-replay the whole check after the fix.

## Evidence
Expected (AWS): after the stack reaches CREATE_COMPLETE, dms DescribeReplicationTasks(Filters=[{Name:'replication-task-id', Values:[<template ReplicationTaskIdentifier>]}]) returns HTTP 200 with exactly one ReplicationTasks row that settles at Status 'ready', with ReplicationTaskArn equal to the stack's TaskRef/TaskArn outputs, MigrationType 'full-load' and TableMappings equal to the template's rules.

Actual (emulator): the stack reaches CREATE_COMPLETE, then that same DescribeReplicationTasks call is refused HTTP 400 ResourceNotFoundFault with message 'No tasks found using provided filter.' — the answer AWS gives only when no task matches the filter.

Replay output of cloudformation__dms.deploy-dms-replication-task-round-trip-update-then-gone-with-stack:
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
  botocore.errorfactory.ResourceNotFoundFault: An error occurred (ResourceNotFoundFault) when calling the DescribeReplicationTasks operation: No tasks found using provided filter.

The refusal propagates from the check's positive read-back of the created task, not from its post-delete assertions, which expect that same code/message only once the stack has been deleted.

## Steps to Reproduce
1. Create a VPC with two subnets in two AZs that offer the replication instance class, and a DMS replication subnet group over them.
2. CreateStack with a NoEcho String parameter DbPassword and resources: Instance = AWS::DMS::ReplicationInstance (ReplicationInstanceIdentifier, ReplicationInstanceClass, AllocatedStorage 50, MultiAZ false, PubliclyAccessible false, ReplicationSubnetGroupIdentifier = the group from step 1); Source = AWS::DMS::Endpoint (EndpointType 'source', EngineName 'mysql'); Target = AWS::DMS::Endpoint (EndpointType 'target', EngineName 'postgres'); Task = AWS::DMS::ReplicationTask (ReplicationTaskIdentifier, MigrationType 'full-load', ReplicationInstanceArn={'Ref':'Instance'}, SourceEndpointArn={'Ref':'Source'}, TargetEndpointArn={'Ref':'Target'}, TableMappings = a one-rule selection mapping, Tags). Add Outputs TaskRef={'Ref':'Task'} and TaskArn={'Fn::GetAtt':['Task','ReplicationTaskArn']}.
3. Poll DescribeStacks until terminal — it reaches CREATE_COMPLETE.
4. Call dms DescribeReplicationTasks(Filters=[{'Name':'replication-task-id','Values':[<the ReplicationTaskIdentifier from step 2>]}]) (paginated over Marker).
5. Expected: one ReplicationTasks row, Status settling to 'ready', ReplicationTaskArn equal to the TaskRef/TaskArn outputs. Actual: HTTP 400 ResourceNotFoundFault 'No tasks found using provided filter.' — DMS holds no task for the completed stack.
