//! The recovery sheet: a member's private key as text and as a QR code, to be
//! printed and kept with the paper originals. Losing the key loses the
//! documents, so a space accepts no documents until the sheet is confirmed.

use crate::error::DocsError;
use age::secrecy::{ExposeSecret, SecretString};
use qrcode::render::svg;
use qrcode::QrCode;

pub struct RecoverySheet {
    pub space_name: String,
    pub member: String,
    identity: SecretString,
}

impl std::fmt::Debug for RecoverySheet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecoverySheet")
            .field("space_name", &self.space_name)
            .field("member", &self.member)
            .field("identity", &"<hidden>")
            .finish()
    }
}

impl RecoverySheet {
    pub(crate) fn new(space_name: &str, member: &str, identity: SecretString) -> Self {
        Self {
            space_name: space_name.to_string(),
            member: member.to_string(),
            identity,
        }
    }

    /// The private key as text (`AGE-SECRET-KEY-PQ-1...`). Show it, print it,
    /// never log it or write it to disk unasked.
    pub fn identity_text(&self) -> &str {
        self.identity.expose_secret()
    }

    /// The private key as an SVG QR code.
    pub fn qr_svg(&self) -> Result<String, DocsError> {
        let code = QrCode::new(self.identity.expose_secret().as_bytes())
            .map_err(|e| DocsError::Config(format!("QR code: {e}")))?;
        Ok(code
            .render::<svg::Color>()
            .min_dimensions(280, 280)
            .quiet_zone(true)
            .build())
    }

    /// A printable page: title, warning, the key as text and as a QR code.
    pub fn to_html(&self) -> Result<String, DocsError> {
        let qr = self.qr_svg()?;
        Ok(format!(
            "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
<title>WikiCraft recovery sheet</title>\
<style>body{{font-family:sans-serif;color:#111;background:#fff;max-width:40em;margin:2em auto}}\
.key{{font-family:monospace;font-size:14pt;word-break:break-all;border:2px solid #111;padding:1em}}\
.warn{{border-left:6px solid #a00;padding-left:1em}}</style></head><body>\
<h1>WikiCraft recovery sheet</h1>\
<p>Document space: <strong>{space}</strong><br>Member: <strong>{member}</strong></p>\
<p class=\"warn\">This key opens every document in the space. Keep this sheet with your \
paper originals, away from the computer. Anyone holding it can read the documents. \
Without it, a forgotten passphrase means the documents are lost.</p>\
<p class=\"key\">{key}</p>{qr}\
<p>Delete any file copy of this page after printing.</p></body></html>\n",
            space = escape(&self.space_name),
            member = escape(&self.member),
            key = escape(self.identity.expose_secret()),
        ))
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
