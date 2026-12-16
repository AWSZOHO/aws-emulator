Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Commit: 66af6aa07df56511ed59e1dad96c33d71897a950

# The primary-contact PhoneNumber is stored and compared byte-for-byte, so re-putting the SAME number with the trailing whitespace its own @pattern admits silently discards the phone-number verification

_Filed: 2026-12-12T13:41:48Z_
_Operation: PutContactInformation | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `66af6aa07df56511ed59e1dad96c33d71897a950`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`PutContactInformation` stores the submitted `ContactInformation` verbatim, and the phone number inside it is then used as the IDENTITY KEY of the account's phone-number verification record: `Account::phone_number_verification_status` and `Account::current_phone_verification_mut` both honour a stored verification only while `verification.phone_number == self.primary_phone_number()`, compared as raw bytes.

The model's `ContactInformation$PhoneNumber` pattern is `^[+][\s0-9()-]+$` — `\s` is inside the repeated character class, so a value ending in whitespace (e.g. `"+12065550100 "`) is admitted by the boundary. That trailing whitespace is no part of the number the contact names, yet it makes the two strings unequal, so a put that re-stores the SAME number with a trailing space:

* drops a `VERIFIED` status back to `UNVERIFIED` on `GetContactInformation`, and
* makes `VerifyPhoneNumber` answer 409 `ConflictException` ("no one-time passcode is waiting to be submitted") for a passcode that IS still outstanding — the record is simply no longer reachable.

This contradicts the crate's own rule twice over. (1) The crate already recognises exactly this class of problem for the OTHER member whose modelled pattern admits surrounding whitespace: every email address it stores or compares goes through `normalized_email_address`, precisely so the question is "about the mailbox rather than about the bytes one caller happened to send". The phone number — which carries the same kind of pattern-admitted padding AND is the key an identity comparison is made on — skips that normalisation. (2) The crate's own test states the rule the code breaks: "A put that stores the SAME number again changes nothing about it: the contact is replaced, the number is not", and it asserts that a re-put even preserves an outstanding PENDING passcode — but only for a byte-identical re-put.

## Evidence

The write that stores the number raw — services/service-com-amazonaws-account-account/src/ops/put_contact_information.rs:223-227:
```
        // One primary contact per account: the put replaces the whole structure,
        // so a member the request leaves out is absent afterwards rather than
        // carried over from an earlier put or from the contact the record was
        // created with.
        account.contact_information = input.contact_information;
```

The byte-for-byte identity comparison that key then drives — services/service-com-amazonaws-account-account/src/state.rs:1250-1258:
```
    pub fn phone_number_verification_status(&self) -> &'static str {
        let phone_number = self.primary_phone_number();
        match &self.phone_verification {
            Some(verification) if verification.phone_number == phone_number => {
                verification.state.as_wire()
            }
            _ => UNVERIFIED_PHONE_NUMBER,
        }
    }
```
and services/service-com-amazonaws-account-account/src/state.rs:1263-1268:
```
    pub fn current_phone_verification_mut(&mut self) -> Option<&mut PhoneNumberVerification> {
        let phone_number = self.primary_phone_number().to_string();
        self.phone_verification
            .as_mut()
            .filter(|verification| verification.phone_number == phone_number)
    }
```

The model admits the padding. `smithy_query(query="shape", shape="ContactInformation")`:
```
"PhoneNumber": {"target": "ContactInformationPhoneNumber", "required": true,
  "length": {"min": 1, "max": 20}, "pattern": "^[+][\\s0-9()-]+$", ...}
```
(`\s` sits inside `[\s0-9()-]+`, so `"+12065550100 "` matches and is 13 characters.)

The SIBLING rule this path skips — services/service-com-amazonaws-account-account/src/state.rs:1913-1921 (`normalized_email_address` doc):
```
/// The expression this service's model declares for an email address wraps the
/// address itself in optional whitespace (`^[\s]*…[\s]*$`), so a submitted
/// value may carry whitespace on either side of the mailbox it names — and that
/// whitespace is no part of the mailbox: padding an address with it names the
/// same mailbox as the address alone. Two values differing only in it are
/// therefore ONE address, and every address this service stores or compares is
/// the normalised one, which is what keeps the question of whether an address
/// is already in use a question about the mailbox rather than about the bytes
/// one caller happened to send.
```
and the sibling write that applies it — services/service-com-amazonaws-account-account/src/ops/put_alternate_contact.rs:217-225:
```
        // The address is stored as the MAILBOX it names: `EmailAddress`'s own
        // modelled expression wraps the address in optional whitespace, which
        // the boundary already admitted and which is no part of that mailbox,
        // so what this record carries is the normalised address
        // (`state::normalized_email_address`) ...
        let email_address =
            crate::state::normalized_email_address(&input.email_address).to_string();
```
(`StartPrimaryEmailUpdate` / `AcceptPrimaryEmailUpdate` apply the same normalisation via `crate::state::validated_email_address`.)

The crate's own test states the rule that breaks — services/service-com-amazonaws-account-account/tests/all/phone_number_verification.rs:499-500:
```
    // A put that stores the SAME number again changes nothing about it: the
    // contact is replaced, the number is not.
```
and it goes on (lines 514-525) to assert that a re-put of the same number leaves an outstanding passcode usable:
```
    assert_reported_status("the same number rewritten while PENDING", &emulator, json!({}), PENDING)
        .await;
    let verified = emulator.verify_phone_number(json!({"Otp": passcode})).await;
    assert_status("the same number rewritten while PENDING", &verified, VERIFIED);
```
Every row of that test uses a byte-identical re-put (`contact_with(second)`), so no existing test covers the pattern-admitted padded form.

## Steps to Reproduce

1. POST /putContactInformation with a complete ContactInformation whose "PhoneNumber" is "+12065550100" (AccountId omitted, so the call lands on the caller's own account) — 200.
2. POST /sendPhoneNumberVerification with {} — 200, Status "PENDING". Read the minted passcode out of the store (as tests/all/phone_number_verification.rs does via service_state).
3. POST /verifyPhoneNumber with {"Otp": <that passcode>} — 200, Status "VERIFIED". POST /getContactInformation confirms VerificationStatus "VERIFIED".
4. POST /putContactInformation again with the identical body except "PhoneNumber": "+12065550100 " (one trailing space — admitted by the modelled pattern ^[+][\s0-9()-]+$ and inside @length(max: 20)) — 200.
5. POST /getContactInformation: VerificationStatus is now "UNVERIFIED" even though the number in the contact is the same number, because state.rs:1253 compares the two strings byte-for-byte.
6. Repeat steps 1-2 only (stop at PENDING), then do step 4, then POST /verifyPhoneNumber with the still-outstanding passcode: it answers 409 ConflictException "no one-time passcode is waiting to be submitted" instead of verifying, contradicting the same-number re-put assertion at tests/all/phone_number_verification.rs:514-525.
