Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__opensearch.resolver-non-json-content-type-put-rejected appsync__opensearch.resolver-non-json-content-type-rejected appsync__opensearch.resolver-non-object-body-put-rejected appsync__opensearch.resolver-non-string-header-value-put-rejected appsync__opensearch.resolver-query-string-non-text-value-rejected appsync__opensearch.response-handler-params-are-not-validated-as-a-request
Issue-Key: appsync__opensearch.resolver-non-json-content-type-put-rejected|_store_until_created#33|Timeout|time.sleep(min(30, 2 * 2**attempt))
Issue-Key: appsync__opensearch.resolver-non-json-content-type-rejected|run#5|Timeout|time.sleep(min(2 ** attempt, 20))
Issue-Key: appsync__opensearch.resolver-non-object-body-put-rejected|_store_until_created#33|Timeout|time.sleep(min(30, 2 * 2**attempt))
Issue-Key: appsync__opensearch.resolver-non-string-header-value-put-rejected|_store_until_created#33|Timeout|time.sleep(min(30, 2 * 2**attempt))
Issue-Key: appsync__opensearch.resolver-query-string-non-text-value-rejected|run#5|Timeout|time.sleep(min(2 ** attempt, 20))
Issue-Key: appsync__opensearch.response-handler-params-are-not-validated-as-a-request|run#5|Timeout|time.sleep(min(2 ** attempt, 20))
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: a002c20ab9e7f9ca380a32e0484493f0b42f3be8

# appsync__opensearch: an OpenSearch domain created for an AppSync data source never becomes usable, so every AppSync→OpenSearch resolver check stalls

> _Note: this issue was identified against the code base at commit `a002c20ab9e7f9ca380a32e0484493f0b42f3be8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
Cause 1 of 1: a domain an AppSync OPENSEARCH_SERVICE data source is built on never reaches a usable state.
AWS: recorded behavior only. CreateDomain is followed by DescribeDomain reporting Processing=false with an Endpoint present, after which the AppSync resolver bound to that endpoint can be exercised (and its refusals — non-JSON content type, non-object body, non-string header value, non-text query-string value, and the response handler's params not being re-validated as a request — observed).
Emulator: all six appsync__opensearch checks are cut off at the suite's 60 s budget inside the domain-readiness poll (DescribeDomain never reports a ready domain with an endpoint), so not one of the resolver behaviors is ever reached. The common element across all six is the domain provisioning step, which is why they are one cause.
Why: a client cannot use an OpenSearch-backed AppSync data source at all — the domain its data source needs never becomes usable, and every downstream behavior is unreachable.
Fix: the OpenSearch domain state machine behind CreateDomain/DescribeDomain (Processing and Endpoint), which must settle instead of staying in progress.
Traces: the six appsync__opensearch checks listed in trace_ids, each reported as 'Check timed out after 60.0s'.

## Evidence
All six failing appsync__opensearch checks report exactly 'Error: Check timed out after 60.0s'; their sources show the stall point is the poll that waits for DescribeDomain to report Processing=false with an Endpoint ('domain never became ready: Processing=…, endpoint present=…' / 'domain never became ready in <n>s'). No resolver assertion in any of the six is ever evaluated, and no other appsync__opensearch check passed (0/6).

## Steps to Reproduce
1. CreateDomain (OpenSearch) as the AppSync check does.
2. Poll DescribeDomain for Processing=false with an Endpoint -> it never settles within the 60 s the suite allows the check.
3. Consequently CreateDataSource type=OPENSEARCH_SERVICE pointing at that endpoint and the resolver refusals it should produce are never exercised.
