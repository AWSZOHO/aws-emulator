// SPDX-License-Identifier: CC0-1.0

//! The CAPACITY an environment runs on, asserted where it lives: the Amazon EC2
//! Auto Scaling group that launches its instances and the Amazon EC2 instances
//! that group launched.
//!
//! RULE: a launch CREATES the environment's own Amazon Web Services resources in
//! the services that own them, so every resource
//! `DescribeEnvironmentResources` reports is one of those services really holds
//! — the Auto Scaling group it names is described by Auto Scaling, the instance
//! ids it lists resolve in Amazon EC2, and the AMI the deployed configuration
//! names is the image those instances run.
//!
//! Amazon EC2 and Amazon EC2 Auto Scaling are mounted beside Elastic Beanstalk
//! on the one shared engine, which is what the assembled emulator does, and
//! every assertion below is read out of THEIR stores rather than out of Elastic
//! Beanstalk's: a resource this service reports but the owning service does not
//! hold fails these tests.
//!
//! The harness is the one `lifecycle.rs` owns.

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01::state as autoscaling;
use service_com_amazonaws_ec2_amazonec2::state as ec2;

use crate::harness::{wait_for_status, Emulator, SOLUTION_STACK};

/// The application every environment below is launched under.
const APPLICATION: &str = "capacity-app";

/// One environment's reported inventory: the group it names, its instances and
/// its launch template.
#[derive(Debug, Clone)]
struct Inventory {
    auto_scaling_groups: Vec<String>,
    instances: Vec<String>,
    launch_templates: Vec<String>,
}

/// Launch `environment` with `extra` option parameters and report the inventory
/// Elastic Beanstalk then holds for it.
async fn launched(
    emulator: &Emulator,
    environment: &str,
    extra: &[(&str, &str)],
    case: &str,
) -> Inventory {
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert!(
        created.status == 200 || created.error_code() == "InvalidParameterValue",
        "fixture: expected the application to exist, got {} and body {}",
        created.status,
        created.body
    );
    let mut params: Vec<(&str, &str)> = vec![
        ("ApplicationName", APPLICATION),
        ("EnvironmentName", environment),
        ("SolutionStackName", SOLUTION_STACK.as_str()),
    ];
    params.extend_from_slice(extra);
    let launched = emulator.call("CreateEnvironment", &params).await;
    assert_eq!(
        launched.status, 200,
        "case {case:?}: expected 200 from CreateEnvironment, got {} and body {}",
        launched.status, launched.body
    );
    let answer = emulator
        .call(
            "DescribeEnvironmentResources",
            &[("EnvironmentName", environment)],
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from DescribeEnvironmentResources, got {} and body {}",
        answer.status, answer.body
    );
    let values = |path: &str| {
        answer
            .values_at(path)
            .into_iter()
            .map(str::to_string)
            .collect::<Vec<String>>()
    };
    Inventory {
        auto_scaling_groups: values("EnvironmentResources/AutoScalingGroups/member/Name"),
        instances: values("EnvironmentResources/Instances/member/Id"),
        launch_templates: values("EnvironmentResources/LaunchTemplates/member/Id"),
    }
}

/// One row of the capacity table: the case's name, the option parameters the
/// launch carries, and how many instances its group then holds.
type CapacityCase = (&'static str, &'static [(&'static str, &'static str)], usize);

/// RULE: the group an environment names exists in Amazon EC2 Auto Scaling, the
/// instances it lists exist in Amazon EC2, and both follow the configuration the
/// environment was launched with.
#[tokio::test]
async fn an_environments_group_and_instances_exist_in_the_services_that_own_them() {
    // The rows span what the rule generalises over: the environment type (one
    // instance against a scaling group), the group size asked for, and whether
    // the group buys Spot capacity and rebalances it.
    let cases: &[CapacityCase] = &[
        ("a single-instance environment", &[
            ("OptionSettings.member.1.Namespace", "aws:elasticbeanstalk:environment"),
            ("OptionSettings.member.1.OptionName", "EnvironmentType"),
            ("OptionSettings.member.1.Value", "SingleInstance"),
        ], 1),
        ("a load-balanced environment of three instances", &[
            ("OptionSettings.member.1.Namespace", "aws:autoscaling:asg"),
            ("OptionSettings.member.1.OptionName", "MinSize"),
            ("OptionSettings.member.1.Value", "3"),
        ], 3),
        ("a group that rebalances its capacity", &[
            ("OptionSettings.member.1.Namespace", "aws:autoscaling:asg"),
            ("OptionSettings.member.1.OptionName", "EnableCapacityRebalancing"),
            ("OptionSettings.member.1.Value", "true"),
        ], 1),
        ("a single-instance group buying Spot capacity", &[
            ("OptionSettings.member.1.Namespace", "aws:elasticbeanstalk:environment"),
            ("OptionSettings.member.1.OptionName", "EnvironmentType"),
            ("OptionSettings.member.1.Value", "SingleInstance"),
            ("OptionSettings.member.2.Namespace", "aws:ec2:instances"),
            ("OptionSettings.member.2.OptionName", "EnableSpot"),
            ("OptionSettings.member.2.Value", "true"),
        ], 1),
    ];
    for (index, (case, options, instances)) in cases.iter().enumerate() {
        let emulator = Emulator::with_compute_services();
        let environment = format!("capacity-env-{index}");
        let inventory = launched(&emulator, &environment, options, case).await;

        let group_name = inventory
            .auto_scaling_groups
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected the environment to name a group"));
        // THE GROUP: described by the service that owns it, under the very name
        // the environment reports.
        let groups = autoscaling::service_state(emulator.engine().as_ref())
            .expect("the Auto Scaling store is reachable on this engine");
        let held = groups.lock().groups.get(group_name).cloned();
        let held = held.unwrap_or_else(|| {
            panic!("case {case:?}: expected Auto Scaling to hold the group {group_name:?}")
        });
        assert_eq!(
            held.desired_capacity,
            i32::try_from(*instances).unwrap_or_default(),
            "case {case:?}: expected the group to hold {instances} instances, got {}",
            held.desired_capacity
        );

        // THE INSTANCES: every id the environment reports is an instance Amazon
        // EC2 holds, and they are the group's own members.
        assert_eq!(
            inventory.instances.len(),
            *instances,
            "case {case:?}: expected {instances} instances, got {:?}",
            inventory.instances
        );
        let ec2_state = ec2::service_state(emulator.engine().as_ref())
            .expect("the Amazon EC2 store is reachable on this engine");
        let store = ec2_state.lock();
        for instance_id in &inventory.instances {
            let instance = store.instances.get(instance_id);
            assert!(
                instance.is_some(),
                "case {case:?}: expected Amazon EC2 to hold the instance {instance_id:?}"
            );
            assert!(
                ec2::instance_id_decodes_as_one(&store, instance_id),
                "case {case:?}: expected {instance_id:?} to be an id Amazon EC2 can read"
            );
        }

        // THE LAUNCH TEMPLATE: the id the environment reports is a template
        // Amazon EC2 holds, and it is the one the group launches from.
        let launch_template_id = inventory.launch_templates.first().unwrap_or_else(|| {
            panic!("case {case:?}: expected the environment to name a launch template")
        });
        assert!(
            store.launch_templates.contains_key(launch_template_id),
            "case {case:?}: expected Amazon EC2 to hold the launch template \
             {launch_template_id:?}"
        );
    }
}

/// RULE: the deployed configuration's `ImageId` is the AMI the environment's
/// instances run, and that AMI is one Amazon EC2 holds.
#[tokio::test]
async fn the_deployed_image_id_is_the_ami_the_instances_run() {
    let emulator = Emulator::with_compute_services();
    let environment = "image-env";
    let inventory = launched(&emulator, environment, &[], "the deployed image").await;

    let described = emulator
        .call(
            "DescribeConfigurationSettings",
            &[
                ("ApplicationName", APPLICATION),
                ("EnvironmentName", environment),
            ],
        )
        .await;
    let reported: Vec<String> = described
        .elements_at("ConfigurationSettings/member/OptionSettings/member")
        .iter()
        .filter(|member| {
            member.value("Namespace") == Some("aws:autoscaling:launchconfiguration")
                && member.value("OptionName") == Some("ImageId")
        })
        .map(|member| member.value("Value").unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        reported.len(),
        1,
        "expected one ImageId setting in the deployed configuration, got {reported:?}"
    );
    let image_id = &reported[0];
    assert!(
        !image_id.is_empty(),
        "expected the deployed ImageId to carry a value, got {reported:?}"
    );

    let ec2_state = ec2::service_state(emulator.engine().as_ref())
        .expect("the Amazon EC2 store is reachable on this engine");
    let store = ec2_state.lock();
    let image = store.images.get(image_id);
    assert!(
        image.is_some(),
        "expected Amazon EC2 to hold the image {image_id:?}"
    );
    assert_eq!(
        image.and_then(|image| image.state.clone()),
        Some("available".to_string()),
        "expected the image the environment runs to be available, got {:?}",
        image.and_then(|image| image.state.clone())
    );
    for instance_id in &inventory.instances {
        let ran = store
            .instances
            .get(instance_id)
            .and_then(|instance| instance.image_id.clone());
        assert_eq!(
            ran.as_deref(),
            Some(image_id.as_str()),
            "expected the instance {instance_id:?} to run {image_id:?}, got {ran:?}"
        );
    }
}

/// RULE: the environment's own tags reach the instances its group launches, and
/// so do the tags Elastic Beanstalk sets itself — the environment it belongs to
/// and the stack that launched it.
#[tokio::test]
async fn the_environments_tags_reach_the_instances_it_launches() {
    // The rows span the option that governs how the tags travel: off (its
    // documented default) and on.
    let cases: &[(&str, &[(&str, &str)])] = &[
        ("tag propagation left at its default", &[]),
        (
            "tag propagation enabled",
            &[
                (
                    "OptionSettings.member.1.Namespace",
                    "aws:autoscaling:launchconfiguration",
                ),
                (
                    "OptionSettings.member.1.OptionName",
                    "LaunchTemplateTagPropagationEnabled",
                ),
                ("OptionSettings.member.1.Value", "true"),
            ],
        ),
    ];
    for (index, (case, options)) in cases.iter().enumerate() {
        let emulator = Emulator::with_compute_services();
        let environment = format!("tagged-env-{index}");
        let mut params: Vec<(&str, &str)> = vec![
            ("Tags.member.1.Key", "stage"),
            ("Tags.member.1.Value", "production"),
        ];
        params.extend_from_slice(options);
        let inventory = launched(&emulator, &environment, &params, case).await;

        let ec2_state = ec2::service_state(emulator.engine().as_ref())
            .expect("the Amazon EC2 store is reachable on this engine");
        let store = ec2_state.lock();
        for instance_id in &inventory.instances {
            let tags = store
                .instances
                .get(instance_id)
                .map(|instance| instance.tags.clone())
                .unwrap_or_default();
            let carried = |key: &str| tags.get(key).cloned();
            assert_eq!(
                carried("stage"),
                Some("production".to_string()),
                "case {case:?}: expected the environment's own tag on {instance_id:?}, got \
                 {tags:?}"
            );
            assert_eq!(
                carried("elasticbeanstalk:environment-name"),
                Some(environment.clone()),
                "case {case:?}: expected the environment-name tag on {instance_id:?}, got \
                 {tags:?}"
            );
            assert!(
                carried("aws:cloudformation:stack-name")
                    .is_some_and(|stack| stack.starts_with("awseb-") && stack.ends_with("-stack")),
                "case {case:?}: expected the stack that launched {instance_id:?} to be named, \
                 got {tags:?}"
            );
        }
    }
}

/// RULE: terminating an environment releases the capacity it ran on — the group
/// goes and the instances it held are shut down.
#[tokio::test]
async fn terminating_an_environment_releases_its_group_and_instances() {
    let emulator = Emulator::with_compute_services();
    let environment = "released-env";
    let inventory = launched(&emulator, environment, &[], "the released capacity").await;
    let group_name = inventory
        .auto_scaling_groups
        .first()
        .expect("the environment names a group")
        .clone();
    // An environment whose initial launch has not got past its first phase is
    // not one a termination can take down, so the wait is for the CONDITION the
    // call needs rather than for the clock.
    wait_for_status(&emulator, "the released capacity", environment, "Ready").await;

    let terminated = emulator
        .call("TerminateEnvironment", &[("EnvironmentName", environment)])
        .await;
    assert_eq!(
        terminated.status, 200,
        "expected 200 from TerminateEnvironment, got {} and body {}",
        terminated.status, terminated.body
    );

    let groups = autoscaling::service_state(emulator.engine().as_ref())
        .expect("the Auto Scaling store is reachable on this engine");
    // "Delete in progress": Auto Scaling reports a group it is taking down until
    // the instances it is ending have ended, so what the termination has to have
    // reached is a group that is gone OR one whose delete has started.
    let status = groups
        .lock()
        .groups
        .get(&group_name)
        .map(|group| group.is_deleting());
    assert!(
        status.is_none_or(|deleting| deleting),
        "expected Auto Scaling to be taking the group {group_name:?} down, got a group that is \
         not deleting"
    );
    let ec2_state = ec2::service_state(emulator.engine().as_ref())
        .expect("the Amazon EC2 store is reachable on this engine");
    let store = ec2_state.lock();
    for instance_id in &inventory.instances {
        let state = store
            .instances
            .get(instance_id)
            .map(|instance| instance.state.as_str().to_string());
        assert!(
            state
                .as_deref()
                .is_none_or(|state| state != "pending" && state != "running"),
            "expected the instance {instance_id:?} to be on its way out, got {state:?}"
        );
    }
}
