Issue-Source: trace-sweep-divergence
Issue-Trace: resiliencehub-grouping-recommendation-task-refusals
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resiliencehub-grouping-recommendation-task-refusals
Issue-Shape-Id: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Key: resiliencehub|StartResourceGroupingRecommendationTask|4xx->4xx|$.__type
Issue-Key: resiliencehub|DescribeApp|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Trace-Services: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Commit: c2ff5608f385fa9e5fb865cc9a0e1fdf66afdbd4

# resiliencehub restJson1 404 error bodies carry a __type discriminator in the wrong form

> _Note: this issue was identified against the code base at commit `c2ff5608f385fa9e5fb865cc9a0e1fdf66afdbd4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartResourceGroupingRecommendationTask

## Description
Two divergences, both on the `__type` member of a 404 error body, on two different operations — i.e. one error-envelope fault reached through two handlers. In both the HTTP status (404), the error class chosen (ResourceNotFoundException) and the `message` member all matched the recording; the ONLY diverging key is `$.__type`, the error discriminator the body carries.

AWS: Smithy (services/service-com-amazonaws-resiliencehub-awsresiliencehub/smithy-model/com-amazonaws-resiliencehub-awsresiliencehub.json): the service AwsResilienceHub (sdkId resiliencehub, apiVersion 2020-04-30) speaks protocol restJson1; `ResourceNotFoundException` is an @error("client") with @httpError(404), documented "This exception occurs when the specified resource could not be found.", and is modeled on both StartResourceGroupingRecommendationTask (POST /start-resource-grouping-recommendation-task) and DescribeApp (POST /describe-app). For the FORM of the discriminator, recorded behavior only: the recorded 404 bodies carry a `__type` whose value the replay asserts on by shape (reported as '<shaped-not-asserted>'), and the bare shape name the emulator writes is not of that form. Hypothesis: AWS writes the qualified shape-id form (namespace + '#' + shape name) rather than the bare name — the exact recorded spelling must be read off the fixture, not from this sentence. What IS a requirement and is already met: HTTP 404, the error code ResourceNotFoundException, and the message, whose fixed text is this error class's wording with the addressed resource's identifier (the request's `appArn`, and for a version the `appVersion`) substituted in — those are taken from the request and the emulator's state, never copied from one recording.

Cause 1 of 2: StartResourceGroupingRecommendationTask against an `appArn` that does not exist. Fixture resiliencehub-grouping-recommendation-task-refusals, step task#2. Emulator: answers 404 with a body whose `__type` is the bare string 'ResourceNotFoundException'; expected is the shape the recorded 404 carries for that key.

Cause 2 of 2: DescribeApp against an `appArn` that was deleted (the fixture's teardown read-back). Fixture resiliencehub-grouping-recommendation-task-refusals, step teardown#10. Emulator: same 404, same bare `__type` value 'ResourceNotFoundException', same mismatch — a second operation reaching the same envelope.

Why: `__type` is how a JSON-protocol client decides WHICH modeled exception it received. A client that keys off the body discriminator (an SDK or hand-rolled client that reads `__type` rather than the `x-amzn-errortype` header, a proxy or test harness that classifies errors from the body, a recorded-response differ) does not recognise the emulator's value as the same error AWS returns, so a not-found is surfaced as an unclassified or generic failure and retry/branching logic that distinguishes ResourceNotFoundException from the other 4xx classes takes the wrong branch. Because it is the envelope and not a handler, EVERY modeled error of this service is affected, not only the two operations the corpus happened to exercise.

Fix: the restJson1 error-response serializer for this service — the component that builds the error envelope (`__type` plus `message`) once for all modeled errors — not the two handlers. Both handlers already pick the right error shape and status: resolve_app_version_resources.rs/the grouping-task and describe-app handlers construct `ResourceNotFoundException` with the right message, resourceId and resourceType, and the status comes from the model's @httpError(404). Only the discriminator the envelope writes needs to match the recorded form.

Traces: resiliencehub-grouping-recommendation-task-refusals#task#2 (StartResourceGroupingRecommendationTask, representative) and resiliencehub-grouping-recommendation-task-refusals#teardown#10 (DescribeApp). No open issue covers these: the only open resiliencehub-prefixed issues are for the distinct service resiliencehubv2 (resiliencehubv2 TagResource empty response omits the Content-Length header; resiliencehubv2 GetTestTemplate serves a placeholder test-template catalog).

## Evidence
Divergence 1 (verdict=mismatch, service=resiliencehub, operation=StartResourceGroupingRecommendationTask, expected_status=404, actual_status=404):
  detail: "$.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')"
  divergence_key: service=resiliencehub|StartResourceGroupingRecommendationTask|status=404->404|keys=$.__type
  fixture/step: resiliencehub-grouping-recommendation-task-refusals#task#2

Divergence 2 (verdict=mismatch, service=resiliencehub, operation=DescribeApp, expected_status=404, actual_status=404):
  detail: "$.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')"
  divergence_key: service=resiliencehub|DescribeApp|status=404->404|keys=$.__type
  fixture/step: resiliencehub-grouping-recommendation-task-refusals#teardown#10

Expected (both): HTTP 404 with a restJson1 error body whose `__type` discriminator is in the form the recorded AWS response carries for ResourceNotFoundException.
Actual (both): HTTP 404 whose body discriminator `__type` is the bare shape name 'ResourceNotFoundException'. The status and the `message` member matched the recording in both steps — no other key is flagged — so the divergence is confined to the discriminator's form, in the shared error envelope rather than in either handler.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture resiliencehub-grouping-recommendation-task-refusals, step task#2: POST /start-resource-grouping-recommendation-task with an `appArn` that matches the modeled Arn pattern but names no existing application. The response is 404; read `$.__type` from the body — it is the bare 'ResourceNotFoundException' instead of the recorded form.
3. Same fixture, step teardown#10: after the application is deleted, POST /describe-app with its `appArn`. The response is again 404 with the same bare `$.__type`.
4. Compare each body against the recorded 404 for that step: status and `message` agree, `$.__type` does not.
