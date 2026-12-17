Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.update-user-profile-unsupported-status-rejected
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone.update-user-profile-unsupported-status-rejected|run#11|AssertionError|assert message.startswith("Error while updating user profile '") and message.endswith(
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 628f580af112176c746d560fd54656a0f591a123

# UpdateUserProfile refuses the modeled status ASSIGNED as an enum-constraint violation instead of an invalid status update

> _Note: this issue was identified against the code base at commit `628f580af112176c746d560fd54656a0f591a123`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateUserProfile

## Description
Cause 1 of 1: UpdateUserProfile rejects the request-level enum value ASSIGNED with a generic "failed to satisfy constraint: Member must satisfy enum value set" message, as if ASSIGNED were not a member of UserProfileStatus at all. Failing check ids: datazone.update-user-profile-unsupported-status-rejected.

AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json): UpdateUserProfile input member `status` targets enum UserProfileStatus whose values are [ASSIGNED, NOT_ASSIGNED, ACTIVATED, DEACTIVATED] — ASSIGNED is a MODELED, wire-legal value, so it passes enum validation. UpdateUserProfile models ValidationException (client, HTTP 400). Recorded behavior: setting an IAM_ROLE user profile to ASSIGNED is refused at the business-rule layer, not the enum layer, with code ValidationException and a message whose template is the fixed text `Error while updating user profile '` + the user-profile id taken from the request/state + the fixed text `' due to invalid status update`. The refusal leaves the profile untouched (status stays ACTIVATED with its iam.arn unchanged), and the neighbouring legal transition to DEACTIVATED is accepted.

Emulator: returns ValidationException (code is right) but with the message `Error while updating user profile '<profile-id>' : 1 validation error detected: Value at 'status' failed to satisfy constraint: Member must satisfy enum value set: [ACTIVATED, DEACTIVATED]` — it advertises an enum value set of only [ACTIVATED, DEACTIVATED], contradicting the modeled UserProfileStatus enum, and frames a status-transition rule as a shape-constraint error. (The profile id in the observed text is a per-run value filling the template, not part of it.)

Why: a client that distinguishes a malformed request (fix the SDK call / the enum value) from a rejected state transition (the value is legal, the transition is not) reads the emulator's message as the former and will never retry or branch correctly; message-matching clients and docs-driven error handling for `due to invalid status update` never fire. It also misreports the enum surface, suggesting ASSIGNED/NOT_ASSIGNED do not exist on this API.

Fix: the UpdateUserProfile handler's validation in services/service-com-amazonaws-datazone-datazone/src/ops/update_user_profile.rs — accept every modeled UserProfileStatus member through shape/enum validation, then apply the status-transition rule for the profile's userType and raise ValidationException with AWS's `Error while updating user profile '<id>' due to invalid status update` template (fixed text verbatim, the id taken from the request).

Traces: datazone.update-user-profile-unsupported-status-rejected (asserts the ValidationException message starts with "Error while updating user profile '" and ends with "' due to invalid status update", then re-reads the profile to confirm the refusal was a no-op).

## Evidence
Check datazone.update-user-profile-unsupported-status-rejected, assertion at check_datazone_update_user_profile_unsupported_status_rejected.py:161.

Expected (AWS): code ValidationException, message matching the template "Error while updating user profile '<userProfileId>' due to invalid status update".
Actual (emulator): AssertionError: ASSIGNED was refused with ('ValidationException', "Error while updating user profile '000001a2-7169-1648-0000-000000000006' : 1 validation error detected: Value at 'status' failed to satisfy constraint: Member must satisfy enum value set: [ACTIVATED, DEACTIVATED]")

Model evidence: UserProfileStatus enum values = [ASSIGNED, NOT_ASSIGNED, ACTIVATED, DEACTIVATED]; UpdateUserProfile.status is a required member targeting that enum. The emulator's advertised set [ACTIVATED, DEACTIVATED] is narrower than the model's.

## Steps to Reproduce
1. CreateDomain with a datazone-trusted execution role; wait for status AVAILABLE.
2. CreateUserProfile(domainIdentifier=<domain>, userIdentifier=<an IAM role ARN>, userType="IAM_ROLE") -> note the returned profile id (status ACTIVATED).
3. UpdateUserProfile(domainIdentifier=<domain>, userIdentifier=<profile id>, status="ASSIGNED").
   Expected: HTTP 400 ValidationException, message "Error while updating user profile '<profile id>' due to invalid status update".
   Actual: HTTP 400 ValidationException with an enum-constraint message naming the set [ACTIVATED, DEACTIVATED].
4. GetUserProfile -> status is still ACTIVATED (unchanged, as AWS does); UpdateUserProfile with status="DEACTIVATED" is accepted.
