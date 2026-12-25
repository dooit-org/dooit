//! Shell commands, run in the background
//!
//! Keys (`run = "..."`) and `command` bar widgets run shell commands without
//! blocking the UI: each run gets a thread, and its outcome comes back over a
//! channel that the app drains on the UI thread (`Runner::finished`). There's
//! no async runtime (see DECISIONS.md): threads and channels are enough for
//! a handful of short commands.
//!
//! Details about the highlighted items go in as environment variables only,
//! never into the command text, so a description can't run as code. Inherited
//! `DOOIT_*` variables are removed first, so a command never sees stale ones.
//!
//! A command gets `TIMEOUT` to finish. On Unix it runs in its own process
//! group, and a timeout kills the whole group: the shell's children too, which
//! would otherwise keep running and hold its output pipes open. When dooit
//! quits, every group still running is killed (`Runner::kill_all`, also on
//! drop), including what a finished command left running in the background,
//! so commands never outlive dooit. On Windows the process tree is killed
//! with `taskkill`.

use std::collections::HashMap;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// How long a command may run before it's killed
pub const TIMEOUT: Duration = Duration::from_secs(10);

/// How often a running command is checked on
const POLL: Duration = Duration::from_millis(10);

/// How long to wait for a killed command's output pipes to close: a process
/// that left the group may hold them forever, and isn't worth waiting for
const DRAIN: Duration = Duration::from_millis(100);

/// How a command ended
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It exited with 0; its output, trimmed
    Success(String),
    Failure(Failure),
}

/// Why a command didn't succeed
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// A non-zero exit code, with the first line it wrote to stderr
    Exit {
        code: i32,
        stderr: Option<String>,
    },
    /// Stopped by a signal (Unix)
    Signal(i32),
    TimedOut(Duration),
    /// The shell couldn't be started
    Spawn(String),
    /// dooit was quitting, so it was stopped as soon as it started
    Stopped,
}

impl Failure {
    /// What the error notification says
    pub fn message(&self, command: &str) -> String {
        match self {
            Failure::Exit {
                code,
                stderr: Some(line),
            } => format!("`{command}` failed with exit code {code}: {line}"),
            Failure::Exit { code, stderr: None } => {
                format!("`{command}` failed with exit code {code}")
            }
            Failure::Signal(signal) => format!("`{command}` was stopped by signal {signal}"),
            Failure::TimedOut(after) => {
                format!("`{command}` timed out after {}s", after.as_secs_f64())
            }
            Failure::Spawn(error) => format!("`{command}` couldn't start: {error}"),
            Failure::Stopped => format!("`{command}` was stopped"),
        }
    }
}

/// The processes (process groups, on Unix) of the commands still running,
/// so they can all be killed when dooit quits
///
/// On Unix a command's group stays here after its shell has finished for as
/// long as anything is left in it: `sleep 99 &` with its output redirected
/// lets the shell finish at once, but the `sleep` is still in the group and
/// must not outlive dooit. Such leftover groups are pruned once empty
/// (`prune`, on every `Runner::finished`, so every tick, and right before
/// `kill_all`), so a group id is never kept long after its group is gone and
/// can't be reused for an unrelated group by the time it's killed. While a
/// group has a member, the system doesn't reuse its id.
#[derive(Clone, Default)]
pub struct Processes(Arc<Mutex<Registry>>);

#[derive(Default)]
struct Registry {
    /// Set by `kill_all`: a command starting after it is killed at once
    closed: bool,
    next: u64,
    running: HashMap<u64, u32>,
    /// Groups of finished commands with processes still in them
    leftover: Vec<u32>,
}

impl Processes {
    fn lock(&self) -> MutexGuard<'_, Registry> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Records a started process until the returned guard is dropped, or
    /// `None` when dooit is already quitting (the caller kills it)
    ///
    /// Recording and `kill_all` take the same lock, so a command that starts
    /// while dooit quits is either killed by `kill_all` or refused here.
    fn add(&self, pid: u32) -> Option<Registered> {
        let mut registry = self.lock();
        if registry.closed {
            return None;
        }
        let key = registry.next;
        registry.next += 1;
        registry.running.insert(key, pid);
        Some(Registered {
            processes: self.clone(),
            key,
            killed: false,
        })
    }

    /// Kills every running command with its children, and what finished
    /// commands left behind, and any command that starts from now on
    pub fn kill_all(&self) {
        let mut registry = self.lock();
        registry.closed = true;
        registry.prune();
        for pid in registry.running.values().chain(&registry.leftover) {
            kill_tree(*pid);
        }
        registry.leftover.clear();
    }

    /// Forgets the leftover groups that are empty now
    pub fn prune(&self) {
        self.lock().prune();
    }

    /// How many commands are running
    pub fn count(&self) -> usize {
        self.lock().running.len()
    }

    /// How many finished commands left processes behind in their group
    pub fn leftover(&self) -> usize {
        self.lock().leftover.len()
    }
}

impl Registry {
    fn prune(&mut self) {
        self.leftover.retain(|&group| group_alive(group));
    }
}

/// A running command's entry in `Processes`, removed on drop; its group
/// stays as leftover if anything is still in it, unless it was killed
struct Registered {
    processes: Processes,
    key: u64,
    killed: bool,
}

impl Drop for Registered {
    fn drop(&mut self) {
        let mut registry = self.processes.lock();
        let Some(group) = registry.running.remove(&self.key) else {
            return;
        };
        if !self.killed && group_alive(group) {
            registry.leftover.push(group);
        }
    }
}

/// Whether anything is left in the process group
#[cfg(unix)]
fn group_alive(group: u32) -> bool {
    let Ok(group) = libc::pid_t::try_from(group) else {
        return false;
    };
    // SAFETY: signal 0 sends nothing; it only checks the group exists
    let found = unsafe { libc::killpg(group, 0) } == 0;
    found || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
}

/// Windows has no groups to look for: the tree is killed with the command
#[cfg(windows)]
fn group_alive(_: u32) -> bool {
    false
}

/// The shell that runs `command`: `sh -c` on Unix, in its own process group
#[cfg(unix)]
fn shell(command: &str) -> Command {
    use std::os::unix::process::CommandExt;

    let mut shell = Command::new("sh");
    shell.arg("-c").arg(command).process_group(0);
    shell
}

/// The shell that runs `command`: `cmd /C` on Windows, in a new process
/// group and without a console of its own
#[cfg(windows)]
fn shell(command: &str) -> Command {
    use std::os::windows::process::CommandExt;

    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut shell = Command::new("cmd");
    // as written: Rust's quoting rules aren't cmd's
    shell
        .arg("/C")
        .raw_arg(command)
        .creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    shell
}

/// Kills a command's process group: the shell and everything it started
#[cfg(unix)]
fn kill_tree(pid: u32) {
    let Ok(group) = libc::pid_t::try_from(pid) else {
        return;
    };
    // SAFETY: killpg only sends a signal; a group that's gone is an error
    // we don't need
    unsafe {
        libc::killpg(group, libc::SIGKILL);
    }
}

/// Kills a command's process tree
#[cfg(windows)]
fn kill_tree(pid: u32) {
    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[derive(Clone, Copy)]
enum Stream {
    Out,
    Err,
}

/// Reads a pipe to its end on its own thread, so neither pipe can fill up
/// and stall the command
fn read_in_background(
    pipe: Option<impl Read + Send + 'static>,
    stream: Stream,
    to: &Sender<(Stream, Vec<u8>)>,
) {
    let to = to.clone();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        let _ = to.send((stream, bytes));
    });
}

/// Runs `command` in the shell with `vars` added to the environment, and
/// waits for it (at most `timeout`)
///
/// Blocks; `Runner` calls it on a thread of its own.
pub fn run(
    command: &str,
    vars: &[(String, String)],
    timeout: Duration,
    processes: &Processes,
) -> Outcome {
    let mut shell = shell(command);
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("DOOIT_") {
            shell.env_remove(name);
        }
    }
    shell
        .envs(vars.iter().map(|(name, value)| (name, value)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match shell.spawn() {
        Ok(child) => child,
        Err(error) => return Outcome::Failure(Failure::Spawn(error.to_string())),
    };
    let Some(mut registered) = processes.add(child.id()) else {
        stop(&mut child);
        return Outcome::Failure(Failure::Stopped);
    };

    let (sender, output) = mpsc::channel();
    read_in_background(child.stdout.take(), Stream::Out, &sender);
    read_in_background(child.stderr.take(), Stream::Err, &sender);
    drop(sender);

    let deadline = Instant::now() + timeout;
    let mut status = None;
    let (mut stdout, mut stderr) = (None, None);
    loop {
        if status.is_none() {
            match child.try_wait() {
                Ok(exited) => status = exited,
                Err(error) => {
                    stop(&mut child);
                    return Outcome::Failure(Failure::Spawn(error.to_string()));
                }
            }
        }
        // done once it has exited and both pipes are closed: a child it left
        // behind may still be writing
        if status.is_some() && stdout.is_some() && stderr.is_some() {
            break;
        }
        if Instant::now() >= deadline {
            stop(&mut child);
            registered.killed = true;
            // the pipes close with the group; wait briefly so the readers end
            let drain_until = Instant::now() + DRAIN;
            while Instant::now() < drain_until && output.recv_timeout(POLL).is_ok() {}
            return Outcome::Failure(Failure::TimedOut(timeout));
        }
        match output.recv_timeout(POLL) {
            Ok((Stream::Out, bytes)) => stdout = Some(bytes),
            Ok((Stream::Err, bytes)) => stderr = Some(bytes),
            Err(RecvTimeoutError::Timeout) => {}
            // both pipes read: only the exit is left to wait for
            Err(RecvTimeoutError::Disconnected) => thread::sleep(POLL),
        }
    }

    let text = |bytes: Option<Vec<u8>>| {
        String::from_utf8_lossy(&bytes.unwrap_or_default())
            .trim()
            .to_string()
    };
    let status = status.expect("the loop ends once it has exited");
    if status.success() {
        return Outcome::Success(text(stdout));
    }
    let stderr = text(stderr);
    let first_line = stderr.lines().map(str::trim).find(|l| !l.is_empty());
    match status.code() {
        Some(code) => Outcome::Failure(Failure::Exit {
            code,
            stderr: first_line.map(String::from),
        }),
        None => Outcome::Failure(Failure::Signal(signal(&status))),
    }
}

/// Kills a command's whole tree and reaps the shell
fn stop(child: &mut Child) {
    kill_tree(child.id());
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(unix)]
fn signal(status: &std::process::ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    status.signal().unwrap_or(0)
}

#[cfg(not(unix))]
fn signal(_: &std::process::ExitStatus) -> i32 {
    0
}

/// Runs commands on background threads; outcomes come back tagged with `T`
/// (what the command was for), for the UI thread to collect
pub struct Runner<T> {
    sender: Sender<(T, Outcome)>,
    receiver: Receiver<(T, Outcome)>,
    processes: Processes,
    in_flight: usize,
    /// How long each command may run (`TIMEOUT`; shorter in tests)
    pub timeout: Duration,
}

impl<T: Send + 'static> Default for Runner<T> {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Runner {
            sender,
            receiver,
            processes: Processes::default(),
            in_flight: 0,
            timeout: TIMEOUT,
        }
    }
}

impl<T: Send + 'static> Runner<T> {
    /// Starts `command` in the background
    pub fn start(&mut self, command: String, vars: Vec<(String, String)>, tag: T) {
        let sender = self.sender.clone();
        let processes = self.processes.clone();
        let timeout = self.timeout;
        self.in_flight += 1;
        thread::spawn(move || {
            let outcome = run(&command, &vars, timeout, &processes);
            let _ = sender.send((tag, outcome));
        });
    }

    /// The commands that have finished since the last call; never blocks.
    /// Also forgets leftover process groups that have emptied.
    pub fn finished(&mut self) -> Vec<(T, Outcome)> {
        self.processes.prune();
        let done: Vec<_> = self.receiver.try_iter().collect();
        self.in_flight -= done.len();
        done
    }

    /// Waits until every started command has finished, at most `max`, and
    /// returns their outcomes
    pub fn wait(&mut self, max: Duration) -> Vec<(T, Outcome)> {
        let deadline = Instant::now() + max;
        let mut done = Vec::new();
        while self.in_flight > 0 {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.receiver.recv_timeout(left) {
                Ok(finished) => {
                    self.in_flight -= 1;
                    done.push(finished);
                }
                Err(_) => break,
            }
        }
        done
    }

    /// How many started commands haven't been collected yet
    pub fn in_flight(&self) -> usize {
        self.in_flight
    }

    /// Kills every running command, and any started later
    pub fn kill_all(&self) {
        self.processes.kill_all();
    }
}

impl<T> Drop for Runner<T> {
    fn drop(&mut self) {
        self.processes.kill_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_messages() {
        let exit = |stderr: Option<&str>| Failure::Exit {
            code: 2,
            stderr: stderr.map(String::from),
        };
        assert_eq!(
            exit(Some("no such file")).message("ls x"),
            "`ls x` failed with exit code 2: no such file"
        );
        assert_eq!(
            exit(None).message("false"),
            "`false` failed with exit code 2"
        );
        assert_eq!(
            Failure::TimedOut(TIMEOUT).message("sleep 20"),
            "`sleep 20` timed out after 10s"
        );
        assert_eq!(
            Failure::TimedOut(Duration::from_millis(300)).message("sleep 1"),
            "`sleep 1` timed out after 0.3s"
        );
        assert_eq!(
            Failure::Signal(9).message("x"),
            "`x` was stopped by signal 9"
        );
    }

    #[test]
    fn refused_once_closed() {
        let processes = Processes::default();
        // a pid no process has, so its group isn't kept as leftover
        let registered = processes.add(0x7fff_fff0).unwrap();
        assert_eq!(processes.count(), 1);
        drop(registered);
        assert_eq!(processes.count(), 0);
        // nothing is running, so nothing is killed
        processes.kill_all();
        assert!(processes.add(0x7fff_fff0).is_none());
    }

    #[cfg(unix)]
    mod unix {
        use super::super::*;

        fn sh(command: &str) -> Outcome {
            run(command, &[], Duration::from_secs(5), &Processes::default())
        }

        /// Whether a process with this pid is still running
        fn alive(pid: i32) -> bool {
            // SAFETY: signal 0 only checks the process exists
            unsafe { libc::kill(pid, 0) == 0 }
        }

        #[test]
        fn output_is_trimmed() {
            assert_eq!(
                sh("printf '  one\\ntwo  \\n\\n'"),
                Outcome::Success("one\ntwo".into())
            );
        }

        #[test]
        fn exit_codes_come_with_the_first_stderr_line() {
            assert_eq!(
                sh("echo first >&2; echo second >&2; exit 3"),
                Outcome::Failure(Failure::Exit {
                    code: 3,
                    stderr: Some("first".into())
                })
            );
            assert_eq!(
                sh("exit 1"),
                Outcome::Failure(Failure::Exit {
                    code: 1,
                    stderr: None
                })
            );
        }

        #[test]
        fn variables_are_set_and_inherited_dooit_ones_removed() {
            // SAFETY: no other test reads or writes this variable
            unsafe { std::env::set_var("DOOIT_STALE_FOR_TEST", "old") };
            let vars = vec![("DOOIT_DESCRIPTION".to_string(), "a $(b) `c`".to_string())];
            let outcome = run(
                "printf '%s|%s' \"$DOOIT_DESCRIPTION\" \"${DOOIT_STALE_FOR_TEST-unset}\"",
                &vars,
                Duration::from_secs(5),
                &Processes::default(),
            );
            assert_eq!(outcome, Outcome::Success("a $(b) `c`|unset".into()));
        }

        #[test]
        fn a_timeout_kills_the_whole_group() {
            let processes = Processes::default();
            let started = Instant::now();
            // the shell starts a child that outlives it unless the group dies
            let outcome = run(
                "sleep 30 & echo $! ; wait",
                &[],
                Duration::from_millis(300),
                &processes,
            );
            assert_eq!(
                outcome,
                Outcome::Failure(Failure::TimedOut(Duration::from_millis(300)))
            );
            assert!(started.elapsed() < Duration::from_secs(5));
            assert_eq!(processes.count(), 0);
        }

        #[test]
        fn a_timeout_kills_children_holding_the_pipes() {
            // the shell exits at once; its child keeps stdout open
            let dir = tempfile::tempdir().unwrap();
            let pid_file = dir.path().join("pid");
            let command = format!("sleep 30 & echo $! > '{}'", pid_file.display());
            let outcome = run(
                &command,
                &[],
                Duration::from_millis(300),
                &Processes::default(),
            );
            assert!(matches!(outcome, Outcome::Failure(Failure::TimedOut(_))));
            let pid: i32 = std::fs::read_to_string(&pid_file)
                .unwrap()
                .trim()
                .parse()
                .unwrap();
            // killed with SIGKILL; reaped by init shortly after
            let deadline = Instant::now() + Duration::from_secs(2);
            while alive(pid) && Instant::now() < deadline {
                thread::sleep(POLL);
            }
            assert!(!alive(pid), "sleep {pid} outlived the timeout");
        }

        fn read_pid(path: &std::path::Path) -> i32 {
            std::fs::read_to_string(path)
                .unwrap()
                .trim()
                .parse()
                .unwrap()
        }

        fn wait_until_dead(pid: i32) -> bool {
            let deadline = Instant::now() + Duration::from_secs(2);
            while alive(pid) && Instant::now() < deadline {
                thread::sleep(POLL);
            }
            !alive(pid)
        }

        #[test]
        fn a_background_child_keeps_its_group_until_kill_all() {
            let dir = tempfile::tempdir().unwrap();
            let pid_file = dir.path().join("pid");
            let processes = Processes::default();
            // the shell finishes at once; the sleep stays in its group
            let command = format!(
                "sleep 999 >/dev/null 2>&1 & echo $! > '{}'",
                pid_file.display()
            );
            let outcome = run(&command, &[], Duration::from_secs(5), &processes);
            assert_eq!(outcome, Outcome::Success(String::new()));
            let pid = read_pid(&pid_file);
            assert_eq!((processes.count(), processes.leftover()), (0, 1));
            processes.prune();
            assert_eq!(processes.leftover(), 1);

            processes.kill_all();
            let dead = wait_until_dead(pid);
            if !dead {
                // SAFETY: only signals the sleep this test started
                unsafe { libc::kill(pid, libc::SIGKILL) };
            }
            assert!(dead, "sleep {pid} outlived kill_all");
            assert_eq!(processes.leftover(), 0);
        }

        #[test]
        fn an_emptied_group_is_forgotten() {
            let dir = tempfile::tempdir().unwrap();
            let pid_file = dir.path().join("pid");
            let processes = Processes::default();
            let command = format!(
                "sleep 0.2 >/dev/null 2>&1 & echo $! > '{}'",
                pid_file.display()
            );
            run(&command, &[], Duration::from_secs(5), &processes);
            assert_eq!(processes.leftover(), 1);
            assert!(wait_until_dead(read_pid(&pid_file)));
            processes.prune();
            assert_eq!(processes.leftover(), 0);
        }

        #[test]
        fn kill_all_stops_running_commands_and_later_ones() {
            let mut runner: Runner<u8> = Runner::default();
            runner.start("sleep 30".into(), vec![], 1);
            let deadline = Instant::now() + Duration::from_secs(2);
            while runner.processes.count() == 0 && Instant::now() < deadline {
                thread::sleep(POLL);
            }
            runner.kill_all();
            let done = runner.wait(Duration::from_secs(2));
            assert_eq!(
                done,
                vec![(1, Outcome::Failure(Failure::Signal(libc::SIGKILL)))]
            );

            runner.start("echo late".into(), vec![], 2);
            let done = runner.wait(Duration::from_secs(2));
            assert_eq!(done, vec![(2, Outcome::Failure(Failure::Stopped))]);
            assert_eq!(runner.in_flight(), 0);
        }

        #[test]
        fn the_runner_hands_outcomes_back_with_their_tags() {
            let mut runner: Runner<&str> = Runner::default();
            runner.start("echo a".into(), vec![], "a");
            runner.start("exit 4".into(), vec![], "b");
            assert_eq!(runner.in_flight(), 2);
            let mut done = runner.wait(Duration::from_secs(5));
            done.sort_by_key(|(tag, _)| *tag);
            assert_eq!(
                done,
                vec![
                    ("a", Outcome::Success("a".into())),
                    (
                        "b",
                        Outcome::Failure(Failure::Exit {
                            code: 4,
                            stderr: None
                        })
                    ),
                ]
            );
            assert!(runner.finished().is_empty());
        }
    }
}
