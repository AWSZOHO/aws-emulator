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
Issue-Commit: d3c31432d563cc9e35b6867851267412f678e2c1

# mailmanager GetIngressPoint publishes an ARecord that is the emulator host's private EC2 name, not the endpoint the ingress point is reached on, so no SMTP ingress check can connect

> _Note: this issue was identified against the code base at commit `d3c31432d563cc9e35b6867851267412f678e2c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIngressPoint

## Description
Cause 1 of 1: the ingress-point A record the emulator publishes names an address the emulator does not serve.

AWS: Smithy (services/service-com-amazonaws-mailmanager-mailmanagersvc/smithy-model/com-amazonaws-mailmanager-mailmanagersvc.json) models GetIngressPointResponse.ARecord as target IngressPointARecord and documents it as "The DNS A Record that identifies your ingress endpoint. Configure your DNS Mail Exchange (MX) record with this value to route emails to Mail Manager." CreateIngressPoint with Type=AUTH therefore provisions a real, resolvable SMTP submission endpoint, and the ARecord that GetIngressPoint reports once Status reaches ACTIVE is the name a sender connects to on the submission port to run EHLO/STARTTLS/AUTH/MAIL/RCPT against that ingress point. The ARecord is the ingress point's own published identity: it must resolve to, and be served by, the host that is actually accepting mail for that ingress point.

Emulator: GetIngressPoint reports Status=ACTIVE together with an ARecord of the form '<private-ec2-hostname>' — in this run 'ip-10-0-190-44.us-west-2.compute.internal', the private internal DNS name of the machine the emulator process happens to be running on. That is not the address the emulator is reached on (the endpoint under test is served on 127.0.0.1), and nothing is listening for SMTP there. Every check that takes the published ARecord and tries to reach it is stopped at the first outbound connection with 'CapabilityNotOffered: the target serves no address for ip-10-0-190-44.us-west-2.compute.internal' / 'simparity.egress.EgressRefused: egress refused: ... is not the endpoint under test (127.0.0.1); ... If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on'. The host in that refusal came from the emulator's own GetIngressPoint response, so the refusal is the emulator announcing an address other than the one it is reached on. The private-hostname value itself is a per-environment artifact, not the requirement; the requirement is that the announced name be the endpoint serving that ingress point.

Why: a client that follows the documented contract — read ARecord, point DNS/MX at it, submit mail to it — can never deliver a message to this ingress point. The whole SMTP data plane is unreachable through the service's own published identity: authenticated submission, archiving of the delivered message, and traffic-policy evaluation of RCPT TO are all unobservable, because the first step of each is connecting to the name GetIngressPoint handed back. It also leaks the emulator host's private infrastructure name into a customer-visible API field.

Fix: the ingress-point state/creation path and the GetIngressPoint (and CreateIngressPoint-follow-up) response serializer that mints ARecord. The A record must be derived from the endpoint the emulator is actually reached on and must be backed by an SMTP listener for that ingress point, rather than from the host's local/private DNS name.

Traces: the three failing mailmanager checks below, all of which stop at the same point — immediately after _wait_active/_active_a_record returns the published ARecord and the check attempts to reach it.

## Evidence
Expected: GetIngressPoint on an ACTIVE AUTH-type ingress point returns an ARecord that resolves to and is served by the endpoint under test, so that smtplib.SMTP(a_record, 587) completes EHLO/STARTTLS/AUTH and RCPT TO is answered by the ingress point (250 for an admitted recipient; 550 with '5.7.1 Delivery not authorized, message refused' for one the traffic policy denies).

Actual: GetIngressPoint returns Status=ACTIVE with ARecord='ip-10-0-190-44.us-west-2.compute.internal' — the emulator host's private EC2 internal DNS name, which is not the endpoint the emulator serves (127.0.0.1). The connection attempt to it is refused before any SMTP bytes flow:

  CapabilityNotOffered: the target serves no address for ip-10-0-190-44.us-west-2.compute.internal
  File "egress.py", line 367, in _hook
    refuse(host, endpoint_host)
  File "egress.py", line 317, in refuse
    raise EgressRefused(
  simparity.egress.EgressRefused: egress refused: 'ip-10-0-190-44.us-west-2.compute.internal' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

The fixed text of the refusal is the harness's; the variable part ('ip-10-0-190-44.us-west-2.compute.internal') is verbatim the ARecord value the emulator returned, which is what identifies this as the emulator's defect and not a runner network fault. The specific hostname is this environment's value and is not itself the requirement.

The three checks diverge at the identical step; all control-plane calls that precede it (CreateArchive, CreateRuleSet, CreateTrafficPolicy, CreateAddressList, RegisterMemberToAddressList, GetAddressList, GetMemberOfAddressList, CreateIngressPoint, GetIngressPoint) succeeded, so the divergence is isolated to the published A record and the SMTP endpoint behind it.

## Steps to Reproduce
1. mm = client('mailmanager')
2. rule_set_id = CreateRuleSet(RuleSetName=<name>, Rules=[{"Actions": [{"Drop": {}}]}]).RuleSetId
3. traffic_policy_id = CreateTrafficPolicy(TrafficPolicyName=<name>, PolicyStatements=[], DefaultAction="ALLOW").TrafficPolicyId
4. ingress_point_id = CreateIngressPoint(IngressPointName=<name>, Type="AUTH", RuleSetId=rule_set_id, TrafficPolicyId=traffic_policy_id, IngressPointConfiguration={"SmtpPassword": <password>}, TlsPolicy="FIPS").IngressPointId
5. Poll GetIngressPoint(IngressPointId=ingress_point_id) until Status == "ACTIVE" and read ARecord.
6. Observe ARecord is the emulator host's private EC2 internal DNS name ('ip-<a>-<b>-<c>-<d>.<region>.compute.internal'), not the endpoint the emulator is reached on.
7. Attempt smtplib.SMTP(ARecord, 587) — EHLO/STARTTLS/AUTH, then MAIL FROM / RCPT TO. The connection is refused as egress to a host the target serves no address for; no SMTP dialogue occurs, so neither the archive write nor the traffic-policy RCPT verdicts can be observed.
