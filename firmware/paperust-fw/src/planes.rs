//! The planes of a grayscale page, drawn by the shell into the one framebuffer, each when the
//! panel driver asks for it.

use paperust_app::{Plane, Shell};
use paperust_epd::gray::{self, PlaneSource};
use paperust_gfx::Renderer;

/// Draws the planes of a page with anti-aliased text into the one framebuffer, each when the
/// panel needs it.
pub struct AppPlanes<'a, 'f> {
    pub app: &'a mut Shell,
    pub renderer: &'a mut Renderer<'f>,
}

impl PlaneSource for AppPlanes<'_, '_> {
    fn plane(&mut self, plane: gray::Plane) -> &[u8] {
        let plane = match plane {
            gray::Plane::Bw => Plane::Bw,
            gray::Plane::BwWithoutImages => Plane::BwWithoutImages,
            gray::Plane::GrayLsb => Plane::GrayLsb,
            gray::Plane::GrayMsb => Plane::GrayMsb,
        };
        self.app.draw_plane(self.renderer, plane);
        self.renderer.framebuffer().as_bytes()
    }
}
