Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__docdb__dynamodb__ecs__elbv2__firehose__lambda__rds.cdk-nine-stack-estate-deploys-serves-and-destroys cloudformation__docdb__dynamodb__ecs__elbv2__firehose__lambda__rds.cdk-nine-stack-estate-delivery-stream-echoes-buffering-hints
Issue-Key: cloudformation__docdb__dynamodb__ecs__elbv2__firehose__lambda__rds.cdk-nine-stack-estate-deploys-serves-and-destroys|_assert_table_and_database#22|AssertionError|assert attached == {"engine": "mysql", "host": out["RdsEndpoint"], "port": instance["Endpoint"]["Port"],
Issue-Key: cloudformation__docdb__dynamodb__ecs__elbv2__firehose__lambda__rds.cdk-nine-stack-estate-delivery-stream-echoes-buffering-hints|_assert_table_and_database#22|AssertionError|assert attached == {"engine": "mysql", "host": out["RdsEndpoint"], "port": instance["Endpoint"]["Port"],
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.docdb#AmazonRDSv19 com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.firehose#Firehose_20150804 com.amazonaws.lambda#AWSGirApiService com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 659c1fa17284a330d4c6a696e07db9c4c14beca1

# cloudformation__docdb__dynamodb__ecs__elbv2__firehose__lambda__rds: the CDK-generated RDS credentials secret is never given its target's connection details — engine/host/port are absent from SecretString after the estate deploys (1 cause)

> _Note: this issue was identified against the code base at commit `659c1fa17284a330d4c6a696e07db9c4c14beca1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the nine-stack CDK estate now deploys (all nine stacks reach CREATE_COMPLETE, so the earlier managed-policy blocker 20261201T122944Z-cloudformation-docdb-dynamodb-ecs-elbv2-firehose-lambda-rds-6bf3cd.md no longer stops it), but the Database stack's RDS credentials secret is served without the connection details its target attachment must merge into it. Failing checks: cloudformation__docdb__dynamodb__ecs__elbv2__firehose__lambda__rds.cdk-nine-stack-estate-deploys-serves-and-destroys and cloudformation__docdb__dynamodb__ecs__elbv2__firehose__lambda__rds.cdk-nine-stack-estate-delivery-stream-echoes-buffering-hints (both fail on the same assertion in _assert_table_and_database).

AWS: recorded behavior only for the CloudFormation resource contract — the CDK DatabaseInstance credentials pattern (Credentials.fromGeneratedSecret) synthesises an AWS::SecretsManager::Secret plus an AWS::SecretsManager::SecretTargetAttachment with TargetType AWS::RDS::DBInstance (resource reference: https://docs.aws.amazon.com/AWSCloudFormation/latest/TemplateReference/aws-resource-secretsmanager-secrettargetattachment.html); there is no Smithy shape for it. When the attachment is created, Secrets Manager writes a new AWSCURRENT version of the referenced secret that merges the target's connection details into the JSON object already there, so GetSecretValue (Smithy: secretsmanager GetSecretValue -> SecretString, a JSON string) parses to the generated {username, password} PLUS engine, host and port (and dbInstanceIdentifier). The values are taken from the target instance as DescribeDBInstances reports it — engine = DBInstance.Engine ("mysql" for a MySQL instance), host = DBInstance.Endpoint.Address (Smithy: rds Endpoint.Address, "the DNS address of the DB instance"), port = DBInstance.Endpoint.Port as a JSON number (Smithy: rds Endpoint.Port, Integer, "the port that the database engine is listening on"), and username stays whatever the secret template set ("admin" here). Only the key names and that sourcing rule are the requirement; the particular address, port and instance id are per-run values.

Emulator: after `cdk deploy --all` leaves every stack CREATE_COMPLETE and the instance available, GetSecretValue on the Database stack's AWS::SecretsManager::Secret parses to connection fields {'engine': None, 'host': None, 'port': None, 'username': 'admin'} — the engine, host and port keys are absent entirely, while DescribeDBInstances for the same instance reports Engine, Endpoint.Address (equal to the stack's RdsEndpoint output) and Endpoint.Port. The attachment resource reports success while writing nothing into the secret.

Why: this secret is the only thing a client is given to reach the database — an application, an ECS task `secrets` entry or a Lambda reads one secret and expects both the credentials and where to connect. With engine/host/port missing, every consumer of the documented CDK/CloudFormation RDS-secret pattern fails to build a connection string even though the database is up, and nothing in the deploy signals the omission.

Fix: the AWS::SecretsManager::SecretTargetAttachment resource provider in the cloudformation service crate and the secretsmanager state write it must perform (put a new AWSCURRENT version of the referenced secret with the RDS target's engine/host/port/dbInstanceIdentifier merged into the existing JSON, and remove them again on delete). Related open issue, which describes the same provider gap but under the cloudformation__rds__secretsmanager service token and carries different replay keys (it does not cover these two checks): 20261113T072129Z-cloudformation-rds-secretsmanager-aws-secretsmanager-secrettargetattachment-is-inert.md.

Traces: cloudformation__docdb__dynamodb__ecs__elbv2__firehose__lambda__rds.cdk-nine-stack-estate-deploys-serves-and-destroys, cloudformation__docdb__dynamodb__ecs__elbv2__firehose__lambda__rds.cdk-nine-stack-estate-delivery-stream-echoes-buffering-hints.

## Evidence
Suite report, ### cloudformation__docdb__dynamodb__ecs__elbv2__firehose__lambda__rds — both failing checks, same detail verbatim:
  File "check_..._cdk_nine_stack_estate_deploys_serves_and_destroys.py", line 347, in _assert_table_and_database
  assert attached == {"engine": "mysql", "host": out["RdsEndpoint"], "port": instance["Endpoint"]["Port"], "username": "admin"}
  AssertionError: the attached secret's connection fields are {'engine': None, 'host': None, 'port': None, 'username': 'admin'}, expected the instance's

Expected: json.loads(GetSecretValue(SecretId=<the Database stack's secret>).SecretString) carries engine == the instance's Engine ("mysql" for this estate's MySQL instance), host == DescribeDBInstances(...).DBInstances[0].Endpoint.Address (the same value the stack publishes as its RdsEndpoint output), port == that instance's Endpoint.Port as a JSON number, alongside username == "admin" from the secret template.
Actual: only username is present; engine, host and port are missing from the SecretString object (read back as None). No error is raised anywhere — the stack and the attachment both report success.
The engine string, endpoint address, port number and instance identifier are per-run/per-environment values taken from the target instance; the requirement is the key set and that each value is sourced from the attachment's RDS target.

## Steps to Reproduce
1. Replay the behavioral suite and re-run the two checks in trace_ids (they require the `cdk` and `node` tools).
2. Or directly: CreateStack with an AWS::SecretsManager::Secret (GenerateSecretString SecretStringTemplate '{"username":"admin"}', GenerateStringKey "password"), an AWS::RDS::DBInstance (Engine mysql, db.t3.micro, AllocatedStorage 20) whose master credentials come from that secret, and an AWS::SecretsManager::SecretTargetAttachment with SecretId: !Ref the secret, TargetId: !Ref the instance, TargetType: AWS::RDS::DBInstance — i.e. what CDK's Credentials.fromGeneratedSecret synthesises.
3. Wait for CREATE_COMPLETE and for DescribeDBInstances to report DBInstanceStatus 'available'; note Engine, Endpoint.Address and Endpoint.Port.
4. GetSecretValue on that secret and parse SecretString: it holds only username and password — engine, host and port are absent, instead of carrying the instance's engine, endpoint address and port.
