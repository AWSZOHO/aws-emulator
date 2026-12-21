Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__redshift.deploy-redshift-integration-dynamodb-source-round-trip-rename-then-delete cloudformation__redshift.deploy-redshift-integration-nonexistent-target-namespace-rejected
Issue-Key: cloudformation__redshift|PutResourcePolicy|ValidationException
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: a6afca38aecfcef4a0591c9ecde497b382e01c23

# cloudformation__redshift: DynamoDB PutResourcePolicy refuses the zero-ETL source grant naming the Service principal redshift.amazonaws.com, so no AWS::Redshift::Integration stack check can be set up

> _Note: this issue was identified against the code base at commit `a6afca38aecfcef4a0591c9ecde497b382e01c23`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutResourcePolicy

## Description
REOPENS 20261221T000250Z-accessanalyzer-dynamodb-iam-sts-accessanalyzer-dynamodb-iam-4-net-new-causes-a.md: its fix left the call refused. (Its Cause 2 made DynamoDB PutResourcePolicy refuse a Service principal; the refusal it installed is unconditional and now turns down the one service principal DynamoDB must accept.) Filed separately from the `redshift`-heading issue of the same run because an issue carries one service token and the suite lists these two checks under the heading `cloudformation__redshift`.

Cause 1 of 1: DynamoDB PutResourcePolicy refuses EVERY table resource policy whose Principal names a Service, including the redshift.amazonaws.com grant a DynamoDB-source zero-ETL integration requires, so both AWS::Redshift::Integration stack checks die in their fixture setup before any CloudFormation call is made.
AWS: recorded behavior only — in the recorded run the source table's policy is attached and PutResourcePolicy answers 200 with a RevisionId; the document is the one AWS's DynamoDB-to-Redshift zero-ETL setup requires, i.e. statements with `"Principal": {"Service": "redshift.amazonaws.com"}`, Action `dynamodb:ExportTableToPointInTime` / `dynamodb:DescribeTable` / `dynamodb:DescribeExport`, Resource the table ARN (and `<table arn>/export/*`), under Conditions on `aws:SourceAccount` and `aws:SourceArn` = `arn:<partition>:redshift:<region>:<account>:integration:*`. Smithy (dynamodb 2012-08-10) PutResourcePolicy declares InternalServerError (500), InvalidEndpointException (421), LimitExceededException, PolicyNotFoundException, ResourceInUseException, ResourceNotFoundException (400); ValidationException is the service's undeclared common error. The model bounds the document only by size (20 KB) and bars no principal type; AWS's 'Policy contains invalid service principal' class covers only the service principals DynamoDB does not support, and redshift.amazonaws.com is supported.
Emulator: 400 ValidationException `One or more parameter values were invalid: Invalid policy document: Policy contains invalid service principal` — the whole sentence is fixed text for the class and nothing is interpolated from the request, and the refusal fires for ANY Principal object carrying a `Service` key regardless of which service it names.
Why: a stack that declares AWS::Redshift::Integration over a DynamoDB source cannot be set up at all, so neither the CREATE_COMPLETE round trip (Ref, Fn::GetAtt IntegrationArn/CreateTime, rename, delete) nor the nonexistent-target-namespace rollback path can be reached by a client following AWS's documented setup.
Fix: the DynamoDB resource-policy grammar's principal-type rule in the PutResourcePolicy validation path — reject only the service principals DynamoDB does not support instead of the Service principal TYPE, so the zero-ETL source grant is accepted and stored.
Traces: the two failing checks in trace_ids; the rule is stated in services/service-com-amazonaws-dynamodb-dynamodb-20120810/src/state/policies.rs:96-121 and lifted at services/service-com-amazonaws-dynamodb-dynamodb-20120810/src/ops/put_resource_policy.rs:242-252 and 391-403. The same root cause blocks six redshift-heading checks, filed as the `redshift` issue of this run.

## Evidence
Expected (recorded): PutResourcePolicy(ResourceArn=<dynamodb table arn>, Policy=<zero-ETL source policy with Principal {"Service": "redshift.amazonaws.com"}>) answers 200 with a RevisionId; the check then creates the serverless namespace/workgroup and deploys the AWS::Redshift::Integration stack. Actual, in both checks: botocore.exceptions.ClientError: An error occurred (ValidationException) when calling the PutResourcePolicy operation: One or more parameter values were invalid: Invalid policy document: Policy contains invalid service principal — raised from the fixture's _source_and_target helper, before CreateStack. No CloudFormation request is made, so the emulator's handling of AWS::Redshift::Integration is unknown for this run.

## Steps to Reproduce
1. Create a PAY_PER_REQUEST DynamoDB table, wait for ACTIVE and enable point-in-time recovery.
2. PutResourcePolicy(ResourceArn=<table arn>, Policy={"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"redshift.amazonaws.com"},"Action":["dynamodb:ExportTableToPointInTime","dynamodb:DescribeTable"],"Resource":"<table arn>","Condition":{"StringEquals":{"aws:SourceAccount":"<account>"},"ArnEquals":{"aws:SourceArn":"arn:aws:redshift:<region>:<account>:integration:*"}}}]}) — expect 200 with a RevisionId; observed 400 ValidationException 'One or more parameter values were invalid: Invalid policy document: Policy contains invalid service principal'.
3. Unreachable today: create a Redshift Serverless namespace + workgroup, attach the namespace policy (redshift PutResourcePolicy), then CreateStack with a template whose AWS::Redshift::Integration names SourceArn=<table arn>, TargetArn=<namespace arn> and Outputs Ref / Fn::GetAtt IntegrationArn / CreateTime; and the negative variant whose TargetArn names a namespace that does not exist (expect rollback with a CREATE_FAILED reason).
