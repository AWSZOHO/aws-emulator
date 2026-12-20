Issue-Source: trace-sweep-divergence
Issue-Trace: amplifygen3-update-app-build-config
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifygen3-update-app-build-config amplifygen3-environment-update-and-runtime-refusals amplifygen3-update-environment-role-and-web-settings
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3|GetApp|2xx->2xx|$.Web.BuildConfig.BuildCommand
Issue-Key: amplifygen3|GetApp|2xx->2xx|$.Web.BuildConfig.InstallCommand
Issue-Key: amplifygen3|GetApp|2xx->2xx|$.Web.BuildConfig.OutputDirectory
Issue-Key: amplifygen3|GetEnvironment|2xx->2xx|$.EnvironmentRolePermissionMode
Issue-Key: amplifygen3|GetEnvironment|2xx->2xx|$.EnvironmentRoleArn
Issue-Related: 20261217T133139Z-amplifygen3-app-and-environment-reads-omit-updatedat-and.md
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: 84dc49e2eb2c2948db3395b7c959c648082e3ae4

# amplifygen3 updates to environment role and app build configuration are not persisted

> _Note: this issue was identified against the code base at commit `84dc49e2eb2c2948db3395b7c959c648082e3ae4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetApp

## Description
Mutations accepted by UpdateApp and UpdateEnvironment (and the role permission mode supplied at create time) are not written to the emulator's state: a subsequent read returns the pre-update values. The write returns 200 as AWS does, so a client has no way to see that nothing changed - this is a silent data-loss divergence, distinct from the missing-field divergence filed as the "app and environment reads omit UpdatedAt" issue (whose missing-member symptoms recur in the evidence below because the same reads are involved).

Cause 1 of 4 - UpdateApp's web build configuration is not applied (fixture amplifygen3-update-app-build-config, step task#7).
AWS: Smithy services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json - UpdateApp (PATCH /apps/{AppName}) takes Web: AppUpdateWebConfigRequest and returns an empty 200; GetApp (GET /apps/{AppName}) returns Web: AppWebConfig. Recorded behavior: after UpdateApp sets the build configuration's install command, build command and output directory, GetApp reports exactly those values.
Emulator: GetApp still reports the previous/default build configuration - the values from the UpdateApp request were discarded.

Cause 2 of 4 - the environment role permission mode is not retained (fixture amplifygen3-environment-update-and-runtime-refusals, step task#5).
AWS: GetEnvironmentResponse.EnvironmentRolePermissionMode targets enum EnvironmentRolePermissionMode (SCOPED | FULL); the recorded read reports FULL, the mode the fixture established for that environment.
Emulator: reports SCOPED - the enum's first/default value - so the requested mode never reached state.

Cause 3 of 4 - UpdateEnvironment's EnvironmentRoleArn and permission mode are not applied (fixture amplifygen3-update-environment-role-and-web-settings, step task#6).
AWS: UpdateEnvironment (PATCH /apps/{AppName}/environments/{EnvironmentName}) takes EnvironmentRoleArn (@length 20..2048) and EnvironmentRolePermissionMode and returns an empty 200; GetEnvironment then reports the NEW role ARN and the NEW mode.
Emulator: GetEnvironment still reports the role ARN the environment was created with and the mode SCOPED, i.e. both updated members were dropped.

Cause 4 of 4 - the role ARN is still stale on the following read (fixture amplifygen3-update-environment-role-and-web-settings, step task#8), confirming the update was lost rather than merely delayed: after a further UpdateEnvironment the read again reports the creation-time role ARN.

Why: the client is told the write succeeded (200, as AWS returns) and then reads back stale state. Infrastructure tooling that applies a desired configuration and verifies it by reading back - the normal pattern for UpdateApp/UpdateEnvironment - either loops forever waiting for convergence or reports drift that does not exist; a caller that re-points an environment at a new execution role believes the role was changed when it was not, which in a real account would be a privilege-scoping change silently not applied.

Fix: the UpdateApp and UpdateEnvironment handlers and the app/environment state records they mutate - the request's Web/BuildConfig, EnvironmentRoleArn and EnvironmentRolePermissionMode members must be merged into the stored record (and the create path must store the supplied permission mode instead of defaulting it), so the subsequent GetApp/GetEnvironment projection returns them.

Traces: amplifygen3-update-app-build-config#task#7 (cluster also covers #task#9); amplifygen3-environment-update-and-runtime-refusals#task#5; amplifygen3-update-environment-role-and-web-settings#task#6; amplifygen3-update-environment-role-and-web-settings#task#8.

## Evidence
Replay verdict: mismatch on all 4 clusters; expected_status == actual_status == 200 throughout - the writes and the reads all succeed, only the read-back values are wrong.

Cause 1 (GetApp after UpdateApp, amplifygen3-update-app-build-config#task#7, also #task#9):
  $.Web.BuildConfig.InstallCommand: value_mismatch (expected 'echo install', got 'npm ci')
  $.Web.BuildConfig.BuildCommand:   value_mismatch (expected 'echo build', got 'npm run build')
  $.Web.BuildConfig.OutputDirectory: value_mismatch (expected 'dist', got '.amplify-hosting')
  $.UpdatedAt: missing
  The 'echo install'/'echo build'/'dist' triple is whatever the UpdateApp request set; the requirement is that GetApp echoes the values from that request, not the pre-update ones.

Cause 2 (GetEnvironment, amplifygen3-environment-update-and-runtime-refusals#task#5):
  $.EnvironmentRolePermissionMode: value_mismatch (expected 'FULL', got 'SCOPED')
  plus $.GradualRolloutConfig / $.NetworkConfig / $.UpdatedAt / $.Web missing.

Cause 3 (GetEnvironment after UpdateEnvironment, amplifygen3-update-environment-role-and-web-settings#task#6):
  $.EnvironmentRoleArn: value_mismatch (expected the role ARN set by the update, got the role ARN the environment was created with)
  $.EnvironmentRolePermissionMode: value_mismatch (expected 'FULL', got 'SCOPED')
  plus the missing sub-structures.

Cause 4 (GetEnvironment, amplifygen3-update-environment-role-and-web-settings#task#8):
  $.EnvironmentRoleArn: value_mismatch (expected the updated role ARN, got the creation-time one)
  plus the missing sub-structures.

The two role ARNs differ only in their generated suffix, which is per-run; the requirement is that the ARN returned equals the one the preceding UpdateEnvironment supplied.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Cause 1: CreateApp, then UpdateApp setting Web.BuildConfig {InstallCommand, BuildCommand, OutputDirectory} to new values, then GetApp (fixture amplifygen3-update-app-build-config, steps task#6-task#7). UpdateApp answers 200; GetApp returns the pre-update build configuration.
3. Cause 2: establish an environment whose role permission mode is FULL and GetEnvironment (fixture amplifygen3-environment-update-and-runtime-refusals, step task#5). The read reports SCOPED.
4. Cause 3: create a second IAM role, UpdateEnvironment with EnvironmentRoleArn=<new role> and EnvironmentRolePermissionMode=FULL, then GetEnvironment (fixture amplifygen3-update-environment-role-and-web-settings, step task#6). Both members read back at their creation-time values.
5. Cause 4: issue a further UpdateEnvironment and GetEnvironment again (same fixture, step task#8); EnvironmentRoleArn is still the creation-time ARN.
6. In every case the PATCH returns 200 and the GET returns 200, so the loss is silent.
