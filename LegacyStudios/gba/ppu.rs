//! GBA 2D PPU scanline renderer (Modes 0-5, Text & Affine BGs, Regular & Affine OBJs, Color Effects).

use crate::gba::bus::{GBA_H, GBA_W, GbaBus};

#[derive(Clone)]
pub struct GbaPpu {
	pub frame: Vec<u8>,
}

const LAYER_BG2: u8 = 2;
const LAYER_OBJ: u8 = 4;
const LAYER_BD: u8 = 5;

#[derive(Clone, Copy)]
struct Pixel {
	color: u16,
	prio: u8,
	layer: u8,
	semi_trans: bool,
}

impl GbaPpu {
	pub fn new() -> Self {
		let mut frame = vec![0u8; GBA_W * GBA_H * 4];
		for px in frame.chunks_exact_mut(4) {
			px[3] = 0xFF;
		}
		Self { frame }
	}

	#[allow(dead_code)]
	pub fn reset(&mut self) {
		self.frame.fill(0);
		for px in self.frame.chunks_exact_mut(4) {
			px[3] = 0xFF;
		}
	}

	#[inline]
	fn bgr555_to_rgba(c: u16) -> [u8; 4] {
		let r = ((c & 0x1F) as u8) << 3;
		let g = (((c >> 5) & 0x1F) as u8) << 3;
		let b = (((c >> 10) & 0x1F) as u8) << 3;
		[r | (r >> 5), g | (g >> 5), b | (b >> 5), 0xFF]
	}

	#[inline]
	fn read_pram16(bus: &GbaBus, idx: usize) -> u16 {
		let off = (idx & 0x1FF) * 2;
		u16::from_le_bytes([bus.pram[off], bus.pram[off + 1]])
	}

	pub fn render_scanline(&mut self, y: usize, bus: &GbaBus) {
		let row_start = y * GBA_W * 4;
		if (bus.dispcnt & 0x0080) != 0 {
			// Forced blank -> white
			for x in 0..GBA_W {
				let off = row_start + x * 4;
				self.frame[off..off + 4].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
			}
			return;
		}

		let bd_color = Self::read_pram16(bus, 0);
		let bd_px = Pixel { color: bd_color, prio: 4, layer: LAYER_BD, semi_trans: false };
		let mut top = [bd_px; GBA_W];
		let mut second = [bd_px; GBA_W];

		let mode = bus.dispcnt & 7;
		match mode {
			0 => {
				for bg in 0..4 {
					if (bus.dispcnt & (1 << (8 + bg))) != 0 {
						Self::render_text_bg(y, bg, bus, &mut top, &mut second);
					}
				}
			}
			1 => {
				for bg in 0..2 {
					if (bus.dispcnt & (1 << (8 + bg))) != 0 {
						Self::render_text_bg(y, bg, bus, &mut top, &mut second);
					}
				}
				if (bus.dispcnt & (1 << 10)) != 0 {
					Self::render_affine_bg(2, bus, &mut top, &mut second);
				}
			}
			2 => {
				if (bus.dispcnt & (1 << 10)) != 0 {
					Self::render_affine_bg(2, bus, &mut top, &mut second);
				}
				if (bus.dispcnt & (1 << 11)) != 0 {
					Self::render_affine_bg(3, bus, &mut top, &mut second);
				}
			}
			3 => {
				if (bus.dispcnt & (1 << 10)) != 0 {
					let prio = (bus.bgcnt[2] & 3) as u8;
					for x in 0..GBA_W {
						let off = (y * GBA_W + x) * 2;
						let c = u16::from_le_bytes([bus.vram[off], bus.vram[off + 1]]);
						Self::push_pixel(x, Pixel { color: c, prio, layer: LAYER_BG2, semi_trans: false }, &mut top, &mut second);
					}
				}
			}
			4 => {
				if (bus.dispcnt & (1 << 10)) != 0 {
					let prio = (bus.bgcnt[2] & 3) as u8;
					let page = if (bus.dispcnt & 0x10) != 0 { 0xA000 } else { 0 };
					for x in 0..GBA_W {
						let idx = bus.vram[page + y * GBA_W + x] as usize;
						if idx != 0 {
							let c = Self::read_pram16(bus, idx);
							Self::push_pixel(x, Pixel { color: c, prio, layer: LAYER_BG2, semi_trans: false }, &mut top, &mut second);
						}
					}
				}
			}
			5 => {
				if (bus.dispcnt & (1 << 10)) != 0 && y < 128 {
					let prio = (bus.bgcnt[2] & 3) as u8;
					let page = if (bus.dispcnt & 0x10) != 0 { 0xA000 } else { 0 };
					for x in 0..160 {
						let off = page + (y * 160 + x) * 2;
						let c = u16::from_le_bytes([bus.vram[off], bus.vram[off + 1]]);
						Self::push_pixel(x, Pixel { color: c, prio, layer: LAYER_BG2, semi_trans: false }, &mut top, &mut second);
					}
				}
			}
			_ => {}
		}

		// OBJ (Sprites)
		if (bus.dispcnt & 0x1000) != 0 {
			Self::render_sprites(y, bus, &mut top, &mut second);
		}

		// Color effects (BLDCNT / BLDALPHA / BLDY) + RGBA output
		let bld_mode = (bus.bldcnt >> 6) & 3;
		let eva = (bus.bldalpha & 0x1F).min(16) as u32;
		let evb = ((bus.bldalpha >> 8) & 0x1F).min(16) as u32;
		let evy = (bus.bldy & 0x1F).min(16) as u32;

		for x in 0..GBA_W {
			let p1 = top[x];
			let p2 = second[x];
			let mut final_c = p1.color;

			let first_target = (bus.bldcnt & (1 << p1.layer)) != 0;
			let second_target = (bus.bldcnt & (1 << (8 + p2.layer))) != 0;

			if p1.semi_trans && second_target {
				final_c = Self::blend_alpha(p1.color, p2.color, eva, evb);
			} else if first_target {
				match bld_mode {
					1 if second_target => final_c = Self::blend_alpha(p1.color, p2.color, eva, evb),
					2 => final_c = Self::blend_brighten(p1.color, evy),
					3 => final_c = Self::blend_darken(p1.color, evy),
					_ => {}
				}
			}

			let rgba = Self::bgr555_to_rgba(final_c);
			let off = row_start + x * 4;
			self.frame[off..off + 4].copy_from_slice(&rgba);
		}
	}

	#[inline]
	fn push_pixel(x: usize, px: Pixel, top: &mut [Pixel; GBA_W], second: &mut [Pixel; GBA_W]) {
		let cur = top[x];
		let better = if px.prio != cur.prio {
			px.prio < cur.prio
		} else if px.layer == LAYER_OBJ && cur.layer != LAYER_OBJ {
			true
		} else if cur.layer == LAYER_OBJ && px.layer != LAYER_OBJ {
			false
		} else {
			px.layer < cur.layer
		};

		if better {
			second[x] = cur;
			top[x] = px;
		} else {
			let sec = second[x];
			let better_sec = if px.prio != sec.prio {
				px.prio < sec.prio
			} else {
				px.layer < sec.layer
			};
			if better_sec {
				second[x] = px;
			}
		}
	}

	#[inline]
	fn blend_alpha(c1: u16, c2: u16, eva: u32, evb: u32) -> u16 {
		let r = (((c1 & 0x1F) as u32 * eva + (c2 & 0x1F) as u32 * evb) >> 4).min(31);
		let g = ((((c1 >> 5) & 0x1F) as u32 * eva + ((c2 >> 5) & 0x1F) as u32 * evb) >> 4).min(31);
		let b = ((((c1 >> 10) & 0x1F) as u32 * eva + ((c2 >> 10) & 0x1F) as u32 * evb) >> 4).min(31);
		(r as u16) | ((g as u16) << 5) | ((b as u16) << 10)
	}

	#[inline]
	fn blend_brighten(c: u16, evy: u32) -> u16 {
		let r = (c & 0x1F) as u32;
		let g = ((c >> 5) & 0x1F) as u32;
		let b = ((c >> 10) & 0x1F) as u32;
		let nr = r + (((31 - r) * evy) >> 4);
		let ng = g + (((31 - g) * evy) >> 4);
		let nb = b + (((31 - b) * evy) >> 4);
		(nr as u16) | ((ng as u16) << 5) | ((nb as u16) << 10)
	}

	#[inline]
	fn blend_darken(c: u16, evy: u32) -> u16 {
		let r = (c & 0x1F) as u32;
		let g = ((c >> 5) & 0x1F) as u32;
		let b = ((c >> 10) & 0x1F) as u32;
		let nr = r - ((r * evy) >> 4);
		let ng = g - ((g * evy) >> 4);
		let nb = b - ((b * evy) >> 4);
		(nr as u16) | ((ng as u16) << 5) | ((nb as u16) << 10)
	}

	fn render_text_bg(
		y: usize,
		bg: usize,
		bus: &GbaBus,
		top: &mut [Pixel; GBA_W],
		second: &mut [Pixel; GBA_W],
	) {
		let cnt = bus.bgcnt[bg];
		let prio = (cnt & 3) as u8;
		let char_base = (((cnt >> 2) & 3) as usize) * 0x4000;
		let is_8bpp = (cnt & 0x80) != 0;
		let screen_base = (((cnt >> 8) & 0x1F) as usize) * 0x0800;
		let size = (cnt >> 14) & 3;
		let (w_mask, h_mask) = match size {
			0 => (255usize, 255usize),
			1 => (511, 255),
			2 => (255, 511),
			_ => (511, 511),
		};

		let hofs = bus.bghofs[bg] as usize;
		let vofs = bus.bgvofs[bg] as usize;
		let sy = (y + vofs) & h_mask;
		let tile_y = sy >> 3;
		let fine_y = sy & 7;

		for x in 0..GBA_W {
			let sx = (x + hofs) & w_mask;
			let tile_x = sx >> 3;
			let fine_x = sx & 7;

			let mut block = 0usize;
			if tile_x >= 32 { block += 1; }
			if tile_y >= 32 {
				block += if size == 3 { 2 } else { 1 };
			}
			let map_addr = screen_base + block * 0x0800 + ((tile_y & 31) * 32 + (tile_x & 31)) * 2;
			if map_addr + 1 >= bus.vram.len() { continue; }
			let entry = u16::from_le_bytes([bus.vram[map_addr], bus.vram[map_addr + 1]]);
			let tile_num = (entry & 0x03FF) as usize;
			let hflip = (entry & 0x0400) != 0;
			let vflip = (entry & 0x0800) != 0;
			let tx = if hflip { 7 - fine_x } else { fine_x };
			let ty = if vflip { 7 - fine_y } else { fine_y };

			let pal_idx = if is_8bpp {
				let addr = char_base + tile_num * 64 + ty * 8 + tx;
				if addr >= 0x10000 { continue; }
				let idx = bus.vram[addr] as usize;
				if idx == 0 { continue; }
				idx
			} else {
				let addr = char_base + tile_num * 32 + ty * 4 + (tx >> 1);
				if addr >= 0x10000 { continue; }
				let byte = bus.vram[addr];
				let nib = if (tx & 1) == 0 { byte & 0x0F } else { byte >> 4 } as usize;
				if nib == 0 { continue; }
				(((entry >> 12) & 0x0F) as usize) * 16 + nib
			};

			let color = Self::read_pram16(bus, pal_idx);
			Self::push_pixel(x, Pixel { color, prio, layer: bg as u8, semi_trans: false }, top, second);
		}
	}

	fn render_affine_bg(
		bg: usize,
		bus: &GbaBus,
		top: &mut [Pixel; GBA_W],
		second: &mut [Pixel; GBA_W],
	) {
		let idx = bg - 2;
		let cnt = bus.bgcnt[bg];
		let prio = (cnt & 3) as u8;
		let char_base = (((cnt >> 2) & 3) as usize) * 0x4000;
		let screen_base = (((cnt >> 8) & 0x1F) as usize) * 0x0800;
		let wrap = (cnt & 0x2000) != 0;
		let size_px = (128usize << ((cnt >> 14) & 3)) as i32;
		let tiles_per_row = (size_px >> 3) as usize;

		let pa = bus.bg_pa[idx] as i32;
		let pc = bus.bg_pc[idx] as i32;
		let mut ref_x = bus.bg_x_int[idx];
		let mut ref_y = bus.bg_y_int[idx];

		for x in 0..GBA_W {
			let mut tex_x = ref_x >> 8;
			let mut tex_y = ref_y >> 8;
			ref_x = ref_x.wrapping_add(pa);
			ref_y = ref_y.wrapping_add(pc);

			if wrap {
				tex_x = tex_x.rem_euclid(size_px);
				tex_y = tex_y.rem_euclid(size_px);
			} else if tex_x < 0 || tex_x >= size_px || tex_y < 0 || tex_y >= size_px {
				continue;
			}

			let tx = tex_x as usize;
			let ty = tex_y as usize;
			let map_addr = screen_base + (ty >> 3) * tiles_per_row + (tx >> 3);
			if map_addr >= 0x10000 { continue; }
			let tile_num = bus.vram[map_addr] as usize;
			let px_addr = char_base + tile_num * 64 + (ty & 7) * 8 + (tx & 7);
			if px_addr >= 0x10000 { continue; }
			let pal_idx = bus.vram[px_addr] as usize;
			if pal_idx == 0 { continue; }
			let color = Self::read_pram16(bus, pal_idx);
			Self::push_pixel(x, Pixel { color, prio, layer: bg as u8, semi_trans: false }, top, second);
		}
	}

	fn render_sprites(
		y: usize,
		bus: &GbaBus,
		top: &mut [Pixel; GBA_W],
		second: &mut [Pixel; GBA_W],
	) {
		const SIZES: [[(i32, i32); 4]; 3] = [
			[(8, 8), (16, 16), (32, 32), (64, 64)],   // Square
			[(16, 8), (32, 8), (32, 16), (64, 32)],   // Horizontal
			[(8, 16), (8, 32), (16, 32), (32, 64)],   // Vertical
		];

		let mapping_1d = (bus.dispcnt & 0x0040) != 0;
		let mut obj_drawn = [false; GBA_W];

		for i in 0..128usize {
			let base = i * 8;
			let attr0 = u16::from_le_bytes([bus.oam[base], bus.oam[base + 1]]);
			let attr1 = u16::from_le_bytes([bus.oam[base + 2], bus.oam[base + 3]]);
			let attr2 = u16::from_le_bytes([bus.oam[base + 4], bus.oam[base + 5]]);

			let obj_mode = (attr0 >> 8) & 3;
			if obj_mode == 2 { continue; } // Disabled
			let affine = (obj_mode & 1) != 0;
			let double_size = obj_mode == 3;
			let gfx_mode = (attr0 >> 10) & 3;
			if gfx_mode == 2 { continue; } // OBJ window (skip drawing)
			let semi_trans = gfx_mode == 1;
			let is_8bpp = (attr0 & 0x2000) != 0;
			let shape = ((attr0 >> 14) & 3) as usize;
			if shape >= 3 { continue; }
			let size_idx = ((attr1 >> 14) & 3) as usize;
			let (w, h) = SIZES[shape][size_idx];

			let (bw, bh) = if double_size { (w * 2, h * 2) } else { (w, h) };
			let mut sy = (attr0 & 0xFF) as i32;
			if sy >= 160 { sy -= 256; }
			let row = (y as i32) - sy;
			if row < 0 || row >= bh { continue; }

			let mut sx = (attr1 & 0x1FF) as i32;
			if sx >= 240 { sx -= 512; }

			let base_tile = (attr2 & 0x03FF) as usize;
			let prio = ((attr2 >> 10) & 3) as u8;
			let pal_bank = (((attr2 >> 12) & 0x0F) as usize) * 16;

			let (pa, pb, pc, pd) = if affine {
				let p_idx = ((attr1 >> 9) & 0x1F) as usize;
				let p_base = p_idx * 32;
				let pa = i16::from_le_bytes([bus.oam[p_base + 6], bus.oam[p_base + 7]]) as i32;
				let pb = i16::from_le_bytes([bus.oam[p_base + 14], bus.oam[p_base + 15]]) as i32;
				let pc = i16::from_le_bytes([bus.oam[p_base + 22], bus.oam[p_base + 23]]) as i32;
				let pd = i16::from_le_bytes([bus.oam[p_base + 30], bus.oam[p_base + 31]]) as i32;
				(pa, pb, pc, pd)
			} else {
				(0x100, 0, 0, 0x100)
			};

			let hflip = !affine && (attr1 & 0x1000) != 0;
			let vflip = !affine && (attr1 & 0x2000) != 0;

			for col in 0..bw {
				let screen_x = sx + col;
				if screen_x < 0 || screen_x >= (GBA_W as i32) { continue; }
				let ux = screen_x as usize;
				if obj_drawn[ux] { continue; }

				let (tx, ty) = if affine {
					let dx = col - bw / 2;
					let dy = row - bh / 2;
					let rx = ((pa * dx + pb * dy) >> 8) + w / 2;
					let ry = ((pc * dx + pd * dy) >> 8) + h / 2;
					if rx < 0 || rx >= w || ry < 0 || ry >= h { continue; }
					(rx as usize, ry as usize)
				} else {
					let rx = if hflip { w - 1 - col } else { col };
					let ry = if vflip { h - 1 - row } else { row };
					(rx as usize, ry as usize)
				};

				let tile_x = tx >> 3;
				let tile_y = ty >> 3;
				let tiles_w = (w >> 3) as usize;
				let tile_off = if mapping_1d {
					if is_8bpp {
						base_tile + (tile_y * tiles_w + tile_x) * 2
					} else {
						base_tile + tile_y * tiles_w + tile_x
					}
				} else if is_8bpp {
					(base_tile & !1) + tile_y * 32 + tile_x * 2
				} else {
					base_tile + tile_y * 32 + tile_x
				};

				let pal_idx = if is_8bpp {
					let addr = 0x10000 + ((tile_off * 32 + (ty & 7) * 8 + (tx & 7)) & 0x7FFF);
					let idx = bus.vram[addr] as usize;
					if idx == 0 { continue; }
					256 + idx
				} else {
					let addr = 0x10000 + ((tile_off * 32 + (ty & 7) * 4 + ((tx & 7) >> 1)) & 0x7FFF);
					let byte = bus.vram[addr];
					let nib = if (tx & 1) == 0 { byte & 0x0F } else { byte >> 4 } as usize;
					if nib == 0 { continue; }
					256 + pal_bank + nib
				};

				obj_drawn[ux] = true;
				let color = Self::read_pram16(bus, pal_idx);
				Self::push_pixel(ux, Pixel { color, prio, layer: LAYER_OBJ, semi_trans }, top, second);
			}
		}
	}
}
