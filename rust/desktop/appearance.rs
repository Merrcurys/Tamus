//! Desktop appearance for X11 and Wayland. The portal runs off the UI
//! thread. If the desktop does not have one, the manual preference wins.
use ashpd::desktop::settings::{ColorScheme, Settings};
use eframe::egui;
use futures_lite::{StreamExt, future};
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};
use tokio::sync::oneshot;

#[derive(Default)]
pub(super) struct Monitor {
    mode: Arc<AtomicU8>,
    stop: Option<oneshot::Sender<()>>,
}

impl Monitor {
    pub(super) fn listen(&mut self, ctx: &egui::Context) {
        let (stop, closed) = oneshot::channel();
        let mode = self.mode.clone();
        let ctx = ctx.clone();
        let started = std::thread::Builder::new()
            .name("xdg-appearance".into())
            .spawn(move || {
                future::block_on(future::or(
                    async {
                        let _ = track(&ctx, &mode).await;
                    },
                    async {
                        // Dropping the window also cancels a pending portal call.
                        let _ = closed.await;
                    },
                ));
            });
        if started.is_ok() {
            self.stop = Some(stop);
        }
    }

    pub(super) fn theme(&self) -> Option<egui::Theme> {
        match self.mode.load(Ordering::Relaxed) {
            1 => Some(egui::Theme::Dark),
            2 => Some(egui::Theme::Light),
            _ => None,
        }
    }
}

async fn track(ctx: &egui::Context, mode: &AtomicU8) -> Result<(), ashpd::Error> {
    let settings = Settings::new().await?;
    let update = |scheme: ColorScheme| {
        let next = match scheme {
            ColorScheme::PreferDark => 1,
            ColorScheme::PreferLight => 2,
            ColorScheme::NoPreference => 0,
        };
        if mode.swap(next, Ordering::Relaxed) != next {
            ctx.request_repaint();
        }
    };
    // Subscribe before reading the initial value to avoid missing a change
    // while the window opens. A read-only portal is useful as well.
    let stream = settings.receive_color_scheme_changed().await;
    if let Ok(initial) = settings.color_scheme().await {
        update(initial);
    }
    let stream = stream?;
    futures_lite::pin!(stream);
    while let Some(scheme) = stream.next().await {
        update(scheme);
    }
    Ok(())
}
