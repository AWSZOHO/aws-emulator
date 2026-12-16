Issue-Source: trace-sweep-divergence
Issue-Trace: cloudextensions-profile-entry-lifecycle
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudextensions-profile-entry-lifecycle cloudextensions-profile-entry-execution-role-grammar cloudextensions-profile-entry-tags-and-settings-update cloudextensions-profile-update-and-pinned-extension-release cloudextensions-profile-entry-grammar-and-tag-limits
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions|CreateProfileEntry|2xx->4xx|$.approvedCapabilities
Issue-Key: cloudextensions|CreateProfileEntry|2xx->4xx|$.arn
Issue-Key: cloudextensions|CreateProfileEntry|2xx->4xx|$.createdAt
Issue-Key: cloudextensions|CreateProfileEntry|2xx->4xx|$.description
Issue-Key: cloudextensions|CreateProfileEntry|2xx->4xx|$.effectiveSettings
Issue-Key: cloudextensions|CreateProfileEntry|2xx->4xx|$.extensionDisplayName
Issue-Key: cloudextensions|CreateProfileEntry|2xx->4xx|$.extensionId
Issue-Key: cloudextensions|CreateProfileEntry|2xx->4xx|$.id
Issue-Key: cloudextensions|CreateProfileEntry|2xx->4xx|$.inherited
Issue-Key: cloudextensions|CreateProfileEntry|2xx->4xx|$.interfaces
Issue-Key: cloudextensions|CreateProfileEntry|2xx->4xx|$.latestVersion
Issue-Key: cloudextensions|CreateProfileEntry|2xx->4xx|$.name
Issue-Key: cloudextensions|CreateProfileEntry|2xx->4xx|$.profileId
Issue-Key: cloudextensions|CreateProfileEntry|2xx->4xx|$.profileName
Issue-Key: cloudextensions|CreateProfileEntry|2xx->4xx|$.resolvedVersion
Issue-Key: cloudextensions|CreateProfileEntry|2xx->4xx|$.updatedAt
Issue-Key: cloudextensions|CreateProfileEntry|2xx->4xx|$.versionPolicy
Issue-Key: cloudextensions|CreateProfileEntry|2xx->4xx|status
Issue-Key: cloudextensions|CreateProfileEntry|2xx->4xx|$.executionRole
Issue-Key: cloudextensions|CreateProfileEntry|4xx->4xx|$.conflict
Issue-Key: cloudextensions|CreateProfileEntry|4xx->4xx|$.message
Issue-Key: cloudextensions|CreateProfileEntry|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cloudextensions|CreateProfileEntry|4xx->4xx|status
Issue-Key: cloudextensions|GetProfileEntry|2xx->4xx|$.approvedCapabilities
Issue-Key: cloudextensions|GetProfileEntry|2xx->4xx|$.arn
Issue-Key: cloudextensions|GetProfileEntry|2xx->4xx|$.createdAt
Issue-Key: cloudextensions|GetProfileEntry|2xx->4xx|$.description
Issue-Key: cloudextensions|GetProfileEntry|2xx->4xx|$.effectiveSettings
Issue-Key: cloudextensions|GetProfileEntry|2xx->4xx|$.extensionDisplayName
Issue-Key: cloudextensions|GetProfileEntry|2xx->4xx|$.extensionId
Issue-Key: cloudextensions|GetProfileEntry|2xx->4xx|$.id
Issue-Key: cloudextensions|GetProfileEntry|2xx->4xx|$.inherited
Issue-Key: cloudextensions|GetProfileEntry|2xx->4xx|$.interfaces
Issue-Key: cloudextensions|GetProfileEntry|2xx->4xx|$.latestVersion
Issue-Key: cloudextensions|GetProfileEntry|2xx->4xx|$.name
Issue-Key: cloudextensions|GetProfileEntry|2xx->4xx|$.profileId
Issue-Key: cloudextensions|GetProfileEntry|2xx->4xx|$.profileName
Issue-Key: cloudextensions|GetProfileEntry|2xx->4xx|$.resolvedVersion
Issue-Key: cloudextensions|GetProfileEntry|2xx->4xx|$.updatedAt
Issue-Key: cloudextensions|GetProfileEntry|2xx->4xx|$.versionPolicy
Issue-Key: cloudextensions|GetProfileEntry|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: d58ebddc301eb56615a7263737d074c9314eb30a

# CreateProfileEntry rejects valid entry creation, so entries never exist

> _Note: this issue was identified against the code base at commit `d58ebddc301eb56615a7263737d074c9314eb30a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProfileEntry

## Description
CreateProfileEntry answers 400 ValidationException for requests AWS accepts with 201, so no profile entry is ever created and everything downstream of an entry (re-create conflict, GetProfileEntry, the profile's entryCount) diverges too. Six causes, all on cloudextensions.

Cause 1 of 6: a valid CreateProfileEntry is refused.
AWS: Smithy CreateProfileEntry POST /profiles/{profileIdentifier}/entries, success code 201, returning id, name, arn, profileId, profileName, extensionId, extensionDisplayName, versionPolicy, resolvedVersion, latestVersion, createdAt, updatedAt, effectiveSettings, approvedCapabilities, inherited and interfaces. The recorded call binds extension 'aws:parameterstore' with a MANUAL version policy pinned to 1.0.0, settings that resolve to effectiveSettings {maxCacheEntries: 3000, ttlSeconds: 120} and an approved capability path 'parameterStoreRead'; AWS answers 201 with that body.
Emulator: answers 400 with ValidationException (x-amzn-errortype: ValidationException, message 'The request was malformed or contained invalid parameter values.') and stores nothing - the whole output is absent.
Hypothesis: one of the handler's semantic checks is stricter than the catalog it checks against - the seeded extension catalog for aws:parameterstore does not declare the settings keys ('maxCacheEntries'/'ttlSeconds') or the capability path ('parameterStoreRead') the recording uses, so `unknown_setting` / `capability_at` refuse a request AWS accepts (services/service-com-amazonaws-cloudextensions-controlplane/src/ops/create_profile_entry.rs lines ~375-408, against the catalog seeded in src/state/catalog.rs).
Why: the service's central write operation is unusable - no client can bind an extension to a profile, so every workflow built on profile entries is dead.
Fix: the CreateProfileEntry handler's settings/capability/interface validation and the seeded extension catalog it validates against.
Traces: cloudextensions-profile-entry-lifecycle#task#2.

Cause 2 of 6: the same refusal on an entry created with an executionRole.
AWS: 201 with the entry, including approvedCapabilities, effectiveSettings {maxCacheEntries: 3000, ttlSeconds: 120}, interfaces {serviceSdk: {http: {basePath: 'parameterstore'}}}, versionPolicy {updateStrategy: 'AUTOMATIC', versionSelector: '1.x.x'} and the inherited profile defaults.
Emulator: 400, empty body.
Why: as cause 1; also blocks the role-grammar and tag/settings-update fixtures whose setup depends on an entry existing.
Fix: as cause 1.
Traces: cloudextensions-profile-entry-execution-role-grammar#setup#3 (cluster also covers cloudextensions-profile-entry-tags-and-settings-update#setup#2 and cloudextensions-profile-update-and-pinned-extension-release#task#13).

Cause 3 of 6: the same refusal with a valid IAM role ARN.
AWS: 201, echoing executionRole (RoleArn, pattern ^arn:[a-z0-9-]+:iam:[a-z0-9-]*:[0-9]{0,12}:role/[a-zA-Z0-9/_+=,.@-]+$) in the entry.
Emulator: 400, empty body.
Why: as cause 1.
Fix: as cause 1.
Traces: cloudextensions-profile-entry-grammar-and-tag-limits#task#9.

Cause 4 of 6: a second entry for the same extension answers 400 instead of 409.
AWS: "Each profile can have one entry per extension" - a second CreateProfileEntry for an extension the profile already has is the modelled ConflictException, HTTP 409, whose body carries conflict.dependencyState with dependency 'ProfileEntry', the existing entry's identifier and problem 'EXTENSION_ALREADY_IN_PROFILE'.
Emulator: 400 ValidationException with message 'The request was malformed or contained invalid parameter values.' and no conflict member (it never created the first entry, so the uniqueness rule is never reached).
Why: a client cannot distinguish "already bound" (retry/adopt) from "bad request" (fix and resubmit); the 409 contract and its conflict detail are gone.
Fix: as cause 1, plus the ConflictException construction for the one-entry-per-extension rule (ConflictException's summary text is covered by the error-body issue filed for this service).
Traces: cloudextensions-profile-entry-lifecycle#task#3.

Cause 5 of 6: GetProfileEntry answers 404 for the entry that should exist.
AWS: Smithy GetProfileEntry GET /profiles/{profileIdentifier}/entries/{identifier} returns 200 with the entry and its computed projection (extensionDisplayName, resolvedVersion/latestVersion, inherited defaults, effectiveSettings, approvedCapabilities, interfaces).
Emulator: 404 with no entry body.
Why: the read side reports a resource the service claims to support as nonexistent.
Fix: follows cause 1 - no entry was stored; no separate read-path defect is implied.
Traces: cloudextensions-profile-entry-lifecycle#task#4.

Cause 6 of 6: the same 404 after an update-and-pin workflow.
AWS: 200 with the pinned entry (versionPolicy {updateStrategy: 'MANUAL', versionSelector: '1.0.0'}, resolvedVersion 1.0.0, effectiveSettings {maxCacheEntries: 3000, ttlSeconds: 60}).
Emulator: 404, empty body.
Why: as cause 5.
Fix: follows cause 1.
Traces: cloudextensions-profile-update-and-pinned-extension-release#task#14.

## Evidence
Replay of trace set simparity-wire-aws-v1 (6 divergence clusters, verdict=mismatch):
- cloudextensions-profile-entry-lifecycle#task#2 CreateProfileEntry: status expected 201, got 400; all 18 output members missing (approvedCapabilities, arn, createdAt, description, effectiveSettings, extensionDisplayName, extensionId, id, inherited, interfaces, latestVersion, name, profileId, profileName, resolvedVersion, updatedAt, versionPolicy).
- cloudextensions-profile-entry-execution-role-grammar#setup#3 CreateProfileEntry: status expected 201, got 400; affected_count 3 (also cloudextensions-profile-entry-tags-and-settings-update#setup#2, cloudextensions-profile-update-and-pinned-extension-release#task#13).
- cloudextensions-profile-entry-grammar-and-tag-limits#task#9 CreateProfileEntry: status expected 201, got 400.
- cloudextensions-profile-entry-lifecycle#task#3 CreateProfileEntry: status expected 409, got 400; $.conflict missing (expected {'dependencyState': {'dependency': 'ProfileEntry', 'identifier': <entry id>, 'problem': 'EXTENSION_ALREADY_IN_PROFILE'}}); $.message 'The request was malformed or contained invalid parameter values.' vs recorded 'Conflicting request'; x-amzn-errortype ValidationException instead of the recorded error type.
- cloudextensions-profile-entry-lifecycle#task#4 GetProfileEntry: status expected 200, got 404; whole entry body missing.
- cloudextensions-profile-update-and-pinned-extension-release#task#14 GetProfileEntry: status expected 200, got 404; whole entry body missing.
Smithy: CreateProfileEntry http {POST /profiles/{profileIdentifier}/entries, code 201}, errors ConflictException(409) / ResourceNotFoundException(404) / ServiceQuotaExceededException(402) / ValidationException(400).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. POST /profiles to create a profile.
3. POST /profiles/{profileIdentifier}/entries binding extensionIdentifier 'aws:parameterstore' with a MANUAL versionPolicy pinned to 1.0.0, settings {ttlSeconds: 120, maxCacheEntries: 3000} and approve ['parameterStoreRead'] - the emulator answers 400 ValidationException instead of 201.
4. Repeat the same POST - it answers 400 instead of 409 ConflictException with conflict.dependencyState.problem 'EXTENSION_ALREADY_IN_PROFILE'.
5. GET /profiles/{profileIdentifier}/entries/{entryIdentifier} - 404 instead of 200, and the owning profile's entryCount stays 0.
