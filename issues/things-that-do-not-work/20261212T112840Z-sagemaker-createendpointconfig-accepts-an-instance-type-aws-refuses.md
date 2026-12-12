Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-inference-component-endpoint-config-instance-type
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-inference-component-endpoint-config-instance-type
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|CreateEndpointConfig|4xx->2xx|$.__type
Issue-Key: sagemaker|CreateEndpointConfig|4xx->2xx|$.message
Issue-Key: sagemaker|CreateEndpointConfig|4xx->2xx|status
Issue-Key: sagemaker|DescribeEndpointConfig|4xx->2xx|$.__type
Issue-Key: sagemaker|DescribeEndpointConfig|4xx->2xx|$.message
Issue-Key: sagemaker|DescribeEndpointConfig|4xx->2xx|status
Issue-Key: sagemaker|DescribeEndpointConfig|2xx->2xx|$.ProductionVariants[*].InstanceType
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 8cd75a1b1c02d0a4f841f7da505a864ff5f22557

# SageMaker CreateEndpointConfig accepts an instance type AWS refuses for an inference-component endpoint, then serves the stale configuration

> _Note: this issue was identified against the code base at commit `8cd75a1b1c02d0a4f841f7da505a864ff5f22557`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEndpointConfig

## Description
THREE net-new root causes under the `sagemaker` service heading, all rooted in the inference-component instance-type rule for endpoint configurations being applied backwards: the request AWS refuses is accepted and stored, so the name then resolves when AWS reports it absent, and a later read serves the configuration that should never have existed. This issue bundles THREE causes (Cause 1 of 3 ... Cause 3 of 3) and ALL THREE must be closed before submitting.

Cause 1 of 3 — CreateEndpointConfig accepts a ProductionVariant InstanceType that AWS refuses for an inference-component supported endpoint configuration (fixture sagemaker-inference-component-endpoint-config-instance-type, step task#2).
AWS:      Smithy: CreateEndpointConfig takes EndpointConfigName (@required, @length 0..63, @pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$), ProductionVariants (@required, @length 1..10 of ProductionVariant, whose InstanceType targets the ProductionVariantInstanceType enum) and ExecutionRoleArn (RoleArn, @length 20..2048); the only modeled error is ResourceLimitExceeded (400). The instance-type suitability rule itself is recorded behavior only: when the configuration is an inference-component supported endpoint configuration and a variant states an InstanceType, AWS refuses it with HTTP 400, __type 'ValidationException' and the message 'The instance type <InstanceType> is not supported for an inference component supported endpoint. Please disable the instance type specification.' In that message the fixed text is 'The instance type ' ... ' is not supported for an inference component supported endpoint. Please disable the instance type specification.' and the single variable part is the InstanceType taken from the request's ProductionVariant (the recording's ml.t2.medium is one run's value, not part of the template).
Emulator: HTTP 200 — the configuration is created, with no __type and no message, for the request AWS refuses.
Why:      a client is told an endpoint configuration it may not deploy is valid. It proceeds to create an inference-component endpoint from a variant that states an instance type, so the failure surfaces later (or not at all against the emulator) instead of at the call AWS rejects; remediation logic that keys on this ValidationException to drop the InstanceType never runs. Note the emulator applies this very rule where it does NOT belong (see open issue 20261211T201138Z-sagemaker-createendpointconfig-refuses-valid-endpoint-configurations-breaking-list.md, which does NOT cover these clusters — the replay reports them as unowned): the rule's condition is inverted rather than missing.
Fix:      CreateEndpointConfig's input validation in the sagemaker operation handler — the accept/refuse decision for ProductionVariants[*].InstanceType, which must fire exactly for an inference-component supported endpoint configuration and must not store the configuration when it fires.
Traces:   sagemaker-inference-component-endpoint-config-instance-type#task#2.

Cause 2 of 3 — DescribeEndpointConfig resolves a name AWS reports as absent (fixture sagemaker-inference-component-endpoint-config-instance-type, step task#3).
AWS:      Smithy: DescribeEndpointConfig takes EndpointConfigName (@required) and declares no modeled errors; a name that names no stored configuration is refused with HTTP 400, __type 'ValidationException' and the message 'Could not find endpoint configuration "<EndpointConfigName>".' — fixed text 'Could not find endpoint configuration "' ... '".', the variable part being the EndpointConfigName taken from the request. Because the create at Cause 1 was refused, no configuration exists under that name, which is what the recording shows.
Emulator: HTTP 200 carrying a full endpoint-config body, with no __type and no message.
Why:      the emulator reports a resource that does not exist on AWS. A client that probes for existence before creating, or that treats a successful describe as proof a deploy-ready configuration is in place, takes the opposite branch from the one it takes against AWS, and a conditional create is skipped.
Fix:      consequence of Cause 1 (the refused create must leave no entry in sagemaker endpoint-config state); DescribeEndpointConfig's lookup must refuse an unknown name with the not-found ValidationException above.
Traces:   sagemaker-inference-component-endpoint-config-instance-type#task#3.

Cause 3 of 3 — DescribeEndpointConfig serves the first, stale ProductionVariant instance type instead of the one the accepted create declared (fixture sagemaker-inference-component-endpoint-config-instance-type, step task#5).
AWS:      Smithy: DescribeEndpointConfig's output declares ProductionVariants (@required, @length 1..10) whose ProductionVariant carries InstanceType; the describe reports the variants of the configuration that was successfully created under that name. In the recording the accepted create re-states the configuration with a supported instance type, and the describe reports that supported type.
Emulator: ProductionVariants[0].InstanceType is the instance type from the earlier, should-have-been-refused create (recorded run: 'ml.c5.large' expected, 'ml.t2.medium' served).
Why:      a client reads back an instance type it never asked for, so capacity planning, cost estimation and any assertion that the configuration it just created is the one in effect are all wrong — and the value served is precisely the one AWS refuses.
Fix:      same component as Cause 1 (CreateEndpointConfig validation plus endpoint-config state): the refused create must not occupy the name, and the create that is accepted must be the configuration the describe serializer reports. Separate replay key — must be re-run to confirm.
Traces:   sagemaker-inference-component-endpoint-config-instance-type#task#5.

## Evidence
Cause 1 — sagemaker-inference-component-endpoint-config-instance-type#task#2, CreateEndpointConfig: status expected 400, got 200; $.__type missing (expected 'ValidationException', got None); $.message missing (expected 'The instance type <InstanceType> is not supported for an inference component supported endpoint. Please disable the instance type specification.', got None).

Cause 2 — sagemaker-inference-component-endpoint-config-instance-type#task#3, DescribeEndpointConfig: status expected 400, got 200; $.__type missing (expected 'ValidationException', got None); $.message missing (expected 'Could not find endpoint configuration "<EndpointConfigName>".', got None).

Cause 3 — sagemaker-inference-component-endpoint-config-instance-type#task#5, DescribeEndpointConfig, 200 vs 200: $.ProductionVariants[0].InstanceType value_mismatch — expected the supported instance type stated by the accepted create ('ml.c5.large' in the recording), got the unsupported one from the earlier create ('ml.t2.medium').

## Steps to Reproduce
1. CreateModel for the model the configuration references.
2. CreateEndpointConfig(EndpointConfigName='<name>', ProductionVariants=[a variant that states InstanceType, e.g. ml.t2.medium], shaped as an inference-component supported endpoint configuration as the fixture does) — expect HTTP 400 ValidationException 'The instance type <InstanceType> is not supported for an inference component supported endpoint. Please disable the instance type specification.' Observed: HTTP 200, configuration created (Cause 1).
3. DescribeEndpointConfig(EndpointConfigName='<name>') — expect HTTP 400 ValidationException 'Could not find endpoint configuration "<name>".' because step 2 was refused. Observed: HTTP 200 with a full body (Cause 2).
4. CreateEndpointConfig(EndpointConfigName='<name>') again, this time with a supported instance type (ml.c5.large) — AWS answers 200.
5. DescribeEndpointConfig(EndpointConfigName='<name>') — expect ProductionVariants[0].InstanceType to be the supported type from step 4. Observed: the unsupported type from step 2 (Cause 3).
