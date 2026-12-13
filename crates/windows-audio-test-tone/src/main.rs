//! Deterministic WASAPI tone source used by Windows process-loopback tests.
//!
//! The helper is intentionally a small executable rather than a test-only
//! module: a test runner can launch it, read its PID, move that process to a
//! virtual endpoint, and then terminate it while a loopback route is active.
//! On non-Windows hosts the signal generator still compiles and is unit tested,
//! while the executable explains why the live smoke test cannot run.

// Interleaved audio frames intentionally use `chunks_exact` for clarity.
#![allow(clippy::chunks_exact_to_as_chunks)]

#[cfg(any(target_os = "windows", test))]
use std::f32::consts::TAU;
#[cfg(target_os = "windows")]
use std::process::{Child, Command};
#[cfg(any(target_os = "windows", test))]
use std::time::Duration;
#[cfg(target_os = "windows")]
use std::time::Instant;

#[cfg(any(target_os = "windows", test))]
const SAMPLE_RATE: u32 = 48_000;
#[cfg(any(target_os = "windows", test))]
const CHANNELS: u16 = 2;

#[cfg(any(target_os = "windows", test))]
#[derive(Clone, Debug)]
struct Options {
    duration: Duration,
    frequency: f32,
    amplitude: f32,
    sessions: usize,
    render_id: Option<String>,
    reopen_after_ms: Option<u64>,
    spawn_child_only: bool,
    child_leaf: bool,
}

#[cfg(any(target_os = "windows", test))]
impl Default for Options {
    fn default() -> Self {
        Self {
            duration: Duration::from_secs(10),
            frequency: 440.0,
            amplitude: 0.25,
            sessions: 1,
            render_id: None,
            reopen_after_ms: None,
            spawn_child_only: false,
            child_leaf: false,
        }
    }
}

/// A phase-continuous interleaved sine generator. It allocates only the
/// caller-owned block and is deterministic across helper invocations.
#[cfg(any(target_os = "windows", test))]
#[derive(Clone, Copy, Debug)]
struct Tone {
    phase: f32,
    phase_step: f32,
    amplitude: f32,
}

#[cfg(any(target_os = "windows", test))]
impl Tone {
    fn new(frequency: f32, amplitude: f32) -> Self {
        Self {
            phase: 0.0,
            phase_step: TAU * frequency / SAMPLE_RATE as f32,
            amplitude,
        }
    }

    fn fill(&mut self, output: &mut [f32]) {
        for frame in output.chunks_exact_mut(CHANNELS as usize) {
            let value = self.phase.sin() * self.amplitude;
            frame.fill(value);
            self.phase = (self.phase + self.phase_step).rem_euclid(TAU);
        }
    }
}

#[cfg(target_os = "windows")]
fn parse_options() -> Result<Options, String> {
    parse_arguments(std::env::args().skip(1))
}

#[cfg(any(target_os = "windows", test))]
fn parse_arguments<I, S>(arguments: I) -> Result<Options, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut options = Options::default();
    let mut args = arguments.into_iter().map(Into::into);
    while let Some(argument) = args.next() {
        if argument == "--spawn-child-only" {
            options.spawn_child_only = true;
            continue;
        }
        if argument == "--child-leaf" {
            options.child_leaf = true;
            continue;
        }
        let value = args
            .next()
            .ok_or_else(|| format!("missing value for {argument}"))?;
        match argument.as_str() {
            "--duration-ms" => {
                let millis = value
                    .parse::<u64>()
                    .map_err(|_| "--duration-ms must be an integer".to_owned())?;
                options.duration = Duration::from_millis(millis);
            }
            "--frequency" => {
                options.frequency = value
                    .parse::<f32>()
                    .map_err(|_| "--frequency must be a number".to_owned())?;
            }
            "--amplitude" => {
                options.amplitude = value
                    .parse::<f32>()
                    .map_err(|_| "--amplitude must be a number".to_owned())?;
            }
            "--sessions" => {
                options.sessions = value
                    .parse::<usize>()
                    .map_err(|_| "--sessions must be an integer".to_owned())?;
            }
            "--render-id" => {
                if value.is_empty() {
                    return Err("--render-id must not be empty".into());
                }
                options.render_id = Some(value);
            }
            "--reopen-after-ms" => {
                let millis = value
                    .parse::<u64>()
                    .map_err(|_| "--reopen-after-ms must be an integer".to_owned())?;
                if millis > 60_000 {
                    return Err("--reopen-after-ms must be between 0 and 60000".into());
                }
                options.reopen_after_ms = Some(millis);
            }
            _ => return Err(format!("unknown argument {argument}")),
        }
    }
    if !options.frequency.is_finite() || options.frequency <= 0.0 {
        return Err("frequency must be finite and positive".into());
    }
    if !options.amplitude.is_finite() || !(0.0..=1.0).contains(&options.amplitude) {
        return Err("amplitude must be finite and between 0 and 1".into());
    }
    if options.sessions == 0 {
        return Err("sessions must be at least one".into());
    }
    Ok(options)
}

#[cfg(target_os = "windows")]
fn main() {
    let options = match parse_options() {
        Ok(options) => options,
        Err(error) => {
            eprintln!("{error}\nusage: windows-audio-test-tone [--duration-ms N] [--frequency HZ] [--amplitude 0..1] [--sessions N] [--render-id MMDEVICE_ID] [--reopen-after-ms N] [--spawn-child-only]");
            std::process::exit(2);
        }
    };
    println!(
        "pid={} sample-rate={} channels={} frequency={} amplitude={} sessions={} reopen-after-ms={:?}",
        std::process::id(),
        SAMPLE_RATE,
        CHANNELS,
        options.frequency,
        options.amplitude,
        options.sessions,
        options.reopen_after_ms,
    );

    let mut child: Option<Child> = None;
    if options.spawn_child_only && !options.child_leaf {
        let child_frequency = (options.frequency * 3.0).min(20_000.0);
        let duration_ms = options.duration.as_millis().min(u128::from(u64::MAX)) as u64;
        let mut child_args = vec![
            "--duration-ms".to_owned(),
            duration_ms.to_string(),
            "--frequency".to_owned(),
            child_frequency.to_string(),
            "--amplitude".to_owned(),
            options.amplitude.to_string(),
        ];
        if let Some(reopen_after_ms) = options.reopen_after_ms {
            child_args.extend(["--reopen-after-ms".to_owned(), reopen_after_ms.to_string()]);
        }
        child_args.push("--child-leaf".to_owned());
        child = Some(
            Command::new(std::env::current_exe().unwrap_or_else(|error| {
                eprintln!("could not locate the helper executable: {error}");
                std::process::exit(1);
            }))
            .args(child_args)
            .spawn()
            .unwrap_or_else(|error| {
                eprintln!("could not start child tone process: {error}");
                std::process::exit(1);
            }),
        );
    }

    let mut workers = Vec::with_capacity(if options.spawn_child_only {
        0
    } else {
        options.sessions
    });
    if !options.spawn_child_only {
        for index in 0..options.sessions {
            let worker_options = options.clone();
            workers.push(
                std::thread::Builder::new()
                    .name(format!("qpwgraph-test-tone-{index}"))
                    .spawn(move || play(worker_options, index))
                    .unwrap_or_else(|error| {
                        eprintln!("could not start tone session {index}: {error}");
                        std::process::exit(1);
                    }),
            );
        }
    }
    for worker in workers {
        if let Err(error) = worker.join() {
            eprintln!("tone session panicked: {error:?}");
            std::process::exit(1);
        }
    }
    if let Some(mut child) = child {
        let _ = child.wait();
    }
}

#[cfg(not(target_os = "windows"))]
fn main() {
    eprintln!("windows-audio-test-tone requires Windows WASAPI");
    std::process::exit(2);
}

#[cfg(target_os = "windows")]
fn play(options: Options, session_index: usize) {
    use windows::Win32::System::Com::{self, COINIT_MULTITHREADED};

    let initialized = unsafe { Com::CoInitializeEx(None, COINIT_MULTITHREADED) };
    if initialized.is_err() {
        eprintln!("could not initialize COM: {initialized:?}");
        return;
    }
    let result = play_wasapi(options, session_index);
    unsafe { Com::CoUninitialize() };
    if let Err(error) = result {
        eprintln!("tone session failed: {error}");
    }
}

#[cfg(target_os = "windows")]
fn play_wasapi(options: Options, session_index: usize) -> windows::core::Result<()> {
    use windows::Win32::Media::Audio;
    use windows::Win32::System::Com::CLSCTX_ALL;

    const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
    let session_guid = windows::core::GUID::from_u128(
        0x6f6f_7077_6772_6170_685f_746f_6e65_0000_u128 | session_index as u128,
    );
    let overall_deadline = Instant::now() + options.duration;
    let mut reopened = false;
    let mut tone = Tone::new(options.frequency, options.amplitude);
    let mut block = vec![0.0f32; 480 * CHANNELS as usize];

    loop {
        let enumerator: Audio::IMMDeviceEnumerator = unsafe {
            windows::Win32::System::Com::CoCreateInstance(
                &Audio::MMDeviceEnumerator,
                None,
                CLSCTX_ALL,
            )?
        };
        let device = if let Some(render_id) = options.render_id.as_deref() {
            let wide: Vec<u16> = render_id.encode_utf16().chain(std::iter::once(0)).collect();
            unsafe { enumerator.GetDevice(windows::core::PCWSTR(wide.as_ptr()))? }
        } else {
            unsafe { enumerator.GetDefaultAudioEndpoint(Audio::eRender, Audio::eConsole)? }
        };
        let client: Audio::IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None)? };
        // Give each helper worker its own Core Audio session. This keeps
        // `--sessions N` useful for validating applications with multiple active
        // sessions instead of relying on Windows' process-default grouping.
        let bits = 32u16;
        let block_align = CHANNELS * bits / 8;
        let format = Audio::WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT,
            nChannels: CHANNELS,
            nSamplesPerSec: SAMPLE_RATE,
            nAvgBytesPerSec: SAMPLE_RATE * u32::from(block_align),
            nBlockAlign: block_align,
            wBitsPerSample: bits,
            cbSize: 0,
        };
        let flags = Audio::AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | Audio::AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        unsafe {
            client.Initialize(
                Audio::AUDCLNT_SHAREMODE_SHARED,
                flags,
                400_000,
                0,
                &format,
                Some(&session_guid as *const _),
            )?
        };
        let buffer_frames = unsafe { client.GetBufferSize()? } as usize;
        let render = unsafe { client.GetService::<Audio::IAudioRenderClient>()? };
        unsafe { client.Start()? };

        let segment_deadline = if !reopened {
            options.reopen_after_ms.map_or(overall_deadline, |millis| {
                let deadline = Instant::now() + Duration::from_millis(millis);
                deadline.min(overall_deadline)
            })
        } else {
            overall_deadline
        };
        while Instant::now() < segment_deadline {
            let padding = unsafe { client.GetCurrentPadding()? } as usize;
            let available = buffer_frames.saturating_sub(padding).min(480);
            if available == 0 {
                std::thread::sleep(Duration::from_millis(1));
                continue;
            }
            let samples = available * CHANNELS as usize;
            tone.fill(&mut block[..samples]);
            let data = unsafe { render.GetBuffer(available as u32)? };
            if data.is_null() {
                let _ = unsafe { render.ReleaseBuffer(available as u32, 0) };
                continue;
            }
            unsafe {
                std::slice::from_raw_parts_mut(data.cast::<f32>(), samples)
                    .copy_from_slice(&block[..samples]);
                render.ReleaseBuffer(available as u32, 0)?;
            }
        }

        unsafe { client.Stop()? };
        if reopened || options.reopen_after_ms.is_none() || Instant::now() >= overall_deadline {
            break;
        }
        reopened = true;
        std::thread::sleep(Duration::from_millis(25));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tone_is_deterministic_and_stereo() {
        let mut first = Tone::new(1_000.0, 0.5);
        let mut second = Tone::new(1_000.0, 0.5);
        let mut a = [0.0; 16];
        let mut b = [0.0; 16];
        first.fill(&mut a);
        second.fill(&mut b);
        assert_eq!(a, b);
        assert!(a.chunks_exact(2).all(|frame| frame[0] == frame[1]));
        assert!(a.iter().all(|sample| sample.abs() <= 0.5));
    }

    #[test]
    fn invalid_options_are_rejected() {
        assert!(parse_arguments(["--sessions", "0"]).is_err());
        assert!(parse_arguments(["--amplitude", "2"]).is_err());
        let options = parse_arguments(["--duration-ms", "25", "--frequency", "1000"]).unwrap();
        assert_eq!(options.duration, Duration::from_millis(25));
        assert_eq!(options.frequency, 1_000.0);
        let options = parse_arguments(["--render-id", "endpoint-id"]).unwrap();
        assert_eq!(options.render_id.as_deref(), Some("endpoint-id"));
        let options = parse_arguments(["--reopen-after-ms", "5000"]).unwrap();
        assert_eq!(options.reopen_after_ms, Some(5_000));
        assert!(parse_arguments(["--render-id", ""]).is_err());
        assert!(parse_arguments(["--reopen-after-ms", "60001"]).is_err());
    }
}
