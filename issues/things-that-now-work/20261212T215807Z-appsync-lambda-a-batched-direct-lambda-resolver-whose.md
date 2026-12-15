Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__lambda.direct-lambda-batch-answer-shorter-than-batch-rejected
Issue-Key: appsync__lambda.direct-lambda-batch-answer-shorter-than-batch-rejected|run#34|AssertionError|assert got == [(("rows", n, "tag"), "Lambda:IllegalArgument", message) for n in (0, 1, 2)], (
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: e2af9309322ddfeb53bf9b2fd9e33055ef01efff

# appsync__lambda: a batched direct-Lambda resolver whose function answers a short list fails the fields with an emulator-authored message instead of AWS's "Response from Lambda for Batch invocation must match in size and order..." text

> _Note: this issue was identified against the code base at commit `e2af9309322ddfeb53bf9b2fd9e33055ef01efff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
One net-new cause (Cause 1 of 1), surviving after the batch errorType was corrected.

Cause 1 of 1: the batch size/order mismatch error carries the wrong message text.
AWS: when a field is resolved through a batched direct-Lambda resolver (a resolver on an AWS_LAMBDA data source with maxBatchSize set), AppSync sends the sibling fields to the function as ONE list payload and requires the answer to be a list of exactly the same length and order. If the function answers a list shorter (or longer) than the batch, EVERY batched field in the selection is failed: data for each field is null and the response's errors list carries one entry per field with errorType "Lambda:IllegalArgument" and the message "Response from Lambda for Batch invocation must match in size and order the given input batch. Expected list of size <n> but got a list of size <m> instead." The fixed text of that message is everything except <n> and <m>; <n> is the number of items AppSync sent in the batch (derived from the request's selection set / maxBatchSize) and <m> is the length of the list the function returned. The HTTP status stays 200 and each error's path is the field's GraphQL path. Smithy: recorded behavior only — this is an AppSync data-plane (GraphQL endpoint) error, not a modelled control-plane error shape; the wording is the one AppSync's Lambda-resolver batching documents and the one the recording shows (reference: https://docs.aws.amazon.com/appsync/latest/devguide/tutorial-lambda-resolvers.html).
Emulator: the status (200), the null field values, the per-field paths and the errorType ("Lambda:IllegalArgument") now match, but each error's message is the emulator's own sentence: "The data source's function answered a batched invocation with something other than a list of 3." — it neither states the required size/order contract nor reports the two sizes separately (it names only the expected size, and only inside its own prose), and the trailing count is the one value taken from state while the whole sentence is fixed emulator text.
Why: a client or operator diagnosing a batched Lambda resolver matches on this message to tell a size/order violation from any other Lambda:IllegalArgument, and needs the actual returned size (<m>) to see HOW the answer was wrong; the emulator's sentence contains neither, so string-matching tooling and log analysis built against AWS fail here, and the returned length is simply unavailable.
Fix: the message produced by the batched Lambda invocation path's size/order check in the AppSync data-plane Lambda data-source resolver (the batch-response validation that already emits errorType Lambda:IllegalArgument), not the errorType or status, which are correct.
Traces: appsync__lambda.direct-lambda-batch-answer-shorter-than-batch-rejected.

Relation to already-open work: the open issue 20261127T155934Z-appsync-lambda-8-net-new-causes-event-invocations.md (Cause 3) describes the batching contract and quotes this same expected message, but it does not own this check's current failure (its recorded replay key for this check is a KeyError on the missing 'errorType' member, which no longer reproduces — the errorType is now served correctly and only the message text diverges). This issue is filed for that surviving message divergence.

## Evidence
Check appsync__lambda.direct-lambda-batch-answer-shorter-than-batch-rejected, replayed against the emulator:

Expected (AWS), for a 3-item batch answered with 2 results — one error per field:
  path ('rows', <i>, 'tag'), errorType 'Lambda:IllegalArgument',
  message 'Response from Lambda for Batch invocation must match in size and order the given input batch. Expected list of size 3 but got a list of size 2 instead.'
  (fixed text: everything but the two sizes; variable: expected size 3 = the batch AppSync sent, actual size 2 = the length of the function's answer)

Actual (emulator):
  [(('rows', 0, 'tag'), 'Lambda:IllegalArgument', "The data source's function answered a batched invocation with something other than a list of 3."),
   (('rows', 1, 'tag'), 'Lambda:IllegalArgument', "The data source's function answered a batched invocation with something other than a list of 3."),
   (('rows', 2, 'tag'), 'Lambda:IllegalArgument', "The data source's function answered a batched invocation with something other than a list of 3.")]

AssertionError: a short batch answer should fail each of the three tags; errors were [...] — raised at the message comparison only; the HTTP status (200), the null tag values ([{code: cutN, tag: None}]) and the errorType all matched.

## Steps to Reproduce
1. Create a Lambda function whose handler answers a batched invocation with one result fewer than the input list when the batch's items carry a marker (e.g. pop() the last answer), plus an IAM role AppSync may assume with lambda:InvokeFunction on that function.
2. Create an API_KEY GraphQL API with SDL `type Row { code: ID! tag: String } type Query { rows(kind: String!): [Row] }`, a NONE data source + APPSYNC_JS resolver on Query.rows that returns three Row stubs, and an AWS_LAMBDA data source pointing at the function.
3. Create a direct-Lambda resolver (no code/runtime) on Row.tag against that data source with maxBatchSize=10.
4. POST `query R($k: String!) { rows(kind: $k) { code tag } }` to the api's GRAPHQL uri with the api key, using a kind that makes the function answer only 2 of the 3 items.
5. Observe HTTP 200, all three tags null, and three errors with errorType 'Lambda:IllegalArgument'; compare each message against AWS's "Response from Lambda for Batch invocation must match in size and order the given input batch. Expected list of size 3 but got a list of size 2 instead."
Replay: appsync__lambda.direct-lambda-batch-answer-shorter-than-batch-rejected
