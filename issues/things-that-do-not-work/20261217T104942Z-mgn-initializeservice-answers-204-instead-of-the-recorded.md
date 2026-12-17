Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-account-bootstrap
Issue-Step: task#1
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-account-bootstrap
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|InitializeService|4xx->2xx|$headers.content-length
Issue-Related: 20261022T132055Z-mgn-initializeservice-returns-204-success-instead-of-modeled.md
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 8821d1e55df33edfcd3687875b0d60031b7ba5f2

# mgn InitializeService answers 204 instead of the recorded 400 ValidationException

> _Note: this issue was identified against the code base at commit `8821d1e55df33edfcd3687875b0d60031b7ba5f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitializeService

## Description
One net-new cause; no open mgn issue owns this cluster.

Cause 1 of 1 - InitializeService reports unconditional success where the recording shows a modeled failure (fixture mgn-account-bootstrap, step task#1).
AWS: Smithy: InitializeService has an empty input and output, http code 204, and binds AccessDeniedException (403) and ValidationException (400); ValidationException carries message, code, reason (ValidationExceptionReason) and fieldList. Recorded behavior: when the service cannot stand up the account's prerequisites, InitializeService answers HTTP 400 with __type 'com.amazon.mgn#ValidationException', header x-amzn-errortype 'ValidationException', reason 'OTHER' and message 'Failed to create SLR or instance profiles'. The message text here is fixed - it carries no request- or state-derived value - and reason/__type/x-amzn-errortype are the error-class identity.
Emulator: answers HTTP 204 with an empty body, no x-amzn-errortype header and no error members, i.e. it treats every InitializeService call as having succeeded.
Why: a client calling InitializeService to bootstrap an account can never observe the failure path: it proceeds to create connectors, source servers and remote source actions believing the service-linked role and instance profiles exist, and the real failure only surfaces later (or never, in the emulator), so error handling around account initialization is untestable.
Hypothesis: the recorded 400 comes from an account that cannot create the service-linked role or the instance profiles, so the requirement is not that InitializeService ALWAYS fail, but that the emulator be able to model that precondition and emit this exact ValidationException shape (status 400, __type, x-amzn-errortype, reason OTHER, message) rather than only ever the 204 success.
Fix: the InitializeService handler plus mgn's account/initialization state - the prerequisite check must exist and its failure must be serialized as the modeled ValidationException.

Traces: mgn-account-bootstrap#task#1.

## Evidence
InitializeService, mgn-account-bootstrap#task#1: expected status 400, got 204. $ empty_body - expected body {'message': 'Failed to create SLR or instance profiles', 'reason': 'OTHER', '__type': 'com.amazon.mgn#ValidationException'}, got {}. $headers.x-amzn-errortype missing (expected 'ValidationException', got none). $headers.content-length missing (expected a body length, got none; the '123' in the recording is just that body's byte count and is not a requirement).

## Steps to Reproduce
1. POST /InitializeService against the emulator in the state the fixture's account bootstrap establishes (fixture mgn-account-bootstrap, step task#1).
2. The emulator answers 204 with an empty body; the recording is 400 with x-amzn-errortype 'ValidationException' and body {'__type': 'com.amazon.mgn#ValidationException', 'reason': 'OTHER', 'message': 'Failed to create SLR or instance profiles'}.
