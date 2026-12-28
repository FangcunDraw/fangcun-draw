//! A stable, polite live region. Never expose provider replies or credentials.
use crate::ai::AiStatus;
use crate::ai_image::ImageStatus;
use crate::app::App;
use crate::connection_overview::{channel_status, ChannelId, ChannelStatus};
use crate::i18n::{tr, trf};
use egui::{accesskit, Context, Id};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Made(usize),
    Failed(&'static str),
    Offline(&'static str),
}

impl Event {
    fn label(self) -> String {
        match self {
            Self::Made(n) => trf("aigen.done", &[("n", &n.to_string())]),
            Self::Failed(channel) => {
                format!("{}: {}", tr(channel), tr("assistant.timeline_failed"))
            }
            Self::Offline(channel) => format!("{}: {}", tr(channel), tr("conn.overview_offline")),
        }
    }
}

#[derive(Clone, Default)]
struct Region {
    previous: [Option<Event>; 4],
    pending: Option<Event>,
    next: f64,
    label: String,
}

impl Region {
    fn observe(&mut self, now: f64, states: [Option<Event>; 4]) {
        for (old, new) in self.previous.iter_mut().zip(states) {
            if *old != new {
                *old = new;
                if new.is_some() {
                    self.pending = new;
                }
            }
        }
        self.pending = self.pending.filter(|event| states.contains(&Some(*event)));
        if now >= self.next {
            if let Some(event) = self.pending.take() {
                self.label = event.label();
                self.next = now + 2.;
            }
        }
    }
}

fn states(app: &App) -> [Option<Event>; 4] {
    let image = match &app.ai_image.status {
        ImageStatus::Done(n) => Some(Event::Made(*n)),
        ImageStatus::Failed(_) => Some(Event::Failed("conn.cap_image")),
        _ => None,
    };
    let failed =
        matches!(app.ai.status, AiStatus::Failed(_)).then_some(Event::Failed("conn.cap_text"));
    let [text, pictures] = ChannelId::ALL.map(|id| {
        (channel_status(app.assistant_capabilities.checks(), id) == ChannelStatus::Offline)
            .then_some(Event::Offline(match id {
                ChannelId::Text => "conn.cap_text",
                ChannelId::Image => "conn.cap_image",
            }))
    });
    [image, failed, text, pictures]
}

pub(super) fn update(app: &App, ctx: &Context) {
    let id = Id::new("panel_live_status");
    if ctx
        .accesskit_node_builder(id, |node| {
            node.set_role(accesskit::Role::Status);
            node.set_live(accesskit::Live::Polite);
        })
        .is_none()
    {
        return;
    }
    let now = ctx.input(|i| i.time);
    let current = states(app);
    let (label, delay) = ctx.data_mut(|d| {
        let region = d.get_temp_mut_or_default::<Region>(id);
        region.observe(now, current);
        (
            region.label.clone(),
            region.pending.map(|_| region.next - now),
        )
    });
    if let Some(delay) = delay {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(delay.clamp(0., 2.)));
    }
    ctx.accesskit_node_builder(id, |node| node.set_label(label));
}

#[test]
fn terminal_transitions_are_coalesced_and_sanitized() {
    let mut app = App::headless();
    let mut region = Region::default();
    app.ai_image.status = ImageStatus::Done(2);
    region.observe(0., states(&app));
    assert_eq!(region.label, Event::Made(2).label());
    region.observe(0.2, states(&app));
    assert_eq!(region.pending, None);
    app.ai.status = AiStatus::Failed("private reply".into());
    region.observe(0.5, states(&app));
    assert_eq!(region.pending, Some(Event::Failed("conn.cap_text")));
    region.observe(2., states(&app));
    assert_eq!(region.label, Event::Failed("conn.cap_text").label());
    let mut disconnected = states(&app);
    disconnected[2] = Some(Event::Offline("conn.cap_text"));
    region.observe(5., disconnected);
    assert_eq!(region.label, Event::Offline("conn.cap_text").label());
    let ctx = crate::theme::ui_context();
    ctx.enable_accesskit();
    let mut out = ctx.run_ui(Default::default(), |ui| update(&app, ui.ctx()));
    out.textures_delta.clear();
    let tree = out.platform_output.accesskit_update.unwrap();
    assert!(tree
        .nodes
        .iter()
        .any(|(_, n)| n.role() == accesskit::Role::Status
            && n.live() == Some(accesskit::Live::Polite)
            && n.label() == Some(Event::Failed("conn.cap_text").label().as_str())));
}
