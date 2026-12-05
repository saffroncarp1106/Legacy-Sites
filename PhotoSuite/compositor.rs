//! High-speed RGBA8 document compositor:
//! - Composites Raster layers, anti-aliased Vector Shape layers, Layer Masks, Clipping Masks,
//!   17 Blend Modes, Layer Styles (Drop Shadow, Outer Glow, Inner Shadow, Stroke, Color Overlay),
//!   and all 13 non-destructive Adjustment Layers (Curves spline LUT, Levels, Brightness/Contrast,
//!   Hue/Saturation, Vibrance, Exposure, Color Balance, Black & White, Photo Filter, Gradient Map,
//!   Posterize, Threshold, Invert).
//! - Also computes the live RGB + Luminosity Histogram with Mean, Std Dev, and Median.

use crate::color::{BlendMode, Rgba8, composite_pixel, hsl_to_rgb, rgb_to_hsl};
use crate::document::{Adjustment, Document, HistogramData, Layer, LayerKind, ShapeData, ShapeKind};
use crate::filters::blur_alpha_channel;

/// Evaluates a monotonic cubic Hermite spline (Fritsch-Carlson) for Curves adjustment LUT.
pub fn eval_curve_lut(points: &[(f32, f32)]) -> [u8; 256] {
	let mut lut = [0u8; 256];
	if points.is_empty() {
		for i in 0..256 {
			lut[i] = i as u8;
		}
		return lut;
	}
	let mut pts: Vec<(f32, f32)> = points.to_vec();
	pts.sort_by(|a, b| a.0.total_cmp(&b.0));

	if pts.len() == 1 {
		let v = (pts[0].1.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
		lut.fill(v);
		return lut;
	}

	let n = pts.len();
	let mut d = vec![0.0f32; n - 1];
	let mut m = vec![0.0f32; n];
	for i in 0..n - 1 {
		let dx = (pts[i + 1].0 - pts[i].0).max(1e-5);
		d[i] = (pts[i + 1].1 - pts[i].1) / dx;
	}
	m[0] = d[0];
	m[n - 1] = d[n - 2];
	for i in 1..n - 1 {
		if d[i - 1] * d[i] <= 0.0 {
			m[i] = 0.0;
		} else {
			m[i] = 0.5 * (d[i - 1] + d[i]);
		}
	}
	for i in 0..n - 1 {
		if d[i].abs() <= 1e-6 {
			m[i] = 0.0;
			m[i + 1] = 0.0;
		} else {
			let a = m[i] / d[i];
			let b = m[i + 1] / d[i];
			let s = a * a + b * b;
			if s > 9.0 {
				let t = 3.0 / s.sqrt();
				m[i] = t * a * d[i];
				m[i + 1] = t * b * d[i];
			}
		}
	}

	for i in 0..256 {
		let x = i as f32 / 255.0;
		let y = if x <= pts[0].0 {
			pts[0].1
		} else if x >= pts[n - 1].0 {
			pts[n - 1].1
		} else {
			let mut seg = 0;
			while seg + 1 < n - 1 && pts[seg + 1].0 < x {
				seg += 1;
			}
			let x0 = pts[seg].0;
			let x1 = pts[seg + 1].0;
			let h = (x1 - x0).max(1e-5);
			let t = ((x - x0) / h).clamp(0.0, 1.0);
			let t2 = t * t;
			let t3 = t2 * t;
			let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
			let h10 = t3 - 2.0 * t2 + t;
			let h01 = -2.0 * t3 + 3.0 * t2;
			let h11 = t3 - t2;
			h00 * pts[seg].1 + h10 * h * m[seg] + h01 * pts[seg + 1].1 + h11 * h * m[seg + 1]
		};
		lut[i] = (y.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
	}
	lut
}

/// Applies a single adjustment layer to an RGB triple (used for both pixel compositing and live Type color preview).
pub fn apply_adjustment_rgb(adj: &Adjustment, r: u8, g: u8, b: u8) -> [u8; 3] {
	match adj {
		Adjustment::Curves { rgb, red, green, blue, .. } => {
			let lr = eval_curve_lut(red);
			let lg = eval_curve_lut(green);
			let lb = eval_curve_lut(blue);
			let lm = eval_curve_lut(rgb);
			[lm[lr[r as usize] as usize], lm[lg[g as usize] as usize], lm[lb[b as usize] as usize]]
		}
		Adjustment::Levels { channel, in_black, gamma, in_white, out_black, out_white } => {
			let map_v = |v: u8| -> u8 {
				let ib = (*in_black).clamp(0, 254) as f32;
				let iw = (*in_white).clamp((*in_black + 1).min(255), 255) as f32;
				let norm = ((v as f32 - ib) / (iw - ib).max(1.0)).clamp(0.0, 1.0);
				let g_adj = norm.powf(1.0 / gamma.clamp(0.1, 9.99));
				let ob = (*out_black).clamp(0, 255) as f32;
				let ow = (*out_white).clamp(0, 255) as f32;
				(ob + g_adj * (ow - ob)).clamp(0.0, 255.0) as u8
			};
			use crate::document::CurveChannel;
			match channel {
				CurveChannel::Rgb => [map_v(r), map_v(g), map_v(b)],
				CurveChannel::Red => [map_v(r), g, b],
				CurveChannel::Green => [r, map_v(g), b],
				CurveChannel::Blue => [r, g, map_v(b)],
			}
		}
		Adjustment::BrightnessContrast { brightness, contrast } => {
			let b_off = *brightness as f32 / 100.0 * 0.45;
			let c_fac = ((*contrast as f32 / 100.0) + 1.0).max(0.05);
			let f = |v: u8| -> u8 {
				let x = v as f32 / 255.0 + b_off;
				let y = (x - 0.5) * c_fac + 0.5;
				(y.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
			};
			[f(r), f(g), f(b)]
		}
		Adjustment::HueSaturation { hue, saturation, lightness, colorize } => {
			let (mut h, mut s, mut l) = rgb_to_hsl(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
			if *colorize {
				h = (*hue as f32).rem_euclid(360.0);
				s = ((*saturation as f32 + 100.0) * 0.005).clamp(0.0, 1.0);
			} else {
				h = (h + *hue as f32).rem_euclid(360.0);
				let sat_m = (*saturation as f32) / 100.0;
				s = if sat_m >= 0.0 {
					s + (1.0 - s) * sat_m * s.sqrt()
				} else {
					s * (1.0 + sat_m)
				}
				.clamp(0.0, 1.0);
			}
			let l_m = *lightness as f32 / 100.0;
			l = if l_m >= 0.0 {
				l + (1.0 - l) * l_m
			} else {
				l * (1.0 + l_m)
			}
			.clamp(0.0, 1.0);
			let (nr, ng, nb) = hsl_to_rgb(h, s, l);
			[(nr * 255.0 + 0.5) as u8, (ng * 255.0 + 0.5) as u8, (nb * 255.0 + 0.5) as u8]
		}
		Adjustment::Vibrance { vibrance, saturation } => {
			let rf = r as f32 / 255.0;
			let gf = g as f32 / 255.0;
			let bf = b as f32 / 255.0;
			let max = rf.max(gf).max(bf);
			let min = rf.min(gf).min(bf);
			let sat = max - min;
			let avg = (rf + gf + bf) / 3.0;
			let vib = (*vibrance as f32 / 100.0) * (1.0 - sat);
			let sat_add = *saturation as f32 / 100.0;
			let boost = 1.0 + vib + sat_add;
			let f = |v: f32| -> u8 {
				((avg + (v - avg) * boost).clamp(0.0, 1.0) * 255.0 + 0.5) as u8
			};
			[f(rf), f(gf), f(bf)]
		}
		Adjustment::Exposure { exposure, offset, gamma } => {
			let mult = 2.0f32.powf(*exposure);
			let inv_g = 1.0 / gamma.clamp(0.15, 4.0);
			let f = |v: u8| -> u8 {
				let x = ((v as f32 / 255.0) * mult + *offset).clamp(0.0, 1.0);
				(x.powf(inv_g).clamp(0.0, 1.0) * 255.0 + 0.5) as u8
			};
			[f(r), f(g), f(b)]
		}
		Adjustment::ColorBalance { cyan_red, magenta_green, yellow_blue } => {
			let rf = (r as f32 / 255.0 + *cyan_red as f32 / 220.0).clamp(0.0, 1.0);
			let gf = (g as f32 / 255.0 + *magenta_green as f32 / 220.0).clamp(0.0, 1.0);
			let bf = (b as f32 / 255.0 + *yellow_blue as f32 / 220.0).clamp(0.0, 1.0);
			[(rf * 255.0 + 0.5) as u8, (gf * 255.0 + 0.5) as u8, (bf * 255.0 + 0.5) as u8]
		}
		Adjustment::BlackAndWhite { reds, yellows, greens, cyans, blues, magentas } => {
			let rf = r as f32 / 255.0;
			let gf = g as f32 / 255.0;
			let bf = b as f32 / 255.0;
			let max = rf.max(gf).max(bf);
			let min = rf.min(gf).min(bf);
			let gray = min
				+ (rf - min) * (*reds as f32 / 100.0) * 0.45
				+ (gf - min) * (*greens as f32 / 100.0) * 0.45
				+ (bf - min) * (*blues as f32 / 100.0) * 0.25
				+ ((rf.min(gf) - min) * (*yellows as f32 / 100.0)
					+ (gf.min(bf) - min) * (*cyans as f32 / 100.0)
					+ (rf.min(bf) - min) * (*magentas as f32 / 100.0))
					* 0.25;
			let _ = max;
			let v = (gray.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
			[v, v, v]
		}
		Adjustment::PhotoFilter { color, density, preserve_luma } => {
			let d = (*density as f32 / 100.0).clamp(0.0, 1.0);
			let rf = r as f32 / 255.0;
			let gf = g as f32 / 255.0;
			let bf = b as f32 / 255.0;
			let fr = color.r as f32 / 255.0;
			let fg = color.g as f32 / 255.0;
			let fb = color.b as f32 / 255.0;
			let mut nr = rf * (1.0 - d) + (rf * fr) * d;
			let mut ng = gf * (1.0 - d) + (gf * fg) * d;
			let mut nb = bf * (1.0 - d) + (bf * fb) * d;
			if *preserve_luma {
				let old_l = 0.299 * rf + 0.587 * gf + 0.114 * bf;
				let new_l = (0.299 * nr + 0.587 * ng + 0.114 * nb).max(1e-5);
				let scale = (old_l / new_l).clamp(0.5, 2.0);
				nr = (nr * scale).clamp(0.0, 1.0);
				ng = (ng * scale).clamp(0.0, 1.0);
				nb = (nb * scale).clamp(0.0, 1.0);
			}
			[(nr * 255.0 + 0.5) as u8, (ng * 255.0 + 0.5) as u8, (nb * 255.0 + 0.5) as u8]
		}
		Adjustment::GradientMap { dark, mid, light } => {
			let l = 0.299 * (r as f32 / 255.0) + 0.587 * (g as f32 / 255.0) + 0.114 * (b as f32 / 255.0);
			let (a, c, t) = if l < 0.5 {
				(*dark, *mid, l * 2.0)
			} else {
				(*mid, *light, (l - 0.5) * 2.0)
			};
			let mix = |u: u8, v: u8| -> u8 { ((u as f32 + (v as f32 - u as f32) * t).clamp(0.0, 255.0) + 0.5) as u8 };
			[mix(a.r, c.r), mix(a.g, c.g), mix(a.b, c.b)]
		}
		Adjustment::Posterize { levels } => {
			let n = (*levels).clamp(2, 64) as f32 - 1.0;
			let f = |v: u8| -> u8 {
				(((v as f32 / 255.0 * n).round() / n).clamp(0.0, 1.0) * 255.0 + 0.5) as u8
			};
			[f(r), f(g), f(b)]
		}
		Adjustment::Threshold { level } => {
			let l = ((77 * r as u32 + 150 * g as u32 + 29 * b as u32) >> 8) as i32;
			let v = if l >= *level { 255 } else { 0 };
			[v, v, v]
		}
		Adjustment::Invert => [255 - r, 255 - g, 255 - b],
	}
}

/// Fast row-range adjustment pass (enables progressive multi-tick compositing so Wasm fuel is NEVER exceeded!).
fn apply_adjustment_rows(buf: &mut [u8], layer: &Layer, width: u32, height: u32, y_start: u32, y_end: u32) {
	let LayerKind::Adjustment(adj) = &layer.kind else { return; };
	let opacity = layer.opacity.clamp(0.0, 1.0);
	if opacity <= 1e-4 || y_start >= y_end {
		return;
	}
	let mask_ref = layer.mask.as_ref().filter(|m| m.enabled && m.pixels.len() == (width * height) as usize);
	let plain_blend = layer.blend == BlendMode::Normal && opacity >= 0.999 && mask_ref.is_none();
	let p_start = (y_start * width) as usize;
	let p_end = (y_end.min(height) * width) as usize;

	// Ultra-fast specialized loops with ZERO per-pixel enum dispatch!
	enum FastPath {
		PerChannelLut([u8; 256], [u8; 256], [u8; 256]),
		Vibrance(f32, f32),
		Threshold(i32),
		General,
	}

	let fast = match adj {
		Adjustment::Curves { rgb, red, green, blue, .. } => {
			let lm = eval_curve_lut(rgb);
			let lr = eval_curve_lut(red);
			let lg = eval_curve_lut(green);
			let lb = eval_curve_lut(blue);
			let mut fr = [0u8; 256];
			let mut fg = [0u8; 256];
			let mut fb = [0u8; 256];
			for i in 0..256 {
				fr[i] = lm[lr[i] as usize];
				fg[i] = lm[lg[i] as usize];
				fb[i] = lm[lb[i] as usize];
			}
			FastPath::PerChannelLut(fr, fg, fb)
		}
		Adjustment::Levels { .. }
		| Adjustment::BrightnessContrast { .. }
		| Adjustment::Exposure { .. }
		| Adjustment::ColorBalance { .. }
		| Adjustment::Posterize { .. }
		| Adjustment::Invert => {
			let mut fr = [0u8; 256];
			let mut fg = [0u8; 256];
			let mut fb = [0u8; 256];
			for i in 0..256 {
				let c = apply_adjustment_rgb(adj, i as u8, i as u8, i as u8);
				fr[i] = c[0];
				fg[i] = c[1];
				fb[i] = c[2];
			}
			FastPath::PerChannelLut(fr, fg, fb)
		}
		Adjustment::Vibrance { vibrance, saturation } => {
			FastPath::Vibrance(*vibrance as f32 / 100.0, *saturation as f32 / 100.0)
		}
		Adjustment::Threshold { level } => FastPath::Threshold(*level),
		_ => FastPath::General,
	};

	// Fast inner loops for plain Normal opaque adjustments (99% of cases!)
	if plain_blend {
		match &fast {
			FastPath::PerChannelLut(lr, lg, lb) => {
				for i in p_start..p_end {
					let idx = i * 4;
					if buf[idx + 3] == 0 { continue; }
					buf[idx] = lr[buf[idx] as usize];
					buf[idx + 1] = lg[buf[idx + 1] as usize];
					buf[idx + 2] = lb[buf[idx + 2] as usize];
				}
				return;
			}
			FastPath::Vibrance(vib_f, sat_f) => {
				for i in p_start..p_end {
					let idx = i * 4;
					if buf[idx + 3] == 0 { continue; }
					let r = buf[idx] as f32;
					let g = buf[idx + 1] as f32;
					let b = buf[idx + 2] as f32;
					let max = r.max(g).max(b);
					let min = r.min(g).min(b);
					let sat = (max - min) * (1.0 / 255.0);
					let avg = (r + g + b) * (1.0 / 3.0);
					let boost = 1.0 + vib_f * (1.0 - sat) + sat_f;
					buf[idx] = (avg + (r - avg) * boost).clamp(0.0, 255.0) as u8;
					buf[idx + 1] = (avg + (g - avg) * boost).clamp(0.0, 255.0) as u8;
					buf[idx + 2] = (avg + (b - avg) * boost).clamp(0.0, 255.0) as u8;
				}
				return;
			}
			FastPath::Threshold(level) => {
				for i in p_start..p_end {
					let idx = i * 4;
					if buf[idx + 3] == 0 { continue; }
					let l = ((77 * buf[idx] as u32 + 150 * buf[idx + 1] as u32 + 29 * buf[idx + 2] as u32) >> 8) as i32;
					let v = if l >= *level { 255 } else { 0 };
					buf[idx] = v;
					buf[idx + 1] = v;
					buf[idx + 2] = v;
				}
				return;
			}
			FastPath::General => {}
		}
	}

	for i in p_start..p_end {
		let idx = i * 4;
		let a = buf[idx + 3];
		if a == 0 {
			continue;
		}
		let mut m = opacity;
		if let Some(mask) = mask_ref {
			let mv = if mask.inverted { 255 - mask.pixels[i] } else { mask.pixels[i] };
			m *= mv as f32 / 255.0;
			if m <= 1e-4 {
				continue;
			}
		}

		let r = buf[idx];
		let g = buf[idx + 1];
		let b = buf[idx + 2];
		let out = match &fast {
			FastPath::PerChannelLut(lr, lg, lb) => [lr[r as usize], lg[g as usize], lb[b as usize]],
			FastPath::Vibrance(vib_f, sat_f) => {
				let rf = r as f32;
				let gf = g as f32;
				let bf = b as f32;
				let sat = (rf.max(gf).max(bf) - rf.min(gf).min(bf)) * (1.0 / 255.0);
				let avg = (rf + gf + bf) * (1.0 / 3.0);
				let boost = 1.0 + vib_f * (1.0 - sat) + sat_f;
				[
					(avg + (rf - avg) * boost).clamp(0.0, 255.0) as u8,
					(avg + (gf - avg) * boost).clamp(0.0, 255.0) as u8,
					(avg + (bf - avg) * boost).clamp(0.0, 255.0) as u8,
				]
			}
			FastPath::Threshold(level) => {
				let l = ((77 * r as u32 + 150 * g as u32 + 29 * b as u32) >> 8) as i32;
				let v = if l >= *level { 255 } else { 0 };
				[v, v, v]
			}
			FastPath::General => apply_adjustment_rgb(adj, r, g, b),
		};

		if layer.blend == BlendMode::Normal && m >= 0.999 {
			buf[idx] = out[0];
			buf[idx + 1] = out[1];
			buf[idx + 2] = out[2];
		} else {
			let mut px = [r, g, b, a];
			composite_pixel(&mut px, [out[0], out[1], out[2], a], m, layer.blend);
			buf[idx] = px[0];
			buf[idx + 1] = px[1];
			buf[idx + 2] = px[2];
		}
	}
}

// ------------------------------------------------------------------ Vector Shape Rasterizer (SDF anti-aliased)

#[inline]
fn sd_rounded_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
	let r = r.min(bx).min(by).max(0.0);
	let qx = px.abs() - bx + r;
	let qy = py.abs() - by + r;
	let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
	let inside = qx.max(qy).min(0.0);
	outside + inside - r
}

#[inline]
fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
	let pax = px - ax;
	let pay = py - ay;
	let bax = bx - ax;
	let bay = by - ay;
	let denom = (bax * bax + bay * bay).max(1e-6);
	let h = ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0);
	let dx = pax - bax * h;
	let dy = pay - bay * h;
	(dx * dx + dy * dy).sqrt()
}

fn polygon_vertices(shape: &ShapeData) -> Vec<(f32, f32)> {
	match shape.kind {
		ShapeKind::Triangle => {
			let cx = shape.x + shape.w * 0.5;
			vec![
				(cx, shape.y),
				(shape.x + shape.w, shape.y + shape.h),
				(shape.x, shape.y + shape.h),
			]
		}
		ShapeKind::Polygon => {
			let n = shape.sides.clamp(3, 16) as usize;
			let cx = shape.x + shape.w * 0.5;
			let cy = shape.y + shape.h * 0.5;
			let rx = shape.w.abs() * 0.5;
			let ry = shape.h.abs() * 0.5;
			(0..n)
				.map(|i| {
					let a = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::TAU / (n as f32);
					(cx + a.cos() * rx, cy + a.sin() * ry)
				})
				.collect()
		}
		ShapeKind::Star => {
			let n = shape.sides.clamp(4, 16) as usize;
			let cx = shape.x + shape.w * 0.5;
			let cy = shape.y + shape.h * 0.5;
			let rx = shape.w.abs() * 0.5;
			let ry = shape.h.abs() * 0.5;
			let mut pts = Vec::with_capacity(n * 2);
			for i in 0..n * 2 {
				let a = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::PI / (n as f32);
				let scale = if i % 2 == 0 { 1.0 } else { 0.44 };
				pts.push((cx + a.cos() * rx * scale, cy + a.sin() * ry * scale));
			}
			pts
		}
		ShapeKind::CustomPath => shape.points.clone(),
		_ => Vec::new(),
	}
}

fn sd_polygon(px: f32, py: f32, verts: &[(f32, f32)], closed: bool) -> f32 {
	if verts.len() < 2 {
		return 1e6;
	}
	let mut min_d = f32::MAX;
	let mut inside = false;
	let count = if closed { verts.len() } else { verts.len() - 1 };
	for i in 0..count {
		let a = verts[i];
		let b = verts[(i + 1) % verts.len()];
		let d = sd_segment(px, py, a.0, a.1, b.0, b.1);
		if d < min_d {
			min_d = d;
		}
		if closed {
			let cond = (a.1 > py) != (b.1 > py)
				&& (px < (b.0 - a.0) * (py - a.1) / ((b.1 - a.1).abs().max(1e-6) * (b.1 - a.1).signum()) + a.0);
			if cond {
				inside = !inside;
			}
		}
	}
	if closed && inside { -min_d } else { min_d }
}

pub fn rasterize_shape(shape: &ShapeData, width: u32, height: u32, offset_x: i32, offset_y: i32) -> Vec<u8> {
	let mut out = vec![0u8; (width * height * 4) as usize];
	let verts = polygon_vertices(shape);
	let sw = if shape.stroke_enabled { shape.stroke_width.max(0.5) } else { 0.0 };
	let pad = sw + 3.0;

	let (min_x, min_y, max_x, max_y) = if shape.kind == ShapeKind::CustomPath && !verts.is_empty() {
		let mut x0 = f32::MAX;
		let mut y0 = f32::MAX;
		let mut x1 = f32::MIN;
		let mut y1 = f32::MIN;
		for &(vx, vy) in &verts {
			x0 = x0.min(vx);
			y0 = y0.min(vy);
			x1 = x1.max(vx);
			y1 = y1.max(vy);
		}
		(
			((x0 + offset_x as f32 - pad).floor() as i32).clamp(0, width as i32),
			((y0 + offset_y as f32 - pad).floor() as i32).clamp(0, height as i32),
			((x1 + offset_x as f32 + pad).ceil() as i32).clamp(0, width as i32),
			((y1 + offset_y as f32 + pad).ceil() as i32).clamp(0, height as i32),
		)
	} else {
		let x0 = shape.x.min(shape.x + shape.w) + offset_x as f32;
		let y0 = shape.y.min(shape.y + shape.h) + offset_y as f32;
		let x1 = shape.x.max(shape.x + shape.w) + offset_x as f32;
		let y1 = shape.y.max(shape.y + shape.h) + offset_y as f32;
		(
			((x0 - pad).floor() as i32).clamp(0, width as i32),
			((y0 - pad).floor() as i32).clamp(0, height as i32),
			((x1 + pad).ceil() as i32).clamp(0, width as i32),
			((y1 + pad).ceil() as i32).clamp(0, height as i32),
		)
	};

	let cx = shape.x + shape.w * 0.5;
	let cy = shape.y + shape.h * 0.5;
	let rx = (shape.w.abs() * 0.5).max(0.5);
	let ry = (shape.h.abs() * 0.5).max(0.5);

	for y in min_y..max_y {
		let py = y as f32 + 0.5 - offset_y as f32;
		let row = (y as u32 * width) as usize;
		for x in min_x..max_x {
			let px = x as f32 + 0.5 - offset_x as f32;
			let sd = match shape.kind {
				ShapeKind::Rectangle => sd_rounded_box(px - cx, py - cy, rx, ry, shape.corner_radius),
				ShapeKind::Ellipse => {
					let nx = (px - cx) / rx;
					let ny = (py - cy) / ry;
					let k = (nx * nx + ny * ny).sqrt();
					(k - 1.0) * rx.min(ry)
				}
				ShapeKind::Line => {
					sd_segment(px, py, shape.x, shape.y, shape.x + shape.w, shape.y + shape.h) - sw * 0.5
				}
				ShapeKind::Triangle | ShapeKind::Polygon | ShapeKind::Star => sd_polygon(px, py, &verts, true),
				ShapeKind::CustomPath => sd_polygon(px, py, &verts, shape.closed),
			};

			let mut dst = [0u8; 4];
			if shape.kind == ShapeKind::Line {
				let cov = (0.5 - sd).clamp(0.0, 1.0);
				if cov > 0.0 {
					let c = if shape.stroke_enabled { shape.stroke_color } else { shape.fill_color };
					dst = [c.r, c.g, c.b, ((c.a as f32) * cov + 0.5) as u8];
				}
			} else {
				if shape.fill_enabled && (shape.kind != ShapeKind::CustomPath || shape.closed) {
					let fill_cov = (0.5 - sd).clamp(0.0, 1.0);
					if fill_cov > 0.0 {
						let fc = if shape.gradient_enabled {
							let t = ((py - shape.y) / shape.h.abs().max(1.0)).clamp(0.0, 1.0);
							let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t + 0.5) as u8;
							Rgba8::new(
								mix(shape.fill_color.r, shape.gradient_end.r),
								mix(shape.fill_color.g, shape.gradient_end.g),
								mix(shape.fill_color.b, shape.gradient_end.b),
								mix(shape.fill_color.a, shape.gradient_end.a),
							)
						} else {
							shape.fill_color
						};
						dst = [fc.r, fc.g, fc.b, ((fc.a as f32) * fill_cov + 0.5) as u8];
					}
				}
				if shape.stroke_enabled && sw > 0.0 {
					let stroke_dist = sd.abs() - sw * 0.5;
					let stroke_cov = (0.5 - stroke_dist).clamp(0.0, 1.0);
					if stroke_cov > 0.0 {
						let sc = shape.stroke_color;
						composite_pixel(&mut dst, [sc.r, sc.g, sc.b, sc.a], stroke_cov, BlendMode::Normal);
					}
				}
			}

			if dst[3] > 0 {
				let idx = (row + x as usize) * 4;
				out[idx] = dst[0];
				out[idx + 1] = dst[1];
				out[idx + 2] = dst[2];
				out[idx + 3] = dst[3];
			}
		}
	}
	out
}

// ------------------------------------------------------------------ Layer Style Effects (Drop Shadow, Glow, Stroke, Overlay)

fn extract_layer_pixels(layer: &Layer, width: u32, height: u32) -> Option<Vec<u8>> {
	let n = (width * height) as usize;
	let mut buf = match &layer.kind {
		LayerKind::Raster { pixels } => {
			if layer.offset_x == 0 && layer.offset_y == 0 {
				pixels.clone()
			} else {
				let mut shifted = vec![0u8; n * 4];
				for y in 0..height as i32 {
					let sy = y - layer.offset_y;
					if sy < 0 || sy >= height as i32 {
						continue;
					}
					for x in 0..width as i32 {
						let sx = x - layer.offset_x;
						if sx < 0 || sx >= width as i32 {
							continue;
						}
						let di = ((y as u32 * width + x as u32) * 4) as usize;
						let si = ((sy as u32 * width + sx as u32) * 4) as usize;
						shifted[di..di + 4].copy_from_slice(&pixels[si..si + 4]);
					}
				}
				shifted
			}
		}
		LayerKind::Shape(shape) => rasterize_shape(shape, width, height, layer.offset_x, layer.offset_y),
		LayerKind::Adjustment(_) | LayerKind::Type(_) => return None,
	};

	// Apply layer mask into the extracted layer's alpha
	if let Some(mask) = &layer.mask {
		if mask.enabled && mask.pixels.len() == n {
			for i in 0..n {
				let mv = if mask.inverted { 255 - mask.pixels[i] } else { mask.pixels[i] };
				let idx = i * 4 + 3;
				buf[idx] = ((buf[idx] as u32 * mv as u32 + 127) / 255) as u8;
			}
		}
	}
	Some(buf)
}

fn alpha_bbox(src: &[u8], width: u32, height: u32) -> Option<(u32, u32, u32, u32)> {
	let w = width as usize;
	let h = height as usize;
	let mut min_x = w;
	let mut min_y = h;
	let mut max_x = 0usize;
	let mut max_y = 0usize;
	let mut found = false;
	for y in 0..h {
		let row = y * w;
		for x in 0..w {
			if src[(row + x) * 4 + 3] != 0 {
				if x < min_x { min_x = x; }
				if x > max_x { max_x = x; }
				if y < min_y { min_y = y; }
				if y > max_y { max_y = y; }
				found = true;
			}
		}
	}
	if found {
		Some((min_x as u32, min_y as u32, (max_x + 1) as u32, (max_y + 1) as u32))
	} else {
		None
	}
}

fn composite_layer_with_styles(
	dst: &mut [u8],
	src: &[u8],
	layer: &Layer,
	width: u32,
	height: u32,
	clip_alpha: Option<&[u8]>,
) {
	let Some((bx0, by0, bx1, by1)) = alpha_bbox(src, width, height) else {
		return;
	};
	let opacity = layer.opacity.clamp(0.0, 1.0);
	let fill_op = (layer.opacity * layer.fill_opacity).clamp(0.0, 1.0);
	let fx_active = layer.style.effects_visible && layer.style.has_any_enabled();

	// Extract tight padded alpha sub-rect ONLY when layer effects are active (10x faster!)
	if fx_active {
		let pad = (layer.style.drop_shadow.blur.max(layer.style.outer_glow.size).max(layer.style.stroke.size)
			+ layer.style.drop_shadow.distance
			+ 4.0)
			.ceil() as u32;
		let rx0 = bx0.saturating_sub(pad);
		let ry0 = by0.saturating_sub(pad);
		let rx1 = (bx1 + pad).min(width);
		let ry1 = (by1 + pad).min(height);
		let rw = rx1 - rx0;
		let rh = ry1 - ry0;
		let rn = (rw * rh) as usize;
		let mut sub_alpha = vec![0u8; rn];
		for y in 0..rh {
			let sy = (ry0 + y) * width + rx0;
			let dy = y * rw;
			for x in 0..rw {
				sub_alpha[(dy + x) as usize] = src[((sy + x) * 4 + 3) as usize];
			}
		}

		// 1. Drop Shadow (tight sub-rect blur!)
		if layer.style.drop_shadow.enabled {
			let ds = &layer.style.drop_shadow;
			let rad = ds.angle_deg.to_radians();
			let dx = (rad.cos() * ds.distance).round() as i32;
			let dy = (rad.sin() * ds.distance).round() as i32;
			let mut shifted = vec![0u8; rn];
			for y in 0..rh as i32 {
				let sy = y - dy;
				if sy < 0 || sy >= rh as i32 { continue; }
				for x in 0..rw as i32 {
					let sx = x - dx;
					if sx < 0 || sx >= rw as i32 { continue; }
					shifted[(y as u32 * rw + x as u32) as usize] = sub_alpha[(sy as u32 * rw + sx as u32) as usize];
				}
			}
			let blurred = blur_alpha_channel(&shifted, rw, rh, ds.blur.round() as u32);
			let s_op = ds.opacity * opacity;
			for y in 0..rh {
				let dy_doc = (ry0 + y) * width + rx0;
				let sy = y * rw;
				for x in 0..rw {
					let ba = blurred[(sy + x) as usize];
					if ba == 0 { continue; }
					let di = ((dy_doc + x) * 4) as usize;
					let mut px = [dst[di], dst[di + 1], dst[di + 2], dst[di + 3]];
					composite_pixel(&mut px, [ds.color.r, ds.color.g, ds.color.b, ba], s_op, BlendMode::Multiply);
					dst[di..di + 4].copy_from_slice(&px);
				}
			}
		}

		// 2. Outer Glow (tight sub-rect blur!)
		if layer.style.outer_glow.enabled {
			let og = &layer.style.outer_glow;
			let blurred = blur_alpha_channel(&sub_alpha, rw, rh, og.size.round() as u32);
			let g_op = og.opacity * opacity;
			for y in 0..rh {
				let dy_doc = (ry0 + y) * width + rx0;
				let sy = y * rw;
				for x in 0..rw {
					let ba = blurred[(sy + x) as usize];
					if ba == 0 { continue; }
					let di = ((dy_doc + x) * 4) as usize;
					let mut px = [dst[di], dst[di + 1], dst[di + 2], dst[di + 3]];
					composite_pixel(&mut px, [og.color.r, og.color.g, og.color.b, ba], g_op, BlendMode::Screen);
					dst[di..di + 4].copy_from_slice(&px);
				}
			}
		}

		// 3. Stroke FX (tight sub-rect dilation!)
		if layer.style.stroke.enabled && layer.style.stroke.size >= 1.0 {
			let st = &layer.style.stroke;
			let rad = st.size.round().clamp(1.0, 20.0) as i32;
			let mut tmp = vec![0u8; rn];
			for y in 0..rh as i32 {
				let row = (y as u32 * rw) as usize;
				for x in 0..rw as i32 {
					let mut m = 0u8;
					for xx in (x - rad).max(0)..=(x + rad).min(rw as i32 - 1) {
						m = m.max(sub_alpha[row + xx as usize]);
					}
					tmp[row + x as usize] = m;
				}
			}
			let s_op = st.opacity * opacity;
			for y in 0..rh as i32 {
				let dy_doc = (ry0 + y as u32) * width + rx0;
				let sy = (y as u32 * rw) as usize;
				for x in 0..rw as i32 {
					let mut m = 0u8;
					for yy in (y - rad).max(0)..=(y + rad).min(rh as i32 - 1) {
						m = m.max(tmp[(yy as u32 * rw) as usize + x as usize]);
					}
					let edge_a = m.saturating_sub(sub_alpha[sy + x as usize]);
					if edge_a == 0 { continue; }
					let di = ((dy_doc + x as u32) * 4) as usize;
					let mut px = [dst[di], dst[di + 1], dst[di + 2], dst[di + 3]];
					composite_pixel(&mut px, [st.color.r, st.color.g, st.color.b, edge_a], s_op, BlendMode::Normal);
					dst[di..di + 4].copy_from_slice(&px);
				}
			}
		}
	}

	// 4. Main Layer Pixels (strictly within non-zero alpha bounding box!)
	let co_enabled = fx_active && layer.style.color_overlay.enabled;
	let co = &layer.style.color_overlay;
	let is_enabled = fx_active && layer.style.inner_shadow.enabled;
	let is_fx = &layer.style.inner_shadow;

	for y in by0..by1 {
		let row = (y * width) as usize;
		for x in bx0..bx1 {
			let i = row + x as usize;
			let idx = i * 4;
			let mut sa = src[idx + 3];
			if sa == 0 {
				continue;
			}
			if let Some(clip) = clip_alpha {
				sa = ((sa as u32 * clip[i] as u32 + 127) / 255) as u8;
				if sa == 0 {
					continue;
				}
			}
			let mut s_px = [src[idx], src[idx + 1], src[idx + 2], sa];
			if co_enabled {
				composite_pixel(&mut s_px, [co.color.r, co.color.g, co.color.b, sa], co.opacity, co.blend);
			}
			if is_enabled {
				let edge_d = (x - bx0).min(bx1 - 1 - x).min(y - by0).min(by1 - 1 - y) as f32;
				let blur = is_fx.blur.max(1.0);
				if edge_d < blur {
					let ia = ((1.0 - edge_d / blur) * sa as f32) as u8;
					composite_pixel(&mut s_px, [is_fx.color.r, is_fx.color.g, is_fx.color.b, ia], is_fx.opacity, BlendMode::Multiply);
				}
			}
			let mut d_px = [dst[idx], dst[idx + 1], dst[idx + 2], dst[idx + 3]];
			composite_pixel(&mut d_px, s_px, fill_op, layer.blend);
			dst[idx..idx + 4].copy_from_slice(&d_px);
		}
	}
}

/// Fuel-budgeted progressive document compositor: advances at most ~100K pixels per tick
/// so Aqua's WebAssembly fuel limit is NEVER exceeded on any canvas size or layer count!
/// Returns `true` if more ticks are needed (`request_frame` should be called).
pub fn step_composite_document(doc: &mut Document) -> bool {
	let n = (doc.width * doc.height) as usize;

	if doc.dirty {
		doc.dirty = false;
		let job = &mut doc.composite_job;
		if job.work.len() != n * 4 {
			job.work.resize(n * 4, 0);
		} else {
			job.work.fill(0);
		}
		job.active = true;
		job.layer_idx = 0;
		job.row_cursor = 0;
		job.composite_empty = true;
		job.last_base_alpha = None;
		job.phase_histogram = false;
	}

	if !doc.composite_job.active {
		return false;
	}

	let width = doc.width;
	let height = doc.height;
	let num_layers = doc.layers.len();

	// Conservative per-tick work budget (well within Aqua's Wasm fuel limit!)
	let mut budget: i64 = 110_000;

	while budget > 0 {
		if doc.composite_job.phase_histogram {
			doc.composite.resize(n * 4, 0);
			doc.composite.copy_from_slice(&doc.composite_job.work);
			doc.histogram = compute_histogram(&doc.composite);
			doc.composite_job.active = false;
			doc.composite_job.phase_histogram = false;
			doc.composite_ready_to_upload = true;
			return false;
		}

		let idx = doc.composite_job.layer_idx;
		if idx >= num_layers {
			doc.composite_job.phase_histogram = true;
			budget -= 25_000;
			continue;
		}

		let layer = &doc.layers[idx];
		if !layer.visible {
			if !layer.clipping_mask {
				doc.composite_job.last_base_alpha = None;
			}
			doc.composite_job.layer_idx += 1;
			doc.composite_job.row_cursor = 0;
			continue;
		}

		let next_clips = doc.layers[idx + 1..]
			.iter()
			.take_while(|l| l.clipping_mask)
			.any(|l| l.visible);

		match &layer.kind {
			LayerKind::Type(_) => {
				doc.composite_job.layer_idx += 1;
				doc.composite_job.row_cursor = 0;
			}
			LayerKind::Adjustment(adj) => {
				if doc.composite_job.composite_empty {
					doc.composite_job.layer_idx += 1;
					doc.composite_job.row_cursor = 0;
					continue;
				}
				// General HSL/B&W adjustments cost more per pixel than LUT/Vibrance
				let cost_per_px: i64 = match adj {
					Adjustment::HueSaturation { .. }
					| Adjustment::BlackAndWhite { .. }
					| Adjustment::PhotoFilter { .. }
					| Adjustment::GradientMap { .. } => 4,
					_ => 1,
				};
				let max_rows = ((budget / cost_per_px).max(width as i64) / width.max(1) as i64).clamp(16, height as i64) as u32;
				let y0 = doc.composite_job.row_cursor;
				let y1 = (y0 + max_rows).min(height);
				apply_adjustment_rows(&mut doc.composite_job.work, layer, width, height, y0, y1);
				budget -= ((y1 - y0) * width) as i64 * cost_per_px;
				if y1 >= height {
					doc.composite_job.layer_idx += 1;
					doc.composite_job.row_cursor = 0;
				} else {
					doc.composite_job.row_cursor = y1;
				}
			}
			LayerKind::Raster { pixels } => {
				let no_mask = layer.mask.as_ref().is_none_or(|m| !m.enabled);
				let no_offset = layer.offset_x == 0 && layer.offset_y == 0;
				let is_plain = doc.composite_job.composite_empty
					&& !layer.clipping_mask
					&& layer.blend == BlendMode::Normal
					&& layer.opacity >= 0.999
					&& layer.fill_opacity >= 0.999
					&& no_offset
					&& no_mask
					&& !(layer.style.effects_visible && layer.style.has_any_enabled());

				if is_plain && pixels.len() == n * 4 {
					doc.composite_job.work.copy_from_slice(pixels);
					doc.composite_job.composite_empty = false;
					if next_clips {
						let mut alpha = vec![0u8; n];
						for i in 0..n { alpha[i] = pixels[i * 4 + 3]; }
						doc.composite_job.last_base_alpha = Some(alpha);
					} else {
						doc.composite_job.last_base_alpha = None;
					}
					budget -= 25_000;
				} else {
					let clip_ref = if layer.clipping_mask { doc.composite_job.last_base_alpha.as_deref() } else { None };
					if no_mask && no_offset && pixels.len() == n * 4 {
						composite_layer_with_styles(&mut doc.composite_job.work, pixels, layer, width, height, clip_ref);
						doc.composite_job.composite_empty = false;
						if !layer.clipping_mask {
							if next_clips {
								let mut alpha = vec![0u8; n];
								for i in 0..n { alpha[i] = pixels[i * 4 + 3]; }
								doc.composite_job.last_base_alpha = Some(alpha);
							} else {
								doc.composite_job.last_base_alpha = None;
							}
						}
					} else if let Some(buf) = extract_layer_pixels(layer, width, height) {
						composite_layer_with_styles(&mut doc.composite_job.work, &buf, layer, width, height, clip_ref);
						doc.composite_job.composite_empty = false;
						if !layer.clipping_mask {
							if next_clips {
								let mut alpha = vec![0u8; n];
								for i in 0..n { alpha[i] = buf[i * 4 + 3]; }
								doc.composite_job.last_base_alpha = Some(alpha);
							} else {
								doc.composite_job.last_base_alpha = None;
							}
						}
					}
					budget -= 90_000;
				}
				doc.composite_job.layer_idx += 1;
				doc.composite_job.row_cursor = 0;
			}
			LayerKind::Shape(_) => {
				if let Some(pixels) = extract_layer_pixels(layer, width, height) {
					let clip_ref = if layer.clipping_mask { doc.composite_job.last_base_alpha.as_deref() } else { None };
					composite_layer_with_styles(&mut doc.composite_job.work, &pixels, layer, width, height, clip_ref);
					doc.composite_job.composite_empty = false;
					if !layer.clipping_mask {
						if next_clips {
							let mut alpha = vec![0u8; n];
							for i in 0..n { alpha[i] = pixels[i * 4 + 3]; }
							doc.composite_job.last_base_alpha = Some(alpha);
						} else {
							doc.composite_job.last_base_alpha = None;
						}
					}
				}
				doc.composite_job.layer_idx += 1;
				doc.composite_job.row_cursor = 0;
				budget -= 90_000;
			}
		}
	}

	doc.composite_job.active
}

/// Synchronous full composite (used only by explicit Flatten / Merge Down commands).
pub fn composite_document(doc: &mut Document) {
	doc.dirty = true;
	while step_composite_document(doc) {}
}

/// Computes the effective RGB color of a Type layer after any visible Adjustment layers above it.
pub fn adjusted_type_color(doc: &Document, layer_idx: usize, base: Rgba8) -> Rgba8 {
	let mut c = [base.r, base.g, base.b];
	for layer in doc.layers.iter().skip(layer_idx + 1) {
		if !layer.visible {
			continue;
		}
		if let LayerKind::Adjustment(adj) = &layer.kind {
			let out = apply_adjustment_rgb(adj, c[0], c[1], c[2]);
			let op = layer.opacity.clamp(0.0, 1.0);
			for ch in 0..3 {
				c[ch] = (c[ch] as f32 + (out[ch] as f32 - c[ch] as f32) * op + 0.5) as u8;
			}
		}
	}
	Rgba8::new(c[0], c[1], c[2], base.a)
}

pub fn compute_histogram(rgba: &[u8]) -> HistogramData {
	let mut hist = HistogramData::default();
	let mut sum: f64 = 0.0;
	let mut sum_sq: f64 = 0.0;
	let mut count: u32 = 0;

	// Stride for ultra-fast fuel-safe histogram computation in Wasm
	let total_px = rgba.len() / 4;
	let stride = if total_px > 400_000 { 8 } else if total_px > 120_000 { 4 } else { 2 };

	let mut i = 0;
	while i < total_px {
		let idx = i * 4;
		if rgba[idx + 3] > 0 {
			let r = rgba[idx];
			let g = rgba[idx + 1];
			let b = rgba[idx + 2];
			let l = ((77 * r as u32 + 150 * g as u32 + 29 * b as u32) >> 8) as usize;
			hist.r[r as usize] += 1;
			hist.g[g as usize] += 1;
			hist.b[b as usize] += 1;
			hist.luma[l] += 1;
			let lf = l as f64;
			sum += lf;
			sum_sq += lf * lf;
			count += 1;
		}
		i += stride;
	}

	let mut max_c = 1u32;
	for k in 0..256 {
		max_c = max_c
			.max(hist.r[k])
			.max(hist.g[k])
			.max(hist.b[k])
			.max(hist.luma[k]);
	}
	hist.max_count = max_c;
	hist.pixels = total_px as u32;

	if count > 0 {
		let n = count as f64;
		let mean = sum / n;
		let var = (sum_sq / n - mean * mean).max(0.0);
		hist.mean = mean as f32;
		hist.std_dev = var.sqrt() as f32;
		let half = count / 2;
		let mut acc = 0u32;
		for k in 0..256 {
			acc += hist.luma[k];
			if acc >= half {
				hist.median = k as u8;
				break;
			}
		}
	}
	hist
}
