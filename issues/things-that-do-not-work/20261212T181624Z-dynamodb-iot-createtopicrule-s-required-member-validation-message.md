Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__iot.topic-rule-dynamodbv2-action-without-role-arn-rejected
Issue-Key: dynamodb__iot.topic-rule-dynamodbv2-action-without-role-arn-rejected|run#13|AssertionError|assert got == ("InvalidRequestException", "1 validation error detected: Value null at "
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.iot#AWSIotService
Issue-Commit: 1a0dbc59c0319350db274e0bfd9b3ba4a111ca13

# dynamodb__iot: CreateTopicRule's required-member validation message omits the null value token — "Value at '<path>'" instead of AWS's "Value null at '<path>'"

> _Note: this issue was identified against the code base at commit `1a0dbc59c0319350db274e0bfd9b3ba4a111ca13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTopicRule

## Description
One net-new cause.

Cause 1 of 1: the message of the required-member validation refusal for a topic-rule action is missing the value token AWS puts after `Value`.

AWS: Smithy (services/service-com-amazonaws-iot-awsiotservice/smithy-model/com-amazonaws-iot-awsiotservice.json): CreateTopicRule takes `topicRulePayload` (TopicRulePayload, @httpPayload, @required) and models `InvalidRequestException` (HTTP 400, "The request is not valid."); `DynamoDBv2Action.roleArn` (AwsArn) and `DynamoDBv2Action.putItem` (PutItemInput) are both @required. When a request omits a required member, AWS answers 400 `InvalidRequestException` whose message is the standard AWS constraint-validation sentence:
`<N> validation error detected: Value null at '<member path>' failed to satisfy constraint: Member must not be null`
The fixed text is `<N> validation error detected: Value null at '` + path + `' failed to satisfy constraint: Member must not be null`; the variable parts are N (the number of violations found in that request) and the member path, which the framework builds from the request's own shape path with 1-based indexing of list members (here `topicRulePayload.actions.1.member.dynamoDBv2.roleArn` for the first element of `actions`). Recorded behavior for this check: code `InvalidRequestException`, message `1 validation error detected: Value null at 'topicRulePayload.actions.1.member.dynamoDBv2.roleArn' failed to satisfy constraint: Member must not be null`.

Emulator: the status (400) , the error code (`InvalidRequestException`), the violation count and the member path are all correct, but the literal value token `null` is dropped from the sentence. The emulator answers:
`('InvalidRequestException', "1 validation error detected: Value at 'topicRulePayload.actions.1.member.dynamoDBv2.roleArn' failed to satisfy constraint: Member must not be null")`
i.e. `Value at '…'` where AWS writes `Value null at '…'`. Everything else in the check (the refusal itself, the rule not being stored, and the later create with a usable role) matched.

Why: a client or test that matches the AWS constraint-validation sentence — the documented, stable wording shared by every AWS service's missing-required-member refusal — does not match the emulator's text, so error-message assertions, log scrapers and operator runbooks keyed on `Value null at '<path>'` silently fail to recognise a missing-member rejection even though the code and status are right. Because the shape is generic (it is emitted by the shared validation layer, not by this one operation), every required-member refusal across the service surface carries the same wrong wording.

Fix: the required-member (@required / "Member must not be null") branch of the centralized input-validation message builder that the request walk (deserialize → validate → handle) runs before `CreateTopicRule::handle` — it must render the offending value as `Value null at '<path>'` for an absent member, not `Value at '<path>'`. No change is needed in the IoT handler itself (services/service-com-amazonaws-iot-awsiotservice/src/ops/create_topic_rule.rs only handles SQL-parse, role-assumption, duplicate-name and ceiling refusals, all of which passed).

Traces: dynamodb__iot.topic-rule-dynamodbv2-action-without-role-arn-rejected — CreateTopicRule called with `actions: [{"dynamoDBv2": {"putItem": {"tableName": <table>}}}]` (no `roleArn`), botocore parameter validation disabled so the request reaches the emulator.

## Evidence
Check: dynamodb__iot.topic-rule-dynamodbv2-action-without-role-arn-rejected [mismatch]

Expected (real AWS, recorded):
  code    = InvalidRequestException (HTTP 400)
  message = "1 validation error detected: Value null at 'topicRulePayload.actions.1.member.dynamoDBv2.roleArn' failed to satisfy constraint: Member must not be null"

Actual (emulator):
  code    = InvalidRequestException (HTTP 400)
  message = "1 validation error detected: Value at 'topicRulePayload.actions.1.member.dynamoDBv2.roleArn' failed to satisfy constraint: Member must not be null"

Assertion from the replay:
  AssertionError: a dynamoDBv2 action without roleArn was answered ('InvalidRequestException', "1 validation error detected: Value at 'topicRulePayload.actions.1.member.dynamoDBv2.roleArn' failed to satisfy constraint: Member must not be null")

Diff: the token `null ` between `Value` and `at` is absent. Fixed text = `1 validation error detected: Value null at '` … `' failed to satisfy constraint: Member must not be null`; variable parts = the violation count and the member path taken from the request (`topicRulePayload.actions.<1-based index>.member.dynamoDBv2.roleArn`).

Model citation: Smithy DynamoDBv2Action.roleArn @required; CreateTopicRule errors include InvalidRequestException with httpError 400.

## Steps to Reproduce
1. Boot the emulator and create a DynamoDB table (PAY_PER_REQUEST, HASH key `device`).
2. With an iot client configured with botocore `parameter_validation=False` (so the invalid payload is sent on the wire), call:
   iot.create_topic_rule(ruleName="<rule>", topicRulePayload={"sql": "SELECT * FROM 'sim2real/<rule>'", "awsIotSqlVersion": "2016-03-23", "ruleDisabled": False, "actions": [{"dynamoDBv2": {"putItem": {"tableName": "<table>"}}}]})
3. Observe the ClientError: Code is `InvalidRequestException` (correct) but Message reads "1 validation error detected: Value at 'topicRulePayload.actions.1.member.dynamoDBv2.roleArn' failed to satisfy constraint: Member must not be null".
4. Real AWS answers "... Value null at 'topicRulePayload.actions.1.member.dynamoDBv2.roleArn' ...".
5. Re-replay dynamodb__iot.topic-rule-dynamodbv2-action-without-role-arn-rejected to confirm the fix.
