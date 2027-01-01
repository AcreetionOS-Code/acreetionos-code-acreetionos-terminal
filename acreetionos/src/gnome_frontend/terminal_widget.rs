use std::cell::{Cell, RefCell};
use std::ffi::CStr;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use crossfont::{Rasterize, Rasterizer, Size as FontSize};
use gtk4::gdk::{Clipboard, Key, ModifierType};
use gtk4::glib::{self, ControlFlow, Propagation};
use gtk4::prelude::*;
use gtk4::{
    Adjustment, Box as GtkBox, Button, EventControllerKey, EventControllerMotion,
    EventControllerScroll, EventControllerScrollFlags, GLArea, GestureClick, Orientation,
    Popover, Scrollbar, Widget,
};
use acreetionos_terminal::event::Event as TerminalEvent;
use acreetionos_terminal::event_loop::{EventLoop as PtyEventLoop, EventLoopSender, Msg};
use acreetionos_terminal::grid::{Dimensions, Scroll};
use acreetionos_terminal::index::{Column, Direction, Point, Side};
use acreetionos_terminal::selection::{Selection, SelectionType};
use acreetionos_terminal::sync::FairMutex;
use acreetionos_terminal::term::cell::Flags;
use acreetionos_terminal::term::search::RegexSearch;
use acreetionos_terminal::term::{self, Term, TermMode};
use acreetionos_terminal::tty;
use acreetionos_terminal::vte::ansi::{Color, CursorShape, NamedColor};

use crate::config::UiConfig;
use crate::display::SizeInfo;
use crate::display::color::{CellRgb, List, Rgb};
use crate::display::content::{RenderableCell, RenderableCursor};
use crate::display::cursor::IntoRects;
use crate::gnome_frontend::keys;
use crate::gnome_frontend::search::SearchBar;
use crate::renderer::{GlyphCache, Renderer};

/// How often the main loop drains terminal events from the PTY thread.
///
/// Why a timer instead of a wakeup handle: GTK objects are not `Send`, so the
/// PTY thread cannot touch the `GLArea` directly. A 16 ms drain keeps input
/// latency under one frame and costs one cheap `try_recv` when idle. The
/// source is tied to a weak widget reference and stops itself when the tab is
/// closed.
const EVENT_DRAIN_INTERVAL: Duration = Duration::from_millis(16);

/// Zoom step in points, matching the feel of MATE Terminal's Ctrl+plus/minus.
const FONT_SIZE_STEP: f32 = 1.0;

#[derive(Clone)]
struct GtkEventProxy {
    tx: Sender<TerminalEvent>,
}

impl acreetionos_terminal::event::EventListener for GtkEventProxy {
    fn send_event(&self, event: TerminalEvent) {
        // Why ignore the send error: a closed channel only means the widget
        // (and its PTY) is gone, which is not something the event loop needs
        // to hear about.
        let _ = self.tx.send(event);
    }
}

struct GtkTerminalState {
    renderer: Renderer,
    glyph_cache: GlyphCache,
    size_info: SizeInfo,
    font_size: FontSize,
    colors: List,
}

struct WidgetSearch {
    query: String,
    regex: Option<RegexSearch>,
    focused: Option<(Point, Point)>,
}

impl WidgetSearch {
    fn new() -> Self {
        Self { query: String::new(), regex: None, focused: None }
    }
}

pub struct TerminalWidget {
    root: GtkBox,
    gl_area: GLArea,
    terminal: Arc<FairMutex<Term<GtkEventProxy>>>,
    sender: Option<EventLoopSender>,
    search_bar: Rc<SearchBar>,
    state: Rc<RefCell<Option<GtkTerminalState>>>,
    config: Rc<UiConfig>,
    font_size: Rc<Cell<f32>>,
    adjustment: Adjustment,
    search: Rc<RefCell<WidgetSearch>>,
    on_title: Rc<RefCell<Option<Box<dyn Fn(&str)>>>>,
    on_close: Rc<RefCell<Option<Box<dyn Fn()>>>>,
}

impl TerminalWidget {
    pub fn new(config: Rc<UiConfig>) -> Rc<Self> {
        let gl_area = GLArea::new();
        gl_area.set_required_version(3, 3);
        gl_area.set_auto_render(true);
        gl_area.set_has_depth_buffer(false);
        gl_area.set_has_stencil_buffer(false);
        gl_area.set_focusable(true);
        gl_area.set_can_focus(true);
        gl_area.set_hexpand(true);
        gl_area.set_vexpand(true);
        gl_area.grab_focus();

        let search_bar = Rc::new(SearchBar::new());

        let adjustment = Adjustment::new(0.0, 0.0, 1.0, 1.0, 1.0, 1.0);
        let scrollbar = Scrollbar::new(Orientation::Vertical, Some(&adjustment));
        scrollbar.set_vexpand(true);

        let viewport_box = GtkBox::new(Orientation::Horizontal, 0);
        viewport_box.append(&gl_area);
        viewport_box.append(&scrollbar);

        let root = GtkBox::new(Orientation::Vertical, 0);
        root.append(search_bar.widget());
        root.append(&viewport_box);
        root.set_hexpand(true);
        root.set_vexpand(true);

        let size_info = SizeInfo::new(800.0, 600.0, 10.0, 20.0, 2.0, 2.0, false);

        let (tx, rx) = channel::<TerminalEvent>();
        let event_proxy = GtkEventProxy { tx };

        let terminal = Arc::new(FairMutex::new(Term::new(
            config.term_options(),
            &size_info,
            event_proxy.clone(),
        )));

        let pty_config = config.pty_config();
        let window_id: u64 = 0;
        let sender = match tty::new(&pty_config, size_info.into(), window_id.into()) {
            Ok(pty) => {
                match PtyEventLoop::new(
                    Arc::clone(&terminal),
                    event_proxy,
                    pty,
                    pty_config.drain_on_exit,
                    config.debug.ref_test,
                ) {
                    Ok(loop_) => {
                        let tx = loop_.channel();
                        let _thread = loop_.spawn();
                        Some(tx)
                    },
                    Err(err) => {
                        log::error!("Failed to create PTY event loop: {err}");
                        None
                    },
                }
            },
            Err(err) => {
                log::error!("Failed to create PTY: {err}");
                None
            },
        };

        let font_size = Rc::new(Cell::new(config.font.size().as_pt()));

        let widget = Rc::new(TerminalWidget {
            root,
            gl_area,
            terminal,
            sender,
            search_bar,
            state: Rc::new(RefCell::new(None)),
            config,
            font_size,
            adjustment,
            search: Rc::new(RefCell::new(WidgetSearch::new())),
            on_title: Rc::new(RefCell::new(None)),
            on_close: Rc::new(RefCell::new(None)),
        });

        widget.connect_signals();
        widget.connect_search_bar();
        widget.connect_scrollbar();
        widget.start_event_pump(rx);

        widget
    }

    pub fn widget(&self) -> Widget {
        self.root.clone().upcast::<Widget>()
    }

    pub fn connect_title<F: Fn(&str) + 'static>(&self, f: F) {
        *self.on_title.borrow_mut() = Some(Box::new(f));
    }

    pub fn connect_close<F: Fn() + 'static>(&self, f: F) {
        *self.on_close.borrow_mut() = Some(Box::new(f));
    }

    pub fn grab_focus(&self) {
        self.focus_terminal();
    }

    fn focus_terminal(&self) {
        if let Some(root) = self.gl_area.root() {
            root.set_focus(Some(&self.gl_area));
        }
        self.gl_area.grab_focus();
    }

    pub fn toggle_search(&self) {
        self.search_bar.toggle();
        if !self.search_bar.is_visible() {
            self.clear_search();
        }
    }

    /// Jump to the next match for the current search query (F3).
    pub fn search_next(&self) {
        if !self.search_bar.is_visible() {
            self.search_bar.show(true);
        }
        self.search_step(Direction::Right, false);
    }

    /// Jump to the previous match for the current search query (Shift+F3).
    pub fn search_previous(&self) {
        if !self.search_bar.is_visible() {
            self.search_bar.show(true);
        }
        self.search_step(Direction::Left, false);
    }

    /// Copy the current selection to the clipboard (or primary selection).
    pub fn copy_selection(&self, primary: bool) {
        let text = self.terminal.lock().selection_to_string();
        let Some(text) = text.filter(|text| !text.is_empty()) else { return };
        if let Some(clipboard) = clipboard_for(&self.gl_area, primary) {
            clipboard.set_text(&text);
        }
    }

    /// Copy the current selection to the clipboard and primary selection the
    /// way X11/MATE Terminal does when the mouse is released.
    fn copy_on_select(&self) {
        self.copy_selection(true);
        if self.config.selection.save_to_clipboard {
            self.copy_selection(false);
        }
    }

    pub fn paste_clipboard(&self, primary: bool) {
        let Some(clipboard) = clipboard_for(&self.gl_area, primary) else { return };
        let sender = self.sender.clone();
        let terminal = self.terminal.clone();
        clipboard.read_text_async(None::<&gtk4::gio::Cancellable>, move |res| {
            let text = match res {
                Ok(Some(text)) => text.to_string(),
                _ => return,
            };
            paste_text(&sender, &terminal, &text);
        });
    }

    /// Select the whole scrollback buffer, like MATE Terminal's Select All.
    pub fn select_all(&self) {
        let mut term = self.terminal.lock();
        let start = Point::new(term.topmost_line(), Column(0));
        let end = Point::new(term.bottommost_line(), term.last_column());
        let mut selection = Selection::new(SelectionType::Simple, start, Side::Left);
        selection.update(end, Side::Right);
        selection.include_all();
        term.selection = Some(selection);
        drop(term);
        self.queue_render();
    }

    pub fn clear_selection(&self) {
        let mut term = self.terminal.lock();
        term.selection = None;
        drop(term);
        self.queue_render();
    }

    pub fn zoom_in(&self) {
        self.set_font_size(self.font_size.get() + FONT_SIZE_STEP);
    }

    pub fn zoom_out(&self) {
        self.set_font_size(self.font_size.get() - FONT_SIZE_STEP);
    }

    pub fn zoom_reset(&self) {
        self.set_font_size(self.config.font.size().as_pt());
    }

    fn set_font_size(&self, size: f32) {
        let size = size.clamp(4.0, 200.0);
        if (size - self.font_size.get()).abs() < f32::EPSILON {
            return;
        }
        self.font_size.set(size);
        self.apply_font_size();
    }

    fn scroll(&self, scroll: Scroll) {
        {
            let mut term = self.terminal.lock();
            term.scroll_display(scroll);
        }
        self.queue_render();
    }

    pub fn reset_terminal(&self) {
        {
            let mut term = self.terminal.lock();
            term.reset_terminal();
        }
        self.sync_scrollbar();
        self.queue_render();
    }

    pub fn reset_and_clear(&self) {
        {
            let mut term = self.terminal.lock();
            term.reset_terminal_and_clear();
        }
        self.sync_scrollbar();
        self.queue_render();
    }

    pub fn send_input(&self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        // Typing cancels selection and jumps back to the live screen, the same
        // way MATE Terminal and the winit frontend behave.
        {
            let mut term = self.terminal.lock();
            term.selection = None;
            if term.grid().display_offset() != 0 {
                term.scroll_display(Scroll::Bottom);
            }
        }
        if let Some(sender) = &self.sender {
            let _ = sender.send(Msg::Input(bytes.into()));
        }
    }

    fn queue_render(&self) {
        self.gl_area.queue_render();
    }

    fn sync_scrollbar(&self) {
        let (history, offset, screen_lines) = {
            let term = self.terminal.lock();
            let screen_lines = self
                .state
                .borrow()
                .as_ref()
                .map_or(24, |state| state.size_info.screen_lines());
            (term.history_size(), term.grid().display_offset(), screen_lines)
        };
        let upper = (history + screen_lines).max(1) as f64;
        let value = (history as f64) - (offset as f64);
        self.adjustment.configure(
            value,
            0.0,
            upper,
            1.0,
            screen_lines as f64,
            screen_lines as f64,
        );
    }

    fn connect_signals(self: &Rc<Self>) {
        let config = self.config.clone();
        let state = self.state.clone();
        let weak = Rc::downgrade(self);

        self.gl_area.connect_realize(move |gl_area| {
            let Some(this) = weak.upgrade() else { return };
            gl_area.make_current();

            let scale_factor = gl_area.scale_factor() as f32;
            let glyph_cache = match make_glyph_cache(&config, this.font_size.get(), scale_factor) {
                Ok(cache) => cache,
                Err(err) => {
                    log::error!("Failed to create glyph cache: {err}");
                    return;
                },
            };

            let size_info = compute_size_info(gl_area, &config, &glyph_cache);

            let load_fn = |sym: &CStr| -> *const std::ffi::c_void { load_gl_symbol(sym) };

            let renderer = match Renderer::new(&load_fn, config.debug.renderer, false) {
                Ok(renderer) => renderer,
                Err(err) => {
                    log::error!("Failed to create renderer: {err}");
                    return;
                },
            };

            renderer.resize(&size_info);
            renderer.clear(config.colors.primary.background, config.window_opacity());

            *state.borrow_mut() = Some(GtkTerminalState {
                renderer,
                glyph_cache,
                size_info,
                font_size: FontSize::new(this.font_size.get()).scale(scale_factor),
                colors: List::from(&config.colors),
            });

            this.apply_size(&size_info);
            this.sync_scrollbar();
            this.queue_render();
        });

        // Resize the grid and the PTY when the widget changes size.
        let weak_resize = Rc::downgrade(self);
        let state_resize = self.state.clone();
        let config_resize = self.config.clone();
        self.gl_area.connect_resize(move |gl_area, width, height| {
            let Some(this) = weak_resize.upgrade() else { return };
            let mut guard = state_resize.borrow_mut();
            let Some(gtk_state) = guard.as_mut() else { return };

            let scale_factor = gl_area.scale_factor() as f32;
            let padding = config_resize.window.padding(scale_factor);
            let metrics = gtk_state.glyph_cache.font_metrics();
            let size_info = SizeInfo::new(
                width as f32,
                height as f32,
                metrics.average_advance as f32,
                metrics.line_height as f32,
                padding.0,
                padding.1,
                false,
            );

            gtk_state.size_info = size_info;
            drop(guard);

            this.apply_size(&size_info);
            this.sync_scrollbar();
            this.queue_render();
        });

        // Draw: grid + selection + cursor.
        let weak_render = Rc::downgrade(self);
        let state_render = self.state.clone();
        let terminal_render = self.terminal.clone();
        let config_render = self.config.clone();
        self.gl_area.connect_render(move |_gl_area, _context| {
            let Some(this) = weak_render.upgrade() else { return Propagation::Proceed };

            let mut guard = state_render.borrow_mut();
            let Some(gtk_state) = guard.as_mut() else { return Propagation::Proceed };

            let term = terminal_render.lock();
            let grid = term.grid();
            let display_offset = grid.display_offset();
            let screen_lines = gtk_state.size_info.screen_lines();
            let selection = term.selection.as_ref().and_then(|s| s.to_range(&term));
            let cursor_point = term.grid().cursor.point;
            let cursor_shape = if term.mode().contains(TermMode::SHOW_CURSOR) {
                term.cursor_style().shape
            } else {
                CursorShape::Hidden
            };
            let cursor_vp = term::point_to_viewport(display_offset, cursor_point)
                .filter(|point| point.line < screen_lines);
            let history_size = term.history_size();

            let colors = &gtk_state.colors;
            let opacity = config_render.window_opacity();
            let config = &config_render;

            // Why resize here: the GL context is guaranteed current inside the
            // render signal, and the viewport/projection must follow the new
            // size before drawing.
            gtk_state.renderer.resize(&gtk_state.size_info);
            gtk_state.renderer.clear(colors[NamedColor::Background], opacity);

            let mut cells: Vec<RenderableCell> = Vec::with_capacity(screen_lines * grid.columns());

            {
            let content = term.renderable_content();
            for indexed in content.display_iter {
                let point = indexed.point;
                let cell = indexed.cell;
                let Some(vp) = term::point_to_viewport(display_offset, point) else { continue };
                if vp.line >= screen_lines {
                    continue;
                }

                // Wide character spacers are drawn by the leading cell.
                if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    continue;
                }

                let mut fg = cell_color_to_rgb(colors, cell.fg, cell.flags);
                let mut bg = cell_color_to_rgb(colors, cell.bg, cell.flags);
                if cell.flags.contains(Flags::INVERSE) {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if cell.flags.contains(Flags::HIDDEN) {
                    fg = bg;
                }

                let is_selected = selection.is_some_and(|range| range.contains(point));
                let is_cursor = cursor_vp == Some(vp);
                let block_cursor = is_cursor && cursor_shape == CursorShape::Block;

                let mut bg_alpha = if cell.bg == Color::Named(NamedColor::Background)
                    && !cell.flags.contains(Flags::INVERSE)
                {
                    opacity
                } else {
                    1.0
                };

                if is_selected {
                    apply_cell_rgb(
                        &mut fg,
                        &mut bg,
                        &mut bg_alpha,
                        config.colors.selection.foreground,
                        config.colors.selection.background,
                    );
                }

                if block_cursor {
                    // A block cursor is drawn as an inverted cell, like the
                    // winit frontend does.
                    let cursor_color =
                        config.colors.cursor.background.color(fg, bg);
                    let text_color = config.colors.cursor.foreground.color(fg, bg);
                    fg = text_color;
                    bg = cursor_color;
                    bg_alpha = 1.0;
                }

                if cell.c == ' '
                    && cell.flags.is_empty()
                    && !is_selected
                    && !block_cursor
                {
                    continue;
                }

                cells.push(RenderableCell {
                    flags: cell.flags,
                    character: cell.c,
                    bg_alpha,
                    point: vp,
                    fg,
                    bg,
                    underline: fg,
                    extra: None,
                });
            }
            }

            let metrics = gtk_state.glyph_cache.font_metrics();
            gtk_state.renderer.draw_cells(
                &gtk_state.size_info,
                &mut gtk_state.glyph_cache,
                cells.into_iter(),
            );

            // Beam/underline/hollow cursors are rectangles on top of the grid.
            if let (Some(cursor_vp), shape) = (cursor_vp, cursor_shape) {
                if shape != CursorShape::Hidden && shape != CursorShape::Block {
                    let cursor_color = config
                        .colors
                        .cursor
                        .background
                        .color(config.colors.primary.foreground, config.colors.primary.background);
                    let cursor =
                        RenderableCursor::new(cursor_vp, shape, cursor_color, NonZeroU32::new(1).unwrap());
                    let rects: Vec<_> = cursor
                        .rects(&gtk_state.size_info, config.cursor.thickness())
                        .collect();
                    gtk_state.renderer.draw_rects(&gtk_state.size_info, &metrics, rects);
                }
            }

            gtk_state.renderer.finish();
            drop(term);

            this.update_scrollbar_values(history_size, display_offset, screen_lines);
            drop(guard);

            // Why Stop: returning Proceed (FALSE) lets GtkGLArea run its
            // default handler, which clears the framebuffer after we drew.
            Propagation::Stop
        });

        self.connect_keyboard();
    }

    fn connect_keyboard(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        // Why the toplevel window and capture phase: a key event goes to the
        // focused widget, which may not be the GLArea (e.g. tab bar or nothing
        // at all before the first click). Capturing on the window means typing
        // always reaches the visible terminal; inactive tabs check
        // `gl_area.is_mapped()` and stay out of the way.
        let controller = EventControllerKey::new();
        controller.set_propagation_phase(gtk4::PropagationPhase::Capture);
        controller.connect_key_pressed(move |_controller, key, _keycode, modifiers| {
            let Some(this) = weak.upgrade() else { return Propagation::Proceed };
            if !this.gl_area.is_mapped() || this.search_bar.entry_has_focus() {
                return Propagation::Proceed;
            }
            this.handle_key(key, modifiers)
        });

        // The tab widget is not in the window hierarchy yet while
        // `TerminalWidget::new` runs, so wait until it is mapped to find the
        // toplevel. The installed flag keeps repeated map/unmap (tab switches)
        // from stacking controllers on the window.
        let installed = Rc::new(Cell::new(false));
        let controller_for_map = controller.clone();
        let installed_for_map = installed.clone();
        self.root.connect_map(move |widget| {
            if installed_for_map.replace(true) {
                return;
            }
            if let Some(toplevel) =
                widget.root().and_then(|root| root.downcast::<gtk4::Window>().ok())
            {
                toplevel.add_controller(controller_for_map.clone());
            } else {
                installed_for_map.set(false);
            }
        });

        // Focus the terminal as soon as it is mapped; the tab is added before
        // the window is realized, so the early grab_focus() would be a no-op.
        let area = self.gl_area.clone();
        self.gl_area.connect_map(move |_| {
            area.grab_focus();
        });

        self.connect_mouse();
        self.connect_wheel();
    }

    fn handle_key(&self, key: Key, modifiers: ModifierType) -> Propagation {
        // Window/menu shortcuts (copy, paste, tabs, zoom, search, ...) let the
        // application accelerators handle them in one place instead of
        // duplicating the bindings here.
        if keys::is_app_shortcut(key, modifiers) {
            return Propagation::Proceed;
        }

        let shift = modifiers.contains(ModifierType::SHIFT_MASK);
        let ctrl = modifiers.contains(ModifierType::CONTROL_MASK);
        let alt = modifiers.contains(ModifierType::ALT_MASK);
        if shift && !ctrl && !alt {
            let scroll = match key {
                Key::Page_Up => Some(Scroll::PageUp),
                Key::Page_Down => Some(Scroll::PageDown),
                Key::Home => Some(Scroll::Top),
                Key::End => Some(Scroll::Bottom),
                _ => None,
            };
            if let Some(scroll) = scroll {
                self.scroll(scroll);
                return Propagation::Stop;
            }
        }

        let mode = *self.terminal.lock().mode();
        let Some(bytes) = keys::encode_key(key, modifiers, mode) else {
            return Propagation::Proceed;
        };
        self.send_input(bytes);
        Propagation::Stop
    }

    fn connect_mouse(self: &Rc<Self>) {
        let dragging = Rc::new(Cell::new(false));
        let dragging_press = dragging.clone();

        let click = GestureClick::new();
        click.set_button(0); // all buttons; we dispatch on current_button()
        click.set_propagation_phase(gtk4::PropagationPhase::Bubble);

        // Context menu is built once and pops up at the click point.
        let menu = build_context_menu(self);
        let menu_for_click = menu.clone();
        let weak_menu = Rc::downgrade(self);

        click.connect_pressed(move |gesture, n_press, x, y| {
            let Some(this) = weak_menu.upgrade() else { return };
            this.gl_area.grab_focus();
            let button = gesture.current_button();

            match button {
                1 => {
                    let ctrl = gesture
                        .current_event_state()
                        .contains(ModifierType::CONTROL_MASK);
                    let selection_type = match n_press {
                        2 => SelectionType::Semantic,
                        3 => SelectionType::Lines,
                        _ if ctrl => SelectionType::Block,
                        _ => SelectionType::Simple,
                    };
                    if let Some((point, side)) = this.point_at(x, y) {
                        let mut term = this.terminal.lock();
                        term.selection =
                            Some(Selection::new(selection_type, point, side));
                        drop(term);
                        dragging_press.set(true);
                        this.queue_render();
                    }
                },
                2 => {
                    // Middle click pastes the primary selection, like MATE.
                    this.paste_clipboard(true);
                },
                3 => {
                    let rect = gtk4::gdk::Rectangle::new(x as i32, y as i32, 1, 1);
                    menu_for_click.set_pointing_to(Some(&rect));
                    menu_for_click.popup();
                },
                _ => {},
            }
        });

        let weak_release = Rc::downgrade(self);
        let dragging_release = dragging.clone();
        click.connect_released(move |gesture, _n_press, _x, _y| {
            if gesture.current_button() != 1 {
                return;
            }
            dragging_release.set(false);
            let Some(this) = weak_release.upgrade() else { return };
            // Copy on release rather than during the drag to avoid flooding
            // the display server with selection owner changes.
            this.copy_on_select();
        });

        self.gl_area.add_controller(click);

        let motion = EventControllerMotion::new();
        let weak_motion = Rc::downgrade(self);
        let dragging_motion = dragging.clone();
        motion.connect_motion(move |_controller, x, y| {
            if !dragging_motion.get() {
                return;
            }
            let Some(this) = weak_motion.upgrade() else { return };
            if let Some((point, side)) = this.point_at(x, y) {
                let mut term = this.terminal.lock();
                if let Some(selection) = term.selection.as_mut() {
                    selection.update(point, side);
                }
                drop(term);
                this.queue_render();
            }
        });
        self.gl_area.add_controller(motion);
    }

    fn connect_wheel(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let scroll = EventControllerScroll::new(
            EventControllerScrollFlags::VERTICAL | EventControllerScrollFlags::DISCRETE,
        );
        scroll.connect_scroll(move |_controller, _dx, dy| {
            let Some(this) = weak.upgrade() else { return Propagation::Proceed };
            let multiplier = f64::from(this.config.scrolling.multiplier);
            // Why negative: GTK reports positive delta for scrolling down, while
            // Scroll::Delta is positive towards the scrollback.
            let lines = -(dy * multiplier).round() as i32;
            if lines != 0 {
                this.scroll(Scroll::Delta(lines));
            }
            Propagation::Stop
        });
        self.gl_area.add_controller(scroll);
    }

    fn connect_search_bar(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.search_bar.connect_changed(move |query| {
            if let Some(this) = weak.upgrade() {
                this.search_refresh(query);
            }
        });

        let weak = Rc::downgrade(self);
        self.search_bar.connect_next(move || {
            if let Some(this) = weak.upgrade() {
                this.search_step(Direction::Right, false);
            }
        });

        let weak = Rc::downgrade(self);
        self.search_bar.connect_previous(move || {
            if let Some(this) = weak.upgrade() {
                this.search_step(Direction::Left, false);
            }
        });

        let weak = Rc::downgrade(self);
        self.search_bar.connect_close(move || {
            if let Some(this) = weak.upgrade() {
                this.clear_search();
                this.focus_terminal();
            }
        });
    }

    fn connect_scrollbar(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.adjustment.connect_value_changed(move |adjustment| {
            let Some(this) = weak.upgrade() else { return };
            let (history, current) = {
                let term = this.terminal.lock();
                (term.history_size(), term.grid().display_offset())
            };
            let target =
                (history as f64 - adjustment.value()).round().clamp(0.0, history as f64) as i32;
            let delta = target - current as i32;
            if delta != 0 {
                {
                    let mut term = this.terminal.lock();
                    term.scroll_display(Scroll::Delta(delta));
                }
                this.queue_render();
            }
        });
    }

    fn start_event_pump(self: &Rc<Self>, receiver: Receiver<TerminalEvent>) {
        let receiver = Rc::new(RefCell::new(receiver));
        let weak = Rc::downgrade(self);

        glib::timeout_add_local(EVENT_DRAIN_INTERVAL, move || {
            let Some(this) = weak.upgrade() else { return ControlFlow::Break };

            loop {
                let next = receiver.borrow_mut().try_recv();
                let Ok(event) = next else { break };
                this.handle_terminal_event(event);
            }

            ControlFlow::Continue
        });
    }

    fn handle_terminal_event(self: &Rc<Self>, event: TerminalEvent) {
        match event {
            TerminalEvent::Wakeup | TerminalEvent::CursorBlinkingChange
            | TerminalEvent::MouseCursorDirty => self.queue_render(),
            TerminalEvent::Title(title) => {
                if let Some(cb) = self.on_title.borrow().as_ref() {
                    cb(&title);
                }
            },
            TerminalEvent::ResetTitle => {
                if let Some(cb) = self.on_title.borrow().as_ref() {
                    cb("Acreetion Terminal");
                }
            },
            TerminalEvent::ClipboardStore(ty, text) => {
                let primary = ty == term::ClipboardType::Selection;
                if let Some(clipboard) = clipboard_for(&self.gl_area, primary) {
                    clipboard.set_text(&text);
                }
            },
            TerminalEvent::ClipboardLoad(ty, formatter) => {
                let primary = ty == term::ClipboardType::Selection;
                let Some(clipboard) = clipboard_for(&self.gl_area, primary) else { return };
                let sender = self.sender.clone();
                clipboard.read_text_async(None::<&gtk4::gio::Cancellable>, move |res| {
                    let text = res.ok().flatten().map(|text| text.to_string()).unwrap_or_default();
                    let payload = formatter(&text);
                    if let Some(sender) = sender {
                        let _ = sender.send(Msg::Input(payload.into_bytes().into()));
                    }
                });
            },
            TerminalEvent::PtyWrite(text) => {
                if let Some(sender) = &self.sender {
                    let _ = sender.send(Msg::Input(text.into_bytes().into()));
                }
            },
            TerminalEvent::ColorRequest(index, formatter) => {
                let default_colors = List::from(&self.config.colors);
                let color = {
                    let term = self.terminal.lock();
                    match term.colors()[index] {
                        Some(color) => color,
                        // A cursor color request without an override can be ignored.
                        None if index == NamedColor::Cursor as usize => return,
                        None => default_colors[index].0,
                    }
                };
                if let Some(sender) = &self.sender {
                    let text = formatter(color);
                    let _ = sender.send(Msg::Input(text.into_bytes().into()));
                }
            },
            TerminalEvent::TextAreaSizeRequest(formatter) => {
                let size_info = self
                    .state
                    .borrow()
                    .as_ref()
                    .map(|state| state.size_info)
                    .unwrap_or_else(|| {
                        SizeInfo::new(800.0, 600.0, 10.0, 20.0, 2.0, 2.0, false)
                    });
                if let Some(sender) = &self.sender {
                    let text = formatter(size_info.into());
                    let _ = sender.send(Msg::Input(text.into_bytes().into()));
                }
            },
            TerminalEvent::Bell => self.gl_area.error_bell(),
            TerminalEvent::Exit => self.close_requested(),
            TerminalEvent::ChildExit(_) => self.close_requested(),
        }
    }

    fn close_requested(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        // Why defer: this can run inside a GL/PTY callback; removing the tab
        // from inside the handler would tear down the widget mid-dispatch.
        glib::idle_add_local_once(move || {
            if let Some(this) = weak.upgrade() {
                if let Some(cb) = this.on_close.borrow().as_ref() {
                    cb();
                }
            }
        });
    }

    fn search_refresh(&self, query: &str) {
        let mut search = self.search.borrow_mut();
        search.query = query.to_string();
        search.focused = None;
        search.regex = if query.is_empty() { None } else { RegexSearch::new(query).ok() };
        let has_regex = search.regex.is_some();
        drop(search);

        if !has_regex {
            self.search_bar.set_status("");
            self.clear_selection();
            return;
        }
        self.search_step(Direction::Right, true);
    }

    fn search_step(&self, direction: Direction, reset: bool) {
        let mut search = self.search.borrow_mut();
        if search.regex.is_none() {
            self.search_bar.set_status("");
            return;
        }

        let focused = search.focused;
        let mut term = self.terminal.lock();
        let origin = match (reset, focused) {
            (false, Some((start, end))) => match direction {
                Direction::Right => Point::new(end.line, end.column),
                Direction::Left => Point::new(start.line, start.column),
            },
            _ => term.grid().cursor.point,
        };

        // Step past the current match so "next" always moves forward.
        let origin = if reset {
            origin
        } else {
            match direction {
                Direction::Right => {
                    origin.add(&*term, acreetionos_terminal::index::Boundary::None, 1)
                },
                Direction::Left => {
                    origin.sub(&*term, acreetionos_terminal::index::Boundary::None, 1)
                },
            }
        };

        let side = match direction {
            Direction::Right => Side::Left,
            Direction::Left => Side::Right,
        };

        let found = {
            let regex = search.regex.as_mut().unwrap();
            term.search_next(regex, origin, direction, side, None)
        };

        match found {
            Some(found) => {
                let start = *found.start();
                let end = *found.end();
                search.focused = Some((start, end));

                let mut selection = Selection::new(SelectionType::Simple, start, Side::Left);
                selection.update(end, Side::Right);
                selection.include_all();
                term.selection = Some(selection);
                term.scroll_to_point(start);
                drop(term);
                self.search_bar.set_status("match");
            },
            None => {
                search.focused = None;
                drop(term);
                self.search_bar.set_status("no match");
            },
        }
        drop(search);
        self.queue_render();
    }

    fn clear_search(&self) {
        let mut search = self.search.borrow_mut();
        search.focused = None;
        search.regex = None;
        search.query.clear();
        drop(search);
        self.search_bar.clear_match_count();
        self.clear_selection();
    }

    fn point_at(&self, x: f64, y: f64) -> Option<(Point, Side)> {
        let state = self.state.borrow();
        let size_info = &state.as_ref()?.size_info;
        let display_offset = self.terminal.lock().grid().display_offset();

        let x_px = x.max(0.0) as usize;
        let y_px = y.max(0.0) as usize;
        let cell_width = (size_info.cell_width() as usize).max(1);
        let cell_height = (size_info.cell_height() as usize).max(1);

        let column = x_px
            .saturating_sub(size_info.padding_x() as usize)
            / cell_width;
        let column = Column(column.min(size_info.columns().saturating_sub(1)));

        let line = y_px
            .saturating_sub(size_info.padding_y() as usize)
            / cell_height;
        let line = line.min(size_info.screen_lines().saturating_sub(1));

        let point =
            term::viewport_to_point(display_offset, Point::new(line, column));

        let cell_x = x_px.saturating_sub(size_info.padding_x() as usize) % cell_width;
        let side = if cell_x > (cell_width / 2) { Side::Right } else { Side::Left };

        Some((point, side))
    }

    fn update_scrollbar_values(&self, history: usize, offset: usize, screen_lines: usize) {
        let upper = (history + screen_lines).max(1) as f64;
        let value = (history as f64) - (offset as f64);
        self.adjustment.configure(
            value,
            0.0,
            upper,
            1.0,
            screen_lines as f64,
            screen_lines as f64,
        );
    }

    fn apply_size(&self, size_info: &SizeInfo) {
        {
            let mut term = self.terminal.lock();
            term.resize(*size_info);
        }
        if let Some(sender) = &self.sender {
            let _ = sender.send(Msg::Resize((*size_info).into()));
        }
    }

    fn apply_font_size(&self) {
        let scale_factor = self.gl_area.scale_factor() as f32;
        let glyph_cache = match make_glyph_cache(&self.config, self.font_size.get(), scale_factor) {
            Ok(cache) => cache,
            Err(err) => {
                log::error!("Failed to rebuild glyph cache: {err}");
                return;
            },
        };
        let size_info = compute_size_info(&self.gl_area, &self.config, &glyph_cache);

        // Same reason as connect_resize: renderer.resize touches GL state.
        self.gl_area.make_current();

        {
            let mut guard = self.state.borrow_mut();
            let Some(state) = guard.as_mut() else { return };
            state.glyph_cache = glyph_cache;
            state.font_size = FontSize::new(self.font_size.get()).scale(scale_factor);
            state.size_info = size_info;
            state.renderer.resize(&size_info);
        }

        self.apply_size(&size_info);
        self.sync_scrollbar();
        self.queue_render();
    }
}

/// Resolve an OpenGL symbol for the current GLArea context.
///
/// Why not plain `dlsym(RTLD_DEFAULT)`: modern GL entry points are not exported
/// from libGL.so, so on a GLX context only `glXGetProcAddressARB` finds them
/// (and on Wayland/EGL, `eglGetProcAddress`). Trying both then falling back to
/// `dlsym` works for every GTK4 GLArea backend; the old dlsym-only loader
/// panicked on the first real draw.
fn load_gl_symbol(sym: &CStr) -> *const std::ffi::c_void {
    unsafe {
        type GetProc = unsafe extern "C" fn(*const u8) -> *const std::ffi::c_void;

        for name in [c"eglGetProcAddress", c"glXGetProcAddressARB"] {
            let ptr = libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr());
            if ptr.is_null() {
                continue;
            }
            let get_proc: GetProc = std::mem::transmute(ptr);
            let addr = get_proc(sym.as_ptr().cast::<u8>());
            if !addr.is_null() {
                return addr;
            }
        }

        libc::dlsym(libc::RTLD_DEFAULT, sym.as_ptr())
    }
}

fn clipboard_for(widget: &impl IsA<Widget>, primary: bool) -> Option<Clipboard> {
    let display = widget.display();
    Some(if primary { display.primary_clipboard() } else { display.clipboard() })
}

fn make_glyph_cache(
    config: &UiConfig,
    font_size_pt: f32,
    scale_factor: f32,
) -> Result<GlyphCache, String> {
    let rasterizer = Rasterizer::new().map_err(|err| err.to_string())?;
    let font_size = FontSize::new(font_size_pt).scale(scale_factor);
    let font = config.font.clone().with_size(font_size);
    GlyphCache::new(rasterizer, &font).map_err(|err| err.to_string())
}

fn compute_size_info(gl_area: &GLArea, config: &UiConfig, glyph_cache: &GlyphCache) -> SizeInfo {
    let scale_factor = gl_area.scale_factor() as f32;
    let metrics = glyph_cache.font_metrics();
    let padding = config.window.padding(scale_factor);
    let alloc = gl_area.allocation();
    SizeInfo::new(
        alloc.width() as f32,
        alloc.height() as f32,
        metrics.average_advance as f32,
        metrics.line_height as f32,
        padding.0,
        padding.1,
        false,
    )
}

fn apply_cell_rgb(
    fg: &mut Rgb,
    bg: &mut Rgb,
    bg_alpha: &mut f32,
    config_fg: CellRgb,
    config_bg: CellRgb,
) {
    let old_fg = std::mem::replace(fg, config_fg.color(*fg, *bg));
    *bg = config_bg.color(old_fg, *bg);
    if config_bg != CellRgb::CellBackground {
        *bg_alpha = 1.0;
    }
}

fn paste_text(
    sender: &Option<EventLoopSender>,
    terminal: &Arc<FairMutex<Term<GtkEventProxy>>>,
    text: &str,
) {
    let Some(sender) = sender else { return };

    let bracketed = {
        let mut term = terminal.lock();
        let bracketed = term.mode().contains(TermMode::BRACKETED_PASTE);
        term.selection = None;
        if term.grid().display_offset() != 0 {
            term.scroll_display(Scroll::Bottom);
        }
        bracketed
    };

    let payload = if bracketed {
        // Strip escape and Ctrl+C so pasted text cannot terminate the
        // bracketed paste early, matching the winit frontend.
        let filtered = text.replace(['\x1b', '\x03'], "");
        let mut out = Vec::with_capacity(filtered.len() + 12);
        out.extend_from_slice(b"\x1b[200~");
        out.extend_from_slice(filtered.as_bytes());
        out.extend_from_slice(b"\x1b[201~");
        out
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    };

    let _ = sender.send(Msg::Input(payload.into()));
}

fn build_context_menu(self_: &Rc<TerminalWidget>) -> Popover {
    let popover = Popover::new();
    popover.set_parent(&self_.gl_area);
    popover.set_has_arrow(false);

    let box_ = GtkBox::new(Orientation::Vertical, 0);

    let copy = Button::with_label("Copy");
    {
        let weak = Rc::downgrade(self_);
        let popover = popover.clone();
        copy.connect_clicked(move |_| {
            if let Some(this) = weak.upgrade() {
                this.copy_selection(false);
            }
            popover.popdown();
        });
    }

    let paste = Button::with_label("Paste");
    {
        let weak = Rc::downgrade(self_);
        let popover = popover.clone();
        paste.connect_clicked(move |_| {
            if let Some(this) = weak.upgrade() {
                this.paste_clipboard(false);
            }
            popover.popdown();
        });
    }

    let select_all = Button::with_label("Select All");
    {
        let weak = Rc::downgrade(self_);
        let popover = popover.clone();
        select_all.connect_clicked(move |_| {
            if let Some(this) = weak.upgrade() {
                this.select_all();
            }
            popover.popdown();
        });
    }

    box_.append(&copy);
    box_.append(&paste);
    box_.append(&select_all);
    popover.set_child(Some(&box_));

    popover
}

fn cell_color_to_rgb(colors: &List, color: Color, flags: Flags) -> Rgb {
    match color {
        Color::Named(named) => {
            if flags.contains(Flags::DIM) && named == NamedColor::Foreground {
                colors[NamedColor::DimForeground]
            } else {
                colors[named]
            }
        },
        Color::Spec(rgb) => Rgb::new(rgb.r, rgb.g, rgb.b),
        Color::Indexed(idx) => colors[idx as usize],
    }
}

