//! Captura da janela em primeiro plano. Só em memória e só quando a pessoa pede.

use crate::error::AssistantError;

/// Maior lado da imagem enviada ao modelo.
#[cfg(windows)]
const MAX_SIDE: u32 = 1568;

#[cfg(not(windows))]
pub fn capture_foreground() -> Result<Vec<u8>, AssistantError> {
    Err(AssistantError::Unsupported)
}

/// PNG da janela em primeiro plano.
#[cfg(windows)]
pub fn capture_foreground() -> Result<Vec<u8>, AssistantError> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
        GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, SRCCOPY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect};

    let fail = |what: &str| AssistantError::Screen(what.to_owned());
    let mut rect = RECT::default();
    // SAFETY: a janela pode sumir a qualquer momento; GetWindowRect devolve erro nesse caso.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() {
            return Err(fail("no foreground window"));
        }
        GetWindowRect(window, &mut rect).map_err(|error| fail(&error.message()))?;
    }
    let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
    if width <= 0 || height <= 0 || width > 16_384 || height > 16_384 {
        return Err(fail("invalid window size"));
    }
    let (w, h) = (width.unsigned_abs(), height.unsigned_abs());
    let mut pixels = vec![0_u8; w as usize * h as usize * 4];
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: cada recurso GDI criado aqui é liberado aqui, e `pixels` tem exatamente
    // largura x altura x 4 bytes, o que o cabeçalho pede (32 bits, sem compressão).
    let copied = unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        let previous = SelectObject(memory, bitmap.into());
        let blit = BitBlt(
            memory,
            0,
            0,
            width,
            height,
            Some(screen),
            rect.left,
            rect.top,
            SRCCOPY,
        );
        SelectObject(memory, previous);
        let lines = GetDIBits(
            memory,
            bitmap,
            0,
            h,
            Some(pixels.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        blit.is_ok() && lines == height
    };
    if !copied {
        return Err(fail("copy failed"));
    }
    // BGRX -> RGB
    let rgb: Vec<u8> = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[blue, green, red, _]| [red, green, blue])
        .collect();
    let image = image::RgbImage::from_raw(w, h, rgb).ok_or_else(|| fail("invalid image"))?;
    let image = image::DynamicImage::ImageRgb8(image);
    let image = if w.max(h) > MAX_SIDE {
        image.thumbnail(MAX_SIDE, MAX_SIDE)
    } else {
        image
    };
    let mut png = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|error| fail(&error.to_string()))?;
    Ok(png.into_inner())
}
