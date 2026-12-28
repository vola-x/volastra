//! Print… for a drawing: the system's print panel with
//! the set of sheets, a page each (or the sheet showing alone, Print
//! Sheet…), drawn by the PDF export's renderer, so paper reads as the
//! export does. The paper is the first sheet's size and orientation,
//! every sheet fitted whole to what the printer can mark, centred, and
//! the panel's page range prints fewer. On a Mac the panel is AppKit's
//! (`NSPrintOperation` from PDFKit's document of the sheets' PDF), shown
//! as a sheet on the window; elsewhere Print… says it is not there yet.
//! With a path, the same operation runs without a panel and the print
//! system writes the job to that PDF: how the harness and tests print.

use cad_words::ui::print_panel as words;
use std::future::Future;
use std::path::PathBuf;

/// The sheets to print: their PDF (a page each, in order), the paper's
/// size in millimetres (the first sheet's; the others fit it, turned to
/// it if need be) and the job's name.
pub struct PrintJob {
    pub pdf: Vec<u8>,
    pub size_mm: [f64; 2],
    pub title: String,
    /// Written there as a PDF by the print system, no panel.
    pub to: Option<PathBuf>,
}

/// Starts the print operation: its panel opens on the window (or the
/// file is written); what went wrong, if it could not start.
pub fn print(
    cx: &mut gpui::App,
    job: PrintJob,
) -> impl Future<Output = Result<(), cad_words::Text>> + use<> {
    let (tx, rx) = futures::channel::oneshot::channel();
    // opened from the executor, not inside the tick that asked (as the
    // file panels are, path_pick): AppKit runs events while it shows
    cx.foreground_executor()
        .spawn(async move {
            let _ = tx.send(run(job));
        })
        .detach();
    async move {
        rx.await
            .unwrap_or_else(|_| Err(words::THE_PRINT_PANEL_COULD_NOT_OPEN.into()))
    }
}

#[cfg(target_os = "macos")]
fn run(job: PrintJob) -> Result<(), cad_words::Text> {
    mac::print(job)
}

#[cfg(not(target_os = "macos"))]
fn run(_job: PrintJob) -> Result<(), cad_words::Text> {
    Err(words::PRINTING_IS_NOT_BUILT_HERE_YET.into())
}

/// Points (what the print system measures paper in) for millimetres.
pub fn points(mm: f64) -> f64 {
    mm * 72.0 / 25.4
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{PrintJob, points};
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::NSObject;
    use objc2::{AnyThread, MainThreadMarker, extern_class, extern_methods};
    use objc2_app_kit::{
        NSApplication, NSPaperOrientation, NSPrintInfo, NSPrintJobSavingURL, NSPrintOperation,
        NSPrintSaveJob,
    };
    use objc2_foundation::{NSData, NSSize, NSString, NSURL};
    use std::cell::RefCell;

    // PDFKit prints a PDF of many pages as one job, a page each at its
    // own size; AppKit's image view shows a PDF's first page only. The
    // one class and three methods Print… needs, declared here: the
    // workspace has no PDFKit crate.
    #[link(name = "PDFKit", kind = "framework")]
    unsafe extern "C" {}

    extern_class!(
        /// PDFKit's document: a PDF's pages, printable as one job.
        #[unsafe(super(NSObject))]
        #[name = "PDFDocument"]
        #[derive(Debug, PartialEq, Eq, Hash)]
        struct PDFDocument;
    );

    impl PDFDocument {
        extern_methods!(
            #[unsafe(method(initWithData:))]
            #[unsafe(method_family = init)]
            fn init_with_data(this: Allocated<Self>, data: &NSData) -> Option<Retained<Self>>;

            #[unsafe(method(pageCount))]
            #[unsafe(method_family = none)]
            fn page_count(&self) -> usize;

            /// `scaling` is PDFKit's PDFPrintScalingMode: 0 none, 1 to
            /// fit, 2 down to fit (PDFDocument.h); `auto_rotate` turns a
            /// page to the paper's orientation.
            #[unsafe(method(printOperationForPrintInfo:scalingMode:autoRotate:))]
            #[unsafe(method_family = none)]
            fn print_operation(
                &self,
                info: Option<&NSPrintInfo>,
                scaling: isize,
                auto_rotate: bool,
            ) -> Option<Retained<NSPrintOperation>>;
        );
    }

    /// Every sheet whole on its page, however much of it the printer can
    /// mark (`kPDFPrintPageScaleDownToFit`).
    const SCALE_DOWN_TO_FIT: isize = 2;

    thread_local! {
        /// The operation whose panel shows on the window, and the
        /// document it prints: kept until the next Print… so neither
        /// goes while AppKit still shows them.
        static SHOWING: RefCell<Option<(Retained<NSPrintOperation>, Retained<PDFDocument>)>> =
            const { RefCell::new(None) };
    }

    pub(super) fn print(job: PrintJob) -> Result<(), cad_words::Text> {
        let mtm = MainThreadMarker::new().ok_or(cad_words::Text::from(
            cad_words::ui::print_panel::PRINTING_RUNS_ON_THE_MAIN_THREAD,
        ))?;
        let data = NSData::with_bytes(&job.pdf);
        let doc = PDFDocument::init_with_data(PDFDocument::alloc(), &data)
            .filter(|d| d.page_count() > 0)
            .ok_or(cad_words::Text::from(
                cad_words::ui::print_panel::THE_SHEETS_COULD_NOT_BE_DRAWN,
            ))?;
        let [w, h] = job.size_mm.map(points);
        let size = NSSize::new(w, h);

        let info = NSPrintInfo::new();
        // the orientation first: it turns the paper size it is given
        info.setOrientation(if w > h {
            NSPaperOrientation::Landscape
        } else {
            NSPaperOrientation::Portrait
        });
        info.setPaperSize(size);
        info.setLeftMargin(0.0);
        info.setRightMargin(0.0);
        info.setTopMargin(0.0);
        info.setBottomMargin(0.0);
        info.setHorizontallyCentered(true);
        info.setVerticallyCentered(true);
        if let Some(path) = &job.to {
            let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
            // SAFETY: the dictionary's values are objects keyed by its
            // attribute names, the saving URL an NSURL (AppKit's docs)
            unsafe {
                info.setJobDisposition(NSPrintSaveJob);
                info.dictionary().insert(NSPrintJobSavingURL, &url);
            }
        }

        let op = doc
            .print_operation(Some(&info), SCALE_DOWN_TO_FIT, true)
            .ok_or(cad_words::Text::from(
                cad_words::ui::print_panel::THE_PRINT_SYSTEM_REFUSED_THE_JOB,
            ))?;
        op.setJobTitle(Some(&NSString::from_str(&job.title)));
        let panel = job.to.is_none();
        op.setShowsPrintPanel(panel);
        op.setShowsProgressPanel(panel);
        let window = NSApplication::sharedApplication(mtm)
            .keyWindow()
            .or_else(|| NSApplication::sharedApplication(mtm).mainWindow());
        match (panel, window) {
            (true, Some(window)) => {
                // SAFETY: no delegate, so no selector to call back and no
                // context for it
                unsafe {
                    op.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
                        &window,
                        None,
                        None,
                        std::ptr::null_mut(),
                    );
                }
                SHOWING.with(|s| *s.borrow_mut() = Some((op, doc)));
                Ok(())
            }
            // no window to show it on, or a file to write: modal; a panel
            // cancelled is nothing to say
            _ => {
                if !op.runOperation() && !panel {
                    return Err(cad_words::ui::print_panel::THE_PRINT_SYSTEM_DID_NOT_WRITE.into());
                }
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_sheet_is_measured_in_points() {
        // A3 landscape, as the print system takes paper
        assert!((super::points(420.0) - 1190.55).abs() < 0.01);
        assert!((super::points(297.0) - 841.89).abs() < 0.01);
    }
}
