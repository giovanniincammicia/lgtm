//! Spawner: every child runs with the app's PATH in its own process group (Unix) or job
//! object (Windows), so it can be killed with everything it started, alone or all at once on
//! quit. On Windows no child opens a console window.

use std::{
    collections::HashMap,
    ffi::OsString,
    io::{self, Read},
    path::PathBuf,
    process::{ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Output, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use process_wrap::std::{ChildWrapper, CommandWrap};

#[cfg(windows)]
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::log::Log;

type Tracked = Arc<Mutex<Box<dyn ChildWrapper>>>;

pub struct Spawner {
    path: OsString,
    /// Live children by pid; `None` once shut down, so no new child can start.
    live: Mutex<Option<HashMap<u32, Tracked>>>,
    log: Arc<Log>,
    /// An empty folder the app owns, passed to git as `core.hooksPath` so no repo hook runs.
    pub git_hooks: PathBuf,
}

/// A child the Spawner can kill with its whole tree; its pipes are taken as with `std`.
pub struct Child {
    pub stdin: Option<ChildStdin>,
    pub stdout: Option<ChildStdout>,
    pub stderr: Option<ChildStderr>,
    pid: u32,
    wrap: Tracked,
}

impl Child {
    pub fn id(&self) -> u32 {
        self.pid
    }

    /// The child's own exit, not its tree's (what it started may outlive it, as with `std`).
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.wrap.lock().unwrap().inner_mut().try_wait()
    }

    /// Polls rather than blocks, so `Spawner::kill` on another thread can still reach the child.
    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        let mut nap = Duration::from_millis(1);
        loop {
            if let Some(status) = self.try_wait()? {
                return Ok(status);
            }
            thread::sleep(nap);
            nap = (nap * 2).min(Duration::from_millis(50));
        }
    }

    /// As with `std`: closes stdin, reads stdout and stderr to the end, then waits.
    pub fn wait_with_output(mut self) -> io::Result<Output> {
        self.stdin.take();
        let errors = self.stderr.take().map(|mut pipe| {
            thread::spawn(move || {
                let mut buf = Vec::new();
                pipe.read_to_end(&mut buf).map(|_| buf)
            })
        });
        let mut stdout = Vec::new();
        if let Some(mut pipe) = self.stdout.take() {
            pipe.read_to_end(&mut stdout)?;
        }
        let stderr = match errors {
            Some(reader) => reader.join().map_err(|_| io::Error::other("stderr reader panicked"))??,
            None => Vec::new(),
        };
        Ok(Output { status: self.wait()?, stdout, stderr })
    }
}

impl Spawner {
    pub fn new(path: OsString, log: Arc<Log>, git_hooks: PathBuf) -> Spawner {
        Spawner { path, live: Mutex::new(Some(HashMap::new())), log, git_hooks }
    }

    /// Starts `cmd` in its own process group or job with the app's PATH. Whoever waits on the
    /// child calls `forget` with its pid afterwards.
    /// Refuses once the app is shutting down.
    pub fn spawn(&self, mut cmd: Command) -> io::Result<Child> {
        // Spawn under the lock so `kill_all` can't run between spawn and registration.
        let mut live = self.live.lock().unwrap();
        let Some(live) = live.as_mut() else {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "the app is shutting down"));
        };
        let program = cmd.get_program().to_string_lossy().into_owned();
        cmd.env("PATH", &self.path);
        let mut wrap = CommandWrap::from(cmd);
        #[cfg(unix)]
        wrap.wrap(process_wrap::std::ProcessGroup::leader());
        #[cfg(windows)]
        wrap.wrap(process_wrap::std::CreationFlags(CREATE_NO_WINDOW))
            .wrap(job::DiesWithApp)
            .wrap(process_wrap::std::JobObject);
        let mut child = wrap.spawn().inspect_err(|e| self.log.write(&format!("spawn {program} failed: {e}")))?;
        let (stdin, stdout, stderr) = (child.stdin().take(), child.stdout().take(), child.stderr().take());
        let pid = child.id();
        let wrap = Arc::new(Mutex::new(child));
        live.insert(pid, wrap.clone());
        Ok(Child { stdin, stdout, stderr, pid, wrap })
    }

    /// Starts `cmd` untracked and outside any job, for what may outlive the app (a browser,
    /// an editor): neither `kill_all` nor the app's exit takes it down.
    pub fn spawn_detached(&self, mut cmd: Command) -> io::Result<std::process::Child> {
        cmd.env("PATH", &self.path);
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, CREATE_NO_WINDOW.0);
        cmd.spawn().inspect_err(|e| {
            self.log.write(&format!("spawn {} failed: {e}", cmd.get_program().to_string_lossy()))
        })
    }

    /// The PATH every child gets.
    pub fn path(&self) -> &OsString {
        &self.path
    }

    pub fn forget(&self, pid: u32) {
        if let Some(live) = self.live.lock().unwrap().as_mut() {
            live.remove(&pid);
        }
    }

    pub fn log(&self, line: &str) {
        self.log.write(line);
    }

    /// Runs `program` to completion, found on the app's PATH. Failures and their stderr
    /// go to the log.
    pub fn output(&self, program: &str, args: &[&str]) -> io::Result<Output> {
        self.output_with(program, args, |_| {})
    }

    /// `output`, with `setup` adjusting the command first (per-call env).
    pub fn output_with(&self, program: &str, args: &[&str], setup: impl FnOnce(&mut Command)) -> io::Result<Output> {
        self.output_input(program, args, setup, None)
    }

    /// `output_with`, writing `input` (when given) to the child's stdin.
    pub fn output_input(
        &self,
        program: &str,
        args: &[&str],
        setup: impl FnOnce(&mut Command),
        input: Option<&[u8]>,
    ) -> io::Result<Output> {
        let mut cmd = Command::new(program);
        setup(&mut cmd);
        let stdin = if input.is_some() { Stdio::piped() } else { Stdio::null() };
        cmd.args(args).stdin(stdin).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = self.spawn(cmd)?;
        let pid = child.id();
        if let (Some(input), Some(mut pipe)) = (input, child.stdin.take()) {
            // Small bodies: written whole before reading; dropping the pipe closes stdin.
            let _ = io::Write::write_all(&mut pipe, input);
        }
        let out = child.wait_with_output();
        self.forget(pid);

        match &out {
            Ok(o) if !o.status.success() => self.log.write(&format!(
                "{program} exited with {}: {}",
                o.status,
                String::from_utf8_lossy(&o.stderr).trim()
            )),
            Err(e) => self.log.write(&format!("{program} wait failed: {e}")),
            Ok(_) => {}
        }
        out
    }

    /// Kills the live child `pid` with everything it started; nothing when it already ended.
    pub fn kill(&self, pid: u32) {
        let tracked = self.live.lock().unwrap().as_ref().and_then(|live| live.get(&pid).cloned());
        if let Some(child) = tracked {
            // A tree that already ended fails here, which is fine.
            let _ = child.lock().unwrap().start_kill();
        }
    }

    /// Kills every live child with everything it started, and refuses any later spawn.
    pub fn kill_all(&self) {
        for (_, child) in self.live.lock().unwrap().take().into_iter().flatten() {
            let _ = child.lock().unwrap().start_kill();
        }
    }
}

/// process-wrap's own job is not kill-on-close, so a crashed or killed app would leave its
/// children running. Each child also joins one app-wide job with KILL_ON_JOB_CLOSE, whose
/// only handle dies with the app; process-wrap's per-child job then nests inside it.
#[cfg(windows)]
mod job {
    use std::{io, process::Command, sync::OnceLock};

    use process_wrap::std::{CommandWrap, CommandWrapper};
    use windows::Win32::{
        Foundation::HANDLE,
        System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        },
    };

    #[derive(Debug)]
    pub struct DiesWithApp;

    /// The raw handle as an integer, so it can live in a static; never closed on purpose.
    fn app_job() -> io::Result<HANDLE> {
        static JOB: OnceLock<Result<isize, String>> = OnceLock::new();
        let job = JOB.get_or_init(|| {
            // SAFETY: plain Win32 calls on a handle we just created and own.
            unsafe {
                let job = CreateJobObjectW(None, None).map_err(|e| e.to_string())?;
                let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as _,
                    size_of_val(&info) as u32,
                )
                .map_err(|e| e.to_string())?;
                Ok(job.0 as isize)
            }
        });
        job.clone().map(|h| HANDLE(h as _)).map_err(io::Error::other)
    }

    impl CommandWrapper for DiesWithApp {
        // Runs while the child is still suspended (process-wrap's JobObject resumes it after
        // its own assignment), so nothing the child starts escapes the app-wide job.
        fn post_spawn(&mut self, _: &mut Command, child: &mut std::process::Child, _: &CommandWrap) -> io::Result<()> {
            use std::os::windows::io::AsRawHandle;
            // SAFETY: both handles are live: the job is never closed, the child is ours.
            let joined = app_job().and_then(|job| {
                unsafe { AssignProcessToJobObject(job, HANDLE(child.as_raw_handle())) }.map_err(io::Error::other)
            });
            if joined.is_err() {
                // Still suspended: don't leave it behind.
                let _ = child.kill();
            }
            joined
        }
    }
}
