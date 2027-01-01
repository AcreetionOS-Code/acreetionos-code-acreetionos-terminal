use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::Application;

use crate::config::UiConfig;
use crate::gnome_frontend::window::AcreetionOSWindow;

const APP_ID: &str = "com.acreetionos.Terminal";

// Why a thread-local list: GtkApplication keeps the native window alive, but
// the Rust side (`Rc<AcreetionOSWindow>`, its terminal handles and callbacks)
// would be dropped at the end of build_window and every weak reference in the
// widgets would go dead. Retaining the Rc keeps the Rust state alive as long
// as the window is visible.
thread_local! {
    static WINDOWS: RefCell<Vec<Rc<AcreetionOSWindow>>> = const { RefCell::new(Vec::new()) };
}

pub fn run() {
    let app = Application::builder()
        .application_id(APP_ID)
        .build();

    install_accels(&app);
    app.connect_activate(build_window);
    app.run();
}

fn build_window(app: &Application) {
    let config = Rc::new(UiConfig::default());
    spawn_window(app, config);
}

/// Create and retain a window, used for both the initial window and File →
/// New Window.
pub fn spawn_window(app: &Application, config: Rc<UiConfig>) {
    WINDOWS.with(|windows| {
        windows.borrow_mut().retain(|window| window.is_open());
    });

    let window = AcreetionOSWindow::new(app, config);
    window.present();

    WINDOWS.with(|windows| windows.borrow_mut().push(window));
}

/// Register the MATE Terminal-style shortcut set on the application.
///
/// Why here and not on the terminal widget: menu items and the focused
/// terminal both need the same actions, and `GtkApplicationWindow` dispatches
/// them whether the terminal or the menu bar has focus.
fn install_accels(app: &Application) {
    app.set_accels_for_action("win.new-window", &["<Control><Shift>n"]);
    app.set_accels_for_action("win.new-tab", &["<Control><Shift>t"]);
    app.set_accels_for_action("win.close-tab", &["<Control><Shift>w"]);
    app.set_accels_for_action("win.close-window", &["<Control><Shift>q"]);
    app.set_accels_for_action("win.quit", &["<Control>q"]);
    app.set_accels_for_action("win.copy", &["<Control><Shift>c", "<Control>Insert"]);
    app.set_accels_for_action("win.paste", &["<Control><Shift>v", "<Shift>Insert"]);
    app.set_accels_for_action("win.select-all", &["<Control><Shift>a"]);
    app.set_accels_for_action("win.find", &["<Control><Shift>f"]);
    app.set_accels_for_action("win.find-next", &["F3"]);
    app.set_accels_for_action("win.find-previous", &["<Shift>F3"]);
    app.set_accels_for_action(
        "win.zoom-in",
        &["<Control>plus", "<Control>equal", "<Control>KP_Add"],
    );
    app.set_accels_for_action("win.zoom-out", &["<Control>minus", "<Control>KP_Subtract"]);
    app.set_accels_for_action("win.zoom-reset", &["<Control>0", "<Control>KP_0"]);
    app.set_accels_for_action("win.fullscreen", &["F11"]);
    app.set_accels_for_action("win.next-tab", &["<Control>Page_Down"]);
    app.set_accels_for_action("win.previous-tab", &["<Control>Page_Up"]);
}
