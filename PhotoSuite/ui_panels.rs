//! Complete PhotoCraft Studio UI:
//! - Top Menu Bar (File, Edit, Image, Layer, Type, Select, Filter, View, Window, Help) + Popups
//! - Context-Aware Tool Options Bar
//! - Multi-Document Tab Strip
//! - Live Side-Drawer Dialogs (New Document, Image Size, Layer Style FX, Live Filter Preview, Export As, Shortcuts)
//! - Right Dock: Top (Properties / Adjustments / Color / Histogram / History) + Bottom (Layers / Brushes / Filters)
//! - Bottom Status Bar

use crate::{ActiveDialog, App, BottomDockTab, FxSection, HistChannel, TopDockTab};
use crate::aqua::*;
use crate::codecs;
use crate::color::{BlendMode, Rgba8, STUDIO_SWATCHES};
use crate::document::{
	Adjustment, CurveChannel, FONT_FAMILIES, Layer, LayerKind, LayerMask, NewDocBackground,
	ShapeKind, TextAlign,
};
use crate::filters::{self, FilterKind};
use crate::tools::{self, BrushPreset, GradientStyle, SelectionOp, ToolKind};

fn base_style(ui: &Ui) -> Style {
	Style { gap: 0.0, ..default_style(ui) }
}

fn s_btn(ui: &Ui) -> Style {
	Style {
		height: fixed(24.0),
		padding: Padding::xy(8.0, 2.0),
		align: Align::Center,
		justify: Align::Center,
		..button_style(ui)
	}
}

fn s_small_btn(ui: &Ui) -> Style {
	Style {
		height: fixed(22.0),
		padding: Padding::xy(6.0, 1.0),
		font_size: 10.5,
		align: Align::Center,
		justify: Align::Center,
		..button_style(ui)
	}
}

fn s_accent_btn(ui: &Ui) -> Style {
	let base = get_style(ui, "accent-btn", button_style(ui));
	Style {
		height: fixed(24.0),
		padding: Padding::xy(10.0, 2.0),
		align: Align::Center,
		justify: Align::Center,
		..base
	}
}

fn s_pill(ui: &Ui, active: bool) -> Style {
	if active {
		let st = get_style(ui, "active-pill", button_style(ui));
		Style {
			height: fixed(22.0),
			padding: Padding::xy(7.0, 1.0),
			font_size: 10.5,
			align: Align::Center,
			justify: Align::Center,
			..st
		}
	} else {
		s_small_btn(ui)
	}
}

fn s_muted(ui: &Ui) -> Style {
	Style { selectable: false, ..get_style(ui, "muted-text", default_style(ui)) }
}

fn s_section(ui: &Ui) -> Style {
	Style { selectable: false, ..get_style(ui, "section-label", default_style(ui)) }
}

fn s_label(ui: &Ui) -> Style {
	Style { selectable: false, ..default_style(ui) }
}

fn menu_item(ui: &mut Ui, id: &str, label: &str) -> bool {
	let st = get_style(ui, "menu-item", button_style(ui));
	let clicked = button_with_id(
		ui,
		id,
		label,
		Style {
			width: FILL,
			height: fixed(24.0),
			padding: Padding::xy(10.0, 2.0),
			align: Align::Center,
			justify: Align::Start,
			..st
		},
	);
	if clicked {
		close_popup(ui);
	}
	clicked
}

fn menu_sep(ui: &mut Ui, id: &str) {
	column(
		ui,
		id,
		Style {
			width: FILL,
			height: fixed(1.0),
			background: hex(0x3D3E46FF),
			..base_style(ui)
		},
	);
	end(ui);
}

// ------------------------------------------------------------------ 1. Top Menu Bar

pub fn show_menu_bar(ui: &mut Ui, app: &mut App) -> bool {
	let mut consumed = false;
	let base = base_style(ui);
	let bar = get_style(ui, "menubar", base);
	let mbtn = Style {
		height: fixed(24.0),
		padding: Padding::xy(8.0, 2.0),
		align: Align::Center,
		justify: Align::Center,
		..get_style(ui, "menu-btn", button_style(ui))
	};

	row(
		ui,
		"menubar",
		Style {
			width: FILL,
			height: fixed(28.0),
			padding: Padding::xy(6.0, 2.0),
			gap: 2.0,
			align: Align::Center,
			border_width: 1.0,
			..bar
		},
	);

	// Brand mark + menus
	text(
		ui,
		"brand",
		"PhotoSuite",
		Style {
			font_size: 12.0,
			text: hex(0x5EA0FFFF),
			padding: Padding::xy(6.0, 0.0),
			selectable: false,
			..base
		},
	);

	for &(id, label) in &[
		("menu-file", "File"),
		("menu-edit", "Edit"),
		("menu-image", "Image"),
		("menu-layer", "Layer"),
		("menu-select", "Select"),
		("menu-filter", "Filter"),
		("menu-view", "View"),
		("menu-window", "Window"),
		("menu-help", "Help"),
	] {
		button_with_id(ui, id, label, mbtn);
	}

	// Center document title
	let title = {
		let d = app.doc();
		let star = if d.modified { " •" } else { "" };
		format!("{}{}", d.name, star)
	};
	text(
		ui,
		"doc-title-center",
		&title,
		Style {
			width: FILL,
			align: Align::Center,
			justify: Align::Center,
			ellipsis: true,
			selectable: false,
			text: hex(0xB4B7C2FF),
			..base
		},
	);

	// Quick Undo / Redo / Export shortcuts right in the header bar
	let can_undo = app.doc().history_index > 0;
	let can_redo = app.doc().history_index + 1 < app.doc().history.len();
	if button_with_shortcut(
		ui,
		"Undo###top-undo",
		Shortcut::ctrl(Key::Z),
		Style { disabled: !can_undo, ..mbtn },
	) {
		consumed = true;
		if app.doc_mut().undo() {
			app.status = "Undid last action.".into();
		}
	}
	if button_with_shortcut(
		ui,
		"Redo###top-redo",
		Shortcut { key: Key::Z, modifiers: Modifiers { ctrl: true, shift: true, ..Default::default() } },
		Style { disabled: !can_redo, ..mbtn },
	) {
		consumed = true;
		if app.doc_mut().redo() {
			app.status = "Redid action.".into();
		}
	}
	if button_with_shortcut(ui, "Open###top-open", Shortcut::ctrl(Key::O), mbtn) {
		consumed = true;
		pick_files(ui);
	}
	if button_with_id(ui, "top-export", "Export", s_accent_btn(ui)) {
		app.dialog = ActiveDialog::Export;
	}
	end(ui);
	consumed
}

// ------------------------------------------------------------------ 2. Context-Aware Tool Options Bar

pub fn show_options_bar(ui: &mut Ui, app: &mut App) {
	let base = base_style(ui);
	let bar = get_style(ui, "options-bar", base);
	let muted = s_muted(ui);
	let small = s_small_btn(ui);

	row(
		ui,
		"options-bar",
		Style {
			width: FILL,
			height: fixed(32.0),
			padding: Padding::xy(10.0, 3.0),
			gap: 8.0,
			align: Align::Center,
			border_width: 1.0,
			..bar
		},
	);

	text(
		ui,
		"opt-tool-name",
		app.tool.name(),
		Style {
			font_size: 11.0,
			text: hex(0xE6E7EAFF),
			selectable: false,
			padding: Padding::xy(2.0, 0.0),
			..base
		},
	);

	match app.tool {
		ToolKind::Brush | ToolKind::Pencil | ToolKind::Eraser | ToolKind::CloneStamp | ToolKind::Smudge | ToolKind::DodgeBurn => {
			text(ui, "opt-sz-lbl", &format!("Size {}px", app.settings.brush_size), muted);
			slider(ui, "opt-brush-size", &mut app.settings.brush_size, 1..=160, 1, Style { width: fixed(86.0), ..base });

			text(ui, "opt-hd-lbl", &format!("Hard {}%", app.settings.brush_hardness), muted);
			slider(ui, "opt-brush-hard", &mut app.settings.brush_hardness, 0..=100, 5, Style { width: fixed(68.0), ..base });

			text(ui, "opt-op-lbl", &format!("Op {}%", app.settings.brush_opacity), muted);
			slider(ui, "opt-brush-op", &mut app.settings.brush_opacity, 1..=100, 5, Style { width: fixed(68.0), ..base });

			if app.tool == ToolKind::CloneStamp {
				if button_with_id(
					ui,
					"opt-clone-src",
					if app.settings.clone_set_source_next { "Click Canvas…" } else { "Set Source" },
					s_pill(ui, app.settings.clone_set_source_next),
				) {
					app.settings.clone_set_source_next = true;
					app.status = "Click anywhere on the canvas to pick Clone Stamp source.".into();
				}
			} else if app.tool == ToolKind::DodgeBurn {
				if button_with_id(ui, "opt-dodge", "Dodge (Lighten)", s_pill(ui, app.settings.dodge_mode)) {
					app.settings.dodge_mode = true;
				}
				if button_with_id(ui, "opt-burn", "Burn (Darken)", s_pill(ui, !app.settings.dodge_mode)) {
					app.settings.dodge_mode = false;
				}
			} else if app.tool == ToolKind::Brush {
				if button_with_id(ui, "opt-brushes-tab", &format!("Preset: {}", app.settings.brush_preset.label()), small) {
					app.bottom_tab = BottomDockTab::Brushes;
					app.show_right_dock = true;
				}
			}
		}
		ToolKind::RectMarquee | ToolKind::EllipseMarquee | ToolKind::Lasso | ToolKind::MagicWand => {
			for &(op, id, label) in &[
				(SelectionOp::Replace, "sel-rep", "New"),
				(SelectionOp::Add, "sel-add", "Add"),
				(SelectionOp::Subtract, "sel-sub", "Subtract"),
			] {
				if button_with_id(ui, id, label, s_pill(ui, app.settings.selection_op == op)) {
					app.settings.selection_op = op;
				}
			}
			text(ui, "opt-feath-lbl", &format!("Feather {}px", app.settings.selection_feather), muted);
			slider(ui, "opt-feather", &mut app.settings.selection_feather, 0..=40, 1, Style { width: fixed(66.0), ..base });
			if app.tool == ToolKind::MagicWand {
				text(ui, "opt-tol-lbl", &format!("Tol {}", app.settings.wand_tolerance), muted);
				slider(ui, "opt-wand-tol", &mut app.settings.wand_tolerance, 0..=120, 2, Style { width: fixed(66.0), ..base });
			}
			if app.doc().selection.active {
				if button_with_id(ui, "opt-desel", "Deselect", small) {
					app.doc_mut().selection.clear();
				}
				if button_with_id(ui, "opt-invsel", "Invert", small) {
					let (w, h) = (app.doc().width, app.doc().height);
					app.doc_mut().selection.invert(w, h);
				}
				if button_with_id(ui, "opt-mask-sel", "Mask Layer", small) {
					let (w, h) = (app.doc().width, app.doc().height);
					let mask = LayerMask::from_selection(&app.doc().selection, w, h);
					app.doc_mut().active_mut().mask = Some(mask);
					app.doc_mut().dirty = true;
					app.doc_mut().push_history("Mask from Selection");
					app.status = "Created Layer Mask from active selection.".into();
				}
			}
		}
		ToolKind::PaintBucket => {
			text(ui, "opt-btol", &format!("Tolerance {}", app.settings.bucket_tolerance), muted);
			slider(ui, "opt-bucket-tol", &mut app.settings.bucket_tolerance, 0..=140, 2, Style { width: fixed(100.0), ..base });
		}
		ToolKind::Gradient => {
			for st in GradientStyle::ALL {
				if button_with_id(ui, st.label(), st.label(), s_pill(ui, app.settings.gradient_style == st)) {
					app.settings.gradient_style = st;
				}
			}
			if button_with_id(
				ui,
				"opt-grad-tr",
				if app.settings.gradient_to_transparent { "FG → Clear" } else { "FG → BG" },
				small,
			) {
				app.settings.gradient_to_transparent = !app.settings.gradient_to_transparent;
			}
		}
		ToolKind::Shape => {
			for &sk in &[
				ShapeKind::Rectangle,
				ShapeKind::Ellipse,
				ShapeKind::Triangle,
				ShapeKind::Polygon,
				ShapeKind::Star,
				ShapeKind::Line,
			] {
				if button_with_id(ui, sk.label(), sk.label(), s_pill(ui, app.settings.shape_kind == sk)) {
					app.settings.shape_kind = sk;
				}
			}
			if button_with_id(ui, "opt-sh-fill", "Fill", s_pill(ui, app.settings.shape_fill_enabled)) {
				app.settings.shape_fill_enabled = !app.settings.shape_fill_enabled;
			}
			if button_with_id(ui, "opt-sh-str", "Stroke", s_pill(ui, app.settings.shape_stroke_enabled)) {
				app.settings.shape_stroke_enabled = !app.settings.shape_stroke_enabled;
			}
			text(ui, "opt-sh-w", &format!("{}px", app.settings.shape_stroke_width), muted);
			slider(ui, "opt-sh-sw", &mut app.settings.shape_stroke_width, 1..=24, 1, Style { width: fixed(56.0), ..base });
		}
		ToolKind::Pen => {
			text(ui, "opt-pen-hint", &format!("Anchors: {} · Click canvas to add points", app.drag.pen_points.len()), muted);
			if app.drag.pen_points.len() >= 2 {
				if button_with_id(ui, "opt-pen-ok", "Finish Shape", s_accent_btn(ui)) {
					let pts = std::mem::take(&mut app.drag.pen_points);
					let id = app.doc_mut().alloc_layer_id();
					let shape = crate::document::ShapeData {
						kind: ShapeKind::CustomPath,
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
					app.status = "Created Vector Path Shape layer.".into();
				}
				if button_with_id(ui, "opt-pen-clr", "Cancel", small) {
					app.drag.pen_points.clear();
				}
			}
		}
		ToolKind::Type => {
			text(ui, "opt-type-sz", &format!("Size {}pt", app.settings.type_size), muted);
			slider(ui, "opt-type-size", &mut app.settings.type_size, 10..=120, 2, Style { width: fixed(80.0), ..base });
			if button_with_id(ui, "opt-type-b", "B", s_pill(ui, app.settings.type_bold)) {
				app.settings.type_bold = !app.settings.type_bold;
			}
			if button_with_id(ui, "opt-type-i", "I", s_pill(ui, app.settings.type_italic)) {
				app.settings.type_italic = !app.settings.type_italic;
			}
			text(ui, "opt-type-hint", "Click canvas to place editable Type layer", muted);
		}
		ToolKind::Crop => {
			if let Some((x0, y0, x1, y1)) = app.drag.crop_rect {
				let cw = (x1 - x0).abs().round() as i32;
				let ch = (y1 - y0).abs().round() as i32;
				text(ui, "opt-crop-dim", &format!("Crop: {cw} × {ch} px"), muted);
				if button_with_id(ui, "opt-crop-ok", "Apply Crop", s_accent_btn(ui)) {
					app.drag.crop_rect = None;
					tools::crop_document(
						app.doc_mut(),
						x0.min(x1).max(0.0) as u32,
						y0.min(y1).max(0.0) as u32,
						x0.max(x1).max(8.0) as u32,
						y0.max(y1).max(8.0) as u32,
					);
					app.fit_canvas_zoom();
					app.status = "Cropped document.".into();
				}
				if button_with_id(ui, "opt-crop-cancel", "Cancel", small) {
					app.drag.crop_rect = None;
				}
			} else {
				text(ui, "opt-crop-hint", "Drag on canvas to define crop bounds", muted);
			}
		}
		ToolKind::Move => {
			let l = app.doc().active();
			text(ui, "opt-mv-info", &format!("Offset: ({}, {}) px", l.offset_x, l.offset_y), muted);
			if button_with_id(ui, "opt-mv-reset", "Reset Pos", small) {
				let doc = app.doc_mut();
				doc.active_mut().offset_x = 0;
				doc.active_mut().offset_y = 0;
				doc.dirty = true;
				doc.push_history("Reset Layer Position");
			}
			if button_with_id(ui, "opt-mv-fliph", "Flip H", small) {
				tools::flip_document_horizontal(app.doc_mut());
			}
			if button_with_id(ui, "opt-mv-flipv", "Flip V", small) {
				tools::flip_document_vertical(app.doc_mut());
			}
		}
		ToolKind::Zoom => {
			if button_with_id(ui, "opt-zm-in", "Zoom In (+)", s_pill(ui, app.settings.zoom_in_mode)) {
				app.settings.zoom_in_mode = true;
			}
			if button_with_id(ui, "opt-zm-out", "Zoom Out (−)", s_pill(ui, !app.settings.zoom_in_mode)) {
				app.settings.zoom_in_mode = false;
			}
			if button_with_id(ui, "opt-zm-fit", "Fit Screen", small) {
				app.fit_canvas_zoom();
			}
			if button_with_id(ui, "opt-zm-100", "100%", small) {
				app.doc_mut().zoom = 1.0;
				app.doc_mut().pan = Vec2::ZERO;
			}
		}
		ToolKind::Hand => {
			text(ui, "opt-hand-hint", "Drag canvas to pan viewport", muted);
			if button_with_id(ui, "opt-hand-center", "Center View", small) {
				app.doc_mut().pan = Vec2::ZERO;
			}
		}
		ToolKind::Eyedropper => {
			text(ui, "opt-eye-hint", &format!("Click canvas to sample color · FG: {}", app.fg.to_hex()), muted);
		}
	}

	end(ui);
}

// ------------------------------------------------------------------ 3. Multi-Document Tab Strip

pub fn show_doc_tabs(ui: &mut Ui, app: &mut App) {
	let base = base_style(ui);
	let strip = get_style(ui, "tab-bar", base);
	let active_s = get_style(ui, "doc-tab-active", button_style(ui));
	let idle_s = get_style(ui, "doc-tab", button_style(ui));

	row(
		ui,
		"doc-tabs",
		Style {
			width: FILL,
			height: fixed(28.0),
			padding: Padding::xy(6.0, 3.0),
			gap: 4.0,
			align: Align::Center,
			..strip
		},
	);

	let mut pick_doc = None;
	let mut close_doc = None;

	horizontal_scroll_area(ui, "doc-tab-scroll", Style { width: FILL, height: FILL, ..base });
	row(ui, "doc-tab-row", Style { height: FILL, gap: 4.0, align: Align::Center, ..base });
	for (i, d) in app.docs.iter().enumerate() {
		let is_cur = i == app.active_doc;
		let pct = (d.zoom * 100.0).round() as i32;
		let star = if d.modified { "*" } else { "" };
		let label = format!("{} @ {}% ({}, RGB/8){}", d.name, pct, d.active().name, star);
		push_id(ui, &format!("dtab-{}", d.id));
		let st = if is_cur { active_s } else { idle_s };
		if button_row(ui, "tab", Style { height: fixed(22.0), padding: Padding::xy(8.0, 1.0), gap: 6.0, align: Align::Center, ..st }) {
			pick_doc = Some(i);
		}
		text(ui, "lbl", &label, Style { selectable: false, ..base });
		end(ui);
		if app.docs.len() > 1 {
			if button_with_id(ui, "x", "×", Style { width: fixed(18.0), height: fixed(22.0), padding: Padding::all(0.0), align: Align::Center, justify: Align::Center, ..get_style(ui, "quiet-btn", button_style(ui)) }) {
				close_doc = Some(i);
			}
		}
		pop_id(ui);
	}
	end(ui);
	end(ui);

	if button_with_id(ui, "new-tab-btn", "+", Style { width: fixed(24.0), height: fixed(22.0), padding: Padding::all(0.0), align: Align::Center, justify: Align::Center, ..s_small_btn(ui) }) {
		app.dialog = ActiveDialog::NewDoc { width: 640, height: 420, bg: NewDocBackground::White };
	}

	if let Some(idx) = pick_doc {
		app.cancel_live_filter();
		app.active_doc = idx;
		app.synced_type_layer_id = None;
		app.synced_layer_name_id = None;
	}
	if let Some(idx) = close_doc {
		app.close_doc(ui, idx);
	}

	end(ui);
}

// ------------------------------------------------------------------ 4. Live Side-Drawer Dialogs

pub fn show_active_dialog(ui: &mut Ui, app: &mut App) {
	let base = base_style(ui);
	let panel = get_style(ui, "dialog-panel", base);
	let muted = s_muted(ui);
	let sec = s_section(ui);
	let small = s_small_btn(ui);

	column(
		ui,
		"active-dialog",
		Style {
			width: fixed(268.0),
			height: FILL,
			padding: Padding::all(12.0),
			gap: 8.0,
			border_width: 1.0,
			..panel
		},
	);

	let dialog = app.dialog.clone();
	match dialog {
		ActiveDialog::None => {}
		ActiveDialog::NewDoc { mut width, mut height, mut bg } => {
			text(ui, "dlg-title", "New Document", Style { font_size: 13.0, ..s_label(ui) });
			text(ui, "dlg-pre", "PRESETS", sec);
			grid(ui, "new-presets", 2, Style { width: FILL, gap: 5.0, ..base });
			for &(label, w, h) in &[
				("Studio 640×420", 640, 420),
				("Photo 800×600", 800, 600),
				("HD 960×540", 960, 540),
				("Square 600×600", 600, 600),
				("Portrait 540×720", 540, 720),
				("Icon 512×512", 512, 512),
			] {
				if button_with_id(ui, label, label, Style { width: FILL, ..small }) {
					width = w;
					height = h;
				}
			}
			end(ui);

			text(ui, "dlg-dim", "DIMENSIONS (PX)", sec);
			row(ui, "new-w-row", Style { width: FILL, gap: 6.0, align: Align::Center, ..base });
			text(ui, "nw-l", "Width", Style { width: fixed(48.0), ..muted });
			if let Some(v) = number_field(ui, "new-w", width, 64..=2000, 16, Style { width: FILL, height: fixed(24.0), ..get_style(ui, "field", base) }) {
				width = v;
			}
			end(ui);
			row(ui, "new-h-row", Style { width: FILL, gap: 6.0, align: Align::Center, ..base });
			text(ui, "nh-l", "Height", Style { width: fixed(48.0), ..muted });
			if let Some(v) = number_field(ui, "new-h", height, 64..=2000, 16, Style { width: FILL, height: fixed(24.0), ..get_style(ui, "field", base) }) {
				height = v;
			}
			end(ui);

			text(ui, "dlg-bg", "BACKGROUND", sec);
			grid(ui, "new-bgs", 2, Style { width: FILL, gap: 5.0, ..base });
			for &(b, id, label) in &[
				(NewDocBackground::White, "bg-w", "White"),
				(NewDocBackground::DarkStudio, "bg-d", "Dark Studio"),
				(NewDocBackground::Black, "bg-b", "Black"),
				(NewDocBackground::Transparent, "bg-t", "Transparent"),
			] {
				if button_with_id(ui, id, label, Style { width: FILL, ..s_pill(ui, bg == b) }) {
					bg = b;
				}
			}
			end(ui);

			app.dialog = ActiveDialog::NewDoc { width, height, bg };

			if button_with_id(ui, "new-demo", "Open Alpine Horizon Showcase", Style { width: FILL, ..s_btn(ui) }) {
				app.create_demo_doc();
				app.dialog = ActiveDialog::None;
			}

			row(ui, "new-acts", Style { width: FILL, gap: 6.0, ..base });
			if button_with_id(ui, "new-ok", "Create", Style { width: FILL, ..s_accent_btn(ui) }) {
				app.create_blank_doc(width as u32, height as u32, bg);
				app.dialog = ActiveDialog::None;
			}
			if button_with_id(ui, "new-cancel", "Cancel", Style { width: FILL, ..s_btn(ui) }) {
				app.dialog = ActiveDialog::None;
			}
			end(ui);
		}
		ActiveDialog::ImageSize { mut width, mut height, mut keep_aspect } => {
			let cur_w = app.doc().width as f32;
			let cur_h = app.doc().height as f32;
			text(ui, "dlg-title", "Image Size", Style { font_size: 13.0, ..s_label(ui) });
			text(ui, "cur-dim", &format!("Current: {} × {} px", app.doc().width, app.doc().height), muted);

			row(ui, "rs-w-row", Style { width: FILL, gap: 6.0, align: Align::Center, ..base });
			text(ui, "rsw-l", "Width", Style { width: fixed(48.0), ..muted });
			if let Some(v) = number_field(ui, "rs-w", width, 32..=2400, 16, Style { width: FILL, height: fixed(24.0), ..get_style(ui, "field", base) }) {
				width = v;
				if keep_aspect && cur_w > 0.0 {
					height = ((v as f32 * cur_h / cur_w).round() as i32).clamp(32, 2400);
				}
			}
			end(ui);

			row(ui, "rs-h-row", Style { width: FILL, gap: 6.0, align: Align::Center, ..base });
			text(ui, "rsh-l", "Height", Style { width: fixed(48.0), ..muted });
			if let Some(v) = number_field(ui, "rs-h", height, 32..=2400, 16, Style { width: FILL, height: fixed(24.0), ..get_style(ui, "field", base) }) {
				height = v;
				if keep_aspect && cur_h > 0.0 {
					width = ((v as f32 * cur_w / cur_h).round() as i32).clamp(32, 2400);
				}
			}
			end(ui);

			if button_with_id(ui, "rs-asp", if keep_aspect { "✓ Lock Aspect Ratio" } else { "Lock Aspect Ratio" }, Style { width: FILL, ..s_pill(ui, keep_aspect) }) {
				keep_aspect = !keep_aspect;
			}
			grid(ui, "rs-scale", 3, Style { width: FILL, gap: 4.0, ..base });
			for &(lbl, f) in &[("50%", 0.5f32), ("150%", 1.5), ("200%", 2.0)] {
				if button_with_id(ui, lbl, lbl, Style { width: FILL, ..small }) {
					width = ((cur_w * f).round() as i32).clamp(32, 2400);
					height = ((cur_h * f).round() as i32).clamp(32, 2400);
				}
			}
			end(ui);

			app.dialog = ActiveDialog::ImageSize { width, height, keep_aspect };

			row(ui, "rs-acts", Style { width: FILL, gap: 6.0, ..base });
			if button_with_id(ui, "rs-ok", "Resize", Style { width: FILL, ..s_accent_btn(ui) }) {
				tools::resize_document(app.doc_mut(), width as u32, height as u32);
				app.fit_canvas_zoom();
				app.dialog = ActiveDialog::None;
				app.status = format!("Resized image to {width} × {height} px.");
			}
			if button_with_id(ui, "rs-cancel", "Cancel", Style { width: FILL, ..s_btn(ui) }) {
				app.dialog = ActiveDialog::None;
			}
			end(ui);
		}
		ActiveDialog::LayerStyle { mut section, backup } => {
			text(ui, "dlg-title", &format!("Layer Style — {}", app.doc().active().name), Style { font_size: 13.0, ..s_label(ui) });

			// Effect selector pills
			grid(ui, "fx-tabs", 2, Style { width: FILL, gap: 4.0, ..base });
			let st_snap = app.doc().active().style.clone();
			for &(sec_kind, id, lbl, on) in &[
				(FxSection::DropShadow, "fx-ds", "Drop Shadow", st_snap.drop_shadow.enabled),
				(FxSection::OuterGlow, "fx-og", "Outer Glow", st_snap.outer_glow.enabled),
				(FxSection::InnerShadow, "fx-is", "Inner Shadow", st_snap.inner_shadow.enabled),
				(FxSection::Stroke, "fx-st", "Stroke", st_snap.stroke.enabled),
				(FxSection::ColorOverlay, "fx-co", "Color Overlay", st_snap.color_overlay.enabled),
			] {
				let title = if on { format!("● {lbl}") } else { lbl.into() };
				if button_with_id(ui, id, &title, Style { width: FILL, ..s_pill(ui, section == sec_kind) }) {
					section = sec_kind;
				}
			}
			end(ui);

			let mut changed = false;
			let fg_now = app.fg;
			{
				let doc = app.doc_mut();
				let fx = &mut doc.active_mut().style;
				fx.effects_visible = true;
				match section {
					FxSection::DropShadow => {
						if button_with_id(ui, "ds-en", if fx.drop_shadow.enabled { "✓ Enabled" } else { "Enable Drop Shadow" }, Style { width: FILL, ..s_pill(ui, fx.drop_shadow.enabled) }) {
							fx.drop_shadow.enabled = !fx.drop_shadow.enabled;
							changed = true;
						}
						let mut op = (fx.drop_shadow.opacity * 100.0).round() as i32;
						text(ui, "ds-op-l", &format!("Opacity: {op}%"), muted);
						if slider(ui, "ds-op", &mut op, 0..=100, 1, Style { width: FILL, ..base }) {
							fx.drop_shadow.opacity = op as f32 / 100.0;
							changed = true;
						}
						let mut ang = fx.drop_shadow.angle_deg.round() as i32;
						text(ui, "ds-ang-l", &format!("Angle: {ang}°"), muted);
						if slider(ui, "ds-ang", &mut ang, 0..=360, 5, Style { width: FILL, ..base }) {
							fx.drop_shadow.angle_deg = ang as f32;
							changed = true;
						}
						let mut dist = fx.drop_shadow.distance.round() as i32;
						text(ui, "ds-dist-l", &format!("Distance: {dist}px"), muted);
						if slider(ui, "ds-dist", &mut dist, 0..=60, 1, Style { width: FILL, ..base }) {
							fx.drop_shadow.distance = dist as f32;
							changed = true;
						}
						let mut blur = fx.drop_shadow.blur.round() as i32;
						text(ui, "ds-blur-l", &format!("Blur Size: {blur}px"), muted);
						if slider(ui, "ds-blur", &mut blur, 0..=50, 1, Style { width: FILL, ..base }) {
							fx.drop_shadow.blur = blur as f32;
							changed = true;
						}
						if button_with_id(ui, "ds-use-fg", &format!("Use FG Color ({})", fg_now.to_hex()), Style { width: FILL, ..small }) {
							fx.drop_shadow.color = fg_now;
							changed = true;
						}
					}
					FxSection::OuterGlow => {
						if button_with_id(ui, "og-en", if fx.outer_glow.enabled { "✓ Enabled" } else { "Enable Outer Glow" }, Style { width: FILL, ..s_pill(ui, fx.outer_glow.enabled) }) {
							fx.outer_glow.enabled = !fx.outer_glow.enabled;
							changed = true;
						}
						let mut op = (fx.outer_glow.opacity * 100.0).round() as i32;
						text(ui, "og-op-l", &format!("Opacity: {op}%"), muted);
						if slider(ui, "og-op", &mut op, 0..=100, 1, Style { width: FILL, ..base }) {
							fx.outer_glow.opacity = op as f32 / 100.0;
							changed = true;
						}
						let mut sz = fx.outer_glow.size.round() as i32;
						text(ui, "og-sz-l", &format!("Glow Size: {sz}px"), muted);
						if slider(ui, "og-sz", &mut sz, 1..=60, 1, Style { width: FILL, ..base }) {
							fx.outer_glow.size = sz as f32;
							changed = true;
						}
						if button_with_id(ui, "og-use-fg", &format!("Use FG Color ({})", fg_now.to_hex()), Style { width: FILL, ..small }) {
							fx.outer_glow.color = fg_now;
							changed = true;
						}
					}
					FxSection::InnerShadow => {
						if button_with_id(ui, "is-en", if fx.inner_shadow.enabled { "✓ Enabled" } else { "Enable Inner Shadow" }, Style { width: FILL, ..s_pill(ui, fx.inner_shadow.enabled) }) {
							fx.inner_shadow.enabled = !fx.inner_shadow.enabled;
							changed = true;
						}
						let mut op = (fx.inner_shadow.opacity * 100.0).round() as i32;
						text(ui, "is-op-l", &format!("Opacity: {op}%"), muted);
						if slider(ui, "is-op", &mut op, 0..=100, 1, Style { width: FILL, ..base }) {
							fx.inner_shadow.opacity = op as f32 / 100.0;
							changed = true;
						}
						let mut blur = fx.inner_shadow.blur.round() as i32;
						text(ui, "is-bl-l", &format!("Choke/Blur: {blur}px"), muted);
						if slider(ui, "is-bl", &mut blur, 1..=40, 1, Style { width: FILL, ..base }) {
							fx.inner_shadow.blur = blur as f32;
							changed = true;
						}
					}
					FxSection::Stroke => {
						if button_with_id(ui, "st-en", if fx.stroke.enabled { "✓ Enabled" } else { "Enable Stroke" }, Style { width: FILL, ..s_pill(ui, fx.stroke.enabled) }) {
							fx.stroke.enabled = !fx.stroke.enabled;
							changed = true;
						}
						let mut sz = fx.stroke.size.round() as i32;
						text(ui, "st-sz-l", &format!("Stroke Size: {sz}px"), muted);
						if slider(ui, "st-sz", &mut sz, 1..=20, 1, Style { width: FILL, ..base }) {
							fx.stroke.size = sz as f32;
							changed = true;
						}
						let mut op = (fx.stroke.opacity * 100.0).round() as i32;
						text(ui, "st-op-l", &format!("Opacity: {op}%"), muted);
						if slider(ui, "st-op", &mut op, 0..=100, 1, Style { width: FILL, ..base }) {
							fx.stroke.opacity = op as f32 / 100.0;
							changed = true;
						}
						if button_with_id(ui, "st-use-fg", &format!("Use FG Color ({})", fg_now.to_hex()), Style { width: FILL, ..small }) {
							fx.stroke.color = fg_now;
							changed = true;
						}
					}
					FxSection::ColorOverlay => {
						if button_with_id(ui, "co-en", if fx.color_overlay.enabled { "✓ Enabled" } else { "Enable Color Overlay" }, Style { width: FILL, ..s_pill(ui, fx.color_overlay.enabled) }) {
							fx.color_overlay.enabled = !fx.color_overlay.enabled;
							changed = true;
						}
						let mut op = (fx.color_overlay.opacity * 100.0).round() as i32;
						text(ui, "co-op-l", &format!("Opacity: {op}%"), muted);
						if slider(ui, "co-op", &mut op, 0..=100, 1, Style { width: FILL, ..base }) {
							fx.color_overlay.opacity = op as f32 / 100.0;
							changed = true;
						}
						if button_with_id(ui, "co-use-fg", &format!("Use FG Color ({})", fg_now.to_hex()), Style { width: FILL, ..small }) {
							fx.color_overlay.color = fg_now;
							changed = true;
						}
					}
				}
				if changed {
					doc.dirty = true;
				}
			}

			app.dialog = ActiveDialog::LayerStyle { section, backup: backup.clone() };

			row(ui, "fx-acts", Style { width: FILL, gap: 6.0, ..base });
			if button_with_id(ui, "fx-ok", "OK", Style { width: FILL, ..s_accent_btn(ui) }) {
				app.doc_mut().push_history("Layer Style");
				app.dialog = ActiveDialog::None;
				app.status = "Updated Layer Style effects.".into();
			}
			if button_with_id(ui, "fx-cancel", "Cancel", Style { width: FILL, ..s_btn(ui) }) {
				app.doc_mut().active_mut().style = backup;
				app.doc_mut().dirty = true;
				app.dialog = ActiveDialog::None;
			}
			end(ui);
		}
		ActiveDialog::Filter { kind, mut param1, mut param2, mut preview, layer_idx } => {
			text(ui, "dlg-title", kind.label(), Style { font_size: 13.0, ..s_label(ui) });
			text(ui, "dlg-cat", &format!("Category: {} · Live Canvas Preview", kind.category()), muted);

			let (p1_name, p1_min, p1_max, _) = kind.param1_meta();
			let mut changed = false;
			text(ui, "flt-p1-l", &format!("{p1_name}: {param1}"), muted);
			if slider(ui, "flt-p1", &mut param1, p1_min..=p1_max, 1, Style { width: FILL, ..base }) {
				changed = true;
			}

			if let Some((p2_name, p2_min, p2_max, _)) = kind.param2_meta() {
				text(ui, "flt-p2-l", &format!("{p2_name}: {param2}"), muted);
				if slider(ui, "flt-p2", &mut param2, p2_min..=p2_max, 1, Style { width: FILL, ..base }) {
					changed = true;
				}
			}

			if button_with_id(ui, "flt-prev", if preview { "✓ Live Preview (A/B)" } else { "Preview Off (Original)" }, Style { width: FILL, ..s_pill(ui, preview) }) {
				preview = !preview;
				changed = true;
			}

			app.dialog = ActiveDialog::Filter { kind, param1, param2, preview, layer_idx };
			if changed {
				app.refresh_live_filter_preview();
			}

			row(ui, "flt-acts", Style { width: FILL, gap: 6.0, ..base });
			if button_with_id(ui, "flt-ok", "Apply", Style { width: FILL, ..s_accent_btn(ui) }) {
				app.commit_live_filter();
			}
			if button_with_id(ui, "flt-cancel", "Cancel", Style { width: FILL, ..s_btn(ui) }) {
				app.cancel_live_filter();
			}
			end(ui);
		}
		ActiveDialog::Export => {
			text(ui, "dlg-title", "Export As", Style { font_size: 13.0, ..s_label(ui) });
			let (w, h) = (app.doc().width, app.doc().height);
			text(ui, "exp-info", &format!("Canvas: {w} × {h} px · RGB/8"), muted);
			text(ui, "exp-note", "Save crisp standalone SVG (with lossless embedded PNG + live vector text), save lossless PPM, or copy a PNG Data URL directly to your clipboard.", muted);

			if button_with_id(ui, "exp-svg", "Save SVG + Embedded PNG…", Style { width: FILL, ..s_accent_btn(ui) }) {
				let svg = codecs::export_svg(app.doc());
				app.save_text_export(ui, svg, "SVG");
				app.dialog = ActiveDialog::None;
			}
			if button_with_id(ui, "exp-ppm", "Save Lossless PPM (P3)…", Style { width: FILL, ..s_btn(ui) }) {
				let ppm = codecs::export_ppm_p3(app.doc());
				app.save_text_export(ui, ppm, "PPM");
				app.dialog = ActiveDialog::None;
			}
			if button_with_id(ui, "exp-png-clip", "Copy PNG Data URL to Clipboard", Style { width: FILL, ..s_btn(ui) }) {
				let uri = codecs::export_png_data_uri(app.doc());
				if set_clipboard_text(ui, &uri) {
					app.status = format!("Copied PNG Data URL ({} KB) to clipboard!", uri.len() / 1024);
				} else {
					app.status = "Clipboard copy refused.".into();
				}
			}
			if button_with_id(ui, "exp-close", "Close", Style { width: FILL, ..small }) {
				app.dialog = ActiveDialog::None;
			}
		}
		ActiveDialog::Shortcuts => {
			text(ui, "dlg-title", "PhotoSuite Shortcuts", Style { font_size: 13.0, ..s_label(ui) });
			vertical_scroll_area(ui, "sc-scroll", Style { width: FILL, height: FILL, gap: 4.0, ..base });
			for &(k, desc) in &[
				("V", "Move Tool"),
				("M", "Rect / Elliptical Marquee"),
				("L / W", "Lasso / Magic Wand"),
				("C", "Crop Tool (Enter to apply)"),
				("I", "Eyedropper"),
				("B / N / E", "Brush / Pencil / Eraser"),
				("S / R / O", "Clone / Smudge / Dodge-Burn"),
				("G / K", "Paint Bucket / Gradient"),
				("P / T / U", "Pen / Type / Shape"),
				("H / Z", "Hand / Zoom"),
				("X / D", "Swap / Reset FG & BG colors"),
				("+ / − / 0 / 1", "Zoom In / Out / Fit / 100%"),
				("Ctrl+Z / Shift+Z", "Undo / Redo"),
				("Ctrl+N / Ctrl+O", "New / Open Image (PNG/BMP/QOI/TGA/PPM)"),
				("Del / Esc", "Clear Selection / Deselect"),
			] {
				row(ui, k, Style { width: FILL, gap: 6.0, ..base });
				text(ui, "k", k, Style { width: fixed(88.0), text: hex(0x5EA0FFFF), selectable: false, ..base });
				text(ui, "d", desc, muted);
				end(ui);
			}
			end(ui);
			if button_with_id(ui, "sc-close", "Close", Style { width: FILL, ..s_btn(ui) }) {
				app.dialog = ActiveDialog::None;
			}
		}
	}

	end(ui);
}

// ------------------------------------------------------------------ 5. Right Studio Dock

pub fn show_right_dock(ui: &mut Ui, app: &mut App) {
	let base = base_style(ui);
	let panel = get_style(ui, "dock-panel", base);
	let header = get_style(ui, "dock-header", base);

	column(
		ui,
		"right-dock",
		Style {
			width: fixed(304.0),
			height: FILL,
			border_width: 1.0,
			..panel
		},
	);

	// ---- TOP DOCK SECTION (Properties / Adjustments / Color / Histogram / History)
	column(ui, "top-dock", Style { width: FILL, height: fill(1.05), ..base });
	row(ui, "top-dock-tabs", Style { width: FILL, height: fixed(28.0), padding: Padding::xy(4.0, 3.0), gap: 2.0, align: Align::Center, ..header });
	for &(tab, id, label) in &[
		(TopDockTab::Properties, "t-prop", "Props"),
		(TopDockTab::Adjustments, "t-adj", "Adjust"),
		(TopDockTab::Color, "t-col", "Color"),
		(TopDockTab::Histogram, "t-hist", "Hist"),
		(TopDockTab::History, "t-hsty", "History"),
	] {
		let st = if app.top_tab == tab {
			get_style(ui, "dock-tab-active", button_style(ui))
		} else {
			get_style(ui, "dock-tab", button_style(ui))
		};
		if button_with_id(ui, id, label, Style { height: fixed(22.0), padding: Padding::xy(7.0, 1.0), align: Align::Center, justify: Align::Center, ..st }) {
			app.top_tab = tab;
		}
	}
	end(ui);

	vertical_scroll_area(ui, "top-dock-body", Style { width: FILL, height: FILL, padding: Padding::all(10.0), gap: 8.0, ..base });
	match app.top_tab {
		TopDockTab::Properties => show_properties_tab(ui, app),
		TopDockTab::Adjustments => show_adjustments_tab(ui, app),
		TopDockTab::Color => show_color_tab(ui, app),
		TopDockTab::Histogram => show_histogram_tab(ui, app),
		TopDockTab::History => show_history_tab(ui, app),
	}
	end(ui);
	end(ui); // top-dock

	// Divider between Top and Bottom dock
	column(ui, "dock-split", Style { width: FILL, height: fixed(2.0), background: hex(0x1B1B1EFF), ..base });
	end(ui);

	// ---- BOTTOM DOCK SECTION (Layers / Brushes / Filters)
	column(ui, "bot-dock", Style { width: FILL, height: fill(1.0), ..base });
	row(ui, "bot-dock-tabs", Style { width: FILL, height: fixed(28.0), padding: Padding::xy(4.0, 3.0), gap: 2.0, align: Align::Center, ..header });
	for &(tab, id, label) in &[
		(BottomDockTab::Layers, "b-lay", "Layers"),
		(BottomDockTab::Brushes, "b-br", "Brushes"),
		(BottomDockTab::Filters, "b-flt", "Filters"),
	] {
		let st = if app.bottom_tab == tab {
			get_style(ui, "dock-tab-active", button_style(ui))
		} else {
			get_style(ui, "dock-tab", button_style(ui))
		};
		if button_with_id(ui, id, label, Style { height: fixed(22.0), padding: Padding::xy(10.0, 1.0), align: Align::Center, justify: Align::Center, ..st }) {
			app.bottom_tab = tab;
		}
	}
	end(ui);

	match app.bottom_tab {
		BottomDockTab::Layers => show_layers_tab(ui, app),
		BottomDockTab::Brushes => show_brushes_tab(ui, app),
		BottomDockTab::Filters => show_filters_tab(ui, app),
	}
	end(ui); // bot-dock

	end(ui); // right-dock
}

fn show_properties_tab(ui: &mut Ui, app: &mut App) {
	let base = base_style(ui);
	let muted = s_muted(ui);
	let sec = s_section(ui);
	let small = s_small_btn(ui);

	let layer_id = app.doc().active().id;
	let layer_name = app.doc().active().name.clone();
	let layer_sub = app.doc().active().kind_subtitle();

	row(ui, "prop-hdr", Style { width: FILL, gap: 6.0, align: Align::Center, ..base });
	text(ui, "prop-name", &layer_name, Style { width: FILL, font_size: 12.0, ellipsis: true, selectable: false, ..base });
	text(ui, "prop-sub", layer_sub, muted);
	end(ui);

	// Check what kind of layer is active!
	enum KindTag {
		Raster,
		Adjustment,
		Shape,
		Type,
	}
	let tag = match &app.doc().active().kind {
		LayerKind::Raster { .. } => KindTag::Raster,
		LayerKind::Adjustment(_) => KindTag::Adjustment,
		LayerKind::Shape(_) => KindTag::Shape,
		LayerKind::Type(_) => KindTag::Type,
	};

	match tag {
		KindTag::Adjustment => {
			let mut changed = false;
			let mut reset_req = false;
			let fg_now = app.fg;
			let bg_now = app.bg;
			{
				let doc = app.doc_mut();
				let layer = doc.active_mut();
				if let LayerKind::Adjustment(adj) = &mut layer.kind {
					match adj {
						Adjustment::Curves { channel, rgb, red, green, blue, selected_point } => {
							row(ui, "crv-ch", Style { width: FILL, gap: 4.0, ..base });
							for ch in CurveChannel::ALL {
								if button_with_id(ui, ch.label(), ch.label(), Style { width: FILL, ..s_pill(ui, *channel == ch) }) {
									*channel = ch;
								}
							}
							end(ui);

							drawing_area(ui, "curves_graph", Style { width: FILL, height: fixed(164.0), ..base });

							let pts = match *channel {
								CurveChannel::Rgb => rgb,
								CurveChannel::Red => red,
								CurveChannel::Green => green,
								CurveChannel::Blue => blue,
							};
							let sel_info = if let Some(idx) = *selected_point {
								if let Some(&(ix, iy)) = pts.get(idx) {
									format!("In: {}  Out: {}", (ix * 255.0).round() as i32, (iy * 255.0).round() as i32)
								} else {
									"Click graph to add point · Drag to bend".into()
								}
							} else {
								"Click graph to add point · Drag to bend".into()
							};
							text(ui, "crv-info", &sel_info, muted);

							row(ui, "crv-acts", Style { width: FILL, gap: 4.0, ..base });
							if button_with_id(ui, "crv-del", "Del Point", Style { width: FILL, ..small }) {
								if let Some(idx) = *selected_point {
									if idx > 0 && idx + 1 < pts.len() {
										pts.remove(idx);
										*selected_point = None;
										changed = true;
									}
								}
							}
							if button_with_id(ui, "crv-scurve", "S-Curve", Style { width: FILL, ..small }) {
								*pts = vec![(0.0, 0.0), (0.25, 0.19), (0.75, 0.82), (1.0, 1.0)];
								changed = true;
							}
							if button_with_id(ui, "crv-rst", "Reset", Style { width: FILL, ..small }) {
								reset_req = true;
							}
							end(ui);
						}
						Adjustment::Levels { channel, in_black, gamma, in_white, out_black, out_white } => {
							row(ui, "lvl-ch", Style { width: FILL, gap: 4.0, ..base });
							for ch in CurveChannel::ALL {
								if button_with_id(ui, ch.label(), ch.label(), Style { width: FILL, ..s_pill(ui, *channel == ch) }) {
									*channel = ch;
								}
							}
							end(ui);
							drawing_area(ui, "levels_graph", Style { width: FILL, height: fixed(106.0), ..base });

							text(ui, "lvl-ib-l", &format!("Input Black: {in_black}"), muted);
							if slider(ui, "lvl-ib", in_black, 0..=245, 1, Style { width: FILL, ..base }) {
								if *in_black >= *in_white { *in_white = (*in_black + 5).min(255); }
								changed = true;
							}
							let mut g100 = (*gamma * 100.0).round() as i32;
							text(ui, "lvl-g-l", &format!("Gamma: {:.2}", *gamma), muted);
							if slider(ui, "lvl-g", &mut g100, 20..=300, 2, Style { width: FILL, ..base }) {
								*gamma = g100 as f32 / 100.0;
								changed = true;
							}
							text(ui, "lvl-iw-l", &format!("Input White: {in_white}"), muted);
							if slider(ui, "lvl-iw", in_white, 10..=255, 1, Style { width: FILL, ..base }) {
								if *in_white <= *in_black { *in_black = (*in_white - 5).max(0); }
								changed = true;
							}
							row(ui, "lvl-out-r", Style { width: FILL, gap: 6.0, ..base });
							text(ui, "lvl-ob-l", &format!("Out: {out_black}–{out_white}"), muted);
							end(ui);
							if slider(ui, "lvl-ob", out_black, 0..=255, 1, Style { width: FILL, ..base }) { changed = true; }
							if slider(ui, "lvl-ow", out_white, 0..=255, 1, Style { width: FILL, ..base }) { changed = true; }
							row(ui, "lvl-acts", Style { width: FILL, gap: 4.0, ..base });
							if button_with_id(ui, "lvl-auto", "Auto", Style { width: FILL, ..small }) {
								*in_black = 14;
								*gamma = 1.08;
								*in_white = 240;
								*out_black = 0;
								*out_white = 255;
								changed = true;
							}
							if button_with_id(ui, "lvl-rst", "Reset Levels", Style { width: FILL, ..small }) { reset_req = true; }
							end(ui);
						}
						Adjustment::BrightnessContrast { brightness, contrast } => {
							text(ui, "bc-b-l", &format!("Brightness: {brightness}"), muted);
							if slider(ui, "bc-b", brightness, -100..=100, 1, Style { width: FILL, ..base }) { changed = true; }
							text(ui, "bc-c-l", &format!("Contrast: {contrast}"), muted);
							if slider(ui, "bc-c", contrast, -100..=100, 1, Style { width: FILL, ..base }) { changed = true; }
							if button_with_id(ui, "bc-rst", "Reset", Style { width: FILL, ..small }) { reset_req = true; }
						}
						Adjustment::HueSaturation { hue, saturation, lightness, colorize } => {
							text(ui, "hs-h-l", &format!("Hue: {hue}°"), muted);
							if slider(ui, "hs-h", hue, -180..=180, 1, Style { width: FILL, ..base }) { changed = true; }
							text(ui, "hs-s-l", &format!("Saturation: {saturation}"), muted);
							if slider(ui, "hs-s", saturation, -100..=100, 1, Style { width: FILL, ..base }) { changed = true; }
							text(ui, "hs-l-l", &format!("Lightness: {lightness}"), muted);
							if slider(ui, "hs-l", lightness, -100..=100, 1, Style { width: FILL, ..base }) { changed = true; }
							row(ui, "hs-row", Style { width: FILL, gap: 4.0, ..base });
							if button_with_id(ui, "hs-col", if *colorize { "✓ Colorize" } else { "Colorize" }, Style { width: FILL, ..s_pill(ui, *colorize) }) {
								*colorize = !*colorize;
								changed = true;
							}
							if button_with_id(ui, "hs-rst", "Reset", Style { width: FILL, ..small }) { reset_req = true; }
							end(ui);
						}
						Adjustment::Vibrance { vibrance, saturation } => {
							text(ui, "vb-v-l", &format!("Vibrance: {vibrance}"), muted);
							if slider(ui, "vb-v", vibrance, -100..=100, 1, Style { width: FILL, ..base }) { changed = true; }
							text(ui, "vb-s-l", &format!("Saturation: {saturation}"), muted);
							if slider(ui, "vb-s", saturation, -100..=100, 1, Style { width: FILL, ..base }) { changed = true; }
							if button_with_id(ui, "vb-rst", "Reset", Style { width: FILL, ..small }) { reset_req = true; }
						}
						Adjustment::Exposure { exposure, offset, gamma } => {
							let mut e100 = (*exposure * 100.0).round() as i32;
							text(ui, "ex-e-l", &format!("Exposure: {:+.2} EV", *exposure), muted);
							if slider(ui, "ex-e", &mut e100, -300..=300, 5, Style { width: FILL, ..base }) {
								*exposure = e100 as f32 / 100.0;
								changed = true;
							}
							let mut o100 = (*offset * 100.0).round() as i32;
							text(ui, "ex-o-l", &format!("Offset: {:+.2}", *offset), muted);
							if slider(ui, "ex-o", &mut o100, -40..=40, 1, Style { width: FILL, ..base }) {
								*offset = o100 as f32 / 100.0;
								changed = true;
							}
							let mut g100 = (*gamma * 100.0).round() as i32;
							text(ui, "ex-g-l", &format!("Gamma: {:.2}", *gamma), muted);
							if slider(ui, "ex-g", &mut g100, 25..=250, 2, Style { width: FILL, ..base }) {
								*gamma = g100 as f32 / 100.0;
								changed = true;
							}
							if button_with_id(ui, "ex-rst", "Reset", Style { width: FILL, ..small }) { reset_req = true; }
						}
						Adjustment::ColorBalance { cyan_red, magenta_green, yellow_blue } => {
							text(ui, "cb-r-l", &format!("Cyan — Red: {cyan_red}"), muted);
							if slider(ui, "cb-r", cyan_red, -100..=100, 1, Style { width: FILL, ..base }) { changed = true; }
							text(ui, "cb-g-l", &format!("Magenta — Green: {magenta_green}"), muted);
							if slider(ui, "cb-g", magenta_green, -100..=100, 1, Style { width: FILL, ..base }) { changed = true; }
							text(ui, "cb-b-l", &format!("Yellow — Blue: {yellow_blue}"), muted);
							if slider(ui, "cb-b", yellow_blue, -100..=100, 1, Style { width: FILL, ..base }) { changed = true; }
							if button_with_id(ui, "cb-rst", "Reset", Style { width: FILL, ..small }) { reset_req = true; }
						}
						Adjustment::BlackAndWhite { reds, yellows, greens, cyans, blues, magentas } => {
							for (id, name, val) in [
								("bw-r", "Reds", reds),
								("bw-y", "Yellows", yellows),
								("bw-g", "Greens", greens),
								("bw-c", "Cyans", cyans),
								("bw-b", "Blues", blues),
								("bw-m", "Magentas", magentas),
							] {
								text(ui, &format!("{id}-l"), &format!("{name}: {val}%"), muted);
								if slider(ui, id, val, -50..=180, 5, Style { width: FILL, ..base }) { changed = true; }
							}
							if button_with_id(ui, "bw-rst", "Reset", Style { width: FILL, ..small }) { reset_req = true; }
						}
						Adjustment::PhotoFilter { color, density, preserve_luma } => {
							text(ui, "pf-d-l", &format!("Density: {density}%"), muted);
							if slider(ui, "pf-d", density, 0..=100, 1, Style { width: FILL, ..base }) { changed = true; }
							grid(ui, "pf-pre", 2, Style { width: FILL, gap: 4.0, ..base });
							for &(lbl, c) in &[
								("Warming 85", Rgba8::rgb(236, 138, 0)),
								("Cooling 80", Rgba8::rgb(0, 109, 255)),
								("Sepia", Rgba8::rgb(172, 122, 51)),
								("Use FG", fg_now),
							] {
								if button_with_id(ui, lbl, lbl, Style { width: FILL, ..small }) {
									*color = c;
									changed = true;
								}
							}
							end(ui);
							if button_with_id(ui, "pf-pl", if *preserve_luma { "✓ Preserve Luminosity" } else { "Preserve Luminosity" }, Style { width: FILL, ..s_pill(ui, *preserve_luma) }) {
								*preserve_luma = !*preserve_luma;
								changed = true;
							}
						}
						Adjustment::GradientMap { dark, mid, light } => {
							text(ui, "gm-note", "Maps image luminance through a 3-stop studio gradient.", muted);
							grid(ui, "gm-pre", 2, Style { width: FILL, gap: 4.0, ..base });
							if button_with_id(ui, "gm-dusk", "Cinema Dusk", Style { width: FILL, ..small }) {
								*dark = Rgba8::rgb(18, 28, 64);
								*mid = Rgba8::rgb(186, 62, 114);
								*light = Rgba8::rgb(255, 224, 152);
								changed = true;
							}
							if button_with_id(ui, "gm-cyber", "Cyber Teal", Style { width: FILL, ..small }) {
								*dark = Rgba8::rgb(10, 16, 36);
								*mid = Rgba8::rgb(14, 165, 233);
								*light = Rgba8::rgb(240, 253, 250);
								changed = true;
							}
							if button_with_id(ui, "gm-gold", "Noir Gold", Style { width: FILL, ..small }) {
								*dark = Rgba8::rgb(12, 12, 14);
								*mid = Rgba8::rgb(140, 102, 42);
								*light = Rgba8::rgb(255, 240, 196);
								changed = true;
							}
							if button_with_id(ui, "gm-fgbg", "FG → BG", Style { width: FILL, ..small }) {
								*dark = fg_now;
								*mid = Rgba8::rgb(
									((fg_now.r as u16 + bg_now.r as u16) / 2) as u8,
									((fg_now.g as u16 + bg_now.g as u16) / 2) as u8,
									((fg_now.b as u16 + bg_now.b as u16) / 2) as u8,
								);
								*light = bg_now;
								changed = true;
							}
							end(ui);
						}
						Adjustment::Posterize { levels } => {
							text(ui, "ps-l", &format!("Color Levels: {levels}"), muted);
							if slider(ui, "ps-s", levels, 2..=32, 1, Style { width: FILL, ..base }) { changed = true; }
						}
						Adjustment::Threshold { level } => {
							text(ui, "th-l", &format!("Threshold Level: {level}"), muted);
							if slider(ui, "th-s", level, 1..=254, 1, Style { width: FILL, ..base }) { changed = true; }
						}
						Adjustment::Invert => {
							text(ui, "inv-n", "Inverts all colors below this layer non-destructively.", muted);
						}
					}
					if reset_req {
						adj.reset();
						changed = true;
					}
				}
				if changed {
					doc.dirty = true;
				}
			}
		}
		KindTag::Type => {
			let cur_text = if let LayerKind::Type(t) = &app.doc().active().kind {
				t.text.clone()
			} else {
				String::new()
			};
			text(ui, "tp-sec", "TEXT CONTENT", sec);
			let field_style = Style { width: FILL, height: fixed(28.0), padding: Padding::xy(6.0, 4.0), ..get_style(ui, "field", base) };
			let edited = text_field(ui, "type-content-input", TextFieldOptions { hint: "Type text…", ..Default::default() }, field_style);
			let just_synced = if app.synced_type_layer_id != Some(layer_id) {
				set_text_box_text(ui, "type-content-input", &cur_text);
				app.synced_type_layer_id = Some(layer_id);
				true
			} else {
				false
			};
			let new_text = text_box_text(ui, "type-content-input").to_string();

			let fg_now = app.fg;
			let mut text_modified = false;
			let doc = app.doc_mut();
			if let LayerKind::Type(t) = &mut doc.active_mut().kind {
				if !just_synced && edited && new_text != t.text {
					t.text = new_text;
					text_modified = true;
				}

				text(ui, "tp-font-sec", "TYPOGRAPHY", sec);
				grid(ui, "tp-fonts", 2, Style { width: FILL, gap: 4.0, ..base });
				for (fi, &fam) in FONT_FAMILIES.iter().enumerate() {
					if button_with_id(ui, fam, fam, Style { width: FILL, ..s_pill(ui, t.font_index == fi) }) {
						t.font_index = fi;
					}
				}
				end(ui);

				let mut sz = t.size.round() as i32;
				text(ui, "tp-sz-l", &format!("Font Size: {sz} pt"), muted);
				if slider(ui, "tp-sz", &mut sz, 8..=160, 1, Style { width: FILL, ..base }) {
					t.size = sz as f32;
				}

				row(ui, "tp-style-r", Style { width: FILL, gap: 4.0, ..base });
				if button_with_id(ui, "tp-b", "Bold", Style { width: FILL, ..s_pill(ui, t.bold) }) {
					t.bold = !t.bold;
				}
				if button_with_id(ui, "tp-i", "Italic", Style { width: FILL, ..s_pill(ui, t.italic) }) {
					t.italic = !t.italic;
				}
				if button_with_id(ui, "tp-fg", "Set FG", Style { width: FILL, ..small }) {
					t.color = fg_now;
				}
				end(ui);

				row(ui, "tp-align-r", Style { width: FILL, gap: 4.0, ..base });
				for &(al, id, lbl) in &[(TextAlign::Left, "al-l", "Left"), (TextAlign::Center, "al-c", "Center"), (TextAlign::Right, "al-r", "Right")] {
					if button_with_id(ui, id, lbl, Style { width: FILL, ..s_pill(ui, t.align == al) }) {
						t.align = al;
					}
				}
				end(ui);
			}
			if text_modified {
				doc.modified = true;
			}
			if button_with_id(ui, "tp-fx-btn", "Edit Layer Style (Glow / Shadow / Stroke)…", Style { width: FILL, ..small }) {
				app.open_layer_style_dialog(FxSection::DropShadow);
			}
		}
		KindTag::Shape => {
			let fg_now = app.fg;
			let bg_now = app.bg;
			let mut changed = false;
			{
				let doc = app.doc_mut();
				if let LayerKind::Shape(s) = &mut doc.active_mut().kind {
					row(ui, "sh-tog", Style { width: FILL, gap: 4.0, ..base });
					if button_with_id(ui, "sh-f-on", "Fill", Style { width: FILL, ..s_pill(ui, s.fill_enabled) }) {
						s.fill_enabled = !s.fill_enabled;
						changed = true;
					}
					if button_with_id(ui, "sh-g-on", "Gradient", Style { width: FILL, ..s_pill(ui, s.gradient_enabled) }) {
						s.gradient_enabled = !s.gradient_enabled;
						changed = true;
					}
					if button_with_id(ui, "sh-s-on", "Stroke", Style { width: FILL, ..s_pill(ui, s.stroke_enabled) }) {
						s.stroke_enabled = !s.stroke_enabled;
						changed = true;
					}
					end(ui);

					row(ui, "sh-cols", Style { width: FILL, gap: 4.0, ..base });
					if button_with_id(ui, "sh-fill-fg", "Fill = FG", Style { width: FILL, ..small }) {
						s.fill_color = fg_now;
						changed = true;
					}
					if button_with_id(ui, "sh-str-bg", "Stroke = BG", Style { width: FILL, ..small }) {
						s.stroke_color = bg_now;
						changed = true;
					}
					end(ui);

					if s.kind == ShapeKind::Rectangle {
						let mut rad = s.corner_radius.round() as i32;
						text(ui, "sh-rad-l", &format!("Corner Radius: {rad}px"), muted);
						if slider(ui, "sh-rad", &mut rad, 0..=100, 1, Style { width: FILL, ..base }) {
							s.corner_radius = rad as f32;
							changed = true;
						}
					}
					if matches!(s.kind, ShapeKind::Polygon | ShapeKind::Star) {
						let mut sd = s.sides as i32;
						text(ui, "sh-sd-l", &format!("Sides / Points: {sd}"), muted);
						if slider(ui, "sh-sd", &mut sd, 3..=14, 1, Style { width: FILL, ..base }) {
							s.sides = sd as u32;
							changed = true;
						}
					}
					let mut sw = s.stroke_width.round() as i32;
					text(ui, "sh-sw-l", &format!("Stroke Width: {sw}px"), muted);
					if slider(ui, "sh-sw", &mut sw, 1..=30, 1, Style { width: FILL, ..base }) {
						s.stroke_width = sw as f32;
						changed = true;
					}
				}
				if changed {
					doc.dirty = true;
				}
			}
			row(ui, "sh-acts", Style { width: FILL, gap: 4.0, ..base });
			if button_with_id(ui, "sh-fx", "Layer Style (fx)", Style { width: FILL, ..small }) {
				app.open_layer_style_dialog(FxSection::DropShadow);
			}
			if button_with_id(ui, "sh-rast", "Rasterize", Style { width: FILL, ..small }) {
				tools::rasterize_active_layer(app.doc_mut());
				app.status = "Rasterized Shape layer to pixels.".into();
			}
			end(ui);
		}
		KindTag::Raster => {
			text(ui, "px-sec", "QUICK ACTIONS", sec);
			grid(ui, "px-acts", 2, Style { width: FILL, gap: 4.0, ..base });
			if button_with_id(ui, "px-fill-fg", "Fill FG Color", Style { width: FILL, ..small }) {
				let fg = app.fg;
				tools::fill_active_layer(app.doc_mut(), fg);
			}
			if button_with_id(ui, "px-auto-tone", "Auto Tone", Style { width: FILL, ..small }) {
				let idx = app.doc().active_layer;
				let (w, h) = (app.doc().width, app.doc().height);
				let sel = app.doc().selection.clone();
				if let LayerKind::Raster { pixels } = &mut app.doc_mut().layers[idx].kind {
					filters::auto_tone(pixels, &sel, w, h);
					app.doc_mut().dirty = true;
					app.doc_mut().push_history("Auto Tone");
					app.status = "Applied Auto Tone.".into();
				}
			}
			if button_with_id(ui, "px-fx", "Layer Style (fx)", Style { width: FILL, ..small }) {
				app.open_layer_style_dialog(FxSection::DropShadow);
			}
			if button_with_id(ui, "px-blur", "Gaussian Blur…", Style { width: FILL, ..small }) {
				app.open_filter_dialog(FilterKind::GaussianBlur);
			}
			if button_with_id(ui, "px-sharp", "Sharpen…", Style { width: FILL, ..small }) {
				app.open_filter_dialog(FilterKind::UnsharpMask);
			}
			if button_with_id(ui, "px-clear", "Clear Layer", Style { width: FILL, ..small }) {
				tools::clear_selection_pixels(app.doc_mut());
			}
			end(ui);

			if app.doc().active().mask.is_some() {
				text(ui, "msk-sec", "LAYER MASK", sec);
				let editing_mask = app.doc().active().editing_mask;
				let inv = app.doc().active().mask.as_ref().map(|m| m.inverted).unwrap_or(false);
				row(ui, "msk-r", Style { width: FILL, gap: 4.0, ..base });
				if button_with_id(ui, "msk-ed", if editing_mask { "● Editing Mask" } else { "Edit Mask" }, Style { width: FILL, ..s_pill(ui, editing_mask) }) {
					app.doc_mut().active_mut().editing_mask = !editing_mask;
				}
				if button_with_id(ui, "msk-inv", if inv { "✓ Inverted" } else { "Invert Mask" }, Style { width: FILL, ..small }) {
					if let Some(m) = &mut app.doc_mut().active_mut().mask {
						m.inverted = !m.inverted;
					}
					app.doc_mut().dirty = true;
				}
				end(ui);
			}
		}
	}
}

fn show_adjustments_tab(ui: &mut Ui, app: &mut App) {
	let base = base_style(ui);
	let small = s_small_btn(ui);
	text(ui, "adj-note", "Click to add a live non-destructive Adjustment Layer:", s_muted(ui));

	grid(ui, "adj-grid", 2, Style { width: FILL, gap: 5.0, ..base });
	let items: [(&str, fn() -> Adjustment); 13] = [
		("Curves", Adjustment::default_curves),
		("Levels", Adjustment::default_levels),
		("Brightness/Contrast", Adjustment::default_brightness_contrast),
		("Hue/Saturation", Adjustment::default_hue_sat),
		("Vibrance", Adjustment::default_vibrance),
		("Exposure", Adjustment::default_exposure),
		("Color Balance", Adjustment::default_color_balance),
		("Black & White", Adjustment::default_bw),
		("Photo Filter", Adjustment::default_photo_filter),
		("Gradient Map", Adjustment::default_gradient_map),
		("Posterize", || Adjustment::Posterize { levels: 6 }),
		("Threshold", || Adjustment::Threshold { level: 128 }),
		("Invert", || Adjustment::Invert),
	];
	for &(name, ctor) in &items {
		if button_with_id(ui, name, name, Style { width: FILL, ..small }) {
			let id = app.doc_mut().alloc_layer_id();
			let layer = Layer::new_adjustment(id, format!("{name} {id}"), ctor());
			app.doc_mut().add_layer_above_active(layer, &format!("Add {name}"));
			app.top_tab = TopDockTab::Properties;
			app.status = format!("Added live {name} adjustment layer.");
		}
	}
	end(ui);
}

fn show_color_tab(ui: &mut Ui, app: &mut App) {
	let base = base_style(ui);
	let muted = s_muted(ui);
	let small = s_small_btn(ui);

	drawing_area(ui, "color_picker", Style { width: FILL, height: fixed(142.0), ..base });

	// RGB sliders
	let mut r = app.fg.r as i32;
	let mut g = app.fg.g as i32;
	let mut b = app.fg.b as i32;
	let mut rgb_changed = false;

	row(ui, "rgb-r", Style { width: FILL, gap: 6.0, align: Align::Center, ..base });
	text(ui, "rl", &format!("R {:>3}", r), Style { width: fixed(36.0), ..muted });
	if slider(ui, "sl-r", &mut r, 0..=255, 1, Style { width: FILL, ..base }) { rgb_changed = true; }
	end(ui);

	row(ui, "rgb-g", Style { width: FILL, gap: 6.0, align: Align::Center, ..base });
	text(ui, "gl", &format!("G {:>3}", g), Style { width: fixed(36.0), ..muted });
	if slider(ui, "sl-g", &mut g, 0..=255, 1, Style { width: FILL, ..base }) { rgb_changed = true; }
	end(ui);

	row(ui, "rgb-b", Style { width: FILL, gap: 6.0, align: Align::Center, ..base });
	text(ui, "bl", &format!("B {:>3}", b), Style { width: fixed(36.0), ..muted });
	if slider(ui, "sl-b", &mut b, 0..=255, 1, Style { width: FILL, ..base }) { rgb_changed = true; }
	end(ui);

	if rgb_changed {
		app.set_fg(Rgba8::rgb(r as u8, g as u8, b as u8));
	}

	row(ui, "hex-row", Style { width: FILL, gap: 6.0, align: Align::Center, ..base });
	text(ui, "hex-v", &format!("FG {}", app.fg.to_hex()), get_style(ui, "mono-text", base));
	if button_with_id(ui, "copy-hex", "Copy", small) {
		let h = app.fg.to_hex();
		let _ = set_clipboard_text(ui, &h);
		app.status = format!("Copied {h} to clipboard.");
	}
	if button_with_id(ui, "swap-col", "Swap", small) {
		app.swap_fg_bg();
	}
	end(ui);

	// 24 Studio Swatches
	text(ui, "sw-sec", "SWATCHES", s_section(ui));
	grid(ui, "swatches", 8, Style { width: FILL, gap: 3.0, ..base });
	for (i, &c) in STUDIO_SWATCHES.iter().enumerate() {
		let selected = c == app.fg;
		let st = Style {
			width: FILL,
			height: fixed(18.0),
			background: c.to_color(),
			border: if selected { hex(0xFFFFFFFF) } else { hex(0x16161AFF) },
			border_width: if selected { 2.0 } else { 1.0 },
			rounding: 3.0,
			..base
		};
		if button_with_id(ui, &format!("sw-{i}"), "", st) {
			app.set_fg(c);
		}
	}
	end(ui);
}

fn show_histogram_tab(ui: &mut Ui, app: &mut App) {
	let base = base_style(ui);
	let muted = s_muted(ui);

	row(ui, "hist-ch", Style { width: FILL, gap: 3.0, ..base });
	for ch in HistChannel::ALL {
		if button_with_id(ui, ch.label(), ch.label(), Style { width: FILL, ..s_pill(ui, app.hist_channel == ch) }) {
			app.hist_channel = ch;
		}
	}
	end(ui);

	drawing_area(ui, "histogram", Style { width: FILL, height: fixed(118.0), ..base });

	let h = &app.doc().histogram;
	grid(ui, "hist-stats", 2, Style { width: FILL, gap: 4.0, ..base });
	text(ui, "hs-m", &format!("Mean: {:.2}", h.mean), muted);
	text(ui, "hs-sd", &format!("Std Dev: {:.2}", h.std_dev), muted);
	text(ui, "hs-md", &format!("Median: {}", h.median), muted);
	text(ui, "hs-px", &format!("Pixels: {}", h.pixels), muted);
	end(ui);
}

fn show_history_tab(ui: &mut Ui, app: &mut App) {
	let base = base_style(ui);
	let small = s_small_btn(ui);

	row(ui, "hist-ur", Style { width: FILL, gap: 4.0, ..base });
	if button_with_id(ui, "h-undo", "↶ Undo", Style { width: FILL, disabled: app.doc().history_index == 0, ..small }) {
		app.doc_mut().undo();
	}
	if button_with_id(ui, "h-redo", "↷ Redo", Style { width: FILL, disabled: app.doc().history_index + 1 >= app.doc().history.len(), ..small }) {
		app.doc_mut().redo();
	}
	end(ui);

	let mut jump = None;
	let cur = app.doc().history_index;
	for (i, entry) in app.doc().history.iter().enumerate() {
		let is_cur = i == cur;
		let is_future = i > cur;
		let st = if is_cur {
			get_style(ui, "layer-row-selected", button_style(ui))
		} else {
			get_style(ui, "layer-row", button_style(ui))
		};
		let txt_col = if is_future { hex(0x70747EFF) } else { hex(0xE6E7EAFF) };
		if button_with_id(
			ui,
			&format!("he-{i}"),
			&format!("{}. {}", i + 1, entry.label),
			Style {
				width: FILL,
				height: fixed(22.0),
				padding: Padding::xy(8.0, 1.0),
				justify: Align::Start,
				align: Align::Center,
				text: txt_col,
				..st
			},
		) {
			jump = Some(i);
		}
	}
	if let Some(idx) = jump {
		app.doc_mut().restore_history(idx);
		app.status = format!("Restored history state #{}.", idx + 1);
	}
}

// ------------------------------------------------------------------ Bottom Dock: Layers / Brushes / Filters

fn show_layers_tab(ui: &mut Ui, app: &mut App) {
	let base = base_style(ui);
	let muted = s_muted(ui);
	let small = s_small_btn(ui);

	column(ui, "layers-wrap", Style { width: FILL, height: FILL, padding: Padding::all(8.0), gap: 6.0, ..base });

	// Blend Mode dropdown + Opacity + Fill + Lock bar
	let (cur_blend, cur_op, cur_fill, cur_lock, cur_clip) = {
		let l = app.doc().active();
		(l.blend, (l.opacity * 100.0).round() as i32, (l.fill_opacity * 100.0).round() as i32, l.locked, l.clipping_mask)
	};

	row(ui, "lay-top-ctl", Style { width: FILL, gap: 6.0, align: Align::Center, ..base });
	button_with_id(
		ui,
		"blend-mode-btn",
		&format!("{}  ▾", cur_blend.label()),
		Style { width: fixed(132.0), height: fixed(24.0), padding: Padding::xy(8.0, 2.0), justify: Align::Start, align: Align::Center, ..button_style(ui) },
	);
	let mut op = cur_op;
	text(ui, "lay-op-l", &format!("Op {op}%"), muted);
	if slider(ui, "lay-op", &mut op, 0..=100, 1, Style { width: FILL, ..base }) {
		app.doc_mut().active_mut().opacity = op as f32 / 100.0;
		app.doc_mut().dirty = true;
	}
	end(ui);

	row(ui, "lay-sub-ctl", Style { width: FILL, gap: 4.0, align: Align::Center, ..base });
	if button_with_id(ui, "lay-lock", if cur_lock { "🔒 Locked" } else { "Lock" }, s_pill(ui, cur_lock)) {
		let doc = app.doc_mut();
		doc.active_mut().locked = !cur_lock;
	}
	if button_with_id(ui, "lay-clip", if cur_clip { "↳ Clipped" } else { "Clip" }, s_pill(ui, cur_clip)) {
		let doc = app.doc_mut();
		doc.active_mut().clipping_mask = !cur_clip;
		doc.dirty = true;
	}
	let mut fill_v = cur_fill;
	text(ui, "lay-fl-l", &format!("Fill {fill_v}%"), muted);
	if slider(ui, "lay-fl", &mut fill_v, 0..=100, 1, Style { width: FILL, ..base }) {
		app.doc_mut().active_mut().fill_opacity = fill_v as f32 / 100.0;
		app.doc_mut().dirty = true;
	}
	end(ui);

	// Scrollable Layer Stack (rendered top-to-bottom like Photoshop / PhotoCraft!)
	vertical_scroll_area(ui, "layer-list", Style { width: FILL, height: FILL, gap: 3.0, ..base });
	let mut select_idx = None;
	let mut toggle_vis = None;
	let mut toggle_edit_mask = None;
	let mut open_fx_idx = None;

	let active_idx = app.doc().active_layer;
	let count = app.doc().layers.len();
	for i in (0..count).rev() {
		let layer = &app.doc().layers[i];
		let is_sel = i == active_idx;
		let row_style = if is_sel {
			get_style(ui, "layer-row-selected", button_style(ui))
		} else {
			get_style(ui, "layer-row", button_style(ui))
		};
		push_id(ui, &format!("lr-{}", layer.id));

		row(ui, "r", Style { width: FILL, height: fixed(32.0), padding: Padding::xy(4.0, 2.0), gap: 4.0, align: Align::Center, ..row_style });

		// Eye visibility button
		let eye_lbl = if layer.visible { "👁" } else { "·" };
		if button_with_id(
			ui,
			"eye",
			eye_lbl,
			Style {
				width: fixed(22.0),
				height: fixed(24.0),
				padding: Padding::all(0.0),
				align: Align::Center,
				justify: Align::Center,
				text: if layer.visible { hex(0xE6E7EAFF) } else { hex(0x646872FF) },
				..get_style(ui, "quiet-btn", button_style(ui))
			},
		) {
			toggle_vis = Some(i);
		}

		if layer.clipping_mask {
			text(ui, "clp", "↳", Style { text: hex(0x60A5FAFF), selectable: false, ..base });
		}

		// Kind badge
		let badge_bg = match &layer.kind {
			LayerKind::Raster { .. } => hex(0x384252FF),
			LayerKind::Adjustment(_) => hex(0x4C355CFF),
			LayerKind::Shape(_) => hex(0x274D46FF),
			LayerKind::Type(_) => hex(0x523B26FF),
		};
		if button_row(
			ui,
			"sel",
			Style {
				width: FILL,
				height: fixed(26.0),
				padding: Padding::xy(4.0, 1.0),
				gap: 6.0,
				align: Align::Center,
				background: hex(0x00000000),
				border_width: 0.0,
				..base
			},
		) {
			select_idx = Some(i);
		}
		column(ui, "bdg", Style { width: fixed(26.0), height: fixed(20.0), background: badge_bg, rounding: 3.0, align: Align::Center, justify: Align::Center, ..base });
		text(ui, "bt", layer.kind_badge(), Style { font_size: 9.0, text: hex(0xF0F2F5FF), selectable: false, ..base });
		end(ui);

		column(ui, "nm", Style { width: FILL, gap: 0.0, ..base });
		text(ui, "n1", &layer.name, Style { font_size: 11.0, ellipsis: true, selectable: false, ..base });
		let sub = if layer.blend != BlendMode::Normal {
			format!("{} · {}", layer.kind_subtitle(), layer.blend.label())
		} else {
			layer.kind_subtitle().into()
		};
		text(ui, "n2", &sub, Style { font_size: 9.5, text: hex(0x8E929DFF), ellipsis: true, selectable: false, ..base });
		end(ui);
		end(ui); // sel button_row

		// Mask badge if present
		if layer.mask.is_some() {
			if button_with_id(
				ui,
				"msk",
				"M",
				Style {
					width: fixed(20.0),
					height: fixed(20.0),
					padding: Padding::all(0.0),
					..s_pill(ui, layer.editing_mask)
				},
			) {
				toggle_edit_mask = Some(i);
			}
		}

		// fx badge if styles enabled
		if layer.style.has_any_enabled() {
			if button_with_id(
				ui,
				"fx",
				"fx",
				Style {
					width: fixed(22.0),
					height: fixed(20.0),
					padding: Padding::all(0.0),
					text: hex(0x60A5FAFF),
					..get_style(ui, "quiet-btn", button_style(ui))
				},
			) {
				open_fx_idx = Some(i);
			}
		}

		end(ui); // row
		pop_id(ui);
	}
	end(ui); // layer-list

	if let Some(i) = select_idx {
		app.doc_mut().active_layer = i;
		app.synced_type_layer_id = None;
	}
	if let Some(i) = toggle_vis {
		let doc = app.doc_mut();
		doc.layers[i].visible = !doc.layers[i].visible;
		doc.dirty = true;
	}
	if let Some(i) = toggle_edit_mask {
		let doc = app.doc_mut();
		doc.active_layer = i;
		doc.layers[i].editing_mask = !doc.layers[i].editing_mask;
		app.status = if doc.layers[i].editing_mask {
			"Editing Layer Mask (paint Black to hide, White to reveal).".into()
		} else {
			"Editing Layer Pixels.".into()
		};
	}
	if let Some(i) = open_fx_idx {
		app.doc_mut().active_layer = i;
		app.open_layer_style_dialog(FxSection::DropShadow);
	}

	// Bottom Layer Action Bar (fx · Mask · +Adj · +Layer · Dup · ↑ · ↓ · Merge · Del)
	row(ui, "lay-actions", Style { width: FILL, gap: 3.0, align: Align::Center, ..base });
	if button_with_id(ui, "la-fx", "fx", Style { width: FILL, ..small }) {
		app.open_layer_style_dialog(FxSection::DropShadow);
	}
	if button_with_id(ui, "la-mask", "+Mask", Style { width: FILL, ..small }) {
		let (w, h) = (app.doc().width, app.doc().height);
		let mask = LayerMask::from_selection(&app.doc().selection, w, h);
		let doc = app.doc_mut();
		doc.active_mut().mask = Some(mask);
		doc.active_mut().editing_mask = true;
		doc.dirty = true;
		doc.push_history("Add Layer Mask");
		app.status = "Added Layer Mask (paint Black/White with Brush).".into();
	}
	if button_with_id(ui, "la-adj", "+Adj", Style { width: FILL, ..small }) {
		app.top_tab = TopDockTab::Adjustments;
	}
	if button_with_id(ui, "la-new", "+Px", Style { width: FILL, ..s_accent_btn(ui) }) {
		let id = app.doc_mut().alloc_layer_id();
		let (w, h) = (app.doc().width, app.doc().height);
		app.doc_mut().add_layer_above_active(Layer::new_raster(id, format!("Layer {id}"), w, h, Rgba8::TRANSPARENT), "New Layer");
	}
	if button_with_id(ui, "la-dup", "Dup", Style { width: FILL, ..small }) {
		app.doc_mut().duplicate_active_layer();
	}
	if button_with_id(ui, "la-up", "↑", Style { width: fixed(24.0), ..small }) {
		app.doc_mut().move_active_layer(1);
	}
	if button_with_id(ui, "la-dn", "↓", Style { width: fixed(24.0), ..small }) {
		app.doc_mut().move_active_layer(-1);
	}
	if button_with_id(ui, "la-del", "🗑", Style { width: fixed(26.0), ..small }) {
		if !app.doc_mut().delete_active_layer() {
			app.status = "Cannot delete the last layer.".into();
		}
	}
	end(ui);

	end(ui); // layers-wrap
}

fn show_brushes_tab(ui: &mut Ui, app: &mut App) {
	let base = base_style(ui);
	let muted = s_muted(ui);

	vertical_scroll_area(ui, "brushes-body", Style { width: FILL, height: FILL, padding: Padding::all(10.0), gap: 7.0, ..base });
	text(ui, "br-sec", "BRUSH PRESETS", s_section(ui));
	grid(ui, "br-grid", 2, Style { width: FILL, gap: 4.0, ..base });
	for preset in BrushPreset::ALL {
		if button_with_id(ui, preset.label(), preset.label(), Style { width: FILL, ..s_pill(ui, app.settings.brush_preset == preset) }) {
			app.settings.apply_preset(preset);
			app.tool = if preset == BrushPreset::Pixel { ToolKind::Pencil } else { ToolKind::Brush };
			app.status = format!("Selected brush preset: {}", preset.label());
		}
	}
	end(ui);

	text(ui, "br-dyn", "BRUSH DYNAMICS", s_section(ui));
	text(ui, "br-sz-l", &format!("Diameter: {} px", app.settings.brush_size), muted);
	slider(ui, "br-sz", &mut app.settings.brush_size, 1..=160, 1, Style { width: FILL, ..base });

	text(ui, "br-hd-l", &format!("Hardness: {}%", app.settings.brush_hardness), muted);
	slider(ui, "br-hd", &mut app.settings.brush_hardness, 0..=100, 1, Style { width: FILL, ..base });

	text(ui, "br-op-l", &format!("Opacity: {}%", app.settings.brush_opacity), muted);
	slider(ui, "br-op", &mut app.settings.brush_opacity, 1..=100, 1, Style { width: FILL, ..base });

	text(ui, "br-fl-l", &format!("Flow: {}%", app.settings.brush_flow), muted);
	slider(ui, "br-fl", &mut app.settings.brush_flow, 1..=100, 1, Style { width: FILL, ..base });

	text(ui, "br-sp-l", &format!("Spacing: {}%", app.settings.brush_spacing), muted);
	slider(ui, "br-sp", &mut app.settings.brush_spacing, 5..=100, 1, Style { width: FILL, ..base });

	text(ui, "br-sc-l", &format!("Scatter: {}%", app.settings.brush_scatter), muted);
	slider(ui, "br-sc", &mut app.settings.brush_scatter, 0..=100, 2, Style { width: FILL, ..base });
	end(ui);
}

fn show_filters_tab(ui: &mut Ui, app: &mut App) {
	let base = base_style(ui);
	let small = s_small_btn(ui);

	vertical_scroll_area(ui, "filters-body", Style { width: FILL, height: FILL, padding: Padding::all(10.0), gap: 6.0, ..base });
	text(ui, "flt-note", "All filters preview live on the canvas & respect active selections:", s_muted(ui));
	grid(ui, "flt-grid", 2, Style { width: FILL, gap: 4.0, ..base });
	for fk in FilterKind::ALL {
		if button_with_id(ui, fk.label(), fk.label(), Style { width: FILL, ..small }) {
			app.open_filter_dialog(fk);
		}
	}
	end(ui);
	end(ui);
}

// ------------------------------------------------------------------ 6. Bottom Status Bar

pub fn show_status_bar(ui: &mut Ui, app: &mut App) {
	let base = base_style(ui);
	let bar = get_style(ui, "status-bar", base);
	let muted = s_muted(ui);
	let qbtn = Style {
		height: fixed(19.0),
		padding: Padding::xy(5.0, 0.0),
		font_size: 10.5,
		align: Align::Center,
		justify: Align::Center,
		..get_style(ui, "quiet-btn", button_style(ui))
	};

	row(
		ui,
		"status-bar",
		Style {
			width: FILL,
			height: fixed(24.0),
			padding: Padding::xy(8.0, 2.0),
			gap: 10.0,
			align: Align::Center,
			..bar
		},
	);

	// Zoom controls
	row(ui, "st-zoom", Style { gap: 2.0, align: Align::Center, ..base });
	if button_with_id(ui, "zm-dn", "−", qbtn) {
		let z = app.doc().zoom;
		app.doc_mut().zoom = (z / 1.25).max(0.15);
	}
	let pct = (app.doc().zoom * 100.0).round() as i32;
	if button_with_id(ui, "zm-pct", &format!("{pct}%"), qbtn) {
		app.fit_canvas_zoom();
	}
	if button_with_id(ui, "zm-up", "+", qbtn) {
		let z = app.doc().zoom;
		app.doc_mut().zoom = (z * 1.25).min(16.0);
	}
	end(ui);

	let doc = app.doc();
	text(ui, "st-mode", "RGB Color · 8 bit", muted);
	text(ui, "st-dims", &format!("{} × {} px", doc.width, doc.height), muted);
	text(ui, "st-lays", &format!("{} layers", doc.layers.len()), muted);

	if let Some((cx, cy)) = app.cursor_doc {
		let sample = app
			.cursor_sample
			.map(|c| format!(" · {}", c.to_hex()))
			.unwrap_or_default();
		text(ui, "st-xy", &format!("X:{cx} Y:{cy}{sample}"), muted);
	}

	let msg = if let Some(ht) = app.hovered_tool {
		format!("{} ({})", ht.name(), ht.shortcut())
	} else {
		app.status.clone()
	};
	text(ui, "st-msg", &msg, Style { width: FILL, ellipsis: true, ..muted });

	end(ui);
}

// ------------------------------------------------------------------ 7. All Dropdown Popup Menus

pub fn show_popups(ui: &mut Ui, app: &mut App) {
	let base = base_style(ui);
	let mstyle = Style { width: fixed(212.0), padding: Padding::all(4.0), gap: 2.0, ..base };

	// FILE MENU
	if popup(ui, "menu-file", mstyle) {
		if menu_item(ui, "mf-new", "New Document…   Ctrl+N") {
			app.dialog = ActiveDialog::NewDoc { width: 640, height: 420, bg: NewDocBackground::White };
		}
		if menu_item(ui, "mf-demo", "New Demo (Alpine Horizon)") {
			app.create_demo_doc();
		}
		if menu_item(ui, "mf-open", "Open Image…   Ctrl+O") {
			pick_files(ui);
		}
		menu_sep(ui, "mf-s1");
		if menu_item(ui, "mf-exp", "Export As (SVG / PNG / PPM)…") {
			app.dialog = ActiveDialog::Export;
		}
		if menu_item(ui, "mf-qsvg", "Quick Export SVG…") {
			let svg = codecs::export_svg(app.doc());
			app.save_text_export(ui, svg, "SVG");
		}
		if menu_item(ui, "mf-qclip", "Copy PNG Data URL") {
			let uri = codecs::export_png_data_uri(app.doc());
			let _ = set_clipboard_text(ui, &uri);
			app.status = "Copied PNG Data URL to clipboard!".into();
		}
		end(ui);
	}

	// EDIT MENU
	if popup(ui, "menu-edit", mstyle) {
		if menu_item(ui, "me-undo", "Undo   Ctrl+Z") {
			app.doc_mut().undo();
		}
		if menu_item(ui, "me-redo", "Redo   Ctrl+Shift+Z") {
			app.doc_mut().redo();
		}
		menu_sep(ui, "me-s1");
		if menu_item(ui, "me-fill-fg", "Fill with Foreground") {
			let fg = app.fg;
			tools::fill_active_layer(app.doc_mut(), fg);
		}
		if menu_item(ui, "me-fill-bg", "Fill with Background") {
			let bg = app.bg;
			tools::fill_active_layer(app.doc_mut(), bg);
		}
		if menu_item(ui, "me-clear", "Clear Selected Pixels   Del") {
			tools::clear_selection_pixels(app.doc_mut());
		}
		menu_sep(ui, "me-s2");
		if menu_item(ui, "me-swap", "Swap FG / BG Colors   X") {
			app.swap_fg_bg();
		}
		if menu_item(ui, "me-rst", "Reset Default Colors   D") {
			app.reset_fg_bg();
		}
		end(ui);
	}

	// IMAGE MENU
	if popup(ui, "menu-image", mstyle) {
		if menu_item(ui, "mi-auto", "Auto Tone / Contrast") {
			if let Some(idx) = app.doc_mut().ensure_paintable_raster_index() {
				let (w, h) = (app.doc().width, app.doc().height);
				let sel = app.doc().selection.clone();
				if let LayerKind::Raster { pixels } = &mut app.doc_mut().layers[idx].kind {
					filters::auto_tone(pixels, &sel, w, h);
					app.doc_mut().dirty = true;
					app.doc_mut().push_history("Auto Tone");
				}
			}
		}
		menu_sep(ui, "mi-s1");
		if menu_item(ui, "mi-size", "Image Size…") {
			let (w, h) = (app.doc().width as i32, app.doc().height as i32);
			app.dialog = ActiveDialog::ImageSize { width: w, height: h, keep_aspect: true };
		}
		if menu_item(ui, "mi-crop-sel", "Crop to Selection") {
			if let Some((x0, y0, x1, y1)) = app.doc().selection.bounds.filter(|_| app.doc().selection.active) {
				tools::crop_document(app.doc_mut(), x0.max(0) as u32, y0.max(0) as u32, x1.max(8) as u32, y1.max(8) as u32);
				app.fit_canvas_zoom();
			} else {
				app.status = "Make a selection first to Crop to Selection.".into();
			}
		}
		menu_sep(ui, "mi-s2");
		if menu_item(ui, "mi-rcw", "Rotate 90° Clockwise") {
			tools::rotate_document_90(app.doc_mut(), true);
			app.fit_canvas_zoom();
		}
		if menu_item(ui, "mi-rccw", "Rotate 90° Counter-CW") {
			tools::rotate_document_90(app.doc_mut(), false);
			app.fit_canvas_zoom();
		}
		if menu_item(ui, "mi-fliph", "Flip Canvas Horizontal") {
			tools::flip_document_horizontal(app.doc_mut());
		}
		if menu_item(ui, "mi-flipv", "Flip Canvas Vertical") {
			tools::flip_document_vertical(app.doc_mut());
		}
		end(ui);
	}

	// LAYER MENU
	if popup(ui, "menu-layer", mstyle) {
		if menu_item(ui, "ml-new", "New Raster Layer") {
			let id = app.doc_mut().alloc_layer_id();
			let (w, h) = (app.doc().width, app.doc().height);
			app.doc_mut().add_layer_above_active(Layer::new_raster(id, format!("Layer {id}"), w, h, Rgba8::TRANSPARENT), "New Layer");
		}
		if menu_item(ui, "ml-dup", "Duplicate Layer") {
			app.doc_mut().duplicate_active_layer();
		}
		if menu_item(ui, "ml-del", "Delete Layer") {
			app.doc_mut().delete_active_layer();
		}
		menu_sep(ui, "ml-s1");
		if menu_item(ui, "ml-fx", "Layer Style (Drop Shadow / Glow)…") {
			app.open_layer_style_dialog(FxSection::DropShadow);
		}
		if menu_item(ui, "ml-mask", "Add Layer Mask") {
			let (w, h) = (app.doc().width, app.doc().height);
			let mask = LayerMask::from_selection(&app.doc().selection, w, h);
			app.doc_mut().active_mut().mask = Some(mask);
			app.doc_mut().dirty = true;
			app.doc_mut().push_history("Add Layer Mask");
		}
		if menu_item(ui, "ml-adj", "New Adjustment Layer…") {
			app.top_tab = TopDockTab::Adjustments;
			app.show_right_dock = true;
		}
		menu_sep(ui, "ml-s2");
		if menu_item(ui, "ml-rast", "Rasterize Shape Layer") {
			tools::rasterize_active_layer(app.doc_mut());
		}
		if menu_item(ui, "ml-merge", "Merge Down") {
			tools::merge_down(app.doc_mut());
		}
		if menu_item(ui, "ml-flat", "Flatten Image") {
			tools::flatten_document(app.doc_mut());
		}
		end(ui);
	}

	// SELECT MENU
	if popup(ui, "menu-select", mstyle) {
		if menu_item(ui, "ms-all", "Select All") {
			let (w, h) = (app.doc().width, app.doc().height);
			app.doc_mut().selection.select_all(w, h);
		}
		if menu_item(ui, "ms-desel", "Deselect   Esc") {
			app.doc_mut().selection.clear();
		}
		if menu_item(ui, "ms-inv", "Inverse Selection") {
			let (w, h) = (app.doc().width, app.doc().height);
			app.doc_mut().selection.invert(w, h);
		}
		menu_sep(ui, "ms-s1");
		if menu_item(ui, "ms-f5", "Feather Selection (5px)") {
			tools::feather_selection(app.doc_mut(), 5);
		}
		if menu_item(ui, "ms-f15", "Feather Selection (15px)") {
			tools::feather_selection(app.doc_mut(), 15);
		}
		end(ui);
	}

	// FILTER MENU
	if popup(ui, "menu-filter", Style { width: fixed(224.0), padding: Padding::all(4.0), gap: 2.0, ..base }) {
		for fk in FilterKind::ALL {
			if menu_item(ui, fk.label(), &format!("{}…", fk.label())) {
				app.open_filter_dialog(fk);
			}
		}
		end(ui);
	}

	// VIEW MENU
	if popup(ui, "menu-view", mstyle) {
		if menu_item(ui, "mv-zin", "Zoom In   +") {
			let z = app.doc().zoom;
			app.doc_mut().zoom = (z * 1.25).min(16.0);
		}
		if menu_item(ui, "mv-zout", "Zoom Out   −") {
			let z = app.doc().zoom;
			app.doc_mut().zoom = (z / 1.25).max(0.15);
		}
		if menu_item(ui, "mv-fit", "Fit on Screen   0") {
			app.fit_canvas_zoom();
		}
		if menu_item(ui, "mv-100", "100% Actual Pixels   1") {
			app.doc_mut().zoom = 1.0;
			app.doc_mut().pan = Vec2::ZERO;
		}
		menu_sep(ui, "mv-s1");
		if menu_item(ui, "mv-rulers", if app.show_rulers { "✓ Rulers" } else { "Rulers" }) {
			app.show_rulers = !app.show_rulers;
		}
		if menu_item(ui, "mv-grid", if app.show_grid { "✓ Grid" } else { "Grid" }) {
			app.show_grid = !app.show_grid;
		}
		if menu_item(ui, "mv-guides", if app.show_guides { "✓ Guides" } else { "Guides" }) {
			app.show_guides = !app.show_guides;
		}
		if menu_item(ui, "mv-add-gh", "Add Center Horizontal Guide") {
			let cy = app.doc().height as f32 * 0.5;
			app.doc_mut().guides.push(crate::document::Guide { horizontal: true, pos: cy });
			app.show_guides = true;
		}
		if menu_item(ui, "mv-add-gv", "Add Center Vertical Guide") {
			let cx = app.doc().width as f32 * 0.5;
			app.doc_mut().guides.push(crate::document::Guide { horizontal: false, pos: cx });
			app.show_guides = true;
		}
		if menu_item(ui, "mv-clr-g", "Clear Guides") {
			app.doc_mut().guides.clear();
		}
		end(ui);
	}

	// WINDOW MENU
	if popup(ui, "menu-window", mstyle) {
		if menu_item(ui, "mw-dock", if app.show_right_dock { "✓ Right Studio Dock" } else { "Right Studio Dock" }) {
			app.show_right_dock = !app.show_right_dock;
		}
		menu_sep(ui, "mw-s1");
		for &(tab, id, lbl) in &[
			(TopDockTab::Properties, "mw-p", "Properties"),
			(TopDockTab::Adjustments, "mw-a", "Adjustments"),
			(TopDockTab::Color, "mw-c", "Color Picker & Swatches"),
			(TopDockTab::Histogram, "mw-h", "Live Histogram"),
			(TopDockTab::History, "mw-hi", "History"),
		] {
			if menu_item(ui, id, lbl) {
				app.top_tab = tab;
				app.show_right_dock = true;
			}
		}
		menu_sep(ui, "mw-s2");
		for &(tab, id, lbl) in &[
			(BottomDockTab::Layers, "mw-l", "Layers"),
			(BottomDockTab::Brushes, "mw-b", "Brush Presets"),
			(BottomDockTab::Filters, "mw-f", "Filter Gallery"),
		] {
			if menu_item(ui, id, lbl) {
				app.bottom_tab = tab;
				app.show_right_dock = true;
			}
		}
		end(ui);
	}

	// HELP MENU
	if popup(ui, "menu-help", mstyle) {
		if menu_item(ui, "mh-sc", "Keyboard Shortcuts…") {
			app.dialog = ActiveDialog::Shortcuts;
		}
		if menu_item(ui, "mh-demo", "Reload Alpine Horizon Demo") {
			app.create_demo_doc();
		}
		end(ui);
	}

	// BLEND MODE DROPDOWN POPUP
	if popup(ui, "blend-mode-btn", Style { width: fixed(172.0), padding: Padding::all(4.0), gap: 1.0, ..base }) {
		let cur = app.doc().active().blend;
		for mode in BlendMode::ALL {
			let lbl = if mode == cur { format!("✓ {}", mode.label()) } else { mode.label().into() };
			if menu_item(ui, mode.label(), &lbl) {
				app.doc_mut().active_mut().blend = mode;
				app.doc_mut().dirty = true;
				app.doc_mut().push_history(format!("Blend: {}", mode.label()));
			}
		}
		end(ui);
	}
}
