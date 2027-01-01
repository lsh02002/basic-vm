use minifb::{ Scale, Window, WindowOptions };
use std::time::{ Duration, Instant };
use font8x8::{ UnicodeFonts, BASIC_FONTS };

use minifb::{ Key, KeyRepeat };

use crossterm::event::{ KeyCode, KeyEvent, KeyModifiers };

use std::collections::VecDeque;

pub const TEXT_COLS: usize = WIDTH / 8;
pub const TEXT_ROWS: usize = HEIGHT / 8;

pub const WIDTH: usize = 320;
pub const HEIGHT: usize = 200;
pub const PAGE_COUNT: usize = 8;

pub const PALETTE: [u32; 16] = [
    0x000000, 0x0000aa, 0x00aa00, 0x00aaaa, 0xaa0000, 0xaa00aa, 0xaa5500, 0xaaaaaa, 0x555555, 0x5555ff,
    0x55ff55, 0x55ffff, 0xff5555, 0xff55ff, 0xffff55, 0xffffff,
];

pub struct Graphics {
    window: Window,

    pages: Vec<Vec<u8>>,
    framebuffer: Vec<u32>,

    pub active_page: usize,
    pub visible_page: usize,

    pub foreground: u8,
    pub background: u8,

    last_present: Instant,

    pub last_point: (i32, i32),
    pub palette: [u32; 16],
    pub key_labels: bool,

    key_events: VecDeque<KeyEvent>,
    pub view: ViewRect,
    pub world: Option<WorldRect>,

    pub mode: i32,
}

#[derive(Debug, Clone, Copy)]
pub enum PutMode {
    Pset,
    Preset,
    And,
    Or,
    Xor,
}

impl PutMode {
    pub fn decode(value: usize) -> Result<Self, String> {
        match value {
            0 => Ok(Self::Pset),
            1 => Ok(Self::Preset),
            2 => Ok(Self::And),
            3 => Ok(Self::Or),
            4 => Ok(Self::Xor),

            _ => Err("invalid PUT mode".into()),
        }
    }

    pub fn apply(self, dst: u8, src: u8) -> u8 {
        match self {
            Self::Pset => src,
            Self::Preset => src ^ 0x0f,
            Self::And => dst & src,
            Self::Or => dst | src,
            Self::Xor => dst ^ src,
        }
    }
}

pub fn sprite_layout(words: &[i16], bpp: usize) -> Result<(usize, usize, usize), String> {
    if !matches!(bpp, 1 | 2 | 4) {
        return Err("invalid sprite bpp".into());
    }

    if words.len() < 2 {
        return Err("invalid sprite header".into());
    }

    let width_bits = words[0] as u16 as usize;
    let height = words[1] as u16 as usize;

    if width_bits == 0 || width_bits % bpp != 0 {
        return Err("invalid sprite width".into());
    }

    let width = width_bits / bpp;

    if width > WIDTH || height == 0 || height > HEIGHT {
        return Err("invalid sprite dimensions".into());
    }

    // 화면 모드별 한 행의 바이트 계산
    let row_bytes = (width * bpp + 7) / 8;

    let data_bytes = row_bytes * height;

    // 헤더 2워드 + 이미지 데이터
    let word_count = 2 + (data_bytes + 1) / 2;

    Ok((width, height, word_count))
}

pub fn sprite_bpp(mode: u8) -> usize {
    match mode {
        1 => 2,
        2 => 1,
        _ => 4,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ViewRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub screen: bool,
}

impl Default for ViewRect {
    fn default() -> Self {
        Self {
            left: 0,
            top: 0,
            right: (WIDTH as i32) - 1,
            bottom: (HEIGHT as i32) - 1,
            screen: true,
        }
    }
}

impl ViewRect {
    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }
}

#[derive(Debug, Clone, Copy)]
pub struct WorldRect {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub screen: bool,
}

impl Graphics {
    pub fn new() -> Result<Self, String> {
        let mut window = Window::new("BASIC VM - SCREEN 7", WIDTH, HEIGHT, WindowOptions {
            scale: Scale::X2,
            resize: false,
            ..WindowOptions::default()
        }).map_err(|e| e.to_string())?;

        window.set_target_fps(0);

        Ok(Self {
            window,

            pages: vec![
                vec![0; WIDTH * HEIGHT];
                PAGE_COUNT
            ],

            framebuffer: vec![0; WIDTH * HEIGHT],

            active_page: 0,
            visible_page: 0,

            foreground: 15,
            background: 0,

            last_present: Instant::now(),
            last_point: (160, 100),

            palette: PALETTE,
            key_labels: false,
            key_events: VecDeque::new(),
            view: ViewRect::default(),
            world: None,

            mode: 7,
        })
    }

    pub fn raw_pset(&mut self, x: i32, y: i32, color: u8) {
        if x < 0 || y < 0 || x >= (WIDTH as i32) || y >= (HEIGHT as i32) {
            return;
        }

        let offset = (y as usize) * WIDTH + (x as usize);
        let mask = self.max_color() as u8;

        self.pages[self.active_page][offset] = color & mask;
    }

    pub fn pset(&mut self, x: i32, y: i32, color: u8) {
        if self.view.contains(x, y) {
            self.raw_pset(x, y, color);
        }
    }

    pub fn point(&self, x: i32, y: i32) -> i32 {
        if !self.view.contains(x, y) {
            return -1;
        }

        if x < 0 || y < 0 || x >= (WIDTH as i32) || y >= (HEIGHT as i32) {
            return -1;
        }

        let offset = (y as usize) * WIDTH + (x as usize);

        self.pages[self.active_page][offset] as i32
    }

    pub fn cls(&mut self) {
        let view = self.view;
        let page = &mut self.pages[self.active_page];

        for y in view.top..=view.bottom {
            let start = (y as usize) * WIDTH + (view.left as usize);

            let end = (y as usize) * WIDTH + (view.right as usize) + 1;

            page[start..end].fill(self.background);
        }

        self.last_point = ((view.left + view.right) / 2, (view.top + view.bottom) / 2);
    }

    pub fn present(&mut self) -> Result<(), String> {
        let page = &self.pages[self.visible_page];

        for (pixel, &color) in self.framebuffer.iter_mut().zip(page.iter()) {
            *pixel = self.palette[color as usize];
        }

        // KEY ON 상태라면 하단 기능 키 표시
        self.draw_key_labels();
        self.window
            .update_with_buffer(&self.framebuffer, WIDTH, HEIGHT)
            .map_err(|e| e.to_string())?;
        // 화면 갱신 직후 키 수집
        self.collect_keys();
        self.last_present = Instant::now();

        Ok(())
    }

    pub fn tick(&mut self) -> Result<(), String> {
        if !self.window.is_open() {
            return Err("Interrupted".into());
        }

        // 화면 갱신은 초당 약 60회
        if self.last_present.elapsed() >= Duration::from_millis(16) {
            self.present()?;
        }

        Ok(())
    }

    pub fn wait_until_closed(&mut self) -> Result<(), String> {
        while self.window.is_open() {
            self.present()?;

            std::thread::sleep(Duration::from_millis(16));
        }

        Ok(())
    }

    pub fn line(&mut self, mut x1: i32, mut y1: i32, x2: i32, y2: i32, color: u8, style: &mut u16) {
        let dx = (x2 - x1).abs();
        let dy = -(y2 - y1).abs();

        let sx = if x1 < x2 { 1 } else { -1 };
        let sy = if y1 < y2 { 1 } else { -1 };

        let mut error = dx + dy;

        loop {
            // 스타일 마스크의 최상위 비트 검사
            if (*style & 0x8000) != 0 {
                self.pset(x1, y1, color);
            }

            *style = style.rotate_left(1);

            if x1 == x2 && y1 == y2 {
                break;
            }

            let e2 = error * 2;

            if e2 >= dy {
                error += dy;
                x1 += sx;
            }

            if e2 <= dx {
                error += dx;
                y1 += sy;
            }
        }

        self.last_point = (x2, y2);
    }

    pub fn rectangle(
        &mut self,
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        color: u8,
        filled: bool,
        mut style: u16
    ) {
        let left = x1.min(x2);
        let right = x1.max(x2);

        let top = y1.min(y2);
        let bottom = y1.max(y2);

        if filled {
            // 화면 범위 안쪽으로 제한
            let left = left.max(0);
            let right = right.min((WIDTH as i32) - 1);

            let top = top.max(0);
            let bottom = bottom.min((HEIGHT as i32) - 1);

            for y in top..=bottom {
                for x in left..=right {
                    self.pset(x, y, color);
                }
            }
        } else {
            self.line(left, top, right, top, color, &mut style);

            self.line(right, top, right, bottom, color, &mut style);

            self.line(right, bottom, left, bottom, color, &mut style);

            self.line(left, bottom, left, top, color, &mut style);
        }

        self.last_point = (x2, y2);
    }

    pub fn circle(&mut self, cx: i32, cy: i32, radius: i32, color: u8) {
        let mut x = radius;
        let mut y = 0;

        let mut error = 1 - radius;

        while x >= y {
            self.pset(cx + x, cy + y, color);
            self.pset(cx + y, cy + x, color);

            self.pset(cx - y, cy + x, color);
            self.pset(cx - x, cy + y, color);

            self.pset(cx - x, cy - y, color);
            self.pset(cx - y, cy - x, color);

            self.pset(cx + y, cy - x, color);
            self.pset(cx + x, cy - y, color);

            y += 1;

            if error < 0 {
                error += 2 * y + 1;
            } else {
                x -= 1;

                error += 2 * (y - x) + 1;
            }
        }

        self.last_point = (cx, cy);
    }

    pub fn paint(&mut self, x: i32, y: i32, color: u8, border: u8) {
        self.last_point = (x, y);

        if x < 0 || y < 0 || x >= (WIDTH as i32) || y >= (HEIGHT as i32) {
            return;
        }

        let view = self.view;
        let page = &mut self.pages[self.active_page];

        let mut visited = vec![false; WIDTH * HEIGHT];
        let mut stack = vec![(x, y)];

        while let Some((x, y)) = stack.pop() {
            if !view.contains(x, y) {
                continue;
            }

            let offset = (y as usize) * WIDTH + (x as usize);

            if visited[offset] {
                continue;
            }

            visited[offset] = true;

            // 경계색을 만나면 중단
            if page[offset] == border {
                continue;
            }

            page[offset] = color;

            stack.push((x + 1, y));
            stack.push((x - 1, y));
            stack.push((x, y + 1));
            stack.push((x, y - 1));
        }
    }

    pub fn pcopy(&mut self, source: usize, destination: usize) -> Result<(), String> {
        if source >= self.pages.len() || destination >= self.pages.len() {
            return Err("illegal screen page".into());
        }

        if source != destination {
            self.pages[destination] = self.pages[source].clone();
        }

        Ok(())
    }

    pub fn get_sprite(&mut self, x1: i32, y1: i32, x2: i32, y2: i32) -> Result<Vec<i16>, String> {
        let left = x1.min(x2);
        let right = x1.max(x2);

        let top = y1.min(y2);
        let bottom = y1.max(y2);

        if !self.view.contains(left, top) || !self.view.contains(right, bottom) {
            return Err("Illegal function call: GET out of bounds".into());
        }

        let width = (right - left + 1) as usize;
        let height = (bottom - top + 1) as usize;

        // 화면 모드별 픽셀당 비트
        let bpp = sprite_bpp(self.mode as u8);
        // 한 행의 바이트 수
        let row_bytes = (width * bpp + 7) / 8;
        let data_bytes = row_bytes * height;
        let mut bytes = Vec::with_capacity(4 + data_bytes + 1);

        // 스프라이트 헤더
        bytes.extend_from_slice(&((width * bpp) as u16).to_le_bytes());
        bytes.extend_from_slice(&(height as u16).to_le_bytes());
        // 이미지 데이터 공간 확보
        bytes.resize(4 + data_bytes, 0);

        let mask = ((1u16 << bpp) - 1) as u8;

        // 화면 모드에 맞춰 픽셀 압축
        for y in 0..height {
            for x in 0..width {
                let color = self.point(left + (x as i32), top + (y as i32)) as u8;
                let bit = x * bpp;
                let index = 4 + y * row_bytes + bit / 8;
                let shift = 8 - bpp - (bit % 8);

                bytes[index] |= (color & mask) << shift;
            }
        }

        // 16bit 단위 정렬
        if bytes.len() % 2 != 0 {
            bytes.push(0);
        }

        let words = bytes
            .chunks_exact(2)
            .map(|b| { i16::from_le_bytes([b[0], b[1]]) })
            .collect();

        self.last_point = (x2, y2);

        Ok(words)
    }

    pub fn put_sprite(
        &mut self,
        x: i32,
        y: i32,
        words: &[i16],
        mode: PutMode
    ) -> Result<(), String> {
        let bpp = sprite_bpp(self.mode as u8);
        let (width, height, required) = sprite_layout(words, bpp)?;

        if words.len() < required {
            return Err("sprite array too small".into());
        }

        let row_bytes = (width * bpp + 7) / 8;
        let mask = ((1u16 << bpp) - 1) as u8;

        for sy in 0..height {
            for sx in 0..width {
                let dx = x + (sx as i32);
                let dy = y + (sy as i32);

                // 화면 밖은 클리핑
                if !self.view.contains(dx, dy) {
                    continue;
                }

                // 픽셀의 비트 위치
                let bit = sx * bpp;
                // 이미지 데이터 내의 바이트 위치
                let byte_index = sy * row_bytes + bit / 8;
                // 헤더 2워드 제외 후 데이터 읽기
                let word_index = 2 + byte_index / 2;
                let word = *words.get(word_index).ok_or("sprite array too small")?;
                let bytes = word.to_le_bytes();
                let byte = bytes[byte_index % 2];
                // 픽셀 비트 추출
                let shift = 8 - bpp - (bit % 8);
                let src = (byte >> shift) & mask;
                // 현재 화면 픽셀
                let dst = self.point(dx, dy) as u8;
                // PSET / PRESET / AND / OR / XOR
                let color = mode.apply(dst, src) & mask;

                self.pset(dx, dy, color);
            }
        }

        self.last_point = (x, y);

        Ok(())
    }

    pub fn draw_char(&mut self, col: usize, row: usize, ch: char) {
        if col >= TEXT_COLS || row >= TEXT_ROWS {
            return;
        }

        let glyph = BASIC_FONTS.get(ch)
            .or_else(|| BASIC_FONTS.get('?'))
            .unwrap_or([0; 8]);

        let px = col * 8;
        let py = row * 8;

        for (dy, bits) in glyph.iter().enumerate() {
            for dx in 0..8 {
                let color = if (bits & (1u8 << dx)) != 0 {
                    self.foreground
                } else {
                    self.background
                };

                self.raw_pset((px + dx) as i32, (py + dy) as i32, color);
            }
        }
    }

    pub fn scroll_text(&mut self) {
        let page = &mut self.pages[self.active_page];

        let line_size = WIDTH * 8;

        page.copy_within(line_size.., 0);

        let start = page.len() - line_size;

        page[start..].fill(self.background);
    }

    pub fn set_palette(&mut self, attribute: usize, color: usize) -> Result<(), String> {
        if attribute >= 16 || color >= 64 {
            return Err("Illegal function call".into());
        }

        let r = (((color & 4) != 0) as u32) * 170 + (((color & 32) != 0) as u32) * 85;

        let g = (((color & 2) != 0) as u32) * 170 + (((color & 16) != 0) as u32) * 85;

        let b = (((color & 1) != 0) as u32) * 170 + (((color & 8) != 0) as u32) * 85;

        self.palette[attribute] = (r << 16) | (g << 8) | b;

        Ok(())
    }

    pub fn reset_palette(&mut self) {
        self.palette = PALETTE;
    }

    fn convert_key(&self, key: Key) -> Option<KeyEvent> {
        let shift =
            self.window.is_key_down(Key::LeftShift) || self.window.is_key_down(Key::RightShift);

        let ctrl =
            self.window.is_key_down(Key::LeftCtrl) || self.window.is_key_down(Key::RightCtrl);

        let mut modifiers = KeyModifiers::NONE;

        if shift {
            modifiers |= KeyModifiers::SHIFT;
        }

        if ctrl {
            modifiers |= KeyModifiers::CONTROL;
        }

        let n = key as usize;

        // 영문자
        let code = if (Key::A as usize..=Key::Z as usize).contains(&n) {
            let base = if shift { b'A' } else { b'a' };

            KeyCode::Char((base + ((n - (Key::A as usize)) as u8)) as char)

            // 숫자
        } else if (Key::Key0 as usize..=Key::Key9 as usize).contains(&n) {
            let digit = n - (Key::Key0 as usize);

            let ch = if shift { b")!@#$%^&*("[digit] } else { b'0' + (digit as u8) };

            KeyCode::Char(ch as char)

            // F1~F10
        } else if (Key::F1 as usize..=Key::F10 as usize).contains(&n) {
            KeyCode::F((n - (Key::F1 as usize) + 1) as u8)
        } else {
            match key {
                Key::Up => KeyCode::Up,
                Key::Down => KeyCode::Down,
                Key::Left => KeyCode::Left,
                Key::Right => KeyCode::Right,

                Key::Enter => KeyCode::Enter,
                Key::Escape => KeyCode::Esc,
                Key::Backspace => KeyCode::Backspace,
                Key::Tab => KeyCode::Tab,

                Key::Space => KeyCode::Char(' '),

                Key::Minus => KeyCode::Char(if shift { '_' } else { '-' }),

                Key::Equal => KeyCode::Char(if shift { '+' } else { '=' }),

                Key::Comma => KeyCode::Char(if shift { '<' } else { ',' }),

                Key::Period => KeyCode::Char(if shift { '>' } else { '.' }),

                Key::Slash => KeyCode::Char(if shift { '?' } else { '/' }),

                Key::Semicolon => KeyCode::Char(if shift { ':' } else { ';' }),

                Key::Apostrophe => KeyCode::Char(if shift { '"' } else { '\'' }),

                Key::LeftBracket => KeyCode::Char(if shift { '{' } else { '[' }),

                Key::RightBracket => KeyCode::Char(if shift { '}' } else { ']' }),

                Key::Backslash => KeyCode::Char(if shift { '|' } else { '\\' }),

                Key::Backquote => KeyCode::Char(if shift { '~' } else { '`' }),

                Key::Delete => KeyCode::Delete,
                Key::Home => KeyCode::Home,
                Key::End => KeyCode::End,
                Key::PageUp => KeyCode::PageUp,
                Key::PageDown => KeyCode::PageDown,

                _ => {
                    return None;
                }
            }
        };

        Some(KeyEvent::new(code, modifiers))
    }

    fn collect_keys(&mut self) {
        let keys = self.window.get_keys_pressed(KeyRepeat::Yes);

        for key in keys {
            if let Some(event) = self.convert_key(key) {
                if self.key_events.len() >= 256 {
                    self.key_events.pop_front();
                }

                self.key_events.push_back(event);
            }
        }
    }

    pub fn pop_key(&mut self) -> Option<KeyEvent> {
        self.key_events.pop_front()
    }

    fn draw_key_labels(&mut self) {
        if !self.key_labels {
            return;
        }

        let labels = "1 F1    2 F2    3 F3    4 F4    5 F5";

        let mut chars = labels.chars();

        for col in 0..TEXT_COLS {
            let ch = chars.next().unwrap_or(' ');

            let glyph = BASIC_FONTS.get(ch).unwrap_or([0; 8]);

            for (dy, bits) in glyph.iter().enumerate() {
                for dx in 0..8 {
                    let x = col * 8 + dx;
                    let y = HEIGHT - 8 + dy;

                    let color = if (bits & (1u8 << dx)) != 0 { 0x000000 } else { 0xaaaaaa };

                    self.framebuffer[y * WIDTH + x] = color;
                }
            }
        }
    }

    pub fn set_view(
        &mut self,
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        screen: bool,
        fill: Option<u8>,
        border: Option<u8>
    ) -> Result<(), String> {
        let left = x1.min(x2);
        let right = x1.max(x2);

        let top = y1.min(y2);
        let bottom = y1.max(y2);

        if
            left < 0 ||
            top < 0 ||
            right >= (WIDTH as i32) ||
            bottom >= (HEIGHT as i32) ||
            left == right ||
            top == bottom
        {
            return Err("Illegal function call".into());
        }

        if let Some(color) = fill {
            for y in top..=bottom {
                for x in left..=right {
                    self.raw_pset(x, y, color);
                }
            }
        }

        if let Some(color) = border {
            for x in left - 1..=right + 1 {
                self.raw_pset(x, top - 1, color);
                self.raw_pset(x, bottom + 1, color);
            }

            for y in top - 1..=bottom + 1 {
                self.raw_pset(left - 1, y, color);
                self.raw_pset(right + 1, y, color);
            }
        }

        self.view = ViewRect {
            left,
            top,
            right,
            bottom,
            screen,
        };

        self.last_point = ((left + right) / 2, (top + bottom) / 2);

        Ok(())
    }

    pub fn reset_view(&mut self) {
        self.view = ViewRect::default();

        self.last_point = ((WIDTH as i32) / 2, (HEIGHT as i32) / 2);
    }

    pub fn set_window(
        &mut self,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        screen: bool
    ) -> Result<(), String> {
        if ![x1, y1, x2, y2].iter().all(|n| n.is_finite()) {
            return Err("Illegal function call".into());
        }

        let dx = x2 - x1;
        let dy = y2 - y1;

        if
            !dx.is_finite() ||
            !dy.is_finite() ||
            dx <= 0.0 ||
            dy <= 0.0 ||
            !(1.0 / dx).is_finite() ||
            !(1.0 / dy).is_finite()
        {
            return Err("invalid WINDOW coordinates".into());
        }

        self.world = Some(WorldRect {
            x1,
            y1,
            x2,
            y2,
            screen,
        });

        Ok(())
    }

    pub fn reset_window(&mut self) {
        self.world = None;
    }

    fn mapping(&self) -> (f64, f64, f64, f64) {
        if let Some(world) = self.world {
            let v = self.view;
            let sx = ((v.right - v.left) as f64) / (world.x2 - world.x1);
            let sy = ((v.bottom - v.top) as f64) / (world.y2 - world.y1);
            let ox = (v.left as f64) - world.x1 * sx;

            if world.screen {
                let oy = (v.top as f64) - world.y1 * sy;

                (sx, sy, ox, oy)
            } else {
                let oy = (v.bottom as f64) + world.y1 * sy;

                (sx, -sy, ox, oy)
            }
        } else if self.view.screen {
            (1.0, 1.0, 0.0, 0.0)
        } else {
            (1.0, 1.0, self.view.left as f64, self.view.top as f64)
        }
    }

    pub fn map_coord(
        &self,
        x: f64,
        y: f64,
        relative: bool,
        anchor: (i32, i32)
    ) -> Result<(i32, i32), String> {
        let (sx, sy, ox, oy) = self.mapping();
        let (px, py) = if relative {
            ((anchor.0 as f64) + x * sx, (anchor.1 as f64) + y * sy)
        } else {
            (x * sx + ox, y * sy + oy)
        };

        let px = px.round();
        let py = py.round();

        if
            !px.is_finite() ||
            !py.is_finite() ||
            !(-32768.0..=32767.0).contains(&px) ||
            !(-32768.0..=32767.0).contains(&py)
        {
            return Err("Overflow".into());
        }

        Ok((px as i32, py as i32))
    }

    pub fn point_position(&self, mode: i32) -> Result<f64, String> {
        let (px, py) = self.last_point;
        let (sx, sy, ox, oy) = self.mapping();
        let (lx, ly) = if self.world.is_some() {
            (((px as f64) - ox) / sx, ((py as f64) - oy) / sy)
        } else {
            (px as f64, py as f64)
        };

        match mode {
            0 => Ok(px as f64),
            1 => Ok(py as f64),
            2 => Ok(lx),
            3 => Ok(ly),

            _ => Err("Illegal function call".into()),
        }
    }

    pub fn ellipse(
        &mut self,
        cx: i32,
        cy: i32,
        radius: f64,
        color: u8,
        start: f64,
        end: f64,
        aspect: f64
    ) -> Result<(), String> {
        use std::f64::consts::TAU;

        if
            !radius.is_finite() ||
            !aspect.is_finite() ||
            !start.is_finite() ||
            !end.is_finite() ||
            radius < 0.0 ||
            aspect <= 0.0 ||
            start.abs() > TAU + 0.000001 ||
            end.abs() > TAU + 0.000001
        {
            return Err("Illegal function call".into());
        }

        let (rx, ry) = if aspect <= 1.0 {
            (radius, radius * aspect)
        } else {
            (radius / aspect, radius)
        };

        let (sx, sy, _, _) = self.mapping();

        let rx = rx * sx.abs();
        let ry = ry * sy.abs();

        if !rx.is_finite() || !ry.is_finite() || rx > 32767.0 || ry > 32767.0 {
            return Err("Overflow".into());
        }

        let start_angle = start.abs().min(TAU);
        let mut end_angle = end.abs().min(TAU);

        if end_angle < start_angle {
            end_angle += TAU;
        }

        let span = end_angle - start_angle;

        let steps = (span * rx.max(ry)).ceil().clamp(1.0, 65536.0) as usize;

        let mut previous = None;
        let mut first = (cx, cy);

        for i in 0..=steps {
            let angle = start_angle + (span * (i as f64)) / (steps as f64);

            let x = cx + ((rx * angle.cos()).round() as i32);

            let y = cy - ((ry * angle.sin()).round() as i32);

            if let Some((px, py)) = previous {
                let mut style = 0xffff;

                self.line(px, py, x, y, color, &mut style);
            } else {
                first = (x, y);

                self.pset(x, y, color);
            }

            previous = Some((x, y));
        }

        // 음수 시작 각도: 중심점과 연결
        if start < 0.0 {
            let mut style = 0xffff;

            self.line(cx, cy, first.0, first.1, color, &mut style);
        }

        // 음수 종료 각도: 중심점과 연결
        if end < 0.0 {
            if let Some((x, y)) = previous {
                let mut style = 0xffff;

                self.line(cx, cy, x, y, color, &mut style);
            }
        }

        self.last_point = (cx, cy);

        Ok(())
    }

    pub fn screen_char(&self, row: usize, col: usize) -> Result<u8, String> {
        if row == 0 || col == 0 || row > TEXT_ROWS || col > TEXT_COLS {
            return Err("Illegal function call".into());
        }

        let px = (col - 1) * 8;
        let py = (row - 1) * 8;

        let page = &self.pages[self.active_page];

        let mut pixels = [0u8; 64];

        for y in 0..8 {
            for x in 0..8 {
                pixels[y * 8 + x] = page[(py + y) * WIDTH + px + x];
            }
        }

        // 단색 영역은 공백
        if pixels.iter().all(|p| *p == pixels[0]) {
            return Ok(32);
        }

        for code in 33u8..=126 {
            let Some(glyph) = BASIC_FONTS.get(code as char) else {
                continue;
            };

            let mut fg = None;
            let mut bg = None;

            let mut valid = true;

            for y in 0..8 {
                for x in 0..8 {
                    let pixel = pixels[y * 8 + x];

                    let target = if (glyph[y] & (1u8 << x)) != 0 { &mut fg } else { &mut bg };

                    if let Some(color) = *target {
                        if color != pixel {
                            valid = false;
                            break;
                        }
                    } else {
                        *target = Some(pixel);
                    }
                }

                if !valid {
                    break;
                }
            }

            if valid && fg.is_some() && bg.is_some() && fg != bg {
                return Ok(code);
            }
        }

        // 문자로 인식할 수 없는 그래픽
        Ok(0)
    }

    pub fn draw_macro(&mut self, source: &str) -> Result<(), String> {
        let source = source.to_ascii_uppercase();

        let mut chars = source.chars().peekable();

        let mut blank = false;
        let mut no_update = false;

        while let Some(command) = chars.next() {
            if command.is_whitespace() || command == ';' {
                continue;
            }
            match command {
                'B' => {
                    blank = true;
                    continue;
                }
                'N' => {
                    no_update = true;
                    continue;
                }
                _ => {}
            }

            let mut number = String::new();

            while chars.peek().is_some_and(|ch| ch.is_ascii_digit()) {
                number.push(chars.next().unwrap());
            }

            let n = if number.is_empty() {
                1
            } else {
                number.parse::<i32>().map_err(|_| "invalid DRAW argument")?
            };

            if !(0..=32767).contains(&n) {
                return Err("Overflow".into());
            }

            if command == 'C' {
                if n > 15 {
                    return Err("Illegal function call".into());
                }

                self.foreground = n as u8;

                continue;
            }

            let (dx, dy) = match command {
                'U' => (0, -n),
                'D' => (0, n),
                'L' => (-n, 0),
                'R' => (n, 0),

                'E' => (n, -n),
                'F' => (n, n),
                'G' => (-n, n),
                'H' => (-n, -n),

                _ => {
                    return Err(format!("unsupported DRAW command {command}"));
                }
            };

            let from = self.last_point;

            let to = (from.0 + dx, from.1 + dy);

            if !(-32768..=32767).contains(&to.0) || !(-32768..=32767).contains(&to.1) {
                return Err("Overflow".into());
            }

            if !blank {
                let mut style = 0xffff;

                self.line(from.0, from.1, to.0, to.1, self.foreground, &mut style);
            }

            self.last_point = if no_update { from } else { to };

            blank = false;
            no_update = false;
        }

        Ok(())
    }

    pub fn max_color(&self) -> usize {
        if self.mode == 1 { 3 } else { 15 }
    }

    pub fn set_cga_color(&mut self, background: Option<u8>, palette: Option<u8>) {
        if let Some(bg) = background {
            self.palette[0] = PALETTE[(bg & 15) as usize];
        }

        if let Some(palette) = palette {
            if (palette & 1) == 0 {
                self.palette[1] = PALETTE[2];
                self.palette[2] = PALETTE[4];
                self.palette[3] = PALETTE[6];
            } else {
                self.palette[1] = PALETTE[3];
                self.palette[2] = PALETTE[5];
                self.palette[3] = PALETTE[15];
            }
        }

        self.foreground = 3;
        self.background = 0;
    }

    pub fn set_mode(&mut self, mode: i32) {
        if self.mode == mode {
            return;
        }

        self.mode = mode;

        self.active_page = 0;
        self.visible_page = 0;

        self.view = ViewRect::default();
        self.world = None;
        self.last_point = (160, 100);
        self.palette = PALETTE;

        for page in &mut self.pages {
            page.fill(0);
        }

        self.background = 0;

        match mode {
            1 => {
                self.foreground = 3;
                self.set_cga_color(Some(0), Some(1));
            }

            _ => {
                self.foreground = 15;
            }
        }
    }

    pub fn sprite_bits_per_pixel(&self) -> usize {
        sprite_bpp(self.mode as u8)
    }

    // fn read_sprite_pixel(
    //     words: &[i16],
    //     row_bytes: usize,
    //     bpp: usize,
    //     x: usize,
    //     y: usize
    // ) -> Result<u8, String> {
    //     let bit = x * bpp;
    //     // 헤더 4바이트 포함
    //     let byte_offset = 4 + y * row_bytes + bit / 8;
    //     let word_index = byte_offset / 2;
    //     let word = words.get(word_index).ok_or("sprite array too small")?;
    //     let bytes = word.to_le_bytes();
    //     let byte = bytes[byte_offset % 2];
    //     let shift = 8 - bpp - (bit % 8);
    //     let mask = ((1u16 << bpp) - 1) as u8;

    //     Ok((byte >> shift) & mask)
    // }
}
