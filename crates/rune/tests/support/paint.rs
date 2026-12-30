use rune::{Runtime, render::Instance};

// Spatial offsets already include ancestor translations and pixel snapping. Only the
// quad and its local clip move. The node clip is already in window pixels.
pub(super) fn presented<S: 'static>(rt: &Runtime<S>) -> impl Iterator<Item = Instance> + '_ {
    let nodes = rt.spatial_nodes();
    rt.instances.iter().copied().map(|mut quad| {
        let id = quad.spatial_id();
        if id != 0 {
            let node = &nodes[usize::from(id)];
            quad = quad.with_spatial_id(0);
            quad.translate(node.offset[0], node.offset[1]);
            for axis in 0..2 {
                quad.clip[axis] = quad.clip[axis].max(node.clip[axis]);
                quad.clip[axis + 2] = quad.clip[axis + 2].min(node.clip[axis + 2]);
            }
        }
        quad
    })
}
