// SPDX-License-Identifier: CC0-1.0

//! The program an instance's GUEST reports how long it has been UP with — driven through the
//! operations that own the instance (`ec2Query`, the crate's shared [`super::ec2_query`] harness)
//! and the one seam a program of that guest runs through
//! ([`ec2::state::ComAmazonawsEc2Amazonec2State::run_in_instance_guest`]), which is what the agent
//! inside a guest delivers a script to.
//!
//! RULE: the guest of a running, booted instance provides the base image's uptime program, and it
//! answers out of the instant THAT BOOT came up — the option asking for the boot instant writes it
//! as the civil calendar date and time to the second, a bare invocation writes the report of how
//! long the machine has been up, and both exit zero with nothing on standard error. The instant
//! does not move while a boot is up, and a reboot starts a new boot, so reading it before and
//! after an in-place change is what tells a client whether the machine restarted.
//!
//! The rows differ along what the rule generalises over: the FORM the invocation asks for (the
//! boot instant by its short and long option, the worded span, the bare report), whether the
//! program is invoked by name or through a command substitution a script reads a field out of,
//! and which boot of the guest answers it.

use std::time::Duration;

use chrono::Timelike as _;
use ec2::state::guest_uptime::BOOT_INSTANT_FORMAT;
use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec, TRANSITION_DELAY};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element};

/// The Region every call here is signed for; it only selects the ec2Query envelope.
const REGION: &str = "us-west-2";

/// How long the waits below may go on for before the test gives up: far above the span the
/// conditions they wait for need on any host, so a slow host does not fail a claim about the
/// guest.
const GENEROUS_DEADLINE: Duration = Duration::from_secs(60);

/// How often those waits look again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One emulator over its own engine, with one AMI of the calling account seeded the way a
/// register operation would store it — answered beside the engine and the image id.
fn emulator() -> (
    MultiServiceRouter,
    std::sync::Arc<engine::InMemoryEngine>,
    String,
) {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = {
        let store = engine.state::<Ec2State>();
        let mut guard = store.lock();
        guard.insert_image(ImageSpec {
            name: "al2023-ami-2023.6.20241111.0-kernel-6.1-x86_64".to_string(),
            ..ImageSpec::default()
        })
    };
    (router, engine, image_id)
}

/// Launch one instance and answer its id.
async fn launch(router: &MultiServiceRouter, case: &str, image_id: &str) -> String {
    let (status, body) = call(
        router,
        REGION,
        "RunInstances",
        &[
            p("ImageId", image_id),
            p("InstanceType", "t3.micro"),
            p("MinCount", "1"),
            p("MaxCount", "1"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: RunInstances must succeed, got {status}: {body}"
    );
    element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must report an instance: {body}"))
}

/// Run `script` in that instance's guest and answer the lines it wrote, requiring that it ran at
/// all, that it succeeded and that it wrote nothing to its standard error — which is where a
/// shell writes its diagnostic for a program the guest does not have.
fn in_guest(
    engine: &engine::InMemoryEngine,
    case: &str,
    instance_id: &str,
    script: &str,
) -> Vec<String> {
    let state = ec2::state::service_state(engine).expect("the EC2 store");
    let mut store = state.lock();
    let run = store
        .run_in_instance_guest(instance_id, &[script.to_string()])
        .unwrap_or_else(|| panic!("case {case:?}: the guest of {instance_id} must run a program"));
    assert_eq!(
        run.status, 0,
        "case {case:?}: expected the program to succeed, got status {status} with errors {errors:?}",
        status = run.status,
        errors = run.errors
    );
    assert!(
        run.errors.is_empty(),
        "case {case:?}: expected nothing on standard error, got {errors:?}",
        errors = run.errors
    );
    run.output
}

/// The one line `script` wrote, as a trimmed string.
fn one_line(engine: &engine::InMemoryEngine, case: &str, instance_id: &str, script: &str) -> String {
    let written = in_guest(engine, case, instance_id, script);
    assert_eq!(
        written.len(),
        1,
        "case {case:?}: expected one line, got {written:?}"
    );
    written[0].clone()
}

/// The boot instant the guest reports now, read the way a client reads it: through a command
/// substitution whose value it parses with the fixed form.
fn boot_instant(
    engine: &engine::InMemoryEngine,
    case: &str,
    instance_id: &str,
) -> chrono::NaiveDateTime {
    let line = one_line(engine, case, instance_id, "echo BOOTTIME=$(uptime -s)");
    let value = line
        .strip_prefix("BOOTTIME=")
        .unwrap_or_else(|| panic!("case {case:?}: expected a BOOTTIME field, got {line:?}"));
    chrono::NaiveDateTime::parse_from_str(value.trim(), BOOT_INSTANT_FORMAT).unwrap_or_else(|_| {
        panic!(
            "case {case:?}: expected the boot instant as {BOOT_INSTANT_FORMAT}, got {value:?} \
             in {line:?}"
        )
    })
}

/// The instant the boot this instance is up on was recorded with, as the store holds it and the
/// fixed form writes it: what the program answers out of.
fn recorded_boot_instant(
    engine: &engine::InMemoryEngine,
    case: &str,
    instance_id: &str,
) -> chrono::NaiveDateTime {
    let state = ec2::state::service_state(engine).expect("the EC2 store");
    let store = state.lock();
    let booted_at = store
        .instances
        .get(instance_id)
        .and_then(|instance| instance.boots.last())
        .unwrap_or_else(|| panic!("case {case:?}: the instance must be up on a boot"))
        .booted_at;
    chrono::DateTime::<chrono::Utc>::from(booted_at)
        .naive_utc()
        .with_nanosecond(0)
        .unwrap_or_else(|| panic!("case {case:?}: the boot instant must be a civil date-time"))
}

/// Wait until the clock has moved into a LATER second than `instant` falls in, which is the
/// condition the comparison across a reboot rests on: a boot materialised after this is written
/// as a later instant than one written before it. Looked for again until it holds, never slept
/// out.
async fn until_the_clock_passes(case: &str, instant: chrono::NaiveDateTime) {
    let deadline = std::time::Instant::now() + GENEROUS_DEADLINE;
    while chrono::Utc::now().naive_utc() < instant + chrono::Duration::seconds(1) {
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the clock never reached the second after {instant}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Wait until the guest's own program can run at all — the instance is `running` and its
/// operating system has come up — looking again until it does or [`GENEROUS_DEADLINE`] passes.
async fn until_the_guest_is_up(engine: &engine::InMemoryEngine, case: &str, instance_id: &str) {
    let deadline = std::time::Instant::now() + GENEROUS_DEADLINE;
    loop {
        let up = {
            let state = ec2::state::service_state(engine).expect("the EC2 store");
            let mut store = state.lock();
            store.materialize_due_transitions();
            store.instance_guest_is_up(instance_id)
        };
        if up {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the guest of {instance_id} never came up"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The rule: the guest HAS the program, in every form an invocation of it asks for.
#[tokio::test]
async fn a_booted_guest_runs_the_uptime_program_in_every_form_it_is_asked() {
    let case = "a booted guest asked how long it has been up";
    let (router, engine, image_id) = emulator();
    let instance_id = launch(&router, case, &image_id).await;
    until_the_guest_is_up(&engine, case, &instance_id).await;

    // The boot instant, by the short and the long spelling of the option that asks for it: a
    // value a client parses with the fixed form, so neither may be empty.
    for form in ["-s", "--since"] {
        let case = format!("{case}, by {form}");
        let line = one_line(&engine, &case, &instance_id, &format!("uptime {form}"));
        let parsed = chrono::NaiveDateTime::parse_from_str(line.trim(), BOOT_INSTANT_FORMAT);
        assert!(
            parsed.is_ok(),
            "case {case:?}: expected a boot instant written as {BOOT_INSTANT_FORMAT}, got \
             {line:?}"
        );
    }

    // The bare invocation writes the report: the time of day it was taken at, how long the
    // machine has been up, its login sessions and the load it is carrying.
    let case_report = format!("{case}, as the report");
    let report = one_line(&engine, &case_report, &instance_id, "uptime");
    assert!(
        report.contains(" up ") && report.contains("load average:"),
        "case {case_report:?}: expected the report of a machine that is up, got {report:?}"
    );
    let load = report
        .rsplit("load average:")
        .next()
        .unwrap_or_default()
        .trim();
    let windows: Vec<&str> = load.split(',').map(str::trim).collect();
    assert_eq!(
        windows.len(),
        3,
        "case {case_report:?}: the load is reported over three windows, got {report:?}"
    );
    for window in &windows {
        assert!(
            window.parse::<f64>().is_ok(),
            "case {case_report:?}: every window carries a figure, got {window:?} in {report:?}"
        );
    }

    // The worded form, by both spellings of its option.
    for form in ["-p", "--pretty"] {
        let case = format!("{case}, worded by {form}");
        let line = one_line(&engine, &case, &instance_id, &format!("uptime {form}"));
        assert!(
            line.starts_with("up"),
            "case {case:?}: expected the span in words, got {line:?}"
        );
    }

    // The way a client reads it: the two fields of a boot probe, each written out of a command
    // substitution, both carrying a value.
    let case_probe = format!("{case}, as a client's boot probe");
    let written = in_guest(
        &engine,
        &case_probe,
        &instance_id,
        "echo BOOTID=$(cat /proc/sys/kernel/random/boot_id)\necho BOOTTIME=$(uptime -s)",
    );
    assert_eq!(
        written.len(),
        2,
        "case {case_probe:?}: expected both fields, got {written:?}"
    );
    for (field, line) in ["BOOTID=", "BOOTTIME="].iter().zip(&written) {
        let value = line
            .strip_prefix(*field)
            .unwrap_or_else(|| panic!("case {case_probe:?}: expected {field}, got {line:?}"));
        assert!(
            !value.trim().is_empty(),
            "case {case_probe:?}: expected a value for {field}, got {line:?}"
        );
    }
}

/// The rule, over boots: the boot instant does not move while a boot is up, and a reboot starts a
/// new boot — which is the comparison a client makes across an in-place change.
#[tokio::test]
async fn the_boot_instant_holds_still_and_a_reboot_starts_a_new_one() {
    let case = "a guest asked twice in one boot";
    let (router, engine, image_id) = emulator();
    let instance_id = launch(&router, case, &image_id).await;
    until_the_guest_is_up(&engine, case, &instance_id).await;

    let first = boot_instant(&engine, case, &instance_id);
    let again = boot_instant(&engine, case, &instance_id);
    assert_eq!(
        first, again,
        "case {case:?}: the instant a boot came up is a fact of that boot, so two readings of it \
         agree; got {again} after {first}"
    );
    assert_eq!(
        first,
        recorded_boot_instant(&engine, case, &instance_id),
        "case {case:?}: the program answers out of the boot this guest is up on"
    );
    let first_boot_id = one_line(
        &engine,
        case,
        &instance_id,
        "cat /proc/sys/kernel/random/boot_id",
    );

    // A reboot restarts the operating system, so the boot instant is the NEW boot's: the reboot
    // is queued, so the boot it starts falls due one transition span later and the wait is for
    // that boot to BE there.
    let case = "a guest that has rebooted";
    until_the_clock_passes(case, first).await;
    let (status, body) = call(
        &router,
        REGION,
        "RebootInstances",
        &[p("InstanceId.1", &instance_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: RebootInstances must succeed, got {status}: {body}"
    );
    let deadline = std::time::Instant::now() + GENEROUS_DEADLINE;
    loop {
        let boots = {
            let state = ec2::state::service_state(&*engine).expect("the EC2 store");
            let mut store = state.lock();
            store.materialize_due_transitions();
            store
                .instances
                .get(&instance_id)
                .map_or(0, |instance| instance.boots.len())
        };
        if boots >= 2 {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the queued reboot never brought the guest up again (one transition \
             span is {TRANSITION_DELAY:?})"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    let after = boot_instant(&engine, case, &instance_id);
    assert_eq!(
        after,
        recorded_boot_instant(&engine, case, &instance_id),
        "case {case:?}: the program answers out of the boot this guest is up on"
    );
    assert!(
        after > first,
        "case {case:?}: the boot that has just happened came up after the one before it; got \
         {after} after {first}"
    );
    let second_boot_id = one_line(
        &engine,
        case,
        &instance_id,
        "cat /proc/sys/kernel/random/boot_id",
    );
    assert_ne!(
        second_boot_id, first_boot_id,
        "case {case:?}: a new boot has a new boot id, so the two readings a client compares move \
         together; got {second_boot_id} after {first_boot_id}"
    );
}
