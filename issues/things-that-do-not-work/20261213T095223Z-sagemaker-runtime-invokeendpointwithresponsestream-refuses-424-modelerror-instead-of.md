Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-runtime-response-stream-echo-payload-parts
Issue-Step: task#15
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-runtime-response-stream-echo-payload-parts
Issue-Shape-Id: com.amazonaws.sagemakerruntime#AmazonSageMakerRuntime
Issue-Key: sagemaker-runtime|InvokeEndpointWithResponseStream|2xx->4xx|$.__wire_eventstream__
Issue-Key: sagemaker-runtime|InvokeEndpointWithResponseStream|2xx->4xx|$headers.content-type
Issue-Key: sagemaker-runtime|InvokeEndpointWithResponseStream|2xx->4xx|$headers.x-amzn-invoked-production-variant
Issue-Key: sagemaker-runtime|InvokeEndpointWithResponseStream|2xx->4xx|$headers.x-amzn-sagemaker-content-type
Issue-Key: sagemaker-runtime|InvokeEndpointWithResponseStream|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.sagemakerruntime#AmazonSageMakerRuntime
Issue-Trace-Services: com.amazonaws.sagemakerruntime#AmazonSageMakerRuntime
Issue-Commit: fcff48c93c770aa69569fe0c2cf1281d36ded785

# sagemaker-runtime InvokeEndpointWithResponseStream refuses 424 ModelError instead of serving the 200 event-stream response

> _Note: this issue was identified against the code base at commit `fcff48c93c770aa69569fe0c2cf1281d36ded785`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeEndpointWithResponseStream

## Description
Cause 1 of 1: InvokeEndpointWithResponseStream never delivers a streamed inference — it answers the pre-stream modelled ModelError for an invocation that the same emulator's control-plane state is able to serve, so the whole response-stream route is unusable.

AWS: Smithy (service com.amazonaws.sagemakerruntime, InvokeEndpointWithResponseStream): POST /endpoints/{EndpointName}/invocations-response-stream, http success code 200. The output binds Body -> ResponseStream with @httpPayload + @streaming (an event-stream union whose member PayloadPart carries the model's bytes as its @eventPayload), so a served invocation is answered HTTP 200 with Content-Type: application/vnd.amazon.eventstream and one or more PayloadPart frames carrying the bytes the serving container rendered. The remaining output members are @httpHeader-bound and travel on that same 200 response: ContentType -> X-Amzn-SageMaker-Content-Type ("the MIME type of the inference returned from the model container") and InvokedProductionVariant -> x-Amzn-Invoked-Production-Variant ("identifies the production variant that was invoked"). The modelled 424 ModelError is documented for the case where the customer's model container itself returned a 4xx/5xx (its own status and sentence travel in OriginalStatusCode / OriginalMessage) — it is NOT the answer for an endpoint that is InService with a model deployed behind its variant. In the recording the endpoint was created and DescribeEndpoint (setup#14 of the same fixture) reported it InService with a production variant and a deployed image, and the recorded invocation returned 200 with a PayloadPart event whose JSON body carried the keys 'features' and 'label', the invoked variant 'primary' and content type application/json.

Emulator: the same request is answered HTTP 424 with Content-Type: application/json (the JSON error envelope) and no event-stream body at all: $.__wire_eventstream__ is absent where the recording carries [{type: PayloadPart, keys: [features, label]}], and both header-bound output members are missing — x-amzn-invoked-production-variant (expected 'primary') and x-amzn-sagemaker-content-type (expected 'application/json') are not emitted. The handler reached its ModelError branch, i.e. crate::state::inference::serve returned NoInference::Refused (no artifact / artifact unreadable / no record the model applies to / media type the container does not accept) for a deployment the control plane reports as serving. Hypothesis: the artifact for the variant's model cannot be resolved or read back out of the emulator's own S3 for this endpoint, so load_served_artifact yields a ServingRefusal before any inference runs; the event-stream framing path (response_stream / event_stream::frame_payload_event) is never entered, so it is untested by this trace rather than proven wrong.

Why: a client that invokes a streaming SageMaker endpoint gets a terminal 424 ModelError instead of a stream. The AWS SDKs surface that as a ModelError exception rather than an EventStream of PayloadPart events, so no consumer of the streaming API can read a single byte of inference; retry logic treats 424 as a model-side failure and gives up, and code that reads x-amzn-invoked-production-variant / x-amzn-sagemaker-content-type to attribute or decode the answer sees neither header. Because the error status and content type differ from a 200 event-stream response, even generic clients cannot fall back.

Fix: the serving path behind this route — crate::state::inference::serve and the artifact resolution it calls (sagemaker::state::load_served_artifact / serve_inference_off_worker) must resolve the model deployed behind an InService variant and compute an answer, and the operation handler's refusal mapping must only answer 424 ModelError when the container itself refused. Once an answer is produced, the handler's response_stream path must emit HTTP 200 with Content-Type: application/vnd.amazon.eventstream, one PayloadPart frame per chunk of the model's bytes, and the header-bound output members X-Amzn-SageMaker-Content-Type and x-Amzn-Invoked-Production-Variant.

Traces: sagemaker-runtime-response-stream-echo-payload-parts#task#15 (expected 200 event-stream, got 424 JSON). Related but distinct open issues on this service, neither of which covers this route's success path: 20261029T233857Z-sagemaker-runtime-drops-errorcode-message-from-refusal-bodies.md and 20261031T024432Z-sagemaker-runtime-validationerror-constraint-message-renders-the-member.md. Code citations: services/service-com-amazonaws-sagemakerruntime-amazonsagemakerruntime/src/ops/invoke_endpoint_with_response_stream.rs lines 415-452 (serve -> ModelError branch) and 462-490 (response_stream framing); services/service-com-amazonaws-sagemakerruntime-amazonsagemakerruntime/src/state/inference.rs lines 186-224 (serve, load_served_artifact, Refused mapping).

## Evidence
Fixture sagemaker-runtime-response-stream-echo-payload-parts, step task#15, operation InvokeEndpointWithResponseStream.
Expected (recorded AWS): status 200; $headers.content-type = 'application/vnd.amazon.eventstream'; $headers.x-amzn-invoked-production-variant = 'primary'; $headers.x-amzn-sagemaker-content-type = 'application/json'; $.__wire_eventstream__ = [{'type': 'PayloadPart', 'keys': ['features', 'label']}].
Actual (emulator): status 424; $headers.content-type = 'application/json'; x-amzn-invoked-production-variant missing; x-amzn-sagemaker-content-type missing; $.__wire_eventstream__ missing (no event-stream body served).
Context from the same fixture: setup#14 DescribeEndpoint returned 200 with the endpoint's ProductionVariants and a DeployedImages entry, i.e. the emulator's own state reports a deployed, serving variant for the endpoint that task#15 then refuses as a model failure. (The only divergence in that setup step is the already-filed ECR-host rewrite, owned by 20261212T193510Z-sagemaker-describeendpoint-rewrites-deployedimages-resolvedimage-s-ecr-registry.md.)
In the fixed vs variable parts of the response: status 200, the content type 'application/vnd.amazon.eventstream', the event type 'PayloadPart' and the two header names are fixed requirements; the variant name ('primary'), the rendered content type and the JSON keys of the answer are values taken from the endpoint's state and the model applied to the request payload.

## Steps to Reproduce
1. Replay fixture sagemaker-runtime-response-stream-echo-payload-parts against the emulator (replay_wire_corpus).
2. The setup steps create a SageMaker model, endpoint config and endpoint and wait for it to be InService; setup#14 DescribeEndpoint confirms a production variant with a deployed image.
3. Step task#15 issues POST /endpoints/{EndpointName}/invocations-response-stream with the recorded JSON payload and Content-Type: application/json.
4. Observe HTTP 424 with a JSON ModelError envelope instead of HTTP 200 with Content-Type: application/vnd.amazon.eventstream, a PayloadPart frame carrying the model's answer (JSON keys features/label), and the headers x-amzn-invoked-production-variant and x-amzn-sagemaker-content-type.
