Issue-Source: trace-sweep-divergence
Issue-Trace: batch-describe-type-configurations-type-name-length-edges
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: batch-describe-type-configurations-type-name-length-edges create-generated-template-resource-identifier-entry-limit
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|BatchDescribeTypeConfigurations|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|CreateGeneratedTemplate|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: f505a4f5087a7113b3837e23ea265afd6823d384

# cloudformation ValidationError messages render map values as a cardinality and order co-occurring violations wrongly

> _Note: this issue was identified against the code base at commit `f505a4f5087a7113b3837e23ea265afd6823d384`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDescribeTypeConfigurations

## Description
This bundle carries TWO causes, both in the CloudFormation ValidationError message builder. In both the HTTP status (400) and Error.Code ('ValidationError') already match the recording — only the rendered Message diverges. BOTH must be closed before submitting.

No open issue owns these replay keys (replay reported owned_by=[] and no stub for both). The nearest open issue is 'ValidationError message rendering diverges on list values, enum sets, reported patterns and error count (6 causes)' (20261209T114523Z-cloudformation-validationerror-message-rendering-diverges-on-list-values-enum.md); it carries neither fixture#step binding below, so both causes are still unexercised. It is the same component, so a fixer should expect to touch the same renderer.

Cause 1 of 2: when one member violates BOTH its @pattern and its max @length, the two violations are emitted in the wrong order.
AWS: Smithy BatchDescribeTypeConfigurations.TypeConfigurationIdentifiers -> TypeConfigurationIdentifier.TypeName (target TypeName, @length min 10 max 204, @pattern ^[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}(::MODULE){0,1}$). For a value that breaks both rules the recorded 400 ValidationError enumerates both, count-prefixed and semicolon-separated, with the PATTERN violation first and the LENGTH violation second: "2 validation errors detected: Value '<submitted value>' at 'typeConfigurationIdentifiers.<n>.member.typeName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}(::MODULE){0,1}; Value '<submitted value>' at 'typeConfigurationIdentifiers.<n>.member.typeName' failed to satisfy constraint: Member must have length less than or equal to 204". Fixed text: the count prefix, the 'Value ... at ... failed to satisfy constraint: Member must ...' frame, the clause wording and the '; ' join. Variable parts: the submitted value, the member path (list index), the reported pattern and the declared bound (204) — all taken from the request and the model, never from one recording.
Emulator: emits the same two clauses in the opposite order — length-less-than-or-equal first, pattern second — so the whole Message string differs.
Why: a client or test asserting on the service's refusal text (full-string match, or 'first reported violation') sees a different message than AWS produces for the identical request; the two clauses are also what a caller surfaces to a user in order.
Fix: the violation-ordering in the ValidationError message builder (the per-member accumulation step that emits the clause list). Note the ordering is per-constraint-kind and is recorded behavior only: on a min-length + pattern collision the recording shows length BEFORE pattern (see cause 5 of the open issue named above), while here, on a max-length + pattern collision, pattern comes BEFORE length — so a blanket 'pattern always first' sort is not the fix.
Traces: batch-describe-type-configurations-type-name-length-edges#task#2 (cluster also covers task#4).

Cause 2 of 2: a rejected map-typed member is rendered as an entry count instead of its entries.
AWS: Smithy CreateGeneratedTemplate.Resources -> ResourceDefinition.ResourceIdentifier (target ResourceIdentifierProperties, a map with @length min 1 max 256). The recorded refusal renders the offending map itself in Java-map form: "1 validation error detected: Value '{<k1>=<v1>, <k2>=<v2>, ...}' at 'resources.<n>.member.resourceIdentifier' failed to satisfy constraint: Member must have length less than or equal to 256" — i.e. all submitted entries, 'key=value', comma-and-space separated inside braces, in request order. Fixed text as framed above; the entries, the member path and the bound (256) are the variable parts.
Emulator: substitutes a cardinality — "Value '257 entries' at 'resources.1.member.resourceIdentifier' failed to satisfy constraint: Member must have length less than or equal to 256".
Why: the caller cannot see which identifier properties it sent were rejected, and '<n> entries' is wording no AWS message uses. This is the map-typed twin of the list-typed '<n> items' defect already filed as cause 1 of the open issue named above, so fixing only the list path leaves this one open.
Fix: the map-typed rendering in the ValidationError message builder's value formatter.
Traces: create-generated-template-resource-identifier-entry-limit#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout; both clusters are 400 -> 400 with only $.ErrorResponse.Error.Message diverging.

Cause 1 — batch-describe-type-configurations-type-name-length-edges#task#2, BatchDescribeTypeConfigurations (cluster also covers task#4):
  expected: "2 validation errors detected: Value 'Qa...Q::Rb...Rb::Sc...Sc::MODULE' at 'typeConfigurationIdentifiers.1.member.typeName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}(::MODULE){0,1}; Value '<same value>' at 'typeConfigurationIdentifiers.1.member.typeName' failed to satisfy constraint: Member must have length less than or equal to 204"
  actual:   the same two clauses with the length clause first and the pattern clause second.
  Smithy: TypeConfigurationIdentifier.TypeName @length 10..204, @pattern ^[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}(::MODULE){0,1}$.

Cause 2 — create-generated-template-resource-identifier-entry-limit#task#2, CreateGeneratedTemplate:
  expected: "1 validation error detected: Value '{00=v, 01=v, 02=v, ... KG=v}' at 'resources.1.member.resourceIdentifier' failed to satisfy constraint: Member must have length less than or equal to 256"
  actual:   "1 validation error detected: Value '257 entries' at 'resources.1.member.resourceIdentifier' failed to satisfy constraint: Member must have length less than or equal to 256"
  Smithy: ResourceIdentifierProperties is a map @length min 1 max 256 (key/value ResourceIdentifierPropertyKey/Value, each @length 1..2048).

## Steps to Reproduce
1. Clone this checkout, boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Cause 1: batch-describe-type-configurations-type-name-length-edges#task#2 — BatchDescribeTypeConfigurations with a TypeConfigurationIdentifiers entry whose TypeName is longer than 204 characters AND does not match the TypeName pattern. Compare the order of the two clauses in ErrorResponse.Error.Message against the recording (pattern first, then length). Step task#4 of the same fixture is the other member of the cluster.
3. Cause 2: create-generated-template-resource-identifier-entry-limit#task#2 — CreateGeneratedTemplate with a Resources entry whose ResourceIdentifier map carries 257 entries. Compare the rendered value ('257 entries' vs the braced 'key=value' entry list).
4. In both cases status 400 and Error.Code ValidationError already match; only the Message text differs.
