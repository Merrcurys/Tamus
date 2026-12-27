//! Smoke test for the installed Windows editor on the disposable CI runner.
//! Compile with rustc. Interact only with the test project window, never
//! with the global cursor, foreground window or system input queue.
use std::{
    env, io,
    thread::sleep,
    time::{Duration, Instant},
};

#[repr(C)]
#[derive(Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
#[derive(Default)]
struct GuiThreadInfo {
    size: u32,
    flags: u32,
    active: isize,
    focus: isize,
    capture: isize,
    menu_owner: isize,
    move_size: isize,
    caret: isize,
    caret_rect: Rect,
}
#[link(name = "user32")]
unsafe extern "system" {
    fn SetProcessDpiAwarenessContext(context: isize) -> i32;
    fn SetWindowPos(
        hwnd: isize,
        after: isize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> i32;
    fn GetWindowThreadProcessId(window: isize, pid: *mut u32) -> u32;
    fn GetGUIThreadInfo(thread_id: u32, info: *mut GuiThreadInfo) -> i32;
    fn GetWindowTextW(window: isize, text: *mut u16, count: i32) -> i32;
    fn GetWindowRect(window: isize, rect: *mut Rect) -> i32;
    fn GetClientRect(window: isize, rect: *mut Rect) -> i32;
    fn IsIconic(window: isize) -> i32;
    fn IsZoomed(window: isize) -> i32;
    fn GetDpiForWindow(window: isize) -> u32;
    fn ShowWindowAsync(window: isize, cmd: i32) -> i32;
    fn PostMessageW(window: isize, msg: u32, flags: usize, pos: isize) -> i32;
}

struct Frame {
    handle: isize,
    pid: u32,
}
impl Frame {
    fn verify(&self) {
        let mut owner = 0;
        let mut text = [0_u16; 256];
        // SAFETY: Both output buffers are local, correctly sized and live through these calls.
        let len = unsafe {
            GetWindowThreadProcessId(self.handle, &mut owner);
            GetWindowTextW(self.handle, text.as_mut_ptr(), text.len() as i32)
        };
        assert_eq!(owner, self.pid, "Test window changed owner");
        assert!(
            String::from_utf16_lossy(&text[..len as usize]).starts_with("Проверка проекта.rsf"),
            "Test project is no longer active"
        );
    }
    fn wait(&self, maximized: bool, minimized: bool) {
        let start = Instant::now();
        loop {
            self.verify();
            let state = unsafe { (IsZoomed(self.handle) != 0, IsIconic(self.handle) != 0) };
            if state == (maximized, minimized) {
                // Wait for the restored client geometry to reach the next UI frame.
                sleep(Duration::from_millis(700));
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "Expected maximized={maximized}, minimized={minimized}. Actual state {state:?}"
            );
            sleep(Duration::from_millis(50));
        }
    }
    fn sizes(&self) -> (i32, i32) {
        self.verify();
        let mut outer = Rect::default();
        let mut inner = Rect::default();
        // SAFETY: The Win32 calls write only to these stack-allocated RECTs.
        unsafe {
            assert_ne!(GetWindowRect(self.handle, &mut outer), 0);
            assert_ne!(GetClientRect(self.handle, &mut inner), 0);
        }
        let border = (
            outer.right - outer.left - inner.right,
            outer.bottom - outer.top - inner.bottom,
        );
        if unsafe { IsZoomed(self.handle) } == 0 {
            assert!(
                border.0.abs() <= 3 && border.1.abs() <= 3,
                "Unexpected native window frame {border:?}"
            );
        }
        assert!(inner.right > 0 && inner.bottom > 0);
        (inner.right, inner.bottom)
    }
    fn prepare(&self) {
        self.verify();
        // Keep the normal window smaller than a maximized one, even if the
        // desktop is smaller than the editor's preferred startup rectangle.
        let dpi = unsafe { GetDpiForWindow(self.handle) } as i32;
        assert!(dpi > 0);
        const SW_RESTORE: i32 = 9;
        if unsafe { IsZoomed(self.handle) != 0 || IsIconic(self.handle) != 0 } {
            assert_ne!(unsafe { ShowWindowAsync(self.handle, SW_RESTORE) }, 0);
            sleep(Duration::from_millis(450));
        }
        let (w, h) = (938 * dpi / 96, 612 * dpi / 96);
        const NO_MOVE_Z_ORDER_OR_ACTIVATION: u32 = 0x2 | 0x4 | 0x10;
        self.verify();
        assert_ne!(
            unsafe { SetWindowPos(self.handle, 0, 0, 0, w, h, NO_MOVE_Z_ORDER_OR_ACTIVATION) },
            0
        );
        self.wait(false, false);
    }
    fn wait_for_capture(&self) {
        let start = Instant::now();
        self.verify();
        // SAFETY: A null process ID pointer is explicitly allowed.
        let id = unsafe { GetWindowThreadProcessId(self.handle, std::ptr::null_mut()) };
        assert_ne!(id, 0);
        loop {
            let mut info = GuiThreadInfo {
                size: std::mem::size_of::<GuiThreadInfo>() as u32,
                ..GuiThreadInfo::default()
            };
            // SAFETY: The structure has Win32 layout. Its size matches the
            // calling architecture. The OS does not retain the pointer.
            let ok = unsafe { GetGUIThreadInfo(id, &mut info) };
            if ok != 0 && info.capture == self.handle {
                // winit has processed the button press in this window.
                sleep(Duration::from_millis(145));
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "Window did not capture the caption press (GUI status {ok}, capture {})",
                info.capture
            );
            sleep(Duration::from_millis(20));
        }
    }

    fn click(&self, from_right: i32) {
        const WM_MOUSEMOVE: u32 = 0x200;
        const WM_LBUTTONDOWN: u32 = 0x201;
        const WM_LBUTTONUP: u32 = 0x202;
        let (w, h) = self.sizes();
        let dpi = unsafe { GetDpiForWindow(self.handle) } as i32;
        // Centre of one of the three 46 x 44 point buttons in window.rs.
        let x = w - (23 + from_right * 46) * dpi / 96;
        let y = 22 * dpi / 96;
        assert!(dpi > 0 && x > 0 && x < w && y > 0 && y < h);
        let point = isize::try_from((y << 16) | x).unwrap();
        println!("Caption {from_right} in {w}x{h} at {dpi} DPI");
        // winit discards successive moves to identical coordinates. If
        // TrackMouseEvent posts WM_MOUSELEAVE while the real cursor is
        // outside, egui clears its pointer but winit retains last_position.
        // Use three distinct points inside the SAME button, one pixel
        // apart (well below a drag). Never touch the global cursor.
        let post = |msg: u32, flags: usize, delta: isize| {
            assert_ne!(
                unsafe { PostMessageW(self.handle, msg, flags, point + delta) },
                0,
                "{}",
                io::Error::last_os_error()
            );
        };
        self.verify();
        post(WM_MOUSEMOVE, 0, -1);
        sleep(Duration::from_millis(160));
        self.verify();
        post(WM_MOUSEMOVE, 0, 0);
        post(WM_LBUTTONDOWN, 1, 0);
        self.wait_for_capture();
        self.verify();
        post(WM_MOUSEMOVE, 1, 1);
        post(WM_LBUTTONUP, 0, 1);
    }
}
fn main() {
    let mut args = env::args().skip(1);
    let frame = Frame {
        handle: args.next().unwrap().parse().unwrap(),
        pid: args.next().unwrap().parse().unwrap(),
    };
    assert!(frame.handle != 0 && frame.pid != 0);
    // WM_MOUSEMOVE uses physical pixels, so do not virtualize rectangles.
    const PER_MONITOR_AWARE_V2: isize = -4;
    unsafe {
        SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2);
    }
    frame.prepare();
    let before = frame.sizes();
    frame.click(1);
    frame.wait(true, false);
    frame.click(1);
    frame.wait(false, false);
    assert_eq!(frame.sizes(), before, "Restore changed the window size");
    frame.click(2);
    frame.wait(false, true);
    frame.verify();
    const SW_RESTORE: i32 = 9;
    assert_ne!(unsafe { ShowWindowAsync(frame.handle, SW_RESTORE) }, 0);
    frame.wait(false, false);
    assert_eq!(frame.sizes(), before, "Minimize changed the window size");
    println!("Passed custom caption maximize, restore, minimize and size checks");
    frame.click(0);
}
