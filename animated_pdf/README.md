# Animated PDF Viewer (`animated_pdf`)

A zero-dependency Aqua site that plays animated AcroForm PDFs (from 200 KB up to 800+ MB) and falls back to Aqua's native PDF renderer for any standard static, multi-page, or encrypted PDF.

## Install in Any Aqua Browser

1. Copy the entire `animated_pdf/` folder into your Aqua `sites/` directory:
   ```text
   <aqua-dir>/sites/animated_pdf/
   ├── Cargo.toml
   ├── main.rs
   ├── pdf.rs
   ├── inflate.rs
   ├── README.md
   └── assets/
       └── 100(13fps)Long.pdf
   ```
2. Make sure the Rust `wasm32-unknown-unknown` target is installed once on the machine:
   ```bash
   rustup target add wasm32-unknown-unknown
   ```
3. Launch `aqua.exe`, press `Ctrl+L`, type `animated_pdf`, and press `Enter`.

> **Note:** `animated_pdf` has **zero external crate dependencies**, so it builds completely offline. It imports `../../sdk/aqua.rs` just like the other built-in sites, so it works in any Aqua build with a matching SDK version.

## Usage

- Opens and auto-plays the bundled sample (`100(13fps)Long.pdf`) immediately.
- Click **Open PDF…** (`Ctrl+O`) or **drag-and-drop** any PDF onto the window.
- Keyboard shortcuts (animated mode): `Space` to play/pause, `←` / `→` to step frames.

## Example PDFs Tested

| Example File | Size | Mode | Notes |
| --- | --- | --- | --- |
| `100(13fps)Long.pdf` *(bundled)* | 214 KB | Vector (`Picture`) | 24 frames, 13 fps (`77 ms`), embedded `Px437_Sharp_PC3K` font |
| `SangWoo(14)180Long.pdf` | 489 KB | Vector (`Picture`) | 24 frames, 14 fps (`72 ms`), ~180 cols, embedded `Px437_Amstrad_PC` font |
| `SangWoo(14)1800Long.pdf` | 35.2 MB | Subpixel Raster (`ImageId`) | 24 frames, ~1,800 cols, streamed via `xref` + chunked DEFLATE |
| `SangWoo(14)10000Long.pdf` | 816.7 MB | Subpixel Raster (`ImageId`) | 24 frames, ~10,000 cols, random-access `xref` (never loads full file into RAM) |
| Any standard PDF | Any | Native (`pdf_page`) | Multi-page scroll + password unlock via Aqua's built-in PDF engine |

## Architecture

- **Random-access `xref` reader (`pdf.rs`)**: Uses `read_file(ui, file, offset, buf)` to read only the trailer, `xref` table, fonts, and stream spans (~25 KB I/O even for an 816 MB PDF).
- **Resumable streaming DEFLATE (`inflate.rs`)**: Pure-Rust RFC 1950/1951 decompressor with a 10-bit Huffman fast table and a fixed 64 KB sliding window, budgeted per tick to stay safely within Aqua's WebAssembly fuel limit.
- **Dual vector/raster renderer (`main.rs`, `pdf.rs`)**: Renders normal-density animated PDFs as crisp GPU-backed `Picture`s with embedded TrueType fonts, and automatically switches to subpixel-averaged RGBA rasterization (`upload_pixels`) with progressive playback for ultra-dense PDFs.
