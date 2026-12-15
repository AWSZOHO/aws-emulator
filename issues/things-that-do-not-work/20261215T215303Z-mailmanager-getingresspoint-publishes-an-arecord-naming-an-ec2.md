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
Issue-Commit: 1d98fbe1e6db24777f2d645d2e5a20487170bb3c

# mailmanager: GetIngressPoint publishes an ARecord naming an EC2-internal host (ip-10-0-113-214.us-west-2.compute.internal) the emulator does not serve, so no SMTP ingress check can reach the ingress point

> _Note: this issue was identified against the code base at commit `1d98fbe1e6db24777f2d645d2e5a20487170bb3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIngressPoint

## Description
Cause 1 of 1: the ARecord an ingress point publishes is not an address the emulator answers on, so the whole Mail Manager ingress data plane is unreachable.

AWS: Smithy (com-amazonaws-mailmanager-mailmanagersvc) models GetIngressPointResponse.ARecord : IngressPointARecord, documented as "The DNS A Record that identifies your ingress endpoint. Configure your DNS Mail Exchange (MX) record with this value to route emails to Mail Manager." The contract is therefore that once GetIngressPoint reports Status = ACTIVE, the value in ARecord is a resolvable host that terminates the ingress endpoint's SMTP submission listener (port 587, STARTTLS + AUTH with the ingress point id as username and the configured SmtpPassword). CreateIngressPoint is the operation that provisions that endpoint and GetIngressPoint is the operation that publishes its address; neither the model nor the recordings constrain the hostname's *text*, only that the name the service hands back is the name the service is reachable at.

Emulator: GetIngressPoint settles the ingress point to ACTIVE and hands back ARecord = `ip-10-0-113-214.us-west-2.compute.internal` — the emulator host's own EC2 private-DNS name, not the endpoint it is reached on. Every check that then opens an SMTP session against the published record is refused before a byte is sent:

  CapabilityNotOffered: the target serves no address for ip-10-0-113-214.us-west-2.compute.internal
  simparity.egress.EgressRefused: egress refused: 'ip-10-0-113-214.us-west-2.compute.internal' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

The host came straight out of the emulator's own GetIngressPoint response, so this is the emulator announcing an address other than the one it serves. Note the shape of the leaked value: it is derived from the machine the emulator happens to be running on (private IPv4 interpolated into a regional `compute.internal` suffix), i.e. host environment leakage rather than a modelled endpoint. The specific octets and region in that one recording are a per-environment value, not part of the requirement; the requirement is that ARecord names the endpoint the emulator serves.

Why: a client does exactly what the documentation says — read ARecord, point mail at it — and gets a name that either does not resolve or resolves to something that is not Mail Manager. Nothing downstream of ingress can be exercised: traffic-policy ALLOW/DENY evaluation at RCPT TO, address-list membership gating, and rule-set Archive delivery are all unobservable, because the SMTP transaction that would drive them can never be opened. The three failing checks are not three independent defects; they are three different ingress behaviours all blocked at the same published-address step.

Fix: the mailmanager ingress-point component — CreateIngressPoint's provisioning of the endpoint and the state it records for it, and GetIngressPoint's serialization of ARecord. ARecord must be derived from the endpoint the emulator is actually reached on (the listener's advertised authority) rather than from the host machine's interface/private-DNS name, and the ingress point must only report Status = ACTIVE once an SMTP submission listener is actually accepting on that address. The SMTP ingress listener itself (AUTH/STARTTLS on 587, traffic-policy evaluation at RCPT TO, rule-set action dispatch into the archive) is the downstream work this unblocks.

Traces: mailmanager.address-list-gated-traffic-policy-admits-only-listed-recipients, mailmanager.authenticated-ingress-point-archives-the-delivered-message, mailmanager.traffic-policy-deny-rejects-rcpt-to-a-matching-recipient.

## Evidence
Expected (AWS): CreateIngressPoint(Type=AUTH, RuleSetId, TrafficPolicyId, IngressPointConfiguration={SmtpPassword}) provisions an endpoint; GetIngressPoint polls PROVISIONING/UPDATING -> ACTIVE and returns ARecord = a resolvable host that terminates the ingress point's SMTP submission listener. smtplib.SMTP(ARecord, 587) -> EHLO/STARTTLS/EHLO/AUTH(ingress_point_id, SmtpPassword) succeeds; RCPT TO an allowed recipient answers 250, RCPT TO a denied/unlisted recipient answers 550 with the documented 5.7.1 text, and a message delivered through an Archive rule-set action becomes searchable via StartArchiveSearch/GetArchiveSearchResults.

Actual (emulator): GetIngressPoint reports Status=ACTIVE with ARecord = 'ip-10-0-113-214.us-west-2.compute.internal' — the emulator host's EC2 private-DNS name, which is not the endpoint under test (127.0.0.1). The first attempt to contact the published record is refused by the harness before any SMTP bytes flow:

  CapabilityNotOffered: the target serves no address for ip-10-0-113-214.us-west-2.compute.internal
  File "egress.py", line 367, in _hook
    refuse(host, endpoint_host)
  File "egress.py", line 317, in refuse
    raise EgressRefused(
  simparity.egress.EgressRefused: egress refused: 'ip-10-0-113-214.us-west-2.compute.internal' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

Identical refusal, identical host, in all three ingress-delivery checks. Smithy reference: GetIngressPointResponse.ARecord (IngressPointARecord) — "The DNS A Record that identifies your ingress endpoint. Configure your DNS Mail Exchange (MX) record with this value to route emails to Mail Manager."

The control-plane calls preceding the SMTP step (CreateAddressList, GetAddressList, RegisterMemberToAddressList, GetMemberOfAddressList, CreateRuleSet, CreateTrafficPolicy, CreateArchive, CreateIngressPoint, GetIngressPoint) all answered, so the divergence is isolated to the address ARecord publishes and the absence of a listener there.

## Steps to Reproduce
1. Against the emulator endpoint, call mailmanager CreateRuleSet(RuleSetName=<name>, Rules=[{"Actions":[{"Drop":{}}]}]) and CreateTrafficPolicy(TrafficPolicyName=<name>, PolicyStatements=[], DefaultAction="ALLOW").
2. Call CreateIngressPoint(IngressPointName=<name>, Type="AUTH", RuleSetId=<id>, TrafficPolicyId=<id>, IngressPointConfiguration={"SmtpPassword": <password>}, TlsPolicy="FIPS").
3. Poll GetIngressPoint(IngressPointId=<id>) until Status leaves PROVISIONING/UPDATING. Observe Status = ACTIVE and ARecord = an EC2 private-DNS style host such as 'ip-10-0-113-214.us-west-2.compute.internal' — a name that is not the endpoint the emulator is served on.
4. Attempt socket.gethostbyname(ARecord) / smtplib.SMTP(ARecord, 587). The connection targets a host the emulator does not serve; under the replay harness it is refused as EgressRefused/CapabilityNotOffered, and nothing is delivered.
5. Consequently no RCPT TO can be issued, so the traffic-policy DENY refusal (550 '5.7.1 Delivery not authorized, message refused'), the address-list membership gate, and the Archive rule-set delivery (StartArchiveSearch / GetArchiveSearchResults / GetArchiveMessageContent) are all unreachable.

Replay: mailmanager.authenticated-ingress-point-archives-the-delivered-message, mailmanager.traffic-policy-deny-rejects-rcpt-to-a-matching-recipient, mailmanager.address-list-gated-traffic-policy-admits-only-listed-recipients.
