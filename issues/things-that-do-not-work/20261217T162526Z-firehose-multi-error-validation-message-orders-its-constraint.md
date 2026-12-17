Issue-Source: trace-sweep-divergence
Issue-Trace: firehose-create-snowflake-secret-role-arn-length-bound
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: firehose-create-snowflake-secret-role-arn-length-bound firehose-kfi-traj-kinesis-source-mistakes
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: firehose|CreateDeliveryStream|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804
Issue-Commit: 6a8bfbb8d200291824c0c03783058e1266cf9fb8

# firehose multi-error validation message orders its constraint clauses wrongly

> _Note: this issue was identified against the code base at commit `6a8bfbb8d200291824c0c03783058e1266cf9fb8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
Cause 1 of 1: when a single CreateDeliveryStream request violates more than one modelled member constraint, Firehose aggregates the violations into one 400 ValidationException whose message concatenates one clause per violation. The emulator produces the right status, the right error code, the right number of clauses and the right clause text, but emits the clauses in a different order than AWS does, so the message as a whole does not match.

AWS: Smithy (firehose-2015-08-04): SnowflakeDestinationConfiguration.RoleARN and SecretsManagerConfiguration.RoleARN target RoleARN with @length min 1 max 512 and @pattern arn:.*:iam::\d{12}:role/[a-zA-Z_0-9+=,.@\-_/]+; SnowflakeDestinationConfiguration.AccountUrl targets SnowflakeAccountUrl with @length min 24 max 2048 and @pattern .+?\.snowflakecomputing\.com. The model states the constraints but states nothing about the order violations are reported in, so for the ordering this is recorded behavior only. The recorded response is HTTP 400 with __type ValidationException and message "2 validation errors detected: Value at 'snowflakeDestinationConfiguration.secretsManagerConfiguration.roleARN' failed to satisfy constraint: Member must have length less than or equal to 512; Value at 'snowflakeDestinationConfiguration.accountUrl' failed to satisfy constraint: Member must satisfy regular expression pattern: .+?\.snowflakecomputing\.com" — i.e. the length violation on the nested secretsManagerConfiguration.roleARN precedes the pattern violation on the enclosing structure's accountUrl. Hypothesis: AWS does not walk the input in model-member declaration order; it reports length violations ahead of pattern violations (consistent with AccountUrl being declared before SecretsManagerConfiguration in the model yet reported second).

Message anatomy. Fixed text: the "<n> validation error(s) detected: " prefix, the "; " clause separator, the per-clause skeleton "Value at '<path>' failed to satisfy constraint: ", and the constraint sentences "Member must have length less than or equal to <max>" and "Member must satisfy regular expression pattern: <pattern>". Variable parts, taken from the request and the model: <n> (the number of violations), <path> (the lowerCamel member path of the offending member within the request), <max> (the member's @length max) and <pattern> (the member's @pattern, rendered without its ^ and $ anchors). None of the concrete values in the recording are part of the requirement — only the clause skeletons and the order in which the clauses appear.

Emulator: answers 400 with the same two clauses in the opposite order — "2 validation errors detected: Value at 'snowflakeDestinationConfiguration.accountUrl' failed to satisfy constraint: Member must satisfy regular expression pattern: .+?\.snowflakecomputing\.com; Value at 'snowflakeDestinationConfiguration.secretsManagerConfiguration.roleARN' failed to satisfy constraint: Member must have length less than or equal to 512". The replay reports the step as a $.message value_mismatch; status (400) and __type agree.

Why: a client that asserts on, logs or diffs the refusal message — which is the only machine-readable statement of which members were rejected, since Firehose's ValidationException carries no FieldList — sees a message that differs byte-for-byte from AWS's for the same request. Regression suites, support tooling and golden-file comparisons that pin the refusal text break, and anyone parsing the clause list positionally attributes the length failure to the wrong member.

Fix: belongs in the firehose crate's request-validation layer — specifically the aggregator that collects constraint violations for an operation input and renders the "<n> validation errors detected: ..." message. It currently appends violations in input-traversal/model-declaration order; it must order them the way the recordings establish (length clauses before pattern clauses) before joining them with "; ". Neither the per-clause wording nor the status/error code needs changing.

Traces: firehose-create-snowflake-secret-role-arn-length-bound#task#2 (representative) and firehose-kfi-traj-kinesis-source-mistakes#task#10, both clustered under service=firehose|CreateDeliveryStream|status=400->400|keys=$.message.

Related but not covering this: the open issues 20261216T210510Z-firehose-createdeliverystream-and-updatedestination-accept-destination-configurations-aws.md (validations that are missing entirely) and 20261217T024104Z-firehose-updatedestination-and-untagdeliverystream-validation-accepts-refused-values.md (UpdateDestination/UntagDeliveryStream refusal wording) concern other operations and other defects; neither carries this replay key and neither addresses clause ordering on CreateDeliveryStream.

## Evidence
Fixture firehose-create-snowflake-secret-role-arn-length-bound, step task#2, operation CreateDeliveryStream.

Expected (recorded AWS): HTTP 400, body message =
  "2 validation errors detected: Value at 'snowflakeDestinationConfiguration.secretsManagerConfiguration.roleARN' failed to satisfy constraint: Member must have length less than or equal to 512; Value at 'snowflakeDestinationConfiguration.accountUrl' failed to satisfy constraint: Member must satisfy regular expression pattern: .+?\.snowflakecomputing\.com"

Actual (emulator): HTTP 400, body message =
  "2 validation errors detected: Value at 'snowflakeDestinationConfiguration.accountUrl' failed to satisfy constraint: Member must satisfy regular expression pattern: .+?\.snowflakecomputing\.com; Value at 'snowflakeDestinationConfiguration.secretsManagerConfiguration.roleARN' failed to satisfy constraint: Member must have length less than or equal to 512"

Replay verdict: mismatch, $.message value_mismatch; expected_status 400 == actual_status 400; cluster key service=firehose|CreateDeliveryStream|status=400->400|keys=$.message; affected_count 2 (also firehose-kfi-traj-kinesis-source-mistakes#task#10).

Model grounding: smithy_query shape=SnowflakeDestinationConfiguration,SecretsManagerConfiguration on com-amazonaws-firehose-firehose-20150804.json — AccountUrl (@length 24..2048, @pattern ^.+?\.snowflakecomputing\.com$) is declared BEFORE SecretsManagerConfiguration, whose RoleARN targets RoleARN (@length 1..512, @pattern ^arn:.*:iam::\d{12}:role/[a-zA-Z_0-9+=,.@\-_/]+$). AWS nevertheless reports the nested roleARN length clause first, so declaration order is not the rule the emulator should be using.

## Steps to Reproduce
1. Replay fixture firehose-create-snowflake-secret-role-arn-length-bound against the emulator and stop at step task#2.
2. That step issues Firehose CreateDeliveryStream with a SnowflakeDestinationConfiguration whose SecretsManagerConfiguration.RoleARN exceeds the 512-character @length max AND whose AccountUrl does not match the ...snowflakecomputing.com @pattern, so exactly two modelled constraints are violated in one request.
3. Compare the 400 response body's `message` against the recorded one: both carry __type ValidationException, the "2 validation errors detected: " prefix and the same two clauses, but the emulator emits the accountUrl pattern clause first and the secretsManagerConfiguration.roleARN length clause second, while AWS emits them the other way round.
4. The same inversion reproduces at firehose-kfi-traj-kinesis-source-mistakes#task#10.
