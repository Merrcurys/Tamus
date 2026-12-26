//! Windows' common print dialog and GDI. A job owns its DC and always
//! aborts on early return, including a failure to prepare the next sheet.
//! All native calls are confined here. No raw handles cross the API.
#![deny(unsafe_op_in_unsafe_fn)]
#[cfg(windows)]
mod native;
#[cfg(windows)]
pub use native::Job;

#[cfg(any(windows, test))]
mod bitmap {
    use std::io::{self, ErrorKind};
    /// GDI accepts top-down BGRA rows. The caller renders on white paper.
    /// Rotate the whole sheet when device and paper orientation differ.
    pub fn prepare(
        mut rgba: Vec<u8>,
        width: u32,
        height: u32,
        landscape: bool,
    ) -> io::Result<(Vec<u8>, i32, i32)> {
        if width == 0
            || height == 0
            || width > 16_384
            || height > 16_384
            || u64::from(width) * u64::from(height) * 4 != rgba.len() as u64
        {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Неверный размер растровой страницы",
            ));
        }
        let (w, h) = (width as usize, height as usize);
        if w == h || (w > h) == landscape {
            for p in rgba.as_chunks_mut::<4>().0 {
                p.swap(0, 2);
            }
            Ok((rgba, w as i32, h as i32))
        } else {
            let mut out = vec![0; rgba.len()];
            for y in 0..h {
                for x in 0..w {
                    let i = 4 * (y * w + x);
                    let j = 4 * (x * h + h - 1 - y);
                    out[j..j + 4].copy_from_slice(&[
                        rgba[i + 2],
                        rgba[i + 1],
                        rgba[i],
                        rgba[i + 3],
                    ]);
                }
            }
            Ok((out, h as i32, w as i32))
        }
    }

    /// The two printer axes may have different resolution. Preserve aspect
    /// ratio in physical units, then centre within the device's printable area.
    pub fn fit(
        width: i32,
        height: i32,
        dpi_x: i32,
        dpi_y: i32,
        w: i32,
        h: i32,
    ) -> io::Result<(i32, i32, i32, i32)> {
        if [width, height, dpi_x, dpi_y, w, h].iter().any(|v| *v <= 0) {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Принтер вернул неверный размер страницы",
            ));
        }
        let x = f64::from(w) * f64::from(dpi_x);
        let y = f64::from(h) * f64::from(dpi_y);
        let scale = (f64::from(width) / x).min(f64::from(height) / y);
        let w = ((x * scale).round() as i32).clamp(1, width);
        let h = ((y * scale).round() as i32).clamp(1, height);
        Ok(((width - w) / 2, (height - h) / 2, w, h))
    }
}
#[cfg(test)]
mod tests {
    use super::bitmap::*;
    #[test]
    fn raster_conversion_preserves_pixel_order_inside_rotated_pages() {
        let input = vec![
            1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255, 13, 14, 15, 255, 16, 17, 18,
            255,
        ];
        let (same, w, h) = prepare(input.clone(), 3, 2, true).unwrap();
        assert_eq!((w, h), (3, 2));
        assert_eq!(&same[..4], [3, 2, 1, 255]);
        let (turned, w, h) = prepare(input, 3, 2, false).unwrap();
        assert_eq!((w, h), (2, 3));
        assert_eq!(&turned[..8], [12, 11, 10, 255, 3, 2, 1, 255]);
        assert_eq!(&turned[16..], [18, 17, 16, 255, 9, 8, 7, 255]);
        assert!(prepare(vec![0; 4], 2, 1, false).is_err());
        assert!(prepare(vec![], u32::MAX, 0, true).is_err());
    }
    #[test]
    fn non_square_device_pixels_preserve_paper_shape() {
        assert_eq!(
            fit(1800, 1200, 600, 300, 800, 400).unwrap(),
            (0, 375, 1800, 450)
        );
        assert_eq!(
            fit(900, 600, 300, 300, 400, 400).unwrap(),
            (150, 0, 600, 600)
        );
        assert!(fit(0, 1, 1, 1, 1, 1).is_err());
    }
}
