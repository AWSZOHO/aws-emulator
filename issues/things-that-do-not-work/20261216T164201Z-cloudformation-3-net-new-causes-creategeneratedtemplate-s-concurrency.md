Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation.concurrent-generated-template-limit cloudformation.generated-template-concurrency-limit-rejected cloudformation.create-stack-tags-over-fifty-rejected cloudformation.cdk-restapi-added-method-forces-a-new-deployment-that-serves
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation.concurrent-generated-template-limit|run#17|AssertionError|assert message.startswith(
Issue-Key: cloudformation.generated-template-concurrency-limit-rejected|run#13|AssertionError|assert message.startswith(
Issue-Key: cloudformation.create-stack-tags-over-fifty-rejected|run#8|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation.cdk-restapi-added-method-forces-a-new-deployment-that-serves|run#40|AssertionError|assert answer_b == (403, b'{"message":"Missing Authentication Token"}'), (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: de4ea70896ebb545f703251bcb214c8f5c376fe3

# cloudformation: 3 net-new causes — CreateGeneratedTemplate's concurrency refusal is emulator-authored, a 50-tag CreateStack rolls back, and execute-api's 403 body carries a trailing newline

> _Note: this issue was identified against the code base at commit `de4ea70896ebb545f703251bcb214c8f5c376fe3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGeneratedTemplate

## Description
Three independent root causes on the CloudFormation surface, found by behavioral replay. They are numbered below and each carries its own failing check ids; all three must be closed before this issue is submitted.

Cause 1 of 3: CreateGeneratedTemplate's concurrency-quota refusal carries an emulator-authored message.
AWS: Smithy cloudformation CreateGeneratedTemplate models ConcurrentResourcesLimitExceededException (errorKind client, httpError 429, awsQueryError code ConcurrentResourcesLimitExceeded). When concurrent CreateGeneratedTemplate calls exceed the account's in-flight generated-template quota, CloudFormation refuses with that code and HTTP 429, and the message is "Rate exceeded. Concurrent template generation limit exceeded. (Service: <service>; Status Code: <status>; Request ID: <request id>; Proxy: null)" — the fixed text is the sentence "Rate exceeded. Concurrent template generation limit exceeded." followed by the standard " (Service: ... ; Proxy: null)" suffix; the service name, status code and request id inside that suffix are per-request values.
Emulator: the error code (ConcurrentResourcesLimitExceeded) and the status (429) are right — both are asserted before the message and both passed — but the message is a different sentence entirely: "No more than 5 generated templates can be in an InProgress or Pending status at one time". It neither starts with AWS's fixed sentence nor ends with "; Proxy: null)", and it discloses the emulator's own quota number in prose AWS never sends.
Why: a client that matches the service's refusal sentence (to tell a transient concurrency refusal apart from a hard limit, to decide whether to back off and retry, or to surface the service's own wording to an operator) does not recognise the refusal; log scrapers and retry predicates keyed on "Rate exceeded." see nothing to match.
Fix: the quota-refusal branch of the CreateGeneratedTemplate handler in the cloudformation crate — emit AWS's fixed sentence plus the standard Service/Status Code/Request ID/Proxy suffix instead of an emulator-authored quota sentence.
Traces: cloudformation.concurrent-generated-template-limit, cloudformation.generated-template-concurrency-limit-rejected (both assert the same prefix/suffix pair and both fail on the same substituted sentence).

Cause 2 of 3: a CreateStack carrying exactly the maximum 50 stack tags rolls back instead of reaching CREATE_COMPLETE.
AWS: Smithy CreateStack input member Tags is @length min 0 max 50, so 50 tags is at the limit and is accepted (only 51 is refused, with ValidationError "Tags must have length less than or equal to 50"). A stack whose single resource is an AWS::SSM::Parameter (Type String, Value a literal string) created with 50 stack tags reaches CREATE_COMPLETE, and DescribeStacks then reports all 50 tags on the stack.
Emulator: the identical CreateStack settles ROLLBACK_COMPLETE — the positive control of the tag-limit check never reaches CREATE_COMPLETE, so the at-the-limit case is refused somewhere during provisioning rather than accepted. Hypothesis: the 50 declared stack tags plus the aws:cloudformation:* system tags CloudFormation adds are propagated onto the provisioned resource and trip a per-resource 50-tag ceiling there, failing the resource and rolling the stack back.
Why: a template at the documented stack-tag maximum — a perfectly legal, commonly generated shape (tagging policies routinely push stacks to the ceiling) — cannot be deployed at all, and the caller gets a rollback instead of a stack, with no ValidationError to explain it. Anything that reads the stack's tags back afterwards finds no stack.
Fix: the stack-tag handling in the CreateStack provisioning path of the cloudformation crate — the 50-tag ceiling applies to the declared stack tags only, and system tags added on top of them must not push a resource's tag write past a per-resource limit.
Traces: cloudformation.create-stack-tags-over-fifty-rejected.

Cause 3 of 3: the execute-api "Missing Authentication Token" 403 body is served with a trailing newline.
AWS: recorded behavior only (the execute-api data plane is not in the Smithy control-plane model). A request to a path a REST API does not declare answers HTTP 403 with the JSON body exactly {"message":"Missing Authentication Token"} — that whole body is fixed text, with no trailing newline or other trailing whitespace.
Emulator: the status is right (403) and the JSON is right, but the body bytes are {"message":"Missing Authentication Token"}\n — one extra trailing newline byte.
Why: a client comparing the body bytes (an exact-match assertion, a checksum, a Content-Length/Content-MD5 check, or a cached-response comparison) sees a different response than AWS sends for the same condition, even though the parsed JSON matches; anything byte-exact about API Gateway's canned 403 breaks.
Fix: the JSON error serializer of the execute-api front door (the path that renders API Gateway's canned 403/404 bodies) — emit the document with no trailing newline.
Traces: cloudformation.cdk-restapi-added-method-forces-a-new-deployment-that-serves.

Relation to open issues: none of the three is covered. 20261029T171940Z-cloudformation-generated-template-reads-omit-modelled-members-and.md is about generated-template READ shapes, not this refusal wording; the open cloudformation issues the suite marks as owning other checks (e.g. 20261203T064047Z-cloudformation-2-net-new-causes-estimatetemplatecost-returns-a.md, which owns concurrent-resources-limit-exceeded) do not carry any of these three replay keys.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator (1863/3227 checks passed). None of the four checks below is marked ALREADY FILED or OWNED in the report.

Cause 1 — [mismatch] cloudformation.concurrent-generated-template-limit: "AssertionError: unexpected limit message 'No more than 5 generated templates can be in an InProgress or Pending status at one time'" raised by `assert message.startswith("Rate exceeded. Concurrent template generation limit exceeded. (Service: ") and message.endswith("; Proxy: null)")`. The preceding assertions `code == "ConcurrentResourcesLimitExceeded"` and `status == 429` both passed, so only the message diverges.
Cause 1 — [mismatch] cloudformation.generated-template-concurrency-limit-rejected: "AssertionError: unexpected failure message 'No more than 5 generated templates can be in an InProgress or Pending status at one time'" from the identical prefix/suffix assertion after `code == "ConcurrentResourcesLimitExceeded"` passed.
Smithy (services/service-com-amazonaws-cloudformation-cloudformation/smithy-model): CreateGeneratedTemplate errors = AlreadyExistsException(400), ConcurrentResourcesLimitExceededException(429, awsQueryError ConcurrentResourcesLimitExceeded), LimitExceededException(400).

Cause 2 — [mismatch] cloudformation.create-stack-tags-over-fifty-rejected: "AssertionError: the positive control (50 tags, at the limit) did not reach CREATE_COMPLETE: 'ROLLBACK_COMPLETE'". The call under test is create_stack(StackName=<name>, TemplateBody=<{Resources:{Param:{Type:AWS::SSM::Parameter,Properties:{Type:String,Value:...}}}}>, Tags=[{Key:k0..k49, Value:v}]) — 50 tags. Smithy CreateStack input Tags: @length {min 0, max 50}.

Cause 3 — [mismatch] cloudformation.cdk-restapi-added-method-forces-a-new-deployment-that-serves: "AssertionError: GET <api-endpoint>/prod/b returned (403, b'{\"message\":\"Missing Authentication Token\"}\n') before /b was declared, expected API Gateway's 403 Missing Authentication Token for an undefined path on a REST API"; the assertion is `answer_b == (403, b'{"message":"Missing Authentication Token"}')`. Host, port and api id in that line are per-run values; the divergence is the single trailing \n byte.

## Steps to Reproduce
Cause 1: create a scratch S3 bucket, then fire N concurrent CreateGeneratedTemplate calls (distinct GeneratedTemplateName, same account/region) until the in-flight generated-template quota is exceeded. Expect, on the rejected calls, error code ConcurrentResourcesLimitExceeded, HTTP 429, and a message beginning "Rate exceeded. Concurrent template generation limit exceeded. (Service: " and ending "; Proxy: null)" (emulator: "No more than 5 generated templates can be in an InProgress or Pending status at one time"). Then DescribeGeneratedTemplate on a rejected name -> GeneratedTemplateNotFound/404.

Cause 2: CreateStack(StackName=<unique>, TemplateBody={"AWSTemplateFormatVersion":"2010-09-09","Resources":{"Param":{"Type":"AWS::SSM::Parameter","Properties":{"Type":"String","Value":"sim2real"}}}}, Tags=[50 distinct {Key,Value} pairs]); poll DescribeStacks until terminal. Expect CREATE_COMPLETE and DescribeStacks Stacks[0].Tags of length 50 (emulator: ROLLBACK_COMPLETE). The 51-tag twin must still be refused with ValidationError "Tags must have length less than or equal to 50".

Cause 3: deploy a REST API with a single declared method/path (e.g. GET /a) and a stage, then GET <execute-api endpoint>/<stage>/b for an undeclared path b. Expect status 403 and body bytes exactly b'{"message":"Missing Authentication Token"}' (emulator: the same bytes plus a trailing newline).
