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
    crate::ai_gallery::gallery_mut(|g| g.set_note("aigen.scale_failed"));
}

pub(super) fn poll(app: &mut App, ctx: &egui::Context) {
    let Some((drawing, rx)) = &app.ai_image.enlargement else {
        return;
    };
    if *drawing != app.engine.instance() {
        app.ai_image.enlargement = None;
        return;
    }
    let result = rx.try_recv();
    if matches!(result, Err(std::sync::mpsc::TryRecvError::Empty)) {
        ctx.request_repaint_after(std::time::Duration::from_millis(150));
        return;
    }
    app.ai_image.enlargement = None;
    let Ok((src, Some(out))) = result else {
        failed(app);
        return;
    };
    let session = &mut app.ai_image;
    // Do not resurrect discarded pictures or insert into a replacement batch.
    if session.busy() || session.results.len() >= MAX_RESULTS || !session.results.contains(&src) {
        return;
    }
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
            let (tx, rx) = std::sync::mpsc::channel();
            app.ai_image.enlargement = Some((app.engine.instance(), rx));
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
        let (tx, rx) = std::sync::mpsc::channel();
        app.ai_image.enlargement = Some((app.engine.instance(), rx));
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
        let (tx, rx) = std::sync::mpsc::channel();
        let original = app.engine.instance();
        app.new_document();
        app.ai_image.results = vec![sample()];
        app.ai_image.enlargement = Some((original, rx));
        tx.send((sample(), Some(sample()))).unwrap();
        poll(&mut app, &egui::Context::default());
        assert_eq!(app.ai_image.results.len(), 1);
        assert!(app.ai_image.enlargement.is_none());
    }

    #[test]
    fn corrupt_input_and_discarded_sources_do_not_append() {
        let mut app = App::headless();
        let mut src = sample();
        let (tx, rx) = std::sync::mpsc::channel();
        app.ai_image.enlargement = Some((app.engine.instance(), rx));
        tx.send((src.clone(), Some(sample()))).unwrap();
        poll(&mut app, &egui::Context::default());
        assert!(app.ai_image.results.is_empty());
        src.png.clear();
        assert!(render(&src, request(&src, false, false, false, 1).unwrap()).is_none());
    }
}
