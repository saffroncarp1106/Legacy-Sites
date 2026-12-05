//! Zero-dependency RFC 1950 (zlib) and RFC 1951 (DEFLATE) decompressor.
//!
//! Provides both:
//! - `inflate_zlib(&[u8])` for small metadata / font streams.
//! - `StreamInflater` for resumable, bounded-memory (64 KB sliding window),
//!   bounded-fuel chunked decompression of arbitrarily large streams (up to 700+ MB).

const MAX_BITS: usize = 15;
const FAST_BITS: usize = 10;
const FAST_SIZE: usize = 1 << FAST_BITS;
const FAST_MASK: u32 = (FAST_SIZE - 1) as u32;

const WIN_SIZE: usize = 65536;
const WIN_KEEP: usize = 32768;

const LEN_BASE: [u16; 29] = [
	3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31,
	35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258,
];
const LEN_EXTRA: [u32; 29] = [
	0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2,
	3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
	1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193,
	257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u32; 30] = [
	0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6,
	7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13,
];

#[inline]
fn reverse_bits(mut v: u32, len: usize) -> usize {
	let mut r = 0u32;
	for _ in 0..len {
		r = (r << 1) | (v & 1);
		v >>= 1;
	}
	r as usize
}

#[derive(Clone)]
struct Huffman {
	/// Fast lookup table for codes <= FAST_BITS.
	/// Entry encoding: (symbol << 4) | code_len. 0 means slow path.
	fast: Vec<u16>,
	counts: [u16; MAX_BITS + 1],
	symbols: Vec<u16>,
}

impl Huffman {
	fn build(lengths: &[u8]) -> Result<Self, &'static str> {
		let mut counts = [0u16; MAX_BITS + 1];
		for &len in lengths {
			let l = len as usize;
			if l > MAX_BITS {
				return Err("huffman code length exceeds 15");
			}
			if l > 0 {
				counts[l] += 1;
			}
		}

		let mut offsets = [0u16; MAX_BITS + 1];
		let mut next_code = [0u32; MAX_BITS + 1];
		let mut total = 0u16;
		let mut code = 0u32;
		for bits in 1..=MAX_BITS {
			code = (code + counts[bits - 1] as u32) << 1;
			next_code[bits] = code;
			offsets[bits] = total;
			total = total.checked_add(counts[bits]).ok_or("huffman table overflow")?;
		}

		let mut symbols = vec![0u16; total as usize];
		let mut fast = vec![0u16; FAST_SIZE];

		for (sym, &len) in lengths.iter().enumerate() {
			let l = len as usize;
			if l > 0 {
				let idx = offsets[l] as usize;
				symbols[idx] = sym as u16;
				offsets[l] += 1;

				let c = next_code[l];
				next_code[l] += 1;

				if l <= FAST_BITS {
					let rev = reverse_bits(c, l);
					let entry = ((sym as u16) << 4) | (l as u16);
					let step = 1usize << l;
					let mut k = rev;
					while k < FAST_SIZE {
						fast[k] = entry;
						k += step;
					}
				}
			}
		}

		Ok(Self { fast, counts, symbols })
	}
}

fn fixed_tables() -> (Huffman, Huffman) {
	let mut lit = [0u8; 288];
	for i in 0..=143 { lit[i] = 8; }
	for i in 144..=255 { lit[i] = 9; }
	for i in 256..=279 { lit[i] = 7; }
	for i in 280..=287 { lit[i] = 8; }
	let dist = [5u8; 32];
	(Huffman::build(&lit).unwrap(), Huffman::build(&dist).unwrap())
}

// --------------------------------------------------- Resumable StreamInflater

enum InflatePhase {
	ZlibHeader,
	BlockHeader,
	Stored { remaining: usize },
	Huffman { lit: Huffman, dist: Huffman },
	Done,
}

pub struct StreamInflater {
	file_offset: u64,
	file_end: u64,
	in_buf: Vec<u8>,
	in_pos: usize,
	in_len: usize,
	bit_buf: u64,
	bit_count: u32,

	window: Vec<u8>,
	win_pos: usize,
	emit_pos: usize,

	bfinal: bool,
	phase: InflatePhase,
	fixed_cache: Option<(Huffman, Huffman)>,
	pub total_in_consumed: u64,
}

impl StreamInflater {
	pub fn new(stream_offset: u64, stream_len: u64) -> Self {
		Self {
			file_offset: stream_offset,
			file_end: stream_offset.saturating_add(stream_len),
			in_buf: vec![0u8; 32768],
			in_pos: 0,
			in_len: 0,
			bit_buf: 0,
			bit_count: 0,
			window: vec![0u8; WIN_SIZE],
			win_pos: 0,
			emit_pos: 0,
			bfinal: false,
			phase: InflatePhase::ZlibHeader,
			fixed_cache: None,
			total_in_consumed: 0,
		}
	}

	fn refill_input(&mut self, read_fn: &mut dyn FnMut(u64, &mut [u8]) -> usize) {
		if self.in_pos < self.in_len {
			return;
		}
		if self.file_offset >= self.file_end {
			return;
		}
		let want = ((self.file_end - self.file_offset) as usize).min(self.in_buf.len());
		let n = read_fn(self.file_offset, &mut self.in_buf[..want]);
		self.file_offset += n as u64;
		self.total_in_consumed += n as u64;
		self.in_pos = 0;
		self.in_len = n;
	}

	#[inline(always)]
	fn refill_bits(&mut self, read_fn: &mut dyn FnMut(u64, &mut [u8]) -> usize) {
		while self.bit_count <= 56 {
			if self.in_pos >= self.in_len {
				self.refill_input(read_fn);
				if self.in_pos >= self.in_len {
					break;
				}
			}
			self.bit_buf |= (self.in_buf[self.in_pos] as u64) << self.bit_count;
			self.in_pos += 1;
			self.bit_count += 8;
		}
	}

	#[inline(always)]
	fn read_bits(
		&mut self,
		n: u32,
		read_fn: &mut dyn FnMut(u64, &mut [u8]) -> usize,
	) -> Result<u32, &'static str> {
		if n == 0 {
			return Ok(0);
		}
		if self.bit_count < n {
			self.refill_bits(read_fn);
			if self.bit_count < n {
				return Err("unexpected end of deflate stream");
			}
		}
		let val = (self.bit_buf & ((1u64 << n) - 1)) as u32;
		self.bit_buf >>= n;
		self.bit_count -= n;
		Ok(val)
	}

	fn align_to_byte(&mut self) {
		let drop = self.bit_count & 7;
		self.bit_buf >>= drop;
		self.bit_count -= drop;
	}

	#[inline(always)]
	fn decode_huff(
		&mut self,
		huff: &Huffman,
		read_fn: &mut dyn FnMut(u64, &mut [u8]) -> usize,
	) -> Result<u16, &'static str> {
		if self.bit_count < MAX_BITS as u32 {
			self.refill_bits(read_fn);
		}
		let peek = (self.bit_buf as u32) & FAST_MASK;
		let entry = huff.fast[peek as usize];
		if entry != 0 {
			let len = (entry & 0xF) as u32;
			if self.bit_count >= len {
				self.bit_buf >>= len;
				self.bit_count -= len;
				return Ok(entry >> 4);
			}
		}
		self.decode_huff_slow(huff, read_fn)
	}

	#[cold]
	fn decode_huff_slow(
		&mut self,
		huff: &Huffman,
		read_fn: &mut dyn FnMut(u64, &mut [u8]) -> usize,
	) -> Result<u16, &'static str> {
		let mut code: i32 = 0;
		let mut first: i32 = 0;
		let mut index: i32 = 0;
		for bits in 1..=MAX_BITS {
			code |= self.read_bits(1, read_fn)? as i32;
			let count = huff.counts[bits] as i32;
			if code - count < first {
				return Ok(huff.symbols[(index + (code - first)) as usize]);
			}
			index += count;
			first += count;
			first <<= 1;
			code <<= 1;
		}
		Err("invalid huffman code")
	}

	fn decode_dynamic_tables(
		&mut self,
		read_fn: &mut dyn FnMut(u64, &mut [u8]) -> usize,
	) -> Result<(Huffman, Huffman), &'static str> {
		const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
		let hlit = self.read_bits(5, read_fn)? as usize + 257;
		let hdist = self.read_bits(5, read_fn)? as usize + 1;
		let hclen = self.read_bits(4, read_fn)? as usize + 4;

		if hlit > 286 || hdist > 30 {
			return Err("invalid dynamic huffman header");
		}

		let mut code_lengths = [0u8; 19];
		for i in 0..hclen {
			code_lengths[ORDER[i]] = self.read_bits(3, read_fn)? as u8;
		}
		let code_tree = Huffman::build(&code_lengths)?;

		let total = hlit + hdist;
		let mut lengths = Vec::with_capacity(total);
		while lengths.len() < total {
			let sym = self.decode_huff(&code_tree, read_fn)?;
			match sym {
				0..=15 => lengths.push(sym as u8),
				16 => {
					let prev = *lengths.last().ok_or("repeat with no previous length")?;
					let repeat = self.read_bits(2, read_fn)? as usize + 3;
					lengths.resize(lengths.len() + repeat, prev);
				}
				17 => {
					let repeat = self.read_bits(3, read_fn)? as usize + 3;
					lengths.resize(lengths.len() + repeat, 0);
				}
				18 => {
					let repeat = self.read_bits(7, read_fn)? as usize + 11;
					lengths.resize(lengths.len() + repeat, 0);
				}
				_ => return Err("invalid code length symbol"),
			}
		}
		if lengths.len() > total {
			return Err("huffman length overflow");
		}

		let lit = Huffman::build(&lengths[..hlit])?;
		let dist = Huffman::build(&lengths[hlit..])?;
		Ok((lit, dist))
	}

	#[inline]
	fn flush_window(&mut self, on_chunk: &mut dyn FnMut(&[u8])) {
		if self.win_pos > self.emit_pos {
			on_chunk(&self.window[self.emit_pos..self.win_pos]);
			self.emit_pos = self.win_pos;
		}
		if self.win_pos >= WIN_SIZE - 512 {
			let keep = self.win_pos.min(WIN_KEEP);
			let start = self.win_pos - keep;
			self.window.copy_within(start..self.win_pos, 0);
			self.win_pos = keep;
			self.emit_pos = keep;
		}
	}

	/// Decompresses up to `max_output_bytes` and feeds chunks to `on_chunk`.
	/// Returns `Ok(true)` when the entire stream is finished, `Ok(false)` when yielded at budget.
	pub fn step(
		&mut self,
		max_output_bytes: usize,
		read_fn: &mut dyn FnMut(u64, &mut [u8]) -> usize,
		on_chunk: &mut dyn FnMut(&[u8]),
	) -> Result<bool, &'static str> {
		let mut produced = 0usize;
		let mut ops = 0usize;
		let op_budget = max_output_bytes.max(16384);

		loop {
			if produced >= max_output_bytes || ops >= op_budget {
				self.flush_window(on_chunk);
				return Ok(false);
			}

			match std::mem::replace(&mut self.phase, InflatePhase::Done) {
				InflatePhase::Done => {
					self.flush_window(on_chunk);
					return Ok(true);
				}
				InflatePhase::ZlibHeader => {
					self.refill_bits(read_fn);
					if self.bit_count >= 16 {
						let cmf = (self.bit_buf & 0xFF) as u16;
						let flg = ((self.bit_buf >> 8) & 0xFF) as u16;
						if (cmf & 0x0F) == 8 && ((cmf * 256 + flg) % 31) == 0 {
							let _ = self.read_bits(16, read_fn)?;
							if (flg & 0x20) != 0 {
								let _ = self.read_bits(32, read_fn)?;
							}
						}
					}
					self.phase = InflatePhase::BlockHeader;
				}
				InflatePhase::BlockHeader => {
					let bfinal = self.read_bits(1, read_fn)?;
					let btype = self.read_bits(2, read_fn)?;
					self.bfinal = bfinal != 0;
					match btype {
						0 => {
							self.align_to_byte();
							let lo = self.read_bits(8, read_fn)? as u16;
							let hi = self.read_bits(8, read_fn)? as u16;
							let len = lo | (hi << 8);
							let nlo = self.read_bits(8, read_fn)? as u16;
							let nhi = self.read_bits(8, read_fn)? as u16;
							let nlen = nlo | (nhi << 8);
							if len != !nlen {
								return Err("stored block length mismatch");
							}
							self.phase = InflatePhase::Stored { remaining: len as usize };
						}
						1 => {
							let (lit, dist) = self.fixed_cache.get_or_insert_with(fixed_tables).clone();
							self.phase = InflatePhase::Huffman { lit, dist };
						}
						2 => {
							let (lit, dist) = self.decode_dynamic_tables(read_fn)?;
							ops += 4096;
							self.phase = InflatePhase::Huffman { lit, dist };
						}
						_ => return Err("reserved deflate block type"),
					}
				}
				InflatePhase::Stored { mut remaining } => {
					while remaining > 0 && produced < max_output_bytes {
						let b = self.read_bits(8, read_fn)? as u8;
						self.window[self.win_pos] = b;
						self.win_pos += 1;
						produced += 1;
						remaining -= 1;
						if self.win_pos >= WIN_SIZE - 512 {
							self.flush_window(on_chunk);
						}
					}
					if remaining > 0 {
						self.phase = InflatePhase::Stored { remaining };
						self.flush_window(on_chunk);
						return Ok(false);
					} else {
						self.phase = if self.bfinal { InflatePhase::Done } else { InflatePhase::BlockHeader };
					}
				}
				InflatePhase::Huffman { lit, dist } => {
					let mut ended_block = false;
					while produced < max_output_bytes && ops < op_budget {
						ops += 1;
						let sym = self.decode_huff(&lit, read_fn)?;
						if sym < 256 {
							self.window[self.win_pos] = sym as u8;
							self.win_pos += 1;
							produced += 1;
						} else if sym == 256 {
							ended_block = true;
							break;
						} else {
							let len_idx = (sym - 257) as usize;
							if len_idx >= LEN_BASE.len() {
								return Err("invalid length symbol");
							}
							let length = LEN_BASE[len_idx] as usize + self.read_bits(LEN_EXTRA[len_idx], read_fn)? as usize;

							let dist_sym = self.decode_huff(&dist, read_fn)? as usize;
							if dist_sym >= DIST_BASE.len() {
								return Err("invalid distance symbol");
							}
							let distance = DIST_BASE[dist_sym] as usize + self.read_bits(DIST_EXTRA[dist_sym], read_fn)? as usize;
							if distance == 0 || distance > self.win_pos {
								return Err("invalid back-reference distance");
							}

							let start = self.win_pos - distance;
							if distance >= length {
								self.window.copy_within(start..start + length, self.win_pos);
								self.win_pos += length;
							} else if distance == 1 {
								let b = self.window[start];
								self.window[self.win_pos..self.win_pos + length].fill(b);
								self.win_pos += length;
							} else {
								for i in 0..length {
									let b = self.window[start + (i % distance)];
									self.window[self.win_pos + i] = b;
								}
								self.win_pos += length;
							}
							produced += length;
						}

						if self.win_pos >= WIN_SIZE - 512 {
							self.flush_window(on_chunk);
						}
					}

					if ended_block {
						self.phase = if self.bfinal { InflatePhase::Done } else { InflatePhase::BlockHeader };
					} else {
						self.phase = InflatePhase::Huffman { lit, dist };
						self.flush_window(on_chunk);
						return Ok(false);
					}
				}
			}
		}
	}
}

/// Convenience one-shot zlib decompressor for small streams (fonts, ToUnicode, JS).
pub fn inflate_zlib(data: &[u8]) -> Result<Vec<u8>, &'static str> {
	let mut inf = StreamInflater::new(0, data.len() as u64);
	let mut out = Vec::with_capacity(data.len().saturating_mul(4).max(1024));
	let mut read_fn = |off: u64, dst: &mut [u8]| -> usize {
		let off = off as usize;
		if off >= data.len() {
			return 0;
		}
		let n = (data.len() - off).min(dst.len());
		dst[..n].copy_from_slice(&data[off..off + n]);
		n
	};
	loop {
		let done = inf.step(usize::MAX, &mut read_fn, &mut |chunk| out.extend_from_slice(chunk))?;
		if done {
			break;
		}
	}
	Ok(out)
}
