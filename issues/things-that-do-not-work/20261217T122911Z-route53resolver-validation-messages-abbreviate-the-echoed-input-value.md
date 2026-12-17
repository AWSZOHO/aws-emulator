Issue-Source: trace-sweep-divergence
Issue-Trace: route53resolver-associate-firewall-rule-group-tag-value-length-bound
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53resolver-associate-firewall-rule-group-tag-value-length-bound route53resolver-put-resolver-rule-policy-document-length-bound route53resolver-query-log-config-policy-arn-and-document-length-edges route53resolver-update-resolver-endpoint-ip-address-count-bound
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver|AssociateFirewallRuleGroup|4xx->4xx|$.message
Issue-Key: route53resolver|PutResolverRulePolicy|4xx->4xx|$.message
Issue-Key: route53resolver|PutResolverQueryLogConfigPolicy|4xx->4xx|$.message
Issue-Key: route53resolver|UpdateResolverEndpoint|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 605bab79fa2006255a57bf0bf551c42fad8be581

# route53resolver validation messages abbreviate the echoed input value instead of reproducing it

> _Note: this issue was identified against the code base at commit `605bab79fa2006255a57bf0bf551c42fad8be581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateFirewallRuleGroup

## Description
SHARED FAULT: Route 53 Resolver's `ValidationException` message quotes the rejected input value IN FULL — `1 validation error detected: Value '<the whole supplied value>' at '<member path>' failed to satisfy constraint: <constraint clause>`. The emulator instead abbreviates the quoted value once it is long: it emits the first ~256 characters, then the literal marker `... [<N> bytes]`, then continues the message. The fixed text of the message and the member path are right; the echoed value — which is the part that tells the caller WHICH input was rejected — is not what AWS serves. FOUR causes, one per operation/member where the corpus exercises an over-long or multi-element value; all four must be closed.

Cause 1 of 4 — AssociateFirewallRuleGroup, member `tags.<n>.member.value`.
AWS: Smithy: Tag.Value is length-bounded (tag values max 256); a 257-character value is refused with HTTP 400 `ValidationException` and message `1 validation error detected: Value '<the full 257-character value>' at 'tags.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 256`. Fixed text: `1 validation error detected: Value '`, `' at '`, `' failed to satisfy constraint: Member must have length less than or equal to 256`. Variable parts: the complete value from the request, and the member path including the 1-based tag index.
Emulator: identical status, code, path and constraint clause, but the quoted value is cut after 256 characters and suffixed `... [257 bytes]`.
Why: a client logging or asserting on the message cannot recover the rejected value, and the byte-count marker is emulator-authored text that appears nowhere in AWS's wire format.
Fix: the shared validation-message formatter (the routine that renders the `Value '...'` clause) — it must not apply a display-truncation budget to the echoed value; no operation handler should see a truncated value.
Traces: route53resolver-associate-firewall-rule-group-tag-value-length-bound#task#3.

Cause 2 of 4 — PutResolverRulePolicy, member carrying the resolver-rule policy document.
AWS: recorded behavior only for the exact wording: HTTP 400 `ValidationException` whose message quotes the ENTIRE submitted policy document (an over-long JSON policy, space-padded past the documented maximum) inside `Value '...'`, followed by `at '<member>' failed to satisfy constraint: <length clause>`.
Emulator: `$.message` diverges from the recorded message for the same request (status and code agree). The divergence is in the same `$.message` key and the same class of input — a single value far longer than the formatter's echo budget — as cause 1.
Why: the caller cannot tell which document was rejected; a message comparison against AWS fails.
Fix: PutResolverRulePolicy's input validation plus the shared validation-message formatter named in cause 1.
Traces: route53resolver-put-resolver-rule-policy-document-length-bound#task#2.

Cause 3 of 4 — PutResolverQueryLogConfigPolicy, member carrying the query-log-config policy document.
AWS: recorded behavior only: HTTP 400 `ValidationException` quoting the entire submitted policy document in `Value '...'` before the member path and the length-constraint clause.
Emulator: `$.message` diverges from the recorded message for the same request; same key, same long-single-value class as causes 1 and 2.
Why: as cause 2.
Fix: PutResolverQueryLogConfigPolicy's input validation plus the shared formatter.
Traces: route53resolver-query-log-config-policy-arn-and-document-length-edges#task#6.

Cause 4 of 4 — UpdateResolverEndpoint, member `updateIpAddresses` (the rejected value is a LIST, not a string).
AWS: recorded behavior only: HTTP 400 `ValidationException` whose message renders the whole submitted list inside `Value '...'` as a bracketed sequence of `UpdateIpAddress(ipId=<ipId>, ipv6=<ipv6>)` elements — one element per entry, in request order, comma-and-space separated — before `at '<member>' failed to satisfy constraint: ...`. Fixed text: the `UpdateIpAddress(ipId=`, `, ipv6=`, `)` element frame and the surrounding clause; variable parts: every ipId and address taken from the request.
Emulator: `$.message` diverges from the recorded message for the same request; it does not reproduce the full per-element rendering.
Why: the message is the only place the caller learns which list was rejected, and the element rendering is part of AWS's wire contract for this error class.
Fix: UpdateResolverEndpoint's input validation and the shared formatter's list-rendering path, which must emit the element form above rather than an abbreviated or differently-shaped rendering.
Traces: route53resolver-update-resolver-endpoint-ip-address-count-bound#task#2.

Note: the detail payload for causes 2–4 records the recorded (expected) message and flags `$.message` as a value_mismatch; the emulator's rendering for those three is reported only as differing, so the truncation mechanism is stated from cause 1's explicit `... [257 bytes]` marker. Hypothesis: all four share that one echo budget in the formatter.

## Evidence
All four are HTTP 400 / ValidationException with the status and error code matching; the divergence key is `$.message` in every case.
- route53resolver-associate-firewall-rule-group-tag-value-length-bound#task#3: expected "1 validation error detected: Value '<257 'v' characters>' at 'tags.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 256"; actual the same message with the value cut after 256 characters and the literal suffix "... [257 bytes]" inserted before the closing quote.
- route53resolver-put-resolver-rule-policy-document-length-bound#task#2: expected message quotes the full over-long policy document (JSON beginning {"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":["<account>"]},"Action":[route53resolver:GetResolverRule, ...]} and space-padded past the maximum); actual `$.message` differs.
- route53resolver-query-log-config-policy-arn-and-document-length-edges#task#6: expected message quotes the full over-long policy document (JSON beginning {"Version":"2012-10-17","Statement":[{"Sid":"ListOwnConfigs","Effect":"Allow","Action":["route53resolver:ListResolverQueryLogConfigs"],"Resource":"*"}] and space-padded); actual `$.message` differs.
- route53resolver-update-resolver-endpoint-ip-address-count-bound#task#2: expected "1 validation error detected: Value '[UpdateIpAddress(ipId=<id>, ipv6=<addr>), UpdateIpAddress(ipId=<id>, ipv6=<addr>), ...]' ..." rendering every submitted entry; actual `$.message` differs.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Representative: replay fixture `route53resolver-associate-firewall-rule-group-tag-value-length-bound`, step `task#3` — AssociateFirewallRuleGroup with a tag whose value is 257 characters.
3. Observe HTTP 400 ValidationException whose message quotes only the first 256 characters followed by "... [257 bytes]".
4. Replay each fixture#step in trace_ids and diff `$.message` against the recorded message: PutResolverRulePolicy / PutResolverQueryLogConfigPolicy with an over-long policy document, and UpdateResolverEndpoint with more than 20 UpdateIpAddresses entries.
