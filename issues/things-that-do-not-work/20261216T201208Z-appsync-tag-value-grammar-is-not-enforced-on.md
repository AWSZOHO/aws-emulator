Issue-Source: trace-sweep-divergence
Issue-Trace: appsync-create-channel-namespace-tag-value-grammar
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appsync-create-channel-namespace-tag-value-grammar appsync-create-graphql-api-tag-value-range-characters
Issue-Shape-Id: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Key: appsync|CreateChannelNamespace|4xx->2xx|$.message
Issue-Key: appsync|CreateChannelNamespace|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: appsync|CreateChannelNamespace|4xx->2xx|status
Issue-Key: appsync|GetChannelNamespace|4xx->2xx|$.message
Issue-Key: appsync|GetChannelNamespace|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: appsync|GetChannelNamespace|4xx->2xx|status
Issue-Key: appsync|CreateGraphqlApi|4xx->2xx|$.message
Issue-Key: appsync|CreateGraphqlApi|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: appsync|CreateGraphqlApi|4xx->2xx|status
Issue-Key: appsync|ListGraphqlApis|2xx->2xx|$.graphqlApis[*]
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Commit: cb2cb644624ce3019c8f7e040d04c430faaf701d

# AppSync tag-value grammar is not enforced on create operations

> _Note: this issue was identified against the code base at commit `cb2cb644624ce3019c8f7e040d04c430faaf701d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChannelNamespace

## Description
The emulator accepts AppSync resource-creation requests whose `tags` map carries a tag VALUE outside the modeled grammar, so resources AWS refuses are created, become readable, and pollute list results. 4 causes.

Cause 1 of 4: CreateChannelNamespace accepts an out-of-grammar tag value (fixture appsync-create-channel-namespace-tag-value-grammar, step task#4).
AWS: Smithy: CreateChannelNamespace.tags targets TagMap, whose value shape TagValue is @length(min 0, max 256) @pattern "^[\\s\\w+-=\\.:/@]*$"; the operation models BadRequestException (client, httpError 400). A tag value containing any character outside that class (the recordings use values such as a semicolon or an angle bracket after an otherwise legal prefix) is refused with HTTP 400, x-amzn-errortype naming the modeled error shape, and the body message, which is entirely fixed text with no request-derived parts: "Tags can only contain letters, numbers, spaces, and the following special characters: _ . : / = + - @".
Emulator: returns HTTP 200 and creates the channel namespace; no `message` member and no x-amzn-errortype header are emitted.
Why: a client that relies on AWS rejecting illegal tag values gets a resource created with a tag AWS would never store, and never sees the 400 its error handling is written for; tag-grammar regression tests pass against the emulator and fail against AWS.
Fix: tag-map validation for the create path of the appsync crate — services/service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice/src/ops/create_channel_namespace.rs must apply the TagValue pattern/length check before mutating state and raise BadRequestException with the wording above.
Traces: appsync-create-channel-namespace-tag-value-grammar#task#4 (cluster also covers task#6).

Cause 2 of 4: GetChannelNamespace returns 200 for a namespace whose creation AWS refused (fixture appsync-create-channel-namespace-tag-value-grammar, step task#5).
AWS: Smithy: GetChannelNamespace models NotFoundException (client, httpError 404). Because the preceding create was refused, the namespace does not exist and the read is refused with HTTP 404, x-amzn-errortype naming the modeled error, and the message, which is fixed text with no variable part: "Channel namespace not found.".
Emulator: returns HTTP 200 with the channel namespace it should not have stored; no `message`, no x-amzn-errortype.
Why: the not-found branch of a client is never exercised, and the emulator reports a resource that does not exist on AWS, so cleanup/compare logic diverges.
Fix: follows from cause 1 (no state is written when the create is refused); GetChannelNamespace's handler in the same crate must keep raising NotFoundException with that wording for an absent namespace.
Traces: appsync-create-channel-namespace-tag-value-grammar#task#5 (cluster also covers task#7).

Cause 3 of 4: CreateGraphqlApi accepts an out-of-grammar tag value (fixture appsync-create-graphql-api-tag-value-range-characters, step task#1).
AWS: Smithy: CreateGraphqlApi.tags targets the same TagMap (TagValue @pattern "^[\\s\\w+-=\\.:/@]*$", @length 0..256); the operation models BadRequestException (400). Refusal is HTTP 400 with x-amzn-errortype set and the same fixed-text message "Tags can only contain letters, numbers, spaces, and the following special characters: _ . : / = + - @".
Emulator: returns HTTP 200 and creates the GraphQL API.
Why: same as cause 1, on the most used AppSync create operation — illegal tags are silently persisted.
Fix: tag-map validation in services/service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice/src/ops/create_graphql_api.rs, shared with the other taggable creates.
Traces: appsync-create-graphql-api-tag-value-range-characters#task#1 (cluster also covers task#2).

Cause 4 of 4: ListGraphqlApis reports the APIs whose creation AWS refused (fixture appsync-create-graphql-api-tag-value-range-characters, step task#5).
AWS: recorded behavior only — the listing contains exactly the one API whose tag values satisfy the TagValue grammar; the APIs created with illegal tag values are absent because their creates were refused.
Emulator: the listing contains the extra APIs (the replay shows graphqlApis[0] being a different API than expected and a graphqlApis[1] that should not exist at all). The specific names, apiIds, uris and dns values in the recording are per-run and are not the requirement; the requirement is that an API whose create was refused never appears in the list.
Why: a client enumerating its APIs sees resources that do not exist on AWS, so any list-then-act flow (delete-all, assert-count, pick-by-index) behaves differently.
Fix: consequence of cause 3 — no API is inserted into state when the create is refused; ListGraphqlApis' handler itself needs no change.
Traces: appsync-create-graphql-api-tag-value-range-characters#task#5.

No open issue covers tag-value grammar: the closest open issues are "AppSync tagging operations are not gated by identity-based IAM" (20261027T222245Z) which is about IAM authorization of Tag/UntagResource, and "AppSync control-plane error semantics" (20261029T174359Z) which is about inverted not-found/bad-request codes; neither validates tag values on create.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator:
- CreateChannelNamespace (appsync-create-channel-namespace-tag-value-grammar#task#4, 2 steps): expected status 400, got 200; $.message missing (expected 'Tags can only contain letters, numbers, spaces, and the following special characters: _ . : / = + - @'); $headers.x-amzn-errortype missing.
- GetChannelNamespace (…#task#5, 2 steps): expected status 404, got 200; $.message missing (expected 'Channel namespace not found.'); $headers.x-amzn-errortype missing.
- CreateGraphqlApi (appsync-create-graphql-api-tag-value-range-characters#task#1, 2 steps): expected status 400, got 200; $.message missing (same tag-grammar text); $headers.x-amzn-errortype missing.
- ListGraphqlApis (…#task#5): $.graphqlApis[0] unexpected_present (a different API than the single expected one) and $.graphqlApis[1] unexpected_present (expected None) — the APIs created from the refused requests.
Model: TagValue @length(0,256) @pattern ^[\s\w+-=\.:/@]*$; CreateChannelNamespace/CreateGraphqlApi both model BadRequestException (400); GetChannelNamespace models NotFoundException (404).

## Steps to Reproduce
1. Boot the emulator and replay fixture appsync-create-channel-namespace-tag-value-grammar: at step task#4 call CreateChannelNamespace with a tags value containing a character outside ^[\s\w+-=\.:/@]*$ (e.g. 'team;a') and observe 200 instead of 400 BadRequestException with message 'Tags can only contain letters, numbers, spaces, and the following special characters: _ . : / = + - @'.
2. In the same fixture, step task#5 calls GetChannelNamespace for that name and gets 200 instead of 404 'Channel namespace not found.'.
3. Replay fixture appsync-create-graphql-api-tag-value-range-characters: step task#1 CreateGraphqlApi with an illegal tag value returns 200 instead of 400.
4. Step task#5 of that fixture calls ListGraphqlApis and the wrongly created APIs are present in graphqlApis.
