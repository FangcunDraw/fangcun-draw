//! Standalone, offline print sheets. Only the visible public text is exported.
use crate::{app::App, i18n::tr};

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub(super) fn save(app: &mut App, text: &str, ticket: bool) {
    sheet(
        app,
        text,
        if ticket {
            "fc_print.check"
        } else {
            "fc_print.accept"
        },
        if ticket {
            "production-ticket.html"
        } else {
            "customer-quote.html"
        },
    );
}

pub(super) fn delivery(app: &mut App, text: &str) {
    sheet(app, text, "fc_ship.sign", "delivery-slip.html");
}

pub(super) fn statement(app: &mut App, text: &str) {
    sheet(app, text, "fc_print.accept", "customer-statement.html");
}

fn sheet(app: &mut App, text: &str, sign: &str, name: &str) {
    let mut lines = text.lines();
    let heading = escape(lines.next().unwrap_or_default());
    let body = lines
        .map(|line| format!("<p>{}</p>", escape(line)))
        .collect::<String>();
    let signature = escape(&tr(sign));
    export(app, heading, body, signature, name);
}

pub(super) fn handover(app: &mut App, title: &str, items: &[String]) {
    let body = items
        .iter()
        .map(|item| format!("<p>{}</p>", escape(item)))
        .collect::<String>();
    export(
        app,
        escape(title),
        body,
        escape(&tr("fc_shift.sign")),
        "shift-checklist.html",
    );
}

/// Save a plain text file the user names. `ext` is the one extension
/// kept; the texts are the usual saved / failed ones.
pub(super) fn save_text(app: &mut App, text: String, filter: &str, ext: &'static str, name: &str) {
    crate::files::Dialog::new()
        .add_filter(filter, &[ext])
        .set_file_name(name)
        .save_file(app, move |app, path| {
            let valid = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(ext));
            app.status = if valid && crate::files::write(&path, text.as_bytes()).is_ok() {
                tr("fc_file.saved")
            } else {
                tr("fc_file.failed")
            };
        });
}

fn export(app: &mut App, heading: String, body: String, signature: String, name: &str) {
    let hint = escape(&tr("fc_print.hint"));
    let html = format!(
        r#"<!doctype html><html><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">
<title>{heading}</title><style>
@page {{size:A4;margin:18mm}} * {{box-sizing:border-box}}
body {{margin:0;background:#e9edf3;color:#162943;font:16px/1.65 system-ui,sans-serif}}
main {{max-width:210mm;margin:24px auto;padding:18mm;background:white;overflow-wrap:anywhere}}
h1 {{font-size:28px;border-bottom:3px solid;padding-bottom:14px;margin:0 0 20px}}
p {{white-space:pre-wrap;border-bottom:1px solid #ccd6df;margin:0;padding:12px 0;break-inside:avoid}}
footer {{margin-top:36px;break-inside:avoid}} aside {{text-align:center;margin:16px}}
@media print {{body {{background:white}}main {{margin:0;padding:0}}aside {{display:none}}}}
</style></head><body><aside>{hint}</aside><main><h1>{heading}</h1>{body}
<footer>{signature} ____________________</footer></main></body></html>"#
    );
    crate::files::Dialog::new()
        .add_filter("HTML", &["html"])
        .set_file_name(name)
        .save_file(app, move |app, path| {
            let valid = path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("html"));
            app.status = if valid && crate::files::write(&path, html.as_bytes()).is_ok() {
                tr("fc_print.saved")
            } else {
                tr("fc_print.failed")
            };
        });
}
