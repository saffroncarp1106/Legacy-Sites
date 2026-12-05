//! GBA memory bus, I/O registers, DMA 0-3, Timers 0-3, Keypad, and Interrupts.

pub const GBA_W: usize = 240;
pub const GBA_H: usize = 160;

// IRQ bitmasks
pub const IRQ_VBLANK: u16 = 1 << 0;
pub const IRQ_HBLANK: u16 = 1 << 1;
pub const IRQ_VCOUNT: u16 = 1 << 2;
pub const IRQ_TIMER0: u16 = 1 << 3;
pub const IRQ_TIMER1: u16 = 1 << 4;
pub const IRQ_TIMER2: u16 = 1 << 5;
pub const IRQ_TIMER3: u16 = 1 << 6;
pub const IRQ_DMA0: u16 = 1 << 8;
pub const IRQ_DMA1: u16 = 1 << 9;
pub const IRQ_DMA2: u16 = 1 << 10;
pub const IRQ_DMA3: u16 = 1 << 11;

#[derive(Clone, Default)]
pub struct DmaChannel {
	pub sad: u32,
	pub dad: u32,
	pub cnt_l: u16,
	pub cnt_h: u16,
	pub internal_src: u32,
	pub internal_dst: u32,
	pub internal_cnt: u32,
}

#[derive(Clone, Default)]
pub struct Timer {
	pub reload: u16,
	pub counter: u16,
	pub control: u16,
	pub sub_cycles: u32,
}

#[derive(Clone)]
pub struct GbaBus {
	pub bios: Vec<u8>,
	pub ewram: Vec<u8>,  // 256 KB (0x02000000)
	pub iwram: Vec<u8>,  //  32 KB (0x03000000)
	pub pram: Vec<u8>,   //   1 KB (0x05000000)
	pub vram: Vec<u8>,   //  96 KB (0x06000000)
	pub oam: Vec<u8>,    //   1 KB (0x07000000)
	pub sram: Vec<u8>,   //  64 KB (0x0E000000)
	pub rom: Vec<u8>,    // Up to 32 MB (0x08000000)

	// LCD / PPU I/O registers
	pub dispcnt: u16,
	pub dispstat: u16,
	pub vcount: u16,
	pub bgcnt: [u16; 4],
	pub bghofs: [u16; 4],
	pub bgvofs: [u16; 4],
	pub bg_pa: [i16; 2], // BG2, BG3
	pub bg_pb: [i16; 2],
	pub bg_pc: [i16; 2],
	pub bg_pd: [i16; 2],
	pub bg_x_ref: [i32; 2],
	pub bg_y_ref: [i32; 2],
	pub bg_x_int: [i32; 2],
	pub bg_y_int: [i32; 2],
	pub winh: [u16; 2],
	pub winv: [u16; 2],
	pub winin: u16,
	pub winout: u16,
	pub mosaic: u16,
	pub bldcnt: u16,
	pub bldalpha: u16,
	pub bldy: u16,

	// DMA, Timers, Interrupts, Keypad
	pub dma: [DmaChannel; 4],
	pub timers: [Timer; 4],
	pub keyinput: u16, // active-low 10-bit
	pub keycnt: u16,
	pub ie: u16,
	pub irf: u16,
	pub ime: u16,
	pub halted: bool,
	pub intr_wait_flags: u16, // non-zero when inside HLE IntrWait/VBlankIntrWait

	// Flash backup state machine (for 64KB/128KB Flash games)
	flash_state: u8,
	flash_id_mode: bool,
	flash_bank: usize,
	flash_mem: Vec<u8>,
	pub open_bus: u32,
}

impl GbaBus {
	pub fn new(rom: Vec<u8>) -> Self {
		let mut bios = vec![0u8; 0x4000];
		// Standard GBA BIOS IRQ vector trampoline at 0x00000018:
		// 0x18: B 0x0128
		write_u32_le(&mut bios, 0x0018, 0xEA000042);
		// 0x0128: STMFD SP!, {R0-R3, R12, LR}
		write_u32_le(&mut bios, 0x0128, 0xE92D500F);
		// 0x012C: MOV R0, #0x04000000
		write_u32_le(&mut bios, 0x012C, 0xE3A00301);
		// 0x0130: ADD LR, PC, #0  (LR = 0x0138)
		write_u32_le(&mut bios, 0x0130, 0xE28FE000);
		// 0x0134: LDR PC, [R0, #-4]  (loads [0x03FFFFFC] -> mirrors [0x03007FFC])
		write_u32_le(&mut bios, 0x0134, 0xE510F004);
		// 0x0138: LDMFD SP!, {R0-R3, R12, LR}
		write_u32_le(&mut bios, 0x0138, 0xE8BD500F);
		// 0x013C: SUBS PC, LR, #4
		write_u32_le(&mut bios, 0x013C, 0xE25EF004);

		Self {
			bios,
			ewram: vec![0; 0x40000],
			iwram: vec![0; 0x8000],
			pram: vec![0; 0x400],
			vram: vec![0; 0x18000],
			oam: vec![0; 0x400],
			sram: vec![0xFF; 0x10000],
			rom,
			dispcnt: 0x0080,
			dispstat: 0,
			vcount: 0,
			bgcnt: [0; 4],
			bghofs: [0; 4],
			bgvofs: [0; 4],
			bg_pa: [0x0100, 0x0100],
			bg_pb: [0, 0],
			bg_pc: [0, 0],
			bg_pd: [0x0100, 0x0100],
			bg_x_ref: [0, 0],
			bg_y_ref: [0, 0],
			bg_x_int: [0, 0],
			bg_y_int: [0, 0],
			winh: [0; 2],
			winv: [0; 2],
			winin: 0,
			winout: 0,
			mosaic: 0,
			bldcnt: 0,
			bldalpha: 0,
			bldy: 0,
			dma: Default::default(),
			timers: Default::default(),
			keyinput: 0x03FF,
			keycnt: 0,
			ie: 0,
			irf: 0,
			ime: 0,
			halted: false,
			intr_wait_flags: 0,
			flash_state: 0,
			flash_id_mode: false,
			flash_bank: 0,
			flash_mem: vec![0xFF; 0x20000],
			open_bus: 0,
		}
	}

	#[allow(dead_code)]
	pub fn reset(&mut self) {
		self.ewram.fill(0);
		self.iwram.fill(0);
		self.pram.fill(0);
		self.vram.fill(0);
		self.oam.fill(0);
		self.dispcnt = 0x0080;
		self.dispstat = 0;
		self.vcount = 0;
		self.bgcnt = [0; 4];
		self.bghofs = [0; 4];
		self.bgvofs = [0; 4];
		self.bg_pa = [0x0100, 0x0100];
		self.bg_pb = [0, 0];
		self.bg_pc = [0, 0];
		self.bg_pd = [0x0100, 0x0100];
		self.bg_x_ref = [0, 0];
		self.bg_y_ref = [0, 0];
		self.bg_x_int = [0, 0];
		self.bg_y_int = [0, 0];
		self.winh = [0; 2];
		self.winv = [0; 2];
		self.winin = 0;
		self.winout = 0;
		self.mosaic = 0;
		self.bldcnt = 0;
		self.bldalpha = 0;
		self.bldy = 0;
		self.dma = Default::default();
		self.timers = Default::default();
		self.keyinput = 0x03FF;
		self.keycnt = 0;
		self.ie = 0;
		self.irf = 0;
		self.ime = 0;
		self.halted = false;
		self.intr_wait_flags = 0;
		self.flash_state = 0;
		self.flash_id_mode = false;
		self.flash_bank = 0;
	}

	#[inline]
	pub fn irq_active(&self) -> bool {
		(self.ime & 1) != 0 && (self.ie & self.irf) != 0
	}

	#[inline]
	pub fn request_irq(&mut self, bit: u16) {
		self.irf |= bit;
		if (self.ie & bit) != 0 {
			self.halted = false;
		}
	}

	#[inline]
	fn vram_offset(addr: u32) -> usize {
		let mut off = (addr & 0x1FFFF) as usize;
		if off >= 0x18000 {
			off -= 0x8000;
		}
		off
	}

	#[inline]
	pub fn read8(&self, addr: u32) -> u8 {
		match addr >> 24 {
			0x00 => self.bios.get((addr & 0x3FFF) as usize).copied().unwrap_or(0),
			0x02 => self.ewram[(addr & 0x3FFFF) as usize],
			0x03 => self.iwram[(addr & 0x7FFF) as usize],
			0x04 => self.read_io8(addr),
			0x05 => self.pram[(addr & 0x3FF) as usize],
			0x06 => self.vram[Self::vram_offset(addr)],
			0x07 => self.oam[(addr & 0x3FF) as usize],
			0x08..=0x0D => {
				let off = (addr & 0x01FFFFFF) as usize;
				self.rom.get(off).copied().unwrap_or(0)
			}
			0x0E..=0x0F => {
				let off = (addr & 0xFFFF) as usize;
				if self.flash_id_mode {
					if off == 0 { 0x62 } else if off == 1 { 0x13 } else { 0xFF }
				} else {
					self.flash_mem[self.flash_bank * 0x10000 + off]
				}
			}
			_ => (self.open_bus >> ((addr & 3) * 8)) as u8,
		}
	}

	#[inline]
	pub fn read16(&self, addr: u32) -> u16 {
		let a = addr & !1;
		match a >> 24 {
			0x00 => {
				let o = (a & 0x3FFF) as usize;
				u16::from_le_bytes([self.bios[o], self.bios[o + 1]])
			}
			0x02 => {
				let o = (a & 0x3FFFF) as usize;
				u16::from_le_bytes([self.ewram[o], self.ewram[o + 1]])
			}
			0x03 => {
				let o = (a & 0x7FFF) as usize;
				u16::from_le_bytes([self.iwram[o], self.iwram[o + 1]])
			}
			0x04 => self.read_io16(a),
			0x05 => {
				let o = (a & 0x3FF) as usize;
				u16::from_le_bytes([self.pram[o], self.pram[o + 1]])
			}
			0x06 => {
				let o = Self::vram_offset(a);
				u16::from_le_bytes([self.vram[o], self.vram[o + 1]])
			}
			0x07 => {
				let o = (a & 0x3FF) as usize;
				u16::from_le_bytes([self.oam[o], self.oam[o + 1]])
			}
			0x08..=0x0D => {
				let o = (a & 0x01FFFFFF) as usize;
				if o + 1 < self.rom.len() {
					u16::from_le_bytes([self.rom[o], self.rom[o + 1]])
				} else {
					((a >> 1) & 0xFFFF) as u16
				}
			}
			0x0E..=0x0F => {
				let b = self.read8(addr) as u16;
				b | (b << 8)
			}
			_ => (self.open_bus >> ((a & 2) * 8)) as u16,
		}
	}

	#[inline]
	pub fn read32(&self, addr: u32) -> u32 {
		let a = addr & !3;
		match a >> 24 {
			0x00 => {
				let o = (a & 0x3FFF) as usize;
				u32::from_le_bytes([self.bios[o], self.bios[o + 1], self.bios[o + 2], self.bios[o + 3]])
			}
			0x02 => {
				let o = (a & 0x3FFFF) as usize;
				u32::from_le_bytes([self.ewram[o], self.ewram[o + 1], self.ewram[o + 2], self.ewram[o + 3]])
			}
			0x03 => {
				let o = (a & 0x7FFF) as usize;
				u32::from_le_bytes([self.iwram[o], self.iwram[o + 1], self.iwram[o + 2], self.iwram[o + 3]])
			}
			0x04 => {
				let lo = self.read_io16(a) as u32;
				let hi = self.read_io16(a + 2) as u32;
				lo | (hi << 16)
			}
			0x05 => {
				let o = (a & 0x3FF) as usize;
				u32::from_le_bytes([self.pram[o], self.pram[o + 1], self.pram[o + 2], self.pram[o + 3]])
			}
			0x06 => {
				let o = Self::vram_offset(a);
				u32::from_le_bytes([self.vram[o], self.vram[o + 1], self.vram[o + 2], self.vram[o + 3]])
			}
			0x07 => {
				let o = (a & 0x3FF) as usize;
				u32::from_le_bytes([self.oam[o], self.oam[o + 1], self.oam[o + 2], self.oam[o + 3]])
			}
			0x08..=0x0D => {
				let o = (a & 0x01FFFFFF) as usize;
				if o + 3 < self.rom.len() {
					u32::from_le_bytes([self.rom[o], self.rom[o + 1], self.rom[o + 2], self.rom[o + 3]])
				} else {
					let lo = ((a >> 1) & 0xFFFF) as u32;
					let hi = (((a + 2) >> 1) & 0xFFFF) as u32;
					lo | (hi << 16)
				}
			}
			0x0E..=0x0F => {
				let b = self.read8(addr) as u32;
				b * 0x01010101
			}
			_ => self.open_bus,
		}
	}

	#[inline]
	pub fn write8(&mut self, addr: u32, val: u8) {
		match addr >> 24 {
			0x02 => self.ewram[(addr & 0x3FFFF) as usize] = val,
			0x03 => self.iwram[(addr & 0x7FFF) as usize] = val,
			0x04 => self.write_io8(addr, val),
			0x05 => {
				// 8-bit writes to PRAM mirror into halfword
				let o = ((addr & !1) & 0x3FF) as usize;
				self.pram[o] = val;
				self.pram[o + 1] = val;
			}
			0x06 => {
				let o = Self::vram_offset(addr & !1);
				if o < 0x10000 {
					self.vram[o] = val;
					self.vram[o + 1] = val;
				}
			}
			0x07 => {} // 8-bit writes to OAM are ignored on hardware
			0x0E..=0x0F => self.write_sram_flash(addr & 0xFFFF, val),
			_ => {}
		}
	}

	#[inline]
	pub fn write16(&mut self, addr: u32, val: u16) {
		let a = addr & !1;
		let bytes = val.to_le_bytes();
		match a >> 24 {
			0x02 => {
				let o = (a & 0x3FFFF) as usize;
				self.ewram[o] = bytes[0];
				self.ewram[o + 1] = bytes[1];
			}
			0x03 => {
				let o = (a & 0x7FFF) as usize;
				self.iwram[o] = bytes[0];
				self.iwram[o + 1] = bytes[1];
			}
			0x04 => self.write_io16(a, val),
			0x05 => {
				let o = (a & 0x3FF) as usize;
				self.pram[o] = bytes[0];
				self.pram[o + 1] = bytes[1];
			}
			0x06 => {
				let o = Self::vram_offset(a);
				self.vram[o] = bytes[0];
				self.vram[o + 1] = bytes[1];
			}
			0x07 => {
				let o = (a & 0x3FF) as usize;
				self.oam[o] = bytes[0];
				self.oam[o + 1] = bytes[1];
			}
			0x0E..=0x0F => self.write_sram_flash(addr & 0xFFFF, val as u8),
			_ => {}
		}
	}

	#[inline]
	pub fn write32(&mut self, addr: u32, val: u32) {
		let a = addr & !3;
		let bytes = val.to_le_bytes();
		match a >> 24 {
			0x02 => {
				let o = (a & 0x3FFFF) as usize;
				self.ewram[o..o + 4].copy_from_slice(&bytes);
			}
			0x03 => {
				let o = (a & 0x7FFF) as usize;
				self.iwram[o..o + 4].copy_from_slice(&bytes);
			}
			0x04 => {
				self.write_io16(a, val as u16);
				self.write_io16(a + 2, (val >> 16) as u16);
			}
			0x05 => {
				let o = (a & 0x3FF) as usize;
				self.pram[o..o + 4].copy_from_slice(&bytes);
			}
			0x06 => {
				let o = Self::vram_offset(a);
				self.vram[o..o + 4].copy_from_slice(&bytes);
			}
			0x07 => {
				let o = (a & 0x3FF) as usize;
				self.oam[o..o + 4].copy_from_slice(&bytes);
			}
			0x0E..=0x0F => self.write_sram_flash(addr & 0xFFFF, val as u8),
			_ => {}
		}
	}

	fn write_sram_flash(&mut self, off: u32, val: u8) {
		let off = off as usize;
		// Basic Flash command state machine + SRAM fallback
		match self.flash_state {
			0 => {
				if off == 0x5555 && val == 0xAA {
					self.flash_state = 1;
					return;
				}
			}
			1 => {
				if off == 0x2AAA && val == 0x55 {
					self.flash_state = 2;
					return;
				}
				self.flash_state = 0;
			}
			2 => {
				self.flash_state = 0;
				if off == 0x5555 {
					match val {
						0x90 => { self.flash_id_mode = true; return; }
						0xF0 => { self.flash_id_mode = false; return; }
						0x80 => { self.flash_state = 3; return; }
						0xA0 => { self.flash_state = 5; return; }
						0xB0 => { self.flash_state = 6; return; }
						_ => {}
					}
				}
			}
			3 => {
				if off == 0x5555 && val == 0xAA { self.flash_state = 4; return; }
				self.flash_state = 0;
			}
			4 => {
				if off == 0x2AAA && val == 0x55 { self.flash_state = 7; return; }
				self.flash_state = 0;
			}
			5 => {
				self.flash_mem[self.flash_bank * 0x10000 + off] = val;
				self.flash_state = 0;
				return;
			}
			6 => {
				if off == 0 {
					self.flash_bank = (val & 1) as usize;
				}
				self.flash_state = 0;
				return;
			}
			7 => {
				self.flash_state = 0;
				if off == 0x5555 && val == 0x10 {
					self.flash_mem.fill(0xFF);
					return;
				} else if val == 0x30 {
					let sector = self.flash_bank * 0x10000 + (off & 0xF000);
					self.flash_mem[sector..sector + 0x1000].fill(0xFF);
					return;
				}
			}
			_ => self.flash_state = 0,
		}
		self.flash_mem[self.flash_bank * 0x10000 + off] = val;
		self.sram[off] = val;
	}

	fn read_io8(&self, addr: u32) -> u8 {
		let v = self.read_io16(addr & !1);
		if (addr & 1) == 0 { v as u8 } else { (v >> 8) as u8 }
	}

	fn read_io16(&self, addr: u32) -> u16 {
		match addr & 0x0FFF {
			0x000 => self.dispcnt,
			0x004 => self.dispstat,
			0x006 => self.vcount,
			0x008 => self.bgcnt[0],
			0x00A => self.bgcnt[1],
			0x00C => self.bgcnt[2],
			0x00E => self.bgcnt[3],
			0x048 => self.winin,
			0x04A => self.winout,
			0x050 => self.bldcnt,
			0x052 => self.bldalpha,
			0x0BA => self.dma[0].cnt_h,
			0x0C6 => self.dma[1].cnt_h,
			0x0D2 => self.dma[2].cnt_h,
			0x0DE => self.dma[3].cnt_h,
			0x100 => self.timers[0].counter,
			0x102 => self.timers[0].control,
			0x104 => self.timers[1].counter,
			0x106 => self.timers[1].control,
			0x108 => self.timers[2].counter,
			0x10A => self.timers[2].control,
			0x10C => self.timers[3].counter,
			0x10E => self.timers[3].control,
			0x130 => self.keyinput,
			0x132 => self.keycnt,
			0x200 => self.ie,
			0x202 => self.irf,
			0x208 => self.ime,
			_ => 0,
		}
	}

	fn write_io8(&mut self, addr: u32, val: u8) {
		if (addr & 0x0FFF) == 0x301 {
			// HALTCNT
			self.halted = true;
			return;
		}
		let aligned = addr & !1;
		let cur = self.read_io16(aligned);
		let next = if (addr & 1) == 0 {
			(cur & 0xFF00) | (val as u16)
		} else {
			(cur & 0x00FF) | ((val as u16) << 8)
		};
		self.write_io16(aligned, next);
	}

	fn write_io16(&mut self, addr: u32, val: u16) {
		match addr & 0x0FFF {
			0x000 => self.dispcnt = val,
			0x004 => self.dispstat = (self.dispstat & 0x0007) | (val & 0xFFF8),
			0x008 => self.bgcnt[0] = val,
			0x00A => self.bgcnt[1] = val,
			0x00C => self.bgcnt[2] = val,
			0x00E => self.bgcnt[3] = val,
			0x010 => self.bghofs[0] = val & 0x01FF,
			0x012 => self.bgvofs[0] = val & 0x01FF,
			0x014 => self.bghofs[1] = val & 0x01FF,
			0x016 => self.bgvofs[1] = val & 0x01FF,
			0x018 => self.bghofs[2] = val & 0x01FF,
			0x01A => self.bgvofs[2] = val & 0x01FF,
			0x01C => self.bghofs[3] = val & 0x01FF,
			0x01E => self.bgvofs[3] = val & 0x01FF,
			0x020 => self.bg_pa[0] = val as i16,
			0x022 => self.bg_pb[0] = val as i16,
			0x024 => self.bg_pc[0] = val as i16,
			0x026 => self.bg_pd[0] = val as i16,
			0x028 => {
				self.bg_x_ref[0] = (self.bg_x_ref[0] & !0xFFFF) | (val as i32);
				self.bg_x_int[0] = self.bg_x_ref[0];
			}
			0x02A => {
				let hi = ((val as i32) << 20) >> 4; // sign-extend 28-bit
				self.bg_x_ref[0] = (self.bg_x_ref[0] & 0xFFFF) | hi;
				self.bg_x_int[0] = self.bg_x_ref[0];
			}
			0x02C => {
				self.bg_y_ref[0] = (self.bg_y_ref[0] & !0xFFFF) | (val as i32);
				self.bg_y_int[0] = self.bg_y_ref[0];
			}
			0x02E => {
				let hi = ((val as i32) << 20) >> 4;
				self.bg_y_ref[0] = (self.bg_y_ref[0] & 0xFFFF) | hi;
				self.bg_y_int[0] = self.bg_y_ref[0];
			}
			0x030 => self.bg_pa[1] = val as i16,
			0x032 => self.bg_pb[1] = val as i16,
			0x034 => self.bg_pc[1] = val as i16,
			0x036 => self.bg_pd[1] = val as i16,
			0x038 => {
				self.bg_x_ref[1] = (self.bg_x_ref[1] & !0xFFFF) | (val as i32);
				self.bg_x_int[1] = self.bg_x_ref[1];
			}
			0x03A => {
				let hi = ((val as i32) << 20) >> 4;
				self.bg_x_ref[1] = (self.bg_x_ref[1] & 0xFFFF) | hi;
				self.bg_x_int[1] = self.bg_x_ref[1];
			}
			0x03C => {
				self.bg_y_ref[1] = (self.bg_y_ref[1] & !0xFFFF) | (val as i32);
				self.bg_y_int[1] = self.bg_y_ref[1];
			}
			0x03E => {
				let hi = ((val as i32) << 20) >> 4;
				self.bg_y_ref[1] = (self.bg_y_ref[1] & 0xFFFF) | hi;
				self.bg_y_int[1] = self.bg_y_ref[1];
			}
			0x040 => self.winh[0] = val,
			0x042 => self.winh[1] = val,
			0x044 => self.winv[0] = val,
			0x046 => self.winv[1] = val,
			0x048 => self.winin = val,
			0x04A => self.winout = val,
			0x04C => self.mosaic = val,
			0x050 => self.bldcnt = val,
			0x052 => self.bldalpha = val,
			0x054 => self.bldy = val,

			// DMA 0..3
			0x0B0..=0x0DF => self.write_dma_reg(addr & 0x0FFF, val),

			// Timers 0..3
			0x100 => self.timers[0].reload = val,
			0x102 => self.write_timer_ctrl(0, val),
			0x104 => self.timers[1].reload = val,
			0x106 => self.write_timer_ctrl(1, val),
			0x108 => self.timers[2].reload = val,
			0x10A => self.write_timer_ctrl(2, val),
			0x10C => self.timers[3].reload = val,
			0x10E => self.write_timer_ctrl(3, val),

			0x132 => self.keycnt = val,
			0x200 => self.ie = val,
			0x202 => self.irf &= !val, // write-1-to-clear
			0x208 => self.ime = val & 1,
			0x300 => {} // POSTFLG
			_ => {}
		}
	}

	fn write_timer_ctrl(&mut self, ch: usize, val: u16) {
		let was_en = (self.timers[ch].control & 0x80) != 0;
		let now_en = (val & 0x80) != 0;
		self.timers[ch].control = val;
		if !was_en && now_en {
			self.timers[ch].counter = self.timers[ch].reload;
			self.timers[ch].sub_cycles = 0;
		}
	}

	fn write_dma_reg(&mut self, reg: u32, val: u16) {
		let ch = ((reg - 0x0B0) / 12) as usize;
		let off = (reg - 0x0B0) % 12;
		match off {
			0 => self.dma[ch].sad = (self.dma[ch].sad & 0xFFFF0000) | (val as u32),
			2 => self.dma[ch].sad = (self.dma[ch].sad & 0x0000FFFF) | ((val as u32) << 16),
			4 => self.dma[ch].dad = (self.dma[ch].dad & 0xFFFF0000) | (val as u32),
			6 => self.dma[ch].dad = (self.dma[ch].dad & 0x0000FFFF) | ((val as u32) << 16),
			8 => self.dma[ch].cnt_l = val,
			10 => {
				let was_en = (self.dma[ch].cnt_h & 0x8000) != 0;
				self.dma[ch].cnt_h = val;
				let now_en = (val & 0x8000) != 0;
				if !was_en && now_en {
					self.dma[ch].internal_src = self.dma[ch].sad & 0x0FFFFFFF;
					self.dma[ch].internal_dst = self.dma[ch].dad & 0x0FFFFFFF;
					let max_cnt = if ch == 3 { 0x10000 } else { 0x4000 };
					self.dma[ch].internal_cnt = if self.dma[ch].cnt_l == 0 {
						max_cnt
					} else {
						self.dma[ch].cnt_l as u32
					};
					let timing = (val >> 12) & 3;
					if timing == 0 {
						self.run_dma_channel(ch);
					}
				}
			}
			_ => {}
		}
	}

	pub fn trigger_dma_timing(&mut self, timing: u16) {
		for ch in 0..4 {
			let cnt_h = self.dma[ch].cnt_h;
			if (cnt_h & 0x8000) != 0 && ((cnt_h >> 12) & 3) == timing {
				self.run_dma_channel(ch);
			}
		}
	}

	fn run_dma_channel(&mut self, ch: usize) {
		let cnt_h = self.dma[ch].cnt_h;
		let dst_ctrl = (cnt_h >> 5) & 3;
		let src_ctrl = (cnt_h >> 7) & 3;
		let repeat = (cnt_h & 0x0200) != 0;
		let word32 = (cnt_h & 0x0400) != 0;
		let irq = (cnt_h & 0x4000) != 0;
		let timing = (cnt_h >> 12) & 3;

		let step: u32 = if word32 { 4 } else { 2 };
		let mut src = self.dma[ch].internal_src & !(step - 1);
		let mut dst = self.dma[ch].internal_dst & !(step - 1);
		let count = self.dma[ch].internal_cnt;

		for _ in 0..count {
			if word32 {
				let v = self.read32(src);
				self.write32(dst, v);
			} else {
				let v = self.read16(src);
				self.write16(dst, v);
			}
			match src_ctrl {
				0 => src = src.wrapping_add(step),
				1 => src = src.wrapping_sub(step),
				_ => {}
			}
			match dst_ctrl {
				0 | 3 => dst = dst.wrapping_add(step),
				1 => dst = dst.wrapping_sub(step),
				_ => {}
			}
		}

		self.dma[ch].internal_src = src;
		if repeat && timing != 0 {
			let max_cnt = if ch == 3 { 0x10000 } else { 0x4000 };
			self.dma[ch].internal_cnt = if self.dma[ch].cnt_l == 0 {
				max_cnt
			} else {
				self.dma[ch].cnt_l as u32
			};
			if dst_ctrl == 3 {
				self.dma[ch].internal_dst = self.dma[ch].dad & 0x0FFFFFFF;
			} else {
				self.dma[ch].internal_dst = dst;
			}
		} else {
			self.dma[ch].internal_dst = dst;
			self.dma[ch].cnt_h &= !0x8000;
		}

		if irq {
			let irq_bit = match ch {
				0 => IRQ_DMA0,
				1 => IRQ_DMA1,
				2 => IRQ_DMA2,
				_ => IRQ_DMA3,
			};
			self.request_irq(irq_bit);
		}
	}

	pub fn step_timers(&mut self, cycles: u32) {
		const PRESCALERS: [u32; 4] = [1, 64, 256, 1024];
		const TIMER_IRQS: [u16; 4] = [IRQ_TIMER0, IRQ_TIMER1, IRQ_TIMER2, IRQ_TIMER3];
		let mut prev_overflow = false;

		for i in 0..4 {
			let ctrl = self.timers[i].control;
			if (ctrl & 0x80) == 0 {
				prev_overflow = false;
				continue;
			}
			let cascade = i > 0 && (ctrl & 0x04) != 0;
			let ticks = if cascade {
				u32::from(prev_overflow)
			} else {
				let div = PRESCALERS[(ctrl & 3) as usize];
				self.timers[i].sub_cycles += cycles;
				let t = self.timers[i].sub_cycles / div;
				self.timers[i].sub_cycles %= div;
				t
			};

			prev_overflow = false;
			if ticks > 0 {
				let sum = (self.timers[i].counter as u32) + ticks;
				if sum > 0xFFFF {
					prev_overflow = true;
					let reload = self.timers[i].reload as u32;
					let span = (0x10000 - reload).max(1);
					self.timers[i].counter = (reload + ((sum - 0x10000) % span)) as u16;
					if (ctrl & 0x40) != 0 {
						self.request_irq(TIMER_IRQS[i]);
					}
				} else {
					self.timers[i].counter = sum as u16;
				}
			}
		}
	}
}

fn write_u32_le(buf: &mut [u8], off: usize, val: u32) {
	buf[off..off + 4].copy_from_slice(&val.to_le_bytes());
}
