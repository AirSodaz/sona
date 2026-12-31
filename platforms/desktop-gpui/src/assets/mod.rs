use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "assets"]
#[prefix = "sona/"]
struct EmbeddedSonaAssets;

/// Composite asset source that serves Sona's own brand, provider, model, client,
/// and tray assets under the `sona/` prefix while delegating the full Lucide
/// UI icon catalog to `gpui_kit::assets::AllAssets`.
pub struct SonaAssets;

impl AssetSource for SonaAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path.is_empty() {
            return Ok(None);
        }
        if let Some(file) = EmbeddedSonaAssets::get(path) {
            return Ok(Some(file.data));
        }
        gpui_kit::assets::AllAssets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut items: Vec<SharedString> = EmbeddedSonaAssets::iter()
            .filter(|name| name.starts_with(path))
            .map(SharedString::from)
            .collect();
        if let Ok(mut kit_items) = gpui_kit::assets::AllAssets.list(path) {
            items.append(&mut kit_items);
        }
        Ok(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::assets::IconName;

    #[test]
    fn loads_embedded_sona_logo_provider_and_lucide_icons() {
        let logo = SonaAssets.load("sona/icons/128x128.png").unwrap();
        assert!(logo.is_some(), "sona/icons/128x128.png must be embedded");

        let openai = SonaAssets.load("sona/providers/openai.svg").unwrap();
        assert!(openai.is_some(), "provider SVG assets must be embedded");

        let whisper = SonaAssets.load("sona/models/whisper.png").unwrap();
        assert!(whisper.is_some(), "model logo assets must be embedded");

        for icon in [
            IconName::SquarePen,
            IconName::Book,
            IconName::Wrench,
            IconName::Cloud,
            IconName::Sparkles,
            IconName::Captions,
            IconName::Monitor,
            IconName::Keyboard,
            IconName::FolderSync,
            IconName::LayoutGrid,
        ] {
            let path = icon.path();
            assert!(
                SonaAssets.load(path.as_ref()).unwrap().is_some(),
                "Lucide icon {icon:?} ({path}) must load via AllAssets"
            );
        }
    }
}
