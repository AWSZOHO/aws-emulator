Issue-Source: trace-sweep-divergence
Issue-Trace: create-function-timeout-ceiling-standard-and-managed-instances
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-function-timeout-ceiling-standard-and-managed-instances
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|CreateFunction|2xx->2xx|$.LoggingConfig.ApplicationLogLevel
Issue-Key: lambda|CreateFunction|2xx->2xx|$.LoggingConfig.LogFormat
Issue-Key: lambda|CreateFunction|2xx->2xx|$.LoggingConfig.SystemLogLevel
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.LoggingConfig.ApplicationLogLevel
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.LoggingConfig.LogFormat
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.LoggingConfig.SystemLogLevel
Issue-Related: 20261209T162038Z-lambda-capacity-provider-and-scaling-config-fields-are.md
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 49ff730c72ffea7905532e411e5c1b1c4093decd

# CreateFunction ignores LoggingConfig overrides and managed-instances capacity fields (2 causes)

> _Note: this issue was identified against the code base at commit `49ff730c72ffea7905532e411e5c1b1c4093decd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
A CreateFunction that supplies a LoggingConfig (LogFormat JSON with ApplicationLogLevel/SystemLogLevel) and a managed-instances CapacityProviderConfig is accepted 201, but the emulator neither stores nor echoes those inputs, omits ConfigSha256, and adds a SnapStart block AWS does not return for such a function. Both the create response and the later read of the same function diverge the same way.

Cause 1 of 2: CreateFunction's 201 body drops the request's logging and capacity-provider configuration.
  AWS: Smithy: CreateFunctionRequest accepts LoggingConfig and CapacityProviderConfig; the FunctionConfiguration output carries LoggingConfig {LogFormat, ApplicationLogLevel, SystemLogLevel, LogGroup}, CapacityProviderConfig.LambdaManagedInstancesCapacityProviderConfig {CapacityProviderArn (required), PerExecutionEnvironmentMaxConcurrency @range 1..1600, ExecutionEnvironmentMemoryGiBPerVCpu @range 2..8} and ConfigSha256 (String). The recording shows AWS echoing LogFormat 'JSON' with ApplicationLogLevel 'INFO' and SystemLogLevel 'INFO', echoing ExecutionEnvironmentMemoryGiBPerVCpu and PerExecutionEnvironmentMaxConcurrency as submitted, returning a ConfigSha256, and OMITTING SnapStart entirely for a managed-instances function.
  Emulator: returns LoggingConfig.LogFormat 'Text' with ApplicationLogLevel and SystemLogLevel absent, no ExecutionEnvironmentMemoryGiBPerVCpu or PerExecutionEnvironmentMaxConcurrency under LambdaManagedInstancesCapacityProviderConfig, no ConfigSha256, and a SnapStart block {ApplyOn 'None', OptimizationStatus 'Off'}.
  Why: a client that configures structured JSON logging and per-level filtering is told its function is on plain Text with no level filter, so it either reconfigures in a loop or parses logs in the wrong format; a managed-instances client cannot read back the memory-per-vCPU and per-environment concurrency it asked for; and the absent ConfigSha256 removes the value clients use to detect configuration drift.
  Fix: the CreateFunction handler's request-to-state mapping for LoggingConfig and CapacityProviderConfig, plus the FunctionConfiguration serializer (ConfigSha256 computation and the rule that SnapStart is not emitted for managed-instances functions).
  Traces: create-function-timeout-ceiling-standard-and-managed-instances#task#12.

Cause 2 of 2: GetFunctionConfiguration repeats the same loss on read.
  AWS: Smithy: GetFunctionConfiguration returns the same FunctionConfiguration shape, so the stored LoggingConfig levels, the two managed-instances capacity members and ConfigSha256 are all present on the read, and SnapStart is again omitted.
  Emulator: identical divergence to cause 1 on the read path — LogFormat 'Text', no log levels, no capacity members, no ConfigSha256, SnapStart present.
  Why: the configuration can never be confirmed, not even by a fresh read, so any reconcile loop keyed on these members never converges.
  Fix: the shared FunctionConfiguration projection used by GetFunctionConfiguration (same serializer as cause 1) once the state actually holds the values.
  Traces: create-function-timeout-ceiling-standard-and-managed-instances#task#13.

The open issue 20261209T162038Z-lambda-capacity-provider-and-scaling-config-fields-are.md describes a related loss of capacity-provider fields but does not carry these two fixture steps, and it says nothing about the LoggingConfig members dropped here.

## Evidence
create-function-timeout-ceiling-standard-and-managed-instances#task#12 (CreateFunction, 201 vs 201): $.LoggingConfig.LogFormat expected 'JSON', got 'Text'; $.LoggingConfig.ApplicationLogLevel expected 'INFO', missing; $.LoggingConfig.SystemLogLevel expected 'INFO', missing; $.CapacityProviderConfig.LambdaManagedInstancesCapacityProviderConfig.ExecutionEnvironmentMemoryGiBPerVCpu expected 2, missing; ...PerExecutionEnvironmentMaxConcurrency expected 16, missing; $.ConfigSha256 expected a value, missing; $.SnapStart expected absent, got {'ApplyOn': 'None', 'OptimizationStatus': 'Off'}.
create-function-timeout-ceiling-standard-and-managed-instances#task#13 (GetFunctionConfiguration, 200 vs 200): the identical seven-member diff.
Model citation: smithy_query shape=CapacityProviderConfig,LambdaManagedInstancesCapacityProviderConfig,LoggingConfig,SnapStartResponse and operation=CreateFunction on services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json.

## Steps to Reproduce
1. Replay fixture create-function-timeout-ceiling-standard-and-managed-instances.
2. Step task#12: CreateFunction with LoggingConfig {LogFormat: JSON, ApplicationLogLevel: INFO, SystemLogLevel: INFO} and CapacityProviderConfig.LambdaManagedInstancesCapacityProviderConfig with ExecutionEnvironmentMemoryGiBPerVCpu and PerExecutionEnvironmentMaxConcurrency — compare the 201 body with the recorded one.
3. Step task#13: GetFunctionConfiguration on the same function — the same members are missing/wrong and SnapStart is present where AWS omits it.
