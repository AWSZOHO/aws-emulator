Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.websocket-unmatched-model-key-without-default-model-rejected apigatewayv2.default-stage-name-as-path-prefix-not-found apigatewayv2.deep-apigatewayv2-3-stagesem-manual-stage-serves-deployment-snapshot
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.websocket-unmatched-model-key-without-default-model-rejected|run#16|AssertionError|assert refused.get("message") == "Invalid request body", (
Issue-Key: apigatewayv2.default-stage-name-as-path-prefix-not-found|run#17|AssertionError|assert prefixed == (404, _NOT_FOUND), (
Issue-Key: apigatewayv2.deep-apigatewayv2-3-stagesem-manual-stage-serves-deployment-snapshot|_http#43|Timeout|except urllib.error.HTTPError as exc:
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 5c8463bb73772a0aec29148ce0bf3934685d04d6

## Resolution

Causes 1 and 2 are FIXED and their replay keys pass:

- Cause 1 — a WEBSOCKET route's `RequestModels` are now selected and applied before the
  route's integration is performed, and a frame whose selected key names no model of the route
  (and which the route has no `$default` entry for) is answered the gateway's own
  `{"message": "Invalid request body"}` frame with the integration not invoked.
- Cause 2 — the reserved name of the stage that serves an api's root is no longer read as a
  stage segment of an invoke path, so a request whose first segment is that name is matched
  against the deployment's route keys like any other path and is `404` `{"message":"Not Found"}`
  when none of them matches.

Cause 3 is NOT resolved by this change and is re-filed on its own, with the diagnosis, as
`issues/things-that-do-not-work/20261217T015435Z-apigatewayv2-manual-stage-snapshot-check-reaches-no-verdict.md`,
so it stays tracked rather than being recorded as working.

# apigatewayv2 data plane: 3 net-new causes — WebSocket request-model validation never runs, a path under the $default stage answers 403 instead of 404, and a non-autoDeploy stage's deployment snapshot reaches no verdict

> _Note: this issue was identified against the code base at commit `5c8463bb73772a0aec29148ce0bf3934685d04d6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Three distinct root causes on the execute-api data plane.

Cause 1 of 3: a WEBSOCKET route's RequestModels are never enforced on an incoming frame.
  AWS: when a route carries a ModelSelectionExpression and RequestModels, the gateway selects a model by the expression's value and validates the frame body against it before the integration runs. A frame whose selected key names no model and for which the route has no '$default' model, and a frame that fails the selected model's JSON schema, are both answered with the gateway frame {"message": "Invalid request body"} — fixed text — and the integration is not invoked; after the refusal the socket stays open and a conforming frame is served normally. Adding a '$default' entry to RequestModels makes the previously unmatched key validate against it. Recorded behavior only (the Smithy model types RequestModels/ModelSelectionExpression but states no runtime rule).
  Emulator: the unmatched-key frame is passed straight to the MOCK integration, which answers the integration response body ({'served': '<routeKey>'}); no validation frame is ever produced.
  Why: a client relying on gateway-side body validation sees invalid payloads reach its backend, and never receives the {"message": "Invalid request body"} frame it handles.
  Fix: the WEBSOCKET data-plane frame dispatch in the apigatewayv2 service crate — model selection and schema validation must run between route selection and integration invocation.
  Traces: apigatewayv2.websocket-unmatched-model-key-without-default-model-rejected.

Cause 2 of 3: a request whose first path segment is the stage name '$default' is answered 403 Forbidden instead of 404 Not Found.
  AWS: the '$default' stage has no path prefix — its routes are served at the root of the invoke URL, so 'GET /$default/probe' is just an unrouted path and is answered HTTP 404 with the body {"message":"Not Found"}. A 403 {"message":"Forbidden"} is the answer for a request that matched no API/stage at all. Recorded behavior only.
  Emulator: GET /$default/probe answers (403, {'message': 'Forbidden'}).
  Why: a client cannot distinguish "your route does not exist" from "this endpoint is not yours", and retry/alarm logic keyed on 403 misfires. Related open issue 20261110T170829Z-apigatewayv2-9-net-new-causes-aws-iam-routes names a 403-instead-of-404 on a missing-stage path; this check's replay key is not carried by it.
  Fix: the execute-api front door's route/stage resolution in the apigatewayv2 service crate — an API and stage that resolve but match no route must render the 404 Not Found body.
  Traces: apigatewayv2.default-stage-name-as-path-prefix-not-found.

Cause 3 of 3: the manual-stage deployment-snapshot scenario reaches no verdict at all.
  AWS: a stage created with an explicit DeploymentId and AutoDeploy unset keeps serving that deployment's snapshot after UpdateIntegration, while an AutoDeploy '$default' twin starts serving the new backend and gets a new DeploymentId; a later CreateDeployment(StageName=<manual stage>) moves the manual stage to the new snapshot. Recorded behavior only.
  Emulator: the check is consumed by the whole 60 s budget without producing a verdict — it never gets past waiting for the two stages to serve, so neither the snapshot hold nor the release can be graded. Hypothesis: the stages never serve the invoke URL the check polls, as in the surrounding data-plane issues.
  Why: deployment-snapshot semantics (the central guarantee of a non-autoDeploy stage) are unobservable, so a client cannot tell whether a pinned stage is frozen. Related open issues 20261101T041930Z-apigatewayv2-3-net-new-root-causes-the-http and 20261202T105452Z-apigatewayv2-2-net-new-causes-the-disableexecuteapiendpoint-404 describe the same behavior but do not carry this check's replay key.
  Fix: the execute-api data plane and the stage/deployment state in the apigatewayv2 service crate — a stage must serve the integration snapshot its DeploymentId names.
  Traces: apigatewayv2.deep-apigatewayv2-3-stagesem-manual-stage-serves-deployment-snapshot.

## Evidence
Cause 1: on a WEBSOCKET API with CreateRoute(ModelSelectionExpression='$request.body.kind', RequestModels={'note': 'NoteBody'}), the frame {"action":"post","kind":"memo","text":...} must be answered {"message": "Invalid request body"}; the emulator answered {'served': 'post'} (AssertionError: a 'memo' body with no matching model and no $default model got {'served': 'post'}). The same check also requires a frame failing the '$default' model, once added, to be refused the same way.
Cause 2: AssertionError: GET /$default/probe answered (403, {'message': 'Forbidden'}), expected (404, {'message': 'Not Found'}): the $default stage name is not a path segment.
Cause 3: Error: Check timed out after 60.0s — no assertion was reached; the check's first step waits for the '$default' (AutoDeploy) and 'pinned' (DeploymentId-bound) stages to serve GET /snap continuously.

## Steps to Reproduce
1. CreateApi(ProtocolType='WEBSOCKET', RouteSelectionExpression='$request.body.action'); CreateModel(Name='NoteBody', Schema=<requires 'text' string>); CreateIntegration(MOCK) + CreateIntegrationResponse; CreateRoute(RouteKey='post', ModelSelectionExpression='$request.body.kind', RequestModels={'note':'NoteBody'}); CreateRouteResponse; CreateStage + deploy. Send {"action":"post","kind":"memo",...} on the socket -> AWS answers {"message":"Invalid request body"}.
2. Create an HTTP API with a '$default' AutoDeploy stage and a route; GET <invoke-url>/$default/probe -> AWS answers 404 {"message":"Not Found"}.
3. Create an HTTP API with an AWS_PROXY route, a '$default' AutoDeploy stage and a second stage created with an explicit DeploymentId; UpdateIntegration to a second backend and poll both stages.
