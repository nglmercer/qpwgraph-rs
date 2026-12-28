use super::*;
use crate::router::endpoints::BufferSource;
use crate::router::engine::{
    BranchSpec, DestinationSpec, ProcessorId, RouteId, RouteSpec, RouterConfig, RouterCore, SinkId,
    SourceId,
};
use pw_graph_effects::{AudioSpec, EffectDescriptor, EffectError, EffectProcessor};
use qpw_audio::wav;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const WAV_HEADER_BYTES: u64 = wav::COMPACT_HEADER_BYTES as u64;

fn test_directory(label: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "qpwgraph-recorder-{label}-{}-{stamp}",
        std::process::id()
    ))
}

struct TestDoubler {
    descriptor: EffectDescriptor,
    prepared: bool,
}

impl TestDoubler {
    fn new() -> Self {
        Self {
            descriptor: EffectDescriptor {
                id: "test.recorder-doubler".into(),
                name: "Recorder test doubler".into(),
                vendor: "qpwgraph-rs".into(),
                version: "1".into(),
                parameters: Vec::new(),
            },
            prepared: false,
        }
    }
}

impl EffectProcessor for TestDoubler {
    fn descriptor(&self) -> &EffectDescriptor {
        &self.descriptor
    }

    fn prepare(&mut self, spec: AudioSpec) -> Result<(), EffectError> {
        spec.validate()?;
        self.prepared = true;
        Ok(())
    }

    fn process(&mut self, buffer: &mut [f32], _frames: u32) -> Result<(), EffectError> {
        assert!(self.prepared, "the router must prepare the recorder effect");
        for sample in buffer {
            *sample *= 2.0;
        }
        Ok(())
    }

    fn set_parameter(&mut self, id: &str, _value: f32) -> Result<(), EffectError> {
        Err(EffectError::UnsupportedParameter(id.into()))
    }

    fn reset(&mut self) {}
}

#[test]
fn wav_writer_round_trips_interleaved_float_samples() {
    let directory = test_directory("round-trip");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("take.wav");
    let format = AudioFormat::new(48_000, 2);
    let samples = [0.0, 1.0, -0.5, 0.25, 0.75, -1.0];

    let mut writer = WavWriter::create(&path, format).unwrap();
    writer.write_interleaved(&samples).unwrap();
    let header = writer.finalize().unwrap();

    assert_eq!(header.sample_rate, 48_000);
    assert_eq!(header.channels, 2);
    assert_eq!(header.frames, 3);
    assert_eq!(header.data_bytes, samples.len() as u64 * 4);
    assert_eq!(read_wav_header(&path).unwrap(), header);

    let mut file = File::open(&path).unwrap();
    file.seek(SeekFrom::Start(WAV_HEADER_BYTES)).unwrap();
    let mut bytes = vec![0_u8; samples.len() * 4];
    file.read_exact(&mut bytes).unwrap();
    let decoded: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|chunk| f32::from_le_bytes(chunk.try_into().unwrap()))
        .collect();
    assert_eq!(decoded, samples);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn unfinished_part_is_repaired_from_its_payload_length() {
    let directory = test_directory("repair");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("take.wav.part");
    let format = AudioFormat::new(48_000, 2);
    let samples = [0.1, 0.2, 0.3, 0.4];

    let mut writer = WavWriter::create(&path, format).unwrap();
    writer.write_interleaved(&samples).unwrap();
    drop(writer);

    assert_eq!(read_wav_header(&path).unwrap().frames, 0);
    let repaired = repair_wav_header(&path).unwrap();
    assert_eq!(repaired.frames, 2);
    assert_eq!(scan_pending_recordings(&directory).unwrap().len(), 1);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn recovery_keeps_legacy_float_payloads_and_refuses_other_encodings() {
    let directory = test_directory("legacy");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("take.wav.part");
    // Original 48 kHz stereo placeholder, one frame and a partial write.
    let mut bytes = b"RIFF\x24\0\0\0WAVEfmt \x10\0\0\0\x03\0\x02\0\
                      \x80\xbb\0\0\0\xdc\x05\0\x08\0\x20\0data\0\0\0\0"
        .to_vec();
    bytes.extend_from_slice(&1.25f32.to_le_bytes());
    bytes.extend_from_slice(&(-0.75f32).to_le_bytes());
    bytes.extend_from_slice(&[0xff; 3]);
    fs::write(&path, &bytes).unwrap();
    assert_eq!(read_wav_header(&path).unwrap().frames, 0);
    let header = repair_wav_header(&path).unwrap();
    assert_eq!((header.frames, header.file_bytes), (1, 52));
    assert_eq!(fs::metadata(&path).unwrap().len(), 52);
    let mut reader = wav::Reader::new(File::open(&path).unwrap()).unwrap();
    let mut frame = [0.0; 2];
    assert_eq!(reader.read_frames(&mut frame).unwrap(), 1);
    assert_eq!(frame, [1.25, -0.75]);
    drop(reader);

    bytes[20] = 1; // Signed PCM32 is not a recoverable float recording.
    fs::write(&path, &bytes).unwrap();
    assert!(matches!(
        repair_wav_header(&path),
        Err(RecorderError::InvalidWav(_))
    ));
    assert_eq!(fs::read(&path).unwrap(), bytes);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn recorder_writer_finishes_after_the_queue_drains() {
    let directory = test_directory("writer");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("take.wav.part");
    let format = AudioFormat::new(48_000, 2);
    let (mut sink, mut writer) = RecorderWriter::start(format, &path, 128).unwrap();
    let samples = vec![0.25_f32; format.samples(64)];
    assert_eq!(sink.write(&samples).frames, 64);
    let result = writer.finish().unwrap();

    assert_eq!(result.frames_written, 64);
    assert_eq!(read_wav_header(&path).unwrap().frames, 64);
    assert_eq!(writer.status().writer_state, RecorderWriterState::Finished);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn polling_finished_writer_twice_is_not_an_error() {
    let directory = test_directory("poll-finished");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("take.wav.part");
    let format = AudioFormat::new(48_000, 2);
    let (_sink, mut writer) = RecorderWriter::start(format, &path, 128).unwrap();
    writer.request_stop().unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    while writer.poll().unwrap().is_none() {
        assert!(Instant::now() < deadline, "writer failed to finish");
        std::thread::yield_now();
    }

    assert_eq!(writer.poll().unwrap(), None);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn writer_failures_are_reported_without_replacing_the_existing_file() {
    let directory = test_directory("writer-error");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("already-exists.wav.part");
    fs::write(&path, b"keep this file").unwrap();
    let format = AudioFormat::new(48_000, 2);
    let (mut sink, mut writer) = RecorderWriter::start(format, &path, 128).unwrap();

    let error = writer.finish().unwrap_err();
    assert!(matches!(
        &error,
        RecorderError::Io(error) if error.kind() == io::ErrorKind::AlreadyExists
    ));
    assert_eq!(writer.status().writer_state, RecorderWriterState::Error);
    assert_eq!(sink.write(&[1.0, 1.0]).health, StreamHealth::Starved);
    assert_eq!(sink.dropped_frames(), 1);
    assert_eq!(fs::read(&path).unwrap(), b"keep this file");
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn router_mix_reaches_one_recorder_destination() {
    let directory = test_directory("router-mix");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("take.wav.part");
    let format = AudioFormat::new(48_000, 1);
    let (sink, mut writer) = RecorderWriter::start(format, &path, 128).unwrap();
    let mut core = RouterCore::new(RouterConfig {
        block_frames: 4,
        clock_rate: 48_000,
    });
    core.add_source(
        SourceId(1),
        Box::new(BufferSource::new(format, vec![0.25; 4])),
    )
    .unwrap();
    core.add_source(
        SourceId(2),
        Box::new(BufferSource::new(format, vec![0.5; 4])),
    )
    .unwrap();
    core.add_sink(SinkId(1), Box::new(sink)).unwrap();
    core.set_routes(&[
        RouteSpec::direct(RouteId(1), SourceId(1), SinkId(1)),
        RouteSpec::direct(RouteId(2), SourceId(2), SinkId(1)),
    ])
    .unwrap();
    core.process();
    let result = writer.finish().unwrap();

    assert_eq!(result.frames_written, 4);
    let mut file = File::open(&path).unwrap();
    file.seek(SeekFrom::Start(WAV_HEADER_BYTES)).unwrap();
    let mut bytes = vec![0_u8; 4 * std::mem::size_of::<f32>()];
    file.read_exact(&mut bytes).unwrap();
    let decoded: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|chunk| f32::from_le_bytes(chunk.try_into().unwrap()))
        .collect();
    assert_eq!(decoded, vec![0.75; 4]);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn effect_output_reaches_recorder_after_processing() {
    let directory = test_directory("effect-router");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("take.wav.part");
    let format = AudioFormat::new(48_000, 1);
    let (sink, mut writer) = RecorderWriter::start(format, &path, 128).unwrap();
    let mut core = RouterCore::new(RouterConfig {
        block_frames: 4,
        clock_rate: 48_000,
    });

    core.add_source(
        SourceId(1),
        Box::new(BufferSource::new(format, vec![0.25; 4])),
    )
    .unwrap();
    core.add_processor(
        ProcessorId(2),
        Box::new(TestDoubler::new()),
        AudioSpec {
            sample_rate: format.sample_rate,
            channels: format.channels,
            max_frames: 4,
        },
    )
    .unwrap();
    core.add_sink(SinkId(1), Box::new(sink)).unwrap();
    core.set_routes(&[RouteSpec {
        id: RouteId(1),
        source: SourceId(1),
        gain: 1.0,
        branches: vec![BranchSpec {
            processors: vec![ProcessorId(2)],
            gain: 1.0,
            destinations: vec![DestinationSpec::new(SinkId(1))],
        }],
    }])
    .unwrap();

    core.process();
    let result = writer.finish().unwrap();

    assert_eq!(result.frames_written, 4);
    let mut file = File::open(&path).unwrap();
    file.seek(SeekFrom::Start(WAV_HEADER_BYTES)).unwrap();
    let mut bytes = vec![0_u8; 4 * std::mem::size_of::<f32>()];
    file.read_exact(&mut bytes).unwrap();
    let decoded: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|chunk| f32::from_le_bytes(chunk.try_into().unwrap()))
        .collect();

    assert_eq!(decoded, vec![0.5; 4]);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn dropping_an_unstarted_pending_writer_removes_its_empty_placeholder() {
    let directory = test_directory("paused-drop");
    let (sink, writer) =
        RecorderWriter::start_pending_paused(&directory, AudioFormat::new(48_000, 2), 128).unwrap();
    let path = writer.temporary_path().to_owned();
    drop(sink);
    drop(writer);

    assert!(!path.exists());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn recorder_queue_overflow_is_bounded_and_counted() {
    let format = AudioFormat::new(48_000, 2);
    let directory = test_directory("overrun");
    let (mut sink, mut writer) = RecorderWriter::start_pending(&directory, format, 2).unwrap();
    assert_eq!(sink.format(), format);
    assert_eq!(sink.backlog().unwrap().capacity, 2);
    let samples = vec![0.0_f32; format.samples(128)];
    let result = sink.write(&samples);

    assert_eq!(result.frames, 2);
    assert_eq!(result.health, StreamHealth::Starved);
    assert_eq!(sink.dropped_frames(), 126);
    assert!(sink.queue_depth() <= 2);
    let take = writer.finish().unwrap();
    assert_eq!((take.frames_written, take.dropped_frames), (2, 126));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn save_replaces_existing_destination_and_sanitizes_filename() {
    let directory = test_directory("save");
    fs::create_dir_all(&directory).unwrap();
    let source = directory.join("source.wav.part");
    let destination = directory.join("Recording.wav");
    fs::write(&source, b"recording").unwrap();
    fs::write(&destination, b"existing").unwrap();

    copy_recording(&source, &destination).unwrap();
    assert!(!source.exists());
    assert_eq!(fs::read(&destination).unwrap(), b"recording");
    assert_eq!(
        render_recording_filename("Bad:Name {date} {time}", UNIX_EPOCH),
        "Bad-Name 1970-01-01 00-00-00"
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn paused_take_ignores_idle_audio_and_cannot_restart_after_stop() {
    let directory = test_directory("pause");
    let format = AudioFormat::new(48_000, 2);
    let (mut sink, mut writer) =
        RecorderWriter::start_pending_paused(&directory, format, 8).unwrap();
    assert_eq!(sink.write(&[1.0, 1.0]).frames, 1);
    writer.resume().unwrap();
    assert_eq!(sink.write(&[0.25, -0.5, 0.75]).frames, 1);
    writer.request_stop().unwrap();
    assert!(matches!(
        writer.resume(),
        Err(RecorderError::AlreadyStopped)
    ));
    assert_eq!(sink.write(&[1.0, 1.0]).frames, 1);
    let take = writer.finish().unwrap();
    assert_eq!(take.frames_written, 1);
    assert_eq!(take.dropped_frames, 0);
    assert_eq!(writer.status().writer_state, RecorderWriterState::Finished);
    let bytes = fs::read(take.temporary_path).unwrap();
    assert_eq!(
        &bytes[WAV_HEADER_BYTES as usize..],
        &[0.25_f32.to_le_bytes(), (-0.5_f32).to_le_bytes()].concat()
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn copying_a_pending_take_never_clobbers_an_existing_destination() {
    let directory = test_directory("copy");
    fs::create_dir_all(&directory).unwrap();
    let source = directory.join("take.wav.part");
    let destination = directory.join("nested").join("take.wav");
    fs::write(&source, b"take").unwrap();
    copy_recording_preserving_source(&source, &destination).unwrap();
    fs::write(&source, b"new take").unwrap();
    assert!(copy_recording_preserving_source(&source, &destination).is_err());
    assert_eq!(fs::read(&source).unwrap(), b"new take");
    assert_eq!(fs::read(&destination).unwrap(), b"take");
    fs::remove_dir_all(directory).unwrap();
}
