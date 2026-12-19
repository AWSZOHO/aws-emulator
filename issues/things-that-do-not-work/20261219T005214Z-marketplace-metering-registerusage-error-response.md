Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: 1f915f21a0cb1ed1dd2f7b30110538f930045a07

# RegisterUsage answers the platform refusal before reading the member the request must carry, contradicting the comment directly under it and the order its sibling uses

_Filed: 2026-12-19T00:52:14Z_
_Operation: RegisterUsage | Class: error-response_

> _Note: this issue was identified against the code base at commit `1f915f21a0cb1ed1dd2f7b30110538f930045a07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`RegisterUsage` reads the request's `ProductCode` for emptiness AFTER the caller-platform gate, and the comment that introduces that reading asserts the opposite is safe: it claims the emptiness clause "is reached by every request that breaks it". It is not. The gate fourteen lines above returns `PlatformNotSupportedException` first for every caller that did not sign with a temporary (platform-role) credential, so a request that submits `ProductCode: ""` from a long-term access key never reaches the clause at all and is told its platform cannot meter, for a fault entirely inside the request body it sent.

The comment's own justification for the late placement is the stored-registration shortcut (`Nothing can be stored under an empty product code — a registration is only minted for a published product`), which does establish that the `stored` replay path cannot bypass the clause; but the gate above it bypasses the clause for a whole class of callers, which is exactly what the sentence denies.

The sibling handler in this same crate orders the same two checks the other way and says so: `MeterUsage` reads the `ProductCode` emptiness FIRST (line 286-295, through the same `required_members::empty_required_member` helper) and only then judges the caller with the same `signed_by_a_platform_role` gate (line 327-331), under a comment stating that "like every other reading of the request, [it] is answered before the caller is judged". So the two operations of this crate that share the gate and share the helper disagree about which of the two answers an empty `productCode` submitted from a long-term key.

The fix is to move the `empty_required_member` block above the gate, where `MeterUsage` already has it. That does not touch the model-scoped part of the gate (`stored.is_none() && …`), so the registration-replay scoping stays exactly as it is.

## Evidence

The gate, answered first — `services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/ops/register_usage.rs:238-250`:

    if stored.is_none() && !crate::service::caller_platform::signed_by_a_platform_role(ctx) {
        return Err(
            RegisterUsageErrorModeled::PlatformNotSupportedException(
                PlatformNotSupportedException {
                    message: Some(
                        crate::service::caller_platform::REGISTER_USAGE_UNSUPPORTED_PLATFORM_MESSAGE
                            .to_string(),
                    ),
                },
            )
            .into(),
        );
    }

The claim the code above it breaks — `.../src/ops/register_usage.rs:252-263`:

    // Then what the REQUEST has to carry to be read at all: `ProductCode` is
    // `@required`, and the shape it targets admits the empty string (`@length` 0..255),
    // so a request that named no product is refused as the constraint violation it is
    // rather than treated as naming a product nobody published. Nothing can be stored
    // under an empty product code — a registration is only minted for a published
    // product — so this clause is reached by every request that breaks it.
    if let Some(clause) = crate::service::required_members::empty_required_member(
        crate::service::required_members::PRODUCT_CODE_MEMBER,
        &input.product_code,
    ) {
        return Err(RegisterUsageError::validation(clause));
    }

The sibling handler, same helper and same gate, opposite order — `.../src/ops/meter_usage.rs:286-295`:

    // What the REQUEST has to carry to be read at all, before anything is resolved from
    // it: `ProductCode` is `@required`, and the shape it targets admits the empty string
    // (`@length` 0..255), so a request that named no product is refused as the constraint
    // violation it is rather than treated as naming a product nobody published.
    if let Some(clause) = crate::service::required_members::empty_required_member(
        crate::service::required_members::PRODUCT_CODE_MEMBER,
        &input.product_code,
    ) {
        return Err(MeterUsageError::validation(clause));
    }

and the gate only afterwards — `.../src/ops/meter_usage.rs:327-331`:

    if !crate::service::caller_platform::signed_by_a_platform_role(ctx) {
        return Err(MeterUsageError::access_denied(
            crate::service::caller_platform::METER_USAGE_UNSUPPORTED_CALLER_MESSAGE,
        ));
    }

The shared gate's own module doc scopes the precedence it claims to the CATALOG lookup, not to a reading of the request — `.../src/service/caller_platform.rs:26-30`:

    //! The gate is judged BEFORE anything is resolved from the request: a caller metering from an
    //! unsupported platform learns that, rather than being told the product code it sent is
    //! unpublished. For `RegisterUsage` it is judged only on the INITIAL call for a running
    //! software instance, which is the scope the model gives that refusal; the handler owns that
    //! decision, because only it knows whether the instance already registered.

Test coverage: nothing pins this combination. `src/state/catalog.rs:234` `every_operation_resolves_a_product_code_through_one_lookup` and `src/state/entitlement.rs:214` `both_metering_operations_refuse_an_unentitled_buyer_alike` both drive `RegisterUsage` with a NON-empty `ProductCode` and always send `x-amz-security-token` (`src/state/catalog.rs:191-194`), so every existing call passes the gate and carries a code — moving the block up changes no existing assertion.

## Steps to Reproduce

1. Mount the service on the shared in-memory engine (as `src/state/catalog.rs:149-175` seeds one) with any published product.
2. POST `AWSMPMeteringService.RegisterUsage` with body `{"ProductCode": "", "PublicKeyVersion": 1}`, signed with a LONG-TERM access key — i.e. no `x-amz-security-token` header and no `X-Amz-Security-Token` query parameter (`src/service/caller_platform.rs:60-69` reads exactly that presentation).
3. Observe HTTP 400 `PlatformNotSupportedException` with "This operation can only be called from within an ECS task or an EKS pod" (`src/service/caller_platform.rs:49-50`): the gate at `src/ops/register_usage.rs:238` returned before the emptiness clause at `:258`, although the comment at `:252-257` states that clause "is reached by every request that breaks it".
4. Send the same empty `ProductCode` to `AWSMPMeteringService.MeterUsage` (`{"ProductCode": "", "UsageDimension": "Users", "UsageQuantity": 1, "Timestamp": <now>}`) with the same long-term credential: it answers the `ValidationException` constraint clause from `src/ops/meter_usage.rs:290-295`, because that handler reads the member before judging the caller — the two sibling handlers disagree.
5. Repeat step 2 with a temporary credential (`x-amz-security-token` present): now the clause IS reached and `ValidationException` is answered, showing the refusal a caller gets for one and the same malformed body depends on its credential type.
