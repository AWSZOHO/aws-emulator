Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: 562468ab965be91896a6ef9a9c570e5b8ffe0838

# A resubmitted RegistrationToken resolves again with 200, so ExpiredTokenException's documented resubmission trigger is unreachable

_Filed: 2026-12-12T09:35:05Z_
_Operation: ResolveCustomer | Class: error-response_

> _Note: this issue was identified against the code base at commit `562468ab965be91896a6ef9a9c570e5b8ffe0838`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model documents three causes for `ExpiredTokenException`, and one of them is the buyer resubmitting the registration token. The handler only ever compares the stored `expires_at` against the clock and never records that a token was redeemed, so the SAME token can be resolved any number of times and every call answers HTTP 200 with the full identity (`CustomerIdentifier`, `CustomerAWSAccountId`, `ProductCode`, `LicenseArn`, `Metadata`). The crate states the contrary rule explicitly in the handler's own module doc ("a resolved token is not consumed"), so the resubmission half of the modelled error trigger can never be produced by this emulator: the only reachable path to `ExpiredTokenException` is a token that was published with an `expires_at` already in the past.

## Evidence

Smithy (`smithy_query(query="doc", shape="ExpiredTokenException")`): "The submitted registration token has expired. This can happen if the buyer's browser takes too long to redirect to your page, **the buyer has resubmitted the registration token**, or your application has held on to the registration token for too long. Your SaaS registration website should redeem this token as soon as it is submitted by the buyer's browser."

Handler states the opposite rule — services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/ops/resolve_customer.rs:12-13:
```
//! operation only ever READS the table: a lookup never creates a token, and a
//! resolved token is not consumed.
```
and the only expiry decision is the stored instant, with nothing written back — src/ops/resolve_customer.rs:212-224:
```
        // An expiry the clock has already passed: reported, never written back. The
        // token stays in the table, so the failure is stable for every later caller.
        if token
            .expires_at
            .is_some_and(|expires_at| expires_at <= ::std::time::SystemTime::now())
```
The store holds no redemption fact to check against — src/state.rs:93-111 (`TokenEntry`) carries only `customer_identifier`, `customer_aws_account_id`, `product_code`, `license_arn`, `metadata`, `expires_at`.

Existing coverage pins the second submission as a success — tests/all/metering_loop.rs:493-499:
```
        let first = ok_call(&router, "ResolveCustomer", &request).await;
        let second = ok_call(&router, "ResolveCustomer", &request).await;

        assert_eq!(
            first, second,
            "case {label:?}: the same token must resolve to the same registration, got {first} then {second}"
        );
```
The stated reason there is that the answer is the stored record rather than anything derived from the request — it says nothing about resubmission, which is the trigger the model names.

## Steps to Reproduce

1. Mount the service on the shared in-memory engine and publish a grant carrying a registration token with no expiry (`crate::state::publish_license_grants`, as `src/state/published_grants.rs:123` does), or seed `state.registration_tokens` with a `TokenEntry` whose `expires_at` is `None`.
2. POST `/` with `X-Amz-Target: AWSMPMeteringService.ResolveCustomer` and body `{"RegistrationToken": "<that token>"}` — observe HTTP 200 with the stored identity.
3. Send the identical request a second time (the buyer resubmitting the same token).
4. Expected per `ExpiredTokenException`'s documented trigger ("the buyer has resubmitted the registration token"): HTTP 400 `ExpiredTokenException`. Actual: HTTP 200 with the same body, because src/ops/resolve_customer.rs never marks a token redeemed.
