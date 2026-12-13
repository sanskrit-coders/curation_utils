//! Port of `curation_utils.file_helper.multi_file_reader.MultiFileReader`:
//! read-only concatenated view over multiple files.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

/// Flatten the Python constructor args (strings or lists of strings) into
/// a path list.
pub fn flatten_paths(args: &[PathBuf]) -> Vec<PathBuf> {
  args.to_vec()
}

pub struct MultiFileReader {
  files: Vec<File>,
  sizes: Vec<u64>,
  offsets: Vec<u64>, // cumulative start offset per file
  total_size: u64,
  pos: u64,
}

impl MultiFileReader {
  pub fn new(paths: &[PathBuf]) -> io::Result<Self> {
    let mut files = Vec::new();
    let mut sizes = Vec::new();
    let mut offsets = Vec::new();
    let mut total = 0u64;
    for p in paths {
      let file = File::open(p)?;
      let size = file.metadata()?.len();
      files.push(file);
      sizes.push(size);
      offsets.push(total);
      total += size;
    }
    Ok(Self {
      files,
      sizes,
      offsets,
      total_size: total,
      pos: 0,
    })
  }

  pub fn size(&self) -> u64 {
    self.total_size
  }

  fn file_index_at(&self, pos: u64) -> Option<usize> {
    if pos >= self.total_size {
      return None;
    }
    // Rightmost file with offset <= pos.
    let mut idx = 0;
    for (i, off) in self.offsets.iter().enumerate() {
      if *off <= pos {
        idx = i;
      } else {
        break;
      }
    }
    Some(idx)
  }
}

impl Read for MultiFileReader {
  fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
    if buf.is_empty() || self.pos >= self.total_size {
      return Ok(0);
    }
    let mut read_total = 0usize;
    while read_total < buf.len() && self.pos < self.total_size {
      let Some(idx) = self.file_index_at(self.pos) else { break };
      let within = self.pos - self.offsets[idx];
      let remaining_in_file = (self.sizes[idx] - within) as usize;
      let want = remaining_in_file.min(buf.len() - read_total);
      if want == 0 {
        break;
      }
      self.files[idx].seek(SeekFrom::Start(within))?;
      let n = self.files[idx].read(&mut buf[read_total..read_total + want])?;
      if n == 0 {
        break;
      }
      read_total += n;
      self.pos += n as u64;
    }
    Ok(read_total)
  }
}

impl Seek for MultiFileReader {
  fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
    let new_pos = match pos {
      SeekFrom::Start(n) => n as i64,
      SeekFrom::Current(delta) => self.pos as i64 + delta,
      SeekFrom::End(delta) => self.total_size as i64 + delta,
    };
    if new_pos < 0 {
      return Err(io::Error::new(io::ErrorKind::InvalidInput, "negative seek position"));
    }
    self.pos = new_pos as u64;
    Ok(self.pos)
  }
}

impl Write for MultiFileReader {
  fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "read-only"))
  }
  fn flush(&mut self) -> io::Result<()> {
    Ok(())
  }
}
