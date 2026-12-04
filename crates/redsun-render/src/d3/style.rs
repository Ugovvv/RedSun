//! Retro console look: every effect is a plain setting, so presets are only starting points.

/// Built-in starting points for [`RetroStyle`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StylePreset {
    /// Clean, no console emulation.
    Modern,
    /// Sony `PlayStation`: low resolution, wobbling vertices, warped textures, dithering.
    Psx,
    /// Nintendo 64: blurry bilinear textures, fog, 15-bit colour.
    N64,
    /// Arcade/consumer CRT: scanlines, phosphor mask, curved glass.
    Crt,
    /// Handheld four-shade green screen.
    GameBoy,
}

impl StylePreset {
    /// Every preset, in menu order.
    pub const ALL: [Self; 5] = [Self::Modern, Self::Psx, Self::N64, Self::Crt, Self::GameBoy];

    /// Name shown in menus and used on the command line.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Modern => "modern",
            Self::Psx => "psx",
            Self::N64 => "n64",
            Self::Crt => "crt",
            Self::GameBoy => "gameboy",
        }
    }

    /// Finds a preset by its [`name`](Self::name).
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|preset| preset.name() == name)
    }
}

/// All settings of the retro renderer.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools)] // each flag is an independent user-facing switch
pub struct RetroStyle {
    /// Internal render width in pixels.
    pub internal_width: u32,
    /// Internal render height in pixels.
    pub internal_height: u32,
    /// Snap projected vertices to whole pixels (the `PlayStation` wobble).
    pub vertex_snap: bool,
    /// Interpolate textures without perspective correction (`PlayStation` warping).
    pub affine_textures: bool,
    /// Bilinear texture filtering (Nintendo 64 blur).
    pub bilinear_textures: bool,
    /// Smooth the internal image when scaling it up.
    pub bilinear_upscale: bool,
    /// Ordered dithering before reducing colour depth.
    pub dither: bool,
    /// Bits per colour channel, 1 to 8.
    pub color_bits: u8,
    /// Distance fog.
    pub fog: bool,
    /// Fog starts at this distance.
    pub fog_near: f32,
    /// Fog is total at this distance.
    pub fog_far: f32,
    /// Four-colour palette mapped from brightness, darkest first.
    pub palette: Option<[[u8; 3]; 4]>,
    /// Scanline darkness, 0 to 1.
    pub scanlines: f32,
    /// Phosphor mask strength, 0 to 1.
    pub mask: f32,
    /// Screen curvature, 0 to 0.5.
    pub curvature: f32,
    /// Corner darkening, 0 to 1.
    pub vignette: f32,
}

impl RetroStyle {
    /// Settings for a preset.
    #[must_use]
    pub fn preset(preset: StylePreset) -> Self {
        let base = Self {
            internal_width: 640,
            internal_height: 480,
            vertex_snap: false,
            affine_textures: false,
            bilinear_textures: false,
            bilinear_upscale: false,
            dither: false,
            color_bits: 8,
            fog: false,
            fog_near: 8.0,
            fog_far: 40.0,
            palette: None,
            scanlines: 0.0,
            mask: 0.0,
            curvature: 0.0,
            vignette: 0.0,
        };
        match preset {
            StylePreset::Modern => Self {
                bilinear_textures: true,
                bilinear_upscale: true,
                ..base
            },
            StylePreset::Psx => Self {
                internal_width: 320,
                internal_height: 240,
                vertex_snap: true,
                affine_textures: true,
                dither: true,
                color_bits: 5,
                fog: true,
                fog_near: 10.0,
                fog_far: 34.0,
                ..base
            },
            StylePreset::N64 => Self {
                internal_width: 320,
                internal_height: 240,
                bilinear_textures: true,
                bilinear_upscale: true,
                dither: true,
                color_bits: 5,
                fog: true,
                fog_near: 12.0,
                fog_far: 40.0,
                ..base
            },
            StylePreset::Crt => Self {
                internal_width: 320,
                internal_height: 240,
                bilinear_upscale: true,
                scanlines: 0.55,
                mask: 0.35,
                curvature: 0.12,
                vignette: 0.5,
                ..base
            },
            StylePreset::GameBoy => Self {
                internal_width: 160,
                internal_height: 144,
                vertex_snap: true,
                affine_textures: true,
                dither: true,
                palette: Some([[15, 56, 15], [48, 98, 48], [139, 172, 15], [155, 188, 15]]),
                fog: true,
                fog_near: 8.0,
                fog_far: 28.0,
                ..base
            },
        }
    }
}
