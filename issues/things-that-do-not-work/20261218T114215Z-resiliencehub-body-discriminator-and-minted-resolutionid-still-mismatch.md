Issue-Source: trace-sweep-divergence
Issue-Trace: resiliencehub-app-version-draft-composition
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resiliencehub-app-version-draft-composition resiliencehub-app-version-publish resiliencehub-grouping-recommendation-task-refusals
Issue-Shape-Id: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Key: resiliencehub|ResolveAppVersionResources|2xx->2xx|$.resolutionId
Issue-Key: resiliencehub|StartResourceGroupingRecommendationTask|4xx->4xx|$.__type
Issue-Key: resiliencehub|DescribeApp|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Trace-Services: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Commit: 9f58d57c07f9c8372b97666a5cacd0a794848403

# resiliencehub body discriminator and minted resolutionId still mismatch the recorded wire (3 causes)

> _Note: this issue was identified against the code base at commit `9f58d57c07f9c8372b97666a5cacd0a794848403`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ResolveAppVersionResources

## Description
Three net-new wire causes on the resiliencehub service (com.amazonaws.resiliencehub#AwsResilienceHub, apiVersion 2020-04-30, protocol restJson1). All three are in what a RESPONSE BODY carries - the 200 body's server-minted `resolutionId`, and the 404 refusal body's `__type` discriminator on two operations. There are 3 causes in this bundle and ALL 3 must be closed before it is submitted; re-replay all three bindings named below. None of the three clusters is stub-blocked (stub_path "") and all three were reported with an empty owned_by.

IMPORTANT CONTEXT FOR THE FIXER - both faults have already been 'fixed' once by swapping to the opposite form, and both swaps still diverge. Resolved issue 20261208T185822Z-resiliencehub-response-bodies-diverge-from-recorded-aws-errors reported `$.resolutionId` as a HYPHENATED v4 UUID (mismatch) and `$.__type` as ABSENT (missing); the checkout now mints an UNHYPHENATED 32-hex token and writes a BARE shape name, and the replay reports BOTH as mismatches again. Do not guess a third form: read the recorded response body for each step named under Traces and emit exactly the form it carries.

Cause 1 of 3: ResolveAppVersionResources answers a `resolutionId` whose lexical form is not the recorded one (fixture resiliencehub-app-version-draft-composition, step task#12; the same cluster also covers resiliencehub-app-version-publish#task#6).
AWS: recorded behavior only. Smithy: ResolveAppVersionResourcesResponse.resolutionId -> String255, @required, @length min 1 max 255, doc "The identifier for a specific resolution." - the model states NO @pattern, so the requirement is the shape the recording carries. The recorded 200 body carries a per-run resolutionId whose exact value the fixture does not assert (expected '<shaped-not-asserted>') but whose SHAPE it does assert, and neither of the two forms this emulator has shipped satisfies it: not the hyphenated 8-4-4-4-12 UUID (reported previously) and not the compact 32-character unhyphenated hex token it ships now. The handle is opaque, server-generated and never derived from the request; those properties are independent of its lexical form.
Emulator: status 200 and every other member (appArn, appVersion, status) match; `$.resolutionId` diverges - replay detail `$.resolutionId: value_mismatch (expected '<shaped-not-asserted>', got '6d9e5340b2204d10a57fb8e2623f5183')`. That literal is one run's output, not a requirement: the requirement is the FORM. The current form is deliberate - state.rs documents RESOLUTION_ID_CHARACTERS = 32 as "RECORDED behaviour" and `mint_resolution_id()` returns `::uuid::Uuid::new_v4().simple().to_string()`. The recording contradicts that claim, exactly as it earlier contradicted the hyphenated form.
Why: a client that stores, logs, indexes or round-trips a Resilience Hub resolution handle - or sizes a field/column for it, or validates its form - sees a token of a different class and length here than AWS issues, so code validated against the emulator accepts or rejects handles the real service never produces, and recorded-vs-replayed comparison of this operation never matches. The handle is also echoed by DescribeAppVersionResourcesResolutionStatus and the resolution-scoped listings, so every reader of it is wrong too.
Fix: the service's state layer - the handle minter `mint_resolution_id` that `ResourceResolution::started_at` calls, and the constant that documents its width - must mint the form the recording carries, keeping the handle opaque, unique and non-ordering. No change is needed in the operation handler or the serializer. File and line citations are under Traces.
Traces: resiliencehub-app-version-draft-composition#task#12 (representative; cluster also covers resiliencehub-app-version-publish#task#6).

Cause 2 of 3: StartResourceGroupingRecommendationTask's 404 refusal body names the error shape in a form the recorded body does not carry (fixture resiliencehub-grouping-recommendation-task-refusals, step task#2).
AWS: Smithy: StartResourceGroupingRecommendationTask is POST /start-resource-grouping-recommendation-task, input `appArn` @required (Arn, pattern ^arn:(aws|aws-cn|aws-iso|aws-iso-[a-z]{1}|aws-us-gov):...); modeled errors AccessDeniedException 403, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400. ResourceNotFoundException (errorKind client, httpError 404) declares exactly `message` (String500, @length 1..500), `resourceId` and `resourceType`; doc "This exception occurs when the specified resource could not be found." The status (404), the error class (ResourceNotFoundException in `x-amzn-errortype`, which the replay does NOT flag) and the message are all correct here. What the recording pins about the body discriminator is recorded behavior only: the fixture shape-asserts `$.__type` without asserting its text, and the recorded value is neither ABSENT (the previously filed state) nor the bare shape name `ResourceNotFoundException` (the state now). The message itself is this service's not-found sentence - fixed text "App not found for appArn " followed by the one variable part, the `appArn` value taken from the request - and it matched.
Emulator: answers 404 with a body whose discriminator member holds the bare shape name - replay detail `$.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')`, expected_status 404, actual_status 404, no other path flagged. This is deliberate in the checkout: src/service/rest_json_error_body.rs states the rule "both carry the same token: the error shape's NAME", src/service/error_type_locator.rs re-exports SHAPE_DISCRIMINATOR = "__type" from services/common, and src/service.rs therefore takes no override_protocol seam (returns None) so the shared restJson1 renderer's bare `__type` goes out unchanged.
Why: a client that resolves the exception class from the body rather than from the header - an older SDK, a botocore-style parser that falls back to the discriminator, anything that logs, diffs or round-trips the raw error document - reads a discriminator in a form AWS does not serialize, and a strict decoder or a payload-equality assertion against the modeled ResourceNotFoundException shape fails. The refusal is therefore not the document AWS puts on the wire even though its status, class and message are right.
Fix: this service's restJson1 error-BODY rendering - the rule stated in src/service/rest_json_error_body.rs and taken unchanged through src/service.rs's override_protocol / override_refusal seams, over the helpers services/common/src/rest_json_error_body.rs already provides for exactly this (`without_error_shape_in_body` / `with_restated_error_shape` / the ServedErrorBody* and QualifiedErrorType* wrappers). Hypothesis: the recorded discriminator is the NAMESPACE-QUALIFIED form `com.amazonaws.resiliencehub#ResourceNotFoundException` rather than the bare name - services/common's own `shape_named` notes a value "may arrive namespaced" - which is the one remaining form once absence and the bare name are both excluded by replay. The recording is the authority; read it before editing. Leave the status, the `x-amzn-errortype` header, the message and the success path untouched.
Traces: resiliencehub-grouping-recommendation-task-refusals#task#2 (StartResourceGroupingRecommendationTask, 404 vs 404, key $.__type, affected_count 1).

Cause 3 of 3: DescribeApp's 404 refusal body carries the same diverging discriminator - the same fault reached on a second operation, which the replay reports as its own cluster (fixture resiliencehub-grouping-recommendation-task-refusals, step teardown#10).
AWS: same service and protocol. Smithy: DescribeApp is POST /describe-app, input `appArn` @required (same Arn pattern), output `app` (App) @required; modeled errors AccessDeniedException 403, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400. A describe of an application that does not exist, or was deleted - which is what this teardown step reaches - is that 404 ResourceNotFoundException: the class in `x-amzn-errortype`, the body the exception's modeled members, the message this service's app-not-found sentence whose only variable part is the request's `appArn`. As in Cause 2 the recorded `$.__type` value is recorded behavior only and is not the bare shape name.
Emulator: 404 with the same body-level bare discriminator - replay detail `$.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')`, expected_status 404, actual_status 404.
Why: identical to Cause 2, and it shows the fault is service-wide rather than specific to the grouping-task path; DescribeApp is the operation clients poll after a delete, so it is the likeliest place for a client to read this refusal.
Fix: the SAME component as Cause 2. Fixing the discriminator once should close both clusters, but BOTH steps must be re-replayed because they are reported per operation.
Traces: resiliencehub-grouping-recommendation-task-refusals#teardown#10 (DescribeApp, 404 vs 404, key $.__type, affected_count 1).

Not covering this bundle: every earlier resiliencehub issue on these paths (20261202T223632Z, 20261204T104326Z, 20261207T222451Z, 20261208T185822Z) is RESOLVED, and the replay still reports all three clusters with empty owned_by, so none of them covers these failures. The two OPEN issues naming the service (20261113T163326Z-resiliencehubv2-tagresource-empty-response-omits-the-content-length.md and 20261216T212718Z-resiliencehubv2-gettesttemplate-serves-a-placeholder-test-template-catalog.md) are about the resiliencehubv2 crate, a different service; the open apigatewayv2 __type issue (20261206T193822Z) is a different service's serializer.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true ("/__admin/health answered 200 and the :44585 data listener accepts"), bootstrap_signal false, 9 fixtures replayed, 99 steps total (87 passed, 12 mismatched, 0 errored, 0 blocked, 8 not_implemented), 3 divergence clusters, score_pct 87.9. All three clusters carry stub_path "" and owned_by [].

Cause 1 - fixture resiliencehub-app-version-draft-composition, step task#12, service resiliencehub, operation ResolveAppVersionResources, verdict mismatch, affected_count 2 (resiliencehub-app-version-draft-composition#task#12, resiliencehub-app-version-publish#task#6).
  divergence_key: service=resiliencehub|ResolveAppVersionResources|status=200->200|keys=$.resolutionId
  status: expected 200, got 200 (status agrees); appArn, appVersion and status members all matched.
  detail: $.resolutionId: value_mismatch (expected '<shaped-not-asserted>', got '6d9e5340b2204d10a57fb8e2623f5183')
  Expected: a resolutionId of the form the recording carries (value per-run and NOT asserted, shape asserted). Excluded by replay: the compact 32-character unhyphenated hex token emitted now, and the hyphenated 8-4-4-4-12 UUID emitted before (reported as the same value_mismatch in resolved issue 20261208T185822Z, detail "got 'ea5b03ee-da2e-4681-87fd-c5d17bb16cc2'").
  Actual: `::uuid::Uuid::new_v4().simple().to_string()` - services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/state.rs:1570-1575 (`mint_resolution_id`), width asserted at src/state.rs:133-140 (`RESOLUTION_ID_CHARACTERS: usize = 32`, commented "RECORDED behaviour ... a compact unhyphenated token rather than the hyphenated 8-4-4-4-12 form"), called from `ResourceResolution::started_at` at src/state.rs:486-491, returned by the handler at src/ops/resolve_app_version_resources.rs:196-201.
  Smithy (services/service-com-amazonaws-resiliencehub-awsresiliencehub/smithy-model/com-amazonaws-resiliencehub-awsresiliencehub.json): ResolveAppVersionResources POST /resolve-app-version-resources, success 200; output resolutionId -> String255 @length 1..255 @required, no @pattern.

Cause 2 - fixture resiliencehub-grouping-recommendation-task-refusals, step task#2, service resiliencehub, operation StartResourceGroupingRecommendationTask, verdict mismatch, affected_count 1.
  divergence_key: service=resiliencehub|StartResourceGroupingRecommendationTask|status=404->404|keys=$.__type
  status: expected 404, got 404 (status agrees). $headers.x-amzn-errortype is NOT flagged and $.message is NOT flagged - only the body discriminator diverges.
  detail: $.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')
  Expected: the discriminator form the recorded 404 body carries. Excluded by replay: absence (resolved issue 20261208T185822Z recorded "$.__type: missing (expected '<shaped-not-asserted>', got None)" for this exact step) and the bare shape name (now).
  Actual: body `__type` = "ResourceNotFoundException", written by the shared restJson1 renderer and deliberately left unchanged - src/service/rest_json_error_body.rs:1-36 ("Both carry the same token: the error shape's NAME"), src/service/error_type_locator.rs:13-18, src/service.rs:43-48 and 153-159 (override_protocol returns None on that basis). The shared helpers that would change it are services/common/src/rest_json_error_body.rs (ERROR_TYPE_HEADER/SHAPE_DISCRIMINATOR at lines 73-77, `shape_named` at 83-90, `with_restated_error_shape` / `without_error_shape_in_body` / ServedErrorBody* / QualifiedErrorType* documented at lines 1-63).
  Smithy: StartResourceGroupingRecommendationTask POST /start-resource-grouping-recommendation-task; ResourceNotFoundException shape_id com.amazonaws.resiliencehub#ResourceNotFoundException, errorKind client, httpError 404, members message (String500 1..500), resourceId, resourceType.
  The handler raising it: src/ops/start_resource_grouping_recommendation_task.rs (the app-not-found arm), message built by `crate::state::app_not_found_message` at src/state.rs:1940-1942, format "App not found for appArn {app_arn}" - fixed text plus the request's appArn, and it matched.

Cause 3 - fixture resiliencehub-grouping-recommendation-task-refusals, step teardown#10, service resiliencehub, operation DescribeApp, verdict mismatch, affected_count 1.
  divergence_key: service=resiliencehub|DescribeApp|status=404->404|keys=$.__type
  status: expected 404, got 404 (status agrees).
  detail: $.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')
  Expected/Actual: identical to Cause 2.
  Smithy: DescribeApp POST /describe-app, output app (App) @required, same ResourceNotFoundException 404.

Per-run values that are NOT requirements: the resolutionId literal '6d9e5340b2204d10a57fb8e2623f5183' and the earlier 'ea5b03ee-da2e-4681-87fd-c5d17bb16cc2' (one run's handle each), the appArn inside each refusal message (a request value filling the message template), and the emulator's host/port. The requirements are the resolutionId's FORM, the 404 status, the ResourceNotFoundException class, the not-found message template, and the discriminator form the recorded body carries.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus(). All three clusters appear with stub_path "" and owned_by [] (divergences 1, 2 and 3 of 3).

Cause 1 (ResolveAppVersionResources resolutionId form):
  a. Replay fixture resiliencehub-app-version-draft-composition up to step task#12 (CreateApp -> compose the draft app version -> POST /resolve-app-version-resources with that appArn and appVersion), or by hand: POST /resolve-app-version-resources {"appArn": "<an app this emulator holds>", "appVersion": "draft"} signed for the resiliencehub signing name.
  b. The call answers 200. Compare $.resolutionId against the recorded response's form.
     Expected: a handle of the form the recording carries.
     Actual: a 32-character unhyphenated lowercase hex token (and, before the last fix, a hyphenated v4 UUID) - neither matches.
  c. Fixture resiliencehub-app-version-publish step task#6 reproduces the same cluster.

Cause 2 (StartResourceGroupingRecommendationTask 404 body):
  a. Replay fixture resiliencehub-grouping-recommendation-task-refusals step task#2, or by hand: POST /start-resource-grouping-recommendation-task {"appArn": "arn:aws:resiliencehub:us-east-1:123456789012:app/<an id no application was created under>"}.
  b. Read the status, the x-amzn-errortype header and the JSON body.
     Expected: 404, x-amzn-errortype: ResourceNotFoundException, message "App not found for appArn <appArn>", and the body discriminator in the form the recorded body carries.
     Actual: 404 with the correct header and message, but the body carries "__type": "ResourceNotFoundException" (the bare shape name), which the recording does not hold.

Cause 3 (DescribeApp 404 body):
  a. Replay the same fixture's step teardown#10, or by hand: create an application, DeleteApp it, then POST /describe-app {"appArn": "<that appArn>"}.
     Expected: as in Cause 2 for this operation.
     Actual: the same body-level "__type": "ResourceNotFoundException".

4. Before editing, diff the emulator's body against the RECORDED body for steps task#2 and teardown#10 to read off the exact discriminator form, and against the recorded 200 body for task#12 to read off the exact resolutionId form. Absence and the bare name are both already excluded for the discriminator; the hyphenated UUID and the 32-hex token are both already excluded for the handle - do not ship a third guess.
5. After fixing, re-replay ALL three bindings: resiliencehub-app-version-draft-composition#task#12, resiliencehub-grouping-recommendation-task-refusals#task#2 and resiliencehub-grouping-recommendation-task-refusals#teardown#10 (plus resiliencehub-app-version-publish#task#6, the second member of Cause 1's cluster).
