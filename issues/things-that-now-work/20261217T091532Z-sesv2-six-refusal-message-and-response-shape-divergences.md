Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sesv2.dedicated-ip-pool-create-over-50-tags-rejected sesv2.configuration-set-max-delivery-seconds-out-of-range-rejected sesv2.update-custom-verification-template-omitting-attributes-rejected sesv2.delivery-options-unknown-tls-policy-and-max-delivery-above-limit-rejected sesv2.custom-verification-template-reused-name-rejected-until-original-deleted sesv2.dedicated-ip-pool-standard-create-reads-back-each-member sesv2.require-tls-policy-set-by-put-carries-a-send-and-resets-on-a-later-put
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2.dedicated-ip-pool-create-over-50-tags-rejected|run#12|AssertionError|assert answer == ("BadRequestException", _TAG_RULE), (
Issue-Key: sesv2.configuration-set-max-delivery-seconds-out-of-range-rejected|run#3|AssertionError|assert refused == ("BadRequestException", expected), (
Issue-Key: sesv2.update-custom-verification-template-omitting-attributes-rejected|run#15|AssertionError|assert got == want, f"an update without FromEmailAddress answered {got!r}, expected {want!r}"
Issue-Key: sesv2.delivery-options-unknown-tls-policy-and-max-delivery-above-limit-rejected|run#11|AssertionError|assert got == want, f"an out-of-enum TlsPolicy was refused with {got!r}, expected {want!r}"
Issue-Key: sesv2.custom-verification-template-reused-name-rejected-until-original-deleted|run#11|AssertionError|assert got == want, f"a second create under a live name answered {got!r}, expected {want!r}"
Issue-Key: sesv2.dedicated-ip-pool-standard-create-reads-back-each-member|run#6|AssertionError|assert before == ("NotFoundException", f"Dedicated pool <{pool}> not found."), (
Issue-Key: sesv2.require-tls-policy-set-by-put-carries-a-send-and-resets-on-a-later-put|run#6|KeyError|fresh = sesv2.get_configuration_set(ConfigurationSetName=cset)["DeliveryOptions"]
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: e33768e7f8137b1a53394767b796b5d654444831

# sesv2: six refusal-message and response-shape divergences (tag-limit wording, validation-message prefix, enum ordering, AlreadyExists punctuation, pool not-found wording, GetConfigurationSet drops DeliveryOptions)

> _Note: this issue was identified against the code base at commit `e33768e7f8137b1a53394767b796b5d654444831`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConfigurationSet

## Description
This issue bundles 6 net-new causes; all six must be closed before submitting. Five are message-text divergences on refusals that otherwise have the right class and status; the sixth drops a whole response member.

Cause 1 of 6: the per-resource tag ceiling refusal is emulator-worded.
AWS: Smithy CreateDedicatedIpPool input Tags -> TagList; the ceiling is service-side (recorded behavior only): a create carrying 51 tags is refused HTTP 400 BadRequestException with the message 'Maximum of 50 user tags are allowed per resource, consider reducing the number of tags in the request'. That sentence is entirely fixed text - it names no tag, resource or count from the request, and it has no trailing period.
Emulator: refuses with the right class and status but the message 'A resource can have as many as 50 tags, got 51.' - different wording, and it interpolates the request's tag count, which AWS's text does not.
Why: clients and tests that match SES's documented tag-limit sentence (and operators reading the error) see text that exists nowhere in AWS.
Fix: the shared tag-list validation used by the resource-creating handlers - emit AWS's fixed sentence.
Traces: sesv2.dedicated-ip-pool-create-over-50-tags-rejected.

Cause 2 of 6: constraint-violation messages insert the offending value into AWS's fixed prefix.
AWS: SES's constraint refusals are '1 validation error detected: Value at '<member path>' failed to satisfy constraint: Member must <rule>'. Recorded behavior shows the prefix as 'Value at' with NO value interpolated: for CreateConfigurationSet with DeliveryOptions.MaxDeliverySeconds=299 (Smithy DeliveryOptions.MaxDeliverySeconds @range(min 300, max 50400)) the message is "1 validation error detected: Value at 'deliveryOptions.maxDeliverySeconds' failed to satisfy constraint: Member must have value greater than or equal to 300"; for UpdateCustomVerificationEmailTemplate omitting the @required FromEmailAddress it is "1 validation error detected: Value at 'fromEmailAddress' failed to satisfy constraint: Member must not be null". The fixed parts are the '1 validation error detected: Value at ' prefix, "' failed to satisfy constraint: Member must " and the rule clause; the only request-derived parts are the member path and the numeric bound.
Emulator: emits "Value '299' at 'deliveryOptions.maxDeliverySeconds' ..." and "Value null at 'fromEmailAddress' ..." - the rejected value is spliced into the prefix. Class (BadRequestException) and status (400) are right.
Why: any client matching or logging SES's validation sentence gets a different string for every rejected value, and a test fixture pinned to AWS's text never matches.
Fix: the shared constraint-validation message formatter - render the fixed 'Value at '<path>'' prefix without interpolating the offending value.
Traces: sesv2.configuration-set-max-delivery-seconds-out-of-range-rejected, sesv2.update-custom-verification-template-omitting-attributes-rejected.

Cause 3 of 6: the enum constraint message lists the allowed values in the wrong order.
AWS: Smithy TlsPolicy enum values are REQUIRE and OPTIONAL; recorded behavior for an out-of-enum TlsPolicy on PutConfigurationSetDeliveryOptions is "1 validation error detected: Value at 'tlsPolicy' failed to satisfy constraint: Member must satisfy enum value set: [OPTIONAL, REQUIRE]" - the bracketed set is fixed text in that order (alphabetical, not model order).
Emulator: emits the same sentence with '[REQUIRE, OPTIONAL]'.
Why: the enum set is part of the fixed message text; a client comparing the refusal (or a human reading it) sees a set AWS never prints.
Fix: the enum-constraint message formatter - order the rendered value set as AWS does.
Traces: sesv2.delivery-options-unknown-tls-policy-and-max-delivery-above-limit-rejected.

Cause 4 of 6: the custom-verification-template already-exists message carries a trailing period AWS does not.
AWS: Smithy CreateCustomVerificationEmailTemplate errors AlreadyExistsException(400); recorded message 'Custom verification email template <NAME> already exists' - fixed text 'Custom verification email template <' ... '> already exists' with the template name from the request, and NO terminating period.
Emulator: 'Custom verification email template <NAME> already exists.' - a trailing period.
Why: exact-match error handling against SES's text fails on the extra character.
Fix: the CreateCustomVerificationEmailTemplate handler's AlreadyExistsException message.
Traces: sesv2.custom-verification-template-reused-name-rejected-until-original-deleted.

Cause 5 of 6: GetDedicatedIps' not-found message is emulator-worded.
AWS: Smithy GetDedicatedIps GET /v2/email/dedicated-ips (PoolName httpQuery), errors BadRequestException(400), NotFoundException(404), TooManyRequestsException(429). Recorded behavior for a PoolName that names no pool: NotFoundException with the message 'Dedicated pool <NAME> not found.' - fixed text 'Dedicated pool <' ... '> not found.' with the requested pool name.
Emulator: NotFoundException with 'The requested pool <NAME> does not exist.'
Why: the code and status are right but the sentence is not SES's, so clients keying on the message (and the check that distinguishes a not-yet-created pool from an empty pool) diverge.
Fix: the GetDedicatedIps handler's NotFoundException message.
Traces: sesv2.dedicated-ip-pool-standard-create-reads-back-each-member.

Cause 6 of 6: GetConfigurationSet omits DeliveryOptions after PutConfigurationSetDeliveryOptions set it.
AWS: Smithy GetConfigurationSet output includes DeliveryOptions -> DeliveryOptions {TlsPolicy, SendingPoolName, MaxDeliverySeconds, SharedPoolDeliveryMode}; PutConfigurationSetDeliveryOptions PUT /v2/email/configuration-sets/{ConfigurationSetName}/delivery-options accepts TlsPolicy and MaxDeliverySeconds. Recorded behavior: after a put of TlsPolicy=REQUIRE, GetConfigurationSet reports DeliveryOptions with that TlsPolicy, and a later put resets it - the member is always present once the set has delivery options.
Emulator: GetConfigurationSet's body has no DeliveryOptions member at all after the put, so the client read raises KeyError: 'DeliveryOptions'.
Why: the only read-back of a configuration set's TLS policy and delivery window is missing, so a client cannot confirm the setting it just wrote and cannot implement read-modify-write over delivery options.
Fix: the GetConfigurationSet serializer/state read - project the stored delivery options onto the response (and have PutConfigurationSetDeliveryOptions persist them).
Traces: sesv2.require-tls-policy-set-by-put-carries-a-send-and-resets-on-a-later-put.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout.

Cause 1 - sesv2.dedicated-ip-pool-create-over-50-tags-rejected: AssertionError: 51 tags answered ('BadRequestException', 'A resource can have as many as 50 tags, got 51.'), expected BadRequestException 'Maximum of 50 user tags are allowed per resource, consider reducing the number of tags in the request'.

Cause 2 - sesv2.configuration-set-max-delivery-seconds-out-of-range-rejected: AssertionError: MaxDeliverySeconds=299 was answered ('BadRequestException', "1 validation error detected: Value '299' at 'deliveryOptions.maxDeliverySeconds' failed to satisfy constraint: Member must have value greater than or equal to 300"); expected "1 validation error detected: Value at 'deliveryOptions.maxDeliverySeconds' failed to satisfy constraint: Member must have value greater than or equal to 300". sesv2.update-custom-verification-template-omitting-attributes-rejected: AssertionError: an update without FromEmailAddress answered ('BadRequestException', "1 validation error detected: Value null at 'fromEmailAddress' failed to satisfy constraint: Member must not be null"), expected "1 validation error detected: Value at 'fromEmailAddress' failed to satisfy constraint: Member must not be null".

Cause 3 - sesv2.delivery-options-unknown-tls-policy-and-max-delivery-above-limit-rejected: AssertionError: an out-of-enum TlsPolicy was refused with ('BadRequestException', "...Member must satisfy enum value set: [REQUIRE, OPTIONAL]"), expected "...Member must satisfy enum value set: [OPTIONAL, REQUIRE]".

Cause 4 - sesv2.custom-verification-template-reused-name-rejected-until-original-deleted: AssertionError: a second create under a live name answered ('AlreadyExistsException', 'Custom verification email template <NAME> already exists.'), expected ('AlreadyExistsException', 'Custom verification email template <NAME> already exists').

Cause 5 - sesv2.dedicated-ip-pool-standard-create-reads-back-each-member: AssertionError: GetDedicatedIps on a pool not yet created answered ('NotFoundException', 'The requested pool <NAME> does not exist.'), expected ('NotFoundException', 'Dedicated pool <NAME> not found.').

Cause 6 - sesv2.require-tls-policy-set-by-put-carries-a-send-and-resets-on-a-later-put: KeyError: 'DeliveryOptions' raised on sesv2.get_configuration_set(...)['DeliveryOptions'] after PutConfigurationSetDeliveryOptions(TlsPolicy='REQUIRE').

(The NAME tokens above are per-run generated names; only the surrounding fixed text and the member paths are the requirement.)

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1; re-replay the check ids in trace_ids.
2. Cause 1: CreateDedicatedIpPool with 51 tags -> expect 400 BadRequestException 'Maximum of 50 user tags are allowed per resource, consider reducing the number of tags in the request'.
3. Cause 2: CreateConfigurationSet with DeliveryOptions.MaxDeliverySeconds=299 (SDK parameter validation off) -> expect the message with the 'Value at '<path>'' prefix and no interpolated value; UpdateCustomVerificationEmailTemplate omitting FromEmailAddress -> expect "Value at 'fromEmailAddress' ... Member must not be null".
4. Cause 3: PutConfigurationSetDeliveryOptions with an out-of-enum TlsPolicy -> expect the enum set rendered '[OPTIONAL, REQUIRE]'.
5. Cause 4: CreateCustomVerificationEmailTemplate twice under one name -> expect 400 AlreadyExistsException 'Custom verification email template <name> already exists' with no trailing period.
6. Cause 5: GetDedicatedIps(PoolName=<never created>) -> expect 404 NotFoundException 'Dedicated pool <name> not found.'
7. Cause 6: CreateConfigurationSet, PutConfigurationSetDeliveryOptions(TlsPolicy='REQUIRE'), then GetConfigurationSet -> the response must carry DeliveryOptions with TlsPolicy REQUIRE, and a later put must reset it.
