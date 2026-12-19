// SPDX-License-Identifier: CC0-1.0

//! The I/O BENCHMARK one instance's guest runs against a block device, and the rate it reports
//! for the volume behind that device.
//!
//! # Why a guest needs it
//!
//! The whole point of provisioning IOPS on an Amazon EBS volume is that a workload INSIDE the
//! instance gets them: "io2 volumes ... deliver the provisioned IOPS performance 99.9 percent of
//! the time" (Amazon EBS User Guide, "Provisioned IOPS SSD volumes"), and the documented way to
//! see that from the guest is to run a benchmark over the device — the EBS User Guide's own
//! "Benchmark EBS volumes" procedure installs [`BENCHMARK_PACKAGE`] with the distribution's
//! package manager and points it at the device. A client validating storage sizing therefore
//! installs that package, runs it, and reads the I/O rate it writes.
//!
//! A guest that cannot install the package at all reports nothing about its volumes' performance,
//! and a client reading no number cannot tell a volume that delivers its provisioned rate from one
//! that delivers nothing.
//!
//! # One derivation, no timing
//!
//! What the job reports is read off the volume the device carries and off the instance the device
//! is attached to, both of which this store holds:
//!
//! * the rate is the IOPS the volume PROVISIONS (`Volume$Iops`, carried onto the device as
//!   [`GuestBlockDevice::iops`] — the number an `io1`/`io2` request provisioned, the `gp3`
//!   figure, or the baseline a `gp2` volume's size gives it), bounded by the IOPS the instance
//!   type's own EBS attachment can reach (`EbsOptimizedInfo$MaximumIops`, read through the ONE
//!   projection of an instance type this crate has — [`super::instance_type_info`]), because a
//!   volume cannot deliver through an attachment more than that attachment carries;
//! * the EXTENT of the job — how long it ran and how many operations it performed — follows from
//!   that rate and from the job's own parameters: the block size it asked for, the extent it
//!   named (or the whole device, which is what a job naming none covers) and the runtime it
//!   asked for.
//!
//! Nothing here is timed and nothing is slept for: the rate is a fact of the volume and of the
//! attachment rather than of anything this process did, and the figures the report states are the
//! ones a job of those parameters against a volume provisioning that rate comes to. The job moves
//! no bytes either — what a guest WRITES through a device is the copy program's
//! ([`super::guest_disk_io`]), whose bytes land on the volume and are bounded by the run's own
//! transfer budget, which is not what a benchmark's rate is about.
//!
//! # What is real here
//!
//! The program is one of the guest's ([`super::guest_services::installed_programs`]), performed
//! by the same bounded, in-process shell session the guest's own boot script runs in
//! ([`super::guest_console`]): it opens no device, starts no process and reads no host path. It
//! is reachable only once the machine's package manager has INSTALLED the package that ships it
//! ([`super::guest_services::GuestRuntime::installed`]) — a guest that never installed it has no
//! such program, exactly as a shell reports for a utility the machine has not got — and a job
//! pointed at anything that is not a block device of this machine is answered the way the program
//! answers a file it could not open.

use ::service_common::posix_shell_session::{
    EnvironmentPrograms, ProgramFiles, ProgramInvocation, ProgramOutcome, ProgramStreams,
};

use super::guest_block_devices::GuestBlockDevice;
use super::guest_console::GuestMachine;
use super::guest_services::GuestServices;

/// The package the distribution's repositories provide the benchmark in, which is also the name
/// of the program it ships: "fio - flexible I/O tester", the one the Amazon EBS User Guide's
/// "Benchmark EBS volumes" procedure installs.
pub const BENCHMARK_PACKAGE: &str = "fio";

/// The release of it this guest holds, as the program's own `--version` writes it (`fio-<x.y>`).
pub const BENCHMARK_VERSION: &str = "3.32";

/// The status the program exits with when it ran the job it was given.
const SUCCESS: i32 = 0;

/// ... and the status it exits with when it could not: a target it could not open.
const FAILED: i32 = 1;

/// What it reports for a target that is no block device of this machine, which is the C library's
/// own message for a path nothing is at.
const NO_SUCH_FILE: &str = "No such file or directory";

/// The option that asks for the program's own version and nothing else.
const VERSION_OPTIONS: &[&str] = &["--version", "-v"];

/// The options that ask the program for something OTHER than running a job — its help, a parse of
/// the job file, the command line a job file stands for, a listing of its engines, or a client or
/// server of the network mode. An invocation carrying one of them is not a job at all, so it is
/// one this guest performs nothing of.
const NON_JOB_OPTIONS: &[&str] = &[
    "--help",
    "-h",
    "--cmdhelp",
    "--enghelp",
    "--showcmd",
    "--parse-only",
    "--client",
    "--server",
    "--debug",
    "--idle-prof",
    "--trigger",
    "--trigger-remote",
    "--remote-config",
];

/// The option naming the job, which is what the report's own rows are headed with: "fio ... the
/// job name" (`--name=str`). A command line that defines no job at all is one the program refuses.
const JOB_NAME_OPTION: &str = "name";

/// The option naming the FILE or device the job works over (`--filename=str`), and the one
/// naming the DIRECTORY it puts its own files in instead (`--directory=str`) — which for a guest
/// of this emulator is the machine's own storage, and so the ROOT volume that storage is.
const TARGET_OPTION: &str = "filename";
const TARGET_DIRECTORY_OPTION: &str = "directory";

/// The option naming the ACCESS PATTERN (`--rw=str`, spelled `--readwrite=str` too).
const PATTERN_OPTIONS: &[&str] = &["rw", "readwrite"];

/// The option naming the BLOCK SIZE one I/O operation moves (`--bs=int`, spelled
/// `--blocksize=int` too).
const BLOCK_SIZE_OPTIONS: &[&str] = &["bs", "blocksize"];

/// The option naming how much of the target the job covers (`--size=int`); a job naming none
/// covers the whole device.
const EXTENT_OPTION: &str = "size";

/// The option naming how long the job runs (`--runtime=time`), and the switch that makes the job
/// run for that whole time rather than stopping when its extent is done (`--time_based`).
const RUNTIME_OPTION: &str = "runtime";
const TIME_BASED_OPTION: &str = "time_based";

/// The option naming what share of a MIXED job's operations are reads
/// (`--rwmixread=int`, "percentage of a mixed workload that should be reads").
const READ_SHARE_OPTION: &str = "rwmixread";

/// Its default: "Default: 50" (`rwmixread`).
const DEFAULT_READ_SHARE: u32 = 50;

/// The options naming how the job is DRIVEN, which the report states back in its own header: the
/// I/O engine and the queue depth.
const ENGINE_OPTION: &str = "ioengine";
const QUEUE_DEPTH_OPTION: &str = "iodepth";

/// Their defaults: "Default: psync" (`ioengine`) and "Default: 1" (`iodepth`).
const DEFAULT_ENGINE: &str = "psync";
const DEFAULT_QUEUE_DEPTH: u32 = 1;

/// The option naming the FORM the report is written in (`--output-format=format`), and the one
/// naming the FILE it is written to instead of standard output (`--output=filename`, "write
/// output to file").
const REPORT_FORMAT_OPTION: &str = "output-format";
const REPORT_FILE_OPTION: &str = "output";

/// The option naming the latency the report's own latency figures follow from, beside the rate:
/// the queue depth the job was driven at ([`QUEUE_DEPTH_OPTION`]) — see
/// [`DirectionReport::latency_nanoseconds`].
///
/// The nanoseconds in one second, which is the unit the JSON report states a latency in.
const NANOSECONDS_PER_SECOND: u64 = 1_000_000_000;

/// The block size a job that names none moves per operation: "Default: 4096" (`blocksize`).
const DEFAULT_BLOCK_BYTES: u64 = 4096;

/// The access pattern a job that names none has: "Default: read" (`readwrite`).
const DEFAULT_PATTERN: &str = "read";

/// The milliseconds in one second, which is the unit the report states a run's duration in.
const MILLISECONDS_PER_SECOND: u64 = 1_000;

/// The shortest run the report states, for a job whose extent is smaller than one second's worth
/// of operations: a job that performed any operation at all ran for part of a second, and the
/// report's own unit is the millisecond, so there is always a duration to state.
const SHORTEST_RUN_MILLISECONDS: u64 = 1;

/// What ONE job of the benchmark asks for, as its command line states it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct BenchmarkJob {
    /// The job's name, which heads the rows of the report.
    name: String,
    /// The file, device or directory it works over ([`BenchmarkTarget`]).
    target: BenchmarkTarget,
    /// Which DIRECTIONS it performs ([`AccessPattern`]).
    pattern: AccessPattern,
    /// How the pattern is written, which the report's header states back.
    pattern_name: String,
    /// The bytes one operation moves.
    block_bytes: u64,
    /// How much of the target it covers, for a job that named an extent — and `None` for one
    /// that covers the whole device.
    extent_bytes: Option<u64>,
    /// How long it was asked to run, in seconds, for a job that named a runtime.
    runtime_seconds: Option<u64>,
    /// Whether it runs for that whole time rather than stopping when its extent is done.
    time_based: bool,
    /// The share of a mixed job's operations that are reads, as a percentage.
    read_share: u32,
    /// The engine it was driven with, which the header states back.
    engine: String,
    /// The queue depth it was driven at, which the header states back.
    queue_depth: u32,
    /// The form the report is written in.
    format: ReportFormat,
    /// The FILE the report is written to instead of standard output, for a job that named one.
    report_file: Option<String>,
}

/// WHAT one job works over, as its command line names it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum BenchmarkTarget {
    /// A path the job was pointed AT ([`TARGET_OPTION`]), which has to be a block device of this
    /// machine.
    Named(String),
    /// A DIRECTORY the job puts its own files in ([`TARGET_DIRECTORY_OPTION`]): a directory of
    /// the machine's own filesystem, so what the job works over is the ROOT volume that
    /// filesystem is.
    Directory(String),
}

impl BenchmarkTarget {
    /// The path the command line named, which is what a report of a target it could not open
    /// names.
    fn path(&self) -> &str {
        match self {
            Self::Named(path) | Self::Directory(path) => path,
        }
    }
}

/// Which DIRECTIONS one job performs, as its access pattern states them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AccessPattern {
    /// `read` / `randread`: reads alone.
    Read,
    /// `write` / `randwrite`: writes alone.
    Write,
    /// `rw` / `readwrite` / `randrw`: both, split by [`READ_SHARE_OPTION`].
    Mixed,
}

/// The form the report is written in ([`REPORT_FORMAT_OPTION`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReportFormat {
    /// `normal`, the form the program writes when the command line names none.
    Normal,
    /// `json`, the document a program reading the report parses.
    Json,
}

impl AccessPattern {
    /// The pattern `written` names, or `None` for one this program performs nothing of — a
    /// discard pattern, whose operations are neither reads nor writes and which no volume of
    /// this emulator publishes a rate for.
    fn of(written: &str) -> Option<Self> {
        match written {
            "read" | "randread" => Some(Self::Read),
            "write" | "randwrite" => Some(Self::Write),
            "rw" | "readwrite" | "randrw" => Some(Self::Mixed),
            _ => None,
        }
    }

    /// The share of this pattern's operations that are READS, as a percentage: the whole of a
    /// read job, none of a write job, and what the job asked for in between.
    fn read_share(self, mixed_share: u32) -> u32 {
        match self {
            Self::Read => 100,
            Self::Write => 0,
            Self::Mixed => mixed_share.min(100),
        }
    }
}

/// What one job came to in ONE direction: the operations it performed, the bytes they moved and
/// the rate they moved them at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct DirectionReport {
    /// The operations per second, which is the rate the volume provisions for this direction's
    /// share of the job.
    iops: u64,
    /// The operations the job performed in it.
    operations: u64,
    /// The bytes they moved.
    bytes: u64,
    /// The milliseconds the run took.
    milliseconds: u64,
    /// The queue depth the job was driven at, which is what its LATENCY follows from beside the
    /// rate ([`Self::latency_nanoseconds`]).
    queue_depth: u32,
}

impl DirectionReport {
    /// Whether this direction performed anything at all, which is what makes it a direction the
    /// report writes a row for: a read-only job reports no write row and a write-only job
    /// reports no read row.
    fn happened(&self) -> bool {
        self.operations > 0
    }

    /// The bytes per second this direction moved.
    fn bandwidth(&self) -> f64 {
        if self.milliseconds == 0 {
            return 0.0;
        }
        (self.bytes as f64) * (MILLISECONDS_PER_SECOND as f64) / (self.milliseconds as f64)
    }

    /// How long one of this direction's operations took, in nanoseconds: the operations in
    /// flight divided by the rate they complete at, which is what a queue of that depth
    /// completing at that rate gives each of them.
    fn latency_nanoseconds(&self) -> u64 {
        if self.iops == 0 {
            return 0;
        }
        u64::from(self.queue_depth.max(1))
            .saturating_mul(NANOSECONDS_PER_SECOND)
            / self.iops
    }
}

/// The programs a guest BENCHMARKS its block devices with, for a session that runs a program of
/// that guest.
///
/// `machine` carries the devices the job can be pointed at and the instance type whose EBS
/// attachment bounds what they deliver; `services` is the live session's record of what the
/// machine has INSTALLED, read at the instant the command runs — a script that installs the
/// package and then runs the program is one script.
#[must_use]
pub fn benchmark_programs(
    machine: &GuestMachine,
    services: &GuestServices,
) -> Box<dyn EnvironmentPrograms> {
    Box::new(BenchmarkPrograms {
        devices: machine.block_devices.clone(),
        attachment_iops: attachment_maximum_iops(&machine.instance_type),
        services: services.clone(),
    })
}

/// The IOPS one instance of `instance_type` can reach through its EBS attachment:
/// `EbsOptimizedInfo$MaximumIops`, read through the ONE projection of an instance type this crate
/// has ([`super::instance_type_info`]), so what a benchmark inside the guest is bounded by and
/// what `DescribeInstanceTypes` publishes for the type are one figure.
///
/// `None` for a type this emulator publishes no EBS-optimized performance for, which is a machine
/// whose attachment states no ceiling.
fn attachment_maximum_iops(instance_type: &str) -> Option<i32> {
    super::instance_type_info(instance_type)
        .and_then(|info| info.ebs_info)
        .and_then(|ebs| ebs.ebs_optimized_info)
        .and_then(|optimized| optimized.maximum_iops)
}

/// The benchmark of one machine's guest.
///
/// Holds that machine's devices, its attachment ceiling and the session's installed set and
/// nothing else — no store guard, no engine and no host handle is reachable from a program.
#[derive(Debug)]
struct BenchmarkPrograms {
    /// The devices a job can be pointed at, read once when the programs were installed.
    devices: Vec<GuestBlockDevice>,
    /// The IOPS this machine's EBS attachment can reach ([`attachment_maximum_iops`]).
    attachment_iops: Option<i32>,
    /// The services of this guest, which is what has the installed set.
    services: GuestServices,
}

impl EnvironmentPrograms for BenchmarkPrograms {
    /// The benchmark answers on BOTH of its streams — a job it could not run says why — so the
    /// invocation form below is the one this environment performs.
    fn run(
        &self,
        name: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        let _ = (name, arguments, files);
        None
    }

    /// `fio` runs the job its command line states over a device of this machine and writes what
    /// that job came to.
    ///
    /// A program named by its absolute path is the same program, as a shell resolving a name on
    /// `PATH` finds. A machine that never installed the package has no such program at all, and
    /// an invocation this program performs nothing of — one that is no job, or one naming a
    /// pattern no volume of this emulator publishes a rate for — answers `None` rather than a
    /// report that would not be the answer to what was asked.
    fn run_invocation(
        &self,
        invocation: &ProgramInvocation<'_>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        let named = invocation.name;
        let named = named.rsplit('/').next().unwrap_or(named);
        if named != BENCHMARK_PACKAGE {
            return None;
        }
        if !self.services.taken().installed.contains(BENCHMARK_PACKAGE) {
            return None;
        }
        if invocation
            .arguments
            .iter()
            .any(|argument| VERSION_OPTIONS.contains(&argument.as_str()))
        {
            return Some(ProgramStreams {
                status: SUCCESS,
                output: vec![version_line()],
                errors: Vec::new(),
            });
        }
        let job = BenchmarkJob::of(invocation.arguments)?;
        let Some(device) = measured_device(&self.devices, &job.target) else {
            return Some(ProgramStreams {
                status: FAILED,
                output: Vec::new(),
                errors: vec![format!(
                    "{BENCHMARK_PACKAGE}: looks like the file {} does not exist: {NO_SUCH_FILE}",
                    job.target.path()
                )],
            });
        };
        let rate = provisioned_iops(device, self.attachment_iops)?;
        let (read, write) = job.performed(device, rate);
        let report = job.written(&read, &write);
        // "write output to file": a job that named one leaves its report THERE and writes
        // nothing on standard output, which is what a script that wants the report as a
        // document and its own stream clean asks for.
        let Some(path) = job.report_file.as_deref() else {
            return Some(ProgramStreams {
                status: SUCCESS,
                output: report,
                errors: Vec::new(),
            });
        };
        let mut written = report.join("\n");
        written.push('\n');
        if !files.write(path, &written) {
            return Some(ProgramStreams {
                status: FAILED,
                output: Vec::new(),
                errors: vec![format!(
                    "{BENCHMARK_PACKAGE}: unable to open log file {path}: {NO_SUCH_FILE}"
                )],
            });
        }
        Some(ProgramStreams {
            status: SUCCESS,
            output: Vec::new(),
            errors: Vec::new(),
        })
    }

    /// The program this guest HAS, answered without performing anything (see
    /// [`::service_common::posix_shell_session::EnvironmentPrograms::provides`]): a program
    /// running inside the guest starts it as a child of its own, and a child is a command SEARCH
    /// before it is a run. A machine that never installed the package has no such program at
    /// all, which is the same reading the invocation above performs.
    fn provides(&self, name: &str) -> bool {
        ::service_common::posix_shell_session::command_base_name(name) == BENCHMARK_PACKAGE
            && self.services.taken().installed.contains(BENCHMARK_PACKAGE)
    }
}

/// The version line the program writes for [`VERSION_OPTIONS`].
fn version_line() -> String {
    format!("{BENCHMARK_PACKAGE}-{BENCHMARK_VERSION}")
}

/// The device of `devices` one job works over: the one the command line POINTED AT, by its node,
/// its path or one of the links the kernel publishes for it — the same reading of which paths
/// name one device as every other program of this guest takes
/// ([`super::guest_disk_io::GuestDisk::is_named_by`]) — or, for a job that named a DIRECTORY, the
/// machine's ROOT device, that filesystem being on the root volume.
fn measured_device<'a>(
    devices: &'a [GuestBlockDevice],
    target: &BenchmarkTarget,
) -> Option<&'a GuestBlockDevice> {
    match target {
        BenchmarkTarget::Named(path) => device_named(devices, path),
        // The root FILESYSTEM is on the first partition of the root device, and what carries it
        // is the disk that partition is on: a job that puts files in a directory of it works
        // over that disk's volume.
        BenchmarkTarget::Directory(_) => devices
            .iter()
            .find(|device| device.root && !device.is_partition()),
    }
}

/// The device of `devices` that `target` names, by its node, its path or one of the links the
/// kernel publishes for it — the same reading of which paths name one device as every other
/// program of this guest takes
/// ([`super::guest_disk_io::GuestDisk::is_named_by`]).
fn device_named<'a>(devices: &'a [GuestBlockDevice], target: &str) -> Option<&'a GuestBlockDevice> {
    let named = target.rsplit('/').next().unwrap_or(target);
    devices.iter().find(|device| {
        named == device.node || super::guest_disk_io::GuestDisk::of(device).is_named_by(target)
    })
}

/// The operations per second `device` delivers to a job inside the guest: the IOPS the volume
/// behind it PROVISIONS, bounded by the IOPS the instance type's EBS attachment can reach.
///
/// A device whose volume provisions no rate of its own — one of a type that publishes no `Iops`
/// at all, or one of the instance type's own local devices, which is no volume — is bounded by
/// the attachment alone, that being the one published figure this emulator holds for it; and a
/// device for which neither figure is held delivers nothing this program can report, so the job
/// pointed at it is one it performs nothing of.
fn provisioned_iops(device: &GuestBlockDevice, attachment: Option<i32>) -> Option<u64> {
    let provisioned = device.iops.map(i64::from);
    let ceiling = attachment.map(i64::from);
    let rate = match (provisioned, ceiling) {
        (Some(provisioned), Some(ceiling)) => provisioned.min(ceiling),
        (Some(provisioned), None) => provisioned,
        (None, Some(ceiling)) => ceiling,
        (None, None) => return None,
    };
    u64::try_from(rate).ok().filter(|rate| *rate > 0)
}

impl BenchmarkJob {
    /// What `arguments` ask for, or `None` for an invocation this program performs nothing of:
    /// one that is no job at all ([`NON_JOB_OPTIONS`]), one that defines no job or names no
    /// target, one naming an access pattern no volume of this emulator publishes a rate for, or
    /// one naming a size, a share or a report form it cannot read.
    ///
    /// An option's value is read in both the forms the program's own command line takes it in:
    /// glued on with an `=`, and as the word after it, which is what its long options declare a
    /// required argument for.
    ///
    /// Every OTHER option is read and kept: the rest of this program's command line selects how
    /// the job is DRIVEN — its queue depth, its engine, whether it bypasses the page cache, what
    /// it logs — and changes neither the rate the volume provisions nor the figures this report
    /// states, so an invocation carrying one is performed rather than refused.
    fn of(arguments: &[String]) -> Option<Self> {
        let mut name: Option<String> = None;
        let mut target: Option<BenchmarkTarget> = None;
        let mut pattern_name = DEFAULT_PATTERN.to_string();
        let mut block_bytes = DEFAULT_BLOCK_BYTES;
        let mut extent_bytes: Option<u64> = None;
        let mut runtime_seconds: Option<u64> = None;
        let mut time_based = false;
        let mut read_share = DEFAULT_READ_SHARE;
        let mut engine = DEFAULT_ENGINE.to_string();
        let mut queue_depth = DEFAULT_QUEUE_DEPTH;
        let mut format = ReportFormat::Normal;
        let mut report_file: Option<String> = None;
        let mut words = arguments.iter().peekable();
        while let Some(argument) = words.next() {
            let word = argument.as_str();
            if NON_JOB_OPTIONS.contains(&word) {
                return None;
            }
            let (option, glued) = match word.split_once('=') {
                Some((option, value)) => (option, Some(value.to_string())),
                None => (word, None),
            };
            if NON_JOB_OPTIONS.contains(&option) {
                return None;
            }
            let Some(option) = option.strip_prefix("--").or_else(|| option.strip_prefix('-'))
            else {
                // A bare word is the JOB FILE a command line may name instead of its options,
                // which is a set of jobs this program reads nothing of.
                return None;
            };
            // The value the word after this one carries, for an option whose value was not glued
            // on with an `=`: the next word, where there is one and it is no option itself.
            let mut separate = || {
                if let Some(value) = glued.clone() {
                    return Some(value);
                }
                let follows = words.peek().is_some_and(|next| !next.starts_with('-'));
                follows.then(|| words.next().cloned()).flatten()
            };
            match option {
                JOB_NAME_OPTION => name = separate(),
                TARGET_OPTION => target = separate().map(BenchmarkTarget::Named),
                TARGET_DIRECTORY_OPTION => {
                    let named = separate();
                    // A job pointed at a DEVICE keeps that device: a command line naming both
                    // states the directory for the files it would otherwise have made itself.
                    if target.is_none() {
                        target = named.map(BenchmarkTarget::Directory);
                    }
                }
                _ if PATTERN_OPTIONS.contains(&option) => {
                    pattern_name = separate().unwrap_or(pattern_name);
                }
                _ if BLOCK_SIZE_OPTIONS.contains(&option) => {
                    block_bytes = separate()
                        .and_then(|written| size_bytes(&written))
                        .unwrap_or(block_bytes);
                }
                EXTENT_OPTION => {
                    extent_bytes = separate().and_then(|written| size_bytes(&written));
                }
                RUNTIME_OPTION => {
                    runtime_seconds = separate().and_then(|written| duration_seconds(&written));
                }
                TIME_BASED_OPTION => time_based = true,
                READ_SHARE_OPTION => {
                    read_share = separate()
                        .and_then(|written| written.parse::<u32>().ok())
                        .unwrap_or(read_share);
                }
                ENGINE_OPTION => engine = separate().unwrap_or(engine),
                QUEUE_DEPTH_OPTION => {
                    queue_depth = separate()
                        .and_then(|written| written.parse::<u32>().ok())
                        .unwrap_or(queue_depth);
                }
                REPORT_FORMAT_OPTION => {
                    format = separate()
                        .and_then(|written| report_format(&written))
                        .unwrap_or(format);
                }
                REPORT_FILE_OPTION => report_file = separate(),
                // Every other option drives the job rather than deciding what is reported, and
                // its own value — glued on or standing after it — is taken with it.
                _ => {
                    let _ = separate();
                }
            }
        }
        let pattern = AccessPattern::of(&pattern_name)?;
        // "fio: no job(s) defined": a command line that names no target defines nothing to run.
        // A job that named no NAME is headed with the target's own last segment, which is what
        // the program heads a job of a file with.
        let target = target?;
        let name = name.unwrap_or_else(|| {
            target
                .path()
                .rsplit('/')
                .next()
                .unwrap_or(BENCHMARK_PACKAGE)
                .to_string()
        });
        (block_bytes > 0).then_some(Self {
            name,
            target,
            pattern,
            pattern_name,
            block_bytes,
            extent_bytes,
            runtime_seconds,
            time_based,
            read_share,
            engine,
            queue_depth,
            format,
            report_file,
        })
    }

    /// What this job came to against `device` at `rate` operations per second, as the two
    /// directions it reports.
    ///
    /// The OPERATIONS come first, because they are what the job's extent counts: the extent is
    /// the one the job named, or the whole device for a job that named none, so a job that asked
    /// for no runtime performs every operation that extent holds; one that asked for a runtime
    /// stops at whichever of the two comes first, and one that asked to run for its whole runtime
    /// ([`TIME_BASED_OPTION`]) performs what that whole runtime holds at `rate`. The DURATION
    /// then follows from those operations and that rate, rounded up to the millisecond the report
    /// states it in — so a job whose extent is done inside one millisecond still reports the
    /// operations it performed.
    fn performed(&self, device: &GuestBlockDevice, rate: u64) -> (DirectionReport, DirectionReport) {
        let capacity = u64::try_from(device.size_bytes()).unwrap_or_default();
        let extent = self.extent_bytes.unwrap_or(capacity).min(capacity.max(1));
        let operations_for_extent = extent / self.block_bytes;
        let asked = self
            .runtime_seconds
            .map(|seconds| seconds.saturating_mul(MILLISECONDS_PER_SECOND));
        let operations_for_runtime = asked.map(|asked| {
            rate.saturating_mul(asked)
                .checked_div(MILLISECONDS_PER_SECOND)
                .unwrap_or_default()
        });
        let operations = match (operations_for_runtime, self.time_based) {
            (Some(performed), true) => performed,
            (Some(performed), false) => performed.min(operations_for_extent),
            (None, _) => operations_for_extent,
        };
        let milliseconds = match (asked, self.time_based) {
            (Some(asked), true) => asked,
            _ => operations
                .saturating_mul(MILLISECONDS_PER_SECOND)
                .div_ceil(rate.max(1)),
        }
        .max(if operations > 0 {
            SHORTEST_RUN_MILLISECONDS
        } else {
            0
        });
        let share = u64::from(self.pattern.read_share(self.read_share));
        let read_operations = operations.saturating_mul(share) / 100;
        let write_operations = operations.saturating_sub(read_operations);
        let direction = |performed: u64| DirectionReport {
            iops: performed
                .saturating_mul(MILLISECONDS_PER_SECOND)
                .checked_div(milliseconds.max(SHORTEST_RUN_MILLISECONDS))
                .unwrap_or_default(),
            operations: performed,
            bytes: performed.saturating_mul(self.block_bytes),
            milliseconds,
            queue_depth: self.queue_depth,
        };
        (direction(read_operations), direction(write_operations))
    }

    /// The lines this job's report is written as, in the form the command line asked for.
    fn written(&self, read: &DirectionReport, write: &DirectionReport) -> Vec<String> {
        match self.format {
            ReportFormat::Normal => self.written_plainly(read, write),
            ReportFormat::Json => self.written_as_json(read, write),
        }
    }

    /// The report in the form the program writes when the command line names none: the job's own
    /// header, one row per direction it performed, and the group's run status.
    fn written_plainly(&self, read: &DirectionReport, write: &DirectionReport) -> Vec<String> {
        let block = self.block_bytes;
        let mut lines = vec![
            format!(
                "{}: (g=0): rw={}, bs=(R) {block}B-{block}B, (W) {block}B-{block}B, \
                 (T) {block}B-{block}B, ioengine={}, iodepth={}",
                self.name, self.pattern_name, self.engine, self.queue_depth
            ),
            version_line(),
            "Starting 1 process".to_string(),
            String::new(),
            format!("{}: (groupid=0, jobs=1): err= 0", self.name),
        ];
        for (label, performed) in [("read", read), ("write", write)] {
            if !performed.happened() {
                continue;
            }
            lines.push(format!(
                "  {label}: IOPS={}, BW={}/s ({}/s)({}/{}msec)",
                performed.iops,
                binary_size(performed.bandwidth()),
                decimal_size(performed.bandwidth()),
                binary_size(performed.bytes as f64),
                performed.milliseconds
            ));
            lines.push(format!(
                "   iops        : min={}, max={}, avg={}.00, stdev=0.00",
                performed.iops, performed.iops, performed.iops
            ));
        }
        lines.push(String::new());
        lines.push("Run status group 0 (all jobs):".to_string());
        for (label, performed) in [("READ", read), ("WRITE", write)] {
            if !performed.happened() {
                continue;
            }
            lines.push(format!(
                "   {label}: bw={}/s ({}/s), io={} ({}), run={}-{}msec",
                binary_size(performed.bandwidth()),
                decimal_size(performed.bandwidth()),
                binary_size(performed.bytes as f64),
                decimal_size(performed.bytes as f64),
                performed.milliseconds,
                performed.milliseconds
            ));
        }
        lines
    }

    /// The report as the DOCUMENT a program reading it parses (`--output-format=json`): the
    /// version that wrote it and one entry per job, each carrying the three directions the
    /// document always holds, the group it was in and the per-job totals that follow from them.
    fn written_as_json(&self, read: &DirectionReport, write: &DirectionReport) -> Vec<String> {
        let elapsed = read.milliseconds.max(write.milliseconds);
        let document = ::serde_json::json!({
            "fio version": version_line(),
            "global options": {},
            "jobs": [{
                "jobname": self.name,
                "groupid": 0,
                "error": 0,
                "eta": 0,
                "elapsed": elapsed / MILLISECONDS_PER_SECOND,
                "job_runtime": elapsed,
                "read": direction_document(read),
                "write": direction_document(write),
                "trim": direction_document(&DirectionReport::default()),
                "sync": direction_document(&DirectionReport::default()),
                "usr_cpu": 0.0,
                "sys_cpu": 0.0,
                "ctx": read.operations.saturating_add(write.operations),
                "majf": 0,
                "minf": 0,
            }],
            "disk_util": [],
        });
        ::serde_json::to_string_pretty(&document)
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }
}

/// One direction of a job as the JSON report states it: the operations it performed, the bytes
/// they moved, the rate they moved them at, how long each of them took and how long the run took.
///
/// Every figure follows from the rate the volume provisions and the job's own parameters, which
/// is what the whole report is read off; the SUBMISSION latency is zero because an operation is
/// handed to the device as it is issued, and the completion latency is what a queue of the job's
/// own depth completing at that rate gives each operation
/// ([`DirectionReport::latency_nanoseconds`]).
fn direction_document(performed: &DirectionReport) -> ::serde_json::Value {
    let bandwidth = performed.bandwidth();
    let latency = performed.latency_nanoseconds();
    let completion = ::serde_json::json!({
        "min": latency,
        "max": latency,
        "mean": latency as f64,
        "stddev": 0.0,
        "N": performed.operations,
    });
    ::serde_json::json!({
        "io_bytes": performed.bytes,
        "io_kbytes": performed.bytes / 1024,
        "bw_bytes": bandwidth as u64,
        "bw": (bandwidth as u64) / 1024,
        "iops": performed.iops as f64,
        "runtime": performed.milliseconds,
        "total_ios": performed.operations,
        "short_ios": 0,
        "drop_ios": 0,
        "slat_ns": {"min": 0, "max": 0, "mean": 0.0, "stddev": 0.0, "N": performed.operations},
        "clat_ns": completion,
        "lat_ns": completion,
        "bw_min": (bandwidth as u64) / 1024,
        "bw_max": (bandwidth as u64) / 1024,
        "bw_agg": 100.0,
        "bw_mean": (bandwidth / 1024.0),
        "bw_dev": 0.0,
        "bw_samples": performed.milliseconds / MILLISECONDS_PER_SECOND,
        "iops_min": performed.iops,
        "iops_max": performed.iops,
        "iops_mean": performed.iops as f64,
        "iops_stddev": 0.0,
        "iops_samples": performed.milliseconds / MILLISECONDS_PER_SECOND,
    })
}

/// The report form `written` names, or `None` for one this program writes nothing in.
///
/// `json+` is the same document with the latency HISTOGRAMS added, which this report holds no
/// buckets for, so it is written as the document itself.
fn report_format(written: &str) -> Option<ReportFormat> {
    match written {
        "normal" => Some(ReportFormat::Normal),
        "json" | "json+" => Some(ReportFormat::Json),
        _ => None,
    }
}

/// The SUFFIXES a size may be written with, as the program reads them: "the integer may include a
/// suffix … k/m/g/t/p means kilo/mega/giga/tera/peta, base 2" (`fio`, "Parameter types"), each
/// spelled with or without a trailing `b` and in either case.
const SIZE_SUFFIXES: &[(&str, u64)] = &[
    ("k", 1024),
    ("m", 1024 * 1024),
    ("g", 1024 * 1024 * 1024),
    ("t", 1024_u64.pow(4)),
    ("p", 1024_u64.pow(5)),
];

/// `written` as a number of BYTES, or `None` for a size this program cannot read.
fn size_bytes(written: &str) -> Option<u64> {
    let trimmed = written.trim().to_ascii_lowercase();
    let trimmed = trimmed.strip_suffix('b').unwrap_or(&trimmed);
    for (suffix, unit) in SIZE_SUFFIXES {
        if let Some(digits) = trimmed.strip_suffix(suffix) {
            return digits.trim().parse::<u64>().ok()?.checked_mul(*unit);
        }
    }
    trimmed.parse::<u64>().ok()
}

/// The suffixes a DURATION may be written with: "a time period … may include a suffix of s, m, h,
/// d, or ms" (`fio`, "Parameter types"), with a bare number meaning seconds.
const DURATION_SUFFIXES: &[(&str, u64)] = &[
    ("ms", 0),
    ("s", 1),
    ("m", 60),
    ("h", 60 * 60),
    ("d", 24 * 60 * 60),
];

/// `written` as a number of SECONDS, or `None` for a period this program cannot read — a period
/// written in MILLISECONDS being one shorter than the second this report's own figures are
/// derived per.
fn duration_seconds(written: &str) -> Option<u64> {
    let trimmed = written.trim().to_ascii_lowercase();
    for (suffix, unit) in DURATION_SUFFIXES {
        if let Some(digits) = trimmed.strip_suffix(suffix) {
            let value = digits.trim().parse::<u64>().ok()?;
            return (*unit > 0).then(|| value.saturating_mul(*unit));
        }
    }
    trimmed.parse::<u64>().ok()
}

/// The units a size is written in, binary and decimal, smallest first — the two scales the
/// program writes a bandwidth and a transfer in (`BW=11.7MiB/s (12.3MB/s)`).
const BINARY_UNITS: &[&str] = &["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
const DECIMAL_UNITS: &[&str] = &["B", "kB", "MB", "GB", "TB", "PB"];

/// `bytes` written in the largest BINARY unit it reaches, the way the program writes one.
fn binary_size(bytes: f64) -> String {
    scaled_size(bytes, 1024.0, BINARY_UNITS)
}

/// ... and in the largest DECIMAL unit, which the program writes beside it.
fn decimal_size(bytes: f64) -> String {
    scaled_size(bytes, 1000.0, DECIMAL_UNITS)
}

/// [`binary_size`] and [`decimal_size`]'s one rendering: the value in the largest unit of `units`
/// it reaches, with one decimal place for every unit above bytes.
fn scaled_size(bytes: f64, step: f64, units: &[&str]) -> String {
    let mut value = bytes.max(0.0);
    let mut unit = 0;
    while value >= step && unit + 1 < units.len() {
        value /= step;
        unit += 1;
    }
    let named = units.get(unit).copied().unwrap_or("B");
    if unit == 0 {
        return format!("{:.0}{named}", value);
    }
    format!("{value:.1}{named}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::guest_block_devices::GuestDeviceKind;

    /// An attached device of `size_gib` GiB whose volume provisions `iops`.
    fn device(size_gib: i32, iops: Option<i32>) -> GuestBlockDevice {
        GuestBlockDevice {
            node: "nvme1n1".to_string(),
            device_name: "/dev/sdf".to_string(),
            volume_id: "vol-0123456789abcdef0".to_string(),
            size_gib,
            iops,
            root: false,
            major_minor: (259, 1),
            kind: GuestDeviceKind::Ebs,
        }
    }

    /// The command line of a job over that device, at `rate` IOPS.
    fn job(options: &[&str]) -> BenchmarkJob {
        let words: Vec<String> = options.iter().map(|word| (*word).to_string()).collect();
        BenchmarkJob::of(&words).expect("the job reads")
    }

    /// RULE: the rate a job reports for a device is the IOPS the volume behind it provisions,
    /// bounded by the IOPS the instance's EBS attachment can reach.
    ///
    /// The rows differ along what the rule generalises over: whether the volume's own rate or the
    /// attachment's is the smaller, and a device whose volume provisions no rate at all.
    #[test]
    fn the_reported_rate_is_the_volume_bounded_by_the_attachment() {
        // (case, the volume's provisioned IOPS, the attachment's ceiling, the rate reported)
        type RateRow = (&'static str, Option<i32>, Option<i32>, Option<u64>);
        let rows: &[RateRow] = &[
            ("a volume below the ceiling", Some(3_000), Some(18_750), Some(3_000)),
            ("a volume above it", Some(64_000), Some(18_750), Some(18_750)),
            ("a volume at it", Some(18_750), Some(18_750), Some(18_750)),
            ("a volume that provisions none", None, Some(18_750), Some(18_750)),
            ("a machine with no published ceiling", Some(500), None, Some(500)),
            ("neither figure held", None, None, None),
        ];
        for (case, provisioned, ceiling, expected) in rows {
            let reported = provisioned_iops(&device(4, *provisioned), *ceiling);
            assert!(
                reported == *expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }

    /// RULE: a job's extent follows from the rate and from the job's own parameters — the block
    /// size, the extent it named and the runtime it asked for.
    #[test]
    fn the_run_follows_from_the_rate_and_the_jobs_own_parameters() {
        let measured = device(4, Some(3_000));
        let read = job(&[
            "--name=randread",
            "--filename=/dev/nvme1n1",
            "--rw=randread",
            "--bs=4k",
            "--runtime=10",
            "--time_based",
        ]);
        let (reads, writes) = read.performed(&measured, 3_000);
        assert!(
            reads.iops == 3_000 && reads.operations == 30_000,
            "case \"a time-based read\": expected 3000 IOPS over 30000 operations, got \
             {reads:?}"
        );
        assert!(
            !writes.happened(),
            "case \"a time-based read\": a read job performs no writes, got {writes:?}"
        );
        // A job that named no runtime covers its whole extent, so the operations are the extent
        // divided by the block size.
        let whole = job(&[
            "--name=fill",
            "--filename=/dev/nvme1n1",
            "--rw=write",
            "--bs=1m",
            "--size=64m",
        ]);
        let (reads, writes) = whole.performed(&measured, 3_000);
        assert!(
            writes.operations == 64 && !reads.happened(),
            "case \"a sized write\": expected 64 operations of writes alone, got \
             {writes:?} / {reads:?}"
        );
    }

    /// RULE: a job pointed at a device this machine has not got is answered the way the program
    /// answers a file it could not open, and a command line that is no job at all is one the
    /// guest performs nothing of.
    #[test]
    fn a_command_line_that_is_no_job_is_not_performed() {
        // (case, the words, whether a job reads out of them)
        let rows: &[(&str, &[&str], bool)] = &[
            (
                "a job naming a target and a name",
                &["--name=j", "--filename=/dev/nvme1n1"],
                true,
            ),
            ("a job naming no target", &["--name=j"], false),
            (
                "a job naming no name, headed with the target instead",
                &["--filename=/dev/nvme1n1"],
                true,
            ),
            (
                "an invocation asking for help instead",
                &["--help", "--name=j", "--filename=/dev/nvme1n1"],
                false,
            ),
            (
                "a discard pattern no volume publishes a rate for",
                &["--name=j", "--filename=/dev/nvme1n1", "--rw=trim"],
                false,
            ),
            (
                "a job file named instead of options",
                &["jobs.fio"],
                false,
            ),
            (
                "an option whose value stands after it rather than glued on",
                &["--name", "j", "--filename", "/dev/nvme1n1", "--rw", "randread"],
                true,
            ),
            (
                "a job that puts its own files in a directory",
                &["--name=j", "--directory=/mnt"],
                true,
            ),
        ];
        for (case, words, reads) in rows {
            let given: Vec<String> = words.iter().map(|word| (*word).to_string()).collect();
            let read = BenchmarkJob::of(&given).is_some();
            assert!(
                read == *reads,
                "case {case:?}: expected the job to read {reads}, got {read}"
            );
        }
    }

    /// RULE: a size is read in every unit the program's own parameter syntax writes one in.
    #[test]
    fn a_size_is_read_in_every_unit_the_program_writes_one_in() {
        // (case, as written, the bytes it names) — the suffixes `fio`'s "Parameter types"
        // publishes, each spelled with and without its trailing `b`.
        let rows: &[(&str, &str, Option<u64>)] = &[
            ("a bare count of bytes", "4096", Some(4096)),
            ("kibibytes", "4k", Some(4096)),
            ("kibibytes spelled with a b", "4kb", Some(4096)),
            ("mebibytes", "1m", Some(1024 * 1024)),
            ("mebibytes in upper case", "1M", Some(1024 * 1024)),
            ("gibibytes", "2g", Some(2 * 1024 * 1024 * 1024)),
            ("tebibytes", "1t", Some(1024_u64.pow(4))),
            ("pebibytes", "1p", Some(1024_u64.pow(5))),
            ("a size that is no number", "lots", None),
        ];
        for (case, written, expected) in rows {
            let read = size_bytes(written);
            assert!(
                read == *expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }
}
