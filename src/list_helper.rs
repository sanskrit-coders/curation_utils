//! Port of `curation_utils.list_helper`: list chunking helpers.

/// Split `list_in` into `n` near-equal contiguous chunks (sizes differ by
/// at most one, earlier chunks larger) — port of `split_into_n_bits`.
pub fn split_into_n_bits<T: Clone>(list_in: &[T], n: usize) -> Vec<Vec<T>> {
  if n == 0 {
    return Vec::new();
  }
  let (k, m) = (list_in.len() / n, list_in.len() % n);
  let mut out = Vec::with_capacity(n);
  for i in 0..n {
    let start = i * k + i.min(m);
    let end = (i + 1) * k + (i + 1).min(m);
    out.push(list_in[start..end].to_vec());
  }
  out
}

/// Split `list_in` into chunks of size `n` — port of `divide_chunks`.
pub fn divide_chunks<T: Clone>(list_in: &[T], n: usize) -> Vec<Vec<T>> {
  if n == 0 {
    return Vec::new();
  }
  list_in.chunks(n).map(|c| c.to_vec()).collect()
}
