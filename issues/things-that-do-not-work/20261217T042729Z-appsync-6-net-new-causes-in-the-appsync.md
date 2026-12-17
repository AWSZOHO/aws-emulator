Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync.js-extensions-subscription-calls-outside-their-handler-leave-the-answer-intact appsync.js-util-transform-to-opensearch-query-dsl-in-graphql-response appsync.js-util-math-random-within-range-stays-inside-its-bounds appsync.js-early-return-without-value-on-non-null-field-rejected appsync.js-pipeline-function-util-unauthorized-halts-later-functions-rejected appsync.js-util-http-null-response-header-value-rejected
Issue-Shape-Id: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Key: appsync.js-extensions-subscription-calls-outside-their-handler-leave-the-answer-intact|run#17|AssertionError|assert answers["watch"] == {"data": {"watch": {"id": "t-watch"}}}, (
Issue-Key: appsync.js-util-transform-to-opensearch-query-dsl-in-graphql-response|_dsl#13|AssertionError|assert not body.get("errors"), f"{field} raised errors: {body['errors']!r}"
Issue-Key: appsync.js-util-math-random-within-range-stays-inside-its-bounds|run#17|AssertionError|assert "errors" not in body, f"the query answered errors: {body.get('errors')!r}"
Issue-Key: appsync.js-early-return-without-value-on-non-null-field-rejected|run#19|AssertionError|assert len(errors) == 1, f"expected one GraphQL error, got {errors!r}"
Issue-Key: appsync.js-pipeline-function-util-unauthorized-halts-later-functions-rejected|run#24|AssertionError|assert by_alias.get(("denied",)) == [
Issue-Key: appsync.js-util-http-null-response-header-value-rejected|run#20|AssertionError|assert "x-sim2real-absent" not in answer.headers, (
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Commit: a002c20ab9e7f9ca380a32e0484493f0b42f3be8

# appsync: 6 net-new causes in the APPSYNC_JS runtime — util.transform members missing, randomWithinRange refuses a one-value range, a null non-null field raises no GraphQL error, util.unauthorized names the wrong type, and a null util.http header is sent empty

> _Note: this issue was identified against the code base at commit `a002c20ab9e7f9ca380a32e0484493f0b42f3be8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GraphQL

## Description
Six independent divergences in the emulator's APPSYNC_JS resolver runtime, all observed over the GraphQL endpoint. Each cause is numbered; a fixer must close all six.

Cause 1 of 6: util.transform.toSubscriptionFilter is not implemented.
AWS: recorded behavior only (reference: AppSync JS built-in utilities). util.transform.toSubscriptionFilter exists in every APPSYNC_JS handler; calling it from a query handler (outside a subscription handler) leaves the answer intact, so the query resolves normally: data {"watch": {"id": <value>}} with no errors.
Emulator: the call throws, and the field answers data {"watch": null} with a GraphQL error errorType "TypeError", message "util.transform.toSubscriptionFilter is not a function".
Why: any resolver that references the helper fails outright instead of resolving.
Fix: the APPSYNC_JS runtime's util.transform namespace.
Traces: appsync.js-extensions-subscription-calls-outside-their-handler-leave-the-answer-intact

Cause 2 of 6: util.transform.toElasticsearchQueryDSL / toOpenSearchQueryDSL are not implemented.
AWS: recorded behavior only. These helpers turn a filter object into an OpenSearch query DSL document and are callable from a JS resolver; the field answers the DSL with no errors.
Emulator: the field answers null with a GraphQL error errorType "TypeError", message "util.transform.toElasticsearchQueryDSL is not a function".
Why: a resolver building an OpenSearch query through the documented helper cannot run at all.
Fix: the APPSYNC_JS runtime's util.transform namespace.
Traces: appsync.js-util-transform-to-opensearch-query-dsl-in-graphql-response

Cause 3 of 6: util.math.randomWithinRange refuses a one-value range.
AWS: recorded behavior only (reference: math helpers in util.math). randomWithinRange(n, n) returns n; randomWithinRange(floor, ceiling) returns integers inside [floor, ceiling].
Emulator: a draw whose start equals its end is refused with a GraphQL error errorType "Code" whose message complains that the range's end must be above its start (recorded wording names the two equal bounds), so the whole query answers errors instead of data.
Why: a resolver drawing from a degenerate range — a normal case when the bounds come from variables — fails the field.
Fix: the APPSYNC_JS runtime's util.math.randomWithinRange bounds check.
Traces: appsync.js-util-math-random-within-range-stays-inside-its-bounds

Cause 4 of 6: runtime.earlyReturn() with no value on a non-null field raises no GraphQL error.
AWS: a field typed non-null (String!) whose handler calls runtime.earlyReturn() with no value answers data: null and exactly one GraphQL error with no errorType and the message "Cannot return null for non-nullable type: '<type>' within parent '<parent>' (/<path>)" — fixed text with the field's type, its parent type and its path taken from the request — at path ["<field>"]. A nullable field answers null with no error.
Emulator: the non-null field produces no errors at all (the errors list is empty).
Why: GraphQL non-null propagation is silently skipped, so a client sees a null in a position the schema forbids and no error explaining it.
Fix: the GraphQL response assembly for non-nullable fields (null propagation + error entry).
Traces: appsync.js-early-return-without-value-on-non-null-field-rejected

Cause 5 of 6: util.unauthorized()'s message names the field's return type instead of its parent type.
AWS: a pipeline function calling util.unauthorized in its request handler denies the field with one error, errorType "Unauthorized" and the message "Not Authorized to access <field> on type <parentType>" — fixed text with the field name and the PARENT type (here Query) from the request — and no later pipeline function runs.
Emulator: the message names the field's return type instead: "Not Authorized to access vault on type String" where the parent type is Query.
Why: a client (or log consumer) reading which type was denied is told the field's scalar type, which identifies nothing.
Fix: the util.unauthorized error construction in the APPSYNC_JS runtime (the parent type it formats).
Traces: appsync.js-pipeline-function-util-unauthorized-halts-later-functions-rejected

Cause 6 of 6: a null response-header value from util.http is sent as an empty header.
AWS: a response handler setting a response header to null omits that header from the HTTP answer entirely.
Emulator: the header is present with an empty-string value.
Why: a client that tests for the header's presence sees it set, inverting the branch the resolver intended.
Fix: the HTTP response serialization of resolver-set headers.
Traces: appsync.js-util-http-null-response-header-value-rejected

## Evidence
appsync.js-extensions-subscription-calls-outside-their-handler-leave-the-answer-intact: got {'data': {'watch': None}, 'errors': [{'path': ['watch'], 'message': 'util.transform.toSubscriptionFilter is not a function', 'errorType': 'TypeError', ...}]}, expected {'data': {'watch': {'id': 't-watch'}}}.
appsync.js-util-transform-to-opensearch-query-dsl-in-graphql-response: "combined raised errors: [{'path': ['combined'], 'message': 'util.transform.toElasticsearchQueryDSL is not a function', 'errorType': 'TypeError', ...}]".
appsync.js-util-math-random-within-range-stays-inside-its-bounds: "the query answered errors: [{'path': ['draw'], 'message': 'code.js:15:10: A random value is drawn within a range whose end is above its start by a width a number can hold, and this one runs 4 to 4.', 'errorType': 'Code', ...}]"; AWS returns the ceiling for randomWithinRange(ceiling, ceiling).
appsync.js-early-return-without-value-on-non-null-field-rejected: "expected one GraphQL error, got []"; expected (None, "Cannot return null for non-nullable type: 'String' within parent 'Query' (/strict)", ['strict']).
appsync.js-pipeline-function-util-unauthorized-halts-later-functions-rejected: got ('Unauthorized', 'Not Authorized to access vault on type String'), expected ('Unauthorized', 'Not Authorized to access vault on type Query').
appsync.js-util-http-null-response-header-value-rejected: "the null-valued header was sent as ''" — AWS omits the header.

## Steps to Reproduce
1. CreateGraphqlApi (API_KEY), StartSchemaCreation, CreateDataSource type=NONE, CreateApiKey.
2. CreateResolver with runtime {APPSYNC_JS, 1.0.0} and code calling util.transform.toSubscriptionFilter(...) from a query handler; POST the query -> TypeError 'is not a function'.
3. Same with util.transform.toElasticsearchQueryDSL / toOpenSearchQueryDSL -> TypeError.
4. Resolver calling util.math.randomWithinRange(n, n) -> errorType 'Code' instead of n.
5. Field typed String! whose handler calls runtime.earlyReturn() with no argument; POST '{ strict }' -> data null and zero errors instead of one 'Cannot return null for non-nullable type' error.
6. PIPELINE resolver whose first function calls util.unauthorized() -> message names the field's return type, not Query.
7. Resolver setting a response header to null -> the header arrives as ''.
