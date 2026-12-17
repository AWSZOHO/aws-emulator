Issue-Source: trace-sweep-divergence
Issue-Trace: network-security-manager-entity-coverage-listing
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: network-security-manager-entity-coverage-listing network-security-manager-protected-resource-coverage-listing network-security-manager-deployment-listing-paging-bounds
Issue-Shape-Id: com.amazonaws.networksecuritymanager#PiccoloCustomerAPIService
Issue-Key: network-security-manager|CreateRule|2xx->2xx|$.ruleArn
Issue-Key: network-security-manager|CreatePolicy|2xx->2xx|$.policyArn
Issue-Key: network-security-manager|ListEntityCoverages|4xx->4xx|$.message
Issue-Key: network-security-manager|ListEntityCoverages|4xx->2xx|$.message
Issue-Key: network-security-manager|ListEntityCoverages|4xx->2xx|$.reason
Issue-Key: network-security-manager|ListEntityCoverages|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: network-security-manager|ListEntityCoverages|4xx->2xx|status
Issue-Key: network-security-manager|GetPolicy|4xx->4xx|$.message
Issue-Key: network-security-manager|ListProtectedResourceCoverages|4xx->2xx|$.message
Issue-Key: network-security-manager|ListProtectedResourceCoverages|4xx->2xx|$.reason
Issue-Key: network-security-manager|ListProtectedResourceCoverages|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: network-security-manager|ListProtectedResourceCoverages|4xx->2xx|status
Issue-Key: network-security-manager|ListDeployments|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.networksecuritymanager#PiccoloCustomerAPIService
Issue-Trace-Services: com.amazonaws.networksecuritymanager#PiccoloCustomerAPIService
Issue-Commit: a694ed45f026036d1b25bd4edf77f40f39657592

# network-security-manager entity ARN form, coverage refusals and paging-token wording diverge: 7 causes

> _Note: this issue was identified against the code base at commit `a694ed45f026036d1b25bd4edf77f40f39657592`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRule

## Description
Seven net-new causes found replaying the wire corpus simparity-wire-aws-v1 (trace set simparity-wire-aws-v1) against the emulator built from this checkout. 83 steps replayed, 60 passed, 23 mismatched, 7 divergence clusters — all seven are in service network-security-manager (crate services/service-com-amazonaws-networksecuritymanager-piccolocustomerapiservice) and all seven are reported with an empty stub_path and an empty owned_by, so none is covered by an already-filed issue. Every cause below must be closed before this issue is submitted; each names its own fixture and step.

Cause 1 of 7: the ARN this service mints for a rule delimits the resource type from the entity id with '/' where AWS delimits it with ':'.
AWS: Smithy com.amazonaws.networksecuritymanager#CreateRule — POST /rules, success @http code 201; output member ruleArn targets RuleArn (@length 20..1010, @pattern ^arn(:[a-z0-9]+([.-][a-z0-9]+)*){2}(:([a-z0-9]+([.-][a-z0-9]+)*)?){2}:(.+)$, @arnReference AWS::NetworkSecurityManager::Rule); awsService.arnNamespace = network-security-manager. The model's own @examples fix the RESOURCE FIELD form for every entity of this service: CreateDeployment's example output carries deploymentArn "arn:aws:network-security-manager:us-east-1:123456789012:deployment:def456" with associatedPolicyList [{policyArn "arn:aws:network-security-manager:us-east-1:123456789012:policy:xyz789"}] and associatedScopeList [{scopeArn "...:scope:abc123"}], and AssociatedPolicy.policyArn is documented "The ARN of the associated policy, including its version qualifier when a specific published version is pinned (for example, ...:policy:abc123:3)". So an entity ARN is arn:aws:network-security-manager:<region>:<account>:<entity-type>:<entityId>, with the lowercase singular entity type and the id joined by a COLON (and a further :<version> when a published version is pinned) — never '<entity-type>/<entityId>'.
Emulator: CreateRule answers 201 with the right member set, but ruleArn is minted with a slash resource field — the replayed step returned 'arn:aws:network-security-manager:us-west-2:000000000000:rule/c35e8865c01b2a61232b58555d35324a1' and the fixture's shape assertion on $.ruleArn rejects it (detail: "$.ruleArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:network-security-manager:us-west-2:000000000000:rule/c35e8865c01b2a61232b58555d35324a1')"). The partition, service, region and the canonical emulator account segment are not at issue and the hex id itself is a per-run value; the delimiter between 'rule' and the id is the defect.
Why: the ARN is this service's identifier — every ruleIdentifier/policyIdentifier input, every AssociatedTemplateOrRule entry, IAM policy resource matching and CloudFormation/tagging round-trips are written against the colon form. A client that parses the ARN (splitting the resource field on ':' to recover the entity type and id, or appending ':<version>' to pin a published version) gets a type of 'rule/c35e...' and no id, and an ARN pasted into an IAM or tag-policy resource pattern written for AWS never matches.
Fix: the rule create handler's ARN construction (the resource argument it hands the shared ARN builder), and the same construction in every other entity's create/snapshot handler, must join the entity type and the minted id with ':'; the identifier-parsing helpers in state.rs must keep accepting what the service mints.
Traces: fixture network-security-manager-entity-coverage-listing step setup#1 (CreateRule). Code: services/service-com-amazonaws-networksecuritymanager-piccolocustomerapiservice/src/ops/create_rule.rs lines 259-265 (`::engine::emulator_arn(crate::state::ARN_NAMESPACE, &region, &format!("rule/{rule_id}"))`).

Cause 2 of 7: the same slash resource field in the policy ARN.
AWS: Smithy CreatePolicy — POST /policies, @http code 201; output policyArn targets PolicyArn (@length 20..1010, same @pattern, @arnReference AWS::NetworkSecurityManager::Policy). Same modeled example evidence as Cause 1: a policy ARN is '...:policy:<policyId>' (see the CreateDeployment/CreateDeploymentSnapshot examples and the AssociatedPolicy.policyArn documentation '...:policy:abc123:3').
Emulator: CreatePolicy answers 201 with policyArn 'arn:aws:network-security-manager:us-west-2:000000000000:policy/77e92649497276e4886e52f82d24fd1f1' and the fixture's shape assertion on $.policyArn rejects it (detail: "$.policyArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:network-security-manager:us-west-2:000000000000:policy/77e92649497276e4886e52f82d24fd1f1')").
Why: as Cause 1, and policies are the entity the coverage listings and deployments are addressed by, so the malformed resource field propagates into every associatedPolicyList and coverage row a client reads back.
Fix: the policy create handler's ARN construction, alongside Cause 1's.
Traces: fixture network-security-manager-entity-coverage-listing step task#2 (CreatePolicy). Code: src/ops/create_policy.rs ARN construction (the `format!("policy/{policy_id}")` resource argument), mirroring create_rule.rs:259-265.

Cause 3 of 7: ListEntityCoverages refuses an entityArn it does not support with an emulator-authored sentence instead of AWS's wording.
AWS: Smithy ListEntityCoverages — GET /resource-coverage/entities; entityArn is @httpQuery @required (Arn, @length 20..1010), documented "The Amazon Resource Name (ARN) of the Network Security Manager entity to list covered resources for. The ARN must not include a :DRAFT qualifier." Modeled errors include ValidationException (@error client, @httpError 400, members message @required / reason (ValidationExceptionReason: ACCOUNT_NOT_ONBOARDED | FIELD_VALIDATION_FAILED | OTHER) / fieldList). The model does not fix the sentence, so the wording is recorded behavior only: for an entityArn this API will not serve, AWS answers HTTP 400 ValidationException with reason FIELD_VALIDATION_FAILED and message "This API does not currently support the provided entityArn" — the message is entirely FIXED text naming the input member; no part of it is taken from the request or from state.
Emulator: status 400, error shape, reason FIELD_VALIDATION_FAILED and x-amzn-errortype all match; only $.message diverges — it states 'entityArn must not include a :DRAFT qualifier.' (detail: "$.message: value_mismatch (expected 'This API does not currently support the provided entityArn', got 'entityArn must not include a :DRAFT qualifier.')").
Why: the message is part of the contract. A client, test, runbook or log-based alert that matches or displays the refusal text sees a sentence AWS never sends; because the status and error code are right, nothing surfaces the divergence until the text is read.
Fix: the ListEntityCoverages handler's entityArn refusal branch (and the shared draft-qualifier helper it delegates to) must state AWS's single fixed sentence for an unsupported entityArn.
Traces: fixture network-security-manager-entity-coverage-listing step task#7 (ListEntityCoverages). Code: src/ops/list_entity_coverages.rs lines 168-184 (`crate::state::draft_qualifier_violation(ENTITY_ARN_MEMBER, &input.entity_arn)` and the ValidationException built from it).

Cause 4 of 7: ListEntityCoverages ACCEPTS an entityArn AWS refuses, answering 200 with an empty coverage list.
AWS: as Cause 3 — for an entityArn this API does not support, ListEntityCoverages answers HTTP 400 ValidationException, reason FIELD_VALIDATION_FAILED, message "This API does not currently support the provided entityArn" (fixed text), with the x-amzn-errortype header restJson1 resolves the error shape from. Recorded behavior only for the exact sentence; the 400/ValidationException/FIELD_VALIDATION_FAILED verdict is the modeled error class.
Emulator: HTTP 200 with a well-formed but empty resourceCoverages list — no refusal at all (detail: "status: expected 400, got 200; $.message: missing; $.reason: missing; $headers.x-amzn-errortype: missing"). The handler only screens the :DRAFT qualifier and then filters stored coverage rows by exact entity-ARN equality, so any other entityArn it will not serve simply matches nothing and reports success.
Why: a refusal is reported as a successful empty listing. A caller that asks for coverage of an entity this API does not serve is told, with a 200, that the entity covers nothing — indistinguishable from a real empty result — instead of being told its request is invalid. Retry/validation logic that keys off the 400 never fires, and a paginating caller stops at the first page.
Fix: the ListEntityCoverages handler's input validation — the entityArn admissibility check must refuse every entityArn the API does not serve (not only the :DRAFT qualifier) with the modeled ValidationException, before the coverage filter runs.
Traces: fixture network-security-manager-entity-coverage-listing step task#8 (ListEntityCoverages). Code: src/ops/list_entity_coverages.rs lines 168-184 (the only entityArn screen) and lines 220-234 (the equality filter that silently matches nothing).

Cause 5 of 7: ListProtectedResourceCoverages ACCEPTS an unsupported entityType, answering 200 with an empty list.
AWS: Smithy ListProtectedResourceCoverages — GET /resource-coverage/protected-resources; entityType is @httpQuery, target ServiceResourceType (enum: Rule | Template | Policy | Deployment | Scope), documented "Filters the results by the type of the entity that covers the resource. The only supported value is Policy." Modeled errors include ValidationException 400. Recorded behavior: an entityType other than Policy is REFUSED with HTTP 400 ValidationException, reason FIELD_VALIDATION_FAILED and message "The provided entityType is not currently supported. Supported types: Policy." — the sentence's fixed text is "The provided entityType is not currently supported. Supported types: " followed by the admissible value list (here the single value Policy) and a terminating period; the variable part is the supported-value list, which this operation documents as exactly Policy.
Emulator: HTTP 200 with an empty resourceCoverages list (detail: "status: expected 400, got 200; $.message: missing (expected 'The provided entityType is not currently supported. Supported types: Policy.'); $.reason: missing (expected 'FIELD_VALIDATION_FAILED'); $headers.x-amzn-errortype: missing"). The handler treats a non-Policy entityType as a filter that matches no row rather than as an invalid value.
Why: an invalid filter value is reported as a successful empty result, so a caller that mistypes or passes a modeled-but-unsupported enum value (Rule, Template, Deployment, Scope — all admitted by the enum at the boundary) concludes the protected resource is covered by nothing instead of learning its filter is unsupported.
Fix: the ListProtectedResourceCoverages handler's input validation — refuse any entityType other than Policy with the modeled ValidationException (reason FIELD_VALIDATION_FAILED, fieldList naming entityType) before filtering, instead of folding it into the row predicate.
Traces: fixture network-security-manager-protected-resource-coverage-listing step task#6 (ListProtectedResourceCoverages). Code: src/ops/list_protected_resource_coverages.rs lines 213-221 (`.filter(|_| input.entity_type.as_deref().is_none_or(|wanted| wanted == crate::state::RESOURCE_TYPE_POLICY))`).

Cause 6 of 7: GetPolicy's 404 quotes the identifier's whole resource field instead of the policy id.
AWS: Smithy GetPolicy — GET /policies/{policyIdentifier}, @http code 200; policyIdentifier @httpLabel @required (PolicyIdentifier, @length 1..1010) documented "The identifier of the policy. This is the policy's Amazon Resource Name (ARN)"; ResourceNotFoundException is @error client @httpError 404 with @required message plus optional resourceId/resourceType. The model does not fix the sentence, so the wording is recorded behavior only: for a policyIdentifier that names no policy AWS answers 404 ResourceNotFoundException with message "Policy not found: <policyId>". Message anatomy: the FIXED text is "Policy not found: "; the single VARIABLE part is the POLICY ID the identifier names — the entity id segment of the ARN, not the resource field and not the whole ARN. (Note how this reconciles with resolved issue 20261126T233957Z-cloudformation-network-security-manager-getpolicy-s-not-found.md, which read the expectation as the ARN's last colon-segment: on AWS's colon-delimited ARN form established in Causes 1-2 ('...:policy:<policyId>') that last colon-segment IS the bare policy id, so both recordings agree; the emulator only appears to need the 'policy/' prefix because it mints the slash form. A resolved issue does not cover this step in any case.)
Emulator: status 404, error shape and error code match; the message is 'Policy not found: policy/77e92649497276e4886e52f82d24fd1f1' where the recording states 'Policy not found: 77e92649497276e4886e52f82d24fd1f1' (detail: "$.message: value_mismatch"). The hex id is this run's fill of the variable part; the defect is the retained 'policy/' resource-type segment, which the shared helper deliberately keeps for the Policy entity alone.
Why: the refusal text is read by clients, tests, operator runbooks and log-based alerts, and the id it quotes is what joins the message back to the resource that was asked for. A caller that compares the message against AWS's wording, or that extracts the id from it, is wrong for every policy read miss while the status and error code look correct.
Fix: the GetPolicy miss branch and the shared not-found message helper — the Policy entity's sentence must quote the entity id the identifier names (the same reading every other entity uses) rather than the identifier's resource field; the other entities' recorded wordings must not regress.
Traces: fixture network-security-manager-entity-coverage-listing step task#10 (GetPolicy). Code: src/ops/get_policy.rs lines 191-202 (the `store.policy_facts(...)` miss calls `crate::state::resource_not_found(RESOURCE_TYPE_POLICY, &input.policy_identifier)`); src/state.rs lines 87-94 (`resource_not_found`) and lines 109-117 (`not_found_message`, whose RESOURCE_TYPE_POLICY arm formats `entity_resource_in(identifier)` instead of `entity_id_in(identifier)`).

Cause 7 of 7: an unissued pagination token is refused with an emulator-authored sentence instead of AWS's wording.
AWS: Smithy ListDeployments — GET /deployments, @paginated {inputToken nextToken, outputToken nextToken, pageSize maxResults, items deployments}; nextToken is @httpQuery (NextToken, @length 1..4096, @pattern ^[0-9A-Za-z:/+=_-]+$); modeled errors include ValidationException 400. The model fixes only the token's character set, so the wording is recorded behavior only: a nextToken the service did not issue is refused with HTTP 400 ValidationException, reason FIELD_VALIDATION_FAILED and message "Invalid pagination token provided" — entirely FIXED text, interpolating nothing from the request (the token itself is not echoed).
Emulator: status 400, error shape, reason and errortype header all match; only $.message diverges — 'nextToken is not a token this service issued; restart the listing without it' (detail: "$.message: value_mismatch (expected 'Invalid pagination token provided', got 'nextToken is not a token this service issued; restart the listing without it')"). The same literal sentence is written into every listing handler in this crate, so the divergence is service-wide wherever an unissued token is exercised, not specific to ListDeployments.
Why: paginating clients and their tests match on the pagination-failure text to decide whether to restart a listing from the first page; the emulator's sentence is one AWS never sends, so that handling never triggers while the status and code look right.
Fix: the shared nextToken refusal in the listing handlers — one home for the pagination-token ValidationException stating AWS's fixed sentence, used by ListDeployments and by every other listing that decodes a nextToken.
Traces: fixture network-security-manager-deployment-listing-paging-bounds step task#7 (ListDeployments). Code: src/ops/list_deployments.rs lines 163-185 (the `crate::state::decode_next_token` miss branch and its message literal); the identical literal at src/ops/list_entity_coverages.rs lines 186-210 and src/ops/list_protected_resource_coverages.rs lines 170-198.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (branch issues/finder-wi-91e4a1a1cf254071b1ac8ae50abc091d-1797484218467). Summary line: emulator_up true (/__admin/health answered 200 and the data listener accepts), fixtures_replayed 11, steps_total 83, steps_passed 60, steps_mismatched 23, steps_errored 0, steps_blocked 0, divergence_count 7, score_pct 72.3, bootstrap_signal false. All 7 clusters are service network-security-manager, verdict mismatch, stub_path empty, owned_by empty.

Cause 1 — fixture network-security-manager-entity-coverage-listing, step setup#1, CreateRule, expected 201 / actual 201:
  $.ruleArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:network-security-manager:us-west-2:000000000000:rule/c35e8865c01b2a61232b58555d35324a1')
  Expected (AWS, from the model's own examples): resource field '<entity-type>:<entityId>' — e.g. 'arn:aws:network-security-manager:us-east-1:123456789012:deployment:def456', '...:policy:xyz789', '...:scope:abc123', and AssociatedPolicy.policyArn documented '...:policy:abc123:3'.
  Actual (emulator): resource field 'rule/<ruleId>'.

Cause 2 — fixture network-security-manager-entity-coverage-listing, step task#2, CreatePolicy, expected 201 / actual 201:
  $.policyArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:network-security-manager:us-west-2:000000000000:policy/77e92649497276e4886e52f82d24fd1f1')

Cause 3 — fixture network-security-manager-entity-coverage-listing, step task#7, ListEntityCoverages, expected 400 / actual 400:
  $.message: value_mismatch (expected 'This API does not currently support the provided entityArn', got 'entityArn must not include a :DRAFT qualifier.')
  reason FIELD_VALIDATION_FAILED and x-amzn-errortype matched.

Cause 4 — fixture network-security-manager-entity-coverage-listing, step task#8, ListEntityCoverages, expected 400 / actual 200:
  status: expected 400, got 200
  $.message: missing (expected 'This API does not currently support the provided entityArn', got None)
  $.reason: missing (expected 'FIELD_VALIDATION_FAILED', got None)
  $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)

Cause 5 — fixture network-security-manager-protected-resource-coverage-listing, step task#6, ListProtectedResourceCoverages, expected 400 / actual 200:
  status: expected 400, got 200
  $.message: missing (expected 'The provided entityType is not currently supported. Supported types: Policy.', got None)
  $.reason: missing (expected 'FIELD_VALIDATION_FAILED', got None)
  $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)
  Model: ListProtectedResourceCoveragesInput.entityType -> ServiceResourceType (Rule|Template|Policy|Deployment|Scope), documented "The only supported value is Policy."

Cause 6 — fixture network-security-manager-entity-coverage-listing, step task#10, GetPolicy, expected 404 / actual 404:
  $.message: value_mismatch (expected 'Policy not found: 77e92649497276e4886e52f82d24fd1f1', got 'Policy not found: policy/77e92649497276e4886e52f82d24fd1f1')
  Fixed text: "Policy not found: "; variable part: the policy id the identifier names. The hex id is this run's fill.

Cause 7 — fixture network-security-manager-deployment-listing-paging-bounds, step task#7, ListDeployments, expected 400 / actual 400:
  $.message: value_mismatch (expected 'Invalid pagination token provided', got 'nextToken is not a token this service issued; restart the listing without it')
  reason FIELD_VALIDATION_FAILED and x-amzn-errortype matched.

Model evidence (services/service-com-amazonaws-networksecuritymanager-piccolocustomerapiservice/smithy-model/com-amazonaws-networksecuritymanager-piccolocustomerapiservice.json): sdkId "Network Security Manager", protocol restJson1, awsService.arnNamespace/endpointPrefix "network-security-manager"; RuleArn/PolicyArn @length(20,1010) @pattern ^arn(:[a-z0-9]+([.-][a-z0-9]+)*){2}(:([a-z0-9]+([.-][a-z0-9]+)*)?){2}:(.+)$ with @arnReference AWS::NetworkSecurityManager::{Rule,Policy}; RuleId/PolicyId @pattern ^[a-z0-9]{1,64}$; ValidationException {message @required, reason: ValidationExceptionReason(ACCOUNT_NOT_ONBOARDED|FIELD_VALIDATION_FAILED|OTHER), fieldList} @httpError 400; ResourceNotFoundException {message @required, resourceId, resourceType} @httpError 404; ListEntityCoveragesInput.entityArn documented "The ARN must not include a :DRAFT qualifier"; ListProtectedResourceCoveragesInput.entityType documented "The only supported value is Policy"; ListDeployments @paginated with NextToken @pattern ^[0-9A-Za-z:/+=_-]+$.

Code evidence: src/ops/create_rule.rs:259-265 (`emulator_arn(ARN_NAMESPACE, &region, &format!("rule/{rule_id}"))`); src/ops/create_policy.rs same construction for "policy/{policy_id}"; src/ops/list_entity_coverages.rs:168-184 and :186-210; src/ops/list_protected_resource_coverages.rs:170-198 and :213-221; src/ops/list_deployments.rs:163-185; src/ops/get_policy.rs:191-202; src/state.rs:87-94 (`resource_not_found`), :109-117 (`not_found_message`), :131-144 (`entity_id_in`), :146-151 (`entity_resource_in`).

Open issues checked and NOT covering any of these steps: 20261120T162640Z-cloudformation-network-security-manager-2-net-new-causes.md, 20261123T203748Z-cloudformation-network-security-manager-listrules-answers-501-notimplemented.md, 20261217T020241Z-network-security-manager-createpolicy-accepts-a-second-waf-policy-at-a.md. The replay reported owned_by empty for all 7 clusters.

## Steps to Reproduce
1. Clone the repository and build/boot the emulator from this checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus). 7 divergence clusters are reported, all for service network-security-manager.
3. Cause 1 — fixture network-security-manager-entity-coverage-listing, step setup#1: CreateRule (POST /rules with ruleName, firewallType WAF, ruleType, configuration). Expect ruleArn 'arn:aws:network-security-manager:<region>:<account>:rule:<ruleId>' (colon before the id, as the model's examples show for deployment/policy/scope). Observe 'arn:aws:network-security-manager:us-west-2:000000000000:rule/<ruleId>'.
4. Cause 2 — same fixture, step task#2: CreatePolicy (POST /policies). Expect policyArn '...:policy:<policyId>'. Observe '...:policy/<policyId>'.
5. Cause 3 — same fixture, step task#7: GET /resource-coverage/entities?entityArn=<an entityArn this API does not serve, carrying a :DRAFT qualifier>. Expect HTTP 400 ValidationException, reason FIELD_VALIDATION_FAILED, message "This API does not currently support the provided entityArn". Observe the same 400/reason with message "entityArn must not include a :DRAFT qualifier.".
6. Cause 4 — same fixture, step task#8: GET /resource-coverage/entities with the step's entityArn. Expect HTTP 400 ValidationException, reason FIELD_VALIDATION_FAILED, message "This API does not currently support the provided entityArn", with x-amzn-errortype set. Observe HTTP 200 and an empty resourceCoverages list.
7. Cause 5 — fixture network-security-manager-protected-resource-coverage-listing, step task#6: GET /resource-coverage/protected-resources?resourceArn=<arn>&entityType=<a ServiceResourceType other than Policy>. Expect HTTP 400 ValidationException, reason FIELD_VALIDATION_FAILED, message "The provided entityType is not currently supported. Supported types: Policy.". Observe HTTP 200 with an empty resourceCoverages list.
8. Cause 6 — fixture network-security-manager-entity-coverage-listing, step task#10: GET /policies/{policyIdentifier} for a policy that no longer exists. Expect HTTP 404 ResourceNotFoundException with message "Policy not found: <policyId>". Observe "Policy not found: policy/<policyId>".
9. Cause 7 — fixture network-security-manager-deployment-listing-paging-bounds, step task#7: GET /deployments?nextToken=<a token this service never issued, within ^[0-9A-Za-z:/+=_-]+$>. Expect HTTP 400 ValidationException, reason FIELD_VALIDATION_FAILED, message "Invalid pagination token provided". Observe the same 400/reason with message "nextToken is not a token this service issued; restart the listing without it".
10. Re-replay fixtures network-security-manager-entity-coverage-listing, network-security-manager-protected-resource-coverage-listing and network-security-manager-deployment-listing-paging-bounds to confirm all seven causes are closed.
