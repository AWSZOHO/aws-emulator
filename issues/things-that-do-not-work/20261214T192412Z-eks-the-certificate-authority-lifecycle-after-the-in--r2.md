Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.delete-certificate-authority-in-use-blocked
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.delete-certificate-authority-in-use-blocked|_poll_until#19|AssertionError|raise AssertionError(f"condition not met within {timeout_s}s; last observed={last!r}")
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 67a3e87c43e8f58b5e318f16c0db693370330496

# eks: the certificate-authority lifecycle after the IN_USE refusal is still undrivable — the cluster-activation prefix consumes a polling client's whole session and no CertificateAuthorityUpdate is ever observed going terminal (recurrence of a fixed issue)

> _Note: this issue was identified against the code base at commit `67a3e87c43e8f58b5e318f16c0db693370330496`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCertificateAuthority

## Description
RECURRENCE of 20261208T083400Z-eks-the-certificate-authority-lifecycle-after-the-in.md, which is marked fixed but whose check fails again with the identical signature (same Issue-Key: eks.delete-certificate-authority-in-use-blocked|_poll_until|AssertionError|condition not met within {timeout_s}s). A resolved issue does not cover a failure, so it is refiled here. It is also the same FAMILY as cause 2 of the open 20261205T033635Z-eks-5-net-new-root-causes-no-multi.md (asynchronous Update / certificate-authority settlement) and cause 3 of 20261029T175608Z-eks-3-net-new-root-causes-startinsightsrefresh-response.md, but neither of those carries this check's replay key, and the suite report marks this failure neither "ALREADY FILED" nor "OWNED by".

ONE net-new root cause in the eks emulator (crate services/service-com-amazonaws-eks-awswesleyfrontend).

Cause 1 of 1 — the certificate-authority lifecycle on an ACTIVE cluster cannot be driven to completion inside one client session: the prefix of the flow (CreateCluster, poll to ACTIVE, append a successor CA) consumes the client's whole wall-clock budget, so the Update returned by CreateCertificateAuthority is never observed reaching a terminal status and the successor's DeleteCertificateAuthority, its removal from ListCertificateAuthorities and the subsequent ResourceNotFoundException are never reached. Failing check: eks.delete-certificate-authority-in-use-blocked.

AWS:      Smithy (com.amazonaws.eks#AWSWesleyFrontend): CreateCertificateAuthority (POST /clusters/{clusterName}/certificate-authorities, 200) returns {update: Update, certificateAuthority: CertificateAuthoritySummary}; a freshly appended CA starts signingStatus NOT_USED. That Update (updateType CertificateAuthorityUpdate) walks on its own to a terminal UpdateStatus and is readable through DescribeUpdate (GET /clusters/{name}/updates/{updateId}, 200) with no further prompting. Once terminal, DeleteCertificateAuthority (DELETE /clusters/{clusterName}/certificate-authorities/{certificateAuthorityId}, 200) on a NOT_USED CA is ACCEPTED and returns its own Update, which also goes terminal; afterwards the id leaves ListCertificateAuthorities (GET /clusters/{clusterName}/certificate-authorities, 200) and DescribeCertificateAuthority answers ResourceNotFoundException (httpError 404). DeleteCertificateAuthority on the cluster's current signer is refused with ResourceInUseException (httpError 409). AWS clusters and CA updates are slow in absolute terms — that is why a client polls — but each stage does settle, and the stages before the CA update do not eat a client's whole session.

Emulator: the refusal half of the flow is CORRECT and is not the complaint — the emulator shows exactly one IN_USE CA on a fresh cluster, refuses DeleteCertificateAuthority on it with code ResourceInUseException and the message "Cannot delete the active certificate authority. Activate a different CA first." (all fixed text, no variable parts), keeps that CA listed with signingStatus IN_USE, and returns a successor with signingStatus NOT_USED. The check then dies at its FIRST DescribeUpdate poll for the successor's CertificateAuthorityUpdate: "AssertionError: condition not met within 0.0s; last observed=None". The 0.0 s is derived, not configured: the check computes its deadline as max(0.0, min(1800.0, ctx.time_left() - 60.0)), so a collapse to 0.0 means under 60 s of the client's budget remained when the flow reached that line, and last observed=None means the loop never issued a single DescribeUpdate. Everything before that point is six control-plane calls plus two waits: a CreateCluster retry loop absorbing InvalidParameterException for up to 60 s at 2 s intervals, and a DescribeCluster poll for ACTIVE at 20 s intervals. Hypothesis (the replay reports the exhausted budget, not which call held it): the emulator either keeps answering CreateCluster with InvalidParameterException for tens of seconds after the IAM role already exists, or serves the new cluster in CREATING for at least one 20 s poll interval, so the activation prefix alone burns the session. Consequently four modelled facts remain entirely unverified against the emulator: the successor's CertificateAuthorityUpdate reaching Successful, DeleteCertificateAuthority on a NOT_USED CA being accepted with 200 and its Update going Successful, the id leaving ListCertificateAuthorities, and DescribeCertificateAuthority then answering 404 ResourceNotFoundException.

Why:      a client rotating an EKS signing CA uses these APIs exactly one way — append a successor, wait on the returned update id, activate it, delete the retired CA. Against the emulator that client never gets past the first wait: CA rotation is undrivable and the only thing observable is the refusal that blocks the one action it must not take. The same prefix (CreateCluster, then poll to ACTIVE) gates every other EKS flow, so a cluster that does not settle promptly for a polling client makes the whole control plane unusable within one session.

Fix:      the owed-transition/settlement machinery of the eks crate's cluster and certificate-authority state slices — when a created cluster leaves CREATING for ACTIVE, when CreateCluster stops answering InvalidParameterException for a role that already exists, and when a CertificateAuthorityUpdate (and the Update returned by DeleteCertificateAuthority) reaches a terminal UpdateStatus together with the CA's signingStatus/distributionStatus move and its removal from ListCertificateAuthorities — so each stage is terminal on a prompt poll instead of consuming a client's whole budget. The previous fix for 20261208T083400Z did not move this check.

Traces:   eks.delete-certificate-authority-in-use-blocked.

## Evidence
Suite simparity-behavioral-aws-v1: 341/393 passed; eks 304/343 with 39 failures, of which this is the ONLY one the report marks neither "ALREADY FILED" nor "OWNED by".

[mismatch] eks.delete-certificate-authority-in-use-blocked
  File "check_eks_delete_certificate_authority_in_use_blocked.py", line 52, in run
    _poll_until(
  File "check_eks_delete_certificate_authority_in_use_blocked.py", line 149, in _poll_until
    raise AssertionError(f"condition not met within {timeout_s}s; last observed={last!r}")
  AssertionError: condition not met within 0.0s; last observed=None

Line 52 is the FIRST poll after CreateCertificateAuthority:
  _poll_until(lambda: eks.describe_update(name=cluster_name, updateId=successor_update_id)["update"],
              lambda u: u["status"] in ("Successful", "Failed"),
              timeout_s=_ca_update_deadline(ctx), interval_s=2)
with _ca_update_deadline(ctx) = max(0.0, min(1800.0, ctx.time_left() - 60.0)). timeout_s == 0.0 therefore means ctx.time_left() <= 60.0 at that moment, and last observed=None means not one DescribeUpdate was issued: the budget was gone before the CA update could be polled. The check's own intent is an 1800 s wait, i.e. it is not impatient.

Expected (AWS): DescribeUpdate on the successor's CertificateAuthorityUpdate reaches Successful; DeleteCertificateAuthority on that NOT_USED successor is accepted (200) and its Update reaches Successful; the successor id disappears from ListCertificateAuthorities; DescribeCertificateAuthority for it then fails with 404 ResourceNotFoundException.
Actual (emulator): none of those four facts is ever reached. What IS observed, and matches AWS: ListCertificateAuthorities on a fresh cluster shows exactly one CA with signingStatus IN_USE; DeleteCertificateAuthority on it returns 409 ResourceInUseException with message "Cannot delete the active certificate authority. Activate a different CA first."; that CA remains listed as IN_USE; CreateCertificateAuthority returns a successor with signingStatus NOT_USED.
The divergence is confined to settlement/latency: the cluster-activation prefix (CreateCluster with its InvalidParameterException retry loop of up to 60 s, then DescribeCluster polling at 20 s intervals for ACTIVE) consumes the whole session, and no CertificateAuthorityUpdate is ever seen going terminal. This is byte-for-byte the same failure signature as the fixed issue 20261208T083400Z-eks-the-certificate-authority-lifecycle-after-the-in.md.

## Steps to Reproduce
Boot the emulator and point a boto3 eks client (plus iam/ec2 for the fixtures) at it.
1. iam.create_role with the eks.amazonaws.com trust policy and attach AmazonEKSClusterPolicy.
2. eks.create_cluster(name=<new>, roleArn=<that role>, resourcesVpcConfig={'subnetIds': [>=2 AZ-distinct subnets]}) — retrying only InvalidParameterException — then poll eks.describe_cluster(name=...) until status == 'ACTIVE'. Time steps 1-2: the cluster must reach ACTIVE promptly enough that a client still has its session left, and CreateCluster must stop answering InvalidParameterException once the role exists.
3. eks.list_certificate_authorities(clusterName=...) -> exactly one CA with signingStatus 'IN_USE'.
4. eks.delete_certificate_authority(clusterName=..., certificateAuthorityId=<that IN_USE id>) -> expect 409 ResourceInUseException, message "Cannot delete the active certificate authority. Activate a different CA first.", CA still listed as IN_USE (this part already passes).
5. eks.create_certificate_authority(clusterName=...) -> successor with signingStatus 'NOT_USED' plus an update id; poll eks.describe_update(name=<cluster>, updateId=<that id>) until status in ('Successful','Failed') -> must reach 'Successful'.
6. eks.delete_certificate_authority(clusterName=..., certificateAuthorityId=<successor id>) -> 200 with an Update; poll describe_update until 'Successful'; then list_certificate_authorities must no longer contain the successor id and eks.describe_certificate_authority for it must raise 404 ResourceNotFoundException.
Replay eks.delete-certificate-authority-in-use-blocked to confirm.
