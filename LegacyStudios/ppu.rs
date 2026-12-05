//! NES 2C02 PPU (Picture Processing Unit) — fast scanline renderer with
//! accurate Loopy scrolling and Sprite-0 Hit timing.

use crate::cartridge::{Cartridge, Mirroring};

pub const SCREEN_W: usize = 256;
pub const SCREEN_H: usize = 240;

/// Standard 2C02 NTSC NES master palette (RGBA8888).
pub const NES_PALETTE: [[u8; 4]; 64] = [
	[0x62, 0x62, 0x62, 0xFF], [0x00, 0x1F, 0xB2, 0xFF], [0x24, 0x04, 0xC8, 0xFF], [0x52, 0x00, 0xB2, 0xFF],
	[0x73, 0x00, 0x76, 0xFF], [0x80, 0x00, 0x24, 0xFF], [0x73, 0x0B, 0x00, 0xFF], [0x52, 0x28, 0x00, 0xFF],
	[0x24, 0x44, 0x00, 0xFF], [0x00, 0x57, 0x00, 0xFF], [0x00, 0x5C, 0x00, 0xFF], [0x00, 0x53, 0x24, 0xFF],
	[0x00, 0x3C, 0x76, 0xFF], [0x00, 0x00, 0x00, 0xFF], [0x00, 0x00, 0x00, 0xFF], [0x00, 0x00, 0x00, 0xFF],

	[0xAB, 0xAB, 0xAB, 0xFF], [0x0D, 0x57, 0xFF, 0xFF], [0x4B, 0x30, 0xFF, 0xFF], [0x8A, 0x13, 0xFF, 0xFF],
	[0xBC, 0x08, 0xD6, 0xFF], [0xD2, 0x12, 0x69, 0xFF], [0xC7, 0x2E, 0x00, 0xFF], [0x9D, 0x54, 0x00, 0xFF],
	[0x60, 0x7B, 0x00, 0xFF], [0x20, 0x98, 0x00, 0xFF], [0x00, 0xA3, 0x00, 0xFF], [0x00, 0x99, 0x42, 0xFF],
	[0x00, 0x7D, 0xB4, 0xFF], [0x00, 0x00, 0x00, 0xFF], [0x00, 0x00, 0x00, 0xFF], [0x00, 0x00, 0x00, 0xFF],

	[0xFF, 0xFF, 0xFF, 0xFF], [0x53, 0xAE, 0xFF, 0xFF], [0x90, 0x85, 0xFF, 0xFF], [0xD3, 0x65, 0xFF, 0xFF],
	[0xFF, 0x57, 0xFF, 0xFF], [0xFF, 0x5D, 0xCF, 0xFF], [0xFF, 0x77, 0x57, 0xFF], [0xFA, 0x9E, 0x00, 0xFF],
	[0xBD, 0xC7, 0x00, 0xFF], [0x7A, 0xE7, 0x00, 0xFF], [0x43, 0xF6, 0x11, 0xFF], [0x26, 0xEF, 0x7E, 0xFF],
	[0x2C, 0xD5, 0xF6, 0xFF], [0x4E, 0x4E, 0x4E, 0xFF], [0x00, 0x00, 0x00, 0xFF], [0x00, 0x00, 0x00, 0xFF],

	[0xFF, 0xFF, 0xFF, 0xFF], [0xB6, 0xE1, 0xFF, 0xFF], [0xCE, 0xD1, 0xFF, 0xFF], [0xE9, 0xC3, 0xFF, 0xFF],
	[0xFF, 0xBC, 0xFF, 0xFF], [0xFF, 0xBD, 0xF4, 0xFF], [0xFF, 0xC6, 0xC3, 0xFF], [0xFF, 0xD5, 0x9A, 0xFF],
	[0xE9, 0xE6, 0x81, 0xFF], [0xCE, 0xF4, 0x81, 0xFF], [0xB6, 0xFB, 0x9A, 0xFF], [0xA9, 0xFA, 0xC3, 0xFF],
	[0xA9, 0xF0, 0xF4, 0xFF], [0xB8, 0xB8, 0xB8, 0xFF], [0x00, 0x00, 0x00, 0xFF], [0x00, 0x00, 0x00, 0xFF],
];

#[derive(Clone)]
pub struct Ppu {
	pub ctrl: u8,
	pub mask: u8,
	pub status: u8,
	pub oam_addr: u8,

	// Loopy scroll / VRAM address registers
	pub v: u16,
	pub t: u16,
	pub fine_x: u8,
	pub w: bool,

	pub data_buf: u8,
	pub open_bus: u8,
	pub nmi_pending: bool,

	pub vram: [u8; 2048],
	pub palette: [u8; 32],
	pub oam: [u8; 256],

	pub frame: Vec<u8>,
}

impl Ppu {
	pub fn new() -> Self {
		Self {
			ctrl: 0,
			mask: 0,
			status: 0,
			oam_addr: 0,
			v: 0,
			t: 0,
			fine_x: 0,
			w: false,
			data_buf: 0,
			open_bus: 0,
			nmi_pending: false,
			vram: [0; 2048],
			palette: [0; 32],
			oam: [0; 256],
			frame: vec![0; SCREEN_W * SCREEN_H * 4],
		}
	}

	pub fn reset(&mut self) {
		self.ctrl = 0;
		self.mask = 0;
		self.status = 0;
		self.oam_addr = 0;
		self.v = 0;
		self.t = 0;
		self.fine_x = 0;
		self.w = false;
		self.data_buf = 0;
		self.open_bus = 0;
		self.nmi_pending = false;
		self.frame.fill(0);
		for chunk in self.frame.chunks_exact_mut(4) {
			chunk[3] = 0xFF;
		}
	}

	#[inline]
	pub fn rendering_enabled(&self) -> bool {
		(self.mask & 0x18) != 0
	}

	#[inline]
	fn mirror_vram_addr(addr: u16, mirroring: Mirroring) -> usize {
		let a = (addr - 0x2000) & 0x0FFF;
		let table = a / 0x0400;
		let offset = (a & 0x03FF) as usize;
		let mapped_table = match mirroring {
			Mirroring::Horizontal => match table {
				0 | 1 => 0,
				_ => 1,
			},
			Mirroring::Vertical => match table {
				0 | 2 => 0,
				_ => 1,
			},
			Mirroring::SingleScreenLower => 0,
			Mirroring::SingleScreenUpper => 1,
			Mirroring::FourScreen => (table & 1) as usize,
		};
		mapped_table * 0x0400 + offset
	}

	#[inline]
	fn mirror_palette_addr(addr: u16) -> usize {
		let a = (addr & 0x1F) as usize;
		match a {
			0x10 => 0x00,
			0x14 => 0x04,
			0x18 => 0x08,
			0x1C => 0x0C,
			_ => a,
		}
	}

	#[inline]
	fn read_ppu_mem(&self, addr: u16, cart: &Cartridge) -> u8 {
		let addr = addr & 0x3FFF;
		match addr {
			0x0000..=0x1FFF => cart.ppu_read(addr),
			0x2000..=0x3EFF => {
				let mirrored = 0x2000 | (addr & 0x0FFF);
				self.vram[Self::mirror_vram_addr(mirrored, cart.mirroring)]
			}
			0x3F00..=0x3FFF => self.palette[Self::mirror_palette_addr(addr)],
			_ => 0,
		}
	}

	#[inline]
	fn write_ppu_mem(&mut self, addr: u16, val: u8, cart: &mut Cartridge) {
		let addr = addr & 0x3FFF;
		match addr {
			0x0000..=0x1FFF => cart.ppu_write(addr, val),
			0x2000..=0x3EFF => {
				let mirrored = 0x2000 | (addr & 0x0FFF);
				let idx = Self::mirror_vram_addr(mirrored, cart.mirroring);
				self.vram[idx] = val;
			}
			0x3F00..=0x3FFF => {
				let idx = Self::mirror_palette_addr(addr);
				self.palette[idx] = val & 0x3F;
			}
			_ => {}
		}
	}

	pub fn cpu_read_reg(&mut self, reg: u16, cart: &Cartridge) -> u8 {
		match reg & 7 {
			2 => {
				// PPUSTATUS
				let res = (self.status & 0xE0) | (self.open_bus & 0x1F);
				self.status &= !0x80; // Clear VBlank
				self.w = false;
				self.open_bus = res;
				res
			}
			4 => {
				// OAMDATA
				let val = self.oam[self.oam_addr as usize];
				self.open_bus = val;
				val
			}
			7 => {
				// PPUDATA
				let addr = self.v & 0x3FFF;
				let res = if addr >= 0x3F00 {
					let pal = self.palette[Self::mirror_palette_addr(addr)];
					// Reading palette still updates internal buffer from mirrored nametable
					let nt_addr = 0x2000 | (addr & 0x0FFF);
					self.data_buf = self.vram[Self::mirror_vram_addr(nt_addr, cart.mirroring)];
					pal
				} else {
					let buffered = self.data_buf;
					self.data_buf = self.read_ppu_mem(addr, cart);
					buffered
				};
				self.increment_vram_addr();
				self.open_bus = res;
				res
			}
			_ => self.open_bus,
		}
	}

	pub fn cpu_write_reg(&mut self, reg: u16, val: u8, cart: &mut Cartridge) {
		self.open_bus = val;
		match reg & 7 {
			0 => {
				// PPUCTRL
				let prev_nmi = (self.ctrl & 0x80) != 0;
				self.ctrl = val;
				self.t = (self.t & !0x0C00) | (((val as u16) & 0x03) << 10);
				if !prev_nmi && (self.ctrl & 0x80) != 0 && (self.status & 0x80) != 0 {
					self.nmi_pending = true;
				}
			}
			1 => {
				// PPUMASK
				self.mask = val;
			}
			3 => {
				// OAMADDR
				self.oam_addr = val;
			}
			4 => {
				// OAMDATA
				self.oam[self.oam_addr as usize] = val;
				self.oam_addr = self.oam_addr.wrapping_add(1);
			}
			5 => {
				// PPUSCROLL
				if !self.w {
					self.fine_x = val & 0x07;
					self.t = (self.t & !0x001F) | ((val as u16) >> 3);
					self.w = true;
				} else {
					self.t = (self.t & !0x73E0)
						| (((val as u16) & 0x07) << 12)
						| (((val as u16) & 0xF8) << 2);
					self.w = false;
				}
			}
			6 => {
				// PPUADDR
				if !self.w {
					self.t = (self.t & 0x00FF) | (((val as u16) & 0x3F) << 8);
					self.w = true;
				} else {
					self.t = (self.t & 0xFF00) | (val as u16);
					self.v = self.t;
					self.w = false;
				}
			}
			7 => {
				// PPUDATA
				let addr = self.v;
				self.write_ppu_mem(addr, val, cart);
				self.increment_vram_addr();
			}
			_ => {}
		}
	}

	#[inline]
	fn increment_vram_addr(&mut self) {
		let inc = if (self.ctrl & 0x04) != 0 { 32 } else { 1 };
		self.v = (self.v.wrapping_add(inc)) & 0x7FFF;
	}

	#[inline]
	fn increment_coarse_x(v: &mut u16) {
		if (*v & 0x001F) == 31 {
			*v &= !0x001F;
			*v ^= 0x0400; // switch horizontal nametable
		} else {
			*v += 1;
		}
	}

	#[inline]
	pub fn increment_y(&mut self) {
		if (self.v & 0x7000) != 0x7000 {
			self.v += 0x1000;
		} else {
			self.v &= !0x7000;
			let mut y = (self.v & 0x03E0) >> 5;
			if y == 29 {
				y = 0;
				self.v ^= 0x0800; // switch vertical nametable
			} else if y == 31 {
				y = 0;
			} else {
				y += 1;
			}
			self.v = (self.v & !0x03E0) | (y << 5);
		}
	}

	#[inline]
	pub fn copy_horizontal(&mut self) {
		self.v = (self.v & !0x041F) | (self.t & 0x041F);
	}

	#[inline]
	pub fn copy_vertical(&mut self) {
		self.v = (self.v & !0x7BE0) | (self.t & 0x7BE0);
	}

	pub fn start_vblank(&mut self) {
		self.status |= 0x80;
		if (self.ctrl & 0x80) != 0 {
			self.nmi_pending = true;
		}
	}

	pub fn pre_render_line(&mut self) {
		self.status &= !0xE0; // Clear VBlank, Sprite-0 Hit, Sprite Overflow
		self.nmi_pending = false;
		if self.rendering_enabled() {
			self.copy_horizontal();
			self.copy_vertical();
		}
	}

	/// Renders scanline `y` (0..240) into `self.frame`.
	/// Returns `Some(hit_x)` if Sprite 0 hits an opaque background pixel on this scanline.
	pub fn render_scanline(&mut self, y: usize, cart: &Cartridge) -> Option<u16> {
		let row_start = y * SCREEN_W * 4;
		let universal_bg = NES_PALETTE[(self.palette[0] & 0x3F) as usize];

		let show_bg = (self.mask & 0x08) != 0;
		let show_sp = (self.mask & 0x10) != 0;
		let show_bg_left = (self.mask & 0x02) != 0;
		let show_sp_left = (self.mask & 0x04) != 0;
		let grayscale = (self.mask & 0x01) != 0;

		if !show_bg && !show_sp {
			for x in 0..SCREEN_W {
				let off = row_start + x * 4;
				self.frame[off..off + 4].copy_from_slice(&universal_bg);
			}
			return None;
		}

		let mut bg_opaque = [false; SCREEN_W];

		// 1. Background pass
		if show_bg {
			let bg_pattern_base: u16 = if (self.ctrl & 0x10) != 0 { 0x1000 } else { 0x0000 };
			let mut v = self.v;
			let fine_y = ((v >> 12) & 7) as u16;
			let mut fine_x = self.fine_x;

			// Fetch initial tile
			let mut tile_lo = 0u8;
			let mut tile_hi = 0u8;
			let mut tile_pal = 0usize;

			let fetch_tile = |v: u16, tile_lo: &mut u8, tile_hi: &mut u8, tile_pal: &mut usize| {
				let nt_addr = 0x2000 | (v & 0x0FFF);
				let tile_id = self.vram[Self::mirror_vram_addr(nt_addr, cart.mirroring)] as u16;

				let attr_addr = 0x23C0 | (v & 0x0C00) | ((v >> 4) & 0x38) | ((v >> 2) & 0x07);
				let attr = self.vram[Self::mirror_vram_addr(attr_addr, cart.mirroring)];
				let shift = ((v >> 4) & 4) | (v & 2);
				*tile_pal = (((attr >> shift) & 0x03) as usize) * 4;

				let pat_addr = bg_pattern_base + tile_id * 16 + fine_y;
				*tile_lo = cart.ppu_read(pat_addr);
				*tile_hi = cart.ppu_read(pat_addr + 8);
			};

			fetch_tile(v, &mut tile_lo, &mut tile_hi, &mut tile_pal);

			for x in 0..SCREEN_W {
				let bit = 7 - fine_x;
				let color_lo = (tile_lo >> bit) & 1;
				let color_hi = (tile_hi >> bit) & 1;
				let color_idx = ((color_hi << 1) | color_lo) as usize;

				let visible = x >= 8 || show_bg_left;
				let rgba = if visible && color_idx != 0 {
					bg_opaque[x] = true;
					let mut pal_idx = self.palette[tile_pal + color_idx] & 0x3F;
					if grayscale {
						pal_idx &= 0x30;
					}
					NES_PALETTE[pal_idx as usize]
				} else {
					let mut pal_idx = self.palette[0] & 0x3F;
					if grayscale {
						pal_idx &= 0x30;
					}
					NES_PALETTE[pal_idx as usize]
				};

				let off = row_start + x * 4;
				self.frame[off..off + 4].copy_from_slice(&rgba);

				fine_x += 1;
				if fine_x == 8 {
					fine_x = 0;
					Self::increment_coarse_x(&mut v);
					fetch_tile(v, &mut tile_lo, &mut tile_hi, &mut tile_pal);
				}
			}
		} else {
			for x in 0..SCREEN_W {
				let off = row_start + x * 4;
				self.frame[off..off + 4].copy_from_slice(&universal_bg);
			}
		}

		// 2. Sprite pass
		let mut sprite0_hit_x: Option<u16> = None;

		if show_sp {
			let sprite_h: i32 = if (self.ctrl & 0x20) != 0 { 16 } else { 8 };
			let sp_pattern_base: u16 = if (self.ctrl & 0x08) != 0 { 0x1000 } else { 0x0000 };

			let mut drawn_sprite = [false; SCREEN_W];
			let mut count = 0usize;

			for i in 0..64 {
				let base = i * 4;
				let sy = self.oam[base] as i32 + 1;
				let row = (y as i32) - sy;
				if row < 0 || row >= sprite_h {
					continue;
				}
				if count >= 8 {
					self.status |= 0x20; // Sprite overflow
					break;
				}
				count += 1;

				let tile = self.oam[base + 1];
				let attr = self.oam[base + 2];
				let sx = self.oam[base + 3] as usize;

				let flip_h = (attr & 0x40) != 0;
				let flip_v = (attr & 0x80) != 0;
				let behind_bg = (attr & 0x20) != 0;
				let pal_base = 16 + ((attr & 0x03) as usize) * 4;

				let r = if flip_v { (sprite_h - 1 - row) as u16 } else { row as u16 };
				let pat_addr = if sprite_h == 16 {
					let table = ((tile & 1) as u16) * 0x1000;
					let tile_num = (tile & 0xFE) as u16 + if r >= 8 { 1 } else { 0 };
					table + tile_num * 16 + (r & 7)
				} else {
					sp_pattern_base + (tile as u16) * 16 + r
				};

				let lo = cart.ppu_read(pat_addr);
				let hi = cart.ppu_read(pat_addr + 8);

				for col in 0..8 {
					let x = sx + col;
					if x >= SCREEN_W {
						break;
					}
					if x < 8 && !show_sp_left {
						continue;
					}
					let bit = if flip_h { col } else { 7 - col };
					let px = (((hi >> bit) & 1) << 1) | ((lo >> bit) & 1);
					if px == 0 {
						continue;
					}

					// Sprite 0 Hit check (x == 255 never triggers per hardware)
					if i == 0 && show_bg && bg_opaque[x] && x < 255 && sprite0_hit_x.is_none() {
						if x >= 8 || (show_bg_left && show_sp_left) {
							sprite0_hit_x = Some(x as u16);
						}
					}

					// First non-transparent sprite pixel wins priority
					if !drawn_sprite[x] {
						drawn_sprite[x] = true;
						if !behind_bg || !bg_opaque[x] {
							let mut pal_idx = self.palette[pal_base + px as usize] & 0x3F;
							if grayscale {
								pal_idx &= 0x30;
							}
							let off = row_start + x * 4;
							self.frame[off..off + 4].copy_from_slice(&NES_PALETTE[pal_idx as usize]);
						}
					}
				}
			}
		}

		sprite0_hit_x
	}
}
