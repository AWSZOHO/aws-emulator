Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__kms.copy-snapshot-kms-key-without-encrypted-flag-rejected ec2__kms.copy-image-kms-key-given-by-alias-is-reported-as-the-key-arn ec2__kms.restore-keeps-the-snapshot-kms-key-while-a-copy-takes-the-ebs-default-key ec2__kms.run-instances-kms-key-per-mapping-encrypts-each-volume-under-that-key ec2__kms.volume-from-kms-encrypted-snapshot-with-encryption-off-rejected ec2__kms.copy-image-encrypted-flag-alone-puts-an-unencrypted-ami-under-the-ebs-default-key ec2__kms.copy-image-unencrypted-copy-of-an-encrypted-ami-rejected ec2__kms.launch-restores-an-owned-customer-key-snapshot-under-that-key-with-or-without-the-encrypted-flag ec2__kms.replace-root-to-launch-state-keeps-size-type-and-the-customer-key ec2__kms.replace-root-volume-with-a-prepared-cmk-volume-keeps-its-attributes-and-not-delete-on-termination ec2__kms.replace-root-from-ami-keeps-the-larger-size-and-the-customer-key
Issue-Key: ec2__kms.copy-snapshot-kms-key-without-encrypted-flag-rejected|run#29|AssertionError|assert (landed["Encrypted"], landed.get("KmsKeyId")) == (True, target_arn), (
Issue-Key: ec2__kms.copy-image-kms-key-given-by-alias-is-reported-as-the-key-arn|run#13|AssertionError|assert named == target_key["Arn"], (
Issue-Key: ec2__kms.restore-keeps-the-snapshot-kms-key-while-a-copy-takes-the-ebs-default-key|run#21|AssertionError|assert (done["Encrypted"], done.get("KmsKeyId")) == (True, arn["source"]), (
Issue-Key: ec2__kms.run-instances-kms-key-per-mapping-encrypts-each-volume-under-that-key|run#25|AssertionError|assert root.get("KmsKeyId") == root_key, (
Issue-Key: ec2__kms.volume-from-kms-encrypted-snapshot-with-encryption-off-rejected|run#18|AssertionError|assert (taken["Encrypted"], taken.get("KmsKeyId")) == (True, key_arn), (
Issue-Key: ec2__kms.copy-image-encrypted-flag-alone-puts-an-unencrypted-ami-under-the-ebs-default-key|run#38|KeyError|assert re.fullmatch(kms_arn + rf"key/{_UUID}", copy_snap["KmsKeyId"]), (
Issue-Key: ec2__kms.copy-image-unencrypted-copy-of-an-encrypted-ami-rejected|run#9|AssertionError|assert got == expected, f"Encrypted=false on an encrypted AMI was answered {got!r}"
Issue-Key: ec2__kms.launch-restores-an-owned-customer-key-snapshot-under-that-key-with-or-without-the-encrypted-flag|run#37|AssertionError|assert vol["Encrypted"] is True, f"{device} volume Encrypted={vol['Encrypted']!r}"
Issue-Key: ec2__kms.replace-root-to-launch-state-keeps-size-type-and-the-customer-key|_wait_for#26|AssertionError|raise AssertionError(f"{what} not reached within {cap:.0f}s; last read {value!r}")
Issue-Key: ec2__kms.replace-root-volume-with-a-prepared-cmk-volume-keeps-its-attributes-and-not-delete-on-termination|run#22|AssertionError|assert [m["Ebs"]["VolumeId"] for m in root] == [prepared], (
Issue-Key: ec2__kms|CreateVolume|InvalidSnapshot.NotFound
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.kms#TrentService
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# ec2__kms: 5 net-new causes — EBS/AMI responses name KMS keys by the reference given instead of the key ARN, encrypted-snapshot launches come back unencrypted, CopyImage loses the default key and words its refusal wrongly, and ReplaceRootVolume never replaces the root

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSnapshots

## Description
Five distinct EC2/KMS defects, all reproduced by the suite. (The open issue 20261127T103003Z-ec2-kms-describevolumes-echoes-the-kmskeyid-reference-form.md carries only the DescribeVolumes replay key; causes 1, 2 and 3 below are other operations and other behaviors and are not covered by it.)

Cause 1 of 5: KmsKeyId is echoed in the reference form the request used instead of being resolved to the key ARN.
AWS: Smithy (ec2): Snapshot.KmsKeyId, Image/BlockDeviceMapping Ebs.KmsKeyId and the instance's volume KmsKeyId are plain strings, and AWS always fills them with the full key ARN (arn:<partition>:kms:<region>:<account>:key/<key-id>) no matter whether the request named the key by alias, by bare key id or by ARN. Recorded behavior confirms the ARN in DescribeSnapshots, DescribeImages and the volumes RunInstances creates.
Emulator: returns the reference exactly as sent — a bare key id ('1ed2349a-6e5e-41e3-a948-ef302cc174aa', 'ce519f90-...', 'a005f02b-...', 'fe2ff8c3-...') or an alias ('alias/<name>').
Why: a client comparing the reported key against the key ARN it owns (the only stable identity) concludes the resource is under a different key; grant and policy checks keyed on the ARN fail.
Fix: the snapshot/image/volume serializers (and the state that records the key) must store and emit the resolved key ARN.
Traces: ec2__kms.copy-snapshot-kms-key-without-encrypted-flag-rejected, ec2__kms.copy-image-kms-key-given-by-alias-is-reported-as-the-key-arn, ec2__kms.restore-keeps-the-snapshot-kms-key-while-a-copy-takes-the-ebs-default-key, ec2__kms.run-instances-kms-key-per-mapping-encrypts-each-volume-under-that-key, ec2__kms.volume-from-kms-encrypted-snapshot-with-encryption-off-rejected

Cause 2 of 5: CopyImage with Encrypted=true and no KmsKeyId records no key on the copy's snapshot.
AWS: an encrypted copy made without a KmsKeyId is encrypted under the EBS default KMS key, and the copy's snapshot reports Encrypted=true together with that key's ARN in KmsKeyId.
Emulator: the copy's snapshot has no KmsKeyId member at all — reading it raises KeyError: 'KmsKeyId'.
Why: a client cannot discover which key its encrypted copy actually uses, so it cannot grant, audit or rotate that key.
Fix: the CopyImage handler / snapshot state — resolve the EBS default key when Encrypted is set without a key and record it on the created snapshot.
Traces: ec2__kms.copy-image-encrypted-flag-alone-puts-an-unencrypted-ami-under-the-ebs-default-key

Cause 3 of 5: CopyImage with Encrypted=false over an encrypted AMI is refused with the wrong error code and message.
AWS: the refusal is ('InvalidRequest', 'Snapshot <snapshot-id> is encrypted. Creating unencrypted copy from an encrypted snapshot is not supported.') — fixed text apart from <snapshot-id>, which is the encrypted source snapshot of the AMI being copied.
Emulator: answers ('InvalidParameterValue', "Invalid value 'false' for encrypted. You cannot create an unencrypted copy of an encrypted snapshot.") — a different error code and a different message.
Why: a client that branches on the error code (InvalidRequest) or matches the documented text mishandles the refusal, and the snapshot id AWS names is missing from the diagnosis.
Fix: the CopyImage handler's validation and its error mapping.
Traces: ec2__kms.copy-image-unencrypted-copy-of-an-encrypted-ami-rejected

Cause 4 of 5: a volume restored from an owned, customer-key-encrypted snapshot at launch comes back unencrypted.
AWS: RunInstances from a snapshot encrypted under a customer managed key produces a volume with Encrypted=true under that same key, whether or not the mapping repeats Encrypted=true (the encryption is inherited from the snapshot and cannot be dropped).
Emulator: the mapped volume reads Encrypted=False ('/dev/sdf volume Encrypted=False').
Why: data a client believes is encrypted under its own key is stored unencrypted, and nothing in the response says so.
Fix: the RunInstances block-device-mapping path and volume state — inherit the source snapshot's encryption and key.
Traces: ec2__kms.launch-restores-an-owned-customer-key-snapshot-under-that-key-with-or-without-the-encrypted-flag

Cause 5 of 5: CreateReplaceRootVolumeTask does not replace the root volume.
AWS: the task detaches the instance's root volume and attaches a new one — from the launch state, from an AMI, or from a prepared snapshot/volume — keeping the requested size, volume type, customer key and DeleteOnTermination; DescribeInstances then reports the new volume id in the root mapping, and the AMI/snapshot the task names resolves.
Emulator: no new root volume ever appears — the instance's root mapping keeps the original volume id ('a new root volume id not reached within 5s; last read vol-000000000000000ab'; 'the instance root mapping is [{... VolumeId: vol-000000000000000ab ...}]; expected the prepared volume'), and the AMI-sourced variant fails earlier still with 'An error occurred (InvalidSnapshot.NotFound) when calling the CreateVolume operation: Snapshot does not exist' for the snapshot the task should have created the replacement from.
Why: a client using root-volume replacement to re-key or resize an instance sees the task reported while the instance keeps its old root volume — silently losing the new size, type and customer key.
Fix: the CreateReplaceRootVolumeTask handler and the instance/volume state it mutates (including the snapshot it must register for the AMI-sourced form).
Traces: ec2__kms.replace-root-to-launch-state-keeps-size-type-and-the-customer-key, ec2__kms.replace-root-volume-with-a-prepared-cmk-volume-keeps-its-attributes-and-not-delete-on-termination, ec2__kms.replace-root-from-ami-keeps-the-larger-size-and-the-customer-key

## Evidence
Cause 1: 'the Encrypted=true copy reads Encrypted=True KmsKeyId=\'1ed2349a-6e5e-41e3-a948-ef302cc174aa\'; expected the named key's ARN'; 'root volume named its key by id; expected the key ARN \'arn:aws:kms:us-west-2:000000000000:key/ce519f90-...\', got \'ce519f90-...\''; 'the copy's snapshot names the alias as given'; 'snapshot of a volume under the source key reads Encrypted=True, KmsKeyId=\'a005f02b-...\'; expected the source key ARN'.
Cause 2: KeyError: 'KmsKeyId' when reading the copy's snapshot.
Cause 3: 'Encrypted=false on an encrypted AMI was answered (\'InvalidParameterValue\', "Invalid value \'false\' for encrypted. You cannot create an unencrypted copy of an encrypted snapshot.")' — expected ('InvalidRequest', 'Snapshot <snap-id> is encrypted. Creating unencrypted copy from an encrypted snapshot is not supported.').
Cause 4: '/dev/sdf volume Encrypted=False'.
Cause 5: 'a new root volume id not reached within 5s; last read \'vol-000000000000000ab\''; 'the instance root mapping is [{\'DeviceName\': \'/dev/xvda\', \'Ebs\': {... \'VolumeId\': \'vol-000000000000000ab\' ...}}]; expected the prepared volume'; botocore ClientError (InvalidSnapshot.NotFound) 'Snapshot does not exist' from CreateVolume.

## Steps to Reproduce
1. CopySnapshot/CopyImage/CreateVolume/RunInstances naming a KMS key by alias or bare key id, then DescribeSnapshots / DescribeImages / DescribeInstances -> the emulator echoes the alias or id where AWS reports the key ARN.
2. CopyImage(SourceImageId=<unencrypted ami>, Encrypted=True) with no KmsKeyId, then DescribeSnapshots on the copy's snapshot -> no KmsKeyId member.
3. CopyImage(SourceImageId=<ami with an encrypted snapshot>, Encrypted=False) -> emulator answers InvalidParameterValue with its own text; AWS answers InvalidRequest 'Snapshot <snap-id> is encrypted. Creating unencrypted copy from an encrypted snapshot is not supported.'
4. RunInstances with a BlockDeviceMapping whose SnapshotId is a snapshot encrypted under a customer key -> the created volume reads Encrypted=False.
5. CreateReplaceRootVolumeTask on a running instance (launch state, AMI, or a prepared snapshot) then DescribeInstances -> the root mapping still names the original volume id.
