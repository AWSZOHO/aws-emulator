Issue-Source: trace-sweep-divergence
Issue-Trace: cloudextensions-list-tags-arn-length-bound
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudextensions-list-tags-arn-length-bound cloudextensions-profile-create-read-list-delete cloudextensions-profile-description-length-bound cloudextensions-profile-entry-grammar-and-tag-limits cloudextensions-profile-update-and-pinned-extension-release cloudextensions-untag-key-length-bound
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions|GetProfile|4xx->4xx|$.message
Issue-Key: cloudextensions|CreateProfile|4xx->4xx|$.message
Issue-Key: cloudextensions|UpdateProfile|4xx->4xx|$.errors
Issue-Key: cloudextensions|UpdateProfile|4xx->4xx|$.message
Issue-Key: cloudextensions|UpdateProfile|4xx->4xx|$.reason
Issue-Key: cloudextensions|CreateProfileEntry|4xx->4xx|$.errors
Issue-Key: cloudextensions|CreateProfileEntry|4xx->4xx|$.reason
Issue-Key: cloudextensions|DeleteProfile|4xx->4xx|$.errors
Issue-Key: cloudextensions|DeleteProfile|4xx->4xx|$.message
Issue-Key: cloudextensions|DeleteProfile|4xx->4xx|$.reason
Issue-Key: cloudextensions|CreateProfile|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cloudextensions|UntagResource|4xx->4xx|$.message
Issue-Key: cloudextensions|UntagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cloudextensions|ListTagsForResource|4xx->4xx|$.message
Issue-Key: cloudextensions|ListTagsForResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cloudextensions|ListTagsForResource|4xx->4xx|status
Issue-Key: cloudextensions|GetExtension|4xx->4xx|$.identifier
Issue-Key: cloudextensions|GetExtension|4xx->4xx|$.message
Issue-Key: cloudextensions|GetExtension|4xx->4xx|$.resourceType
Issue-Key: cloudextensions|GetExtension|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cloudextensions|GetExtension|4xx->4xx|status
Issue-Related: 20261216T193856Z-cloudextensions-createprofileentry-rejects-valid-entry-creation-so-entries-never.md
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: d58ebddc301eb56615a7263737d074c9314eb30a

# Error bodies diverge: wrong summary text, missing reason and errors, validation preempts lookup

> _Note: this issue was identified against the code base at commit `d58ebddc301eb56615a7263737d074c9314eb30a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProfile

## Description
Every refusal this service makes is worded and shaped differently from AWS: the exception `message` is the shape's documentation sentence instead of AWS's short summary, field-level refusals lose the @required `reason` and the `errors` detail, the generic constraint messages name the wrong member path, and shape validation runs before resource lookup so a 404 is answered as a 400. Ten causes, all on cloudextensions.

Cause 1 of 10: ResourceNotFoundException summary text (GetProfile).
AWS: HTTP 404, x-amzn-errortype ResourceNotFoundException, body message 'Resource cannot be found' - fixed text, identical for every instance (Smithy: "A short summary that is the same for every ResourceNotFoundException. Read resourceType and identifier for the details."); the variable parts are resourceType ('Profile') and identifier (the looked-up id or name from the request).
Emulator: 404 but message 'The specified resource does not exist or the caller does not have permission to access it.' - the shape's @documentation sentence, hard-coded as RESOURCE_NOT_FOUND_MESSAGE.
Why: clients and tests that match on the summary text of a not-found refusal see an unknown message; the message is a requirement of the error class, not free text.
Fix: the refusal constructors in the service's state module (src/state/refusals.rs) - the constant must carry AWS's summary, not the shape's doc string.
Traces: cloudextensions-list-tags-arn-length-bound#task#7 (cluster also covers cloudextensions-profile-create-read-list-delete#task#6, cloudextensions-profile-description-length-bound#task#9, cloudextensions-profile-entry-grammar-and-tag-limits#task#16, cloudextensions-profile-update-and-pinned-extension-release#task#17).

Cause 2 of 10: ConflictException summary text (CreateProfile on a duplicate name).
AWS: HTTP 409, body message 'Conflicting request' (fixed text, same for every ConflictException; the detail lives in `conflict`, whose duplicateValue member names the field, the value from the request and the id of the resource that already holds it).
Emulator: 409 with message 'The request conflicts with the current state of the resource.' (CONFLICT_MESSAGE, again the shape's doc sentence).
Why: a client cannot recognise the conflict class by its message.
Fix: same constants as cause 1.
Traces: cloudextensions-profile-create-read-list-delete#task#4.

Cause 3 of 10: field-level ValidationException loses message, reason and errors (UpdateProfile description too long).
AWS: HTTP 400 with message 'Invalid request' (fixed), reason 'FIELD_VALIDATION_FAILED' (Smithy ValidationExceptionReason, @required) and errors [{fieldConstraint: {field: 'description', constraint: 'len(1,256)', value: '257'}}] - field is the dotted path of the offending member, constraint names the modelled bound and value reports the offending length.
Emulator: 400 whose body is only a message of the generic form "1 validation error detected: Value '<value>' at 'description' failed to satisfy constraint: Member must have length less than or equal to 256", with NO reason and NO errors - and reason is @required on the shape.
Why: the body omits a required member, so a strict client fails to deserialize the error, and the machine-readable classification a caller is told to read ('Read reason and errors for the details') is unavailable.
Fix: the pre-handler/centralized validation path for this service must raise the modelled ValidationException the way the handler-side helper does (message = AWS's summary, reason = FIELD_VALIDATION_FAILED, errors = one fieldConstraint), not a bare generic message.
Traces: cloudextensions-profile-description-length-bound#task#4 (cluster also covers cloudextensions-profile-entry-grammar-and-tag-limits#task#11).

Cause 4 of 10: same loss on CreateProfileEntry executionRole pattern.
AWS: 400, message 'Invalid request', reason 'FIELD_VALIDATION_FAILED', errors [{fieldConstraint: {field: 'executionRole', constraint: 'regexp(^arn:[a-z0-9-]+:iam:[a-z0-9-]*:[0-9]{0,12}:role/[a-zA-Z0-9/_+=,.@-]+$)', value: <the ARN from the request>}}].
Emulator: generic "1 validation error detected: Value '<arn>' at 'executionRole' failed to satisfy constraint: Member must satisfy regular expression pattern: ..." with no reason/errors.
Why: as cause 3.
Fix: as cause 3.
Traces: cloudextensions-profile-entry-grammar-and-tag-limits#task#8.

Cause 5 of 10: same loss on DeleteProfile identifier pattern.
AWS: 400, message 'Invalid request', reason 'FIELD_VALIDATION_FAILED', errors [{fieldConstraint: {field: 'identifier', constraint: 'regexp(^([a-z0-9]{10,63}|[a-z][a-z0-9]+([_-][a-z0-9]+)*)$)', value: <the identifier from the request>}}].
Emulator: generic message naming the same pattern, no reason/errors.
Why: as cause 3.
Fix: as cause 3.
Traces: cloudextensions-profile-entry-grammar-and-tag-limits#task#14.

Cause 6 of 10: map-member constraint message names the wrong path and only half the bound (CreateProfile tags).
AWS: 400 with message "1 validation error detected: Value '{<key>=<value>}' at 'tags' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0]" - the member path is the MAP member ('tags'), the echoed value is the rendered map entry, and both bounds of TagValue (len 0..256) are listed.
Emulator: "1 validation error detected: Value '<value>' at 'tags.<key>' failed to satisfy constraint: Member must have length less than or equal to 256" - a per-key path and only the upper bound.
Why: a client that parses the constraint report (or a test asserting on it) is told the wrong member failed and is not shown the full constraint.
Fix: the constraint-message renderer for map members in this service's validation path.
Traces: cloudextensions-profile-entry-grammar-and-tag-limits#task#2.

Cause 7 of 10: list-member constraint message names the wrong path and only half the bound (UntagResource).
AWS: 400 with message "1 validation error detected: Value '[<key>]' at 'removedTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]" - the path is the collection as AWS names it ('removedTagKeys'), the value is the rendered list, and both TagKey bounds (len 1..128) are listed. (Recorded behavior: the on-disk model names the member `tagKeys` with httpQuery 'tagKeys', so the recording is the authority for the label AWS reports.)
Emulator: "1 validation error detected: Value '<key>' at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128" - an indexed element path and only the upper bound.
Why: as cause 6; the caller is pointed at an element path AWS never emits.
Fix: the constraint-message renderer for list members, and the member label it uses for UntagResource's tag-key collection.
Traces: cloudextensions-untag-key-length-bound#task#3 (cluster also covers that fixture's task#5).

Cause 8 of 10: a foreign-vendor resource ARN gets the generic pattern message (ListTagsForResource).
AWS: 400 with message 'Invalid input resource arn: expected vendor cloudextensions' - fixed text naming the expected ARN vendor/service segment; the variable part is the service's own namespace.
Emulator: "1 validation error detected: Value '<arn>' at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:[a-z0-9-]+:cloudextensions:[a-z0-9-]*:([0-9]{0,12}|aws):[a-z]+/[a-zA-Z0-9/_:-]+$".
Why: a caller that passed an ARN belonging to another service is not told that, and the message does not match the error AWS words for this case.
Fix: the resourceArn validation of the tagging operations - a well-formed ARN of another vendor is refused with that dedicated message.
Traces: cloudextensions-list-tags-arn-length-bound#task#5.

Cause 9 of 10: over-long resourceArn answered 400 instead of 404 (ListTagsForResource).
AWS: HTTP 404 ResourceNotFoundException with message 'Resource was not found' - an ARN past the modelled length names no resource, so the lookup verdict wins.
Emulator: HTTP 400 ValidationException (x-amzn-errortype ValidationException) with "1 validation error detected: Value '<arn>' at 'resourceArn' failed to satisfy constraint: Member must have length less than or equal to 1011".
Why: a client's not-found handling (treat as absent, stop retrying) never runs; it sees a client-fault class instead, and the status is wrong.
Fix: the ordering between shape validation and resource lookup for the tagging operations' resourceArn label.
Traces: cloudextensions-list-tags-arn-length-bound#task#4.

Cause 10 of 10: malformed extension identifier answered 400 instead of 404 (GetExtension).
AWS: HTTP 404 ResourceNotFoundException with message 'Resource cannot be found', resourceType 'Extension' and identifier echoing the request's identifier - an identifier the catalog does not publish is not found, whatever its spelling.
Emulator: HTTP 400 ValidationException, "1 validation error detected: Value '<identifier>' at 'identifier' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-z0-9]{3,16}:[a-z][a-z0-9]+([_-][a-z0-9]+)*$", with no resourceType/identifier members.
Why: as cause 9 - a catalog probe that distinguishes "no such extension" from "bad request" gets the wrong answer.
Fix: same ordering fix - validate the label's shape only after the catalog lookup has had its say.
Traces: cloudextensions-profile-entry-grammar-and-tag-limits#task#6 (cluster also covers that fixture's task#7).

## Evidence
Replay of trace set simparity-wire-aws-v1 (10 divergence clusters, verdict=mismatch):
- list-tags-arn-length-bound#task#7 GetProfile 404/404: $.message expected 'Resource cannot be found', got 'The specified resource does not exist or the caller does not have permission to access it.' (affected_count 5).
- profile-create-read-list-delete#task#4 CreateProfile 409/409: $.message expected 'Conflicting request', got 'The request conflicts with the current state of the resource.'.
- profile-description-length-bound#task#4 UpdateProfile 400/400: $.reason missing (expected 'FIELD_VALIDATION_FAILED'), $.errors missing (expected [{fieldConstraint:{constraint:'len(1,256)',field:'description',value:'257'}}]), $.message expected 'Invalid request'.
- profile-entry-grammar-and-tag-limits#task#8 CreateProfileEntry 400/400: $.reason and $.errors missing (expected fieldConstraint on 'executionRole' with constraint regexp(...)), $.message expected 'Invalid request'.
- profile-entry-grammar-and-tag-limits#task#14 DeleteProfile 400/400: $.reason and $.errors missing (fieldConstraint on 'identifier'), $.message expected 'Invalid request'.
- profile-entry-grammar-and-tag-limits#task#2 CreateProfile 400/400: message path 'tags.<key>' vs recorded 'tags' with 'Map value must satisfy constraint: [<=256, >=0]'.
- untag-key-length-bound#task#3 UntagResource 400/400: message path 'tagKeys.1.member' vs recorded 'removedTagKeys' with 'Member must satisfy constraint: [<=128, >=1]' (affected_count 2).
- list-tags-arn-length-bound#task#5 ListTagsForResource 400/400: $.message expected 'Invalid input resource arn: expected vendor cloudextensions'.
- list-tags-arn-length-bound#task#4 ListTagsForResource: status expected 404, got 400; $.message expected 'Resource was not found'; x-amzn-errortype ValidationException.
- profile-entry-grammar-and-tag-limits#task#6 GetExtension: status expected 404, got 400; $.resourceType ('Extension') and $.identifier missing; $.message expected 'Resource cannot be found'.
Smithy: ValidationException {message @required, reason @required (FIELD_VALIDATION_FAILED|UNKNOWN_OPERATION|CANNOT_PARSE), errors}; ResourceNotFoundException httpError 404 {message @required, resourceType, identifier}; ConflictException httpError 409 {message @required, conflict}. Emulator summary constants: src/state/refusals.rs RESOURCE_NOT_FOUND_MESSAGE / CONFLICT_MESSAGE / VALIDATION_MESSAGE.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. GET /profiles/{unknown-identifier} - 404 body message is the shape's doc sentence instead of 'Resource cannot be found'.
3. POST /profiles twice with the same name - the 409 body message is the doc sentence instead of 'Conflicting request'.
4. PATCH /profiles/{identifier} with a 257-character description - the 400 body has neither reason nor errors.
5. POST /profiles with a tag value of 257 characters, and DELETE /tags/{arn}?tagKeys=<129-char key> - the constraint messages name 'tags.<key>' / 'tagKeys.1.member' instead of 'tags' / 'removedTagKeys' and list only the upper bound.
6. GET /tags/{arn} with an ARN longer than 1011 characters, and GET /extensions/{malformed-id} - both answer 400 ValidationException instead of 404 ResourceNotFoundException.
