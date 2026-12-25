//! Starting other programs, and what to do when told to stop halfway

use crate::text::pick;
use std::io::{self, ErrorKind, Read};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

static STOPPED: AtomicBool = AtomicBool::new(false);

/// Has Ctrl+C or a stop from outside arrived? Places that wait for long watch this while they wait
pub fn is_stopped() -> bool {
    STOPPED.load(Ordering::Relaxed)
}

/// Makes Ctrl+C and a stop set a mark instead of ending at once. Cleaning up and showing the result are still done to the end
pub fn catch_stops() {
    #[cfg(unix)]
    {
        extern "C" fn mark(_: i32) {
            STOPPED.store(true, Ordering::Relaxed);
        }
        unsafe extern "C" {
            fn signal(number: i32, handler: extern "C" fn(i32)) -> usize;
        }
        for number in [2, 15] {
            // SAFETY: SIGINT and SIGTERM. mark does only what is allowed inside a signal (an atomic write)
            unsafe { signal(number, mark) };
        }
    }
    #[cfg(windows)]
    {
        extern "system" fn mark(_: u32) -> i32 {
            STOPPED.store(true, Ordering::Relaxed);
            1
        }
        unsafe extern "system" {
            fn SetConsoleCtrlHandler(handler: extern "system" fn(u32) -> i32, add: i32) -> i32;
        }
        // SAFETY: mark may be called from any thread
        unsafe { SetConsoleCtrlHandler(mark, 1) };
    }
}

/// Waits until ready returns Some, or until told to stop
pub fn wait_for<T>(mut ready: impl FnMut() -> io::Result<Option<T>>) -> io::Result<T> {
    let start = Instant::now();
    loop {
        if let Some(found) = ready()? {
            return Ok(found);
        }
        if is_stopped() {
            return Err(io::Error::new(ErrorKind::Interrupted, pick("途中で止めた", "stopped")));
        }
        thread::sleep((start.elapsed() / 10).clamp(Duration::from_micros(200), Duration::from_millis(20)));
    }
}

pub struct Said {
    pub status: ExitStatus,
    pub out: Vec<u8>,
    pub err: Vec<u8>,
}

/// Runs it and waits for the end and the output. After patience, or when told to stop, it stops that program too
pub fn run(command: &mut Command, patience: Duration) -> io::Result<Said> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0); // when stopping, everything it started is stopped with it
    if is_stopped() {
        return Err(ErrorKind::Interrupted.into());
    }
    let mut child = command.spawn()?;
    let (out, err) = (child.stdout.take(), child.stderr.take());
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        thread::spawn(move || {
            let mut all = Vec::new();
            pipe.map_or(Ok(0), |mut pipe| pipe.read_to_end(&mut all)).map(|_| all)
        })
    };
    let (out, err) = (read(out.map(|pipe| Box::new(pipe) as _)), read(err.map(|pipe| Box::new(pipe) as _)));
    let start = Instant::now();
    let ended = wait_for(|| match child.try_wait()? {
        None if start.elapsed() > patience => Err(ErrorKind::TimedOut.into()),
        status => Ok(status),
    });
    if ended.is_err() {
        stop(&mut child)?;
    }
    let read = |pipe: thread::JoinHandle<io::Result<Vec<u8>>>| pipe.join().unwrap_or(Ok(Vec::new()));
    let (out, err) = (read(out)?, read(err)?);
    Ok(Said { status: ended?, out, err })
}

fn stop(child: &mut Child) -> io::Result<()> {
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn kill(pid: i32, signal: i32) -> i32;
        }
        // SAFETY: sent only to the group of a process that was started here and whose end has not been collected yet (SIGKILL)
        unsafe { kill(-(child.id() as i32), 9) };
    }
    child.kill()?;
    child.wait().map(|_| ())
}
