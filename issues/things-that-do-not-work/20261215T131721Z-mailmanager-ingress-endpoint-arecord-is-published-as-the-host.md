Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mailmanager.address-list-gated-traffic-policy-admits-only-listed-recipients mailmanager.authenticated-ingress-point-archives-the-delivered-message mailmanager.traffic-policy-deny-rejects-rcpt-to-a-matching-recipient
Issue-Shape-Id: com.amazonaws.mailmanager#MailManagerSvc
Issue-Key: mailmanager.address-list-gated-traffic-policy-admits-only-listed-recipients|_recipient_reply#21|EgressRefused|with smtplib.SMTP(host, port, timeout=30) as session:
Issue-Key: mailmanager.authenticated-ingress-point-archives-the-delivered-message|_deliver#17|EgressRefused|with smtplib.SMTP(host, port, timeout=30) as smtp:
Issue-Key: mailmanager.traffic-policy-deny-rejects-rcpt-to-a-matching-recipient|_rcpt#15|EgressRefused|with smtplib.SMTP(host, port, timeout=30) as smtp:
Issue-Finder-Service: com.amazonaws.mailmanager#MailManagerSvc
Issue-Trace-Services: com.amazonaws.mailmanager#MailManagerSvc
Issue-Commit: d7c3b904e1cf7bba5f29feba7e4418b70f88625c

# Ingress endpoint ARecord is published as the host machine's internal DNS name, not an address the caller can reach

> _Note: this issue was identified against the code base at commit `d7c3b904e1cf7bba5f29feba7e4418b70f88625c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIngressPoint

## Description
Cause 1 of 1: the `ARecord` an ingress endpoint publishes names a host that is not the endpoint the caller reached the emulator at, so the SMTP data plane cannot be dialled at the address the control plane hands out. Failing check ids: mailmanager.address-list-gated-traffic-policy-admits-only-listed-recipients, mailmanager.authenticated-ingress-point-archives-the-delivered-message, mailmanager.traffic-policy-deny-rejects-rcpt-to-a-matching-recipient.

AWS: Smithy — GetIngressPoint output member `ARecord` (target `IngressPointARecord`) is documented as "The DNS A Record that identifies your ingress endpoint. Configure your DNS Mail Exchange (MX) record with this value to route emails to Mail Manager." Its entire contract is that the value is RESOLVED and then DIALLED by a sender once `Status` is `ACTIVE`: a client reads it off GetIngressPoint, points its MX record at it, opens an SMTP submission session on it (port 587 with STARTTLS for an `AUTH` ingress point) and the rule set / traffic policy attached to that endpoint then decide the delivery. CreateIngressPoint/GetIngressPoint themselves model no error for this; the requirement is that the published value addresses the endpoint that was just provisioned. In this emulator the same rule is written down in the service's own module header (services/service-com-amazonaws-mailmanager-mailmanagersvc/src/state/ingress_plane.rs): "an address a service PUBLISHES for a wire protocol is an address this emulator ANSWERS that protocol on, reachable by a client that runs outside this process."

Emulator: all control-plane calls succeed — CreateArchive / CreateRuleSet / CreateTrafficPolicy / CreateAddressList / CreateIngressPoint return, and GetIngressPoint reaches `Status: ACTIVE` and returns an `ARecord`. But the host half of that `ARecord` is the host machine's own internal DNS name rather than the address the provisioning request reached the emulator at: every one of the three checks fails the moment it tries to use the published value, with `CapabilityNotOffered: the target serves no address for ip-10-0-167-205.us-west-2.compute.internal` / `simparity.egress.EgressRefused: egress refused: 'ip-10-0-167-205.us-west-2.compute.internal' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on`. (`ip-10-0-167-205.us-west-2.compute.internal` is this one run's machine name — the defect is the CLASS of host published, namely a name that is not the emulator endpoint the caller is reached on; the literal label is not part of the requirement.) Nothing downstream of that point is exercised: no SMTP session is opened, so the archive hop, the traffic-policy DENY refusal and the address-list gate are all unreached.

Why: a client that does exactly what the documentation says — read `ARecord`, resolve it, submit mail to it — cannot reach the ingress endpoint at all. The endpoint reports `ACTIVE`, which asserts it is ready to receive mail, while the only address it gives out resolves to somewhere the client is not permitted or able to dial. Every downstream Mail Manager behaviour that depends on actually delivering a message (archiving via an `Archive` rule action, traffic-policy ALLOW/DENY evaluation, address-list membership gating, SMTP AUTH) is unusable through the public contract.

Fix: the ingress endpoint's address publication — `crate::state::ingress_plane::ensure_ingress_plane`, where the socket's published authority is computed, and the shared reading it calls (`service_common::data_plane_addressing::published_listener_authority` / `published_authority_of` / `listener_authority`). The published host must be an address the provisioning caller can route to and that this socket accepts a connection at — the address the caller reached the emulator's control plane at (or loopback), with the listener's own port — never the machine's hostname. GetIngressPoint/CreateIngressPoint handlers themselves need no change beyond consuming the corrected value.

Traces: all three failing checks below. Code sites: services/service-com-amazonaws-mailmanager-mailmanagersvc/src/ops/create_ingress_point.rs:220-235 (calls `ensure_ingress_plane` and stores `a_record`), services/service-com-amazonaws-mailmanager-mailmanagersvc/src/state/ingress_plane.rs:141-186 (computes and publishes the authority), services/common/src/data_plane_addressing.rs:359-415 (`published_listener_authority` / `published_authority_of`).

## Evidence
Expected (AWS): GetIngressPoint on an `ACTIVE` ingress point returns an `ARecord` whose host resolves to, and accepts an SMTP connection from, the client that read it; the client then submits on port 587 (EHLO / STARTTLS / EHLO / AUTH with the IngressPointId as username and the configured SmtpPassword) and the endpoint answers 250 for an allowed RCPT TO and `550 5.7.1 Delivery not authorized, message refused` for one the traffic policy denies.

Actual (emulator): GetIngressPoint reports `Status: ACTIVE` and returns an `ARecord` whose host is the emulator host machine's internal DNS name (observed this run as `ip-10-0-167-205.us-west-2.compute.internal`), not the endpoint the caller reached the emulator on. Dialling it fails before any SMTP byte is exchanged:
  CapabilityNotOffered: the target serves no address for ip-10-0-167-205.us-west-2.compute.internal
  File "egress.py", line 367, in _hook / refuse(host, endpoint_host)
  simparity.egress.EgressRefused: egress refused: 'ip-10-0-167-205.us-west-2.compute.internal' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

Identical failure in all three ingress-delivery checks, each immediately after `_wait_active()` returned `ARecord` from GetIngressPoint. Consequently unverified (never reached): archived row Subject/From/To and GetArchiveMessageContent body, the 550 5.7.1 refusal text, and the 250 positive controls.

## Steps to Reproduce
1. CreateRuleSet with one rule (e.g. `Actions: [{Drop: {}}]`, or `[{Archive: {TargetArchive: <archive-id>}}]`).
2. CreateTrafficPolicy with `DefaultAction: ALLOW` and no statements.
3. CreateIngressPoint with `Type: AUTH`, the rule set and traffic policy above, `IngressPointConfiguration: {SmtpPassword: "<password>"}`, `TlsPolicy: FIPS`.
4. Poll GetIngressPoint until `Status == ACTIVE` and read `ARecord`.
5. Observe that the host part of `ARecord` is the emulator host machine's own DNS name rather than the address the GetIngressPoint/CreateIngressPoint call was made to; resolving and dialling it from the client does not reach the emulator (egress refusal / unreachable host), so no SMTP submission on port 587 is possible.
