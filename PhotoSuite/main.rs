//! PhotoCraft for Aqua Browser — Pure-Rust, zero-dependency, studio-grade image editor.
//!
//! Features:
//! - Multi-document tabs, full layer stack (Raster, Adjustment, Vector Shape, Live TrueType Type)
//! - 17 Photoshop blend modes, Clipping Masks, editable Pixel Layer Masks, Layer Styles (fx: Drop Shadow,
//!   Outer Glow, Inner Shadow, Stroke, Color Overlay)
//! - 13 non-destructive Adjustment Layers including interactive Curves over live Histogram & Levels
//! - 20 interactive tools (Move, Rect/Ellipse Marquee, Lasso, Magic Wand, Crop, Eyedropper, Brush with 8 presets,
//!   Pencil, Eraser, Clone Stamp, Paint Bucket, Gradient, Smudge, Dodge/Burn, Pen, Type, Shape, Hand, Zoom)
//! - 16 real-time selection-aware Filters with live canvas preview & A/B compare
//! - Pure-Rust PNG/BMP/QOI/TGA/PPM import (File > Open or Drag & Drop) and SVG/PNG/PPM export
//! - Full clickable History stack with Undo/Redo, Rulers, Pixel Grid, Guides, and Live RGB/Luma Histogram

#[path = "../../sdk/aqua.rs"]
mod aqua;

mod canvas_draw;
mod codecs;
mod color;
mod compositor;
mod document;
mod filters;
mod tools;
mod ui_panels;

use aqua::*;
use color::{Rgba8, hsv_to_rgba8, rgb_to_hsv};
use document::{Document, Layer, LayerKind, NewDocBackground};
use filters::FilterKind;
use tools::{ToolKind, ToolSettings};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TopDockTab {
	#[default]
	Properties,
	Adjustments,
	Color,
	Histogram,
	History,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BottomDockTab {
	#[default]
	Layers,
	Brushes,
	Filters,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HistChannel {
	#[default]
	Rgb,
	Red,
	Green,
	Blue,
	Luma,
}

impl HistChannel {
	pub const ALL: [Self; 5] = [Self::Rgb, Self::Red, Self::Green, Self::Blue, Self::Luma];
	pub fn label(self) -> &'static str {
		match self {
			Self::Rgb => "RGB",
			Self::Red => "Red",
			Self::Green => "Green",
			Self::Blue => "Blue",
			Self::Luma => "Luma",
		}
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FxSection {
	DropShadow,
	OuterGlow,
	InnerShadow,
	Stroke,
	ColorOverlay,
}

#[derive(Clone, Debug)]
pub enum ActiveDialog {
	None,
	NewDoc {
		width: i32,
		height: i32,
		bg: NewDocBackground,
	},
	ImageSize {
		width: i32,
		height: i32,
		keep_aspect: bool,
	},
	LayerStyle {
		section: FxSection,
		backup: document::LayerStyle,
	},
	Filter {
		kind: FilterKind,
		param1: i32,
		param2: i32,
		preview: bool,
		layer_idx: usize,
	},
	Export,
	Shortcuts,
}

impl Default for ActiveDialog {
	fn default() -> Self {
		Self::None
	}
}

#[derive(Clone, Debug, Default)]
pub struct CanvasInteraction {
	pub active: bool,
	pub start_doc: (f32, f32),
	pub last_doc: (f32, f32),
	pub last_screen: Vec2,
	pub orig_offset: (i32, i32),
	pub lasso_points: Vec<(f32, f32)>,
	pub clone_delta: Option<(f32, f32)>,
	pub smudge_carry: Option<[f32; 4]>,
	pub crop_rect: Option<(f32, f32, f32, f32)>, // x0, y0, x1, y1 in doc space
	pub pen_points: Vec<(f32, f32)>,
	pub seed_counter: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ColorPickerDrag {
	pub dragging_sv: bool,
	pub dragging_hue: bool,
}

pub struct App {
	pub initialized: bool,
	pub docs: Vec<Document>,
	pub active_doc: usize,
	pub next_doc_id: u32,

	pub tool: ToolKind,
	pub settings: ToolSettings,

	pub fg: Rgba8,
	pub bg: Rgba8,
	pub hsv: (f32, f32, f32), // synced with fg

	pub top_tab: TopDockTab,
	pub bottom_tab: BottomDockTab,
	pub hist_channel: HistChannel,
	pub dialog: ActiveDialog,

	pub show_rulers: bool,
	pub show_grid: bool,
	pub show_guides: bool,
	pub show_right_dock: bool,

	pub cursor_doc: Option<(i32, i32)>,
	pub cursor_sample: Option<Rgba8>,
	pub hovered_tool: Option<ToolKind>,
	pub canvas_size: Vec2,

	pub drag: CanvasInteraction,
	pub cp_drag: ColorPickerDrag,
	pub curves_dragging_pt: Option<usize>,

	pub pending_export_buf: Option<TextBufferId>,
	pub synced_type_layer_id: Option<u32>,
	pub synced_layer_name_id: Option<u32>,
	pub status: String,
}

impl Default for App {
	fn default() -> Self {
		let fg = Rgba8::rgb(47, 123, 245);
		let hsv = rgb_to_hsv(fg.r as f32 / 255.0, fg.g as f32 / 255.0, fg.b as f32 / 255.0);
		Self {
			initialized: false,
			docs: Vec::new(),
			active_doc: 0,
			next_doc_id: 1,

			tool: ToolKind::Brush,
			settings: ToolSettings::default(),

			fg,
			bg: Rgba8::WHITE,
			hsv,

			top_tab: TopDockTab::Properties,
			bottom_tab: BottomDockTab::Layers,
			hist_channel: HistChannel::Rgb,
			dialog: ActiveDialog::None,

			show_rulers: true,
			show_grid: false,
			show_guides: true,
			show_right_dock: true,

			cursor_doc: None,
			cursor_sample: None,
			hovered_tool: None,
			canvas_size: Vec2(800.0, 600.0),

			drag: CanvasInteraction::default(),
			cp_drag: ColorPickerDrag::default(),
			curves_dragging_pt: None,

			pending_export_buf: None,
			synced_type_layer_id: None,
			synced_layer_name_id: None,
			status: "Ready — legacy-big-t.png loaded. Paint, add filters/adjustments, or File > Open (Ctrl+O).".into(),
		}
	}
}

impl App {
	pub fn ensure_init(&mut self) {
		if !self.initialized {
			self.initialized = true;
			let id = self.next_doc_id;
			self.next_doc_id += 1;
			self.docs.push(Document::new_default_picture(id));
			self.active_doc = 0;
		}
	}

	pub fn doc(&self) -> &Document {
		let idx = self.active_doc.min(self.docs.len().saturating_sub(1));
		&self.docs[idx]
	}

	pub fn doc_mut(&mut self) -> &mut Document {
		let idx = self.active_doc.min(self.docs.len().saturating_sub(1));
		self.active_doc = idx;
		&mut self.docs[idx]
	}

	pub fn set_fg(&mut self, c: Rgba8) {
		self.fg = c;
		self.hsv = rgb_to_hsv(c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0);
	}

	pub fn set_fg_hsv(&mut self, h: f32, s: f32, v: f32) {
		self.hsv = (h.rem_euclid(360.0), s.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
		self.fg = hsv_to_rgba8(self.hsv.0, self.hsv.1, self.hsv.2);
	}

	pub fn swap_fg_bg(&mut self) {
		std::mem::swap(&mut self.fg, &mut self.bg);
		self.hsv = rgb_to_hsv(self.fg.r as f32 / 255.0, self.fg.g as f32 / 255.0, self.fg.b as f32 / 255.0);
	}

	pub fn reset_fg_bg(&mut self) {
		self.set_fg(Rgba8::BLACK);
		self.bg = Rgba8::WHITE;
	}

	pub fn create_blank_doc(&mut self, width: u32, height: u32, bg: NewDocBackground) {
		let id = self.next_doc_id;
		self.next_doc_id += 1;
		let name = format!("untitled-{id}.pcraft");
		self.docs.push(Document::new_blank(id, name, width, height, bg));
		self.active_doc = self.docs.len() - 1;
		self.fit_canvas_zoom();
		self.status = format!("Created new {width} × {height} document.");
	}

	pub fn create_demo_doc(&mut self) {
		let id = self.next_doc_id;
		self.next_doc_id += 1;
		self.docs.push(Document::new_demo(id));
		self.active_doc = self.docs.len() - 1;
		self.fit_canvas_zoom();
		self.status = "Opened Alpine Horizon showcase document.".into();
	}

	pub fn close_doc(&mut self, ui: &mut Ui, idx: usize) {
		if self.docs.len() <= 1 {
			self.status = "Cannot close the last open document.".into();
			return;
		}
		if idx < self.docs.len() {
			if let Some(img) = self.docs[idx].composite_image.take() {
				release_image(ui, img);
			}
			self.docs.remove(idx);
			if self.active_doc >= self.docs.len() {
				self.active_doc = self.docs.len() - 1;
			}
			self.dialog = ActiveDialog::None;
		}
	}

	pub fn fit_canvas_zoom(&mut self) {
		let avail_w = (self.canvas_size.x - 64.0).max(200.0);
		let avail_h = (self.canvas_size.y - 64.0).max(200.0);
		let doc = self.doc_mut();
		let zx = avail_w / doc.width.max(1) as f32;
		let zy = avail_h / doc.height.max(1) as f32;
		doc.zoom = zx.min(zy).clamp(0.15, 4.0);
		doc.pan = Vec2::ZERO;
	}

	pub fn open_filter_dialog(&mut self, kind: FilterKind) {
		self.cancel_live_filter();
		let Some(layer_idx) = self.doc_mut().ensure_paintable_raster_index() else {
			self.status = "Select or unlock a raster layer to apply filters.".into();
			return;
		};
		let backup = if let LayerKind::Raster { pixels } = &self.doc().layers[layer_idx].kind {
			pixels.clone()
		} else {
			return;
		};
		self.doc_mut().live_filter_backup = Some((layer_idx, backup));
		let (_, _, _, def1) = kind.param1_meta();
		let def2 = kind.param2_meta().map(|m| m.3).unwrap_or(0);
		self.dialog = ActiveDialog::Filter {
			kind,
			param1: def1,
			param2: def2,
			preview: true,
			layer_idx,
		};
		self.refresh_live_filter_preview();
		self.status = format!("Previewing {}…", kind.label());
	}

	pub fn refresh_live_filter_preview(&mut self) {
		let ActiveDialog::Filter { kind, param1, param2, preview, layer_idx } = self.dialog else { return; };
		let fg = self.fg;
		let bg = self.bg;
		let doc = self.doc_mut();
		let Some((b_idx, ref backup)) = doc.live_filter_backup else { return; };
		if b_idx != layer_idx { return; }
		let w = doc.width;
		let h = doc.height;
		let sel = doc.selection.clone();
		if let Some(Layer { kind: LayerKind::Raster { pixels }, .. }) = doc.layers.get_mut(layer_idx) {
			if preview {
				filters::apply_filter(kind, backup, pixels, w, h, param1, param2, &sel, fg, bg);
			} else {
				pixels.copy_from_slice(backup);
			}
			doc.dirty = true;
		}
	}

	pub fn commit_live_filter(&mut self) {
		let label = if let ActiveDialog::Filter { kind, .. } = self.dialog {
			format!("Filter: {}", kind.label())
		} else {
			return;
		};
		// Ensure preview is applied before committing
		if let ActiveDialog::Filter { preview: ref mut p, .. } = self.dialog {
			if !*p {
				*p = true;
				self.refresh_live_filter_preview();
			}
		}
		self.doc_mut().live_filter_backup = None;
		self.doc_mut().push_history(&label);
		self.dialog = ActiveDialog::None;
		self.status = format!("Applied {label}.");
	}

	pub fn cancel_live_filter(&mut self) {
		let doc = self.doc_mut();
		if let Some((idx, backup)) = doc.live_filter_backup.take() {
			if let Some(Layer { kind: LayerKind::Raster { pixels }, .. }) = doc.layers.get_mut(idx) {
				*pixels = backup;
				doc.dirty = true;
			}
		}
		if matches!(self.dialog, ActiveDialog::Filter { .. }) {
			self.dialog = ActiveDialog::None;
			self.status = "Filter cancelled.".into();
		}
	}

	pub fn open_layer_style_dialog(&mut self, section: FxSection) {
		let backup = self.doc().active().style.clone();
		self.dialog = ActiveDialog::LayerStyle { section, backup };
	}

	pub fn sync_composite(&mut self, ui: &mut Ui) {
		let doc = self.doc_mut();
		let still_working = compositor::step_composite_document(doc);
		if doc.composite_ready_to_upload || (doc.composite_image.is_none() && !still_working) {
			doc.composite_ready_to_upload = false;
			let img = upload_pixels(ui, doc.width, doc.height, &doc.composite);
			if let Some(old) = doc.composite_image.replace(img) {
				release_image(ui, old);
			}
		}
		if still_working {
			request_frame(ui);
		}
	}

	pub fn save_text_export(&mut self, ui: &mut Ui, content: String, label: &str) {
		if let Some(old) = self.pending_export_buf.take() {
			close_text_buffer(ui, old);
		}
		let buf = new_text_buffer(ui, &content);
		self.pending_export_buf = Some(buf);
		save_text_as(ui, buf);
		self.status = format!("Choose destination to save {label}…");
	}
}

fn on_file_event(ui: &mut Ui, app: &mut App, event: FileEvent) {
	app.ensure_init();
	match event {
		FileEvent::Picked(file) | FileEvent::Dropped(file) => {
			let name = file_name(ui, file);
			let size = file_size(ui, file);
			if size == 0 || size > 48 * 1024 * 1024 {
				app.status = format!("Could not read '{name}' (invalid or > 48 MB).");
				return;
			}
			let mut bytes = vec![0u8; size as usize];
			let mut offset = 0u64;
			while (offset as usize) < bytes.len() {
				let n = read_file(ui, file, offset, &mut bytes[offset as usize..]);
				if n == 0 {
					break;
				}
				offset += n as u64;
			}
			bytes.truncate(offset as usize);

			match codecs::decode_image(&bytes, &name) {
				Ok(img) => {
					let img = codecs::cap_dimensions(img, 800);
					let id = app.next_doc_id;
					app.next_doc_id += 1;
					let mut doc = Document::new_blank(id, name.clone(), img.width, img.height, NewDocBackground::Transparent);
					doc.layers[0].kind = LayerKind::Raster { pixels: img.rgba };
					doc.layers[0].name = "Background".into();
					doc.history.clear();
					doc.push_history(format!("Open {name}"));
					doc.modified = false;
					doc.dirty = true;
					app.docs.push(doc);
					app.active_doc = app.docs.len() - 1;
					app.fit_canvas_zoom();
					app.status = format!("Opened '{name}' ({} × {} px).", img.width, img.height);
					request_frame(ui);
				}
				Err(err) => {
					app.status = format!("Open failed for '{name}': {err}");
					warn(&app.status);
				}
			}
		}
		FileEvent::SavedAs { name, .. } => {
			app.status = format!("Exported '{name}' successfully!");
			if let Some(buf) = app.pending_export_buf.take() {
				close_text_buffer(ui, buf);
			}
		}
		FileEvent::Saved { .. } => {
			app.status = "Saved file.".into();
		}
		FileEvent::Failed { message, .. } => {
			app.status = format!("File error: {message}");
		}
		FileEvent::Cancelled | FileEvent::TextRead { .. } | FileEvent::Untitled(_) => {}
	}
}

fn handle_keyboard(ui: &mut Ui, app: &mut App, consumed_shortcut: bool) {
	if consumed_shortcut {
		return;
	}
	// Only process single-key shortcuts when no text input is being edited.
	let typing_text = matches!(app.doc().active().kind, LayerKind::Type(_))
		&& app.top_tab == TopDockTab::Properties;
	if typing_text || !matches!(app.dialog, ActiveDialog::None) {
		if is_key_pressed(ui, Key::Escape) {
			app.cancel_live_filter();
			app.dialog = ActiveDialog::None;
		}
		return;
	}

	if is_key_pressed(ui, Key::V) { app.tool = ToolKind::Move; }
	if is_key_pressed(ui, Key::M) {
		app.tool = if app.tool == ToolKind::RectMarquee { ToolKind::EllipseMarquee } else { ToolKind::RectMarquee };
	}
	if is_key_pressed(ui, Key::L) { app.tool = ToolKind::Lasso; }
	if is_key_pressed(ui, Key::W) { app.tool = ToolKind::MagicWand; }
	if is_key_pressed(ui, Key::C) { app.tool = ToolKind::Crop; }
	if is_key_pressed(ui, Key::I) { app.tool = ToolKind::Eyedropper; }
	if is_key_pressed(ui, Key::B) { app.tool = ToolKind::Brush; }
	if is_key_pressed(ui, Key::N) { app.tool = ToolKind::Pencil; }
	if is_key_pressed(ui, Key::E) { app.tool = ToolKind::Eraser; }
	if is_key_pressed(ui, Key::S) { app.tool = ToolKind::CloneStamp; }
	if is_key_pressed(ui, Key::G) { app.tool = ToolKind::PaintBucket; }
	if is_key_pressed(ui, Key::K) { app.tool = ToolKind::Gradient; }
	if is_key_pressed(ui, Key::R) { app.tool = ToolKind::Smudge; }
	if is_key_pressed(ui, Key::O) { app.tool = ToolKind::DodgeBurn; }
	if is_key_pressed(ui, Key::P) { app.tool = ToolKind::Pen; }
	if is_key_pressed(ui, Key::T) { app.tool = ToolKind::Type; }
	if is_key_pressed(ui, Key::U) { app.tool = ToolKind::Shape; }
	if is_key_pressed(ui, Key::H) { app.tool = ToolKind::Hand; }
	if is_key_pressed(ui, Key::Z) { app.tool = ToolKind::Zoom; }

	if is_key_pressed(ui, Key::X) { app.swap_fg_bg(); }
	if is_key_pressed(ui, Key::D) { app.reset_fg_bg(); }

	if is_key_pressed(ui, Key::Plus) {
		let z = app.doc().zoom;
		app.doc_mut().zoom = (z * 1.25).min(16.0);
	}
	if is_key_pressed(ui, Key::Minus) {
		let z = app.doc().zoom;
		app.doc_mut().zoom = (z / 1.25).max(0.15);
	}
	if is_key_pressed(ui, Key::Digit0) {
		app.fit_canvas_zoom();
	}
	if is_key_pressed(ui, Key::Digit1) {
		app.doc_mut().zoom = 1.0;
		app.doc_mut().pan = Vec2::ZERO;
	}
	if is_key_pressed(ui, Key::Delete) || is_key_pressed(ui, Key::Backspace) {
		if app.doc().selection.active {
			tools::clear_selection_pixels(app.doc_mut());
			app.status = "Cleared selected pixels.".into();
		}
	}
	if is_key_pressed(ui, Key::Escape) {
		if app.drag.crop_rect.is_some() {
			app.drag.crop_rect = None;
			app.status = "Crop cancelled.".into();
		} else if !app.drag.pen_points.is_empty() {
			app.drag.pen_points.clear();
			app.status = "Pen path cancelled.".into();
		} else if app.doc().selection.active {
			app.doc_mut().selection.clear();
			app.status = "Deselected.".into();
		}
	}
	if is_key_pressed(ui, Key::Enter) {
		if let Some((x0, y0, x1, y1)) = app.drag.crop_rect.take() {
			let lx = x0.min(x1).max(0.0) as u32;
			let ly = y0.min(y1).max(0.0) as u32;
			let rx = x0.max(x1).max(8.0) as u32;
			let ry = y0.max(y1).max(8.0) as u32;
			tools::crop_document(app.doc_mut(), lx, ly, rx, ry);
			app.fit_canvas_zoom();
			app.status = "Cropped document.".into();
		} else if app.drag.pen_points.len() >= 2 {
			let pts = std::mem::take(&mut app.drag.pen_points);
			let id = app.doc_mut().alloc_layer_id();
			let shape = document::ShapeData {
				kind: document::ShapeKind::CustomPath,
				x: 0.0,
				y: 0.0,
				w: app.doc().width as f32,
				h: app.doc().height as f32,
				corner_radius: 0.0,
				sides: 4,
				fill_enabled: app.settings.shape_fill_enabled,
				fill_color: app.fg,
				gradient_enabled: false,
				gradient_end: app.bg,
				stroke_enabled: app.settings.shape_stroke_enabled,
				stroke_color: app.bg,
				stroke_width: app.settings.shape_stroke_width.max(1) as f32,
				points: pts,
				closed: true,
			};
			app.doc_mut().add_layer_above_active(Layer::new_shape(id, format!("Path {id}"), shape), "Pen Path");
			app.status = "Committed Pen path as Shape layer.".into();
		}
	}
}

fn show(ui: &mut Ui, app: &mut App) {
	let just_initialized = !app.initialized;
	app.ensure_init();
	if just_initialized {
		// Split initial demo generation (frame 1) and first full composite (frame 2)
		// to stay well within Aqua's per-frame WebAssembly fuel budget!
		request_frame(ui);
	} else {
		app.sync_composite(ui);
	}

	// Keep marching ants animating smoothly whenever a selection is active.
	if app.doc().selection.active {
		request_frame(ui);
	}

	let base = Style { gap: 0.0, ..default_style(ui) };

	column(ui, "workbench", Style { width: FILL, height: FILL, ..base });

	// 1. Top Menu Bar (returns true if a Ctrl shortcut fired so single-key tool shortcuts don't conflict)
	let consumed_shortcut = ui_panels::show_menu_bar(ui, app);
	handle_keyboard(ui, app, consumed_shortcut);

	// 2. Context-Aware Tool Options Bar
	ui_panels::show_options_bar(ui, app);

	// 3. Main Studio Workspace (Left Tool Rail + Center Document/Canvas + Optional Live Dialog + Right Dock)
	row(ui, "workspace", Style { width: FILL, height: FILL, ..base });

	// Left PhotoCraft Vector Tool Rail (2-column authentic layout)
	drawing_area(
		ui,
		"toolbar",
		Style {
			width: fixed(58.0),
			height: FILL,
			background: hex(0x26262AFF),
			border: hex(0x3C3C42FF),
			border_width: 1.0,
			clip_children: true,
			..base
		},
	);

	// Center Document Area (Tab Strip + Canvas)
	column(ui, "center_stage", Style { width: FILL, height: FILL, ..base });
	ui_panels::show_doc_tabs(ui, app);
	drawing_area(
		ui,
		"canvas",
		Style {
			width: FILL,
			height: FILL,
			background: hex(0x1F1F22FF),
			clip_children: true,
			..base
		},
	);
	end(ui); // center_stage

	// Optional Live-Preview Side Dialog (Filter Preview, Layer Style FX, New Doc, Image Size, Export, Shortcuts)
	if !matches!(app.dialog, ActiveDialog::None) {
		ui_panels::show_active_dialog(ui, app);
	}

	// Right Studio Dock (Properties/Adjustments/Color/Histogram/History + Layers/Brushes/Filters)
	if app.show_right_dock && ui.input.viewport_size.x >= 720.0 {
		ui_panels::show_right_dock(ui, app);
	}

	end(ui); // workspace

	// 4. Bottom Status Bar
	ui_panels::show_status_bar(ui, app);

	end(ui); // workbench

	// 5. All Dropdown Popup Menus (declared at root level!)
	ui_panels::show_popups(ui, app);
}

fn draw(ui: &mut Ui, app: &mut App, area: DrawingArea<'_>) {
	app.ensure_init();
	match area.id {
		"toolbar" => canvas_draw::draw_toolbar(ui, app, area),
		"canvas" => canvas_draw::draw_canvas(ui, app, area),
		"color_picker" => canvas_draw::draw_color_picker(ui, app, area),
		"curves_graph" => canvas_draw::draw_curves_graph(ui, app, area),
		"levels_graph" => canvas_draw::draw_levels_graph(ui, app, area),
		"histogram" => canvas_draw::draw_histogram(ui, app, area),
		_ => {}
	}
}

site!(App, show; drawing = draw; files = on_file_event);
