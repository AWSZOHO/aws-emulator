Issue-Source: fixer-investigation
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-microvms-list-tags-resource-length-edge
Issue-Step: task#1
Issue-Severity: LOW
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda-microvms|ListTags|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService

# ListTags of a `Resource` label outside TWO of its constraints is worded differently from the recorded refusal

> _Note: this was split out of
> `20261217T023028Z-lambda-microvms-validationexception-messages-for-image-and-version-identifiers-truncate.md`
> while fixing it. That issue's Cause 6 named this step and attributed the divergence to the
> truncated value echo its other nine causes were about; the echo at this step is NOT truncated
> (see Evidence), so what remains is a separate, unidentified difference in how the refusal is
> worded — and it is worded by a different crate than the one that issue was filed against._

## Operation
ListTags

## Description
Cause 1 of 1: a `Resource` path label longer than its modelled maximum that is also no resource
ARN earns TWO constraint clauses of one `400 ValidationException`, and the message the emulator
words for it still differs from the recorded one at `$.message` — while the status, the error
shape and the first 140 characters of the message (the envelope `2 validation errors detected:
Value '` plus the start of the echoed value) agree.

  AWS: `ListTags` is bound `GET /2017-03-31/tags/{Resource}` on the Lambda endpoint, and
  `Resource` targets `TaggableResource`, `@httpLabel @required @length {min: 1, max: 10000}`
  with an ARN `@pattern` (`smithy_query(query="operation", operation="ListTags")` on
  `services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json`
  and on the sibling `lambdamicrovms` model, which declares the same bound). A value past the
  bound that the pattern does not admit is recorded as `400` with a `2 validation errors
  detected: …` message reporting BOTH requirements for that one member.

  Emulator: also `400` with a `2 validation errors detected: …` message reporting both
  requirements, with the value echoed WHOLE, the member path `resource` and the pattern quoted
  without its anchors — and `$.message` still diverges somewhere past the first 140 characters,
  which is all the replay discloses of the recorded message.

  Which crate owns it: this step's label is a bare run of `x` characters, so it is no ARN. The
  MicroVMs crate claims the shared `/2017-03-31/tags/{Resource}` space only for a label that IS
  an ARN naming one of its own resource types
  (`services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/service.rs`,
  `claims_shared_path_space` / `OWN_TAGGING_RESOURCE_TYPES`), and the Lambda control-plane crate
  claims exactly the remaining case
  (`services/service-com-amazonaws-lambda-awsgirapiservice/src/service.rs`,
  `claims_shared_tagging_path`, which claims `SharedPathArn::NotShared | Unrecognised`). So the
  message this step reads is `service-com-amazonaws-lambda-awsgirapiservice`'s, which is why this
  is filed against that service.

  Candidates already eliminated (each tried against the recorded step, neither changed the
  verdict): stating that shape's EXPRESSION clause before its BOUND clause
  (`src/service/clause_order.rs`, the table of shapes whose expression is evaluated first), and
  quoting the alternation the sibling `lambdamicrovms` model publishes — the one carrying the
  `microvm-image` branch with unbounded id runs — instead of the overlay's
  (`src/service/published_patterns.rs`, `smithy-model/local-additions.json`). What remains
  unchecked is anything the replay withholds: the exact clause separator, the exact requirement
  sentences past the first 140 characters, and whether the recorded message reports the two
  requirements in the same pair at all.

  Fix: read the recorded message for this step in full, then word this service's two-clause
  refusal of `TaggableResource` to match it — the clause ORDER, the expression quoted and the
  requirement sentences are each already a seam of this crate
  (`src/service/clause_order.rs`, `src/service/published_patterns.rs`,
  `src/service.rs::stated_violations`), so no new mechanism should be needed. Pin it with a
  suite row beside `tests/all/tag_resource_arn_constraint.rs`, which covers the ONE-clause case
  of the same member today.

  Traces: lambda-microvms-list-tags-resource-length-edge#task#1 (the cluster also covers
  #task#2).

## Evidence
The emulator's own answer, driven through the router against this service with a `Resource` of
10001 `x` characters (the value itself replaced by `<VALUE>` here — it is one run's filler, not
part of the template):

```text
HTTP 400, x-amzn-errortype: ValidationException
{"__type":"ValidationException","message":"2 validation errors detected: Value '<VALUE>' at
'resource' failed to satisfy constraint: Member must have length less than or equal to 10000;
Value '<VALUE>' at 'resource' failed to satisfy constraint: Member must satisfy regular
expression pattern: arn:(aws[a-zA-Z-]*):lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-
\\d{1}:\\d{12}:(function:[a-zA-Z0-9-_]+(:(\\$LATEST|[a-zA-Z0-9-_]+))?|layer:([a-zA-Z0-9-_]+)|
code-signing-config:csc-[a-z0-9]{17}|event-source-mapping:[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-
[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}|(capacity-provider|network-connector):
[a-zA-Z0-9-_]{1,64})","Type":"User"}
```

Replay of the recorded step reports `differs at $.message` alone — the status and
`x-amzn-errortype` agree — and shows both messages opening identically with
`2 validation errors detected: Value 'xxxx…`, so the difference lies past the disclosed prefix.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (simparity-wire-aws-v1),
   fixture `lambda-microvms-list-tags-resource-length-edge`, step `task#1`.
2. Observe `400 ValidationException` with the two-clause message above, and the replay's
   `differs at $.message`.
3. The same request reaches this service directly: `GET /2017-03-31/tags/<10001 characters>`
   signed for the `lambda` signing name.
