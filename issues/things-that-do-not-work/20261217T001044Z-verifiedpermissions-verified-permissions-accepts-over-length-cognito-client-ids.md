Issue-Source: trace-sweep-divergence
Issue-Trace: verifiedpermissions-cognito-identity-source-create-client-id-length-bounds
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: verifiedpermissions-cognito-identity-source-create-client-id-length-bounds verifiedpermissions-cognito-identity-source-update-client-id-length-bounds verifiedpermissions-entity-type-length-limit-200
Issue-Shape-Id: com.amazonaws.verifiedpermissions#VerifiedPermissions
Issue-Key: verifiedpermissions|CreateIdentitySource|4xx->2xx|$.__type
Issue-Key: verifiedpermissions|CreateIdentitySource|4xx->2xx|$.message
Issue-Key: verifiedpermissions|CreateIdentitySource|4xx->2xx|status
Issue-Key: verifiedpermissions|ListIdentitySources|2xx->2xx|$.identitySources[*]
Issue-Key: verifiedpermissions|UpdateIdentitySource|4xx->2xx|$.__type
Issue-Key: verifiedpermissions|UpdateIdentitySource|4xx->2xx|$.message
Issue-Key: verifiedpermissions|UpdateIdentitySource|4xx->2xx|status
Issue-Key: verifiedpermissions|GetIdentitySource|2xx->2xx|$.configuration.cognitoUserPoolConfiguration.clientIds[*]
Issue-Key: verifiedpermissions|GetIdentitySource|2xx->2xx|$.details.clientIds[*]
Issue-Key: verifiedpermissions|GetIdentitySource|2xx->2xx|$.principalEntityType
Issue-Key: verifiedpermissions|CreatePolicy|4xx->2xx|$.__type
Issue-Key: verifiedpermissions|CreatePolicy|4xx->2xx|$.fieldList
Issue-Key: verifiedpermissions|CreatePolicy|4xx->2xx|$.message
Issue-Key: verifiedpermissions|CreatePolicy|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.verifiedpermissions#VerifiedPermissions
Issue-Trace-Services: com.amazonaws.verifiedpermissions#VerifiedPermissions
Issue-Commit: 5fe00ab4708bd52ae7e90c479cd5ca5b9f7fb51c

# Verified Permissions accepts over-length Cognito client ids and entity types, corrupting identity-source state

> _Note: this issue was identified against the code base at commit `5fe00ab4708bd52ae7e90c479cd5ca5b9f7fb51c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateIdentitySource

## Description
SHARED FAULT (6 causes): the identity-source and policy write paths admit inputs AWS rejects with a 400 ValidationException, so the emulator returns 200 and then PERSISTS the rejected value; the following reads (ListIdentitySources / GetIdentitySource) then serve state AWS never holds. Causes 1, 3 and 5 are the missing rejections; causes 2, 4 and 6 are the state the emulator serves afterwards and must also be closed — a fix that only adds the 400s must still be re-replayed against the read steps, because cause 6 is a read divergence that does NOT follow from the missing validation. All six causes must be closed before submitting.

Cause 1 of 6 — CreateIdentitySource accepts a client id that is not an app client of the named user pool.
AWS: Smithy: CreateIdentitySource errors include ValidationException (httpError 400, __type smithy.framework#ValidationException); CognitoUserPoolConfiguration.userPoolArn is required and clientIds carries the app client ids "associated with the specified Amazon Cognito user pool". Beyond the member constraints, AWS resolves each submitted client id against that user pool and rejects an unknown one with 400 and message "ClientId: <clientId> is not associated with UserPool Id: <userPoolId>" — fixed text "ClientId: " and " is not associated with UserPool Id: ", with <clientId> taken verbatim from the request and <userPoolId> the pool id parsed out of the submitted userPoolArn (recorded behavior for the cross-resource check; the model states only the ValidationException binding).
Emulator: 200 with a fully created identity source, no `message` and no `__type` — the cross-resource check against the Cognito user pool is simply not performed.
Why: a client that provisions an identity source with a wrong or stale app client id is told it succeeded, and only discovers at authorization time that no token will ever match; tests asserting the 400 pass against AWS and fail against the emulator.
Fix: the CreateIdentitySource handler — after member validation, resolve each clientIds entry against the user pool named by userPoolArn and raise ValidationException when it is not an app client of that pool.
Traces: verifiedpermissions-cognito-identity-source-create-client-id-length-bounds#task#6.

Cause 2 of 6 — ListIdentitySources then advertises the identity source AWS never created.
AWS: Smithy: ListIdentitySources returns identitySources for the policy store. Because the create in cause 1 is rejected with 400, the policy store holds no such identity source and the list is empty of it (recorded behavior: the step expects no entry at identitySources[0]).
Emulator: 200 whose identitySources[0] is the record created by the rejected call, carrying the invalid clientIds value in both details.clientIds and configuration.cognitoUserPoolConfiguration.clientIds.
Why: the invalid write is not merely mis-reported, it is durable — every later read of the store, and any pagination or count a client derives from it, is off by that phantom source.
Fix: follows from cause 1 (no persistence on a rejected create), but must be re-verified on this read step rather than assumed; identity-source state must not be written before validation completes.
Traces: verifiedpermissions-cognito-identity-source-create-client-id-length-bounds#task#7.

Cause 3 of 6 — UpdateIdentitySource accepts the same unassociated client id.
AWS: Smithy: UpdateIdentitySource errors include ValidationException httpError 400; UpdateCognitoUserPoolConfiguration.userPoolArn is required and clientIds are app client ids of that pool. AWS applies the same cross-resource check as cause 1 and answers 400 `smithy.framework#ValidationException` with "ClientId: <clientId> is not associated with UserPool Id: <userPoolId>" (same fixed text; values from the request).
Emulator: 200, no message and no __type — the update path performs no cross-resource check either.
Why: an existing, working identity source can be silently repointed at a client id that authorizes nobody.
Fix: the UpdateIdentitySource handler, sharing the resolver added for cause 1.
Traces: verifiedpermissions-cognito-identity-source-update-client-id-length-bounds#task#8.

Cause 4 of 6 — GetIdentitySource serves the clientIds written by the rejected update.
AWS: Smithy: GetIdentitySource returns details (deprecated) and configuration.cognitoUserPoolConfiguration, both reporting clientIds. Since the update in cause 3 is rejected, the stored configuration is unchanged and both fields still report the previously configured client id (recorded behavior: the pre-update value).
Emulator: 200 but details.clientIds[0] and configuration.cognitoUserPoolConfiguration.clientIds[0] both report the value the rejected update supplied — the mutation was committed.
Why: a rejected update must be atomic; here a failed call permanently replaces valid configuration, so a client that retries after an error finds its identity source already broken.
Fix: identity-source state — validate before mutating, and leave the stored configuration untouched when UpdateIdentitySource fails. Re-verify on this read step.
Traces: verifiedpermissions-cognito-identity-source-update-client-id-length-bounds#task#9.

Cause 5 of 6 — CreatePolicy accepts a static policy whose principal entity type exceeds the modelled length.
AWS: Smithy: EntityType @length min 1 max 200 (@pattern ^.*$); CreatePolicy errors include ValidationException httpError 400 with members message and fieldList. For an entity type inside the Cedar statement of definition.static, AWS answers 400 `smithy.framework#ValidationException` with message exactly "Invalid input" (fixed text) and fieldList [{path: "/definition/static/statement/principal/EntityType", message: "Invalid pattern: Value with length <len> provided for 'com.aws.verifiedpermissions#EntityType' failed to satisfy constraint: Member must have length between 1 and 200, inclusive"}] — fixed text "Invalid pattern: Value with length ", " provided for 'com.aws.verifiedpermissions#EntityType' failed to satisfy constraint: Member must have length between ", " and ", ", inclusive"; <len> is the submitted type's length and the bounds are the member's modelled min/max.
Emulator: 200, creating the policy, with no status, no message, no fieldList and no __type — the entity types appearing in the Cedar statement are never length-checked, only the top-level API members are.
Why: a policy AWS refuses is stored and will be evaluated, so authorization decisions in the emulator are reachable from policy text AWS would never accept.
Fix: CreatePolicy validation — apply the EntityType constraints to the entity types parsed out of the static policy statement, and report them through the fieldList form above.
Traces: verifiedpermissions-entity-type-length-limit-200#task#6.

Cause 6 of 6 — GetIdentitySource reports the wrong principalEntityType after an update.
AWS: Smithy: GetIdentitySource output principalEntityType is required (PrincipalEntityType @length 1..200); UpdateIdentitySource carries its own optional principalEntityType member. Recorded behavior only: after the identity source is updated, GetIdentitySource reports principalEntityType "AWS::Cognito" — i.e. the update resets the principal entity type to the Cognito default rather than preserving the value supplied at create time.
Emulator: 200 but principalEntityType is still the create-time value "Corp::User".
Why: the principal entity type decides which schema entity a Cognito identity maps to, so a client reading it back after an update computes the wrong principal type for every authorization request it builds. This cause is independent of causes 1-5 and is not fixed by adding the missing 400s.
Fix: the UpdateIdentitySource handler / identity-source state — settle principalEntityType on update as AWS does, and have GetIdentitySource serve the settled value.
Traces: verifiedpermissions-cognito-identity-source-update-client-id-length-bounds#task#11.

No open issue covers these; the three open verifiedpermissions issues concern UpdatePolicy scope replacement, an apigateway authorizer timeout, and Cedar-text budget duplication. Issue "Verified Permissions ValidationException bodies omit fieldList and use wrong message wording" (filed in this same pass) covers the wording/fieldList of rejections that ARE emitted; these six are rejections that are not emitted at all, plus the state they leave behind.

## Evidence
Cause 1 — CreateIdentitySource (verifiedpermissions-cognito-identity-source-create-client-id-length-bounds#task#6): status expected 400, got 200. $.message expected 'ClientId: <256-char client id> is not associated with UserPool Id: <pool id parsed from the submitted userPoolArn>', got None. $.__type expected 'smithy.framework#ValidationException', got None.
Cause 2 — ListIdentitySources (same fixture, #task#7): status 200/200 but $.identitySources[0] expected None, got a full identity-source record (identitySourceId, policyStoreId, createdDate/lastUpdatedDate, principalEntityType, details.clientIds and configuration.cognitoUserPoolConfiguration.clientIds all carrying the rejected 256-character client id).
Cause 3 — UpdateIdentitySource (verifiedpermissions-cognito-identity-source-update-client-id-length-bounds#task#8): status expected 400, got 200; $.message expected 'ClientId: <256-char client id> is not associated with UserPool Id: <pool id>', got None; $.__type expected 'smithy.framework#ValidationException', got None.
Cause 4 — GetIdentitySource (same fixture, #task#9): status 200/200 but $.details.clientIds[0] and $.configuration.cognitoUserPoolConfiguration.clientIds[0] expected the pre-update client id, got the 256-character value supplied by the update AWS rejected.
Cause 5 — CreatePolicy (verifiedpermissions-entity-type-length-limit-200#task#6): status expected 400, got 200; $.message expected 'Invalid input', got None; $.fieldList expected [{path: '/definition/static/statement/principal/EntityType', message: "Invalid pattern: Value with length 201 provided for 'com.aws.verifiedpermissions#EntityType' failed to satisfy constraint: Member must have length between 1 and 200, inclusive"}], got None; $.__type expected 'smithy.framework#ValidationException', got None.
Cause 6 — GetIdentitySource (verifiedpermissions-cognito-identity-source-update-client-id-length-bounds#task#11): status 200/200 but $.principalEntityType expected 'AWS::Cognito', got 'Corp::User'.
Model cited: CreateIdentitySource/UpdateIdentitySource/CreatePolicy each bind ValidationException httpError 400; CognitoUserPoolConfiguration.userPoolArn required @pattern ^arn:[a-zA-Z0-9-]+:cognito-idp:...userpool/[\\w-]+_[0-9a-zA-Z]+$; ClientId @length 1..255; EntityType @length 1..200; GetIdentitySource.principalEntityType required.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Causes 1-2: CreatePolicyStore, create a Cognito user pool, then CreateIdentitySource with clientIds=[a 256-character id that is not an app client of that pool] (fixture verifiedpermissions-cognito-identity-source-create-client-id-length-bounds, step task#6) and assert 400 ValidationException; then ListIdentitySources (step task#7) and assert the store has no identity source.
3. Causes 3-4 and 6: create a valid identity source with principalEntityType 'Corp::User', call UpdateIdentitySource with updateConfiguration.cognitoUserPoolConfiguration.clientIds=[the 256-character unassociated id] (fixture verifiedpermissions-cognito-identity-source-update-client-id-length-bounds, step task#8) and assert 400; GetIdentitySource (step task#9) and assert clientIds is unchanged; after the update sequence GetIdentitySource (step task#11) and assert principalEntityType is 'AWS::Cognito'.
4. Cause 5: CreatePolicy with a static policy whose statement names a principal entity type of 201 characters (fixture verifiedpermissions-entity-type-length-limit-200, step task#6) and assert 400 with message 'Invalid input' and the fieldList entry above.
