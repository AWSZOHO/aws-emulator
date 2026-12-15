// SPDX-License-Identifier: CC0-1.0

//! What a container of a pod is USING of its node: the ONE reading this cluster takes of
//! a container's resource usage, which the metrics API and the autoscaler's controller
//! both report.
//!
//! # The rule this module implements
//!
//! The two resources a cluster reports a usage of are not used the same way, and
//! Kubernetes reads them apart:
//!
//! * MEMORY is OCCUPIED. A container that is running holds the memory its
//!   `resources.requests` reserved for it on the node for as long as it runs, and one
//!   whose program has not been started or has ended holds none — so what it holds is
//!   read off the run state the pod itself reports.
//! * CPU is CONSUMED, and only by work. "The CPU resource is measured in CPU units …
//!   fractional values are allowed", and what a reading of a container's CPU reports is
//!   the CPU TIME it spent over the window the reading covers, divided by that window. An
//!   idle container consumes none of its request, however much of it the scheduler
//!   reserved: that is exactly why a workload nothing is asking anything of sits at its
//!   autoscaler's `minReplicas` on a real cluster, and why one under load rises above its
//!   target utilisation and is scaled out.
//!
//! So the CPU figure cannot be the reservation: a cluster that reported the request as
//! the usage would report every running container at one hundred percent of it for ever,
//! which no load can rise above and no idle can fall below.
//!
//! # What this cluster OBSERVES
//!
//! The work it really performed for the container, and nothing else — there is no
//! sampling and no figure invented for a reading:
//!
//! * the COMMANDS performed inside the container: the ones of its own declared program,
//!   run when the node started it ([`super::kubernetes_container_run`]), and the ones of
//!   every command a client runs inside it through the pod's `exec` subresource
//!   ([`super::kubernetes_pod_exec`]) — which is how a client drives load into a workload;
//! * the REQUESTS its server answered at the pod's address, for a container whose program
//!   started one ([`super::kubernetes_pod_servers`]).
//!
//! Each of those is work the emulator performed at an instant it recorded, and each costs
//! the CPU time this emulator attributes to it ([`CPU_PER_COMMAND`], [`CPU_PER_REQUEST`]).
//! The figure is therefore the same for every caller and every host: it is counted from
//! what the cluster holds, so a client that reads a container's metrics and a client that
//! reads its autoscaler's `currentMetrics` are told the same thing, and both can be
//! derived again from the work the cluster recorded.
//!
//! A reading covers the window the add-on serving the metrics API takes one over
//! ([`USAGE_WINDOW`]): work older than that window is past, so a load that STOPS falls
//! out of the reading, and a load that runs keeps it up.

use ::std::collections::BTreeMap;
use ::std::time::{Duration, SystemTime};

use super::kubernetes_objects::{PodObject, POD_PHASE_RUNNING};
use super::kubernetes_resource_quotas::Quantity;

/// The resource whose usage is WORK rather than a reservation (see the module header).
pub const CPU_RESOURCE: &str = "cpu";

/// The window ONE reading covers: metrics-server "scrapes metrics … every 15 seconds" by
/// default (`--metric-resolution`), so that is the window a figure of this cluster is
/// taken over, and the span after which work the cluster observed is past.
pub const USAGE_WINDOW: Duration = Duration::from_secs(15);

/// The CPU time ONE command performed inside a container costs.
///
/// EMULATOR constant. The commands are performed in this process, so the only alternative
/// would be to time the host's own work on them — which would make the figure a cluster
/// reports depend on how fast the machine running the emulator is, so two readings of the
/// same recorded work would differ. A stated cost keeps the reading a function of what the
/// cluster observed: a program or a command that performs one of them costs this, and one
/// that performs a thousand costs a thousand times as much.
pub const CPU_PER_COMMAND: Duration = Duration::from_millis(10);

/// The CPU time ONE request a container's server answered costs, stated for the same
/// reason as [`CPU_PER_COMMAND`] and the same, because answering a request IS performing
/// the work of one command of the server's program.
pub const CPU_PER_REQUEST: Duration = Duration::from_millis(10);

/// How many bursts of work ONE container keeps.
///
/// EMULATOR ceiling: the bursts are the work a caller's own programs and commands did, so
/// how many of them one container's record holds is bounded here. Only the bursts inside
/// the window are ever read, and the oldest are dropped first, so a container worked hard
/// enough to reach it keeps the most recent work rather than the first.
const MAX_BURSTS_PER_CONTAINER: usize = 256;

/// ONE burst of work the cluster observed a container do: the instant it was performed at,
/// and the CPU time it cost.
#[derive(Debug, Clone, Copy)]
struct WorkBurst {
    at: SystemTime,
    cpu: Duration,
}

/// The work the node observed each container of ONE pod do.
///
/// Held on the pod beside the run its containers were started by
/// ([`PodObject::work`]), because it is the pod's own record: a pod that is given up takes
/// what its containers did with it, and a read of the pod's usage is a read of this.
#[derive(Debug, Clone, Default)]
pub struct PodWork {
    /// The bursts of each container, oldest first, by container name.
    containers: BTreeMap<String, Vec<WorkBurst>>,
}

impl PodWork {
    /// Record that `commands` commands were performed inside `container` at `at`.
    ///
    /// Called where the work was really performed: the node starting the container's own
    /// program, and a command a client ran inside it. A count of none records nothing,
    /// because nothing was performed.
    pub fn performed_commands(&mut self, container: &str, at: SystemTime, commands: usize) {
        if commands == 0 {
            return;
        }
        let cpu = CPU_PER_COMMAND.saturating_mul(u32::try_from(commands).unwrap_or(u32::MAX));
        let bursts = self.containers.entry(container.to_string()).or_default();
        bursts.push(WorkBurst { at, cpu });
        // The record holds the most RECENT work: a reading only ever covers the window,
        // so the bursts that fall out of it first are the ones to give up.
        if bursts.len() > MAX_BURSTS_PER_CONTAINER {
            let over = bursts.len() - MAX_BURSTS_PER_CONTAINER;
            bursts.drain(..over);
        }
    }

    /// The CPU time the bursts of `container` inside the window ending at `now` come to.
    #[must_use]
    fn cpu_within_window(&self, container: &str, now: SystemTime) -> Duration {
        let Some(bursts) = self.containers.get(container) else {
            return Duration::ZERO;
        };
        let from = now.checked_sub(USAGE_WINDOW).unwrap_or(SystemTime::UNIX_EPOCH);
        bursts
            .iter()
            .filter(|burst| burst.at >= from && burst.at <= now)
            .fold(Duration::ZERO, |total, burst| {
                total.saturating_add(burst.cpu)
            })
    }
}

/// What `container` of `pod` is using of `resource` at `now` — the ONE reading of it
/// ([`super::kubernetes_metrics`] reports it and [`super::kubernetes_autoscaling`] acts on
/// it, so the two cannot disagree).
///
/// `container` is the container as the pod's spec declares it, which is where the
/// reservation it asked for is read from.
#[must_use]
pub fn container_usage(
    pod: &PodObject,
    container: &::serde_json::Value,
    resource: &str,
    now: SystemTime,
) -> Quantity {
    // A container that is not running uses nothing of either resource: it occupies no
    // memory on the node and performs no work.
    if pod.phase != POD_PHASE_RUNNING {
        return Quantity::ZERO;
    }
    if resource == CPU_RESOURCE {
        return consumed_cpu(pod, container_name(container), now);
    }
    reserved(container, resource)
}

/// The CPU the container named `name` CONSUMED over the window ending at `now`: the work
/// the cluster observed it do, as the share of a CPU that work amounts to over the window.
///
/// Both sources are the cluster's own records (see the module header): the commands
/// performed inside the container, and the requests the server its program started
/// answered.
#[must_use]
fn consumed_cpu(pod: &PodObject, name: &str, now: SystemTime) -> Quantity {
    let commands = pod.work.cpu_within_window(name, now);
    let answered = pod
        .run
        .as_ref()
        .and_then(|run| run.of(name))
        .and_then(super::kubernetes_container_run::ContainerRun::server)
        .map_or(0, |server| server.answered_within(now, USAGE_WINDOW));
    let served = CPU_PER_REQUEST.saturating_mul(u32::try_from(answered).unwrap_or(u32::MAX));
    as_cpu_share(commands.saturating_add(served))
}

/// `spent` of CPU time over [`USAGE_WINDOW`] as the quantity of CPU a client reads: the
/// share of one CPU that work held, in thousandths of a CPU — the unit a CPU quantity is
/// written in.
#[must_use]
fn as_cpu_share(spent: Duration) -> Quantity {
    let window = i128::try_from(USAGE_WINDOW.as_millis()).unwrap_or(1).max(1);
    let spent = i128::try_from(spent.as_millis()).unwrap_or(i128::MAX);
    // In thousandths of a CPU: the CPU time spent, over the window, times one thousand.
    Quantity::from_milli_units(spent.saturating_mul(1000) / window)
}

/// What `container` RESERVED of `resource` on its node, which is what it occupies while it
/// runs — nothing for a container that declared no request for it.
#[must_use]
pub fn reserved(container: &::serde_json::Value, resource: &str) -> Quantity {
    container
        .get("resources")
        .and_then(|resources| resources.get("requests"))
        .and_then(|requests| requests.get(resource))
        .and_then(::serde_json::Value::as_str)
        .and_then(Quantity::parse)
        .unwrap_or(Quantity::ZERO)
}

/// The name one container of a pod's spec declares, which is what its work is recorded
/// under.
#[must_use]
pub fn container_name(container: &::serde_json::Value) -> &str {
    container
        .get("name")
        .and_then(::serde_json::Value::as_str)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the CPU a container is reported to use is the work the cluster observed it do
    /// inside the window, as a share of a CPU — so no work at all reports none however
    /// much the container reserved, and work rises and falls with what was observed.
    #[test]
    fn the_cpu_reported_is_the_work_observed_within_the_window() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(3_600);
        // (the case, the commands performed, how long before the reading, the figure)
        let rows: &[(&str, usize, Duration, &str)] = &[
            ("no work at all", 0, Duration::ZERO, "0"),
            // 100 commands at 10ms each is one CPU-second over a fifteen second
            // window: a fifteenth of a CPU.
            ("a hundred commands just now", 100, Duration::ZERO, "66m"),
            (
                "a thousand commands, a load that is running",
                1_000,
                Duration::from_secs(1),
                "666m",
            ),
            (
                "a thousand commands that have fallen out of the window",
                1_000,
                USAGE_WINDOW + Duration::from_secs(1),
                "0",
            ),
        ];
        for (case, commands, ago, expected) in rows {
            let mut work = PodWork::default();
            work.performed_commands("app", now - *ago, *commands);
            let spent = work.cpu_within_window("app", now);
            let reported = as_cpu_share(spent).rendered();
            assert_eq!(
                reported, *expected,
                "case {case:?}: expected {expected:?} of CPU, got {reported:?}"
            );
        }
    }

    /// RULE: the bursts one container keeps are bounded, and what is kept is the most
    /// recent work rather than the first.
    #[test]
    fn the_work_one_container_keeps_is_bounded() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(3_600);
        let mut work = PodWork::default();
        for burst in 0..(MAX_BURSTS_PER_CONTAINER * 2) {
            work.performed_commands("app", now - Duration::from_millis(burst as u64), 1);
        }
        let held = work.containers.get("app").map(Vec::len).unwrap_or_default();
        assert_eq!(
            held, MAX_BURSTS_PER_CONTAINER,
            "case \"a container worked past the ceiling\": expected \
             {MAX_BURSTS_PER_CONTAINER} bursts kept, got {held}"
        );
    }
}
