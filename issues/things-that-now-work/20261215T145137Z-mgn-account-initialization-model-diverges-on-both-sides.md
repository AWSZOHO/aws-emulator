Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-account-bootstrap
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-account-bootstrap mgn-source-server-config-error-paths
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|InitializeService|4xx->2xx|$headers.content-length
Issue-Key: mgn|UpdateSourceServerReplicationType|4xx->4xx|$.__type
Issue-Key: mgn|UpdateSourceServerReplicationType|4xx->4xx|$.message
Issue-Key: mgn|UpdateSourceServerReplicationType|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|UpdateSourceServerReplicationType|4xx->4xx|status
Issue-Related: 20261022T132055Z-mgn-initializeservice-returns-204-success-instead-of-modeled.md
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: ccf6479b79f7d04fdd98cb625e670e842ea0671a

# mgn account-initialization model diverges on both sides: InitializeService never fails and the gate masks ConflictException

> _Note: this issue was identified against the code base at commit `ccf6479b79f7d04fdd98cb625e670e842ea0671a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitializeService

## Description
This issue carries 2 root causes. Both are the emulator's model of mgn account initialization: the operation that onboards an account can only ever succeed, and the gate that keys off that state refuses the account the emulator actually serves, overwriting a modeled refusal of a different class. Fixing one without the other leaves the pair inconsistent, which is why they are bundled.

Cause 1 of 2 — InitializeService can only succeed; the modeled client-error path is not implemented. Fixture mgn-account-bootstrap, step task#1 (operation InitializeService).
AWS: Smithy com.amazonaws.mgn (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json) binds InitializeService to POST /InitializeService with success code 204 and empty input/output, and models errors AccessDeniedException (httpError 403) and ValidationException (httpError 400). When service-linked-role / instance-profile setup cannot be completed, the recorded response for this step is HTTP 400 with response header x-amzn-errortype: ValidationException, a Content-Length matching the serialized error body, and an awsJson error body carrying __type com.amazon.mgn#ValidationException, reason OTHER (a ValidationExceptionReason value) and message "Failed to create SLR or instance profiles". The requirements are the 400 status, the error code/__type and the ValidationException shape with its reason member; the message is fixed text for this error class ("Failed to create SLR or instance profiles" has no variable part), while the recorded Content-Length value is derived from the body and is never itself a requirement.
Emulator: the request is answered HTTP 204 with an empty body, no x-amzn-errortype header and no Content-Length. Replay detail verbatim: "status: expected 400, got 204"; "$: empty_body (expected {'message': 'Failed to create SLR or instance profiles', 'reason': 'OTHER', '__type': 'com.amazon.mgn#ValidationException'}, got {})"; "$headers.content-length: missing"; "$headers.x-amzn-errortype: missing (expected 'ValidationException', got None)". The handler returns its unconditional 204 and can never raise ValidationException.
Why: a client bootstrapping an account is told initialization succeeded when the role/profile setup it depends on did not happen. SDKs key failure handling off the 4xx status and x-amzn-errortype, so no exception is raised, the reason is never surfaced, no remediation or retry path runs, and every later migration call proceeds against an account that was never onboarded — a silent-success divergence, not a cosmetic one.
Fix: the mgn InitializeService handler and the service's error serializer. The handler must be able to conclude in failure, driven by the onboarding state it actually attempts to establish, and emit the modeled ValidationException instead of always returning 204; the error serializer must set HTTP 400, the x-amzn-errortype: ValidationException header, a Content-Length for the body it writes, and a body with __type com.amazon.mgn#ValidationException and the reason member populated from ValidationExceptionReason.

Cause 2 of 2 — the account-initialization gate refuses the served account on UpdateSourceServerReplicationType, masking the modeled 409 ConflictException. Fixture mgn-source-server-config-error-paths, step task#7 (operation UpdateSourceServerReplicationType).
AWS: Smithy binds UpdateSourceServerReplicationType to POST /UpdateSourceServerReplicationType with success code 200 and output shape SourceServer; input sourceServerID (required, @length 19..19, @pattern ^s-[0-9a-zA-Z]{17}$), replicationType (required, enum ReplicationType), accountID (@length 12..12). Modeled errors: ConflictException (409), ResourceNotFoundException (404), UninitializedAccountException (400), ValidationException (400). UninitializedAccountException is modeled only for an account the service has NOT been initialized in; InitializeService is the sole onboarding operation. For a replication type that is not valid for this API the recorded refusal is HTTP 409 with x-amzn-errortype: ConflictException and body __type com.amazon.mgn#ConflictException, message 'API UpdateSourceServerReplicationType not executed because server replication type is not valid for this API - see API documentation for details' — that message is entirely fixed text for this error class apart from the API name, which is the operation being called.
Emulator: the call is refused HTTP 400 with x-amzn-errortype: UninitializedAccountException, __type com.amazon.mgn#UninitializedAccountException and message 'Account not initialized' (the emulator's own fixed text). Replay detail verbatim: "status: expected 409, got 400"; "$.message: value_mismatch (expected 'API UpdateSourceServerReplicationType not executed because server replication type is not valid for this API - see API documentation for details', got 'Account not initialized')"; "$.__type: value_mismatch (expected 'com.amazon.mgn#ConflictException', got 'com.amazon.mgn#UninitializedAccountException')"; "$headers.x-amzn-errortype: value_mismatch (expected 'ConflictException', got 'UninitializedAccountException')".
Why: the account the emulator serves needs no InitializeService call, yet the client is told to initialize it, so error handling that keys on this gate (initialize, then retry) loops forever. Worse, a distinct refusal class is reported as an account-setup problem: a caller cannot tell 'this replication type is not valid for this API' (409, retry with a different type) from 'the account is not onboarded' (400), so recovery logic branches wrongly — and the refusal-precedence contract behind the gate (conflict before the id's not-found) is never observable.
Fix: the account-initialization gate in the mgn crate's state — the default contents of the initialized-accounts set and the is_initialized() predicate every handler consults — must admit the single account the emulator serves from the moment the store exists, while an account named by an explicit accountID the emulator holds no credentials for still answers the modeled UninitializedAccountException, and Cause 1's InitializeService failure path stays reachable. Behind the gate, the UpdateSourceServerReplicationType handler must validate the requested replicationType against the API's accepted set FIRST and answer 409 ConflictException with the fixed replication-type message, before any ownership lookup, instead of deferring to the account check.

Traces: Cause 1 — mgn-account-bootstrap#task#1 (sole cluster member). Cause 2 — mgn-source-server-config-error-paths#task#7 (sole cluster member).
Related open issues that do NOT cover these steps: 20261022T132055Z-mgn-initializeservice-returns-204-success-instead-of-modeled.md describes Cause 1 but the replay no longer reports it as owning this step's key (the cluster now also diverges on the missing Content-Length header), so the step is unowned and re-filed here. 20261215T065424Z-mgn-reopens-mgn-account-initialization-gate-still-refuses-the.md carries Cause 2's gate refusal for the BEHAVIORAL check mgn.update-source-server-replication-type-unowned-server-rejected only and carries no wire replay key, so this fixture step is not gated by it. 20261215T031800Z-mgn-account-initialization-gate-wrongly-refuses-valid-creates.md and 20261215T031800Z-mgn-uninitialized-account-refusal-masks-modeled-404-and.md own the other mgn clusters in this replay (CreateApplication/CreateWave/DescribeSourceServers/StartExport/StartImport, and the 404/409-masking clusters) but neither names InitializeService or this UpdateSourceServerReplicationType step.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (emulator_up=true, 343 steps, 133 passed, score 38.8%). 24 divergence clusters; these are the only two with no stub_path and no owning open issue.

Cause 1 — fixture mgn-account-bootstrap, step task#1, operation InitializeService, verdict mismatch, cluster size 1.
  Expected (recorded AWS): HTTP 400; header x-amzn-errortype: ValidationException; Content-Length for the body; body {"__type": "com.amazon.mgn#ValidationException", "reason": "OTHER", "message": "Failed to create SLR or instance profiles"}.
  Actual (emulator): HTTP 204; empty body {}; no x-amzn-errortype; no content-length.
  Replay detail verbatim:
    status: expected 400, got 204
    $: empty_body (expected {'message': 'Failed to create SLR or instance profiles', 'reason': 'OTHER', '__type': 'com.amazon.mgn#ValidationException'}, got {})
    $headers.content-length: missing (expected '123', got None)   <- length is derived from the body, not a requirement
    $headers.x-amzn-errortype: missing (expected 'ValidationException', got None)
  Model support: InitializeService POST /InitializeService code 204, errors [AccessDeniedException 403, ValidationException 400].

Cause 2 — fixture mgn-source-server-config-error-paths, step task#7, operation UpdateSourceServerReplicationType, verdict mismatch, cluster size 1.
  Expected (recorded AWS): HTTP 409; header x-amzn-errortype: ConflictException; body __type com.amazon.mgn#ConflictException with message 'API UpdateSourceServerReplicationType not executed because server replication type is not valid for this API - see API documentation for details'.
  Actual (emulator): HTTP 400; header x-amzn-errortype: UninitializedAccountException; body __type com.amazon.mgn#UninitializedAccountException with message 'Account not initialized'.
  Replay detail verbatim:
    status: expected 409, got 400
    $.message: value_mismatch (expected 'API UpdateSourceServerReplicationType not executed because server replication type is not valid for this API - see API documentation for details', got 'Account not initialized')
    $.__type: value_mismatch (expected 'com.amazon.mgn#ConflictException', got 'com.amazon.mgn#UninitializedAccountException')
    $headers.x-amzn-errortype: value_mismatch (expected 'ConflictException', got 'UninitializedAccountException')
  Model support: UpdateSourceServerReplicationType POST /UpdateSourceServerReplicationType code 200, output SourceServer, input sourceServerID (required, @length 19..19, @pattern ^s-[0-9a-zA-Z]{17}$) + replicationType (required) + accountID (@length 12..12); errors ConflictException(409) / ResourceNotFoundException(404) / UninitializedAccountException(400) / ValidationException(400).

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repo and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: observe fixture mgn-account-bootstrap step task#1 — POST /InitializeService against the mgn endpoint. The emulator answers HTTP 204 with an empty body and neither x-amzn-errortype nor content-length; the recorded AWS response is HTTP 400 with x-amzn-errortype: ValidationException and a com.amazon.mgn#ValidationException body (reason OTHER, message 'Failed to create SLR or instance profiles').
4. Cause 2: observe fixture mgn-source-server-config-error-paths step task#7 — POST /UpdateSourceServerReplicationType with a replication type that is not valid for this API, on the single account the emulator serves. The emulator answers HTTP 400 / UninitializedAccountException / 'Account not initialized'; AWS refuses it HTTP 409 / ConflictException / 'API UpdateSourceServerReplicationType not executed because server replication type is not valid for this API - see API documentation for details'.
5. After fixing, re-replay BOTH mgn-account-bootstrap#task#1 and mgn-source-server-config-error-paths#task#7; both must pass before closing. In the same run also re-replay the mgn fixtures that require the gate to REFUSE a genuinely un-onboarded account, so the gate's polarity is not simply inverted.

## Resolution (Cause 2 fixed and passing; Cause 1 declined for the replayed instance, and what counts as an established service-linked role is tightened)

Cause 2 is FIXED and its fixture step passes: the account gate's set comes up holding the one
account this emulator serves, so that account is answered by each operation's own contract from the
moment the store exists, while an account an `accountID` member names — one this emulator presents
no credentials for — still answers the modelled `UninitializedAccountException`. Behind the gate,
`UpdateSourceServerReplicationType` decides the type the request asks for from the REQUEST alone,
ahead of the ownership lookup, so a type this API may not set is the modelled `ConflictException`
(409) with its own sentence whether or not the account holds that server, and the conflict outranks
the not-found refusal. `mgn-source-server-config-error-paths#task#7` replays clean.

Cause 1 is DECLINED for the REPLAYED instance, for the reason the earlier reports of the same step
record. The handler defect it describes is not in the tree: `InitializeService` attempts the
creation of the IAM resources an initialized account holds, in the service that OWNS them, concludes
from IAM's own read of its records, records the account only once IAM reports every one of them, and
answers an attempt that could not establish them with the modelled `ValidationException` — HTTP 400,
`x-amzn-errortype: ValidationException`, a body carrying the `__type` discriminator and the modelled
`reason`, the sentence whose variable part names WHICH kind could not be created, framed with that
body's own `content-length`. The recorded 400 is a fact about the recorded account's IAM, while the
replayed call meets an IAM store holding no obstruction, so IAM reports the role and both profiles
afterwards and the model's own code for an initialization that completed is 204. The operation
models no input member at all, so an unconditional refusal would fit this one recording rather than
any rule.

What this change tightens is what the attempt counts as ESTABLISHED, on the side the earlier fix
left: the service-linked role was read as established from the mere PRESENCE of a role under the
path IAM files it under, whatever that role's trust policy said. A role is the resource the
initialization establishes only when the party that has to act under it can ASSUME it — one rule,
now asked for both kinds of role (`assumable_by`): the EC2 instance for a server profile's role, and
THIS SERVICE's own principal for the service-linked role. An account holding a role filed under that
path that this service cannot assume therefore answers the modelled refusal naming the SLR, having
recorded nothing, instead of a 204 for a role its machinery cannot run under.

Tests: a new table in `src/state/account_initialization.rs` over the FORM of that role's trust
document (the document IAM composes, the rendering the account holds, that grant percent-encoded as
IAM reports one, a grant elsewhere, an explicit denial, a policy stating nothing, no document, text
that is no policy), and a new end-to-end suite
`tests/all/initialization_establishes_an_assumable_service_linked_role.rs` driving the refusal and
the completion through both services' own front doors.
