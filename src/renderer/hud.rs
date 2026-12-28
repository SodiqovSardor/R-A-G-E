use ash::vk;

use crate::assets::texture::TextureData;

pub const ATLAS_COLS: u32 = 16;
pub const ATLAS_ROWS: u32 = 6;
pub const CELL_SIZE: u32 = 8;
pub const ATLAS_WIDTH: u32 = ATLAS_COLS * CELL_SIZE;
pub const ATLAS_HEIGHT: u32 = ATLAS_ROWS * CELL_SIZE;
pub const WHITE_CELL_INDEX: u32 = 95;
pub const FONT_FIRST_CHAR: u8 = 32;
pub const FONT_LAST_CHAR: u8 = 126;
pub const MAX_HUD_QUADS: usize = 4096;
pub const VERTICES_PER_QUAD: usize = 6;

/// 5x7 glyph patterns for printable ASCII 32..=126.
/// Each row uses bits 4..0 from left to right.
const FONT_5X7: [[u8; 7]; 95] = [
    // 32 space
    [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000],
    // 33 !
    [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100],
    // 34 "
    [0b01010, 0b01010, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000],
    // 35 #
    [0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010],
    // 36 $
    [0b00100, 0b01111, 0b10100, 0b01110, 0b00101, 0b11110, 0b00100],
    // 37 %
    [0b11000, 0b11001, 0b00010, 0b00100, 0b01000, 0b10011, 0b00011],
    // 38 &
    [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101],
    // 39 '
    [0b00100, 0b00100, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000],
    // 40 (
    [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
    // 41 )
    [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
    // 42 *
    [0b00000, 0b00100, 0b10101, 0b01110, 0b10101, 0b00100, 0b00000],
    // 43 +
    [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
    // 44 ,
    [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00110, 0b00100],
    // 45 -
    [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
    // 46 .
    [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00110, 0b00110],
    // 47 /
    [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
    // 48 0
    [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
    // 49 1
    [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
    // 50 2
    [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111],
    // 51 3
    [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
    // 52 4
    [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
    // 53 5
    [0b11111, 0b10000, 0b10000, 0b11110, 0b00001, 0b00001, 0b11110],
    // 54 6
    [0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
    // 55 7
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
    // 56 8
    [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
    // 57 9
    [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
    // 58 :
    [0b00000, 0b00110, 0b00110, 0b00000, 0b00110, 0b00110, 0b00000],
    // 59 ;
    [0b00000, 0b00110, 0b00110, 0b00000, 0b00110, 0b00100, 0b01000],
    // 60 <
    [0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010],
    // 61 =
    [0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000],
    // 62 >
    [0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000],
    // 63 ?
    [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b00000, 0b00100],
    // 64 @
    [0b01110, 0b10001, 0b10111, 0b10101, 0b10111, 0b10000, 0b01110],
    // 65 A
    [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
    // 66 B
    [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
    // 67 C
    [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
    // 68 D
    [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
    // 69 E
    [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
    // 70 F
    [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
    // 71 G
    [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
    // 72 H
    [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
    // 73 I
    [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
    // 74 J
    [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100],
    // 75 K
    [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
    // 76 L
    [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
    // 77 M
    [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
    // 78 N
    [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
    // 79 O
    [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
    // 80 P
    [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
    // 81 Q
    [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
    // 82 R
    [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
    // 83 S
    [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
    // 84 T
    [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
    // 85 U
    [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
    // 86 V
    [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
    // 87 W
    [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010],
    // 88 X
    [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
    // 89 Y
    [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
    // 90 Z
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
    // 91 [
    [0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110],
    // 92 backslash
    [0b10000, 0b01000, 0b01000, 0b00100, 0b00010, 0b00010, 0b00001],
    // 93 ]
    [0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110],
    // 94 ^
    [0b00100, 0b01010, 0b10001, 0b00000, 0b00000, 0b00000, 0b00000],
    // 95 _
    [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
    // 96 `
    [0b01000, 0b00100, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000],
    // 97 a
    [0b00000, 0b00000, 0b01110, 0b00001, 0b01111, 0b10001, 0b01111],
    // 98 b
    [0b10000, 0b10000, 0b10110, 0b11001, 0b10001, 0b10001, 0b11110],
    // 99 c
    [0b00000, 0b00000, 0b01110, 0b10000, 0b10000, 0b10001, 0b01110],
    // 100 d
    [0b00001, 0b00001, 0b01101, 0b10011, 0b10001, 0b10001, 0b01111],
    // 101 e
    [0b00000, 0b00000, 0b01110, 0b10001, 0b11111, 0b10000, 0b01110],
    // 102 f
    [0b00110, 0b01001, 0b01000, 0b11100, 0b01000, 0b01000, 0b01000],
    // 103 g
    [0b00000, 0b01111, 0b10001, 0b10001, 0b01111, 0b00001, 0b01110],
    // 104 h
    [0b10000, 0b10000, 0b10110, 0b11001, 0b10001, 0b10001, 0b10001],
    // 105 i
    [0b00100, 0b00000, 0b01100, 0b00100, 0b00100, 0b00100, 0b01110],
    // 106 j
    [0b00010, 0b00000, 0b00110, 0b00010, 0b00010, 0b10010, 0b01100],
    // 107 k
    [0b10000, 0b10000, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010],
    // 108 l
    [0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
    // 109 m
    [0b00000, 0b00000, 0b11010, 0b10101, 0b10101, 0b10001, 0b10001],
    // 110 n
    [0b00000, 0b00000, 0b10110, 0b11001, 0b10001, 0b10001, 0b10001],
    // 111 o
    [0b00000, 0b00000, 0b01110, 0b10001, 0b10001, 0b10001, 0b01110],
    // 112 p
    [0b00000, 0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000],
    // 113 q
    [0b00000, 0b01101, 0b10011, 0b10001, 0b01111, 0b00001, 0b00001],
    // 114 r
    [0b00000, 0b00000, 0b10110, 0b11001, 0b10000, 0b10000, 0b10000],
    // 115 s
    [0b00000, 0b00000, 0b01111, 0b10000, 0b01110, 0b00001, 0b11110],
    // 116 t
    [0b01000, 0b01000, 0b11100, 0b01000, 0b01000, 0b01001, 0b00110],
    // 117 u
    [0b00000, 0b00000, 0b10001, 0b10001, 0b10001, 0b10011, 0b01101],
    // 118 v
    [0b00000, 0b00000, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
    // 119 w
    [0b00000, 0b00000, 0b10001, 0b10001, 0b10101, 0b10101, 0b01010],
    // 120 x
    [0b00000, 0b00000, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001],
    // 121 y
    [0b00000, 0b00000, 0b10001, 0b10001, 0b01111, 0b00001, 0b01110],
    // 122 z
    [0b00000, 0b00000, 0b11111, 0b00010, 0b00100, 0b01000, 0b11111],
    // 123 {
    [0b00110, 0b01000, 0b01000, 0b10000, 0b01000, 0b01000, 0b00110],
    // 124 |
    [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
    // 125 }
    [0b01100, 0b00010, 0b00010, 0b00001, 0b00010, 0b00010, 0b01100],
    // 126 ~
    [0b00000, 0b00000, 0b01000, 0b10101, 0b00010, 0b00000, 0b00000],
];

/// Build the procedural 8x8 ASCII bitmap font atlas.
/// The last cell (index 95) is solid white for rectangles and other shapes.
pub fn font_atlas() -> TextureData {
    let mut rgba = vec![0u8; (ATLAS_WIDTH * ATLAS_HEIGHT * 4) as usize];
    let mut set_white = |x: u32, y: u32| {
        if x < ATLAS_WIDTH && y < ATLAS_HEIGHT {
            let offset = ((y * ATLAS_WIDTH + x) * 4) as usize;
            rgba[offset] = 255;
            rgba[offset + 1] = 255;
            rgba[offset + 2] = 255;
            rgba[offset + 3] = 255;
        }
    };

    for (glyph_index, rows) in FONT_5X7.iter().enumerate() {
        let cell_x = (glyph_index as u32 % ATLAS_COLS) * CELL_SIZE;
        let cell_y = (glyph_index as u32 / ATLAS_COLS) * CELL_SIZE;
        for (row, bits) in rows.iter().enumerate() {
            for col in 0..5 {
                if (bits >> (4 - col)) & 1 != 0 {
                    set_white(cell_x + 1 + col as u32, cell_y + row as u32);
                }
            }
        }
    }

    let white_x = (WHITE_CELL_INDEX % ATLAS_COLS) * CELL_SIZE;
    let white_y = (WHITE_CELL_INDEX / ATLAS_COLS) * CELL_SIZE;
    for y in 0..CELL_SIZE {
        for x in 0..CELL_SIZE {
            set_white(white_x + x, white_y + y);
        }
    }

    TextureData {
        width: ATLAS_WIDTH,
        height: ATLAS_HEIGHT,
        rgba,
        srgb: true,
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HudPushConstants {
    pub screen_size: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HudVertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

impl HudVertex {
    pub fn binding_description() -> vk::VertexInputBindingDescription {
        vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(std::mem::size_of::<Self>() as u32)
            .input_rate(vk::VertexInputRate::VERTEX)
    }

    pub fn attribute_descriptions() -> [vk::VertexInputAttributeDescription; 3] {
        [
            vk::VertexInputAttributeDescription::default()
                .location(0)
                .binding(0)
                .format(vk::Format::R32G32_SFLOAT)
                .offset(0),
            vk::VertexInputAttributeDescription::default()
                .location(1)
                .binding(0)
                .format(vk::Format::R32G32_SFLOAT)
                .offset(8),
            vk::VertexInputAttributeDescription::default()
                .location(2)
                .binding(0)
                .format(vk::Format::R32G32B32A32_SFLOAT)
                .offset(16),
        ]
    }
}

fn white_uv() -> [f32; 2] {
    let cell_x = (WHITE_CELL_INDEX % ATLAS_COLS) as f32 * CELL_SIZE as f32;
    let cell_y = (WHITE_CELL_INDEX / ATLAS_COLS) as f32 * CELL_SIZE as f32;
    [
        (cell_x + CELL_SIZE as f32 * 0.5) / ATLAS_WIDTH as f32,
        (cell_y + CELL_SIZE as f32 * 0.5) / ATLAS_HEIGHT as f32,
    ]
}

fn glyph_uv(index: usize) -> [f32; 4] {
    let cell_x = (index as u32 % ATLAS_COLS) as f32 * CELL_SIZE as f32;
    let cell_y = (index as u32 / ATLAS_COLS) as f32 * CELL_SIZE as f32;
    let u0 = cell_x / ATLAS_WIDTH as f32;
    let v0 = cell_y / ATLAS_HEIGHT as f32;
    let u1 = (cell_x + CELL_SIZE as f32) / ATLAS_WIDTH as f32;
    let v1 = (cell_y + CELL_SIZE as f32) / ATLAS_HEIGHT as f32;
    [u0, v0, u1, v1]
}

/// CPU-side batched HUD draw list. One vertex buffer and one atlas texture
/// render every quad in a single draw call.
pub struct Hud {
    vertices: Vec<HudVertex>,
    overflowed: bool,
}

impl Default for Hud {
    fn default() -> Self {
        Self::new()
    }
}

impl Hud {
    pub fn new() -> Self {
        Self {
            vertices: Vec::with_capacity(MAX_HUD_QUADS * VERTICES_PER_QUAD),
            overflowed: false,
        }
    }

    pub fn clear(&mut self) {
        self.vertices.clear();
        self.overflowed = false;
    }

    pub fn vertices(&self) -> &[HudVertex] {
        &self.vertices
    }

    pub fn quad_count(&self) -> usize {
        self.vertices.len() / VERTICES_PER_QUAD
    }

    #[allow(dead_code)] // Public HUD overflow query reserved for games and tests.
    pub fn overflowed(&self) -> bool {
        self.overflowed
    }

    #[allow(clippy::too_many_arguments)]
    fn push_quad(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        u0: f32,
        v0: f32,
        u1: f32,
        v1: f32,
        color: [f32; 4],
    ) {
        if w <= 0.0 || h <= 0.0 || !w.is_finite() || !h.is_finite() {
            return;
        }
        if self.quad_count() >= MAX_HUD_QUADS {
            self.overflowed = true;
            return;
        }
        let p0 = [x, y];
        let p1 = [x + w, y];
        let p2 = [x + w, y + h];
        let p3 = [x, y + h];
        let uv0 = [u0, v0];
        let uv1 = [u1, v0];
        let uv2 = [u1, v1];
        let uv3 = [u0, v1];
        self.vertices.extend_from_slice(&[
            HudVertex { pos: p0, uv: uv0, color },
            HudVertex { pos: p1, uv: uv1, color },
            HudVertex { pos: p2, uv: uv2, color },
            HudVertex { pos: p0, uv: uv0, color },
            HudVertex { pos: p2, uv: uv2, color },
            HudVertex { pos: p3, uv: uv3, color },
        ]);
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        let uv = white_uv();
        self.push_quad(x, y, w, h, uv[0], uv[1], uv[0], uv[1], color);
    }

    pub fn rect_outline(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        thickness: f32,
        color: [f32; 4],
    ) {
        if w <= 0.0 || h <= 0.0 || thickness <= 0.0 {
            return;
        }
        let t = thickness.min(w * 0.5).min(h * 0.5);
        self.rect(x, y, w, t, color);
        self.rect(x, y + h - t, w, t, color);
        self.rect(x, y, t, h, color);
        self.rect(x + w - t, y, t, h, color);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn bar(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        fill_ratio: f32,
        bg_color: [f32; 4],
        fill_color: [f32; 4],
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.rect(x, y, w, h, bg_color);
        let ratio = if fill_ratio.is_finite() {
            fill_ratio.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if ratio > 0.0 {
            self.rect(x, y, w * ratio, h, fill_color);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn crosshair(
        &mut self,
        screen_w: f32,
        screen_h: f32,
        size: f32,
        gap: f32,
        thickness: f32,
        color: [f32; 4],
    ) {
        if size <= 0.0 || thickness <= 0.0 {
            return;
        }
        let cx = screen_w * 0.5;
        let cy = screen_h * 0.5;
        let half_t = thickness * 0.5;
        self.rect(cx - gap - size, cy - half_t, size, thickness, color);
        self.rect(cx + gap, cy - half_t, size, thickness, color);
        self.rect(cx - half_t, cy - gap - size, thickness, size, color);
        self.rect(cx - half_t, cy + gap, thickness, size, color);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        x: f32,
        y: f32,
        scale: f32,
        color: [f32; 4],
        text: &str,
    ) {
        if scale <= 0.0 || !scale.is_finite() {
            return;
        }
        let cell = CELL_SIZE as f32 * scale;
        let mut cursor_x = x;
        let mut cursor_y = y;
        for ch in text.chars() {
            if ch == '\n' {
                cursor_x = x;
                cursor_y += cell;
                continue;
            }
            let index = if (FONT_FIRST_CHAR as u32..=FONT_LAST_CHAR as u32).contains(&(ch as u32)) {
                (ch as u32 - FONT_FIRST_CHAR as u32) as usize
            } else if ch == '\r' {
                continue;
            } else {
                (b'?' - FONT_FIRST_CHAR) as usize
            };
            if ch != ' ' {
                let uv = glyph_uv(index);
                self.push_quad(
                    cursor_x,
                    cursor_y,
                    cell,
                    cell,
                    uv[0],
                    uv[1],
                    uv[2],
                    uv[3],
                    color,
                );
            }
            cursor_x += cell;
        }
    }

    pub fn text_shadow(
        &mut self,
        x: f32,
        y: f32,
        scale: f32,
        color: [f32; 4],
        text: &str,
    ) {
        let offset = scale.max(1.0);
        self.text(x + offset, y + offset, scale, [0.0, 0.0, 0.0, 0.7], text);
        self.text(x, y, scale, color, text);
    }

    /// Translucent filled panel with a crisp 1 px outline (5 quads).
    pub fn panel(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        fill_color: [f32; 4],
        outline_color: [f32; 4],
    ) {
        if w <= 0.0 || h <= 0.0 || !w.is_finite() || !h.is_finite() {
            return;
        }
        self.rect(x, y, w, h, fill_color);
        self.rect_outline(x, y, w, h, 1.0, outline_color);
    }

    /// Draw text horizontally centered in a screen of width `screen_w`.
    pub fn text_centered(
        &mut self,
        screen_w: f32,
        y: f32,
        scale: f32,
        color: [f32; 4],
        text: &str,
    ) {
        let (width, _) = self.measure_text(scale, text);
        self.text((screen_w - width) * 0.5, y, scale, color, text);
    }

    /// Shadowed text horizontally centered in a screen of width `screen_w`.
    #[allow(dead_code)] // Public HUD helper reserved for games.
    pub fn text_shadow_centered(
        &mut self,
        screen_w: f32,
        y: f32,
        scale: f32,
        color: [f32; 4],
        text: &str,
    ) {
        let (width, _) = self.measure_text(scale, text);
        self.text_shadow((screen_w - width) * 0.5, y, scale, color, text);
    }

    pub fn measure_text(&self, scale: f32, text: &str) -> (f32, f32) {
        if scale <= 0.0 || !scale.is_finite() || text.is_empty() {
            return (0.0, 0.0);
        }
        let mut max_cols = 0usize;
        let mut lines = 1usize;
        let mut col = 0usize;
        for ch in text.chars() {
            if ch == '\n' {
                max_cols = max_cols.max(col);
                col = 0;
                lines += 1;
            } else {
                col += 1;
            }
        }
        max_cols = max_cols.max(col);
        let cell = CELL_SIZE as f32 * scale;
        (max_cols as f32 * cell, lines as f32 * cell)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_atlas_has_expected_size_and_white_cell() {
        let atlas = font_atlas();
        assert_eq!(atlas.width, ATLAS_WIDTH);
        assert_eq!(atlas.height, ATLAS_HEIGHT);
        assert_eq!(atlas.width, 128);
        assert_eq!(atlas.height, 48);
        assert_eq!(atlas.rgba.len(), (ATLAS_WIDTH * ATLAS_HEIGHT * 4) as usize);

        let white_x = (WHITE_CELL_INDEX % ATLAS_COLS) * CELL_SIZE + CELL_SIZE / 2;
        let white_y = (WHITE_CELL_INDEX / ATLAS_COLS) * CELL_SIZE + CELL_SIZE / 2;
        let offset = ((white_y * ATLAS_WIDTH + white_x) * 4) as usize;
        assert_eq!(&atlas.rgba[offset..offset + 4], &[255, 255, 255, 255]);
    }

    #[test]
    fn rect_and_outline_push_expected_quads() {
        let mut hud = Hud::new();
        hud.rect(10.0, 20.0, 30.0, 40.0, [1.0; 4]);
        assert_eq!(hud.quad_count(), 1);
        assert_eq!(hud.vertices().len(), 6);
        assert_eq!(hud.vertices()[0].pos, [10.0, 20.0]);
        assert_eq!(hud.vertices()[2].pos, [40.0, 60.0]);

        hud.rect_outline(0.0, 0.0, 100.0, 50.0, 2.0, [1.0; 4]);
        assert_eq!(hud.quad_count(), 5);
    }

    #[test]
    fn bar_clamps_fill_ratio() {
        let mut hud = Hud::new();
        hud.bar(0.0, 0.0, 100.0, 10.0, 0.5, [0.0; 4], [1.0; 4]);
        assert_eq!(hud.quad_count(), 2);
        let fill = &hud.vertices()[6..12];
        let max_x = fill.iter().map(|vertex| vertex.pos[0]).fold(0.0, f32::max);
        assert!((max_x - 50.0).abs() < 1e-4);

        let mut over = Hud::new();
        over.bar(0.0, 0.0, 100.0, 10.0, 5.0, [0.0; 4], [1.0; 4]);
        assert_eq!(over.quad_count(), 2);
        let fill = &over.vertices()[6..12];
        let max_x = fill.iter().map(|vertex| vertex.pos[0]).fold(0.0, f32::max);
        assert!((max_x - 100.0).abs() < 1e-4);

        let mut under = Hud::new();
        under.bar(0.0, 0.0, 100.0, 10.0, -2.0, [0.0; 4], [1.0; 4]);
        assert_eq!(under.quad_count(), 1);
    }

    #[test]
    fn text_handles_spaces_newlines_and_unknown_chars() {
        let mut spaced = Hud::new();
        spaced.text(0.0, 0.0, 1.0, [1.0; 4], "A B");
        assert_eq!(spaced.quad_count(), 2);
        let second_x = spaced.vertices()[6].pos[0];
        assert!((second_x - 16.0).abs() < 1e-4);

        let mut multiline = Hud::new();
        multiline.text(0.0, 0.0, 1.0, [1.0; 4], "A\nB");
        assert_eq!(multiline.quad_count(), 2);
        assert!((multiline.vertices()[6].pos[1] - 8.0).abs() < 1e-4);

        let mut unknown = Hud::new();
        unknown.text(0.0, 0.0, 1.0, [1.0; 4], "A\u{7f}");
        let mut question = Hud::new();
        question.text(0.0, 0.0, 1.0, [1.0; 4], "A?");
        assert_eq!(unknown.quad_count(), 2);
        assert_eq!(
            unknown.vertices()[6].uv,
            question.vertices()[6].uv
        );
    }

    #[test]
    fn measure_text_reports_lines_and_width() {
        let hud = Hud::new();
        assert_eq!(hud.measure_text(1.0, "AB"), (16.0, 8.0));
        assert_eq!(hud.measure_text(2.0, "AB"), (32.0, 16.0));
        assert_eq!(hud.measure_text(1.0, "A\nBCD"), (24.0, 16.0));
        assert_eq!(hud.measure_text(1.0, ""), (0.0, 0.0));
    }

    #[test]
    fn panel_and_centered_text_helpers_push_expected_quads() {
        let mut panel = Hud::new();
        panel.panel(10.0, 20.0, 100.0, 40.0, [0.0, 0.0, 0.0, 0.5], [1.0; 4]);
        assert_eq!(panel.quad_count(), 5);
        // Zero or invalid sizes draw nothing.
        panel.panel(0.0, 0.0, 0.0, 10.0, [1.0; 4], [1.0; 4]);
        assert_eq!(panel.quad_count(), 5);

        let mut centered = Hud::new();
        centered.text_centered(100.0, 12.0, 1.0, [1.0; 4], "AB");
        assert_eq!(centered.quad_count(), 2);
        assert!((centered.vertices()[0].pos[0] - 42.0).abs() < 1e-4);
        assert!((centered.vertices()[0].pos[1] - 12.0).abs() < 1e-4);

        let mut shadow = Hud::new();
        shadow.text_shadow_centered(100.0, 12.0, 1.0, [1.0; 4], "AB");
        assert_eq!(shadow.quad_count(), 4);
    }

    #[test]
    fn quad_cap_overflow_is_guarded() {
        let mut hud = Hud::new();
        for index in 0..(MAX_HUD_QUADS + 250) {
            hud.rect(index as f32, 0.0, 1.0, 1.0, [1.0; 4]);
        }
        assert_eq!(hud.quad_count(), MAX_HUD_QUADS);
        assert!(hud.overflowed());
        assert_eq!(hud.vertices().len(), MAX_HUD_QUADS * VERTICES_PER_QUAD);
    }
}
