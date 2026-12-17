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
Issue-Commit: 4969611d00509e0d46df4a54fb24b5fd96939771

# wisdom CreateAssistant reports a self-composed streaming-topic ARN, not the assistant's integrated SNS topic

> _Note: this issue was identified against the code base at commit `4969611d00509e0d46df4a54fb24b5fd96939771`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAssistant

## Description
Cause 1 of 1: the `assistant.integrationConfiguration.topicIntegrationArn` that `CreateAssistant` answers is not the ARN of the Amazon SNS topic the recorded assistant streams chat messages through — it is an ARN the Wisdom service composes for itself from its own ARN namespace and the assistant id it just minted.

AWS: `CreateAssistant` answers `AssistantData`, whose `integrationConfiguration` is an `AssistantIntegrationConfiguration` carrying `topicIntegrationArn` — Smithy: `AssistantIntegrationConfiguration.topicIntegrationArn`, target `GenericArn`, @length min 1 max 2048, @pattern `^arn:[a-z-]+?:[a-z-]+?:[a-z0-9-]*?:([0-9]{12})?:[a-zA-Z0-9-:/]+$`, documented as "The Amazon Resource Name (ARN) of the integrated Amazon SNS topic used for streaming chat messages." `CreateAssistantRequest` models NO member for it (members: clientToken, name, type, description, tags, serverSideEncryptionConfiguration), so the value is wholly service-minted: the service provisions the assistant's streaming topic in Amazon SNS and reports the ARN Amazon SNS owns for it. Recorded behavior only for the value itself: the fixture's recorded 200 response carries, at `$.assistant.integrationConfiguration.topicIntegrationArn`, the topic ARN the fixture binds as `{{topic_arn}}` — i.e. the ARN of the SNS topic that actually backs this assistant's chat-message stream in the recording, the SAME ARN the SNS view of that topic and every later read of the assistant resolve to. The requirement is the IDENTITY of the value (the assistant's integrated topic as Amazon SNS holds it), not any literal ARN string: region, account id and the generated assistant id in any one recording are per-run values.

Emulator: the step replays with status 200 (expected 200), every other field of the response agrees, and only this member diverges — `$.assistant.integrationConfiguration.topicIntegrationArn: value_mismatch (expected '{{topic_arn}}', got 'arn:aws:sns:us-west-2:000000000000:wisdom-assistant-295f3ff3-bf97-47e5-702b-60cd7ebbee49')`. The shape of what it answers is `arn:aws:sns:<region>:<account>:<arn-namespace>-assistant-<assistantId>` — the emulator's own naming scheme (`services/common/src/assistant_streaming_topic.rs::topic_name`, `format!("{service_name}-assistant-{assistant_id}")`, driven from `CreateAssistant` with `crate::state::ARN_NAMESPACE`) — rather than the topic the assistant is actually integrated with as the fixture binds it. In the quoted value, `arn:aws:sns:` and the literal infix `-assistant-` are the emulator's fixed text; `us-west-2`, `000000000000` and `295f3ff3-bf97-47e5-702b-60cd7ebbee49` are per-run values (request region, emulator account, freshly minted assistant id) and are NOT part of the requirement.

Why: `topicIntegrationArn` is the one handle a client has on an assistant's chat-message stream — a contact-centre integration reads it from the create (or from a later `GetAssistant`) and then subscribes to, publishes to, or authorizes that topic through Amazon SNS. When the emulator answers an ARN that is not the assistant's integrated topic as the recording holds it, the client subscribes to the wrong topic (or to one nothing streams through) and never receives a chat message, while the create looks entirely successful; any policy or subscription the client attaches is attached to the wrong resource. Because the same value is persisted onto the assistant record and replayed by `GetAssistant`/`ListAssistants`, the wrong handle is stable rather than self-correcting.

Fix: the `CreateAssistant` handler's streaming-topic provisioning and the shared provisioning it drives — the assistant's reported topic must be the topic Amazon SNS answered FOR THAT ASSISTANT, carried through to the record the store keeps (`topic_integration_arn`) so the create's response and every later read of the assistant report that same ARN; the provisioning must not substitute a locally composed `<namespace>-assistant-<id>` ARN for the one the owning service answered. File/line citations are under Traces.

No open issue covers this: the only filed wisdom issues are the two CloudFormation resource-type gaps (`cloudformation__wisdom: CloudFormation does not register AWS::Wisdom::Assistant, KnowledgeBase or AssistantAssociation` and `cloudformation__qconnect: ...no AWS::Wisdom::* resource type`), which are about CFN registration, not about what `CreateAssistant` reports on the wire.

## Evidence
Replay cluster (divergence_key `service=wisdom|CreateAssistant|status=200->200|keys=$.assistant.integrationConfiguration.topicIntegrationArn`):
  fixture_id: wisdom-assistant-association-error-paths
  step_key:   setup#1
  operation:  CreateAssistant   service: wisdom   verdict: mismatch
  expected_status 200, actual_status 200
  detail: $.assistant.integrationConfiguration.topicIntegrationArn: value_mismatch (expected '{{topic_arn}}', got 'arn:aws:sns:us-west-2:000000000000:wisdom-assistant-295f3ff3-bf97-47e5-702b-60cd7ebbee49')
  affected (1): wisdom-assistant-association-error-paths#setup#1
  stub_path: (none)   owned_by: (none)

Expected: `$.assistant.integrationConfiguration.topicIntegrationArn` equals the ARN of the Amazon SNS topic the assistant is integrated with — the value the fixture binds as `{{topic_arn}}`.
Actual:   an ARN the Wisdom service composed itself, `arn:aws:sns:<region>:<account>:wisdom-assistant-<assistantId>` (this run: `arn:aws:sns:us-west-2:000000000000:wisdom-assistant-295f3ff3-bf97-47e5-702b-60cd7ebbee49`).

Model evidence (smithy_query, services/service-com-amazonaws-wisdom-wisdomservice/smithy-model/com-amazonaws-wisdom-wisdomservice.json):
  CreateAssistant — POST /assistants, success 200, output CreateAssistantResponse{assistant: AssistantData}; input members clientToken/name/type/description/tags/serverSideEncryptionConfiguration only (no topic member).
  AssistantIntegrationConfiguration.topicIntegrationArn — GenericArn, @length 1..2048, @pattern ^arn:[a-z-]+?:[a-z-]+?:[a-z0-9-]*?:([0-9]{12})?:[a-zA-Z0-9-:/]+$, doc "The Amazon Resource Name (ARN) of the integrated Amazon SNS topic used for streaming chat messages."

Code evidence (where the reported value is produced):
  services/service-com-amazonaws-wisdom-wisdomservice/src/ops/create_assistant.rs:298-304 — `service_common::assistant_streaming_topic::provision(ctx.callback(), &region, crate::state::ARN_NAMESPACE, &assistant_id)`.
  services/service-com-amazonaws-wisdom-wisdomservice/src/ops/create_assistant.rs:310-333 — the returned value is written onto the record (`assistant.topic_integration_arn`) and answered from `to_data()`.
  services/common/src/assistant_streaming_topic.rs:39-41 — `topic_name` = `format!("{service_name}-assistant-{assistant_id}")`, which is the `wisdom-assistant-<assistantId>` suffix seen on the wire.
  services/common/src/assistant_streaming_topic.rs:50-81 — `provision` asks SNS `CreateTopic` for that name and reports `answer.topic_arn`.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (`replay_wire_corpus`), trace set simparity-wire-aws-v1.
2. Replay fixture `wisdom-assistant-association-error-paths`, step `setup#1`: POST /assistants against the wisdom endpoint with a CreateAssistantRequest naming an assistant of type AGENT (the fixture's setup step).
3. Read `$.assistant.integrationConfiguration.topicIntegrationArn` from the 200 response.
4. Observed: `arn:aws:sns:<region>:<account>:wisdom-assistant-<assistantId>` — an ARN composed from the service's own ARN namespace and the freshly minted assistant id, which is not the assistant's integrated streaming topic as the fixture binds it (`{{topic_arn}}`); the step is reported as a mismatch on exactly that key while the status (200) and all other members agree.
5. Expected: the member carries the ARN of the Amazon SNS topic the assistant actually streams chat messages through — the value `{{topic_arn}}` resolves to — and a subsequent GetAssistant for the same assistant reports that identical ARN.
