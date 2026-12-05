//! High-speed pure-Rust image filters (all selection-aware, O(N) running-sum blurs!).

use crate::color::Rgba8;
use crate::document::SelectionMask;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterKind {
	GaussianBlur,
	BoxBlur,
	MotionBlur,
	UnsharpMask,
	AddNoise,
	Pixelate,
	Twirl,
	Wave,
	Spherize,
	Vignette,
	Emboss,
	EdgeDetect,
	Halftone,
	ChromaticAberration,
	RenderClouds,
	OilPaint,
}

impl FilterKind {
	pub const ALL: [Self; 16] = [
		Self::GaussianBlur,
		Self::BoxBlur,
		Self::MotionBlur,
		Self::UnsharpMask,
		Self::AddNoise,
		Self::Pixelate,
		Self::Twirl,
		Self::Wave,
		Self::Spherize,
		Self::Vignette,
		Self::Emboss,
		Self::EdgeDetect,
		Self::Halftone,
		Self::ChromaticAberration,
		Self::RenderClouds,
		Self::OilPaint,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::GaussianBlur => "Gaussian Blur",
			Self::BoxBlur => "Box Blur",
			Self::MotionBlur => "Motion Blur",
			Self::UnsharpMask => "Unsharp Mask (Sharpen)",
			Self::AddNoise => "Add Noise",
			Self::Pixelate => "Pixelate (Mosaic)",
			Self::Twirl => "Twirl",
			Self::Wave => "Wave",
			Self::Spherize => "Spherize / Pinch",
			Self::Vignette => "Vignette",
			Self::Emboss => "Emboss",
			Self::EdgeDetect => "Find Edges",
			Self::Halftone => "Color Halftone",
			Self::ChromaticAberration => "Chromatic Aberration",
			Self::RenderClouds => "Render Clouds",
			Self::OilPaint => "Oil Paint",
		}
	}

	pub fn category(self) -> &'static str {
		match self {
			Self::GaussianBlur | Self::BoxBlur | Self::MotionBlur => "Blur",
			Self::UnsharpMask => "Sharpen",
			Self::AddNoise => "Noise",
			Self::Pixelate | Self::Halftone => "Pixelate",
			Self::Twirl | Self::Wave | Self::Spherize | Self::ChromaticAberration => "Distort",
			Self::Vignette | Self::Emboss | Self::EdgeDetect | Self::OilPaint => "Stylize",
			Self::RenderClouds => "Render",
		}
	}

	pub fn param1_meta(self) -> (&'static str, i32, i32, i32) {
		match self {
			Self::GaussianBlur => ("Radius (px)", 1, 80, 12),
			Self::BoxBlur => ("Radius (px)", 1, 60, 8),
			Self::MotionBlur => ("Distance (px)", 2, 80, 18),
			Self::UnsharpMask => ("Amount (%)", 10, 300, 110),
			Self::AddNoise => ("Amount (%)", 1, 100, 18),
			Self::Pixelate => ("Cell Size (px)", 2, 64, 12),
			Self::Twirl => ("Angle (°)", -360, 360, 140),
			Self::Wave => ("Amplitude (px)", 1, 50, 12),
			Self::Spherize => ("Amount (%)", -100, 100, 60),
			Self::Vignette => ("Strength (%)", 5, 100, 55),
			Self::Emboss => ("Strength", 1, 10, 3),
			Self::EdgeDetect => ("Gain (%)", 20, 300, 120),
			Self::Halftone => ("Dot Size (px)", 3, 24, 8),
			Self::ChromaticAberration => ("Shift (px)", 1, 30, 6),
			Self::RenderClouds => ("Scale", 2, 24, 6),
			Self::OilPaint => ("Radius (px)", 1, 6, 3),
		}
	}

	pub fn param2_meta(self) -> Option<(&'static str, i32, i32, i32)> {
		match self {
			Self::MotionBlur => Some(("Angle (°)", 0, 360, 0)),
			Self::UnsharpMask => Some(("Radius (px)", 1, 24, 3)),
			Self::AddNoise => Some(("Monochrome (0/1)", 0, 1, 0)),
			Self::Wave => Some(("Wavelength (px)", 10, 200, 48)),
			Self::Vignette => Some(("Feather (%)", 10, 100, 55)),
			Self::RenderClouds => Some(("Seed", 1, 99, 1)),
			Self::OilPaint => Some(("Intensity Levels", 4, 32, 12)),
			_ => None,
		}
	}
}

/// Separable O(N) 3-pass box blur approximating Gaussian blur on a single-channel alpha buffer.
pub fn blur_alpha_channel(src: &[u8], width: u32, height: u32, radius: u32) -> Vec<u8> {
	let w = width as usize;
	let h = height as usize;
	if radius == 0 || w == 0 || h == 0 {
		return src.to_vec();
	}
	let r = (radius as usize).min(w.max(h));
	let r1 = (r / 2).max(1);
	let mut cur = src.to_vec();
	let mut tmp = vec![0u8; w * h];

	for _pass in 0..2 {
		// Horizontal running sum
		let dia = (2 * r1 + 1) as u32;
		for y in 0..h {
			let row = y * w;
			let mut acc: u32 = cur[row] as u32 * (r1 as u32 + 1);
			for k in 1..=r1 {
				acc += cur[row + k.min(w - 1)] as u32;
			}
			for x in 0..w {
				tmp[row + x] = (acc / dia) as u8;
				let remove_idx = x.saturating_sub(r1);
				let add_idx = (x + r1 + 1).min(w - 1);
				acc = acc + cur[row + add_idx] as u32 - cur[row + remove_idx] as u32;
			}
		}
		// Vertical running sum
		for x in 0..w {
			let mut acc: u32 = tmp[x] as u32 * (r1 as u32 + 1);
			for k in 1..=r1 {
				acc += tmp[k.min(h - 1) * w + x] as u32;
			}
			for y in 0..h {
				cur[y * w + x] = (acc / dia) as u8;
				let remove_y = y.saturating_sub(r1);
				let add_y = (y + r1 + 1).min(h - 1);
				acc = acc + tmp[add_y * w + x] as u32 - tmp[remove_y * w + x] as u32;
			}
		}
	}
	cur
}

/// Fast O(N) separable running-sum box blur on RGBA8.
fn box_blur_rgba_once(src: &[u8], dst: &mut [u8], tmp: &mut [u8], width: usize, height: usize, radius: usize) {
	if radius == 0 || width == 0 || height == 0 {
		dst.copy_from_slice(src);
		return;
	}
	let r = radius.min(width.max(height));
	let dia = (2 * r + 1) as u32;

	// Horizontal
	for y in 0..height {
		let row = y * width;
		let mut acc = [0u32; 4];
		let first = row * 4;
		for c in 0..4 {
			acc[c] = src[first + c] as u32 * (r as u32 + 1);
		}
		for k in 1..=r {
			let idx = (row + k.min(width - 1)) * 4;
			for c in 0..4 {
				acc[c] += src[idx + c] as u32;
			}
		}
		for x in 0..width {
			let out = (row + x) * 4;
			for c in 0..4 {
				tmp[out + c] = (acc[c] / dia) as u8;
			}
			let rem = (row + x.saturating_sub(r)) * 4;
			let add = (row + (x + r + 1).min(width - 1)) * 4;
			for c in 0..4 {
				acc[c] = acc[c] + src[add + c] as u32 - src[rem + c] as u32;
			}
		}
	}

	// Vertical
	for x in 0..width {
		let mut acc = [0u32; 4];
		let first = x * 4;
		for c in 0..4 {
			acc[c] = tmp[first + c] as u32 * (r as u32 + 1);
		}
		for k in 1..=r {
			let idx = (k.min(height - 1) * width + x) * 4;
			for c in 0..4 {
				acc[c] += tmp[idx + c] as u32;
			}
		}
		for y in 0..height {
			let out = (y * width + x) * 4;
			for c in 0..4 {
				dst[out + c] = (acc[c] / dia) as u8;
			}
			let rem = (y.saturating_sub(r) * width + x) * 4;
			let add = ((y + r + 1).min(height - 1) * width + x) * 4;
			for c in 0..4 {
				acc[c] = acc[c] + tmp[add + c] as u32 - tmp[rem + c] as u32;
			}
		}
	}
}

pub fn gaussian_blur_rgba(src: &[u8], width: u32, height: u32, radius: u32) -> Vec<u8> {
	let w = width as usize;
	let h = height as usize;
	if radius == 0 || w == 0 || h == 0 {
		return src.to_vec();
	}
	let r = ((radius as f32 * 0.58).round() as usize).max(1);
	let mut a = src.to_vec();
	let mut b = vec![0u8; src.len()];
	let mut tmp = vec![0u8; src.len()];
	box_blur_rgba_once(&a, &mut b, &mut tmp, w, h, r);
	box_blur_rgba_once(&b, &mut a, &mut tmp, w, h, r);
	a
}

#[inline]
fn sample_bilinear(src: &[u8], w: u32, h: u32, fx: f32, fy: f32) -> [u8; 4] {
	let x = fx.clamp(0.0, (w - 1) as f32);
	let y = fy.clamp(0.0, (h - 1) as f32);
	let x0 = x.floor() as u32;
	let y0 = y.floor() as u32;
	let x1 = (x0 + 1).min(w - 1);
	let y1 = (y0 + 1).min(h - 1);
	let tx = x - x0 as f32;
	let ty = y - y0 as f32;
	let i00 = ((y0 * w + x0) * 4) as usize;
	let i10 = ((y0 * w + x1) * 4) as usize;
	let i01 = ((y1 * w + x0) * 4) as usize;
	let i11 = ((y1 * w + x1) * 4) as usize;
	let mut out = [0u8; 4];
	for c in 0..4 {
		let top = src[i00 + c] as f32 * (1.0 - tx) + src[i10 + c] as f32 * tx;
		let bot = src[i01 + c] as f32 * (1.0 - tx) + src[i11 + c] as f32 * tx;
		out[c] = (top * (1.0 - ty) + bot * ty + 0.5).clamp(0.0, 255.0) as u8;
	}
	out
}

fn blend_with_selection(original: &[u8], filtered: &[u8], dst: &mut [u8], sel: &SelectionMask, width: u32, height: u32) {
	if !sel.active || sel.mask.len() != (width * height) as usize {
		dst.copy_from_slice(filtered);
		return;
	}
	let n = (width * height) as usize;
	for i in 0..n {
		let m = sel.mask[i];
		let idx = i * 4;
		if m == 255 {
			dst[idx..idx + 4].copy_from_slice(&filtered[idx..idx + 4]);
		} else if m == 0 {
			dst[idx..idx + 4].copy_from_slice(&original[idx..idx + 4]);
		} else {
			let t = m as f32 / 255.0;
			for c in 0..4 {
				let v = original[idx + c] as f32 * (1.0 - t) + filtered[idx + c] as f32 * t;
				dst[idx + c] = (v + 0.5).clamp(0.0, 255.0) as u8;
			}
		}
	}
}

/// Applies the requested filter from `src` into `dst`, respecting `sel` (and using fg/bg for Render Clouds).
pub fn apply_filter(
	kind: FilterKind,
	src: &[u8],
	dst: &mut [u8],
	width: u32,
	height: u32,
	param1: i32,
	param2: i32,
	sel: &SelectionMask,
	fg: Rgba8,
	bg: Rgba8,
) {
	let w = width as usize;
	let h = height as usize;
	if w == 0 || h == 0 || src.len() != w * h * 4 {
		return;
	}

	let filtered: Vec<u8> = match kind {
		FilterKind::GaussianBlur => gaussian_blur_rgba(src, width, height, param1.max(0) as u32),
		FilterKind::BoxBlur => {
			let mut out = vec![0u8; src.len()];
			let mut tmp = vec![0u8; src.len()];
			box_blur_rgba_once(src, &mut out, &mut tmp, w, h, param1.max(1) as usize);
			out
		}
		FilterKind::MotionBlur => {
			let dist = param1.clamp(1, 80) as usize;
			let angle = (param2 as f32).to_radians();
			let dx = angle.cos();
			let dy = angle.sin();
			let steps = dist.min(12).max(2);
			let mut out = vec![0u8; src.len()];
			for y in 0..height {
				for x in 0..width {
					let mut acc = [0.0f32; 4];
					for s in 0..steps {
						let t = (s as f32 / (steps - 1) as f32 - 0.5) * dist as f32;
						let sx = (x as f32 + dx * t).round().clamp(0.0, (width - 1) as f32) as u32;
						let sy = (y as f32 + dy * t).round().clamp(0.0, (height - 1) as f32) as u32;
						let si = ((sy * width + sx) * 4) as usize;
						for c in 0..4 {
							acc[c] += src[si + c] as f32;
						}
					}
					let di = ((y * width + x) * 4) as usize;
					let inv = 1.0 / steps as f32;
					for c in 0..4 {
						out[di + c] = (acc[c] * inv + 0.5).clamp(0.0, 255.0) as u8;
					}
				}
			}
			out
		}
		FilterKind::UnsharpMask => {
			let amount = param1.max(0) as f32 / 100.0;
			let radius = param2.clamp(1, 24) as u32;
			let blurred = gaussian_blur_rgba(src, width, height, radius);
			let mut out = vec![0u8; src.len()];
			for i in 0..w * h {
				let idx = i * 4;
				for c in 0..3 {
					let orig = src[idx + c] as f32;
					let blur = blurred[idx + c] as f32;
					out[idx + c] = (orig + (orig - blur) * amount).clamp(0.0, 255.0) as u8;
				}
				out[idx + 3] = src[idx + 3];
			}
			out
		}
		FilterKind::AddNoise => {
			let amt = (param1.clamp(0, 100) as f32 / 100.0) * 140.0;
			let mono = param2 != 0;
			let mut out = src.to_vec();
			let mut seed: u32 = 0x9E37_79B9;
			let mut next_f = || -> f32 {
				seed ^= seed << 13;
				seed ^= seed >> 17;
				seed ^= seed << 5;
				((seed & 0xFFFF) as f32 / 32768.0) - 1.0
			};
			for i in 0..w * h {
				let idx = i * 4;
				if out[idx + 3] == 0 { continue; }
				if mono {
					let n = next_f() * amt;
					for c in 0..3 {
						out[idx + c] = (out[idx + c] as f32 + n).clamp(0.0, 255.0) as u8;
					}
				} else {
					for c in 0..3 {
						let n = next_f() * amt;
						out[idx + c] = (out[idx + c] as f32 + n).clamp(0.0, 255.0) as u8;
					}
				}
			}
			out
		}
		FilterKind::Pixelate => {
			let cell = param1.clamp(2, 64) as u32;
			let mut out = vec![0u8; src.len()];
			let mut cy = 0;
			while cy < height {
				let y_end = (cy + cell).min(height);
				let mut cx = 0;
				while cx < width {
					let x_end = (cx + cell).min(width);
					let mut acc = [0u32; 4];
					let mut cnt = 0u32;
					for y in cy..y_end {
						for x in cx..x_end {
							let idx = ((y * width + x) * 4) as usize;
							for c in 0..4 { acc[c] += src[idx + c] as u32; }
							cnt += 1;
						}
					}
					let avg = [
						(acc[0] / cnt.max(1)) as u8,
						(acc[1] / cnt.max(1)) as u8,
						(acc[2] / cnt.max(1)) as u8,
						(acc[3] / cnt.max(1)) as u8,
					];
					for y in cy..y_end {
						for x in cx..x_end {
							let idx = ((y * width + x) * 4) as usize;
							out[idx..idx + 4].copy_from_slice(&avg);
						}
					}
					cx += cell;
				}
				cy += cell;
			}
			out
		}
		FilterKind::Twirl => {
			let max_angle = (param1 as f32).to_radians();
			let (cx, cy, rad) = if let Some((x0, y0, x1, y1)) = sel.bounds.filter(|_| sel.active) {
				(
					(x0 + x1) as f32 * 0.5,
					(y0 + y1) as f32 * 0.5,
					((x1 - x0).max(y1 - y0) as f32 * 0.5).max(8.0),
				)
			} else {
				(width as f32 * 0.5, height as f32 * 0.5, width.min(height) as f32 * 0.5)
			};
			let mut out = vec![0u8; src.len()];
			for y in 0..height {
				for x in 0..width {
					let dx = x as f32 - cx;
					let dy = y as f32 - cy;
					let d = (dx * dx + dy * dy).sqrt();
					let px = if d < rad {
						let f = 1.0 - d / rad;
						let a = max_angle * f * f;
						let (sa, ca) = a.sin_cos();
						let sx = cx + dx * ca - dy * sa;
						let sy = cy + dx * sa + dy * ca;
						sample_bilinear(src, width, height, sx, sy)
					} else {
						let si = ((y * width + x) * 4) as usize;
						[src[si], src[si + 1], src[si + 2], src[si + 3]]
					};
					let di = ((y * width + x) * 4) as usize;
					out[di..di + 4].copy_from_slice(&px);
				}
			}
			out
		}
		FilterKind::Wave => {
			let amp = param1.clamp(1, 60) as f32;
			let wl = param2.clamp(8, 240) as f32;
			let k = std::f32::consts::TAU / wl;
			let mut out = vec![0u8; src.len()];
			for y in 0..height {
				for x in 0..width {
					let sx = x as f32 + (y as f32 * k).sin() * amp;
					let sy = y as f32 + (x as f32 * k).cos() * amp * 0.5;
					let px = sample_bilinear(src, width, height, sx, sy);
					let di = ((y * width + x) * 4) as usize;
					out[di..di + 4].copy_from_slice(&px);
				}
			}
			out
		}
		FilterKind::Spherize => {
			let strength = param1.clamp(-100, 100) as f32 / 100.0;
			let cx = width as f32 * 0.5;
			let cy = height as f32 * 0.5;
			let rx = cx.max(1.0);
			let ry = cy.max(1.0);
			let mut out = vec![0u8; src.len()];
			for y in 0..height {
				for x in 0..width {
					let nx = (x as f32 - cx) / rx;
					let ny = (y as f32 - cy) / ry;
					let r = (nx * nx + ny * ny).sqrt();
					let px = if r < 1.0 && r > 1e-5 {
						let nr = if strength >= 0.0 {
							r.powf(1.0 + strength * 0.9)
						} else {
							r.powf(1.0 / (1.0 - strength * 0.9))
						};
						let scale = nr / r;
						sample_bilinear(src, width, height, cx + nx * scale * rx, cy + ny * scale * ry)
					} else {
						let si = ((y * width + x) * 4) as usize;
						[src[si], src[si + 1], src[si + 2], src[si + 3]]
					};
					let di = ((y * width + x) * 4) as usize;
					out[di..di + 4].copy_from_slice(&px);
				}
			}
			out
		}
		FilterKind::Vignette => {
			let strength = param1.clamp(0, 100) as f32 / 100.0;
			let feather = (param2.clamp(10, 100) as f32 / 100.0).max(0.1);
			let cx = width as f32 * 0.5;
			let cy = height as f32 * 0.5;
			let mut out = src.to_vec();
			for y in 0..height {
				let ny = (y as f32 - cy) / cy.max(1.0);
				for x in 0..width {
					let nx = (x as f32 - cx) / cx.max(1.0);
					let d = (nx * nx + ny * ny).sqrt();
					let t = ((d - (1.0 - feather)) / feather).clamp(0.0, 1.0);
					let darken = 1.0 - strength * t * t;
					let idx = ((y * width + x) * 4) as usize;
					for c in 0..3 {
						out[idx + c] = (out[idx + c] as f32 * darken + 0.5).clamp(0.0, 255.0) as u8;
					}
				}
			}
			out
		}
		FilterKind::Emboss => {
			let s = param1.clamp(1, 10) as f32;
			let mut out = src.to_vec();
			for y in 1..height.saturating_sub(1) {
				for x in 1..width.saturating_sub(1) {
					let i_tl = (((y - 1) * width + (x - 1)) * 4) as usize;
					let i_br = (((y + 1) * width + (x + 1)) * 4) as usize;
					let di = ((y * width + x) * 4) as usize;
					for c in 0..3 {
						let v = 128.0 + (src[i_br + c] as f32 - src[i_tl + c] as f32) * s * 0.65;
						out[di + c] = v.clamp(0.0, 255.0) as u8;
					}
				}
			}
			out
		}
		FilterKind::EdgeDetect => {
			let gain = param1.clamp(10, 300) as f32 / 100.0;
			let mut out = vec![0u8; src.len()];
			let luma_at = |xx: u32, yy: u32| -> f32 {
				let i = ((yy * width + xx) * 4) as usize;
				0.299 * src[i] as f32 + 0.587 * src[i + 1] as f32 + 0.114 * src[i + 2] as f32
			};
			for y in 1..height.saturating_sub(1) {
				for x in 1..width.saturating_sub(1) {
					let tl = luma_at(x - 1, y - 1);
					let tc = luma_at(x, y - 1);
					let tr = luma_at(x + 1, y - 1);
					let ml = luma_at(x - 1, y);
					let mr = luma_at(x + 1, y);
					let bl = luma_at(x - 1, y + 1);
					let bc = luma_at(x, y + 1);
					let br = luma_at(x + 1, y + 1);
					let gx = -tl + tr - 2.0 * ml + 2.0 * mr - bl + br;
					let gy = -tl - 2.0 * tc - tr + bl + 2.0 * bc + br;
					let mag = ((gx * gx + gy * gy).sqrt() * gain).clamp(0.0, 255.0) as u8;
					let di = ((y * width + x) * 4) as usize;
					let inv = 255 - mag;
					out[di] = inv;
					out[di + 1] = inv;
					out[di + 2] = inv;
					out[di + 3] = src[di + 3];
				}
			}
			out
		}
		FilterKind::Halftone => {
			let cell = param1.clamp(3, 24) as f32;
			let mut out = vec![0u8; src.len()];
			for y in 0..height {
				for x in 0..width {
					let cx = ((x as f32 / cell).floor() + 0.5) * cell;
					let cy = ((y as f32 / cell).floor() + 0.5) * cell;
					let sx = (cx as u32).min(width - 1);
					let sy = (cy as u32).min(height - 1);
					let si = ((sy * width + sx) * 4) as usize;
					let di = ((y * width + x) * 4) as usize;
					let dist = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt() / (cell * 0.72);
					let luma = (0.299 * src[si] as f32 + 0.587 * src[si + 1] as f32 + 0.114 * src[si + 2] as f32) / 255.0;
					let dot_r = 1.0 - luma;
					if dist <= dot_r {
						out[di] = (src[si] as f32 * 0.8) as u8;
						out[di + 1] = (src[si + 1] as f32 * 0.8) as u8;
						out[di + 2] = (src[si + 2] as f32 * 0.8) as u8;
					} else {
						out[di] = 246;
						out[di + 1] = 244;
						out[di + 2] = 238;
					}
					out[di + 3] = src[di + 3];
				}
			}
			out
		}
		FilterKind::ChromaticAberration => {
			let shift = param1.clamp(1, 30) as i32;
			let mut out = src.to_vec();
			for y in 0..height {
				for x in 0..width {
					let rx = (x as i32 + shift).clamp(0, width as i32 - 1) as u32;
					let bx = (x as i32 - shift).clamp(0, width as i32 - 1) as u32;
					let di = ((y * width + x) * 4) as usize;
					let ri = ((y * width + rx) * 4) as usize;
					let bi = ((y * width + bx) * 4) as usize;
					out[di] = src[ri];
					out[di + 1] = src[di + 1];
					out[di + 2] = src[bi + 2];
					out[di + 3] = src[di + 3];
				}
			}
			out
		}
		FilterKind::RenderClouds => {
			let scale = param1.clamp(2, 24) as f32;
			let seed = param2 as f32 * 13.7;
			let mut out = vec![0u8; src.len()];
			let hash = |xi: i32, yi: i32| -> f32 {
				let mut n = xi.wrapping_mul(374761393).wrapping_add(yi.wrapping_mul(668265263));
				n = (n ^ (n >> 13)).wrapping_mul(1274126177);
				((n ^ (n >> 16)) as u32 & 0xFFFF) as f32 / 65535.0
			};
			let noise = |x: f32, y: f32| -> f32 {
				let xi = x.floor() as i32;
				let yi = y.floor() as i32;
				let xf = x - xi as f32;
				let yf = y - yi as f32;
				let u = xf * xf * (3.0 - 2.0 * xf);
				let v = yf * yf * (3.0 - 2.0 * yf);
				let a = hash(xi, yi);
				let b = hash(xi + 1, yi);
				let c = hash(xi, yi + 1);
				let d = hash(xi + 1, yi + 1);
				(a + (b - a) * u) * (1.0 - v) + (c + (d - c) * u) * v
			};
			for y in 0..height {
				for x in 0..width {
					let mut fx = (x as f32 / width as f32) * scale + seed;
					let mut fy = (y as f32 / height as f32) * scale + seed * 0.7;
					let mut amp = 0.5;
					let mut sum = 0.0;
					for _ in 0..3 {
						sum += noise(fx, fy) * amp;
						fx *= 2.02;
						fy *= 2.02;
						amp *= 0.5;
					}
					let t = sum.clamp(0.0, 1.0);
					let di = ((y * width + x) * 4) as usize;
					out[di] = (bg.r as f32 + (fg.r as f32 - bg.r as f32) * t) as u8;
					out[di + 1] = (bg.g as f32 + (fg.g as f32 - bg.g as f32) * t) as u8;
					out[di + 2] = (bg.b as f32 + (fg.b as f32 - bg.b as f32) * t) as u8;
					out[di + 3] = 255;
				}
			}
			out
		}
		FilterKind::OilPaint => {
			let rad = param1.clamp(1, 3) as i32;
			let bins = param2.clamp(4, 32) as usize;
			let mut out = src.to_vec();
			let mut counts = [0u32; 32];
			let mut sum_r = [0u32; 32];
			let mut sum_g = [0u32; 32];
			let mut sum_b = [0u32; 32];
			for y in 0..height as i32 {
				for x in 0..width as i32 {
					counts[..bins].fill(0);
					sum_r[..bins].fill(0);
					sum_g[..bins].fill(0);
					sum_b[..bins].fill(0);
					let y0 = (y - rad).max(0);
					let y1 = (y + rad).min(height as i32 - 1);
					let x0 = (x - rad).max(0);
					let x1 = (x + rad).min(width as i32 - 1);
					for yy in y0..=y1 {
						let row = (yy as u32 * width) as usize;
						for xx in x0..=x1 {
							let i = (row + xx as usize) * 4;
							let r = src[i] as u32;
							let g = src[i + 1] as u32;
							let b = src[i + 2] as u32;
							let l = ((77 * r + 150 * g + 29 * b) >> 8) as usize;
							let bin = (l * bins / 256).min(bins - 1);
							counts[bin] += 1;
							sum_r[bin] += r;
							sum_g[bin] += g;
							sum_b[bin] += b;
						}
					}
					let mut best = 0;
					let mut best_c = 0;
					for b in 0..bins {
						if counts[b] > best_c {
							best_c = counts[b];
							best = b;
						}
					}
					let di = ((y as u32 * width + x as u32) * 4) as usize;
					if best_c > 0 {
						out[di] = (sum_r[best] / best_c) as u8;
						out[di + 1] = (sum_g[best] / best_c) as u8;
						out[di + 2] = (sum_b[best] / best_c) as u8;
					}
				}
			}
			out
		}
	};

	blend_with_selection(src, &filtered, dst, sel, width, height);
}

/// Auto Contrast / Auto Tone stretch directly on a raster layer.
pub fn auto_tone(pixels: &mut [u8], sel: &SelectionMask, width: u32, height: u32) {
	let mut min_c = [255u8; 3];
	let mut max_c = [0u8; 3];
	let n = (width * height) as usize;
	for i in 0..n {
		if sel.active && sel.mask.get(i).copied().unwrap_or(0) == 0 {
			continue;
		}
		let idx = i * 4;
		if pixels[idx + 3] == 0 { continue; }
		for c in 0..3 {
			let v = pixels[idx + c];
			if v < min_c[c] { min_c[c] = v; }
			if v > max_c[c] { max_c[c] = v; }
		}
	}
	for i in 0..n {
		let m = if sel.active { sel.mask.get(i).copied().unwrap_or(0) as f32 / 255.0 } else { 1.0 };
		if m <= 0.0 { continue; }
		let idx = i * 4;
		if pixels[idx + 3] == 0 { continue; }
		for c in 0..3 {
			let span = (max_c[c] as i32 - min_c[c] as i32).max(1) as f32;
			let stretched = ((pixels[idx + c] as f32 - min_c[c] as f32) / span * 255.0).clamp(0.0, 255.0);
			let mixed = pixels[idx + c] as f32 * (1.0 - m) + stretched * m;
			pixels[idx + c] = (mixed + 0.5) as u8;
		}
	}
}
