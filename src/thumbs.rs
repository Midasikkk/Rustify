//! The three buttons below the small picture of the window that Windows shows over the taskbar.
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result, w};

pub const PREVIOUS: u32 = 1;
pub const PLAY: u32 = 2;
pub const NEXT: u32 = 3;
pub const CLICKED: u32 = 0x1800; // THBN_CLICKED

pub struct Thumbs { list: ITaskbarList3, icons: [HICON; 4], playing: bool }

impl Thumbs {
    /// Windows has made the button of the window on the taskbar.
    pub fn new(window: HWND, playing: bool) -> Result<Thumbs> {
        unsafe {
            let list: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
            list.HrInit()?;
            let size = GetSystemMetrics(SM_CXSMICON).max(16) as usize;
            let mut light = 0u32;
            let _ = RegGetValueW(HKEY_CURRENT_USER, w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("SystemUsesLightTheme"), RRF_RT_REG_DWORD, None, Some((&raw mut light).cast()), Some(&mut 4));
            let mut icons = [HICON::default(); 4];
            for (icon, shape) in icons.iter_mut().zip([Shape::Back, Shape::Play, Shape::Pause, Shape::On]) { *icon = make(shape, size, light == 1)?; }
            let thumbs = Thumbs { list, icons, playing };
            thumbs.list.ThumbBarAddButtons(window, &thumbs.buttons())?;
            Ok(thumbs)
        }
    }
    fn buttons(&self) -> [THUMBBUTTON; 3] {
        let button = |id, icon: HICON, words: &str| {
            let mut tip = [0; 260];
            for (to, unit) in tip.iter_mut().take(259).zip(HSTRING::from(words).iter()) { *to = *unit; }
            THUMBBUTTON { dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS, iId: id, hIcon: icon, szTip: tip, dwFlags: THBF_ENABLED, ..Default::default() }
        };
        [button(PREVIOUS, self.icons[0], tr!("Предыдущий трек", "Previous track")), button(PLAY, self.icons[1 + self.playing as usize], if self.playing { tr!("Пауза", "Pause") } else { tr!("Играть", "Play") }), button(NEXT, self.icons[3], tr!("Следующий трек", "Next track"))]
    }
    pub fn show(&mut self, window: HWND, playing: bool) {
        if self.playing == playing { return; }
        self.playing = playing;
        unsafe { let _ = self.list.ThumbBarUpdateButtons(window, &self.buttons()); }
    }
}
impl Drop for Thumbs { fn drop(&mut self) { for icon in self.icons { unsafe { let _ = DestroyIcon(icon); } } } }

#[derive(Clone, Copy)]
enum Shape { Back, Play, Pause, On }

/// Whether a point of the unit square belongs to the shape.
fn inside(shape: Shape, x: f32, y: f32) -> bool {
    let triangle = |left: f32, right: f32| x >= left && x <= right && (y - 0.5).abs() <= 0.36 * (right - x) / (right - left);
    match shape {
        Shape::Play => triangle(0.24, 0.86),
        Shape::Pause => (0.14..=0.86).contains(&y) && ((0.22..=0.42).contains(&x) || (0.58..=0.78).contains(&x)),
        Shape::On => triangle(0.16, 0.72) || (0.14..=0.86).contains(&y) && (0.74..=0.86).contains(&x),
        Shape::Back => inside(Shape::On, 1.0 - x, y),
    }
}
/// How much of every pixel it covers, 0 to 255.
fn draw(shape: Shape, size: usize) -> Vec<u8> {
    const FINE: usize = 4;
    (0..size * size).map(|n| {
        let at = |i: usize, k: usize| (i as f32 + (k as f32 + 0.5) / FINE as f32) / size as f32;
        let hits = (0..FINE * FINE).filter(|k| inside(shape, at(n % size, k % FINE), at(n / size, k / FINE))).count();
        (hits * 255 / (FINE * FINE)) as u8
    }).collect()
}
fn make(shape: Shape, size: usize, dark: bool) -> Result<HICON> {
    let pixels: Vec<u32> = draw(shape, size).into_iter().map(|a| (a as u32) << 24 | if dark { 0x1a1a1a } else { 0xffffff }).collect();
    let mask = vec![0u8; size.div_ceil(16) * 2 * size];
    unsafe {
        let color = CreateBitmap(size as i32, size as i32, 1, 32, Some(pixels.as_ptr().cast()));
        let mask = CreateBitmap(size as i32, size as i32, 1, 1, Some(mask.as_ptr().cast()));
        let icon = CreateIconIndirect(&ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: color, ..Default::default() });
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_are_drawn() {
        let at = |shape, x: usize, y: usize| draw(shape, 16)[y * 16 + x];
        assert_eq!([at(Shape::Play, 5, 8), at(Shape::Play, 0, 0), at(Shape::Pause, 5, 8), at(Shape::Pause, 8, 8), at(Shape::Pause, 11, 8)], [255, 0, 255, 0, 255]);
        assert_eq!((at(Shape::On, 12, 4), at(Shape::Back, 3, 4), at(Shape::Back, 12, 0)), (255, 255, 0), "one is the mirror of the other");
        for shape in [Shape::Back, Shape::Play, Shape::Pause, Shape::On] { let icon = make(shape, 16, false).unwrap(); unsafe { DestroyIcon(icon).unwrap(); } }
    }
}
