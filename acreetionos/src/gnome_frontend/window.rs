use std::cell::RefCell;
use std::rc::Rc;

use gtk4::gio;
use gtk4::prelude::*;
use gtk4::{
    AboutDialog, Application, ApplicationWindow, Box as GtkBox, Button, Entry, Label, Notebook,
    Orientation, PackType, PopoverMenuBar, Widget, Window,
};

use crate::config::UiConfig;
use crate::gnome_frontend::terminal_widget::TerminalWidget;

const DEFAULT_TITLE: &str = "Acreetion Terminal";

pub struct AcreetionOSWindow {
    window: ApplicationWindow,
    notebook: Notebook,
    config: Rc<UiConfig>,
    terminals: RefCell<Vec<Rc<TerminalWidget>>>,
    tab_labels: RefCell<Vec<(Widget, Label)>>,
}

impl AcreetionOSWindow {
    pub fn new(app: &Application, config: Rc<UiConfig>) -> Rc<Self> {
        let notebook = Notebook::new();
        notebook.set_show_tabs(true);
        notebook.set_scrollable(true);
        notebook.set_hexpand(true);
        notebook.set_vexpand(true);

        // MATE Terminal has a "New Tab" button in the tab bar; keep that.
        let new_tab_button = Button::with_label("+");
        new_tab_button.set_tooltip_text(Some("New Tab"));
        new_tab_button.set_action_name(Some("win.new-tab"));
        notebook.set_action_widget(&new_tab_button, PackType::End);

        let menu_bar = PopoverMenuBar::from_model(Some(&build_menu_model()));
        let root = GtkBox::new(Orientation::Vertical, 0);
        root.append(&menu_bar);
        root.append(&notebook);

        let window = ApplicationWindow::builder()
            .application(app)
            .title(DEFAULT_TITLE)
            .default_width(960)
            .default_height(560)
            .child(&root)
            .build();

        let acreetionos_window = Rc::new(Self {
            window,
            notebook,
            config,
            terminals: RefCell::new(Vec::new()),
            tab_labels: RefCell::new(Vec::new()),
        });

        acreetionos_window.install_actions();
        acreetionos_window.connect_notebook();
        acreetionos_window.add_terminal_tab();

        acreetionos_window
    }

    pub fn present(&self) {
        self.window.present();
    }

    pub fn is_open(&self) -> bool {
        self.window.is_visible()
    }

    fn install_actions(self: &Rc<Self>) {
        let group = gio::SimpleActionGroup::new();

        let add_action = |name: &str, group: &gio::SimpleActionGroup| {
            let action = gio::SimpleAction::new(name, None);
            group.add_action(&action);
            action
        };

        {
            let weak = Rc::downgrade(self);
            let action = add_action("new-window", &group);
            action.connect_activate(move |_, _| {
                let Some(this) = weak.upgrade() else { return };
                let Some(app) = this.window.application() else { return };
                crate::gnome_frontend::app::spawn_window(&app, this.config.clone());
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("new-tab", &group);
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    this.add_terminal_tab();
                }
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("close-tab", &group);
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    if let Some(terminal) = this.active_terminal() {
                        this.close_page_for(&terminal.widget());
                    }
                }
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("close-window", &group);
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    this.window.close();
                }
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("quit", &group);
            action.connect_activate(move |_, _| {
                let Some(this) = weak.upgrade() else { return };
                if let Some(app) = this.window.application() {
                    app.quit();
                }
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("copy", &group);
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    if let Some(terminal) = this.active_terminal() {
                        terminal.copy_selection(false);
                    }
                }
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("paste", &group);
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    if let Some(terminal) = this.active_terminal() {
                        terminal.paste_clipboard(false);
                    }
                }
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("select-all", &group);
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    if let Some(terminal) = this.active_terminal() {
                        terminal.select_all();
                    }
                }
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("find", &group);
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    if let Some(terminal) = this.active_terminal() {
                        terminal.toggle_search();
                    }
                }
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("find-next", &group);
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    if let Some(terminal) = this.active_terminal() {
                        terminal.search_next();
                    }
                }
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("find-previous", &group);
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    if let Some(terminal) = this.active_terminal() {
                        terminal.search_previous();
                    }
                }
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("zoom-in", &group);
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    if let Some(terminal) = this.active_terminal() {
                        terminal.zoom_in();
                    }
                }
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("zoom-out", &group);
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    if let Some(terminal) = this.active_terminal() {
                        terminal.zoom_out();
                    }
                }
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("zoom-reset", &group);
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    if let Some(terminal) = this.active_terminal() {
                        terminal.zoom_reset();
                    }
                }
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("fullscreen", &group);
            action.connect_activate(move |_, _| {
                let Some(this) = weak.upgrade() else { return };
                let window = &this.window;
                if window.is_fullscreen() {
                    window.unfullscreen();
                } else {
                    window.fullscreen();
                }
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("next-tab", &group);
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    this.switch_tab(1);
                }
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("previous-tab", &group);
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    this.switch_tab(-1);
                }
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("set-title", &group);
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    this.show_set_title_dialog();
                }
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("reset", &group);
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    if let Some(terminal) = this.active_terminal() {
                        terminal.reset_terminal();
                    }
                }
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("reset-and-clear", &group);
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    if let Some(terminal) = this.active_terminal() {
                        terminal.reset_and_clear();
                    }
                }
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("preferences", &group);
            action.connect_activate(move |_, _| {
                let Some(this) = weak.upgrade() else { return };
                let prefs = crate::gnome_frontend::preferences::PreferencesDialog::new();
                prefs.set_transient_for(&this.window);
                prefs.present();
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("shortcuts", &group);
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    show_shortcuts_dialog(&this.window);
                }
            });
        }

        {
            let weak = Rc::downgrade(self);
            let action = add_action("about", &group);
            action.connect_activate(move |_, _| {
                let Some(this) = weak.upgrade() else { return };
                let about = AboutDialog::new();
                about.set_transient_for(Some(&this.window));
                about.set_program_name(Some("AcreetionOS Terminal"));
                about.set_version(Some(env!("CARGO_PKG_VERSION")));
                about.set_comments(Some("GPU-accelerated terminal emulator for AcreetionOS"));
                about.set_logo_icon_name(Some("utilities-terminal"));
                about.set_license_type(gtk4::License::MitX11);
                about.present();
            });
        }

        self.window.insert_action_group("win", Some(&group));
    }

    fn connect_notebook(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.notebook.connect_switch_page(move |notebook, _page, page_num| {
            let Some(this) = weak.upgrade() else { return };
            if let Some(terminal) = this.active_terminal() {
                terminal.grab_focus();
            }

            // Keep the window title in sync with the newly focused tab.
            if let Some(child) = notebook.nth_page(Some(page_num)) {
                if let Some(title) = this.tab_title(&child) {
                    this.window.set_title(Some(&title));
                }
            }
        });
    }

    fn active_terminal(&self) -> Option<Rc<TerminalWidget>> {
        let page = self.notebook.current_page()?;
        let child = self.notebook.nth_page(Some(page))?;
        self.terminals
            .borrow()
            .iter()
            .find(|terminal| terminal.widget() == child)
            .cloned()
    }

    fn switch_tab(&self, delta: i32) {
        let count = self.notebook.n_pages() as i32;
        if count < 2 {
            return;
        }
        let current = self.notebook.current_page().unwrap_or(0) as i32;
        let next = (current + delta + count) % count;
        self.notebook.set_current_page(Some(next as u32));
    }

    fn add_terminal_tab(self: &Rc<Self>) {
        let terminal = TerminalWidget::new(self.config.clone());
        let child = terminal.widget();

        let label = Label::new(Some(DEFAULT_TITLE));
        label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        label.set_width_chars(12);
        label.set_xalign(0.0);

        let close_button = Button::with_label("✕");
        close_button.set_tooltip_text(Some("Close Tab"));
        close_button.set_css_classes(&["flat"]);

        let tab_label = GtkBox::new(Orientation::Horizontal, 4);
        tab_label.append(&label);
        tab_label.append(&close_button);

        let page = self.notebook.append_page(&child, Some(&tab_label));
        self.terminals.borrow_mut().push(terminal.clone());
        self.tab_labels.borrow_mut().push((child.clone(), label.clone()));

        // Close button removes this specific tab.
        {
            let weak = Rc::downgrade(self);
            let child = child.clone();
            close_button.connect_clicked(move |_| {
                if let Some(this) = weak.upgrade() {
                    this.close_page_for(&child);
                }
            });
        }

        // Shell title changes (OSC 0/2) update the tab label.
        {
            let notebook = self.notebook.clone();
            let window = self.window.clone();
            let label = label.clone();
            let child = child.clone();
            terminal.connect_title(move |title| {
                label.set_text(title);
                if notebook.current_page() == notebook.page_num(&child) {
                    window.set_title(Some(title));
                }
            });
        }

        // Close the tab when the shell exits, like MATE Terminal does.
        {
            let weak = Rc::downgrade(self);
            let child = child.clone();
            terminal.connect_close(move || {
                if let Some(this) = weak.upgrade() {
                    this.close_page_for(&child);
                }
            });
        }

        self.notebook.set_current_page(Some(page));
        terminal.grab_focus();
        self.window.set_title(Some(DEFAULT_TITLE));
    }

    fn close_page_for(self: &Rc<Self>, child: &Widget) {
        if let Some(page) = self.notebook.page_num(child) {
            self.notebook.remove_page(Some(page));
        }
        self.terminals.borrow_mut().retain(|terminal| terminal.widget() != *child);
        self.tab_labels.borrow_mut().retain(|(widget, _)| widget != child);

        if self.notebook.n_pages() == 0 {
            self.window.close();
        }
    }

    fn tab_title(&self, child: &Widget) -> Option<String> {
        self.tab_labels
            .borrow()
            .iter()
            .find(|(widget, _)| widget == child)
            .map(|(_, label)| label.text().to_string())
    }

    fn set_tab_title(&self, child: &Widget, title: &str) {
        if let Some((_, label)) = self
            .tab_labels
            .borrow()
            .iter()
            .find(|(widget, _)| widget == child)
        {
            label.set_text(title);
        }
    }

    fn show_set_title_dialog(self: &Rc<Self>) {
        let dialog = Window::builder()
            .title("Set Title")
            .transient_for(&self.window)
            .modal(true)
            .default_width(360)
            .build();

        let entry = Entry::new();
        entry.set_activates_default(true);

        let cancel = Button::with_label("Cancel");
        let apply = Button::with_label("Set Title");

        let buttons = GtkBox::new(Orientation::Horizontal, 8);
        buttons.set_halign(gtk4::Align::End);
        buttons.append(&cancel);
        buttons.append(&apply);

        let content = GtkBox::new(Orientation::Vertical, 12);
        content.set_margin_top(12);
        content.set_margin_bottom(12);
        content.set_margin_start(12);
        content.set_margin_end(12);
        content.append(&entry);
        content.append(&buttons);
        dialog.set_child(Some(&content));

        cancel.connect_clicked({
            let dialog = dialog.clone();
            move |_| dialog.close()
        });

        entry.connect_activate({
            let apply = apply.clone();
            move |_| apply.emit_clicked()
        });

        apply.connect_clicked({
            let dialog = dialog.clone();
            let weak = Rc::downgrade(self);
            let entry = entry.clone();
            move |_| {
                let title = entry.text().to_string();
                if !title.is_empty() {
                    if let Some(this) = weak.upgrade() {
                        if let Some(terminal) = this.active_terminal() {
                            let child = terminal.widget();
                            this.set_tab_title(&child, &title);
                            this.window.set_title(Some(&title));
                        }
                    }
                }
                dialog.close();
            }
        });

        dialog.present();
        entry.grab_focus();
    }
}

fn build_menu_model() -> gio::Menu {
    let menu = gio::Menu::new();

    let file = gio::Menu::new();
    file.append(Some("New _Window"), Some("win.new-window"));
    file.append(Some("New _Tab"), Some("win.new-tab"));
    file.append(Some("_Close Tab"), Some("win.close-tab"));
    file.append(Some("Close _Window"), Some("win.close-window"));
    file.append(Some("_Quit"), Some("win.quit"));
    menu.append_submenu(Some("_File"), &file);

    let edit = gio::Menu::new();
    edit.append(Some("_Copy"), Some("win.copy"));
    edit.append(Some("_Paste"), Some("win.paste"));
    edit.append(Some("Select _All"), Some("win.select-all"));
    edit.append(Some("_Find..."), Some("win.find"));
    edit.append(Some("Find _Next"), Some("win.find-next"));
    edit.append(Some("Find _Previous"), Some("win.find-previous"));
    edit.append(Some("_Preferences"), Some("win.preferences"));
    menu.append_submenu(Some("_Edit"), &edit);

    let view = gio::Menu::new();
    view.append(Some("Zoom _In"), Some("win.zoom-in"));
    view.append(Some("Zoom _Out"), Some("win.zoom-out"));
    view.append(Some("_Normal Size"), Some("win.zoom-reset"));
    view.append(Some("_Fullscreen"), Some("win.fullscreen"));
    menu.append_submenu(Some("_View"), &view);

    let tabs = gio::Menu::new();
    tabs.append(Some("New _Tab"), Some("win.new-tab"));
    tabs.append(Some("_Close Tab"), Some("win.close-tab"));
    tabs.append(Some("_Next Tab"), Some("win.next-tab"));
    tabs.append(Some("_Previous Tab"), Some("win.previous-tab"));
    menu.append_submenu(Some("_Tabs"), &tabs);

    let terminal = gio::Menu::new();
    terminal.append(Some("Set _Title..."), Some("win.set-title"));
    terminal.append(Some("_Reset"), Some("win.reset"));
    terminal.append(Some("Reset and _Clear"), Some("win.reset-and-clear"));
    menu.append_submenu(Some("_Terminal"), &terminal);

    let help = gio::Menu::new();
    help.append(Some("_Keyboard Shortcuts"), Some("win.shortcuts"));
    help.append(Some("_About"), Some("win.about"));
    menu.append_submenu(Some("_Help"), &help);

    menu
}

fn show_shortcuts_dialog(parent: &ApplicationWindow) {
    let dialog = Window::builder()
        .title("Keyboard Shortcuts")
        .transient_for(parent)
        .modal(true)
        .default_width(420)
        .build();

    let list = Label::new(Some(
        "New Window\tCtrl+Shift+N\n\
         New Tab\tCtrl+Shift+T\n\
         Close Tab\tCtrl+Shift+W\n\
         Close Window\tCtrl+Shift+Q\n\
         Copy\tCtrl+Shift+C\n\
         Paste\tCtrl+Shift+V\n\
         Select All\tCtrl+Shift+A\n\
         Find\tCtrl+Shift+F\n\
         Find Next\tF3\n\
         Find Previous\tShift+F3\n\
         Zoom In\tCtrl++\n\
         Zoom Out\tCtrl+-\n\
         Normal Size\tCtrl+0\n\
         Fullscreen\tF11\n\
         Next Tab\tCtrl+Page Down\n\
         Previous Tab\tCtrl+Page Up\n\
         Scroll Page Up\tShift+Page Up\n\
         Scroll Page Down\tShift+Page Down",
    ));
    list.set_margin_top(12);
    list.set_margin_bottom(12);
    list.set_margin_start(12);
    list.set_margin_end(12);
    list.set_xalign(0.0);

    dialog.set_child(Some(&list));
    dialog.present();
}
