//! Result edits stay on this device. Generation support alone does not
//! imply that the provider exposes an online upscale endpoint.
use super::{tr, App, RichTip, Ui};
use crate::ai_features::{make_upscale_request, Capability, UpscaleRequest};
use crate::ai_image::{GenImage, MAX_RESULTS};
use crate::ui::btn_icons::Ib;

fn request(
    src: &GenImage,
    ai: bool,
    ready: bool,
    busy: bool,
    count: usize,
) -> Result<UpscaleRequest, &'static str> {
    let cap = Capability {
        inpaint: false,
        outpaint: false,
        upscale: !ai || ready,
    };
    let req = make_upscale_request(
        cap,
        crate::ai_gallery::picture_mark(src),
        if ai { 4 } else { 2 },
    )
    .map_err(|_| "aigen.sr_missing")?;
    if busy {
        return Err("aigen.scale_busy");
    }
    if count >= MAX_RESULTS {
        return Err("aigen.scale_full");
    }
    let pixels = u64::from(src.width) * u64::from(src.height);
    if pixels == 0 || pixels > crate::upscale_simple::MAX_PIXELS / u64::from(req.scale).pow(2) {
        return Err("aigen.scale_size");
    }
    Ok(req)
}

fn render(src: &GenImage, req: UpscaleRequest) -> Option<GenImage> {
    let pixels = crate::bitmap_fx::decode(&src.png)?;
    if pixels.dimensions() != (src.width, src.height) {
        return None;
    }
    let out = match u32::from(req.scale) {
        2 => crate::upscale_simple::upscale(&pixels, 2)?,
        #[cfg(not(target_arch = "wasm32"))]
        crate::upscale_net::SCALE => crate::upscale::net()?.upscale(&pixels, &|| false, &|_| {})?,
        _ => return None,
    };
    Some(GenImage {
        width: out.width(),
        height: out.height(),
        png: crate::bitmap_fx::encode(&out)?,
        ..Default::default()
    })
}

fn failed(app: &mut App) {
    app.status = tr("aigen.scale_failed");
    crate::ai_gallery::gallery_mut(|g| {
        g.upscale_source = None;
        g.set_note("aigen.scale_failed");
    });
}

fn start(app: &mut App) -> std::sync::mpsc::Sender<(GenImage, Option<GenImage>)> {
    crate::ai_gallery::gallery_mut(|g| {
        g.sync(app);
        g.upscale_source = Some(app.ai_image.result_index);
    });
    let (tx, rx) = std::sync::mpsc::channel();
    app.ai_image.enlargement = Some((app.engine.instance(), rx));
    tx
}

pub(super) fn poll(app: &mut App, ctx: &egui::Context) {
    let Some((drawing, rx)) = &app.ai_image.enlargement else {
        return;
    };
    if *drawing != app.engine.instance() {
        app.ai_image.enlargement = None;
        crate::ai_gallery::gallery_mut(|g| g.upscale_source = None);
        return;
    }
    let result = rx.try_recv();
    if matches!(result, Err(std::sync::mpsc::TryRecvError::Empty)) {
        ctx.request_repaint_after(std::time::Duration::from_millis(150));
        return;
    }
    app.ai_image.enlargement = None;
    let Some(index) = crate::ai_gallery::gallery_mut(|g| {
        g.sync(app);
        g.upscale_source.take()
    }) else {
        return;
    };
    let Ok((src, Some(out))) = result else {
        failed(app);
        return;
    };
    let session = &mut app.ai_image;
    // Do not resurrect discarded pictures or insert into a replacement batch.
    if session.busy()
        || session.results.len() >= MAX_RESULTS
        || session.results.get(index) != Some(&src)
    {
        return;
    }
    crate::ai_gallery::gallery_mut(|g| g.upscaled(&out, index));
    session.result_index = session.results.len();
    session.results.push(out);
}

pub(super) fn buttons(app: &mut App, ui: &mut Ui) {
    let ready = crate::upscale::ai_offered() && crate::upscale::model_ready();
    for (ai, key, tip) in [
        (false, "aigen.local_double", "aigen.double_tip"),
        (true, "aigen.local_sr", "aigen.sr_tip"),
    ] {
        let state = &app.ai_image;
        let Some(src) = state.results.get(state.result_index) else {
            return;
        };
        let req = request(
            src,
            ai,
            ready,
            state.busy() || state.enlargement.is_some(),
            state.results.len(),
        );
        let response = ui.add_enabled(req.is_ok(), Ib::new(key).small());
        let req = match req {
            Ok(req) => req,
            Err(reason) => {
                response.rich_disabled_tip(tr(reason));
                continue;
            }
        };
        if response.rich_tip(tr(tip)).clicked() {
            let src = src.clone();
            let tx = start(app);
            let run = move || {
                let out = render(&src, req);
                let _ = tx.send((src, out));
            };
            #[cfg(not(target_arch = "wasm32"))]
            if std::thread::Builder::new().spawn(run).is_err() {
                app.ai_image.enlargement = None;
                failed(app);
            }
            #[cfg(target_arch = "wasm32")]
            run();
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> GenImage {
        GenImage {
            width: 3,
            height: 2,
            png: crate::bitmap_fx::encode(&image::RgbaImage::new(3, 2)).unwrap(),
            ..Default::default()
        }
    }

    fn identical_results_from_two_orders() -> App {
        crate::ai_gallery::reset();
        let mut app = App::headless();
        app.settings.ai.mock = true;
        app.ai_image.prompt = "original".into();
        app.ai_image.results.push(sample());
        crate::ai_gallery::throw_away(&mut app, 0);
        app.ai_image.picture_batch += 1;
        app.ai_image.prompt = "current".into();
        app.ai_image.results = vec![sample(), sample()];
        assert!(app.restore_image(0));
        assert_eq!(app.ai_image.result_index, 2);
        app
    }

    #[test]
    fn upscale_follows_the_restored_source_when_an_earlier_copy_is_removed() {
        use super::super::result_multi::{self, BatchAction};
        let mut app = identical_results_from_two_orders();
        let tx = start(&mut app);
        crate::ai_gallery::throw_away(&mut app, 0);
        app.ai_image.result_index = 0;
        tx.send((sample(), Some(sample()))).unwrap();
        poll(&mut app, &egui::Context::default());
        assert_eq!(app.ai_image.result_index, 2);
        assert_eq!(app.ai_image.results.len(), 3);
        crate::ai_gallery::gallery_mut(|g| {
            g.sync(&app);
            assert_eq!(g.params_for(0).prompt, "current");
            assert_eq!(g.params_for(1).prompt, "original");
            assert_eq!(g.params_for(2).prompt, "original");
        });
        assert!(!result_multi::apply(&mut app, BatchAction::Reroll, &[0, 2]));
        assert_eq!(app.ai_image.prompt, "current");
        assert!(result_multi::apply(&mut app, BatchAction::Reroll, &[1, 2]));
        assert_eq!(app.ai_image.prompt, "original");
        assert_eq!(app.ai_image.count, 2);
        assert!(app.ai_image.sent.is_empty());
    }

    #[test]
    fn discarding_the_source_cancels_the_upscale_even_if_an_identical_copy_remains() {
        let mut app = identical_results_from_two_orders();
        app.ai_image.result_index = 1;
        let tx = start(&mut app);
        // The restored copy moves into the source's old slot.
        crate::ai_gallery::throw_away(&mut app, 1);
        tx.send((sample(), Some(sample()))).unwrap();
        poll(&mut app, &egui::Context::default());
        assert_eq!(app.ai_image.results.len(), 2);
        assert_eq!(crate::ai_gallery::gallery(|g| g.params_for(1).prompt), "original");
        assert!(app.ai_image.enlargement.is_none());
    }

    #[test]
    fn a_new_batch_rejects_a_late_upscale_even_when_all_results_match() {
        let mut app = identical_results_from_two_orders();
        let tx = start(&mut app);
        app.ai_image.prompt = "replacement".into();
        app.ai_image.count = 3;
        crate::ai_gallery::gallery_mut(|g| g.begin_order(crate::ai_gallery::panel_params(&app)));
        app.ai_image.picture_batch += 1;
        app.ai_image.results = vec![sample(); 3];
        app.ai_image.result_index = 0;
        tx.send((sample(), Some(sample()))).unwrap();
        poll(&mut app, &egui::Context::default());
        assert_eq!(app.ai_image.results.len(), 3);
        assert_eq!(app.ai_image.result_index, 0);
        assert_eq!(crate::ai_gallery::gallery(|g| g.params_for(2).prompt), "replacement");
        assert!(app.ai_image.enlargement.is_none());
    }

    #[test]
    fn leaving_comparison_without_choosing_keeps_the_pending_upscale() {
        let mut app = identical_results_from_two_orders();
        app.settings.ai_enabled = true;
        let tx = start(&mut app);
        let batch = app.ai_image.picture_batch;
        app.ai_image.toggle_comparison();
        app.sync_comparison();
        app.generate_from_panel();
        // Offline samples start on the first poll, then deliver one per side.
        for _ in 0..3 {
            if !app.poll_ai_image() {
                break;
            }
        }
        assert_ne!(app.ai_image.picture_batch, batch);
        for side in crate::ai_model_compare::Side::ALL {
            assert!(app.can_continue_comparison(side));
        }
        tx.send((sample(), Some(sample()))).unwrap();
        app.ai_image.toggle_comparison();
        assert!(!app.ai_image.comparing());
        poll(&mut app, &egui::Context::default());
        assert_eq!(app.ai_image.results.len(), 4);
        assert_eq!(app.ai_image.result_index, 3);
        assert_eq!(crate::ai_gallery::gallery(|g| g.params_for(3).prompt), "original");
        assert!(app.ai_image.enlargement.is_none());
        assert!(app.ai_image.sent.is_empty());
    }

    #[test]
    fn capability_and_limits_gate_the_selected_request() {
        let mut src = sample();
        assert_eq!(
            request(&src, true, false, false, 1),
            Err("aigen.sr_missing")
        );
        let req = request(&src, true, true, false, 1).unwrap();
        assert_eq!(req.source_id, crate::ai_gallery::picture_mark(&src));
        assert_eq!(req.scale, 4);
        assert!(request(&src, false, false, true, 1).is_err());
        assert!(request(&src, false, false, false, MAX_RESULTS).is_err());
        src.width = 5000;
        src.height = 5000;
        assert!(request(&src, false, false, false, 1).is_ok());
        assert!(request(&src, true, true, false, 1).is_err());
        src.width = 0;
        assert!(request(&src, false, false, false, 1).is_err());
    }
    #[test]
    fn local_result_is_selected_without_sending_or_replacing() {
        let mut app = App::headless();
        let src = sample();
        app.ai_image.results.push(src.clone());
        let req = request(&src, false, false, false, 1).unwrap();
        assert_eq!(req.scale, 2);
        let tx = start(&mut app);
        tx.send((src.clone(), render(&src, req))).unwrap();
        poll(&mut app, &egui::Context::default());
        assert_eq!(app.ai_image.results[0], src);
        assert_eq!(app.ai_image.result_index, 1);
        assert_eq!(
            crate::bitmap_fx::decode(&app.ai_image.results[1].png)
                .unwrap()
                .dimensions(),
            (6, 4)
        );
        assert!(app.ai_image.sent.is_empty());
    }
    #[test]
    fn switching_drawings_rejects_even_a_matching_source() {
        let mut app = App::headless();
        let original = app.engine.instance();
        app.new_document();
        app.ai_image.results = vec![sample()];
        let tx = start(&mut app);
        app.ai_image.enlargement.as_mut().unwrap().0 = original;
        tx.send((sample(), Some(sample()))).unwrap();
        poll(&mut app, &egui::Context::default());
        assert_eq!(app.ai_image.results.len(), 1);
        assert!(app.ai_image.enlargement.is_none());
    }

    #[test]
    fn corrupt_input_and_discarded_sources_do_not_append() {
        let mut app = App::headless();
        let mut src = sample();
        let tx = start(&mut app);
        tx.send((src.clone(), Some(sample()))).unwrap();
        poll(&mut app, &egui::Context::default());
        assert!(app.ai_image.results.is_empty());
        src.png.clear();
        assert!(render(&src, request(&src, false, false, false, 1).unwrap()).is_none());
    }
}
