Issue-Source: trace-sweep-divergence
Issue-Trace: group-attribute-and-configuration-refusals
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: group-attribute-and-configuration-refusals resource-groups-create-group-owner-length-bound resource-groups-delete-group-identifier-length-bound
Issue-Shape-Id: com.amazonaws.resourcegroups#Ardi
Issue-Key: resource-groups|UpdateGroup|4xx->4xx|$.Message
Issue-Key: resource-groups|CreateGroup|4xx->4xx|$.Message
Issue-Related: 20261216T234900Z-resource-groups-accepts-requests-aws-refuses-creategroup-updategroup.md
Issue-Finder-Service: com.amazonaws.resourcegroups#Ardi
Issue-Trace-Services: com.amazonaws.resourcegroups#Ardi
Issue-Commit: 3b5ad3b2be0de82b82e8ff0def738be8d3dfb07d

# resource-groups validation messages echo the rejected value and report only one error

> _Note: this issue was identified against the code base at commit `3b5ad3b2be0de82b82e8ff0def738be8d3dfb07d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateGroup

## Description
Three net-new root causes, all in how resource-groups renders constraint-violation messages. The status (400) and error classification are right in every one; the Message text is not. All three must be closed before submitting.

Cause 1 of 3 - the criticality range violation message carries the rejected value, which AWS's message for this member does not.
AWS: Smithy - UpdateGroupInput.Criticality is an integer with @range min 1 max 10; BadRequestException (httpError 400) is modeled. Recorded behavior for the text: a Criticality above the maximum is refused with HTTP 400 and Message "1 validation error detected: Value at 'criticality' failed to satisfy constraint: Member must have value less than or equal to 10". Fixed text: "<n> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must have value less than or equal to <max>". Variable parts: the error count, the wire member name taken from the request ('criticality'), and the modeled maximum (10). The offending value itself does NOT appear.
Emulator: same status and the same sentence but with the value spliced in - "1 validation error detected: Value '11' at 'criticality' failed to satisfy constraint: Member must have value less than or equal to 10".
Why: clients and test suites that match the service's message text do not match, and the emulator reflects request data back into the error string where AWS does not.
Fix: the shared constraint-violation message formatter used by the resource-groups handlers' validation - render the member path and the bound without interpolating the supplied value.
Traces: group-attribute-and-configuration-refusals#task#8 (cluster also covers task#9, task#10, task#11).

Cause 2 of 3 - the owner length violation message likewise echoes the (over-long) value.
AWS: Smithy - CreateGroupInput.Owner has @length min 0 max 300; BadRequestException (400) is modeled. Recorded behavior for the text: an Owner longer than the maximum is refused with HTTP 400 and Message "1 validation error detected: Value at 'owner' failed to satisfy constraint: Member must have length less than or equal to 300" - same template as cause 1 with the length wording, the variable parts being the error count, the member name 'owner' and the modeled maximum 300.
Emulator: the message embeds the whole rejected string ("Value 'oooo...' at 'owner' failed to satisfy constraint: Member must have length less than or equal to 300"), so the error body grows with the input.
Why: message-matching clients break, and an arbitrarily large request value is echoed back into an error response, which AWS does not do for this member.
Fix: the same constraint-violation message formatter in the resource-groups handlers' validation (length branch).
Traces: resource-groups-create-group-owner-length-bound#task#2.

Cause 3 of 3 - when one member violates two constraints, only one violation is reported.
AWS: Smithy - DeleteGroupInput.Group targets GroupStringV2 with @length 1..1600 AND the group-identifier pattern. A value that is both too long and pattern-invalid produces BOTH violations in one HTTP 400 body: Message "2 validation errors detected: Value at 'group' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>; Value at 'group' failed to satisfy constraint: Member must have length less than or equal to 1600" - the count in the preamble is the number of violations, the violations are joined with "; ", the pattern is reproduced verbatim from the model, and again no value is interpolated.
Emulator: "1 validation error detected: Value '<the whole 1601-byte value>' at 'group' failed to satisfy constraint: Member must have length less than or equal to 1600" - only the length violation, the pattern violation dropped, and the value echoed.
Why: a client fixing the reported problem (shortening the identifier) is refused again for the pattern it was never told about, and the declared error count never exceeds one, so clients that parse the aggregate message mis-report how much is wrong.
Fix: the validation pass for the resource-groups handlers - collect every constraint violation for the request and render them all under one correctly counted preamble, instead of returning on the first failure.
Traces: resource-groups-delete-group-identifier-length-bound#task#2.

## Evidence
Wire replay of simparity-wire-aws-v1; all three clusters are status-matching (400 == 400) with a $.Message value_mismatch.

Cause 1 - group-attribute-and-configuration-refusals#task#8 (UpdateGroup; cluster also covers task#9, task#10, task#11): $.Message expected "1 validation error detected: Value at 'criticality' failed to satisfy constraint: Member must have value less than or equal to 10", got "1 validation error detected: Value '11' at 'criticality' failed to satisfy constraint: Member must have value less than or equal to 10".

Cause 2 - resource-groups-create-group-owner-length-bound#task#2 (CreateGroup): $.Message expected "1 validation error detected: Value at 'owner' failed to satisfy constraint: Member must have length less than or equal to 300", got the same sentence with the full 301-byte owner value spliced in after "Value ".

Cause 3 - resource-groups-delete-group-identifier-length-bound#task#2 (DeleteGroup): $.Message expected "2 validation errors detected: Value at 'group' failed to satisfy constraint: Member must satisfy regular expression pattern: ([a-zA-Z0-9_\\.-]{1,300}|[a-zA-Z0-9_\\.-]{1,150}/[a-z0-9]{26}|arn:aws(-[a-z]+)*:resource-groups(-(test|beta|gamma))?:[a-z]{2,4}(-[a-z]+)+-\\d{1}:[0-9]{12}:group/([a-zA-Z0-9_\\.-]{1,300}|[a-zA-Z0-9_\\.-]{1,150}/[a-z0-9]{26})); Value at 'group' failed to satisfy constraint: Member must have length less than or equal to 1600", got a 1-error message naming only the length constraint and echoing the 1601-byte value.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay simparity-wire-aws-v1.
2. Cause 1: POST /update-group (UpdateGroup) on an application group with Criticality=11. Compare $.Message to AWS's, which omits the value. Replay group-attribute-and-configuration-refusals#task#8.
3. Cause 2: POST /groups (CreateGroup) with an Owner of 301 characters. Compare $.Message; AWS names only the member and the bound. Replay resource-groups-create-group-owner-length-bound#task#2.
4. Cause 3: POST /delete-group (DeleteGroup) with a Group identifier of 1601 characters that also violates the GroupStringV2 pattern. AWS reports '2 validation errors detected' listing the pattern violation then the length violation; the emulator reports one. Replay resource-groups-delete-group-identifier-length-bound#task#2.
