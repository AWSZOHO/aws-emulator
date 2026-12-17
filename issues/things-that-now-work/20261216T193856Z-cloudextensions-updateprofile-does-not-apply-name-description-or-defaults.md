Issue-Source: trace-sweep-divergence
Issue-Trace: cloudextensions-profile-update-and-pinned-extension-release
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudextensions-profile-update-and-pinned-extension-release
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions|GetProfile|4xx->2xx|$.identifier
Issue-Key: cloudextensions|GetProfile|4xx->2xx|$.message
Issue-Key: cloudextensions|GetProfile|4xx->2xx|$.resourceType
Issue-Key: cloudextensions|GetProfile|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cloudextensions|GetProfile|4xx->2xx|status
Issue-Key: cloudextensions|GetProfile|2xx->4xx|$.arn
Issue-Key: cloudextensions|GetProfile|2xx->4xx|$.createdAt
Issue-Key: cloudextensions|GetProfile|2xx->4xx|$.description
Issue-Key: cloudextensions|GetProfile|2xx->4xx|$.entryCount
Issue-Key: cloudextensions|GetProfile|2xx->4xx|$.extensionDefaults
Issue-Key: cloudextensions|GetProfile|2xx->4xx|$.id
Issue-Key: cloudextensions|GetProfile|2xx->4xx|$.name
Issue-Key: cloudextensions|GetProfile|2xx->4xx|$.updatedAt
Issue-Key: cloudextensions|GetProfile|2xx->4xx|status
Issue-Key: cloudextensions|GetProfile|2xx->2xx|$.extensionDefaults.interfaceDefaults.http.authentication.runtimeCredentials
Issue-Key: cloudextensions|GetProfile|2xx->2xx|$.name
Issue-Related: 20261216T193856Z-cloudextensions-createprofile-drops-extensiondefaults-and-description-from-stored-profile.md
Issue-Related: 20261216T193856Z-cloudextensions-profile-and-extension-timestamps-serialized-as-epoch-numbers.md
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: d58ebddc301eb56615a7263737d074c9314eb30a

# UpdateProfile does not apply name, description or defaults changes

> _Note: this issue was identified against the code base at commit `d58ebddc301eb56615a7263737d074c9314eb30a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProfile

## Description
A successful UpdateProfile leaves the stored profile unchanged: the new description is not applied, the new name is not applied and the profile stays reachable under its OLD name and unreachable under the new one. Five causes, all on cloudextensions.

Cause 1 of 5: an updated description is not visible on the next read.
AWS: Smithy UpdateProfile (PATCH /profiles/{identifier}) takes description as ClearableDescription_256 and documents "Only provided fields are changed"; GetProfileOutput.description then reports the NEW value.
Emulator: GetProfile still returns the description the profile was created with instead of the edited one (recorded 'Edited description of the test application', served 'Holds the extensions of one test application').
Why: an update reported as successful is silently lost, so a client's read-after-write sees stale configuration and a reconciliation loop edits forever.
Fix: the UpdateProfile handler's write into profile state - the provided members must be applied to the stored record before it is projected.
Traces: cloudextensions-profile-update-and-pinned-extension-release#task#3.

Cause 2 of 5: the profile is still resolvable under its pre-update name.
AWS: a profile is looked up by id or name; after the name is changed, the old name names no profile, so GetProfile is the modelled ResourceNotFoundException - HTTP 404, body message 'Resource cannot be found' with resourceType 'Profile' and identifier echoing the name that was looked up (Smithy ResourceNotFoundException: message @required - "A short summary that is the same for every ResourceNotFoundException" - plus resourceType and identifier).
Emulator: answers 200 with the profile for the OLD name and emits no error members at all.
Why: two names resolve to one profile, so a client that recreates a profile under the freed name gets the wrong resource or a spurious conflict.
Fix: the UpdateProfile handler's name index maintenance in profile state.
Traces: cloudextensions-profile-update-and-pinned-extension-release#task#5.

Cause 3 of 5: the profile is NOT resolvable under its new name.
AWS: after a rename, GetProfile on the new name returns 200 with the full profile (id, name, arn, entryCount, createdAt, updatedAt, description, extensionDefaults).
Emulator: answers 404 - the renamed profile cannot be read under the name the update set.
Why: the identifier the service just accepted does not address the resource, so every subsequent call in a client's workflow fails.
Fix: same name index maintenance as cause 2.
Traces: cloudextensions-profile-update-and-pinned-extension-release#task#6.

Cause 4 of 5: GetProfile reports the stale name, a stale description and no nested defaults.
AWS: GetProfileOutput.name @required reports the profile's CURRENT name; the recorded body carries the post-update name, no description (the update cleared it - UpdateProfileInput.description is ClearableDescription_256, pattern ^$|..., so an empty string removes it) and extensionDefaults.interfaceDefaults.http.authentication.runtimeCredentials = {}.
Emulator: $.name is the pre-update name, $.description is the pre-update description, and the nested runtimeCredentials structure is missing.
Why: a client cannot observe any part of an accepted update, including clearing a field.
Fix: the UpdateProfile write path (apply + clear semantics) and the profile read projection for empty nested structures.
Traces: cloudextensions-profile-update-and-pinned-extension-release#task#8.

Cause 5 of 5: the same stale projection after the profile's entry was created.
AWS: the recorded GetProfile reports the post-update name, entryCount 1 and extensionDefaults.interfaceDefaults.http.authentication.runtimeCredentials = {}.
Emulator: $.name is still the pre-update name, $.entryCount is 0 and the nested runtimeCredentials structure is missing.
Why: as above, compounded - neither the rename nor the profile's entry is reflected in the profile a client reads.
Fix: UpdateProfile write path as above; the entryCount half follows from the CreateProfileEntry defect filed separately.
Traces: cloudextensions-profile-update-and-pinned-extension-release#task#15.

## Evidence
Replay of trace set simparity-wire-aws-v1 (5 divergence clusters, verdict=mismatch):
- #task#3 GetProfile 200: $.description value_mismatch (expected 'Edited description of the test application', got 'Holds the extensions of one test application').
- #task#5 GetProfile: status expected 404, got 200; $.message / $.resourceType / $.identifier / $headers.x-amzn-errortype all missing (recorded: message 'Resource cannot be found', resourceType 'Profile', identifier the looked-up name).
- #task#6 GetProfile: status expected 200, got 404; whole body missing ($.arn, $.id, $.name, $.entryCount, $.description, $.extensionDefaults, timestamps).
- #task#8 GetProfile 200: $.name value_mismatch (expected the post-rename name, got the pre-rename name); $.description unexpected_present; $.extensionDefaults.interfaceDefaults.http.authentication.runtimeCredentials missing (expected {}).
- #task#15 GetProfile 200: $.name value_mismatch (same), $.entryCount expected 1 got 0, nested runtimeCredentials missing.
All five in fixture cloudextensions-profile-update-and-pinned-extension-release.
Smithy: UpdateProfile PATCH /profiles/{identifier}, input name (Name, len 2..32) / description (ClearableDescription_256) / extensionDefaults; GetProfileOutput.name @required; ResourceNotFoundException httpError 404 with message @required + resourceType + identifier.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. POST /profiles to create a profile with a description.
3. PATCH /profiles/{identifier} setting a new name and a new description (and an empty-string description to clear it).
4. GET /profiles/{old-name} - answers 200 instead of 404 ResourceNotFoundException.
5. GET /profiles/{new-name} - answers 404 instead of 200.
6. GET /profiles/{id} - name and description are the pre-update values and extensionDefaults.interfaceDefaults.http.authentication.runtimeCredentials is absent.
