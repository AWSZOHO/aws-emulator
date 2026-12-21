Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.dwin-windows-password-data-decrypts-with-its-key-pair
Issue-Key: ec2__ssm.dwin-windows-password-data-decrypts-with-its-key-pair|run#37|Timeout|linux_password = ec2.get_password_data(InstanceId=linux_id)
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 1cf5bc797aa7c95807f7f3adf7efaf68e19ab825

# ec2__ssm: GetPasswordData never yields a key-pair-encrypted Administrator password for a Windows instance, so the password-data scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `1cf5bc797aa7c95807f7f3adf7efaf68e19ab825`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPasswordData

## Description
Cause 1 of 1: an instance launched from a Windows-platform AMI never publishes encrypted password data, so the GetPasswordData poll never settles and the check is killed at the suite's 60 s budget having asserted nothing.

AWS: Smithy (com.amazonaws.ec2#AmazonEC2) models GetPasswordData with input {InstanceId (required), DryRun} and output {instanceId, timestamp, passwordData (sensitive)} and declares no errors, so the call always answers 200. For an instance launched from a Windows AMI (DescribeImages sets Platform='windows' only for Windows images) EC2 eventually returns a non-empty base64 passwordData that is the generated Administrator password RSA-encrypted to the public half of the key pair named in RunInstances' KeyName: it decrypts with that key pair's private key and with no other, and the blob is exactly one RSA block under that modulus. For an instance launched from a non-Windows AMI passwordData stays the empty string for the life of the instance, and the Windows blob remains readable meanwhile.
Emulator: nothing in that flow is ever observed. The scenario consumes the whole per-check budget ('Error: Check timed out after 60.0s') while polling ec2:GetPasswordData for a non-empty passwordData, so no assertion about status, error code or message is reached at all; what diverges is that the awaited blob never materializes. Hypothesis: a launch from a Windows AMI never generates or stores a key-pair-encrypted Administrator password in instance state, so GetPasswordData keeps answering 200 with passwordData='' and the predicate can never be satisfied.
Why: every client that bootstraps a Windows host — `aws ec2 get-password-data --priv-launch-key`, the console's 'Get Windows password', Terraform's get_password_data/windows_password_data, and any RDP/WinRM automation that waits for the Administrator credential — blocks until its own timeout instead of obtaining a password, and the negative half of the behaviour (a Linux instance launched from the same key pair must never publish password data) cannot be distinguished from the positive half because neither produces anything.
Fix: the EC2 GetPasswordData handler together with the RunInstances/instance-state code that must mint, RSA-encrypt to the launch key pair and store the Administrator password when the launch AMI's platform is Windows; the handler then serves that stored blob (and the empty string for non-Windows launches).
Traces: ec2__ssm.dwin-windows-password-data-decrypts-with-its-key-pair.

Related open issues, neither of which the replay marked as owning this check: 20261215T112216Z-ec2-ssm-a-windows-instance-never-publishes-encrypted.md describes the same symptom but its recorded replay key no longer matches this failure, so the check is still unowned and re-filed here; 20261209T142827Z-ec2-ssm-... and 20261209T142827Z-ec2-volume-and-snapshot-timestamps-mis-serialized-and.md touch the same response builder only for the omitted timestamp member on an already-populated response; 20261206T075757Z-ec2-ssm-2-causes-aws-runpowershellscript-on-a.md covers the Windows Run Command interpreter, not password generation.

## Evidence
Failing check ec2__ssm.dwin-windows-password-data-decrypts-with-its-key-pair, verdict [mismatch], detail 'Error: Check timed out after 60.0s'.

Expected (AWS): after ec2:CreateKeyPair(KeyType='rsa', KeyFormat='pem') and RunInstances of the AMI resolved from SSM parameter /aws/service/ami-windows-latest/Windows_Server-2022-English-Full-Base with that KeyName, polling ec2:GetPasswordData(InstanceId=<windows id>) answers 200 with InstanceId echoing the requested instance and a non-empty passwordData whose base64 decodes to exactly one RSA block under the key pair's modulus, decrypts under that key pair's private key to a printable, whitespace-free password of at least 12 characters, and does NOT decrypt under a second, different key pair; ec2:GetPasswordData(InstanceId=<linux instance launched from the same key pair in the same subnet>) answers 200 with passwordData == '' throughout a window the Windows instance has already beaten, while the Windows blob is still non-empty.

Actual (emulator): the check never reaches any of those assertions — it is still polling GetPasswordData when the harness kills it at the 60 s budget, i.e. a non-empty passwordData is never observed for the Windows instance. Instance ids, key-pair names, AMI ids, the password itself and timestamps are per-run values; the requirement is that a Windows launch produces a non-empty blob decryptable only by its launch key pair, and a non-Windows launch produces an empty one.

## Steps to Reproduce
1. ssm:GetParameter /aws/service/ami-windows-latest/Windows_Server-2022-English-Full-Base and confirm ec2:DescribeImages reports Platform='windows' for the returned AMI; resolve /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 and confirm it reports no Platform member.
2. ec2:CreateKeyPair twice (KeyType='rsa', KeyFormat='pem'), keeping both KeyMaterial blobs; confirm the two moduli differ.
3. Create a VPC, a subnet in an AZ offering both t3.large and t3.micro, and a security group.
4. ec2:RunInstances the Windows AMI as t3.large with KeyName set to the first key pair, into that subnet.
5. Poll ec2:GetPasswordData(InstanceId=<windows id>) — it must eventually return a non-empty passwordData that decrypts with the first key pair's private key and fails to decrypt with the second's. The emulator keeps returning an empty passwordData.
6. ec2:RunInstances the Amazon Linux AMI as t3.micro with the same KeyName into the same subnet and poll ec2:GetPasswordData on it: passwordData must stay '' while the Windows blob is still non-empty.
7. Re-replay check ec2__ssm.dwin-windows-password-data-decrypts-with-its-key-pair.
