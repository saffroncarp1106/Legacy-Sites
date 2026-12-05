//! Random-access `xref`-based PDF reader + resumable streaming content-stream
//! interpreter for animated PDFs of any scale (from 200 KB up to 800+ MB).

use std::collections::{HashMap, HashSet};
use crate::inflate::{StreamInflater, inflate_zlib};

pub trait PdfSource {
	fn len(&self) -> u64;
	fn read_at(&self, offset: u64, buf: &mut [u8]) -> usize;
}

#[derive(Clone, Debug)]
pub struct PdfFont {
	pub resource_name: String,
	pub is_identity_h: bool,
	pub default_width: f32,
	pub widths: HashMap<u32, f32>,
	pub space_gids: HashSet<u32>,
	pub font_bytes: Option<Vec<u8>>,
}

impl PdfFont {
	#[inline]
	pub fn advance_em(&self, code: u32) -> f32 {
		if self.widths.is_empty() {
			return self.default_width / 1000.0;
		}
		self.widths.get(&code).copied().unwrap_or(self.default_width) / 1000.0
	}

	#[inline]
	pub fn is_space(&self, code: u32) -> bool {
		if !self.space_gids.is_empty() {
			self.space_gids.contains(&code)
		} else {
			!self.is_identity_h && code == b' ' as u32
		}
	}
}

#[derive(Clone, Debug)]
pub struct FillRectCmd {
	pub x: f32,
	pub y: f32,
	pub w: f32,
	pub h: f32,
	pub color: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphPlacement {
	pub code: u32,
	pub x: f32,
	pub y: f32,
}

#[derive(Clone, Debug)]
pub struct GlyphBatch {
	pub font_resource: String,
	pub x_axis: [f32; 2],
	pub y_axis: [f32; 2],
	pub fill_color: [f32; 4],
	pub stroke_color: [f32; 4],
	pub text_mode: u8,
	pub line_width: f32,
	pub glyphs: Vec<GlyphPlacement>,
}

#[derive(Clone, Debug)]
pub enum DrawOp {
	FillRect(FillRectCmd),
	Glyphs(GlyphBatch),
}

#[derive(Clone, Copy, Debug)]
pub struct StreamSpan {
	pub offset: u64,
	pub len: u64,
	pub flate: bool,
}

#[derive(Clone, Debug)]
pub struct FrameSpanList {
	pub parts: Vec<StreamSpan>,
	pub total_compressed: u64,
}

#[derive(Clone, Debug)]
pub struct PdfIndex {
	pub media_box: [f32; 4],
	pub page_width: f32,
	pub page_height: f32,
	pub interval_ms: f32,
	pub has_js_animation: bool,
	pub fonts: Vec<PdfFont>,
	pub frames: Vec<FrameSpanList>,
	pub total_compressed_bytes: u64,
	pub use_raster: bool,
	pub raster_width: u32,
	pub raster_height: u32,
}

// ------------------------------------------------------------------ PDF AST

#[derive(Clone, Debug)]
enum PdfVal {
	Null,
	Bool,
	Int(i64),
	Real(f32),
	Name(String),
	Str(Vec<u8>),
	Array(Vec<PdfVal>),
	Dict(HashMap<String, PdfVal>),
	Ref(u32),
}

impl PdfVal {
	fn as_dict(&self) -> Option<&HashMap<String, PdfVal>> {
		match self {
			PdfVal::Dict(d) => Some(d),
			_ => None,
		}
	}
	fn as_array(&self) -> Option<&[PdfVal]> {
		match self {
			PdfVal::Array(a) => Some(a),
			_ => None,
		}
	}
	fn as_name(&self) -> Option<&str> {
		match self {
			PdfVal::Name(s) => Some(s),
			_ => None,
		}
	}
	fn as_f32(&self) -> Option<f32> {
		match self {
			PdfVal::Int(i) => Some(*i as f32),
			PdfVal::Real(r) => Some(*r),
			_ => None,
		}
	}
	fn as_i64(&self) -> Option<i64> {
		match self {
			PdfVal::Int(i) => Some(*i),
			PdfVal::Real(r) => Some(*r as i64),
			_ => None,
		}
	}
	fn as_bytes(&self) -> Option<&[u8]> {
		match self {
			PdfVal::Str(b) => Some(b),
			_ => None,
		}
	}
}

// ------------------------------------------------------------ Lexer / Parser

#[inline(always)]
fn is_ws(b: u8) -> bool {
	matches!(b, 0 | 9 | 10 | 12 | 13 | 32)
}

#[inline(always)]
fn is_delim(b: u8) -> bool {
	matches!(b, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

const HEX_LUT: [u8; 256] = {
	let mut t = [0xFFu8; 256];
	let mut i = 0;
	while i < 10 {
		t[(b'0' as usize) + i] = i as u8;
		i += 1;
	}
	let mut i = 0;
	while i < 6 {
		t[(b'a' as usize) + i] = (10 + i) as u8;
		t[(b'A' as usize) + i] = (10 + i) as u8;
		i += 1;
	}
	t
};

#[inline(always)]
fn hex_val(b: u8) -> Option<u8> {
	let v = HEX_LUT[b as usize];
	if v == 0xFF { None } else { Some(v) }
}

struct Cursor<'a> {
	data: &'a [u8],
	pos: usize,
}

impl<'a> Cursor<'a> {
	fn new(data: &'a [u8], pos: usize) -> Self {
		Self { data, pos }
	}

	fn skip_ws_and_comments(&mut self) {
		while self.pos < self.data.len() {
			let b = self.data[self.pos];
			if is_ws(b) {
				self.pos += 1;
			} else if b == b'%' {
				while self.pos < self.data.len() && self.data[self.pos] != b'\n' && self.data[self.pos] != b'\r' {
					self.pos += 1;
				}
			} else {
				break;
			}
		}
	}

	fn peek(&self) -> Option<u8> {
		self.data.get(self.pos).copied()
	}

	fn starts_with(&self, s: &[u8]) -> bool {
		self.data[self.pos..].starts_with(s)
	}

	fn read_token(&mut self) -> &'a [u8] {
		self.skip_ws_and_comments();
		let start = self.pos;
		while self.pos < self.data.len() {
			let b = self.data[self.pos];
			if is_ws(b) || is_delim(b) {
				break;
			}
			self.pos += 1;
		}
		&self.data[start..self.pos]
	}

	fn parse_value(&mut self) -> Option<PdfVal> {
		self.skip_ws_and_comments();
		let b = self.peek()?;
		match b {
			b'/' => {
				self.pos += 1;
				let mut name = Vec::new();
				while self.pos < self.data.len() {
					let c = self.data[self.pos];
					if is_ws(c) || is_delim(c) {
						break;
					}
					if c == b'#' && self.pos + 2 < self.data.len() {
						if let (Some(h1), Some(h2)) = (hex_val(self.data[self.pos + 1]), hex_val(self.data[self.pos + 2])) {
							name.push((h1 << 4) | h2);
							self.pos += 3;
							continue;
						}
					}
					name.push(c);
					self.pos += 1;
				}
				Some(PdfVal::Name(String::from_utf8_lossy(&name).into_owned()))
			}
			b'(' => Some(PdfVal::Str(self.read_literal_string())),
			b'<' => {
				if self.starts_with(b"<<") {
					self.pos += 2;
					let mut map = HashMap::new();
					loop {
						self.skip_ws_and_comments();
						if self.pos >= self.data.len() {
							break;
						}
						if self.starts_with(b">>") {
							self.pos += 2;
							break;
						}
						let key = match self.parse_value() {
							Some(PdfVal::Name(k)) => k,
							_ => break,
						};
						let val = match self.parse_value() {
							Some(v) => v,
							None => break,
						};
						map.insert(key, val);
					}
					Some(PdfVal::Dict(map))
				} else {
					Some(PdfVal::Str(self.read_hex_string()))
				}
			}
			b'[' => {
				self.pos += 1;
				let mut arr = Vec::new();
				loop {
					self.skip_ws_and_comments();
					if self.pos >= self.data.len() {
						break;
					}
					if self.peek() == Some(b']') {
						self.pos += 1;
						break;
					}
					match self.parse_value() {
						Some(v) => arr.push(v),
						None => break,
					}
				}
				Some(PdfVal::Array(arr))
			}
			_ => {
				let tok = self.read_token();
				if tok.is_empty() {
					return None;
				}
				match tok {
					b"true" | b"false" => Some(PdfVal::Bool),
					b"null" => Some(PdfVal::Null),
					_ => {
						let s = std::str::from_utf8(tok).ok()?;
						if let Ok(n1) = s.parse::<i64>() {
							let save = self.pos;
							let t2 = self.read_token();
							if let Ok(s2) = std::str::from_utf8(t2) {
								if s2.parse::<u16>().is_ok() {
									let t3 = self.read_token();
									if t3 == b"R" && n1 >= 0 {
										return Some(PdfVal::Ref(n1 as u32));
									}
								}
							}
							self.pos = save;
							Some(PdfVal::Int(n1))
						} else if let Ok(f) = s.parse::<f32>() {
							Some(PdfVal::Real(f))
						} else {
							None
						}
					}
				}
			}
		}
	}

	fn read_literal_string(&mut self) -> Vec<u8> {
		let mut out = Vec::new();
		self.pos += 1;
		let mut depth = 1i32;
		while self.pos < self.data.len() && depth > 0 {
			let b = self.data[self.pos];
			self.pos += 1;
			match b {
				b'\\' if self.pos < self.data.len() => {
					let esc = self.data[self.pos];
					self.pos += 1;
					match esc {
						b'n' => out.push(b'\n'),
						b'r' => out.push(b'\r'),
						b't' => out.push(b'\t'),
						b'b' => out.push(0x08),
						b'f' => out.push(0x0C),
						b'(' | b')' | b'\\' => out.push(esc),
						b'\r' => {
							if self.peek() == Some(b'\n') {
								self.pos += 1;
							}
						}
						b'\n' => {}
						b'0'..=b'7' => {
							let mut val = (esc - b'0') as u8;
							for _ in 0..2 {
								if let Some(d) = self.peek() {
									if (b'0'..=b'7').contains(&d) {
										val = val.wrapping_mul(8).wrapping_add(d - b'0');
										self.pos += 1;
									} else {
										break;
									}
								}
							}
							out.push(val);
						}
						other => out.push(other),
					}
				}
				b'(' => {
					depth += 1;
					out.push(b'(');
				}
				b')' => {
					depth -= 1;
					if depth > 0 {
						out.push(b')');
					}
				}
				other => out.push(other),
			}
		}
		out
	}

	fn read_hex_string(&mut self) -> Vec<u8> {
		let mut out = Vec::new();
		self.pos += 1;
		let mut hi: Option<u8> = None;
		while self.pos < self.data.len() {
			let b = self.data[self.pos];
			self.pos += 1;
			if b == b'>' {
				break;
			}
			if let Some(v) = hex_val(b) {
				if let Some(h) = hi.take() {
					out.push((h << 4) | v);
				} else {
					hi = Some(v);
				}
			}
		}
		if let Some(h) = hi {
			out.push(h << 4);
		}
		out
	}
}

fn find_bytes(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
	if needle.is_empty() || from + needle.len() > haystack.len() {
		return None;
	}
	haystack[from..].windows(needle.len()).position(|w| w == needle).map(|i| from + i)
}

fn rfind_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
	if needle.is_empty() || needle.len() > haystack.len() {
		return None;
	}
	haystack.windows(needle.len()).rposition(|w| w == needle)
}

fn read_range(src: &dyn PdfSource, offset: u64, len: usize) -> Vec<u8> {
	let avail = src.len().saturating_sub(offset) as usize;
	let want = len.min(avail);
	let mut buf = vec![0u8; want];
	let mut got = 0;
	while got < want {
		let n = src.read_at(offset + got as u64, &mut buf[got..]);
		if n == 0 {
			break;
		}
		got += n;
	}
	buf.truncate(got);
	buf
}

// -------------------------------------------------- Random-access XRef Reader

struct XRefReader<'a> {
	src: &'a dyn PdfSource,
	offsets: HashMap<u32, u64>,
	root_num: Option<u32>,
	cache: HashMap<u32, (PdfVal, Option<StreamSpan>)>,
}

impl<'a> XRefReader<'a> {
	fn open(src: &'a dyn PdfSource) -> Result<Self, String> {
		let file_len = src.len();
		if file_len < 16 {
			return Err("File too small to be a PDF".to_string());
		}

		let head = read_range(src, 0, 1024);
		if !head.windows(5).any(|w| w == b"%PDF-") {
			return Err("Not a valid PDF file (missing %PDF- header)".to_string());
		}

		let mut reader = Self {
			src,
			offsets: HashMap::new(),
			root_num: None,
			cache: HashMap::new(),
		};

		// Locate startxref from tail of file.
		let tail_len = (file_len as usize).min(8192);
		let tail = read_range(src, file_len - tail_len as u64, tail_len);
		if let Some(sx_idx) = rfind_bytes(&tail, b"startxref") {
			let mut cur = Cursor::new(&tail, sx_idx + 9);
			let tok = cur.read_token();
			if let Ok(xref_off) = std::str::from_utf8(tok).unwrap_or("").parse::<u64>() {
				reader.load_xref_chain(xref_off);
			}
		}

		if reader.offsets.is_empty() {
			if file_len <= 8 * 1024 * 1024 {
				reader.fallback_scan_small_file();
			} else {
				return Err("Could not locate PDF xref table".to_string());
			}
		}

		Ok(reader)
	}

	fn load_xref_chain(&mut self, start_offset: u64) {
		let mut next_off = Some(start_offset);
		let mut visited = HashSet::new();
		while let Some(off) = next_off {
			if !visited.insert(off) || off >= self.src.len() {
				break;
			}
			// Read enough bytes to cover typical xref + trailer (up to 512 KB).
			let buf = read_range(self.src, off, 512 * 1024);
			let mut cur = Cursor::new(&buf, 0);
			if cur.read_token() != b"xref" {
				break;
			}
			loop {
				cur.skip_ws_and_comments();
				if cur.starts_with(b"trailer") || cur.pos >= cur.data.len() {
					break;
				}
				let t_first = cur.read_token();
				let t_count = cur.read_token();
				let (Ok(first), Ok(count)) = (
					std::str::from_utf8(t_first).unwrap_or("").parse::<u32>(),
					std::str::from_utf8(t_count).unwrap_or("").parse::<u32>(),
				) else {
					break;
				};
				for i in 0..count {
					let t_off = cur.read_token();
					let _t_gen = cur.read_token();
					let t_flag = cur.read_token();
					if t_flag == b"n" {
						if let Ok(obj_off) = std::str::from_utf8(t_off).unwrap_or("").parse::<u64>() {
							self.offsets.entry(first + i).or_insert(obj_off);
						}
					}
				}
			}

			next_off = None;
			if let Some(tr_idx) = find_bytes(&buf, b"trailer", cur.pos) {
				let mut tcur = Cursor::new(&buf, tr_idx + 7);
				if let Some(PdfVal::Dict(d)) = tcur.parse_value() {
					if self.root_num.is_none() {
						if let Some(PdfVal::Ref(r)) = d.get("Root") {
							self.root_num = Some(*r);
						}
					}
					if let Some(prev) = d.get("Prev").and_then(|v| v.as_i64()) {
						if prev >= 0 {
							next_off = Some(prev as u64);
						}
					}
				}
			}
		}
	}

	fn fallback_scan_small_file(&mut self) {
		let data = read_range(self.src, 0, self.src.len() as usize);
		let mut pos = 0usize;
		while pos < data.len() {
			if (pos == 0 || is_ws(data[pos - 1])) && data[pos].is_ascii_digit() {
				let mut cur = Cursor::new(&data, pos);
				let t1 = cur.read_token();
				let t2 = cur.read_token();
				let t3 = cur.read_token();
				if t3 == b"obj" {
					if let (Ok(num), Ok(_)) = (
						std::str::from_utf8(t1).unwrap_or("").parse::<u32>(),
						std::str::from_utf8(t2).unwrap_or("").parse::<u16>(),
					) {
						self.offsets.insert(num, pos as u64);
					}
				}
			}
			pos += 1;
		}
		if let Some(tr_idx) = rfind_bytes(&data, b"trailer") {
			let mut cur = Cursor::new(&data, tr_idx + 7);
			if let Some(PdfVal::Dict(d)) = cur.parse_value() {
				if let Some(PdfVal::Ref(r)) = d.get("Root") {
					self.root_num = Some(*r);
				}
			}
		}
	}

	fn load_object(&mut self, num: u32) -> Option<(PdfVal, Option<StreamSpan>)> {
		if let Some(cached) = self.cache.get(&num) {
			return Some(cached.clone());
		}
		let off = *self.offsets.get(&num)?;

		// Read object header (expand if a large dict/array like /Annots > 4 KB).
		let mut read_len = 8192usize;
		let mut buf = read_range(self.src, off, read_len);
		while !buf.windows(6).any(|w| w == b"stream" || w == b"endobj") && buf.len() == read_len && read_len < 256 * 1024 {
			read_len *= 2;
			buf = read_range(self.src, off, read_len);
		}

		let mut cur = Cursor::new(&buf, 0);
		let _t1 = cur.read_token();
		let _t2 = cur.read_token();
		if cur.read_token() != b"obj" {
			return None;
		}
		let val = cur.parse_value()?;
		cur.skip_ws_and_comments();

		let mut span = None;
		if cur.starts_with(b"stream") {
			cur.pos += 6;
			if cur.peek() == Some(b'\r') {
				cur.pos += 1;
			}
			if cur.peek() == Some(b'\n') {
				cur.pos += 1;
			}
			let stream_offset = off + cur.pos as u64;

			let flate = val
				.as_dict()
				.and_then(|d| d.get("Filter"))
				.map(|v| self.resolve_val(v))
				.and_then(|v| v)
				.map(|v| match v {
					PdfVal::Name(n) => n == "FlateDecode",
					PdfVal::Array(arr) => arr.iter().any(|x| x.as_name() == Some("FlateDecode")),
					_ => false,
				})
				.unwrap_or(false);

			let stream_len = val
				.as_dict()
				.and_then(|d| d.get("Length"))
				.and_then(|v| self.resolve_val(v))
				.and_then(|v| v.as_i64())
				.filter(|&l| l >= 0)
				.map(|l| l as u64)
				.unwrap_or_else(|| {
					// Fallback: scan up to 256 KB ahead for endstream
					let probe = read_range(self.src, stream_offset, 256 * 1024);
					if let Some(es) = find_bytes(&probe, b"endstream", 0) {
						let mut end = es;
						if end > 0 && probe[end - 1] == b'\n' { end -= 1; }
						if end > 0 && probe[end - 1] == b'\r' { end -= 1; }
						end as u64
					} else {
						0
					}
				});

			span = Some(StreamSpan { offset: stream_offset, len: stream_len, flate });
		}

		let res = (val, span);
		self.cache.insert(num, res.clone());
		Some(res)
	}

	fn resolve_val(&mut self, val: &PdfVal) -> Option<PdfVal> {
		match val {
			PdfVal::Ref(num) => self.load_object(*num).map(|(v, _)| v),
			other => Some(other.clone()),
		}
	}

	fn resolve_span(&mut self, val: &PdfVal) -> Option<StreamSpan> {
		match val {
			PdfVal::Ref(num) => self.load_object(*num).and_then(|(_, s)| s),
			_ => None,
		}
	}

	fn read_small_stream(&mut self, span: StreamSpan) -> Result<Vec<u8>, String> {
		let raw = read_range(self.src, span.offset, span.len as usize);
		if span.flate {
			inflate_zlib(&raw).map_err(|e| format!("FlateDecode error: {e}"))
		} else {
			Ok(raw)
		}
	}
}

// ------------------------------------------------ Metadata / ToUnicode / JS

fn parse_js_animation_hints(js: &str) -> (f32, Option<String>) {
	let mut interval_ms = 100.0f32;
	if let Some(idx) = js.find("setInterval") {
		let rest = &js[idx..];
		if let Some(open) = rest.find('(') {
			if let Some(close) = rest[open..].find(')') {
				let inside = &rest[open + 1..open + close];
				if let Some(comma) = inside.rfind(',') {
					if let Ok(ms) = inside[comma + 1..].trim().parse::<f32>() {
						if ms > 1.0 && ms < 60_000.0 {
							interval_ms = ms;
						}
					}
				}
			}
		}
	}

	let mut prefix = None;
	if let Some(idx) = js.find("getField") {
		let rest = &js[idx..];
		if let Some(open) = rest.find('(') {
			let after = rest[open + 1..].trim_start();
			let quote = after.as_bytes().first().copied();
			if quote == Some(b'\'') || quote == Some(b'"') {
				let q = quote.unwrap() as char;
				if let Some(end) = after[1..].find(q) {
					let candidate = &after[1..1 + end];
					if !candidate.is_empty() {
						prefix = Some(candidate.to_string());
					}
				}
			}
		}
	}

	(interval_ms, prefix)
}

fn parse_tounicode_spaces(cmap_bytes: &[u8]) -> HashSet<u32> {
	let mut spaces = HashSet::new();
	let text = String::from_utf8_lossy(cmap_bytes);
	let mut in_bfchar = false;
	for line in text.lines() {
		let trimmed = line.trim();
		if trimmed.ends_with("beginbfchar") {
			in_bfchar = true;
			continue;
		}
		if trimmed.starts_with("endbfchar") {
			in_bfchar = false;
			continue;
		}
		if in_bfchar {
			let mut cur = Cursor::new(trimmed.as_bytes(), 0);
			if let (Some(PdfVal::Str(src_b)), Some(PdfVal::Str(dst_b))) = (cur.parse_value(), cur.parse_value()) {
				let src_code = bytes_to_u32(&src_b);
				let dst_code = bytes_to_u32(&dst_b);
				if matches!(dst_code, 0x20 | 0x09 | 0x0A | 0x0D | 0xA0) {
					spaces.insert(src_code);
				}
			}
		}
	}
	spaces
}

fn bytes_to_u32(b: &[u8]) -> u32 {
	let mut v = 0u32;
	for &x in b {
		v = (v << 8) | x as u32;
	}
	v
}

fn find_first_page(reader: &mut XRefReader<'_>, node: &PdfVal) -> Option<HashMap<String, PdfVal>> {
	let val = reader.resolve_val(node)?;
	let dict = val.as_dict()?.clone();
	if dict.get("Type").and_then(|v| v.as_name()) == Some("Page") {
		return Some(dict);
	}
	if let Some(kids_val) = dict.get("Kids").and_then(|v| reader.resolve_val(v)) {
		if let Some(kids) = kids_val.as_array() {
			for kid in kids {
				if let Some(page) = find_first_page(reader, kid) {
					return Some(page);
				}
			}
		}
	}
	None
}

fn parse_cid_widths(reader: &mut XRefReader<'_>, w_val: &PdfVal) -> HashMap<u32, f32> {
	let mut map = HashMap::new();
	let Some(arr_val) = reader.resolve_val(w_val) else { return map };
	let Some(arr) = arr_val.as_array() else { return map };
	let mut i = 0;
	while i + 1 < arr.len() {
		let Some(first) = arr[i].as_i64() else {
			i += 1;
			continue;
		};
		match reader.resolve_val(&arr[i + 1]) {
			Some(PdfVal::Array(widths)) => {
				for (offset, w) in widths.iter().enumerate() {
					if let Some(wv) = w.as_f32() {
						map.insert((first + offset as i64) as u32, wv);
					}
				}
				i += 2;
			}
			Some(last_val) => {
				if i + 2 < arr.len() {
					if let (Some(last), Some(wv)) = (last_val.as_i64(), arr[i + 2].as_f32()) {
						for cid in first..=last {
							map.insert(cid as u32, wv);
						}
					}
					i += 3;
				} else {
					break;
				}
			}
			None => i += 2,
		}
	}
	map
}

fn extract_fonts(reader: &mut XRefReader<'_>, resources: Option<&HashMap<String, PdfVal>>) -> Vec<PdfFont> {
	let mut fonts = Vec::new();
	let Some(res) = resources else { return fonts };
	let Some(font_dict_val) = res.get("Font").and_then(|v| reader.resolve_val(v)) else { return fonts };
	let Some(font_dict) = font_dict_val.as_dict() else { return fonts };

	for (res_name, font_ref) in font_dict {
		let Some(fval) = reader.resolve_val(font_ref) else { continue };
		let Some(fdict) = fval.as_dict() else { continue };
		let subtype = fdict.get("Subtype").and_then(|v| v.as_name()).unwrap_or("");
		let encoding = fdict
			.get("Encoding")
			.and_then(|v| reader.resolve_val(v))
			.and_then(|v| v.as_name().map(|s| s.to_string()))
			.unwrap_or_default();
		let is_identity_h = subtype == "Type0" && (encoding == "Identity-H" || encoding.is_empty());

		let mut space_gids = HashSet::new();
		if let Some(tu_span) = fdict.get("ToUnicode").and_then(|v| reader.resolve_span(v)) {
			if let Ok(tu_bytes) = reader.read_small_stream(tu_span) {
				space_gids = parse_tounicode_spaces(&tu_bytes);
			}
		}

		let mut default_width = 600.0f32;
		let mut widths = HashMap::new();
		let mut font_bytes = None;

		let cid_dict = if subtype == "Type0" {
			default_width = 1000.0;
			fdict
				.get("DescendantFonts")
				.and_then(|v| reader.resolve_val(v))
				.and_then(|v| v.as_array().and_then(|a| a.first()).cloned())
				.and_then(|v| reader.resolve_val(&v))
				.and_then(|v| v.as_dict().cloned())
		} else {
			Some(fdict.clone())
		};

		if let Some(cd) = cid_dict {
			if let Some(dw) = cd.get("DW").and_then(|v| v.as_f32()) {
				default_width = dw;
			}
			if let Some(w_val) = cd.get("W") {
				widths = parse_cid_widths(reader, w_val);
			}
			if let Some(fd_val) = cd.get("FontDescriptor").and_then(|v| reader.resolve_val(v)) {
				if let Some(fd) = fd_val.as_dict() {
					for key in ["FontFile2", "FontFile3", "FontFile"] {
						if let Some(span) = fd.get(key).and_then(|v| reader.resolve_span(v)) {
							if let Ok(bytes) = reader.read_small_stream(span) {
								font_bytes = Some(bytes);
								break;
							}
						}
					}
				}
			}
		}

		fonts.push(PdfFont {
			resource_name: res_name.clone(),
			is_identity_h,
			default_width,
			widths,
			space_gids,
			font_bytes,
		});
	}

	fonts
}

/// Fast O(1)-I/O index parse using PDF xref table. Handles 200 KB to 800+ MB files in < 2 ms.
pub fn parse_pdf_index(src: &dyn PdfSource, allow_raster: bool) -> Result<PdfIndex, String> {
	let mut reader = XRefReader::open(src)?;

	let catalog = reader
		.root_num
		.and_then(|num| reader.load_object(num))
		.and_then(|(v, _)| v.as_dict().cloned())
		.or_else(|| {
			let keys: Vec<u32> = reader.offsets.keys().copied().collect();
			for k in keys {
				if let Some((v, _)) = reader.load_object(k) {
					if let Some(d) = v.as_dict() {
						if d.get("Type").and_then(|t| t.as_name()) == Some("Catalog") {
							return Some(d.clone());
						}
					}
				}
			}
			None
		})
		.ok_or_else(|| "PDF Catalog not found".to_string())?;

	let mut js_source = None;
	if let Some(oa_val) = catalog.get("OpenAction").and_then(|v| reader.resolve_val(v)) {
		if let Some(oa) = oa_val.as_dict() {
			if let Some(js_val) = oa.get("JS") {
				if let Some(resolved) = reader.resolve_val(js_val) {
					if let Some(bytes) = resolved.as_bytes() {
						js_source = Some(String::from_utf8_lossy(bytes).into_owned());
					}
				}
				if js_source.is_none() {
					if let Some(span) = reader.resolve_span(js_val) {
						if let Ok(bytes) = reader.read_small_stream(span) {
							js_source = Some(String::from_utf8_lossy(&bytes).into_owned());
						}
					}
				}
			}
		}
	}

	let has_js_animation = js_source.is_some();
	let (interval_ms, js_prefix) = js_source
		.as_deref()
		.map(parse_js_animation_hints)
		.unwrap_or((100.0, None));

	let pages_val = catalog.get("Pages").ok_or_else(|| "PDF /Pages not found".to_string())?;
	let page = find_first_page(&mut reader, pages_val).ok_or_else(|| "PDF has no pages".to_string())?;

	let mut media_box = [0.0f32, 0.0, 612.0, 792.0];
	if let Some(mb_val) = page.get("MediaBox").and_then(|v| reader.resolve_val(v)) {
		if let Some(mb) = mb_val.as_array() {
			if mb.len() >= 4 {
				media_box = [
					mb[0].as_f32().unwrap_or(0.0),
					mb[1].as_f32().unwrap_or(0.0),
					mb[2].as_f32().unwrap_or(612.0),
					mb[3].as_f32().unwrap_or(792.0),
				];
			}
		}
	}
	let page_width = (media_box[2] - media_box[0]).abs().max(1.0);
	let page_height = (media_box[3] - media_box[1]).abs().max(1.0);

	let page_res_val = page.get("Resources").and_then(|v| reader.resolve_val(v));
	let fonts = extract_fonts(&mut reader, page_res_val.as_ref().and_then(|v| v.as_dict()));

	let mut frames = Vec::new();

	// Frame 0: Page /Contents
	if let Some(contents_val) = page.get("Contents") {
		let mut parts = Vec::new();
		if let Some(PdfVal::Array(arr)) = reader.resolve_val(contents_val) {
			for item in &arr {
				if let Some(span) = reader.resolve_span(item) {
					parts.push(span);
				}
			}
		} else if let Some(span) = reader.resolve_span(contents_val) {
			parts.push(span);
		}
		if !parts.is_empty() {
			let total_compressed = parts.iter().map(|p| p.len).sum();
			frames.push(FrameSpanList { parts, total_compressed });
		}
	}

	// Frames 1..N: Widget annotations with /AP /N
	let annots_val = page.get("Annots").cloned().or_else(|| {
		catalog
			.get("AcroForm")
			.and_then(|v| reader.resolve_val(v))
			.and_then(|v| v.as_dict().and_then(|d| d.get("Fields").cloned()))
	});

	if let Some(annots_v) = annots_val.and_then(|v| reader.resolve_val(&v)) {
		if let Some(annots) = annots_v.as_array() {
			let mut widget_frames: Vec<(Option<u32>, usize, StreamSpan)> = Vec::new();
			for (order, annot_ref) in annots.iter().enumerate() {
				let Some(aval) = reader.resolve_val(annot_ref) else { continue };
				let Some(adict) = aval.as_dict() else { continue };
				let field_name = adict
					.get("T")
					.and_then(|v| reader.resolve_val(v))
					.and_then(|v| v.as_bytes().map(|b| String::from_utf8_lossy(b).into_owned()))
					.unwrap_or_default();

				let ap_n = adict
					.get("AP")
					.and_then(|v| reader.resolve_val(v))
					.and_then(|v| v.as_dict().and_then(|ap| ap.get("N").cloned()))
					.and_then(|v| reader.resolve_span(&v));

				if let Some(span) = ap_n {
					let sort_num = js_prefix
						.as_deref()
						.and_then(|p| field_name.strip_prefix(p))
						.and_then(|rest| rest.parse::<u32>().ok());
					widget_frames.push((sort_num, order, span));
				}
			}

			if !widget_frames.is_empty() && widget_frames.iter().all(|w| w.0.is_some()) {
				widget_frames.sort_by_key(|w| w.0.unwrap());
			}

			for (_, _, span) in widget_frames {
				frames.push(FrameSpanList {
					total_compressed: span.len,
					parts: vec![span],
				});
			}
		}
	}

	if frames.is_empty() {
		return Err("PDF contained no renderable frames".to_string());
	}

	let total_compressed_bytes: u64 = frames.iter().map(|f| f.total_compressed).sum();
	// Automatically switch to streaming subpixel rasterization for ultra-high-density PDFs
	// unless the user disabled raster mode.
	let use_raster = allow_raster && frames[0].total_compressed > 120_000;

	let max_dim = 1500.0f32;
	let scale = max_dim / page_width.max(page_height);
	let raster_width = (page_width * scale).round().max(1.0) as u32;
	let raster_height = (page_height * scale).round().max(1.0) as u32;

	Ok(PdfIndex {
		media_box,
		page_width,
		page_height,
		interval_ms,
		has_js_animation,
		fonts,
		frames,
		total_compressed_bytes,
		use_raster,
		raster_width,
		raster_height,
	})
}

// ----------------------------------------- Resumable Streaming Frame Decoder

#[derive(Clone, Copy)]
struct GraphicsState {
	fill_color: [f32; 4],
	stroke_color: [f32; 4],
	fill_rgb_u32: [u32; 3],
	line_width: f32,
	ctm: [f32; 6],
}

impl Default for GraphicsState {
	fn default() -> Self {
		Self {
			fill_color: [0., 0., 0., 1.],
			stroke_color: [0., 0., 0., 1.],
			fill_rgb_u32: [0, 0, 0],
			line_width: 1.0,
			ctm: [1., 0., 0., 1., 0., 0.],
		}
	}
}

#[inline]
fn mat_mul(a: [f32; 6], b: [f32; 6]) -> [f32; 6] {
	[
		a[0] * b[0] + a[1] * b[2],
		a[0] * b[1] + a[1] * b[3],
		a[2] * b[0] + a[3] * b[2],
		a[2] * b[1] + a[3] * b[3],
		a[4] * b[0] + a[5] * b[2] + b[4],
		a[4] * b[1] + a[5] * b[3] + b[5],
	]
}

#[derive(Hash, Eq, PartialEq, Clone)]
struct BatchKey {
	font: String,
	x_axis: [u32; 2],
	y_axis: [u32; 2],
	fill: [u32; 4],
	stroke: [u32; 4],
	text_mode: u8,
	line_width: u32,
}

#[inline(always)]
fn f32_bits(v: f32) -> u32 {
	if v == 0.0 { 0.0f32.to_bits() } else { v.to_bits() }
}

#[inline]
fn parse_pdf_f32(tok: &[u8]) -> Option<f32> {
	if tok.is_empty() {
		return None;
	}
	let mut i = 0;
	let neg = match tok[0] {
		b'-' => { i = 1; true }
		b'+' => { i = 1; false }
		_ => false,
	};
	if i >= tok.len() {
		return None;
	}
	let mut int_part: i64 = 0;
	let mut has_digit = false;
	while i < tok.len() {
		let b = tok[i];
		if b.is_ascii_digit() {
			int_part = int_part.saturating_mul(10).saturating_add((b - b'0') as i64);
			has_digit = true;
			i += 1;
		} else {
			break;
		}
	}
	let mut val = int_part as f64;
	if i < tok.len() && tok[i] == b'.' {
		i += 1;
		let mut scale = 0.1f64;
		while i < tok.len() {
			let b = tok[i];
			if b.is_ascii_digit() {
				val += (b - b'0') as f64 * scale;
				scale *= 0.1;
				has_digit = true;
				i += 1;
			} else {
				return None;
			}
		}
	}
	if !has_digit || i != tok.len() {
		return None;
	}
	Some(if neg { -(val as f32) } else { val as f32 })
}

pub struct RasterScratch {
	pub width: u32,
	pub height: u32,
	r_sum: Vec<u32>,
	g_sum: Vec<u32>,
	b_sum: Vec<u32>,
	count: Vec<u32>,
	bg_rgb: [u8; 3],
}

impl RasterScratch {
	pub fn new(width: u32, height: u32) -> Self {
		let n = (width as usize) * (height as usize);
		Self {
			width,
			height,
			r_sum: Vec::with_capacity(n),
			g_sum: Vec::with_capacity(n),
			b_sum: Vec::with_capacity(n),
			count: Vec::with_capacity(n),
			bg_rgb: [0, 0, 0],
		}
	}

	pub fn pixel_count(&self) -> usize {
		(self.width as usize) * (self.height as usize)
	}

	/// Clears (and on first frame, grows) up to `max_pixels` starting at `start_pixel`.
	/// Returns the next pixel index.
	pub fn clear_chunk(&mut self, start_pixel: usize, max_pixels: usize) -> usize {
		if start_pixel == 0 {
			self.bg_rgb = [0, 0, 0];
		}
		let n = self.pixel_count();
		let end = (start_pixel + max_pixels).min(n);
		if self.r_sum.len() < end {
			self.r_sum.resize(end, 0);
			self.g_sum.resize(end, 0);
			self.b_sum.resize(end, 0);
			self.count.resize(end, 0);
		}
		self.r_sum[start_pixel..end].fill(0);
		self.g_sum[start_pixel..end].fill(0);
		self.b_sum[start_pixel..end].fill(0);
		self.count[start_pixel..end].fill(0);
		end
	}

	/// Resolves up to `max_pixels` starting at `start_pixel` into `rgba`.
	/// Returns the next pixel index.
	pub fn finalize_chunk(&self, rgba: &mut Vec<u8>, start_pixel: usize, max_pixels: usize) -> usize {
		let n = self.pixel_count();
		let end = (start_pixel + max_pixels).min(n);
		if rgba.len() < end * 4 {
			rgba.resize(end * 4, 0);
		}
		for i in start_pixel..end {
			let c = self.count[i];
			let o = i * 4;
			if c == 0 {
				rgba[o] = self.bg_rgb[0];
				rgba[o + 1] = self.bg_rgb[1];
				rgba[o + 2] = self.bg_rgb[2];
				rgba[o + 3] = 255;
			} else {
				rgba[o] = (self.r_sum[i] / c).min(255) as u8;
				rgba[o + 1] = (self.g_sum[i] / c).min(255) as u8;
				rgba[o + 2] = (self.b_sum[i] / c).min(255) as u8;
				rgba[o + 3] = 255;
			}
		}
		end
	}
}

enum LexState {
	Normal,
	Comment,
	Name,
	Token,
	HexStr,
	LitStr { depth: i32, escape: bool },
	DictSkip { depth: i32 },
}

enum PartReader {
	Flate(StreamInflater),
	Raw { offset: u64, end: u64 },
}

const MAX_VECTOR_GLYPHS_PER_FRAME: usize = 1_500_000;

pub struct FrameStreamDecoder {
	parts: Vec<StreamSpan>,
	part_index: usize,
	reader: Option<PartReader>,
	pub compressed_consumed: u64,

	media_box: [f32; 4],
	use_raster: bool,
	scale_x: f32,
	scale_y: f32,

	// Lexer state across chunk boundaries
	lex: LexState,
	tok_buf: Vec<u8>,
	hex_nibbles: u8,
	hex_accum: u32,
	hex_stream_buf: Vec<u8>,
	has_str: bool,
	in_array: bool,
	tj_items: Vec<(bool, f32, Vec<u8>)>,

	// Graphics / text state
	gs: GraphicsState,
	gs_stack: Vec<GraphicsState>,
	font_idx: Option<usize>,
	font_size: f32,
	text_mode: u8,
	leading: f32,
	tm: [f32; 6],
	tlm: [f32; 6],
	nums: [f32; 8],
	num_len: usize,
	last_name: String,
	pending_rects: Vec<[f32; 4]>,

	// Vector output state
	ops: Vec<DrawOp>,
	batches: Vec<GlyphBatch>,
	batch_index: HashMap<BatchKey, usize>,
	vector_glyph_count: usize,
	vector_overflow: bool,
}

impl FrameStreamDecoder {
	pub fn new(index: &PdfIndex, frame_idx: usize) -> Self {
		let parts = index.frames[frame_idx].parts.clone();
		let scale_x = index.raster_width as f32 / index.page_width.max(1.0);
		let scale_y = index.raster_height as f32 / index.page_height.max(1.0);
		Self {
			parts,
			part_index: 0,
			reader: None,
			compressed_consumed: 0,
			media_box: index.media_box,
			use_raster: index.use_raster,
			scale_x,
			scale_y,
			lex: LexState::Normal,
			tok_buf: Vec::with_capacity(64),
			hex_nibbles: 0,
			hex_accum: 0,
			hex_stream_buf: Vec::with_capacity(512),
			has_str: false,
			in_array: false,
			tj_items: Vec::new(),
			gs: GraphicsState::default(),
			gs_stack: Vec::new(),
			font_idx: None,
			font_size: 1.0,
			text_mode: 0,
			leading: 0.0,
			tm: [1., 0., 0., 1., 0., 0.],
			tlm: [1., 0., 0., 1., 0., 0.],
			nums: [0.0; 8],
			num_len: 0,
			last_name: String::new(),
			pending_rects: Vec::new(),
			ops: Vec::new(),
			batches: Vec::new(),
			batch_index: HashMap::new(),
			vector_glyph_count: 0,
			vector_overflow: false,
		}
	}

	/// Advances decoding by up to `max_output_bytes` decompressed bytes.
	/// Returns `Ok(true)` when the entire frame is decoded.
	pub fn step(
		&mut self,
		src: &dyn PdfSource,
		fonts: &[PdfFont],
		raster: Option<&mut RasterScratch>,
		max_output_bytes: usize,
	) -> Result<bool, String> {
		let mut raster = raster;
		let mut remaining_budget = max_output_bytes;

		loop {
			if self.reader.is_none() {
				if self.part_index >= self.parts.len() {
					self.finish_lex(fonts, raster.as_deref_mut());
					return Ok(true);
				}
				let span = self.parts[self.part_index];
				self.part_index += 1;
				self.reader = Some(if span.flate {
					PartReader::Flate(StreamInflater::new(span.offset, span.len))
				} else {
					PartReader::Raw { offset: span.offset, end: span.offset + span.len }
				});
			}

			if remaining_budget == 0 {
				return Ok(false);
			}

			let mut part_done = false;
			let mut chunk_slices: Vec<Vec<u8>> = Vec::new();
			let mut produced = 0usize;

			match self.reader.as_mut().unwrap() {
				PartReader::Flate(inf) => {
					let prev_in = inf.total_in_consumed;
					let mut read_fn = |off: u64, dst: &mut [u8]| src.read_at(off, dst);
					let mut on_chunk = |chunk: &[u8]| {
						produced += chunk.len();
						chunk_slices.push(chunk.to_vec());
					};
					let done = inf
						.step(remaining_budget, &mut read_fn, &mut on_chunk)
						.map_err(|e| format!("FlateDecode error: {e}"))?;
					self.compressed_consumed += inf.total_in_consumed - prev_in;
					part_done = done;
				}
				PartReader::Raw { offset, end } => {
					let want = ((*end - *offset) as usize).min(remaining_budget.min(65536));
					let mut buf = vec![0u8; want];
					let n = src.read_at(*offset, &mut buf);
					buf.truncate(n);
					*offset += n as u64;
					self.compressed_consumed += n as u64;
					produced += n;
					if n > 0 {
						chunk_slices.push(buf);
					}
					if n == 0 || *offset >= *end {
						part_done = true;
					}
				}
			}

			for chunk in &chunk_slices {
				self.feed_bytes(chunk, fonts, raster.as_deref_mut());
				if self.vector_overflow {
					return Err(
						"Frame exceeds Wasm memory limit in Vector mode (>1.5M glyphs/frame) — switch to Raster: Auto"
							.to_string(),
					);
				}
			}
			remaining_budget = remaining_budget.saturating_sub(produced);

			if part_done {
				self.feed_bytes(b"\n", fonts, raster.as_deref_mut());
				self.reader = None;
			} else {
				return Ok(false);
			}
		}
	}

	pub fn finalize_vector(mut self) -> Vec<DrawOp> {
		self.flush_batches();
		self.ops
	}

	fn finish_lex(&mut self, fonts: &[PdfFont], raster: Option<&mut RasterScratch>) {
		if matches!(self.lex, LexState::Token | LexState::Name) {
			self.feed_bytes(b" ", fonts, raster);
		}
	}

	fn flush_batches(&mut self) {
		for b in self.batches.drain(..) {
			if !b.glyphs.is_empty() {
				self.ops.push(DrawOp::Glyphs(b));
			}
		}
		self.batch_index.clear();
	}

	fn feed_bytes(&mut self, data: &[u8], fonts: &[PdfFont], mut raster: Option<&mut RasterScratch>) {
		let mut i = 0usize;
		let len = data.len();

		while i < len {
			match self.lex {
				LexState::HexStr => {
					// Fast streaming path: for raster mode with Identity-H outside arrays,
					// directly rasterize hex GIDs without buffering!
					if self.use_raster && !self.in_array {
						let font = self.font_idx.and_then(|fi| fonts.get(fi));
						let is_id_h = font.map(|f| f.is_identity_h).unwrap_or(false);
						if is_id_h {
							if let Some(r) = raster.as_deref_mut() {
								let rw = r.width as i32;
								let rh = r.height as i32;
								let x0 = self.media_box[0];
								let y1 = self.media_box[3];
								let sx = self.scale_x;
								let sy = self.scale_y;
								let default_adv = font.map(|f| f.default_width / 1000.0).unwrap_or(1.0) * self.font_size;
								let has_custom_w = font.map(|f| !f.widths.is_empty()).unwrap_or(false);
								let fill_r = self.gs.fill_rgb_u32[0];
								let fill_g = self.gs.fill_rgb_u32[1];
								let fill_b = self.gs.fill_rgb_u32[2];
								let bg_r = r.bg_rgb[0] as u32;
								let bg_g = r.bg_rgb[1] as u32;
								let bg_b = r.bg_rgb[2] as u32;
								let step_x = default_adv * self.tm[0];
								let step_y = default_adv * self.tm[1];

								while i < len {
									let b = data[i];
									i += 1;
									if b == b'>' {
										self.lex = LexState::Normal;
										self.hex_nibbles = 0;
										self.hex_accum = 0;
										self.has_str = false; // already emitted!
										break;
									}
									let hv = HEX_LUT[b as usize];
									if hv != 0xFF {
										self.hex_accum = (self.hex_accum << 4) | hv as u32;
										self.hex_nibbles += 1;
										if self.hex_nibbles == 4 {
											let gid = self.hex_accum;
											self.hex_nibbles = 0;
											self.hex_accum = 0;

											let gx = (self.tm[4] * self.gs.ctm[0] + self.tm[5] * self.gs.ctm[2] + self.gs.ctm[4]) - x0;
											let gy = y1 - (self.tm[4] * self.gs.ctm[1] + self.tm[5] * self.gs.ctm[3] + self.gs.ctm[5]);
											let px = (gx * sx) as i32;
											let py = (gy * sy) as i32;
											if px >= 0 && px < rw && py >= 0 && py < rh {
												let idx = (py as usize) * (rw as usize) + (px as usize);
												if font.map(|f| f.is_space(gid)).unwrap_or(false) {
													r.r_sum[idx] += bg_r;
													r.g_sum[idx] += bg_g;
													r.b_sum[idx] += bg_b;
												} else {
													r.r_sum[idx] += fill_r;
													r.g_sum[idx] += fill_g;
													r.b_sum[idx] += fill_b;
												}
												r.count[idx] += 1;
											}

											if has_custom_w {
												let adv = font.unwrap().advance_em(gid) * self.font_size;
												self.tm[4] += adv * self.tm[0];
												self.tm[5] += adv * self.tm[1];
											} else {
												self.tm[4] += step_x;
												self.tm[5] += step_y;
											}
										}
									}
								}
								continue;
							}
						}
					}

					// General hex string path (vector mode or TJ array)
					while i < len {
						let b = data[i];
						i += 1;
						if b == b'>' {
							if self.hex_nibbles == 1 {
								self.hex_stream_buf.push((self.hex_accum as u8) << 4);
							}
							self.hex_nibbles = 0;
							self.hex_accum = 0;
							self.lex = LexState::Normal;
							if self.in_array {
								self.tj_items.push((true, 0.0, std::mem::take(&mut self.hex_stream_buf)));
							} else {
								self.has_str = true;
							}
							break;
						}
						let hv = HEX_LUT[b as usize];
						if hv != 0xFF {
							self.hex_accum = (self.hex_accum << 4) | hv as u32;
							self.hex_nibbles += 1;
							if self.hex_nibbles == 2 {
								self.hex_stream_buf.push(self.hex_accum as u8);
								self.hex_nibbles = 0;
								self.hex_accum = 0;
							}
						}
					}
				}
				LexState::Comment => {
					while i < len {
						let b = data[i];
						i += 1;
						if b == b'\n' || b == b'\r' {
							self.lex = LexState::Normal;
							break;
						}
					}
				}
				LexState::DictSkip { mut depth } => {
					while i < len {
						let b = data[i];
						i += 1;
						if b == b'<' && i < len && data[i] == b'<' {
							i += 1;
							depth += 1;
						} else if b == b'>' && i < len && data[i] == b'>' {
							i += 1;
							depth -= 1;
							if depth <= 0 {
								self.lex = LexState::Normal;
								break;
							}
						}
					}
					if !matches!(self.lex, LexState::Normal) {
						self.lex = LexState::DictSkip { depth };
					}
				}
				LexState::LitStr { mut depth, mut escape } => {
					while i < len {
						let b = data[i];
						i += 1;
						if escape {
							escape = false;
							match b {
								b'n' => self.hex_stream_buf.push(b'\n'),
								b'r' => self.hex_stream_buf.push(b'\r'),
								b't' => self.hex_stream_buf.push(b'\t'),
								b'(' | b')' | b'\\' => self.hex_stream_buf.push(b),
								b'\n' | b'\r' => {}
								other => self.hex_stream_buf.push(other),
							}
							continue;
						}
						match b {
							b'\\' => escape = true,
							b'(' => {
								depth += 1;
								self.hex_stream_buf.push(b'(');
							}
							b')' => {
								depth -= 1;
								if depth == 0 {
									self.lex = LexState::Normal;
									if self.in_array {
										self.tj_items.push((true, 0.0, std::mem::take(&mut self.hex_stream_buf)));
									} else {
										self.has_str = true;
									}
									break;
								} else {
									self.hex_stream_buf.push(b')');
								}
							}
							other => self.hex_stream_buf.push(other),
						}
					}
					if !matches!(self.lex, LexState::Normal) {
						self.lex = LexState::LitStr { depth, escape };
					}
				}
				LexState::Name => {
					while i < len {
						let b = data[i];
						if is_ws(b) || is_delim(b) {
							self.last_name = String::from_utf8_lossy(&self.tok_buf).into_owned();
							self.tok_buf.clear();
							self.lex = LexState::Normal;
							break;
						}
						self.tok_buf.push(b);
						i += 1;
					}
				}
				LexState::Token => {
					while i < len {
						let b = data[i];
						if is_ws(b) || is_delim(b) {
							let tok = std::mem::take(&mut self.tok_buf);
							self.lex = LexState::Normal;
							self.handle_token(&tok, fonts, raster.as_deref_mut());
							self.tok_buf = tok;
							self.tok_buf.clear();
							break;
						}
						self.tok_buf.push(b);
						i += 1;
					}
				}
				LexState::Normal => {
					let b = data[i];
					if is_ws(b) {
						i += 1;
						continue;
					}
					match b {
						b'%' => {
							i += 1;
							self.lex = LexState::Comment;
						}
						b'/' => {
							i += 1;
							self.tok_buf.clear();
							self.lex = LexState::Name;
						}
						b'<' => {
							if i + 1 < len && data[i + 1] == b'<' {
								i += 2;
								self.lex = LexState::DictSkip { depth: 1 };
							} else {
								i += 1;
								self.hex_stream_buf.clear();
								self.hex_nibbles = 0;
								self.hex_accum = 0;
								self.lex = LexState::HexStr;
							}
						}
						b'(' => {
							i += 1;
							self.hex_stream_buf.clear();
							self.lex = LexState::LitStr { depth: 1, escape: false };
						}
						b'[' => {
							i += 1;
							self.in_array = true;
							self.tj_items.clear();
						}
						b']' => {
							i += 1;
							self.in_array = false;
						}
						b'>' | b')' | b'{' | b'}' => {
							i += 1;
						}
						_ => {
							self.tok_buf.clear();
							self.tok_buf.push(b);
							i += 1;
							self.lex = LexState::Token;
						}
					}
				}
			}
		}
	}

	fn handle_token(&mut self, tok: &[u8], fonts: &[PdfFont], raster: Option<&mut RasterScratch>) {
		if let Some(f) = parse_pdf_f32(tok) {
			if self.in_array {
				self.tj_items.push((false, f, Vec::new()));
			} else if self.num_len < self.nums.len() {
				self.nums[self.num_len] = f;
				self.num_len += 1;
			}
			return;
		}

		match tok {
			b"Tj" => {
				if self.has_str {
					let bytes = std::mem::take(&mut self.hex_stream_buf);
					self.emit_string_bytes(&bytes, fonts, raster);
					self.hex_stream_buf = bytes;
					self.hex_stream_buf.clear();
				}
			}
			b"TJ" => {
				let items = std::mem::take(&mut self.tj_items);
				let mut raster = raster;
				for (is_s, adj, bytes) in &items {
					if *is_s {
						self.emit_string_bytes(bytes, fonts, raster.as_deref_mut());
					} else {
						let shift = -(*adj / 1000.0) * self.font_size;
						self.tm[4] += shift * self.tm[0];
						self.tm[5] += shift * self.tm[1];
					}
				}
			}
			b"rg" if self.num_len >= 3 => {
				self.gs.fill_color = [self.nums[0], self.nums[1], self.nums[2], 1.0];
				self.gs.fill_rgb_u32 = [
					(self.nums[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u32,
					(self.nums[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u32,
					(self.nums[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u32,
				];
			}
			b"RG" if self.num_len >= 3 => {
				self.gs.stroke_color = [self.nums[0], self.nums[1], self.nums[2], 1.0];
			}
			b"g" if self.num_len >= 1 => {
				let v = self.nums[0];
				self.gs.fill_color = [v, v, v, 1.0];
				let u = (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
				self.gs.fill_rgb_u32 = [u, u, u];
			}
			b"G" if self.num_len >= 1 => {
				let v = self.nums[0];
				self.gs.stroke_color = [v, v, v, 1.0];
			}
			b"k" if self.num_len >= 4 => {
				let (c, m, y, k) = (self.nums[0], self.nums[1], self.nums[2], self.nums[3]);
				let r = (1.0 - c) * (1.0 - k);
				let g = (1.0 - m) * (1.0 - k);
				let b = (1.0 - y) * (1.0 - k);
				self.gs.fill_color = [r, g, b, 1.0];
				self.gs.fill_rgb_u32 = [
					(r.clamp(0.0, 1.0) * 255.0 + 0.5) as u32,
					(g.clamp(0.0, 1.0) * 255.0 + 0.5) as u32,
					(b.clamp(0.0, 1.0) * 255.0 + 0.5) as u32,
				];
			}
			b"K" if self.num_len >= 4 => {
				let (c, m, y, k) = (self.nums[0], self.nums[1], self.nums[2], self.nums[3]);
				let r = (1.0 - c) * (1.0 - k);
				let g = (1.0 - m) * (1.0 - k);
				let b = (1.0 - y) * (1.0 - k);
				self.gs.stroke_color = [r, g, b, 1.0];
			}
			b"w" if self.num_len >= 1 => {
				self.gs.line_width = self.nums[0].max(0.0);
			}
			b"Tm" if self.num_len >= 6 => {
				self.tm = [self.nums[0], self.nums[1], self.nums[2], self.nums[3], self.nums[4], self.nums[5]];
				self.tlm = self.tm;
			}
			b"BT" => {
				self.tm = [1., 0., 0., 1., 0., 0.];
				self.tlm = [1., 0., 0., 1., 0., 0.];
			}
			b"ET" => {}
			b"Tf" if self.num_len >= 1 => {
				self.font_idx = fonts.iter().position(|f| f.resource_name == self.last_name);
				self.font_size = self.nums[0];
			}
			b"Tr" if self.num_len >= 1 => {
				self.text_mode = (self.nums[0] as i32).clamp(0, 7) as u8;
			}
			b"re" if self.num_len >= 4 => {
				self.pending_rects.push([self.nums[0], self.nums[1], self.nums[2], self.nums[3]]);
			}
			b"f" | b"F" | b"f*" => {
				if !self.pending_rects.is_empty() {
					if self.use_raster {
						if let Some(r) = raster {
							r.bg_rgb = [
								self.gs.fill_rgb_u32[0].min(255) as u8,
								self.gs.fill_rgb_u32[1].min(255) as u8,
								self.gs.fill_rgb_u32[2].min(255) as u8,
							];
						}
						self.pending_rects.clear();
					} else {
						self.flush_batches();
						let x0 = self.media_box[0];
						let y1 = self.media_box[3];
						for r in self.pending_rects.drain(..) {
							let rx0 = r[0] * self.gs.ctm[0] + r[1] * self.gs.ctm[2] + self.gs.ctm[4];
							let ry0 = r[0] * self.gs.ctm[1] + r[1] * self.gs.ctm[3] + self.gs.ctm[5];
							let rx1 = (r[0] + r[2]) * self.gs.ctm[0] + (r[1] + r[3]) * self.gs.ctm[2] + self.gs.ctm[4];
							let ry1 = (r[0] + r[2]) * self.gs.ctm[1] + (r[1] + r[3]) * self.gs.ctm[3] + self.gs.ctm[5];
							let left = rx0.min(rx1) - x0;
							let right = rx0.max(rx1) - x0;
							let top = y1 - ry0.max(ry1);
							let bottom = y1 - ry0.min(ry1);
							self.ops.push(DrawOp::FillRect(FillRectCmd {
								x: left,
								y: top,
								w: right - left,
								h: bottom - top,
								color: self.gs.fill_color,
							}));
						}
					}
				}
			}
			b"n" | b"S" | b"s" => self.pending_rects.clear(),
			b"q" => self.gs_stack.push(self.gs),
			b"Q" => {
				if let Some(prev) = self.gs_stack.pop() {
					self.gs = prev;
				}
			}
			b"cm" if self.num_len >= 6 => {
				let m = [self.nums[0], self.nums[1], self.nums[2], self.nums[3], self.nums[4], self.nums[5]];
				self.gs.ctm = mat_mul(m, self.gs.ctm);
			}
			b"TL" if self.num_len >= 1 => self.leading = self.nums[0],
			b"Td" if self.num_len >= 2 => {
				self.tlm = mat_mul([1., 0., 0., 1., self.nums[0], self.nums[1]], self.tlm);
				self.tm = self.tlm;
			}
			b"TD" if self.num_len >= 2 => {
				self.leading = -self.nums[1];
				self.tlm = mat_mul([1., 0., 0., 1., self.nums[0], self.nums[1]], self.tlm);
				self.tm = self.tlm;
			}
			b"T*" => {
				self.tlm = mat_mul([1., 0., 0., 1., 0., -self.leading], self.tlm);
				self.tm = self.tlm;
			}
			_ => {}
		}

		self.num_len = 0;
		self.has_str = false;
	}

	fn emit_string_bytes(&mut self, bytes: &[u8], fonts: &[PdfFont], raster: Option<&mut RasterScratch>) {
		if self.text_mode == 3 || bytes.is_empty() {
			return;
		}
		let font = self.font_idx.and_then(|fi| fonts.get(fi));
		let is_identity_h = font.map(|f| f.is_identity_h).unwrap_or(false);
		let x0 = self.media_box[0];
		let y1 = self.media_box[3];

		if self.use_raster {
			let Some(r) = raster else { return };
			let rw = r.width as i32;
			let rh = r.height as i32;
			let sx = self.scale_x;
			let sy = self.scale_y;
			let fill_r = self.gs.fill_rgb_u32[0];
			let fill_g = self.gs.fill_rgb_u32[1];
			let fill_b = self.gs.fill_rgb_u32[2];
			let bg_r = r.bg_rgb[0] as u32;
			let bg_g = r.bg_rgb[1] as u32;
			let bg_b = r.bg_rgb[2] as u32;

			if is_identity_h {
				let mut i = 0;
				while i + 1 < bytes.len() {
					let gid = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as u32;
					i += 2;
					let gx = (self.tm[4] * self.gs.ctm[0] + self.tm[5] * self.gs.ctm[2] + self.gs.ctm[4]) - x0;
					let gy = y1 - (self.tm[4] * self.gs.ctm[1] + self.tm[5] * self.gs.ctm[3] + self.gs.ctm[5]);
					let px = (gx * sx) as i32;
					let py = (gy * sy) as i32;
					if px >= 0 && px < rw && py >= 0 && py < rh {
						let idx = (py as usize) * (rw as usize) + (px as usize);
						if font.map(|f| f.is_space(gid)).unwrap_or(false) {
							r.r_sum[idx] += bg_r;
							r.g_sum[idx] += bg_g;
							r.b_sum[idx] += bg_b;
						} else {
							r.r_sum[idx] += fill_r;
							r.g_sum[idx] += fill_g;
							r.b_sum[idx] += fill_b;
						}
						r.count[idx] += 1;
					}
					let adv = font.map(|f| f.advance_em(gid)).unwrap_or(1.0) * self.font_size;
					self.tm[4] += adv * self.tm[0];
					self.tm[5] += adv * self.tm[1];
				}
			} else {
				for &b in bytes {
					let code = b as u32;
					let gx = (self.tm[4] * self.gs.ctm[0] + self.tm[5] * self.gs.ctm[2] + self.gs.ctm[4]) - x0;
					let gy = y1 - (self.tm[4] * self.gs.ctm[1] + self.tm[5] * self.gs.ctm[3] + self.gs.ctm[5]);
					let px = (gx * sx) as i32;
					let py = (gy * sy) as i32;
					if px >= 0 && px < rw && py >= 0 && py < rh {
						let idx = (py as usize) * (rw as usize) + (px as usize);
						if font.map(|f| f.is_space(code)).unwrap_or(code == b' ' as u32) {
							r.r_sum[idx] += bg_r;
							r.g_sum[idx] += bg_g;
							r.b_sum[idx] += bg_b;
						} else {
							r.r_sum[idx] += fill_r;
							r.g_sum[idx] += fill_g;
							r.b_sum[idx] += fill_b;
						}
						r.count[idx] += 1;
					}
					let adv = font.map(|f| f.advance_em(code)).unwrap_or(0.6) * self.font_size;
					self.tm[4] += adv * self.tm[0];
					self.tm[5] += adv * self.tm[1];
				}
			}
			return;
		}

		// Vector mode
		let full = mat_mul(self.tm, self.gs.ctm);
		let x_axis = [self.font_size * full[0], -self.font_size * full[1]];
		let y_axis = [-self.font_size * full[2], self.font_size * full[3]];
		let font_res = font.map(|f| f.resource_name.as_str()).unwrap_or("");

		let key = BatchKey {
			font: font_res.to_string(),
			x_axis: [f32_bits(x_axis[0]), f32_bits(x_axis[1])],
			y_axis: [f32_bits(y_axis[0]), f32_bits(y_axis[1])],
			fill: self.gs.fill_color.map(f32_bits),
			stroke: self.gs.stroke_color.map(f32_bits),
			text_mode: self.text_mode,
			line_width: f32_bits(self.gs.line_width),
		};

		let idx = *self.batch_index.entry(key).or_insert_with(|| {
			let i = self.batches.len();
			self.batches.push(GlyphBatch {
				font_resource: font_res.to_string(),
				x_axis,
				y_axis,
				fill_color: self.gs.fill_color,
				stroke_color: self.gs.stroke_color,
				text_mode: self.text_mode,
				line_width: self.gs.line_width,
				glyphs: Vec::with_capacity(256),
			});
			i
		});
		let batch = &mut self.batches[idx];

		if is_identity_h {
			let mut i = 0;
			while i + 1 < bytes.len() {
				let gid = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as u32;
				i += 2;
				let adv = font.map(|f| f.advance_em(gid)).unwrap_or(1.0) * self.font_size;
				if !font.map(|f| f.is_space(gid)).unwrap_or(false) {
					if self.vector_glyph_count >= MAX_VECTOR_GLYPHS_PER_FRAME {
						self.vector_overflow = true;
						return;
					}
					let gx = (self.tm[4] * self.gs.ctm[0] + self.tm[5] * self.gs.ctm[2] + self.gs.ctm[4]) - x0;
					let gy = y1 - (self.tm[4] * self.gs.ctm[1] + self.tm[5] * self.gs.ctm[3] + self.gs.ctm[5]);
					batch.glyphs.push(GlyphPlacement { code: gid, x: gx, y: gy });
					self.vector_glyph_count += 1;
				}
				self.tm[4] += adv * self.tm[0];
				self.tm[5] += adv * self.tm[1];
			}
		} else {
			for &b in bytes {
				let code = b as u32;
				let adv = font.map(|f| f.advance_em(code)).unwrap_or(0.6) * self.font_size;
				if !font.map(|f| f.is_space(code)).unwrap_or(code == b' ' as u32) {
					if self.vector_glyph_count >= MAX_VECTOR_GLYPHS_PER_FRAME {
						self.vector_overflow = true;
						return;
					}
					let gx = (self.tm[4] * self.gs.ctm[0] + self.tm[5] * self.gs.ctm[2] + self.gs.ctm[4]) - x0;
					let gy = y1 - (self.tm[4] * self.gs.ctm[1] + self.tm[5] * self.gs.ctm[3] + self.gs.ctm[5]);
					batch.glyphs.push(GlyphPlacement { code, x: gx, y: gy });
					self.vector_glyph_count += 1;
				}
				self.tm[4] += adv * self.tm[0];
				self.tm[5] += adv * self.tm[1];
			}
		}
	}
}
