Issue-Source: trace-sweep-divergence
Issue-Trace: appconfig-update-configuration-profile-kms-key-identifier-length
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appconfig-update-configuration-profile-kms-key-identifier-length configuration-profile-two-validators-accepted-third-refused
Issue-Shape-Id: com.amazonaws.appconfig#AmazonAppConfig
Issue-Key: appconfig|UpdateConfigurationProfile|2xx->2xx|$.KmsKeyArn
Issue-Key: appconfig|GetConfigurationProfile|2xx->2xx|$.KmsKeyArn
Issue-Key: appconfig|ListConfigurationProfiles|2xx->2xx|$.Items[*].ValidatorTypes[*]
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig
Issue-Commit: f95d25387c5d03292e6ac86f816213a36ca71235

# AppConfig response projections drop KmsKeyArn and a second ValidatorType

> _Note: this issue was identified against the code base at commit `f95d25387c5d03292e6ac86f816213a36ca71235`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateConfigurationProfile

## Description
Three net-new root causes where the emulator answers 200 with the right shape but omits a member it accepted and stored. Status and error code are not in question; the payload is short.

Cause 1 of 3: UpdateConfigurationProfile does not return KmsKeyArn.
AWS: Smithy ConfigurationProfile$KmsKeyArn targets appconfig#Arn (@length 20..2048, @pattern ^arn:...$) and is part of UpdateConfigurationProfile's output. When the request names a customer key by id, ARN or alias/<name>, AWS resolves it and echoes the resolved key ARN in KmsKeyArn alongside the request's KmsKeyIdentifier.
Emulator: KmsKeyArn is absent from the 200 body.
Why: a client that reads KmsKeyArn to learn which CMK a profile is sealed under — audit tooling, rotation checks, cross-account policy verification — sees an unencrypted profile and cannot resolve an alias to the key behind it.
Fix: the KmsKeyArn projection in UpdateConfigurationProfile's serializer, plus the state that resolves a KmsKeyIdentifier to its key ARN at write time.
Traces: appconfig-update-configuration-profile-kms-key-identifier-length#task#5.

Cause 2 of 3: GetConfigurationProfile does not return KmsKeyArn.
AWS: same modeled member on the read path — a profile stored with a KmsKeyIdentifier reads back with KmsKeyArn naming the resolved key.
Emulator: absent.
Why: as Cause 1, and here it also means the write path's value cannot be recovered by a later read, so nothing in the emulator ever exposes the key.
Fix: the KmsKeyArn projection in GetConfigurationProfile's serializer.
Traces: appconfig-update-configuration-profile-kms-key-identifier-length#task#6.
Note: the open behavioral issue 20261216T193947Z-appconfig-customer-managed-kms-keys-are-neither-reported describes the same KmsKeyArn gap from the behavioral corpus, but it carries no replay key for these two wire fixture steps (the replay reports no owner for them), so they are filed here; a fixer should close both together.

Cause 3 of 3: ListConfigurationProfiles collapses a profile's two validators to one ValidatorType.
AWS: Smithy ConfigurationProfileSummary$ValidatorTypes targets ValidatorTypeList (@length 0..2) and reports one entry PER VALIDATOR on the profile, in the order they were supplied — a profile created with two JSON_SCHEMA validators lists ['JSON_SCHEMA', 'JSON_SCHEMA'].
Emulator: serves a single-element list; $.Items[0].ValidatorTypes[1] is missing.
Why: a caller that counts ValidatorTypes to see how many validators a profile carries (the limit is 2, so the count decides whether another can be added) under-counts and believes a slot is free that is not, and a console-style listing misreports the profile's validation.
Fix: the ValidatorTypes projection in ListConfigurationProfiles' serializer — emit one entry per stored validator rather than the distinct set of types.
Traces: configuration-profile-two-validators-accepted-third-refused#task#5.

## Evidence
Cause 1: status 200 == 200; $.KmsKeyArn missing (expected the resolved key ARN, recorded as 'arn:aws:kms:<region>:<account>:alias/<long alias name>').
Cause 2: status 200 == 200; $.KmsKeyArn missing on the subsequent GetConfigurationProfile of the same profile.
Cause 3: status 200 == 200; $.Items[0].ValidatorTypes[1] missing (expected 'JSON_SCHEMA' — the profile carries two JSON_SCHEMA validators, so the list must have two entries).
The region, account and alias string in the recording are environment values filling the ARN template.
Smithy (services/service-com-amazonaws-appconfig-amazonappconfig): ConfigurationProfile$KmsKeyArn targets Arn @length 20..2048 @pattern ^arn:...$; ConfigurationProfileSummary$ValidatorTypes targets ValidatorTypeList @length 0..2.

## Steps to Reproduce
1. CreateConfigurationProfile with LocationUri='hosted', then UpdateConfigurationProfile naming KmsKeyIdentifier (a key ARN or alias/<name>) -> the 200 body has no KmsKeyArn (Cause 1).
2. GetConfigurationProfile on that profile -> still no KmsKeyArn (Cause 2).
3. CreateConfigurationProfile with two JSON_SCHEMA Validators, then ListConfigurationProfiles -> Items[0].ValidatorTypes has one entry instead of two (Cause 3).
4. Replay the fixtures named under Traces.
