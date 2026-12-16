Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam.op-contract-acquireRole iam.delegation-request-workflow-lifecycle
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam.op-contract-acquireRole|run#7|AssertionError|assert code == "NoSuchEntity", f"expected NoSuchEntity, got {code}"
Issue-Key: iam.delegation-request-workflow-lifecycle|run#36|AssertionError|assert code_acquire == "NoSuchEntity", (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: a34d272996ab7f15a67d28c8a9c79b375d10bf94

# iam AcquireRole answers ValidationError for a TemplateArn that names no role template, instead of 404 NoSuchEntity "Role template not found: <TemplateArn>"

> _Note: this issue was identified against the code base at commit `a34d272996ab7f15a67d28c8a9c79b375d10bf94`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcquireRole

## Description
REOPENS 20261211T194948Z-iam-acquirerole-refuses-template-render-failures-and-name-conflicts.md: its fix left the call refused. That issue moved AcquireRole off its blanket `NoSuchEntity` answer so that render failures (InvalidInput) and name conflicts (NameConflict) could be reached once the role-template catalog resolves. The not-found path it displaced is now wrong in the other direction: a TemplateArn that resolves to no role template at all is refused as a request-validation failure rather than as a not-found entity. This is not described as a new defect — it is the same AcquireRole template-resolution stage, re-reported because the replay shows the refusal it now produces is still not AWS's.

Cause 1 of 1: AcquireRole classifies an unresolvable role-template ARN as a validation error instead of a missing entity.

AWS: Smithy AcquireRole takes TemplateArn (target arnType, required, @length 20-2048) and models NoSuchEntityException (errorKind client, httpError 404, awsQueryError code `NoSuchEntity`, doc: "The request was rejected because it referenced a resource entity that does not exist. The error message describes the resource."). A syntactically acceptable TemplateArn that names no role template in the account's catalog is a referenced-entity failure, not an input-shape failure: HTTP 404, Error.Type `Sender`, Error.Code `NoSuchEntity`, Error.Message `Role template not found: <TemplateArn>`. The fixed text is `Role template not found: `; the single variable part is the TemplateArn exactly as the request supplied it (the checks happen to supply `arn:aws:iam::aws:role-template/<name>:1`, where `<name>` is the per-run unique name — neither that name nor the `:1` suffix is part of the template). No error in AcquireRole's modelled set classifies an unknown template as a validation failure: the modelled client errors are ConcurrentModification (409), EntityAlreadyExists (409), InvalidInput (400), MalformedPolicyDocument (400), NameConflict (409), NoSuchEntity (404), RoleModified (409), RoleTemplateDisabled (400) — `ValidationError` is not among them. AcquireRole must also leave no residue: a role named after the unresolved template's basename must not exist, so the follow-up GetRole answers HTTP 404 `NoSuchEntity` with `The role with name <RoleName> cannot be found.` (fixed text `The role with name ` / ` cannot be found.`, variable part the RoleName from the request).

Emulator: refuses the same call with Error.Code `ValidationError`. Both failing checks stop at the error-code assertion — `expected NoSuchEntity, got ValidationError` and `expected NoSuchEntity for a bogus role template ARN, got ValidationError` — so the message assertion (`Role template not found: <TemplateArn>`) and the no-residue GetRole assertion are never reached and the emulator's message text for this path is unverified by the replay.

Why: a client that probes for a role template, or that handles a typo/stale TemplateArn, branches on `NoSuchEntity` to mean "this template does not exist — create it, pick another, or stop". `ValidationError` tells the client its request was malformed instead, so the not-found branch never runs; the client retries or reports a bad-argument error for a request that was well-formed and simply pointed at a template that is not there. It also makes the modelled NoSuchEntityException unreachable on the one path it exists for, and shadows the distinction from the genuine input-shape refusals (@length 20-2048 on arnType).

Fix: the AcquireRole handler's template-resolution stage — the step that parses TemplateArn and looks it up in the role-template registry. An ARN that satisfies the modelled input constraints but matches no catalog entry must fall through to the NoSuchEntity refusal with the `Role template not found: <TemplateArn>` message echoing the request's TemplateArn verbatim, not be rejected by the ARN parser as a validation failure; input-shape rejection stays limited to the modelled constraints on arnType.

Traces: iam.op-contract-acquireRole, iam.delegation-request-workflow-lifecycle. The second check reaches this assertion only after its CreateDelegationRequest / Get / List / Update / Accept / Reject / Associate / SendDelegationToken refusals all pass, so AcquireRole is the only diverging step in it.

## Evidence
Behavioral replay output (service heading `### iam`), 2 failing checks, both verdict `mismatch`:

- iam.op-contract-acquireRole — check_iam_op_contract_acquireRole.py line 30: `assert code == "NoSuchEntity", f"expected NoSuchEntity, got {code}"` -> `AssertionError: expected NoSuchEntity, got ValidationError`. The call under test is `iam.acquire_role(TemplateArn="arn:aws:iam::aws:role-template/<unique-name>:1")`; the check's positive control `iam.list_roles(MaxItems=1)` succeeded first, so IAM was reachable and healthy for the session. Had the code matched, the check would next require Error.Message == `Role template not found: <TemplateArn>` and then GetRole on the template basename to answer `NoSuchEntity` / `The role with name <RoleName> cannot be found.`
- iam.delegation-request-workflow-lifecycle — check_iam_delegation_request_workflow_lifecycle.py line 129: `assert code_acquire == "NoSuchEntity"` -> `AssertionError: expected NoSuchEntity for a bogus role template ARN, got ValidationError`. Same operation, same ARN shape (`arn:aws:iam::aws:role-template/sim2real-behav-nonexistent:1`); every earlier assertion in that check (the out-of-range SessionDuration ValidationError and the seven NoSuchEntity delegation-request refusals with their exact messages) passed.

Expected vs actual, for both: expected HTTP 404, Error.Code `NoSuchEntity`, Error.Message `Role template not found: <TemplateArn>` (fixed text `Role template not found: ` + the request's TemplateArn); actual Error.Code `ValidationError`.

Smithy (services/service-com-amazonaws-iam-awsidentitymanagementv20100508/smithy-model/com-amazonaws-iam-awsidentitymanagementv20100508.json): AcquireRole input { TemplateArn: arnType, required, @length 20-2048; TemplateMinorVersion: integerType; ReplacementValues: mapStringReplacementValueEntry, @length 0-30 }, output { Role: Role, required }; errors = ConcurrentModificationException(409/ConcurrentModification), EntityAlreadyExistsException(409/EntityAlreadyExists), InvalidInputException(400/InvalidInput), LimitExceededException(409/LimitExceeded), MalformedPolicyDocumentException(400/MalformedPolicyDocument), NameConflictException(409/NameConflict), NoSuchEntityException(404/NoSuchEntity), RoleModifiedException(409/RoleModified), RoleTemplateDisabledException(400/RoleTemplateDisabled), ServiceFailureException(500/ServiceFailure). No `ValidationError` is modelled for this operation. NoSuchEntityException: errorKind client, httpError 404, awsQueryError { code: NoSuchEntity, httpResponseCode: 404 }, doc "The request was rejected because it referenced a resource entity that does not exist. The error message describes the resource."

Prior art: fixed issue 20261211T194948Z-iam-acquirerole-refuses-template-render-failures-and-name-conflicts.md (AcquireRole answered 404 NoSuchEntity where AWS answers 400 InvalidInput / 409 NameConflict) and fixed issue 20261210T054735Z-iam-acquirerole-refuses-every-aws-managed-role-template.md (empty role-template catalog). The open issue 20261215T164639Z-iam-acquirerole-accepts-an-over-supplied-template-replacement.md covers the opposite failure mode (a request AWS refuses is served 200); neither it nor any open issue carries these two check ids, and the replay reports both checks as unowned.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. Check iam.op-contract-acquireRole: with IAM reachable (ListRoles MaxItems=1 succeeds), call AcquireRole with TemplateArn = `arn:aws:iam::aws:role-template/<a name no role template uses>:1`. Observe Error.Code `ValidationError` instead of HTTP 404 Error.Code `NoSuchEntity` with Error.Message `Role template not found: <that same TemplateArn>`.
3. Then call GetRole with RoleName = that template basename and confirm it still answers HTTP 404 `NoSuchEntity` / `The role with name <RoleName> cannot be found.` — the rejected acquisition must have created no role.
4. Check iam.delegation-request-workflow-lifecycle reproduces step 2 at its final stage, after its delegation-request refusals (out-of-range SessionDuration -> ValidationError, unknown DelegationRequestId -> NoSuchEntity on Get/Update/Accept/Reject/Associate/SendDelegationToken) have all passed.
