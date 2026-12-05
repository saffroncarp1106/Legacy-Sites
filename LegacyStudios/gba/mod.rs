//! Game Boy Advance console system: ARM7TDMI CPU, Bus/DMA/Timers/IRQ, HLE BIOS, and 2D PPU.

pub mod arm7;
pub mod bios;
pub mod bus;
pub mod ppu;

use arm7::Arm7;
use bus::{GBA_H, GBA_W, GbaBus, IRQ_HBLANK, IRQ_VBLANK, IRQ_VCOUNT};
use ppu::GbaPpu;

// GBA active-high button mask (inverted to active-low for KEYINPUT)
pub const GBA_BTN_A: u16 = 1 << 0;
pub const GBA_BTN_B: u16 = 1 << 1;
pub const GBA_BTN_SELECT: u16 = 1 << 2;
pub const GBA_BTN_START: u16 = 1 << 3;
pub const GBA_BTN_RIGHT: u16 = 1 << 4;
pub const GBA_BTN_LEFT: u16 = 1 << 5;
pub const GBA_BTN_UP: u16 = 1 << 6;
pub const GBA_BTN_DOWN: u16 = 1 << 7;
pub const GBA_BTN_R: u16 = 1 << 8;
pub const GBA_BTN_L: u16 = 1 << 9;

/// Lightweight Save State snapshot (excludes the multi-MB ROM bytes).
#[derive(Clone)]
pub struct GbaSaveState {
	cpu: Arm7,
	ewram: Vec<u8>,
	iwram: Vec<u8>,
	pram: Vec<u8>,
	vram: Vec<u8>,
	oam: Vec<u8>,
	sram: Vec<u8>,
	dispcnt: u16,
	dispstat: u16,
	vcount: u16,
	bgcnt: [u16; 4],
	bghofs: [u16; 4],
	bgvofs: [u16; 4],
	bg_pa: [i16; 2],
	bg_pb: [i16; 2],
	bg_pc: [i16; 2],
	bg_pd: [i16; 2],
	bg_x_ref: [i32; 2],
	bg_y_ref: [i32; 2],
	bg_x_int: [i32; 2],
	bg_y_int: [i32; 2],
	bldcnt: u16,
	bldalpha: u16,
	bldy: u16,
	ie: u16,
	irf: u16,
	ime: u16,
	halted: bool,
	intr_wait_flags: u16,
	dma: [bus::DmaChannel; 4],
	timers: [bus::Timer; 4],
}

pub struct Gba {
	pub cpu: Arm7,
	pub bus: GbaBus,
	pub ppu: GbaPpu,
	pub frame_count: u64,
}

impl Gba {
	pub fn new(rom_bytes: &[u8]) -> Result<Self, String> {
		if rom_bytes.len() < 192 || rom_bytes.len() > 32 * 1024 * 1024 {
			return Err("INVALID GBA ROM SIZE (EXPECTED 192 B .. 32 MB)".to_string());
		}
		Ok(Self {
			cpu: Arm7::new(),
			bus: GbaBus::new(rom_bytes.to_vec()),
			ppu: GbaPpu::new(),
			frame_count: 0,
		})
	}

	#[allow(dead_code)]
	pub fn reset(&mut self) {
		self.cpu.reset();
		self.bus.reset();
		self.ppu.reset();
		self.frame_count = 0;
	}

	pub fn set_buttons(&mut self, active_high_mask: u16) {
		self.bus.keyinput = (!active_high_mask) & 0x03FF;
	}

	pub fn save_state(&self) -> GbaSaveState {
		GbaSaveState {
			cpu: self.cpu.clone(),
			ewram: self.bus.ewram.clone(),
			iwram: self.bus.iwram.clone(),
			pram: self.bus.pram.clone(),
			vram: self.bus.vram.clone(),
			oam: self.bus.oam.clone(),
			sram: self.bus.sram.clone(),
			dispcnt: self.bus.dispcnt,
			dispstat: self.bus.dispstat,
			vcount: self.bus.vcount,
			bgcnt: self.bus.bgcnt,
			bghofs: self.bus.bghofs,
			bgvofs: self.bus.bgvofs,
			bg_pa: self.bus.bg_pa,
			bg_pb: self.bus.bg_pb,
			bg_pc: self.bus.bg_pc,
			bg_pd: self.bus.bg_pd,
			bg_x_ref: self.bus.bg_x_ref,
			bg_y_ref: self.bus.bg_y_ref,
			bg_x_int: self.bus.bg_x_int,
			bg_y_int: self.bus.bg_y_int,
			bldcnt: self.bus.bldcnt,
			bldalpha: self.bus.bldalpha,
			bldy: self.bus.bldy,
			ie: self.bus.ie,
			irf: self.bus.irf,
			ime: self.bus.ime,
			halted: self.bus.halted,
			intr_wait_flags: self.bus.intr_wait_flags,
			dma: self.bus.dma.clone(),
			timers: self.bus.timers.clone(),
		}
	}

	pub fn load_state(&mut self, s: &GbaSaveState) {
		self.cpu = s.cpu.clone();
		self.bus.ewram.copy_from_slice(&s.ewram);
		self.bus.iwram.copy_from_slice(&s.iwram);
		self.bus.pram.copy_from_slice(&s.pram);
		self.bus.vram.copy_from_slice(&s.vram);
		self.bus.oam.copy_from_slice(&s.oam);
		self.bus.sram.copy_from_slice(&s.sram);
		self.bus.dispcnt = s.dispcnt;
		self.bus.dispstat = s.dispstat;
		self.bus.vcount = s.vcount;
		self.bus.bgcnt = s.bgcnt;
		self.bus.bghofs = s.bghofs;
		self.bus.bgvofs = s.bgvofs;
		self.bus.bg_pa = s.bg_pa;
		self.bus.bg_pb = s.bg_pb;
		self.bus.bg_pc = s.bg_pc;
		self.bus.bg_pd = s.bg_pd;
		self.bus.bg_x_ref = s.bg_x_ref;
		self.bus.bg_y_ref = s.bg_y_ref;
		self.bus.bg_x_int = s.bg_x_int;
		self.bus.bg_y_int = s.bg_y_int;
		self.bus.bldcnt = s.bldcnt;
		self.bus.bldalpha = s.bldalpha;
		self.bus.bldy = s.bldy;
		self.bus.ie = s.ie;
		self.bus.irf = s.irf;
		self.bus.ime = s.ime;
		self.bus.halted = s.halted;
		self.bus.intr_wait_flags = s.intr_wait_flags;
		self.bus.dma = s.dma.clone();
		self.bus.timers = s.timers.clone();
	}

	fn run_cycles(&mut self, mut budget: i32) {
		while budget > 0 {
			if self.bus.irq_active() && (self.cpu.cpsr & arm7::FLAG_I) == 0 {
				self.bus.halted = false;
				self.cpu.trigger_irq();
			}

			if self.bus.halted {
				// Fast-forward halted cycles (VBlankIntrWait / Halt)
				if self.bus.intr_wait_flags != 0 {
					let bios_if = self.bus.read16(0x03007FF8);
					if (bios_if & self.bus.intr_wait_flags) != 0 {
						self.bus.write16(0x03007FF8, bios_if & !self.bus.intr_wait_flags);
						self.bus.intr_wait_flags = 0;
						self.bus.halted = false;
						continue;
					}
				}
				self.bus.step_timers(budget as u32);
				break;
			}

			let c = self.cpu.step(&mut self.bus);
			self.bus.step_timers(c);
			budget -= c as i32;
		}
	}

	/// Advances emulation by one GBA frame (228 scanlines: 160 visible + 68 VBlank).
	pub fn step_frame(&mut self) {
		const HVISIBLE_CYCLES: i32 = 960;
		const HBLANK_CYCLES: i32 = 272;

		for line in 0..228u16 {
			self.bus.vcount = line;

			// VCount match check
			let lyc = (self.bus.dispstat >> 8) & 0xFF;
			if line == lyc {
				self.bus.dispstat |= 0x0004;
				if (self.bus.dispstat & 0x0020) != 0 {
					self.bus.request_irq(IRQ_VCOUNT);
				}
			} else {
				self.bus.dispstat &= !0x0004;
			}

			// Enter VBlank at scanline 160
			if line == 160 {
				self.bus.dispstat |= 0x0001;
				if (self.bus.dispstat & 0x0008) != 0 {
					self.bus.request_irq(IRQ_VBLANK);
				}
				self.bus.trigger_dma_timing(1); // VBlank DMA
				// Reload internal affine reference points at VBlank
				self.bus.bg_x_int = self.bus.bg_x_ref;
				self.bus.bg_y_int = self.bus.bg_y_ref;
			} else if line == 227 {
				self.bus.dispstat &= !0x0001;
			}

			// Visible portion of scanline
			self.bus.dispstat &= !0x0002; // Clear HBlank
			self.run_cycles(HVISIBLE_CYCLES);

			if line < 160 {
				self.ppu.render_scanline(line as usize, &self.bus);
				// Advance affine reference points by (PB, PD) per scanline
				self.bus.bg_x_int[0] = self.bus.bg_x_int[0].wrapping_add(self.bus.bg_pb[0] as i32);
				self.bus.bg_y_int[0] = self.bus.bg_y_int[0].wrapping_add(self.bus.bg_pd[0] as i32);
				self.bus.bg_x_int[1] = self.bus.bg_x_int[1].wrapping_add(self.bus.bg_pb[1] as i32);
				self.bus.bg_y_int[1] = self.bus.bg_y_int[1].wrapping_add(self.bus.bg_pd[1] as i32);
			}

			// HBlank portion of scanline
			self.bus.dispstat |= 0x0002;
			if (self.bus.dispstat & 0x0010) != 0 {
				self.bus.request_irq(IRQ_HBLANK);
			}
			if line < 160 {
				self.bus.trigger_dma_timing(2); // HBlank DMA
			}
			self.run_cycles(HBLANK_CYCLES);
		}

		self.frame_count += 1;
	}

	pub fn framebuffer(&self) -> &[u8] {
		&self.ppu.frame
	}

	pub fn screen_size(&self) -> (u32, u32) {
		(GBA_W as u32, GBA_H as u32)
	}
}
