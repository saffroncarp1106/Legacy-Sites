//! Color math, HSV/HSL conversions, Photoshop-compatible blend modes, and swatch palettes.

use crate::aqua::Color;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba8 {
	pub r: u8,
	pub g: u8,
	pub b: u8,
	pub a: u8,
}

impl Default for Rgba8 {
	fn default() -> Self {
		Self { r: 0, g: 0, b: 0, a: 255 }
	}
}

impl Rgba8 {
	pub const TRANSPARENT: Self = Self { r: 0, g: 0, b: 0, a: 0 };
	pub const BLACK: Self = Self { r: 0, g: 0, b: 0, a: 255 };
	pub const WHITE: Self = Self { r: 255, g: 255, b: 255, a: 255 };

	#[inline]
	pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
		Self { r, g, b, a }
	}

	#[inline]
	pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
		Self { r, g, b, a: 255 }
	}

	#[inline]
	pub fn to_color(self) -> Color {
		[
			self.r as f32 / 255.0,
			self.g as f32 / 255.0,
			self.b as f32 / 255.0,
			self.a as f32 / 255.0,
		]
	}

	#[inline]
	pub fn to_hex(self) -> String {
		format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
	}

	pub fn from_hex(s: &str) -> Option<Self> {
		let s = s.trim().trim_start_matches('#');
		if s.len() == 6 {
			let r = u8::from_str_radix(&s[0..2], 16).ok()?;
			let g = u8::from_str_radix(&s[2..4], 16).ok()?;
			let b = u8::from_str_radix(&s[4..6], 16).ok()?;
			Some(Self::rgb(r, g, b))
		} else if s.len() == 8 {
			let r = u8::from_str_radix(&s[0..2], 16).ok()?;
			let g = u8::from_str_radix(&s[2..4], 16).ok()?;
			let b = u8::from_str_radix(&s[4..6], 16).ok()?;
			let a = u8::from_str_radix(&s[6..8], 16).ok()?;
			Some(Self::new(r, g, b, a))
		} else {
			None
		}
	}

	#[inline]
	pub fn luma_f32(self) -> f32 {
		0.299 * (self.r as f32 / 255.0)
			+ 0.587 * (self.g as f32 / 255.0)
			+ 0.114 * (self.b as f32 / 255.0)
	}
}

/// Convert RGB (0..=1) to HSV (h in 0..360, s in 0..1, v in 0..1).
pub fn rgb_to_hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
	let max = r.max(g).max(b);
	let min = r.min(g).min(b);
	let d = max - min;
	let s = if max <= 1e-6 { 0.0 } else { d / max };
	let v = max;
	let h = if d <= 1e-6 {
		0.0
	} else if (max - r).abs() <= 1e-6 {
		60.0 * (((g - b) / d).rem_euclid(6.0))
	} else if (max - g).abs() <= 1e-6 {
		60.0 * ((b - r) / d + 2.0)
	} else {
		60.0 * ((r - g) / d + 4.0)
	};
	(h.rem_euclid(360.0), s.clamp(0.0, 1.0), v.clamp(0.0, 1.0))
}

/// Convert HSV (h in 0..360, s in 0..1, v in 0..1) to RGB (0..=1).
pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
	let h = h.rem_euclid(360.0);
	let s = s.clamp(0.0, 1.0);
	let v = v.clamp(0.0, 1.0);
	let c = v * s;
	let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
	let m = v - c;
	let (r1, g1, b1) = if h < 60.0 {
		(c, x, 0.0)
	} else if h < 120.0 {
		(x, c, 0.0)
	} else if h < 180.0 {
		(0.0, c, x)
	} else if h < 240.0 {
		(0.0, x, c)
	} else if h < 300.0 {
		(x, 0.0, c)
	} else {
		(c, 0.0, x)
	};
	(
		(r1 + m).clamp(0.0, 1.0),
		(g1 + m).clamp(0.0, 1.0),
		(b1 + m).clamp(0.0, 1.0),
	)
}

pub fn hsv_to_rgba8(h: f32, s: f32, v: f32) -> Rgba8 {
	let (r, g, b) = hsv_to_rgb(h, s, v);
	Rgba8::rgb(
		(r * 255.0 + 0.5) as u8,
		(g * 255.0 + 0.5) as u8,
		(b * 255.0 + 0.5) as u8,
	)
}

pub fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
	let max = r.max(g).max(b);
	let min = r.min(g).min(b);
	let l = 0.5 * (max + min);
	let d = max - min;
	if d <= 1e-6 {
		return (0.0, 0.0, l);
	}
	let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6);
	let h = if (max - r).abs() <= 1e-6 {
		60.0 * (((g - b) / d).rem_euclid(6.0))
	} else if (max - g).abs() <= 1e-6 {
		60.0 * ((b - r) / d + 2.0)
	} else {
		60.0 * ((r - g) / d + 4.0)
	};
	(h.rem_euclid(360.0), s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

pub fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
	let h = h.rem_euclid(360.0);
	let s = s.clamp(0.0, 1.0);
	let l = l.clamp(0.0, 1.0);
	let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
	let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
	let m = l - 0.5 * c;
	let (r1, g1, b1) = if h < 60.0 {
		(c, x, 0.0)
	} else if h < 120.0 {
		(x, c, 0.0)
	} else if h < 180.0 {
		(0.0, c, x)
	} else if h < 240.0 {
		(0.0, x, c)
	} else if h < 300.0 {
		(x, 0.0, c)
	} else {
		(c, 0.0, x)
	};
	(
		(r1 + m).clamp(0.0, 1.0),
		(g1 + m).clamp(0.0, 1.0),
		(b1 + m).clamp(0.0, 1.0),
	)
}

/// All 16 standard Photoshop/PDF blend modes + Linear Dodge (Add).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlendMode {
	#[default]
	Normal,
	Darken,
	Multiply,
	ColorBurn,
	Lighten,
	Screen,
	ColorDodge,
	LinearDodge,
	Overlay,
	SoftLight,
	HardLight,
	Difference,
	Exclusion,
	Hue,
	Saturation,
	Color,
	Luminosity,
}

impl BlendMode {
	pub const ALL: [Self; 17] = [
		Self::Normal,
		Self::Darken,
		Self::Multiply,
		Self::ColorBurn,
		Self::Lighten,
		Self::Screen,
		Self::ColorDodge,
		Self::LinearDodge,
		Self::Overlay,
		Self::SoftLight,
		Self::HardLight,
		Self::Difference,
		Self::Exclusion,
		Self::Hue,
		Self::Saturation,
		Self::Color,
		Self::Luminosity,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::Normal => "Normal",
			Self::Darken => "Darken",
			Self::Multiply => "Multiply",
			Self::ColorBurn => "Color Burn",
			Self::Lighten => "Lighten",
			Self::Screen => "Screen",
			Self::ColorDodge => "Color Dodge",
			Self::LinearDodge => "Linear Dodge (Add)",
			Self::Overlay => "Overlay",
			Self::SoftLight => "Soft Light",
			Self::HardLight => "Hard Light",
			Self::Difference => "Difference",
			Self::Exclusion => "Exclusion",
			Self::Hue => "Hue",
			Self::Saturation => "Saturation",
			Self::Color => "Color",
			Self::Luminosity => "Luminosity",
		}
	}
}

#[inline]
fn lum(c: [f32; 3]) -> f32 {
	0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

#[inline]
fn sat(c: [f32; 3]) -> f32 {
	c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

#[inline]
fn clip_color(mut c: [f32; 3]) -> [f32; 3] {
	let l = lum(c);
	let n = c[0].min(c[1]).min(c[2]);
	let x = c[0].max(c[1]).max(c[2]);
	if n < 0.0 {
		let d = (l - n).max(1e-6);
		for ch in &mut c {
			*ch = l + ((*ch - l) * l) / d;
		}
	}
	if x > 1.0 {
		let d = (x - l).max(1e-6);
		for ch in &mut c {
			*ch = l + ((*ch - l) * (1.0 - l)) / d;
		}
	}
	[c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0)]
}

#[inline]
fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
	let d = l - lum(c);
	clip_color([c[0] + d, c[1] + d, c[2] + d])
}

fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
	let mut idx = [0usize, 1, 2];
	if c[idx[0]] > c[idx[1]] {
		idx.swap(0, 1);
	}
	if c[idx[1]] > c[idx[2]] {
		idx.swap(1, 2);
	}
	if c[idx[0]] > c[idx[1]] {
		idx.swap(0, 1);
	}
	let mut out = [0.0f32; 3];
	let span = c[idx[2]] - c[idx[0]];
	if span > 1e-6 {
		out[idx[1]] = ((c[idx[1]] - c[idx[0]]) * s) / span;
		out[idx[2]] = s;
	}
	out
}

#[inline]
fn blend_channel(mode: BlendMode, b: f32, s: f32) -> f32 {
	match mode {
		BlendMode::Normal => s,
		BlendMode::Darken => b.min(s),
		BlendMode::Multiply => b * s,
		BlendMode::ColorBurn => {
			if b >= 1.0 {
				1.0
			} else if s <= 0.0 {
				0.0
			} else {
				1.0 - ((1.0 - b) / s).min(1.0)
			}
		}
		BlendMode::Lighten => b.max(s),
		BlendMode::Screen => b + s - b * s,
		BlendMode::ColorDodge => {
			if b <= 0.0 {
				0.0
			} else if s >= 1.0 {
				1.0
			} else {
				(b / (1.0 - s)).min(1.0)
			}
		}
		BlendMode::LinearDodge => (b + s).min(1.0),
		BlendMode::Overlay => {
			if b <= 0.5 {
				2.0 * b * s
			} else {
				1.0 - 2.0 * (1.0 - b) * (1.0 - s)
			}
		}
		BlendMode::SoftLight => {
			if s <= 0.5 {
				b - (1.0 - 2.0 * s) * b * (1.0 - b)
			} else {
				let d = if b <= 0.25 {
					((16.0 * b - 12.0) * b + 4.0) * b
				} else {
					b.sqrt()
				};
				b + (2.0 * s - 1.0) * (d - b)
			}
		}
		BlendMode::HardLight => {
			if s <= 0.5 {
				2.0 * b * s
			} else {
				1.0 - 2.0 * (1.0 - b) * (1.0 - s)
			}
		}
		BlendMode::Difference => (b - s).abs(),
		BlendMode::Exclusion => b + s - 2.0 * b * s,
		_ => s,
	}
}

/// Porter-Duff Source-Over with Photoshop blend modes on straight RGBA8 pixels.
#[inline]
pub fn composite_pixel(dst: &mut [u8; 4], src: [u8; 4], opacity: f32, mode: BlendMode) {
	let sa = (src[3] as f32 / 255.0) * opacity;
	if sa <= 1e-4 {
		return;
	}
	let da = dst[3] as f32 / 255.0;

	// Fast path for Normal blend on opaque or semi-transparent pixels.
	if mode == BlendMode::Normal {
		if sa >= 0.999 {
			dst[0] = src[0];
			dst[1] = src[1];
			dst[2] = src[2];
			dst[3] = 255;
			return;
		}
		let out_a = sa + da * (1.0 - sa);
		if out_a <= 1e-5 {
			*dst = [0, 0, 0, 0];
			return;
		}
		let inv = 1.0 / out_a;
		let da_rem = da * (1.0 - sa);
		dst[0] = ((src[0] as f32 * sa + dst[0] as f32 * da_rem) * inv + 0.5).clamp(0.0, 255.0) as u8;
		dst[1] = ((src[1] as f32 * sa + dst[1] as f32 * da_rem) * inv + 0.5).clamp(0.0, 255.0) as u8;
		dst[2] = ((src[2] as f32 * sa + dst[2] as f32 * da_rem) * inv + 0.5).clamp(0.0, 255.0) as u8;
		dst[3] = (out_a * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
		return;
	}

	let sc = [src[0] as f32 / 255.0, src[1] as f32 / 255.0, src[2] as f32 / 255.0];
	if da <= 1e-5 {
		dst[0] = src[0];
		dst[1] = src[1];
		dst[2] = src[2];
		dst[3] = (sa * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
		return;
	}
	let bc = [dst[0] as f32 / 255.0, dst[1] as f32 / 255.0, dst[2] as f32 / 255.0];

	let blended = match mode {
		BlendMode::Hue => set_lum(set_sat(sc, sat(bc)), lum(bc)),
		BlendMode::Saturation => set_lum(set_sat(bc, sat(sc)), lum(bc)),
		BlendMode::Color => set_lum(sc, lum(bc)),
		BlendMode::Luminosity => set_lum(bc, lum(sc)),
		_ => [
			blend_channel(mode, bc[0], sc[0]),
			blend_channel(mode, bc[1], sc[1]),
			blend_channel(mode, bc[2], sc[2]),
		],
	};

	let out_a = sa + da * (1.0 - sa);
	if out_a <= 1e-5 {
		*dst = [0, 0, 0, 0];
		return;
	}
	let inv = 1.0 / out_a;
	for c in 0..3 {
		let cr = (1.0 - da) * sc[c] + da * blended[c];
		let out_c = (sa * cr + da * (1.0 - sa) * bc[c]) * inv;
		dst[c] = (out_c * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
	}
	dst[3] = (out_a * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
}

/// Curated PhotoCraft studio swatches (24 rich artist swatches).
pub const STUDIO_SWATCHES: [Rgba8; 24] = [
	Rgba8::rgb(255, 255, 255),
	Rgba8::rgb(209, 213, 219),
	Rgba8::rgb(130, 138, 150),
	Rgba8::rgb(64, 69, 78),
	Rgba8::rgb(26, 28, 34),
	Rgba8::rgb(0, 0, 0),
	Rgba8::rgb(239, 68, 68),
	Rgba8::rgb(249, 115, 22),
	Rgba8::rgb(245, 158, 11),
	Rgba8::rgb(234, 179, 8),
	Rgba8::rgb(132, 204, 22),
	Rgba8::rgb(34, 197, 94),
	Rgba8::rgb(16, 185, 129),
	Rgba8::rgb(20, 184, 166),
	Rgba8::rgb(6, 182, 212),
	Rgba8::rgb(14, 165, 233),
	Rgba8::rgb(47, 123, 245),
	Rgba8::rgb(99, 102, 241),
	Rgba8::rgb(139, 92, 246),
	Rgba8::rgb(168, 85, 247),
	Rgba8::rgb(217, 70, 239),
	Rgba8::rgb(236, 72, 153),
	Rgba8::rgb(244, 63, 94),
	Rgba8::rgb(180, 83, 9),
];
