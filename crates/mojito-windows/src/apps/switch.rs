//! Switch app and window.
//!
//! The live list names a process; the pinned list names an executable path.
//! The path is matched against running processes and, when nothing matches,
//! launched with the shell. Activation restores a minimized window and uses
//! the AttachThreadInput escape hatch when Windows refuses foreground
//! hand-off from a background process.
use crate::win32::*;

use std::time::{Duration, Instant};

use mojito_core::AppRef;





use crate::util;

pub enum SwitchNote {
    Step(String),
    Problem(String),
}

/// Bring a target forward. Runs on the main thread as `Job::Switch`.
pub fn switch_to(app: &AppRef, note: &mut dyn FnMut(SwitchNote)) {
    match app {
        AppRef::Pid(pid) => {
            let pid = *pid as u32;
            match best_window(pid) {
                Some(hwnd) => {
                    note(SwitchNote::Step(format!("resolve: pid {pid}")));
                    activate(hwnd, note);
                }
                None => note(SwitchNote::Problem(
                    "that app no longer has an open window".into(),
                )),
            }
        }
        AppRef::Bundle(bundle) => {
            if let Some(pid) = running_pid(bundle) {
                note(SwitchNote::Step(format!("resolve: pid {pid}")));
                match best_window(pid) {
                    Some(hwnd) => activate(hwnd, note),
                    None => note(SwitchNote::Problem(
                        "the app is running without a window".into(),
                    )),
                }
                return;
            }
            note(SwitchNote::Step("launch".into()));
            match launch(bundle, note) {
                Some(hwnd) => activate(hwnd, note),
                None => note(SwitchNote::Problem(
                    "could not find or launch that app".into(),
                )),
            }
        }
    }
}

/// Debug trace of one full switch by path, for the `switch` verb.
pub fn debug_switch(bundle: &str) {
    switch_to(
        &AppRef::Bundle(bundle.to_string()),
        &mut |note| match note {
            SwitchNote::Step(step) => println!("{step}"),
            SwitchNote::Problem(problem) => println!("FAILED: {problem}"),
        },
    );
}

fn running_pid(bundle: &str) -> Option<u32> {
    let wanted = util::path_id(bundle);
    let wanted_stem = util::exe_stem(bundle).to_lowercase();
    crate::win32::enum_windows().into_iter().find_map(|hwnd| {
        if !util::is_app_window(hwnd) {
            return None;
        }
        let pid = util::window_pid(hwnd);
        if pid == 0 {
            return None;
        }
        let path = util::process_path(pid)?;
        let matches = util::path_id(&path) == wanted
            || (!wanted.contains('\\') && util::exe_stem(&path).to_lowercase() == wanted_stem);
        matches.then_some(pid)
    })
}

fn best_window(pid: u32) -> Option<HWND> {
    let candidates: Vec<HWND> = crate::win32::enum_windows()
        .into_iter()
        .filter(|hwnd| util::window_pid(*hwnd) == pid && util::is_app_window(*hwnd))
        .collect();
    candidates
        .iter()
        .copied()
        .find(|hwnd| IsIconic(*hwnd) == 0)
        .or_else(|| candidates.first().copied())
}

fn activate(hwnd: HWND, note: &mut dyn FnMut(SwitchNote)) {
    if { IsIconic(hwnd) } != 0 {
        {
            ShowWindow(hwnd, SW_RESTORE);
        }
        note(SwitchNote::Step("restore".into()));
    }
    if { GetForegroundWindow() } == hwnd {
        {
            BringWindowToTop(hwnd);
        }
        return;
    }

    let our_thread = { GetCurrentThreadId() };
    let target_thread = window_thread(hwnd);
    let foreground = { GetForegroundWindow() };
    let foreground_thread = window_thread(foreground);
    let attach_our = our_thread != 0 && target_thread != 0 && our_thread != target_thread;
    let attach_fg = foreground_thread != 0
        && target_thread != 0
        && foreground_thread != target_thread
        && foreground_thread != our_thread;
    // SAFETY: thread input attachment is a documented foreground hand-off
    // workaround; every attach is balanced by a detach below.
    {
        if attach_our {
            AttachThreadInput(our_thread, target_thread, 1);
        }
        if attach_fg {
            AttachThreadInput(foreground_thread, target_thread, 1);
        }
        ShowWindow(hwnd, SW_SHOW);
        BringWindowToTop(hwnd);
        let raised = SetForegroundWindow(hwnd);
        note(SwitchNote::Step(format!("foreground: {raised}")));
        if attach_fg {
            AttachThreadInput(foreground_thread, target_thread, 0);
        }
        if attach_our {
            AttachThreadInput(our_thread, target_thread, 0);
        }
    }
}

fn window_thread(hwnd: HWND) -> u32 {
    if hwnd.is_null() {
        return 0;
    }
    // SAFETY: read-only thread id query.
    {
        let mut pid = 0;
    crate::win32::GetWindowThreadProcessId(hwnd, &mut pid);
    pid
    }
}

fn launch(path: &str, note: &mut dyn FnMut(SwitchNote)) -> Option<HWND> {
    let file = util::wide(path);
    let verb = util::wide("open");
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: fully initialized shell-execute block; the returned process
    // handle is closed below.
    let ok = { ShellExecuteExW(&mut info) };
    if ok == 0 || info.hProcess.is_null() {
        return None;
    }
    let pid = { GetProcessId(info.hProcess) };
    let deadline = Instant::now() + Duration::from_millis(2000);
    let mut found = None;
    while Instant::now() < deadline {
        if let Some(hwnd) = best_window(pid) {
            found = Some(hwnd);
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    {
        CloseHandle(info.hProcess);
    }
    if found.is_none() {
        note(SwitchNote::Step(format!(
            "launched pid {pid}, no window yet"
        )));
    }
    found
}


