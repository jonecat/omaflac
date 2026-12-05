use gtk::prelude::*;
use gtk::{Box, Label, Orientation};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone)]
pub struct ToastOverlay {
    container: Box,
    label: Label,
    dismiss_token: Rc<RefCell<u64>>,
}

impl ToastOverlay {
    pub fn new() -> Self {
        let container = Box::new(Orientation::Horizontal, 8);
        container.add_css_class("toast-pill");
        container.set_halign(gtk::Align::Center);
        container.set_valign(gtk::Align::Start);
        container.set_margin_top(14);
        container.set_can_target(false);
        container.set_visible(false);

        let label = Label::new(None);
        container.append(&label);

        Self {
            container,
            label,
            dismiss_token: Rc::new(RefCell::new(0)),
        }
    }

    pub fn widget(&self) -> &Box {
        &self.container
    }

    pub fn show(&self, text: &str) {
        self.label.set_text(text);
        self.container.set_visible(true);

        let mut token = self.dismiss_token.borrow_mut();
        *token += 1;
        let cur_token = *token;

        let container_weak = self.container.downgrade();
        let token_rc = Rc::clone(&self.dismiss_token);

        glib::timeout_add_local(Duration::from_millis(2500), move || {
            if *token_rc.borrow() == cur_token {
                if let Some(c) = container_weak.upgrade() {
                    c.set_visible(false);
                }
            }
            glib::ControlFlow::Break
        });
    }
}
