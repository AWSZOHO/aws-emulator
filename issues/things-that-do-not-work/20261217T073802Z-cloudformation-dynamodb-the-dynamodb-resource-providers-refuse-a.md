Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__dynamodb.deploy-global-table-stream-arn-set-in-template-rejected cloudformation__dynamodb.deploy-table-string-booleans-coerced-and-non-boolean-string-rejected
Issue-Key: cloudformation__dynamodb.deploy-global-table-stream-arn-set-in-template-rejected|run#20|AssertionError|assert got == _REFUSED, f"handler reason {got!r}, expected {_REFUSED!r}"
Issue-Key: cloudformation__dynamodb.deploy-table-string-booleans-coerced-and-non-boolean-string-rejected|run#15|AssertionError|assert got == _CREATED, f"table {name!r} reads {got!r}, expected {_CREATED!r}"
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9

# cloudformation__dynamodb: the DynamoDB resource providers refuse a read-only property with an emulator sentence and ignore a string-encoded boolean (2 causes)

> _Note: this issue was identified against the code base at commit `9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
THIS BUNDLE CONTAINS 2 CAUSES. Each cause below must be closed before this issue is submitted; the failing check ids for each cause are named with it.

Cause 1 of 2: a template setting a read-only property on AWS::DynamoDB::GlobalTable is refused with an emulator-authored "not applied" sentence instead of CloudFormation's read-only-property failure.
Failing check ids: cloudformation__dynamodb.deploy-global-table-stream-arn-set-in-template-rejected.
AWS: recorded behavior only (the resource provider's handler contract, not a Smithy model): Arn, StreamArn and TableId are read-only properties of AWS::DynamoDB::GlobalTable, so a create whose template sets StreamArn fails the resource with HandlerErrorCode InvalidRequest and the reason "Read-only properties were passed in the create request. Arn, StreamArn, and TableId cannot be passed into the create request." — the sentence and its property list are fixed text.
Emulator: the resource fails with the same HandlerErrorCode InvalidRequest but the reason "this emulator does not apply the StreamArn property of AWS::DynamoDB::GlobalTable", an emulator-authored sentence that describes the emulator rather than the template defect.
Why: the author of the template is told the emulator has a gap rather than that their template sets a read-only property, so the actual fix (remove the property) is not discoverable; CI that matches CloudFormation's reason does not match.
Fix: the AWS::DynamoDB::GlobalTable resource provider's create handler — classify read-only properties and emit CloudFormation's reason.
Traces: the check id above.

Cause 2 of 2: a string-encoded boolean property is not coerced, so the resource settles with the property off.
Failing check ids: cloudformation__dynamodb.deploy-table-string-booleans-coerced-and-non-boolean-string-rejected.
AWS: recorded behavior only: CloudFormation coerces the JSON/YAML string forms of a boolean property ("true"/"false") to the boolean, so a template whose AWS::DynamoDB::Table carries the string "true" for its point-in-time-recovery flag reaches CREATE_COMPLETE with DescribeTable reporting PointInTimeRecoveryStatus ENABLED (and a string that is not a boolean at all is refused).
Emulator: the stack reaches CREATE_COMPLETE but the table reads PointInTimeRecoveryStatus 'DISABLED' — the string "true" was dropped rather than coerced; DeletionProtectionEnabled and SSE in the same template did take effect.
Why: the stack reports success while the table silently lacks the protection the template asked for — point-in-time recovery is off on a table its author believes is backed up. A silently-ignored property is worse than a refused template.
Fix: boolean property coercion in the AWS::DynamoDB::Table resource provider's property deserialization (and the refusal of a non-boolean string).
Traces: the check id above. Related open issue: 20261106T020303Z-cloudformation-3-net-new-root-causes-the-aws.md reports the provider refusing PointInTimeRecoverySpecification outright and does not carry this check id.

## Evidence
Behavioral suite replay, service cloudformation__dynamodb: 25/32 (78%), 7 failed (five of them already filed/owned).

Cause 1 — AssertionError: handler reason ('this emulator does not apply the StreamArn property of AWS::DynamoDB::GlobalTable', 'InvalidRequest'), expected ('Read-only properties were passed in the create request. Arn, StreamArn, and TableId cannot be passed into the create request.', 'InvalidRequest').
Cause 2 — AssertionError: table reads {'TableStatus': 'ACTIVE', 'DeletionProtectionEnabled': True, 'SSEStatus': 'ENABLED', 'SSEType': 'KMS', 'PointInTimeRecoveryStatus': 'DISABLED'}, expected the same with 'PointInTimeRecoveryStatus': 'ENABLED' (the table name in the message is a per-run generated value).

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Cause 1: CreateStack with a template whose AWS::DynamoDB::GlobalTable sets StreamArn, and read the resource's failure reason and HandlerErrorCode.
3. Cause 2: CreateStack with a template whose AWS::DynamoDB::Table sets its boolean properties (deletion protection, SSE, point-in-time recovery) as the strings "true"; after CREATE_COMPLETE call DescribeTable and DescribeContinuousBackups.
4. Observe PointInTimeRecoveryStatus DISABLED; expected ENABLED.
5. Or replay the check ids in trace_ids.
