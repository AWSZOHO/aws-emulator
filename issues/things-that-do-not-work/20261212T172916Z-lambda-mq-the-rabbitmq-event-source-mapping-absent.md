Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle
Issue-Key: lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle|_poll#7|Timeout|return last
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.mq#mq
Issue-Commit: 2042387629d0fa47477088a0d1126368f3d1d2c8

# lambda__mq: the RabbitMQ event-source-mapping absent-queue lifecycle STILL reaches no verdict — the mapping never records its connect failure and the scenario is cut off at the 60 s budget

> _Note: this issue was identified against the code base at commit `2042387629d0fa47477088a0d1126368f3d1d2c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEventSourceMapping

## Description
One net-new root cause (a recurrence after three closed issues on the same check — see Traces).

Cause 1 of 1: an Amazon MQ (RabbitMQ) Lambda event source mapping that polls a queue nobody declared on the broker still produces no observable lifecycle, so the deploy/solve/cleanup/destroy scenario never progresses past its first gate and the harness kills the run. Failing check: lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle, verdict mismatch, "Error: Check timed out after 60.0s" with no phase of (deploy, solve, cleanup, destroy) reaching a verdict.

AWS: Smithy (com.amazonaws.lambda#AWSGirApiService) — GetEventSourceMapping / ListEventSourceMappings return EventSourceMappingConfiguration, which carries LastProcessingResult ("The result of the event source mapping's last processing attempt"), State ("Creating, Enabling, Enabled, Disabling, Disabled, Updating, or Deleting") and Queues ("(Amazon MQ) The name of the Amazon MQ broker destination queue to consume"), and ListEventSourceMappings filters by EventSourceArn. The model does not state the text of a processing result, so for that: recorded behavior only, as the check encodes it from a real-AWS recording — a CloudFormation-created RabbitMQ mapping goes Creating -> Enabled and then records LastProcessingResult exactly "PROBLEM: Failed to connect with event source." This is the complete fixed text of this error class; it carries no variable part (it names neither broker, queue nor vhost). State stays "Enabled" throughout — nothing disables the mapping — and the record is stable thereafter. On the same recording: DescribeBroker reports BrokerState "RUNNING" and EngineType "RabbitMQ" for a broker created with EngineType "RABBITMQ" (the response spelling, not the request enum); the broker's management API answers GET /api/queues/<vhost> -> 200 with the vhost's queue list, GET /api/queues/<vhost>/<queue> -> 404 for a never-declared queue, GET /api/connections -> [] while no consumer can bind, PUT /api/queues/<vhost>/<queue> -> 201, POST /api/exchanges/<vhost>/amq.default/publish -> {"routed": true}, DELETE of the declared queue -> 204; the consumer function is never invoked, so /aws/lambda/<FunctionName> does not exist; and once the queue is declared the SAME still-Enabled mapping delivers the published message, with the handler reading it under rmqMessagesByQueue["<queue>::<vhost>"]. Every name, id and marker above comes from the request/stack, never from one run. Reference: https://docs.aws.amazon.com/lambda/latest/dg/with-mq.html

Emulator: no assertion in the scenario is ever reached. The deploy phase's gate is a poll of GetEventSourceMapping(UUID=<stack output EventSourceMappingId>) every 10 s (budget 300 s) for a LastProcessingResult that startswith "PROBLEM"; that predicate is never satisfied, so the deploy phase never completes and the whole run ends on the harness budget with "Check timed out after 60.0s". Consequently none of the later facts — the mapping's State/Queues/FunctionArn as read by ListEventSourceMappings(EventSourceArn=<broker ARN>), DescribeBroker's BrokerState/EngineType, the broker management-API answers, the absent log group, the post-declare delivery into the handler's log, or the cleanup/destroy legs — is exercised at all.

Why: LastProcessingResult is the only durable signal AWS gives for a RabbitMQ source a mapping cannot consume. A client that models an Amazon MQ consumer on AWS's behavior gets no processing result at all from the emulator, so operator tooling, alarms and CI assertions that key on LastProcessingResult == "PROBLEM: Failed to connect with event source." either hang or conclude the mapping is healthy; and because no delivery ever occurs on the positive-control path either, "the function was never invoked" cannot be told apart from "the function can never be invoked".

Fix: the Lambda event-source-mapping poller/state machine for the Amazon MQ source type — the component that advances a mapping from Creating to Enabled and writes LastProcessingResult / State / StateTransitionReason into the record GetEventSourceMapping and ListEventSourceMappings serialize — together with the mq broker resource's RabbitMQ management API and queue-delivery path the scenario's positive control depends on.

Traces: lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle. This check has been filed and closed three times already and still reaches no verdict: resolved issues 20261113T060617Z-lambda-mq-the-amazon-mq-rabbitmq-event-source-mapping-absent.md, 20261127T225736Z-lambda-mq-the-cloudformation-deployed-rabbitmq-broker-lambda.md and 20261206T181645Z-lambda-mq-the-rabbitmq-event-source-mapping-lifecycle.md all claimed this scenario; the fixes did not make the connect-failure record observable, and the check is still cut off at the budget. Related but not covering it: open issues on other source types (SQS and MSK event source mappings) describe different source types, not the Amazon MQ/RabbitMQ one and its LastProcessingResult record.

## Evidence
Failing check lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle, verdict mismatch.

Actual (emulator), verbatim from the replay report:
  Error: Check timed out after 60.0s
No phase of PHASES = (deploy, solve, cleanup, destroy) reports a verdict; no assertion in the check body is reached.

The gate that never opens, from the check's deploy phase:
  _poll(lambda: lam.get_event_source_mapping(UUID=outs["EventSourceMappingId"]),
        lambda m: m.get("LastProcessingResult", "").startswith("PROBLEM"),
        timeout_s=300.0, interval_s=10.0,
        description="the mapping recorded its connection failure")
followed by the exact-text assertion
  faulted["LastProcessingResult"] == "PROBLEM: Failed to connect with event source."

Expected (the real-AWS recording the check encodes):
- GetEventSourceMapping(UUID) -> State "Enabled" and LastProcessingResult exactly "PROBLEM: Failed to connect with event source." (fixed text, no variable part), stable thereafter.
- ListEventSourceMappings(EventSourceArn=<broker ARN>) -> exactly 1 mapping; UUID == the stack's EventSourceMappingId, FunctionArn == the stack's FunctionArn, Queues == [<the template's QueueName>].
- DescribeBroker(BrokerId) -> BrokerState "RUNNING", EngineType "RabbitMQ" for a broker created as "RABBITMQ".
- Broker management API at BrokerInstances[0].ConsoleURL: GET /api/queues/<vhost> -> 200; GET /api/queues/<vhost>/<queue> -> 404; GET /api/connections -> []; PUT /api/queues/<vhost>/<queue> -> 201; POST /api/exchanges/<vhost>/amq.default/publish -> {"routed": true}; DELETE /api/queues/<vhost>/<queue> -> 204.
- /aws/lambda/<FunctionName> absent before the queue is declared; after the publish, a log line "Queue: <QueueName>::<vhost> Message: <marker>" (names and marker from the stack/request).
- The stack's resources all CREATE_COMPLETE: BrokerSecret (AWS::SecretsManager::Secret), RabbitMqBroker (AWS::AmazonMQ::Broker), ConsumerRole (AWS::IAM::Role), RabbitMqConsumer (AWS::Lambda::Function), RabbitMQEventSource (AWS::Lambda::EventSourceMapping), with the mapping's physical id equal to the stack output EventSourceMappingId.

Actual: none of the above is observed, because the run ends before the first gate is satisfied.

## Steps to Reproduce
1. Build and boot the emulator, then replay check lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle.
2. Manually: CreateStack from the check's template deployments/rabbitmq-consumer-absent-queue/template.json with Capabilities=[CAPABILITY_NAMED_IAM] — a SecretsManager generated secret, an AWS::AmazonMQ::Broker (EngineType RABBITMQ, SINGLE_INSTANCE), an IAM role, a nodejs AWS::Lambda::Function whose handler logs rmqMessagesByQueue, and an AWS::Lambda::EventSourceMapping with Queues=[<QueueName>], BatchSize=1 and SourceAccessConfigurations BASIC_AUTH=<secret> + VIRTUAL_HOST=/ — and wait for CREATE_COMPLETE.
3. Confirm the stack's five resources are CREATE_COMPLETE and that the RabbitMQEventSource physical id equals the stack output EventSourceMappingId.
4. Call mq DescribeBroker(BrokerId=<stack output BrokerId>) and read BrokerState and EngineType: AWS answers "RUNNING" / "RabbitMQ".
5. Poll lambda GetEventSourceMapping(UUID=<stack output EventSourceMappingId>) every 10 s for up to 300 s and read State and LastProcessingResult: AWS reaches State "Enabled" with LastProcessingResult "PROBLEM: Failed to connect with event source."; against the emulator no PROBLEM result ever appears, so the poll never returns and the scenario is killed at the harness budget.
6. Call lambda ListEventSourceMappings(EventSourceArn=<broker ARN>) and check the mapping's UUID, FunctionArn and Queues.
7. Against the broker's BrokerInstances[0].ConsoleURL (credentials from the BASIC_AUTH secret): GET /api/queues/<vhost>, GET /api/queues/<vhost>/<QueueName>, GET /api/connections — expect 200 / 404 / [].
8. Declare the queue (PUT /api/queues/<vhost>/<QueueName> -> 201) and publish (POST /api/exchanges/<vhost>/amq.default/publish -> {"routed": true}), then FilterLogEvents on /aws/lambda/<FunctionName> for "Queue: <QueueName>::<vhost> Message: <marker>" and re-read the mapping, which must still be "Enabled".
