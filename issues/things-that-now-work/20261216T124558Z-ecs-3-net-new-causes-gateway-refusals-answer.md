Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-gateway-not-found-error-paths
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-gateway-not-found-error-paths ecs-list-gateway-cluster-associations-status-item-ceiling ecs-service-awsvpc-subnet-count-limit
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|UpdateGateway|4xx->4xx|$.__type
Issue-Key: ecs|UpdateGateway|4xx->4xx|$.message
Issue-Key: ecs|ListGatewayClusterAssociations|2xx->4xx|$.gatewayClusterAssociations
Issue-Key: ecs|ListGatewayClusterAssociations|2xx->4xx|status
Issue-Key: ecs|CreateService|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: f11c9953761d1ac12cd2e75090480ac4c1fde1b3

# ecs: 3 net-new causes — gateway refusals answer the wrong error class and a valid gateway-association list is refused

> _Note: this issue was identified against the code base at commit `f11c9953761d1ac12cd2e75090480ac4c1fde1b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateGateway

## Resolution
Cause 1 FIXED, cause 2 FIXED, cause 3 DECLINED.

Cause 1 — the gateway-lookup refusal of `src/ops/update_gateway.rs` no longer answers a
not-found class for every unresolved reference. A reference this account NEVER held is answered
with the ONE refusal the gateway surface publishes for a reference it will not act on
(`state::GatewayWireRefusal::reference_denied`): the modelled `AccessDeniedException` at the
status this surface answers one of its own with, carrying the entirely fixed sentence that
conflates "you may not" with "there is none" and so echoes nothing of the request — the same
answer the read of a gateway and the delete of a never-held reference already give. A gateway
the account HELD and has deleted keeps the class its own documentation states for that
condition ("After you delete a gateway, subsequent requests for it return a
GatewayNotFoundException"), as the delete does. (Landed on mainline from a duplicate report of
this cause while this fix was in review; this branch takes that implementation and its suite in
the merge.)

Cause 2 — `src/ops/list_gateway_cluster_associations.rs` no longer holds its `status` filter to
the member's own enum: the filter is matched against the status each STORED association is in, so
a value no association is in selects none of them and the listing answers HTTP 200 with
`gatewayClusterAssociations` present and empty. The two sibling listings (`ListGateways`,
`ListGatewayRoutes`) are recorded REFUSING a value outside their own enum and keep doing so.

Cause 3 is DECLINED: the rule the issue asks for is the rule the code already applies, and the one
token that differs is a state-derived subnet id from one recorded run.
`state/vpc_resolution.rs::unresolved_subnet_refusal` walks the requested ids IN REQUEST ORDER
against the Amazon EC2 store and hands the FIRST id that resolves to no subnet of the signed
Region to `subnet_lookup_message`; `subnets[0]` is never read for the quoted part, and
`tests/all/awsvpc_subnet_lookup_names_the_unheld_subnet.rs` pins that over subnets Amazon EC2
itself minted, including the recorded step's own shape (the ninth of sixteen, behind eight held
subnets). The replayed step still diverges because of the ACCOUNT STATE the fixture establishes:
it calls Amazon ECS only (`Issue-Trace-Services` names that one service), so none of the sixteen
ids it lists was ever created, every one of them resolves to nothing, and the first unresolvable
id IS the first id of the list. Quoting the ninth out of an account that holds none of them could
only be done by indexing that one recording's list. Every byte of fixed text, the HTTP status and
the error code already match.

## Description
Three independent ECS defects, each with its own fixture and step. ALL THREE must be closed before submitting.

Cause 1 of 3: UpdateGateway on a gateway that does not exist answers the wrong error class and message.
  AWS: Smithy (com.amazonaws.ecs, AmazonEC2ContainerServiceV20141113) binds UpdateGateway to AccessDeniedException, ClientException, GatewayNotFoundException, InvalidParameterException, ServerException, UnsupportedFeatureException. For a gateway the caller cannot see, AWS deliberately does not disclose existence: the recorded response is HTTP 400 with __type 'AccessDeniedException' and the fixed message 'You are not authorized to perform this operation on the specified gateway, or it does not exist.' That message is entirely fixed text — it interpolates no request value, precisely so the gateway name is not echoed back.
  Emulator: answers HTTP 400 with __type 'GatewayNotFoundException' and message 'Gateway not found: <gateway name from the request>' — a not-found classification plus an echo of the requested gateway identifier.
  Why: a client distinguishing authorization failure from a malformed/unknown-resource failure branches on __type; it sees GatewayNotFoundException where AWS sends AccessDeniedException, so retry/permission-escalation logic never fires. The emulator also leaks the existence verdict AWS withholds.
  Fix: UpdateGateway's handler — the gateway-lookup refusal path must raise the AccessDeniedException with the fixed sentence above rather than deriving a not-found error from the lookup miss.
  Traces: ecs-gateway-not-found-error-paths#task#4 (UpdateGateway).
  Note: the open issue 20261210T053416Z-ecs-list-and-parameter-refusals-answer-the-wrong.md covers the same wrong-error-class family for ListGatewayRoutes and other list/parameter refusals, but does NOT carry this step's replay key; UpdateGateway's refusal is uncovered.

Cause 2 of 3: ListGatewayClusterAssociations refuses a request whose status filter is at the modeled item ceiling instead of answering an empty page.
  AWS: Smithy ListGatewayClusterAssociations input member 'status' targets GatewayClusterAssociationStatusList with @length max 3 and @uniqueItems; the operation is @readonly and @paginated (items: gatewayClusterAssociations). A status list at that ceiling is a valid request; AWS answers HTTP 200 with gatewayClusterAssociations present and empty when nothing matches.
  Emulator: answers HTTP 400, and the response therefore carries no gatewayClusterAssociations member at all.
  Why: a client enumerating associations by status receives a client-error refusal for a request inside the modeled bound, so a legitimate filtered listing is unreachable and the caller treats a valid filter combination as a programming error.
  Fix: ListGatewayClusterAssociations' input validation — the status-list bound must admit a list up to the modeled maximum, and the handler must serialize an empty gatewayClusterAssociations list for a non-matching filter.
  Traces: ecs-list-gateway-cluster-associations-status-item-ceiling#task#4 and #task#5 (ListGatewayClusterAssociations).

Cause 3 of 3: CreateService's subnet-lookup refusal names the wrong subnet id.
  AWS: recorded behavior only (the model's CreateService errors include InvalidParameterException at HTTP 400, but the message text is not modeled). AWS answers HTTP 400 whose message is the fixed template "Error retrieving subnet information for [<all subnet ids from the request's awsvpcConfiguration, in request order>]: The subnet ID '<the subnet id that does not exist>' does not exist (ErrorCode: InvalidSubnetID.NotFound)". Fixed text: 'Error retrieving subnet information for [', ']: The subnet ID ', " does not exist (ErrorCode: InvalidSubnetID.NotFound)". Variable parts: the bracketed list, taken verbatim from the request, and the quoted id, which must be the subnet actually absent from state — in the recording the ninth of the sixteen requested subnets, not the first.
  Emulator: emits the same template but quotes the FIRST subnet of the request list as the nonexistent one, regardless of which subnet is actually missing from state.
  Why: a client (or an operator reading the error) is told the wrong subnet is missing and fixes a subnet that exists while the real gap persists; the refusal is unactionable.
  Fix: CreateService's awsvpcConfiguration subnet validation — resolve every requested subnet against state and quote the first id that resolved to nothing, instead of the first id in the request.
  Traces: ecs-service-awsvpc-subnet-count-limit#task#4 (CreateService).

## Evidence
Replay of trace set simparity-wire-aws-v1 (1920 steps, 1854 passed, score 96.6%).

Cause 1 — fixture ecs-gateway-not-found-error-paths step task#4, UpdateGateway, expected 400 / actual 400:
  $.__type: expected 'AccessDeniedException', got 'GatewayNotFoundException'
  $.message: expected 'You are not authorized to perform this operation on the specified gateway, or it does not exist.', got 'Gateway not found: sim2real-probe-ecs-gw-missing-0c0782db' (the generated gateway name is this run's value filling the emulator's template, not a requirement)

Cause 2 — fixture ecs-list-gateway-cluster-associations-status-item-ceiling steps task#4 and task#5, ListGatewayClusterAssociations:
  status: expected 200, got 400
  $.gatewayClusterAssociations: missing (expected [], got None)

Cause 3 — fixture ecs-service-awsvpc-subnet-count-limit step task#4, CreateService, expected 400 / actual 400:
  $.message: expected "Error retrieving subnet information for [subnet-...001 ... subnet-...010]: The subnet ID 'subnet-00000000000000009' does not exist (ErrorCode: InvalidSubnetID.NotFound)", got the identical bracketed list but "The subnet ID 'subnet-00000000000000001' does not exist" — i.e. the first requested subnet instead of the missing one.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay fixture ecs-gateway-not-found-error-paths, step task#4 — call UpdateGateway naming a gateway that does not exist and compare __type and message against the recorded AccessDeniedException response.
3. Cause 2: replay fixture ecs-list-gateway-cluster-associations-status-item-ceiling, steps task#4 and task#5 — call ListGatewayClusterAssociations with a status filter list at the modeled 3-item ceiling and observe HTTP 400 where the recording is HTTP 200 with an empty gatewayClusterAssociations list.
4. Cause 3: replay fixture ecs-service-awsvpc-subnet-count-limit, step task#4 — call CreateService with an awsvpcConfiguration whose subnet list contains one id absent from state at a position other than the first, and observe that the refusal quotes the first requested subnet instead.
