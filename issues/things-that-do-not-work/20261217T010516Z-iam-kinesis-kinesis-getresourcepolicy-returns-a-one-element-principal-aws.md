Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__kinesis.stream-and-consumer-resource-policies-grant-a-role-with-no-identity-policy
Issue-Key: iam__kinesis.stream-and-consumer-resource-policies-grant-a-role-with-no-identity-policy|run#27|AssertionError|assert got_stream == _collapsed(stream_doc), f"the stream's policy read back as {got_stream!r}"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# Kinesis GetResourcePolicy returns a one-element Principal.AWS as a list instead of the bare ARN

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResourcePolicy

## Description
Cause 1 of 1: a stream/consumer resource policy is not normalised the way Kinesis stores it.
AWS: when a resource policy is put with a `Principal.AWS` array holding exactly one ARN, Kinesis stores and returns that member as the bare ARN string, not as a single-element array. GetResourcePolicy's `Policy` therefore reads back as `"Principal": {"AWS": "<role-arn>"}` for a document that was submitted as `"Principal": {"AWS": ["<role-arn>"]}`; the rest of the document round-trips unchanged. Smithy (kinesis): GetResourcePolicy models `Policy` as a required string with no structure constraints, so the collapsing rule is recorded behavior only.
Emulator: the document is echoed verbatim — `'Principal': {'AWS': ['arn:aws:iam::<account>:role/<role>']}` stays a one-element list.
Why: a client that reads the policy back to compare it with what it intends to set (idempotent policy management, drift detection, CloudFormation/CDK custom resources) sees a difference that is not there, and rewrites the policy on every reconcile.
Fix: the policy normalisation in the kinesis PutResourcePolicy/GetResourcePolicy handlers (or the stored representation they share).
Traces: iam__kinesis.stream-and-consumer-resource-policies-grant-a-role-with-no-identity-policy.

## Evidence
Expected (AWS): the stored document with each one-element `Principal.AWS` list written as its only ARN, e.g. `"Principal": {"AWS": "arn:aws:iam::<account>:role/<role>"}`.
Actual (emulator): `AssertionError: the stream's policy read back as {'Version': '2012-10-17', 'Statement': [{'Sid': 'ReaderDescribesStream', 'Effect': 'Allow', 'Principal': {'AWS': ['arn:aws:iam::000000000000:role/<role>']}, 'Action': ['kinesis:DescribeStreamSummary', 'kinesis:ListShards'], 'Resource': 'arn:aws:kinesis:us-west-2:000000000000:stream/<stream>'}]}`. The account id, role and stream names are this run's values; the defect is the list vs bare-string rendering of a single principal.

## Steps to Reproduce
1. Create a Kinesis stream and a registered consumer.
2. Call PutResourcePolicy on each with a statement whose `Principal.AWS` is a one-element array containing a role ARN.
3. Call GetResourcePolicy and parse the returned Policy.
4. Observe `Principal.AWS` still a one-element array instead of the bare ARN.
