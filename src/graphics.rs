use minifb::{ Scale, Window, WindowOptions };
use std::time::{ Duration, Instant };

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
        })
    }

    pub fn pset(&mut self, x: i32, y: i32, color: u8) {
        if x < 0 || y < 0 || x >= (WIDTH as i32) || y >= (HEIGHT as i32) {
            return;
        }

        let offset = (y as usize) * WIDTH + (x as usize);

        self.pages[self.active_page][offset] = color & 15;
    }

    pub fn point(&self, x: i32, y: i32) -> i32 {
        if x < 0 || y < 0 || x >= (WIDTH as i32) || y >= (HEIGHT as i32) {
            return -1;
        }

        let offset = (y as usize) * WIDTH + (x as usize);

        self.pages[self.active_page][offset] as i32
    }

    pub fn cls(&mut self) {
        self.pages[self.active_page].fill(self.background);
    }

    pub fn present(&mut self) -> Result<(), String> {
        let page = &self.pages[self.visible_page];

        for (pixel, &color) in self.framebuffer.iter_mut().zip(page.iter()) {
            *pixel = PALETTE[color as usize];
        }

        self.window
            .update_with_buffer(&self.framebuffer, WIDTH, HEIGHT)
            .map_err(|e| e.to_string())?;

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
}
