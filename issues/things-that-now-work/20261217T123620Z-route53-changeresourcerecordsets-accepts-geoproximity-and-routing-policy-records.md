Issue-Source: trace-sweep-divergence
Issue-Trace: route53-record-geoproximity-location-refusals
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-record-geoproximity-location-refusals route53-record-routing-policy-change-batch-refusals
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|ChangeResourceRecordSets|4xx->2xx|$.ErrorResponse
Issue-Key: route53|ChangeResourceRecordSets|4xx->2xx|status
Issue-Key: route53|ChangeResourceRecordSets|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: route53|ListResourceRecordSets|2xx->2xx|$.ListResourceRecordSetsResponse.ResourceRecordSets.ResourceRecordSet[*]
Issue-Related: 20261217T123620Z-route53-deletehostedzone-deletes-a-zone-that-still-holds.md
Issue-Related: 20261217T123620Z-route53-refusal-messages-are-emulator-authored-and-diverge.md
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 605bab79fa2006255a57bf0bf551c42fad8be581

# route53 ChangeResourceRecordSets accepts geoproximity and routing-policy records AWS refuses

> _Note: this issue was identified against the code base at commit `605bab79fa2006255a57bf0bf551c42fad8be581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeResourceRecordSets

## Description
Seven net-new causes in service route53: ChangeResourceRecordSets does not enforce the wire facets on GeoProximityLocation and the routing-policy members, so record sets AWS refuses are written, the correct follow-up changes then collide with them, and ListResourceRecordSets serves a record set that could not exist in AWS. Open issue 20261216T221208Z-route53-5-net-new-causes-tlsa-geoproximity-cidr.md reports geoproximity validation from the BEHAVIORAL suite, but it carries no wire replay key for any of these fixture steps, so all seven are net-new here. Each cause is numbered with its own fixture/step; all seven must be closed before submitting.

Cause 1 of 7 (root): a Latitude outside the modelled pattern is accepted.
AWS: GeoProximityLocation.Coordinates.Latitude is pattern-validated on the wire with '[-+]?(90|[0-8]{0,1}[0-9](\.[0-9]{0,2})?)', so '90.01' (and any value with more than two fractional digits, or above 90) is refused 400 InvalidInput "Invalid XML ; javax.xml.stream.XMLStreamException: org.xml.sax.SAXParseException; lineNumber: 1; columnNumber: <col>; cvc-pattern-valid: Value '<value>' is not facet-valid with respect to pattern '[-+]?(90|[0-8]{0,1}[0-9](\.[0-9]{0,2})?)' for type 'Latitude'." — fixed text apart from <value> and the document position — and nothing in the batch is written. The same refusal class covers an AWSRegion outside the modelled region set.
Emulator: 200 with a ChangeInfo and no ErrorResponse; the out-of-range coordinate is stored.
Why: a client relying on the service to bound a coordinate writes a zone state real Route 53 would never hold, and the refusal path it tests against never fires.
Fix: the ChangeResourceRecordSets validation stage — the GeoProximityLocation facets (Latitude/Longitude patterns, AWSRegion membership) must be enforced before the batch is applied.
Traces: route53-record-geoproximity-location-refusals#task#2 (cluster also covers that fixture's task#5 and route53-record-routing-policy-change-batch-refusals#task#2, #task#4, #task#6, #task#8).

Cause 2 of 7: the next refusal is answered as InvalidChangeBatch 'already exists' instead of the pattern refusal.
AWS: '90.00' is likewise outside the Latitude pattern (two fractional digits are allowed only below 90) and is refused 400 InvalidInput with the same cvc-pattern-valid message.
Emulator: 400 InvalidChangeBatch "[Tried to create resource record set [name='<name>', type='A', set-identifier='<id>'] but it already exists]" — the wrong code and the wrong message, because cause 1 created the set the CREATE now collides with.
Why: the caller is told its record already exists when the real fault is an invalid coordinate; both the code and the message a client branches on are wrong.
Fix: closes with cause 1, plus the Latitude facet refusal of cause 1; re-replay this step to confirm.
Traces: route53-record-geoproximity-location-refusals#task#3.

Cause 3 of 7: the valid change that AWS applies is refused 400.
AWS: 200 with ChangeInfo {Id, Status PENDING, SubmittedAt}.
Emulator: 400 with no ChangeResourceRecordSetsResponse — the valid CREATE collides with the record cause 1 wrote.
Why: the legitimate record set cannot be created, so the zone never reaches the state the client asked for.
Fix: closes with cause 1.
Traces: route53-record-geoproximity-location-refusals#task#4 (cluster also covers that fixture's task#6 and route53-record-routing-policy-change-batch-refusals#task#3, #task#7, #task#9).

Cause 4 of 7: ListResourceRecordSets serves the invalid geoproximity values and omits the Bias default.
AWS: the zone holds the accepted sets only: GeoProximityLocation {Coordinates {Latitude '90', Longitude '0'}, Bias '0'} and {AWSRegion 'us-west-2', Bias '0'} — note that Bias is returned (defaulted to 0) on every geoproximity record set.
Emulator: returns Latitude '90.01' and AWSRegion 'xx-fake-1' — values AWS refused — and no Bias member on either set.
Why: a client reading the zone back sees coordinates and a region that cannot exist, and the absent Bias makes a round-trip of the record set (read, modify, write) drop a member AWS always returns.
Fix: closes with cause 1 for the stored values; the missing Bias is the ListResourceRecordSets serializer's geoproximity defaulting.
Traces: route53-record-geoproximity-location-refusals#task#7.

Cause 5 of 7: the routing-policy zone's listing holds the wrong set of record sets.
AWS: after the fixture's accepted and refused changes the zone lists both members of each routing policy — the latency pair (lt-a us-west-2, lt-b us-east-1), the multivalue set (mv-one, MultiValueAnswer true), the weighted pair (wt-a weight 10, wt-b weight 20) and the failover pair (fo-primary PRIMARY, fo-secondary SECONDARY).
Emulator: the listing is shifted — lt-b carries Region 'us-west-2' instead of 'us-east-1', the multivalue set is missing, and the second weighted/failover members are absent, because the changes AWS refused were applied and the ones it accepted were refused.
Why: the zone's routing posture is not the one the client built; DNS answers derived from it would be wrong.
Fix: closes with cause 1 (the routing-member facet validations: Region membership, MultiValueAnswer, Weight, Failover).
Traces: route53-record-routing-policy-change-batch-refusals#task#10.

Cause 6 of 7: the teardown record deletion answers 400 instead of 200.
AWS: 200.
Emulator: 400 — the DELETE names record sets that are not in the state the emulator built.
Why: teardown cannot complete, so a replay starts from dirty state.
Fix: closes with cause 1/cause 5.
Traces: route53-record-routing-policy-change-batch-refusals#teardown#11.

Cause 7 of 7: the teardown DeleteHostedZone answers 400 instead of 200.
AWS: 200 — the zone is empty by then.
Emulator: 400, because the records cause 6 could not delete are still in the zone.
Why: the zone leaks; a client that tears down in this order is left with a zone it believes it deleted.
Fix: closes with cause 1/cause 6.
Traces: route53-record-routing-policy-change-batch-refusals#teardown#12.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (780/894 steps passed, bootstrap_signal=false, 58 divergence clusters).

Cause 1 — route53-record-geoproximity-location-refusals#task#2, ChangeResourceRecordSets, expected 400 / actual 200: $.ErrorResponse missing — expected {'Error': {'Type': 'Sender', 'Code': 'InvalidInput', 'Message': "Invalid XML ; javax.xml.stream.XMLStreamException: org.xml.sax.SAXParseException; lineNumber: 1; columnNumber: 316; cvc-pattern-valid: Value '90.01' is not facet-valid with respect to pattern '[-+]?(90|[0-8]{0,1}[0-9](\\.[0-9]{0,2})?)' for type 'Latitude'."}} (affected_count 6).
Cause 2 — route53-record-geoproximity-location-refusals#task#3, 400/400: Code expected 'InvalidInput', got 'InvalidChangeBatch'; Message expected the cvc-pattern-valid refusal for '90.00', got "[Tried to create resource record set [name='geo.<apex>.', type='A', set-identifier='geo-north'] but it already exists]".
Cause 3 — route53-record-geoproximity-location-refusals#task#4, expected 200 / actual 400: $.ChangeResourceRecordSetsResponse missing (expected ChangeInfo{Id, Status PENDING, SubmittedAt}) (affected_count 5).
Cause 4 — route53-record-geoproximity-location-refusals#task#7, ListResourceRecordSets, 200/200: expected ResourceRecordSet[0] GeoProximityLocation {Coordinates{Latitude '90', Longitude '0'}, Bias '0'}, got {Coordinates{Latitude '90.01', Longitude '0'}} with no Bias; expected ResourceRecordSet[1] GeoProximityLocation {AWSRegion 'us-west-2', Bias '0'}, got {AWSRegion 'xx-fake-1'}.
Cause 5 — route53-record-routing-policy-change-batch-refusals#task#10, ListResourceRecordSets, 200/200: expected [2] lt-b Region 'us-east-1' and [3] mv-one MultiValueAnswer 'true' and [5] wt-b Weight '20'; got lt-a/lt-b both Region 'us-west-2', wt-a in [5]'s place, and the failover/multivalue members shifted or absent.
Cause 6 — route53-record-routing-policy-change-batch-refusals#teardown#11, ChangeResourceRecordSets, expected 200 / actual 400.
Cause 7 — route53-record-routing-policy-change-batch-refusals#teardown#12, DeleteHostedZone, expected 200 / actual 400.

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): ChangeResourceRecordSets POST /2013-04-01/hostedzone/{Id}/rrset/ with errors {InvalidChangeBatch 400, InvalidInput 400, NoSuchHealthCheck, NoSuchHostedZone 404, PriorRequestNotComplete}; ResourceRecordSet carries GeoProximityLocation{AWSRegion, LocalZoneGroup, Coordinates{Latitude, Longitude}, Bias}, Region, Weight, Failover and MultiValueAnswer; the recorded refusals quote the Latitude wire pattern '[-+]?(90|[0-8]{0,1}[0-9](\.[0-9]{0,2})?)'.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: fixture route53-record-geoproximity-location-refusals, step task#2 — CREATE an A record set with GeoProximityLocation.Coordinates.Latitude='90.01'; expect 400 InvalidInput with the cvc-pattern-valid refusal for type 'Latitude' and nothing written. Repeat with AWSRegion='xx-fake-1'.
4. Cause 2: the same fixture's task#3 — Latitude='90.00'; expect the same refusal class, not InvalidChangeBatch 'already exists'.
5. Cause 3: the same fixture's task#4 — the valid geoproximity CREATE must answer 200 with ChangeInfo PENDING.
6. Cause 4: the same fixture's task#7 — ListResourceRecordSets must show only the accepted sets, each with Bias defaulted to 0.
7. Cause 5: fixture route53-record-routing-policy-change-batch-refusals, step task#10 — list the zone and compare both members of each latency/weighted/failover/multivalue policy.
8. Causes 6/7: the same fixture's teardown#11 and teardown#12 — both must answer 200.
