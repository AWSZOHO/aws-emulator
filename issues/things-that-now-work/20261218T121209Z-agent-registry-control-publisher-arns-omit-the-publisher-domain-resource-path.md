Issue-Source: trace-sweep-divergence
Issue-Trace: agent-registry-control-publisher-domain-lifecycle
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: agent-registry-control-publisher-domain-lifecycle agent-registry-control-publisher-association-listing
Issue-Shape-Id: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Key: agent-registry-control|CreatePublisher|2xx->2xx|$.createdAt
Issue-Key: agent-registry-control|CreatePublisher|2xx->2xx|$.domainChallenge.recordValue
Issue-Key: agent-registry-control|CreatePublisher|2xx->2xx|$.publisherArn
Issue-Key: agent-registry-control|CreatePublisher|2xx->2xx|$.updatedAt
Issue-Key: agent-registry-control|ListPublishers|2xx->2xx|$.items[*]
Issue-Key: agent-registry-control|GetPublisher|2xx->4xx|$.createdAt
Issue-Key: agent-registry-control|GetPublisher|2xx->4xx|$.domainChallenge
Issue-Key: agent-registry-control|GetPublisher|2xx->4xx|$.identifierType
Issue-Key: agent-registry-control|GetPublisher|2xx->4xx|$.publisherArn
Issue-Key: agent-registry-control|GetPublisher|2xx->4xx|$.status
Issue-Key: agent-registry-control|GetPublisher|2xx->4xx|$.tags
Issue-Key: agent-registry-control|GetPublisher|2xx->4xx|$.updatedAt
Issue-Key: agent-registry-control|GetPublisher|2xx->4xx|$.value
Issue-Key: agent-registry-control|GetPublisher|2xx->4xx|status
Issue-Key: agent-registry-control|ListTagsForResource|2xx->4xx|$.tags
Issue-Key: agent-registry-control|ListTagsForResource|2xx->4xx|status
Issue-Key: agent-registry-control|TagResource|2xx->4xx|$
Issue-Key: agent-registry-control|TagResource|2xx->4xx|status
Issue-Key: agent-registry-control|UntagResource|2xx->4xx|$
Issue-Key: agent-registry-control|UntagResource|2xx->4xx|status
Issue-Key: agent-registry-control|DeletePublisher|2xx->4xx|$
Issue-Key: agent-registry-control|DeletePublisher|2xx->4xx|status
Issue-Key: agent-registry-control|GetPublisher|4xx->4xx|$
Issue-Key: agent-registry-control|GetPublisher|4xx->4xx|$.message
Issue-Key: agent-registry-control|GetPublisher|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: agent-registry-control|GetPublisher|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Trace-Services: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Commit: f33dee44e30ff785c42bdd910e11a7e54ba2fa41

# Publisher ARNs omit the publisher/domain resource path, so every ARN-addressed publisher operation diverges

> _Note: this issue was identified against the code base at commit `f33dee44e30ff785c42bdd910e11a7e54ba2fa41`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePublisher

## Description
Nine wire-replay divergence clusters in the agent-registry-control publisher surface, all rooted in the ARN the emulator mints for a publisher and in the ARN parsing of the operations that address a publisher by ARN. A publisher's ARN is its identity: because the emulator emits a different resource part than AWS, every later step of the recorded lifecycle that addresses the publisher by the ARN AWS returns diverges too, which is why one root cause shows up as nine clusters. The one open agent-registry-control publisher issue, 20261216T210738Z-agent-registry-control-publisher-surface-unvalidated-domain-malformed.md, describes the ARN shape from the BEHAVIORAL corpus (its Cause 2) but carries no wire replay key, so none of these fixture steps are covered by it; the tag-plane and delete/get cascade below (Causes 4-9) are not in it at all.

Cause 1 of 9: CreatePublisher returns a publisherArn whose resource part is the bare domain.
AWS: Smithy: CreatePublisher (POST /publishers, 201) output member publisherArn targets PublisherIdentifierArn, required, @length 1..2048, @pattern ^arn:(aws|aws-cn|aws-us-gov):[a-z0-9-]+::[0-9]{12}:[a-zA-Z0-9._/-]+$ - a region-less, account-qualified ARN whose resource part names the publisher resource. Recorded behavior: the resource part is publisher/domain/<domain>/<per-publisher id> - the literal segments publisher and domain, the request's domain, then a unique id; the recorded step expects publisherArn 'arn:aws:agent-registry::<account>:publisher/domain/<domain>/<id>'. The account, domain and id are values taken from the request and from state; the literal segments publisher/ and domain/ and the ordering are the fixed part.
Emulator: the resource part is the bare domain with no publisher/domain/ prefix and no unique id suffix, i.e. 'arn:aws:agent-registry::<account>:<domain>' (replay: expected 'arn:aws:agent-registry::000000000000:publisher/domain/<domain>/<id>', got 'arn:aws:agent-registry::000000000000:<domain>'). Status 201 is correct. The same 201 body also mismatches on domainChallenge.recordValue (the emulator emits a bare lowercase-hex blob where the recording's challenge token has the fixed 'aws-ard:' prefix followed by a base64url token) and on createdAt/updatedAt, whose serialization is Cause 1 of the companion issue filed from this sweep.
Why: the ARN does not identify a publisher resource, so nothing that parses it - IAM resource matching, ARN-to-resource routing, CloudFormation physical ids - can tell a publisher from another agent-registry resource, and with no unique id a deleted-then-recreated publisher for the same domain is indistinguishable from the old one.
Fix: the publisher identity/ARN construction in the CreatePublisher handler and the publisher state layer (everything that echoes publisherArn must use the same builder).
Traces: agent-registry-control-publisher-domain-lifecycle#task#1

Cause 2 of 9: the same malformed ARN is returned by CreatePublisher in the association-listing lifecycle.
AWS: as Cause 1 - publisherArn must be arn:aws:agent-registry::<account>:publisher/domain/<domain>/<id>.
Emulator: 201 with publisherArn 'arn:aws:agent-registry::000000000000:<domain>' (replay detail: $.publisherArn value_mismatch). This cluster also covers the GetPublisher step that echoes it.
Why: same as Cause 1; it is recorded here to show the defect is not specific to one fixture's domain and that it is the ARN builder, not one code path.
Fix: same builder as Cause 1.
Traces: agent-registry-control-publisher-association-listing#task#1

Cause 3 of 9: ListPublishers echoes the bare-domain ARN in its summaries.
AWS: Smithy: ListPublishers (GET /publishers, 200) output items targets PublisherSummaryList; PublisherSummary.publisherArn targets PublisherIdentifierArn with the same pattern, so a summary carries the same canonical publisher ARN the create returned. Recorded behavior: items[0].publisherArn is 'arn:aws:agent-registry::<account>:publisher/domain/<domain>/<id>'.
Emulator: items[0].publisherArn is 'arn:aws:agent-registry::000000000000:<domain>' (status 200 otherwise, the other members match).
Why: a client that lists publishers and then calls GetPublisher/TagResource/DeletePublisher with the listed ARN addresses a resource identifier AWS never issues, so list-then-act flows cannot round-trip.
Fix: the ListPublishers handler's summary projection must read the publisher ARN from the same identity layer as Cause 1.
Traces: agent-registry-control-publisher-domain-lifecycle#task#10

Cause 4 of 9: GetPublisher refuses a publisher ARN carrying the publisher/domain resource path.
AWS: Smithy: GetPublisher (GET /publishers/{publisherArn}, 200) input publisherArn is an @httpLabel PublisherIdentifierArn; given the ARN the create returned, AWS answers 200 with the full Publisher (value, identifierType, status, domainChallenge, tags, createdAt, updatedAt, publisherArn).
Emulator: HTTP 400 with no publisher body at all (replay: status expected 200, got 400; $.value, $.status, $.identifierType, $.publisherArn, $.domainChallenge, $.tags, $.createdAt, $.updatedAt all missing). The emulator only resolves the bare-domain ARN form it minted itself, so an ARN that names the publisher the way AWS does is not resolvable.
Why: the whole read path for a publisher is unusable for any client that holds an AWS-shaped publisher ARN - the recorded lifecycle cannot get past its first read.
Fix: the GetPublisher handler's publisher-ARN resolution (the lookup key in publisher state), downstream of the Cause 1 builder.
Traces: agent-registry-control-publisher-domain-lifecycle#task#4

Cause 5 of 9: ListTagsForResource rejects a publisher resource ARN with 400 instead of returning its tags.
AWS: Smithy: ListTagsForResource (GET /tags/{resourceArn+}, 200) input resourceArn targets ResourceArn (@length 1..1011) - 'the ARN of a taggable Agent Registry resource'; output tags targets ResourceTagsMap. Errors are AccessDeniedException 403, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400. Recorded behavior: for the publisher created with tags {sim2real: publisher-lifecycle}, the call answers 200 with exactly those tags. Note that even for an ARN naming no resource, the modeled answer is ResourceNotFoundException 404 ('The requested resource was not found.'), never a 400.
Emulator: HTTP 400 ValidationException (status expected 200, got 400; $.tags missing) - its tag-plane ARN parser recognizes only its own resource forms and treats a publisher ARN as unparseable.
Why: tags cannot be read back on a publisher at all, and the 400/ValidationException class tells a client its request was malformed when the request is well formed - retry/ignore logic keyed on the error class behaves wrongly.
Fix: the tag-plane resourceArn parser shared by the tagging operations must accept publisher ARNs, and an unresolvable-but-well-formed ARN must raise ResourceNotFoundException 404, not ValidationException 400.
Traces: agent-registry-control-publisher-domain-lifecycle#task#5

Cause 6 of 9: TagResource rejects a publisher resource ARN with ValidationException instead of tagging it.
AWS: Smithy: TagResource (POST /tags/{resourceArn+}, 204) - an empty 204 body on success; errors AccessDeniedException 403, ResourceNotFoundException 404, ServiceQuotaExceededException 402, ThrottlingException 429, ValidationException 400, InternalServerException 500. Recorded behavior: tagging the publisher answers 204 with an empty body.
Emulator: HTTP 400 with body {'__type': 'ValidationException', 'message': 'Unrecognized Agent Registry resource ARN: <resourceArn>', 'reason': 'FieldValidationFailed', 'fieldList': [{'name': 'resourceArn', 'message': 'Unrecognized Agent Registry resource ARN: <resourceArn>'}]} (status expected 204, got 400; $ expected {}). 'Unrecognized Agent Registry resource ARN: ' is the emulator's own fixed text and is not AWS wording for any modeled error; the ARN in it is the request value.
Why: a publisher can never be tagged, and the client sees a client-side validation failure for a request AWS accepts.
Fix: same tag-plane resourceArn parser as Cause 5, plus the TagResource handler's publisher branch.
Traces: agent-registry-control-publisher-domain-lifecycle#task#6

Cause 7 of 9: UntagResource rejects a publisher resource ARN the same way.
AWS: Smithy: UntagResource (DELETE /tags/{resourceArn+}, 204) - empty 204 body on success; same error set as Cause 5 plus no quota error. Recorded behavior: removing the tag answers 204 with an empty body.
Emulator: HTTP 400 with the same ValidationException/'Unrecognized Agent Registry resource ARN: <resourceArn>'/FieldValidationFailed body (status expected 204, got 400).
Why: tags set on a publisher can never be removed; same wrong error class as Cause 6.
Fix: same parser as Causes 5-6, plus the UntagResource handler's publisher branch.
Traces: agent-registry-control-publisher-domain-lifecycle#task#7

Cause 8 of 9: DeletePublisher refuses the ARN form AWS issues, failing the pattern check.
AWS: Smithy: DeletePublisher (DELETE /publishers/{publisherArn}, 204) - empty 204 body on success; errors include ConflictException 409 and ResourceNotFoundException 404. Recorded behavior: deleting the publisher created in this lifecycle answers 204 with an empty body.
Emulator: HTTP 400 ValidationException with the standard constraint-violation text "1 validation error detected: Value at 'publisherArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:(aws|aws-cn|aws-us-gov):[a-z0-9-]+::[0-9]{12}:[a-zA-Z0-9._/-]+" (status expected 204, got 400; $ expected {}). The pattern text and member name are correct for a genuine pattern violation - the defect is that the publisher is addressed by an ARN the emulator itself produced in Cause 1 rather than the canonical one, so the lifecycle can never reach a successful delete.
Why: the publisher is undeletable through the recorded flow, so state leaks across a client's create/delete cycle.
Fix: resolve once Cause 1 emits the canonical ARN and the publisher handlers resolve it; verify DeletePublisher accepts arn:aws:agent-registry::<account>:publisher/domain/<domain>/<id>.
Traces: agent-registry-control-publisher-domain-lifecycle#task#11

Cause 9 of 9: the post-delete GetPublisher answers 400 ValidationException where AWS answers 404 ResourceNotFoundException.
AWS: Smithy: GetPublisher errors include ResourceNotFoundException (errorKind client, httpError 404), doc 'The requested resource was not found.'; the error body carries x-amzn-errortype ResourceNotFoundException and message 'Publisher not found.' as recorded - fixed text with no variable parts. Recorded behavior: after the delete, reading the publisher answers 404 with that message, and the step polls until it does.
Emulator: HTTP 400 with x-amzn-errortype ValidationException and the constraint-violation message above; the step polled 30 times and never saw a 404 (status expected 404, got 400).
Why: a client waiting for a deletion to become visible never observes the terminal 404 and either loops forever or aborts on an error class that means 'your request is malformed'.
Fix: follows Causes 1/4/8 - once the canonical ARN resolves, the deleted-publisher read must return ResourceNotFoundException 404 with message 'Publisher not found.'
Traces: agent-registry-control-publisher-domain-lifecycle#task#12

## Evidence
Replay of simparity-wire-aws-v1 (score 88.0%, 16 of 133 steps mismatched, all in agent-registry-control).

Cause 1 - agent-registry-control-publisher-domain-lifecycle#task#1, CreatePublisher 201: $.publisherArn expected 'arn:aws:agent-registry::000000000000:publisher/domain/<domain>/<id>', got 'arn:aws:agent-registry::000000000000:<domain>'; $.domainChallenge.recordValue got a 48-char lowercase-hex blob where the recorded shape is 'aws-ard:' + base64url token; $.createdAt/$.updatedAt shape mismatch.
Cause 2 - agent-registry-control-publisher-association-listing#task#1, CreatePublisher 201: $.publisherArn got 'arn:aws:agent-registry::000000000000:<domain>'.
Cause 3 - agent-registry-control-publisher-domain-lifecycle#task#10, ListPublishers 200: items[0].publisherArn expected 'arn:aws:agent-registry::000000000000:publisher/domain/<domain>/<id>', got 'arn:aws:agent-registry::000000000000:<domain>'.
Cause 4 - agent-registry-control-publisher-domain-lifecycle#task#4, GetPublisher: expected 200 with value/identifierType/status/domainChallenge/tags/createdAt/updatedAt/publisherArn; actual 400 with none of them.
Cause 5 - agent-registry-control-publisher-domain-lifecycle#task#5, ListTagsForResource: expected 200 with tags {'sim2real': 'publisher-lifecycle'}; actual 400, no tags.
Cause 6 - agent-registry-control-publisher-domain-lifecycle#task#6, TagResource: expected 204 {}; actual 400 {'__type': 'ValidationException', 'message': 'Unrecognized Agent Registry resource ARN: <resourceArn>', 'reason': 'FieldValidationFailed', 'fieldList': [{'name': 'resourceArn', 'message': 'Unrecognized Agent Registry resource ARN: <resourceArn>'}]}.
Cause 7 - agent-registry-control-publisher-domain-lifecycle#task#7, UntagResource: expected 204 {}; actual the same 400 ValidationException/FieldValidationFailed body.
Cause 8 - agent-registry-control-publisher-domain-lifecycle#task#11, DeletePublisher: expected 204 {}; actual 400 {'__type': 'ValidationException', 'message': "1 validation error detected: Value at 'publisherArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:(aws|aws-cn|aws-us-gov):[a-z0-9-]+::[0-9]{12}:[a-zA-Z0-9._/-]+"}.
Cause 9 - agent-registry-control-publisher-domain-lifecycle#task#12, GetPublisher: expected 404 {'message': 'Publisher not found.'} with x-amzn-errortype ResourceNotFoundException; actual 400 ValidationException (x-amzn-errortype: ValidationException) after 30 poll attempts.

## Steps to Reproduce
1. git_clone, then replay_wire_corpus (trace set simparity-wire-aws-v1) - the emulator boots and serves agent-registry-control.
2. Cause 1/2: POST /publishers with value={'domain': '<label>.example.com'} and tags. The 201 body's publisherArn is 'arn:aws:agent-registry::<account>:<domain>' instead of 'arn:aws:agent-registry::<account>:publisher/domain/<domain>/<id>'.
3. Cause 3: GET /publishers - items[0].publisherArn carries the same bare-domain resource part.
4. Causes 4-9: address that publisher the way AWS names it, i.e. GET /publishers/{arn with publisher/domain/<domain>/<id>}, GET and POST and DELETE /tags/{same arn}, DELETE /publishers/{same arn}, then poll GET /publishers/{same arn} for the 404. Every one of them answers 400 - either 'Unrecognized Agent Registry resource ARN' (tag plane) or the publisherArn pattern constraint violation - instead of 200/200/204/204/204/404.
