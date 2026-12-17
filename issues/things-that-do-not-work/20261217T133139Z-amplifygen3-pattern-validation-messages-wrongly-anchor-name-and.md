Issue-Source: trace-sweep-divergence
Issue-Trace: amplifygen3-branch-refusals-in-own-environment
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifygen3-branch-refusals-in-own-environment amplifygen3-environment-variables-and-app-tags amplifygen3-environment-variables-set-list-delete amplifygen3-source-upload-request-bounds amplifygen3-unknown-name-refusals
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3|GetBranch|4xx->4xx|$.message
Issue-Key: amplifygen3|PutEnvironmentVariables|4xx->4xx|$.message
Issue-Key: amplifygen3|DeleteSourceUpload|4xx->4xx|$.message
Issue-Key: amplifygen3|GetNetworkConnector|4xx->4xx|$.message
Issue-Key: amplifygen3|GetSourceUpload|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: 84dc49e2eb2c2948db3395b7c959c648082e3ae4

# amplifygen3 pattern validation messages wrongly anchor name and identifier regexes

> _Note: this issue was identified against the code base at commit `84dc49e2eb2c2948db3395b7c959c648082e3ae4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBranch

## Description
Same shared-validator fault as the ARN/domain bundle, reached through the service's name and identifier members. For an @pattern violation the emulator interpolates the modeled regex verbatim, `^` and `$` included; AWS renders it with those anchors removed. Status 400 and code ValidationException are correct in all 5 causes; only the message's trailing pattern token diverges.

AWS message template for one @pattern violation:
  "1 validation error detected: Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>"
Fixed text ends at "Member must satisfy regular expression pattern: "; <value> comes from the request, <memberPath> is the lowerCamel input path of the offending member, <pattern> is that member's modeled @pattern WITHOUT `^`/`$`. The generated names/ids in the recordings only fill <value>.

Related open issue 20261216T210043Z-amplifygen3-validationexception-for-a-pattern-violation-echoes-the-regex.md reports the same rendering fault for PutIdentityProviderConfig from the behavioral suite; it carries no replay key for the causes below.

Cause 1 of 5 - GetBranch, branchName (fixture amplifygen3-branch-refusals-in-own-environment, step task#8).
AWS: Smithy services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json - shape BranchName, @length 1..128, @pattern "^[a-z0-9]([a-z0-9-]*[a-z0-9])?$". Recorded 400 emits "...regular expression pattern: [a-z0-9]([a-z0-9-]*[a-z0-9])?".
Emulator: emits "...regular expression pattern: ^[a-z0-9]([a-z0-9-]*[a-z0-9])?$".

Cause 2 of 5 - PutEnvironmentVariables, environmentVariables.<n>.member.key (fixture amplifygen3-environment-variables-and-app-tags, step task#9).
AWS: the environment-variable key member carries @pattern "^[a-zA-Z]([a-zA-Z0-9_])*$"; recorded 400 emits it as "[a-zA-Z]([a-zA-Z0-9_])*". The member path "environmentVariables.1.member.key" is correct in the emulator.
Emulator: emits "^[a-zA-Z]([a-zA-Z0-9_])*$".

Cause 3 of 5 - DeleteSourceUpload, sourceUploadId (fixture amplifygen3-source-upload-request-bounds, step task#6).
AWS: Smithy shape SourceUploadId, @length 1..128, @pattern "^[a-zA-Z0-9-]+$"; recorded 400 emits "[a-zA-Z0-9-]+".
Emulator: emits "^[a-zA-Z0-9-]+$".

Cause 4 of 5 - GetNetworkConnector, networkConnectorName (fixture amplifygen3-unknown-name-refusals, step task#4).
AWS: Smithy shape NetworkConnectorName, @length 1..64, @pattern "^[a-zA-Z0-9]([a-zA-Z0-9_-]*[a-zA-Z0-9])?$"; recorded 400 emits "[a-zA-Z0-9]([a-zA-Z0-9_-]*[a-zA-Z0-9])?".
Emulator: emits the anchored form.

Cause 5 of 5 - GetSourceUpload, sourceUploadId (fixture amplifygen3-unknown-name-refusals, step task#11). Same SourceUploadId @pattern as cause 3; AWS unanchored, emulator "^[a-zA-Z0-9-]+$".

Why: clients and SDK wrappers that assert on, log-match, or locally re-apply the echoed pattern see a string AWS never produces, so message comparisons against the emulator fail even though the refusal itself is correct.

Fix: the shared request-validation stage that formats constraint violations into the ValidationException message (deserialize -> validate -> handle), not the five operation handlers: strip one leading `^` and one trailing `$` from the modeled @pattern before interpolation.

Traces: amplifygen3-branch-refusals-in-own-environment#task#8; amplifygen3-environment-variables-and-app-tags#task#9 (also amplifygen3-environment-variables-set-list-delete#task#9); amplifygen3-source-upload-request-bounds#task#6; amplifygen3-unknown-name-refusals#task#4 and #task#11.

## Evidence
Replay verdict: mismatch on all 5 clusters; expected_status == actual_status == 400, only $.message diverges.

Cause 1 (GetBranch, amplifygen3-branch-refusals-in-own-environment#task#8):
  expected: "1 validation error detected: Value 'Upper_Case_Branch' at 'branchName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]([a-z0-9-]*[a-z0-9])?"
  actual:   "... pattern: ^[a-z0-9]([a-z0-9-]*[a-z0-9])?$"

Cause 2 (PutEnvironmentVariables, amplifygen3-environment-variables-and-app-tags#task#9):
  expected: "1 validation error detected: Value '9THEME' at 'environmentVariables.1.member.key' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z]([a-zA-Z0-9_])*"
  actual:   "... pattern: ^[a-zA-Z]([a-zA-Z0-9_])*$"

Cause 3 (DeleteSourceUpload, amplifygen3-source-upload-request-bounds#task#6):
  expected: "... Value 'upload_id_1' at 'sourceUploadId' ... pattern: [a-zA-Z0-9-]+"
  actual:   "... pattern: ^[a-zA-Z0-9-]+$"

Cause 4 (GetNetworkConnector, amplifygen3-unknown-name-refusals#task#4):
  expected: "... Value 'dotted.name' at 'networkConnectorName' ... pattern: [a-zA-Z0-9]([a-zA-Z0-9_-]*[a-zA-Z0-9])?"
  actual:   "... pattern: ^[a-zA-Z0-9]([a-zA-Z0-9_-]*[a-zA-Z0-9])?$"

Cause 5 (GetSourceUpload, amplifygen3-unknown-name-refusals#task#11):
  expected: "... Value 'dotted.id' at 'sourceUploadId' ... pattern: [a-zA-Z0-9-]+"
  actual:   "... pattern: ^[a-zA-Z0-9-]+$"

Fixed vs variable: fixed text is everything through "Member must satisfy regular expression pattern: "; the quoted value and member path are taken from the request and are correct; the only defect is the `^`/`$` on the pattern.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Cause 1: GetBranch with branchName='Upper_Case_Branch' (fixture amplifygen3-branch-refusals-in-own-environment, step task#8); read $.message.
3. Cause 2: PutEnvironmentVariables with an environment variable whose key is '9THEME' (leading digit) (fixture amplifygen3-environment-variables-and-app-tags, step task#9).
4. Cause 3: DeleteSourceUpload with sourceUploadId='upload_id_1' (underscore) (fixture amplifygen3-source-upload-request-bounds, step task#6).
5. Cause 4: GetNetworkConnector with networkConnectorName='dotted.name' (fixture amplifygen3-unknown-name-refusals, step task#4).
6. Cause 5: GetSourceUpload with sourceUploadId='dotted.id' (fixture amplifygen3-unknown-name-refusals, step task#11).
7. Each returns 400/ValidationException with the right value and member path, but the trailing pattern token carries `^` and `$`.
