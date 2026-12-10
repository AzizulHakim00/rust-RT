use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::Result;

#[cfg(windows)]
mod windows {
    use std::{
        fs,
        io::{Read, Write},
        os::windows::{
            io::{AsRawHandle, FromRawHandle, OwnedHandle},
            process::CommandExt,
        },
        process::{Child, Command, Stdio},
        sync::mpsc::{self, Receiver},
        thread,
        time::{Duration, Instant},
    };

    use anyhow::{bail, Context};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    use super::{Path, PathBuf, Result};

    pub struct Recorder {
        child: Child,
        staging: Option<tempfile::TempPath>,
        destination: PathBuf,
        log: Receiver<String>,
        stop_requested: Option<Instant>,
        _job: OwnedHandle,
    }

    impl Recorder {
        pub fn start(directory: &Path, session: i64) -> Result<Self> {
            Self::start_with_input(
                directory,
                session,
                &[
                    "-f",
                    "gdigrab",
                    "-framerate",
                    "15",
                    "-draw_mouse",
                    "1",
                    "-i",
                    "desktop",
                ],
            )
        }

        fn start_with_input(directory: &Path, session: i64, input: &[&str]) -> Result<Self> {
            fs::create_dir_all(directory)?;
            let program = std::env::var_os("RAJON_TRACKER_FFMPEG")
                .map(PathBuf::from)
                .or_else(|| {
                    let path = std::env::current_exe().ok()?.with_file_name("ffmpeg.exe");
                    path.is_file().then_some(path)
                })
                .unwrap_or_else(|| PathBuf::from("ffmpeg.exe"));
            let staging = tempfile::Builder::new()
                .prefix(&format!("session-{session}-"))
                .suffix(".part")
                .tempfile_in(directory)?
                .into_temp_path();
            let destination = staging.with_extension("mp4");

            let job = kill_on_close_job()?;
            let mut child = Command::new(program).creation_flags(0x08000000)
                .args(["-hide_banner", "-loglevel", "error", "-y"])
                .args(input)
                .args(["-an",
                       "-vf", "scale='min(1920,iw)':'min(1080,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2",
                       "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
                       "-crf", "25", "-threads", "2", "-f", "mp4"])
                .arg(staging.as_os_str()).stdin(Stdio::piped()).stdout(Stdio::null())
                .stderr(Stdio::piped()).spawn()
                .context("Could not start FFmpeg. Set RAJON_TRACKER_FFMPEG or put ffmpeg.exe alongside Rajon Tracker.")?;
            if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0
            {
                let error = std::io::Error::last_os_error();
                let _ = child.kill();
                let _ = child.wait();
                return Err(error).context("Could not bind screen capture to Rajon Tracker");
            }
            let stderr = child
                .stderr
                .take()
                .context("Could not read FFmpeg diagnostics")?;
            let (send, log) = mpsc::channel();
            thread::spawn(move || {
                let mut tail = Vec::new();
                let mut stderr = stderr;
                let mut buffer = [0; 4096];
                while let Ok(length) = stderr.read(&mut buffer) {
                    if length == 0 {
                        break;
                    }
                    tail.extend_from_slice(&buffer[..length]);
                    if tail.len() > 8192 {
                        tail.drain(..tail.len() - 8192);
                    }
                }
                let _ = send.send(String::from_utf8_lossy(&tail).trim().to_owned());
            });
            Ok(Self {
                child,
                staging: Some(staging),
                destination,
                log,
                stop_requested: None,
                _job: job,
            })
        }

        pub fn saving(&self) -> bool {
            self.stop_requested.is_some()
        }

        pub fn request_stop(&mut self) {
            if self.stop_requested.is_none() {
                self.stop_requested = Some(Instant::now());
                if let Some(mut stdin) = self.child.stdin.take() {
                    let _ = stdin.write_all(b"q\n");
                }
            }
        }

        pub fn poll(&mut self) -> Result<Option<PathBuf>> {
            if let Some(status) = self.child.try_wait()? {
                let message = self
                    .log
                    .recv_timeout(Duration::from_millis(80))
                    .unwrap_or_default();
                let staging = self.staging.take().context("Recording already finalized")?;
                if !status.success() || fs::metadata(&staging)?.len() < 1024 {
                    bail!("Screen recording could not be saved. {message}");
                }
                staging.persist_noclobber(&self.destination)?;
                return Ok(Some(self.destination.clone()));
            }
            if self
                .stop_requested
                .is_some_and(|at| at.elapsed() > Duration::from_secs(12))
            {
                self.child.kill()?;
                let _ = self.child.wait();
                bail!("FFmpeg timed out while saving the recording.");
            }
            Ok(None)
        }
    }

    #[cfg(test)]
    #[test]
    #[ignore = "requires FFmpeg on PATH or RAJON_TRACKER_FFMPEG"]
    fn saves_synthetic_video() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut recording = Recorder::start_with_input(
            directory.path(),
            1,
            &["-re", "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=15"],
        )?;
        let start = Instant::now();
        loop {
            if start.elapsed() >= Duration::from_secs(2) {
                recording.request_stop();
            }
            if let Some(path) = recording.poll()? {
                let bytes = std::fs::read(path)?;
                assert_eq!(&bytes[4..8], b"ftyp");
                assert!(bytes.windows(4).any(|window| window == b"moov"));
                assert_eq!(std::fs::read_dir(directory.path())?.count(), 1);
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        Ok(())
    }

    fn kill_on_close_job() -> Result<OwnedHandle> {
        // Owning the handle ensures the child is terminated if the app crashes.
        unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return Err(std::io::Error::last_os_error())
                    .context("Could not create the screen capture job");
            }
            let handle = OwnedHandle::from_raw_handle(handle);
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                handle.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of_val(&info) as u32,
            ) == 0
            {
                return Err(std::io::Error::last_os_error())
                    .context("Could not configure the screen capture job");
            }
            Ok(handle)
        }
    }
}

#[cfg(windows)]
pub use windows::Recorder;
#[cfg(not(windows))]
pub struct Recorder;
#[cfg(not(windows))]
impl Recorder {
    pub fn start(_: &Path, _: i64) -> Result<Self> {
        anyhow::bail!("Screen recording is available on Windows.")
    }
    pub fn saving(&self) -> bool {
        false
    }
    pub fn request_stop(&mut self) {}
    pub fn poll(&mut self) -> Result<Option<PathBuf>> {
        Ok(None)
    }
}

pub const POLL: Duration = Duration::from_millis(250);
