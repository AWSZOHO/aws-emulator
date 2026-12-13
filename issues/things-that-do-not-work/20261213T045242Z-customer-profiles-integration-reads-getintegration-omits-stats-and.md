Issue-Source: trace-sweep-divergence
Issue-Trace: cp-put-integration-s3-flow
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cp-put-integration-s3-flow customer-profiles-delete-integration-removes-an-s3-flow-integration customer-profiles-ccp-traj-connect-integration-lookup
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|GetIntegration|2xx->2xx|$.Stats
Issue-Key: customer-profiles|GetIntegration|4xx->4xx|$.Message
Issue-Key: customer-profiles|DeleteIntegration|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: a58b9ffa9577fd1cfd3ed22922b10278ede10c44

# customer-profiles integration reads: GetIntegration omits Stats and integration not-found refusals carry emulator-authored messages

> _Note: this issue was identified against the code base at commit `a58b9ffa9577fd1cfd3ed22922b10278ede10c44`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIntegration

## Description
Three distinct causes in the customer-profiles integration surface (GetIntegration / DeleteIntegration). All three share one fault family: the integration read/delete path reports less than AWS reports on success, and reports the wrong thing on failure. Each cause below must be closed separately.

Cause 1 of 3: GetIntegration success response omits the Stats member.
AWS: recorded behavior only — the on-disk Smithy model's GetIntegrationResponse (members DomainName, Uri, ObjectTypeName, CreatedAt, LastUpdatedAt, Tags, ObjectTypeNames, WorkflowId, IsUnstructured, RoleArn, EventTriggerNames, Scope) declares no Stats member, so the model says nothing about it. The recording shows AWS answering 200 with an additional top-level object member Stats carrying the ingestion counters, here Stats.PendingIngestionObjectCount with the integer count of objects still pending ingestion (0 on a freshly created S3/AppFlow integration, which is the value and not the requirement — the requirement is that Stats is present with its counter member on every GetIntegration 200, including after a DeleteIntegration has run against another integration in the domain).
Emulator: answers 200 but the body has no Stats key at all ($.Stats: missing, expected {'PendingIngestionObjectCount': 0}, got None).
Why: a client that reads response['Stats']['PendingIngestionObjectCount'] to decide whether an S3/AppFlow integration has drained its backlog raises a KeyError against the emulator instead of reading a counter, so ingestion-progress polling cannot be written or tested against it; a generated SDK with Stats in its shape deserializes it as absent, making 'no pending objects' indistinguishable from 'counter unavailable'.
Fix: the GetIntegration handler's output serializer, plus whatever integration state it reads from — the pending-ingestion counter has to be tracked on the stored integration so the serializer can emit Stats on every 200. Note the open issue 20261209T104327Z-customer-profiles-responses-omit-modeled-output-members-aws.md covers omitted MODELED output members; Stats is not in this model's GetIntegrationResponse, so that issue does not cover this cause.
Traces: cp-put-integration-s3-flow#task#9; customer-profiles-delete-integration-removes-an-s3-flow-integration#task#8.

Cause 2 of 3: GetIntegration against a domain that does not exist blames the integration URI instead of the absent domain.
AWS: Smithy: GetIntegration input DomainName (@httpLabel, @required, name, @length 1..64, @pattern ^[a-zA-Z0-9_-]+$) and Uri (@required, string1To255); modeled error ResourceNotFoundException (@httpError 404, 'The requested resource does not exist, or access was denied.') with a single Message member. The recording shows that when the DomainName in the URI path names no existing domain, AWS resolves the domain FIRST and refuses with 404 ResourceNotFoundException whose Message is 'Domain with name <DomainName> could not be found.' — fixed text 'Domain with name ' + ' could not be found.' around the DomainName value taken verbatim from the request path; the Uri is never mentioned, because the integration lookup is never reached.
Emulator: same 404 status and ResourceNotFoundException code, but the Message is the integration-lookup message 'Integration URI (<Uri>) not found for DomainName (<DomainName>)' — it skipped the domain-existence check and reported a missing integration inside a domain that does not exist.
Why: a client distinguishing 'I typed the wrong domain name' from 'that domain exists but has no such integration' — the normal way an SDK consumer or a provisioning script decides whether to create the domain or create the integration — reads the wrong cause from the emulator and will try to add an integration to a nonexistent domain. The two conditions are indistinguishable because both carry the same status and error code and differ only in the message.
Fix: the GetIntegration handler's resource-resolution order — look the domain up before the integration and emit the domain-not-found refusal when it is absent; the integration-URI message belongs only to the case where the domain resolved.
Traces: customer-profiles-ccp-traj-connect-integration-lookup#task#2.

Cause 3 of 3: DeleteIntegration's not-found refusal is reworded.
AWS: Smithy: DeleteIntegration (POST /domains/{DomainName}/integrations/delete), input DomainName (@httpLabel, @required) + Uri (@required); modeled error ResourceNotFoundException (@httpError 404). The recording shows that deleting an integration URI that is not registered in an existing domain is refused 404 ResourceNotFoundException with Message exactly 'Integration not found' — this message is entirely fixed text with NO variable parts: AWS echoes neither the Uri nor the DomainName here.
Emulator: right status (404) and right error code, wrong message — it answers 'Integration URI (<Uri>) not found for DomainName (<DomainName>)', interpolating the request's Uri and DomainName into a message AWS does not parameterize.
Why: the error message is part of the contract. A client, assertion or log scraper matching AWS's fixed 'Integration not found' never matches the emulator's text, so idempotent-delete handling (treat 'already gone' as success) fails against the emulator; and the emulator leaks the request's ARN into a message AWS keeps opaque.
Fix: the DeleteIntegration handler's not-found path / its error-message construction — emit the fixed, unparameterized message for the un-registered-integration case rather than reusing the GetIntegration-style interpolated string.
Traces: customer-profiles-delete-integration-removes-an-s3-flow-integration#task#13.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator (emulator_up=true, 73 fixtures, 590 steps, score 78.1%).

Cause 1 — GetIntegration, expected 200 / actual 200:
  detail: $.Stats: missing (expected {'PendingIngestionObjectCount': 0}, got None)
  cluster: cp-put-integration-s3-flow#task#9, customer-profiles-delete-integration-removes-an-s3-flow-integration#task#8
  Smithy GetIntegrationResponse declares no Stats member -> recorded behavior only.

Cause 2 — GetIntegration, expected 404 / actual 404, message diverges:
  expected $.Message: 'Domain with name sim2real-probe-ccp-il-absent-6e2d8f30 could not be found.'
  actual   $.Message: 'Integration URI (arn:aws:connect:us-west-2:000000000000:instance/6e2d8f30-7a1c-4b9e-8d35-2c6f0e9b4a18) not found for DomainName (sim2real-probe-ccp-il-absent-6e2d8f30)'
  (the domain name and the connect instance ARN above are this recording's values filling the template; the fixed text is 'Domain with name ' / ' could not be found.')
  cluster: customer-profiles-ccp-traj-connect-integration-lookup#task#2

Cause 3 — DeleteIntegration, expected 404 / actual 404, message diverges:
  expected $.Message: 'Integration not found'   (fixed text, no variable parts)
  actual   $.Message: 'Integration URI (arn:aws:appflow:us-west-2:000000000000:flow/sim2real-probe-cpflow-08a9aedc) not found for DomainName (sim2real-probe-cpint-b6c372f4)'
  cluster: customer-profiles-delete-integration-removes-an-s3-flow-integration#task#13

None of these three clusters is owned by an open issue (owned_by empty) and none is blocked by an unimplemented stub (stub_path empty).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: fixture cp-put-integration-s3-flow, step task#9 — create a domain, PutIntegration an S3/AppFlow integration, then GetIntegration it; inspect the 200 body for a top-level Stats object with PendingIngestionObjectCount. Also reproduced at customer-profiles-delete-integration-removes-an-s3-flow-integration#task#8.
3. Cause 2: fixture customer-profiles-ccp-traj-connect-integration-lookup, step task#2 — call GetIntegration with a DomainName that was never created and any Uri; compare the 404 ResourceNotFoundException Message against AWS's 'Domain with name <DomainName> could not be found.'
4. Cause 3: fixture customer-profiles-delete-integration-removes-an-s3-flow-integration, step task#13 — in an existing domain, call DeleteIntegration for a Uri that is not registered (e.g. after it has already been deleted); compare the 404 ResourceNotFoundException Message against AWS's fixed 'Integration not found'.
