Issue-Source: trace-sweep-divergence
Issue-Trace: logs-b2-delivery-source-destination-pipeline
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: logs-b2-delivery-source-destination-pipeline logs-catalog-describe-configuration-templates
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs|DescribeConfigurationTemplates|2xx->2xx|$.configurationTemplates[*]
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 248d435b3696e58d4734dbbae9d2bd0c95dc3e69

# DescribeConfigurationTemplates serves a synthesized template catalog: rows missing, extra and mis-populated

> _Note: this issue was identified against the code base at commit `248d435b3696e58d4734dbbae9d2bd0c95dc3e69`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConfigurationTemplates

## Description
DescribeConfigurationTemplates answers HTTP 200 in every case below, but the body is an emulator-authored catalog rather than AWS's published vended-log-delivery configuration templates. Rows AWS returns are absent, rows AWS does not return are emitted, and rows that do exist carry different members (allowedFields and their `mandatory` flags, defaultDeliveryConfigValues.recordFields, logType, deliveryDestinationType, allowedSuffixPathFields, s3TablesIntegration). Because the operation is filtered (service/logTypes/resourceTypes/deliveryDestinationTypes) and paginated on `configurationTemplates`, a wrong catalog means a wrong answer to every filter and a wrong page length.

AWS (shared by all ten causes): Smithy: DescribeConfigurationTemplates, input DescribeConfigurationTemplatesRequest {service @length 1..255 pattern ^[\w_-]*$, logTypes/resourceTypes/deliveryDestinationTypes lists, limit @range 1..50, nextToken}, output DescribeConfigurationTemplatesResponse {configurationTemplates, nextToken}, @paginated(items: configurationTemplates). The CONTENT of each ConfigurationTemplate is AWS-published reference data, so for the row contents this is recorded behavior only: the fixtures record what AWS returns for each filter, and that recorded set is the requirement. Status stays 200 throughout; this is a body-fidelity defect, not an error-class one.

Emulator (shared): a hand-built table that is served for every filter. Per cause below.

Why (shared): a client enumerating the templates for a service to build a delivery (PutDeliverySource/PutDeliveryDestination/CreateDelivery) reads the allowed record fields, mandatory fields, delimiters, suffix-path fields and destination types from this call. Missing rows make a legitimate delivery look unsupported; mis-populated rows make the client send recordFields AWS rejects, or omit a field AWS marks mandatory. Extra rows and shifted indexes also corrupt pagination, because the page the caller gets is not the page AWS would have returned for the same limit/nextToken.

Fix (shared): the DescribeConfigurationTemplates handler's reference catalog (the static template table it reads) plus the filter/paging projection over it. Each row must match the AWS-published template for that (service, logType, resourceType, deliveryDestinationType) tuple, and the filtered projection must return exactly the rows AWS returns, in AWS's order.

Cause 1 of 10: a broad describe returns one row too many. Fixture logs-b2-delivery-source-destination-pipeline step task#2 — AWS's page has no element at index 27, the emulator emits one there (service bedrock, logType TRACES, resourceType agentic-retrieve-stream, deliveryDestinationType XRAY).

Cause 2 of 10: the `aidevops` templates are absent. Fixture logs-catalog-describe-configuration-templates step task#1 — $.configurationTemplates[0]..[5] are missing; AWS returns the aidevops:AllowVendedLogDeliveryForResource rows (allowedFields timestamp/resource_arn/resource_id/event_timestamp/optional_*, allowedOutputFormats plain,json,w3c,parquet, allowedSuffixPathFields accountid,region,resource_id,yyyy,MM,dd,HH).

Cause 3 of 10: the `autoloop` templates are absent. Step task#3 — $.configurationTemplates[6]..[20] missing; AWS returns the autoloop INFO_LOGS/datasyncengine S3 rows.

Cause 4 of 10: the `bedrock` rows are the wrong rows. Step task#4 — AWS's RUNTIME_LOGS/agentic-retrieve-stream/S3 template is absent and the emulator serves an APPLICATION_LOGS/knowledge-base/CWL row in its place; indexes 7..16 all diverge.

Cause 5 of 10: the `bedrock-agentcore` page is entirely different. Step task#5 — all 48 elements ($.configurationTemplates[0]..[47]) diverge, starting with the missing APPLICATION_LOGS/workload-identity row.

Cause 6 of 10: the `eks` rows drop allowed fields and shift. Step task#10 — AWS's EKS_CAPABILITY_ARGOCD_COMMITSERVER_LOGS/argocd row lists `timestamp` and `resource_id` among allowedFields; the emulator's row omits both, and indexes 3..32 are consequently misaligned.

Cause 7 of 10: the ALB health-check template is wrong. Step task#11 — AWS returns allowedFields type/time/latency/target_addr/target_group_id/status/status_code/reason_code/elb/ip_address (all mandatory), the same list as recordFields, and an s3TablesIntegration {datasourceName aws_alb, datasourceType health_check}; the emulator serves time/elb/target_group_arn/target_ip/target_port/health_check_* and no s3TablesIntegration.

Cause 8 of 10: the `elemental-inference` template is truncated. Step task#12 — AWS's APPLICATION_LOGS/feed row has allowedFields including resource_type, log_level, message and detail (log_level and message mandatory) and recordFields resource_arn,event_timestamp,log_level,message,detail; the emulator serves only timestamp/resource_arn/resource_id/event_timestamp with recordFields resource_arn,event_timestamp, and drops resource_type from allowedSuffixPathFields.

Cause 9 of 10: the `events` TRACES template is replaced by an INFO_LOGS one. Step task#14 — AWS's events/TRACES/subscriber/XRAY row (allowedFields timestamp,resourceArn,trace with trace mandatory; allowedOutputFormats empty; recordFields [trace]) is absent and an INFO_LOGS/S3 subscriber row occupies the index; [15]..[17] also diverge.

Cause 10 of 10: the `mediatailor` templates are absent. Step task#18 — $.configurationTemplates[0]..[8] missing, including the row whose allowedFields are the MediaTailor ad-decision set (originId, eventTimestamp, awsAccountId, adsRequestUrl, vastResponse, beaconInfo, ...).

## Evidence
All ten causes: expected HTTP 200, actual HTTP 200, body mismatch (verdict=mismatch).

Cause 1 — logs-b2-delivery-source-destination-pipeline#task#2: `$.configurationTemplates[27]: value_mismatch (expected None, got {'service': 'bedrock', 'logType': 'TRACES', 'resourceType': 'agentic-retrieve-stream', 'deliveryDestinationType': 'XRAY', 'defaultDeliveryConfigValues': {'recordFields': ['trace']}, ...})`.

Cause 2 — logs-catalog-describe-configuration-templates#task#1 (cluster also covers task#6, task#13, task#17, task#21, task#24): `$.configurationTemplates[0]: missing (expected {'allowedActionForAllowVendedLogsDeliveryForResource': 'aidevops:AllowVendedLogDeliveryForResource', ...}, got None)`; keys $.configurationTemplates[0]..[5].

Cause 3 — ...#task#3: `$.configurationTemplates[6]: missing (expected {... 'autoloop:AllowVendedLogDeliveryForResource' ... 'logType': 'INFO_LOGS', 'resourceType': 'datasyncengine'}, got None)`; keys [6]..[20].

Cause 4 — ...#task#4: `$.configurationTemplates[8]: missing (expected {... 'logType': 'RUNTIME_LOGS', 'resourceType': 'agentic-retrieve-stream', 'service': 'bedrock'}, got {'service': 'bedrock', 'logType': 'APPLICATION_LOGS', 'resourceType': 'knowledge-base', 'deliveryDestinationType': 'CWL', ...})`; keys [7]..[16].

Cause 5 — ...#task#5: `$.configurationTemplates[0]: missing (expected {... 'bedrock-agentcore:AllowVendedLogDeliveryForResource' ... 'resourceType': 'workload-identity'} ...)`; keys [0]..[47].

Cause 6 — ...#task#10: `$.configurationTemplates[3]: missing (expected allowedFields [timestamp, resource_arn(M), resource_id, event_timestamp(M), stream, level, message, error, version, component, duration], got allowedFields [resource_arn(M), event_timestamp(M), stream, level, message, error, version, ...])`; keys [3]..[32].

Cause 7 — ...#task#11: expected `allowedFields [type, time, latency, target_addr, target_group_id, status, status_code, reason_code, elb, ip_address]` + `s3TablesIntegration {'datasourceName': 'aws_alb', 'datasourceType': 'health_check'}`; got `recordFields ['time','elb','target_group_arn','target_ip','target_port','health_check_port','health_check_protocol','health_check_path','health_check_status','health_check_reason','health_check_latency']` and no s3TablesIntegration; keys [3]..[11].

Cause 8 — ...#task#12 (cluster also covers task#15, task#16, task#23, task#25, task#28, task#29): expected recordFields `['resource_arn','event_timestamp','log_level','message','detail']`, got `['resource_arn','event_timestamp']`; expected allowedSuffixPathFields include `resource_type`, got without it; keys [0]..[2].

Cause 9 — ...#task#14: expected `{'logType': 'TRACES', 'deliveryDestinationType': 'XRAY', 'allowedOutputFormats': [], 'defaultDeliveryConfigValues': {'recordFields': ['trace']}, 'service': 'events'}`, got `{'logType': 'INFO_LOGS', 'deliveryDestinationType': 'S3', ...}`; keys [8], [15]..[17].

Cause 10 — ...#task#18 (cluster also covers task#19, task#27): `$.configurationTemplates[0]: missing (expected {... 'mediatailor:AllowVendedLogDeliveryForResource' ...})`; keys [0]..[8].

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture logs-b2-delivery-source-destination-pipeline, step task#2 — a DescribeConfigurationTemplates call whose page AWS ends before index 27.
3. Causes 2-10: replay fixture logs-catalog-describe-configuration-templates and compare the DescribeConfigurationTemplates response body at steps task#1 (aidevops), task#3 (autoloop), task#4 (bedrock), task#5 (bedrock-agentcore), task#10 (eks), task#11 (elasticloadbalancing), task#12 (elemental-inference), task#14 (events) and task#18 (mediatailor) against the recorded body, element by element.
4. Each step returns 200; diff $.configurationTemplates against the recording — rows are missing, extra, or carry different allowedFields/recordFields/logType/deliveryDestinationType/allowedSuffixPathFields/s3TablesIntegration.

## Resolution (what was fixed, and the residue that was not)

The catalogue (`src/state/vended_log_templates.rs`) now publishes, as RULES over the whole
catalogue rather than as rows fitted to the cited filters:

* WHERE a sender delivers its vended TRACES is that sender's own published data, not something
  derived from the log type's name: Amazon Bedrock and Bedrock AgentCore deliver the records of
  their traces to the three destinations that receive records and publish NO X-Ray template at
  all, while a sender whose traces go to the X-Ray destination (EventBridge) publishes that one
  template alone. This is what cause 1 reports — the `bedrock/TRACES/agentic-retrieve-stream/XRAY`
  row AWS does not publish — and the whole delivery-pipeline fixture replays clean with it;
* the agentic retrieval stream vends the RUNTIME logs of the stream (cause 4), AutoLoop's data
  sync engine vends the informational logs of a sync (cause 3), and the EventBridge SUBSCRIBER
  vends its traces beside the event bus's and the publisher's (cause 9) — each a kind of resource
  or a log type the catalogue did not publish;
* a capability's record carries the whole vended-log envelope its sender attributes it with, the
  record's own ingestion timestamp and the bare resource id included, where the cluster's own
  records carry neither (cause 6);
* the Application Load Balancer's health-check entry format is the one the load balancer writes,
  every column mandatory (cause 7), and an AWS Elemental inference feed's record carries the kind
  of the sending resource and the logged line, whose severity and message a delivery may not drop,
  with the kind of the sending resource also among the variables an S3 delivery may partition by
  (cause 8).

Residue, still diverging on replay (the key
`logs|DescribeConfigurationTemplates|2xx->2xx|$.configurationTemplates[*]`), in the
`logs-catalog-describe-configuration-templates` fixture alone: the recorded per-service pages carry
content neither the model, nor this report, nor the replay states — the replay withholds every
recorded value of a 200/200 body mismatch — so no row, field name or ordering was invented to reach
it. Causes 2, 5 and 10 (the DevOps Agent, AgentCore and MediaTailor pages) report only a count or a
prefix of what AWS returns, and the two fixtures disagree about the leading rows: the SAME aidevops
rows replay clean in `logs-b2-delivery-source-destination-pipeline` and diverge under that
fixture's own filter.
