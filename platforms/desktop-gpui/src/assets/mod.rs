use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "assets"]
#[prefix = "sona/"]
struct EmbeddedSonaAssets;

/// Composite asset source that serves Sona's own brand, provider, model, client,
/// and tray assets under the `sona/` prefix while delegating standard Lucide
/// UI icons to `gpui_kit::assets::Assets`.
pub struct SonaAssets;

impl AssetSource for SonaAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path.is_empty() {
            return Ok(None);
        }
        if let Some(file) = EmbeddedSonaAssets::get(path) {
            return Ok(Some(file.data));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut items: Vec<SharedString> = EmbeddedSonaAssets::iter()
            .filter(|name| name.starts_with(path))
            .map(SharedString::from)
            .collect();
        if let Ok(mut kit_items) = gpui_kit::assets::Assets.list(path) {
            items.append(&mut kit_items);
        }
        Ok(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_embedded_sona_logo_and_provider_assets() {
        let logo = SonaAssets.load("sona/sona.svg").unwrap();
        assert!(logo.is_some(), "sona/sona.svg must be embedded");

        let openai = SonaAssets.load("sona/providers/openai.svg").unwrap();
        assert!(openai.is_some(), "provider SVG assets must be embedded");

        let whisper = SonaAssets.load("sona/models/whisper.png").unwrap();
        assert!(whisper.is_some(), "model logo assets must be embedded");
    }
}
