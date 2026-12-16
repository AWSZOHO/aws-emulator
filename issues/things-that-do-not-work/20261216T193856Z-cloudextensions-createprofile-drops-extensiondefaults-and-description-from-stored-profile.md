Issue-Source: trace-sweep-divergence
Issue-Trace: cloudextensions-list-tags-arn-length-bound
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudextensions-list-tags-arn-length-bound cloudextensions-profile-description-length-bound cloudextensions-profile-entry-execution-role-grammar cloudextensions-profile-entry-grammar-and-tag-limits cloudextensions-profile-entry-tags-and-settings-update cloudextensions-untag-key-length-bound
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions|CreateProfile|2xx->2xx|$.extensionDefaults
Issue-Key: cloudextensions|GetProfile|2xx->2xx|$.description
Issue-Key: cloudextensions|GetProfile|2xx->2xx|$.extensionDefaults
Issue-Key: cloudextensions|GetProfile|2xx->2xx|$.entryCount
Issue-Related: 20261216T193856Z-cloudextensions-profile-and-extension-timestamps-serialized-as-epoch-numbers.md
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: d58ebddc301eb56615a7263737d074c9314eb30a

# CreateProfile drops extensionDefaults and description from stored profile

> _Note: this issue was identified against the code base at commit `d58ebddc301eb56615a7263737d074c9314eb30a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProfile

## Description
A profile created with extensionDefaults and/or a description does not report them back: the create response and every later read of the profile omit extensionDefaults entirely, and the description does not round-trip. Four causes, all on cloudextensions.

Cause 1 of 4: CreateProfile response omits extensionDefaults.
AWS: Smithy CreateProfileInput.extensionDefaults targets ExtensionDefaults (executionRole + interfaceDefaults) and CreateProfileOutput carries extensionDefaults back; the recorded 201 body returns the defaults as submitted, including a nested empty structure ({'interfaceDefaults': {'http': {'authentication': {'runtimeCredentials': {}}}}}) - an empty modelled structure is a PRESENT member, not an absent one.
Emulator: 201 with $.extensionDefaults absent (got None).
Why: a client that sets profile-wide defaults (e.g. a runtime-credentials authentication default) cannot confirm they were accepted, and anything it derives from the response's defaults is missing.
Fix: the CreateProfile handler's response projection / profile state - the submitted ExtensionDefaults must be stored and serialized, and a nested structure with no set members must still be emitted as {}.
Traces: cloudextensions-list-tags-arn-length-bound#setup#1 (cluster also covers cloudextensions-profile-description-length-bound#setup#1, cloudextensions-profile-entry-execution-role-grammar#setup#1, cloudextensions-profile-entry-grammar-and-tag-limits#task#3, cloudextensions-profile-entry-tags-and-settings-update#setup#1, cloudextensions-untag-key-length-bound#setup#1).

Cause 2 of 4: GetProfile omits the description the profile was created with.
AWS: Smithy GetProfileOutput.description (Description_256, len 1..256) is returned when the profile has one; the recording shows the description given at CreateProfile read back verbatim.
Emulator: $.description missing (got None) on a profile created with a 256-character description, and $.extensionDefaults missing too.
Why: a caller reading a profile sees no description, so a console or an inventory tool reports the profile as undescribed and an edit-then-write round trip silently erases it.
Fix: the CreateProfile handler's write into profile state (the description is not persisted) and the shared profile read projection.
Traces: cloudextensions-profile-description-length-bound#task#3 (cluster also covers that fixture's task#5).

Cause 3 of 4: GetProfile omits extensionDefaults on a later read.
AWS: GetProfileOutput.extensionDefaults - "Default values used by the extensions in this profile" - is returned for a profile that has defaults.
Emulator: $.extensionDefaults missing.
Why: profile-level defaults are invisible to every reader, so a client cannot tell which defaults its entries inherit.
Fix: same persistence/projection path as cause 1.
Traces: cloudextensions-profile-description-length-bound#task#7.

Cause 4 of 4: GetProfile body disagrees with the recording on description, extensionDefaults and entryCount.
AWS: the recorded GetProfile body for this profile carries NO description, carries extensionDefaults, and reports entryCount 1 (the profile holds one entry).
Emulator: returns a description ('Profile holding one extension entry') the recording does not have, omits extensionDefaults, and reports entryCount 0 (its timestamps are also numeric - see the timestamp issue).
Why: the description member is reported inconsistently with what the service stored (absent where AWS has none, missing where AWS has one), and entryCount under-reports the profile's entries, so a client paging or sizing a profile's entries gets the wrong answer.
Fix: the profile read projection plus the description write/clear path; entryCount follows from the entry-creation defect filed separately for CreateProfileEntry.
Traces: cloudextensions-profile-entry-grammar-and-tag-limits#task#13.

## Evidence
Replay of trace set simparity-wire-aws-v1 (4 divergence clusters, verdict=mismatch):
- cloudextensions-list-tags-arn-length-bound#setup#1 CreateProfile 201 (expected 201): $.extensionDefaults missing (expected {'interfaceDefaults': {'http': {'authentication': {'runtimeCredentials': {}}}}}, got None); affected_count 6.
- cloudextensions-profile-description-length-bound#task#3 GetProfile 200: $.description missing (expected the 256-char description submitted at create, got None); $.extensionDefaults missing.
- cloudextensions-profile-description-length-bound#task#7 GetProfile 200: $.extensionDefaults missing.
- cloudextensions-profile-entry-grammar-and-tag-limits#task#13 GetProfile 200: $.entryCount value_mismatch (expected 1, got 0); $.extensionDefaults missing; $.description unexpected_present (expected None, got 'Profile holding one extension entry').
Smithy: CreateProfileInput.extensionDefaults / CreateProfileOutput.extensionDefaults -> ExtensionDefaults; GetProfileOutput.description -> Description_256 (len 1..256); GetProfileOutput.entryCount @required.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. POST /profiles with a body carrying both a description and extensionDefaults (e.g. extensionDefaults.interfaceDefaults.http.authentication.runtimeCredentials = {}).
3. The 201 body omits extensionDefaults.
4. GET /profiles/{identifier}: extensionDefaults is still absent and the description submitted at create is not returned.
5. Create an entry in the profile and GET the profile again: entryCount is 0.
