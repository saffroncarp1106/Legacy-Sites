//! LegacyStudios for Aqua Browser — Windows 98 Dark (ReDox) + IBM Terminal Console Font
//!
//! Features:
//! - Original zero-dependency Rust multi-console emulator (NES + Game Boy Advance)
//! - Starts in Power Off mode; Win98 Dark chrome with On, Off, Restart, Select, Start, Save/Load State, Load ROM, Settings
//! - True hardware KeyDown/KeyUp simultaneous multi-key input via Aqua's focused_input callback
//! - Full 10-button remapping (D-pad, B, A, Select, Start, L, R) + 60 FPS goal + PxPlus IBM BIOS font

#[path = "../../sdk/aqua.rs"]
mod aqua;

mod cartridge;
mod cpu;
mod gba;
mod nes;
mod ppu;

use aqua::{
	Align, Color, DrawTextOptions, DrawingArea, EditorInput, FILL, FIT, FileEvent, ImageId, Key,
	Line, MediaId, Padding, Path, PlacedImage, Rect, Rectangle, StringBuilder, Style, TextBufferId,
	TextViewId, Ui, Vec2, begin_clip, button, column, default_style, draw_image, draw_line,
	draw_rectangle, draw_text, drawing_area, edit_text, end, end_clip, file_name, file_size,
	fixed, focus_editor, get_style, hex, keep_selection, new_text_buffer, open_media, pause,
	pick_files, play, read_file, release_image, request_frame, row, seek, set_looping, set_muted,
	set_volume, slider, text, upload_pixels, wrap_row,
};
use gba::{
	GBA_BTN_A, GBA_BTN_B, GBA_BTN_DOWN, GBA_BTN_L, GBA_BTN_LEFT, GBA_BTN_R, GBA_BTN_RIGHT,
	GBA_BTN_SELECT, GBA_BTN_START, GBA_BTN_UP, Gba, GbaSaveState,
};
use nes::{
	BTN_A, BTN_B, BTN_DOWN, BTN_LEFT, BTN_RIGHT, BTN_SELECT, BTN_START, BTN_UP, Nes, SoundEvent,
};
use ppu::{SCREEN_H, SCREEN_W};

const SOUND_COUNT: usize = 21;
const SOUND_PATHS: [&str; SOUND_COUNT] = [
	"assets/sfx/overworld.wav",      // 0
	"assets/sfx/underground.wav",    // 1
	"assets/sfx/water.wav",          // 2
	"assets/sfx/castle.wav",         // 3
	"assets/sfx/starman.wav",        // 4
	"assets/sfx/death.wav",          // 5
	"assets/sfx/gameover.wav",       // 6
	"assets/sfx/stage_clear.wav",    // 7
	"assets/sfx/jump_small.wav",     // 8
	"assets/sfx/jump_big.wav",       // 9
	"assets/sfx/flagpole.wav",       // 10
	"assets/sfx/fireball.wav",       // 11
	"assets/sfx/pipe.wav",           // 12
	"assets/sfx/stomp.wav",          // 13
	"assets/sfx/bump.wav",           // 14
	"assets/sfx/coin.wav",           // 15
	"assets/sfx/powerup_appear.wav", // 16
	"assets/sfx/powerup.wav",        // 17
	"assets/sfx/oneup.wav",          // 18
	"assets/sfx/brick.wav",          // 19
	"assets/sfx/pause.wav",          // 20
];

struct AudioBank {
	players: [MediaId; SOUND_COUNT],
	active_bgm: Option<usize>,
	muted: bool,
	volume: i32,
}

impl Default for AudioBank {
	fn default() -> Self {
		Self {
			players: [MediaId::default(); SOUND_COUNT],
			active_bgm: None,
			muted: false,
			volume: 75,
		}
	}
}

impl AudioBank {
	fn get_or_open(&mut self, ui: &mut Ui, idx: usize, looping: bool) -> MediaId {
		if self.players[idx] == MediaId::default() {
			let id = open_media(ui, SOUND_PATHS[idx]);
			if id != MediaId::default() {
				set_looping(ui, id, looping);
				set_volume(ui, id, (self.volume as f32) / 100.0);
				set_muted(ui, id, self.muted);
				self.players[idx] = id;
			}
		}
		self.players[idx]
	}

	fn stop_all(&mut self, ui: &mut Ui) {
		for &id in &self.players {
			if id != MediaId::default() {
				pause(ui, id);
			}
		}
		self.active_bgm = None;
	}

	fn apply_volume_mute(&self, ui: &mut Ui) {
		let vol = (self.volume as f32) / 100.0;
		for &id in &self.players {
			if id != MediaId::default() {
				set_volume(ui, id, vol);
				set_muted(ui, id, self.muted);
			}
		}
	}

	fn play_bgm(&mut self, ui: &mut Ui, idx: usize) {
		if let Some(prev) = self.active_bgm {
			if prev != idx && self.players[prev] != MediaId::default() {
				pause(ui, self.players[prev]);
			}
		}
		let id = self.get_or_open(ui, idx, true);
		if id != MediaId::default() {
			seek(ui, id, 0.0);
			play(ui, id);
			self.active_bgm = Some(idx);
		}
	}

	fn stop_bgm(&mut self, ui: &mut Ui) {
		if let Some(prev) = self.active_bgm.take() {
			if self.players[prev] != MediaId::default() {
				pause(ui, self.players[prev]);
			}
		}
	}

	fn play_sfx(&mut self, ui: &mut Ui, idx: usize) {
		let id = self.get_or_open(ui, idx, false);
		if id != MediaId::default() {
			seek(ui, id, 0.0);
			play(ui, id);
		}
	}

	fn handle_event(&mut self, ui: &mut Ui, ev: SoundEvent) {
		match ev {
			SoundEvent::BgmOverworld => self.play_bgm(ui, 0),
			SoundEvent::BgmUnderground => self.play_bgm(ui, 1),
			SoundEvent::BgmWater => self.play_bgm(ui, 2),
			SoundEvent::BgmCastle => self.play_bgm(ui, 3),
			SoundEvent::BgmStarman => self.play_bgm(ui, 4),
			SoundEvent::BgmSilence => self.stop_bgm(ui),
			SoundEvent::Death => { self.stop_bgm(ui); self.play_sfx(ui, 5); }
			SoundEvent::GameOver => { self.stop_bgm(ui); self.play_sfx(ui, 6); }
			SoundEvent::StageClear => { self.stop_bgm(ui); self.play_sfx(ui, 7); }
			SoundEvent::JumpSmall => self.play_sfx(ui, 8),
			SoundEvent::JumpBig => self.play_sfx(ui, 9),
			SoundEvent::Flagpole => self.play_sfx(ui, 10),
			SoundEvent::Fireball => self.play_sfx(ui, 11),
			SoundEvent::Pipe => self.play_sfx(ui, 12),
			SoundEvent::Stomp => self.play_sfx(ui, 13),
			SoundEvent::Bump => self.play_sfx(ui, 14),
			SoundEvent::Coin => self.play_sfx(ui, 15),
			SoundEvent::PowerupAppear => self.play_sfx(ui, 16),
			SoundEvent::Powerup => self.play_sfx(ui, 17),
			SoundEvent::OneUp => self.play_sfx(ui, 18),
			SoundEvent::Brick => self.play_sfx(ui, 19),
			SoundEvent::Pause => {
				if let Some(prev) = self.active_bgm {
					if self.players[prev] != MediaId::default() {
						pause(ui, self.players[prev]);
					}
				}
				self.play_sfx(ui, 20);
			}
			SoundEvent::Unpause => {
				self.play_sfx(ui, 20);
				if let Some(prev) = self.active_bgm {
					if self.players[prev] != MediaId::default() {
						play(ui, self.players[prev]);
					}
				}
			}
		}
	}
}

static DEFAULT_ROM: &[u8] = include_bytes!("assets/cartridge.nes");

// ReDox Windows 98 Dark palette
const WIN_BLACK: Color = hex(0x000000FF);
const WIN_PANEL: Color = hex(0x121212FF);
const WIN_FACE: Color = hex(0x1C1C1CFF);
const WIN_HOVER: Color = hex(0x292929FF);
const WIN_SELECT: Color = hex(0x3B3B3BFF);
const WIN_WHITE: Color = hex(0xFFFFFFFF);
const WIN_MUTED: Color = hex(0xD7D7D7FF);
const WIN_STROKE: Color = hex(0xB8B8B8FF);
const WIN_ACTIVE_EDGE: Color = hex(0xE0E0E0FF);
const WIN_SHADOW: Color = hex(0x6E6E6EFF);

const NUM_BTNS: usize = 10;

const BTN_NAMES: [&str; NUM_BTNS] = [
	"Up",
	"Down",
	"Left",
	"Right",
	"B (Run)",
	"A (Jump)",
	"Select",
	"Start",
	"L",
	"R",
];

const NES_MASKS: [u8; NUM_BTNS] = [
	BTN_UP, BTN_DOWN, BTN_LEFT, BTN_RIGHT, BTN_B, BTN_A, BTN_SELECT, BTN_START, 0, 0,
];

const GBA_MASKS: [u16; NUM_BTNS] = [
	GBA_BTN_UP, GBA_BTN_DOWN, GBA_BTN_LEFT, GBA_BTN_RIGHT,
	GBA_BTN_B, GBA_BTN_A, GBA_BTN_SELECT, GBA_BTN_START,
	GBA_BTN_L, GBA_BTN_R,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RomKind {
	Nes,
	Gba,
}

enum Console {
	Nes(Nes),
	Gba(Gba),
}

#[derive(Clone)]
enum SaveState {
	Nes(Nes),
	Gba(GbaSaveState),
}

impl Console {
	fn screen_size(&self) -> (u32, u32) {
		match self {
			Console::Nes(_) => (SCREEN_W as u32, SCREEN_H as u32),
			Console::Gba(g) => g.screen_size(),
		}
	}

	fn framebuffer(&self) -> &[u8] {
		match self {
			Console::Nes(n) => n.framebuffer(),
			Console::Gba(g) => g.framebuffer(),
		}
	}

	fn step_frame(&mut self) {
		match self {
			Console::Nes(n) => n.step_frame(),
			Console::Gba(g) => g.step_frame(),
		}
	}

	fn save_state(&self) -> SaveState {
		match self {
			Console::Nes(n) => SaveState::Nes(n.clone()),
			Console::Gba(g) => SaveState::Gba(g.save_state()),
		}
	}

	fn load_state(&mut self, state: &SaveState) -> bool {
		match (self, state) {
			(Console::Nes(n), SaveState::Nes(s)) => {
				*n = s.clone();
				true
			}
			(Console::Gba(g), SaveState::Gba(s)) => {
				g.load_state(s);
				true
			}
			_ => false,
		}
	}
}

fn detect_rom_kind(bytes: &[u8], filename: &str) -> Result<RomKind, String> {
	if bytes.len() >= 16 && &bytes[0..4] == b"NES\x1A" {
		return Ok(RomKind::Nes);
	}
	let lower = filename.to_ascii_lowercase();
	if lower.ends_with(".gba") || (bytes.len() >= 192 && bytes[0xB2] == 0x96) {
		return Ok(RomKind::Gba);
	}
	Err("UNRECOGNIZED ROM FORMAT (SUPPORTED: .NES, .ROM, .GBA)".to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyBind {
	Key(Key),
	Char(u8),
}

fn normalize_char(c: char) -> Option<u8> {
	if !c.is_ascii() {
		return None;
	}
	let b = (c as u8).to_ascii_lowercase();
	Some(match b {
		b'<' => b',',
		b'>' => b'.',
		b'|' => b'\\',
		b'?' => b'/',
		b':' => b';',
		b'"' => b'\'',
		b'{' => b'[',
		b'}' => b']',
		b'_' => b'-',
		b'+' => b'=',
		b'~' => b'`',
		other => other,
	})
}

impl KeyBind {
	fn label(self) -> &'static str {
		match self {
			KeyBind::Key(k) => key_name(k),
			KeyBind::Char(c) => char_name(c),
		}
	}

	fn matches_event(self, key: Key, character: Option<char>) -> bool {
		let norm_ch = character.and_then(normalize_char);
		match self {
			KeyBind::Key(expected) => {
				if key == expected {
					return true;
				}
				if let (Some(ec), Some(ch)) = (key_to_ascii(expected), norm_ch) {
					return ch == ec;
				}
				false
			}
			KeyBind::Char(expected_ch) => {
				if expected_ch == b',' && key == Key::Comma {
					return true;
				}
				norm_ch == Some(expected_ch)
			}
		}
	}
}

fn bind_from_event(key: Key, character: Option<char>) -> Option<KeyBind> {
	if key != Key::Other && key != Key::Escape {
		if key == Key::Comma {
			return Some(KeyBind::Char(b','));
		}
		return Some(KeyBind::Key(key));
	}
	if let Some(ch) = character.and_then(normalize_char) {
		if (0x21..=0x7E).contains(&ch) {
			if let Some(k) = ascii_to_key(ch) {
				return Some(KeyBind::Key(k));
			}
			return Some(KeyBind::Char(ch));
		}
	}
	None
}

fn key_to_ascii(k: Key) -> Option<u8> {
	match k {
		Key::A => Some(b'a'), Key::B => Some(b'b'), Key::C => Some(b'c'), Key::D => Some(b'd'),
		Key::E => Some(b'e'), Key::F => Some(b'f'), Key::G => Some(b'g'), Key::H => Some(b'h'),
		Key::I => Some(b'i'), Key::J => Some(b'j'), Key::K => Some(b'k'), Key::L => Some(b'l'),
		Key::M => Some(b'm'), Key::N => Some(b'n'), Key::O => Some(b'o'), Key::P => Some(b'p'),
		Key::Q => Some(b'q'), Key::R => Some(b'r'), Key::S => Some(b's'), Key::T => Some(b't'),
		Key::U => Some(b'u'), Key::V => Some(b'v'), Key::W => Some(b'w'), Key::X => Some(b'x'),
		Key::Y => Some(b'y'), Key::Z => Some(b'z'),
		Key::Digit0 => Some(b'0'), Key::Digit1 => Some(b'1'), Key::Digit2 => Some(b'2'),
		Key::Digit3 => Some(b'3'), Key::Digit4 => Some(b'4'), Key::Digit5 => Some(b'5'),
		Key::Digit6 => Some(b'6'), Key::Digit7 => Some(b'7'), Key::Digit8 => Some(b'8'),
		Key::Digit9 => Some(b'9'), Key::Comma => Some(b','), Key::Space => Some(b' '),
		_ => None,
	}
}

fn ascii_to_key(b: u8) -> Option<Key> {
	match b.to_ascii_lowercase() {
		b'a' => Some(Key::A), b'b' => Some(Key::B), b'c' => Some(Key::C), b'd' => Some(Key::D),
		b'e' => Some(Key::E), b'f' => Some(Key::F), b'g' => Some(Key::G), b'h' => Some(Key::H),
		b'i' => Some(Key::I), b'j' => Some(Key::J), b'k' => Some(Key::K), b'l' => Some(Key::L),
		b'm' => Some(Key::M), b'n' => Some(Key::N), b'o' => Some(Key::O), b'p' => Some(Key::P),
		b'q' => Some(Key::Q), b'r' => Some(Key::R), b's' => Some(Key::S), b't' => Some(Key::T),
		b'u' => Some(Key::U), b'v' => Some(Key::V), b'w' => Some(Key::W), b'x' => Some(Key::X),
		b'y' => Some(Key::Y), b'z' => Some(Key::Z),
		b'0' => Some(Key::Digit0), b'1' => Some(Key::Digit1), b'2' => Some(Key::Digit2),
		b'3' => Some(Key::Digit3), b'4' => Some(Key::Digit4), b'5' => Some(Key::Digit5),
		b'6' => Some(Key::Digit6), b'7' => Some(Key::Digit7), b'8' => Some(Key::Digit8),
		b'9' => Some(Key::Digit9), b' ' => Some(Key::Space),
		_ => None,
	}
}

fn key_name(k: Key) -> &'static str {
	match k {
		Key::Enter => "ENT", Key::Escape => "ESC", Key::Tab => "TAB", Key::Backspace => "BKSP",
		Key::Delete => "DEL", Key::Left => "LEFT", Key::Right => "RIGHT", Key::Up => "UP",
		Key::Down => "DOWN", Key::Home => "HOME", Key::End => "END", Key::Space => "SPC",
		Key::PageUp => "PGUP", Key::PageDown => "PGDN", Key::Insert => "INS",
		Key::A => "A", Key::B => "B", Key::C => "C", Key::D => "D", Key::E => "E", Key::F => "F",
		Key::G => "G", Key::H => "H", Key::I => "I", Key::J => "J", Key::K => "K", Key::L => "L",
		Key::M => "M", Key::N => "N", Key::O => "O", Key::P => "P", Key::Q => "Q", Key::R => "R",
		Key::S => "S", Key::T => "T", Key::U => "U", Key::V => "V", Key::W => "W", Key::X => "X",
		Key::Y => "Y", Key::Z => "Z",
		Key::Digit0 => "0", Key::Digit1 => "1", Key::Digit2 => "2", Key::Digit3 => "3",
		Key::Digit4 => "4", Key::Digit5 => "5", Key::Digit6 => "6", Key::Digit7 => "7",
		Key::Digit8 => "8", Key::Digit9 => "9",
		Key::Plus => "+", Key::Minus => "-", Key::Comma => ",",
		Key::F3 => "F3", Key::F10 => "F10", Key::Menu => "MENU", Key::Other => "KEY",
	}
}

fn char_name(c: u8) -> &'static str {
	match c {
		b',' => ",", b'.' => ".", b'\\' => "\\", b'/' => "/", b';' => ";",
		b'\'' => "'", b'[' => "[", b']' => "]", b'-' => "-", b'=' => "=", b'`' => "`",
		_ => "CHR",
	}
}

fn default_bindings() -> [KeyBind; NUM_BTNS] {
	[
		KeyBind::Key(Key::W),     // Up
		KeyBind::Key(Key::S),     // Down
		KeyBind::Key(Key::A),     // Left
		KeyBind::Key(Key::D),     // Right
		KeyBind::Char(b','),      // B (Run / Fire)
		KeyBind::Char(b'.'),      // A (Jump)
		KeyBind::Key(Key::Tab),   // Select
		KeyBind::Key(Key::Enter), // Start
		KeyBind::Key(Key::Q),     // L (GBA)
		KeyBind::Key(Key::E),     // R (GBA)
	]
}

pub struct App {
	powered_on: bool,
	show_settings: bool,
	console: Option<Console>,
	rom_bytes: Vec<u8>,
	rom_kind: RomKind,
	rom_name: String,
	is_default_rom: bool,
	status_msg: Option<String>,
	status_error: Option<String>,

	// Save states (3 quick slots)
	save_slots: [Option<SaveState>; 3],
	active_slot: usize,

	// Audio
	audio: AudioBank,

	// Rendering
	frame_image: Option<ImageId>,
	frame_w: u32,
	frame_h: u32,
	scanlines: bool,
	integer_scale: bool,

	// Timing (60 FPS goal)
	target_fps: i32,
	frame_accum: f32,
	fps_timer: f32,
	fps_frames: u32,
	measured_fps: f32,

	// True KeyDown/KeyUp controller capture
	pad_buffer: Option<TextBufferId>,
	need_focus: bool,
	bindings: [KeyBind; NUM_BTNS],
	alt_backslash_for_b: bool,
	rebinding: Option<usize>,
	held_keys: [bool; NUM_BTNS],
	pulse_timers: [f32; NUM_BTNS],
	run_lock: bool,
	active_mask: u16,
}

impl Default for App {
	fn default() -> Self {
		Self {
			powered_on: false, // Starts in Off mode
			show_settings: false,
			console: None,
			rom_bytes: DEFAULT_ROM.to_vec(),
			rom_kind: RomKind::Nes,
			rom_name: String::new(),
			is_default_rom: true,
			status_msg: None,
			status_error: None,
			save_slots: [None, None, None],
			active_slot: 0,
			audio: AudioBank::default(),
			frame_image: None,
			frame_w: SCREEN_W as u32,
			frame_h: SCREEN_H as u32,
			scanlines: false,
			integer_scale: false,
			target_fps: 60,
			frame_accum: 0.0,
			fps_timer: 0.0,
			fps_frames: 0,
			measured_fps: 0.0,
			pad_buffer: None,
			need_focus: false,
			bindings: default_bindings(),
			alt_backslash_for_b: true,
			rebinding: None,
			held_keys: [false; NUM_BTNS],
			pulse_timers: [0.0; NUM_BTNS],
			run_lock: false,
			active_mask: 0,
		}
	}
}

impl App {
	fn ensure_pad_buffer(&mut self, ui: &mut Ui) -> TextBufferId {
		if let Some(buf) = self.pad_buffer {
			return buf;
		}
		let buf = new_text_buffer(ui, "");
		self.pad_buffer = Some(buf);
		buf
	}

	fn build_console(&self) -> Result<Console, String> {
		match self.rom_kind {
			RomKind::Nes => Nes::new(&self.rom_bytes, self.is_default_rom).map(Console::Nes),
			RomKind::Gba => Gba::new(&self.rom_bytes).map(Console::Gba),
		}
	}

	fn power_on(&mut self, ui: &mut Ui) {
		self.status_error = None;
		self.status_msg = None;
		if self.console.is_none() {
			match self.build_console() {
				Ok(mut c) => {
					c.step_frame();
					let (w, h) = c.screen_size();
					let rgba = c.framebuffer().to_vec();
					self.upload_frame(ui, w, h, &rgba);
					self.console = Some(c);
				}
				Err(err) => {
					self.status_error = Some(err);
					self.powered_on = false;
					return;
				}
			}
		}
		self.powered_on = true;
		self.held_keys = [false; NUM_BTNS];
		self.pulse_timers = [0.0; NUM_BTNS];
		self.need_focus = true;
		self.frame_accum = 0.0;
		self.fps_timer = 0.0;
		self.fps_frames = 0;
		request_frame(ui);
	}

	fn power_off(&mut self, ui: &mut Ui) {
		self.powered_on = false;
		self.console = None;
		self.audio.stop_all(ui);
		self.held_keys = [false; NUM_BTNS];
		self.pulse_timers = [0.0; NUM_BTNS];
		self.active_mask = 0;
		self.measured_fps = 0.0;
		self.frame_accum = 0.0;
		if let Some(img) = self.frame_image.take() {
			release_image(ui, img);
		}
	}

	fn restart(&mut self, ui: &mut Ui) {
		self.status_error = None;
		self.status_msg = None;
		self.audio.stop_all(ui);
		self.held_keys = [false; NUM_BTNS];
		self.pulse_timers = [0.0; NUM_BTNS];
		self.active_mask = 0;
		self.frame_accum = 0.0;
		match self.build_console() {
			Ok(mut c) => {
				c.step_frame();
				let (w, h) = c.screen_size();
				let rgba = c.framebuffer().to_vec();
				self.upload_frame(ui, w, h, &rgba);
				self.console = Some(c);
				self.powered_on = true;
				self.need_focus = true;
				request_frame(ui);
			}
			Err(err) => {
				self.status_error = Some(err);
				self.powered_on = false;
			}
		}
	}

	fn save_current_state(&mut self) {
		if let Some(c) = self.console.as_ref() {
			self.save_slots[self.active_slot] = Some(c.save_state());
			self.status_msg = Some(format!("SAVED STATE -> SLOT {}", self.active_slot + 1));
			self.status_error = None;
			self.need_focus = self.powered_on;
		} else {
			self.status_error = Some("POWER ON CONSOLE BEFORE SAVING STATE".to_string());
		}
	}

	fn load_current_state(&mut self, ui: &mut Ui) {
		let slot = self.active_slot;
		let Some(saved) = self.save_slots[slot].clone() else {
			self.status_error = Some(format!("SLOT {} IS EMPTY", slot + 1));
			return;
		};
		if self.console.is_none() {
			self.power_on(ui);
		}
		if let Some(c) = self.console.as_mut() {
			if c.load_state(&saved) {
				let (w, h) = c.screen_size();
				let rgba = c.framebuffer().to_vec();
				self.upload_frame(ui, w, h, &rgba);
				self.status_msg = Some(format!("LOADED STATE <- SLOT {}", slot + 1));
				self.status_error = None;
				self.need_focus = true;
				request_frame(ui);
			} else {
				self.status_error = Some("SAVE STATE CONSOLE MISMATCH".to_string());
			}
		}
	}

	fn pulse_button(&mut self, ui: &mut Ui, index: usize) {
		if self.powered_on {
			self.pulse_timers[index] = 0.14;
			self.need_focus = true;
			request_frame(ui);
		}
	}

	fn upload_frame(&mut self, ui: &mut Ui, w: u32, h: u32, rgba: &[u8]) {
		self.frame_w = w;
		self.frame_h = h;
		let new_img = upload_pixels(ui, w, h, rgba);
		if let Some(old_img) = self.frame_image.replace(new_img) {
			release_image(ui, old_img);
		}
	}

	fn recompute_buttons(&mut self, ui: &Ui, dt: f32) {
		if !ui.input.enabled || !self.powered_on {
			self.held_keys = [false; NUM_BTNS];
			self.pulse_timers = [0.0; NUM_BTNS];
			self.active_mask = 0;
			return;
		}

		for t in &mut self.pulse_timers {
			*t = (*t - dt).max(0.0);
		}

		let mut mask = 0u16;
		for i in 0..NUM_BTNS {
			if self.held_keys[i] || self.pulse_timers[i] > 0.0 {
				mask |= 1u16 << i;
			}
		}
		if self.run_lock {
			mask |= 1u16 << 4; // B
		}
		self.active_mask = mask;
	}

	fn nes_button_byte(&self) -> u8 {
		let mut out = 0u8;
		for i in 0..NUM_BTNS {
			if (self.active_mask & (1u16 << i)) != 0 {
				out |= NES_MASKS[i];
			}
		}
		out
	}

	fn gba_button_mask(&self) -> u16 {
		let mut out = 0u16;
		for i in 0..NUM_BTNS {
			if (self.active_mask & (1u16 << i)) != 0 {
				out |= GBA_MASKS[i];
			}
		}
		out
	}
}

fn pad_input(
	ui: &mut Ui,
	app: &mut App,
	_view: TextViewId,
	_buffer: TextBufferId,
	event: EditorInput<'_>,
) -> bool {
	match event {
		EditorInput::KeyDown { key, character, .. } => {
			if let Some(idx) = app.rebinding {
				if key == Key::Escape {
					app.rebinding = None;
					request_frame(ui);
					return true;
				}
				if let Some(bind) = bind_from_event(key, character) {
					app.bindings[idx] = bind;
					if idx == 4 {
						app.alt_backslash_for_b = false;
					}
					app.rebinding = None;
					request_frame(ui);
				}
				return true;
			}

			if app.powered_on {
				let norm_ch = character.and_then(normalize_char);
				for i in 0..NUM_BTNS {
					if app.bindings[i].matches_event(key, character) {
						app.held_keys[i] = true;
					}
				}
				if app.alt_backslash_for_b && matches!(norm_ch, Some(b'\\') | Some(b'/')) {
					app.held_keys[4] = true;
				}
			}
			true
		}
		EditorInput::KeyUp { key, character, .. } => {
			let norm_ch = character.and_then(normalize_char);
			for i in 0..NUM_BTNS {
				if app.bindings[i].matches_event(key, character) {
					app.held_keys[i] = false;
				}
			}
			if app.alt_backslash_for_b && matches!(norm_ch, Some(b'\\') | Some(b'/')) {
				app.held_keys[4] = false;
			}
			true
		}
		EditorInput::Text(_) => true,
	}
}

fn file_event(ui: &mut Ui, app: &mut App, event: FileEvent) {
	let file = match event {
		FileEvent::Picked(f) | FileEvent::Dropped(f) => f,
		_ => return,
	};

	let size = file_size(ui, file);
	if size == 0 || size > 32 * 1024 * 1024 {
		app.status_error = Some("INVALID ROM SIZE (EXPECTED <= 32 MB)".to_string());
		return;
	}

	let mut buf = vec![0u8; size as usize];
	let mut offset = 0usize;
	while offset < buf.len() {
		let n = read_file(ui, file, offset as u64, &mut buf[offset..]);
		if n == 0 {
			break;
		}
		offset += n;
	}
	buf.truncate(offset);

	let name = file_name(ui, file);
	let kind = match detect_rom_kind(&buf, &name) {
		Ok(k) => k,
		Err(e) => {
			app.status_error = Some(e);
			return;
		}
	};

	let check = match kind {
		RomKind::Nes => Nes::new(&buf, false).map(|_| ()),
		RomKind::Gba => Gba::new(&buf).map(|_| ()),
	};

	match check {
		Ok(()) => {
			app.rom_bytes = buf;
			app.rom_kind = kind;
			app.is_default_rom = false;
			app.save_slots = [None, None, None];
			app.rom_name = if name.is_empty() {
				match kind {
					RomKind::Nes => "CUSTOM.NES".to_string(),
					RomKind::Gba => "CUSTOM.GBA".to_string(),
				}
			} else {
				name.to_ascii_uppercase()
			};
			app.status_error = None;
			app.status_msg = Some(format!(
				"LOADED {} ({})",
				app.rom_name,
				match kind { RomKind::Nes => "NES", RomKind::Gba => "GBA" }
			));
			if app.powered_on {
				app.restart(ui);
			} else {
				app.console = None;
				request_frame(ui);
			}
		}
		Err(err) => {
			app.status_error = Some(err);
		}
	}
}

fn win98_btn(ui: &Ui, active: bool) -> Style {
	let base = default_style(ui);
	let fallback = Style {
		background: if active { WIN_HOVER } else { WIN_FACE },
		text: WIN_WHITE,
		padding: Padding::xy(8., 4.),
		rounding: 0.,
		font_size: 10.,
		..base
	};
	let st = if active {
		get_style(ui, "win98-btn-active", fallback)
	} else {
		get_style(ui, "button", fallback)
	};
	Style {
		padding: Padding::xy(8., 4.),
		rounding: 0.,
		height: fixed(22.),
		align: Align::Center,
		justify: Align::Center,
		..st
	}
}

fn win98_caption_btn(ui: &Ui) -> Style {
	let base = default_style(ui);
	let st = get_style(ui, "win98-btn-win", base);
	Style {
		width: fixed(18.),
		height: fixed(16.),
		padding: Padding::all(0.),
		rounding: 0.,
		align: Align::Center,
		justify: Align::Center,
		..st
	}
}

fn show(ui: &mut Ui, app: &mut App) {
	let pad_buf = app.ensure_pad_buffer(ui);

	let dt = ui.input.delta_time.clamp(0.0, 0.1);
	app.recompute_buttons(ui, dt);

	// Step emulator when powered on
	if app.powered_on {
		let target_fps = app.target_fps.clamp(15, 120) as f32;
		let step_dt = 1.0 / target_fps;
		app.frame_accum = (app.frame_accum + dt).min(step_dt * 2.0);

		let nes_btns = app.nes_button_byte();
		let gba_btns = app.gba_button_mask();
		let max_steps = match app.rom_kind {
			RomKind::Nes => 2,
			RomKind::Gba => 1, // Keep GBA safely within WASM per-tick fuel budget
		};

		let mut stepped = 0u32;
		let mut pending_audio: Vec<SoundEvent> = Vec::new();
		if let Some(c) = app.console.as_mut() {
			match c {
				Console::Nes(n) => n.controller1 = nes_btns,
				Console::Gba(g) => g.set_buttons(gba_btns),
			}
			while app.frame_accum >= step_dt && stepped < max_steps {
				c.step_frame();
				app.frame_accum -= step_dt;
				stepped += 1;
			}
			if let Console::Nes(n) = c {
				if !n.sound_events.is_empty() {
					pending_audio.append(&mut n.sound_events);
				}
			}
		}

		for ev in pending_audio {
			app.audio.handle_event(ui, ev);
		}

		if stepped > 0 {
			if let Some(c) = app.console.as_ref() {
				let (w, h) = c.screen_size();
				let rgba = c.framebuffer().to_vec();
				app.upload_frame(ui, w, h, &rgba);
			}
			app.fps_frames += stepped;
		}

		app.fps_timer += dt;
		if app.fps_timer >= 0.5 {
			app.measured_fps = (app.fps_frames as f32) / app.fps_timer;
			app.fps_timer = 0.0;
			app.fps_frames = 0;
		}

		request_frame(ui);
	}

	let base = default_style(ui);
	let win_style = get_style(ui, "win98-window", base);
	let caption_style = get_style(ui, "win98-caption", base);
	let caption_title_style = get_style(ui, "win98-caption-title", base);
	let toolbar_style = get_style(ui, "win98-toolbar", base);
	let panel_style = get_style(ui, "win98-panel", base);
	let taskbar_style = get_style(ui, "win98-taskbar", base);
	let well_style = get_style(ui, "win98-well", base);
	let muted_style = get_style(ui, "win98-muted", base);
	let btn_idle = win98_btn(ui, false);
	let btn_active = win98_btn(ui, true);
	let cap_btn = win98_caption_btn(ui);
	let mut sb = StringBuilder::new();

	// Solid black Win98 Dark desktop backdrop
	column(
		ui,
		"desktop",
		Style {
			width: FILL,
			height: FILL,
			padding: Padding::all(6.),
			gap: 0.,
			background: WIN_BLACK,
			rounding: 0.,
			..base
		},
	);

	// Outer Win98 Dark Application Window
	column(
		ui,
		"win98-frame",
		Style {
			width: FILL,
			height: FILL,
			padding: Padding::all(3.),
			gap: 4.,
			rounding: 0.,
			..win_style
		},
	);

	// 1. Black Caption Bar
	row(
		ui,
		"caption-bar",
		Style {
			width: FILL,
			height: fixed(24.),
			padding: Padding::xy(6., 3.),
			gap: 4.,
			align: Align::Center,
			rounding: 0.,
			..caption_style
		},
	);
	let sys_tag = match app.rom_kind {
		RomKind::Nes => "NES",
		RomKind::Gba => "GBA",
	};
	let title_str = if app.rom_name.is_empty() {
		sb.format(format_args!(
			"LegacyStudios [{}]",
			if app.powered_on { "RUNNING" } else { "POWER OFF" }
		))
	} else {
		sb.format(format_args!(
			"LegacyStudios - {} ({}) [{}]",
			app.rom_name,
			sys_tag,
			if app.powered_on { "RUNNING" } else { "POWER OFF" }
		))
	};
	text(ui, "caption-title", title_str, Style { width: FILL, ..caption_title_style });

	edit_text(
		ui,
		"nes-pad",
		pad_buf,
		Style {
			width: fixed(1.),
			height: fixed(1.),
			padding: Padding::all(0.),
			background: WIN_BLACK,
			text: WIN_BLACK,
			rounding: 0.,
			..base
		},
	);
	if button(ui, "_###win-min", cap_btn) {
		app.show_settings = !app.show_settings;
	}
	if button(ui, "[]###win-max", cap_btn) {
		app.integer_scale = !app.integer_scale;
		app.need_focus = app.powered_on;
	}
	if button(ui, "X###win-close", cap_btn) {
		app.power_off(ui);
	}
	end(ui); // caption-bar

	// 2. Classic Win98 Dark Console Toolbar
	wrap_row(
		ui,
		"toolbar",
		Style {
			width: FILL,
			padding: Padding::xy(5., 4.),
			gap: 5.,
			align: Align::Center,
			rounding: 0.,
			..toolbar_style
		},
	);
	keep_selection(ui, "nes-pad");

	if button(
		ui,
		if app.powered_on { "[*] On###power-on" } else { "On###power-on" },
		if app.powered_on { btn_active } else { btn_idle },
	) {
		app.power_on(ui);
	}

	if button(
		ui,
		if !app.powered_on { "[*] Off###power-off" } else { "Off###power-off" },
		if !app.powered_on { btn_active } else { btn_idle },
	) {
		app.power_off(ui);
	}

	if button(ui, "Restart###restart", btn_idle) {
		app.restart(ui);
	}

	if button(ui, "Select###select", btn_idle) {
		app.pulse_button(ui, 6);
	}

	if button(ui, "Start###start", btn_idle) {
		app.pulse_button(ui, 7);
	}

	if button(ui, "Save###save-state", btn_idle) {
		app.save_current_state();
	}

	let has_save = app.save_slots[app.active_slot].is_some();
	if button(
		ui,
		if has_save { "Load*###load-state" } else { "Load###load-state" },
		if has_save { btn_active } else { btn_idle },
	) {
		app.load_current_state(ui);
	}

	if button(
		ui,
		if app.run_lock { "Run Lock: ON###run-lock" } else { "Run Lock: OFF###run-lock" },
		if app.run_lock { btn_active } else { btn_idle },
	) {
		app.run_lock = !app.run_lock;
		app.need_focus = app.powered_on;
	}

	if button(
		ui,
		if app.audio.muted { "Sound: OFF###sound-mute" } else { "Sound: ON###sound-mute" },
		if !app.audio.muted { btn_active } else { btn_idle },
	) {
		app.audio.muted = !app.audio.muted;
		app.audio.apply_volume_mute(ui);
		app.need_focus = app.powered_on;
	}

	if button(ui, "Load ROM###toolbar-load-rom", btn_idle) {
		pick_files(ui);
	}

	if button(
		ui,
		"Settings###settings",
		if app.show_settings { btn_active } else { btn_idle },
	) {
		app.show_settings = !app.show_settings;
		if !app.show_settings {
			app.rebinding = None;
			app.need_focus = app.powered_on;
		}
	}

	end(ui); // toolbar

	if let Some(err) = &app.status_error {
		row(
			ui,
			"error-row",
			Style {
				width: FILL,
				padding: Padding::xy(6., 4.),
				background: WIN_SELECT,
				rounding: 0.,
				..base
			},
		);
		text(ui, "error-banner", sb.format(format_args!("ERROR: {err}")), Style { text: WIN_WHITE, ..base });
		end(ui);
	} else if let Some(msg) = &app.status_msg {
		row(
			ui,
			"msg-row",
			Style {
				width: FILL,
				padding: Padding::xy(6., 3.),
				background: WIN_BLACK,
				rounding: 0.,
				..base
			},
		);
		text(ui, "msg-banner", msg, muted_style);
		end(ui);
	}

	// 3. Collapsible Win98 Dark Settings Dialog Panel
	if app.show_settings {
		column(
			ui,
			"settings-panel",
			Style {
				width: FILL,
				padding: Padding::all(8.),
				gap: 7.,
				rounding: 0.,
				..panel_style
			},
		);

		// Frame Rate, Volume, Display & Save Slot row
		wrap_row(
			ui,
			"fps-row",
			Style {
				width: FILL,
				gap: 6.,
				align: Align::Center,
				..base
			},
		);
		text(
			ui,
			"fps-label",
			sb.format(format_args!("FPS GOAL: {:>3}", app.target_fps)),
			Style { width: fixed(125.), ..base },
		);
		slider(ui, "fps-slider", &mut app.target_fps, 30..=120, 5, Style { width: fixed(120.), ..base });
		for preset in [30, 60, 120] {
			let lbl = sb.format(format_args!("{preset}###fps-{preset}"));
			if button(ui, lbl, if app.target_fps == preset { btn_active } else { btn_idle }) {
				app.target_fps = preset;
			}
		}
		text(
			ui,
			"vol-label",
			sb.format(format_args!("VOL: {:>3}%", app.audio.volume)),
			Style { width: fixed(85.), ..base },
		);
		if slider(ui, "vol-slider", &mut app.audio.volume, 0..=100, 5, Style { width: fixed(100.), ..base }) {
			app.audio.apply_volume_mute(ui);
		}
		text(ui, "slot-label", "SLOT:", muted_style);
		for s in 0..3 {
			let filled = if app.save_slots[s].is_some() { "*" } else { "" };
			let lbl = sb.format(format_args!("{}{}###slot-{s}", s + 1, filled));
			if button(ui, lbl, if app.active_slot == s { btn_active } else { btn_idle }) {
				app.active_slot = s;
			}
		}
		if button(
			ui,
			if app.scanlines { "CRT: ON###scanlines" } else { "CRT: OFF###scanlines" },
			if app.scanlines { btn_active } else { btn_idle },
		) {
			app.scanlines = !app.scanlines;
		}
		if button(
			ui,
			if app.integer_scale { "SCALE: INT###scale-mode" } else { "SCALE: FIT###scale-mode" },
			if app.integer_scale { btn_active } else { btn_idle },
		) {
			app.integer_scale = !app.integer_scale;
		}
		if button(ui, "LOAD .GBA/.NES...###load-rom", btn_idle) {
			pick_files(ui);
		}
		if button(ui, "DEFAULT ROM###restore-default", btn_idle) {
			app.rom_bytes = DEFAULT_ROM.to_vec();
			app.rom_kind = RomKind::Nes;
			app.rom_name.clear();
			app.is_default_rom = true;
			app.save_slots = [None, None, None];
			app.status_msg = None;
			if app.powered_on {
				app.restart(ui);
			} else {
				app.console = None;
			}
		}
		end(ui); // fps-row

		// Key Rebinding header & presets
		wrap_row(
			ui,
			"bind-header",
			Style {
				width: FILL,
				gap: 6.,
				align: Align::Center,
				..base
			},
		);
		text(
			ui,
			"bind-title",
			if app.rebinding.is_some() {
				"PRESS ANY KEY TO BIND (ESC = CANCEL):"
			} else {
				"KEY MAPPING (CLICK TO REBIND):"
			},
			if app.rebinding.is_some() { base } else { muted_style },
		);
		if button(ui, "WASD + , .###preset-comma-dot", btn_idle) {
			app.bindings = default_bindings();
			app.alt_backslash_for_b = true;
			app.rebinding = None;
		}
		if button(ui, "WASD + . \\###preset-dot-bs", btn_idle) {
			app.bindings = [
				KeyBind::Key(Key::W), KeyBind::Key(Key::S), KeyBind::Key(Key::A), KeyBind::Key(Key::D),
				KeyBind::Char(b'\\'), KeyBind::Char(b'.'), KeyBind::Key(Key::Tab), KeyBind::Key(Key::Enter),
				KeyBind::Key(Key::Q), KeyBind::Key(Key::E),
			];
			app.alt_backslash_for_b = false;
			app.rebinding = None;
		}
		if button(ui, "ARROWS + Z X###preset-arrows", btn_idle) {
			app.bindings = [
				KeyBind::Key(Key::Up), KeyBind::Key(Key::Down), KeyBind::Key(Key::Left), KeyBind::Key(Key::Right),
				KeyBind::Key(Key::Z), KeyBind::Key(Key::X), KeyBind::Key(Key::Tab), KeyBind::Key(Key::Enter),
				KeyBind::Key(Key::A), KeyBind::Key(Key::S),
			];
			app.alt_backslash_for_b = false;
			app.rebinding = None;
		}
		end(ui); // bind-header

		wrap_row(
			ui,
			"bind-buttons",
			Style {
				width: FILL,
				gap: 5.,
				..base
			},
		);
		for i in 0..NUM_BTNS {
			let is_waiting = app.rebinding == Some(i);
			let label = if is_waiting {
				sb.format(format_args!("{}: [PRESS KEY]###bind-{i}", BTN_NAMES[i]))
			} else if i == 4 && app.alt_backslash_for_b {
				sb.format(format_args!("{}: {},\\###bind-{i}", BTN_NAMES[i], app.bindings[i].label()))
			} else {
				sb.format(format_args!("{}: {}###bind-{i}", BTN_NAMES[i], app.bindings[i].label()))
			};
			if button(ui, label, if is_waiting { btn_active } else { btn_idle }) {
				if is_waiting {
					app.rebinding = None;
				} else {
					app.rebinding = Some(i);
					app.need_focus = true;
				}
			}
		}
		end(ui); // bind-buttons

		end(ui); // settings-panel
	}

	// 4. Inset Win98 CRT Viewport
	drawing_area(ui, "nes-screen", Style { width: FILL, height: FILL, ..base });

	// 5. Classic Win98 Dark Taskbar / Status Bar
	row(
		ui,
		"taskbar",
		Style {
			width: FILL,
			height: fixed(28.),
			padding: Padding::xy(5., 3.),
			gap: 6.,
			align: Align::Center,
			rounding: 0.,
			..taskbar_style
		},
	);

	let b_str = if app.alt_backslash_for_b { ",/\\" } else { app.bindings[4].label() };
	let controls_text = sb.format(format_args!(
		"MOVE:{}{}{}{}  B:{}  A:{}  L:{}  R:{}  SEL:{}  STA:{}",
		app.bindings[0].label(), app.bindings[2].label(), app.bindings[1].label(), app.bindings[3].label(),
		b_str, app.bindings[5].label(), app.bindings[8].label(), app.bindings[9].label(),
		app.bindings[6].label(), app.bindings[7].label(),
	));
	row(
		ui,
		"well-controls",
		Style {
			width: FILL,
			height: fixed(20.),
			padding: Padding::xy(6., 0.),
			align: Align::Center,
			rounding: 0.,
			..well_style
		},
	);
	text(ui, "controls-hint", controls_text, muted_style);
	end(ui);

	row(
		ui,
		"well-fps",
		Style {
			width: FIT,
			height: fixed(20.),
			padding: Padding::xy(8., 0.),
			align: Align::Center,
			rounding: 0.,
			..well_style
		},
	);
	let fps_str = if app.powered_on {
		sb.format(format_args!("{} | {:>2.0}/{} FPS | S{}", sys_tag, app.measured_fps, app.target_fps, app.active_slot + 1))
	} else {
		sb.format(format_args!("OFF | {} FPS | S{}", app.target_fps, app.active_slot + 1))
	};
	text(ui, "fps-well-text", fps_str, Style { text: WIN_WHITE, ..muted_style });
	end(ui);

	end(ui); // taskbar
	end(ui); // win98-frame
	end(ui); // desktop

	if app.need_focus {
		focus_editor(ui, "nes-pad");
		app.need_focus = false;
	}
}

fn draw_bevel_rect(ui: &mut Ui, r: Rect, raised: bool) {
	let tl = if raised { WIN_WHITE } else { WIN_SHADOW };
	let br = if raised { WIN_SHADOW } else { WIN_WHITE };
	let x0 = r.x.floor() + 0.5;
	let y0 = r.y.floor() + 0.5;
	let x1 = (r.x + r.w).floor() - 0.5;
	let y1 = (r.y + r.h).floor() - 0.5;

	draw_line(ui, Line { start: Vec2(x0, y0), end: Vec2(x1, y0), width: 1.0, color: tl, ..Line::default() });
	draw_line(ui, Line { start: Vec2(x0, y0), end: Vec2(x0, y1), width: 1.0, color: tl, ..Line::default() });
	draw_line(ui, Line { start: Vec2(x0, y1), end: Vec2(x1, y1), width: 1.0, color: br, ..Line::default() });
	draw_line(ui, Line { start: Vec2(x1, y0), end: Vec2(x1, y1), width: 1.0, color: br, ..Line::default() });
}

fn draw_terminal_text(ui: &mut Ui, text_str: &str, x: f32, y: f32, size: f32, color: Color) {
	draw_text(
		ui,
		text_str,
		DrawTextOptions {
			position: Vec2(x.floor(), y.floor()),
			size,
			color,
		},
	);
}

fn draw(ui: &mut Ui, app: &mut App, area: DrawingArea) {
	if area.pointer.pressed && app.powered_on {
		app.need_focus = true;
		request_frame(ui);
	}

	let w = area.size.x.max(1.0);
	let h = area.size.y.max(1.0);

	let mut clip = Path::new();
	clip.rectangle(Rect(0.0, 0.0, w, h));
	begin_clip(ui, &clip);

	draw_rectangle(ui, Rectangle { bounds: Rect(0.0, 0.0, w, h), fill: WIN_PANEL, ..Rectangle::default() });
	draw_bevel_rect(ui, Rect(0.0, 0.0, w, h), true);
	if w > 6.0 && h > 6.0 {
		draw_bevel_rect(ui, Rect(2.0, 2.0, w - 4.0, h - 4.0), true);
	}

	let inset = 5.0;
	let inner = Rect(inset, inset, (w - inset * 2.0).max(1.0), (h - inset * 2.0).max(1.0));
	draw_rectangle(ui, Rectangle { bounds: inner, fill: WIN_BLACK, ..Rectangle::default() });
	draw_bevel_rect(ui, inner, false);

	let src_w = app.frame_w.max(1) as f32;
	let src_h = app.frame_h.max(1) as f32;
	let pad = 8.0;
	let avail_w = (inner.w - pad * 2.0).max(1.0);
	let avail_h = (inner.h - pad * 2.0).max(1.0);
	let raw_scale = (avail_w / src_w).min(avail_h / src_h);
	let scale = if app.integer_scale && raw_scale >= 1.0 {
		raw_scale.floor()
	} else {
		raw_scale.max(0.25)
	};
	let draw_w = src_w * scale;
	let draw_h = src_h * scale;
	let ox = (inner.x + (inner.w - draw_w) * 0.5).floor();
	let oy = (inner.y + (inner.h - draw_h) * 0.5).floor();

	if app.powered_on {
		if let Some(img) = app.frame_image {
			let mut placed = PlacedImage::new(img, Rect(ox, oy, draw_w, draw_h));
			placed.pixelated = true;
			draw_image(ui, placed);

			if app.scanlines && scale >= 2.0 {
				let step = scale.max(3.0);
				let mut y = oy;
				while y < oy + draw_h {
					draw_rectangle(
						ui,
						Rectangle {
							bounds: Rect(ox, y, draw_w, 1.0),
							fill: [0.0, 0.0, 0.0, 0.36],
							..Rectangle::default()
						},
					);
					y += step;
				}
			}
		}

		draw_bevel_rect(ui, Rect(ox - 1.0, oy - 1.0, draw_w + 2.0, draw_h + 2.0), false);

		if app.active_mask != 0 {
			let mut x_cursor = ox + draw_w - 4.0;
			let short_names = ["U", "D", "L", "R", "B", "A", "SEL", "STA", "L", "R"];
			for i in (0..NUM_BTNS).rev() {
				if (app.active_mask & (1u16 << i)) != 0 {
					let pw = if i == 6 || i == 7 { 34.0 } else { 18.0 };
					x_cursor -= pw + 3.0;
					let badge = Rect(x_cursor, oy + 4.0, pw, 16.0);
					draw_rectangle(ui, Rectangle { bounds: badge, fill: WIN_BLACK, ..Rectangle::default() });
					draw_bevel_rect(ui, badge, true);
					draw_terminal_text(ui, short_names[i], x_cursor + 5.0, oy + 15.0, 8.0, WIN_WHITE);
				}
			}
		}
	} else {
		let tx = (inner.x + 20.0).min(ox + 16.0).max(inner.x + 12.0);
		let ty = (inner.y + inner.h * 0.5 - 56.0).max(inner.y + 28.0);

		draw_terminal_text(ui, "C:\\LEGACYSTUDIOS> CONSOLE.EXE", tx, ty, 12.0, WIN_WHITE);
		draw_terminal_text(ui, "------------------------------------------------", tx, ty + 18.0, 10.0, WIN_STROKE);
		draw_terminal_text(ui, "CONSOLE STATUS : POWER OFF", tx, ty + 38.0, 10.0, WIN_WHITE);
		draw_terminal_text(ui, "SYSTEMS        : NES (.NES/.ROM) + GBA (.GBA)", tx, ty + 56.0, 10.0, WIN_MUTED);
		draw_terminal_text(ui, "CONTROLS       : WASD=MOVE  ,/\\=B  .=A  Q/E=L/R", tx, ty + 74.0, 10.0, WIN_MUTED);
		draw_terminal_text(ui, "SAVE STATES    : 3 QUICK SLOTS ([SAVE] / [LOAD])", tx, ty + 92.0, 10.0, WIN_MUTED);
		draw_terminal_text(ui, "> CLICK [ON] TO BOOT  OR  DROP A .GBA/.NES ROM_", tx, ty + 118.0, 11.0, WIN_ACTIVE_EDGE);
	}

	end_clip(ui);
}

site!(App, show; drawing = draw; files = file_event; input = pad_input);
