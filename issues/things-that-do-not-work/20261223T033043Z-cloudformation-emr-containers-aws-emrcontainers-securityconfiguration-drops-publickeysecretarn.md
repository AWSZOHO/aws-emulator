Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__emr-containers.deploy-emrcontainers-securityconfiguration-round-trip-and-delete
Issue-Key: cloudformation__emr-containers.deploy-emrcontainers-securityconfiguration-round-trip-and-delete|run#22|AssertionError|assert got == want, f"DescribeSecurityConfiguration {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.emrcontainers#AwsChicagoWebService
Issue-Commit: 9a7f5c6ab5a26d3f463fd7a75a4081cd938b4453

# cloudformation__emr-containers: AWS::EMRContainers::SecurityConfiguration drops PublicKeySecretArn/PrivateKeySecretArn, so DescribeSecurityConfiguration returns a TLSCertificateConfiguration with only certificateProviderType

> _Note: this issue was identified against the code base at commit `9a7f5c6ab5a26d3f463fd7a75a4081cd938b4453`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSecurityConfiguration

## Description
One cause (Cause 1 of 1).

Cause 1 of 1: a CloudFormation-provisioned `AWS::EMRContainers::SecurityConfiguration` whose `SecurityConfigurationData.AuthorizationConfiguration.EncryptionConfiguration.InTransitEncryptionConfiguration.TLSCertificateConfiguration` declares `CertificateProviderType`, `PublicKeySecretArn` and `PrivateKeySecretArn` reads back from EMR on EKS with ONLY the certificate provider type: both Secrets Manager ARNs are missing from the stored security configuration. Failing check id: cloudformation__emr-containers.deploy-emrcontainers-securityconfiguration-round-trip-and-delete.

AWS: Smithy (services/service-com-amazonaws-emrcontainers-awschicagowebservice/smithy-model/com-amazonaws-emrcontainers-awschicagowebservice.json) models `TLSCertificateConfiguration` with three members — `certificateProviderType` (enum CertificateProviderType, PEM|Custom), `publicCertificateSecretArn` (SecretsManagerArn, @length 3..2048, @pattern ^arn:(aws[a-zA-Z0-9-]*):secretsmanager:.+:(\d{12}):secret:[0-9a-zA-Z/_+=.@-]+$) and `privateCertificateSecretArn` (same target, same length and pattern) — reached from `SecurityConfigurationData.authorizationConfiguration.encryptionConfiguration.inTransitEncryptionConfiguration.tlsCertificateConfiguration`. `CreateSecurityConfiguration` takes that whole `securityConfigurationData` structure and `DescribeSecurityConfiguration` reads the created record back, so every member the create carried must come back on the describe. In CloudFormation the resource type `AWS::EMRContainers::SecurityConfiguration` spells those two ARNs `PublicKeySecretArn` and `PrivateKeySecretArn` under `TLSCertificateConfiguration`; a stack that sets them must provision a configuration whose API read-back carries them as `publicCertificateSecretArn` and `privateCertificateSecretArn`. Nothing in the model or in CloudFormation makes either member write-only or create-only-and-hidden — they are plain optional members of a structure the service stores.

Emulator: after the stack reaches CREATE_COMPLETE, `DescribeSecurityConfiguration(id=<GetAtt Id>)` answers with `tlsCertificateConfiguration == {'certificateProviderType': 'PEM'}` — the two Secrets Manager ARNs the template declared are absent. The sibling `lakeFormationConfiguration` of the same `authorizationConfiguration` (authorizedSessionTagValue, queryEngineRoleArn, secureNamespaceInfo.clusterId, secureNamespaceInfo.namespace) comes back complete, and so do the configuration's `name` and its tags, so only the TLS certificate members are lost. The replay recorded: got `('<name>', {'certificateProviderType': 'PEM'}, {...lakeFormationConfiguration...}, {...tags...})`, expected `('<name>', {'certificateProviderType': 'PEM', 'publicCertificateSecretArn': 'arn:aws:secretsmanager:<region>:<account>:secret:<public-secret-name>', 'privateCertificateSecretArn': 'arn:aws:secretsmanager:<region>:<account>:secret:<private-secret-name>'}, ...)`. The ARN values themselves are per-run (region, account and the generated secret names come from the request), the requirement is only that both members are present and equal to the ARNs the template resolved. The service-side create handler is not the loser: services/service-com-amazonaws-emrcontainers-awschicagowebservice/src/ops/create_security_configuration.rs stores `input.security_configuration_data` verbatim into `SecurityConfigurationRecord.security_configuration_data`, so whatever reaches `CreateSecurityConfiguration` is kept — the two members are dropped before that call, i.e. when the CloudFormation resource provisioner translates the template's `TLSCertificateConfiguration` into the API's `tlsCertificateConfiguration`.

Why: a client that provisions EMR on EKS in-transit encryption through CloudFormation and then reads the configuration back — to confirm which Secrets Manager secrets hold the TLS material, to audit it, or to hand the ARNs to another component — sees a configuration that claims PEM certificate provisioning with no certificates named. Drift detection and any read-modify-write that re-submits the described data will also silently strip the certificates, turning a TLS-enabled configuration into one that names no key material.

Fix: the CloudFormation resource provisioner for `AWS::EMRContainers::SecurityConfiguration` — its property mapping from the template's `SecurityConfigurationData.AuthorizationConfiguration.EncryptionConfiguration.InTransitEncryptionConfiguration.TLSCertificateConfiguration.PublicKeySecretArn`/`PrivateKeySecretArn` onto `CreateSecurityConfiguration`'s `securityConfigurationData...tlsCertificateConfiguration.publicCertificateSecretArn`/`privateCertificateSecretArn`. The emr-containers `CreateSecurityConfiguration` and `DescribeSecurityConfiguration` handlers and the `SecurityConfigurationRecord` state round-trip the structure unchanged and need no change if the mapping is fixed; if the mapping is already complete, the loss is in the shape used to build the create request (a `TLSCertificateConfiguration` missing those two members).

Traces: failing check cloudformation__emr-containers.deploy-emrcontainers-securityconfiguration-round-trip-and-delete, assertion `DescribeSecurityConfiguration {got!r}, expected {want!r}`; verbatim storage confirmed at services/service-com-amazonaws-emrcontainers-awschicagowebservice/src/ops/create_security_configuration.rs:233-251. This issue is distinct from the open issues 20261022T001417Z-emr-containers-error-paths-missing-input-validation-on.md and 20261128T011817Z-emr-containers-3-net-new-root-causes-job.md, neither of which covers the CloudFormation security-configuration property mapping.

## Evidence
Check: cloudformation__emr-containers.deploy-emrcontainers-securityconfiguration-round-trip-and-delete [mismatch]

Template declares (AWS::EMRContainers::SecurityConfiguration):
  SecurityConfigurationData.EncryptionConfiguration.InTransitEncryptionConfiguration.TLSCertificateConfiguration =
    { CertificateProviderType: "PEM",
      PublicKeySecretArn:  arn:<partition>:secretsmanager:<region>:<account>:secret:<public-secret-name>,
      PrivateKeySecretArn: arn:<partition>:secretsmanager:<region>:<account>:secret:<private-secret-name> }

Expected (AWS) — DescribeSecurityConfiguration(id).securityConfigurationData.authorizationConfiguration.encryptionConfiguration.inTransitEncryptionConfiguration.tlsCertificateConfiguration:
  { 'certificateProviderType': 'PEM',
    'publicCertificateSecretArn':  'arn:aws:secretsmanager:<region>:<account>:secret:<public-secret-name>',
    'privateCertificateSecretArn': 'arn:aws:secretsmanager:<region>:<account>:secret:<private-secret-name>' }

Actual (emulator):
  { 'certificateProviderType': 'PEM' }

AssertionError: DescribeSecurityConfiguration ('<name>', {'certificateProviderType': 'PEM'}, {'authorizedSessionTagValue': '<tag>', 'secureNamespaceInfo': {'clusterId': '<cluster>', 'namespace': '<ns>'}, 'queryEngineRoleArn': '<role arn>'}, {'sim2real': '<stack>', 'sim2real-sc': '<name>'}), expected ('<name>', {'certificateProviderType': 'PEM', 'publicCertificateSecretArn': '<public secret arn>', 'privateCertificateSecretArn': '<private secret arn>'}, {...same lakeFormationConfiguration...}, {...same tags...})

The only difference is the two absent members; the lakeFormationConfiguration block, the name and the tags all match. (Account id, region, stack name and the generated secret names are per-run values that fill the template, not part of the requirement.)

Status/error codes are not involved: the stack reaches CREATE_COMPLETE and DescribeSecurityConfiguration answers 200; the response body is incomplete.

## Steps to Reproduce
1. CreateStack with CAPABILITY_IAM and a template containing:
   - an AWS::IAM::Role trusted by elasticmapreduce.amazonaws.com (QueryEngineRole), and
   - an AWS::EMRContainers::SecurityConfiguration whose Properties are
       Name: <name>
       SecurityConfigurationData:
         EncryptionConfiguration.InTransitEncryptionConfiguration.TLSCertificateConfiguration:
           CertificateProviderType: PEM
           PublicKeySecretArn:  arn:${AWS::Partition}:secretsmanager:${AWS::Region}:${AWS::AccountId}:secret:<public-secret-name>
           PrivateKeySecretArn: arn:${AWS::Partition}:secretsmanager:${AWS::Region}:${AWS::AccountId}:secret:<private-secret-name>
         AuthorizationConfiguration.LakeFormationConfiguration:
           AuthorizedSessionTagValue: <tag>
           QueryEngineRoleArn: !GetAtt QueryEngineRole.Arn
           SecureNamespaceInfo: { ClusterId: <cluster>, Namespace: <ns> }
       Tags: [{ Key: sim2real-sc, Value: <name> }]
   with Outputs for Ref and !GetAtt Id of the security configuration.
2. Wait for CREATE_COMPLETE and read the Outputs to get the configuration id.
3. Call emr-containers DescribeSecurityConfiguration(id=<that id>).
4. Inspect securityConfigurationData.authorizationConfiguration.encryptionConfiguration.inTransitEncryptionConfiguration.tlsCertificateConfiguration: the emulator returns only certificateProviderType; publicCertificateSecretArn and privateCertificateSecretArn are missing, while AWS returns all three.
