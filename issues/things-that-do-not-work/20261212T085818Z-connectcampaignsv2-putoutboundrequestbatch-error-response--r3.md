Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 61c3cb990cdcd096760cedda8f9d66c7bbbe2e41

# The double-encoded refusal body is built by raw interpolation, so a refused value carrying a quote, backslash or newline produces a `message` that is not a JSON document

_Filed: 2026-12-12T08:58:18Z_
_Operation: PutOutboundRequestBatch | Class: error-response_

> _Note: this issue was identified against the code base at commit `61c3cb990cdcd096760cedda8f9d66c7bbbe2e41`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`PutOutboundRequestBatch` is the one operation whose `ValidationException` body this crate double-encodes: the whole framework clause is nested inside a `{ "message": … }` JSON document. The nesting is done by string interpolation with NO escaping of the nested text, while the nested text contains the caller's own rejected value, echoed verbatim.

`ClientToken` is a plain string whose `@pattern` `^[a-zA-Z0-9_\-.]*$` is what rejects a bad value, so the refusal path is reached precisely by values the JSON body can carry but the pattern forbids — including `"`, `\` and a raw newline. For such a value the clause reads `Value 'bad"token' at 'outboundRequests.1.member.clientToken' failed to satisfy …`, and `in_json_document` wraps it into

    { "message": "1 validation error detected: Value 'bad"token' at 'outboundRequests.1.member.clientToken' failed to satisfy constraint: …" }

The protocol serializer then escapes the whole message once, so the value a client reads out of `Error.Message` is that text literally — an unterminated JSON string. A client that json-decodes `Error.Message` (which this module states is how the clause is reached on this path) fails instead of reaching the clause. A submitted backslash is worse than a failure: `'a\b'` decodes as a backspace, so the clause silently reports a value the caller never sent; a submitted raw newline puts an unescaped control character inside a JSON string.

This is NOT the already-fixed envelope-KEYING gap (20261129T103809Z, the envelope was keyed on the `outboundRequests` member so an `id` refusal arrived bare) nor the already-fixed sensitive-attribute-key echo (20261210T025214Z, `--r2`): the envelope is now keyed on the operation and the sensitive key is withheld, and this is about how the text inside that envelope is assembled.

## Evidence

The code that builds the envelope — `services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/service/validation.rs:193-195`:

    pub fn in_json_document(message: &str) -> String {
        format!("{{ \"message\": \"{message}\" }}")
    }

The rule the same module states for it — `src/service/validation.rs:186-192`:

    /// `PutOutboundRequestBatch` is the one operation whose validation failures carry this
    /// envelope — all of them, whichever member of its input failed — so a client reading any
    /// refusal of that operation decodes `Error.Message` to reach the clause.
    …
    /// The response this travels in is encoded by the protocol's own serializer, which escapes
    /// the whole message, so the document reaches a client exactly as AWS sends one.

And the handler that relies on it — `src/ops/put_outbound_request_batch.rs:200-205`:

                    // Worded by this service's validation layer, which is also what
                    // nests this operation's clause in the JSON document its refusal
                    // body is double-encoded in (see `crate::service::validation`), so
                    // a client decodes `Error.Message` the same way whichever layer
                    // refused the batch.
                    message,

That the clause echoes the caller's value verbatim for this very member is pinned by the module's own unit test — `src/service/validation.rs:328-333`, whose row `("outboundRequests.1.member.clientToken", false)` means the value is echoed, not elided — and by `tests/all/validation_refusal_wording.rs:481-487`, which expects the clause at `outboundRequests.1.member.clientToken` inside the document.

That the offending character class is untested: every existing refusal fixture uses quote-free text — `tests/all/validation_refusal_wording.rs:142` (`"clientToken": "bad token! not allowed"`), `:500` (`"also bad!"`), and the character table in `tests/all/instance_onboarding_tags_and_outbound_requests.rs:996-1014` spans only space, slash, plus and colon (`("a space", "token with space".to_string(), 400)`, `("a slash", …)`, `("a plus", …)`, `("a colon", …)`). No row carries `"`, `\` or a control character, so escaping the nested text leaves every existing expectation — including the ones built through the crate's own `in_json_document` in `tests/all/attribute_map_keys.rs:251,253,734` — byte-for-byte unchanged.

## Steps to Reproduce

1. Onboard a Connect instance and create a campaign (StartInstanceOnboardingJob, then CreateCampaign).
2. PUT /v2/campaigns/{id}/outbound-requests with body {"outboundRequests":[{"clientToken":"bad\"token","expirationTime":"2030-01-01T00:00:00Z","channelSubtypeParameters":{"telephony":{"destinationPhoneNumber":"+15555550100","attributes":{}}}}]} — a well-formed JSON body whose clientToken carries one double-quote character, which ClientToken's @pattern forbids.
3. Observe the 400 ValidationException. Its `message` member is `{ "message": "1 validation error detected: Value 'bad"token' at 'outboundRequests.1.member.clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_\\-.]* " }` — the inner document's string is terminated early by the echoed quote.
4. json.loads(error["Message"]) (the documented way to reach the clause on this path, per src/service/validation.rs:186-192) raises instead of yielding the clause.
5. Repeat with "clientToken": "a\\b" (a literal backslash) and with "clientToken": "a\nb" (a literal newline): the first decodes to a backspace, so the clause reports a value the caller never sent; the second puts a raw control character inside a JSON string.
