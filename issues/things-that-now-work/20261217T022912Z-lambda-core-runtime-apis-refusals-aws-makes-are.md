Issue-Source: trace-sweep-divergence
Issue-Trace: get-runtime-identifier-length-and-pattern-edges
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: get-runtime-identifier-length-and-pattern-edges lambdacore-runtime-create-list-delete-lifecycle lambda-core-create-runtime-name-and-description-edges lambda-core-create-runtime-release-lifecycle-rejections lambda-core-list-runtimes-invalid-pagination
Issue-Shape-Id: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Key: lambda-core|GetRuntime|4xx->4xx|$.message
Issue-Key: lambda-core|GetRuntime|4xx->4xx|$.Message
Issue-Key: lambda-core|CreateRuntime|4xx->4xx|$.message
Issue-Key: lambda-core|CreateRuntime|4xx->2xx|$.message
Issue-Key: lambda-core|CreateRuntime|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda-core|CreateRuntime|4xx->2xx|status
Issue-Key: lambda-core|ListRuntimes|4xx->2xx|$.message
Issue-Key: lambda-core|ListRuntimes|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda-core|ListRuntimes|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Trace-Services: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Commit: 4b0bee0e311f30513a8a7fcd88f7e784d2be9ed0

# lambda-core runtime APIs: refusals AWS makes are missing, misworded or misordered

> _Note: this issue was identified against the code base at commit `4b0bee0e311f30513a8a7fcd88f7e784d2be9ed0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRuntime

## Description
Five net-new wire divergences on the lambda-core RUNTIME family (CreateRuntime, GetRuntime, ListRuntimes). They share one fault: the refusal AWS makes for a malformed or unusable request is either not made at all (the emulator answers 2xx and writes state) or is made with a message/decision that is not AWS's. Each cause below is its own cluster and must be closed separately; the open issue 20261023T022015Z-lambda-core-admits-requests-aws-refuses-and-misclassifies.md covers only the NETWORK CONNECTOR operations and carries none of these replay keys.

Cause 1 of 5 — GetRuntime renders a multi-violation identifier refusal with the wrong message.
AWS: Smithy (com.amazonaws.lambdacore) GetRuntime.RuntimeName -> RuntimeIdentifier is @required with @length(min:2,max:2048) and @pattern ^(arn:(aws[a-zA-Z-]*):lambda:...:runtime/)?[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9]$; the operation models InvalidParameterValueException (httpError 400, members Type/message). A value that breaks BOTH constraints is refused with ONE aggregated message. Its fixed text is "<N> validation errors detected: ", then one clause per violation joined by "; ", each of the form "Value '<value>' at '<member>' failed to satisfy constraint: " followed by "Member must satisfy regular expression pattern: <pattern>" or "Member must have length less than or equal to <max>"; the variable parts are the rejected value taken from the request, the member name, and the pattern/bound taken from the model. The recording reports the PATTERN violation first and the length violation second.
Emulator: answers 400 (status matches) but with a different $.message for the same input — the only diverging key is $.message. The identical constraint pair on CreateRuntime.Name (cause 3) shows the emulator emitting the two clauses in the reverse order, which is the same composition defect reached through the other operation.
Why: a client or test that matches on the documented constraint message (or reads the first clause to decide which field to fix) sees text AWS never emits and mis-diagnoses which constraint failed.
Fix: the shared boundary-validation message composition in the server runtime — the order in which a member's violations are emitted and the clause text itself — not the GetRuntime handler, which is never reached.
Traces: get-runtime-identifier-length-and-pattern-edges#task#1.

Cause 2 of 5 — the runtime not-found message is the emulator's sentence, not AWS's.
AWS: GetRuntime models ResourceNotFoundException (httpError 404) with members Type and Message. For a syntactically valid identifier that names no runtime, the recorded service sets $.Message to the fixed text 'Runtime does not exist' — the whole message is fixed text, it carries NO variable part and in particular does not echo the identifier or an ARN built from it.
Emulator: answers 404 with $.Message 'Runtime not found: <ARN built from the request>' (e.g. 'Runtime not found: arn:aws:lambda:us-west-2:000000000000:runtime/<name>'), composed in state::runtime::not_found (services/service-com-amazonaws-lambdacore-lambdacoreapiservice/src/state/runtime.rs:230-237) and used by the GetRuntime handler (src/ops/get_runtime.rs:187-195).
Why: the status is right but the body is not: assertions on the documented message fail, and the emulator leaks a constructed ARN for a resource that does not exist, which AWS deliberately does not do.
Fix: the runtime not-found payload builder in state (state::runtime::not_found) must emit AWS's fixed sentence for the runtime resource.
Traces: get-runtime-identifier-length-and-pattern-edges#task#4, #task#6, #task#7, and lambdacore-runtime-create-list-delete-lifecycle#task#7 (one cluster, 4 steps).

Cause 3 of 5 — CreateRuntime orders the two Name validation clauses backwards.
AWS: CreateRuntime.Name -> RuntimeName is @required, @length(min:2,max:128), @pattern ^[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9]$; InvalidParameterValueException (400). For a name that is both too long and pattern-invalid the recorded message is '2 validation errors detected: ' followed by the PATTERN clause ('Member must satisfy regular expression pattern: <pattern>') and then the LENGTH clause ('Member must have length less than or equal to 128'), each prefixed by "Value '<name>' at 'name' failed to satisfy constraint: ".
Emulator: emits exactly the same two clauses with the same fixed text but in the opposite order — length clause first, pattern clause second (status 400 matches; only $.message diverges).
Why: the message is a single string, so a client matching the documented refusal (or showing the user the first reported constraint) gets a string AWS never produces and is pointed at the wrong constraint.
Fix: same component as cause 1 — the validator's violation ordering, which must report the pattern violation ahead of the length violation for one member.
Traces: lambda-core-create-runtime-name-and-description-edges#task#1 (cluster also covers lambda-core-create-runtime-release-lifecycle-rejections#task#1 and #task#2).

Cause 4 of 5 — CreateRuntime accepts a DeprecationDate that is not a real calendar date and creates the runtime.
AWS: RuntimeReleaseLifecycle.DeprecationDate -> RuntimeLifecycleDate is @length(10) @pattern ^\d{4}-\d{2}-\d{2}$ and documented as 'the date (UTC) on which the runtime or alias becomes deprecated'. The pattern admits digit strings that are not real dates, so the service performs a calendar check of its own and refuses with HTTP 400 / InvalidParameterValueException (x-amzn-errortype: InvalidParameterValueException) and the message "Invalid DeprecationDate '<value>'. It must be a real calendar date in yyyy-mm-dd form." — fixed text apart from <value>, which is the rejected date from the request (recorded case: a 30 February).
Emulator: answers 202 (CreateRuntime's success code) with no $.message and no x-amzn-errortype at all, and persists the runtime. state::runtime::unusable_lifecycle (src/state/runtime.rs:332-349) only string-compares the date against today, so a pattern-shaped impossible date passes every check (src/ops/create_runtime.rs:183-189).
Why: the caller believes a deprecation was scheduled for a date that does not exist; every later lifecycle computation over that runtime is based on a date no clock will ever reach, and negative tests of date validation pass against a service that validates nothing.
Fix: calendar-date validation of RuntimeLifecycleDate values in CreateRuntime's lifecycle validation (state::runtime::unusable_lifecycle), raising InvalidParameterValueException before any state is written.
Traces: lambda-core-create-runtime-name-and-description-edges#task#5 (cluster also covers lambda-core-create-runtime-release-lifecycle-rejections#task#3).

Cause 5 of 5 — ListRuntimes accepts a pagination token it never issued.
AWS: ListRuntimes is @paginated with NextToken bound to the 'nextToken' query parameter and models InvalidParameterValueException (httpError 400). A token the service did not issue is refused with HTTP 400, an x-amzn-errortype error header and the fixed message 'Invalid pagination token' (no variable part).
Emulator: answers HTTP 200 with a page of runtimes and no error body. The handler treats NextToken as a plain start-at-name cursor and skips names that sort before it (src/ops/list_runtimes.rs:160-179), so any opaque or corrupted string is silently accepted as a cursor.
Why: a client that corrupts a token, reuses a token from a different listing, or hand-builds one is told the request succeeded and silently gets a page from the wrong position — pagination loops can repeat or skip entries with no error to detect.
Fix: ListRuntimes' NextToken validation — tokens must be recognised as service-issued (and refused with InvalidParameterValueException otherwise) before the store is paged.
Traces: lambda-core-list-runtimes-invalid-pagination#task#1.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout (score 87.8%, 15 of 123 steps mismatched, 0 blocked, 0 errored).

Cause 1 — get-runtime-identifier-length-and-pattern-edges#task#1, GetRuntime: expected_status 400, actual_status 400; $.message value_mismatch — expected "2 validation errors detected: Value '<2048+ char value>' at ... failed to satisfy constraint: ...", emulator message differs. divergence_key service=lambda-core|GetRuntime|status=400->400|keys=$.message.

Cause 2 — get-runtime-identifier-length-and-pattern-edges#task#4 (cluster of 4: #task#4, #task#6, #task#7, lambdacore-runtime-create-list-delete-lifecycle#task#7), GetRuntime: expected_status 404, actual_status 404; $.Message value_mismatch — expected 'Runtime does not exist', got 'Runtime not found: arn:aws:lambda:us-west-2:000000000000:runtime/<name>'.

Cause 3 — lambda-core-create-runtime-name-and-description-edges#task#1 (cluster of 3, also lambda-core-create-runtime-release-lifecycle-rejections#task#1 and #task#2), CreateRuntime: expected_status 400, actual_status 400; $.message value_mismatch — expected "2 validation errors detected: Value '<name>' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9]; Value '<name>' at 'name' failed to satisfy constraint: Member must have length less than or equal to 128", got the same two clauses with length first and pattern second.

Cause 4 — lambda-core-create-runtime-name-and-description-edges#task#5 (cluster of 2, also lambda-core-create-runtime-release-lifecycle-rejections#task#3), CreateRuntime: status expected 400, got 202; $.message missing (expected "Invalid DeprecationDate '2030-02-30'. It must be a real calendar date in yyyy-mm-dd form.", got None); $headers.x-amzn-errortype missing (expected an error type header, got None).

Cause 5 — lambda-core-list-runtimes-invalid-pagination#task#1, ListRuntimes: status expected 400, got 200; $.message missing (expected 'Invalid pagination token', got None); $headers.x-amzn-errortype missing (got None).

## Steps to Reproduce
1. git_clone, then replay_wire_corpus() on trace set simparity-wire-aws-v1.
2. Cause 1: GET /2026-10-01/runtimes/<identifier longer than 2048 chars and not matching the RuntimeIdentifier pattern> (fixture get-runtime-identifier-length-and-pattern-edges, step task#1) — 400 is returned but $.message is not AWS's aggregated two-violation text.
3. Cause 2: GET /2026-10-01/runtimes/<valid but unknown runtime name or ARN> (same fixture, step task#4) — observe 404 with 'Runtime not found: <arn>' instead of 'Runtime does not exist'.
4. Cause 3: POST /2026-10-01/runtimes with Name that is >128 chars AND ends in a character outside [a-z0-9] (fixture lambda-core-create-runtime-name-and-description-edges, step task#1) — observe the two validation clauses in length-then-pattern order.
5. Cause 4: POST /2026-10-01/runtimes with ReleaseLifecycle.DeprecationDate '2030-02-30' (same fixture, step task#5) — observe 202 and a persisted runtime instead of 400 "Invalid DeprecationDate '2030-02-30'. It must be a real calendar date in yyyy-mm-dd form."
6. Cause 5: GET /2026-10-01/runtimes?nextToken=<token the service never issued> (fixture lambda-core-list-runtimes-invalid-pagination, step task#1) — observe 200 with a page instead of 400 'Invalid pagination token'.
