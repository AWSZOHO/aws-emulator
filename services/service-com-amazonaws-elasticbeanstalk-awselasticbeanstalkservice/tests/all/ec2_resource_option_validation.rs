// SPDX-License-Identifier: CC0-1.0

//! Configuration option values that NAME AMAZON EC2 RESOURCES, driven end to end
//! over the service's awsQuery HTTP surface.
//!
//! RULE: an option value naming an Amazon EC2 resource is resolved against that
//! service's own records before the configuration is stored, and a configuration
//! naming a resource the account does not hold — or an instance-type set
//! spanning two processor architectures — is refused with
//! `ConfigurationValidationException` and nothing is created. The rule holds for
//! every write of a configuration set: `CreateConfigurationTemplate`,
//! `UpdateConfigurationTemplate`, `CreateEnvironment` and `UpdateEnvironment`.
//!
//! Each test is a TABLE over that class — which kind of reference the value
//! names, whether it resolves, and which write carries it — and every assertion
//! names its case and prints what the emulator actually answered.
//!
//! The Amazon EC2 records the references are resolved against are seeded in the
//! store of the service that OWNS them, on the one engine both services share,
//! so every id a row names is an id Amazon EC2 minted rather than a value
//! written out here.
//!
//! The harness is the one `lifecycle.rs` owns.

use service_com_amazonaws_ec2_amazonec2::state as ec2;

use crate::configuration_templates::{as_params, option_params};
use crate::harness::{wait_for_status, Emulator, SOLUTION_STACK, TEST_REGION};

/// The application every configuration below belongs to.
const APPLICATION: &str = "ec2-reference-app";

/// The namespaces and options whose values name an Amazon EC2 resource.
const LAUNCH_CONFIGURATION: &str = "aws:autoscaling:launchconfiguration";
/// See [`LAUNCH_CONFIGURATION`].
const EC2_VPC: &str = "aws:ec2:vpc";
/// See [`LAUNCH_CONFIGURATION`].
const EC2_INSTANCES: &str = "aws:ec2:instances";

/// The code Elastic Beanstalk refuses a configuration it cannot accept with.
const VALIDATION_CODE: &str = "ConfigurationValidationException";

/// The Amazon EC2 records a row resolves against: one VPC with a subnet and a
/// security group in it, a SECOND VPC with its own subnet, a key pair, and the
/// ids of a group and a subnet that were DELETED.
struct Network {
    vpc_id: String,
    subnet_id: String,
    group_id: String,
    key_name: String,
    other_subnet_id: String,
    deleted_group_id: String,
}

/// Seed [`Network`] in the Amazon EC2 store the shared engine carries.
fn seeded_network(emulator: &Emulator) -> Network {
    let state = ec2::service_state(emulator.engine().as_ref())
        .expect("the Amazon EC2 store is reachable on this engine");
    let mut store = state.lock();
    let vpc_id = store.insert_vpc(
        "10.0.0.0/16",
        false,
        "default",
        "available",
        TEST_REGION,
        Vec::new(),
    );
    let other_vpc_id = store.insert_vpc(
        "10.1.0.0/16",
        false,
        "default",
        "available",
        TEST_REGION,
        Vec::new(),
    );
    let mut subnet = |vpc_id: &str, cidr: &str| {
        store.insert_subnet(ec2::SubnetSpec {
            vpc_id: vpc_id.to_string(),
            cidr_block: cidr.to_string(),
            availability_zone: format!("{TEST_REGION}a"),
            availability_zone_id: "usw2-az1".to_string(),
            region: TEST_REGION.to_string(),
            state: "available".to_string(),
            default_for_az: false,
            map_public_ip_on_launch: false,
            tags: Vec::new(),
        })
    };
    let subnet_id = subnet(&vpc_id, "10.0.0.0/24");
    let other_subnet_id = subnet(&other_vpc_id, "10.1.0.0/24");
    let mut group = |name: &str| {
        store.insert_security_group(ec2::SecurityGroupSpec {
            vpc_id: vpc_id.clone(),
            group_name: name.to_string(),
            description: "a group of the environment's instances".to_string(),
            region: TEST_REGION.to_string(),
            tags: Vec::new(),
            ip_permissions: Vec::new(),
            ip_permissions_egress: Vec::new(),
        })
    };
    let group_id = group("kept");
    let deleted_group_id = group("deleted");
    // The DELETED group: a client that created one and deleted it leaves exactly
    // this — an id of the published form the account holds no group under.
    store.security_groups.remove(&deleted_group_id);
    let key_name = "deploy-key".to_string();
    store.insert_key_pair(ec2::KeyPairSpec {
        key_name: key_name.clone(),
        // A key pair is an Amazon EC2 resource of ONE Region, so the fixture pair belongs to
        // the Region these calls are signed for.
        region: TEST_REGION.to_string(),
        key_type: "rsa",
        key_fingerprint: "00:11:22:33:44:55:66:77".to_string(),
        public_key: "ssh-rsa AAAA deploy-key".to_string(),
        tags: Vec::new(),
        created_at: ::std::time::SystemTime::UNIX_EPOCH,
    });
    Network {
        vpc_id,
        subnet_id,
        group_id,
        key_name,
        other_subnet_id,
        deleted_group_id,
    }
}

/// One row: the case's name, the option settings the write carries, and the
/// refusal message it earns — `None` for a configuration the account's records
/// resolve.
struct Case {
    name: &'static str,
    settings: Vec<(String, String, String)>,
    refusal: Option<String>,
}

/// One option setting, in the form the shared encoder takes.
fn setting(namespace: &str, option_name: &str, value: &str) -> (String, String, String) {
    (
        namespace.to_string(),
        option_name.to_string(),
        value.to_string(),
    )
}

/// The rows: every kind of Amazon EC2 reference a configuration carries, in the
/// polarity that resolves and the polarity that does not.
fn cases(network: &Network) -> Vec<Case> {
    let Network {
        vpc_id,
        subnet_id,
        group_id,
        key_name,
        other_subnet_id,
        deleted_group_id,
    } = network;
    let absent_group = "sg-0a1b2c3d4e5f60718";
    vec![
        Case {
            name: "a security group the account holds",
            settings: vec![setting(LAUNCH_CONFIGURATION, "SecurityGroups", group_id)],
            refusal: None,
        },
        Case {
            name: "a security group that was deleted",
            settings: vec![setting(
                LAUNCH_CONFIGURATION,
                "SecurityGroups",
                deleted_group_id,
            )],
            refusal: Some(format!(
                "Configuration validation exception: Invalid option value: \
                 '{deleted_group_id}' (Namespace: '{LAUNCH_CONFIGURATION}', OptionName: \
                 'SecurityGroups'): The security group having id '{deleted_group_id}' does not \
                 exist"
            )),
        },
        Case {
            name: "a security group the account never held",
            settings: vec![setting(
                LAUNCH_CONFIGURATION,
                "SecurityGroups",
                absent_group,
            )],
            refusal: Some(format!(
                "Configuration validation exception: Invalid option value: '{absent_group}' \
                 (Namespace: '{LAUNCH_CONFIGURATION}', OptionName: 'SecurityGroups'): The \
                 security group having id '{absent_group}' does not exist"
            )),
        },
        Case {
            name: "two groups, one of them held and one of them not",
            settings: vec![setting(
                LAUNCH_CONFIGURATION,
                "SecurityGroups",
                &format!("{group_id},{absent_group}"),
            )],
            refusal: Some(format!(
                "Configuration validation exception: Invalid option value: '{absent_group}' \
                 (Namespace: '{LAUNCH_CONFIGURATION}', OptionName: 'SecurityGroups'): The \
                 security group having id '{absent_group}' does not exist"
            )),
        },
        Case {
            name: "a group named by NAME, which is resolved in a VPC and not here",
            settings: vec![setting(LAUNCH_CONFIGURATION, "SecurityGroups", "by-name")],
            refusal: None,
        },
        Case {
            name: "a key pair the account holds",
            settings: vec![setting(LAUNCH_CONFIGURATION, "EC2KeyName", key_name)],
            refusal: None,
        },
        Case {
            name: "a key pair the account does not hold",
            settings: vec![setting(LAUNCH_CONFIGURATION, "EC2KeyName", "no-such-key")],
            refusal: Some(format!(
                "Configuration validation exception: Invalid option value: 'no-such-key' \
                 (Namespace: '{LAUNCH_CONFIGURATION}', OptionName: 'EC2KeyName'): The key pair \
                 'no-such-key' does not exist"
            )),
        },
        Case {
            name: "a subnet of the configured VPC",
            settings: vec![
                setting(EC2_VPC, "VPCId", vpc_id),
                setting(EC2_VPC, "Subnets", subnet_id),
            ],
            refusal: None,
        },
        Case {
            name: "a subnet of ANOTHER VPC",
            settings: vec![
                setting(EC2_VPC, "VPCId", vpc_id),
                setting(EC2_VPC, "Subnets", other_subnet_id),
            ],
            refusal: Some(format!(
                "Configuration validation exception: Invalid option value: \
                 '[\"{other_subnet_id}\"]' (Namespace: '{EC2_VPC}', OptionName: 'Subnets'): The \
                 subnet '{other_subnet_id}' is not in VPC '{vpc_id}'."
            )),
        },
        Case {
            name: "subnets with no VPC configured, which there is nothing to compare against",
            settings: vec![setting(EC2_VPC, "Subnets", other_subnet_id)],
            refusal: None,
        },
        Case {
            name: "instance types of one architecture",
            settings: vec![setting(EC2_INSTANCES, "InstanceTypes", "t3.micro,t3.small")],
            refusal: None,
        },
        Case {
            name: "instance types of two architectures",
            settings: vec![setting(EC2_INSTANCES, "InstanceTypes", "t3.micro,t4g.micro")],
            refusal: Some(format!(
                "Configuration validation exception: Invalid option specification (Namespace: \
                 '{EC2_INSTANCES}', OptionName: 'InstanceTypes'): The selected instance types \
                 (t3.micro,t4g.micro) belong to different architectures. Choose instance types \
                 that are all part of the same architecture."
            )),
        },
    ]
}

/// The awsQuery parameters that send `settings` as a request's `OptionSettings`.
fn settings_params(settings: &[(String, String, String)]) -> Vec<(String, String)> {
    let rows: Vec<(&str, &str, &str, &str)> = settings
        .iter()
        .map(|(namespace, option_name, value)| {
            (
                namespace.as_str(),
                option_name.as_str(),
                value.as_str(),
                "",
            )
        })
        .collect();
    option_params(&rows)
}

/// An emulator holding [`APPLICATION`] and the seeded Amazon EC2 records.
async fn emulator_with_an_application() -> (Emulator, Network) {
    let emulator = Emulator::new();
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert_eq!(
        created.status, 200,
        "fixture: expected 200 from CreateApplication, got {} and body {}",
        created.status, created.body
    );
    let network = seeded_network(&emulator);
    (emulator, network)
}

/// RULE, on `CreateConfigurationTemplate`: a configuration naming an Amazon EC2
/// resource the account does not hold is refused, and one naming only resources
/// it holds is stored.
#[tokio::test]
async fn a_template_resolves_the_ec2_resources_its_options_name() {
    let (emulator, network) = emulator_with_an_application().await;
    for (index, case) in cases(&network).into_iter().enumerate() {
        let template = format!("template-{index}");
        let mut params = vec![
            ("ApplicationName".to_string(), APPLICATION.to_string()),
            ("TemplateName".to_string(), template.clone()),
            ("SolutionStackName".to_string(), SOLUTION_STACK.to_string()),
        ];
        params.extend(settings_params(&case.settings));
        let answer = emulator
            .call("CreateConfigurationTemplate", &as_params(&params))
            .await;
        match case.refusal.as_deref() {
            None => assert_eq!(
                answer.status, 200,
                "case {:?}: expected the configuration to be accepted, got {} and body {}",
                case.name, answer.status, answer.body
            ),
            Some(refusal) => {
                assert_eq!(
                    (answer.status, answer.error_code(), answer.error_message()),
                    (400, VALIDATION_CODE, refusal.to_string()),
                    "case {:?}: expected the refusal {refusal:?}, got {} and body {}",
                    case.name,
                    answer.status,
                    answer.body
                );
                // "The refused template is not created": a following read of it
                // has to answer that the application holds no such template.
                let described = emulator
                    .call(
                        "DescribeConfigurationSettings",
                        &[
                            ("ApplicationName", APPLICATION),
                            ("TemplateName", template.as_str()),
                        ],
                    )
                    .await;
                assert_eq!(
                    (described.status, described.error_code()),
                    (400, "InvalidParameterValue"),
                    "case {:?}: expected the refused template not to exist, got {} and body {}",
                    case.name,
                    described.status,
                    described.body
                );
            }
        }
    }
}

/// RULE, on `UpdateConfigurationTemplate`: repointing a stored configuration at
/// an Amazon EC2 resource the account does not hold is refused, and the template
/// keeps the configuration it held.
#[tokio::test]
async fn an_update_resolves_the_ec2_resources_its_options_name() {
    let (emulator, network) = emulator_with_an_application().await;
    for (index, case) in cases(&network).into_iter().enumerate() {
        // One baseline per row, so a row is judged on the configuration IT
        // carries rather than on what an earlier row left in the template.
        let baseline = format!("baseline-{index}");
        let mut params = vec![
            ("ApplicationName".to_string(), APPLICATION.to_string()),
            ("TemplateName".to_string(), baseline.clone()),
            ("SolutionStackName".to_string(), SOLUTION_STACK.to_string()),
        ];
        params.extend(settings_params(&[setting(
            LAUNCH_CONFIGURATION,
            "SecurityGroups",
            &network.group_id,
        )]));
        let created = emulator
            .call("CreateConfigurationTemplate", &as_params(&params))
            .await;
        assert_eq!(
            created.status, 200,
            "fixture: expected the baseline template to be created, got {} and body {}",
            created.status, created.body
        );

        let mut params = vec![
            ("ApplicationName".to_string(), APPLICATION.to_string()),
            ("TemplateName".to_string(), baseline.clone()),
        ];
        params.extend(settings_params(&case.settings));
        let answer = emulator
            .call("UpdateConfigurationTemplate", &as_params(&params))
            .await;
        let expected_status = if case.refusal.is_some() { 400 } else { 200 };
        assert_eq!(
            answer.status, expected_status,
            "case {:?}: expected status {expected_status}, got {} and body {}",
            case.name, answer.status, answer.body
        );
        if let Some(refusal) = case.refusal {
            assert_eq!(
                (answer.error_code(), answer.error_message()),
                (VALIDATION_CODE, refusal.clone()),
                "case {:?}: expected the refusal {refusal:?}, got body {}",
                case.name,
                answer.body
            );
            // The template keeps the configuration it held: the group it was
            // created with is still the one its settings name.
            let described = emulator
                .call(
                    "DescribeConfigurationSettings",
                    &[
                        ("ApplicationName", APPLICATION),
                        ("TemplateName", baseline.as_str()),
                    ],
                )
                .await;
            let groups: Vec<String> = described
                .elements_at("ConfigurationSettings/member/OptionSettings/member")
                .iter()
                .filter(|member| member.value("OptionName") == Some("SecurityGroups"))
                .filter_map(|member| member.value("Value").map(str::to_string))
                .collect();
            assert!(
                groups.contains(&network.group_id),
                "case {:?}: expected the template to keep the group it held, got {groups:?}",
                case.name
            );
        }
    }
}

/// RULE, on `CreateEnvironment`: a launch naming an Amazon EC2 resource the
/// account does not hold is refused and no environment is left behind.
#[tokio::test]
async fn a_launch_resolves_the_ec2_resources_its_options_name() {
    let (emulator, network) = emulator_with_an_application().await;
    for (index, case) in cases(&network).into_iter().enumerate() {
        let environment = format!("ec2-ref-env-{index}");
        let mut params = vec![
            ("ApplicationName".to_string(), APPLICATION.to_string()),
            ("EnvironmentName".to_string(), environment.clone()),
            ("SolutionStackName".to_string(), SOLUTION_STACK.to_string()),
        ];
        params.extend(settings_params(&case.settings));
        let answer = emulator
            .call("CreateEnvironment", &as_params(&params))
            .await;
        match case.refusal {
            None => assert_eq!(
                answer.status, 200,
                "case {:?}: expected the launch to be accepted, got {} and body {}",
                case.name, answer.status, answer.body
            ),
            Some(refusal) => {
                assert_eq!(
                    (answer.status, answer.error_code(), answer.error_message()),
                    (400, VALIDATION_CODE, refusal.clone()),
                    "case {:?}: expected the refusal {refusal:?}, got {} and body {}",
                    case.name,
                    answer.status,
                    answer.body
                );
                let described = emulator
                    .call(
                        "DescribeEnvironments",
                        &[("EnvironmentNames.member.1", environment.as_str())],
                    )
                    .await;
                let found = described.values_at("Environments/member/EnvironmentName");
                assert!(
                    found.is_empty(),
                    "case {:?}: expected no environment to be left behind, got {found:?}",
                    case.name
                );
            }
        }
    }
}

/// RULE, on `UpdateEnvironment`: reconfiguring a RUNNING environment onto an
/// Amazon EC2 resource the account does not hold is refused, and the environment
/// keeps the configuration it ran.
#[tokio::test]
async fn an_environment_update_resolves_the_ec2_resources_its_options_name() {
    let (emulator, network) = emulator_with_an_application().await;
    for (index, case) in cases(&network).into_iter().enumerate() {
        // One environment per row, launched with the group the account holds, so
        // a row is judged on the configuration IT asks for rather than on what an
        // earlier row left behind.
        let environment = format!("ec2-upd-env-{index}");
        let mut params = vec![
            ("ApplicationName".to_string(), APPLICATION.to_string()),
            ("EnvironmentName".to_string(), environment.clone()),
            ("SolutionStackName".to_string(), SOLUTION_STACK.to_string()),
        ];
        params.extend(settings_params(&[setting(
            LAUNCH_CONFIGURATION,
            "SecurityGroups",
            &network.group_id,
        )]));
        let launched = emulator
            .call("CreateEnvironment", &as_params(&params))
            .await;
        assert_eq!(
            launched.status, 200,
            "fixture: expected the environment to launch, got {} and body {}",
            launched.status, launched.body
        );
        // "Must be Ready": an update reconfigures a RUNNING environment, so the
        // row waits for the CONDITION the call needs rather than for the clock.
        wait_for_status(&emulator, case.name, &environment, "Ready").await;

        let mut params = vec![
            ("ApplicationName".to_string(), APPLICATION.to_string()),
            ("EnvironmentName".to_string(), environment.clone()),
        ];
        params.extend(settings_params(&case.settings));
        let answer = emulator
            .call("UpdateEnvironment", &as_params(&params))
            .await;
        let expected_status = if case.refusal.is_some() { 400 } else { 200 };
        assert_eq!(
            answer.status, expected_status,
            "case {:?}: expected status {expected_status}, got {} and body {}",
            case.name, answer.status, answer.body
        );
        if let Some(refusal) = case.refusal {
            assert_eq!(
                (answer.error_code(), answer.error_message()),
                (VALIDATION_CODE, refusal.clone()),
                "case {:?}: expected the refusal {refusal:?}, got body {}",
                case.name,
                answer.body
            );
            // The environment keeps the configuration it ran: the group it was
            // launched with is still the one its deployed settings name.
            let described = emulator
                .call(
                    "DescribeConfigurationSettings",
                    &[
                        ("ApplicationName", APPLICATION),
                        ("EnvironmentName", environment.as_str()),
                    ],
                )
                .await;
            let groups: Vec<String> = described
                .elements_at("ConfigurationSettings/member/OptionSettings/member")
                .iter()
                .filter(|member| member.value("OptionName") == Some("SecurityGroups"))
                .filter_map(|member| member.value("Value").map(str::to_string))
                .collect();
            assert!(
                groups.contains(&network.group_id),
                "case {:?}: expected the environment to keep the group it ran with, got \
                 {groups:?}",
                case.name
            );
        }
    }
}
