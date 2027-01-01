use std::cell::RefCell;
use std::rc::Rc;

use gtk4::gdk::ModifierType;
use gtk4::prelude::*;
use gtk4::glib::Propagation;
use gtk4::{Box as GtkBox, Button, Entry, EventControllerKey, Label, Orientation, Revealer};

pub struct SearchBar {
    revealer: Revealer,
    entry: Entry,
    match_count: Label,
    on_changed: Rc<RefCell<Option<Box<dyn Fn(&str)>>>>,
    on_next: Rc<RefCell<Option<Box<dyn Fn()>>>>,
    on_previous: Rc<RefCell<Option<Box<dyn Fn()>>>>,
    on_close: Rc<RefCell<Option<Box<dyn Fn()>>>>,
}

impl SearchBar {
    pub fn new() -> Self {
        let match_count = Label::new(None);
        match_count.set_margin_start(8);
        match_count.set_margin_end(8);

        let entry = Entry::new();
        entry.set_placeholder_text(Some("Search..."));
        entry.set_width_chars(32);

        let up_btn = Button::with_label("▲");
        up_btn.set_tooltip_text(Some("Previous match"));

        let down_btn = Button::with_label("▼");
        down_btn.set_tooltip_text(Some("Next match"));

        let close_btn = Button::with_label("✕");
        close_btn.set_tooltip_text(Some("Close search"));

        let hbox = GtkBox::new(Orientation::Horizontal, 4);
        hbox.set_margin_start(8);
        hbox.set_margin_end(8);
        hbox.set_margin_top(4);
        hbox.set_margin_bottom(4);
        hbox.append(&entry);
        hbox.append(&match_count);
        hbox.append(&up_btn);
        hbox.append(&down_btn);
        hbox.append(&close_btn);

        let revealer = Revealer::new();
        revealer.set_child(Some(&hbox));
        revealer.set_transition_type(gtk4::RevealerTransitionType::SlideDown);
        revealer.set_reveal_child(false);

        let search = SearchBar {
            revealer,
            entry,
            match_count,
            on_changed: Rc::new(RefCell::new(None)),
            on_next: Rc::new(RefCell::new(None)),
            on_previous: Rc::new(RefCell::new(None)),
            on_close: Rc::new(RefCell::new(None)),
        };

        search.connect_signals(up_btn, down_btn, close_btn);

        // Why focus on child-revealed: grab_focus() during the slide-down
        // transition is accepted but immediately lost because the entry is not
        // mapped yet. Once the revealer reports the child revealed, the entry
        // can actually take keyboard focus.
        let entry = search.entry.clone();
        search.revealer.connect_child_revealed_notify(move |revealer| {
            if revealer.is_child_revealed() {
                entry.grab_focus();
            }
        });

        search
    }

    fn connect_signals(&self, up_btn: Button, down_btn: Button, close_btn: Button) {
        let on_changed = self.on_changed.clone();
        self.entry.connect_changed(move |entry| {
            if let Some(cb) = on_changed.borrow().as_ref() {
                cb(entry.text().as_str());
            }
        });

        // Enter = next match, Shift+Enter = previous match, Escape = close.
        let on_next = self.on_next.clone();
        let on_previous = self.on_previous.clone();
        let on_close = self.on_close.clone();
        let revealer = self.revealer.clone();
        let controller = EventControllerKey::new();
        controller.set_propagation_phase(gtk4::PropagationPhase::Capture);
        controller.connect_key_pressed(move |_controller, key, _keycode, modifiers| {
            let shift = modifiers.contains(ModifierType::SHIFT_MASK);
            match key {
                gtk4::gdk::Key::Escape => {
                    revealer.set_reveal_child(false);
                    if let Some(cb) = on_close.borrow().as_ref() {
                        cb();
                    }
                    Propagation::Stop
                },
                gtk4::gdk::Key::Return | gtk4::gdk::Key::KP_Enter => {
                    let cb = if shift { &on_previous } else { &on_next };
                    if let Some(cb) = cb.borrow().as_ref() {
                        cb();
                    }
                    Propagation::Stop
                },
                _ => Propagation::Proceed,
            }
        });
        self.entry.add_controller(controller);

        self.entry.connect_activate({
            let on_next = self.on_next.clone();
            move |_| {
                if let Some(cb) = on_next.borrow().as_ref() {
                    cb();
                }
            }
        });

        up_btn.connect_clicked({
            let on_previous = self.on_previous.clone();
            move |_| {
                if let Some(cb) = on_previous.borrow().as_ref() {
                    cb();
                }
            }
        });

        down_btn.connect_clicked({
            let on_next = self.on_next.clone();
            move |_| {
                if let Some(cb) = on_next.borrow().as_ref() {
                    cb();
                }
            }
        });

        close_btn.connect_clicked({
            let revealer = self.revealer.clone();
            let on_close = self.on_close.clone();
            move |_| {
                revealer.set_reveal_child(false);
                if let Some(cb) = on_close.borrow().as_ref() {
                    cb();
                }
            }
        });
    }

    pub fn widget(&self) -> &Revealer {
        &self.revealer
    }

    /// Whether the search entry currently owns keyboard focus.
    ///
    /// Why not `has_focus`/`is_focus`: in GTK4 the Entry delegates focus to its
    /// internal GtkText child, so both return false while the user is actually
    /// typing in it. Ask the toplevel for the focus widget instead and check
    /// that it is the entry or inside it.
    pub fn entry_has_focus(&self) -> bool {
        // A hidden entry can keep the focus widget pointer; it must not
        // swallow terminal input after the bar is closed.
        if !self.revealer.reveals_child() || !self.entry.is_mapped() {
            return false;
        }
        let Some(root) = self.entry.root() else { return false };
        let Some(focus) = root.focus() else { return false };
        focus == self.entry.clone().upcast::<gtk4::Widget>()
            || focus.is_ancestor(&self.entry)
    }

    pub fn is_visible(&self) -> bool {
        self.revealer.reveals_child()
    }

    pub fn toggle(&self) {
        let visible = self.revealer.reveals_child();
        self.show(!visible);
    }

    pub fn show(&self, show: bool) {
        self.revealer.set_reveal_child(show);
        if show {
            // Why: re-opening the bar after editing should re-run the existing
            // query instead of leaving stale highlights on the terminal.
            if let Some(cb) = self.on_changed.borrow().as_ref() {
                cb(self.entry.text().as_str());
            }
        }
    }

    pub fn connect_changed<F: Fn(&str) + 'static>(&self, f: F) {
        *self.on_changed.borrow_mut() = Some(Box::new(f));
    }

    pub fn connect_next<F: Fn() + 'static>(&self, f: F) {
        *self.on_next.borrow_mut() = Some(Box::new(f));
    }

    pub fn connect_previous<F: Fn() + 'static>(&self, f: F) {
        *self.on_previous.borrow_mut() = Some(Box::new(f));
    }

    pub fn connect_close<F: Fn() + 'static>(&self, f: F) {
        *self.on_close.borrow_mut() = Some(Box::new(f));
    }

    pub fn set_status(&self, text: &str) {
        self.match_count.set_text(text);
    }

    pub fn clear_match_count(&self) {
        self.match_count.set_text("");
    }

}
