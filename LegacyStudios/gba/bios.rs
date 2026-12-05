//! High-Level Emulation (HLE) of the GBA BIOS SWI functions.
//! Allows booting commercial GBA ROMs cleanly without an external BIOS file.

use crate::gba::arm7::Arm7;
use crate::gba::bus::{GbaBus, IRQ_VBLANK};

pub fn handle_swi(cpu: &mut Arm7, bus: &mut GbaBus, swi: u8) {
	match swi {
		// SoftReset
		0x00 => {
			let flag = bus.read8(0x03007FFA);
			cpu.r[13] = 0x03007F00;
			cpu.set_pc(if flag == 0 { 0x08000000 } else { 0x02000000 });
		}
		// RegisterRamReset
		0x01 => {
			let flags = cpu.r[0];
			if (flags & 0x01) != 0 { bus.ewram.fill(0); }
			if (flags & 0x02) != 0 { bus.iwram[..0x7E00].fill(0); }
			if (flags & 0x04) != 0 { bus.pram.fill(0); }
			if (flags & 0x08) != 0 { bus.vram.fill(0); }
			if (flags & 0x10) != 0 { bus.oam.fill(0); }
		}
		// Halt
		0x02 => {
			bus.halted = true;
		}
		// IntrWait(discard_old = r0, flags = r1)
		0x04 => {
			let discard = cpu.r[0] != 0;
			let flags = (cpu.r[1] & 0xFFFF) as u16;
			bus.ime = 1;
			let mut cur = bus.read16(0x03007FF8);
			if discard {
				cur &= !flags;
				bus.write16(0x03007FF8, cur);
			}
			if (cur & flags) != 0 {
				bus.write16(0x03007FF8, cur & !flags);
			} else {
				bus.intr_wait_flags = flags;
				bus.halted = true;
			}
		}
		// VBlankIntrWait
		0x05 => {
			bus.ime = 1;
			let cur = bus.read16(0x03007FF8);
			bus.write16(0x03007FF8, cur & !IRQ_VBLANK);
			bus.intr_wait_flags = IRQ_VBLANK;
			bus.halted = true;
		}
		// Div(num = r0, den = r1) -> r0 = quot, r1 = rem, r3 = |quot|
		0x06 => {
			let num = cpu.r[0] as i32;
			let den = cpu.r[1] as i32;
			if den != 0 {
				let q = num.wrapping_div(den);
				let rem = num.wrapping_rem(den);
				cpu.r[0] = q as u32;
				cpu.r[1] = rem as u32;
				cpu.r[3] = q.wrapping_abs() as u32;
			}
		}
		// DivArm(den = r0, num = r1)
		0x07 => {
			let den = cpu.r[0] as i32;
			let num = cpu.r[1] as i32;
			if den != 0 {
				let q = num.wrapping_div(den);
				let rem = num.wrapping_rem(den);
				cpu.r[0] = q as u32;
				cpu.r[1] = rem as u32;
				cpu.r[3] = q.wrapping_abs() as u32;
			}
		}
		// Sqrt(r0) -> r0
		0x08 => {
			cpu.r[0] = (cpu.r[0] as f64).sqrt() as u32;
		}
		// ArcTan(tan = r0 as 1.14) -> r0
		0x09 => {
			let t = (cpu.r[0] as i16 as f64) / 16384.0;
			let angle = t.atan() / std::f64::consts::FRAC_PI_2 * 16384.0;
			cpu.r[0] = (angle as i32) as u32;
		}
		// ArcTan2(x = r0, y = r1) -> r0 (0..0xFFFF)
		0x0A => {
			let x = cpu.r[0] as i16 as f64;
			let y = cpu.r[1] as i16 as f64;
			let rad = y.atan2(x);
			let norm = if rad < 0.0 { rad + std::f64::consts::TAU } else { rad };
			cpu.r[0] = ((norm / std::f64::consts::TAU) * 65536.0) as u32 & 0xFFFF;
		}
		// CpuSet(src = r0, dst = r1, mode = r2)
		0x0B => {
			let mut src = cpu.r[0];
			let mut dst = cpu.r[1];
			let mode = cpu.r[2];
			let count = mode & 0x001FFFFF;
			let fixed = (mode & (1 << 24)) != 0;
			let word32 = (mode & (1 << 26)) != 0;
			if word32 {
				src &= !3;
				dst &= !3;
				let fill = bus.read32(src);
				for _ in 0..count {
					let v = if fixed { fill } else { bus.read32(src) };
					bus.write32(dst, v);
					if !fixed { src = src.wrapping_add(4); }
					dst = dst.wrapping_add(4);
				}
			} else {
				src &= !1;
				dst &= !1;
				let fill = bus.read16(src);
				for _ in 0..count {
					let v = if fixed { fill } else { bus.read16(src) };
					bus.write16(dst, v);
					if !fixed { src = src.wrapping_add(2); }
					dst = dst.wrapping_add(2);
				}
			}
		}
		// CpuFastSet(src = r0, dst = r1, mode = r2)
		0x0C => {
			let mut src = cpu.r[0] & !3;
			let mut dst = cpu.r[1] & !3;
			let mode = cpu.r[2];
			let count = (mode & 0x001FFFFF).div_ceil(8) * 8;
			let fixed = (mode & (1 << 24)) != 0;
			let fill = bus.read32(src);
			for _ in 0..count {
				let v = if fixed { fill } else { bus.read32(src) };
				bus.write32(dst, v);
				if !fixed { src = src.wrapping_add(4); }
				dst = dst.wrapping_add(4);
			}
		}
		// BgAffineSet(src = r0, dst = r1, count = r2)
		0x0E => {
			let mut src = cpu.r[0];
			let mut dst = cpu.r[1];
			let count = cpu.r[2];
			for _ in 0..count {
				let orig_x = bus.read32(src) as i32;
				let orig_y = bus.read32(src + 4) as i32;
				let disp_x = bus.read16(src + 8) as i16 as i32;
				let disp_y = bus.read16(src + 10) as i16 as i32;
				let sx = (bus.read16(src + 12) as i16 as f64) / 256.0;
				let sy = (bus.read16(src + 14) as i16 as f64) / 256.0;
				let angle = ((bus.read16(src + 16) >> 8) as f64) * std::f64::consts::TAU / 256.0;
				let (sin_a, cos_a) = angle.sin_cos();
				let pa = (cos_a * sx * 256.0) as i16;
				let pb = (-sin_a * sx * 256.0) as i16;
				let pc = (sin_a * sy * 256.0) as i16;
				let pd = (cos_a * sy * 256.0) as i16;
				let start_x = orig_x - (pa as i32) * disp_x - (pb as i32) * disp_y;
				let start_y = orig_y - (pc as i32) * disp_x - (pd as i32) * disp_y;
				bus.write16(dst, pa as u16);
				bus.write16(dst + 2, pb as u16);
				bus.write16(dst + 4, pc as u16);
				bus.write16(dst + 6, pd as u16);
				bus.write32(dst + 8, start_x as u32);
				bus.write32(dst + 12, start_y as u32);
				src = src.wrapping_add(20);
				dst = dst.wrapping_add(16);
			}
		}
		// ObjAffineSet(src = r0, dst = r1, count = r2, offset = r3)
		0x0F => {
			let mut src = cpu.r[0];
			let mut dst = cpu.r[1];
			let count = cpu.r[2];
			let step = cpu.r[3];
			for _ in 0..count {
				let sx = (bus.read16(src) as i16 as f64) / 256.0;
				let sy = (bus.read16(src + 2) as i16 as f64) / 256.0;
				let angle = ((bus.read16(src + 4) >> 8) as f64) * std::f64::consts::TAU / 256.0;
				let (sin_a, cos_a) = angle.sin_cos();
				let pa = (cos_a * sx * 256.0) as i16;
				let pb = (-sin_a * sx * 256.0) as i16;
				let pc = (sin_a * sy * 256.0) as i16;
				let pd = (cos_a * sy * 256.0) as i16;
				bus.write16(dst, pa as u16);
				dst = dst.wrapping_add(step);
				bus.write16(dst, pb as u16);
				dst = dst.wrapping_add(step);
				bus.write16(dst, pc as u16);
				dst = dst.wrapping_add(step);
				bus.write16(dst, pd as u16);
				dst = dst.wrapping_add(step);
				src = src.wrapping_add(8);
			}
		}
		// BitUnPack(src = r0, dst = r1, info = r2)
		0x10 => {
			let mut src = cpu.r[0];
			let mut dst = cpu.r[1];
			let info = cpu.r[2];
			let src_len = bus.read16(info) as usize;
			let src_w = bus.read8(info + 2).max(1) as u32;
			let dst_w = bus.read8(info + 3).max(1) as u32;
			let data_off = bus.read32(info + 4);
			let zero_flag = (data_off & 0x80000000) != 0;
			let offset = data_off & 0x7FFFFFFF;
			let src_mask = (1u32 << src_w) - 1;

			let mut out_word = 0u32;
			let mut out_bits = 0u32;
			for _ in 0..src_len {
				let byte = bus.read8(src) as u32;
				src = src.wrapping_add(1);
				let mut bit = 0;
				while bit < 8 {
					let mut val = (byte >> bit) & src_mask;
					if val != 0 || zero_flag {
						val = val.wrapping_add(offset);
					}
					out_word |= val << out_bits;
					out_bits += dst_w;
					if out_bits >= 32 {
						bus.write32(dst, out_word);
						dst = dst.wrapping_add(4);
						out_word = 0;
						out_bits = 0;
					}
					bit += src_w;
				}
			}
		}
		// LZ77UnCompWram (0x11) / LZ77UnCompVram (0x12)
		0x11 | 0x12 => {
			lz77_uncomp(bus, cpu.r[0], cpu.r[1], swi == 0x12);
		}
		// HuffUnComp (0x13)
		0x13 => {
			huff_uncomp(bus, cpu.r[0], cpu.r[1]);
		}
		// RLUnCompWram (0x14) / RLUnCompVram (0x15)
		0x14 | 0x15 => {
			rl_uncomp(bus, cpu.r[0], cpu.r[1], swi == 0x15);
		}
		// Diff8bitUnFilterWram (0x16) / Diff8bitUnFilterVram (0x17)
		0x16 | 0x17 => {
			let mut src = cpu.r[0];
			let mut dst = cpu.r[1];
			let header = bus.read32(src);
			src = src.wrapping_add(4);
			let size = (header >> 8) as usize;
			let mut acc = 0u8;
			let mut buf16 = 0u16;
			for i in 0..size {
				acc = acc.wrapping_add(bus.read8(src));
				src = src.wrapping_add(1);
				if swi == 0x17 {
					if (i & 1) == 0 {
						buf16 = acc as u16;
					} else {
						bus.write16(dst, buf16 | ((acc as u16) << 8));
						dst = dst.wrapping_add(2);
					}
				} else {
					bus.write8(dst, acc);
					dst = dst.wrapping_add(1);
				}
			}
		}
		// Diff16bitUnFilter (0x18)
		0x18 => {
			let mut src = cpu.r[0];
			let mut dst = cpu.r[1];
			let header = bus.read32(src);
			src = src.wrapping_add(4);
			let count = ((header >> 8) as usize) / 2;
			let mut acc = 0u16;
			for _ in 0..count {
				acc = acc.wrapping_add(bus.read16(src));
				src = src.wrapping_add(2);
				bus.write16(dst, acc);
				dst = dst.wrapping_add(2);
			}
		}
		_ => {}
	}
}

fn lz77_uncomp(bus: &mut GbaBus, mut src: u32, mut dst: u32, vram16: bool) {
	let header = bus.read32(src);
	src = src.wrapping_add(4);
	let dest_len = (header >> 8) as usize;
	if dest_len == 0 || dest_len > 0x40000 {
		return;
	}
	let mut out = Vec::with_capacity(dest_len);
	while out.len() < dest_len {
		let flags = bus.read8(src);
		src = src.wrapping_add(1);
		for bit in (0..8).rev() {
			if out.len() >= dest_len {
				break;
			}
			if ((flags >> bit) & 1) == 0 {
				let b = bus.read8(src);
				src = src.wrapping_add(1);
				out.push(b);
			} else {
				let b1 = bus.read8(src) as usize;
				let b2 = bus.read8(src.wrapping_add(1)) as usize;
				src = src.wrapping_add(2);
				let disp = (((b1 & 0x0F) << 8) | b2) + 1;
				let len = (b1 >> 4) + 3;
				for _ in 0..len {
					if out.len() >= dest_len {
						break;
					}
					let val = if disp <= out.len() { out[out.len() - disp] } else { 0 };
					out.push(val);
				}
			}
		}
	}

	if vram16 {
		let mut i = 0;
		while i + 1 < out.len() {
			bus.write16(dst, u16::from_le_bytes([out[i], out[i + 1]]));
			dst = dst.wrapping_add(2);
			i += 2;
		}
	} else {
		for b in out {
			bus.write8(dst, b);
			dst = dst.wrapping_add(1);
		}
	}
}

fn huff_uncomp(bus: &mut GbaBus, src: u32, mut dst: u32) {
	let header = bus.read32(src);
	let bits = (header & 0x0F) as u32;
	if bits != 4 && bits != 8 {
		return;
	}
	let dest_len = (header >> 8) as usize;
	if dest_len == 0 || dest_len > 0x40000 {
		return;
	}
	let tree_size = (bus.read8(src + 4) as u32 + 1) * 2;
	let tree_base = src + 5;
	let mut data_ptr = src + 4 + tree_size;

	let mut written = 0usize;
	let mut out_word = 0u32;
	let mut out_bits = 0u32;
	let mut cur_node_addr = tree_base;
	let mut cur_node = bus.read8(cur_node_addr);

	while written < dest_len {
		let word = bus.read32(data_ptr);
		data_ptr = data_ptr.wrapping_add(4);
		for bit in (0..32).rev() {
			let dir = (word >> bit) & 1;
			let is_leaf = if dir == 0 { (cur_node & 0x80) != 0 } else { (cur_node & 0x40) != 0 };
			let next_addr = ((cur_node_addr & !1) + ((cur_node & 0x3F) as u32 + 1) * 2) + dir;
			if is_leaf {
				let sym = bus.read8(next_addr) as u32;
				out_word |= sym << out_bits;
				out_bits += bits;
				if out_bits >= 32 {
					bus.write32(dst, out_word);
					dst = dst.wrapping_add(4);
					written += 4;
					out_word = 0;
					out_bits = 0;
					if written >= dest_len {
						break;
					}
				}
				cur_node_addr = tree_base;
				cur_node = bus.read8(cur_node_addr);
			} else {
				cur_node_addr = next_addr;
				cur_node = bus.read8(cur_node_addr);
			}
		}
	}
}

fn rl_uncomp(bus: &mut GbaBus, mut src: u32, mut dst: u32, vram16: bool) {
	let header = bus.read32(src);
	src = src.wrapping_add(4);
	let dest_len = (header >> 8) as usize;
	if dest_len == 0 || dest_len > 0x40000 {
		return;
	}
	let mut out = Vec::with_capacity(dest_len);
	while out.len() < dest_len {
		let flag = bus.read8(src);
		src = src.wrapping_add(1);
		if (flag & 0x80) == 0 {
			let len = (flag & 0x7F) as usize + 1;
			for _ in 0..len {
				if out.len() >= dest_len { break; }
				out.push(bus.read8(src));
				src = src.wrapping_add(1);
			}
		} else {
			let len = (flag & 0x7F) as usize + 3;
			let b = bus.read8(src);
			src = src.wrapping_add(1);
			for _ in 0..len {
				if out.len() >= dest_len { break; }
				out.push(b);
			}
		}
	}
	if vram16 {
		let mut i = 0;
		while i + 1 < out.len() {
			bus.write16(dst, u16::from_le_bytes([out[i], out[i + 1]]));
			dst = dst.wrapping_add(2);
			i += 2;
		}
	} else {
		for b in out {
			bus.write8(dst, b);
			dst = dst.wrapping_add(1);
		}
	}
}
