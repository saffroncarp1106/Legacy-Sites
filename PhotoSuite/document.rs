//! Document model: Layers (Raster, Adjustment, Shape, Type), Masks, Layer Styles (fx),
//! Selections, Guides, History stack, Live Histogram, and Demo Composition generator.

use crate::aqua::{ImageId, Vec2};
use crate::color::{BlendMode, Rgba8};

pub const FONT_FAMILIES: [&str; 6] = [
	"Noto Sans",
	"Noto Serif",
	"Courier Prime",
	"Clear Sans",
	"Gabarito",
	"Segoe UI",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewDocBackground {
	White,
	Black,
	Transparent,
	DarkStudio,
}

#[derive(Clone, Debug)]
pub struct LayerMask {
	pub pixels: Vec<u8>, // width * height, 255 = visible, 0 = hidden
	pub enabled: bool,
	pub inverted: bool,
}

impl LayerMask {
	pub fn new_white(width: u32, height: u32) -> Self {
		Self {
			pixels: vec![255; (width * height) as usize],
			enabled: true,
			inverted: false,
		}
	}

	pub fn from_selection(sel: &SelectionMask, width: u32, height: u32) -> Self {
		if sel.active && sel.mask.len() == (width * height) as usize {
			Self {
				pixels: sel.mask.clone(),
				enabled: true,
				inverted: false,
			}
		} else {
			Self::new_white(width, height)
		}
	}
}

#[derive(Clone, Debug)]
pub struct DropShadowFx {
	pub enabled: bool,
	pub color: Rgba8,
	pub opacity: f32,
	pub angle_deg: f32,
	pub distance: f32,
	pub blur: f32,
}

impl Default for DropShadowFx {
	fn default() -> Self {
		Self {
			enabled: false,
			color: Rgba8::BLACK,
			opacity: 0.65,
			angle_deg: 120.0,
			distance: 10.0,
			blur: 14.0,
		}
	}
}

#[derive(Clone, Debug)]
pub struct OuterGlowFx {
	pub enabled: bool,
	pub color: Rgba8,
	pub opacity: f32,
	pub size: f32,
}

impl Default for OuterGlowFx {
	fn default() -> Self {
		Self {
			enabled: false,
			color: Rgba8::rgb(82, 165, 255),
			opacity: 0.85,
			size: 16.0,
		}
	}
}

#[derive(Clone, Debug)]
pub struct StrokeFx {
	pub enabled: bool,
	pub color: Rgba8,
	pub opacity: f32,
	pub size: f32,
}

impl Default for StrokeFx {
	fn default() -> Self {
		Self {
			enabled: false,
			color: Rgba8::WHITE,
			opacity: 1.0,
			size: 3.0,
		}
	}
}

#[derive(Clone, Debug)]
pub struct ColorOverlayFx {
	pub enabled: bool,
	pub color: Rgba8,
	pub opacity: f32,
	pub blend: BlendMode,
}

impl Default for ColorOverlayFx {
	fn default() -> Self {
		Self {
			enabled: false,
			color: Rgba8::rgb(47, 123, 245),
			opacity: 0.5,
			blend: BlendMode::Normal,
		}
	}
}

#[derive(Clone, Debug)]
pub struct InnerShadowFx {
	pub enabled: bool,
	pub color: Rgba8,
	pub opacity: f32,
	pub distance: f32,
	pub blur: f32,
}

impl Default for InnerShadowFx {
	fn default() -> Self {
		Self {
			enabled: false,
			color: Rgba8::BLACK,
			opacity: 0.5,
			distance: 5.0,
			blur: 8.0,
		}
	}
}

#[derive(Clone, Debug, Default)]
pub struct LayerStyle {
	pub effects_visible: bool,
	pub drop_shadow: DropShadowFx,
	pub outer_glow: OuterGlowFx,
	pub inner_shadow: InnerShadowFx,
	pub stroke: StrokeFx,
	pub color_overlay: ColorOverlayFx,
}

impl LayerStyle {
	pub fn has_any_enabled(&self) -> bool {
		self.drop_shadow.enabled
			|| self.outer_glow.enabled
			|| self.inner_shadow.enabled
			|| self.stroke.enabled
			|| self.color_overlay.enabled
	}

	pub fn active_summary(&self) -> Vec<&'static str> {
		let mut out = Vec::new();
		if self.drop_shadow.enabled {
			out.push("Drop Shadow");
		}
		if self.outer_glow.enabled {
			out.push("Outer Glow");
		}
		if self.inner_shadow.enabled {
			out.push("Inner Shadow");
		}
		if self.stroke.enabled {
			out.push("Stroke");
		}
		if self.color_overlay.enabled {
			out.push("Color Overlay");
		}
		out
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveChannel {
	Rgb,
	Red,
	Green,
	Blue,
}

impl CurveChannel {
	pub const ALL: [Self; 4] = [Self::Rgb, Self::Red, Self::Green, Self::Blue];
	pub fn label(self) -> &'static str {
		match self {
			Self::Rgb => "RGB",
			Self::Red => "Red",
			Self::Green => "Green",
			Self::Blue => "Blue",
		}
	}
}

#[derive(Clone, Debug)]
pub enum Adjustment {
	Curves {
		channel: CurveChannel,
		rgb: Vec<(f32, f32)>,
		red: Vec<(f32, f32)>,
		green: Vec<(f32, f32)>,
		blue: Vec<(f32, f32)>,
		selected_point: Option<usize>,
	},
	Levels {
		channel: CurveChannel,
		in_black: i32,
		gamma: f32,
		in_white: i32,
		out_black: i32,
		out_white: i32,
	},
	BrightnessContrast {
		brightness: i32, // -100..=100
		contrast: i32,   // -100..=100
	},
	HueSaturation {
		hue: i32,        // -180..=180
		saturation: i32, // -100..=100
		lightness: i32,  // -100..=100
		colorize: bool,
	},
	Vibrance {
		vibrance: i32,   // -100..=100
		saturation: i32, // -100..=100
	},
	Exposure {
		exposure: f32, // -4.0..=4.0
		offset: f32,   // -0.5..=0.5
		gamma: f32,    // 0.2..=3.0
	},
	ColorBalance {
		cyan_red: i32,      // -100..=100
		magenta_green: i32, // -100..=100
		yellow_blue: i32,   // -100..=100
	},
	BlackAndWhite {
		reds: i32,
		yellows: i32,
		greens: i32,
		cyans: i32,
		blues: i32,
		magentas: i32,
	},
	PhotoFilter {
		color: Rgba8,
		density: i32, // 0..=100
		preserve_luma: bool,
	},
	GradientMap {
		dark: Rgba8,
		mid: Rgba8,
		light: Rgba8,
	},
	Posterize {
		levels: i32, // 2..=32
	},
	Threshold {
		level: i32, // 1..=254
	},
	Invert,
}

impl Adjustment {
	pub fn default_curves() -> Self {
		Self::Curves {
			channel: CurveChannel::Rgb,
			rgb: vec![(0.0, 0.0), (1.0, 1.0)],
			red: vec![(0.0, 0.0), (1.0, 1.0)],
			green: vec![(0.0, 0.0), (1.0, 1.0)],
			blue: vec![(0.0, 0.0), (1.0, 1.0)],
			selected_point: None,
		}
	}

	pub fn default_levels() -> Self {
		Self::Levels {
			channel: CurveChannel::Rgb,
			in_black: 0,
			gamma: 1.0,
			in_white: 255,
			out_black: 0,
			out_white: 255,
		}
	}

	pub fn default_brightness_contrast() -> Self {
		Self::BrightnessContrast { brightness: 0, contrast: 0 }
	}

	pub fn default_hue_sat() -> Self {
		Self::HueSaturation { hue: 0, saturation: 0, lightness: 0, colorize: false }
	}

	pub fn default_vibrance() -> Self {
		Self::Vibrance { vibrance: 22, saturation: 0 }
	}

	pub fn default_exposure() -> Self {
		Self::Exposure { exposure: 0.0, offset: 0.0, gamma: 1.0 }
	}

	pub fn default_color_balance() -> Self {
		Self::ColorBalance { cyan_red: 0, magenta_green: 0, yellow_blue: 0 }
	}

	pub fn default_bw() -> Self {
		Self::BlackAndWhite {
			reds: 40,
			yellows: 60,
			greens: 40,
			cyans: 60,
			blues: 20,
			magentas: 80,
		}
	}

	pub fn default_photo_filter() -> Self {
		Self::PhotoFilter {
			color: Rgba8::rgb(236, 138, 0),
			density: 25,
			preserve_luma: true,
		}
	}

	pub fn default_gradient_map() -> Self {
		Self::GradientMap {
			dark: Rgba8::rgb(18, 28, 64),
			mid: Rgba8::rgb(186, 62, 114),
			light: Rgba8::rgb(255, 224, 152),
		}
	}

	pub fn kind_name(&self) -> &'static str {
		match self {
			Self::Curves { .. } => "Curves",
			Self::Levels { .. } => "Levels",
			Self::BrightnessContrast { .. } => "Brightness/Contrast",
			Self::HueSaturation { .. } => "Hue/Saturation",
			Self::Vibrance { .. } => "Vibrance",
			Self::Exposure { .. } => "Exposure",
			Self::ColorBalance { .. } => "Color Balance",
			Self::BlackAndWhite { .. } => "Black & White",
			Self::PhotoFilter { .. } => "Photo Filter",
			Self::GradientMap { .. } => "Gradient Map",
			Self::Posterize { .. } => "Posterize",
			Self::Threshold { .. } => "Threshold",
			Self::Invert => "Invert",
		}
	}

	pub fn reset(&mut self) {
		*self = match self {
			Self::Curves { .. } => Self::default_curves(),
			Self::Levels { .. } => Self::default_levels(),
			Self::BrightnessContrast { .. } => Self::default_brightness_contrast(),
			Self::HueSaturation { .. } => Self::default_hue_sat(),
			Self::Vibrance { .. } => Self::Vibrance { vibrance: 0, saturation: 0 },
			Self::Exposure { .. } => Self::default_exposure(),
			Self::ColorBalance { .. } => Self::default_color_balance(),
			Self::BlackAndWhite { .. } => Self::default_bw(),
			Self::PhotoFilter { .. } => Self::default_photo_filter(),
			Self::GradientMap { .. } => Self::default_gradient_map(),
			Self::Posterize { .. } => Self::Posterize { levels: 6 },
			Self::Threshold { .. } => Self::Threshold { level: 128 },
			Self::Invert => Self::Invert,
		};
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKind {
	Rectangle,
	Ellipse,
	Triangle,
	Polygon,
	Star,
	Line,
	CustomPath,
}

impl ShapeKind {
	pub fn label(self) -> &'static str {
		match self {
			Self::Rectangle => "Rectangle",
			Self::Ellipse => "Ellipse",
			Self::Triangle => "Triangle",
			Self::Polygon => "Polygon",
			Self::Star => "Star",
			Self::Line => "Line",
			Self::CustomPath => "Pen Path",
		}
	}
}

#[derive(Clone, Debug)]
pub struct ShapeData {
	pub kind: ShapeKind,
	pub x: f32,
	pub y: f32,
	pub w: f32,
	pub h: f32,
	pub corner_radius: f32,
	pub sides: u32,
	pub fill_enabled: bool,
	pub fill_color: Rgba8,
	pub gradient_enabled: bool,
	pub gradient_end: Rgba8,
	pub stroke_enabled: bool,
	pub stroke_color: Rgba8,
	pub stroke_width: f32,
	pub points: Vec<(f32, f32)>, // Used for CustomPath / Pen tool
	pub closed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
	Left,
	Center,
	Right,
}

#[derive(Clone, Debug)]
pub struct TypeData {
	pub text: String,
	pub x: f32,
	pub y: f32,
	pub font_index: usize,
	pub size: f32,
	pub bold: bool,
	pub italic: bool,
	pub color: Rgba8,
	pub align: TextAlign,
	pub line_height: f32,
}

#[derive(Clone, Debug)]
pub enum LayerKind {
	Raster { pixels: Vec<u8> },
	Adjustment(Adjustment),
	Shape(ShapeData),
	Type(TypeData),
}

#[derive(Clone, Debug)]
pub struct Layer {
	pub id: u32,
	pub name: String,
	pub visible: bool,
	pub locked: bool,
	pub opacity: f32,
	pub fill_opacity: f32,
	pub blend: BlendMode,
	pub clipping_mask: bool,
	pub offset_x: i32,
	pub offset_y: i32,
	pub mask: Option<LayerMask>,
	pub editing_mask: bool,
	pub style: LayerStyle,
	pub kind: LayerKind,
}

impl Layer {
	pub fn new_raster(id: u32, name: impl Into<String>, width: u32, height: u32, fill: Rgba8) -> Self {
		let count = (width * height) as usize;
		let mut pixels = Vec::with_capacity(count * 4);
		for _ in 0..count {
			pixels.extend_from_slice(&[fill.r, fill.g, fill.b, fill.a]);
		}
		Self {
			id,
			name: name.into(),
			visible: true,
			locked: false,
			opacity: 1.0,
			fill_opacity: 1.0,
			blend: BlendMode::Normal,
			clipping_mask: false,
			offset_x: 0,
			offset_y: 0,
			mask: None,
			editing_mask: false,
			style: LayerStyle { effects_visible: true, ..LayerStyle::default() },
			kind: LayerKind::Raster { pixels },
		}
	}

	pub fn new_adjustment(id: u32, name: impl Into<String>, adj: Adjustment) -> Self {
		Self {
			id,
			name: name.into(),
			visible: true,
			locked: false,
			opacity: 1.0,
			fill_opacity: 1.0,
			blend: BlendMode::Normal,
			clipping_mask: false,
			offset_x: 0,
			offset_y: 0,
			mask: None,
			editing_mask: false,
			style: LayerStyle { effects_visible: true, ..LayerStyle::default() },
			kind: LayerKind::Adjustment(adj),
		}
	}

	pub fn new_shape(id: u32, name: impl Into<String>, shape: ShapeData) -> Self {
		Self {
			id,
			name: name.into(),
			visible: true,
			locked: false,
			opacity: 1.0,
			fill_opacity: 1.0,
			blend: BlendMode::Normal,
			clipping_mask: false,
			offset_x: 0,
			offset_y: 0,
			mask: None,
			editing_mask: false,
			style: LayerStyle { effects_visible: true, ..LayerStyle::default() },
			kind: LayerKind::Shape(shape),
		}
	}

	pub fn new_type(id: u32, name: impl Into<String>, td: TypeData) -> Self {
		Self {
			id,
			name: name.into(),
			visible: true,
			locked: false,
			opacity: 1.0,
			fill_opacity: 1.0,
			blend: BlendMode::Normal,
			clipping_mask: false,
			offset_x: 0,
			offset_y: 0,
			mask: None,
			editing_mask: false,
			style: LayerStyle { effects_visible: true, ..LayerStyle::default() },
			kind: LayerKind::Type(td),
		}
	}

	pub fn kind_badge(&self) -> &'static str {
		match &self.kind {
			LayerKind::Raster { .. } => "PX",
			LayerKind::Adjustment(_) => "ADJ",
			LayerKind::Shape(_) => "SHP",
			LayerKind::Type(_) => "T",
		}
	}

	pub fn kind_subtitle(&self) -> &'static str {
		match &self.kind {
			LayerKind::Raster { .. } => "Raster",
			LayerKind::Adjustment(a) => a.kind_name(),
			LayerKind::Shape(s) => s.kind.label(),
			LayerKind::Type(_) => "Type",
		}
	}
}

#[derive(Clone, Debug, Default)]
pub struct SelectionMask {
	pub active: bool,
	pub width: u32,
	pub height: u32,
	pub mask: Vec<u8>,
	pub bounds: Option<(i32, i32, i32, i32)>, // min_x, min_y, max_x, max_y
	/// Optional geometric outline hint for smooth marching ants.
	pub outline: Vec<(f32, f32)>,
	pub outline_ellipse: Option<(f32, f32, f32, f32)>,
}

impl SelectionMask {
	pub fn empty(width: u32, height: u32) -> Self {
		Self {
			active: false,
			width,
			height,
			mask: Vec::new(),
			bounds: None,
			outline: Vec::new(),
			outline_ellipse: None,
		}
	}

	pub fn clear(&mut self) {
		self.active = false;
		self.mask.clear();
		self.bounds = None;
		self.outline.clear();
		self.outline_ellipse = None;
	}

	pub fn select_all(&mut self, width: u32, height: u32) {
		self.active = true;
		self.width = width;
		self.height = height;
		self.mask = vec![255; (width * height) as usize];
		self.bounds = Some((0, 0, width as i32, height as i32));
		self.outline = vec![
			(0.0, 0.0),
			(width as f32, 0.0),
			(width as f32, height as f32),
			(0.0, height as f32),
		];
		self.outline_ellipse = None;
	}

	pub fn recompute_bounds(&mut self) {
		if !self.active || self.mask.len() != (self.width * self.height) as usize {
			self.active = false;
			self.bounds = None;
			return;
		}
		let mut min_x = self.width as i32;
		let mut min_y = self.height as i32;
		let mut max_x = -1i32;
		let mut max_y = -1i32;
		for y in 0..self.height {
			let row = (y * self.width) as usize;
			for x in 0..self.width {
				if self.mask[row + x as usize] > 0 {
					let xi = x as i32;
					let yi = y as i32;
					if xi < min_x { min_x = xi; }
					if yi < min_y { min_y = yi; }
					if xi > max_x { max_x = xi; }
					if yi > max_y { max_y = yi; }
				}
			}
		}
		if max_x >= min_x && max_y >= min_y {
			self.bounds = Some((min_x, min_y, max_x + 1, max_y + 1));
			self.active = true;
		} else {
			self.clear();
		}
	}

	pub fn invert(&mut self, width: u32, height: u32) {
		if !self.active {
			self.select_all(width, height);
			return;
		}
		for v in &mut self.mask {
			*v = 255 - *v;
		}
		self.outline.clear();
		self.outline_ellipse = None;
		self.recompute_bounds();
	}

	#[inline]
	pub fn sample(&self, x: u32, y: u32) -> f32 {
		if !self.active {
			return 1.0;
		}
		if x >= self.width || y >= self.height {
			return 0.0;
		}
		self.mask[(y * self.width + x) as usize] as f32 / 255.0
	}
}

#[derive(Clone, Copy, Debug)]
pub struct Guide {
	pub horizontal: bool,
	pub pos: f32,
}

#[derive(Clone, Debug)]
pub struct DocumentSnapshot {
	pub width: u32,
	pub height: u32,
	pub layers: Vec<Layer>,
	pub active_layer: usize,
	pub selection: SelectionMask,
}

#[derive(Clone, Debug)]
pub struct HistoryEntry {
	pub label: String,
	pub snapshot: DocumentSnapshot,
}

#[derive(Clone, Debug)]
pub struct HistogramData {
	pub r: [u32; 256],
	pub g: [u32; 256],
	pub b: [u32; 256],
	pub luma: [u32; 256],
	pub max_count: u32,
	pub mean: f32,
	pub std_dev: f32,
	pub median: u8,
	pub pixels: u32,
}

impl Default for HistogramData {
	fn default() -> Self {
		Self {
			r: [0; 256],
			g: [0; 256],
			b: [0; 256],
			luma: [0; 256],
			max_count: 1,
			mean: 0.0,
			std_dev: 0.0,
			median: 0,
			pixels: 0,
		}
	}
}

#[derive(Clone, Debug, Default)]
pub struct CompositeJob {
	pub active: bool,
	pub work: Vec<u8>,
	pub layer_idx: usize,
	pub row_cursor: u32,
	pub composite_empty: bool,
	pub last_base_alpha: Option<Vec<u8>>,
	pub phase_histogram: bool,
}

pub struct Document {
	pub id: u32,
	pub name: String,
	pub width: u32,
	pub height: u32,
	pub layers: Vec<Layer>,
	pub active_layer: usize,
	pub next_layer_id: u32,
	pub selection: SelectionMask,
	pub guides: Vec<Guide>,
	pub history: Vec<HistoryEntry>,
	pub history_index: usize,
	pub composite: Vec<u8>,
	pub composite_image: Option<ImageId>,
	pub composite_job: CompositeJob,
	pub composite_ready_to_upload: bool,
	pub histogram: HistogramData,
	pub zoom: f32,
	pub pan: Vec2,
	pub dirty: bool,
	pub modified: bool,
	pub live_filter_backup: Option<(usize, Vec<u8>)>,
}

const DEFAULT_IMAGE_W: u32 = 445;
const DEFAULT_IMAGE_H: u32 = 330;
const DEFAULT_IMAGE_RGBA: &[u8] = include_bytes!("assets/default.rgba");

impl Document {
	/// Opens the pre-baked default picture (`assets/default.rgba`, 445×330 RGBA8) with zero runtime
	/// decoding or scaling cost, plus a ready Paint Layer and live Curves adjustment layer.
	pub fn new_default_picture(id: u32) -> Self {
		let width = DEFAULT_IMAGE_W;
		let height = DEFAULT_IMAGE_H;
		let pixels = DEFAULT_IMAGE_RGBA.to_vec();

		let bg = Layer {
			id: 1,
			name: "Background".into(),
			visible: true,
			locked: false,
			opacity: 1.0,
			fill_opacity: 1.0,
			blend: BlendMode::Normal,
			clipping_mask: false,
			offset_x: 0,
			offset_y: 0,
			mask: None,
			editing_mask: false,
			style: LayerStyle { effects_visible: true, ..LayerStyle::default() },
			kind: LayerKind::Raster { pixels },
		};

		let paint_layer = Layer::new_raster(2, "Layer 1", width, height, Rgba8::TRANSPARENT);
		let curves = Layer::new_adjustment(3, "Curves 1", Adjustment::default_curves());

		let mut doc = Self {
			id,
			name: "legacy-big-t.png".into(),
			width,
			height,
			layers: vec![bg, paint_layer, curves],
			active_layer: 1,
			next_layer_id: 4,
			selection: SelectionMask::empty(width, height),
			guides: Vec::new(),
			history: Vec::new(),
			history_index: 0,
			composite: vec![0; (width * height * 4) as usize],
			composite_image: None,
			composite_job: CompositeJob::default(),
			composite_ready_to_upload: false,
			histogram: HistogramData::default(),
			zoom: 1.5,
			pan: Vec2::ZERO,
			dirty: true,
			modified: false,
			live_filter_backup: None,
		};
		doc.push_history("Open legacy-big-t.png");
		doc.modified = false;
		doc
	}

	pub fn new_blank(id: u32, name: impl Into<String>, width: u32, height: u32, bg: NewDocBackground) -> Self {
		let fill = match bg {
			NewDocBackground::White => Rgba8::WHITE,
			NewDocBackground::Black => Rgba8::BLACK,
			NewDocBackground::Transparent => Rgba8::TRANSPARENT,
			NewDocBackground::DarkStudio => Rgba8::rgb(28, 30, 36),
		};
		let bg_layer = Layer::new_raster(1, "Background", width, height, fill);
		let mut doc = Self {
			id,
			name: name.into(),
			width,
			height,
			layers: vec![bg_layer],
			active_layer: 0,
			next_layer_id: 2,
			selection: SelectionMask::empty(width, height),
			guides: Vec::new(),
			history: Vec::new(),
			history_index: 0,
			composite: vec![0; (width * height * 4) as usize],
			composite_image: None,
			composite_job: CompositeJob::default(),
			composite_ready_to_upload: false,
			histogram: HistogramData::default(),
			zoom: 1.0,
			pan: Vec2::ZERO,
			dirty: true,
			modified: false,
			live_filter_backup: None,
		};
		doc.push_history("New Document");
		doc.modified = false;
		doc
	}

	/// Creates a rich, PhotoCraft-signature showcase artwork with live raster, shape, type,
	/// drop-shadow fx, and non-destructive Curves + Vibrance adjustment layers!
	pub fn new_demo(id: u32) -> Self {
		let width = 600u32;
		let height = 390u32;
		let mut pixels = vec![0u8; (width * height * 4) as usize];
		paint_demo_landscape(&mut pixels, width, height);

		let bg = Layer {
			id: 1,
			name: "Background".into(),
			visible: true,
			locked: false,
			opacity: 1.0,
			fill_opacity: 1.0,
			blend: BlendMode::Normal,
			clipping_mask: false,
			offset_x: 0,
			offset_y: 0,
			mask: None,
			editing_mask: false,
			style: LayerStyle { effects_visible: true, ..LayerStyle::default() },
			kind: LayerKind::Raster { pixels },
		};

		let paint_layer = Layer::new_raster(2, "Paint Layer", width, height, Rgba8::TRANSPARENT);

		let mut card = Layer::new_shape(
			3,
			"Caption Card",
			ShapeData {
				kind: ShapeKind::Rectangle,
				x: 24.0,
				y: 282.0,
				w: 274.0,
				h: 82.0,
				corner_radius: 12.0,
				sides: 4,
				fill_enabled: true,
				fill_color: Rgba8::new(15, 22, 34, 198),
				gradient_enabled: true,
				gradient_end: Rgba8::new(26, 38, 58, 178),
				stroke_enabled: true,
				stroke_color: Rgba8::new(255, 255, 255, 48),
				stroke_width: 1.2,
				points: Vec::new(),
				closed: true,
			},
		);
		card.style.drop_shadow = DropShadowFx {
			enabled: true,
			color: Rgba8::BLACK,
			opacity: 0.55,
			angle_deg: 115.0,
			distance: 7.0,
			blur: 9.0,
		};

		let mut title = Layer::new_type(
			4,
			"Title",
			TypeData {
				text: "Alpine Horizon".into(),
				x: 42.0,
				y: 322.0,
				font_index: 0,
				size: 28.0,
				bold: true,
				italic: false,
				color: Rgba8::rgb(248, 246, 240),
				align: TextAlign::Left,
				line_height: 1.2,
			},
		);
		title.style.drop_shadow = DropShadowFx {
			enabled: true,
			color: Rgba8::BLACK,
			opacity: 0.45,
			angle_deg: 120.0,
			distance: 2.0,
			blur: 5.0,
		};

		let credit = Layer::new_type(
			5,
			"Credit",
			TypeData {
				text: "PhotoSuite Studio · Live Layers & Curves".into(),
				x: 44.0,
				y: 348.0,
				font_index: 0,
				size: 11.0,
				bold: false,
				italic: false,
				color: Rgba8::rgb(198, 210, 224),
				align: TextAlign::Left,
				line_height: 1.2,
			},
		);

		let vibrance = Layer::new_adjustment(
			6,
			"Vibrance 1",
			Adjustment::Vibrance { vibrance: 18, saturation: 4 },
		);

		let curves = Layer::new_adjustment(
			7,
			"Curves 1",
			Adjustment::Curves {
				channel: CurveChannel::Rgb,
				rgb: vec![(0.0, 0.0), (0.25, 0.22), (0.75, 0.80), (1.0, 1.0)],
				red: vec![(0.0, 0.0), (1.0, 1.0)],
				green: vec![(0.0, 0.0), (1.0, 1.0)],
				blue: vec![(0.0, 0.0), (1.0, 1.0)],
				selected_point: None,
			},
		);

		let mut doc = Self {
			id,
			name: "alpine-horizon.pcraft".into(),
			width,
			height,
			layers: vec![bg, paint_layer, card, title, credit, vibrance, curves],
			active_layer: 6,
			next_layer_id: 8,
			selection: SelectionMask::empty(width, height),
			guides: Vec::new(),
			history: Vec::new(),
			history_index: 0,
			composite: vec![0; (width * height * 4) as usize],
			composite_image: None,
			composite_job: CompositeJob::default(),
			composite_ready_to_upload: false,
			histogram: HistogramData::default(),
			zoom: 1.22,
			pan: Vec2::ZERO,
			dirty: true,
			modified: false,
			live_filter_backup: None,
		};
		doc.push_history("Open Demo Composition");
		doc.modified = false;
		doc
	}

	pub fn active(&self) -> &Layer {
		let idx = self.active_layer.min(self.layers.len().saturating_sub(1));
		&self.layers[idx]
	}

	pub fn active_mut(&mut self) -> &mut Layer {
		let idx = self.active_layer.min(self.layers.len().saturating_sub(1));
		self.active_layer = idx;
		&mut self.layers[idx]
	}

	pub fn alloc_layer_id(&mut self) -> u32 {
		let id = self.next_layer_id;
		self.next_layer_id += 1;
		id
	}

	pub fn push_history(&mut self, label: impl Into<String>) {
		const MAX_HISTORY: usize = 30;
		if self.history_index + 1 < self.history.len() {
			self.history.truncate(self.history_index + 1);
		}
		let snap = DocumentSnapshot {
			width: self.width,
			height: self.height,
			layers: self.layers.clone(),
			active_layer: self.active_layer,
			selection: self.selection.clone(),
		};
		self.history.push(HistoryEntry {
			label: label.into(),
			snapshot: snap,
		});
		if self.history.len() > MAX_HISTORY {
			self.history.remove(0);
		}
		self.history_index = self.history.len() - 1;
		self.modified = true;
	}

	pub fn restore_history(&mut self, index: usize) -> bool {
		if index >= self.history.len() {
			return false;
		}
		self.live_filter_backup = None;
		self.history_index = index;
		let snap = self.history[index].snapshot.clone();
		self.width = snap.width;
		self.height = snap.height;
		self.layers = snap.layers;
		self.active_layer = snap.active_layer.min(self.layers.len().saturating_sub(1));
		self.selection = snap.selection;
		self.composite.resize((self.width * self.height * 4) as usize, 0);
		self.dirty = true;
		true
	}

	pub fn undo(&mut self) -> bool {
		if self.history_index > 0 {
			self.restore_history(self.history_index - 1)
		} else {
			false
		}
	}

	pub fn redo(&mut self) -> bool {
		if self.history_index + 1 < self.history.len() {
			self.restore_history(self.history_index + 1)
		} else {
			false
		}
	}

	pub fn add_layer_above_active(&mut self, layer: Layer, history_label: &str) {
		let insert_at = (self.active_layer + 1).min(self.layers.len());
		self.layers.insert(insert_at, layer);
		self.active_layer = insert_at;
		self.dirty = true;
		self.push_history(history_label);
	}

	pub fn delete_active_layer(&mut self) -> bool {
		if self.layers.len() <= 1 {
			return false;
		}
		self.layers.remove(self.active_layer);
		if self.active_layer >= self.layers.len() {
			self.active_layer = self.layers.len() - 1;
		}
		self.dirty = true;
		self.push_history("Delete Layer");
		true
	}

	pub fn duplicate_active_layer(&mut self) {
		let id = self.alloc_layer_id();
		let mut copy = self.active().clone();
		copy.id = id;
		copy.name = format!("{} copy", copy.name);
		self.add_layer_above_active(copy, "Duplicate Layer");
	}

	pub fn move_active_layer(&mut self, delta: i32) -> bool {
		let idx = self.active_layer as i32;
		let target = idx + delta;
		if target < 0 || target >= self.layers.len() as i32 {
			return false;
		}
		self.layers.swap(idx as usize, target as usize);
		self.active_layer = target as usize;
		self.dirty = true;
		self.push_history("Reorder Layer");
		true
	}

	pub fn ensure_paintable_raster_index(&mut self) -> Option<usize> {
		if matches!(self.active().kind, LayerKind::Raster { .. }) && !self.active().locked {
			return Some(self.active_layer);
		}
		// Find highest unlocked visible raster layer, or create one if none exists.
		for i in (0..self.layers.len()).rev() {
			if matches!(self.layers[i].kind, LayerKind::Raster { .. }) && !self.layers[i].locked {
				self.active_layer = i;
				return Some(i);
			}
		}
		let id = self.alloc_layer_id();
		let layer = Layer::new_raster(id, format!("Layer {}", id), self.width, self.height, Rgba8::TRANSPARENT);
		self.add_layer_above_active(layer, "New Paint Layer");
		Some(self.active_layer)
	}
}

// ------------------------------------------------------------------ ultra-fast procedural demo artwork (fuel-safe!)

#[inline]
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
	let t = t.clamp(0.0, 1.0);
	[
		a[0] + (b[0] - a[0]) * t,
		a[1] + (b[1] - a[1]) * t,
		a[2] + (b[2] - a[2]) * t,
	]
}

fn ridge_height(nx: f32, freq: f32, seed: f32) -> f32 {
	(nx * freq + seed).sin() * 0.45
		+ (nx * freq * 2.13 + seed * 1.7).cos() * 0.25
		+ (nx * freq * 4.7 + seed * 3.1).sin() * 0.12
}

fn paint_demo_landscape(pixels: &mut [u8], width: u32, height: u32) {
	let w = width as usize;
	let h = height as usize;
	let wf = width as f32;
	let hf = height as f32;
	let aspect = wf / hf;
	let sun_x = 0.68f32;
	let sun_y = 0.30f32;
	let water_y = (hf * 0.68) as usize;

	// Precompute 1D ridge heights & slopes once per column (640 iterations)
	let mut m_far = vec![0usize; w];
	let mut m_peak = vec![0usize; w];
	let mut m_peak_lit = vec![0.5f32; w];
	let mut m_mid = vec![0usize; w];
	let mut m_near = vec![0usize; w];
	let mut snow_line = vec![0usize; w];
	let mut cloud_wave = vec![0.0f32; w];

	for x in 0..w {
		let nx = x as f32 / wf;
		let peak_dx = (nx - 0.44) * 3.8;
		let peak_cone = 0.27 / (1.0 + peak_dx * peak_dx * 2.1);
		let pf = (0.56 - peak_cone + ridge_height(nx, 6.0, 2.1) * 0.026).clamp(0.1, 0.9);
		m_peak[x] = (pf * hf) as usize;
		m_far[x] = ((0.50 + ridge_height(nx, 4.2, 0.7) * 0.075) * hf) as usize;
		m_mid[x] = ((0.58 + ridge_height(nx, 5.5, 4.3) * 0.068) * hf) as usize;
		m_near[x] = ((0.64 + ridge_height(nx, 7.2, 9.4) * 0.048) * hf) as usize;
		snow_line[x] = ((0.43 + (nx * 24.0).sin() * 0.018) * hf) as usize;
		cloud_wave[x] = ((nx * 11.0).sin() * 0.5 + (nx * 23.0 + 1.4).cos() * 0.35 + 0.5).clamp(0.0, 1.0);
	}
	for x in 0..w - 1 {
		let slope = (m_peak[x + 1] as f32 - m_peak[x] as f32) * 0.14;
		m_peak_lit[x] = (slope + 0.48).clamp(0.0, 1.0);
	}

	let sky_top = [0.09, 0.14, 0.27];
	let sky_mid = [0.27, 0.34, 0.52];
	let sky_horizon = [0.96, 0.67, 0.43];
	let sky_warm = [0.99, 0.86, 0.64];

	// Render sky + mountains (rows 0..water_y) with pure fast algebraic math (no exp/powf/fbm!)
	for y in 0..water_y {
		let ny = y as f32 / hf;
		let sky_t = (ny / 0.68).clamp(0.0, 1.0);
		let row_sky = if sky_t < 0.48 {
			lerp3(sky_top, sky_mid, sky_t / 0.48)
		} else {
			lerp3(sky_mid, sky_horizon, (sky_t - 0.48) / 0.52)
		};
		let dy = ny - sun_y;
		let dy2 = dy * dy;
		let cloud_band = if ny > 0.10 && ny < 0.44 {
			let cy = ((ny - 0.10) / 0.34 * std::f32::consts::PI).sin();
			cy * 0.38
		} else {
			0.0
		};
		let row = y * w;

		for x in 0..w {
			let mut col = row_sky;
			let nx = x as f32 / wf;
			let dx = (nx - sun_x) * aspect;
			let d2 = dx * dx + dy2;

			// Fast rational sun halo + crisp disc
			let halo = 0.045 / (0.065 + d2);
			if halo > 0.04 {
				col = lerp3(col, sky_warm, halo.min(0.88));
			}
			if d2 < 0.0028 {
				let edge = ((0.0028 - d2) / 0.0005).clamp(0.0, 1.0);
				col = lerp3(col, [1.0, 0.96, 0.85], edge);
			}

			if cloud_band > 0.01 {
				let ca = cloud_band * cloud_wave[x];
				if ca > 0.18 {
					col = lerp3(col, [0.98, 0.80, 0.66], (ca - 0.18).min(0.45));
				}
			}

			if y >= m_far[x] {
				col = [0.36, 0.37, 0.51];
			}
			if y >= m_peak[x] {
				let lit = m_peak_lit[x];
				let rock = lerp3([0.14, 0.19, 0.31], [0.35, 0.38, 0.52], lit);
				let snow = lerp3([0.82, 0.86, 0.94], [1.0, 0.92, 0.82], lit);
				let sm = ((snow_line[x] as f32 - y as f32) * 0.08).clamp(0.0, 1.0);
				col = lerp3(rock, snow, sm);
				let mist = ((ny - 0.47) * 4.2).clamp(0.0, 0.42);
				col = lerp3(col, [0.76, 0.64, 0.63], mist);
			}
			if y >= m_mid[x] {
				col = [0.19, 0.24, 0.36];
			}
			if y >= m_near[x] {
				col = [0.09, 0.13, 0.21];
			}

			let idx = (row + x) * 4;
			pixels[idx] = (col[0] * 255.0) as u8;
			pixels[idx + 1] = (col[1] * 255.0) as u8;
			pixels[idx + 2] = (col[2] * 255.0) as u8;
			pixels[idx + 3] = 255;
		}
	}

	// Render shimmering water reflection directly from the rendered sky rows (super fast!)
	for y in water_y..h {
		let depth = (y - water_y) as f32 / (h - water_y).max(1) as f32;
		let src_y = water_y.saturating_sub(((y - water_y) as f32 * 0.92) as usize + 1);
		let ripple_shift = ((y as f32 * 0.55).sin() * (2.0 + depth * 5.0)) as i32;
		let dark_mix = 0.28 + depth * 0.40;
		let inv_mix = 1.0 - dark_mix;
		let shimmer_w = (0.025 + depth * 0.085) * wf;
		let sun_px = sun_x * wf;
		let wave_hi = ((y as f32 * 0.85).sin() * 0.5 + 0.5) * 0.85;
		let row = y * w;

		for x in 0..w {
			let sx = (x as i32 + ripple_shift).clamp(0, w as i32 - 1) as usize;
			let si = (src_y * w + sx) * 4;
			let mut r = pixels[si] as f32 * inv_mix + 16.0 * dark_mix;
			let mut g = pixels[si + 1] as f32 * inv_mix + 28.0 * dark_mix;
			let mut b = pixels[si + 2] as f32 * inv_mix + 52.0 * dark_mix;

			let dist_sun = (x as f32 - sun_px).abs();
			if dist_sun < shimmer_w {
				let t = (1.0 - dist_sun / shimmer_w) * wave_hi;
				r = r * (1.0 - t) + 255.0 * t;
				g = g * (1.0 - t) + 220.0 * t;
				b = b * (1.0 - t) + 148.0 * t;
			}
			let di = (row + x) * 4;
			pixels[di] = r.clamp(0.0, 255.0) as u8;
			pixels[di + 1] = g.clamp(0.0, 255.0) as u8;
			pixels[di + 2] = b.clamp(0.0, 255.0) as u8;
			pixels[di + 3] = 255;
		}
	}
}
