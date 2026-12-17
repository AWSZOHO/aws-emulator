Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: accessanalyzer.create-archive-rule-replay-idempotent-changed-filter-rejected accessanalyzer.delete-analyzer-client-token-replay accessanalyzer.get-archive-rule-after-delete-rejected-sibling-intact
Issue-Shape-Id: com.amazonaws.accessanalyzer#AccessAnalyzer
Issue-Key: accessanalyzer.create-archive-rule-replay-idempotent-changed-filter-rejected|_refusal#21|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Key: accessanalyzer|DeleteAnalyzer|ResourceNotFoundException
Issue-Key: accessanalyzer|DeleteArchiveRule|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.accessanalyzer#AccessAnalyzer
Issue-Trace-Services: com.amazonaws.accessanalyzer#AccessAnalyzer
Issue-Commit: bc8b625f1f3b1b063daeb9945a737bde908b5219

# accessanalyzer archive-rule and analyzer lifecycle: CreateArchiveRule never conflicts on a reused rule name, and the two @idempotent deletes refuse a replay (3 causes)

> _Note: this issue was identified against the code base at commit `bc8b625f1f3b1b063daeb9945a737bde908b5219`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateArchiveRule

## Description
Three independent defects in the Access Analyzer archive-rule / analyzer lifecycle handlers. Each is a separate root cause in a separate operation; all three must be closed before this issue is submitted.

Cause 1 of 3: CreateArchiveRule accepts a rule name that already exists with a different filter instead of refusing it with ConflictException.
Operation: CreateArchiveRule (PUT /analyzer/{analyzerName}/archive-rule).
AWS: Smithy: CreateArchiveRule models ConflictException (client error, HTTP 409) among its errors, and clientToken carries @idempotencyToken; the operation is @idempotent. Recorded behavior: replaying the call with the SAME clientToken and the IDENTICAL filter is accepted and creates no second rule, but a call naming an EXISTING ruleName with a CHANGED filter is refused with error code ConflictException and the message "Archive rule with the same name already exists" (that message is entirely fixed text — it names no request value), and the stored rule keeps its original filter.
Emulator: the changed-filter call is accepted: HTTP 200 with an empty body (content-length 0), no error at all. The emulator appears to key only on the clientToken (or on nothing) and never compares the requested filter against the rule already stored under that name.
Why: a client that relies on the name being owned by its first filter silently has its archive rule's filter rewritten (or a second create is treated as a successful re-create) instead of getting a 409 it can surface or reconcile. Automation that creates rules declaratively loses the signal that two definitions collide, so findings get archived by a filter nobody asked for.
Fix: the CreateArchiveRule handler's conflict check — before storing, compare the request's analyzerName+ruleName against existing rules and, when a rule of that name exists whose filter differs from the request's, return ConflictException (409) with the fixed message above and leave the stored rule untouched; keep the existing accept-and-no-op path for a byte-identical replay.
Traces: accessanalyzer.create-archive-rule-replay-idempotent-changed-filter-rejected.

Cause 2 of 3: DeleteAnalyzer refuses a replay carrying the first call's clientToken after the analyzer is gone.
Operation: DeleteAnalyzer (DELETE /analyzer/{analyzerName}).
AWS: Smithy: DeleteAnalyzer is @idempotent and its clientToken (httpQuery clientToken) carries @idempotencyToken; ResourceNotFoundException (HTTP 404) is modeled. Recorded behavior: the first delete with a client token answers HTTP 200; a REPLAY of that same request with the SAME clientToken answers HTTP 200 again and has no second effect (the analyzer stays gone and stays out of ListAnalyzers); a delete of the same gone analyzer under a FRESH clientToken is refused with ResourceNotFoundException and the message "Analyzer not found" (fixed text).
Emulator: the replay under the original token is refused — ResourceNotFoundException "Analyzer not found" on the second DeleteAnalyzer. The handler resolves the analyzer by name only and does not remember the client token of a completed delete.
Why: any client that retries a DeleteAnalyzer (an SDK retry on a dropped response, a redriven workflow step) sees a 404 for a call that already succeeded, which idempotency-token semantics exist precisely to prevent; callers that treat 404 as a hard failure abort a teardown that in fact completed.
Fix: DeleteAnalyzer's handler/state — record the clientToken of a completed delete with the analyzer's identity and answer 200 for a repeat of that exact token, while continuing to refuse an unknown token against a missing analyzer with ResourceNotFoundException.
Traces: accessanalyzer.delete-analyzer-client-token-replay.

Cause 3 of 3: DeleteArchiveRule refuses a repeat delete of an already-deleted rule.
Operation: DeleteArchiveRule (DELETE /analyzer/{analyzerName}/archive-rule/{ruleName}).
AWS: Smithy: DeleteArchiveRule is @idempotent with an @idempotencyToken clientToken; ResourceNotFoundException (404) is modeled. Recorded behavior: after a rule is deleted, GetArchiveRule on it is refused ResourceNotFoundException "Archive rule not found" (fixed text), and a REPEAT DeleteArchiveRule of that same gone rule answers HTTP 200 and changes nothing (the rule stays absent, the sibling rule on the same analyzer still reads and lists).
Emulator: the repeat delete is refused — ResourceNotFoundException "Archive rule not found". The delete path treats an absent rule as an error rather than as already-satisfied.
Why: a retried or re-run teardown gets a 404 for work already done; cleanup code and declarative tooling that delete unconditionally must special-case an error AWS never returns, and a client cannot distinguish "never existed" from "already removed".
Fix: the DeleteArchiveRule handler — when the named analyzer exists but the rule does not, return the 200/empty-body success instead of ResourceNotFoundException, leaving sibling rules and the GetArchiveRule refusal unchanged.
Traces: accessanalyzer.get-archive-rule-after-delete-rejected-sibling-intact.

## Evidence
Cause 1 — accessanalyzer.create-archive-rule-replay-idempotent-changed-filter-rejected:
  expected: ClientError ('ConflictException', 'Archive rule with the same name already exists') for CreateArchiveRule(analyzerName=<analyzer>, ruleName=<existing rule>, filter={'resourceType': {'eq': ['AWS::SQS::Queue']}, 'isPublic': {'eq': ['true']}}, clientToken=<first token>)
  actual:   success — {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '0', ...}}}
  harness: AssertionError: the call was expected to be refused but succeeded: {...'HTTPStatusCode': 200...}

Cause 2 — accessanalyzer.delete-analyzer-client-token-replay:
  expected: the second DeleteAnalyzer(analyzerName=<name>, clientToken=<same token as the first>) answers HTTPStatusCode 200
  actual:   botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the DeleteAnalyzer operation: Analyzer not found

Cause 3 — accessanalyzer.get-archive-rule-after-delete-rejected-sibling-intact:
  expected: the repeat DeleteArchiveRule(analyzerName=<analyzer>, ruleName=<deleted rule>) answers HTTPStatusCode 200
  actual:   botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the DeleteArchiveRule operation: Archive rule not found

In all three, the status/code/message pairs quoted above are the requirement; the analyzer and rule names in the recordings are per-run generated values and are not part of any message template.

## Steps to Reproduce
Cause 1:
1. CreateAnalyzer(analyzerName=A, type=ACCOUNT) and wait for status ACTIVE.
2. CreateArchiveRule(analyzerName=A, ruleName=R, filter={'resourceType':{'eq':['AWS::SQS::Queue']},'isPublic':{'eq':['false']}}, clientToken=T).
3. Repeat step 2 verbatim — expect 200 and still exactly one rule R (this part passes today).
4. CreateArchiveRule(analyzerName=A, ruleName=R, filter={'resourceType':{'eq':['AWS::SQS::Queue']},'isPublic':{'eq':['true']}}, clientToken=T) — expect ConflictException 409 "Archive rule with the same name already exists"; the emulator answers 200.
5. GetArchiveRule(analyzerName=A, ruleName=R) — the filter must still be the one from step 2.

Cause 2:
1. CreateAnalyzer(analyzerName=A, type=ACCOUNT); wait for ACTIVE.
2. DeleteAnalyzer(analyzerName=A, clientToken=T) — 200.
3. GetAnalyzer(analyzerName=A) — ResourceNotFoundException "Analyzer not found".
4. DeleteAnalyzer(analyzerName=A, clientToken=T) again (same token) — expect 200; the emulator raises ResourceNotFoundException.
5. DeleteAnalyzer(analyzerName=A, clientToken=<fresh uuid>) — expect ResourceNotFoundException "Analyzer not found".

Cause 3:
1. CreateAnalyzer(analyzerName=A, type=ACCOUNT); wait for ACTIVE.
2. CreateArchiveRule(analyzerName=A, ruleName=D, filter={'resourceType':{'eq':['AWS::Lambda::Function']}}) and CreateArchiveRule(analyzerName=A, ruleName=K, filter={'principal.AWS':{'eq':['111122223333']}}).
3. DeleteArchiveRule(analyzerName=A, ruleName=D) — 200.
4. GetArchiveRule(analyzerName=A, ruleName=D) — ResourceNotFoundException "Archive rule not found".
5. DeleteArchiveRule(analyzerName=A, ruleName=D) again — expect 200; the emulator raises ResourceNotFoundException "Archive rule not found".
6. ListArchiveRules(analyzerName=A) must still contain K and GetArchiveRule(K) must still read its filter.
