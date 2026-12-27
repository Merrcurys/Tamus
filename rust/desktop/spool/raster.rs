//! Windows queues receive top-down RGBA bitmaps. Keep the dialog and the raw
//! device handle in winprint. A failed page must drop the job without EndDoc.
use anyhow::{Context, Result};
use std::io;
use tamus::{Model, printing::PrintedPage, render};

pub(super) fn submit<J>(
    model: &Model,
    output: &[PrintedPage],
    selected_job: Option<J>,
    mut page: impl FnMut(&mut J, u32, u32, Vec<u8>) -> io::Result<()>,
    finish: impl FnOnce(J) -> io::Result<()>,
) -> Result<Option<String>> {
    let Some(mut job) = selected_job else {
        return Ok(None);
    };
    for (index, sheet) in output.iter().enumerate() {
        let context = || format!("Страница {} из {}", index + 1, output.len());
        let svg = sheet.preview(model).with_context(context)?;
        let map = render::pixmap_bounded(&svg, 300. / 72., 4960).with_context(context)?;
        page(&mut job, map.width(), map.height(), map.take()).with_context(context)?;
    }
    finish(job)?;
    Ok(Some(format!(
        "В очередь печати передано листов · {}",
        output.len()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tamus::printing::{Options, Pagination, Paper};

    #[derive(Default)]
    struct Queue {
        pages: usize,
        fail_page: usize,
        finish: bool,
        reject: bool,
    }

    fn send(
        model: &Model,
        sheets: &[PrintedPage],
        target: Option<&mut Queue>,
    ) -> Result<Option<String>> {
        submit(
            model,
            sheets,
            target,
            |queue, width, height, rgba| {
                assert!(width > 0 && height > 0);
                assert_eq!(rgba.len(), width as usize * height as usize * 4);
                queue.pages += 1;
                if queue.pages == queue.fail_page {
                    return Err(io::Error::other("Нет бумаги"));
                }
                Ok(())
            },
            |queue| {
                queue.finish = true;
                if queue.reject {
                    return Err(io::Error::other("Очередь недоступна"));
                }
                Ok(())
            },
        )
    }

    #[test]
    fn raster_print_job_handles_cancel_page_failure_and_final_rejection() {
        let p = tamus::Project::demo();
        let m = &p.models[0];
        let options = Options {
            paper: Paper::A5,
            ..Default::default()
        };
        let mut pages = options.output(m, &[m.root], Pagination::Whole).unwrap();
        assert_eq!(pages.len(), 1);
        pages.push(pages[0].clone());
        assert_eq!(send(m, &pages, None).unwrap(), None);

        let mut q = Queue {
            fail_page: 2,
            ..Default::default()
        };
        let error = send(m, &pages, Some(&mut q)).unwrap_err();
        assert!(format!("{error:#}").contains("Страница 2 из 2"));
        assert!(format!("{error:#}").contains("Нет бумаги"));
        assert_eq!(q.pages, 2);
        assert!(!q.finish);

        let mut q = Queue {
            reject: true,
            ..Default::default()
        };
        let error = send(m, &pages[..1], Some(&mut q)).unwrap_err();
        assert_eq!(error.to_string(), "Очередь недоступна");
        assert!(q.finish);

        let mut q = Queue::default();
        let accepted = send(m, &pages, Some(&mut q)).unwrap().unwrap();
        assert!(q.finish);
        assert_eq!(q.pages, 2);
        assert!(accepted.ends_with("· 2"));
    }
}
