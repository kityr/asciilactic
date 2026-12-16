use crate::field::{Dims, DisplayField};
use anyhow::{bail, Context, Result};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 4] = b"GLXY";
const VERSION: u16 = 1;
const DEFAULT_CHUNK_FRAMES: u32 = 24;
const MAX_DIMENSION: usize = 1024;
const MAX_CELLS: usize = 1_000_000;
const MAX_TITLE_BYTES: usize = 4_096;
const MAX_COMPRESSED_CHUNK: usize = 256 * 1024 * 1024;
const MAX_FRAMES: u32 = 10_000_000;
const ZSTD_LEVEL: i32 = 3;
const FRAME_COUNT_OFFSET: u64 = 18;

#[derive(Clone, Debug)]
pub struct ClipMeta {
    pub title: String,
    pub width: usize,
    pub height: usize,
    pub fps: u32,
    pub frame_count: u32,
    pub chunk_frames: u32,
}

impl ClipMeta {
    pub fn cells(&self) -> usize {
        self.width * self.height
    }

    pub fn duration_seconds(&self) -> f32 {
        self.frame_count as f32 / self.fps.max(1) as f32
    }
}

fn validate_geometry(width: usize, height: usize) -> Result<()> {
    if width == 0
        || height == 0
        || width > MAX_DIMENSION
        || height > MAX_DIMENSION
        || width.saturating_mul(height) > MAX_CELLS
    {
        bail!(
            "invalid field geometry {width}x{height} (each side must be 1..={MAX_DIMENSION}, at most {MAX_CELLS} cells)"
        );
    }
    Ok(())
}

fn frame_bytes(meta: &ClipMeta) -> Result<usize> {
    meta.cells()
        .checked_mul(3)
        .context("field frame size overflow")
}

fn write_u16(w: &mut impl Write, value: u16) -> std::io::Result<()> {
    w.write_all(&value.to_le_bytes())
}

fn write_u32(w: &mut impl Write, value: u32) -> std::io::Result<()> {
    w.write_all(&value.to_le_bytes())
}

fn read_u16(r: &mut impl Read) -> std::io::Result<u16> {
    let mut b = [0u8; 2];
    r.read_exact(&mut b)?;
    Ok(u16::from_le_bytes(b))
}

fn read_u32(r: &mut impl Read) -> std::io::Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_count(r: &mut impl Read, what: &str) -> Result<u32> {
    read_u32(r).with_context(|| format!("truncated clip while reading {what}"))
}

fn validate_header_fields(
    width: u32,
    height: u32,
    fps: u32,
    frame_count: u32,
    chunk_frames: u32,
) -> Result<ClipMeta> {
    let width = width as usize;
    let height = height as usize;
    validate_geometry(width, height)?;
    if !(1..=120).contains(&fps) {
        bail!("clip has invalid fps {fps}");
    }
    if frame_count == 0 || frame_count > MAX_FRAMES {
        bail!("clip has invalid frame count {frame_count}");
    }
    if chunk_frames == 0 || chunk_frames > 600 {
        bail!("clip has invalid chunk size {chunk_frames}");
    }
    Ok(ClipMeta {
        title: String::new(),
        width,
        height,
        fps,
        frame_count,
        chunk_frames,
    })
}

pub struct ClipWriter {
    writer: BufWriter<File>,
    path: PathBuf,
    dims: Dims,
    max_frames: u32,
    chunk_frames: u32,
    frames_written: u32,
    chunks_written: u32,
    chunk_frame_count: u32,
    chunk_raw: Vec<u8>,
}

impl ClipWriter {
    pub fn create(path: &Path, dims: Dims, fps: u32, max_frames: u32, title: &str) -> Result<Self> {
        let chunk_frames = DEFAULT_CHUNK_FRAMES.min(max_frames).max(1);
        let base = validate_header_fields(
            dims.width as u32,
            dims.height as u32,
            fps,
            max_frames,
            chunk_frames,
        )?;
        let title_bytes = title.as_bytes();
        if title_bytes.len() > MAX_TITLE_BYTES || title_bytes.len() > u16::MAX as usize {
            bail!("clip title is too long (limit {MAX_TITLE_BYTES} bytes)");
        }

        let file = File::create(path)
            .with_context(|| format!("failed to create clip '{}'", path.display()))?;
        let mut writer = BufWriter::new(file);

        writer.write_all(MAGIC)?;
        write_u16(&mut writer, VERSION)?;
        write_u32(&mut writer, base.width as u32)?;
        write_u32(&mut writer, base.height as u32)?;
        write_u32(&mut writer, fps)?;
        write_u32(&mut writer, max_frames)?;
        write_u32(&mut writer, base.chunk_frames)?;
        write_u16(&mut writer, title_bytes.len() as u16)?;
        writer.write_all(title_bytes)?;
        writer.flush()?;

        let chunk_raw =
            Vec::with_capacity(dims.width * dims.height * 3 * base.chunk_frames as usize);

        Ok(Self {
            writer,
            path: path.to_path_buf(),
            dims,
            max_frames,
            chunk_frames: base.chunk_frames,
            frames_written: 0,
            chunks_written: 0,
            chunk_frame_count: 0,
            chunk_raw,
        })
    }

    pub fn write_frame(&mut self, field: &DisplayField) -> Result<()> {
        if self.frames_written >= self.max_frames {
            bail!(
                "clip '{}' already has all {} frames",
                self.path.display(),
                self.max_frames
            );
        }
        if field.width != self.dims.width || field.height != self.dims.height || !field.is_valid() {
            bail!(
                "frame geometry {}x{} does not match clip geometry {}x{}",
                field.width,
                field.height,
                self.dims.width,
                self.dims.height
            );
        }

        for d in &field.density {
            self.chunk_raw.extend_from_slice(&d.to_le_bytes());
        }
        self.chunk_raw.extend_from_slice(&field.tint);

        self.frames_written += 1;
        self.chunk_frame_count += 1;
        if self.chunk_frame_count >= self.chunk_frames {
            self.flush_chunk()?;
        }
        Ok(())
    }

    fn flush_chunk(&mut self) -> Result<()> {
        if self.chunk_frame_count == 0 {
            return Ok(());
        }
        let compressed = zstd::stream::encode_all(&self.chunk_raw[..], ZSTD_LEVEL)
            .context("failed to compress clip chunk")?;
        let raw_len = u32::try_from(self.chunk_raw.len()).context("clip chunk is too large")?;
        let comp_len =
            u32::try_from(compressed.len()).context("compressed clip chunk is too large")?;

        write_u32(&mut self.writer, self.chunk_frame_count)?;
        write_u32(&mut self.writer, raw_len)?;
        write_u32(&mut self.writer, comp_len)?;
        self.writer.write_all(&compressed)?;

        self.chunk_raw.clear();
        self.chunk_frame_count = 0;
        self.chunks_written += 1;
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        self.flush_chunk()?;
        if self.frames_written == 0 {
            bail!("clip '{}' has no frames", self.path.display());
        }
        if self.frames_written > self.max_frames {
            bail!(
                "wrote {} frames to '{}' but promised at most {}",
                self.frames_written,
                self.path.display(),
                self.max_frames
            );
        }
        let expected_chunks = self.frames_written.div_ceil(self.chunk_frames);
        if self.chunks_written != expected_chunks {
            bail!(
                "wrote {} chunks to '{}' but expected {}",
                self.chunks_written,
                self.path.display(),
                expected_chunks
            );
        }
        self.writer.flush().context("failed to flush clip")?;
        self.writer
            .seek(SeekFrom::Start(FRAME_COUNT_OFFSET))
            .context("failed to seek to clip frame count")?;
        write_u32(&mut self.writer, self.frames_written)?;
        self.writer
            .flush()
            .context("failed to finalize clip header")?;
        Ok(())
    }
}

pub struct ClipReader {
    reader: BufReader<File>,
    path: PathBuf,
    meta: ClipMeta,
    queue: VecDeque<DisplayField>,
    frames_read: u32,
    chunks_read: u32,
    expected_chunks: u32,
}

impl ClipReader {
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path)
            .with_context(|| format!("failed to open clip '{}'", path.display()))?;
        let mut reader = BufReader::new(file);

        let mut magic = [0u8; 4];
        reader
            .read_exact(&mut magic)
            .with_context(|| format!("'{}' is not a galaxy clip", path.display()))?;
        if &magic != MAGIC {
            bail!("'{}' is not a galaxy clip (bad magic)", path.display());
        }
        let version = read_u16(&mut reader).context("truncated clip header")?;
        if version != VERSION {
            bail!(
                "clip '{}' uses unsupported format version {version} (this build supports {VERSION})",
                path.display()
            );
        }

        let width = read_count(&mut reader, "width")?;
        let height = read_count(&mut reader, "height")?;
        let fps = read_count(&mut reader, "fps")?;
        let frame_count = read_count(&mut reader, "frame count")?;
        let chunk_frames = read_count(&mut reader, "chunk size")?;
        let mut meta = validate_header_fields(width, height, fps, frame_count, chunk_frames)
            .with_context(|| format!("invalid clip header in '{}'", path.display()))?;

        let title_len = read_u16(&mut reader)
            .context("truncated clip header while reading title length")?
            as usize;
        if title_len > MAX_TITLE_BYTES {
            bail!("clip title is too long ({title_len} bytes)");
        }
        let mut title = vec![0u8; title_len];
        reader
            .read_exact(&mut title)
            .context("truncated clip header while reading title")?;
        meta.title = String::from_utf8(title).context("clip title is not valid UTF-8")?;

        let expected_chunks = meta.frame_count.div_ceil(meta.chunk_frames);
        Ok(Self {
            reader,
            path: path.to_path_buf(),
            meta,
            queue: VecDeque::new(),
            frames_read: 0,
            chunks_read: 0,
            expected_chunks,
        })
    }

    pub fn meta(&self) -> &ClipMeta {
        &self.meta
    }

    pub fn next_frame(&mut self) -> Result<Option<DisplayField>> {
        if self.frames_read >= self.meta.frame_count {
            return Ok(None);
        }
        if self.queue.is_empty() {
            self.load_chunk()?;
        }
        let frame = self.queue.pop_front().with_context(|| {
            format!(
                "clip '{}' ended before its declared frame count",
                self.path.display()
            )
        })?;
        self.frames_read += 1;
        Ok(Some(frame))
    }

    fn load_chunk(&mut self) -> Result<()> {
        if self.chunks_read >= self.expected_chunks {
            bail!(
                "clip '{}' ended after {} chunks but more frames were expected",
                self.path.display(),
                self.chunks_read
            );
        }

        let frames_this_chunk = read_count(&mut self.reader, "chunk frame count")
            .with_context(|| format!("clip '{}' is truncated", self.path.display()))?;
        let raw_len = read_count(&mut self.reader, "chunk raw length")? as usize;
        let comp_len = read_count(&mut self.reader, "chunk compressed length")? as usize;

        let remaining = self.meta.frame_count - self.frames_read;
        if frames_this_chunk == 0
            || frames_this_chunk > self.meta.chunk_frames
            || frames_this_chunk > remaining
        {
            bail!(
                "clip '{}' has invalid chunk frame count {frames_this_chunk}",
                self.path.display()
            );
        }
        let per_frame = frame_bytes(&self.meta)?;
        let expected_raw = per_frame
            .checked_mul(frames_this_chunk as usize)
            .context("clip chunk size overflow")?;
        if raw_len != expected_raw {
            bail!(
                "clip '{}' chunk is inconsistent: raw length {raw_len}, expected {expected_raw}",
                self.path.display()
            );
        }
        if comp_len == 0 || comp_len > MAX_COMPRESSED_CHUNK {
            bail!(
                "clip '{}' has invalid compressed chunk length {comp_len}",
                self.path.display()
            );
        }

        let mut compressed = vec![0u8; comp_len];
        self.reader.read_exact(&mut compressed).with_context(|| {
            format!("clip '{}' is truncated inside a chunk", self.path.display())
        })?;
        let decoder = zstd::stream::read::Decoder::new(&compressed[..])
            .with_context(|| format!("failed to start decompressing '{}'", self.path.display()))?;
        let mut raw = Vec::with_capacity(raw_len);
        decoder
            .take(raw_len as u64 + 1)
            .read_to_end(&mut raw)
            .with_context(|| {
                format!("failed to decompress chunk from '{}'", self.path.display())
            })?;
        if raw.len() != raw_len {
            bail!(
                "clip '{}' chunk decompressed to {} bytes, expected {raw_len}",
                self.path.display(),
                raw.len()
            );
        }

        let cells = self.meta.cells();
        let frame_len = per_frame;
        for frame_index in 0..frames_this_chunk as usize {
            let start = frame_index * frame_len;
            let data = &raw[start..start + frame_len];
            let mut density = Vec::with_capacity(cells);
            for i in 0..cells {
                let off = i * 2;
                density.push(u16::from_le_bytes([data[off], data[off + 1]]));
            }
            let tint = data[cells * 2..cells * 3].to_vec();
            self.queue.push_back(DisplayField {
                width: self.meta.width,
                height: self.meta.height,
                density,
                tint,
            });
        }

        self.chunks_read += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_field(width: usize, height: usize, seed: u16) -> DisplayField {
        let cells = width * height;
        let density = (0..cells)
            .map(|i| (i as u16).wrapping_mul(seed).wrapping_add(seed))
            .collect();
        let tint = (0..cells)
            .map(|i| (i as u8).wrapping_mul(3).wrapping_add(seed as u8))
            .collect();
        DisplayField {
            width,
            height,
            density,
            tint,
        }
    }

    #[test]
    fn clip_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.glx");
        let dims = Dims {
            width: 32,
            height: 24,
        };
        let frames: Vec<DisplayField> = (0..5).map(|i| test_field(32, 24, i + 1)).collect();

        let mut writer =
            ClipWriter::create(&path, dims, 30, frames.len() as u32, "unit test").unwrap();
        for frame in &frames {
            writer.write_frame(frame).unwrap();
        }
        writer.finish().unwrap();

        let mut reader = ClipReader::open(&path).unwrap();
        assert_eq!(reader.meta().title, "unit test");
        assert_eq!(reader.meta().width, 32);
        assert_eq!(reader.meta().height, 24);
        assert_eq!(reader.meta().fps, 30);
        assert_eq!(reader.meta().frame_count, 5);
        assert_eq!(reader.meta().chunk_frames, 5);
        for expected in &frames {
            let got = reader.next_frame().unwrap().unwrap();
            assert_eq!(got.width, expected.width);
            assert_eq!(got.height, expected.height);
            assert_eq!(got.density, expected.density);
            assert_eq!(got.tint, expected.tint);
        }
        assert!(reader.next_frame().unwrap().is_none());
    }

    #[test]
    fn clip_can_finish_with_fewer_frames_than_requested() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("short.glx");
        let dims = Dims {
            width: 32,
            height: 24,
        };
        let frames: Vec<DisplayField> = (0..3).map(|i| test_field(32, 24, i + 11)).collect();

        let mut writer = ClipWriter::create(&path, dims, 24, 10, "early finish").unwrap();
        for frame in &frames {
            writer.write_frame(frame).unwrap();
        }
        writer.finish().unwrap();

        let mut reader = ClipReader::open(&path).unwrap();
        assert_eq!(reader.meta().frame_count, 3);
        assert_eq!(reader.meta().duration_seconds(), 3.0 / 24.0);
        for expected in &frames {
            let got = reader.next_frame().unwrap().unwrap();
            assert_eq!(got.density, expected.density);
            assert_eq!(got.tint, expected.tint);
        }
        assert!(reader.next_frame().unwrap().is_none());
    }

    #[test]
    fn clip_round_trip_across_multiple_chunks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("multi.glx");
        let dims = Dims {
            width: 32,
            height: 24,
        };
        let frames: Vec<DisplayField> = (0..29)
            .map(|i| test_field(32, 24, (i % 251 + 1) as u16))
            .collect();

        let mut writer =
            ClipWriter::create(&path, dims, 24, frames.len() as u32, "multi-chunk").unwrap();
        for frame in &frames {
            writer.write_frame(frame).unwrap();
        }
        writer.finish().unwrap();

        let mut reader = ClipReader::open(&path).unwrap();
        assert_eq!(reader.meta().chunk_frames, 24);
        assert_eq!(reader.meta().frame_count, 29);
        for expected in &frames {
            let got = reader.next_frame().unwrap().unwrap();
            assert_eq!(got.density, expected.density);
            assert_eq!(got.tint, expected.tint);
        }
        assert!(reader.next_frame().unwrap().is_none());
    }

    #[test]
    fn writer_rejects_wrong_frame_geometry() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.glx");
        let dims = Dims {
            width: 32,
            height: 32,
        };
        let mut writer = ClipWriter::create(&path, dims, 24, 1, "").unwrap();
        let wrong = test_field(16, 16, 1);
        assert!(writer.write_frame(&wrong).is_err());
    }

    #[test]
    fn reader_rejects_bad_magic_and_version() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("junk.glx");
        std::fs::write(&path, b"not a clip").unwrap();
        assert!(ClipReader::open(&path).is_err());

        let path2 = dir.path().join("version.glx");
        let dims = Dims {
            width: 32,
            height: 32,
        };
        let mut writer = ClipWriter::create(&path2, dims, 24, 1, "").unwrap();
        writer.write_frame(&test_field(32, 32, 1)).unwrap();
        writer.finish().unwrap();
        let mut bytes = std::fs::read(&path2).unwrap();
        bytes[4] = 99;
        std::fs::write(&path2, &bytes).unwrap();
        let err = ClipReader::open(&path2).err().unwrap().to_string();
        assert!(err.contains("unsupported format version"), "{err}");
    }

    #[test]
    fn reader_reports_truncated_chunks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("truncated.glx");
        let dims = Dims {
            width: 32,
            height: 32,
        };
        let mut writer = ClipWriter::create(&path, dims, 24, 1, "").unwrap();
        writer.write_frame(&test_field(32, 32, 4)).unwrap();
        writer.finish().unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(&path, &bytes[..bytes.len() - 10]).unwrap();

        let mut reader = ClipReader::open(&path).unwrap();
        assert!(reader.next_frame().is_err());
    }
}
