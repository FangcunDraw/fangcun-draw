//! Direct routes shared by the welcome screen and the Fangcun menu.
use super::{App, Dialog, DockerTab, Ui};
use crate::ai_image::Mode;
use crate::tracecut::ToolId;
use crate::ui::{ai_ui, assistant_docker, dialogs::OptionsPage};
use Tool::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tool {
    Assistant,
    Create,
    Remix,
    Vector,
    Draw,
    Connections,
    Settings,
    Trace,
    RemoveBackground,
    Resample,
    Spreadsheet,
    Merge,
    Imposition,
    Batch,
    Preflight,
    Pdf,
    Package,
    Cut,
    Rectangles,
    Shapes,
    Quote,
    Ticket,
    Workflow,
    Plugins,
}

pub(crate) const GROUPS: &[&[Tool]] = &[
    &[Assistant, Create, Remix, Vector, Draw, Connections, Settings],
    &[Trace, RemoveBackground, Resample],
    &[Spreadsheet, Merge, Imposition, Batch, Preflight, Pdf, Package],
    &[Cut, Rectangles, Shapes, Quote, Ticket],
    &[Workflow, Plugins],
];

pub(crate) const START: [Tool; 10] = [
    Assistant, Create, Remix, Vector, Settings, Merge, Imposition, Batch, Preflight, Ticket,
];

impl Tool {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Assistant => "docker.assistant",
            Create => "menu.tools.ai_generate",
            Remix => "aigen.mode_remix",
            Vector => "aigen.mode_vector",
            Draw => "aigen.mode_draw",
            Connections => "conn.title",
            Settings => "ai.settings",
            Trace => "fangcun.trace",
            RemoveBackground => "menu.bitmaps.remove_background_local",
            Resample => "menu.bitmaps.resample",
            Spreadsheet => "welcome.sheet",
            Merge => "menu.file.print_merge",
            Imposition => "print.imposition",
            Batch => "p07.title",
            Preflight => "preflight.title",
            Pdf => "menu.file.publish_to_pdf",
            Package => "menu.file.package",
            Cut => "docker.tracecut",
            Rectangles => "tracecut.rect_nesting",
            Shapes => "tracecut.shape_nesting",
            Quote => "tracecut.quote_mode",
            Ticket => "fc_ticket.title",
            Workflow => "menu.tools.workflow",
            Plugins => "dialog.plugins",
        }
    }

    pub(crate) fn blocked(self, app: &App) -> Option<&'static str> {
        match self {
            Settings | Plugins | Assistant | Connections | Create | Remix | Vector | Draw
            | Merge | Spreadsheet => None,
            Batch if !matches!(
                crate::files::FolderUse::ExportAssets.action(),
                crate::files::FolderAction::PickFolder(_)
            ) => Some("context.unavailable_here"),
            Package if crate::files::WEB => crate::package::why_not_package(crate::files::WEB),
            _ if !app.has_document() => Some("ai.need_document"),
            Trace | RemoveBackground | Resample if !super::bitmap_selected(app) => {
                Some("aiimg.need_bitmap")
            }
            Cut | Rectangles | Shapes | Quote | Ticket if !crate::ui::tracecut::shown(app) => {
                Some("options.show_tracecut")
            }
            _ => None,
        }
    }

    pub(crate) fn open(self, app: &mut App, ui: &Ui) {
        if self.blocked(app).is_some() {
            return;
        }
        match self {
            Settings => return ai_ui::open_options(app, OptionsPage::AiGeneral),
            Plugins => {
                app.dialog = Dialog::Plugins;
                return;
            }
            Assistant | Connections if !assistant_docker::listed(app) => {
                return app.open_options_page(OptionsPage::General);
            }
            Create | Remix | Vector | Draw if !app.ai_features_on() => {
                return ai_ui::open_options(app, OptionsPage::AiGeneral);
            }
            _ => {}
        }
        // Dockers and table imports need a drawing. Keep an existing drawing active.
        if !app.has_document() {
            app.new_document();
        }
        app.show_welcome = false;
        match self {
            Assistant | Connections => {
                app.open_docker(DockerTab::Assistant);
                if self == Connections {
                    assistant_docker::shortcuts::request_connections(app, ui);
                }
            }
            Create | Remix | Vector | Draw => {
                let mode = match self {
                    Remix => Mode::Remix,
                    Vector => Mode::Vector,
                    Draw => Mode::Draw,
                    _ => Mode::Create,
                };
                app.ai_image.choose_mode(mode);
                app.ai_image.info = false;
                app.open_ai_generate();
            }
            Trace => app.open_trace(crate::trace::Preset::Optimized),
            RemoveBackground => crate::ui::bitmap_dialogs::open_remove_background(app),
            Resample => app.open_resample(),
            Spreadsheet => {
                app.dialog = Dialog::TableShapes(Box::new(crate::table_shapes::TableShapes {
                    gap_mm: 5.0,
                    ..Default::default()
                }));
            }
            Merge => app.dialog = Dialog::PrintMerge(app.merge_state.clone().unwrap_or_default()),
            Imposition | Batch => {
                app.print();
                if let Dialog::Print(st) = &mut app.dialog {
                    st.tab = if self == Batch { 7 } else { 3 };
                }
            }
            Preflight => app.dialog = Dialog::Preflight(Default::default()),
            Pdf => app.publish_pdf(),
            Package => app.package_dialog(),
            Cut => app.open_tracecut(),
            Rectangles => app.open_tracecut_tool(ToolId::RectNesting),
            Shapes => app.open_tracecut_tool(ToolId::ShapeNesting),
            Quote | Ticket => {
                app.open_tracecut_tool(ToolId::Cost);
                if let Dialog::TraceCut(st) = &mut app.dialog {
                    st.reveal_ticket = self == Ticket;
                    st.settings.cost.customer_quote = self == Quote;
                }
            }
            Workflow => app.open_workflow(),
            Settings | Plugins => {}
        }
    }
}
