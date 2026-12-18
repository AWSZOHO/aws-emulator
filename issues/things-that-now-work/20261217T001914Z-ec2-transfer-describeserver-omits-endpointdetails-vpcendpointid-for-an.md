Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__transfer.vpc-as2-server-agreement-with-both-directory-forms-rejected
Issue-Key: ec2__transfer.vpc-as2-server-agreement-with-both-directory-forms-rejected|run#29|KeyError|endpoint_id = server["EndpointDetails"]["VpcEndpointId"]
Issue-Finder-Service: com.amazonaws.transfer#TransferService
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.transfer#TransferService
Issue-Commit: 5fe00ab4708bd52ae7e90c479cd5ca5b9f7fb51c

# ec2__transfer: DescribeServer omits EndpointDetails.VpcEndpointId for an EndpointType=VPC server, so no VPC endpoint can be resolved in EC2 (1 cause)

> _Note: this issue was identified against the code base at commit `5fe00ab4708bd52ae7e90c479cd5ca5b9f7fb51c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeServer

## Description
Cause 1 of 1 — a Transfer Family server created with EndpointType=VPC is described without EndpointDetails.VpcEndpointId (failing check: ec2__transfer.vpc-as2-server-agreement-with-both-directory-forms-rejected).
AWS: Smithy: EndpointDetails$VpcEndpointId, target VpcEndpointId, @length min=max=22, @pattern ^vpce-[0-9a-f]{17}$; EndpointDetails$SecurityGroupIds states the contract outright — "While SecurityGroupIds appears in the response syntax ... this field is not populated in DescribeServer responses ... To retrieve current security group information, use the EC2 DescribeVpcEndpoints API with the VpcEndpointId returned in the response". So DescribeServer on a VPC-hosted server returns the id of the VPC endpoint Transfer created on the caller's behalf, and EC2 DescribeVpcEndpoints resolves that id to an endpoint in the VpcId and SubnetIds the CreateServer request named, with a ServiceName that is a cell of the region's transfer.server endpoint service (com.amazonaws.<region>.transfer.server.c-<digits>).
Emulator: after CreateServer(Protocols=['AS2'], Domain='S3', EndpointType='VPC', EndpointDetails={'VpcId','SubnetIds'}) reaches State ONLINE, the DescribeServer response's EndpointDetails has no VpcEndpointId member — the check dies with KeyError: 'VpcEndpointId'. Nothing indicates a vpce- was created in EC2 state for the server.
Why: a client that hosts a server in its own VPC cannot find the endpoint the service placed there — it cannot verify the VPC/subnet placement, cannot modify the endpoint's security groups through EC2, and cannot resolve the endpoint's DNS names. Every VPC-endpoint flow stops at this one absent member; here it also prevented the check from ever exercising the CreateAgreement directory-form refusal that follows it.
Fix: the CreateServer handler's EndpointType=VPC path (provision a VPC endpoint in EC2 state in the requested VpcId/SubnetIds, under the transfer.server endpoint service) and the DescribeServer EndpointDetails projection that must report its id.

## Evidence
Expected: DescribeServer(ServerId='s-<17 hex>')["Server"]["EndpointDetails"]["VpcEndpointId"] == a 'vpce-<17 hex>' id, which ec2.DescribeVpcEndpoints(VpcEndpointIds=[id]) resolves to an endpoint with VpcId == the request's VPC, SubnetIds containing the request's subnet, and ServiceName matching com.amazonaws.<region>.transfer.server.c-<digits>.
Actual: KeyError: 'VpcEndpointId' at check_ec2__transfer_vpc_as2_server_agreement_with_both_directory_forms_rejected.py line 169 — the server reached State 'ONLINE' but EndpointDetails carries no VpcEndpointId.

## Steps to Reproduce
1. ec2.CreateVpc(CidrBlock='10.73.0.0/16') and ec2.CreateSubnet in an AZ offered by com.amazonaws.<region>.transfer.server.
2. transfer.CreateServer(Protocols=['AS2'], ProtocolDetails={'As2Transports':['HTTP']}, Domain='S3', EndpointType='VPC', EndpointDetails={'VpcId': vpc, 'SubnetIds': [subnet]}).
3. Poll transfer.DescribeServer(ServerId=...) until Server.State == 'ONLINE'.
4. Read Server.EndpointDetails.VpcEndpointId — absent; and ec2.DescribeVpcEndpoints shows no endpoint for the server.
