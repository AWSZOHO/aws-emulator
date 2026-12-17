Issue-Source: trace-sweep-divergence
Issue-Trace: amplifygen3-app-create-read-list-delete
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifygen3-app-create-read-list-delete amplifygen3-app-tag-merge-and-untag amplifygen3-branch-refusals-in-own-environment amplifygen3-domain-association-unknown-domain-own-app amplifygen3-environment-update-and-runtime-refusals amplifygen3-frontend-only-app-backend-operations amplifygen3-undeployed-environment-alias-and-access-control-refusals amplifygen3-update-app-build-config amplifygen3-app-default-environments-and-tags amplifygen3-frontend-app-default-environments-read-and-delete amplifygen3-list-environment-aliases amplifygen3-update-environment-role-and-web-settings integration-connection-lifecycle
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3|GetApp|2xx->2xx|$.UpdatedAt
Issue-Key: amplifygen3|ListApps|2xx->2xx|$.Apps[*]
Issue-Key: amplifygen3|GetEnvironment|2xx->2xx|$.GradualRolloutConfig
Issue-Key: amplifygen3|GetEnvironment|2xx->2xx|$.NetworkConfig
Issue-Key: amplifygen3|GetEnvironment|2xx->2xx|$.UpdatedAt
Issue-Key: amplifygen3|GetEnvironment|2xx->2xx|$.Web
Issue-Key: amplifygen3|GetApp|2xx->2xx|$.Web
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: 84dc49e2eb2c2948db3395b7c959c648082e3ae4

# amplifygen3 app and environment reads omit UpdatedAt and configuration sub-structures

> _Note: this issue was identified against the code base at commit `84dc49e2eb2c2948db3395b7c959c648082e3ae4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetApp

## Description
The emulator's successful (HTTP 200) app and environment reads are missing modeled response members that AWS always populates, and in one case populates a member AWS leaves absent. Status is 200 in every cause; the response BODY is incomplete, so a client cannot read state AWS guarantees.

Cause 1 of 4 - GetApp omits UpdatedAt (fixture amplifygen3-app-create-read-list-delete, step task#3).
AWS: Smithy services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json - GetAppResponse members AppName (@required), AppArn (@required), SourceConfig, Web, Backend, WafConfigs, CreatedAt (@required, Timestamp) and UpdatedAt (Timestamp). Recorded 200 carries UpdatedAt as a timestamp on every GetApp, including immediately after CreateApp (its value is a clock reading and is not asserted).
Emulator: returns AppName, AppArn and CreatedAt but no UpdatedAt at all.

Cause 2 of 4 - ListApps omits UpdatedAt on each app summary (fixture amplifygen3-app-create-read-list-delete, step task#4).
AWS: the app summary in ListApps carries AppName, AppArn, CreatedAt and UpdatedAt. Recorded 200: Apps[0] has all four.
Emulator: Apps[0] carries AppName, AppArn and CreatedAt only - UpdatedAt is absent, so the whole summary object fails to match.

Cause 3 of 4 - GetEnvironment omits UpdatedAt, Web, GradualRolloutConfig and NetworkConfig (fixture amplifygen3-app-default-environments-and-tags, step task#6).
AWS: GetEnvironmentResponse models UpdatedAt (Timestamp), Web (EnvironmentWebConfig: AccessLogConfig / EnvironmentAliasConfig / SkewProtectionConfig), GradualRolloutConfig (union with PresetConfig) and NetworkConfig (EnvironmentNetworkConfig). Recorded 200 for an environment created by CreateApp's DefaultEnvironmentsConfiguration carries all four: GradualRolloutConfig with its PresetConfig preset, NetworkConfig (empty object when no network connector is attached), Web with its AccessLogConfig (CloudWatch and S3 delivery entries with their sampling rate and status), EnvironmentAliasConfig with the alias routing mode and SkewProtectionConfig with its cookie max age and status, and UpdatedAt.
Emulator: all four members are absent from the 200 body.

Cause 4 of 4 - GetApp omits UpdatedAt and returns a Web block AWS does not (fixture amplifygen3-update-app-build-config, step task#5).
AWS: for an app created without a web build configuration, the recorded GetApp 200 has NO Web member at all, and does carry UpdatedAt.
Emulator: omits UpdatedAt and emits Web.BuildConfig pre-filled with default install/build/output values the caller never supplied.

Why: a client that reads UpdatedAt to detect a change, to implement optimistic concurrency, or simply to display last-modified time gets nothing and either crashes on a missing required-by-contract field or silently shows no modification time. A client that reads GetEnvironment to discover an environment's access-log delivery, alias routing, skew protection, rollout preset or network wiring - the whole point of that read - sees none of it and concludes those features are unconfigured. Cause 4 is the inverse: a caller inspecting GetApp to decide whether a build configuration has ever been set is told one exists when AWS says none does, so a conditional "configure only if absent" flow silently skips the configuration step.

Fix: the GetApp, ListApps and GetEnvironment serializers and the app/environment state records they project from - the state must carry an updated-at timestamp set at create and refreshed on every mutation, and the environment record must carry (and the serializer must emit) the Web, GradualRolloutConfig and NetworkConfig sub-structures with the defaults AWS applies at create time. The GetApp serializer must also omit Web entirely when no web configuration has been set rather than synthesising a default BuildConfig.

Traces: amplifygen3-app-create-read-list-delete#task#3 (cluster also covers amplifygen3-app-tag-merge-and-untag#task#3, amplifygen3-branch-refusals-in-own-environment#task#3, amplifygen3-domain-association-unknown-domain-own-app#task#3, amplifygen3-environment-update-and-runtime-refusals#task#17, amplifygen3-frontend-only-app-backend-operations#task#3 and #task#6, amplifygen3-undeployed-environment-alias-and-access-control-refusals#task#3, amplifygen3-update-app-build-config#task#3); amplifygen3-app-create-read-list-delete#task#4; amplifygen3-app-default-environments-and-tags#task#6 (cluster also covers #task#7, amplifygen3-branch-refusals-in-own-environment#task#5, amplifygen3-frontend-app-default-environments-read-and-delete#task#7 and #task#11, amplifygen3-list-environment-aliases#task#3 and #task#4, amplifygen3-undeployed-environment-alias-and-access-control-refusals#task#4, amplifygen3-update-environment-role-and-web-settings#task#4, integration-connection-lifecycle#setup#5); amplifygen3-update-app-build-config#task#5.

## Evidence
Replay verdict: mismatch on all 4 clusters; expected_status == actual_status == 200, so the status line is correct and only the body diverges.

Cause 1 (GetApp, amplifygen3-app-create-read-list-delete#task#3), 9 affected steps:
  $.UpdatedAt: missing (expected a timestamp - '<shaped-not-asserted>' - got None)

Cause 2 (ListApps, amplifygen3-app-create-read-list-delete#task#4):
  $.Apps[0]: missing - expected {'AppArn': ..., 'AppName': ..., 'CreatedAt': '<shaped-not-asserted>', 'UpdatedAt': '<shaped-not-asserted>'}, got {'AppName': ..., 'AppArn': ..., 'CreatedAt': 1797513264.136} - i.e. the summary is present but has no UpdatedAt.

Cause 3 (GetEnvironment, amplifygen3-app-default-environments-and-tags#task#6), 10 affected steps:
  $.GradualRolloutConfig: missing (expected {'PresetConfig': {'Preset': 'ALL_AT_ONCE'}}, got None)
  $.NetworkConfig: missing (expected {}, got None)
  $.UpdatedAt: missing (expected a timestamp, got None)
  $.Web: missing (expected {'AccessLogConfig': {'CloudWatchLogsConfig': {'LogGroupArn': <log group arn>, 'SamplingRate': 5, 'Status': 'ENABLED'}, 'S3Config': {'SamplingRate': 0, 'Status': 'DISABLED'}}, 'EnvironmentAliasConfig': {'RoutingMode': 'AUTO_ROUTE_TO_LATEST'}, 'SkewProtectionConfig': {'CookieMaxAgeSeconds': 86400, 'Status': 'ENABLED'}}, got None)

Cause 4 (GetApp, amplifygen3-update-app-build-config#task#5):
  $.UpdatedAt: missing (expected a timestamp, got None)
  $.Web: unexpected_present (expected None, got {'BuildConfig': {'InstallCommand': 'npm ci', 'BuildCommand': 'npm run build', 'OutputDirectory': '.amplify-hosting'}})

The concrete ARNs, the epoch value 1797513264.136 and the literal default commands are per-run or per-implementation; the requirement is the PRESENCE of UpdatedAt and of the Web / GradualRolloutConfig / NetworkConfig sub-structures with the defaults AWS applies, and the ABSENCE of Web on an app that has no web configuration.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Cause 1: CreateApp with two DefaultEnvironmentsConfiguration entries, then GetApp (fixture amplifygen3-app-create-read-list-delete, step task#3). The 200 body has CreatedAt but no UpdatedAt.
3. Cause 2: ListApps in the same fixture (step task#4) and inspect Apps[0] - no UpdatedAt.
4. Cause 3: CreateApp, then GetEnvironment for one of the default environments (fixture amplifygen3-app-default-environments-and-tags, step task#6). The 200 body has no Web, GradualRolloutConfig, NetworkConfig or UpdatedAt.
5. Cause 4: CreateApp WITHOUT any web build configuration, then GetApp (fixture amplifygen3-update-app-build-config, step task#5). The 200 body has no UpdatedAt and contains a Web.BuildConfig the caller never set.
6. Compare each 200 body against the recorded response for the step.
