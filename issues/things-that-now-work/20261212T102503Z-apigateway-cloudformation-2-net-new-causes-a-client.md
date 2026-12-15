Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudformation.deploy-apigateway-client-certificate-resource-round-trip apigateway__cloudformation.deploy-documentation-part-properties-update-keeps-id-location-change-replaces
Issue-Key: apigateway__cloudformation.deploy-apigateway-client-certificate-resource-round-trip|run#12|AssertionError|assert cert["pemEncodedCertificate"].startswith("-----BEGIN CERTIFICATE-----\r\n"), (
Issue-Key: apigateway__cloudformation.deploy-documentation-part-properties-update-keeps-id-location-change-replaces|run#22|AssertionError|assert status == "UPDATE_COMPLETE", f"Properties update ended {status!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 12692c06ef0fa50321a50f93f8ac8ab8060a7be7

# apigateway__cloudformation: 2 net-new causes — a client certificate's PEM uses LF instead of CRLF line endings, and a Properties-only update of AWS::ApiGateway::DocumentationPart rolls the stack back

> _Note: this issue was identified against the code base at commit `12692c06ef0fa50321a50f93f8ac8ab8060a7be7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetClientCertificate

## Description
Two independent net-new causes in CloudFormation's API Gateway surface. Both checks previously failed earlier in their bodies on causes already carried by 20261127T214652Z-apigateway-cloudformation-5-net-new-causes-api-gateway.md (client-certificate system tags; DocumentationPart physical id) and by the resolved 20261205T121841Z-apigateway-cloudformation-a-stack-provisioned-documentation-part-cannot.md (placeholder parts in GetDocumentationParts); those assertions now pass, and these are the surviving failures, whose replay keys neither issue carries.

Cause 1 of 2: ClientCertificate.pemEncodedCertificate is serialized with LF line endings instead of CRLF.
AWS: Smithy — GenerateClientCertificate (POST /clientcertificates, 201) and GetClientCertificate (GET /clientcertificates/{clientCertificateId}, 200) both return ClientCertificate with members clientCertificateId, description, pemEncodedCertificate (String), createdDate, expirationDate, tags. Recorded behavior: the PEM document API Gateway returns is CRLF-delimited — it begins with the fixed text `-----BEGIN CERTIFICATE-----` followed by CRLF (`\r\n`), and its base64 body lines are CRLF-separated. The PEM's base64 payload is per-certificate and is not part of the requirement; the `-----BEGIN CERTIFICATE-----` header text and the CRLF delimiter are.
Emulator: the value begins `-----BEGIN CERTIFICATE-----\n…` — the header text is right, the delimiter is LF.
Why: the pemEncodedCertificate is meant to be installed verbatim as the trust anchor on a backend that validates API Gateway's client certificate. A consumer that splits, hashes, byte-compares or re-serializes the PEM exactly as AWS returns it (common when the value is written to a file or compared against a stored copy) gets a different document than AWS would have handed it, and any equality check against the real service's output fails.
Fix: the API Gateway client-certificate generator/serializer that renders `pemEncodedCertificate` for GenerateClientCertificate, GetClientCertificate and GetClientCertificates — emit CRLF-delimited PEM.
Traces: apigateway__cloudformation.deploy-apigateway-client-certificate-resource-round-trip

Cause 2 of 2: a stack update that changes only an AWS::ApiGateway::DocumentationPart's Properties fails and rolls back, instead of updating the part in place.
AWS: Smithy — UpdateDocumentationPart is PATCH /restapis/{restApiId}/documentation/parts/{documentationPartId} with patchOperations, returning the DocumentationPart (id, location, properties); so a part's `properties` document is mutable while its `location` is what identifies it. Recorded behavior: changing only the DocumentationPart's Properties in the template (its Location unchanged) is an in-place update — UpdateStack settles at UPDATE_COMPLETE, `Fn::GetAtt <logical id>.DocumentationPartId` still resolves to the same part id, and GetDocumentationPart on that id reads back the new properties document. Only a Location change is a replacement, which mints a new part id and leaves the old id refused with NotFoundException "Invalid Documentation part identifier specified".
Emulator: the Properties-only UpdateStack settles at UPDATE_ROLLBACK_COMPLETE, so the new properties document is never applied and the whole stack update is reverted. Hypothesis: the AWS::ApiGateway::DocumentationPart provider has no update path for Properties (it is treated as create-only, or the PATCH is not issued), so the resource's update action fails and the stack rolls back.
Why: a client cannot edit the documentation its stack publishes. Every template change that only edits a part's summary/description text is reported as a failed stack update, and because the rollback reverts the whole update, unrelated resources changed in the same UpdateStack are reverted with it.
Fix: the AWS::ApiGateway::DocumentationPart resource provider's update action — a Properties-only diff must PATCH the existing part (UpdateDocumentationPart) and keep its id; only a Location diff is a replacement.
Traces: apigateway__cloudformation.deploy-documentation-part-properties-update-keeps-id-location-change-replaces

## Evidence
Cause 1 — apigateway__cloudformation.deploy-apigateway-client-certificate-resource-round-trip:
  assert cert["pemEncodedCertificate"].startswith("-----BEGIN CERTIFICATE-----\r\n")
  AssertionError: pemEncodedCertificate '-----BEGIN CERTIFICATE-----\nMIICrjCCAZag'
Expected the PEM returned by GetClientCertificate to start with the header text followed by CRLF; the emulator follows it with LF. The base64 shown ('MIICrjCCAZag…') is this run's certificate and is not part of the requirement. Everything before this point in the check passes: the stack's Ref matches the single certificate listed with the run's description, GetClientCertificate echoes clientCertificateId and description, and expirationDate > createdDate.

Cause 2 — apigateway__cloudformation.deploy-documentation-part-properties-update-keeps-id-location-change-replaces:
  assert status == "UPDATE_COMPLETE", f"Properties update ended {status!r}"
  AssertionError: Properties update ended 'UPDATE_ROLLBACK_COMPLETE'
The create half passes — CREATE_COMPLETE, Ref of the RestApi is an API id, GetAtt DocumentationPartId is a real part id, and GetDocumentationParts returns exactly [(part id, {'type': 'API'}, {'summary': <first text>})]. The failure is the next step: UpdateStack with the same template except the part's Properties JSON summary text, which AWS settles at UPDATE_COMPLETE keeping the same DocumentationPartId and reading back the new summary.

## Steps to Reproduce
Cause 1:
1. CreateStack with an AWS::ApiGateway::ClientCertificate carrying a Description and tags; wait for CREATE_COMPLETE.
2. Call GetClientCertificate(clientCertificateId=<the stack's Ref>) and inspect pemEncodedCertificate: AWS's value starts with '-----BEGIN CERTIFICATE-----' + CRLF and is CRLF-delimited throughout; the emulator's uses LF.

Cause 2:
1. CreateStack with AWS::ApiGateway::RestApi plus an AWS::ApiGateway::DocumentationPart whose Location is {"Type": "API"} and whose Properties is a JSON document such as {"summary": "<text A>"}; wait for CREATE_COMPLETE and record Fn::GetAtt <part>.DocumentationPartId.
2. UpdateStack with the identical template except Properties = {"summary": "<text B>"} (Location unchanged) and wait for the stack to settle.
3. AWS reaches UPDATE_COMPLETE, GetAtt DocumentationPartId is unchanged, and GetDocumentationPart on that id returns properties {"summary": "<text B>"}. The emulator reaches UPDATE_ROLLBACK_COMPLETE.
4. (The follow-on AWS behaviour the check then asserts, blocked by step 3: changing only the Location to {"Type": "RESOURCE", "Path": "/"} replaces the part — GetAtt returns a new part id, the listing holds only the RESOURCE part, and the old id is refused NotFoundException "Invalid Documentation part identifier specified".)
