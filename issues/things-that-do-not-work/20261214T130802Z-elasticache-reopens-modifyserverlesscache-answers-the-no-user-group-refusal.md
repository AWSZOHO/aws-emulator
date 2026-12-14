Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticache.serverless-cache-modify-conflicting-user-group-fields-rejected
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache.serverless-cache-modify-conflicting-user-group-fields-rejected|run#16|AssertionError|assert two == (400, "InvalidParameterCombination",
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 234696915960543bed71b8d2a5395c9f54551335

# REOPENS: ModifyServerlessCache answers the no-user-group refusal instead of the one-field-per-request refusal when Description and RemoveUserGroup are named together

> _Note: this issue was identified against the code base at commit `234696915960543bed71b8d2a5395c9f54551335`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyServerlessCache

## Description
REOPENS 20261209T195053Z-elasticache-7-net-new-causes-name-engine-validation.md: its fix left the call refused. That issue's Cause 6 covered ModifyServerlessCache's InvalidParameterCombination refusal text and stated explicitly that 'the same validation also owns the sibling refusals "Serverless cache doesn't have any associated user group." and "Serverless Cache modifications only support modifying one field per request.", which this check asserts next'. The first two refusals of elasticache.serverless-cache-modify-conflicting-user-group-fields-rejected now pass; the third is still refused, with the wrong message, so the same check still fails on a refusal of the same operation. THIS ISSUE CARRIES 1 CAUSE (Cause 1 of 1); it must be closed before submitting.

Cause 1 of 1: a ModifyServerlessCache request that names TWO fields (Description together with RemoveUserGroup) is refused with the user-group-association message instead of the one-field-per-request message.
AWS: Smithy (services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json): ModifyServerlessCache takes ServerlessCacheName (required) plus Description, CacheUsageLimits, RemoveUserGroup (BooleanOptional), UserGroupId, SecurityGroupIds, SnapshotRetentionLimit, DailySnapshotTime, Engine and MajorEngineVersion, and models InvalidParameterCombinationException -> awsQueryError code InvalidParameterCombination, httpError 400. Recorded behavior: ModifyServerlessCache accepts ONE modifiable field per request, and this rule is checked BEFORE the state of the named user-group association, so a request naming Description and RemoveUserGroup at once is refused with HTTP 400, code InvalidParameterCombination and the wholly fixed message 'Serverless Cache modifications only support modifying one field per request.' (no variable part — the sentence carries no request or state value). The sibling message 'Serverless cache doesn't have any associated user group.' is what AWS returns for the DIFFERENT request that names RemoveUserGroup=true ALONE against a cache with no user group (that leg passes on this checkout), and 'Can't specify user-group-id and remove-user-group at the same time.' is what it returns when both of those two members are named (that leg also passes).
Emulator: HTTP 400 and code InvalidParameterCombination are right, but the message for the two-field request is 'Serverless cache doesn't have any associated user group.' — the emulator evaluates the user-group-association check first and never reaches the field-count rule, so it reports a cache-state fault for a request whose fault is its field count. Replay detail: "AssertionError: a modify of Description with RemoveUserGroup was refused as (400, 'InvalidParameterCombination', \"Serverless cache doesn't have any associated user group.\")".
Why: an error message is part of the contract. A client matching or displaying the message is told its cache has no user group — true but irrelevant — instead of that it may change only one field per call, so it retries the same two-field request (now attaching or creating a user group first) and is refused again for a reason the message never named. Because the precedence is wrong, the field-count rule is unobservable: any two-field request that happens to include RemoveUserGroup is misreported.
Fix: the refusal precedence and message in the ModifyServerlessCache handler's field-combination validation in the elasticache crate — the one-field-per-request count rule must be evaluated before the user-group-association state check, and must be reported with AWS's sentence 'Serverless Cache modifications only support modifying one field per request.' at 400 / InvalidParameterCombination.
Traces: elasticache.serverless-cache-modify-conflicting-user-group-fields-rejected (assertion at check file line 111; suite report line 9119). Related OPEN issue that does NOT carry this replay key: 20261210T002839Z-elasticache-validates-parameters-after-resource-lookup-and-skips.md (validation ordering against resource lookup on other operations) — read together with this one, but it does not cover this check.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against this checkout: 196/220 passed (89.1%); 19 mismatched, 5 errored, 0 skipped, 0 unloadable; elasticache 176/187 (11 failed). Of the 24 failing checks, 20 are OWNED by open issues and 1 is ALREADY FILED; this is one of the 3 survivors, listed under the report heading `### elasticache`.

[mismatch] elasticache.serverless-cache-modify-conflicting-user-group-fields-rejected, detail as reported:
  File "check_elasticache_serverless_cache_modify_conflicting_user_group_fields_rejected.py", line 111, in run
    assert two == (400, "InvalidParameterCombination",
  AssertionError: a modify of Description with RemoveUserGroup was refused as (400, 'InvalidParameterCombination', "Serverless cache doesn't have any associated user group.")

Stage reached before the failure (all passing — these are the legs 20261209T195053Z fixed): CreateServerlessCache(Engine='valkey', Description=<first>, SubnetIds=<2 private subnets>, SecurityGroupIds=[<sg>]) echoed the name and reached Status 'available'; ModifyServerlessCache(RemoveUserGroup=True, UserGroupId=<id>) was refused (400, 'InvalidParameterCombination', "Can't specify user-group-id and remove-user-group at the same time."); ModifyServerlessCache(RemoveUserGroup=True) alone was refused (400, 'InvalidParameterCombination', "Serverless cache doesn't have any associated user group.").

Expected (AWS) for the third request, ModifyServerlessCache(ServerlessCacheName=<name>, RemoveUserGroup=True, Description=<second>): HTTP 400, Error.Code InvalidParameterCombination, Error.Message 'Serverless Cache modifications only support modifying one field per request.' — entirely fixed text, no request or state value interpolated.
Observed (emulator): HTTP 400, Error.Code InvalidParameterCombination, Error.Message "Serverless cache doesn't have any associated user group." — the message AWS reserves for the single-field RemoveUserGroup request against a cache with no user group. Only the message diverges; the status and code match. The cache name, user-group id and description strings in the request are per-run values and are not part of the requirement.

## Steps to Reproduce
Boot the emulator from this checkout and replay suite simparity-behavioral-aws-v1, check elasticache.serverless-cache-modify-conflicting-user-group-fields-rejected.
1. CreateServerlessCache(ServerlessCacheName=<name>, Engine='valkey', Description=<first>, SubnetIds=[<two private subnet ids>], SecurityGroupIds=[<sg>]); poll DescribeServerlessCaches(ServerlessCacheName=<name>) until Status 'available'.
2. ModifyServerlessCache(ServerlessCacheName=<name>, RemoveUserGroup=True, UserGroupId=<any id>) — expect 400 / InvalidParameterCombination / "Can't specify user-group-id and remove-user-group at the same time." (passes today).
3. ModifyServerlessCache(ServerlessCacheName=<name>, RemoveUserGroup=True) — expect 400 / InvalidParameterCombination / "Serverless cache doesn't have any associated user group." (passes today).
4. ModifyServerlessCache(ServerlessCacheName=<name>, RemoveUserGroup=True, Description=<second>). EXPECT 400 / InvalidParameterCombination / 'Serverless Cache modifications only support modifying one field per request.'; OBSERVE 400 / InvalidParameterCombination / "Serverless cache doesn't have any associated user group.".
5. Confirm the refused modifies changed nothing: DescribeServerlessCaches still reports Description=<first> and no UserGroupId; then ModifyServerlessCache(ServerlessCacheName=<name>, Description=<second>) alone must be accepted and settle to 'available' with the new Description and still no UserGroupId.
6. Re-replay the check: it must pass all three refusal assertions.
