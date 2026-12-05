//! Animated + general PDF viewer site for Aqua.
//!
//! - Animated AcroForm PDFs (any size, from 200 KB to 800+ MB):
//!   - Random-access `xref` reading via `read_file`
//!   - Resumable chunked DEFLATE + streaming content parsing (bounded Wasm fuel per tick)
//!   - Crisp vector `Picture` rendering for normal-density PDFs and automatic
//!     subpixel-averaged rasterization (`upload_pixels`) for ultra-dense PDFs
//!   - Progressive playback as frames decode
//! - Any other PDF (static, multi-page, encrypted, XRef-stream, etc.):
//!   - Automatically falls back to Aqua's built-in native PDF renderer (`open_pdf_file` / `pdf_page`).

#[path = "../../sdk/aqua.rs"]
mod aqua;

mod inflate;
mod pdf;

use std::collections::HashMap;
use aqua::*;
use pdf::{
	DrawOp, FrameStreamDecoder, PdfIndex, PdfSource, RasterScratch,
	parse_pdf_index,
};

/// Conservative per-tick budgets so neither decompression nor raster work hits Wasm fuel.
const VECTOR_TICK_BUDGET: usize = 64 * 1024;
const RASTER_TICK_BUDGET: usize = 96 * 1024;
const PIXEL_WORK_BUDGET: usize = 150_000;

struct FileSource<'a> {
	ui: &'a Ui,
	file: FileId,
	size: u64,
}

impl PdfSource for FileSource<'_> {
	fn len(&self) -> u64 {
		self.size
	}
	fn read_at(&self, offset: u64, buf: &mut [u8]) -> usize {
		read_file(self.ui, self.file, offset, buf)
	}
}

enum SourceHandle {
	Disk { file: FileId, size: u64 },
}

enum FrameAsset {
	Vector(PictureId),
	Raster(ImageId),
}

struct PendingLoad {
	source: SourceHandle,
	index: PdfIndex,
	font_map: HashMap<String, (FontId, bool)>,
	fallback_font: FontId,
	next_frame: usize,
	decoder: Option<FrameStreamDecoder>,
	ready_to_upload: bool,
	raster: Option<RasterScratch>,
	rgba_buf: Vec<u8>,
	clear_cursor: usize,
	finalize_cursor: usize,
	completed_compressed: u64,
}

struct LoadedAnimated {
	page_width: f32,
	page_height: f32,
	interval_ms: f32,
	total_frames: usize,
	fonts: Vec<FontId>,
	frames: Vec<FrameAsset>,
	pending: Option<PendingLoad>,
}

impl LoadedAnimated {
	fn is_loading(&self) -> bool {
		self.pending.is_some()
	}

	fn loading_progress(&self) -> (usize, usize, u32) {
		let Some(p) = &self.pending else {
			return (self.frames.len(), self.total_frames, 100);
		};
		let in_flight = p.decoder.as_ref().map(|d| d.compressed_consumed).unwrap_or(0);
		let done = p.completed_compressed.saturating_add(in_flight);
		let total = p.index.total_compressed_bytes.max(1);
		let pct = ((done.saturating_mul(100)) / total).min(99) as u32;
		((p.next_frame + 1).min(self.total_frames), self.total_frames, pct)
	}
}

enum ViewerContent {
	None,
	Animated(LoadedAnimated),
	Native(PdfId),
}

impl Default for ViewerContent {
	fn default() -> Self {
		Self::None
	}
}

#[derive(Default)]
struct App {
	queued_file: Option<FileId>,
	current_file: Option<FileId>,
	content: ViewerContent,
	current_file_name: Option<String>,
	disable_raster: bool,
	confirm_new: bool,
	pending_save_clear: Option<TextBufferId>,
	error: Option<String>,
	playing: bool,
	frame_index: usize,
	elapsed_ms: f32,
}

impl App {
	fn unload(&mut self, ui: &mut Ui) {
		match std::mem::take(&mut self.content) {
			ViewerContent::None => {}
			ViewerContent::Animated(old) => {
				for frame in old.frames {
					match frame {
						FrameAsset::Vector(pic) => release_picture(ui, pic),
						FrameAsset::Raster(img) => release_image(ui, img),
					}
				}
				for font in old.fonts {
					if font != FontId::default() {
						release_font(ui, font);
					}
				}
			}
			ViewerContent::Native(pdf_id) => {
				if pdf_id != PdfId::default() {
					close_pdf(ui, pdf_id);
				}
			}
		}
	}

	fn reset_to_blank(&mut self, ui: &mut Ui) {
		self.unload(ui);
		self.current_file = None;
		self.current_file_name = None;
		self.confirm_new = false;
		if let Some(buf) = self.pending_save_clear.take() {
			close_text_buffer(ui, buf);
		}
		self.error = None;
		self.playing = false;
		self.frame_index = 0;
		self.elapsed_ms = 0.0;
	}

	fn open_disk_file(&mut self, ui: &mut Ui, file: FileId) {
		self.unload(ui);
		self.confirm_new = false;
		self.error = None;
		self.current_file = Some(file);
		self.current_file_name = Some(file_name(ui, file));

		let size = file_size(ui, file);
		if size > 0 {
			let fs = FileSource { ui, file, size };
			if let Ok(index) = parse_pdf_index(&fs, !self.disable_raster) {
				// Use our animated engine whenever the PDF has multiple animation frames
				// (or JS animation). Otherwise fall back to Aqua's native PDF renderer.
				if index.frames.len() > 1 || index.has_js_animation {
					let loaded = begin_loading(ui, SourceHandle::Disk { file, size }, index);
					self.content = ViewerContent::Animated(loaded);
					self.frame_index = 0;
					self.elapsed_ms = 0.0;
					self.playing = true;
					request_frame(ui);
					return;
				}
			}
		}

		// Broad fallback: let Aqua's native PDF engine render any standard/multi-page/encrypted PDF.
		let pdf_id = open_pdf_file(ui, file);
		if pdf_id != PdfId::default() {
			self.content = ViewerContent::Native(pdf_id);
			self.playing = false;
			request_frame(ui);
		} else {
			let msg = "Could not open PDF file".to_string();
			aqua::error(&msg);
			self.error = Some(msg);
		}
	}
}

fn begin_loading(ui: &mut Ui, source: SourceHandle, index: PdfIndex) -> LoadedAnimated {
	let fallback_font = find_font(ui, "RobotoMono", 400, false);
	let mut uploaded_fonts = Vec::new();
	let mut font_map: HashMap<String, (FontId, bool)> = HashMap::new();

	if !index.use_raster {
		for f in &index.fonts {
			let fid = match &f.font_bytes {
				Some(bytes) => {
					let id = upload_font(ui, bytes);
					if id != FontId::default() {
						uploaded_fonts.push(id);
						id
					} else {
						fallback_font
					}
				}
				None => fallback_font,
			};
			font_map.insert(f.resource_name.clone(), (fid, f.is_identity_h));
		}
	}

	let total_frames = index.frames.len();
	let page_width = index.page_width;
	let page_height = index.page_height;
	let interval_ms = index.interval_ms;
	let raster = if index.use_raster {
		Some(RasterScratch::new(index.raster_width, index.raster_height))
	} else {
		None
	};

	let rgba_buf = if let Some(r) = &raster {
		Vec::with_capacity(r.pixel_count() * 4)
	} else {
		Vec::new()
	};

	let pending = PendingLoad {
		source,
		index,
		font_map,
		fallback_font,
		next_frame: 0,
		decoder: None,
		ready_to_upload: false,
		raster,
		rgba_buf,
		clear_cursor: 0,
		finalize_cursor: 0,
		completed_compressed: 0,
	};

	LoadedAnimated {
		page_width,
		page_height,
		interval_ms,
		total_frames,
		fonts: uploaded_fonts,
		frames: Vec::with_capacity(total_frames),
		pending: Some(pending),
	}
}

fn upload_vector_ops(
	ui: &mut Ui,
	ops: &[DrawOp],
	font_map: &HashMap<String, (FontId, bool)>,
	fallback_font: FontId,
) -> PictureId {
	let mut pic = Picture::new();
	for op in ops {
		match op {
			DrawOp::FillRect(r) => {
				let mut path = Path::new();
				path.rectangle(Rect(r.x, r.y, r.w, r.h));
				pic.fill(&path, r.color);
			}
			DrawOp::Glyphs(batch) => {
				let (fid, is_identity_h) = font_map
					.get(&batch.font_resource)
					.copied()
					.unwrap_or((fallback_font, false));
				let mut run = GlyphRun::transformed(
					fid,
					Vec2(batch.x_axis[0], batch.x_axis[1]),
					Vec2(batch.y_axis[0], batch.y_axis[1]),
				);
				for g in &batch.glyphs {
					let glyph_id = if is_identity_h {
						g.code
					} else {
						let ch = char::from_u32(g.code).unwrap_or(' ');
						glyph_number(ui, fid, ch)
					};
					run.add(glyph_id, Vec2(g.x, g.y));
				}
				if !run.is_empty() {
					match batch.text_mode {
						0 => pic.fill_glyphs(&run, batch.fill_color),
						1 => pic.stroke_glyphs(
							&run,
							Stroke { width: batch.line_width, ..Stroke::default() },
							batch.stroke_color,
						),
						2 => {
							pic.fill_glyphs(&run, batch.fill_color);
							if batch.line_width > 0.0 {
								pic.stroke_glyphs(
									&run,
									Stroke { width: batch.line_width, ..Stroke::default() },
									batch.stroke_color,
								);
							}
						}
						_ => {}
					}
				}
			}
		}
	}
	upload_picture(ui, &pic)
}

fn step_loading(ui: &mut Ui, loaded: &mut LoadedAnimated) -> Result<bool, String> {
	let Some(pending) = loaded.pending.as_mut() else {
		return Ok(false);
	};

	if pending.next_frame >= pending.index.frames.len() {
		loaded.pending = None;
		return Ok(true);
	}

	// Give finalize + upload its own chunked Wasm fuel ticks separate from decompression.
	if pending.ready_to_upload {
		if let Some(r) = pending.raster.as_ref() {
			let total_px = r.pixel_count();
			if pending.finalize_cursor < total_px {
				pending.finalize_cursor = r.finalize_chunk(
					&mut pending.rgba_buf,
					pending.finalize_cursor,
					PIXEL_WORK_BUDGET,
				);
				return Ok(false);
			}
			let _ = pending.decoder.take();
			pending.ready_to_upload = false;
			pending.finalize_cursor = 0;
			pending.clear_cursor = 0;
			pending.completed_compressed += pending.index.frames[pending.next_frame].total_compressed;
			let img = upload_pixels(ui, r.width, r.height, &pending.rgba_buf);
			loaded.frames.push(FrameAsset::Raster(img));
		} else {
			pending.ready_to_upload = false;
			let decoder = pending.decoder.take().unwrap();
			pending.completed_compressed += pending.index.frames[pending.next_frame].total_compressed;
			let ops = decoder.finalize_vector();
			let pic = upload_vector_ops(ui, &ops, &pending.font_map, pending.fallback_font);
			loaded.frames.push(FrameAsset::Vector(pic));
		}

		pending.next_frame += 1;
		if pending.next_frame >= pending.index.frames.len() {
			loaded.pending = None;
			return Ok(true);
		}
		return Ok(false);
	}

	if pending.decoder.is_none() {
		if let Some(r) = pending.raster.as_mut() {
			let total_px = r.pixel_count();
			if pending.clear_cursor < total_px {
				pending.clear_cursor = r.clear_chunk(pending.clear_cursor, PIXEL_WORK_BUDGET);
				return Ok(false);
			}
		}
		pending.decoder = Some(FrameStreamDecoder::new(&pending.index, pending.next_frame));
	}

	let budget = if pending.index.use_raster {
		RASTER_TICK_BUDGET
	} else {
		VECTOR_TICK_BUDGET
	};

	let frame_done = {
		let decoder = pending.decoder.as_mut().unwrap();
		match &pending.source {
			SourceHandle::Disk { file, size } => {
				let fs = FileSource { ui, file: *file, size: *size };
				decoder.step(
					&fs,
					&pending.index.fonts,
					pending.raster.as_mut(),
					budget,
				)?
			}
		}
	};

	if frame_done {
		pending.ready_to_upload = true;
	}

	Ok(false)
}

fn file_event(ui: &mut Ui, app: &mut App, event: FileEvent) {
	match event {
		FileEvent::Picked(file) | FileEvent::Dropped(file) => {
			app.queued_file = Some(file);
			request_frame(ui);
		}
		FileEvent::Saved { buffer, .. } | FileEvent::SavedAs { buffer, .. } => {
			if app.pending_save_clear == Some(buffer) {
				app.reset_to_blank(ui);
				request_frame(ui);
			}
		}
		FileEvent::Cancelled => {
			if let Some(buf) = app.pending_save_clear.take() {
				close_text_buffer(ui, buf);
			}
		}
		FileEvent::Failed { message, .. } => {
			if let Some(buf) = app.pending_save_clear.take() {
				close_text_buffer(ui, buf);
			}
			aqua::error(&message);
			app.error = Some(message);
			request_frame(ui);
		}
		_ => {}
	}
}

fn show(ui: &mut Ui, app: &mut App) {
	if let Some(file) = app.queued_file.take() {
		app.open_disk_file(ui, file);
	}

	// Step bounded streaming frame decoding + progressive playback.
	if let ViewerContent::Animated(loaded) = &mut app.content {
		if loaded.is_loading() {
			match step_loading(ui, loaded) {
				Ok(_) => {
					request_frame(ui);
				}
				Err(msg) => {
					loaded.pending = None;
					aqua::error(&msg);
					app.error = Some(msg);
				}
			}
		}

		// Silent keyboard shortcuts (Space = play/pause, Left/Right = step)
		let count = loaded.frames.len();
		if count > 1 && is_key_pressed(ui, Key::Space) {
			app.playing = !app.playing;
			if app.playing {
				request_frame(ui);
			}
		}
		if count > 0 {
			if is_key_pressed(ui, Key::Left) {
				app.playing = false;
				app.frame_index = if app.frame_index == 0 { count - 1 } else { app.frame_index - 1 };
			}
			if is_key_pressed(ui, Key::Right) {
				app.playing = false;
				app.frame_index = (app.frame_index + 1) % count;
			}
		}

		// Advance animation timer (plays progressively as frames become available!)
		if app.playing && count > 1 {
			let step_ms = loaded.interval_ms.max(1.0);
			app.elapsed_ms += (ui.input.delta_time * 1000.0).clamp(0.0, 250.0);
			while app.elapsed_ms >= step_ms {
				app.elapsed_ms -= step_ms;
				app.frame_index = (app.frame_index + 1) % count;
			}
			request_frame(ui);
		}
	}

	let base = default_style(ui);
	let btn = button_style(ui);
	let mut sb = StringBuilder::new();

	column(
		ui,
		"root",
		Style {
			width: FILL,
			height: FILL,
			padding: Padding::all(10.),
			gap: 8.,
			..base
		},
	);

	row(
		ui,
		"toolbar",
		Style {
			width: FILL,
			gap: 10.,
			align: Align::Center,
			..base
		},
	);

	if button_with_shortcut(ui, "New", Shortcut::ctrl(Key::N), btn) {
		if matches!(app.content, ViewerContent::None) {
			app.reset_to_blank(ui);
		} else {
			app.confirm_new = true;
		}
	}

	if button_with_shortcut(ui, "Open PDF…", Shortcut::ctrl(Key::O), btn) {
		app.confirm_new = false;
		pick_files(ui);
	}

	let raster_label = if app.disable_raster {
		"Raster: Off (Vector)"
	} else {
		"Raster: Auto"
	};
	if button(ui, raster_label, btn) {
		app.disable_raster = !app.disable_raster;
		if let Some(file) = app.current_file {
			app.queued_file = Some(file);
			request_frame(ui);
		}
	}

	if let ViewerContent::Animated(loaded) = &app.content {
		if loaded.is_loading() {
			let (cur, total, pct) = loaded.loading_progress();
			text(
				ui,
				"loading",
				sb.format(format_args!("Loading frame {cur} / {total} ({pct}%)…")),
				Style { text: ui.input.colors.muted, ..base },
			);
		}
	}

	if let Some(err) = &app.error {
		text(
			ui,
			"error",
			sb.format(format_args!("Error: {err}")),
			Style { text: hex(0xF87171FF), ..base },
		);
	}

	end(ui);

	if app.confirm_new {
		row(
			ui,
			"confirm-new",
			Style {
				width: FILL,
				padding: Padding::all(10.),
				gap: 8.,
				align: Align::Center,
				rounding: 6.,
				background: ui.input.colors.field,
				..base
			},
		);
		text(ui, "confirm-msg", "Save current project before starting a blank template?", base);
		if button(ui, "Save", btn) {
			let summary = match &app.content {
				ViewerContent::Animated(a) => format!(
					"file: {}\ntype: animated_pdf\nframes: {}\ninterval_ms: {:.2}\nsize: {:.2}x{:.2}\n",
					app.current_file_name.as_deref().unwrap_or("untitled.pdf"),
					a.total_frames,
					a.interval_ms,
					a.page_width,
					a.page_height,
				),
				ViewerContent::Native(_) => format!(
					"file: {}\ntype: pdf\n",
					app.current_file_name.as_deref().unwrap_or("untitled.pdf"),
				),
				ViewerContent::None => String::new(),
			};
			if let Some(old_buf) = app.pending_save_clear.take() {
				close_text_buffer(ui, old_buf);
			}
			let buf = new_text_buffer(ui, &summary);
			app.pending_save_clear = Some(buf);
			app.confirm_new = false;
			save_text_as(ui, buf);
		}
		if button(ui, "Don't Save", btn) {
			app.reset_to_blank(ui);
		}
		if button(ui, "Cancel", btn) {
			app.confirm_new = false;
		}
		end(ui);
	}

	match &app.content {
		ViewerContent::Native(pdf_id) => {
			let pdf_id = *pdf_id;
			let lock = pdf_lock_state(ui, pdf_id);
			if lock != PdfLockState::Open {
				row(ui, "unlock-row", Style { width: FILL, gap: 8., align: Align::Center, ..base });
				text_field(
					ui,
					"pdf-password",
					TextFieldOptions {
						hint: if lock == PdfLockState::WrongPassword { "Wrong password — try again" } else { "PDF password" },
						hide_text: true,
						..Default::default()
					},
					Style { width: fixed(240.), height: fixed(28.), background: ui.input.colors.field, ..base },
				);
				if button(ui, "Unlock", btn) {
					unlock_pdf(ui, pdf_id, text_box_text(ui, "pdf-password"));
				}
				end(ui);
			} else if let Some(page_count) = pdf_page_count(ui, pdf_id) {
				vertical_scroll_area(
					ui,
					"native-scroll",
					Style {
						width: FILL,
						height: FILL,
						rounding: 8.,
						background: hex(0x0B0B0FFF),
						padding: Padding::all(12.),
						gap: 12.,
						align: Align::Center,
						..base
					},
				);
				for p in 0..page_count {
					let sz = pdf_page_size(ui, pdf_id, p);
					let aspect = if sz.y > 0.0 { sz.x / sz.y } else { 0.77 };
					pdf_page(
						ui,
						sb.format(format_args!("page-{p}")),
						pdf_id,
						p,
						Style {
							width: FILL.at_most(900.),
							aspect_ratio: aspect,
							image_fit: ImageFit::Fit,
							..base
						},
					);
				}
				end(ui);
			} else {
				text(ui, "native-loading", "Loading PDF…", Style { text: ui.input.colors.muted, ..base });
			}
		}
		_ => {
			drawing_area(
				ui,
				"viewport",
				Style {
					width: FILL,
					height: FILL,
					rounding: 8.,
					background: hex(0x0B0B0FFF),
					..base
				},
			);
		}
	}

	end(ui);
}

fn draw(ui: &mut Ui, app: &mut App, area: DrawingArea<'_>) {
	let w = area.size.x.max(1.0);
	let h = area.size.y.max(1.0);

	let mut clip = Path::new();
	clip.rectangle(Rect(0.0, 0.0, w, h));
	begin_clip(ui, &clip);
	draw_rectangle(
		ui,
		Rectangle {
			bounds: Rect(0.0, 0.0, w, h),
			fill: hex(0x0B0B0FFF),
			..Rectangle::default()
		},
	);

	if let ViewerContent::Animated(loaded) = &app.content {
		let idx = app.frame_index.min(loaded.frames.len().saturating_sub(1));
		if let Some(frame) = loaded.frames.get(idx) {
			let sx = (w - 16.0).max(1.0) / loaded.page_width;
			let sy = (h - 16.0).max(1.0) / loaded.page_height;
			let scale = sx.min(sy).max(0.05);
			let draw_w = loaded.page_width * scale;
			let draw_h = loaded.page_height * scale;
			let ox = ((w - draw_w) * 0.5).floor();
			let oy = ((h - draw_h) * 0.5).floor();

			match *frame {
				FrameAsset::Vector(pic) => draw_picture(ui, pic, Vec2(ox, oy), scale),
				FrameAsset::Raster(img) => {
					let mut placed = PlacedImage::new(img, Rect(ox, oy, draw_w, draw_h));
					placed.pixelated = true;
					draw_image(ui, placed);
				}
			}
		}
	} else {
		draw_text(
			ui,
			"Drop a PDF here or click Open PDF…",
			DrawTextOptions {
				position: Vec2(24.0, (h * 0.5).max(32.0)),
				size: 16.0,
				color: ui.input.colors.muted,
			},
		);
	}

	end_clip(ui);
}

site!(App, show; drawing = draw; files = file_event);
