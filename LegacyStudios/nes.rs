//! NES console system: 6502 CPU, 2C02 PPU, 2KB WRAM, Controller 1, and scanline scheduler.

use crate::cartridge::Cartridge;
use crate::cpu::{Bus, Cpu};
use crate::ppu::Ppu;

/// Standard NES controller button bitmasks (in shift-register read order).
pub const BTN_A: u8 = 1 << 0;
pub const BTN_B: u8 = 1 << 1;
pub const BTN_SELECT: u8 = 1 << 2;
pub const BTN_START: u8 = 1 << 3;
pub const BTN_UP: u8 = 1 << 4;
pub const BTN_DOWN: u8 = 1 << 5;
pub const BTN_LEFT: u8 = 1 << 6;
pub const BTN_RIGHT: u8 = 1 << 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundEvent {
	BgmOverworld,
	BgmUnderground,
	BgmWater,
	BgmCastle,
	BgmStarman,
	BgmSilence,
	Death,
	GameOver,
	StageClear,
	JumpSmall,
	JumpBig,
	Flagpole,
	Fireball,
	Pipe,
	Stomp,
	Bump,
	Coin,
	PowerupAppear,
	Powerup,
	OneUp,
	Brick,
	Pause,
	Unpause,
}

struct NesBus<'a> {
	ram: &'a mut [u8; 2048],
	ppu: &'a mut Ppu,
	cart: &'a mut Cartridge,
	controller_state: u8,
	controller_shift: &'a mut u8,
	controller_strobe: &'a mut bool,
	dma_cycles: &'a mut u32,
	sound_events: &'a mut Vec<SoundEvent>,
	capture_sound_queues: bool,
}

impl<'a> Bus for NesBus<'a> {
	fn read(&mut self, addr: u16) -> u8 {
		match addr {
			0x0000..=0x1FFF => self.ram[(addr & 0x07FF) as usize],
			0x2000..=0x3FFF => self.ppu.cpu_read_reg(addr, self.cart),
			0x4015 => 0, // APU status stub
			0x4016 => {
				let bit = if *self.controller_strobe {
					self.controller_state & 1
				} else {
					let b = *self.controller_shift & 1;
					*self.controller_shift = (*self.controller_shift >> 1) | 0x80;
					b
				};
				0x40 | bit
			}
			0x4017 => 0x40, // Controller 2 (disconnected)
			0x6000..=0xFFFF => self.cart.cpu_read(addr),
			_ => 0,
		}
	}

	fn write(&mut self, addr: u16, val: u8) {
		match addr {
			0x0000..=0x1FFF => {
				let idx = (addr & 0x07FF) as usize;
				let prev = self.ram[idx];
				self.ram[idx] = val;
				// Capture sound-queue writes ($00FA..=$00FF) for bundled cartridge
				if self.capture_sound_queues && val != 0 && val != prev {
					match idx {
						0x00FA => {
							if (val & 0x01) != 0 {
								self.sound_events.push(SoundEvent::Pause);
							} else if (val & 0x02) != 0 {
								self.sound_events.push(SoundEvent::Unpause);
							}
						}
						0x00FB => {
							if (val & 0x80) != 0 {
								self.sound_events.push(SoundEvent::BgmSilence);
							} else if (val & 0x40) != 0 {
								self.sound_events.push(SoundEvent::BgmStarman);
							} else if (val & 0x08) != 0 {
								self.sound_events.push(SoundEvent::BgmCastle);
							} else if (val & 0x04) != 0 {
								self.sound_events.push(SoundEvent::BgmWater);
							} else if (val & 0x02) != 0 {
								self.sound_events.push(SoundEvent::BgmUnderground);
							} else if (val & 0x01) != 0 {
								self.sound_events.push(SoundEvent::BgmOverworld);
							}
						}
						0x00FC => {
							if (val & 0x01) != 0 {
								self.sound_events.push(SoundEvent::Death);
							} else if (val & 0x02) != 0 {
								self.sound_events.push(SoundEvent::GameOver);
							} else if (val & 0x18) != 0 {
								self.sound_events.push(SoundEvent::StageClear);
							}
						}
						0x00FD => {
							if (val & 0x01) != 0 {
								self.sound_events.push(SoundEvent::Brick);
							}
						}
						0x00FE => {
							if (val & 0x01) != 0 {
								self.sound_events.push(SoundEvent::Coin);
							} else if (val & 0x02) != 0 {
								self.sound_events.push(SoundEvent::PowerupAppear);
							} else if (val & 0x20) != 0 {
								self.sound_events.push(SoundEvent::Powerup);
							} else if (val & 0x40) != 0 {
								self.sound_events.push(SoundEvent::OneUp);
							}
						}
						0x00FF => {
							if (val & 0x01) != 0 {
								self.sound_events.push(SoundEvent::JumpSmall);
							} else if (val & 0x80) != 0 {
								self.sound_events.push(SoundEvent::JumpBig);
							} else if (val & 0x02) != 0 {
								self.sound_events.push(SoundEvent::Flagpole);
							} else if (val & 0x04) != 0 {
								self.sound_events.push(SoundEvent::Fireball);
							} else if (val & 0x08) != 0 {
								self.sound_events.push(SoundEvent::Pipe);
							} else if (val & 0x30) != 0 {
								self.sound_events.push(SoundEvent::Stomp);
							} else if (val & 0x40) != 0 {
								self.sound_events.push(SoundEvent::Bump);
							}
						}
						_ => {}
					}
				}
			}
			0x2000..=0x3FFF => self.ppu.cpu_write_reg(addr, val, self.cart),
			0x4014 => {
				// OAM DMA: copy 256 bytes from page `val << 8` into PPU OAM
				let page = (val as u16) << 8;
				let mut oam_addr = self.ppu.oam_addr;
				for i in 0..256u16 {
					let byte = self.read(page | i);
					self.ppu.oam[oam_addr as usize] = byte;
					oam_addr = oam_addr.wrapping_add(1);
				}
				*self.dma_cycles += 513;
			}
			0x4016 => {
				let strobe = (val & 1) != 0;
				*self.controller_strobe = strobe;
				if strobe {
					*self.controller_shift = self.controller_state;
				}
			}
			0x6000..=0xFFFF => self.cart.cpu_write(addr, val),
			_ => {}
		}
	}
}

#[derive(Clone)]
pub struct Nes {
	pub cpu: Cpu,
	pub ppu: Ppu,
	pub cart: Cartridge,
	pub ram: [u8; 2048],
	pub controller1: u8,
	controller_shift: u8,
	controller_strobe: bool,
	pub frame_count: u64,
	cycle_carry: f32,
	pub sound_events: Vec<SoundEvent>,
	pub capture_sound_queues: bool,
	irq_pending: bool,
}

impl Nes {
	pub fn new(rom_bytes: &[u8], capture_sound_queues: bool) -> Result<Self, String> {
		let cart = Cartridge::from_ines(rom_bytes)?;
		let mut nes = Self {
			cpu: Cpu::new(),
			ppu: Ppu::new(),
			cart,
			ram: [0; 2048],
			controller1: 0,
			controller_shift: 0,
			controller_strobe: false,
			frame_count: 0,
			cycle_carry: 0.0,
			sound_events: Vec::new(),
			capture_sound_queues,
			irq_pending: false,
		};
		nes.reset();
		Ok(nes)
	}

	pub fn reset(&mut self) {
		self.ram.fill(0);
		self.cart.reset();
		self.ppu.reset();
		self.controller_shift = 0;
		self.controller_strobe = false;
		self.frame_count = 0;
		self.cycle_carry = 0.0;
		self.sound_events.clear();
		self.irq_pending = false;

		let mut dma_cycles = 0u32;
		let mut bus = NesBus {
			ram: &mut self.ram,
			ppu: &mut self.ppu,
			cart: &mut self.cart,
			controller_state: self.controller1,
			controller_shift: &mut self.controller_shift,
			controller_strobe: &mut self.controller_strobe,
			dma_cycles: &mut dma_cycles,
			sound_events: &mut self.sound_events,
			capture_sound_queues: self.capture_sound_queues,
		};
		self.cpu.reset(&mut bus);
	}

	/// Runs the CPU for `target_cycles` CPU cycles on the current scanline.
	fn run_cpu_cycles(&mut self, target_cycles: i32) {
		let mut executed = 0i32;
		while executed < target_cycles {
			let mut dma_cycles = 0u32;
			let mut bus = NesBus {
				ram: &mut self.ram,
				ppu: &mut self.ppu,
				cart: &mut self.cart,
				controller_state: self.controller1,
				controller_shift: &mut self.controller_shift,
				controller_strobe: &mut self.controller_strobe,
				dma_cycles: &mut dma_cycles,
				sound_events: &mut self.sound_events,
				capture_sound_queues: self.capture_sound_queues,
			};

			if bus.ppu.nmi_pending {
				bus.ppu.nmi_pending = false;
				executed += self.cpu.nmi(&mut bus) as i32;
			} else if self.irq_pending {
				self.irq_pending = false;
				let c = self.cpu.irq(&mut bus) as i32;
				executed += if c > 0 { c } else { self.cpu.step(&mut bus) as i32 };
			} else {
				let c = self.cpu.step(&mut bus) as i32;
				executed += c;
			}

			if dma_cycles > 0 {
				executed += dma_cycles as i32;
			}
		}
		self.cycle_carry -= (executed - target_cycles) as f32;
	}

	/// Advances emulation by exactly one NTSC frame (262 scanlines) and updates `self.ppu.frame`.
	pub fn step_frame(&mut self) {
		// 341 PPU dots / 3 = 113.6667 CPU cycles per scanline
		const CYCLES_PER_SCANLINE: f32 = 341.0 / 3.0;

		// Visible scanlines 0..240
		for y in 0..240usize {
			let hit_x = self.ppu.render_scanline(y, &self.cart);

			self.cycle_carry += CYCLES_PER_SCANLINE;
			let line_cycles = self.cycle_carry as i32;
			self.cycle_carry -= line_cycles as f32;

			if let Some(hx) = hit_x {
				// Split scanline so Sprite-0 Hit sets at the exact horizontal dot
				let pre_cycles = ((hx as i32) / 3).clamp(1, line_cycles.max(1));
				let post_cycles = (line_cycles - pre_cycles).max(0);
				self.run_cpu_cycles(pre_cycles);
				self.ppu.status |= 0x40;
				if post_cycles > 0 {
					self.run_cpu_cycles(post_cycles);
				}
			} else if line_cycles > 0 {
				self.run_cpu_cycles(line_cycles);
			}

			if self.ppu.rendering_enabled() {
				self.ppu.increment_y();
				self.ppu.copy_horizontal();
				if self.cart.clock_scanline_irq() {
					self.irq_pending = true;
				}
			}
		}

		// Scanline 240: post-render idle line
		self.cycle_carry += CYCLES_PER_SCANLINE;
		let c240 = self.cycle_carry as i32;
		self.cycle_carry -= c240 as f32;
		if c240 > 0 {
			self.run_cpu_cycles(c240);
		}

		// Scanline 241: enter VBlank and fire NMI if enabled
		self.ppu.start_vblank();
		for _ in 241..261 {
			self.cycle_carry += CYCLES_PER_SCANLINE;
			let c = self.cycle_carry as i32;
			self.cycle_carry -= c as f32;
			if c > 0 {
				self.run_cpu_cycles(c);
			}
		}

		// Scanline 261: pre-render line
		self.ppu.pre_render_line();
		self.cycle_carry += CYCLES_PER_SCANLINE;
		let c261 = self.cycle_carry as i32;
		self.cycle_carry -= c261 as f32;
		if c261 > 0 {
			self.run_cpu_cycles(c261);
		}

		self.frame_count += 1;
	}

	pub fn framebuffer(&self) -> &[u8] {
		&self.ppu.frame
	}
}
