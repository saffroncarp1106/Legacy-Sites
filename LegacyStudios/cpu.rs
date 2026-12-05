//! MOS 6502 (Ricoh 2A03) CPU core for the NES.

pub trait Bus {
	fn read(&mut self, addr: u16) -> u8;
	fn write(&mut self, addr: u16, val: u8);
}

const FLAG_C: u8 = 0x01;
const FLAG_Z: u8 = 0x02;
const FLAG_I: u8 = 0x04;
const FLAG_D: u8 = 0x08;
const FLAG_B: u8 = 0x10;
const FLAG_U: u8 = 0x20;
const FLAG_V: u8 = 0x40;
const FLAG_N: u8 = 0x80;

#[derive(Clone)]
pub struct Cpu {
	pub a: u8,
	pub x: u8,
	pub y: u8,
	pub sp: u8,
	pub pc: u16,
	pub p: u8,
	pub stall_cycles: u32,
}

impl Cpu {
	pub fn new() -> Self {
		Self {
			a: 0,
			x: 0,
			y: 0,
			sp: 0xFD,
			pc: 0,
			p: FLAG_I | FLAG_U,
			stall_cycles: 0,
		}
	}

	pub fn reset(&mut self, bus: &mut impl Bus) {
		self.a = 0;
		self.x = 0;
		self.y = 0;
		self.sp = 0xFD;
		self.p = FLAG_I | FLAG_U;
		self.stall_cycles = 0;
		let lo = bus.read(0xFFFC) as u16;
		let hi = bus.read(0xFFFD) as u16;
		self.pc = (hi << 8) | lo;
	}

	pub fn nmi(&mut self, bus: &mut impl Bus) -> u32 {
		self.push16(bus, self.pc);
		self.push(bus, (self.p & !FLAG_B) | FLAG_U);
		self.p |= FLAG_I;
		let lo = bus.read(0xFFFA) as u16;
		let hi = bus.read(0xFFFB) as u16;
		self.pc = (hi << 8) | lo;
		7
	}

	#[allow(dead_code)]
	pub fn irq(&mut self, bus: &mut impl Bus) -> u32 {
		if (self.p & FLAG_I) != 0 {
			return 0;
		}
		self.push16(bus, self.pc);
		self.push(bus, (self.p & !FLAG_B) | FLAG_U);
		self.p |= FLAG_I;
		let lo = bus.read(0xFFFE) as u16;
		let hi = bus.read(0xFFFF) as u16;
		self.pc = (hi << 8) | lo;
		7
	}

	#[inline]
	fn set_zn(&mut self, val: u8) {
		if val == 0 {
			self.p |= FLAG_Z;
		} else {
			self.p &= !FLAG_Z;
		}
		if (val & 0x80) != 0 {
			self.p |= FLAG_N;
		} else {
			self.p &= !FLAG_N;
		}
	}

	#[inline]
	fn set_flag(&mut self, flag: u8, cond: bool) {
		if cond {
			self.p |= flag;
		} else {
			self.p &= !flag;
		}
	}

	#[inline]
	fn fetch(&mut self, bus: &mut impl Bus) -> u8 {
		let val = bus.read(self.pc);
		self.pc = self.pc.wrapping_add(1);
		val
	}

	#[inline]
	fn fetch16(&mut self, bus: &mut impl Bus) -> u16 {
		let lo = self.fetch(bus) as u16;
		let hi = self.fetch(bus) as u16;
		(hi << 8) | lo
	}

	#[inline]
	fn push(&mut self, bus: &mut impl Bus, val: u8) {
		bus.write(0x0100 | (self.sp as u16), val);
		self.sp = self.sp.wrapping_sub(1);
	}

	#[inline]
	fn pop(&mut self, bus: &mut impl Bus) -> u8 {
		self.sp = self.sp.wrapping_add(1);
		bus.read(0x0100 | (self.sp as u16))
	}

	#[inline]
	fn push16(&mut self, bus: &mut impl Bus, val: u16) {
		self.push(bus, (val >> 8) as u8);
		self.push(bus, val as u8);
	}

	#[inline]
	fn pop16(&mut self, bus: &mut impl Bus) -> u16 {
		let lo = self.pop(bus) as u16;
		let hi = self.pop(bus) as u16;
		(hi << 8) | lo
	}

	// Addressing mode helpers: return (address, page_crossed)
	#[inline]
	fn zp(&mut self, bus: &mut impl Bus) -> u16 {
		self.fetch(bus) as u16
	}

	#[inline]
	fn zpx(&mut self, bus: &mut impl Bus) -> u16 {
		self.fetch(bus).wrapping_add(self.x) as u16
	}

	#[inline]
	fn zpy(&mut self, bus: &mut impl Bus) -> u16 {
		self.fetch(bus).wrapping_add(self.y) as u16
	}

	#[inline]
	fn abs(&mut self, bus: &mut impl Bus) -> u16 {
		self.fetch16(bus)
	}

	#[inline]
	fn absx(&mut self, bus: &mut impl Bus) -> (u16, bool) {
		let base = self.fetch16(bus);
		let addr = base.wrapping_add(self.x as u16);
		(addr, (base & 0xFF00) != (addr & 0xFF00))
	}

	#[inline]
	fn absy(&mut self, bus: &mut impl Bus) -> (u16, bool) {
		let base = self.fetch16(bus);
		let addr = base.wrapping_add(self.y as u16);
		(addr, (base & 0xFF00) != (addr & 0xFF00))
	}

	#[inline]
	fn indx(&mut self, bus: &mut impl Bus) -> u16 {
		let ptr = self.fetch(bus).wrapping_add(self.x);
		let lo = bus.read(ptr as u16) as u16;
		let hi = bus.read(ptr.wrapping_add(1) as u16) as u16;
		(hi << 8) | lo
	}

	#[inline]
	fn indy(&mut self, bus: &mut impl Bus) -> (u16, bool) {
		let ptr = self.fetch(bus);
		let lo = bus.read(ptr as u16) as u16;
		let hi = bus.read(ptr.wrapping_add(1) as u16) as u16;
		let base = (hi << 8) | lo;
		let addr = base.wrapping_add(self.y as u16);
		(addr, (base & 0xFF00) != (addr & 0xFF00))
	}

	#[inline]
	fn adc(&mut self, val: u8) {
		let carry = (self.p & FLAG_C) as u16;
		let sum = (self.a as u16) + (val as u16) + carry;
		let res = sum as u8;
		self.set_flag(FLAG_C, sum > 0xFF);
		self.set_flag(FLAG_V, (!(self.a ^ val) & (self.a ^ res) & 0x80) != 0);
		self.a = res;
		self.set_zn(res);
	}

	#[inline]
	fn cmp(&mut self, reg: u8, val: u8) {
		self.set_flag(FLAG_C, reg >= val);
		self.set_zn(reg.wrapping_sub(val));
	}

	#[inline]
	fn branch(&mut self, bus: &mut impl Bus, cond: bool) -> u32 {
		let offset = self.fetch(bus) as i8;
		if !cond {
			return 2;
		}
		let old_pc = self.pc;
		self.pc = self.pc.wrapping_add(offset as i16 as u16);
		if (old_pc & 0xFF00) != (self.pc & 0xFF00) {
			4
		} else {
			3
		}
	}

	pub fn step(&mut self, bus: &mut impl Bus) -> u32 {
		if self.stall_cycles > 0 {
			let c = self.stall_cycles;
			self.stall_cycles = 0;
			return c;
		}

		let op = self.fetch(bus);
		match op {
			// LDA
			0xA9 => { let v = self.fetch(bus); self.a = v; self.set_zn(v); 2 }
			0xA5 => { let a = self.zp(bus); let v = bus.read(a); self.a = v; self.set_zn(v); 3 }
			0xB5 => { let a = self.zpx(bus); let v = bus.read(a); self.a = v; self.set_zn(v); 4 }
			0xAD => { let a = self.abs(bus); let v = bus.read(a); self.a = v; self.set_zn(v); 4 }
			0xBD => { let (a, c) = self.absx(bus); let v = bus.read(a); self.a = v; self.set_zn(v); 4 + u32::from(c) }
			0xB9 => { let (a, c) = self.absy(bus); let v = bus.read(a); self.a = v; self.set_zn(v); 4 + u32::from(c) }
			0xA1 => { let a = self.indx(bus); let v = bus.read(a); self.a = v; self.set_zn(v); 6 }
			0xB1 => { let (a, c) = self.indy(bus); let v = bus.read(a); self.a = v; self.set_zn(v); 5 + u32::from(c) }

			// LDX
			0xA2 => { let v = self.fetch(bus); self.x = v; self.set_zn(v); 2 }
			0xA6 => { let a = self.zp(bus); let v = bus.read(a); self.x = v; self.set_zn(v); 3 }
			0xB6 => { let a = self.zpy(bus); let v = bus.read(a); self.x = v; self.set_zn(v); 4 }
			0xAE => { let a = self.abs(bus); let v = bus.read(a); self.x = v; self.set_zn(v); 4 }
			0xBE => { let (a, c) = self.absy(bus); let v = bus.read(a); self.x = v; self.set_zn(v); 4 + u32::from(c) }

			// LDY
			0xA0 => { let v = self.fetch(bus); self.y = v; self.set_zn(v); 2 }
			0xA4 => { let a = self.zp(bus); let v = bus.read(a); self.y = v; self.set_zn(v); 3 }
			0xB4 => { let a = self.zpx(bus); let v = bus.read(a); self.y = v; self.set_zn(v); 4 }
			0xAC => { let a = self.abs(bus); let v = bus.read(a); self.y = v; self.set_zn(v); 4 }
			0xBC => { let (a, c) = self.absx(bus); let v = bus.read(a); self.y = v; self.set_zn(v); 4 + u32::from(c) }

			// STA
			0x85 => { let a = self.zp(bus); bus.write(a, self.a); 3 }
			0x95 => { let a = self.zpx(bus); bus.write(a, self.a); 4 }
			0x8D => { let a = self.abs(bus); bus.write(a, self.a); 4 }
			0x9D => { let (a, _) = self.absx(bus); bus.write(a, self.a); 5 }
			0x99 => { let (a, _) = self.absy(bus); bus.write(a, self.a); 5 }
			0x81 => { let a = self.indx(bus); bus.write(a, self.a); 6 }
			0x91 => { let (a, _) = self.indy(bus); bus.write(a, self.a); 6 }

			// STX
			0x86 => { let a = self.zp(bus); bus.write(a, self.x); 3 }
			0x96 => { let a = self.zpy(bus); bus.write(a, self.x); 4 }
			0x8E => { let a = self.abs(bus); bus.write(a, self.x); 4 }

			// STY
			0x84 => { let a = self.zp(bus); bus.write(a, self.y); 3 }
			0x94 => { let a = self.zpx(bus); bus.write(a, self.y); 4 }
			0x8C => { let a = self.abs(bus); bus.write(a, self.y); 4 }

			// Register transfers
			0xAA => { self.x = self.a; self.set_zn(self.x); 2 } // TAX
			0xA8 => { self.y = self.a; self.set_zn(self.y); 2 } // TAY
			0xBA => { self.x = self.sp; self.set_zn(self.x); 2 } // TSX
			0x8A => { self.a = self.x; self.set_zn(self.a); 2 } // TXA
			0x9A => { self.sp = self.x; 2 } // TXS
			0x98 => { self.a = self.y; self.set_zn(self.a); 2 } // TYA

			// Stack
			0x48 => { self.push(bus, self.a); 3 } // PHA
			0x08 => { self.push(bus, self.p | FLAG_B | FLAG_U); 3 } // PHP
			0x68 => { self.a = self.pop(bus); self.set_zn(self.a); 4 } // PLA
			0x28 => { self.p = (self.pop(bus) & !FLAG_B) | FLAG_U; 4 } // PLP

			// AND
			0x29 => { let v = self.fetch(bus); self.a &= v; self.set_zn(self.a); 2 }
			0x25 => { let a = self.zp(bus); self.a &= bus.read(a); self.set_zn(self.a); 3 }
			0x35 => { let a = self.zpx(bus); self.a &= bus.read(a); self.set_zn(self.a); 4 }
			0x2D => { let a = self.abs(bus); self.a &= bus.read(a); self.set_zn(self.a); 4 }
			0x3D => { let (a, c) = self.absx(bus); self.a &= bus.read(a); self.set_zn(self.a); 4 + u32::from(c) }
			0x39 => { let (a, c) = self.absy(bus); self.a &= bus.read(a); self.set_zn(self.a); 4 + u32::from(c) }
			0x21 => { let a = self.indx(bus); self.a &= bus.read(a); self.set_zn(self.a); 6 }
			0x31 => { let (a, c) = self.indy(bus); self.a &= bus.read(a); self.set_zn(self.a); 5 + u32::from(c) }

			// EOR
			0x49 => { let v = self.fetch(bus); self.a ^= v; self.set_zn(self.a); 2 }
			0x45 => { let a = self.zp(bus); self.a ^= bus.read(a); self.set_zn(self.a); 3 }
			0x55 => { let a = self.zpx(bus); self.a ^= bus.read(a); self.set_zn(self.a); 4 }
			0x4D => { let a = self.abs(bus); self.a ^= bus.read(a); self.set_zn(self.a); 4 }
			0x5D => { let (a, c) = self.absx(bus); self.a ^= bus.read(a); self.set_zn(self.a); 4 + u32::from(c) }
			0x59 => { let (a, c) = self.absy(bus); self.a ^= bus.read(a); self.set_zn(self.a); 4 + u32::from(c) }
			0x41 => { let a = self.indx(bus); self.a ^= bus.read(a); self.set_zn(self.a); 6 }
			0x51 => { let (a, c) = self.indy(bus); self.a ^= bus.read(a); self.set_zn(self.a); 5 + u32::from(c) }

			// ORA
			0x09 => { let v = self.fetch(bus); self.a |= v; self.set_zn(self.a); 2 }
			0x05 => { let a = self.zp(bus); self.a |= bus.read(a); self.set_zn(self.a); 3 }
			0x15 => { let a = self.zpx(bus); self.a |= bus.read(a); self.set_zn(self.a); 4 }
			0x0D => { let a = self.abs(bus); self.a |= bus.read(a); self.set_zn(self.a); 4 }
			0x1D => { let (a, c) = self.absx(bus); self.a |= bus.read(a); self.set_zn(self.a); 4 + u32::from(c) }
			0x19 => { let (a, c) = self.absy(bus); self.a |= bus.read(a); self.set_zn(self.a); 4 + u32::from(c) }
			0x01 => { let a = self.indx(bus); self.a |= bus.read(a); self.set_zn(self.a); 6 }
			0x11 => { let (a, c) = self.indy(bus); self.a |= bus.read(a); self.set_zn(self.a); 5 + u32::from(c) }

			// BIT
			0x24 => {
				let a = self.zp(bus);
				let v = bus.read(a);
				self.set_flag(FLAG_Z, (self.a & v) == 0);
				self.set_flag(FLAG_V, (v & 0x40) != 0);
				self.set_flag(FLAG_N, (v & 0x80) != 0);
				3
			}
			0x2C => {
				let a = self.abs(bus);
				let v = bus.read(a);
				self.set_flag(FLAG_Z, (self.a & v) == 0);
				self.set_flag(FLAG_V, (v & 0x40) != 0);
				self.set_flag(FLAG_N, (v & 0x80) != 0);
				4
			}

			// ADC
			0x69 => { let v = self.fetch(bus); self.adc(v); 2 }
			0x65 => { let a = self.zp(bus); let v = bus.read(a); self.adc(v); 3 }
			0x75 => { let a = self.zpx(bus); let v = bus.read(a); self.adc(v); 4 }
			0x6D => { let a = self.abs(bus); let v = bus.read(a); self.adc(v); 4 }
			0x7D => { let (a, c) = self.absx(bus); let v = bus.read(a); self.adc(v); 4 + u32::from(c) }
			0x79 => { let (a, c) = self.absy(bus); let v = bus.read(a); self.adc(v); 4 + u32::from(c) }
			0x61 => { let a = self.indx(bus); let v = bus.read(a); self.adc(v); 6 }
			0x71 => { let (a, c) = self.indy(bus); let v = bus.read(a); self.adc(v); 5 + u32::from(c) }

			// SBC (binary mode: A + !M + C)
			0xE9 | 0xEB => { let v = self.fetch(bus); self.adc(!v); 2 }
			0xE5 => { let a = self.zp(bus); let v = bus.read(a); self.adc(!v); 3 }
			0xF5 => { let a = self.zpx(bus); let v = bus.read(a); self.adc(!v); 4 }
			0xED => { let a = self.abs(bus); let v = bus.read(a); self.adc(!v); 4 }
			0xFD => { let (a, c) = self.absx(bus); let v = bus.read(a); self.adc(!v); 4 + u32::from(c) }
			0xF9 => { let (a, c) = self.absy(bus); let v = bus.read(a); self.adc(!v); 4 + u32::from(c) }
			0xE1 => { let a = self.indx(bus); let v = bus.read(a); self.adc(!v); 6 }
			0xF1 => { let (a, c) = self.indy(bus); let v = bus.read(a); self.adc(!v); 5 + u32::from(c) }

			// CMP
			0xC9 => { let v = self.fetch(bus); self.cmp(self.a, v); 2 }
			0xC5 => { let a = self.zp(bus); let v = bus.read(a); self.cmp(self.a, v); 3 }
			0xD5 => { let a = self.zpx(bus); let v = bus.read(a); self.cmp(self.a, v); 4 }
			0xCD => { let a = self.abs(bus); let v = bus.read(a); self.cmp(self.a, v); 4 }
			0xDD => { let (a, c) = self.absx(bus); let v = bus.read(a); self.cmp(self.a, v); 4 + u32::from(c) }
			0xD9 => { let (a, c) = self.absy(bus); let v = bus.read(a); self.cmp(self.a, v); 4 + u32::from(c) }
			0xC1 => { let a = self.indx(bus); let v = bus.read(a); self.cmp(self.a, v); 6 }
			0xD1 => { let (a, c) = self.indy(bus); let v = bus.read(a); self.cmp(self.a, v); 5 + u32::from(c) }

			// CPX
			0xE0 => { let v = self.fetch(bus); self.cmp(self.x, v); 2 }
			0xE4 => { let a = self.zp(bus); let v = bus.read(a); self.cmp(self.x, v); 3 }
			0xEC => { let a = self.abs(bus); let v = bus.read(a); self.cmp(self.x, v); 4 }

			// CPY
			0xC0 => { let v = self.fetch(bus); self.cmp(self.y, v); 2 }
			0xC4 => { let a = self.zp(bus); let v = bus.read(a); self.cmp(self.y, v); 3 }
			0xCC => { let a = self.abs(bus); let v = bus.read(a); self.cmp(self.y, v); 4 }

			// INC / DEC
			0xE6 => { let a = self.zp(bus); let v = bus.read(a).wrapping_add(1); bus.write(a, v); self.set_zn(v); 5 }
			0xF6 => { let a = self.zpx(bus); let v = bus.read(a).wrapping_add(1); bus.write(a, v); self.set_zn(v); 6 }
			0xEE => { let a = self.abs(bus); let v = bus.read(a).wrapping_add(1); bus.write(a, v); self.set_zn(v); 6 }
			0xFE => { let (a, _) = self.absx(bus); let v = bus.read(a).wrapping_add(1); bus.write(a, v); self.set_zn(v); 7 }

			0xC6 => { let a = self.zp(bus); let v = bus.read(a).wrapping_sub(1); bus.write(a, v); self.set_zn(v); 5 }
			0xD6 => { let a = self.zpx(bus); let v = bus.read(a).wrapping_sub(1); bus.write(a, v); self.set_zn(v); 6 }
			0xCE => { let a = self.abs(bus); let v = bus.read(a).wrapping_sub(1); bus.write(a, v); self.set_zn(v); 6 }
			0xDE => { let (a, _) = self.absx(bus); let v = bus.read(a).wrapping_sub(1); bus.write(a, v); self.set_zn(v); 7 }

			0xE8 => { self.x = self.x.wrapping_add(1); self.set_zn(self.x); 2 } // INX
			0xC8 => { self.y = self.y.wrapping_add(1); self.set_zn(self.y); 2 } // INY
			0xCA => { self.x = self.x.wrapping_sub(1); self.set_zn(self.x); 2 } // DEX
			0x88 => { self.y = self.y.wrapping_sub(1); self.set_zn(self.y); 2 } // DEY

			// ASL
			0x0A => { self.set_flag(FLAG_C, (self.a & 0x80) != 0); self.a <<= 1; self.set_zn(self.a); 2 }
			0x06 => { let a = self.zp(bus); let v = bus.read(a); self.set_flag(FLAG_C, (v & 0x80) != 0); let r = v << 1; bus.write(a, r); self.set_zn(r); 5 }
			0x16 => { let a = self.zpx(bus); let v = bus.read(a); self.set_flag(FLAG_C, (v & 0x80) != 0); let r = v << 1; bus.write(a, r); self.set_zn(r); 6 }
			0x0E => { let a = self.abs(bus); let v = bus.read(a); self.set_flag(FLAG_C, (v & 0x80) != 0); let r = v << 1; bus.write(a, r); self.set_zn(r); 6 }
			0x1E => { let (a, _) = self.absx(bus); let v = bus.read(a); self.set_flag(FLAG_C, (v & 0x80) != 0); let r = v << 1; bus.write(a, r); self.set_zn(r); 7 }

			// LSR
			0x4A => { self.set_flag(FLAG_C, (self.a & 0x01) != 0); self.a >>= 1; self.set_zn(self.a); 2 }
			0x46 => { let a = self.zp(bus); let v = bus.read(a); self.set_flag(FLAG_C, (v & 0x01) != 0); let r = v >> 1; bus.write(a, r); self.set_zn(r); 5 }
			0x56 => { let a = self.zpx(bus); let v = bus.read(a); self.set_flag(FLAG_C, (v & 0x01) != 0); let r = v >> 1; bus.write(a, r); self.set_zn(r); 6 }
			0x4E => { let a = self.abs(bus); let v = bus.read(a); self.set_flag(FLAG_C, (v & 0x01) != 0); let r = v >> 1; bus.write(a, r); self.set_zn(r); 6 }
			0x5E => { let (a, _) = self.absx(bus); let v = bus.read(a); self.set_flag(FLAG_C, (v & 0x01) != 0); let r = v >> 1; bus.write(a, r); self.set_zn(r); 7 }

			// ROL
			0x2A => { let c = self.p & FLAG_C; self.set_flag(FLAG_C, (self.a & 0x80) != 0); self.a = (self.a << 1) | c; self.set_zn(self.a); 2 }
			0x26 => { let a = self.zp(bus); let v = bus.read(a); let c = self.p & FLAG_C; self.set_flag(FLAG_C, (v & 0x80) != 0); let r = (v << 1) | c; bus.write(a, r); self.set_zn(r); 5 }
			0x36 => { let a = self.zpx(bus); let v = bus.read(a); let c = self.p & FLAG_C; self.set_flag(FLAG_C, (v & 0x80) != 0); let r = (v << 1) | c; bus.write(a, r); self.set_zn(r); 6 }
			0x2E => { let a = self.abs(bus); let v = bus.read(a); let c = self.p & FLAG_C; self.set_flag(FLAG_C, (v & 0x80) != 0); let r = (v << 1) | c; bus.write(a, r); self.set_zn(r); 6 }
			0x3E => { let (a, _) = self.absx(bus); let v = bus.read(a); let c = self.p & FLAG_C; self.set_flag(FLAG_C, (v & 0x80) != 0); let r = (v << 1) | c; bus.write(a, r); self.set_zn(r); 7 }

			// ROR
			0x6A => { let c = (self.p & FLAG_C) << 7; self.set_flag(FLAG_C, (self.a & 0x01) != 0); self.a = (self.a >> 1) | c; self.set_zn(self.a); 2 }
			0x66 => { let a = self.zp(bus); let v = bus.read(a); let c = (self.p & FLAG_C) << 7; self.set_flag(FLAG_C, (v & 0x01) != 0); let r = (v >> 1) | c; bus.write(a, r); self.set_zn(r); 5 }
			0x76 => { let a = self.zpx(bus); let v = bus.read(a); let c = (self.p & FLAG_C) << 7; self.set_flag(FLAG_C, (v & 0x01) != 0); let r = (v >> 1) | c; bus.write(a, r); self.set_zn(r); 6 }
			0x6E => { let a = self.abs(bus); let v = bus.read(a); let c = (self.p & FLAG_C) << 7; self.set_flag(FLAG_C, (v & 0x01) != 0); let r = (v >> 1) | c; bus.write(a, r); self.set_zn(r); 6 }
			0x7E => { let (a, _) = self.absx(bus); let v = bus.read(a); let c = (self.p & FLAG_C) << 7; self.set_flag(FLAG_C, (v & 0x01) != 0); let r = (v >> 1) | c; bus.write(a, r); self.set_zn(r); 7 }

			// Jumps & Subroutines
			0x4C => { self.pc = self.abs(bus); 3 } // JMP abs
			0x6C => {
				// JMP (ind) with 6502 page-wraparound bug
				let ptr = self.fetch16(bus);
				let lo = bus.read(ptr) as u16;
				let hi_addr = (ptr & 0xFF00) | ((ptr + 1) & 0x00FF);
				let hi = bus.read(hi_addr) as u16;
				self.pc = (hi << 8) | lo;
				5
			}
			0x20 => {
				// JSR
				let target = self.fetch16(bus);
				self.push16(bus, self.pc.wrapping_sub(1));
				self.pc = target;
				6
			}
			0x60 => {
				// RTS
				self.pc = self.pop16(bus).wrapping_add(1);
				6
			}
			0x40 => {
				// RTI
				self.p = (self.pop(bus) & !FLAG_B) | FLAG_U;
				self.pc = self.pop16(bus);
				6
			}
			0x00 => {
				// BRK
				self.pc = self.pc.wrapping_add(1);
				self.push16(bus, self.pc);
				self.push(bus, self.p | FLAG_B | FLAG_U);
				self.p |= FLAG_I;
				let lo = bus.read(0xFFFE) as u16;
				let hi = bus.read(0xFFFF) as u16;
				self.pc = (hi << 8) | lo;
				7
			}

			// Branches
			0x10 => self.branch(bus, (self.p & FLAG_N) == 0), // BPL
			0x30 => self.branch(bus, (self.p & FLAG_N) != 0), // BMI
			0x50 => self.branch(bus, (self.p & FLAG_V) == 0), // BVC
			0x70 => self.branch(bus, (self.p & FLAG_V) != 0), // BVS
			0x90 => self.branch(bus, (self.p & FLAG_C) == 0), // BCC
			0xB0 => self.branch(bus, (self.p & FLAG_C) != 0), // BCS
			0xD0 => self.branch(bus, (self.p & FLAG_Z) == 0), // BNE
			0xF0 => self.branch(bus, (self.p & FLAG_Z) != 0), // BEQ

			// Flags
			0x18 => { self.p &= !FLAG_C; 2 } // CLC
			0x38 => { self.p |= FLAG_C; 2 }  // SEC
			0x58 => { self.p &= !FLAG_I; 2 } // CLI
			0x78 => { self.p |= FLAG_I; 2 }  // SEI
			0xB8 => { self.p &= !FLAG_V; 2 } // CLV
			0xD8 => { self.p &= !FLAG_D; 2 } // CLD
			0xF8 => { self.p |= FLAG_D; 2 }  // SED

			// Official + common unofficial NOPs
			0xEA | 0x1A | 0x3A | 0x5A | 0x7A | 0xDA | 0xFA => 2,
			0x80 | 0x82 | 0x89 | 0xC2 | 0xE2 => { let _ = self.fetch(bus); 2 }
			0x04 | 0x44 | 0x64 => { let _ = self.zp(bus); 3 }
			0x14 | 0x34 | 0x54 | 0x74 | 0xD4 | 0xF4 => { let _ = self.zpx(bus); 4 }
			0x0C => { let _ = self.abs(bus); 4 }
			0x1C | 0x3C | 0x5C | 0x7C | 0xDC | 0xFC => { let (_, c) = self.absx(bus); 4 + u32::from(c) }

			// Any other undocumented opcode: treat as 1-byte NOP
			_ => 2,
		}
	}
}
