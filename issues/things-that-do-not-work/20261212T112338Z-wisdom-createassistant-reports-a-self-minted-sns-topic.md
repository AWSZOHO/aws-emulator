Issue-Source: trace-sweep-divergence
Issue-Trace: wisdom-assistant-association-error-paths
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wisdom-assistant-association-error-paths
Issue-Shape-Id: com.amazonaws.wisdom#WisdomService
Issue-Key: wisdom|CreateAssistant|2xx->2xx|$.assistant.integrationConfiguration.topicIntegrationArn
Issue-Finder-Service: com.amazonaws.wisdom#WisdomService
Issue-Trace-Services: com.amazonaws.wisdom#WisdomService
Issue-Commit: b8efe85cd62d43190deb92b287dadc60dc70f074

# Wisdom CreateAssistant reports a self-minted SNS topic in integrationConfiguration.topicIntegrationArn instead of the assistant's integrated topic

> _Note: this issue was identified against the code base at commit `b8efe85cd62d43190deb92b287dadc60dc70f074`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAssistant

## Description
Cause 1 of 1: CreateAssistant's 200 response carries the wrong value in $.assistant.integrationConfiguration.topicIntegrationArn — the ARN of a topic the emulator minted for itself, not the Amazon SNS topic the recorded flow established for the assistant.

AWS: Smithy model services/service-com-amazonaws-wisdom-wisdomservice/smithy-model/com-amazonaws-wisdom-wisdomservice.json — CreateAssistant POST /assistants -> 200, output AssistantData; AssistantData.integrationConfiguration targets AssistantIntegrationConfiguration, whose member topicIntegrationArn (GenericArn, @length 1..2048, @pattern ^arn:[a-z-]+?:[a-z-]+?:[a-z0-9-]*?:([0-9]{12})?:[a-zA-Z0-9-:/]+$) is documented as "The Amazon Resource Name (ARN) of the integrated Amazon SNS topic used for streaming chat messages." CreateAssistantRequest models NO member for the topic, so the model states nothing about which topic an assistant is integrated with or how it is named — recorded behavior only: the recorded fixture step reports the assistant integrated with the SNS topic the flow's own topic binding names (the corpus carries it as the step's bound topic ARN value), i.e. the reported ARN resolves to the topic that the flow established and that the rest of the flow can subscribe to.

Emulator: for the same step the emulator answers 200 but reports a topicIntegrationArn naming a topic it provisioned itself at create time, whose name is composed as "<arn-namespace>-assistant-<generated assistantId>" (replay detail: $.assistant.integrationConfiguration.topicIntegrationArn value_mismatch — expected the step's bound topic ARN, got an arn:aws:sns:<region>:<account>:wisdom-assistant-<uuid> topic). The status, the envelope and every other member of AssistantData match; only this member diverges. The divergence is not a mere per-run id inside one template: the two ARNs name topics of different kinds — the flow's integrated topic versus one named after the assistant id the create just minted.

Why: a client reads topicIntegrationArn to subscribe to (or publish chat messages onto) the assistant's streaming topic. Against the emulator it is handed a topic that exists only because CreateAssistant made it, so it subscribes to a stream the rest of the flow never writes to, and any assertion or wiring that joins the assistant to the topic the surrounding flow set up fails — silently, because the call succeeded with a well-formed ARN.

Fix: CreateAssistant's handler and the shared assistant-topic provisioning it drives — the handler must report the topic the assistant is integrated with for the flow rather than deriving a topic name from the generated assistantId, and must persist that same ARN on the assistant record so GetAssistant/ListAssistants keep agreeing with the create. No open issue covers this; the two open wisdom-related issues (cloudformation__wisdom, cloudformation__qconnect) are about CloudFormation resource-type registration and are unrelated.

Traces: wisdom-assistant-association-error-paths#setup#1 (CreateAssistant, 200 -> 200, key $.assistant.integrationConfiguration.topicIntegrationArn).

## Evidence
Replay of fixture wisdom-assistant-association-error-paths, step setup#1 (service wisdom, operation CreateAssistant):
- expected status 200, actual status 200 (status and error code agree; this is a body-value divergence)
- verdict: mismatch; detail: "$.assistant.integrationConfiguration.topicIntegrationArn: value_mismatch (expected '{{topic_arn}}', got 'arn:aws:sns:us-west-2:000000000000:wisdom-assistant-7de30965-9734-f5c1-3229-c75d9149d92a')"
- divergence_key: service=wisdom|CreateAssistant|status=200->200|keys=$.assistant.integrationConfiguration.topicIntegrationArn
- affected (1): wisdom-assistant-association-error-paths#setup#1

Fixed vs variable parts of the expectation: the requirement is that topicIntegrationArn name the SNS topic the assistant is integrated with in the flow (the corpus's bound topic value for that step). The region, the 12-digit account and the uuid inside the actual ARN are per-run values and are NOT the defect; the defect is that the topic NAMED is one the create minted for itself ("wisdom-assistant-<assistantId>"), not the integrated topic the step reports.

Emulator source backing the behavior: services/service-com-amazonaws-wisdom-wisdomservice/src/ops/create_assistant.rs:294-314 provisions a topic through service_common::assistant_streaming_topic::provision and writes whatever ARN comes back onto the record; services/common/src/assistant_streaming_topic.rs:39-41 composes that topic's name as format!("{service_name}-assistant-{assistant_id}").

Hypothesis: because CreateAssistantRequest models no topic member, the emulator chose to mint a topic per assistant; the recorded service instead reports the topic already associated with the flow, so a name derived from the new assistant id can never match it.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
2. Fixture wisdom-assistant-association-error-paths, phase step setup#1: POST /assistants (Wisdom CreateAssistant) with the fixture's name/type payload.
3. Read $.assistant.integrationConfiguration.topicIntegrationArn in the 200 response.
4. Observed: an ARN of the form arn:aws:sns:<region>:<account>:wisdom-assistant-<assistantId> — a topic CreateAssistant itself created. Expected: the ARN of the SNS topic the step's flow binds as the assistant's integrated streaming topic.
5. A follow-up GetAssistant returns the same self-minted ARN, so the divergence persists for the whole flow.
