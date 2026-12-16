Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot.https-publish-to-the-shadow-update-topic-versions-the-shadow-and-drops-malformed-json
Issue-Key: iot.https-publish-to-the-shadow-update-topic-versions-the-shadow-and-drops-malformed-json|_post_once_authorized#24|Timeout|time.sleep(min(2 ** attempt, 8))
Issue-Finder-Service: com.amazonaws.iotdataplane#IotMoonrakerService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService com.amazonaws.iotdataplane#IotMoonrakerService
Issue-Commit: e6c6843d1bd7a2f9f31743f76cc0f7c8df6731e1

# iot: a device's mTLS HTTPS publish to the reserved $aws/things/<thing>/shadow/update topic never versions the shadow — the certificate-authenticated publish at the published iot:Data-ATS address reaches no verdict (1 cause, 1 check)

> _Note: this issue was identified against the code base at commit `e6c6843d1bd7a2f9f31743f76cc0f7c8df6731e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Publish

## Description
One net-new root cause, grounded in the only failing check under the report heading `### iot` that the suite report marks neither ALREADY FILED nor OWNED (the other four iot failures are OWNED by 20261110T222008Z-iot-the-published-data-plane-address-serves-no.md and 20261207T133917Z-iot-the-named-shadow-https-data-plane-is.md).

Related but NOT covering it: the open issues 20261110T222008Z-iot-the-published-data-plane-address-serves-no.md (mTLS POST /topics/{topic} answered 404 UnknownService, and endpointAddress not an ATS host name) and 20261207T133917Z-iot-the-named-shadow-https-data-plane-is.md (the NAMED-shadow REST surface /things/{thingName}/shadow?name=...) describe the same published-endpoint region, but neither carries this check's replay key and neither describes this surface: a publish to the RESERVED shadow topic and the classic (unnamed) shadow document it must create, version and compute a delta for.

Cause 1 of 1: a device holding a registered, ACTIVE X.509 certificate whose attached IoT policy allows iot:Publish on arn:aws:iot:<region>:<account>:topic/$aws/things/<thing>/shadow/update never completes a certificate-authenticated HTTPS publish to that reserved topic at the address DescribeEndpoint(endpointType='iot:Data-ATS') publishes, so the shadow the publish must create is never created and the reserved-topic shadow semantics are not observable at all.
AWS: Smithy com.amazonaws.iotdataplane#Publish — POST /topics/{topic} with topic as @httpLabel, qos/retain/contentType as @httpQuery and the message as the @httpPayload; modeled errors InvalidRequestException(400), UnauthorizedException(401), MethodNotAllowedException(405), ThrottlingException(429), InternalFailureException(500). On AWS the request is accepted on the account's data endpoint over mutual TLS with the registered client certificate as the principal and NO SigV4 signature, and an authorized publish answers HTTP 200 with body {"message": "OK"} (the key and the word OK are fixed text). Publishing to the reserved topic $aws/things/<thing>/shadow/update (https://docs.aws.amazon.com/iot/latest/developerguide/device-shadow-mqtt.html) is the documented device path for updating the classic shadow: the first accepted update creates the shadow at version 1 holding exactly the state it accepted; each later accepted update advances version by exactly one and deep-merges its state, and a read (GetThingShadow) returns desired, reported and the SERVER-COMPUTED delta of the keys where desired differs from reported. A publish whose body is not JSON is still accepted on the publish path (HTTP 200 {"message":"OK"}) but is discarded by the shadow service: it takes NO version, so the next valid update lands on the version immediately after the last valid one. Before any update, GetThingShadow answers ResourceNotFoundException with message "No shadow exists with name: '<thingName>'" — the quoted sentence is fixed text, the name comes from the request.
Emulator: none of that is reached. The check is killed by the harness: "Check timed out after 60.0s". CreateThing, CreatePolicy, CreateKeysAndCertificate, AttachPolicy and the pre-update ResourceNotFoundException read all succeed; the whole remaining budget is then spent in the mutual-TLS leg at the published ATS address on port 8443 — the retry loop that re-POSTs /topics/$aws%2Fthings%2F<thing>%2Fshadow%2Fupdate while the endpoint keeps answering 403 (10 attempts with backoff) — so not one certificate-authenticated publish to the reserved topic ever succeeds and no shadow document, version or delta is ever produced. Hypothesis (neither the model nor the recording states the mechanism; the harness reports only the timeout): the published data-plane address does not serve a request carrying no SigV4 credential scope, the same class of gap the related issues above record for POST /topics and for the named-shadow REST URIs. Host, port and the generated thing/policy/certificate names are per-run values and are not part of the requirement.
Why: a device doing exactly what AWS prescribes — DescribeEndpoint, then an mTLS publish of {"state":{"reported":...}} to its own shadow/update topic — gets no answer at all instead of 200 {"message":"OK"} and a shadow at version 1, and a client cannot distinguish "denied by policy", "no such thing" and "nothing is listening". Every guarantee the reserved topic carries (version monotonicity, deep merge of desired and reported, the server-computed delta, and a malformed payload consuming no version) is unverifiable.
Fix: the iot data-plane front door's route/service resolution for certificate-authenticated requests on the published data endpoint, plus the iot-data Publish handler and the shadow state — the modeled POST /topics/{topic} must be dispatched by path/listener when no SigV4 credential scope is present, the TLS client certificate must be authenticated as the IoT certificate principal and its attached IoT policies evaluated (200 {"message":"OK"} on allow, the modeled refusal otherwise), and a publish to $aws/things/<thing>/shadow/update must be routed into the classic-shadow state so it creates/versions/merges the document and recomputes the delta, while a non-JSON payload is accepted and discarded without taking a version.
Traces: iot.https-publish-to-the-shadow-update-topic-versions-the-shadow-and-drops-malformed-json. Published-address rendering site: services/service-com-amazonaws-iot-awsiotservice/src/ops/describe_endpoint.rs.

## Evidence
Suite: 105/125 passed. Per-service: iot 27/32 (84%), 5 failed — four OWNED, this one not.

[mismatch] iot.https-publish-to-the-shadow-update-topic-versions-the-shadow-and-drops-malformed-json
  Error detail, verbatim: `Check timed out after 60.0s`

  Expected (the check's own assertions, in order, after CreateThing + CreatePolicy allowing iot:Publish on topic/$aws/things/<thing>/shadow/update + CreateKeysAndCertificate(setAsActive=true) + AttachPolicy):
    1. GetThingShadow before any publish -> ResourceNotFoundException, message "No shadow exists with name: '<thing>'" (this assertion passes today).
    2. mTLS POST /topics/$aws/things/<thing>/shadow/update?qos=1 with {"state":{"reported":{"mode":"idle","level":3}}} -> HTTP 200 with body {"message":"OK"}; the shadow then reads version 1 with state == {"reported":{"mode":"idle","level":3}}.
    3. A publish of the non-JSON body b"mode=eco" -> HTTP 200 {"message":"OK"} and NO version taken.
    4. A publish of {"state":{"desired":{"mode":"eco"}}} -> 200; the shadow reads exactly version 2 with state == {"desired":{"mode":"eco"},"reported":{"mode":"idle","level":3},"delta":{"mode":"eco"}}.
    5. A publish of {"state":{"reported":{"mode":"eco"}}} -> 200; the shadow reads exactly version 3 with state == {"desired":{"mode":"eco"},"reported":{"mode":"eco","level":3}} (the delta gone, reported deep-merged).
  Actual: step 2 never succeeds. The check is killed at its 60 s budget while still retrying the first mTLS publish against the published iot:Data-ATS address on port 8443, which keeps answering 403 (10 attempts with backoff); no HTTP 200, no document, no version and no delta is ever produced for the reserved shadow topic.

  Requirements: the 200 with body {"message":"OK"} on an authorized publish, the version sequence 1,2,3, the deep merge of desired/reported, the server-computed delta, and a malformed payload consuming no version. Not requirements: the resolved host and port, the generated thing/policy names, the certificate id and the per-run payload values.

## Steps to Reproduce
1. Boot the emulator and run the behavioral suite: iot.https-publish-to-the-shadow-update-topic-versions-the-shadow-and-drops-malformed-json is killed at 60.0 s.
2. Manually:
   a. iot CreateThing(thingName=<thing>).
   b. iot CreatePolicy with {"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"iot:Publish","Resource":"arn:aws:iot:<region>:<account>:topic/$aws/things/<thing>/shadow/update"}]}.
   c. iot CreateKeysAndCertificate(setAsActive=true); write certificatePem and keyPair.PrivateKey to files; iot AttachPolicy(policyName=<policy>, target=<certificateArn>).
   d. iot DescribeEndpoint(endpointType='iot:Data-ATS') and take endpointAddress.
   e. iot-data GetThingShadow(thingName=<thing>) -> ResourceNotFoundException "No shadow exists with name: '<thing>'" (correct today).
   f. Over mutual TLS on port 8443 at the published address, with that certificate/key as the client chain and NO SigV4 signature, POST /topics/$aws%2Fthings%2F<thing>%2Fshadow%2Fupdate?qos=1 with body {"state":{"reported":{"mode":"idle","level":3}}}.
3. Observe the request is never answered 200 {"message":"OK"} — it keeps answering 403 on every retry — so the shadow is never created at version 1.
4. Continue the documented sequence (a non-JSON publish that must be 200 and take no version, a desired-state publish that must land at version 2 with a delta, a reported-state publish that must land at version 3 with the delta gone) and confirm each answer with iot-data GetThingShadow.
5. Re-replay iot.https-publish-to-the-shadow-update-topic-versions-the-shadow-and-drops-malformed-json.
