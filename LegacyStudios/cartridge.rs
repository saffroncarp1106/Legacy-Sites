//! iNES / .rom cartridge loader and mapper support:
//! - Mapper 0 (NROM)
//! - Mapper 1 (MMC1)
//! - Mapper 2 (UxROM)
//! - Mapper 3 (CNROM)
//! - Mapper 4 (MMC3 with scanline IRQ)
//! - Mapper 7 (AxROM)

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mirroring {
	Horizontal,
	Vertical,
	SingleScreenLower,
	SingleScreenUpper,
	FourScreen,
}

#[derive(Clone)]
pub struct Cartridge {
	pub prg_rom: Vec<u8>,
	pub chr_mem: Vec<u8>,
	pub chr_is_ram: bool,
	pub prg_ram: [u8; 0x2000],
	pub mapper: u8,
	pub mirroring: Mirroring,
	pub prg_banks: usize, // 16KB units
	#[allow(dead_code)]
	pub chr_banks: usize, // 8KB units

	// Mapper 1/2/3/7 state
	prg_bank_lo: usize,
	prg_bank_hi: usize,
	chr_bank_0: usize,
	chr_bank_1: usize,

	// MMC1 (mapper 1) state
	mmc1_shift: u8,
	mmc1_count: u8,
	mmc1_ctrl: u8,
	mmc1_chr0: u8,
	mmc1_chr1: u8,
	mmc1_prg: u8,

	// MMC3 (mapper 4) state
	mmc3_bank_select: u8,
	mmc3_regs: [u8; 8],
	mmc3_irq_latch: u8,
	mmc3_irq_counter: u8,
	mmc3_irq_reload: bool,
	mmc3_irq_enabled: bool,
	mmc3_irq_pending: bool,
}

impl Cartridge {
	pub fn from_ines(data: &[u8]) -> Result<Self, String> {
		if data.len() < 16 || &data[0..4] != b"NES\x1A" {
			return Err("INVALID ROM HEADER (EXPECTED iNES .NES/.ROM)".to_string());
		}

		let prg_banks = data[4] as usize;
		let chr_banks = data[5] as usize;
		let flags6 = data[6];
		let mut flags7 = data[7];

		// Handle legacy dirty headers (e.g. "DiskDude!") in bytes 12..16
		let is_nes2 = (flags7 & 0x0C) == 0x08;
		if !is_nes2 && data[12..16] != [0, 0, 0, 0] {
			flags7 = 0;
		}

		if prg_banks == 0 {
			return Err("ROM HAS 0 PRG BANKS".to_string());
		}

		let has_trainer = (flags6 & 0x04) != 0;
		let mirroring = if (flags6 & 0x08) != 0 {
			Mirroring::FourScreen
		} else if (flags6 & 0x01) != 0 {
			Mirroring::Vertical
		} else {
			Mirroring::Horizontal
		};

		let mapper = (flags6 >> 4) | (flags7 & 0xF0);
		if !matches!(mapper, 0 | 1 | 2 | 3 | 4 | 7) {
			return Err(format!("UNSUPPORTED MAPPER #{mapper} (SUPPORTED: 0,1,2,3,4,7)"));
		}

		let prg_start = 16 + if has_trainer { 512 } else { 0 };
		let prg_size = prg_banks * 16384;
		let chr_start = prg_start + prg_size;
		let chr_size = chr_banks * 8192;

		if data.len() < chr_start + chr_size {
			return Err("ROM FILE IS TRUNCATED".to_string());
		}

		let prg_rom = data[prg_start..prg_start + prg_size].to_vec();
		let (chr_mem, chr_is_ram) = if chr_banks == 0 {
			(vec![0u8; 8192], true)
		} else {
			(data[chr_start..chr_start + chr_size].to_vec(), false)
		};

		let mut cart = Self {
			prg_rom,
			chr_mem,
			chr_is_ram,
			prg_ram: [0; 0x2000],
			mapper,
			mirroring,
			prg_banks,
			chr_banks,
			prg_bank_lo: 0,
			prg_bank_hi: prg_banks.saturating_sub(1),
			chr_bank_0: 0,
			chr_bank_1: 1,
			mmc1_shift: 0,
			mmc1_count: 0,
			mmc1_ctrl: 0x0C,
			mmc1_chr0: 0,
			mmc1_chr1: 0,
			mmc1_prg: 0,
			mmc3_bank_select: 0,
			mmc3_regs: [0; 8],
			mmc3_irq_latch: 0,
			mmc3_irq_counter: 0,
			mmc3_irq_reload: false,
			mmc3_irq_enabled: false,
			mmc3_irq_pending: false,
		};
		cart.reset();
		Ok(cart)
	}

	pub fn reset(&mut self) {
		self.prg_bank_lo = 0;
		self.prg_bank_hi = self.prg_banks.saturating_sub(1);
		self.chr_bank_0 = 0;
		self.chr_bank_1 = 1;
		self.mmc1_shift = 0;
		self.mmc1_count = 0;
		self.mmc1_ctrl = 0x0C;
		self.mmc1_chr0 = 0;
		self.mmc1_chr1 = 0;
		self.mmc1_prg = 0;
		self.mmc3_bank_select = 0;
		self.mmc3_regs = [0, 2, 4, 5, 6, 7, 0, 1];
		self.mmc3_irq_latch = 0;
		self.mmc3_irq_counter = 0;
		self.mmc3_irq_reload = false;
		self.mmc3_irq_enabled = false;
		self.mmc3_irq_pending = false;
		if self.mapper == 1 {
			self.apply_mmc1();
		}
	}

	/// Clocks MMC3 scanline counter once per visible scanline when rendering is enabled.
	/// Returns true when an IRQ should be raised.
	pub fn clock_scanline_irq(&mut self) -> bool {
		if self.mapper != 4 {
			return false;
		}
		if self.mmc3_irq_counter == 0 || self.mmc3_irq_reload {
			self.mmc3_irq_counter = self.mmc3_irq_latch;
			self.mmc3_irq_reload = false;
		} else {
			self.mmc3_irq_counter -= 1;
		}
		if self.mmc3_irq_counter == 0 && self.mmc3_irq_enabled {
			self.mmc3_irq_pending = true;
		}
		let fire = self.mmc3_irq_pending;
		self.mmc3_irq_pending = false;
		fire
	}

	#[inline]
	pub fn cpu_read(&self, addr: u16) -> u8 {
		match addr {
			0x6000..=0x7FFF => self.prg_ram[(addr - 0x6000) as usize],
			0x8000..=0xFFFF => match self.mapper {
				0 | 3 => {
					let offset = (addr - 0x8000) as usize;
					self.prg_rom[offset % self.prg_rom.len()]
				}
				1 | 2 => {
					if addr < 0xC000 {
						let base = (self.prg_bank_lo % self.prg_banks) * 0x4000;
						self.prg_rom[base + (addr - 0x8000) as usize]
					} else {
						let base = (self.prg_bank_hi % self.prg_banks) * 0x4000;
						self.prg_rom[base + (addr - 0xC000) as usize]
					}
				}
				4 => {
					let banks_8k = (self.prg_rom.len() / 0x2000).max(1);
					let prg_mode = (self.mmc3_bank_select & 0x40) != 0;
					let bank = match addr {
						0x8000..=0x9FFF => {
							if prg_mode {
								banks_8k.saturating_sub(2)
							} else {
								(self.mmc3_regs[6] as usize) % banks_8k
							}
						}
						0xA000..=0xBFFF => (self.mmc3_regs[7] as usize) % banks_8k,
						0xC000..=0xDFFF => {
							if prg_mode {
								(self.mmc3_regs[6] as usize) % banks_8k
							} else {
								banks_8k.saturating_sub(2)
							}
						}
						_ => banks_8k.saturating_sub(1),
					};
					let base = bank * 0x2000;
					self.prg_rom[base + (addr as usize & 0x1FFF)]
				}
				7 => {
					let bank32 = (self.prg_bank_lo * 0x8000) % self.prg_rom.len();
					self.prg_rom[bank32 + (addr - 0x8000) as usize]
				}
				_ => {
					let offset = (addr - 0x8000) as usize;
					self.prg_rom[offset % self.prg_rom.len()]
				}
			},
			_ => 0,
		}
	}

	#[inline]
	pub fn cpu_write(&mut self, addr: u16, val: u8) {
		match addr {
			0x6000..=0x7FFF => {
				self.prg_ram[(addr - 0x6000) as usize] = val;
			}
			0x8000..=0xFFFF => match self.mapper {
				1 => {
					if (val & 0x80) != 0 {
						self.mmc1_shift = 0;
						self.mmc1_count = 0;
						self.mmc1_ctrl |= 0x0C;
						self.apply_mmc1();
					} else {
						self.mmc1_shift |= (val & 1) << self.mmc1_count;
						self.mmc1_count += 1;
						if self.mmc1_count == 5 {
							let reg = (addr >> 13) & 3;
							match reg {
								0 => self.mmc1_ctrl = self.mmc1_shift,
								1 => self.mmc1_chr0 = self.mmc1_shift,
								2 => self.mmc1_chr1 = self.mmc1_shift,
								3 => self.mmc1_prg = self.mmc1_shift,
								_ => {}
							}
							self.mmc1_shift = 0;
							self.mmc1_count = 0;
							self.apply_mmc1();
						}
					}
				}
				2 => {
					self.prg_bank_lo = (val as usize) % self.prg_banks;
				}
				3 => {
					let bank = (val & 0x03) as usize;
					self.chr_bank_0 = bank * 2;
					self.chr_bank_1 = bank * 2 + 1;
				}
				4 => {
					let even = (addr & 1) == 0;
					match addr {
						0x8000..=0x9FFF => {
							if even {
								self.mmc3_bank_select = val;
							} else {
								let reg = (self.mmc3_bank_select & 0x07) as usize;
								self.mmc3_regs[reg] = val;
							}
						}
						0xA000..=0xBFFF => {
							if even && self.mirroring != Mirroring::FourScreen {
								self.mirroring = if (val & 1) != 0 {
									Mirroring::Horizontal
								} else {
									Mirroring::Vertical
								};
							}
						}
						0xC000..=0xDFFF => {
							if even {
								self.mmc3_irq_latch = val;
							} else {
								self.mmc3_irq_counter = 0;
								self.mmc3_irq_reload = true;
							}
						}
						0xE000..=0xFFFF => {
							if even {
								self.mmc3_irq_enabled = false;
								self.mmc3_irq_pending = false;
							} else {
								self.mmc3_irq_enabled = true;
							}
						}
						_ => {}
					}
				}
				7 => {
					self.prg_bank_lo = (val & 0x07) as usize;
					self.mirroring = if (val & 0x10) != 0 {
						Mirroring::SingleScreenUpper
					} else {
						Mirroring::SingleScreenLower
					};
				}
				_ => {}
			},
			_ => {}
		}
	}

	fn apply_mmc1(&mut self) {
		self.mirroring = match self.mmc1_ctrl & 0x03 {
			0 => Mirroring::SingleScreenLower,
			1 => Mirroring::SingleScreenUpper,
			2 => Mirroring::Vertical,
			_ => Mirroring::Horizontal,
		};

		let prg_mode = (self.mmc1_ctrl >> 2) & 0x03;
		let prg_reg = (self.mmc1_prg & 0x0F) as usize;
		match prg_mode {
			0 | 1 => {
				let bank = prg_reg & !1;
				self.prg_bank_lo = bank % self.prg_banks;
				self.prg_bank_hi = (bank + 1) % self.prg_banks;
			}
			2 => {
				self.prg_bank_lo = 0;
				self.prg_bank_hi = prg_reg % self.prg_banks;
			}
			_ => {
				self.prg_bank_lo = prg_reg % self.prg_banks;
				self.prg_bank_hi = self.prg_banks.saturating_sub(1);
			}
		}

		if (self.mmc1_ctrl & 0x10) != 0 {
			self.chr_bank_0 = self.mmc1_chr0 as usize;
			self.chr_bank_1 = self.mmc1_chr1 as usize;
		} else {
			let bank = (self.mmc1_chr0 & !1) as usize;
			self.chr_bank_0 = bank;
			self.chr_bank_1 = bank + 1;
		}
	}

	#[inline]
	pub fn ppu_read(&self, addr: u16) -> u8 {
		let addr = (addr & 0x1FFF) as usize;
		if self.chr_mem.is_empty() {
			return 0;
		}
		match self.mapper {
			1 | 3 => {
				if addr < 0x1000 {
					let base = (self.chr_bank_0 * 0x1000) % self.chr_mem.len();
					self.chr_mem[base + addr]
				} else {
					let base = (self.chr_bank_1 * 0x1000) % self.chr_mem.len();
					self.chr_mem[base + (addr - 0x1000)]
				}
			}
			4 => {
				let chr_inv = (self.mmc3_bank_select & 0x80) != 0;
				let a = if chr_inv { addr ^ 0x1000 } else { addr };
				let bank_1k = match a {
					0x0000..=0x03FF => (self.mmc3_regs[0] & 0xFE) as usize,
					0x0400..=0x07FF => (self.mmc3_regs[0] | 0x01) as usize,
					0x0800..=0x0BFF => (self.mmc3_regs[1] & 0xFE) as usize,
					0x0C00..=0x0FFF => (self.mmc3_regs[1] | 0x01) as usize,
					0x1000..=0x13FF => self.mmc3_regs[2] as usize,
					0x1400..=0x17FF => self.mmc3_regs[3] as usize,
					0x1800..=0x1BFF => self.mmc3_regs[4] as usize,
					_ => self.mmc3_regs[5] as usize,
				};
				let base = (bank_1k * 0x0400) % self.chr_mem.len();
				self.chr_mem[base + (a & 0x03FF)]
			}
			_ => self.chr_mem[addr % self.chr_mem.len()],
		}
	}

	#[inline]
	pub fn ppu_write(&mut self, addr: u16, val: u8) {
		if self.chr_is_ram && !self.chr_mem.is_empty() {
			let addr = (addr & 0x1FFF) as usize;
			let len = self.chr_mem.len();
			self.chr_mem[addr % len] = val;
		}
	}
}
