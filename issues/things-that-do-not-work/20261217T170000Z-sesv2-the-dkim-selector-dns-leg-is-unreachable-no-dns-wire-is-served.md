Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sesv2.dkim-selectors-chain-to-one-txt-per-minted-token-and-a-never-minted-token-is-nxdomain
Issue-Key: sesv2.dkim-selectors-chain-to-one-txt-per-minted-token-and-a-never-minted-token-is-nxdomain|_until#28|Timeout|time.sleep(2)
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: e33768e7f8137b1a53394767b796b5d654444831

# sesv2: the DKIM selector DNS leg reaches no verdict — a client outside this process cannot resolve `<token>._domainkey.<domain>` at all, because the emulator serves no DNS wire

> _Split out of `issues/things-that-now-work/20261217T091532Z-sesv2-an-aws-ses-configurationset-stack-always-reaches.md`, whose cause 1 (the `AWS::SES::ConfigurationSet` stack rolling back) is fixed. This report carries the one replay key that does NOT pass, re-filed here so it is not recorded as working. Everything below is what that fix established about it; a later fixer starts from here rather than from scratch._

## Operation
GetEmailIdentity

## Description
AWS: recorded behaviour only. After `CreateEmailIdentity` on a domain, `GetEmailIdentity`
reports `DkimAttributes.Tokens` (three tokens) beside `DkimAttributes.SigningHostedZone`, and a
client then RESOLVES `<token>._domainkey.<domain>` for each token — expecting exactly one record
per minted token — and a selector token that was never minted, expecting `NXDOMAIN` (RCODE 3).

Emulator: the control-plane half is served. `GetEmailIdentity` reports the three tokens and the
signing zone (`services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/state/email_identities.rs`,
pinned by `tests/all/email_identity_signing_hosted_zone.rs` and
`tests/all/email_identity_dkim_attributes.rs`), and the in-process authoritative plane answers a
name of a public hosted zone of the account — the chased `CNAME`, and `NXDOMAIN` with the zone's
`SOA` for a name the zone does not carry (`services/common/src/authoritative_dns.rs`, exercised by
`services/service-com-amazonaws-route53-awsdnsv20130401/tests/all/dns_answers.rs`). What is missing
is the WIRE: no socket in this repository speaks DNS, so a resolver outside this process has
nothing to ask, and the check spends its whole 60 s budget in its poll loop
(`Error: Check timed out after 60.0s`) without reaching a single assertion.

Why it is BLOCKED, and on what — the SAME missing core capability as
`20261118T090000Z-route53-the-authoritative-dns-plane-is-unreachable-no-dns-wire-is-served.md`,
which states it for the hosted-zone delegation: a service crate may not open a socket of its own,
and the core listener API offers only stream sockets on ephemeral ports —
`vendor/server/src/listeners.rs` exposes `tcp` (:204), `tcp_with_idle` (:213), `tcp_plaintext`
(:230) and `http` (:381), each bound through `bind_std`/`bind_tokio` (:67-107). A resolver reaches
a name server by DATAGRAM on port 53, and a name carries no port at all, so neither half is
reachable from a service crate today.

The required core change, stated so a maintainer can make it: a datagram entry point on
`emulator_server::Listeners` (a `udp(handler)` beside `tcp`, handing each received datagram to a
handler and answering from the same socket), plus a way for such a listener to take the protocol's
well-known port and to be the resolver a client of this emulator asks. With that in place this
check needs only the record set a client publishes for the tokens to be answered out of the zone
the account holds, which the in-process plane already does.

What is NOT missing, so it is not retried: the tokens, the signing zone, the record set SES looks
for (`src/state/dkim_publication.rs`, which completes the identity's verification from the CNAMEs
published in the account's own Route 53 zone — see
`core/router/tests/all/sesv2_domain_identity_dkim_publication.rs`) are all served already.

Traces: sesv2.dkim-selectors-chain-to-one-txt-per-minted-token-and-a-never-minted-token-is-nxdomain.

## Evidence
Replay of the parent issue's 2 units after its fix: 1 passed (cause 1, the configuration-set
stack, now `CREATE_COMPLETE`), 1 failed, and the key above is still open. `other_causes` was
empty, so the parent fix caused nothing here.

    Check timed out after 60.0s

Expected: each of the three `DkimAttributes.Tokens` resolving to exactly one record under its
selector, and a never-minted selector answering RCODE 3 (NXDOMAIN), inside the budget.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. `CreateEmailIdentity` on a domain, then `GetEmailIdentity` and read `DkimAttributes.Tokens`
   and `DkimAttributes.SigningHostedZone` — both are served.
3. From a client in the environment, resolve `<token>._domainkey.<domain>` for each token, and a
   selector token that was never minted.
4. Observe that no DNS query of that client can reach this emulator at all, so neither the one
   record per minted token nor the NXDOMAIN for the never-minted one is ever observed.
5. Replay the check id in Issue-Trace-Ids.
