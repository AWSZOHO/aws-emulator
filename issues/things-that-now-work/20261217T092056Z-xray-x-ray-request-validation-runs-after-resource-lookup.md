Issue-Source: trace-sweep-divergence
Issue-Trace: get-retrieved-traces-graph-retrieval-token-length-edge
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: get-retrieved-traces-graph-retrieval-token-length-edge list-retrieved-traces-retrieval-token-length-edge tag-resource-arn-minimum-length xray-batch-get-traces-upper-case-trace-id-refuses-the-call xray-delete-resource-policy-name-non-ascii-letter xray-insight-impact-graph-next-token-length-edge
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray|GetRetrievedTracesGraph|4xx->4xx|$.Message
Issue-Key: xray|ListRetrievedTraces|4xx->4xx|$.Message
Issue-Key: xray|TagResource|4xx->4xx|$.Message
Issue-Key: xray|TagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: xray|TagResource|4xx->4xx|status
Issue-Key: xray|BatchGetTraces|4xx->2xx|$.Message
Issue-Key: xray|BatchGetTraces|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: xray|BatchGetTraces|4xx->2xx|status
Issue-Key: xray|DeleteResourcePolicy|4xx->4xx|$.message
Issue-Key: xray|GetInsightImpactGraph|4xx->4xx|$.Message
Issue-Related: 20261215T082000Z-xray-x-ray-resource-policy-revision-errors-and-returned.md
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: 481f74e9e41a566ebd3e26ecd6ed3c0f880fd010

# X-Ray request validation runs after resource lookup and refusal messages diverge from AWS

> _Note: this issue was identified against the code base at commit `481f74e9e41a566ebd3e26ecd6ed3c0f880fd010`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRetrievedTracesGraph

## Description
Six causes sharing one fault: the emulator validates request input after (or instead of) looking the resource up, so a malformed input is answered with a not-found/lookup message — or accepted outright — rather than with AWS's refusal.

Cause 1 of 6: GetRetrievedTracesGraph's invalid-retrieval-token message is truncated.
AWS: Smithy: GetRetrievedTracesGraph.RetrievalToken @length 0..1020, required; modeled 400 is InvalidRequestException. The recorded 400 carries $.Message = fixed text "Invalid execution id " + the RetrievalToken taken verbatim from the request + " passed: Invalid Execution Id".
Emulator: returns 400 with $.Message = "Invalid execution id <token>" and no " passed: Invalid Execution Id" tail, and the echoed token does not match the request's token character for character.
Why: a client that matches on the refusal text (or extracts the rejected token from it) cannot recognize the error.
Fix: the GetRetrievedTracesGraph handler's retrieval-token validation message.
Traces: get-retrieved-traces-graph-retrieval-token-length-edge#task#1.

Cause 2 of 6: ListRetrievedTraces has the same truncated message.
AWS: Smithy: ListRetrievedTraces.RetrievalToken @length 0..1020, required; same recorded 400 $.Message "Invalid execution id <RetrievalToken> passed: Invalid Execution Id".
Emulator: same divergence — the " passed: Invalid Execution Id" tail is missing and the echoed token differs from the request's.
Why: same as cause 1, on the list path.
Fix: the ListRetrievedTraces handler's retrieval-token validation message.
Traces: list-retrieved-traces-retrieval-token-length-edge#task#1.

Cause 3 of 6: TagResource answers a malformed ARN with 404 ResourceNotFoundException.
AWS: Smithy: TagResource.ResourceARN targets AmazonResourceName @length 1..1011, required; errors include InvalidRequestException (400) and ResourceNotFoundException (404). For a ResourceARN that is not ARN-shaped at all, AWS refuses with HTTP 400 and $.Message = "Invalid ARN format" (entirely fixed text, no variable parts) — the format check precedes any resource lookup.
Emulator: returns HTTP 404 with x-amzn-errortype 'ResourceNotFoundException' and $.Message = "Resource <arn> not found".
Why: a client distinguishing a client-side malformed-ARN bug (400, retry never helps, fix the input) from a genuinely absent resource (404) gets the wrong classification and the wrong error code.
Fix: the TagResource handler — validate ResourceARN format before resource lookup. (Related but not covering: open issue 20261217T040416Z-xray-8-net-new-causes-tag-validation-refusals.md covers tag-validation refusal wording, not the ARN-format/lookup ordering.)
Traces: tag-resource-arn-minimum-length#task#1.

Cause 4 of 6: BatchGetTraces accepts an upper-case trace id that AWS refuses.
AWS: Smithy: BatchGetTraces.TraceIds is required; modeled 400 is InvalidRequestException. AWS refuses a trace id that is not lower-case hexadecimal with HTTP 400, an x-amzn-errortype error code, and $.Message = fixed text "Invalid trace id " + the offending id taken from the request's TraceIds + ": incorrect id format".
Emulator: returns HTTP 200 with no Message and no x-amzn-errortype at all — the malformed id is accepted and silently yields an empty/benign result.
Why: a client with a trace-id formatting bug gets a success it must interpret as "trace not found" and never learns its ids are malformed; code paths that depend on the refusal are untestable.
Fix: BatchGetTraces input validation of TraceIds (trace-id format check before lookup).
Traces: xray-batch-get-traces-upper-case-trace-id-refuses-the-call#task#1 (3 steps in cluster).

Cause 5 of 6: DeleteResourcePolicy reports a policy-name pattern violation as a missing policy.
AWS: Smithy: DeleteResourcePolicy.PolicyName @length 1..128 and @pattern ^[\\w+=,.@-]+$. For a PolicyName containing a character outside that pattern (e.g. a non-ASCII letter) AWS returns HTTP 400 whose body member $.message (lower-case, the protocol validation member) is fixed text "1 validation error detected: Value '" + the PolicyName from the request + "' at 'policyName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w+=,.@-]+".
Emulator: returns HTTP 400 with x-amzn-errortype 'InvalidRequestException' and the body member $.Message = "Policy with name <name> does not exist" — it looked the policy up instead of validating the name.
Why: a client cannot tell a name that can never be valid from a policy that simply is not there, and the response uses a different body member ($.Message vs $.message) from the one AWS uses for validation errors.
Fix: DeleteResourcePolicy input validation — enforce the PolicyName pattern before the policy lookup. (Related but not covering: open issues 20261215T082000Z-xray-x-ray-resource-policy-revision-errors-and-returned.md and 20261215T090320Z-xray-x-ray-resource-policy-refusals-lockout-check-misses.md concern revision conflicts and lockout wording, not name-pattern validation ordering.)
Traces: xray-delete-resource-policy-name-non-ascii-letter#task#1.

Cause 6 of 6: GetInsightImpactGraph reports an unsupported NextToken as a missing insight.
AWS: Smithy: GetInsightImpactGraph.NextToken targets Token @length 1..2000; modeled 400 is InvalidRequestException. When NextToken is supplied, AWS refuses with HTTP 400 and $.Message = "Parameter NextToken is currently not supported" (entirely fixed text, no variable parts) — the parameter is rejected before the insight is resolved.
Emulator: returns HTTP 400 with $.Message = "Insight not found".
Why: a client paginating the impact graph is told its insight does not exist rather than that pagination is unsupported, so it retries the lookup instead of dropping the token.
Fix: the GetInsightImpactGraph handler — reject NextToken before resolving InsightId.
Traces: xray-insight-impact-graph-next-token-length-edge#task#1.

## Evidence
Cause 1: status 400 both sides; $.Message expected 'Invalid execution id <RetrievalToken> passed: Invalid Execution Id', got 'Invalid execution id <token>' with no ' passed: Invalid Execution Id' tail (get-retrieved-traces-graph-retrieval-token-length-edge#task#1).
Cause 2: identical divergence on ListRetrievedTraces (list-retrieved-traces-retrieval-token-length-edge#task#1).
Cause 3: status expected 400, got 404; $.Message expected 'Invalid ARN format', got 'Resource g not found'; x-amzn-errortype got 'ResourceNotFoundException' where a 400 error code was expected (tag-resource-arn-minimum-length#task#1).
Cause 4: status expected 400, got 200; $.Message expected 'Invalid trace id <TraceId>: incorrect id format', got None; x-amzn-errortype expected present, got None (xray-batch-get-traces-upper-case-trace-id-refuses-the-call#task#1, 3 steps).
Cause 5: $.message expected "1 validation error detected: Value '<PolicyName>' at 'policyName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w+=,.@-]+", got $.Message 'Policy with name <PolicyName> does not exist' with x-amzn-errortype 'InvalidRequestException' (xray-delete-resource-policy-name-non-ascii-letter#task#1).
Cause 6: status 400 both sides; $.Message expected 'Parameter NextToken is currently not supported', got 'Insight not found' (xray-insight-impact-graph-next-token-length-edge#task#1).

## Steps to Reproduce
1. POST /GetRetrievedTracesGraph with an invalid RetrievalToken at the 1020-char bound and compare $.Message (fixture get-retrieved-traces-graph-retrieval-token-length-edge, task#1); repeat on POST /ListRetrievedTraces (fixture list-retrieved-traces-retrieval-token-length-edge, task#1).
2. POST /TagResource with a 1-character ResourceARN -> expect 400 'Invalid ARN format', emulator answers 404 ResourceNotFoundException (fixture tag-resource-arn-minimum-length, task#1).
3. POST /Traces (BatchGetTraces) with an upper-case hexadecimal trace id -> expect 400 'Invalid trace id <id>: incorrect id format', emulator answers 200 (fixture xray-batch-get-traces-upper-case-trace-id-refuses-the-call, task#1).
4. POST /DeleteResourcePolicy with a PolicyName containing a non-ASCII letter -> expect the $.message pattern-validation sentence (fixture xray-delete-resource-policy-name-non-ascii-letter, task#1).
5. POST /InsightImpactGraph with a NextToken -> expect 400 'Parameter NextToken is currently not supported' (fixture xray-insight-impact-graph-next-token-length-edge, task#1).
