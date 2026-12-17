Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.usage-profile-list-entry-agrees-with-get
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.usage-profile-list-entry-agrees-with-get|run#7|AssertionError|assert "LastModifiedOn" not in first, (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 7a030c54fce1eabc8b97fd097184072d4d04dd46

# GetUsageProfile/ListUsageProfiles report LastModifiedOn on a usage profile that was never updated

> _Note: this issue was identified against the code base at commit `7a030c54fce1eabc8b97fd097184072d4d04dd46`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetUsageProfile

## Description
Cause 1 of 1: a freshly created Glue usage profile already carries a modification timestamp, so a client cannot tell an untouched profile from an updated one. Failing check ids: glue.usage-profile-list-entry-agrees-with-get.

AWS: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json) models GetUsageProfileResponse.LastModifiedOn as an OPTIONAL TimestampValue documented as "The date and time when the usage profile was last modified." — it is not required and not defaulted, while CreatedOn is the create's instant. Recorded behavior: after CreateUsageProfile and before any UpdateUsageProfile, GetUsageProfile answers 200 with Name, Description, Configuration and CreatedOn and NO LastModifiedOn member at all; the member first appears only after UpdateUsageProfile succeeds, and it is then strictly greater than CreatedOn. The same rule governs the ListUsageProfiles entry (UsageProfileDefinition) for that profile, which must agree member-for-member with GetUsageProfile.

Emulator: GetUsageProfile always emits LastModifiedOn. The replay shows a profile created and immediately read back answering with LastModifiedOn set to the creation instant (`AssertionError: a profile never updated already reports LastModifiedOn datetime.datetime(2026, 12, 17, 5, 49, 59, 62000, tzinfo=tzlocal())` — the datetime value itself is a per-run clock reading and is not part of the requirement; the defect is that the member is present at all). The cause is in state: CreateUsageProfile stores both instants from the create (services/service-com-amazonaws-glue-awsglue/src/ops/create_usage_profile.rs lines 213-221, `UsageProfileEntry::from_create_input(&input, SystemTime::now())`, commented "Both instants are the create's"), and the read unconditionally projects it (services/service-com-amazonaws-glue-awsglue/src/ops/get_usage_profile.rs line 191, `last_modified_on: Some(crate::state::to_date_time(entry.last_modified_on))`).

Why: a client that uses LastModifiedOn to detect whether a profile has been reconfigured since creation — change detection, drift reconciliation, cache invalidation, or an "unmodified since created" guard — sees every profile as already modified. Code that compares LastModifiedOn against CreatedOn to decide whether an update landed concludes an update landed when none did, and code that treats the member's absence as "never updated" never takes that branch against the emulator.

Fix: the usage-profile state record (services/service-com-amazonaws-glue-awsglue/src/state.rs, UsageProfileEntry / from_create_input) should carry the last-modified instant as an OPTION left unset at create and set only by UpdateUsageProfile; GetUsageProfile's handler and the ListUsageProfiles serializer must then omit the member while it is unset, and emit the update's instant (strictly after CreatedOn) once set, identically in both responses.

Traces: glue.usage-profile-list-entry-agrees-with-get.

## Evidence
Check glue.usage-profile-list-entry-agrees-with-get, assertion at check_glue_usage_profile_list_entry_agrees_with_get.py:60.

Expected (AWS): CreateUsageProfile(Name=<name>, Description=<d>, Configuration=<c>) -> 200; GetUsageProfile(Name=<name>) -> 200 whose body has NO "LastModifiedOn" key. After UpdateUsageProfile(Name=<name>, Description=<revised>, Configuration=<c>): GetUsageProfile -> 200 with LastModifiedOn present, LastModifiedOn > CreatedOn, CreatedOn unchanged, and the matching ListUsageProfiles entry equal member-for-member (Name, Description, CreatedOn, LastModifiedOn).

Actual (emulator): the first GetUsageProfile already returns LastModifiedOn, equal to the creation instant. Replay output: `AssertionError: a profile never updated already reports LastModifiedOn datetime.datetime(2026, 12, 17, 5, 49, 59, 62000, tzinfo=tzlocal())`.

Source: services/service-com-amazonaws-glue-awsglue/src/ops/get_usage_profile.rs:191 sets `last_modified_on: Some(...)` unconditionally; services/service-com-amazonaws-glue-awsglue/src/ops/create_usage_profile.rs:213-221 seeds it from the create's clock.

## Steps to Reproduce
1. glue.create_usage_profile(Name="sim2real-glueup-<unique>", Description="worker bounds for nightly jobs", Configuration={"JobConfiguration": {"workerType": {"DefaultValue": "G.2X", "AllowedValues": ["G.2X"]}, "numberOfWorkers": {"DefaultValue": "3", "MinValue": "2", "MaxValue": "6"}}}, Tags={"sim2real": "usage-profile-list-entry-agrees-with-get"})
2. glue.get_usage_profile(Name=<same name>) — observe the response body contains LastModifiedOn; on AWS the member is absent.
3. Sleep 2s, then glue.update_usage_profile(Name=<same name>, Description="worker bounds for nightly and hourly jobs", Configuration=<same config>).
4. glue.get_usage_profile(Name=<same name>) and page glue.list_usage_profiles(MaxResults=25) for the entry: LastModifiedOn must now be present, strictly greater than CreatedOn, CreatedOn unchanged from step 2, and Name/Description/CreatedOn/LastModifiedOn identical between the list entry and the get.
5. Re-replay check glue.usage-profile-list-entry-agrees-with-get to confirm.
