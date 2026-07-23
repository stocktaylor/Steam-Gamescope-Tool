use serde::Deserialize;

/// Grouping used to render the option catalog into form sections (README §5/§6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
pub enum Category {
    Window,
    Scaling,
    Performance,
    Hdr,
    Input,
    SteamIntegration,
    Vr,
    Advanced,
}

impl Category {
    pub fn title(self) -> &'static str {
        match self {
            Category::Window => "Window & Display",
            Category::Scaling => "Scaling & Filtering",
            Category::Performance => "Performance",
            Category::Hdr => "HDR & Color",
            Category::Input => "Input & Cursor",
            Category::SteamIntegration => "Steam Integration",
            Category::Vr => "VR",
            Category::Advanced => "Advanced / Debug",
        }
    }

    /// Whether the category's group is expanded by default (README §6.2).
    pub fn expanded_by_default(self) -> bool {
        matches!(self, Category::Window | Category::Scaling)
    }
}
