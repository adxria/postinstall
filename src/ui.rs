//! The window. Everything slow runs on a worker thread that reports back one item at a time.

use crate::catalog::{APPS, Effective, MANUAL, TWEAKS, Tweak};
use crate::{elevate, shell, winget};
use anyhow::Result;
use slint::winit_030::winit::window::Theme;
use slint::{
    CloseRequestResponse, LogicalSize, Model, ModelRc, PhysicalPosition, VecModel, Weak,
};
use std::thread;

slint::include_modules!();

/// WinGet is the first item on the Apps page, followed by the apps themselves.
const WINGET: usize = 0;
const FIRST_APP: usize = 1;

pub fn run() -> Result<()> {
    // The widgets are always dark. This does the same for the title bar.
    slint::BackendSelector::new()
        .with_winit_window_attributes_hook(|window| window.with_theme(Some(Theme::Dark)))
        .select()?;
    let window = MainWindow::new()?;
    window.set_settings(model(TWEAKS.iter().map(|tweak| Item {
        heading: tweak.section.into(),
        title: tweak.title.into(),
        detail: tweak.detail.into(),
        openable: tweak.page.is_some(),
        action: "Undo".into(),
        ..Default::default()
    })));
    let winget = Item {
        heading: "WinGet".into(),
        title: "WinGet".into(),
        detail: "Microsoft's app installer. The apps below need it, and LTSC does not include it."
            .into(),
        action: "Update".into(),
        ..Default::default()
    };
    let apps = APPS.iter().map(|app| Item {
        heading: app.section.into(),
        title: app.name.into(),
        detail: app.detail.into(),
        ..Default::default()
    });
    window.set_apps(model(std::iter::once(winget).chain(apps)));
    window.set_manual(model(MANUAL.iter().map(|step| Item {
        title: step.title.into(),
        detail: step.detail.into(),
        status: Status::Manual,
        openable: true,
        ..Default::default()
    })));
    refresh_footer(&window);

    window.on_changed(on_window(&window, |window| refresh_footer(&window)));
    window.on_apply(on_window(&window, apply));
    window.on_restart_explorer(on_window(&window, |window| {
        window.set_explorer_is_stale(false);
        thread::spawn(shell::restart_explorer);
    }));
    window.on_open(|page, index| {
        let target = match page {
            Page::Settings => TWEAKS[index as usize].page,
            Page::Manual => Some(MANUAL[index as usize].page),
            Page::Apps => None,
        };
        if let Some(Err(error)) = target.map(shell::open) {
            shell::error_box(&error.to_string());
        }
    });
    let weak = window.as_weak();
    window.on_action(move |page, index| {
        let index = index as usize;
        work(&weak.unwrap(), move |ui| match page {
            Page::Settings => ui.set_tweaks(&[index], false),
            _ => _ = ui.install_winget(),
        });
    });

    let weak = window.as_weak();
    window.window().on_close_requested(move || {
        let busy = weak.unwrap().get_busy();
        if busy && !shell::confirm("postinstall is not done yet. Close it and skip the rest?") {
            return CloseRequestResponse::KeepWindowShown;
        }
        CloseRequestResponse::HideWindow
    });

    fit_to_screen(&window);
    // The buttons stay on. A row can only be used once its own state is known.
    let ui = Ui(window.as_weak());
    thread::spawn(move || ui.detect());
    Ok(window.run()?)
}

/// Centers the window and keeps the Apply button on screen. Until Windows has a graphics driver, the
/// screen is often only 1024x768.
fn fit_to_screen(window: &MainWindow) {
    const SIZE: f32 = 760.0;
    const TITLE_BAR: f32 = 32.0;
    let (area, scale) = shell::work_area();
    let (width, height) = (
        (area.right - area.left) as f32 / scale,
        (area.bottom - area.top) as f32 / scale,
    );
    let size = LogicalSize::new(SIZE.min(width), SIZE.min(height - 2.0 * TITLE_BAR));
    window.window().set_size(size);
    window.window().set_position(PhysicalPosition::new(
        area.left + ((width - size.width) / 2.0 * scale) as i32,
        area.top + ((height - size.height - TITLE_BAR) / 2.0 * scale) as i32,
    ));
}

/// Keeps a heading only on the first item of each section.
fn model(items: impl Iterator<Item = Item>) -> ModelRc<Item> {
    let mut section = Default::default();
    let items: Vec<_> = items
        .map(|mut item| {
            if item.heading == section {
                item.heading = Default::default();
            } else {
                section = item.heading.clone();
            }
            item
        })
        .collect();
    ModelRc::new(VecModel::from(items))
}

fn on_window(window: &MainWindow, action: fn(MainWindow)) -> impl Fn() + 'static {
    let weak = window.as_weak();
    move || action(weak.unwrap())
}

fn is_pending(item: &Item) -> bool {
    item.ticked && matches!(item.status, Status::Off | Status::Failed)
}

fn refresh_footer(window: &MainWindow) {
    let (settings, apps) = (window.get_settings(), window.get_apps());
    let pending = settings.iter().chain(apps.iter()).filter(is_pending);
    window.set_pending(pending.count() as i32);
    let done = settings.iter().filter(|item| item.status == Status::Done);
    window.set_summary(
        format!(
            "{} of {} settings are the way they should be.",
            done.count(),
            TWEAKS.len()
        )
        .into(),
    );
}

fn apply(window: MainWindow) {
    let pending = |items: ModelRc<Item>| -> Vec<usize> {
        let items = items.iter().enumerate();
        items
            .filter(|(_, item)| is_pending(item))
            .map(|(index, _)| index)
            .collect()
    };
    let tweaks = pending(window.get_settings());
    let apps = pending(window.get_apps());
    work(&window, move |ui| {
        for &index in &apps {
            ui.working(Page::Apps, index, "Waiting…");
        }
        ui.set_tweaks(&tweaks, true);
        ui.install(&apps);
    });
}

/// Runs a job on a worker thread, with the window's buttons off until it ends.
fn work(window: &MainWindow, job: impl FnOnce(&Ui) + Send + 'static) {
    window.set_busy(true);
    let ui = Ui(window.as_weak());
    thread::spawn(move || {
        job(&ui);
        ui.with_window(|window| window.set_busy(false));
    });
}

/// The worker's side of the window.
struct Ui(Weak<MainWindow>);

impl Ui {
    fn with_window(&self, change: impl FnOnce(MainWindow) + Send + 'static) {
        // This only fails once the window is gone.
        let _ = self.0.upgrade_in_event_loop(change);
    }

    fn update(&self, page: Page, index: usize, change: impl FnOnce(&mut Item) + Send + 'static) {
        self.with_window(move |window| {
            let items = match page {
                Page::Settings => window.get_settings(),
                Page::Apps => window.get_apps(),
                Page::Manual => window.get_manual(),
            };
            let mut item = items.row_data(index).expect("item exists");
            change(&mut item);
            items.set_row_data(index, item);
            refresh_footer(&window);
        });
    }

    fn show(&self, page: Page, index: usize, status: Status, note: impl Into<String>) {
        let note = note.into();
        self.update(page, index, move |item| {
            item.status = status;
            item.note = note.into();
        });
    }

    fn working(&self, page: Page, index: usize, note: impl Into<String>) {
        self.show(page, index, Status::Working, note);
    }

    fn failed(&self, page: Page, index: usize, error: impl ToString) {
        self.show(page, index, Status::Failed, error.to_string());
    }

    fn detect(&self) {
        for (index, tweak) in TWEAKS.iter().enumerate() {
            match tweak.is_on() {
                Ok(true) => self.show(Page::Settings, index, Status::Done, ""),
                Ok(false) => self.update(Page::Settings, index, |item| {
                    item.status = Status::Off;
                    item.ticked = tweak.recommended;
                }),
                Err(error) => self.show(
                    Page::Settings,
                    index,
                    Status::Unavailable,
                    error.to_string(),
                ),
            }
        }
        match winget::version() {
            Ok(version) => {
                self.show(Page::Apps, WINGET, Status::Done, version);
                self.detect_apps();
            }
            Err(_) => {
                self.update(Page::Apps, WINGET, |item| {
                    item.status = Status::Off;
                    item.ticked = true;
                });
                for index in 0..APPS.len() {
                    self.show(Page::Apps, FIRST_APP + index, Status::Off, "");
                }
            }
        }
    }

    fn detect_apps(&self) {
        let installed = winget::installed_apps().unwrap_or_default();
        for (index, app) in APPS.iter().enumerate() {
            let status = if installed.contains(app.id) {
                Status::Done
            } else {
                Status::Off
            };
            self.show(Page::Apps, FIRST_APP + index, status, "");
        }
    }

    fn set_tweaks(&self, indexes: &[usize], enable: bool) {
        for &index in indexes {
            self.working(Page::Settings, index, "");
        }
        let (admin, normal): (Vec<_>, Vec<_>) = indexes
            .iter()
            .map(|&index| (index, &TWEAKS[index]))
            .partition(|(_, tweak)| tweak.admin);

        for (index, tweak) in normal {
            self.report_tweak(index, tweak, enable, tweak.set(enable));
        }
        if !admin.is_empty() {
            let tweaks: Vec<_> = admin.iter().map(|&(_, tweak)| tweak).collect();
            let error = elevate::set(&tweaks, enable).err();
            for (index, tweak) in admin {
                // One failure must not hide that the other tweaks went through.
                let result = match &error {
                    Some(error) if !tweak.is_on().is_ok_and(|on| on == enable) => {
                        Err(anyhow::anyhow!("{error}"))
                    }
                    _ => Ok(()),
                };
                self.report_tweak(index, tweak, enable, result);
            }
        }
        shell::announce_changes();
    }

    fn report_tweak(&self, index: usize, tweak: &Tweak, enable: bool, result: Result<()>) {
        if let Err(error) = result {
            // After a failed undo the tweak is usually still on.
            let status = match tweak.is_on() {
                Ok(true) => Status::Done,
                _ => Status::Failed,
            };
            return self.show(Page::Settings, index, status, format!("{error:#}"));
        }
        let note = match tweak.effective {
            Effective::Now => "",
            Effective::AfterExplorerRestart => "Shows after Explorer restarts.",
            Effective::AfterSignIn => "Works after you sign out and in again.",
        };
        if tweak.effective == Effective::AfterExplorerRestart {
            self.with_window(|window| window.set_explorer_is_stale(true));
        }
        self.update(Page::Settings, index, move |item| {
            item.status = if enable { Status::Done } else { Status::Off };
            item.ticked = false;
            item.note = note.into();
        });
    }

    fn install(&self, items: &[usize]) {
        let Some(&first) = items.first() else {
            return;
        };
        let ready = if first == WINGET || winget::version().is_err() {
            self.install_winget()
        } else {
            true
        };
        for &index in items.iter().filter(|&&index| index != WINGET) {
            if !ready {
                self.failed(Page::Apps, index, "Needs WinGet.");
                continue;
            }
            self.working(Page::Apps, index, "Installing…");
            match winget::install_app(APPS[index - FIRST_APP].id) {
                Ok(()) => self.show(Page::Apps, index, Status::Done, ""),
                Err(error) => self.failed(Page::Apps, index, error),
            }
        }
    }

    /// Returns whether WinGet can be used afterwards.
    fn install_winget(&self) -> bool {
        let result = winget::install(|note| self.working(Page::Apps, WINGET, note));
        let (status, note) = match (result, winget::version()) {
            (Ok(version), _) => (Status::Done, version),
            // A failed update leaves the old version in place.
            (Err(error), Ok(version)) => (
                Status::Done,
                format!("{version}. The update did not finish: {error:#}"),
            ),
            (Err(error), Err(_)) => (Status::Failed, format!("{error:#}")),
        };
        self.show(Page::Apps, WINGET, status, note);
        status == Status::Done
    }
}
