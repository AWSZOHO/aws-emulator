Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__config.detailed-metrics-rule-grades-each-stage-by-its-default-route-setting
Issue-Key: apigatewayv2__config.detailed-metrics-rule-grades-each-stage-by-its-default-route-setting|_wait_for#14|AssertionError|raise AssertionError(f"{what}: not reached; last read {seen!r}; recorder status "
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 90ab7802670ab9777e8814960e23f76c9aff07da

# apigatewayv2__config: Config never discovers or records AWS::ApiGatewayV2::Stage, so no HTTP API stage is ever evaluated

> _Note: this issue was identified against the code base at commit `90ab7802670ab9777e8814960e23f76c9aff07da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDiscoveredResources

## Description
ONE root cause, grounded in the single failing check of service heading `apigatewayv2__config`: a running AWS Config recorder never discovers API Gateway v2 stages, so the whole stage-evaluation chain is unreachable.

AWS: with a configuration recorder that is started and whose recording group covers AWS::ApiGatewayV2::Stage (DescribeConfigurationRecorderStatus reporting recording=true, lastStatus 'Success'), creating stages on an HTTP API makes Config discover each one: ListDiscoveredResources(resourceType='AWS::ApiGatewayV2::Stage') lists one row per stage with a resourceId, and GetResourceConfigHistory/BatchGetResourceConfig returns a configuration item whose `configuration` JSON mirrors the stage as API Gateway stores it — including defaultRouteSettings.detailedMetricsEnabled for the value the stage was created with. A managed rule scoped to that type (API_GWV2_STAGE_DEFAULT_ROUTE_DETAILED_METRICS_ENABLED) then grades each discovered stage from the recorded value: detailedMetricsEnabled true -> COMPLIANT, false -> NON_COMPLIANT, visible both through GetComplianceDetailsByConfigRule and through GetComplianceDetailsByResource for the stage's resourceId. (Recorded behavior / Config's documented resource coverage for this managed rule.)

Emulator: the recorder is created, started and healthy — the check's last read of DescribeConfigurationRecorderStatus is [{'recording': True, 'lastStatus': 'Success', 'lastErrorCode': None, 'lastErrorMessage': None}] — and API Gateway v2 itself behaved correctly (CreateApi succeeded, both stages were created and GetStage echoed DefaultRouteSettings.DetailedMetricsEnabled exactly as requested). But the discovered-resource read for AWS::ApiGatewayV2::Stage stays empty for the whole 420 s budget, so no configuration item exists, the managed rule has nothing to evaluate and no verdict is ever produced.

Why: a client using Config as the inventory/compliance plane for its HTTP APIs sees a healthy recorder and an active rule but an empty inventory, and cannot distinguish "not yet recorded" from "never recorded". Every stage-scoped rule silently reports nothing instead of grading stages, so a non-compliant stage (detailed metrics off) is never flagged — a compliance gate that always passes.

Fix: the configuration recorder's resource-discovery/recording path for AWS::ApiGatewayV2::Stage — on stage create/update under a recording group that covers the type, emit the discovered-resource row and a configuration item whose `configuration` carries the stage's defaultRouteSettings (including detailedMetricsEnabled), so the managed rule's evaluation can read it.

Traces (failing check id, as an example): apigatewayv2__config.detailed-metrics-rule-grades-each-stage-by-its-default-route-setting.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 193/237 passed, bootstrap_signal false (the emulator was serving — 177/199 `config` checks passed). Service heading `apigatewayv2__config`: 0/1 passed.

apigatewayv2__config.detailed-metrics-rule-grades-each-stage-by-its-default-route-setting [mismatch]:
  Setup that SUCCEEDED: Config singletons taken over, delivery bucket + recorder role created, recorder put and started; CreateApi(ProtocolType='HTTP'); CreateStage for 'metered' (DefaultRouteSettings.DetailedMetricsEnabled=true) and 'unmetered' (false), each confirmed by GetStage.
  File "check_apigatewayv2__config_detailed_metrics_rule_grades_each_stage_by_its_default_route_setting.py", line 285, in run
  AssertionError: Config discovers stage 'metered': not reached; last read []; recorder status [{'recording': True, 'lastStatus': 'Success', 'lastErrorCode': None, 'lastErrorMessage': None}]
  expected: ListDiscoveredResources for AWS::ApiGatewayV2::Stage lists exactly one row for each of the two stages of this API; a configuration item for each whose configuration.defaultRouteSettings.detailedMetricsEnabled equals the value the stage was created with; then the managed rule API_GWV2_STAGE_DEFAULT_ROUTE_DETAILED_METRICS_ENABLED (Scope.ComplianceResourceTypes=[AWS::ApiGatewayV2::Stage]) grading 'metered' COMPLIANT and 'unmetered' NON_COMPLIANT, with GetComplianceDetailsByResource for the 'unmetered' stage's resourceId reporting NON_COMPLIANT under that rule.
  got:      an empty discovered-resource listing for the full budget; nothing downstream reached.

Per-run values (api id, bucket/role/rule names from ctx.unique_name, the account id, timestamps) are not part of the requirement; the stage names and the boolean they were created with are the request's own values filling the template.

## Steps to Reproduce
1. git_clone the repo; build and boot the emulator; replay simparity-behavioral-aws-v1.
2. Put a delivery channel bucket and a recorder role, PutConfigurationRecorder with a recording group covering AWS::ApiGatewayV2::Stage, and StartConfigurationRecorder; confirm DescribeConfigurationRecorderStatus reports recording=true / lastStatus 'Success'.
3. CreateApi(ProtocolType='HTTP') and CreateStage twice: 'metered' with DefaultRouteSettings.DetailedMetricsEnabled=true and 'unmetered' with false.
4. Poll ListDiscoveredResources(resourceType='AWS::ApiGatewayV2::Stage'): each stage must appear exactly once, and GetResourceConfigHistory for its resourceId must return a configuration item whose configuration.defaultRouteSettings.detailedMetricsEnabled matches the stage.
5. PutConfigRule with Source {Owner:'AWS', SourceIdentifier:'API_GWV2_STAGE_DEFAULT_ROUTE_DETAILED_METRICS_ENABLED'} scoped to AWS::ApiGatewayV2::Stage and confirm COMPLIANT for 'metered', NON_COMPLIANT for 'unmetered', including through GetComplianceDetailsByResource for the 'unmetered' stage.
6. Re-replay apigatewayv2__config.detailed-metrics-rule-grades-each-stage-by-its-default-route-setting to confirm the fix.
