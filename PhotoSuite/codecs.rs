//! Zero-dependency image decoders (PNG with full DEFLATE, BMP, TGA, PPM/PGM, QOI)
//! and exporters (PNG bytes + Base64 Data URI, standalone SVG with embedded PNG + crisp vector/type, PPM P3).

use crate::document::{Document, FONT_FAMILIES, LayerKind, ShapeKind};

pub struct DecodedImage {
	pub width: u32,
	pub height: u32,
	pub rgba: Vec<u8>,
}

/// Auto-detects and decodes PNG, BMP, QOI, PPM/PGM, or TGA from raw bytes.
pub fn decode_image(bytes: &[u8], filename: &str) -> Result<DecodedImage, String> {
	if bytes.len() >= 8 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
		return decode_png(bytes);
	}
	if bytes.len() >= 2 && &bytes[0..2] == b"BM" {
		return decode_bmp(bytes);
	}
	if bytes.len() >= 4 && &bytes[0..4] == b"qoif" {
		return decode_qoi(bytes);
	}
	if bytes.len() >= 2 && bytes[0] == b'P' && matches!(bytes[1], b'3' | b'5' | b'6') {
		return decode_pnm(bytes);
	}
	if filename.to_ascii_lowercase().ends_with(".tga") {
		return decode_tga(bytes);
	}
	Err("Unsupported format. Supported: PNG, BMP, QOI, TGA, PPM/PGM.".into())
}

/// Downscales an image cleanly if either side exceeds `max_dim` to keep Wasm editing fast.
pub fn cap_dimensions(img: DecodedImage, max_dim: u32) -> DecodedImage {
	if img.width <= max_dim && img.height <= max_dim {
		return img;
	}
	let scale = (max_dim as f32 / img.width.max(img.height) as f32).min(1.0);
	let nw = ((img.width as f32 * scale).round() as u32).max(1);
	let nh = ((img.height as f32 * scale).round() as u32).max(1);
	let mut out = vec![0u8; (nw * nh * 4) as usize];
	for y in 0..nh {
		let fy = (y as f32 + 0.5) / scale - 0.5;
		let y0 = fy.floor().clamp(0.0, (img.height - 1) as f32) as u32;
		let y1 = (y0 + 1).min(img.height - 1);
		let ty = (fy - y0 as f32).clamp(0.0, 1.0);
		for x in 0..nw {
			let fx = (x as f32 + 0.5) / scale - 0.5;
			let x0 = fx.floor().clamp(0.0, (img.width - 1) as f32) as u32;
			let x1 = (x0 + 1).min(img.width - 1);
			let tx = (fx - x0 as f32).clamp(0.0, 1.0);
			let i00 = ((y0 * img.width + x0) * 4) as usize;
			let i10 = ((y0 * img.width + x1) * 4) as usize;
			let i01 = ((y1 * img.width + x0) * 4) as usize;
			let i11 = ((y1 * img.width + x1) * 4) as usize;
			let di = ((y * nw + x) * 4) as usize;
			for c in 0..4 {
				let top = img.rgba[i00 + c] as f32 * (1.0 - tx) + img.rgba[i10 + c] as f32 * tx;
				let bot = img.rgba[i01 + c] as f32 * (1.0 - tx) + img.rgba[i11 + c] as f32 * tx;
				out[di + c] = (top * (1.0 - ty) + bot * ty + 0.5).clamp(0.0, 255.0) as u8;
			}
		}
	}
	DecodedImage { width: nw, height: nh, rgba: out }
}

// ------------------------------------------------------------------ Pure-Rust DEFLATE (RFC 1951) + Zlib (RFC 1950)

struct BitReader<'a> {
	data: &'a [u8],
	pos: usize,
	buf: u64,
	bits: u32,
}

impl<'a> BitReader<'a> {
	fn new(data: &'a [u8]) -> Self {
		Self { data, pos: 0, buf: 0, bits: 0 }
	}

	#[inline]
	fn fill(&mut self) {
		while self.bits <= 56 && self.pos < self.data.len() {
			self.buf |= (self.data[self.pos] as u64) << self.bits;
			self.pos += 1;
			self.bits += 8;
		}
	}

	#[inline]
	fn read_bits(&mut self, n: u32) -> Result<u32, String> {
		if n == 0 { return Ok(0); }
		self.fill();
		if self.bits < n {
			return Err("Unexpected EOF in deflate stream".into());
		}
		let v = (self.buf & ((1u64 << n) - 1)) as u32;
		self.buf >>= n;
		self.bits -= n;
		Ok(v)
	}

	fn align_byte(&mut self) {
		let drop = self.bits & 7;
		self.buf >>= drop;
		self.bits -= drop;
	}

	fn read_u16_le(&mut self) -> Result<u16, String> {
		self.align_byte();
		let lo = self.read_bits(8)?;
		let hi = self.read_bits(8)?;
		Ok((lo | (hi << 8)) as u16)
	}
}

struct HuffTable {
	counts: [u16; 16],
	symbols: Vec<u16>,
}

impl HuffTable {
	fn build(lengths: &[u8]) -> Result<Self, String> {
		let mut counts = [0u16; 16];
		for &l in lengths {
			if (l as usize) >= 16 {
				return Err("Invalid Huffman code length".into());
			}
			if l > 0 {
				counts[l as usize] += 1;
			}
		}
		let mut offsets = [0u16; 16];
		let mut total = 0u16;
		for bits in 1..16 {
			offsets[bits] = total;
			total = total.saturating_add(counts[bits]);
		}
		let mut symbols = vec![0u16; total as usize];
		for (sym, &l) in lengths.iter().enumerate() {
			if l > 0 {
				let idx = offsets[l as usize] as usize;
				if idx < symbols.len() {
					symbols[idx] = sym as u16;
				}
				offsets[l as usize] += 1;
			}
		}
		Ok(Self { counts, symbols })
	}

	fn decode(&self, br: &mut BitReader<'_>) -> Result<u16, String> {
		let mut code = 0i32;
		let mut first = 0i32;
		let mut index = 0usize;
		for len in 1..16 {
			code |= br.read_bits(1)? as i32;
			let count = self.counts[len] as i32;
			if code - count < first {
				let pos = index + (code - first) as usize;
				return self.symbols.get(pos).copied().ok_or_else(|| "Bad Huffman symbol".into());
			}
			index += count as usize;
			first = (first + count) << 1;
			code <<= 1;
		}
		Err("Invalid Huffman code".into())
	}
}

fn inflate_zlib(data: &[u8]) -> Result<Vec<u8>, String> {
	if data.len() < 6 {
		return Err("Zlib stream too short".into());
	}
	let cmf = data[0];
	let flg = data[1];
	if (cmf & 0x0F) != 8 || (((cmf as u16) << 8) | flg as u16) % 31 != 0 {
		return Err("Invalid zlib header".into());
	}
	let start = if (flg & 0x20) != 0 { 6 } else { 2 };
	if start >= data.len() {
		return Err("Truncated zlib stream".into());
	}
	inflate_raw(&data[start..])
}

fn inflate_raw(data: &[u8]) -> Result<Vec<u8>, String> {
	const LEN_BASE: [u16; 29] = [
		3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
		131, 163, 195, 227, 258,
	];
	const LEN_EXTRA: [u8; 29] = [
		0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
	];
	const DIST_BASE: [u16; 30] = [
		1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
		2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
	];
	const DIST_EXTRA: [u8; 30] = [
		0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
		13, 13,
	];
	const CL_ORDER: [usize; 19] = [
		16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
	];

	let mut br = BitReader::new(data);
	let mut out = Vec::with_capacity(data.len() * 3);

	loop {
		let bfinal = br.read_bits(1)?;
		let btype = br.read_bits(2)?;
		match btype {
			0 => {
				let len = br.read_u16_le()? as usize;
				let _nlen = br.read_u16_le()?;
				for _ in 0..len {
					out.push(br.read_bits(8)? as u8);
				}
			}
			1 | 2 => {
				let (lit_tbl, dist_tbl) = if btype == 1 {
					let mut ll = [0u8; 288];
					ll[0..144].fill(8);
					ll[144..256].fill(9);
					ll[256..280].fill(7);
					ll[280..288].fill(8);
					let dl = [5u8; 32];
					(HuffTable::build(&ll)?, HuffTable::build(&dl)?)
				} else {
					let hlit = br.read_bits(5)? as usize + 257;
					let hdist = br.read_bits(5)? as usize + 1;
					let hclen = br.read_bits(4)? as usize + 4;
					let mut cl_lens = [0u8; 19];
					for i in 0..hclen {
						cl_lens[CL_ORDER[i]] = br.read_bits(3)? as u8;
					}
					let cl_tbl = HuffTable::build(&cl_lens)?;
					let mut all_lens = Vec::with_capacity(hlit + hdist);
					while all_lens.len() < hlit + hdist {
						let sym = cl_tbl.decode(&mut br)?;
						if sym < 16 {
							all_lens.push(sym as u8);
						} else if sym == 16 {
							let prev = *all_lens.last().ok_or("Bad RLE repeat")?;
							let rep = br.read_bits(2)? as usize + 3;
							all_lens.resize((all_lens.len() + rep).min(hlit + hdist), prev);
						} else if sym == 17 {
							let rep = br.read_bits(3)? as usize + 3;
							all_lens.resize((all_lens.len() + rep).min(hlit + hdist), 0);
						} else if sym == 18 {
							let rep = br.read_bits(7)? as usize + 11;
							all_lens.resize((all_lens.len() + rep).min(hlit + hdist), 0);
						}
					}
					(
						HuffTable::build(&all_lens[..hlit])?,
						HuffTable::build(&all_lens[hlit..hlit + hdist])?,
					)
				};

				loop {
					let sym = lit_tbl.decode(&mut br)?;
					if sym < 256 {
						out.push(sym as u8);
					} else if sym == 256 {
						break;
					} else {
						let li = (sym as usize).saturating_sub(257);
						if li >= LEN_BASE.len() {
							return Err("Invalid length symbol".into());
						}
						let length = LEN_BASE[li] as usize + br.read_bits(LEN_EXTRA[li] as u32)? as usize;
						let di = dist_tbl.decode(&mut br)? as usize;
						if di >= DIST_BASE.len() {
							return Err("Invalid distance symbol".into());
						}
						let dist = DIST_BASE[di] as usize + br.read_bits(DIST_EXTRA[di] as u32)? as usize;
						if dist == 0 || dist > out.len() {
							return Err("Invalid back-reference distance".into());
						}
						for _ in 0..length {
							let b = out[out.len() - dist];
							out.push(b);
						}
					}
				}
			}
			_ => return Err("Invalid deflate block type".into()),
		}
		if bfinal != 0 {
			break;
		}
	}
	Ok(out)
}

// ------------------------------------------------------------------ PNG Decoder

fn paeth(a: u8, b: u8, c: u8) -> u8 {
	let a = a as i32;
	let b = b as i32;
	let c = c as i32;
	let p = a + b - c;
	let pa = (p - a).abs();
	let pb = (p - b).abs();
	let pc = (p - c).abs();
	if pa <= pb && pa <= pc {
		a as u8
	} else if pb <= pc {
		b as u8
	} else {
		c as u8
	}
}

pub fn decode_png(bytes: &[u8]) -> Result<DecodedImage, String> {
	if bytes.len() < 33 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" {
		return Err("Invalid PNG signature".into());
	}
	let mut pos = 8usize;
	let mut width = 0u32;
	let mut height = 0u32;
	let mut bit_depth = 0u8;
	let mut color_type = 0u8;
	let mut interlace = 0u8;
	let mut palette: Vec<[u8; 3]> = Vec::new();
	let mut trns: Vec<u8> = Vec::new();
	let mut idat: Vec<u8> = Vec::new();

	while pos + 12 <= bytes.len() {
		let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]) as usize;
		let ctype = &bytes[pos + 4..pos + 8];
		pos += 8;
		if pos + len + 4 > bytes.len() {
			break;
		}
		let chunk = &bytes[pos..pos + len];
		pos += len + 4; // skip CRC

		match ctype {
			b"IHDR" if len >= 13 => {
				width = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
				height = u32::from_be_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
				bit_depth = chunk[8];
				color_type = chunk[9];
				interlace = chunk[12];
			}
			b"PLTE" => {
				for rgb in chunk.chunks_exact(3) {
					palette.push([rgb[0], rgb[1], rgb[2]]);
				}
			}
			b"tRNS" => {
				trns.extend_from_slice(chunk);
			}
			b"IDAT" => {
				idat.extend_from_slice(chunk);
			}
			b"IEND" => break,
			_ => {}
		}
	}

	if width == 0 || height == 0 || width > 8192 || height > 8192 {
		return Err("Unsupported PNG dimensions".into());
	}
	if interlace != 0 {
		return Err("Interlaced (Adam7) PNGs are not supported yet".into());
	}
	if bit_depth != 8 && bit_depth != 16 {
		return Err(format!("Unsupported PNG bit depth {bit_depth} (expected 8 or 16)"));
	}

	let channels: usize = match color_type {
		0 => 1,
		2 => 3,
		3 => 1,
		4 => 2,
		6 => 4,
		_ => return Err("Unsupported PNG color type".into()),
	};
	let bpc = (bit_depth / 8) as usize;
	let bpp = channels * bpc;
	let stride = width as usize * bpp;

	let raw = inflate_zlib(&idat)?;
	let expected = height as usize * (stride + 1);
	if raw.len() < expected {
		return Err("PNG IDAT data shorter than expected".into());
	}

	let mut prev = vec![0u8; stride];
	let mut cur = vec![0u8; stride];
	let mut rgba = vec![0u8; (width * height * 4) as usize];

	for y in 0..height as usize {
		let row_start = y * (stride + 1);
		let filter = raw[row_start];
		let scan = &raw[row_start + 1..row_start + 1 + stride];
		for x in 0..stride {
			let a = if x >= bpp { cur[x - bpp] } else { 0 };
			let b = prev[x];
			let c = if x >= bpp { prev[x - bpp] } else { 0 };
			cur[x] = match filter {
				0 => scan[x],
				1 => scan[x].wrapping_add(a),
				2 => scan[x].wrapping_add(b),
				3 => scan[x].wrapping_add(((a as u16 + b as u16) >> 1) as u8),
				4 => scan[x].wrapping_add(paeth(a, b, c)),
				_ => return Err("Unknown PNG filter byte".into()),
			};
		}

		for x in 0..width as usize {
			let s = x * bpp;
			let d = (y * width as usize + x) * 4;
			match color_type {
				0 => {
					let v = cur[s];
					rgba[d] = v;
					rgba[d + 1] = v;
					rgba[d + 2] = v;
					rgba[d + 3] = 255;
				}
				2 => {
					rgba[d] = cur[s];
					rgba[d + 1] = cur[s + bpc];
					rgba[d + 2] = cur[s + bpc * 2];
					rgba[d + 3] = 255;
				}
				3 => {
					let pi = cur[s] as usize;
					let rgb = palette.get(pi).copied().unwrap_or([0, 0, 0]);
					let a = trns.get(pi).copied().unwrap_or(255);
					rgba[d] = rgb[0];
					rgba[d + 1] = rgb[1];
					rgba[d + 2] = rgb[2];
					rgba[d + 3] = a;
				}
				4 => {
					let v = cur[s];
					rgba[d] = v;
					rgba[d + 1] = v;
					rgba[d + 2] = v;
					rgba[d + 3] = cur[s + bpc];
				}
				6 => {
					rgba[d] = cur[s];
					rgba[d + 1] = cur[s + bpc];
					rgba[d + 2] = cur[s + bpc * 2];
					rgba[d + 3] = cur[s + bpc * 3];
				}
				_ => {}
			}
		}
		std::mem::swap(&mut prev, &mut cur);
	}

	Ok(DecodedImage { width, height, rgba })
}

// ------------------------------------------------------------------ BMP / QOI / PNM / TGA Decoders

fn decode_bmp(bytes: &[u8]) -> Result<DecodedImage, String> {
	if bytes.len() < 54 {
		return Err("BMP too small".into());
	}
	let offset = u32::from_le_bytes([bytes[10], bytes[11], bytes[12], bytes[13]]) as usize;
	let w = i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]);
	let h_signed = i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]);
	let bpp = u16::from_le_bytes([bytes[28], bytes[29]]);
	if w <= 0 || h_signed == 0 || (bpp != 24 && bpp != 32) {
		return Err("Only uncompressed 24/32-bit BMP is supported".into());
	}
	let width = w as u32;
	let height = h_signed.unsigned_abs();
	let top_down = h_signed < 0;
	let row_bytes = ((width as usize * bpp as usize + 31) / 32) * 4;
	let mut rgba = vec![0u8; (width * height * 4) as usize];
	for y in 0..height as usize {
		let src_y = if top_down { y } else { height as usize - 1 - y };
		let row = offset + src_y * row_bytes;
		if row + (width as usize * (bpp as usize / 8)) > bytes.len() {
			break;
		}
		for x in 0..width as usize {
			let s = row + x * (bpp as usize / 8);
			let d = (y * width as usize + x) * 4;
			rgba[d] = bytes[s + 2];
			rgba[d + 1] = bytes[s + 1];
			rgba[d + 2] = bytes[s];
			rgba[d + 3] = if bpp == 32 { bytes[s + 3] } else { 255 };
		}
	}
	Ok(DecodedImage { width, height, rgba })
}

fn decode_qoi(bytes: &[u8]) -> Result<DecodedImage, String> {
	if bytes.len() < 14 {
		return Err("QOI too small".into());
	}
	let width = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
	let height = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
	if width == 0 || height == 0 || width > 8192 || height > 8192 {
		return Err("Invalid QOI dimensions".into());
	}
	let mut rgba = vec![0u8; (width * height * 4) as usize];
	let mut index = [[0u8; 4]; 64];
	let mut px = [0u8, 0, 0, 255];
	let mut run = 0usize;
	let mut p = 14usize;
	let end = bytes.len().saturating_sub(8);
	for i in 0..(width * height) as usize {
		if run > 0 {
			run -= 1;
		} else if p < end {
			let b1 = bytes[p];
			p += 1;
			if b1 == 0xFE && p + 2 < bytes.len() {
				px[0] = bytes[p];
				px[1] = bytes[p + 1];
				px[2] = bytes[p + 2];
				p += 3;
			} else if b1 == 0xFF && p + 3 < bytes.len() {
				px = [bytes[p], bytes[p + 1], bytes[p + 2], bytes[p + 3]];
				p += 4;
			} else if (b1 & 0xC0) == 0x00 {
				px = index[(b1 & 0x3F) as usize];
			} else if (b1 & 0xC0) == 0x40 {
				px[0] = px[0].wrapping_add(((b1 >> 4) & 0x03).wrapping_sub(2));
				px[1] = px[1].wrapping_add(((b1 >> 2) & 0x03).wrapping_sub(2));
				px[2] = px[2].wrapping_add((b1 & 0x03).wrapping_sub(2));
			} else if (b1 & 0xC0) == 0x80 && p < bytes.len() {
				let b2 = bytes[p];
				p += 1;
				let vg = (b1 & 0x3F).wrapping_sub(32);
				px[0] = px[0].wrapping_add(vg.wrapping_sub(8).wrapping_add((b2 >> 4) & 0x0F));
				px[1] = px[1].wrapping_add(vg);
				px[2] = px[2].wrapping_add(vg.wrapping_sub(8).wrapping_add(b2 & 0x0F));
			} else if (b1 & 0xC0) == 0xC0 {
				run = (b1 & 0x3F) as usize;
			}
			let hash = (px[0] as usize * 3 + px[1] as usize * 5 + px[2] as usize * 7 + px[3] as usize * 11) % 64;
			index[hash] = px;
		}
		rgba[i * 4..i * 4 + 4].copy_from_slice(&px);
	}
	Ok(DecodedImage { width, height, rgba })
}

fn decode_tga(bytes: &[u8]) -> Result<DecodedImage, String> {
	if bytes.len() < 18 {
		return Err("TGA too small".into());
	}
	let id_len = bytes[0] as usize;
	let img_type = bytes[2];
	let width = u16::from_le_bytes([bytes[12], bytes[13]]) as u32;
	let height = u16::from_le_bytes([bytes[14], bytes[15]]) as u32;
	let bpp = bytes[16];
	let top_origin = (bytes[17] & 0x20) != 0;
	if img_type != 2 || (bpp != 24 && bpp != 32) {
		return Err("Only uncompressed 24/32-bit TGA is supported".into());
	}
	let stride = (bpp / 8) as usize;
	let start = 18 + id_len;
	let mut rgba = vec![0u8; (width * height * 4) as usize];
	for y in 0..height as usize {
		let sy = if top_origin { y } else { height as usize - 1 - y };
		for x in 0..width as usize {
			let s = start + (sy * width as usize + x) * stride;
			if s + stride > bytes.len() { break; }
			let d = (y * width as usize + x) * 4;
			rgba[d] = bytes[s + 2];
			rgba[d + 1] = bytes[s + 1];
			rgba[d + 2] = bytes[s];
			rgba[d + 3] = if stride == 4 { bytes[s + 3] } else { 255 };
		}
	}
	Ok(DecodedImage { width, height, rgba })
}

fn pnm_next_tok(bytes: &[u8], i: &mut usize) -> Option<String> {
	while *i < bytes.len() {
		if bytes[*i] == b'#' {
			while *i < bytes.len() && bytes[*i] != b'\n' { *i += 1; }
		} else if bytes[*i].is_ascii_whitespace() {
			*i += 1;
		} else {
			break;
		}
	}
	if *i >= bytes.len() { return None; }
	let start = *i;
	while *i < bytes.len() && !bytes[*i].is_ascii_whitespace() && bytes[*i] != b'#' {
		*i += 1;
	}
	Some(String::from_utf8_lossy(&bytes[start..*i]).into_owned())
}

fn decode_pnm(bytes: &[u8]) -> Result<DecodedImage, String> {
	let magic = bytes[1];
	let mut i = 2usize;

	let width: u32 = pnm_next_tok(bytes, &mut i).ok_or("Missing PNM width")?.parse().map_err(|_| "Bad width")?;
	let height: u32 = pnm_next_tok(bytes, &mut i).ok_or("Missing PNM height")?.parse().map_err(|_| "Bad height")?;
	let maxv: u32 = pnm_next_tok(bytes, &mut i).ok_or("Missing PNM maxval")?.parse().map_err(|_| "Bad maxval")?;
	if width == 0 || height == 0 || maxv == 0 {
		return Err("Invalid PNM header".into());
	}
	if i < bytes.len() && bytes[i].is_ascii_whitespace() {
		i += 1;
	}

	let n = (width * height) as usize;
	let mut rgba = vec![255u8; n * 4];
	match magic {
		b'6' => {
			for p in 0..n {
				if i + 2 >= bytes.len() { break; }
				rgba[p * 4] = bytes[i];
				rgba[p * 4 + 1] = bytes[i + 1];
				rgba[p * 4 + 2] = bytes[i + 2];
				i += 3;
			}
		}
		b'5' => {
			for p in 0..n {
				if i >= bytes.len() { break; }
				let v = bytes[i];
				rgba[p * 4] = v;
				rgba[p * 4 + 1] = v;
				rgba[p * 4 + 2] = v;
				i += 1;
			}
		}
		b'3' => {
			for p in 0..n {
				let r: u32 = pnm_next_tok(bytes, &mut i).and_then(|t| t.parse().ok()).unwrap_or(0);
				let g: u32 = pnm_next_tok(bytes, &mut i).and_then(|t| t.parse().ok()).unwrap_or(0);
				let b: u32 = pnm_next_tok(bytes, &mut i).and_then(|t| t.parse().ok()).unwrap_or(0);
				rgba[p * 4] = ((r * 255) / maxv).min(255) as u8;
				rgba[p * 4 + 1] = ((g * 255) / maxv).min(255) as u8;
				rgba[p * 4 + 2] = ((b * 255) / maxv).min(255) as u8;
			}
		}
		_ => return Err("Unsupported PNM variant".into()),
	}
	Ok(DecodedImage { width, height, rgba })
}

// ------------------------------------------------------------------ Pure-Rust PNG Encoder + Base64 + SVG / PPM Exporter

fn crc32(data: &[u8]) -> u32 {
	let mut c = 0xFFFF_FFFFu32;
	for &b in data {
		c ^= b as u32;
		for _ in 0..8 {
			c = if (c & 1) != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
		}
	}
	!c
}

fn adler32(data: &[u8]) -> u32 {
	let mut a = 1u32;
	let mut b = 0u32;
	for &byte in data {
		a = (a + byte as u32) % 65521;
		b = (b + a) % 65521;
	}
	(b << 16) | a
}

fn push_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], payload: &[u8]) {
	out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
	let crc_start = out.len();
	out.extend_from_slice(tag);
	out.extend_from_slice(payload);
	let crc = crc32(&out[crc_start..]);
	out.extend_from_slice(&crc.to_be_bytes());
}

/// Encodes an RGBA8 buffer to a valid lossless PNG (stored DEFLATE blocks — ultra-fast in Wasm).
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
	let row_bytes = (width as usize) * 4;
	let mut raw = Vec::with_capacity((row_bytes + 1) * height as usize);
	for y in 0..height as usize {
		raw.push(0); // Filter: None
		raw.extend_from_slice(&rgba[y * row_bytes..(y + 1) * row_bytes]);
	}

	// Wrap raw scanlines in valid zlib stored blocks (max 65535 bytes each)
	let mut zlib = Vec::with_capacity(raw.len() + (raw.len() / 65535 + 2) * 5 + 6);
	zlib.push(0x78);
	zlib.push(0x01);
	let mut pos = 0;
	while pos < raw.len() {
		let chunk_len = (raw.len() - pos).min(65535);
		let is_final = pos + chunk_len >= raw.len();
		zlib.push(if is_final { 1 } else { 0 });
		let l = chunk_len as u16;
		zlib.extend_from_slice(&l.to_le_bytes());
		zlib.extend_from_slice(&(!l).to_le_bytes());
		zlib.extend_from_slice(&raw[pos..pos + chunk_len]);
		pos += chunk_len;
	}
	zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

	let mut png = Vec::with_capacity(zlib.len() + 64);
	png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
	let mut ihdr = [0u8; 13];
	ihdr[0..4].copy_from_slice(&width.to_be_bytes());
	ihdr[4..8].copy_from_slice(&height.to_be_bytes());
	ihdr[8] = 8; // bit depth
	ihdr[9] = 6; // RGBA
	push_png_chunk(&mut png, b"IHDR", &ihdr);
	push_png_chunk(&mut png, b"IDAT", &zlib);
	push_png_chunk(&mut png, b"IEND", &[]);
	png
}

pub fn base64_encode(bytes: &[u8]) -> String {
	const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
	let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
	for chunk in bytes.chunks(3) {
		let b0 = chunk[0] as u32;
		let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
		let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
		let n = (b0 << 16) | (b1 << 8) | b2;
		out.push(TBL[((n >> 18) & 63) as usize] as char);
		out.push(TBL[((n >> 12) & 63) as usize] as char);
		out.push(if chunk.len() > 1 { TBL[((n >> 6) & 63) as usize] as char } else { '=' });
		out.push(if chunk.len() > 2 { TBL[(n & 63) as usize] as char } else { '=' });
	}
	out
}

pub fn export_png_data_uri(doc: &Document) -> String {
	let png = encode_png(doc.width, doc.height, &doc.composite);
	format!("data:image/png;base64,{}", base64_encode(&png))
}

fn xml_escape(s: &str) -> String {
	s.replace('&', "&amp;")
		.replace('<', "&lt;")
		.replace('>', "&gt;")
		.replace('"', "&quot;")
}

/// Exports a crisp, standalone SVG containing the composited raster artwork as an embedded PNG
/// PLUS live crisp SVG `<text>` elements for all visible Type layers!
pub fn export_svg(doc: &Document) -> String {
	let data_uri = export_png_data_uri(doc);
	let mut svg = String::with_capacity(data_uri.len() + 2048);
	svg.push_str(&format!(
		"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">\n",
		doc.width, doc.height, doc.width, doc.height
	));
	svg.push_str(&format!(
		"  <image href=\"{}\" width=\"{}\" height=\"{}\" />\n",
		data_uri, doc.width, doc.height
	));
	for (i, layer) in doc.layers.iter().enumerate() {
		if !layer.visible { continue; }
		if let LayerKind::Type(t) = &layer.kind {
			let col = crate::compositor::adjusted_type_color(doc, i, t.color);
			let fam = FONT_FAMILIES.get(t.font_index).copied().unwrap_or("sans-serif");
			let weight = if t.bold { "700" } else { "400" };
			let style = if t.italic { "italic" } else { "normal" };
			svg.push_str(&format!(
				"  <text x=\"{:.1}\" y=\"{:.1}\" font-family=\"{}\" font-size=\"{:.1}\" font-weight=\"{}\" font-style=\"{}\" fill=\"{}\" opacity=\"{:.2}\">{}</text>\n",
				t.x + layer.offset_x as f32,
				t.y + layer.offset_y as f32,
				xml_escape(fam),
				t.size,
				weight,
				style,
				col.to_hex(),
				layer.opacity,
				xml_escape(&t.text)
			));
		}
		if let LayerKind::Shape(s) = &layer.kind {
			if s.kind == ShapeKind::CustomPath && s.points.len() >= 2 {
				let mut d = format!("M {:.1} {:.1}", s.points[0].0, s.points[0].1);
				for &(px, py) in &s.points[1..] {
					d.push_str(&format!(" L {:.1} {:.1}", px, py));
				}
				if s.closed { d.push_str(" Z"); }
				svg.push_str(&format!("  <!-- Vector Path: {} d=\"{}\" -->\n", xml_escape(&layer.name), d));
			}
		}
	}
	svg.push_str("</svg>\n");
	svg
}

/// Exports lossless ASCII PPM (P3) text format (can be opened by GIMP, ImageMagick, Photoshop plugins, or re-opened in PhotoCraft!).
pub fn export_ppm_p3(doc: &Document) -> String {
	let mut out = String::with_capacity((doc.width * doc.height) as usize * 12 + 64);
	out.push_str(&format!("P3\n{} {}\n255\n", doc.width, doc.height));
	for y in 0..doc.height {
		for x in 0..doc.width {
			let i = ((y * doc.width + x) * 4) as usize;
			let a = doc.composite[i + 3] as f32 / 255.0;
			let r = (doc.composite[i] as f32 * a + 255.0 * (1.0 - a)) as u8;
			let g = (doc.composite[i + 1] as f32 * a + 255.0 * (1.0 - a)) as u8;
			let b = (doc.composite[i + 2] as f32 * a + 255.0 * (1.0 - a)) as u8;
			out.push_str(&format!("{r} {g} {b} "));
		}
		out.push('\n');
	}
	out
}
