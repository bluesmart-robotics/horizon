fn deskpanel_render_needs(needs: &mut RenderNeeds) {
    // The panel is hidden behind blocks by reading the world's depth: ask the frame to keep it.
    if ::deskpanel::shared::active() {
        needs.world_depth = true;
    }
}
