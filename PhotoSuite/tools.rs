//! Complete PhotoCraft tool engine:
//! Brushes (8 presets, soft/hard, airbrush, chalk, charcoal, calligraphy, splatter, pixel pencil),
//! Eraser, Clone Stamp, Smudge, Blur/Sharpen brush, Dodge/Burn, Paint Bucket flood fill,
//! Gradient tool, Selection tools (Rect/Elliptical Marquee, Lasso, Magic Wand + Feather/Expand),
//! Crop, Eyedropper, Move, Shape tool, Pen tool, Type tool, Hand, Zoom, and Document Transforms.

use crate::color::{BlendMode, Rgba8, composite_pixel};
use crate::compositor::rasterize_shape;
use crate::document::{Document, Layer, LayerKind, SelectionMask, ShapeData, ShapeKind};
use crate::filters::blur_alpha_channel;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolKind {
	#[default]
	Move,
	RectMarquee,
	EllipseMarquee,
	Lasso,
	MagicWand,
	Crop,
	Eyedropper,
	Brush,
	Pencil,
	Eraser,
	CloneStamp,
	PaintBucket,
	Gradient,
	Smudge,
	DodgeBurn,
	Pen,
	Type,
	Shape,
	Hand,
	Zoom,
}

impl ToolKind {
	pub const ALL: [Self; 20] = [
		Self::Move,
		Self::RectMarquee,
		Self::EllipseMarquee,
		Self::Lasso,
		Self::MagicWand,
		Self::Crop,
		Self::Eyedropper,
		Self::Brush,
		Self::Pencil,
		Self::Eraser,
		Self::CloneStamp,
		Self::PaintBucket,
		Self::Gradient,
		Self::Smudge,
		Self::DodgeBurn,
		Self::Pen,
		Self::Type,
		Self::Shape,
		Self::Hand,
		Self::Zoom,
	];

	pub fn name(self) -> &'static str {
		match self {
			Self::Move => "Move Tool",
			Self::RectMarquee => "Rectangular Marquee",
			Self::EllipseMarquee => "Elliptical Marquee",
			Self::Lasso => "Lasso Tool",
			Self::MagicWand => "Magic Wand",
			Self::Crop => "Crop Tool",
			Self::Eyedropper => "Eyedropper",
			Self::Brush => "Brush Tool",
			Self::Pencil => "Pencil Tool",
			Self::Eraser => "Eraser Tool",
			Self::CloneStamp => "Clone Stamp",
			Self::PaintBucket => "Paint Bucket",
			Self::Gradient => "Gradient Tool",
			Self::Smudge => "Smudge Tool",
			Self::DodgeBurn => "Dodge / Burn",
			Self::Pen => "Pen Tool",
			Self::Type => "Horizontal Type",
			Self::Shape => "Shape Tool",
			Self::Hand => "Hand Tool",
			Self::Zoom => "Zoom Tool",
		}
	}

	pub fn shortcut(self) -> &'static str {
		match self {
			Self::Move => "V",
			Self::RectMarquee => "M",
			Self::EllipseMarquee => "Shift+M",
			Self::Lasso => "L",
			Self::MagicWand => "W",
			Self::Crop => "C",
			Self::Eyedropper => "I",
			Self::Brush => "B",
			Self::Pencil => "N",
			Self::Eraser => "E",
			Self::CloneStamp => "S",
			Self::PaintBucket => "G",
			Self::Gradient => "K",
			Self::Smudge => "R",
			Self::DodgeBurn => "O",
			Self::Pen => "P",
			Self::Type => "T",
			Self::Shape => "U",
			Self::Hand => "H",
			Self::Zoom => "Z",
		}
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrushPreset {
	SoftRound,
	HardRound,
	Airbrush,
	Chalk,
	Charcoal,
	Calligraphy,
	Splatter,
	Pixel,
}

impl BrushPreset {
	pub const ALL: [Self; 8] = [
		Self::SoftRound,
		Self::HardRound,
		Self::Airbrush,
		Self::Chalk,
		Self::Charcoal,
		Self::Calligraphy,
		Self::Splatter,
		Self::Pixel,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::SoftRound => "Soft Round",
			Self::HardRound => "Hard Round",
			Self::Airbrush => "Airbrush",
			Self::Chalk => "Chalk Pastel",
			Self::Charcoal => "Charcoal",
			Self::Calligraphy => "Calligraphy",
			Self::Splatter => "Ink Splatter",
			Self::Pixel => "Pixel Art 1px",
		}
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GradientStyle {
	Linear,
	Radial,
	Reflected,
	Diamond,
}

impl GradientStyle {
	pub const ALL: [Self; 4] = [Self::Linear, Self::Radial, Self::Reflected, Self::Diamond];
	pub fn label(self) -> &'static str {
		match self {
			Self::Linear => "Linear",
			Self::Radial => "Radial",
			Self::Reflected => "Reflected",
			Self::Diamond => "Diamond",
		}
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionOp {
	Replace,
	Add,
	Subtract,
}

#[derive(Clone, Debug)]
pub struct ToolSettings {
	pub brush_size: i32,
	pub brush_hardness: i32, // 0..=100
	pub brush_opacity: i32,  // 1..=100
	pub brush_flow: i32,     // 1..=100
	pub brush_spacing: i32,  // 5..=100 (% of diameter)
	pub brush_scatter: i32,  // 0..=100
	pub brush_preset: BrushPreset,

	pub wand_tolerance: i32,
	pub bucket_tolerance: i32,
	pub selection_op: SelectionOp,
	pub selection_feather: i32,

	pub gradient_style: GradientStyle,
	pub gradient_to_transparent: bool,

	pub dodge_mode: bool, // true = Dodge (lighten), false = Burn (darken)
	pub dodge_exposure: i32,

	pub shape_kind: ShapeKind,
	pub shape_fill_enabled: bool,
	pub shape_stroke_enabled: bool,
	pub shape_stroke_width: i32,
	pub shape_corner_radius: i32,
	pub shape_sides: i32,

	pub type_font_index: usize,
	pub type_size: i32,
	pub type_bold: bool,
	pub type_italic: bool,

	pub zoom_in_mode: bool,
	pub clone_source: Option<(f32, f32)>,
	pub clone_set_source_next: bool,
}

impl Default for ToolSettings {
	fn default() -> Self {
		Self {
			brush_size: 24,
			brush_hardness: 65,
			brush_opacity: 100,
			brush_flow: 85,
			brush_spacing: 16,
			brush_scatter: 0,
			brush_preset: BrushPreset::SoftRound,

			wand_tolerance: 28,
			bucket_tolerance: 30,
			selection_op: SelectionOp::Replace,
			selection_feather: 0,

			gradient_style: GradientStyle::Linear,
			gradient_to_transparent: false,

			dodge_mode: true,
			dodge_exposure: 35,

			shape_kind: ShapeKind::Rectangle,
			shape_fill_enabled: true,
			shape_stroke_enabled: true,
			shape_stroke_width: 3,
			shape_corner_radius: 10,
			shape_sides: 5,

			type_font_index: 0,
			type_size: 36,
			type_bold: true,
			type_italic: false,

			zoom_in_mode: true,
			clone_source: None,
			clone_set_source_next: false,
		}
	}
}

impl ToolSettings {
	pub fn apply_preset(&mut self, preset: BrushPreset) {
		self.brush_preset = preset;
		match preset {
			BrushPreset::SoftRound => {
				self.brush_size = 28;
				self.brush_hardness = 25;
				self.brush_opacity = 100;
				self.brush_flow = 80;
				self.brush_spacing = 14;
				self.brush_scatter = 0;
			}
			BrushPreset::HardRound => {
				self.brush_size = 18;
				self.brush_hardness = 95;
				self.brush_opacity = 100;
				self.brush_flow = 100;
				self.brush_spacing = 12;
				self.brush_scatter = 0;
			}
			BrushPreset::Airbrush => {
				self.brush_size = 64;
				self.brush_hardness = 0;
				self.brush_opacity = 65;
				self.brush_flow = 22;
				self.brush_spacing = 10;
				self.brush_scatter = 0;
			}
			BrushPreset::Chalk => {
				self.brush_size = 30;
				self.brush_hardness = 70;
				self.brush_opacity = 90;
				self.brush_flow = 75;
				self.brush_spacing = 18;
				self.brush_scatter = 12;
			}
			BrushPreset::Charcoal => {
				self.brush_size = 24;
				self.brush_hardness = 55;
				self.brush_opacity = 85;
				self.brush_flow = 65;
				self.brush_spacing = 15;
				self.brush_scatter = 18;
			}
			BrushPreset::Calligraphy => {
				self.brush_size = 22;
				self.brush_hardness = 95;
				self.brush_opacity = 100;
				self.brush_flow = 100;
				self.brush_spacing = 8;
				self.brush_scatter = 0;
			}
			BrushPreset::Splatter => {
				self.brush_size = 38;
				self.brush_hardness = 80;
				self.brush_opacity = 95;
				self.brush_flow = 90;
				self.brush_spacing = 32;
				self.brush_scatter = 65;
			}
			BrushPreset::Pixel => {
				self.brush_size = 2;
				self.brush_hardness = 100;
				self.brush_opacity = 100;
				self.brush_flow = 100;
				self.brush_spacing = 10;
				self.brush_scatter = 0;
			}
		}
	}
}

#[inline]
fn hash_u32(mut x: u32) -> f32 {
	x ^= x >> 16;
	x = x.wrapping_mul(0x7feb352d);
	x ^= x >> 15;
	x = x.wrapping_mul(0x846ca68b);
	x ^= x >> 16;
	(x & 0xFFFF) as f32 / 65535.0
}

/// Stamps one brush dab onto either a Raster RGBA buffer or a grayscale Layer Mask.
pub fn stamp_dab(
	doc: &mut Document,
	layer_idx: usize,
	cx: f32,
	cy: f32,
	color: Rgba8,
	settings: &ToolSettings,
	tool: ToolKind,
	dab_seed: u32,
	clone_delta: Option<(f32, f32)>,
	smudge_carry: &mut Option<[f32; 4]>,
) {
	let width = doc.width;
	let height = doc.height;
	let Some(layer) = doc.layers.get_mut(layer_idx) else { return; };
	if layer.locked {
		return;
	}

	let radius = (settings.brush_size.max(1) as f32) * 0.5;
	let hardness = (settings.brush_hardness as f32 / 100.0).clamp(0.0, 1.0);
	let strength = (settings.brush_opacity as f32 / 100.0) * (settings.brush_flow as f32 / 100.0);

	// Optional scatter offset
	let (cx, cy) = if settings.brush_scatter > 0 && tool == ToolKind::Brush {
		let s = (settings.brush_scatter as f32 / 100.0) * radius * 1.4;
		let ox = (hash_u32(dab_seed.wrapping_mul(17) + 3) - 0.5) * 2.0 * s;
		let oy = (hash_u32(dab_seed.wrapping_mul(31) + 9) - 0.5) * 2.0 * s;
		(cx + ox, cy + oy)
	} else {
		(cx, cy)
	};

	let lx = cx - layer.offset_x as f32;
	let ly = cy - layer.offset_y as f32;

	let min_x = ((lx - radius - 1.0).floor() as i32).clamp(0, width as i32 - 1);
	let max_x = ((lx + radius + 1.0).ceil() as i32).clamp(0, width as i32 - 1);
	let min_y = ((ly - radius - 1.0).floor() as i32).clamp(0, height as i32 - 1);
	let max_y = ((ly + radius + 1.0).ceil() as i32).clamp(0, height as i32 - 1);

	let sel = &doc.selection;

	// If editing the layer mask, paint grayscale directly into layer.mask!
	if layer.editing_mask {
		if let Some(mask) = &mut layer.mask {
			let target_val = if tool == ToolKind::Eraser {
				0.0
			} else {
				color.luma_f32() * 255.0
			};
			for y in min_y..=max_y {
				for x in min_x..=max_x {
					let dx = x as f32 + 0.5 - lx;
					let dy = y as f32 + 0.5 - ly;
					let d = (dx * dx + dy * dy).sqrt() / radius.max(0.5);
					if d > 1.0 { continue; }
					let falloff = if d <= hardness {
						1.0
					} else {
						let t = ((d - hardness) / (1.0 - hardness).max(1e-4)).clamp(0.0, 1.0);
						let s = 1.0 - t * t * (3.0 - 2.0 * t);
						s
					};
					let sm = sel.sample((x + layer.offset_x).clamp(0, width as i32 - 1) as u32, (y + layer.offset_y).clamp(0, height as i32 - 1) as u32);
					let a = (falloff * strength * sm).clamp(0.0, 1.0);
					let idx = (y as u32 * width + x as u32) as usize;
					let cur = mask.pixels[idx] as f32;
					mask.pixels[idx] = (cur * (1.0 - a) + target_val * a + 0.5).clamp(0.0, 255.0) as u8;
				}
			}
		}
		return;
	}

	let LayerKind::Raster { pixels } = &mut layer.kind else { return; };

	// For Smudge, sample current center color on first dab
	if tool == ToolKind::Smudge {
		let sx = (lx as i32).clamp(0, width as i32 - 1) as u32;
		let sy = (ly as i32).clamp(0, height as i32 - 1) as u32;
		let si = ((sy * width + sx) * 4) as usize;
		let sampled = [
			pixels[si] as f32,
			pixels[si + 1] as f32,
			pixels[si + 2] as f32,
			pixels[si + 3] as f32,
		];
		if smudge_carry.is_none() {
			*smudge_carry = Some(sampled);
		}
	}

	// Snapshot clone pixels if cloning from self
	let clone_snapshot = if tool == ToolKind::CloneStamp {
		Some(pixels.clone())
	} else {
		None
	};

	let is_pixel = tool == ToolKind::Pencil || settings.brush_preset == BrushPreset::Pixel;
	let is_calligraphy = tool == ToolKind::Brush && settings.brush_preset == BrushPreset::Calligraphy;
	let is_textured = tool == ToolKind::Brush
		&& matches!(
			settings.brush_preset,
			BrushPreset::Chalk | BrushPreset::Charcoal | BrushPreset::Splatter
		);

	for y in min_y..=max_y {
		let sy_doc = y + layer.offset_y;
		for x in min_x..=max_x {
			let sx_doc = x + layer.offset_x;
			let sm = if sx_doc >= 0 && sy_doc >= 0 && sx_doc < width as i32 && sy_doc < height as i32 {
				sel.sample(sx_doc as u32, sy_doc as u32)
			} else {
				0.0
			};
			if sm <= 1e-4 {
				continue;
			}

			let dx = x as f32 + 0.5 - lx;
			let dy = y as f32 + 0.5 - ly;

			let d = if is_calligraphy {
				// Angled elliptical nib (-35 deg)
				let ca = 0.81915f32;
				let sa = -0.57357f32;
				let rx = dx * ca - dy * sa;
				let ry = (dx * sa + dy * ca) * 3.4;
				(rx * rx + ry * ry).sqrt() / radius.max(0.5)
			} else {
				(dx * dx + dy * dy).sqrt() / radius.max(0.5)
			};

			if d > 1.0 {
				continue;
			}

			let mut falloff = if is_pixel {
				1.0
			} else if d <= hardness {
				1.0
			} else {
				let t = ((d - hardness) / (1.0 - hardness).max(1e-4)).clamp(0.0, 1.0);
				1.0 - t * t * (3.0 - 2.0 * t)
			};

			if is_textured {
				let n = hash_u32((x as u32).wrapping_mul(73856093) ^ (y as u32).wrapping_mul(19349663) ^ dab_seed);
				let thresh = match settings.brush_preset {
					BrushPreset::Chalk => 0.32,
					BrushPreset::Charcoal => 0.45,
					BrushPreset::Splatter => 0.62,
					_ => 0.0,
				};
				if n < thresh {
					continue;
				}
				falloff *= ((n - thresh) / (1.0 - thresh)).clamp(0.25, 1.0);
			}

			let a = (falloff * strength * sm).clamp(0.0, 1.0);
			if a <= 1e-4 {
				continue;
			}

			let idx = ((y as u32 * width + x as u32) * 4) as usize;
			match tool {
				ToolKind::Brush | ToolKind::Pencil => {
					let mut dst = [pixels[idx], pixels[idx + 1], pixels[idx + 2], pixels[idx + 3]];
					composite_pixel(&mut dst, [color.r, color.g, color.b, color.a], a, BlendMode::Normal);
					pixels[idx..idx + 4].copy_from_slice(&dst);
				}
				ToolKind::Eraser => {
					let cur_a = pixels[idx + 3] as f32;
					pixels[idx + 3] = (cur_a * (1.0 - a)).clamp(0.0, 255.0) as u8;
				}
				ToolKind::CloneStamp => {
					if let (Some((ddx, ddy)), Some(snap)) = (clone_delta, &clone_snapshot) {
						let sx = (x as f32 + ddx).round() as i32;
						let sy = (y as f32 + ddy).round() as i32;
						if sx >= 0 && sy >= 0 && sx < width as i32 && sy < height as i32 {
							let si = ((sy as u32 * width + sx as u32) * 4) as usize;
							let src_px = [snap[si], snap[si + 1], snap[si + 2], snap[si + 3]];
							let mut dst = [pixels[idx], pixels[idx + 1], pixels[idx + 2], pixels[idx + 3]];
							composite_pixel(&mut dst, src_px, a, BlendMode::Normal);
							pixels[idx..idx + 4].copy_from_slice(&dst);
						}
					}
				}
				ToolKind::Smudge => {
					if let Some(carry) = smudge_carry.as_mut() {
						let mix_a = (a * 0.55).clamp(0.0, 0.85);
						for c in 0..4 {
							let old = pixels[idx + c] as f32;
							let new_v = old * (1.0 - mix_a) + carry[c] * mix_a;
							pixels[idx + c] = new_v.clamp(0.0, 255.0) as u8;
						}
					}
				}
				ToolKind::DodgeBurn => {
					if pixels[idx + 3] == 0 { continue; }
					let exp = (settings.dodge_exposure as f32 / 100.0) * a * 0.35;
					for c in 0..3 {
						let v = pixels[idx + c] as f32 / 255.0;
						let out = if settings.dodge_mode {
							v + (1.0 - v) * exp
						} else {
							v * (1.0 - exp)
						};
						pixels[idx + c] = (out.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
					}
				}
				_ => {}
			}
		}
	}

	// Update smudge carry toward newly touched center
	if tool == ToolKind::Smudge {
		let sx = (lx as i32).clamp(0, width as i32 - 1) as u32;
		let sy = (ly as i32).clamp(0, height as i32 - 1) as u32;
		let si = ((sy * width + sx) * 4) as usize;
		if let Some(carry) = smudge_carry.as_mut() {
			for c in 0..4 {
				carry[c] = carry[c] * 0.72 + pixels[si + c] as f32 * 0.28;
			}
		}
	}
}

/// Interpolates dabs smoothly along a stroke segment from `p0` to `p1`.
pub fn paint_stroke_segment(
	doc: &mut Document,
	layer_idx: usize,
	p0: (f32, f32),
	p1: (f32, f32),
	color: Rgba8,
	settings: &ToolSettings,
	tool: ToolKind,
	seed_counter: &mut u32,
	clone_delta: Option<(f32, f32)>,
	smudge_carry: &mut Option<[f32; 4]>,
) {
	let dx = p1.0 - p0.0;
	let dy = p1.1 - p0.1;
	let dist = (dx * dx + dy * dy).sqrt();
	let spacing = ((settings.brush_size.max(1) as f32) * (settings.brush_spacing.clamp(5, 100) as f32 / 100.0)).max(1.0);
	let steps = (dist / spacing).ceil().max(1.0) as u32;
	for s in 1..=steps {
		let t = s as f32 / steps as f32;
		let x = p0.0 + dx * t;
		let y = p0.1 + dy * t;
		*seed_counter = seed_counter.wrapping_add(1);
		stamp_dab(doc, layer_idx, x, y, color, settings, tool, *seed_counter, clone_delta, smudge_carry);
	}
	doc.dirty = true;
}

/// Flood-fill Paint Bucket on the active raster layer (respects tolerance & selection).
pub fn flood_fill(doc: &mut Document, layer_idx: usize, start_x: i32, start_y: i32, fill: Rgba8, tolerance: i32) {
	let w = doc.width as i32;
	let h = doc.height as i32;
	if start_x < 0 || start_y < 0 || start_x >= w || start_y >= h {
		return;
	}
	let sel = doc.selection.clone();
	let Some(layer) = doc.layers.get_mut(layer_idx) else { return; };
	if layer.locked { return; }
	let lx = start_x - layer.offset_x;
	let ly = start_y - layer.offset_y;
	if lx < 0 || ly < 0 || lx >= w || ly >= h {
		return;
	}
	let LayerKind::Raster { pixels } = &mut layer.kind else { return; };

	let si = ((ly * w + lx) * 4) as usize;
	let target = [pixels[si], pixels[si + 1], pixels[si + 2], pixels[si + 3]];
	let tol = tolerance.clamp(0, 255);

	let matches = |px: &[u8]| -> bool {
		(px[0] as i32 - target[0] as i32).abs() <= tol
			&& (px[1] as i32 - target[1] as i32).abs() <= tol
			&& (px[2] as i32 - target[2] as i32).abs() <= tol
			&& (px[3] as i32 - target[3] as i32).abs() <= tol
	};

	let mut visited = vec![false; (w * h) as usize];
	let mut stack = Vec::with_capacity(4096);
	stack.push((lx, ly));
	visited[(ly * w + lx) as usize] = true;

	while let Some((x, y)) = stack.pop() {
		let idx = ((y * w + x) * 4) as usize;
		let sm = sel.sample((x + layer.offset_x).clamp(0, w - 1) as u32, (y + layer.offset_y).clamp(0, h - 1) as u32);
		if sm > 0.0 {
			let mut dst = [pixels[idx], pixels[idx + 1], pixels[idx + 2], pixels[idx + 3]];
			composite_pixel(&mut dst, [fill.r, fill.g, fill.b, fill.a], sm, BlendMode::Normal);
			pixels[idx..idx + 4].copy_from_slice(&dst);
		}
		for (nx, ny) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
			if nx >= 0 && ny >= 0 && nx < w && ny < h {
				let vi = (ny * w + nx) as usize;
				if !visited[vi] {
					let nidx = vi * 4;
					if matches(&pixels[nidx..nidx + 4]) {
						visited[vi] = true;
						stack.push((nx, ny));
					}
				}
			}
		}
	}
	doc.dirty = true;
}

/// Applies a Gradient fill between `p0` and `p1` onto the active raster layer (or mask).
pub fn apply_gradient(
	doc: &mut Document,
	layer_idx: usize,
	p0: (f32, f32),
	p1: (f32, f32),
	fg: Rgba8,
	bg: Rgba8,
	style: GradientStyle,
	to_transparent: bool,
) {
	let w = doc.width;
	let h = doc.height;
	let sel = doc.selection.clone();
	let Some(layer) = doc.layers.get_mut(layer_idx) else { return; };
	if layer.locked { return; }

	let end_c = if to_transparent {
		Rgba8::new(fg.r, fg.g, fg.b, 0)
	} else {
		bg
	};

	let vx = p1.0 - p0.0;
	let vy = p1.1 - p0.1;
	let len_sq = (vx * vx + vy * vy).max(1.0);
	let len = len_sq.sqrt();

	let eval_t = |x: f32, y: f32| -> f32 {
		let dx = x - p0.0;
		let dy = y - p0.1;
		match style {
			GradientStyle::Linear => ((dx * vx + dy * vy) / len_sq).clamp(0.0, 1.0),
			GradientStyle::Radial => ((dx * dx + dy * dy).sqrt() / len).clamp(0.0, 1.0),
			GradientStyle::Reflected => ((dx * vx + dy * vy) / len_sq).abs().clamp(0.0, 1.0),
			GradientStyle::Diamond => ((dx.abs() + dy.abs()) / len).clamp(0.0, 1.0),
		}
	};

	if layer.editing_mask {
		if let Some(mask) = &mut layer.mask {
			let a0 = fg.luma_f32() * 255.0;
			let a1 = bg.luma_f32() * 255.0;
			for y in 0..h {
				for x in 0..w {
					let sm = sel.sample(x, y);
					if sm <= 0.0 { continue; }
					let t = eval_t(x as f32, y as f32);
					let v = a0 * (1.0 - t) + a1 * t;
					let i = (y * w + x) as usize;
					mask.pixels[i] = (mask.pixels[i] as f32 * (1.0 - sm) + v * sm + 0.5).clamp(0.0, 255.0) as u8;
				}
			}
			doc.dirty = true;
		}
		return;
	}

	let LayerKind::Raster { pixels } = &mut layer.kind else { return; };
	for y in 0..h {
		for x in 0..w {
			let sm = sel.sample(x, y);
			if sm <= 0.0 { continue; }
			let t = eval_t(x as f32 + layer.offset_x as f32, y as f32 + layer.offset_y as f32);
			let src = [
				(fg.r as f32 * (1.0 - t) + end_c.r as f32 * t + 0.5) as u8,
				(fg.g as f32 * (1.0 - t) + end_c.g as f32 * t + 0.5) as u8,
				(fg.b as f32 * (1.0 - t) + end_c.b as f32 * t + 0.5) as u8,
				(fg.a as f32 * (1.0 - t) + end_c.a as f32 * t + 0.5) as u8,
			];
			let idx = ((y * w + x) * 4) as usize;
			let mut dst = [pixels[idx], pixels[idx + 1], pixels[idx + 2], pixels[idx + 3]];
			composite_pixel(&mut dst, src, sm, BlendMode::Normal);
			pixels[idx..idx + 4].copy_from_slice(&dst);
		}
	}
	doc.dirty = true;
}

// ------------------------------------------------------------------ Selections

fn merge_selection_mask(sel: &mut SelectionMask, new_mask: Vec<u8>, width: u32, height: u32, op: SelectionOp, feather: i32) {
	let new_mask = if feather > 0 {
		blur_alpha_channel(&new_mask, width, height, feather as u32)
	} else {
		new_mask
	};
	let n = (width * height) as usize;
	if !sel.active || sel.mask.len() != n || op == SelectionOp::Replace {
		sel.width = width;
		sel.height = height;
		sel.mask = new_mask;
		sel.active = true;
	} else {
		match op {
			SelectionOp::Add => {
				for i in 0..n {
					sel.mask[i] = sel.mask[i].max(new_mask[i]);
				}
			}
			SelectionOp::Subtract => {
				for i in 0..n {
					sel.mask[i] = sel.mask[i].saturating_sub(new_mask[i]);
				}
			}
			SelectionOp::Replace => {}
		}
	}
	sel.recompute_bounds();
}

pub fn select_rect(doc: &mut Document, x0: f32, y0: f32, x1: f32, y1: f32, op: SelectionOp, feather: i32) {
	let min_x = x0.min(x1).floor().clamp(0.0, doc.width as f32) as u32;
	let max_x = x0.max(x1).ceil().clamp(0.0, doc.width as f32) as u32;
	let min_y = y0.min(y1).floor().clamp(0.0, doc.height as f32) as u32;
	let max_y = y0.max(y1).ceil().clamp(0.0, doc.height as f32) as u32;
	if max_x <= min_x + 1 || max_y <= min_y + 1 {
		doc.selection.clear();
		return;
	}
	let mut mask = vec![0u8; (doc.width * doc.height) as usize];
	for y in min_y..max_y {
		let row = (y * doc.width) as usize;
		for x in min_x..max_x {
			mask[row + x as usize] = 255;
		}
	}
	merge_selection_mask(&mut doc.selection, mask, doc.width, doc.height, op, feather);
	if op == SelectionOp::Replace {
		doc.selection.outline = vec![
			(min_x as f32, min_y as f32),
			(max_x as f32, min_y as f32),
			(max_x as f32, max_y as f32),
			(min_x as f32, max_y as f32),
		];
		doc.selection.outline_ellipse = None;
	} else {
		doc.selection.outline.clear();
		doc.selection.outline_ellipse = None;
	}
}

pub fn select_ellipse(doc: &mut Document, x0: f32, y0: f32, x1: f32, y1: f32, op: SelectionOp, feather: i32) {
	let left = x0.min(x1);
	let right = x0.max(x1);
	let top = y0.min(y1);
	let bottom = y0.max(y1);
	let rx = ((right - left) * 0.5).max(0.5);
	let ry = ((bottom - top) * 0.5).max(0.5);
	if rx < 1.5 || ry < 1.5 {
		doc.selection.clear();
		return;
	}
	let cx = left + rx;
	let cy = top + ry;
	let mut mask = vec![0u8; (doc.width * doc.height) as usize];
	for y in 0..doc.height {
		let dy = (y as f32 + 0.5 - cy) / ry;
		if dy.abs() > 1.05 { continue; }
		let row = (y * doc.width) as usize;
		for x in 0..doc.width {
			let dx = (x as f32 + 0.5 - cx) / rx;
			let d = (dx * dx + dy * dy).sqrt();
			if d <= 1.0 {
				let edge = ((1.0 - d) * rx.min(ry)).clamp(0.0, 1.0);
				mask[row + x as usize] = (edge * 255.0 + 0.5) as u8;
			}
		}
	}
	merge_selection_mask(&mut doc.selection, mask, doc.width, doc.height, op, feather);
	if op == SelectionOp::Replace {
		doc.selection.outline.clear();
		doc.selection.outline_ellipse = Some((cx, cy, rx, ry));
	} else {
		doc.selection.outline.clear();
		doc.selection.outline_ellipse = None;
	}
}

pub fn select_lasso(doc: &mut Document, pts: &[(f32, f32)], op: SelectionOp, feather: i32) {
	if pts.len() < 3 {
		doc.selection.clear();
		return;
	}
	let mut mask = vec![0u8; (doc.width * doc.height) as usize];
	let mut min_y = doc.height as f32;
	let mut max_y = 0.0f32;
	for &(_, py) in pts {
		min_y = min_y.min(py);
		max_y = max_y.max(py);
	}
	let y0 = (min_y.floor() as i32).clamp(0, doc.height as i32 - 1) as u32;
	let y1 = (max_y.ceil() as i32).clamp(0, doc.height as i32 - 1) as u32;
	let mut xs = Vec::new();
	for y in y0..=y1 {
		let fy = y as f32 + 0.5;
		xs.clear();
		for i in 0..pts.len() {
			let a = pts[i];
			let b = pts[(i + 1) % pts.len()];
			if (a.1 <= fy && b.1 > fy) || (b.1 <= fy && a.1 > fy) {
				let t = (fy - a.1) / (b.1 - a.1);
				xs.push(a.0 + t * (b.0 - a.0));
			}
		}
		xs.sort_by(|a, b| a.total_cmp(b));
		let row = (y * doc.width) as usize;
		let mut k = 0;
		while k + 1 < xs.len() {
			let ax = (xs[k].floor() as i32).clamp(0, doc.width as i32) as u32;
			let bx = (xs[k + 1].ceil() as i32).clamp(0, doc.width as i32) as u32;
			for x in ax..bx {
				mask[row + x as usize] = 255;
			}
			k += 2;
		}
	}
	merge_selection_mask(&mut doc.selection, mask, doc.width, doc.height, op, feather);
	if op == SelectionOp::Replace {
		doc.selection.outline = pts.to_vec();
		doc.selection.outline_ellipse = None;
	} else {
		doc.selection.outline.clear();
		doc.selection.outline_ellipse = None;
	}
}

pub fn select_magic_wand(doc: &mut Document, sx: i32, sy: i32, tolerance: i32, op: SelectionOp, feather: i32) {
	let w = doc.width as i32;
	let h = doc.height as i32;
	if sx < 0 || sy < 0 || sx >= w || sy >= h || doc.composite.len() != (w * h * 4) as usize {
		return;
	}
	let si = ((sy * w + sx) * 4) as usize;
	let target = [
		doc.composite[si],
		doc.composite[si + 1],
		doc.composite[si + 2],
		doc.composite[si + 3],
	];
	let tol = tolerance.clamp(0, 255);
	let mut mask = vec![0u8; (w * h) as usize];
	let mut stack = vec![(sx, sy)];
	mask[(sy * w + sx) as usize] = 255;

	while let Some((x, y)) = stack.pop() {
		for (nx, ny) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
			if nx >= 0 && ny >= 0 && nx < w && ny < h {
				let vi = (ny * w + nx) as usize;
				if mask[vi] == 0 {
					let pi = vi * 4;
					let ok = (doc.composite[pi] as i32 - target[0] as i32).abs() <= tol
						&& (doc.composite[pi + 1] as i32 - target[1] as i32).abs() <= tol
						&& (doc.composite[pi + 2] as i32 - target[2] as i32).abs() <= tol
						&& (doc.composite[pi + 3] as i32 - target[3] as i32).abs() <= tol;
					if ok {
						mask[vi] = 255;
						stack.push((nx, ny));
					}
				}
			}
		}
	}
	merge_selection_mask(&mut doc.selection, mask, doc.width, doc.height, op, feather);
	doc.selection.outline.clear();
	doc.selection.outline_ellipse = None;
}

pub fn feather_selection(doc: &mut Document, radius: u32) {
	if !doc.selection.active || radius == 0 {
		return;
	}
	doc.selection.mask = blur_alpha_channel(&doc.selection.mask, doc.width, doc.height, radius);
	doc.selection.recompute_bounds();
}

// ------------------------------------------------------------------ Document & Layer Operations

pub fn fill_active_layer(doc: &mut Document, color: Rgba8) {
	let Some(idx) = doc.ensure_paintable_raster_index() else { return; };
	let w = doc.width;
	let h = doc.height;
	let sel = doc.selection.clone();
	if let LayerKind::Raster { pixels } = &mut doc.layers[idx].kind {
		for y in 0..h {
			for x in 0..w {
				let sm = sel.sample(x, y);
				if sm <= 0.0 { continue; }
				let pi = ((y * w + x) * 4) as usize;
				let mut dst = [pixels[pi], pixels[pi + 1], pixels[pi + 2], pixels[pi + 3]];
				composite_pixel(&mut dst, [color.r, color.g, color.b, color.a], sm, BlendMode::Normal);
				pixels[pi..pi + 4].copy_from_slice(&dst);
			}
		}
		doc.dirty = true;
		doc.push_history("Fill");
	}
}

pub fn clear_selection_pixels(doc: &mut Document) {
	let idx = doc.active_layer;
	let w = doc.width;
	let h = doc.height;
	let sel = doc.selection.clone();
	if let Some(layer) = doc.layers.get_mut(idx) {
		if layer.locked { return; }
		if let LayerKind::Raster { pixels } = &mut layer.kind {
			for y in 0..h {
				for x in 0..w {
					let sm = sel.sample(x, y);
					if sm <= 0.0 { continue; }
					let pi = ((y * w + x) * 4) as usize;
					pixels[pi + 3] = ((pixels[pi + 3] as f32) * (1.0 - sm)) as u8;
				}
			}
			doc.dirty = true;
			doc.push_history("Clear Pixels");
		}
	}
}

pub fn flatten_document(doc: &mut Document) {
	crate::compositor::composite_document(doc);
	let flat = doc.composite.clone();
	let id = doc.alloc_layer_id();
	let mut bg = Layer::new_raster(id, "Background", doc.width, doc.height, Rgba8::TRANSPARENT);
	bg.kind = LayerKind::Raster { pixels: flat };
	doc.layers = vec![bg];
	doc.active_layer = 0;
	doc.dirty = true;
	doc.push_history("Flatten Image");
}

pub fn merge_down(doc: &mut Document) -> bool {
	if doc.active_layer == 0 || doc.layers.len() < 2 {
		return false;
	}
	let upper_idx = doc.active_layer;
	let lower_idx = upper_idx - 1;
	// Rasterize both into a mini composite!
	let w = doc.width;
	let h = doc.height;
	let mut temp = Document {
		id: doc.id,
		name: String::new(),
		width: w,
		height: h,
		layers: vec![doc.layers[lower_idx].clone(), doc.layers[upper_idx].clone()],
		active_layer: 0,
		next_layer_id: 1,
		selection: SelectionMask::empty(w, h),
		guides: Vec::new(),
		history: Vec::new(),
		history_index: 0,
		composite: vec![0; (w * h * 4) as usize],
		composite_image: None,
		composite_job: Default::default(),
		composite_ready_to_upload: false,
		histogram: Default::default(),
		zoom: 1.0,
		pan: crate::aqua::Vec2::ZERO,
		dirty: true,
		modified: false,
		live_filter_backup: None,
	};
	crate::compositor::composite_document(&mut temp);
	let merged_name = doc.layers[lower_idx].name.clone();
	let id = doc.alloc_layer_id();
	let mut merged = Layer::new_raster(id, merged_name, w, h, Rgba8::TRANSPARENT);
	merged.kind = LayerKind::Raster { pixels: temp.composite };
	doc.layers.remove(upper_idx);
	doc.layers[lower_idx] = merged;
	doc.active_layer = lower_idx;
	doc.dirty = true;
	doc.push_history("Merge Down");
	true
}

pub fn rasterize_active_layer(doc: &mut Document) -> bool {
	let idx = doc.active_layer;
	let w = doc.width;
	let h = doc.height;
	let layer = &doc.layers[idx];
	let pixels = match &layer.kind {
		LayerKind::Shape(s) => rasterize_shape(s, w, h, layer.offset_x, layer.offset_y),
		_ => return false,
	};
	doc.layers[idx].kind = LayerKind::Raster { pixels };
	doc.layers[idx].offset_x = 0;
	doc.layers[idx].offset_y = 0;
	doc.dirty = true;
	doc.push_history("Rasterize Layer");
	true
}

pub fn flip_document_horizontal(doc: &mut Document) {
	let w = doc.width as usize;
	let h = doc.height as usize;
	for layer in &mut doc.layers {
		match &mut layer.kind {
			LayerKind::Raster { pixels } => {
				for y in 0..h {
					for x in 0..w / 2 {
						let a = (y * w + x) * 4;
						let b = (y * w + (w - 1 - x)) * 4;
						for c in 0..4 {
							pixels.swap(a + c, b + c);
						}
					}
				}
			}
			LayerKind::Shape(s) => {
				s.x = doc.width as f32 - (s.x + s.w);
				for p in &mut s.points {
					p.0 = doc.width as f32 - p.0;
				}
			}
			LayerKind::Type(t) => {
				t.x = (doc.width as f32 - t.x).clamp(16.0, doc.width as f32 - 32.0);
			}
			LayerKind::Adjustment(_) => {}
		}
		if let Some(m) = &mut layer.mask {
			for y in 0..h {
				for x in 0..w / 2 {
					m.pixels.swap(y * w + x, y * w + (w - 1 - x));
				}
			}
		}
	}
	doc.selection.clear();
	doc.dirty = true;
	doc.push_history("Flip Horizontal");
}

pub fn flip_document_vertical(doc: &mut Document) {
	let w = doc.width as usize;
	let h = doc.height as usize;
	for layer in &mut doc.layers {
		match &mut layer.kind {
			LayerKind::Raster { pixels } => {
				for y in 0..h / 2 {
					let row_a = y * w * 4;
					let row_b = (h - 1 - y) * w * 4;
					for i in 0..w * 4 {
						pixels.swap(row_a + i, row_b + i);
					}
				}
			}
			LayerKind::Shape(s) => {
				s.y = doc.height as f32 - (s.y + s.h);
				for p in &mut s.points {
					p.1 = doc.height as f32 - p.1;
				}
			}
			LayerKind::Type(t) => {
				t.y = (doc.height as f32 - t.y).clamp(24.0, doc.height as f32 - 16.0);
			}
			LayerKind::Adjustment(_) => {}
		}
		if let Some(m) = &mut layer.mask {
			for y in 0..h / 2 {
				let ra = y * w;
				let rb = (h - 1 - y) * w;
				for x in 0..w {
					m.pixels.swap(ra + x, rb + x);
				}
			}
		}
	}
	doc.selection.clear();
	doc.dirty = true;
	doc.push_history("Flip Vertical");
}

pub fn rotate_document_90(doc: &mut Document, clockwise: bool) {
	let ow = doc.width as usize;
	let oh = doc.height as usize;
	let nw = oh;
	let nh = ow;
	for layer in &mut doc.layers {
		match &mut layer.kind {
			LayerKind::Raster { pixels } => {
				let mut out = vec![0u8; nw * nh * 4];
				for y in 0..oh {
					for x in 0..ow {
						let (nx, ny) = if clockwise {
							(oh - 1 - y, x)
						} else {
							(y, ow - 1 - x)
						};
						let si = (y * ow + x) * 4;
						let di = (ny * nw + nx) * 4;
						out[di..di + 4].copy_from_slice(&pixels[si..si + 4]);
					}
				}
				*pixels = out;
			}
			LayerKind::Shape(s) => {
				let cx = s.x + s.w * 0.5;
				let cy = s.y + s.h * 0.5;
				let (ncx, ncy) = if clockwise {
					(oh as f32 - cy, cx)
				} else {
					(cy, ow as f32 - cx)
				};
				std::mem::swap(&mut s.w, &mut s.h);
				s.x = ncx - s.w * 0.5;
				s.y = ncy - s.h * 0.5;
			}
			LayerKind::Type(t) => {
				let (nx, ny) = if clockwise {
					(oh as f32 - t.y, t.x)
				} else {
					(t.y, ow as f32 - t.x)
				};
				t.x = nx.clamp(16.0, nw as f32 - 32.0);
				t.y = ny.clamp(24.0, nh as f32 - 16.0);
			}
			LayerKind::Adjustment(_) => {}
		}
		if let Some(m) = &mut layer.mask {
			let mut out = vec![255u8; nw * nh];
			for y in 0..oh {
				for x in 0..ow {
					let (nx, ny) = if clockwise { (oh - 1 - y, x) } else { (y, ow - 1 - x) };
					out[ny * nw + nx] = m.pixels[y * ow + x];
				}
			}
			m.pixels = out;
		}
	}
	doc.width = nw as u32;
	doc.height = nh as u32;
	doc.composite.resize(nw * nh * 4, 0);
	doc.selection.clear();
	doc.dirty = true;
	doc.push_history(if clockwise { "Rotate 90° CW" } else { "Rotate 90° CCW" });
}

pub fn crop_document(doc: &mut Document, x0: u32, y0: u32, x1: u32, y1: u32) {
	let x0 = x0.min(doc.width.saturating_sub(1));
	let y0 = y0.min(doc.height.saturating_sub(1));
	let x1 = x1.clamp(x0 + 8, doc.width);
	let y1 = y1.clamp(y0 + 8, doc.height);
	let nw = x1 - x0;
	let nh = y1 - y0;
	if nw == doc.width && nh == doc.height {
		return;
	}
	let ow = doc.width;
	for layer in &mut doc.layers {
		match &mut layer.kind {
			LayerKind::Raster { pixels } => {
				let mut out = vec![0u8; (nw * nh * 4) as usize];
				for y in 0..nh {
					for x in 0..nw {
						let si = (((y + y0) * ow + (x + x0)) * 4) as usize;
						let di = ((y * nw + x) * 4) as usize;
						out[di..di + 4].copy_from_slice(&pixels[si..si + 4]);
					}
				}
				*pixels = out;
			}
			LayerKind::Shape(s) => {
				s.x -= x0 as f32;
				s.y -= y0 as f32;
				for p in &mut s.points {
					p.0 -= x0 as f32;
					p.1 -= y0 as f32;
				}
			}
			LayerKind::Type(t) => {
				t.x -= x0 as f32;
				t.y -= y0 as f32;
			}
			LayerKind::Adjustment(_) => {}
		}
		if let Some(m) = &mut layer.mask {
			let mut out = vec![255u8; (nw * nh) as usize];
			for y in 0..nh {
				for x in 0..nw {
					out[(y * nw + x) as usize] = m.pixels[((y + y0) * ow + (x + x0)) as usize];
				}
			}
			m.pixels = out;
		}
	}
	doc.width = nw;
	doc.height = nh;
	doc.composite.resize((nw * nh * 4) as usize, 0);
	doc.selection.clear();
	doc.dirty = true;
	doc.push_history("Crop Document");
}

pub fn resize_document(doc: &mut Document, new_w: u32, new_h: u32) {
	let nw = new_w.clamp(32, 2400);
	let nh = new_h.clamp(32, 2400);
	if nw == doc.width && nh == doc.height {
		return;
	}
	let ow = doc.width;
	let oh = doc.height;
	let sx_ratio = nw as f32 / ow as f32;
	let sy_ratio = nh as f32 / oh as f32;

	for layer in &mut doc.layers {
		match &mut layer.kind {
			LayerKind::Raster { pixels } => {
				let mut out = vec![0u8; (nw * nh * 4) as usize];
				for y in 0..nh {
					let fy = (y as f32 + 0.5) / sy_ratio - 0.5;
					let y0 = fy.floor().clamp(0.0, (oh - 1) as f32) as u32;
					let y1 = (y0 + 1).min(oh - 1);
					let ty = (fy - y0 as f32).clamp(0.0, 1.0);
					for x in 0..nw {
						let fx = (x as f32 + 0.5) / sx_ratio - 0.5;
						let x0 = fx.floor().clamp(0.0, (ow - 1) as f32) as u32;
						let x1 = (x0 + 1).min(ow - 1);
						let tx = (fx - x0 as f32).clamp(0.0, 1.0);
						let i00 = ((y0 * ow + x0) * 4) as usize;
						let i10 = ((y0 * ow + x1) * 4) as usize;
						let i01 = ((y1 * ow + x0) * 4) as usize;
						let i11 = ((y1 * ow + x1) * 4) as usize;
						let di = ((y * nw + x) * 4) as usize;
						for c in 0..4 {
							let top = pixels[i00 + c] as f32 * (1.0 - tx) + pixels[i10 + c] as f32 * tx;
							let bot = pixels[i01 + c] as f32 * (1.0 - tx) + pixels[i11 + c] as f32 * tx;
							out[di + c] = (top * (1.0 - ty) + bot * ty + 0.5).clamp(0.0, 255.0) as u8;
						}
					}
				}
				*pixels = out;
			}
			LayerKind::Shape(s) => {
				s.x *= sx_ratio;
				s.y *= sy_ratio;
				s.w *= sx_ratio;
				s.h *= sy_ratio;
				for p in &mut s.points {
					p.0 *= sx_ratio;
					p.1 *= sy_ratio;
				}
			}
			LayerKind::Type(t) => {
				t.x *= sx_ratio;
				t.y *= sy_ratio;
				t.size *= (sx_ratio + sy_ratio) * 0.5;
			}
			LayerKind::Adjustment(_) => {}
		}
		if let Some(m) = &mut layer.mask {
			let mut out = vec![255u8; (nw * nh) as usize];
			for y in 0..nh {
				let sy = ((y as f32 / sy_ratio) as u32).min(oh - 1);
				for x in 0..nw {
					let sx = ((x as f32 / sx_ratio) as u32).min(ow - 1);
					out[(y * nw + x) as usize] = m.pixels[(sy * ow + sx) as usize];
				}
			}
			m.pixels = out;
		}
	}
	doc.width = nw;
	doc.height = nh;
	doc.composite.resize((nw * nh * 4) as usize, 0);
	doc.selection.clear();
	doc.dirty = true;
	doc.push_history("Image Size");
}

pub fn create_shape_layer(
	doc: &mut Document,
	x0: f32,
	y0: f32,
	x1: f32,
	y1: f32,
	fg: Rgba8,
	bg: Rgba8,
	settings: &ToolSettings,
) {
	let (x, y, w, h) = if settings.shape_kind == ShapeKind::Line {
		(x0, y0, x1 - x0, y1 - y0)
	} else {
		let lx = x0.min(x1);
		let ly = y0.min(y1);
		(lx, ly, (x1 - x0).abs().max(4.0), (y1 - y0).abs().max(4.0))
	};
	let id = doc.alloc_layer_id();
	let shape = ShapeData {
		kind: settings.shape_kind,
		x,
		y,
		w,
		h,
		corner_radius: settings.shape_corner_radius as f32,
		sides: settings.shape_sides.clamp(3, 16) as u32,
		fill_enabled: settings.shape_fill_enabled,
		fill_color: fg,
		gradient_enabled: false,
		gradient_end: bg,
		stroke_enabled: settings.shape_stroke_enabled,
		stroke_color: bg,
		stroke_width: settings.shape_stroke_width.max(1) as f32,
		points: Vec::new(),
		closed: true,
	};
	let name = format!("{} {}", settings.shape_kind.label(), id);
	doc.add_layer_above_active(Layer::new_shape(id, name, shape), "Add Shape Layer");
}
