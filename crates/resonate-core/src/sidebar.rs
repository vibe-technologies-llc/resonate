#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct SidebarWidth(u16);

impl SidebarWidth {
    pub const NARROWEST: Self = Self(196);
    pub const AS_BUILT: Self = Self(216);
    pub const WIDEST: Self = Self(360);

    pub fn clamped(across: f32) -> Self {
        let within = across.clamp(f32::from(Self::NARROWEST.0), f32::from(Self::WIDEST.0));

        Self(within.round() as u16)
    }

    pub const fn get(self) -> u16 {
        self.0
    }
}

impl Default for SidebarWidth {
    fn default() -> Self {
        Self::AS_BUILT
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sidebar {
    pub width: SidebarWidth,
    pub compact: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_width_is_held_between_the_narrowest_and_the_widest() {
        assert_eq!(SidebarWidth::clamped(0.0), SidebarWidth::NARROWEST);
        assert_eq!(SidebarWidth::clamped(9_000.0), SidebarWidth::WIDEST);
        assert_eq!(SidebarWidth::clamped(240.4).get(), 240);
        assert_eq!(SidebarWidth::default(), SidebarWidth::AS_BUILT);
    }
}
