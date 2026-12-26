use crate::bitmap;
use std::io::{self, Error};
use windows_sys::Win32::{
    Foundation::GlobalFree,
    Graphics::Gdi::*,
    Storage::Xps::{AbortDoc, DOCINFOW, EndDoc, EndPage, StartDocW, StartPage},
    UI::Controls::Dialogs::*,
};

pub struct Job {
    dialog: PRINTDLGW,
    started: bool,
}
impl Job {
    /// Returns None when the user cancels the system dialog. The driver
    /// handles copy count, collation, paper tray, duplex and device settings.
    pub fn choose(title: &str) -> io::Result<Option<Self>> {
        let mut job = Self {
            dialog: PRINTDLGW {
                lStructSize: size_of::<PRINTDLGW>() as u32,
                Flags: PD_RETURNDC
                    | PD_NOSELECTION
                    | PD_NOPAGENUMS
                    | PD_HIDEPRINTTOFILE
                    | PD_USEDEVMODECOPIESANDCOLLATE,
                nCopies: 1,
                nMinPage: 1,
                nMaxPage: u16::MAX,
                ..Default::default()
            },
            started: false,
        };
        // SAFETY: the initialized structure is exclusively borrowed for the
        // duration of the synchronous call. The API owns no pointers after it.
        if unsafe { PrintDlgW(&mut job.dialog) } == 0 {
            // SAFETY: called immediately after the common dialog returned.
            let error = unsafe { CommDlgExtendedError() };
            return if error == 0 {
                Ok(None)
            } else {
                Err(Error::other(format!(
                    "Диалог печати Windows · 0x{error:04X}"
                )))
            };
        }
        if job.dialog.hDC.is_null() {
            return Err(Error::other("Нет подключения к принтеру"));
        }
        let name = title
            .chars()
            .filter(|ch| !ch.is_control())
            .take(160)
            .collect::<String>()
            .encode_utf16()
            .chain([0])
            .collect::<Vec<_>>();
        let info = DOCINFOW {
            cbSize: size_of::<DOCINFOW>() as i32,
            lpszDocName: name.as_ptr(),
            ..Default::default()
        };
        // SAFETY: valid printer DC; the DOCINFO and terminated UTF-16 name
        // remain alive while StartDocW copies the job settings.
        if unsafe { StartDocW(job.dialog.hDC, &info) } <= 0 {
            return Err(Error::other("Windows не удалось начать задание печати"));
        }
        job.started = true;
        Ok(Some(job))
    }
    pub fn page(&mut self, width: u32, height: u32, rgba: Vec<u8>) -> io::Result<()> {
        let dc = self.dialog.hDC;
        // SAFETY: this job has exclusive use of the printer DC returned by
        // PrintDlgW, and the handle is held until the job is dropped.
        let caps = |index: u32| unsafe { GetDeviceCaps(dc, index as i32) };
        let (dw, dh, dx, dy) = (
            caps(HORZRES),
            caps(VERTRES),
            caps(LOGPIXELSX),
            caps(LOGPIXELSY),
        );
        let landscape = i64::from(dw) * i64::from(dy) > i64::from(dh) * i64::from(dx);
        let (bits, w, h) = bitmap::prepare(rgba, width, height, landscape)?;
        let (x, y, w_out, h_out) = bitmap::fit(dw, dh, dx, dy, w, h)?;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: bits.len() as u32,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: prepare verified the exact byte count for w*h 32-bit
        // pixels, with DWORD-aligned scanline lengths. The negative height
        // selects top-down order. All inputs remain alive during the calls.
        unsafe {
            if StartPage(dc) <= 0 {
                return Err(Error::other("Не удалось начать страницу"));
            }
            SetStretchBltMode(dc, HALFTONE);
            SetBrushOrgEx(dc, 0, 0, std::ptr::null_mut());
            let lines = StretchDIBits(
                dc,
                x,
                y,
                w_out,
                h_out,
                0,
                0,
                w,
                h,
                bits.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            if lines == 0 || lines == GDI_ERROR || EndPage(dc) <= 0 {
                return Err(Error::other("Ошибка вывода страницы на принтер"));
            }
        }
        Ok(())
    }
    pub fn finish(mut self) -> io::Result<()> {
        // SAFETY: active document and unique DC. Consuming self prevents a
        // second finish and Drop frees the DC even on failure.
        if unsafe { EndDoc(self.dialog.hDC) } <= 0 {
            return Err(Error::other("Не удалось завершить задание печати"));
        }
        self.started = false;
        Ok(())
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: the initial handles are null. Non-null handles were
        // returned to this instance by PrintDlgW and are released once.
        unsafe {
            if !self.dialog.hDC.is_null() {
                if self.started {
                    AbortDoc(self.dialog.hDC);
                }
                DeleteDC(self.dialog.hDC);
            }
            if !self.dialog.hDevMode.is_null() {
                GlobalFree(self.dialog.hDevMode);
            }
            if !self.dialog.hDevNames.is_null() {
                GlobalFree(self.dialog.hDevNames);
            }
        }
    }
}
