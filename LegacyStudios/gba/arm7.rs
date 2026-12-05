//! ARM7TDMI CPU core (ARM 32-bit + THUMB 16-bit instruction sets, banked modes, IRQ, SWI).

use crate::gba::bios::handle_swi;
use crate::gba::bus::GbaBus;

pub const FLAG_N: u32 = 1 << 31;
pub const FLAG_Z: u32 = 1 << 30;
pub const FLAG_C: u32 = 1 << 29;
pub const FLAG_V: u32 = 1 << 28;
pub const FLAG_I: u32 = 1 << 7;
pub const FLAG_T: u32 = 1 << 5;

pub const MODE_USR: u32 = 0x10;
pub const MODE_FIQ: u32 = 0x11;
pub const MODE_IRQ: u32 = 0x12;
pub const MODE_SVC: u32 = 0x13;
pub const MODE_ABT: u32 = 0x17;
pub const MODE_UND: u32 = 0x1B;
pub const MODE_SYS: u32 = 0x1F;

#[derive(Clone)]
pub struct Arm7 {
	pub r: [u32; 16],
	pub cpsr: u32,
	pub spsr: u32,
	pub pc: u32, // Address of next instruction to execute

	// Banked registers
	r_usr: [u32; 7], // r8..r14
	r_fiq: [u32; 7], // r8..r14
	r_irq: [u32; 2], // r13, r14
	r_svc: [u32; 2], // r13, r14
	r_abt: [u32; 2], // r13, r14
	r_und: [u32; 2], // r13, r14
	spsr_fiq: u32,
	spsr_irq: u32,
	spsr_svc: u32,
	spsr_abt: u32,
	spsr_und: u32,
}

impl Arm7 {
	pub fn new() -> Self {
		let mut cpu = Self {
			r: [0; 16],
			cpsr: MODE_SYS,
			spsr: MODE_SYS,
			pc: 0x08000000,
			r_usr: [0; 7],
			r_fiq: [0; 7],
			r_irq: [0x03007FA0, 0],
			r_svc: [0x03007FE0, 0],
			r_abt: [0; 2],
			r_und: [0; 2],
			spsr_fiq: MODE_SYS,
			spsr_irq: MODE_SYS,
			spsr_svc: MODE_SYS,
			spsr_abt: MODE_SYS,
			spsr_und: MODE_SYS,
		};
		cpu.reset();
		cpu
	}

	pub fn reset(&mut self) {
		self.r = [0; 16];
		self.r[13] = 0x03007F00;
		self.r_usr = [0, 0, 0, 0, 0, 0x03007F00, 0];
		self.r_fiq = [0; 7];
		self.r_irq = [0x03007FA0, 0];
		self.r_svc = [0x03007FE0, 0];
		self.r_abt = [0; 2];
		self.r_und = [0; 2];
		self.cpsr = MODE_SYS;
		self.spsr = MODE_SYS;
		self.spsr_fiq = MODE_SYS;
		self.spsr_irq = MODE_SYS;
		self.spsr_svc = MODE_SYS;
		self.spsr_abt = MODE_SYS;
		self.spsr_und = MODE_SYS;
		self.pc = 0x08000000;
		self.r[15] = 0x08000008;
	}

	#[inline]
	pub fn is_thumb(&self) -> bool {
		(self.cpsr & FLAG_T) != 0
	}

	#[inline]
	pub fn set_pc(&mut self, addr: u32) {
		if self.is_thumb() {
			self.pc = addr & !1;
			self.r[15] = self.pc.wrapping_add(4);
		} else {
			self.pc = addr & !3;
			self.r[15] = self.pc.wrapping_add(8);
		}
	}

	#[inline]
	fn mode(&self) -> u32 {
		self.cpsr & 0x1F
	}

	pub fn switch_mode(&mut self, new_mode: u32) {
		let old_mode = self.mode();
		if old_mode == new_mode {
			return;
		}
		// Save old mode registers
		match old_mode {
			MODE_FIQ => {
				self.r_fiq.copy_from_slice(&self.r[8..15]);
				self.spsr_fiq = self.spsr;
			}
			MODE_IRQ => {
				self.r_usr[0..5].copy_from_slice(&self.r[8..13]);
				self.r_irq.copy_from_slice(&self.r[13..15]);
				self.spsr_irq = self.spsr;
			}
			MODE_SVC => {
				self.r_usr[0..5].copy_from_slice(&self.r[8..13]);
				self.r_svc.copy_from_slice(&self.r[13..15]);
				self.spsr_svc = self.spsr;
			}
			MODE_ABT => {
				self.r_usr[0..5].copy_from_slice(&self.r[8..13]);
				self.r_abt.copy_from_slice(&self.r[13..15]);
				self.spsr_abt = self.spsr;
			}
			MODE_UND => {
				self.r_usr[0..5].copy_from_slice(&self.r[8..13]);
				self.r_und.copy_from_slice(&self.r[13..15]);
				self.spsr_und = self.spsr;
			}
			_ => {
				self.r_usr.copy_from_slice(&self.r[8..15]);
			}
		}

		// Load new mode registers
		match new_mode {
			MODE_FIQ => {
				self.r[8..15].copy_from_slice(&self.r_fiq);
				self.spsr = self.spsr_fiq;
			}
			MODE_IRQ => {
				self.r[8..13].copy_from_slice(&self.r_usr[0..5]);
				self.r[13..15].copy_from_slice(&self.r_irq);
				self.spsr = self.spsr_irq;
			}
			MODE_SVC => {
				self.r[8..13].copy_from_slice(&self.r_usr[0..5]);
				self.r[13..15].copy_from_slice(&self.r_svc);
				self.spsr = self.spsr_svc;
			}
			MODE_ABT => {
				self.r[8..13].copy_from_slice(&self.r_usr[0..5]);
				self.r[13..15].copy_from_slice(&self.r_abt);
				self.spsr = self.spsr_abt;
			}
			MODE_UND => {
				self.r[8..13].copy_from_slice(&self.r_usr[0..5]);
				self.r[13..15].copy_from_slice(&self.r_und);
				self.spsr = self.spsr_und;
			}
			_ => {
				self.r[8..15].copy_from_slice(&self.r_usr);
			}
		}

		self.cpsr = (self.cpsr & !0x1F) | (new_mode & 0x1F);
	}

	pub fn trigger_irq(&mut self) {
		if (self.cpsr & FLAG_I) != 0 {
			return;
		}
		let old_cpsr = self.cpsr;
		let ret_lr = self.pc.wrapping_add(4);
		self.switch_mode(MODE_IRQ);
		self.spsr = old_cpsr;
		self.r[14] = ret_lr;
		self.cpsr = (self.cpsr & !FLAG_T) | FLAG_I;
		self.set_pc(0x00000018);
	}

	#[inline]
	fn cond_pass(&self, cond: u32) -> bool {
		let n = (self.cpsr & FLAG_N) != 0;
		let z = (self.cpsr & FLAG_Z) != 0;
		let c = (self.cpsr & FLAG_C) != 0;
		let v = (self.cpsr & FLAG_V) != 0;
		match cond {
			0x0 => z,
			0x1 => !z,
			0x2 => c,
			0x3 => !c,
			0x4 => n,
			0x5 => !n,
			0x6 => v,
			0x7 => !v,
			0x8 => c && !z,
			0x9 => !c || z,
			0xA => n == v,
			0xB => n != v,
			0xC => !z && (n == v),
			0xD => z || (n != v),
			0xE => true,
			_ => false,
		}
	}

	#[inline]
	fn set_nz(&mut self, val: u32) {
		self.cpsr &= !(FLAG_N | FLAG_Z);
		if (val & 0x80000000) != 0 { self.cpsr |= FLAG_N; }
		if val == 0 { self.cpsr |= FLAG_Z; }
	}

	#[inline]
	fn set_c(&mut self, carry: bool) {
		if carry { self.cpsr |= FLAG_C; } else { self.cpsr &= !FLAG_C; }
	}

	#[inline]
	fn set_v(&mut self, overflow: bool) {
		if overflow { self.cpsr |= FLAG_V; } else { self.cpsr &= !FLAG_V; }
	}

	#[inline]
	fn add_flags(&mut self, a: u32, b: u32) -> u32 {
		let (res, carry) = a.overflowing_add(b);
		let overflow = (!(a ^ b) & (a ^ res) & 0x80000000) != 0;
		self.set_nz(res);
		self.set_c(carry);
		self.set_v(overflow);
		res
	}

	#[inline]
	fn sub_flags(&mut self, a: u32, b: u32) -> u32 {
		let (res, borrow) = a.overflowing_sub(b);
		let overflow = ((a ^ b) & (a ^ res) & 0x80000000) != 0;
		self.set_nz(res);
		self.set_c(!borrow);
		self.set_v(overflow);
		res
	}

	#[inline]
	fn adc_flags(&mut self, a: u32, b: u32) -> u32 {
		let cin = u64::from((self.cpsr & FLAG_C) != 0);
		let sum = (a as u64) + (b as u64) + cin;
		let res = sum as u32;
		let overflow = (!(a ^ b) & (a ^ res) & 0x80000000) != 0;
		self.set_nz(res);
		self.set_c(sum > 0xFFFFFFFF);
		self.set_v(overflow);
		res
	}

	#[inline]
	fn sbc_flags(&mut self, a: u32, b: u32) -> u32 {
		let cin = u64::from((self.cpsr & FLAG_C) != 0);
		let sum = (a as u64) + ((!b) as u64) + cin;
		let res = sum as u32;
		let overflow = ((a ^ b) & (a ^ res) & 0x80000000) != 0;
		self.set_nz(res);
		self.set_c(sum > 0xFFFFFFFF);
		self.set_v(overflow);
		res
	}

	#[inline]
	fn shift_operand(&self, val: u32, stype: u32, amount: u32, reg_shift: bool) -> (u32, bool) {
		let c_in = (self.cpsr & FLAG_C) != 0;
		if reg_shift && amount == 0 {
			return (val, c_in);
		}
		match stype {
			0 => {
				// LSL
				if amount == 0 { (val, c_in) }
				else if amount < 32 { (val << amount, ((val >> (32 - amount)) & 1) != 0) }
				else if amount == 32 { (0, (val & 1) != 0) }
				else { (0, false) }
			}
			1 => {
				// LSR
				if amount == 0 || amount == 32 { (0, (val & 0x80000000) != 0) }
				else if amount < 32 { (val >> amount, ((val >> (amount - 1)) & 1) != 0) }
				else { (0, false) }
			}
			2 => {
				// ASR
				if amount == 0 || amount >= 32 {
					let neg = (val & 0x80000000) != 0;
					(if neg { 0xFFFFFFFF } else { 0 }, neg)
				} else {
					(((val as i32) >> amount) as u32, ((val >> (amount - 1)) & 1) != 0)
				}
			}
			_ => {
				// ROR / RRX
				if !reg_shift && amount == 0 {
					let out = ((u32::from(c_in)) << 31) | (val >> 1);
					(out, (val & 1) != 0)
				} else {
					let amt = amount & 31;
					if amt == 0 {
						(val, (val & 0x80000000) != 0)
					} else {
						let out = val.rotate_right(amt);
						(out, (out & 0x80000000) != 0)
					}
				}
			}
		}
	}

	#[inline]
	pub fn step(&mut self, bus: &mut GbaBus) -> u32 {
		if self.is_thumb() {
			self.step_thumb(bus)
		} else {
			self.step_arm(bus)
		}
	}

	fn step_arm(&mut self, bus: &mut GbaBus) -> u32 {
		let instr_pc = self.pc;
		let op = bus.read32(instr_pc);
		bus.open_bus = op;
		self.pc = instr_pc.wrapping_add(4);
		self.r[15] = instr_pc.wrapping_add(8);

		let cond = op >> 28;
		if cond != 0xE && !self.cond_pass(cond) {
			return 1;
		}

		// BX Rn: xxxx 0001 0010 1111 1111 1111 0001 Rn
		if (op & 0x0FFFFFF0) == 0x012FFF10 {
			let rn = (op & 0xF) as usize;
			let target = self.r[rn];
			if (target & 1) != 0 {
				self.cpsr |= FLAG_T;
			} else {
				self.cpsr &= !FLAG_T;
			}
			self.set_pc(target);
			return 3;
		}

		// SWI
		if (op & 0x0F000000) == 0x0F000000 {
			let swi_num = ((op >> 16) & 0xFF) as u8;
			handle_swi(self, bus, swi_num);
			return 3;
		}

		// B / BL
		if (op & 0x0E000000) == 0x0A000000 {
			if (op & 0x01000000) != 0 {
				self.r[14] = instr_pc.wrapping_add(4);
			}
			let offset = (((op & 0x00FFFFFF) << 8) as i32) >> 6;
			let target = self.r[15].wrapping_add(offset as u32);
			self.set_pc(target);
			return 3;
		}

		// Block Data Transfer (LDM / STM)
		if (op & 0x0E000000) == 0x08000000 {
			return self.arm_block_transfer(bus, op);
		}

		// Single Data Transfer (LDR / STR / LDRB / STRB)
		if (op & 0x0C000000) == 0x04000000 {
			return self.arm_single_transfer(bus, op);
		}

		// Multiply & Multiply-Accumulate / Long Multiply / SWP / Halfword Transfer
		if (op & 0x0E000000) == 0x00000000 && (op & 0x00000090) == 0x00000090 {
			// SWP / SWPB
			if (op & 0x0FB00FF0) == 0x01000090 {
				let byte = (op & (1 << 22)) != 0;
				let rn = ((op >> 16) & 0xF) as usize;
				let rd = ((op >> 12) & 0xF) as usize;
				let rm = (op & 0xF) as usize;
				let addr = self.r[rn];
				if byte {
					let old = bus.read8(addr) as u32;
					bus.write8(addr, self.r[rm] as u8);
					self.r[rd] = old;
				} else {
					let old = bus.read32(addr).rotate_right((addr & 3) * 8);
					bus.write32(addr, self.r[rm]);
					self.r[rd] = old;
				}
				return 4;
			}
			// MUL / MLA
			if (op & 0x0FC000F0) == 0x00000090 {
				let acc = (op & (1 << 21)) != 0;
				let set_f = (op & (1 << 20)) != 0;
				let rd = ((op >> 16) & 0xF) as usize;
				let rn = ((op >> 12) & 0xF) as usize;
				let rs = ((op >> 8) & 0xF) as usize;
				let rm = (op & 0xF) as usize;
				let mut res = self.r[rm].wrapping_mul(self.r[rs]);
				if acc { res = res.wrapping_add(self.r[rn]); }
				self.r[rd] = res;
				if set_f { self.set_nz(res); }
				return 3;
			}
			// UMULL / UMLAL / SMULL / SMLAL
			if (op & 0x0F8000F0) == 0x00800090 {
				let signed = (op & (1 << 22)) != 0;
				let acc = (op & (1 << 21)) != 0;
				let set_f = (op & (1 << 20)) != 0;
				let rd_hi = ((op >> 16) & 0xF) as usize;
				let rd_lo = ((op >> 12) & 0xF) as usize;
				let rs = ((op >> 8) & 0xF) as usize;
				let rm = (op & 0xF) as usize;
				let mut prod: u64 = if signed {
					((self.r[rm] as i32 as i64).wrapping_mul(self.r[rs] as i32 as i64)) as u64
				} else {
					(self.r[rm] as u64).wrapping_mul(self.r[rs] as u64)
				};
				if acc {
					let cur = ((self.r[rd_hi] as u64) << 32) | (self.r[rd_lo] as u64);
					prod = prod.wrapping_add(cur);
				}
				self.r[rd_lo] = prod as u32;
				self.r[rd_hi] = (prod >> 32) as u32;
				if set_f {
					self.cpsr &= !(FLAG_N | FLAG_Z);
					if (prod & (1u64 << 63)) != 0 { self.cpsr |= FLAG_N; }
					if prod == 0 { self.cpsr |= FLAG_Z; }
				}
				return 4;
			}
			// Halfword / Signed Data Transfer
			if (op & 0x00000060) != 0 {
				return self.arm_halfword_transfer(bus, op);
			}
		}

		// MRS / MSR
		if (op & 0x0FBF0FFF) == 0x010F0000 {
			let use_spsr = (op & (1 << 22)) != 0;
			let rd = ((op >> 12) & 0xF) as usize;
			self.r[rd] = if use_spsr { self.spsr } else { self.cpsr };
			return 1;
		}
		if (op & 0x0DB0F000) == 0x0120F000 {
			let imm = (op & (1 << 25)) != 0;
			let use_spsr = (op & (1 << 22)) != 0;
			let val = if imm {
				let rot = ((op >> 8) & 0xF) * 2;
				(op & 0xFF).rotate_right(rot)
			} else {
				self.r[(op & 0xF) as usize]
			};
			let mut mask = 0u32;
			if (op & (1 << 16)) != 0 { mask |= 0x000000FF; }
			if (op & (1 << 17)) != 0 { mask |= 0x0000FF00; }
			if (op & (1 << 18)) != 0 { mask |= 0x00FF0000; }
			if (op & (1 << 19)) != 0 { mask |= 0xFF000000; }
			if use_spsr {
				self.spsr = (self.spsr & !mask) | (val & mask);
			} else {
				let new_cpsr = (self.cpsr & !mask) | (val & mask);
				let new_mode = new_cpsr & 0x1F;
				self.cpsr = (new_cpsr & !0x1F) | self.mode();
				self.switch_mode(new_mode);
			}
			return 1;
		}

		// Data Processing
		if (op & 0x0C000000) == 0x00000000 {
			return self.arm_data_proc(op);
		}

		1
	}

	fn arm_data_proc(&mut self, op: u32) -> u32 {
		let imm = (op & (1 << 25)) != 0;
		let opcode = (op >> 21) & 0xF;
		let set_f = (op & (1 << 20)) != 0;
		let rn = ((op >> 16) & 0xF) as usize;
		let rd = ((op >> 12) & 0xF) as usize;

		let mut rn_val = self.r[rn];
		let (op2, shift_c) = if imm {
			let rot = ((op >> 8) & 0xF) * 2;
			let v = (op & 0xFF).rotate_right(rot);
			let c = if rot == 0 { (self.cpsr & FLAG_C) != 0 } else { (v & 0x80000000) != 0 };
			(v, c)
		} else {
			let rm = (op & 0xF) as usize;
			let stype = (op >> 5) & 3;
			let reg_shift = (op & (1 << 4)) != 0;
			let mut rm_val = self.r[rm];
			let amt = if reg_shift {
				if rn == 15 { rn_val = rn_val.wrapping_add(4); }
				if rm == 15 { rm_val = rm_val.wrapping_add(4); }
				self.r[((op >> 8) & 0xF) as usize] & 0xFF
			} else {
				(op >> 7) & 0x1F
			};
			self.shift_operand(rm_val, stype, amt, reg_shift)
		};

		let mut write_rd = true;
		let res = match opcode {
			0x0 => { let r = rn_val & op2; if set_f && rd != 15 { self.set_nz(r); self.set_c(shift_c); } r }
			0x1 => { let r = rn_val ^ op2; if set_f && rd != 15 { self.set_nz(r); self.set_c(shift_c); } r }
			0x2 => if set_f && rd != 15 { self.sub_flags(rn_val, op2) } else { rn_val.wrapping_sub(op2) }
			0x3 => if set_f && rd != 15 { self.sub_flags(op2, rn_val) } else { op2.wrapping_sub(rn_val) }
			0x4 => if set_f && rd != 15 { self.add_flags(rn_val, op2) } else { rn_val.wrapping_add(op2) }
			0x5 => if set_f && rd != 15 { self.adc_flags(rn_val, op2) } else { rn_val.wrapping_add(op2).wrapping_add(u32::from((self.cpsr & FLAG_C) != 0)) }
			0x6 => if set_f && rd != 15 { self.sbc_flags(rn_val, op2) } else { rn_val.wrapping_sub(op2).wrapping_sub(u32::from((self.cpsr & FLAG_C) == 0)) }
			0x7 => if set_f && rd != 15 { self.sbc_flags(op2, rn_val) } else { op2.wrapping_sub(rn_val).wrapping_sub(u32::from((self.cpsr & FLAG_C) == 0)) }
			0x8 => { write_rd = false; let r = rn_val & op2; self.set_nz(r); self.set_c(shift_c); r }
			0x9 => { write_rd = false; let r = rn_val ^ op2; self.set_nz(r); self.set_c(shift_c); r }
			0xA => { write_rd = false; self.sub_flags(rn_val, op2) }
			0xB => { write_rd = false; self.add_flags(rn_val, op2) }
			0xC => { let r = rn_val | op2; if set_f && rd != 15 { self.set_nz(r); self.set_c(shift_c); } r }
			0xD => { if set_f && rd != 15 { self.set_nz(op2); self.set_c(shift_c); } op2 }
			0xE => { let r = rn_val & !op2; if set_f && rd != 15 { self.set_nz(r); self.set_c(shift_c); } r }
			_ => { let r = !op2; if set_f && rd != 15 { self.set_nz(r); self.set_c(shift_c); } r }
		};

		if write_rd {
			if rd == 15 {
				if set_f {
					let restored = self.spsr;
					let new_mode = restored & 0x1F;
					self.cpsr = (restored & !0x1F) | self.mode();
					self.switch_mode(new_mode);
				}
				self.set_pc(res);
				return 3;
			} else {
				self.r[rd] = res;
			}
		}
		1
	}

	fn arm_single_transfer(&mut self, bus: &mut GbaBus, op: u32) -> u32 {
		let reg_off = (op & (1 << 25)) != 0;
		let pre = (op & (1 << 24)) != 0;
		let up = (op & (1 << 23)) != 0;
		let byte = (op & (1 << 22)) != 0;
		let writeback = (op & (1 << 21)) != 0;
		let load = (op & (1 << 20)) != 0;
		let rn = ((op >> 16) & 0xF) as usize;
		let rd = ((op >> 12) & 0xF) as usize;

		let off = if reg_off {
			let rm = (op & 0xF) as usize;
			let stype = (op >> 5) & 3;
			let amt = (op >> 7) & 0x1F;
			self.shift_operand(self.r[rm], stype, amt, false).0
		} else {
			op & 0xFFF
		};

		let base = self.r[rn];
		let adj = if up { base.wrapping_add(off) } else { base.wrapping_sub(off) };
		let addr = if pre { adj } else { base };

		if load {
			let val = if byte {
				bus.read8(addr) as u32
			} else {
				bus.read32(addr).rotate_right((addr & 3) * 8)
			};
			if !pre || writeback {
				self.r[rn] = adj;
			}
			if rd == 15 {
				self.set_pc(val);
				return 5;
			} else {
				self.r[rd] = val;
			}
			3
		} else {
			let val = if rd == 15 { self.r[15].wrapping_add(4) } else { self.r[rd] };
			if byte {
				bus.write8(addr, val as u8);
			} else {
				bus.write32(addr, val);
			}
			if !pre || writeback {
				self.r[rn] = adj;
			}
			2
		}
	}

	fn arm_halfword_transfer(&mut self, bus: &mut GbaBus, op: u32) -> u32 {
		let pre = (op & (1 << 24)) != 0;
		let up = (op & (1 << 23)) != 0;
		let imm = (op & (1 << 22)) != 0;
		let writeback = (op & (1 << 21)) != 0;
		let load = (op & (1 << 20)) != 0;
		let rn = ((op >> 16) & 0xF) as usize;
		let rd = ((op >> 12) & 0xF) as usize;
		let sh = (op >> 5) & 3;

		let off = if imm {
			((op >> 4) & 0xF0) | (op & 0x0F)
		} else {
			self.r[(op & 0xF) as usize]
		};

		let base = self.r[rn];
		let adj = if up { base.wrapping_add(off) } else { base.wrapping_sub(off) };
		let addr = if pre { adj } else { base };

		if load {
			let val = match sh {
				1 => (bus.read16(addr) as u32).rotate_right((addr & 1) * 8),
				2 => (bus.read8(addr) as i8 as i32) as u32,
				3 => {
					if (addr & 1) != 0 {
						(bus.read8(addr) as i8 as i32) as u32
					} else {
						(bus.read16(addr) as i16 as i32) as u32
					}
				}
				_ => 0,
			};
			if !pre || writeback {
				self.r[rn] = adj;
			}
			if rd == 15 {
				self.set_pc(val);
				return 5;
			} else {
				self.r[rd] = val;
			}
			3
		} else {
			let val = if rd == 15 { self.r[15].wrapping_add(4) } else { self.r[rd] };
			if sh == 1 {
				bus.write16(addr, val as u16);
			}
			if !pre || writeback {
				self.r[rn] = adj;
			}
			2
		}
	}

	fn arm_block_transfer(&mut self, bus: &mut GbaBus, op: u32) -> u32 {
		let pre = (op & (1 << 24)) != 0;
		let up = (op & (1 << 23)) != 0;
		let s_bit = (op & (1 << 22)) != 0;
		let writeback = (op & (1 << 21)) != 0;
		let load = (op & (1 << 20)) != 0;
		let rn = ((op >> 16) & 0xF) as usize;
		let rlist = op & 0xFFFF;
		let count = rlist.count_ones();

		let base = self.r[rn];
		let total = if count == 0 { 64 } else { count * 4 };
		let final_base = if up { base.wrapping_add(total) } else { base.wrapping_sub(total) };
		let mut addr = if up {
			if pre { base.wrapping_add(4) } else { base }
		} else if pre {
			final_base
		} else {
			final_base.wrapping_add(4)
		};

		let user_bank = s_bit && (!load || (rlist & (1 << 15)) == 0);
		let saved_mode = self.mode();
		if user_bank {
			self.switch_mode(MODE_USR);
		}

		if count == 0 {
			if load {
				let v = bus.read32(addr);
				self.set_pc(v);
			} else {
				bus.write32(addr, self.r[15].wrapping_add(4));
			}
			if writeback { self.r[rn] = final_base; }
			if user_bank { self.switch_mode(saved_mode); }
			return 4;
		}

		if load {
			for i in 0..16 {
				if (rlist & (1 << i)) != 0 {
					let v = bus.read32(addr);
					addr = addr.wrapping_add(4);
					if i == 15 {
						if s_bit {
							let restored = self.spsr;
							let new_mode = restored & 0x1F;
							self.cpsr = (restored & !0x1F) | self.mode();
							self.switch_mode(new_mode);
						}
						self.set_pc(v);
					} else {
						self.r[i] = v;
					}
				}
			}
			if writeback && (rlist & (1 << rn)) == 0 {
				self.r[rn] = final_base;
			}
		} else {
			let mut first = true;
			for i in 0..16 {
				if (rlist & (1 << i)) != 0 {
					let v = if i == 15 {
						self.r[15].wrapping_add(4)
					} else if i == rn && !first && writeback {
						final_base
					} else {
						self.r[i]
					};
					bus.write32(addr, v);
					addr = addr.wrapping_add(4);
					first = false;
				}
			}
			if writeback {
				self.r[rn] = final_base;
			}
		}

		if user_bank {
			self.switch_mode(saved_mode);
		}
		2 + count
	}

	fn step_thumb(&mut self, bus: &mut GbaBus) -> u32 {
		let instr_pc = self.pc;
		let op = bus.read16(instr_pc);
		bus.open_bus = (op as u32) | ((op as u32) << 16);
		self.pc = instr_pc.wrapping_add(2);
		self.r[15] = instr_pc.wrapping_add(4);

		let hi5 = op >> 11;
		match hi5 {
			// Format 1: Move shifted register (LSL, LSR, ASR)
			0x00..=0x02 => {
				let rd = (op & 7) as usize;
				let rs = ((op >> 3) & 7) as usize;
				let amt = ((op >> 6) & 0x1F) as u32;
				let (res, c) = self.shift_operand(self.r[rs], hi5 as u32, amt, false);
				self.r[rd] = res;
				self.set_nz(res);
				if !(hi5 == 0 && amt == 0) {
					self.set_c(c);
				}
				1
			}
			// Format 2: Add / Subtract
			0x03 => {
				let rd = (op & 7) as usize;
				let rs = ((op >> 3) & 7) as usize;
				let rn_imm = ((op >> 6) & 7) as u32;
				let is_sub = (op & (1 << 9)) != 0;
				let is_imm = (op & (1 << 10)) != 0;
				let rhs = if is_imm { rn_imm } else { self.r[rn_imm as usize] };
				let lhs = self.r[rs];
				self.r[rd] = if is_sub { self.sub_flags(lhs, rhs) } else { self.add_flags(lhs, rhs) };
				1
			}
			// Format 3: MOV / CMP / ADD / SUB immediate
			0x04 => {
				let rd = ((op >> 8) & 7) as usize;
				let imm = (op & 0xFF) as u32;
				self.r[rd] = imm;
				self.set_nz(imm);
				1
			}
			0x05 => {
				let rd = ((op >> 8) & 7) as usize;
				let imm = (op & 0xFF) as u32;
				self.sub_flags(self.r[rd], imm);
				1
			}
			0x06 => {
				let rd = ((op >> 8) & 7) as usize;
				let imm = (op & 0xFF) as u32;
				self.r[rd] = self.add_flags(self.r[rd], imm);
				1
			}
			0x07 => {
				let rd = ((op >> 8) & 7) as usize;
				let imm = (op & 0xFF) as u32;
				self.r[rd] = self.sub_flags(self.r[rd], imm);
				1
			}
			// Formats 4 & 5 & 6
			0x08 => {
				if (op & 0x0400) == 0 {
					// Format 4: ALU operations
					let rd = (op & 7) as usize;
					let rs = ((op >> 3) & 7) as usize;
					let alu = (op >> 6) & 0xF;
					let a = self.r[rd];
					let b = self.r[rs];
					match alu {
						0x0 => { let r = a & b; self.r[rd] = r; self.set_nz(r); }
						0x1 => { let r = a ^ b; self.r[rd] = r; self.set_nz(r); }
						0x2 => { let (r, c) = self.shift_operand(a, 0, b & 0xFF, true); self.r[rd] = r; self.set_nz(r); self.set_c(c); }
						0x3 => { let (r, c) = self.shift_operand(a, 1, b & 0xFF, true); self.r[rd] = r; self.set_nz(r); self.set_c(c); }
						0x4 => { let (r, c) = self.shift_operand(a, 2, b & 0xFF, true); self.r[rd] = r; self.set_nz(r); self.set_c(c); }
						0x5 => { self.r[rd] = self.adc_flags(a, b); }
						0x6 => { self.r[rd] = self.sbc_flags(a, b); }
						0x7 => { let (r, c) = self.shift_operand(a, 3, b & 0xFF, true); self.r[rd] = r; self.set_nz(r); self.set_c(c); }
						0x8 => { self.set_nz(a & b); }
						0x9 => { self.r[rd] = self.sub_flags(0, b); }
						0xA => { self.sub_flags(a, b); }
						0xB => { self.add_flags(a, b); }
						0xC => { let r = a | b; self.r[rd] = r; self.set_nz(r); }
						0xD => { let r = a.wrapping_mul(b); self.r[rd] = r; self.set_nz(r); }
						0xE => { let r = a & !b; self.r[rd] = r; self.set_nz(r); }
						_ => { let r = !b; self.r[rd] = r; self.set_nz(r); }
					}
					1
				} else {
					// Format 5: Hi register operations / BX
					let sub = (op >> 8) & 3;
					let h1 = ((op >> 7) & 1) as usize;
					let h2 = ((op >> 6) & 1) as usize;
					let rd = (h1 << 3) | ((op & 7) as usize);
					let rs = (h2 << 3) | (((op >> 3) & 7) as usize);
					match sub {
						0 => {
							let res = self.r[rd].wrapping_add(self.r[rs]);
							if rd == 15 { self.set_pc(res); return 3; }
							self.r[rd] = res;
						}
						1 => {
							self.sub_flags(self.r[rd], self.r[rs]);
						}
						2 => {
							let res = self.r[rs];
							if rd == 15 { self.set_pc(res); return 3; }
							self.r[rd] = res;
						}
						_ => {
							let target = self.r[rs];
							if (target & 1) != 0 {
								self.cpsr |= FLAG_T;
							} else {
								self.cpsr &= !FLAG_T;
							}
							self.set_pc(target);
							return 3;
						}
					}
					1
				}
			}
			// Format 6: PC-relative load
			0x09 => {
				let rd = ((op >> 8) & 7) as usize;
				let imm = ((op & 0xFF) as u32) << 2;
				let addr = (self.r[15] & !3).wrapping_add(imm);
				self.r[rd] = bus.read32(addr);
				3
			}
			// Formats 7 & 8: Load/store with register offset
			0x0A | 0x0B => {
				let rd = (op & 7) as usize;
				let rb = ((op >> 3) & 7) as usize;
				let ro = ((op >> 6) & 7) as usize;
				let addr = self.r[rb].wrapping_add(self.r[ro]);
				let mode = (op >> 9) & 7;
				match mode {
					0 => { bus.write32(addr, self.r[rd]); 2 }
					1 => { bus.write16(addr, self.r[rd] as u16); 2 }
					2 => { bus.write8(addr, self.r[rd] as u8); 2 }
					3 => { self.r[rd] = (bus.read8(addr) as i8 as i32) as u32; 3 }
					4 => { self.r[rd] = bus.read32(addr).rotate_right((addr & 3) * 8); 3 }
					5 => { self.r[rd] = (bus.read16(addr) as u32).rotate_right((addr & 1) * 8); 3 }
					6 => { self.r[rd] = bus.read8(addr) as u32; 3 }
					_ => {
						self.r[rd] = if (addr & 1) != 0 {
							(bus.read8(addr) as i8 as i32) as u32
						} else {
							(bus.read16(addr) as i16 as i32) as u32
						};
						3
					}
				}
			}
			// Format 9: Load/store with immediate offset
			0x0C => {
				let rd = (op & 7) as usize;
				let rb = ((op >> 3) & 7) as usize;
				let imm = (((op >> 6) & 0x1F) as u32) << 2;
				bus.write32(self.r[rb].wrapping_add(imm), self.r[rd]);
				2
			}
			0x0D => {
				let rd = (op & 7) as usize;
				let rb = ((op >> 3) & 7) as usize;
				let imm = (((op >> 6) & 0x1F) as u32) << 2;
				let addr = self.r[rb].wrapping_add(imm);
				self.r[rd] = bus.read32(addr).rotate_right((addr & 3) * 8);
				3
			}
			0x0E => {
				let rd = (op & 7) as usize;
				let rb = ((op >> 3) & 7) as usize;
				let imm = ((op >> 6) & 0x1F) as u32;
				bus.write8(self.r[rb].wrapping_add(imm), self.r[rd] as u8);
				2
			}
			0x0F => {
				let rd = (op & 7) as usize;
				let rb = ((op >> 3) & 7) as usize;
				let imm = ((op >> 6) & 0x1F) as u32;
				self.r[rd] = bus.read8(self.r[rb].wrapping_add(imm)) as u32;
				3
			}
			// Format 10: Load/store halfword
			0x10 => {
				let rd = (op & 7) as usize;
				let rb = ((op >> 3) & 7) as usize;
				let imm = (((op >> 6) & 0x1F) as u32) << 1;
				bus.write16(self.r[rb].wrapping_add(imm), self.r[rd] as u16);
				2
			}
			0x11 => {
				let rd = (op & 7) as usize;
				let rb = ((op >> 3) & 7) as usize;
				let imm = (((op >> 6) & 0x1F) as u32) << 1;
				let addr = self.r[rb].wrapping_add(imm);
				self.r[rd] = (bus.read16(addr) as u32).rotate_right((addr & 1) * 8);
				3
			}
			// Format 11: SP-relative load/store
			0x12 => {
				let rd = ((op >> 8) & 7) as usize;
				let imm = ((op & 0xFF) as u32) << 2;
				bus.write32(self.r[13].wrapping_add(imm), self.r[rd]);
				2
			}
			0x13 => {
				let rd = ((op >> 8) & 7) as usize;
				let imm = ((op & 0xFF) as u32) << 2;
				let addr = self.r[13].wrapping_add(imm);
				self.r[rd] = bus.read32(addr).rotate_right((addr & 3) * 8);
				3
			}
			// Format 12: Load address (PC / SP)
			0x14 => {
				let rd = ((op >> 8) & 7) as usize;
				let imm = ((op & 0xFF) as u32) << 2;
				self.r[rd] = (self.r[15] & !3).wrapping_add(imm);
				1
			}
			0x15 => {
				let rd = ((op >> 8) & 7) as usize;
				let imm = ((op & 0xFF) as u32) << 2;
				self.r[rd] = self.r[13].wrapping_add(imm);
				1
			}
			// Format 13 & 14: Add offset to SP / PUSH / POP
			0x16 | 0x17 => {
				if (op & 0xFF00) == 0xB000 {
					let imm = ((op & 0x7F) as u32) << 2;
					if (op & 0x80) != 0 {
						self.r[13] = self.r[13].wrapping_sub(imm);
					} else {
						self.r[13] = self.r[13].wrapping_add(imm);
					}
					1
				} else if (op & 0x0600) == 0x0400 {
					let load = (op & 0x0800) != 0;
					let pclr = (op & 0x0100) != 0;
					let rlist = op & 0xFF;
					let count = rlist.count_ones() + u32::from(pclr);
					if load {
						let mut sp = self.r[13];
						for i in 0..8 {
							if (rlist & (1 << i)) != 0 {
								self.r[i] = bus.read32(sp);
								sp = sp.wrapping_add(4);
							}
						}
						if pclr {
							let ret = bus.read32(sp);
							sp = sp.wrapping_add(4);
							self.r[13] = sp;
							self.set_pc(ret);
							return 3 + count;
						}
						self.r[13] = sp;
					} else {
						let mut sp = self.r[13].wrapping_sub(count * 4);
						self.r[13] = sp;
						for i in 0..8 {
							if (rlist & (1 << i)) != 0 {
								bus.write32(sp, self.r[i]);
								sp = sp.wrapping_add(4);
							}
						}
						if pclr {
							bus.write32(sp, self.r[14]);
						}
					}
					2 + count
				} else {
					1
				}
			}
			// Format 15: Multiple load/store (STMIA / LDMIA)
			0x18 | 0x19 => {
				let load = hi5 == 0x19;
				let rb = ((op >> 8) & 7) as usize;
				let rlist = op & 0xFF;
				let count = rlist.count_ones();
				let mut addr = self.r[rb];
				if count == 0 {
					if load {
						let v = bus.read32(addr);
						self.set_pc(v);
					} else {
						bus.write32(addr, self.r[15].wrapping_add(2));
					}
					self.r[rb] = addr.wrapping_add(64);
					return 4;
				}
				if load {
					for i in 0..8 {
						if (rlist & (1 << i)) != 0 {
							self.r[i] = bus.read32(addr);
							addr = addr.wrapping_add(4);
						}
					}
					if (rlist & (1 << rb)) == 0 {
						self.r[rb] = addr;
					}
				} else {
					for i in 0..8 {
						if (rlist & (1 << i)) != 0 {
							bus.write32(addr, self.r[i]);
							addr = addr.wrapping_add(4);
						}
					}
					self.r[rb] = addr;
				}
				2 + count
			}
			// Format 16 & 17: Conditional branch / SWI
			0x1A | 0x1B => {
				let cond = ((op >> 8) & 0xF) as u32;
				if cond == 0xF {
					// SWI
					handle_swi(self, bus, (op & 0xFF) as u8);
					3
				} else if cond < 0xE {
					if self.cond_pass(cond) {
						let off = ((op & 0xFF) as i8 as i32) << 1;
						let target = self.r[15].wrapping_add(off as u32);
						self.set_pc(target);
						3
					} else {
						1
					}
				} else {
					1
				}
			}
			// Format 18: Unconditional branch
			0x1C => {
				let off = (((op & 0x07FF) as i32) << 21) >> 20;
				let target = self.r[15].wrapping_add(off as u32);
				self.set_pc(target);
				3
			}
			// Format 19: Long branch with link (prefix)
			0x1E => {
				let off = (((op & 0x07FF) as i32) << 21) >> 9;
				self.r[14] = self.r[15].wrapping_add(off as u32);
				1
			}
			// Format 19: Long branch with link (suffix)
			0x1F => {
				let next = instr_pc.wrapping_add(2) | 1;
				let target = self.r[14].wrapping_add(((op & 0x07FF) as u32) << 1);
				self.r[14] = next;
				self.set_pc(target);
				3
			}
			_ => 1,
		}
	}
}
