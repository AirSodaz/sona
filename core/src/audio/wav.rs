//! Buffered PCM16 WAV output shared by batch transcription providers.
use std::fs::File;
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

const SAMPLES_PER_CHUNK: usize = 8192;
const QUEUED_CHUNKS: usize = 8;

pub struct PcmWavWriter<W: Write + Seek> {
    output: W,
    sample_rate: u32,
    data_bytes: u32,
}

impl<W: Write + Seek> PcmWavWriter<W> {
    pub fn new(mut output: W, sample_rate: u32) -> io::Result<Self> {
        if sample_rate == 0 || sample_rate > u32::MAX / 2 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid WAV sample rate",
            ));
        }
        output.write_all(&[0; 44])?;
        Ok(Self {
            output,
            sample_rate,
            data_bytes: 0,
        })
    }

    pub fn write_samples(&mut self, samples: &[f32]) -> io::Result<()> {
        let mut bytes = [0u8; SAMPLES_PER_CHUNK * 2];
        for chunk in samples.chunks(SAMPLES_PER_CHUNK) {
            let additional = (chunk.len() * 2) as u32;
            self.data_bytes = self
                .data_bytes
                .checked_add(additional)
                .filter(|size| *size <= u32::MAX - 36)
                .ok_or_else(|| io::Error::other("Audio exceeds WAV size limit"))?;
            for (sample, output) in chunk.iter().zip(bytes.as_chunks_mut::<2>().0) {
                let pcm = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                output.copy_from_slice(&pcm.to_le_bytes());
            }
            self.output.write_all(&bytes[..chunk.len() * 2])?;
        }
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<()> {
        self.output.seek(SeekFrom::Start(0))?;
        self.output.write_all(b"RIFF")?;
        self.output
            .write_all(&(36 + self.data_bytes).to_le_bytes())?;
        self.output.write_all(b"WAVEfmt ")?;
        self.output.write_all(&16u32.to_le_bytes())?;
        self.output.write_all(&1u16.to_le_bytes())?;
        self.output.write_all(&1u16.to_le_bytes())?;
        self.output.write_all(&self.sample_rate.to_le_bytes())?;
        self.output
            .write_all(&(self.sample_rate * 2).to_le_bytes())?;
        self.output.write_all(&2u16.to_le_bytes())?;
        self.output.write_all(&16u16.to_le_bytes())?;
        self.output.write_all(b"data")?;
        self.output.write_all(&self.data_bytes.to_le_bytes())?;
        self.output.flush()
    }
}

pub fn create_pcm_wav(path: &Path, sample_rate: u32) -> io::Result<PcmWavWriter<BufWriter<File>>> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    PcmWavWriter::new(
        BufWriter::with_capacity(256 * 1024, File::create(path)?),
        sample_rate,
    )
}

/// Owns a single writer thread. Dropping a task cancels and joins it before deleting output.
pub struct BackgroundWavWriter {
    sender: Option<tokio::sync::mpsc::Sender<Vec<f32>>>,
    worker: Option<JoinHandle<io::Result<()>>>,
    cancelled: Arc<AtomicBool>,
    path: PathBuf,
}

impl BackgroundWavWriter {
    pub fn from_samples(
        path: PathBuf,
        sample_rate: u32,
        samples: Arc<Vec<f32>>,
    ) -> io::Result<Self> {
        Self::spawn(path, move |path, cancelled| {
            let mut writer = create_pcm_wav(path, sample_rate)?;
            for chunk in samples.chunks(SAMPLES_PER_CHUNK) {
                if cancelled.load(Ordering::Relaxed) {
                    return Err(io::Error::new(
                        io::ErrorKind::Interrupted,
                        "Audio save cancelled",
                    ));
                }
                writer.write_samples(chunk)?;
            }
            writer.finish()
        })
    }

    pub fn streaming(path: PathBuf, sample_rate: u32) -> io::Result<Self> {
        let (sender, mut receiver) = tokio::sync::mpsc::channel::<Vec<f32>>(QUEUED_CHUNKS);
        let mut task = Self::spawn(path, move |path, cancelled| {
            let mut writer = create_pcm_wav(path, sample_rate)?;
            while let Some(chunk) = receiver.blocking_recv() {
                if cancelled.load(Ordering::Relaxed) {
                    return Err(io::Error::new(
                        io::ErrorKind::Interrupted,
                        "Audio save cancelled",
                    ));
                }
                writer.write_samples(&chunk)?;
            }
            writer.finish()
        })?;
        task.sender = Some(sender);
        Ok(task)
    }

    pub fn spawn(
        path: PathBuf,
        write: impl FnOnce(&Path, &AtomicBool) -> io::Result<()> + Send + 'static,
    ) -> io::Result<Self> {
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = cancelled.clone();
        let worker_path = path.clone();
        let worker = thread::Builder::new()
            .name("retained-audio".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    write(&worker_path, &worker_cancelled)
                }))
                .unwrap_or_else(|_| Err(io::Error::other("Audio writer panicked")));
                if result.is_err() {
                    let _ = std::fs::remove_file(&worker_path);
                }
                result
            })?;
        Ok(Self {
            sender: None,
            worker: Some(worker),
            cancelled,
            path,
        })
    }

    pub async fn push(&self, samples: &[f32]) {
        if let Some(sender) = &self.sender {
            for chunk in samples.chunks(SAMPLES_PER_CHUNK) {
                if sender.send(chunk.to_vec()).await.is_err() {
                    break;
                }
            }
        }
    }

    pub fn is_finished(&self) -> bool {
        self.worker.as_ref().is_none_or(JoinHandle::is_finished)
    }

    pub fn finish(mut self) -> io::Result<()> {
        self.sender.take();
        self.worker
            .take()
            .expect("writer is joined once")
            .join()
            .map_err(|_| io::Error::other("Audio writer panicked"))?
    }

    pub async fn finish_async(mut self) -> io::Result<()> {
        self.sender.take();
        while !self
            .worker
            .as_ref()
            .expect("writer is joined once")
            .is_finished()
        {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        self.finish()
    }
}

impl Drop for BackgroundWavWriter {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            self.cancelled.store(true, Ordering::Relaxed);
            self.sender.take();
            let _ = worker.join();
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn streaming_preserves_order_silence_and_sample_rate() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("audio.wav");
        let task = BackgroundWavWriter::streaming(path.clone(), 24000).unwrap();
        task.push(&vec![0.0; 24000]).await;
        task.push(&vec![0.5; 24000]).await;
        task.finish_async().await.unwrap();
        let decoded = crate::audio::decode_audio_file(&path, 24000).unwrap();
        assert_eq!(decoded.len(), 48000);
        assert!(decoded[..24000].iter().all(|sample| *sample == 0.0));
        assert!((decoded[24000] - 0.5).abs() < 0.001);
        assert_eq!(std::fs::metadata(path).unwrap().len(), 44 + 48000 * 2);
    }

    #[test]
    fn background_write_does_not_delay_caller_and_drop_joins() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("audio.wav");
        let (started, ready) = std::sync::mpsc::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let task = BackgroundWavWriter::spawn(path.clone(), move |path, _| {
            let mut writer = create_pcm_wav(path, 16000)?;
            started.send(()).unwrap();
            wait.recv().unwrap();
            writer.write_samples(&[0.5])?;
            writer.finish()
        })
        .unwrap();
        ready.recv().unwrap();
        release.send(()).unwrap();
        drop(task);
        assert!(!path.exists());
    }

    #[test]
    fn finalize_errors_are_reported() {
        struct FailingSeek(std::io::Cursor<Vec<u8>>);
        impl Write for FailingSeek {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.0.write(bytes)
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        impl Seek for FailingSeek {
            fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
                Err(io::Error::other("seek failed"))
            }
        }
        let writer =
            PcmWavWriter::new(FailingSeek(std::io::Cursor::new(Vec::new())), 16000).unwrap();
        assert!(writer.finish().is_err());
    }
}

#[cfg(test)]
mod failure_and_backpressure_tests {
    use super::*;
    use std::io::Cursor;
    use std::time::Duration;

    struct FaultyOutput {
        bytes: Cursor<Vec<u8>>,
        remaining: usize,
        fail_flush: bool,
    }

    impl Write for FaultyOutput {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.remaining == 0 {
                return Err(io::Error::new(io::ErrorKind::StorageFull, "disk full"));
            }
            let count = bytes.len().min(self.remaining);
            self.remaining -= count;
            self.bytes.write(&bytes[..count])
        }
        fn flush(&mut self) -> io::Result<()> {
            if self.fail_flush {
                Err(io::Error::other("flush failed"))
            } else {
                Ok(())
            }
        }
    }

    impl Seek for FaultyOutput {
        fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
            self.bytes.seek(position)
        }
    }

    #[test]
    fn disk_full_and_final_flush_errors_propagate() {
        let output = FaultyOutput {
            bytes: Cursor::new(Vec::new()),
            remaining: 45,
            fail_flush: false,
        };
        let mut writer = PcmWavWriter::new(output, 16000).unwrap();
        assert_eq!(
            writer.write_samples(&[0.5]).unwrap_err().kind(),
            io::ErrorKind::StorageFull
        );
        let output = FaultyOutput {
            bytes: Cursor::new(Vec::new()),
            remaining: usize::MAX,
            fail_flush: true,
        };
        let mut writer = PcmWavWriter::new(output, 16000).unwrap();
        writer.write_samples(&[0.5]).unwrap();
        assert!(
            writer
                .finish()
                .unwrap_err()
                .to_string()
                .contains("flush failed")
        );
    }

    #[tokio::test]
    async fn slow_writer_bounds_queue_and_applies_backpressure() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("slow.wav");
        let (sender, mut receiver) = tokio::sync::mpsc::channel::<Vec<f32>>(QUEUED_CHUNKS);
        let (release, wait) = std::sync::mpsc::channel();
        let mut task = BackgroundWavWriter::spawn(path.clone(), move |path, _| {
            let mut writer = create_pcm_wav(path, 16000)?;
            wait.recv().unwrap();
            while let Some(chunk) = receiver.blocking_recv() {
                assert!(chunk.len() <= SAMPLES_PER_CHUNK);
                writer.write_samples(&chunk)?;
            }
            writer.finish()
        })
        .unwrap();
        task.sender = Some(sender);
        task.push(&vec![0.0; SAMPLES_PER_CHUNK * QUEUED_CHUNKS])
            .await;
        assert_eq!(task.sender.as_ref().unwrap().capacity(), 0);
        assert!(
            tokio::time::timeout(Duration::from_millis(20), task.push(&[0.5]))
                .await
                .is_err()
        );
        // Recognition work can run while the writer is still blocked on storage.
        assert!(!task.worker.as_ref().unwrap().is_finished());
        release.send(()).unwrap();
        task.push(&[0.5]).await;
        task.finish_async().await.unwrap();
        assert_eq!(
            std::fs::metadata(path).unwrap().len(),
            44 + (SAMPLES_PER_CHUNK * QUEUED_CHUNKS + 1) as u64 * 2
        );
    }

    #[tokio::test]
    async fn cancellation_during_finalization_joins_before_removing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cancel.wav");
        let stopped = Arc::new(AtomicBool::new(false));
        let worker_stopped = stopped.clone();
        let (started, ready) = std::sync::mpsc::channel();
        let task = BackgroundWavWriter::spawn(path.clone(), move |path, cancelled| {
            let writer = create_pcm_wav(path, 16000)?;
            started.send(()).unwrap();
            while !cancelled.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(1));
            }
            drop(writer);
            worker_stopped.store(true, Ordering::Release);
            Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"))
        })
        .unwrap();
        ready.recv().unwrap();
        let handle = tokio::spawn(task.finish_async());
        tokio::task::yield_now().await;
        handle.abort();
        let _ = handle.await;
        assert!(stopped.load(Ordering::Acquire));
        assert!(!path.exists());
    }

    #[test]
    fn panicking_worker_removes_incomplete_output() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("panic.wav");
        let task = BackgroundWavWriter::spawn(path.clone(), |path, _| {
            std::fs::write(path, b"incomplete")?;
            panic!("injected writer panic");
        })
        .unwrap();
        assert!(task.finish().is_err());
        assert!(!path.exists());
    }
}
