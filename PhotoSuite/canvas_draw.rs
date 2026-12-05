//! All interactive Aqua `drawing_area` renderers and pointer controllers:
//! - Left vector PhotoCraft Tool Rail (`toolbar`)
//! - Main Studio Canvas (`canvas`) with Rulers, Checkerboard, GPU Composite, Native Crisp TrueType Type,
//!   Marching Ants, Brush Ring, Crop Overlay, Pen/Shape Preview, Guides, Pan & Zoom
//! - Interactive HSV Color Picker (`color_picker`)
//! - Interactive Curves Editor over Live Histogram (`curves_graph`)
//! - Interactive Levels Histogram (`levels_graph`)
//! - Live RGB / Luminosity Histogram (`histogram`)

use crate::App;
use crate::aqua::*;
use crate::color::{Rgba8, hsv_to_rgba8};
use crate::compositor::{adjusted_type_color, eval_curve_lut};
use crate::document::{Adjustment, CurveChannel, FONT_FAMILIES, Layer, LayerKind, TextAlign, TypeData};
use crate::tools::{self, ToolKind};

const RULER_SIZE: f32 = 20.0;

// ------------------------------------------------------------------ Helpers

fn fade(c: Color, alpha: f32) -> Color {
	[c[0], c[1], c[2], c[3] * alpha]
}

fn solid_stroke(width: f32) -> Stroke<'static> {
	Stroke {
		width,
		cap: Cap::Round,
		join: Join::Round,
		miter_limit: 4.0,
		dashes: &[],
		dash_offset: 0.0,
		transform: Transform::IDENTITY,
	}
}

fn dashed_stroke(width: f32, dashes: &'static [f32], offset: f32) -> Stroke<'static> {
	Stroke {
		width,
		cap: Cap::Butt,
		join: Join::Miter,
		miter_limit: 4.0,
		dashes,
		dash_offset: offset,
		transform: Transform::IDENTITY,
	}
}

fn doc_rect_on_canvas(app: &App, area_size: Vec2) -> Rect {
	let doc = app.doc();
	let r_off = if app.show_rulers { RULER_SIZE } else { 0.0 };
	let avail_w = (area_size.x - r_off).max(1.0);
	let avail_h = (area_size.y - r_off).max(1.0);
	let dw = doc.width as f32 * doc.zoom;
	let dh = doc.height as f32 * doc.zoom;
	let ox = r_off + (avail_w - dw) * 0.5 + doc.pan.x;
	let oy = r_off + (avail_h - dh) * 0.5 + doc.pan.y;
	Rect(ox, oy, dw, dh)
}

fn screen_to_doc(doc_rect: Rect, zoom: f32, p: Vec2) -> (f32, f32) {
	((p.x - doc_rect.x) / zoom.max(0.01), (p.y - doc_rect.y) / zoom.max(0.01))
}

fn doc_to_screen(doc_rect: Rect, zoom: f32, dx: f32, dy: f32) -> Vec2 {
	Vec2(doc_rect.x + dx * zoom, doc_rect.y + dy * zoom)
}

// ------------------------------------------------------------------ 1. Left Vector Tool Rail

pub fn draw_toolbar(ui: &mut Ui, app: &mut App, area: DrawingArea<'_>) {
	let w = area.size.x;
	let h = area.size.y;
	let ptr = area.pointer;

	let mut clip = Path::new();
	clip.rectangle(Rect(0.0, 0.0, w, h));
	begin_clip(ui, &clip);

	let cols = 2usize;
	let pad = 4.0f32;
	let gap = 3.0f32;
	let cell = ((w - pad * 2.0 - gap) / cols as f32).floor().clamp(18.0, 26.0);
	let start_x = ((w - (cell * 2.0 + gap)) * 0.5).floor();
	let mut y = 6.0f32;

	let mut new_hover = None;

	for (i, &tool) in ToolKind::ALL.iter().enumerate() {
		let col = i % cols;
		let row = i / cols;
		let bx = start_x + col as f32 * (cell + gap);
		let by = y + row as f32 * (cell + gap);
		let rect = Rect(bx, by, cell, cell);
		let is_active = app.tool == tool;
		let is_hover = ptr.hovered && rect.contains(ptr.position);

		if is_hover {
			new_hover = Some(tool);
			if ptr.pressed {
				app.tool = tool;
				app.status = format!("{} ({})", tool.name(), tool.shortcut());
				request_frame(ui);
			}
		}

		let fill = if is_active {
			hex(0x2F7BF5FF)
		} else if is_hover {
			hex(0x3D3E46FF)
		} else {
			hex(0x00000000)
		};
		let border = if is_active {
			hex(0x5EA0FFFF)
		} else {
			hex(0x00000000)
		};
		if fill[3] > 0.0 || border[3] > 0.0 {
			draw_rectangle(ui, Rectangle {
				bounds: rect,
				fill,
				border,
				border_width: if is_active { 1.0 } else { 0.0 },
				rounding: 4.0,
				..Rectangle::default()
			});
		}

		let ink = if is_active {
			hex(0xFFFFFFFF)
		} else if is_hover {
			hex(0xF0F1F5FF)
		} else {
			hex(0xC2C5CEFF)
		};
		draw_tool_icon(ui, tool, rect, ink);
	}

	if new_hover != app.hovered_tool {
		app.hovered_tool = new_hover;
		request_frame(ui);
	}

	// Separator line below tool grid
	let grid_bottom = y + (ToolKind::ALL.len().div_ceil(cols) as f32) * (cell + gap) + 6.0;
	y = grid_bottom;
	draw_line(ui, Line {
		start: Vec2(6.0, y),
		end: Vec2(w - 6.0, y),
		color: hex(0x3E3F46FF),
		width: 1.0,
		..Line::default()
	});
	y += 12.0;

	// Iconic overlapping Foreground / Background color swatches
	let sw_size = 20.0f32;
	let fg_rect = Rect(start_x + 2.0, y, sw_size, sw_size);
	let bg_rect = Rect(start_x + 14.0, y + 12.0, sw_size, sw_size);

	// BG swatch behind
	draw_rectangle(ui, Rectangle {
		bounds: bg_rect,
		fill: app.bg.to_color(),
		border: hex(0x141418FF),
		border_width: 1.5,
		rounding: 3.0,
		..Rectangle::default()
	});
	// FG swatch in front
	draw_rectangle(ui, Rectangle {
		bounds: fg_rect,
		fill: app.fg.to_color(),
		border: hex(0xFFFFFFFF),
		border_width: 1.5,
		rounding: 3.0,
		..Rectangle::default()
	});

	// Tiny Swap button (top-right of swatches)
	let swap_rect = Rect(start_x + 24.0, y - 2.0, 14.0, 12.0);
	let swap_hover = ptr.hovered && swap_rect.contains(ptr.position);
	draw_text(ui, "⇄", DrawTextOptions {
		position: Vec2(swap_rect.x + 1.0, swap_rect.y - 1.0),
		size: 11.0,
		color: if swap_hover { hex(0xFFFFFFFF) } else { hex(0x9EA2ADFF) },
	});

	// Tiny Default B/W Reset button (bottom-left of swatches)
	let reset_rect = Rect(start_x + 1.0, y + 23.0, 12.0, 12.0);
	draw_rectangle(ui, Rectangle {
		bounds: Rect(reset_rect.x + 4.0, reset_rect.y + 4.0, 7.0, 7.0),
		fill: hex(0xFFFFFFFF),
		border: hex(0x18181CFF),
		border_width: 1.0,
		..Rectangle::default()
	});
	draw_rectangle(ui, Rectangle {
		bounds: Rect(reset_rect.x, reset_rect.y, 7.0, 7.0),
		fill: hex(0x000000FF),
		border: hex(0xD4D6DCFF),
		border_width: 1.0,
		..Rectangle::default()
	});

	if ptr.pressed {
		if swap_rect.contains(ptr.position) {
			app.swap_fg_bg();
			app.status = "Swapped Foreground & Background colors (X).".into();
			request_frame(ui);
		} else if reset_rect.contains(ptr.position) {
			app.reset_fg_bg();
			app.status = "Reset colors to Black / White (D).".into();
			request_frame(ui);
		} else if fg_rect.contains(ptr.position) || bg_rect.contains(ptr.position) {
			app.top_tab = crate::TopDockTab::Color;
			app.show_right_dock = true;
			request_frame(ui);
		}
	}

	end_clip(ui);
}

fn draw_tool_icon(ui: &mut Ui, tool: ToolKind, r: Rect, col: Color) {
	let cx = r.x + r.w * 0.5;
	let cy = r.y + r.h * 0.5;
	let s = (r.w.min(r.h) * 0.34).max(5.0);
	let mut p = Path::new();
	let st = solid_stroke(1.4);

	match tool {
		ToolKind::Move => {
			// Crisp cursor arrow
			p.polygon(&[
				Vec2(cx - s * 0.55, cy - s * 0.85),
				Vec2(cx + s * 0.72, cy + s * 0.15),
				Vec2(cx + s * 0.08, cy + s * 0.22),
				Vec2(cx + s * 0.38, cy + s * 0.85),
				Vec2(cx + s * 0.08, cy + s * 0.95),
				Vec2(cx - s * 0.22, cy + s * 0.32),
				Vec2(cx - s * 0.55, cy + s * 0.62),
			]);
			fill_path(ui, &p, col);
		}
		ToolKind::RectMarquee => {
			p.rectangle(Rect(cx - s * 0.8, cy - s * 0.65, s * 1.6, s * 1.3));
			stroke_path(ui, &p, dashed_stroke(1.3, &[2.6, 2.2], 0.0), col);
		}
		ToolKind::EllipseMarquee => {
			p.ellipse(Vec2(cx, cy), Vec2(s * 0.82, s * 0.65));
			stroke_path(ui, &p, dashed_stroke(1.3, &[2.5, 2.2], 0.0), col);
		}
		ToolKind::Lasso => {
			p.ellipse(Vec2(cx, cy - s * 0.1), Vec2(s * 0.8, s * 0.55));
			stroke_path(ui, &p, st, col);
			p.clear();
			p.move_to(Vec2(cx - s * 0.15, cy + s * 0.45));
			p.quad_to(Vec2(cx - s * 0.45, cy + s * 0.9), Vec2(cx + s * 0.1, cy + s * 0.85));
			stroke_path(ui, &p, st, col);
		}
		ToolKind::MagicWand => {
			draw_line(ui, Line {
				start: Vec2(cx - s * 0.75, cy + s * 0.75),
				end: Vec2(cx + s * 0.35, cy - s * 0.35),
				color: col,
				width: 1.7,
				rounded: true,
				..Line::default()
			});
			let sp = Vec2(cx + s * 0.48, cy - s * 0.48);
			for &(dx, dy) in &[(0.0, -3.5), (0.0, 3.5), (-3.5, 0.0), (3.5, 0.0)] {
				draw_line(ui, Line {
					start: sp,
					end: Vec2(sp.x + dx, sp.y + dy),
					color: col,
					width: 1.2,
					rounded: true,
					..Line::default()
				});
			}
		}
		ToolKind::Crop => {
			p.move_to(Vec2(cx - s * 0.45, cy - s * 0.85));
			p.line_to(Vec2(cx - s * 0.45, cy + s * 0.45));
			p.line_to(Vec2(cx + s * 0.85, cy + s * 0.45));
			p.move_to(Vec2(cx - s * 0.85, cy - s * 0.45));
			p.line_to(Vec2(cx + s * 0.45, cy - s * 0.45));
			p.line_to(Vec2(cx + s * 0.45, cy + s * 0.85));
			stroke_path(ui, &p, st, col);
		}
		ToolKind::Eyedropper => {
			p.move_to(Vec2(cx - s * 0.75, cy + s * 0.75));
			p.line_to(Vec2(cx + s * 0.35, cy - s * 0.35));
			stroke_path(ui, &p, solid_stroke(2.0), col);
			p.clear();
			p.circle(Vec2(cx + s * 0.55, cy - s * 0.55), s * 0.34);
			fill_path(ui, &p, col);
		}
		ToolKind::Brush => {
			// Handle
			draw_line(ui, Line {
				start: Vec2(cx + s * 0.78, cy - s * 0.78),
				end: Vec2(cx - s * 0.08, cy + s * 0.08),
				color: col,
				width: 2.3,
				rounded: true,
				..Line::default()
			});
			// Teardrop brush tip
			p.move_to(Vec2(cx - s * 0.1, cy + s * 0.1));
			p.quad_to(Vec2(cx - s * 0.85, cy + s * 0.25), Vec2(cx - s * 0.8, cy + s * 0.8));
			p.quad_to(Vec2(cx - s * 0.2, cy + s * 0.85), Vec2(cx - s * 0.1, cy + s * 0.1));
			fill_path(ui, &p, col);
		}
		ToolKind::Pencil => {
			p.polygon(&[
				Vec2(cx + s * 0.55, cy - s * 0.8),
				Vec2(cx + s * 0.85, cy - s * 0.5),
				Vec2(cx - s * 0.35, cy + s * 0.7),
				Vec2(cx - s * 0.82, cy + s * 0.82),
				Vec2(cx - s * 0.65, cy + s * 0.4),
			]);
			stroke_path(ui, &p, solid_stroke(1.3), col);
		}
		ToolKind::Eraser => {
			p.polygon(&[
				Vec2(cx - s * 0.1, cy - s * 0.65),
				Vec2(cx + s * 0.82, cy - s * 0.05),
				Vec2(cx + s * 0.2, cy + s * 0.72),
				Vec2(cx - s * 0.72, cy + s * 0.12),
			]);
			stroke_path(ui, &p, solid_stroke(1.3), col);
			draw_line(ui, Line {
				start: Vec2(cx - s * 0.75, cy + s * 0.72),
				end: Vec2(cx + s * 0.8, cy + s * 0.72),
				color: col,
				width: 1.3,
				..Line::default()
			});
		}
		ToolKind::CloneStamp => {
			p.circle(Vec2(cx, cy - s * 0.45), s * 0.34);
			fill_path(ui, &p, col);
			draw_line(ui, Line {
				start: Vec2(cx, cy - s * 0.15),
				end: Vec2(cx, cy + s * 0.35),
				color: col,
				width: 2.2,
				..Line::default()
			});
			draw_rectangle(ui, Rectangle {
				bounds: Rect(cx - s * 0.72, cy + s * 0.35, s * 1.44, s * 0.38),
				fill: col,
				rounding: 1.5,
				..Rectangle::default()
			});
		}
		ToolKind::PaintBucket => {
			p.polygon(&[
				Vec2(cx - s * 0.6, cy),
				Vec2(cx + s * 0.05, cy - s * 0.65),
				Vec2(cx + s * 0.7, cy),
				Vec2(cx + s * 0.05, cy + s * 0.65),
			]);
			stroke_path(ui, &p, solid_stroke(1.4), col);
			p.clear();
			p.circle(Vec2(cx + s * 0.75, cy + s * 0.55), s * 0.24);
			fill_path(ui, &p, col);
		}
		ToolKind::Gradient => {
			let b = Rect(cx - s * 0.78, cy - s * 0.65, s * 1.56, s * 1.3);
			p.rectangle(b);
			let grad = Gradient::linear(Vec2(b.x, b.y), Vec2(b.x + b.w, b.y))
				.add_stop(0.0, col)
				.add_stop(1.0, fade(col, 0.1));
			fill_path(ui, &p, &grad);
			stroke_path(ui, &p, solid_stroke(1.1), col);
		}
		ToolKind::Smudge => {
			// Water droplet / smudge tip
			p.move_to(Vec2(cx, cy - s * 0.85));
			p.quad_to(Vec2(cx + s * 0.75, cy + s * 0.15), Vec2(cx, cy + s * 0.8));
			p.quad_to(Vec2(cx - s * 0.75, cy + s * 0.15), Vec2(cx, cy - s * 0.85));
			stroke_path(ui, &p, st, col);
		}
		ToolKind::DodgeBurn => {
			p.circle(Vec2(cx + s * 0.22, cy - s * 0.22), s * 0.46);
			fill_path(ui, &p, col);
			draw_line(ui, Line {
				start: Vec2(cx - s * 0.12, cy + s * 0.12),
				end: Vec2(cx - s * 0.78, cy + s * 0.78),
				color: col,
				width: 1.8,
				rounded: true,
				..Line::default()
			});
		}
		ToolKind::Pen => {
			p.polygon(&[
				Vec2(cx, cy - s * 0.88),
				Vec2(cx + s * 0.58, cy + s * 0.18),
				Vec2(cx + s * 0.3, cy + s * 0.78),
				Vec2(cx - s * 0.3, cy + s * 0.78),
				Vec2(cx - s * 0.58, cy + s * 0.18),
			]);
			stroke_path(ui, &p, solid_stroke(1.3), col);
			p.clear();
			p.circle(Vec2(cx, cy + s * 0.05), 1.6);
			fill_path(ui, &p, col);
		}
		ToolKind::Type => {
			draw_text(ui, "T", DrawTextOptions {
				position: Vec2(cx - 4.5, cy - 8.0),
				size: 14.0,
				color: col,
			});
		}
		ToolKind::Shape => {
			draw_rectangle(ui, Rectangle {
				bounds: Rect(cx - s * 0.72, cy - s * 0.58, s * 1.44, s * 1.16),
				border: col,
				border_width: 1.5,
				rounding: 2.5,
				..Rectangle::default()
			});
		}
		ToolKind::Hand => {
			p.rounded_rectangle(Rect(cx - s * 0.52, cy - s * 0.15, s * 1.04, s * 0.85), 3.0);
			stroke_path(ui, &p, solid_stroke(1.3), col);
			for dx in [-0.36, -0.12, 0.12, 0.36] {
				draw_line(ui, Line {
					start: Vec2(cx + s * dx, cy - s * 0.15),
					end: Vec2(cx + s * dx, cy - s * 0.75),
					color: col,
					width: 1.3,
					rounded: true,
					..Line::default()
				});
			}
		}
		ToolKind::Zoom => {
			p.circle(Vec2(cx - s * 0.15, cy - s * 0.15), s * 0.55);
			stroke_path(ui, &p, st, col);
			draw_line(ui, Line {
				start: Vec2(cx + s * 0.25, cy + s * 0.25),
				end: Vec2(cx + s * 0.8, cy + s * 0.8),
				color: col,
				width: 2.0,
				rounded: true,
				..Line::default()
			});
		}
	}
}

// ------------------------------------------------------------------ 2. Main Interactive Studio Canvas

pub fn draw_canvas(ui: &mut Ui, app: &mut App, area: DrawingArea<'_>) {
	app.canvas_size = area.size;
	let ptr = area.pointer;
	let doc_rect = doc_rect_on_canvas(app, area.size);
	let zoom = app.doc().zoom;

	// Track cursor document coordinates & live color probe
	if ptr.hovered {
		let (dx, dy) = screen_to_doc(doc_rect, zoom, ptr.position);
		let xi = dx.floor() as i32;
		let yi = dy.floor() as i32;
		let (inside, sample) = {
			let doc = app.doc();
			if xi >= 0 && yi >= 0 && xi < doc.width as i32 && yi < doc.height as i32 {
				let pi = ((yi as u32 * doc.width + xi as u32) * 4) as usize;
				let s = if pi + 3 < doc.composite.len() {
					Some(Rgba8::new(
						doc.composite[pi],
						doc.composite[pi + 1],
						doc.composite[pi + 2],
						doc.composite[pi + 3],
					))
				} else {
					None
				};
				(true, s)
			} else {
				(false, None)
			}
		};
		if inside {
			app.cursor_doc = Some((xi, yi));
			if let Some(s) = sample {
				app.cursor_sample = Some(s);
			}
		} else {
			app.cursor_doc = None;
		}
	}

	// ---- Handle Pointer Tool Interaction
	handle_canvas_pointer(ui, app, ptr, doc_rect);

	// Re-sync composite immediately when actively painting/dragging so feedback has zero latency!
	if ptr.pressed || ptr.is_down || ptr.released {
		app.sync_composite(ui);
	}

	// ---- Paint Canvas
	let mut clip = Path::new();
	clip.rectangle(Rect(0.0, 0.0, area.size.x, area.size.y));
	begin_clip(ui, &clip);

	let doc_rect = doc_rect_on_canvas(app, area.size);
	let zoom = app.doc().zoom;

	// Subtle drop shadow behind artboard
	draw_rectangle(ui, Rectangle {
		bounds: Rect(doc_rect.x + 6.0, doc_rect.y + 8.0, doc_rect.w, doc_rect.h),
		fill: rgba(0, 0, 0, 0.42),
		..Rectangle::default()
	});

	// Clip strictly to artboard bounds for checkerboard, pixels, type, grid, and guides
	let mut doc_clip = Path::new();
	doc_clip.rectangle(doc_rect);
	begin_clip(ui, &doc_clip);

	// Transparency Checkerboard (O(1) GPU tiled via begin_repeat!)
	draw_rectangle(ui, Rectangle {
		bounds: doc_rect,
		fill: hex(0xD8DCE0FF),
		..Rectangle::default()
	});
	let check = 10.0f32;
	begin_repeat(ui, Vec2(check * 2.0, 0.0), Vec2(0.0, check * 2.0));
	let mut sq = Path::new();
	sq.rectangle(Rect(doc_rect.x, doc_rect.y, check, check));
	sq.rectangle(Rect(doc_rect.x + check, doc_rect.y + check, check, check));
	fill_path(ui, &sq, hex(0xB4BAC2FF));
	end_repeat(ui);

	// Composited Document Image (nearest-neighbor pixelated when zoomed >= 300%!)
	if let Some(img) = app.doc().composite_image {
		let mut placed = PlacedImage::new(img, doc_rect);
		placed.pixelated = zoom >= 3.0;
		draw_image(ui, placed);
	}

	// Native GPU Crisp TrueType Type Layers (with Blend Modes, Opacity, Drop Shadow, Outer Glow, Stroke!)
	{
		let doc = app.doc();
		for (idx, layer) in doc.layers.iter().enumerate() {
			if !layer.visible {
				continue;
			}
			if let LayerKind::Type(t) = &layer.kind {
				draw_type_layer_gpu(ui, doc, idx, layer, t, doc_rect, zoom);
			}
		}
	}

	// Optional Pixel / Reference Grid
	if app.show_grid || zoom >= 6.0 {
		let step_px = if zoom >= 6.0 { 1.0 } else { 32.0 };
		let step_scr = step_px * zoom;
		if step_scr >= 5.0 {
			let col = if zoom >= 6.0 { rgba(255, 255, 255, 0.14) } else { rgba(140, 180, 255, 0.18) };
			let mut x = doc_rect.x + step_scr;
			while x < doc_rect.x + doc_rect.w {
				draw_line(ui, Line { start: Vec2(x, doc_rect.y), end: Vec2(x, doc_rect.y + doc_rect.h), color: col, width: 1.0, ..Line::default() });
				x += step_scr;
			}
			let mut y = doc_rect.y + step_scr;
			while y < doc_rect.y + doc_rect.h {
				draw_line(ui, Line { start: Vec2(doc_rect.x, y), end: Vec2(doc_rect.x + doc_rect.w, y), color: col, width: 1.0, ..Line::default() });
				y += step_scr;
			}
		}
	}

	// Guides
	if app.show_guides {
		for g in &app.doc().guides {
			let col = hex(0x38BDF8CC);
			if g.horizontal {
				let sy = doc_rect.y + g.pos * zoom;
				draw_line(ui, Line { start: Vec2(doc_rect.x, sy), end: Vec2(doc_rect.x + doc_rect.w, sy), color: col, width: 1.0, ..Line::default() });
			} else {
				let sx = doc_rect.x + g.pos * zoom;
				draw_line(ui, Line { start: Vec2(sx, doc_rect.y), end: Vec2(sx, doc_rect.y + doc_rect.h), color: col, width: 1.0, ..Line::default() });
			}
		}
	}

	end_clip(ui); // doc_clip

	// Crisp 1px artboard frame
	draw_rectangle(ui, Rectangle {
		bounds: doc_rect,
		border: hex(0x454750FF),
		border_width: 1.0,
		..Rectangle::default()
	});

	// ---- Active Selection Marching Ants
	draw_selection_marching_ants(ui, app, doc_rect, zoom);

	// ---- Interactive Tool Overlays (Live Drag Previews, Crop Box, Pen Path, Clone Target, Brush Ring)
	draw_tool_overlays(ui, app, ptr, doc_rect, zoom);

	// ---- Top & Left Pixel Rulers
	if app.show_rulers {
		draw_rulers(ui, app, area.size, doc_rect, zoom, ptr);
	}

	end_clip(ui);
}

fn draw_type_layer_gpu(
	ui: &mut Ui,
	doc: &crate::document::Document,
	idx: usize,
	layer: &Layer,
	t: &TypeData,
	doc_rect: Rect,
	zoom: f32,
) {
	let family = FONT_FAMILIES.get(t.font_index).copied().unwrap_or("Noto Sans");
	let weight = if t.bold { 700 } else { 400 };
	let font = find_font(ui, family, weight, t.italic);
	let eff_color = adjusted_type_color(doc, idx, t.color);
	let fill_col = eff_color.to_color();

	let fx = layer.style.effects_visible;
	let shadow = if fx && layer.style.drop_shadow.enabled {
		let ds = &layer.style.drop_shadow;
		let rad = ds.angle_deg.to_radians();
		Shadow {
			offset: Vec2(rad.cos() * ds.distance * zoom, rad.sin() * ds.distance * zoom),
			blur: (ds.blur * 0.45 * zoom).max(0.0),
			color: [
				ds.color.r as f32 / 255.0,
				ds.color.g as f32 / 255.0,
				ds.color.b as f32 / 255.0,
				ds.opacity,
			],
		}
	} else if fx && layer.style.outer_glow.enabled {
		let og = &layer.style.outer_glow;
		Shadow {
			offset: Vec2::ZERO,
			blur: (og.size * 0.55 * zoom).max(1.0),
			color: [
				og.color.r as f32 / 255.0,
				og.color.g as f32 / 255.0,
				og.color.b as f32 / 255.0,
				og.opacity,
			],
		}
	} else {
		Shadow::default()
	};

	let use_layer = layer.opacity < 0.999
		|| layer.fill_opacity < 0.999
		|| shadow.color[3] > 0.0;
	if use_layer {
		begin_layer(ui, crate::aqua::Layer {
			alpha: (layer.opacity * layer.fill_opacity).clamp(0.0, 1.0),
			blur: 0.0,
			shadow,
			mask: Mask::None,
			..crate::aqua::Layer::default()
		});
	}

	let font_size = (t.size * zoom).max(4.0);
	let line_step = font_size * t.line_height.max(0.8);
	let base_pos = doc_to_screen(doc_rect, zoom, t.x + layer.offset_x as f32, t.y + layer.offset_y as f32);

	for (line_idx, line) in t.text.split('\n').enumerate() {
		if line.is_empty() { continue; }
		let w = text_width(ui, line, font, font_size);
		let x_off = match t.align {
			TextAlign::Left => 0.0,
			TextAlign::Center => -w * 0.5,
			TextAlign::Right => -w,
		};
		let shape = TextShape::new(font, font_size, Vec2(base_pos.x + x_off, base_pos.y + line_idx as f32 * line_step));
		if fx && layer.style.stroke.enabled && layer.style.stroke.size >= 0.5 {
			let sc = layer.style.stroke.color;
			stroke_text(
				ui,
				line,
				shape,
				solid_stroke((layer.style.stroke.size * 2.0 * zoom).max(1.0)),
				[sc.r as f32 / 255.0, sc.g as f32 / 255.0, sc.b as f32 / 255.0, layer.style.stroke.opacity],
			);
		}
		let final_col = if fx && layer.style.color_overlay.enabled {
			let co = &layer.style.color_overlay;
			let oc = co.color.to_color();
			let a = co.opacity;
			[
				fill_col[0] * (1.0 - a) + oc[0] * a,
				fill_col[1] * (1.0 - a) + oc[1] * a,
				fill_col[2] * (1.0 - a) + oc[2] * a,
				fill_col[3],
			]
		} else {
			fill_col
		};
		fill_text(ui, line, shape, final_col);
	}

	if use_layer {
		end_layer(ui);
	}
}

fn draw_selection_marching_ants(ui: &mut Ui, app: &App, doc_rect: Rect, zoom: f32) {
	let sel = &app.doc().selection;
	if !sel.active {
		return;
	}
	let mut path = Path::new();
	if let Some((cx, cy, rx, ry)) = sel.outline_ellipse {
		let center = doc_to_screen(doc_rect, zoom, cx, cy);
		path.ellipse(center, Vec2(rx * zoom, ry * zoom));
	} else if sel.outline.len() >= 3 {
		let first = doc_to_screen(doc_rect, zoom, sel.outline[0].0, sel.outline[0].1);
		path.move_to(first);
		for &(px, py) in &sel.outline[1..] {
			path.line_to(doc_to_screen(doc_rect, zoom, px, py));
		}
		path.close();
	} else if let Some((x0, y0, x1, y1)) = sel.bounds {
		let p0 = doc_to_screen(doc_rect, zoom, x0 as f32, y0 as f32);
		let p1 = doc_to_screen(doc_rect, zoom, x1 as f32, y1 as f32);
		path.rectangle(Rect(p0.x, p0.y, p1.x - p0.x, p1.y - p0.y));
	} else {
		return;
	}

	let offset = (ui.input.time as f32 * 22.0) % 10.0;
	stroke_path(ui, &path, solid_stroke(1.2), hex(0xFFFFFFFF));
	stroke_path(ui, &path, dashed_stroke(1.2, &[5.0, 5.0], offset), hex(0x111111FF));
}

fn draw_tool_overlays(ui: &mut Ui, app: &App, ptr: AreaPointer, doc_rect: Rect, zoom: f32) {
	// Live Crop Box Overlay
	if let Some((x0, y0, x1, y1)) = app.drag.crop_rect {
		let p0 = doc_to_screen(doc_rect, zoom, x0.min(x1), y0.min(y1));
		let p1 = doc_to_screen(doc_rect, zoom, x0.max(x1), y0.max(y1));
		let cr = Rect(p0.x, p0.y, (p1.x - p0.x).max(2.0), (p1.y - p0.y).max(2.0));
		// Rule of thirds lines
		for k in [1.0 / 3.0, 2.0 / 3.0] {
			draw_line(ui, Line {
				start: Vec2(cr.x + cr.w * k, cr.y),
				end: Vec2(cr.x + cr.w * k, cr.y + cr.h),
				color: rgba(255, 255, 255, 0.45),
				width: 1.0,
				..Line::default()
			});
			draw_line(ui, Line {
				start: Vec2(cr.x, cr.y + cr.h * k),
				end: Vec2(cr.x + cr.w, cr.y + cr.h * k),
				color: rgba(255, 255, 255, 0.45),
				width: 1.0,
				..Line::default()
			});
		}
		draw_rectangle(ui, Rectangle {
			bounds: cr,
			border: hex(0xFFFFFFFF),
			border_width: 1.5,
			..Rectangle::default()
		});
		for &(hx, hy) in &[
			(cr.x, cr.y),
			(cr.x + cr.w, cr.y),
			(cr.x, cr.y + cr.h),
			(cr.x + cr.w, cr.y + cr.h),
		] {
			draw_rectangle(ui, Rectangle {
				bounds: Rect(hx - 4.0, hy - 4.0, 8.0, 8.0),
				fill: hex(0x2F7BF5FF),
				border: hex(0xFFFFFFFF),
				border_width: 1.5,
				..Rectangle::default()
			});
		}
	}

	// Active Pen Path Preview
	if !app.drag.pen_points.is_empty() {
		let mut path = Path::new();
		let p0 = doc_to_screen(doc_rect, zoom, app.drag.pen_points[0].0, app.drag.pen_points[0].1);
		path.move_to(p0);
		for &(px, py) in &app.drag.pen_points[1..] {
			path.line_to(doc_to_screen(doc_rect, zoom, px, py));
		}
		if ptr.hovered && app.tool == ToolKind::Pen {
			path.line_to(ptr.position);
		}
		stroke_path(ui, &path, solid_stroke(1.6), hex(0x38BDF8FF));
		for &(px, py) in &app.drag.pen_points {
			let sp = doc_to_screen(doc_rect, zoom, px, py);
			draw_rectangle(ui, Rectangle {
				bounds: Rect(sp.x - 3.5, sp.y - 3.5, 7.0, 7.0),
				fill: hex(0xFFFFFFFF),
				border: hex(0x2F7BF5FF),
				border_width: 1.5,
				..Rectangle::default()
			});
		}
	}

	// Live Drag Preview for Marquee / Lasso / Gradient / Shape
	if app.drag.active {
		let p0 = doc_to_screen(doc_rect, zoom, app.drag.start_doc.0, app.drag.start_doc.1);
		let p1 = doc_to_screen(doc_rect, zoom, app.drag.last_doc.0, app.drag.last_doc.1);
		match app.tool {
			ToolKind::RectMarquee | ToolKind::Shape => {
				let r = Rect(p0.x.min(p1.x), p0.y.min(p1.y), (p1.x - p0.x).abs(), (p1.y - p0.y).abs());
				draw_rectangle(ui, Rectangle {
					bounds: r,
					fill: if app.tool == ToolKind::Shape { fade(app.fg.to_color(), 0.28) } else { rgba(47, 123, 245, 0.12) },
					border: hex(0x38BDF8FF),
					border_width: 1.4,
					dash_style: if app.tool == ToolKind::RectMarquee { DashStyle::Dashed } else { DashStyle::Solid },
					..Rectangle::default()
				});
			}
			ToolKind::EllipseMarquee => {
				let cx = (p0.x + p1.x) * 0.5;
				let cy = (p0.y + p1.y) * 0.5;
				let rx = ((p1.x - p0.x) * 0.5).abs();
				let ry = ((p1.y - p0.y) * 0.5).abs();
				let mut p = Path::new();
				p.ellipse(Vec2(cx, cy), Vec2(rx, ry));
				fill_path(ui, &p, rgba(47, 123, 245, 0.12));
				stroke_path(ui, &p, dashed_stroke(1.4, &[5.0, 4.0], 0.0), hex(0x38BDF8FF));
			}
			ToolKind::Lasso => {
				if app.drag.lasso_points.len() >= 2 {
					let mut p = Path::new();
					let f = doc_to_screen(doc_rect, zoom, app.drag.lasso_points[0].0, app.drag.lasso_points[0].1);
					p.move_to(f);
					for &(lx, ly) in &app.drag.lasso_points[1..] {
						p.line_to(doc_to_screen(doc_rect, zoom, lx, ly));
					}
					stroke_path(ui, &p, dashed_stroke(1.4, &[4.0, 3.0], 0.0), hex(0xFFFFFFFF));
				}
			}
			ToolKind::Gradient => {
				draw_line(ui, Line {
					start: p0,
					end: p1,
					color: hex(0xFFFFFFFF),
					width: 1.6,
					..Line::default()
				});
				let mut c = Path::new();
				c.circle(p0, 4.0);
				c.circle(p1, 4.0);
				fill_path(ui, &c, hex(0x2F7BF5FF));
			}
			_ => {}
		}
	}

	// Clone Stamp Source Crosshair
	if app.tool == ToolKind::CloneStamp {
		if let Some((sx, sy)) = app.settings.clone_source {
			let sp = doc_to_screen(doc_rect, zoom, sx, sy);
			let col = hex(0x38BDF8FF);
			draw_line(ui, Line { start: Vec2(sp.x - 8.0, sp.y), end: Vec2(sp.x + 8.0, sp.y), color: col, width: 1.4, ..Line::default() });
			draw_line(ui, Line { start: Vec2(sp.x, sp.y - 8.0), end: Vec2(sp.x, sp.y + 8.0), color: col, width: 1.4, ..Line::default() });
			let mut p = Path::new();
			p.circle(sp, 5.0);
			stroke_path(ui, &p, solid_stroke(1.2), col);
		}
	}

	// Brush / Eraser / Smudge / Dodge / Clone Live Cursor Ring
	if ptr.hovered
		&& matches!(
			app.tool,
			ToolKind::Brush
				| ToolKind::Pencil
				| ToolKind::Eraser
				| ToolKind::CloneStamp
				| ToolKind::Smudge
				| ToolKind::DodgeBurn
		) {
		let r = ((app.settings.brush_size as f32 * 0.5) * zoom).max(2.5);
		let mut p = Path::new();
		p.circle(ptr.position, r);
		stroke_path(ui, &p, solid_stroke(2.0), rgba(0, 0, 0, 0.55));
		stroke_path(ui, &p, solid_stroke(1.0), rgba(255, 255, 255, 0.92));
	}
}

fn draw_rulers(ui: &mut Ui, _app: &App, area_size: Vec2, doc_rect: Rect, zoom: f32, ptr: AreaPointer) {
	let r_bg = hex(0x232327FF);
	let r_line = hex(0x3C3C44FF);
	let tick_col = hex(0x888B94FF);

	// Top ruler strip
	draw_rectangle(ui, Rectangle {
		bounds: Rect(RULER_SIZE, 0.0, area_size.x - RULER_SIZE, RULER_SIZE),
		fill: r_bg,
		border: r_line,
		border_width: 1.0,
		..Rectangle::default()
	});
	// Left ruler strip
	draw_rectangle(ui, Rectangle {
		bounds: Rect(0.0, RULER_SIZE, RULER_SIZE, area_size.y - RULER_SIZE),
		fill: r_bg,
		border: r_line,
		border_width: 1.0,
		..Rectangle::default()
	});
	// Corner square
	draw_rectangle(ui, Rectangle {
		bounds: Rect(0.0, 0.0, RULER_SIZE, RULER_SIZE),
		fill: hex(0x2C2C32FF),
		border: r_line,
		border_width: 1.0,
		..Rectangle::default()
	});

	let major_doc = if zoom >= 2.0 {
		50.0
	} else if zoom >= 0.75 {
		100.0
	} else {
		200.0
	};
	let minor_doc = major_doc * 0.25;

	// Horizontal ticks
	let first_x = (((RULER_SIZE - doc_rect.x) / zoom) / minor_doc).floor() * minor_doc;
	let last_x = ((area_size.x - doc_rect.x) / zoom).ceil();
	let mut gx = first_x;
	while gx <= last_x {
		let sx = doc_rect.x + gx * zoom;
		if sx >= RULER_SIZE && sx <= area_size.x {
			let is_major = (gx / major_doc - (gx / major_doc).round()).abs() < 0.01;
			let h = if is_major { 9.0 } else { 4.5 };
			draw_line(ui, Line {
				start: Vec2(sx, RULER_SIZE - h),
				end: Vec2(sx, RULER_SIZE),
				color: tick_col,
				width: 1.0,
				..Line::default()
			});
			if is_major {
				draw_text(ui, &format!("{}", gx.round() as i32), DrawTextOptions {
					position: Vec2(sx + 2.0, 2.0),
					size: 8.5,
					color: tick_col,
				});
			}
		}
		gx += minor_doc;
	}

	// Vertical ticks
	let first_y = (((RULER_SIZE - doc_rect.y) / zoom) / minor_doc).floor() * minor_doc;
	let last_y = ((area_size.y - doc_rect.y) / zoom).ceil();
	let mut gy = first_y;
	while gy <= last_y {
		let sy = doc_rect.y + gy * zoom;
		if sy >= RULER_SIZE && sy <= area_size.y {
			let is_major = (gy / major_doc - (gy / major_doc).round()).abs() < 0.01;
			let w = if is_major { 9.0 } else { 4.5 };
			draw_line(ui, Line {
				start: Vec2(RULER_SIZE - w, sy),
				end: Vec2(RULER_SIZE, sy),
				color: tick_col,
				width: 1.0,
				..Line::default()
			});
		}
		gy += minor_doc;
	}

	// Live cursor tracker marks on both rulers
	if ptr.hovered {
		let hi = hex(0x38BDF8FF);
		if ptr.position.x >= RULER_SIZE {
			draw_line(ui, Line {
				start: Vec2(ptr.position.x, 0.0),
				end: Vec2(ptr.position.x, RULER_SIZE),
				color: hi,
				width: 1.2,
				..Line::default()
			});
		}
		if ptr.position.y >= RULER_SIZE {
			draw_line(ui, Line {
				start: Vec2(0.0, ptr.position.y),
				end: Vec2(RULER_SIZE, ptr.position.y),
				color: hi,
				width: 1.2,
				..Line::default()
			});
		}
	}
}

fn handle_canvas_pointer(ui: &mut Ui, app: &mut App, ptr: AreaPointer, doc_rect: Rect) {
	if ptr.cancelled {
		app.drag.active = false;
		app.drag.smudge_carry = None;
		return;
	}

	let zoom = app.doc().zoom;
	let pos_doc = screen_to_doc(doc_rect, zoom, ptr.position);

	if ptr.pressed {
		let p_doc = screen_to_doc(doc_rect, zoom, ptr.press_position);
		app.drag.active = true;
		app.drag.start_doc = p_doc;
		app.drag.last_doc = p_doc;
		app.drag.last_screen = ptr.press_position;
		app.drag.smudge_carry = None;

		match app.tool {
			ToolKind::Move => {
				let l = app.doc().active();
				app.drag.orig_offset = (l.offset_x, l.offset_y);
			}
			ToolKind::Hand => {}
			ToolKind::Zoom => {
				let z = app.doc().zoom;
				let new_z = if app.settings.zoom_in_mode {
					(z * 1.35).min(16.0)
				} else {
					(z / 1.35).max(0.15)
				};
				app.doc_mut().zoom = new_z;
				app.drag.active = false;
				app.status = format!("Zoom: {}%", (new_z * 100.0).round() as i32);
				request_frame(ui);
			}
			ToolKind::Eyedropper => {
				let xi = p_doc.0.floor() as i32;
				let yi = p_doc.1.floor() as i32;
				let doc = app.doc();
				if xi >= 0 && yi >= 0 && xi < doc.width as i32 && yi < doc.height as i32 {
					let pi = ((yi as u32 * doc.width + xi as u32) * 4) as usize;
					if pi + 3 < doc.composite.len() {
						let c = Rgba8::new(doc.composite[pi], doc.composite[pi + 1], doc.composite[pi + 2], 255);
						app.set_fg(c);
						app.status = format!("Sampled {} (R:{} G:{} B:{})", c.to_hex(), c.r, c.g, c.b);
						request_frame(ui);
					}
				}
				app.drag.active = false;
			}
			ToolKind::PaintBucket => {
				let xi = p_doc.0.floor() as i32;
				let yi = p_doc.1.floor() as i32;
				if let Some(idx) = app.doc_mut().ensure_paintable_raster_index() {
					let fg = app.fg;
					let tol = app.settings.bucket_tolerance;
					tools::flood_fill(app.doc_mut(), idx, xi, yi, fg, tol);
					app.doc_mut().push_history("Paint Bucket");
					app.status = format!("Filled region with {}.", fg.to_hex());
					request_frame(ui);
				}
				app.drag.active = false;
			}
			ToolKind::MagicWand => {
				let xi = p_doc.0.floor() as i32;
				let yi = p_doc.1.floor() as i32;
				let tol = app.settings.wand_tolerance;
				let op = app.settings.selection_op;
				let feather = app.settings.selection_feather;
				tools::select_magic_wand(app.doc_mut(), xi, yi, tol, op, feather);
				app.status = if app.doc().selection.active {
					"Magic Wand selection created.".into()
				} else {
					"Deselected.".into()
				};
				app.drag.active = false;
				request_frame(ui);
			}
			ToolKind::Brush | ToolKind::Pencil | ToolKind::Eraser | ToolKind::Smudge | ToolKind::DodgeBurn => {
				let layer_idx = if app.doc().active().editing_mask && app.doc().active().mask.is_some() {
					Some(app.doc().active_layer)
				} else {
					app.doc_mut().ensure_paintable_raster_index()
				};
				if let Some(idx) = layer_idx {
					let color = app.fg;
					let settings = app.settings.clone();
					let tool = app.tool;
					app.drag.seed_counter = app.drag.seed_counter.wrapping_add(1);
					let seed = app.drag.seed_counter;
					let mut carry = app.drag.smudge_carry;
					tools::stamp_dab(app.doc_mut(), idx, p_doc.0, p_doc.1, color, &settings, tool, seed, None, &mut carry);
					app.drag.smudge_carry = carry;
					app.doc_mut().dirty = true;
					request_frame(ui);
				}
			}
			ToolKind::CloneStamp => {
				if app.settings.clone_set_source_next || app.settings.clone_source.is_none() {
					app.settings.clone_source = Some(p_doc);
					app.settings.clone_set_source_next = false;
					app.drag.active = false;
					app.status = format!("Clone Stamp source set to ({:.0}, {:.0}). Now drag to paint!", p_doc.0, p_doc.1);
					request_frame(ui);
				} else if let Some(src) = app.settings.clone_source {
					let delta = (src.0 - p_doc.0, src.1 - p_doc.1);
					app.drag.clone_delta = Some(delta);
					if let Some(idx) = app.doc_mut().ensure_paintable_raster_index() {
						let settings = app.settings.clone();
						let fg = app.fg;
						app.drag.seed_counter = app.drag.seed_counter.wrapping_add(1);
						let seed = app.drag.seed_counter;
						let mut carry = None;
						tools::stamp_dab(app.doc_mut(), idx, p_doc.0, p_doc.1, fg, &settings, ToolKind::CloneStamp, seed, Some(delta), &mut carry);
						app.doc_mut().dirty = true;
						request_frame(ui);
					}
				}
			}
			ToolKind::Lasso => {
				app.drag.lasso_points.clear();
				app.drag.lasso_points.push(p_doc);
			}
			ToolKind::Crop => {
				app.drag.crop_rect = Some((p_doc.0, p_doc.1, p_doc.0, p_doc.1));
			}
			ToolKind::Pen => {
				app.drag.pen_points.push(p_doc);
				app.drag.active = false;
				app.status = format!("Pen anchor #{} placed. Press Enter to finish shape, Esc to cancel.", app.drag.pen_points.len());
				request_frame(ui);
			}
			ToolKind::Type => {
				let id = app.doc_mut().alloc_layer_id();
				let td = TypeData {
					text: "New Text".into(),
					x: p_doc.0.clamp(10.0, app.doc().width as f32 - 40.0),
					y: p_doc.1.clamp(24.0, app.doc().height as f32 - 12.0),
					font_index: app.settings.type_font_index,
					size: app.settings.type_size as f32,
					bold: app.settings.type_bold,
					italic: app.settings.type_italic,
					color: app.fg,
					align: TextAlign::Left,
					line_height: 1.2,
				};
				app.doc_mut().add_layer_above_active(Layer::new_type(id, format!("Type {id}"), td), "Add Type Layer");
				app.top_tab = crate::TopDockTab::Properties;
				app.show_right_dock = true;
				app.synced_type_layer_id = None;
				app.drag.active = false;
				app.status = "Placed live Type layer — edit text & font in Properties!".into();
				request_frame(ui);
			}
			_ => {}
		}
	} else if ptr.is_down && app.drag.active {
		match app.tool {
			ToolKind::Hand => {
				let delta = ptr.position - app.drag.last_screen;
				app.doc_mut().pan += delta;
				app.drag.last_screen = ptr.position;
				request_frame(ui);
			}
			ToolKind::Move => {
				let dx = (pos_doc.0 - app.drag.start_doc.0).round() as i32;
				let dy = (pos_doc.1 - app.drag.start_doc.1).round() as i32;
				let orig = app.drag.orig_offset;
				let doc = app.doc_mut();
				let l = doc.active_mut();
				if !l.locked {
					l.offset_x = orig.0 + dx;
					l.offset_y = orig.1 + dy;
					doc.dirty = true;
					request_frame(ui);
				}
			}
			ToolKind::Brush | ToolKind::Pencil | ToolKind::Eraser | ToolKind::Smudge | ToolKind::DodgeBurn | ToolKind::CloneStamp => {
				let layer_idx = app.doc().active_layer;
				let p0 = app.drag.last_doc;
				let color = app.fg;
				let settings = app.settings.clone();
				let tool = app.tool;
				let clone_delta = app.drag.clone_delta;
				let mut seed = app.drag.seed_counter;
				let mut carry = app.drag.smudge_carry;
				tools::paint_stroke_segment(
					app.doc_mut(),
					layer_idx,
					p0,
					pos_doc,
					color,
					&settings,
					tool,
					&mut seed,
					clone_delta,
					&mut carry,
				);
				app.drag.seed_counter = seed;
				app.drag.smudge_carry = carry;
				app.drag.last_doc = pos_doc;
				request_frame(ui);
			}
			ToolKind::Lasso => {
				let last = app.drag.lasso_points.last().copied().unwrap_or(pos_doc);
				let d2 = (pos_doc.0 - last.0).powi(2) + (pos_doc.1 - last.1).powi(2);
				if d2 >= 9.0 {
					app.drag.lasso_points.push(pos_doc);
				}
				app.drag.last_doc = pos_doc;
				request_frame(ui);
			}
			ToolKind::Crop => {
				app.drag.crop_rect = Some((app.drag.start_doc.0, app.drag.start_doc.1, pos_doc.0, pos_doc.1));
				app.drag.last_doc = pos_doc;
				request_frame(ui);
			}
			ToolKind::RectMarquee | ToolKind::EllipseMarquee | ToolKind::Gradient | ToolKind::Shape => {
				app.drag.last_doc = pos_doc;
				request_frame(ui);
			}
			_ => {}
		}
	}

	if ptr.released && app.drag.active {
		app.drag.active = false;
		let end_doc = screen_to_doc(doc_rect, zoom, ptr.release_position);
		let start_doc = app.drag.start_doc;
		match app.tool {
			ToolKind::Move => {
				let l = app.doc().active();
				if (l.offset_x, l.offset_y) != app.drag.orig_offset {
					app.doc_mut().push_history("Move Layer");
					request_frame(ui);
				}
			}
			ToolKind::Brush | ToolKind::Pencil | ToolKind::Eraser | ToolKind::CloneStamp | ToolKind::Smudge | ToolKind::DodgeBurn => {
				let name = app.tool.name();
				app.doc_mut().push_history(name);
				app.drag.smudge_carry = None;
				request_frame(ui);
			}
			ToolKind::RectMarquee => {
				let op = app.settings.selection_op;
				let f = app.settings.selection_feather;
				tools::select_rect(app.doc_mut(), start_doc.0, start_doc.1, end_doc.0, end_doc.1, op, f);
				app.status = if app.doc().selection.active { "Rectangular selection ready.".into() } else { "Deselected.".into() };
				request_frame(ui);
			}
			ToolKind::EllipseMarquee => {
				let op = app.settings.selection_op;
				let f = app.settings.selection_feather;
				tools::select_ellipse(app.doc_mut(), start_doc.0, start_doc.1, end_doc.0, end_doc.1, op, f);
				app.status = if app.doc().selection.active { "Elliptical selection ready.".into() } else { "Deselected.".into() };
				request_frame(ui);
			}
			ToolKind::Lasso => {
				let pts = std::mem::take(&mut app.drag.lasso_points);
				let op = app.settings.selection_op;
				let f = app.settings.selection_feather;
				tools::select_lasso(app.doc_mut(), &pts, op, f);
				app.status = if app.doc().selection.active { "Lasso selection ready.".into() } else { "Deselected.".into() };
				request_frame(ui);
			}
			ToolKind::Gradient => {
				let idx = if app.doc().active().editing_mask && app.doc().active().mask.is_some() {
					Some(app.doc().active_layer)
				} else {
					app.doc_mut().ensure_paintable_raster_index()
				};
				if let Some(i) = idx {
					let fg = app.fg;
					let bg = app.bg;
					let st = app.settings.gradient_style;
					let tr = app.settings.gradient_to_transparent;
					tools::apply_gradient(app.doc_mut(), i, start_doc, end_doc, fg, bg, st, tr);
					app.doc_mut().push_history("Gradient");
					app.status = format!("Applied {} gradient.", st.label());
					request_frame(ui);
				}
			}
			ToolKind::Shape => {
				if (end_doc.0 - start_doc.0).abs() >= 3.0 || (end_doc.1 - start_doc.1).abs() >= 3.0 {
					let fg = app.fg;
					let bg = app.bg;
					let settings = app.settings.clone();
					tools::create_shape_layer(app.doc_mut(), start_doc.0, start_doc.1, end_doc.0, end_doc.1, fg, bg, &settings);
					app.status = format!("Created {} Shape layer.", settings.shape_kind.label());
					request_frame(ui);
				}
			}
			ToolKind::Crop => {
				app.status = "Press Enter (or Apply Crop in options bar) to crop, Esc to cancel.".into();
				request_frame(ui);
			}
			_ => {}
		}
	}
}

// ------------------------------------------------------------------ 3. Interactive HSV Color Picker

pub fn draw_color_picker(ui: &mut Ui, app: &mut App, area: DrawingArea<'_>) {
	let w = area.size.x;
	let h = area.size.y;
	let ptr = area.pointer;

	let hue_w = 20.0f32;
	let gap = 8.0f32;
	let sv_rect = Rect(0.0, 0.0, (w - hue_w - gap).max(40.0), h);
	let hue_rect = Rect(sv_rect.w + gap, 0.0, hue_w, h);

	if ptr.cancelled || ptr.released {
		app.cp_drag.dragging_sv = false;
		app.cp_drag.dragging_hue = false;
	}
	if ptr.pressed {
		if sv_rect.contains(ptr.press_position) {
			app.cp_drag.dragging_sv = true;
		} else if hue_rect.contains(ptr.press_position) {
			app.cp_drag.dragging_hue = true;
		}
	}
	if ptr.pressed || ptr.is_down {
		if app.cp_drag.dragging_sv {
			let s = ((ptr.position.x - sv_rect.x) / sv_rect.w.max(1.0)).clamp(0.0, 1.0);
			let v = (1.0 - (ptr.position.y - sv_rect.y) / sv_rect.h.max(1.0)).clamp(0.0, 1.0);
			let hue = app.hsv.0;
			app.set_fg_hsv(hue, s, v);
			request_frame(ui);
		} else if app.cp_drag.dragging_hue {
			let new_h = (((ptr.position.y - hue_rect.y) / hue_rect.h.max(1.0)).clamp(0.0, 0.999)) * 360.0;
			let (_, s, v) = app.hsv;
			app.set_fg_hsv(new_h, s, v);
			request_frame(ui);
		}
	}

	// Draw SV Square (horizontal white -> pure hue, then vertical transparent -> black)
	let pure_hue = hsv_to_rgba8(app.hsv.0, 1.0, 1.0).to_color();
	let mut sv_path = Path::new();
	sv_path.rounded_rectangle(sv_rect, 4.0);
	let g_sat = Gradient::linear(Vec2(sv_rect.x, sv_rect.y), Vec2(sv_rect.x + sv_rect.w, sv_rect.y))
		.add_stop(0.0, hex(0xFFFFFFFF))
		.add_stop(1.0, pure_hue);
	fill_path(ui, &sv_path, &g_sat);

	let g_val = Gradient::linear(Vec2(sv_rect.x, sv_rect.y), Vec2(sv_rect.x, sv_rect.y + sv_rect.h))
		.add_stop(0.0, rgba(0, 0, 0, 0.0))
		.add_stop(1.0, hex(0x000000FF));
	fill_path(ui, &sv_path, &g_val);
	stroke_path(ui, &sv_path, solid_stroke(1.0), hex(0x4A4C55FF));

	// SV cursor ring
	let sx = sv_rect.x + app.hsv.1 * sv_rect.w;
	let sy = sv_rect.y + (1.0 - app.hsv.2) * sv_rect.h;
	let mut ring = Path::new();
	ring.circle(Vec2(sx, sy), 6.0);
	stroke_path(ui, &ring, solid_stroke(2.2), hex(0x000000CC));
	stroke_path(ui, &ring, solid_stroke(1.3), hex(0xFFFFFFFF));

	// Hue Rainbow Bar
	let mut hue_path = Path::new();
	hue_path.rounded_rectangle(hue_rect, 4.0);
	let g_hue = Gradient::linear(Vec2(hue_rect.x, hue_rect.y), Vec2(hue_rect.x, hue_rect.y + hue_rect.h))
		.add_stop(0.0, rgb(255, 0, 0))
		.add_stop(1.0 / 6.0, rgb(255, 255, 0))
		.add_stop(2.0 / 6.0, rgb(0, 255, 0))
		.add_stop(3.0 / 6.0, rgb(0, 255, 255))
		.add_stop(4.0 / 6.0, rgb(0, 0, 255))
		.add_stop(5.0 / 6.0, rgb(255, 0, 255))
		.add_stop(1.0, rgb(255, 0, 0));
	fill_path(ui, &hue_path, &g_hue);
	stroke_path(ui, &hue_path, solid_stroke(1.0), hex(0x4A4C55FF));

	// Hue thumb indicator
	let hy = hue_rect.y + (app.hsv.0 / 360.0) * hue_rect.h;
	draw_rectangle(ui, Rectangle {
		bounds: Rect(hue_rect.x - 1.5, hy - 3.0, hue_rect.w + 3.0, 6.0),
		fill: rgba(255, 255, 255, 0.25),
		border: hex(0xFFFFFFFF),
		border_width: 1.5,
		rounding: 2.0,
		..Rectangle::default()
	});
}

// ------------------------------------------------------------------ 4. Interactive Curves Editor over Live Histogram

pub fn draw_curves_graph(ui: &mut Ui, app: &mut App, area: DrawingArea<'_>) {
	let w = area.size.x;
	let h = area.size.y;
	let ptr = area.pointer;
	let pad = 6.0f32;
	let box_r = Rect(pad, pad, (w - pad * 2.0).max(20.0), (h - pad * 2.0).max(20.0));

	// Background & clip
	draw_rectangle(ui, Rectangle {
		bounds: Rect(0.0, 0.0, w, h),
		fill: hex(0x18181CFF),
		border: hex(0x3E3F47FF),
		border_width: 1.0,
		rounding: 5.0,
		..Rectangle::default()
	});

	let mut clip = Path::new();
	clip.rectangle(box_r);
	begin_clip(ui, &clip);

	// Live histogram backdrop inside Curves graph (signature PhotoCraft look!)
	let hist = &app.doc().histogram;
	draw_hist_channel_fill(ui, &hist.luma, hist.max_count, box_r, rgba(160, 165, 178, 0.24));

	// 4x4 grid + diagonal baseline
	for k in 1..4 {
		let f = k as f32 * 0.25;
		draw_line(ui, Line {
			start: Vec2(box_r.x + box_r.w * f, box_r.y),
			end: Vec2(box_r.x + box_r.w * f, box_r.y + box_r.h),
			color: rgba(255, 255, 255, 0.09),
			width: 1.0,
			..Line::default()
		});
		draw_line(ui, Line {
			start: Vec2(box_r.x, box_r.y + box_r.h * f),
			end: Vec2(box_r.x + box_r.w, box_r.y + box_r.h * f),
			color: rgba(255, 255, 255, 0.09),
			width: 1.0,
			..Line::default()
		});
	}
	draw_line(ui, Line {
		start: Vec2(box_r.x, box_r.y + box_r.h),
		end: Vec2(box_r.x + box_r.w, box_r.y),
		color: rgba(255, 255, 255, 0.2),
		width: 1.0,
		dash_style: DashStyle::Dashed,
		..Line::default()
	});

	// Interactive control point editing
	if ptr.cancelled || ptr.released {
		if app.curves_dragging_pt.is_some() {
			app.curves_dragging_pt = None;
			app.doc_mut().push_history("Edit Curves");
		}
	}

	let mut dragging_pt = app.curves_dragging_pt;
	let doc = app.doc_mut();
	let active = doc.active_mut();
	let mut curve_dirty = false;

	if let LayerKind::Adjustment(Adjustment::Curves { channel, rgb, red, green, blue, selected_point }) = &mut active.kind {
		let ch = *channel;
		let pts = match ch {
			CurveChannel::Rgb => rgb,
			CurveChannel::Red => red,
			CurveChannel::Green => green,
			CurveChannel::Blue => blue,
		};

		if ptr.pressed && box_r.contains(ptr.press_position) {
			let nx = ((ptr.press_position.x - box_r.x) / box_r.w).clamp(0.0, 1.0);
			let ny = (1.0 - (ptr.press_position.y - box_r.y) / box_r.h).clamp(0.0, 1.0);
			// Hit-test existing point
			let mut hit = None;
			let mut best = 14.0 * 14.0;
			for (i, &(px, py)) in pts.iter().enumerate() {
				let sx = box_r.x + px * box_r.w;
				let sy = box_r.y + (1.0 - py) * box_r.h;
				let d2 = (sx - ptr.press_position.x).powi(2) + (sy - ptr.press_position.y).powi(2);
				if d2 <= best {
					best = d2;
					hit = Some(i);
				}
			}
			if let Some(idx) = hit {
				*selected_point = Some(idx);
				dragging_pt = Some(idx);
			} else if pts.len() < 12 {
				pts.push((nx, ny));
				pts.sort_by(|a, b| a.0.total_cmp(&b.0));
				let idx = pts.iter().position(|&(x, y)| (x - nx).abs() < 1e-4 && (y - ny).abs() < 1e-4).unwrap_or(0);
				*selected_point = Some(idx);
				dragging_pt = Some(idx);
				curve_dirty = true;
			}
			request_frame(ui);
		}

		if ptr.is_down {
			if let Some(idx) = dragging_pt {
				if idx < pts.len() {
					let ny = (1.0 - (ptr.position.y - box_r.y) / box_r.h).clamp(0.0, 1.0);
					let mut nx = ((ptr.position.x - box_r.x) / box_r.w).clamp(0.0, 1.0);
					// Keep endpoints ordered cleanly
					if idx == 0 {
						nx = nx.min(pts.get(1).map(|p| p.0 - 0.02).unwrap_or(0.5)).max(0.0);
					} else if idx + 1 == pts.len() {
						nx = nx.max(pts[idx - 1].0 + 0.02).min(1.0);
					} else {
						nx = nx.clamp(pts[idx - 1].0 + 0.02, pts[idx + 1].0 - 0.02);
					}
					pts[idx] = (nx, ny);
					curve_dirty = true;
					request_frame(ui);
				}
			}
		}

		// Render smooth spline curve from LUT
		let lut = eval_curve_lut(pts);
		let stroke_col = match ch {
			CurveChannel::Rgb => hex(0xF3F4F6FF),
			CurveChannel::Red => hex(0xF87171FF),
			CurveChannel::Green => hex(0x4ADE80FF),
			CurveChannel::Blue => hex(0x60A5FAFF),
		};
		let mut cpath = Path::new();
		for i in (0..256).step_by(2) {
			let x = box_r.x + (i as f32 / 255.0) * box_r.w;
			let y = box_r.y + (1.0 - lut[i] as f32 / 255.0) * box_r.h;
			if i == 0 {
				cpath.move_to(Vec2(x, y));
			} else {
				cpath.line_to(Vec2(x, y));
			}
		}
		stroke_path(ui, &cpath, solid_stroke(1.8), stroke_col);

		// Render anchor squares
		for (i, &(px, py)) in pts.iter().enumerate() {
			let sx = box_r.x + px * box_r.w;
			let sy = box_r.y + (1.0 - py) * box_r.h;
			let sel = *selected_point == Some(i);
			draw_rectangle(ui, Rectangle {
				bounds: Rect(sx - 4.0, sy - 4.0, 8.0, 8.0),
				fill: if sel { hex(0x2F7BF5FF) } else { hex(0x18181CFF) },
				border: hex(0xFFFFFFFF),
				border_width: 1.5,
				rounding: 1.5,
				..Rectangle::default()
			});
		}
	}

	if curve_dirty {
		doc.dirty = true;
	}
	app.curves_dragging_pt = dragging_pt;

	end_clip(ui);
}

// ------------------------------------------------------------------ 5. Interactive Levels Histogram

pub fn draw_levels_graph(ui: &mut Ui, app: &mut App, area: DrawingArea<'_>) {
	let w = area.size.x;
	let h = area.size.y;
	let ptr = area.pointer;
	let box_r = Rect(4.0, 4.0, (w - 8.0).max(20.0), (h - 18.0).max(20.0));

	draw_rectangle(ui, Rectangle {
		bounds: Rect(0.0, 0.0, w, h),
		fill: hex(0x18181CFF),
		border: hex(0x3E3F47FF),
		border_width: 1.0,
		rounding: 5.0,
		..Rectangle::default()
	});

	let hist = &app.doc().histogram;
	draw_hist_channel_fill(ui, &hist.luma, hist.max_count, box_r, rgba(210, 214, 224, 0.72));

	// Allow direct click/drag on the bottom triangle strip to adjust black/white points!
	let mut levels_dirty = false;
	if ptr.pressed || ptr.is_down {
		if ptr.position.y >= box_r.y + box_r.h - 14.0 {
			let v = (((ptr.position.x - box_r.x) / box_r.w).clamp(0.0, 1.0) * 255.0).round() as i32;
			if let LayerKind::Adjustment(Adjustment::Levels { in_black, in_white, .. }) = &mut app.doc_mut().active_mut().kind {
				let d_black = (v - *in_black).abs();
				let d_white = (v - *in_white).abs();
				if d_black <= d_white {
					*in_black = v.min(*in_white - 4).max(0);
				} else {
					*in_white = v.max(*in_black + 4).min(255);
				}
				levels_dirty = true;
				request_frame(ui);
			}
		}
	}
	if levels_dirty {
		app.doc_mut().dirty = true;
	}

	if let LayerKind::Adjustment(Adjustment::Levels { in_black, gamma, in_white, .. }) = &app.doc().active().kind {
		let bx = box_r.x + (*in_black as f32 / 255.0) * box_r.w;
		let wx = box_r.x + (*in_white as f32 / 255.0) * box_r.w;
		let mid_t = (1.0 / gamma.clamp(0.1, 9.99)).clamp(0.05, 0.95);
		let gx = bx + (wx - bx) * (1.0 - mid_t * 0.5).clamp(0.05, 0.95);
		let ty = box_r.y + box_r.h + 1.0;

		for (x, fill) in [(bx, hex(0x101014FF)), (gx, hex(0x90949EFF)), (wx, hex(0xFFFFFFFF))] {
			let mut tri = Path::new();
			tri.polygon(&[Vec2(x, ty), Vec2(x - 5.0, ty + 9.0), Vec2(x + 5.0, ty + 9.0)]);
			fill_path(ui, &tri, fill);
			stroke_path(ui, &tri, solid_stroke(1.0), hex(0xD0D4DCFF));
		}
	}
}

// ------------------------------------------------------------------ 6. Live RGB / Luminosity Histogram

pub fn draw_histogram(ui: &mut Ui, app: &mut App, area: DrawingArea<'_>) {
	let w = area.size.x;
	let h = area.size.y;
	let box_r = Rect(4.0, 4.0, (w - 8.0).max(20.0), (h - 8.0).max(20.0));

	draw_rectangle(ui, Rectangle {
		bounds: Rect(0.0, 0.0, w, h),
		fill: hex(0x18181CFF),
		border: hex(0x3E3F47FF),
		border_width: 1.0,
		rounding: 5.0,
		..Rectangle::default()
	});

	let hist = &app.doc().histogram;
	match app.hist_channel {
		crate::HistChannel::Rgb => {
			draw_hist_channel_fill(ui, &hist.r, hist.max_count, box_r, rgba(239, 68, 68, 0.45));
			draw_hist_channel_fill(ui, &hist.g, hist.max_count, box_r, rgba(34, 197, 94, 0.45));
			draw_hist_channel_fill(ui, &hist.b, hist.max_count, box_r, rgba(59, 130, 246, 0.45));
			draw_hist_channel_fill(ui, &hist.luma, hist.max_count, box_r, rgba(226, 232, 240, 0.35));
		}
		crate::HistChannel::Red => draw_hist_channel_fill(ui, &hist.r, hist.max_count, box_r, rgba(239, 68, 68, 0.85)),
		crate::HistChannel::Green => draw_hist_channel_fill(ui, &hist.g, hist.max_count, box_r, rgba(34, 197, 94, 0.85)),
		crate::HistChannel::Blue => draw_hist_channel_fill(ui, &hist.b, hist.max_count, box_r, rgba(59, 130, 246, 0.85)),
		crate::HistChannel::Luma => draw_hist_channel_fill(ui, &hist.luma, hist.max_count, box_r, rgba(215, 220, 230, 0.82)),
	}
}

fn draw_hist_channel_fill(ui: &mut Ui, bins: &[u32; 256], max_count: u32, r: Rect, color: Color) {
	let max_v = (max_count.max(1) as f32).sqrt();
	let mut p = Path::new();
	p.move_to(Vec2(r.x, r.y + r.h));
	for i in (0..256).step_by(2) {
		let v = (bins[i].max(bins[i + 1]) as f32).sqrt() / max_v;
		let x = r.x + (i as f32 / 254.0) * r.w;
		let y = r.y + r.h - (v.clamp(0.0, 1.0) * r.h * 0.94);
		p.line_to(Vec2(x, y));
	}
	p.line_to(Vec2(r.x + r.w, r.y + r.h));
	p.close();
	fill_path(ui, &p, color);
}
