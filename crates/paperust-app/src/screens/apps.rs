//! The list of applications, from home: "Back", the applications of [`crate::apps::APPS`],
//! then the network services File transfer, Calibre Sync, LocalSend and Printer.

use std::rc::Rc;

use paperust_gfx::Renderer;
use paperust_hal::RefreshMode;
use paperust_platform::{Button, InputEvent};

use crate::ctx::Ctx;
use crate::error::AppError;
use crate::list::{ListState, Row};
use crate::screens::{Drawn, Event, Kind, Screen, Transition};
use crate::strings::Text;
use crate::transfer::{Service, Transfer};

/// Row of "File transfer" in the list of applications, after "Back" and the applications.
pub(crate) const TRANSFER_ROW: usize = crate::apps::APPS.len() + 1;
/// Row of "Calibre Sync", after "File transfer" as in C++.
pub(crate) const CALIBRE_ROW: usize = TRANSFER_ROW + 1;
/// Row of "LocalSend", after "Calibre Sync": the first application of C++ after its menu
/// entries.
pub(crate) const LOCALSEND_ROW: usize = CALIBRE_ROW + 1;
/// Row of "Printer", after "LocalSend" as in C++.
pub(crate) const PRINTER_ROW: usize = LOCALSEND_ROW + 1;
/// Rows of the list of applications.
pub(crate) const APPS_ROWS: usize = PRINTER_ROW + 1;

/// The list of applications, over home.
#[derive(Debug)]
pub(crate) struct Apps {
    list: ListState,
}

impl Apps {
    pub(crate) fn at(row: usize) -> Self {
        Self { list: ListState::at(row) }
    }

    /// A row: Back goes home, the others start over the list.
    fn choose(ctx: &mut Ctx, row: usize) -> Transition {
        if row == 0 {
            return Transition::Pop;
        }
        let service = match row {
            TRANSFER_ROW => Some(Service::Web),
            CALIBRE_ROW => Some(Service::Calibre),
            LOCALSEND_ROW => Some(Service::LocalSend),
            PRINTER_ROW => Some(Service::Printer),
            _ => None,
        };
        if let Some(service) = service {
            let transfer = Transfer::new(Rc::clone(&ctx.storage), &ctx.sd_root, &ctx.data_root, service);
            return Transition::Push(Box::new(transfer), RefreshMode::Half);
        }
        match crate::apps::start(row - 1, &ctx.app_context(), ctx.now_ms) {
            Some(app) => Transition::Push(app, RefreshMode::Full),
            None => Transition::Stay,
        }
    }
}

impl Screen for Apps {
    fn kind(&self) -> Kind {
        Kind::Apps
    }

    fn event(&mut self, event: Event, _: &Renderer, ctx: &mut Ctx) -> Transition {
        match event {
            // Only presses: the repeats of the Down held on the home screen would move the list.
            Event::Button(InputEvent::Press(button @ (Button::Up | Button::Down))) => {
                if self.list.step(button == Button::Down, APPS_ROWS) {
                    Transition::Redraw(RefreshMode::Fast)
                } else {
                    Transition::Stay
                }
            }
            _ if event.is_short(Button::Power) || event.is_short(Button::Confirm) => {
                Apps::choose(ctx, self.list.selected)
            }
            Event::Back => Transition::Pop,
            Event::Tap { y, .. } => match self.list.row_at(y) {
                Some(row) => {
                    self.list.selected = row;
                    Apps::choose(ctx, row)
                }
                None => Transition::Stay,
            },
            _ => Transition::Stay,
        }
    }

    fn draw(&mut self, renderer: &mut Renderer, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        let t = |text: Text| text.get(ctx.settings.language());
        let mut rows = vec![Row::new(t(Text::Back))];
        rows.extend(crate::apps::APPS.iter().map(|name| Row::new(*name)));
        rows.push(Row::new(t(Text::FileTransfer)));
        rows.push(Row::new(t(Text::CalibreSync)));
        rows.push(Row::new(t(Text::LocalSend)));
        rows.push(Row::new(t(Text::Printer)));
        self.list.draw(renderer, t(Text::Apps), &rows, "", t(Text::HintOpen));
        Ok(Drawn::Frame)
    }

    /// Back from an application or a service, on its row.
    fn resume(&mut self, _: &mut Ctx) {
        self.list = ListState::at(self.list.selected);
    }

    #[cfg(test)]
    fn selected_row(&self) -> Option<usize> {
        Some(self.list.selected)
    }
}
