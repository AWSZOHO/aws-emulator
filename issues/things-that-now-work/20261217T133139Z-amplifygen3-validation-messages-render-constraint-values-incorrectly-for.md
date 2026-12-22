Issue-Source: trace-sweep-divergence
Issue-Trace: amplifygen3-app-create-read-list-delete
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifygen3-app-create-read-list-delete amplifygen3-cache-operations-refused-without-deployment amplifygen3-delete-environment-variables-by-key amplifygen3-deployment-reads-and-refusals
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3|CreateApp|4xx->4xx|$.message
Issue-Key: amplifygen3|StartCacheRevalidation|4xx->4xx|$.message
Issue-Key: amplifygen3|DeleteEnvironmentVariables|4xx->4xx|$.message
Issue-Key: amplifygen3|CreateDeployment|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: 84dc49e2eb2c2948db3395b7c959c648082e3ae4

# amplifygen3 validation messages render constraint values incorrectly for collections and long strings

> _Note: this issue was identified against the code base at commit `84dc49e2eb2c2948db3395b7c959c648082e3ae4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApp

## Description
The ValidationException message's "Value '<value>'" slot must carry the REJECTED VALUE as AWS renders it. For collection members and for over-long strings the emulator substitutes something else - an item count, a truncation marker, or a per-element path - so the message diverges even though status 400, code ValidationException and the constraint phrasing are correct.

AWS's rules, as the recordings show them:
  - a list member is rendered as its bracketed element rendering, e.g. "[]" for an empty list and "[<element>, ...]" for a populated one - never a count like "0 items";
  - an over-long string is rendered IN FULL, never truncated with an elision or a byte count;
  - when the elements of a list violate a member-level constraint, AWS reports ONE violation against the LIST member, with the composite constraint text "Member must satisfy constraint: [<c1>, <c2>, ...]", not one violation per element path.

Cause 1 of 4 - CreateApp, defaultEnvironmentsConfiguration (fixture amplifygen3-app-create-read-list-delete, step task#6).
AWS: Smithy services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json - CreateApp input member DefaultEnvironmentsConfiguration, @required, list, @length min 2 max 2; CreateApp models ValidationException (HTTP 400). Recorded 400 renders the one-element list as its full bracketed element rendering, then "failed to satisfy constraint: Member must have length greater than or equal to 2".
Emulator: renders the value as "1 items" instead of the bracketed list rendering.

Cause 2 of 4 - StartCacheRevalidation, cacheTags (fixture amplifygen3-cache-operations-refused-without-deployment, step task#7).
AWS: the cacheTags list member carries @length min 1; recorded 400 renders an empty list as "[]".
Emulator: renders it as "0 items".

Cause 3 of 4 - DeleteEnvironmentVariables, keys (fixture amplifygen3-delete-environment-variables-by-key, step task#6).
AWS: the keys list member; its element constrains @length 1..128 and @pattern "^[a-zA-Z]([a-zA-Z0-9_])*$". Recorded 400 reports ONE violation at the LIST member path 'keys', rendering the value as the bracketed list "[<key>]" and the constraint as the composite "Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z]([a-zA-Z0-9_])*]".
Emulator: reports the violation against the ELEMENT path 'keys.1.member' with a bare single-constraint message and the anchored pattern, so both the member path and the constraint rendering diverge.

Cause 4 of 4 - CreateDeployment, description (fixture amplifygen3-deployment-reads-and-refusals, step task#10).
AWS: the description member carries @length max 256; recorded 400 quotes the whole over-long value and then "failed to satisfy constraint: Member must have length less than or equal to 256".
Emulator: quotes a truncated prefix followed by an elision and a byte count ("... [257 bytes]"), a marker AWS never emits.

Why: the error message is a requirement. A client that shows AWS's message to a user, asserts on it, or parses the quoted value to identify which input to correct gets a string AWS never produces - a count instead of the list, an elided value, or a member path ('keys.1.member') that does not name the request field AWS blames ('keys'). The last one actively misdirects a caller to a per-element path when AWS reports the collection.

Fix: the shared request-validation stage that formats constraint violations into the ValidationException message (deserialize -> validate -> handle), specifically its value-rendering and violation-aggregation helpers - not the four operation handlers. Render list values as bracketed element renderings, never truncate the quoted string, and aggregate element-level constraint failures into a single composite violation attributed to the list member.

Traces: amplifygen3-app-create-read-list-delete#task#6; amplifygen3-cache-operations-refused-without-deployment#task#7 (also #task#12); amplifygen3-delete-environment-variables-by-key#task#6; amplifygen3-deployment-reads-and-refusals#task#10.

## Evidence
Replay verdict: mismatch on all 4 clusters; expected_status == actual_status == 400, only $.message diverges.

Cause 1 (CreateApp, amplifygen3-app-create-read-list-delete#task#6):
  expected: "1 validation error detected: Value '[DefaultEnvironmentConfiguration(environmentType=PRODUCTION, environmentPermissionsConfig=EnvironmentPermissionsConfigRequest(executionRoleArn=<roleArn>, permissionMode=null), environmentNetworkConfig=null, backend=null)]' at 'defaultEnvironmentsConfiguration' failed to satisfy constraint: Member must have length greater than or equal to 2"
  actual:   "1 validation error detected: Value '1 items' at 'defaultEnvironmentsConfiguration' failed to satisfy constraint: Member must have length greater than or equal to 2"
  (the roleArn inside the rendering is a per-run value; the bracketed element rendering itself is the requirement)

Cause 2 (StartCacheRevalidation, amplifygen3-cache-operations-refused-without-deployment#task#7):
  expected: "1 validation error detected: Value '[]' at 'cacheTags' failed to satisfy constraint: Member must have length greater than or equal to 1"
  actual:   "1 validation error detected: Value '0 items' at 'cacheTags' failed to satisfy constraint: Member must have length greater than or equal to 1"

Cause 3 (DeleteEnvironmentVariables, amplifygen3-delete-environment-variables-by-key#task#6):
  expected: "1 validation error detected: Value '[9_STARTS_WITH_DIGIT]' at 'keys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z]([a-zA-Z0-9_])*]"
  actual:   "1 validation error detected: Value '9_STARTS_WITH_DIGIT' at 'keys.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z]([a-zA-Z0-9_])*$"
  Three divergences here: value not bracketed, member path 'keys.1.member' instead of 'keys', and single-constraint text instead of the composite list.

Cause 4 (CreateDeployment, amplifygen3-deployment-reads-and-refusals#task#10):
  expected: the full 257-character 'a' value quoted, then "' at 'description' failed to satisfy constraint: Member must have length less than or equal to 256"
  actual:   a 245-ish-character prefix followed by "... [257 bytes]", then the same tail.

Fixed vs variable: the constraint phrasings and the "N validation error(s) detected: Value '" / "' at '" scaffolding are fixed text and are correct in all four. The quoted value and member path are taken from the request; it is exactly their RENDERING that is wrong.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Cause 1: CreateApp with exactly ONE DefaultEnvironmentsConfiguration entry (@length min 2) (fixture amplifygen3-app-create-read-list-delete, step task#6). $.message quotes '1 items' instead of the bracketed element rendering.
3. Cause 2: StartCacheRevalidation with cacheTags=[] (fixture amplifygen3-cache-operations-refused-without-deployment, step task#7). $.message quotes '0 items' instead of '[]'.
4. Cause 3: DeleteEnvironmentVariables with keys=['9_STARTS_WITH_DIGIT'] (leading digit violates the element @pattern) (fixture amplifygen3-delete-environment-variables-by-key, step task#6). $.message blames 'keys.1.member' with one constraint; AWS blames 'keys' with the composite constraint list and a bracketed value.
5. Cause 4: CreateDeployment with a description of 257 characters (@length max 256) (fixture amplifygen3-deployment-reads-and-refusals, step task#10). $.message truncates the quoted value and appends '... [257 bytes]'.
6. All four return 400/ValidationException; only the rendered value, member path or constraint aggregation diverges.
