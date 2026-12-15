Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Commit: 0f846842f02a54555cd7955db61f88b7912ddb5b

# A ClientToken retry re-resolves KmsKeyArn through KMS before the replay, so a retry of a successful create can be refused 400 instead of replaying

_Filed: 2026-12-15T23:58:14Z_
_Operation: StartSnapshot | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0f846842f02a54555cd7955db61f88b7912ddb5b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartSnapshot` resolves `KmsKeyArn` through the KMS endpoint BEFORE it takes the store lock and before it checks the `ClientToken` replay record, and refuses the request when KMS no longer holds the key. So a retry that carries the same `ClientToken` and the same bytes as a create that already succeeded is answered HTTP 400 `ValidationException` (`INVALID_DEPENDENCY_REQUEST`) instead of the result the original call returned — even though the snapshot is stored and the replay record for that token is sitting in the store, one statement further down.

The handler quotes the contradicted sentence at the replay site itself. The ordering is also inconsistent with the way the handler treats the OTHER resource a request references: `ParentSnapshotId` is resolved AFTER the replay returns, so a retry replays even when the parent has since gone — the dependency reference, whose answer can equally change between the two calls, is the one resolved before it. The store-quota refusals are likewise placed after the replay.

As a second effect, the retry issues a `kms:DescribeKey` call to another service, which a request documented to have "no additional effect" should not need to make at all.

## Evidence

The modelled contract — `smithy_query(query="doc",shape="com.amazonaws.ebs#StartSnapshotRequest",member="ClientToken")`: "With an idempotent request, if the original request completes successfully. The subsequent retries with the same client token return the result from the original successful request and they have no additional effect."

The handler quotes that sentence where it replays, `services/service-com-amazonaws-ebs-ebs/src/ops/start_snapshot.rs:337-343`:
"// \"The subsequent retries with the same client token return the result\n// from the original successful request and they have no additional\n// effect\": the result is the one that call RETURNED, which the record\n// holds …\nreturn Ok(response_for(&record.answer));"

But the dependency is resolved first, `services/service-com-amazonaws-ebs-ebs/src/ops/start_snapshot.rs:303-309`:
"if let Some(kms_key_arn) = input.kms_key_arn.as_deref() {\n    if let KeyReference::Refused(message) =\n        kms_reference::resolve_key(ctx, &region, kms_key_arn).await\n    {\n        return Err(validation(\"INVALID_DEPENDENCY_REQUEST\", message));\n    }\n}"
which runs before the lock (`:311-313`: "let state = crate::state::service_state(&*self.engine).ok_or_else(no_state)?; … let mut store = state.lock();") and before the token lookup (`:325-326`: "if let Some(token) = input.client_token.as_deref() { if let Some(record) = store.client_tokens.get(token) {").

The refusal it can produce for a key KMS no longer holds, `services/service-com-amazonaws-ebs-ebs/src/state/kms_reference.rs:85-101`: "/// `DescribeKey` is the read that resolves a key reference and nothing else … a key it does not hold is /// refused with the not-found class this relays." … "Ok(_) => KeyReference::Usable, Err(error) => classify(&error),".

The inconsistency inside the same handler: the other referenced resource is resolved only AFTER the replay has returned, `services/service-com-amazonaws-ebs-ebs/src/ops/start_snapshot.rs:352-360`:
"let (parent_blocks, parent_encryption) = match input.parent_snapshot_id.as_deref() { Some(parent_id) => { … let parent = store.stored_snapshot(\"parentSnapshotId\", parent_id).map_err(unresolved_snapshot)?;"
and so are the store quotas, `:391-398`: "// The store this call grows is bounded … if store.snapshots.len() >= MAX_STORED_SNAPSHOTS {".

Test coverage: `services/service-com-amazonaws-ebs-ebs/tests/all/an_idempotent_retry_replays_the_original_answer.rs:14-19` states the rule it pins — "1. Whatever happened to the snapshot between the two calls — it was sealed, a declared count finalised it to `error`, its `Timeout` fell due, a block was written into it — the retry answers the original body byte for byte" — a table over what happened to the SNAPSHOT; nothing in that suite retries a create whose `KmsKeyArn` was resolvable the first time and is not the second, so this path is untested.

## Steps to Reproduce

1. Mount the ebs and kms services on one engine.
2. kms:CreateKey, and note the key ARN (it matches the modelled ^arn:aws[a-z\\-]*:kms:.*:[0-9]{12}:key/ pattern).
3. POST /snapshots with {"VolumeSize": 1, "ClientToken": "t1", "KmsKeyArn": "<that arn>"} -> HTTP 201, note the SnapshotId and the body.
4. Make KMS stop resolving the key (kms:ScheduleKeyDeletion / delete it, or call with a key the KMS store no longer holds).
5. Repeat the exact same POST /snapshots request with ClientToken "t1".
6. Observe HTTP 400 ValidationException with Reason INVALID_DEPENDENCY_REQUEST instead of the 201 body the original successful request returned, even though store.client_tokens still holds the replay record for "t1" (reached only at src/ops/start_snapshot.rs:326, after the KMS resolve at :303-309).
7. Contrast with the parent-reference path: start a snapshot with ClientToken "t2" and a ParentSnapshotId, remove the parent, then retry under "t2" — that retry replays, because the parent is resolved only after the replay returns (src/ops/start_snapshot.rs:352-360).
