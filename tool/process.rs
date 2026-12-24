//! 別のプログラムの起動と、途中で止めるように言われたときの扱い

use crate::text::pick;
use std::io::{self, ErrorKind, Read};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

static STOPPED: AtomicBool = AtomicBool::new(false);

/// Ctrl+C か、外からの停止が来たか。長く待つ所は、これを見ながら待つ
pub fn is_stopped() -> bool {
    STOPPED.load(Ordering::Relaxed)
}

/// Ctrl+C と停止で、すぐには終わらず、印を付けるようにする。片付けと、結果を出すことは、最後までする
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
            // SAFETY: SIGINT と SIGTERM。mark は、シグナルの中でしてよいこと（アトミックな書き込み）だけをする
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
        // SAFETY: mark は、どのスレッドから呼ばれてもよい
        unsafe { SetConsoleCtrlHandler(mark, 1) };
    }
}

/// 止めるように言われるまで、ready が Some を返すのを待つ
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

/// 動かして、終わりと出力を待つ。patience を過ぎるか、止めるように言われたら、そのプログラムも止める
pub fn run(command: &mut Command, patience: Duration) -> io::Result<Said> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0); // 止めるときに、そこから動いたものも一緒に止める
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
        // SAFETY: 自分が作った、まだ終わりを受け取っていないプロセスの組にだけ送る（SIGKILL）
        unsafe { kill(-(child.id() as i32), 9) };
    }
    child.kill()?;
    child.wait().map(|_| ())
}
