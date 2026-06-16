use gtk::prelude::*;
use gtk_layer_shell::LayerShell;
use std::cell::Cell;
use std::process::Stdio;
use std::rc::Rc;
use tokio::sync::mpsc;
use tracing::{debug, warn};

use crate::config::types::{ServerConfig, ServerModuleConfig, ServerProcessConfig};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ServiceStatus {
    Running,
    Stopped,
}

#[derive(Debug)]
struct ServerUpdate {
    running: usize,
    total: usize,
    tooltip: String,
}

fn unit_name(p: &ServerProcessConfig) -> String {
    let configured = p.unit_name.as_deref().unwrap_or("").trim();
    let raw = if configured.is_empty() {
        format!("serverbar-{}", slugify_unit_part(&p.nickname))
    } else {
        configured.to_string()
    };

    if raw.ends_with(".service") {
        raw
    } else {
        format!("{raw}.service")
    }
}

fn slugify_unit_part(input: &str) -> String {
    let mut slug = String::new();
    let mut last_was_dash = false;

    for c in input.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
            last_was_dash = false;
        } else if !last_was_dash {
            slug.push('-');
            last_was_dash = true;
        }
    }

    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "process".to_string()
    } else {
        trimmed.to_string()
    }
}

async fn check_status(p: &ServerProcessConfig) -> ServiceStatus {
    let unit = unit_name(p);
    match tokio::process::Command::new("systemctl")
        .args(["--user", "is-active", "--quiet", &unit])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
    {
        Ok(status) if status.success() => return ServiceStatus::Running,
        Ok(_) => {}
        Err(e) => warn!(unit, error = ?e, "systemctl status check failed"),
    }

    let status_command = p.status_command.trim();
    if status_command.is_empty() {
        return ServiceStatus::Stopped;
    }

    match tokio::process::Command::new("sh")
        .arg("-lc")
        .arg(status_command)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
    {
        Ok(status) if status.success() => ServiceStatus::Running,
        _ => ServiceStatus::Stopped,
    }
}

async fn snapshot(processes: &[ServerProcessConfig]) -> ServerUpdate {
    let mut running = 0usize;
    let mut lines = Vec::with_capacity(processes.len());

    for process in processes {
        let status = check_status(process).await;
        if status == ServiceStatus::Running {
            running += 1;
        }
        let state = match status {
            ServiceStatus::Running => "running",
            ServiceStatus::Stopped => "stopped",
        };
        lines.push(format!("{}: {} ({})", process.nickname, state, unit_name(process)));
    }

    ServerUpdate {
        running,
        total: processes.len(),
        tooltip: lines.join("\n"),
    }
}

async fn start_service(p: &ServerProcessConfig) -> std::io::Result<()> {
    if check_status(p).await == ServiceStatus::Running {
        return Ok(());
    }

    let unit = unit_name(p);
    let unit_arg = unit.trim_end_matches(".service");
    let status = tokio::process::Command::new("systemd-run")
        .args([
            "--user",
            "--unit",
            unit_arg,
            "--collect",
            "--property",
            "KillMode=control-group",
            "--property",
            "Restart=no",
            "sh",
            "-lc",
            &p.launch_command,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await?;

    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::new(
            std::io::ErrorKind::Other,
            format!("systemd-run failed for {unit}"),
        ))
    }
}

async fn stop_service(p: &ServerProcessConfig) -> std::io::Result<()> {
    let unit = unit_name(p);
    let status = tokio::process::Command::new("systemctl")
        .args(["--user", "stop", &unit])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await?;

    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::new(
            std::io::ErrorKind::Other,
            format!("systemctl --user stop failed for {unit}"),
        ))
    }
}

async fn toggle_service(p: ServerProcessConfig) {
    let result = match check_status(&p).await {
        ServiceStatus::Running => stop_service(&p).await,
        ServiceStatus::Stopped => start_service(&p).await,
    };

    if let Err(e) = result {
        warn!(nickname = %p.nickname, error = ?e, "failed to toggle server process");
    }
}

fn render_format(format: &str, running: usize, total: usize) -> String {
    format
        .replace("{running}", &running.to_string())
}

fn make_btn(number: usize, process: &ServerProcessConfig) -> gtk::Button {
    let btn = gtk::Button::new();
    btn.set_focusable(false);
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let text_label = gtk::Label::new(Some(&format!("{number}  {}", process.nickname)));
    content.append(&text_label);
    btn.set_child(Some(&content));
    btn
}

pub fn build(
    config: &ServerModuleConfig,
    server_config: &ServerConfig,
) -> gtk::Widget {
    let (tx, rx) = mpsc::channel::<ServerUpdate>(8);
    let processes = server_config.processes.clone();
    let interval_secs = config.interval.max(1);

    crate::spawn(async move {
        let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(interval_secs));
        loop {
            interval.tick().await;
            let update = snapshot(&processes).await;
            if tx.send(update).await.is_err() {
                break;
            }
        }
    });

    let container = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    container.add_css_class("module");
    container.add_css_class("server");

    if !config.icon.is_empty() {
        let icon_label = gtk::Label::new(Some(&config.icon));
        icon_label.add_css_class("module-label");
        container.append(&icon_label);
    }

    let label = gtk::Label::new(None);
    label.add_css_class("module-label");
    container.append(&label);

    let gesture = gtk::GestureClick::new();
    gesture.connect_released(move |_, _, _, _| {
        crate::spawn(async {
            let _ = crate::ipc::send_msg("server").await;
        });
    });
    container.add_controller(gesture);

    let container_ref = container.clone();
    let format = config.format.clone();
    super::recv_on_main_thread(rx, move |update| {
        label.set_label(&render_format(&format, update.running, update.total));
        if update.tooltip.is_empty() {
            super::set_tooltip_text(container_ref.clone(), None);
        } else {
            super::set_tooltip_text(container_ref.clone(), Some(&update.tooltip));
        }

        if update.running > 0 {
            container_ref.add_css_class("connected");
            container_ref.remove_css_class("disconnected");
        } else {
            container_ref.add_css_class("disconnected");
            container_ref.remove_css_class("connected");
        }
    });

    debug!("Server module created");
    container.upcast()
}

pub fn setup_menu(
    app: &gtk::Application,
    config: &ServerConfig,
    bar_window: &gtk::ApplicationWindow,
) -> gtk::ApplicationWindow {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .default_width(260)
        .default_height(0)
        .build();

    window.init_layer_shell();
    window.set_layer(gtk_layer_shell::Layer::Overlay);
    window.set_namespace(Some("ferritebar-server"));
    window.set_keyboard_mode(gtk_layer_shell::KeyboardMode::Exclusive);
    window.set_anchor(gtk_layer_shell::Edge::Top, false);
    window.set_anchor(gtk_layer_shell::Edge::Bottom, false);
    window.set_anchor(gtk_layer_shell::Edge::Left, false);
    window.set_anchor(gtk_layer_shell::Edge::Right, false);

    let menu_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
    menu_box.add_css_class("power-popover");

    let mut buttons = Vec::new();
    for (i, process) in config.processes.iter().enumerate() {
        let btn = make_btn(i + 1, process);
        let p = process.clone();
        let win = window.clone();
        let bar_win = bar_window.clone();
        btn.connect_clicked(move |_| {
            hide_menu_window(&win, &bar_win);
            crate::spawn(toggle_service(p.clone()));
        });
        menu_box.append(&btn);
        buttons.push(btn);
    }

    if buttons.is_empty() {
        let empty = gtk::Label::new(Some("No server processes configured"));
        empty.add_css_class("module-label");
        menu_box.append(&empty);
    }

    window.set_child(Some(&menu_box));
    window.set_visible(false);

    let buttons = Rc::new(buttons);
    let selected = Rc::new(Cell::new(0usize));
    let buttons_hl = buttons.clone();
    let selected_hl = selected.clone();
    let highlight = Rc::new(move || {
        let idx = selected_hl.get();
        for (i, btn) in buttons_hl.iter().enumerate() {
            if i == idx {
                btn.add_css_class("active");
            } else {
                btn.remove_css_class("active");
            }
        }
    });

    let key_ctrl = gtk::EventControllerKey::new();
    key_ctrl.set_propagation_phase(gtk::PropagationPhase::Capture);
    let win = window.clone();
    let bar_win = bar_window.clone();
    let btns = buttons.clone();
    let sel = selected.clone();
    let hl = highlight.clone();
    key_ctrl.connect_key_pressed(move |_, key, _, _| {
        let count = btns.len();
        if count == 0 {
            if key == gtk::gdk::Key::Escape {
                hide_menu_window(&win, &bar_win);
                return glib::Propagation::Stop;
            }
            return glib::Propagation::Proceed;
        }

        match key {
            gtk::gdk::Key::Escape => {
                hide_menu_window(&win, &bar_win);
                glib::Propagation::Stop
            }
            gtk::gdk::Key::Up | gtk::gdk::Key::KP_Up | gtk::gdk::Key::ISO_Left_Tab => {
                let cur = sel.get();
                sel.set(if cur == 0 { count - 1 } else { cur - 1 });
                hl();
                glib::Propagation::Stop
            }
            gtk::gdk::Key::Down | gtk::gdk::Key::KP_Down | gtk::gdk::Key::Tab => {
                let cur = sel.get();
                sel.set((cur + 1) % count);
                hl();
                glib::Propagation::Stop
            }
            gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter | gtk::gdk::Key::space => {
                btns[sel.get()].emit_clicked();
                glib::Propagation::Stop
            }
            gtk::gdk::Key::_1 | gtk::gdk::Key::KP_1 => click_number(&btns, 0),
            gtk::gdk::Key::_2 | gtk::gdk::Key::KP_2 => click_number(&btns, 1),
            gtk::gdk::Key::_3 | gtk::gdk::Key::KP_3 => click_number(&btns, 2),
            gtk::gdk::Key::_4 | gtk::gdk::Key::KP_4 => click_number(&btns, 3),
            gtk::gdk::Key::_5 | gtk::gdk::Key::KP_5 => click_number(&btns, 4),
            gtk::gdk::Key::_6 | gtk::gdk::Key::KP_6 => click_number(&btns, 5),
            gtk::gdk::Key::_7 | gtk::gdk::Key::KP_7 => click_number(&btns, 6),
            gtk::gdk::Key::_8 | gtk::gdk::Key::KP_8 => click_number(&btns, 7),
            gtk::gdk::Key::_9 | gtk::gdk::Key::KP_9 => click_number(&btns, 8),
            _ => glib::Propagation::Proceed,
        }
    });
    window.add_controller(key_ctrl);

    let (ipc_tx, ipc_rx) = mpsc::channel::<()>(4);
    let mut ipc_sub = crate::ipc::subscribe();
    crate::spawn(async move {
        loop {
            match ipc_sub.recv().await {
                Ok(msg) if msg == "server" || msg == "sb" => {
                    let _ = ipc_tx.send(()).await;
                }
                Ok(_) => {}
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    let win = window.clone();
    let bar_win = bar_window.clone();
    let hl = highlight.clone();
    crate::modules::recv_on_main_thread(ipc_rx, move |_| {
        selected.set(0);
        hl();
        toggle_menu_window(&win, &bar_win);
    });

    window
}

fn click_number(buttons: &[gtk::Button], idx: usize) -> glib::Propagation {
    if let Some(btn) = buttons.get(idx) {
        btn.emit_clicked();
        glib::Propagation::Stop
    } else {
        glib::Propagation::Proceed
    }
}

fn toggle_menu_window(window: &gtk::ApplicationWindow, bar_window: &gtk::ApplicationWindow) {
    if window.is_visible() {
        hide_menu_window(window, bar_window);
    } else {
        bar_window.set_visible(false);
        window.set_keyboard_mode(gtk_layer_shell::KeyboardMode::Exclusive);
        window.present();
    }
}

fn hide_menu_window(window: &gtk::ApplicationWindow, bar_window: &gtk::ApplicationWindow) {
    window.set_visible(false);
    window.set_keyboard_mode(gtk_layer_shell::KeyboardMode::None);
    bar_window.set_visible(true);
}
