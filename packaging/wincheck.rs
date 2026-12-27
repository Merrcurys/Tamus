//! Outside the installed program. Only targets the disposable test window.
#[cfg(windows)]
#[path = "test-frame.rs"]
mod frame;

#[cfg(windows)]
mod automation {
    use std::{
        thread::sleep,
        time::{Duration, Instant},
    };
    use windows::Win32::{
        Foundation::HWND,
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            Variant::VARIANT,
        },
        UI::Accessibility::{
            CUIAutomation, IUIAutomation, IUIAutomationInvokePattern, TreeScope_Descendants,
            UIA_ButtonControlTypeId, UIA_InvokePatternId, UIA_NamePropertyId,
        },
    };

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: this guard is created on this thread only on success.
            unsafe { CoUninitialize() };
        }
    }

    fn caption(
        client: &IUIAutomation,
        handle: isize,
        pid: u32,
        label: &str,
        x: i32,
        y: i32,
    ) -> windows::core::Result<Option<IUIAutomationInvokePattern>> {
        // SAFETY: all interfaces and values are owned by this COM apartment.
        // Query only descendants of the installed editor's HWND. The first
        // request can race the initial accessibility tree activation.
        unsafe {
            let root = client.ElementFromHandle(HWND(handle as *mut _))?;
            let filter =
                client.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(label))?;
            let matches = root.FindAll(TreeScope_Descendants, &filter)?;
            let mut found = None;
            for i in 0..matches.Length()? {
                let b = matches.GetElement(i)?;
                if b.CurrentProcessId()? != pid as i32
                    || b.CurrentControlType()? != UIA_ButtonControlTypeId
                {
                    continue;
                }
                let rect = b.CurrentBoundingRectangle()?;
                if x < rect.left || x >= rect.right || y < rect.top || y >= rect.bottom {
                    continue;
                }
                assert!(found.is_none(), "Ambiguous caption button {label}");
                found =
                    Some(b.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?);
            }
            Ok(found)
        }
    }

    pub(super) fn check(handle: isize, pid: u32, label: &str, x: i32, y: i32, invoke: bool) {
        // SAFETY: this single-purpose probe runs on its own main thread.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        }
        let _apartment = Apartment;
        let client: IUIAutomation =
            unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap() };
        let start = Instant::now();
        loop {
            let result = caption(&client, handle, pid, label, x, y);
            if let Ok(Some(pattern)) = result {
                println!("UI Automation found caption {label} at ({x},{y}) in PID {pid}");
                if invoke {
                    // SAFETY: invoke just once, after matching window, process,
                    // control type, accessible label and physical bounds.
                    println!("Activating {label} via UI Automation");
                    unsafe { pattern.Invoke().expect("Invoke caption button") };
                }
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(12),
                "Caption {label} not found at ({x},{y}), UI Automation status {:?}",
                result.err()
            );
            sleep(Duration::from_millis(150));
        }
    }
}

#[cfg(windows)]
fn main() {
    frame::run();
}
#[cfg(not(windows))]
fn main() {}
