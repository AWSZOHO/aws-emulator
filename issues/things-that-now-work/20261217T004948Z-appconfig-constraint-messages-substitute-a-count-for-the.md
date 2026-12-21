Issue-Source: trace-sweep-divergence
Issue-Trace: appconfig-create-extension-association-parameters-count-bound
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appconfig-create-extension-association-parameters-count-bound appconfig-create-extension-description-and-action-point-limits appconfig-environment-monitors-five-accepted-sixth-refused appconfig-update-environment-monitors-bound configuration-profile-two-validators-accepted-third-refused appconfig-create-application-tag-key-length-bounds start-experiment-run-dynamic-extension-parameter-value-length
Issue-Shape-Id: com.amazonaws.appconfig#AmazonAppConfig
Issue-Key: appconfig|CreateExtensionAssociation|4xx->4xx|$.Message
Issue-Key: appconfig|CreateExtension|4xx->4xx|$.Message
Issue-Key: appconfig|CreateEnvironment|4xx->4xx|$.Message
Issue-Key: appconfig|CreateConfigurationProfile|4xx->4xx|$.Message
Issue-Key: appconfig|CreateApplication|4xx->4xx|$.Message
Issue-Key: appconfig|StartExperimentRun|4xx->4xx|$.Message
Issue-Related: 20261217T004948Z-appconfig-nested-resource-404-names-the-parent-application.md
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig
Issue-Commit: f95d25387c5d03292e6ac86f816213a36ca71235

# AppConfig constraint messages substitute a count for the rejected collection value

> _Note: this issue was identified against the code base at commit `f95d25387c5d03292e6ac86f816213a36ca71235`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateExtensionAssociation

## Description
Seven net-new root causes in how a @length violation on a collection (list or map) is rendered. Status (400) and error code (BadRequestException) agree with AWS; the Message does not. AWS renders the REJECTED VALUE ITSELF in the "Value '<...>'" slot — a Java-style rendering of the whole collection — and for map key/value constraints it reports the constraint against the MAP member, not against an individual entry. The emulator substitutes a paraphrase of the size ('<n> entries', '<n> items') or invents its own sentence.

Cause 1 of 7: CreateExtensionAssociation Parameters count.
AWS: Smithy ParameterValueMap @length max 10. Recorded Message: "1 validation error detected: Value '{<k>=<v>, ...}' at 'parameters' failed to satisfy constraint: Member must have length less than or equal to 10" — the value slot holds the map rendered as {key=value, ...}.
Emulator: "1 validation error detected: Value '11 entries' at 'parameters' failed to satisfy constraint: Member must have length less than or equal to 10".
Why: a caller that echoes or logs the refusal loses which entries were supplied, and any client test pinned to AWS's message text fails.
Fix: the collection @length message formatter in the shared input validator — render the collection, not its cardinality.
Traces: appconfig-create-extension-association-parameters-count-bound#task#3.

Cause 2 of 7: CreateExtension Actions count.
AWS: Smithy ActionsMap @length max 5. Value slot holds the action-point map rendered as {ON_DEPLOYMENT_START=[Action(name=..., description=..., uri=..., roleArn=...)], ...}.
Emulator: "Value '6 entries' at 'actions' ...".
Why: as Cause 1, and the caller cannot see which action point pushed it over the limit.
Fix: same formatter, plus the Action struct's rendering.
Traces: appconfig-create-extension-description-and-action-point-limits#task#6.

Cause 3 of 7: CreateEnvironment Monitors count.
AWS: Smithy MonitorList @length max 5. Value slot holds "[Monitor(alarmArn=..., alarmRoleArn=...), ...]".
Emulator: "Value '6 items' at 'monitors' ...".
Why: as Cause 1, on environment creation.
Fix: same formatter, plus the Monitor struct's rendering.
Traces: appconfig-environment-monitors-five-accepted-sixth-refused#task#10.

Cause 4 of 7: UpdateEnvironment Monitors count.
AWS: as Cause 3 — "[Monitor(alarmArn=..., alarmRoleArn=...), ...]" at 'monitors'.
Emulator: "Value '6 items' at 'monitors' ...".
Why: as Cause 3, on the update path.
Fix: same formatter reached from UpdateEnvironment's validation.
Traces: appconfig-update-environment-monitors-bound#task#11.

Cause 5 of 7: CreateConfigurationProfile Validators count.
AWS: Smithy ValidatorList @length max 2. Value slot holds "[Validator(type=JSON_SCHEMA, content=*** REDACTED ***), ...]" — note AWS renders the sensitive content member as the literal '*** REDACTED ***' rather than omitting the value.
Emulator: "Value '3 items' at 'validators' ...".
Why: as Cause 1, and the emulator never exercises the sensitive-member redaction AWS performs here.
Fix: same formatter, plus @sensitive-aware rendering of Validator$Content.
Traces: configuration-profile-two-validators-accepted-third-refused#task#3.

Cause 6 of 7: CreateApplication Tags key length.
AWS: Smithy TagKey @length 1..128 (TagMap key). Recorded Message: "1 validation error detected: Value '{<key>=<value>}' at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]" — the constraint is reported against 'tags' as a MAP KEY constraint, listing both bounds.
Emulator: a bespoke sentence, 'Tag key "<key>" is 129 characters long; a tag key may have at most 128 characters.' — not the ValidationException form at all.
Why: a client cannot parse the refusal with the same logic it uses for every other AppConfig validation error; the error no longer identifies the offending member path.
Fix: the tag-key validation in CreateApplication — route it through the shared map-key constraint formatter instead of a hand-written message.
Traces: appconfig-create-application-tag-key-length-bounds#task#3 (cluster also covers task#4).

Cause 7 of 7: StartExperimentRun dynamicExtensionParameters value length.
AWS: Smithy ParameterValueMap value targets StringWithLengthBetween1And2048 (@length 1..2048). Recorded Message: "1 validation error detected: Value at 'deploymentParameters.dynamicExtensionParameters' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 2048, Member must have length greater than or equal to 1]" — no value is quoted, the path stops at the map member, and both bounds are listed as a Map value constraint.
Emulator: quotes the oversize value (truncated, with a '... [2049 bytes]' marker) and extends the path to the individual key, 'deploymentParameters.dynamicExtensionParameters.<key>', reporting only the upper bound.
Why: as Cause 6 — the member path a client parses out of the error points at a key rather than the map member AWS names, and the emulator leaks a 2KB value AWS deliberately omits.
Fix: the map-value constraint formatter — report against the map member with no quoted value and both bounds.
Traces: start-experiment-run-dynamic-extension-parameter-value-length#task#9 (cluster also covers task#10).

## Evidence
All seven: expected_status 400 == actual_status 400; the only diverging key is $.Message.
Cause 1: expected "Value '{opt_a=v-a, ... opt_k=v-k}' at 'parameters' ..."; got "Value '11 entries' at 'parameters' ...".
Cause 2: expected "Value '{ON_DEPLOYMENT_BAKING=[Action(name=..., uri=..., roleArn=...)], ...}' at 'actions' ..."; got "Value '6 entries' at 'actions' ...".
Cause 3/4: expected "Value '[Monitor(alarmArn=..., alarmRoleArn=...), ... x6]' at 'monitors' ..."; got "Value '6 items' at 'monitors' ...".
Cause 5: expected "Value '[Validator(type=JSON_SCHEMA, content=*** REDACTED ***), x3]' at 'validators' ..."; got "Value '3 items' at 'validators' ...".
Cause 6: expected "1 validation error detected: Value '{<oversize key>=over-limit}' at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"; got 'Tag key "<oversize key>" is 129 characters long; a tag key may have at most 128 characters.'
Cause 7: expected "1 validation error detected: Value at 'deploymentParameters.dynamicExtensionParameters' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 2048, Member must have length greater than or equal to 1]"; got "1 validation error detected: Value 'tttt...[2049 bytes]' at 'deploymentParameters.dynamicExtensionParameters.<key>' failed to satisfy constraint: Member must have length less than or equal to 2048".
The concrete arns, names, keys and ids in each recording fill the template; the fixed text is the surrounding sentence.
Smithy (services/service-com-amazonaws-appconfig-amazonappconfig): ParameterValueMap @length 0..10 with value StringWithLengthBetween1And2048 @length 1..2048; ActionsMap @length 1..5; MonitorList @length 0..5; ValidatorList @length 0..2; TagKey @length 1..128.

## Steps to Reproduce
1. CreateExtensionAssociation with 11 Parameters entries (Cause 1); CreateExtension with 6 action points (Cause 2).
2. CreateEnvironment with 6 Monitors (Cause 3); UpdateEnvironment with 6 Monitors (Cause 4); CreateConfigurationProfile with 3 JSON_SCHEMA Validators (Cause 5).
3. CreateApplication with a 129-character tag key (Cause 6).
4. StartExperimentRun with DeploymentParameters.DynamicExtensionParameters carrying a 2049-byte value (Cause 7).
5. Compare each Message to the AWS form quoted under Evidence; replay the fixtures named under Traces.
