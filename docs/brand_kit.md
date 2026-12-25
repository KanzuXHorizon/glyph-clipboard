# GLYPH Brand Kit

**Tagline:** Your clipboard, refined.
**Pillars:** Native · Private · Instant

## Assets (`assets/brand/`)

| File | Purpose |
| --- | --- |
| `glyph_logo.svg` | Primary vector logo (Dark squircle + clipboard notch + geometric G + spark dot) |
| `glyph_logo_light.svg` | Primary vector logo for Light surfaces |
| `glyph_mark_mono.svg` | Monochrome UI header mark (embedded directly via `include_bytes!` in `src/ui/icons.rs`) |
| `glyph.ico` | Multi-resolution Windows icon (`16, 32, 48, 64, 256 px` PNG-in-ICO) for exe, taskbar, and system tray |
| `glyph_icon_512.png` / `256` / `32` | Store, README, and HiDPI raster exports |
| `glyph_icon_256_light.png` | Light-surface raster export |

## Core color palette

| Token | Hex | Role |
| --- | --- | --- |
| Ink | `#141518` | Dark popup background |
| Surface | `#212329` | Dark cards & inputs |
| Accent | `#A8C0FF` | Primary CTA, focus ring, Dark mark gradient |
| Spark | `#79E2FF` | Precision dot, type/cyan accent |
| Light Blue | `#2563EB` | Light theme primary accent & logo |

## Usage rules

- Minimum digital icon size: `16×16 px` (`glyph.ico` provides a dedicated 16px frame).
- Keep at least `12%` clear space around the squircle mark.
- Use `glyph_mark_mono.svg` inside compact UI headers (monochrome accent or primary foreground).
- Do not distort, recolor the spark dot to red/warning hues, or place the Dark mark on low-contrast gray surfaces.
