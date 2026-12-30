//! How long the launcher takes from a key to the new list on the screen, for the numbers on the website:
//!   cargo run --release --example bench
//! The apps and files are made up, so that everyone measures the same.

use std::cell::RefCell;
use std::fs;
use std::rc::Rc;
use std::time::Instant;

use quayra::features::files::FileIndex;
use quayra::features::launcher::LauncherState;
use quayra::os::traits::IndexedApp;
use quayra::ui_bridge::launcher_vm::{map_row_to_ui, sync_launcher_mode};
use quayra::*;
use slint::platform::software_renderer::{
    MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType,
};
use slint::platform::{Platform, PlatformError, WindowAdapter};
use slint::{ComponentHandle, ModelRc, PhysicalSize, VecModel};

const APPS: usize = 200;
const FILES: usize = 10_000;
const ROUNDS: usize = 50;
const TYPED: [&str; 6] = [
    "notes",
    "report",
    "photo editor",
    "calendar",
    "125 * 48",
    "budget 7",
];
const FIRST: [&str; 10] = [
    "Holiday", "Budget", "Photo", "Meeting", "Report", "Music", "Garden", "Travel", "Recipe",
    "Letter",
];
const SECOND: [&str; 10] = [
    "notes", "editor", "plan", "viewer", "draft", "archive", "list", "studio", "summary",
    "calendar",
];

thread_local!(static LAST: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) });
struct Offscreen;
impl Platform for Offscreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
        LAST.with(|last| *last.borrow_mut() = Some(window.clone()));
        Ok(window)
    }
}

fn name(number: usize) -> String {
    let (first, second) = (FIRST[number % 10], SECOND[number / 10 % 10]);
    format!("{first} {second} {}", number / 100)
}

fn report(what: &str, mut times: Vec<f64>) {
    times.sort_by(f64::total_cmp);
    let at = |share: f64| times[((times.len() - 1) as f64 * share) as usize];
    println!(
        "{what}: median {:.2} ms, 99% below {:.2} ms, {} samples",
        at(0.5),
        at(0.99),
        times.len()
    );
}

fn main() {
    let folder = std::env::temp_dir().join("quayra-bench");
    for number in 0..FILES {
        let part = folder.join(format!("Folder {}", number / 200));
        fs::create_dir_all(&part).unwrap();
        fs::write(part.join(format!("{}.txt", name(number))), "").unwrap();
    }
    let index = || FileIndex::build(std::slice::from_ref(&folder));
    let times = (0..5).map(|_| {
        let begin = Instant::now();
        assert_eq!(index().iter().count(), FILES + FILES / 200);
        begin.elapsed().as_secs_f64() * 1e3
    });
    report(&format!("index of {FILES} files"), times.collect());

    let apps = || -> Vec<IndexedApp> {
        (0..APPS)
            .map(|number| IndexedApp {
                name: name(number * 7),
                subtitle: "App".into(),
                launch_path: format!("C:\\{number}.exe"),
                args: String::new(),
                working_dir: String::new(),
                icon_source: String::new(),
            })
            .collect()
    };
    let mut state = LauncherState::new(apps(), 8);
    state.replace_index(apps(), index(), 8);

    slint::platform::set_platform(Box::new(Offscreen)).unwrap();
    let launcher = LauncherWindow::new().unwrap();
    let window = LAST.with(|last| last.borrow().clone().unwrap());
    let (width, height) = (700, 516);
    launcher.show().unwrap();
    window.set_size(PhysicalSize::new(width, height));
    let mut pixels = vec![PremultipliedRgbaColor::default(); (width * height) as usize];

    let (mut searches, mut frames) = (Vec::new(), Vec::new());
    for _ in 0..ROUNDS {
        for text in TYPED {
            for end in 1..=text.len() {
                let begin = Instant::now();
                state.on_query_changed(&text[..end]);
                let found = begin.elapsed();
                launcher.set_query_text(text[..end].into());
                let rows: Vec<_> = state
                    .rows()
                    .iter()
                    .map(|row| map_row_to_ui(row, None))
                    .collect();
                launcher.set_rows(ModelRc::new(VecModel::from(rows)));
                sync_launcher_mode(&launcher, &state);
                slint::platform::update_timers_and_animations();
                window.draw_if_needed(|renderer| {
                    renderer.render(&mut pixels, width as usize);
                });
                searches.push(found.as_secs_f64() * 1e3);
                frames.push(begin.elapsed().as_secs_f64() * 1e3);
            }
        }
    }
    report("search after a key", searches);
    report("search and new picture", frames);
    fs::remove_dir_all(folder).unwrap();
}
